//! Real Dynamic Cover (animated album artwork) controller for Now Playing on Windows.
//!
//! Resolution order (strictly non-blocking, fail-closed, silent fallback to static artwork):
//! 1. Local sidecar video beside the active track (`<stem>.mp4`, `cover.mp4`, `artwork.mp4`,
//!    `folder.mp4`, `animated_cover.mp4`).
//! 2. Online animated artwork via Apple Music public catalog (`itunes.apple.com` search ->
//!    Apple Music album page `editorialVideo` `motionDetailSquare` / `motionSquareVideo1x1`
//!    HLS/CMAF or direct `.mp4`), bounded to <= 12 MiB and 8 s timeout, stored in a bounded
//!    local disk cache (`<data_dir>/cache/dynamic_covers/`, max 32 files / 80 MiB LRU).
//!
//! Decoding reuses `video_worker::Worker::start_loop` (native Windows Media Foundation silent
//! hardware video decode, zero FFmpeg dependency). GPU `RenderImage` tiles are explicitly
//! dropped on frame replacement, track switch, transition, setting toggle, or window hide.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

#[cfg(any(test, all(windows, any(feature = "online", feature = "online_sources"))))]
use std::time::SystemTime;

#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
use std::time::Duration;

#[cfg(windows)]
use std::{
    collections::HashSet,
    sync::{LazyLock, Mutex},
};

use gpui::{App, Context, RenderImage, Window};

#[cfg(windows)]
use futures::StreamExt;
#[cfg(windows)]
use gpui::Task;
#[cfg(windows)]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
#[cfg(windows)]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(windows)]
use std::time::Instant;

#[cfg(windows)]
use crate::ui::{
    video_clock::Clock,
    video_worker::{self, Status, Worker},
};

use super::ImmersiveView;

const MAX_LOCAL_SIDECAR_BYTES: u64 = 64 * 1024 * 1024;
#[cfg(any(test, all(windows, any(feature = "online", feature = "online_sources"))))]
const MAX_CACHE_FILES: usize = 32;
#[cfg(any(test, all(windows, any(feature = "online", feature = "online_sources"))))]
const MAX_CACHE_BYTES: u64 = 80 * 1024 * 1024;
#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
const MAX_DOWNLOAD_BYTES: usize = 12 * 1024 * 1024;
#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
const MAX_HTML_BYTES: usize = 2 * 1024 * 1024;
#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
const MAX_PLAYLIST_BYTES: usize = 256 * 1024;
const MAX_HLS_SEGMENTS: usize = 24;
#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
const NETWORK_TIMEOUT: Duration = Duration::from_secs(8);
#[cfg(windows)]
const NEGATIVE_CACHE_CAP: usize = 512;

#[cfg(windows)]
static WORKER_GENERATION: AtomicU64 = AtomicU64::new(1);

#[cfg(windows)]
static NEGATIVE_CACHE: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
static DYNAMIC_COVER_HTTP: LazyLock<zed_reqwest::Client> = LazyLock::new(|| {
    zed_reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(NETWORK_TIMEOUT)
        .pool_max_idle_per_host(1)
        .pool_idle_timeout(Duration::from_secs(30))
        .user_agent(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
             (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        )
        .build()
        .unwrap_or_else(|_| zed_reqwest::Client::new())
});

/// Fixed local sidecar names checked beside a local audio file (in priority order after `<stem>.mp4`).
const SIDECAR_VIDEO_NAMES: [&str; 4] = [
    "cover.mp4",
    "artwork.mp4",
    "folder.mp4",
    "animated_cover.mp4",
];

/// Searches the parent folder of a local track for a sibling animated cover `.mp4`.
/// Priority: `<track_stem>.mp4` > `cover.mp4` > `artwork.mp4` > `folder.mp4` > `animated_cover.mp4`.
#[allow(dead_code)]
pub(crate) fn find_local_sidecar_video(track_path: &Path) -> Option<PathBuf> {
    if meliora_core::media::is_http_path(track_path) {
        return None;
    }
    let parent = track_path.parent()?;
    let stem_candidate = track_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .map(|s| format!("{s}.mp4"));

    let mut best: Option<(usize, PathBuf)> = None;
    for entry in fs::read_dir(parent).ok()?.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_LOCAL_SIDECAR_BYTES {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let rank = if stem_candidate
            .as_deref()
            .is_some_and(|stem| name.eq_ignore_ascii_case(stem))
        {
            Some(0)
        } else {
            SIDECAR_VIDEO_NAMES
                .iter()
                .position(|candidate| name.eq_ignore_ascii_case(candidate))
                .map(|idx| idx + 1)
        };
        if let Some(rank) = rank
            && best.as_ref().is_none_or(|(best_rank, _)| rank < *best_rank)
        {
            best = Some((rank, path));
            if rank == 0 {
                break;
            }
        }
    }
    best.map(|(_, path)| path)
}

fn normalize_token(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Deterministic, filesystem-safe cache key for `(artist, album, title)`.
/// Uses `(artist, album)` when album is present, falling back to `(artist, title)`.
#[allow(dead_code)]
pub(crate) fn cache_key_for_track(artist: &str, album: &str, title: &str) -> Option<String> {
    let a = normalize_token(artist);
    let b = normalize_token(album);
    let t = normalize_token(title);
    let seed = if !b.is_empty() {
        format!("{a}|{b}")
    } else if !a.is_empty() && !t.is_empty() {
        format!("{a}|{t}")
    } else {
        return None;
    };
    let hash = xxhash_rust::xxh3::xxh3_128(seed.as_bytes());
    Some(format!("{hash:032x}"))
}

/// Restricts remote fetches to public Apple Music / iTunes catalog and CDN origins.
#[allow(dead_code)]
pub(crate) fn is_allowed_media_host(url: &url::Url) -> bool {
    if url.scheme() != "https" {
        return false;
    }
    let Some(host) = url.host_str().map(|h| h.trim_end_matches('.').to_ascii_lowercase()) else {
        return false;
    };
    host == "itunes.apple.com"
        || host == "music.apple.com"
        || host.ends_with(".apple.com")
        || host.ends_with(".mzstatic.com")
        || host.ends_with(".akamaized.net")
        || host.ends_with(".cdn-apple.com")
}

fn unescape_json_url(raw: &str) -> String {
    raw.replace("\\/", "/")
        .replace("\\u002F", "/")
        .replace("\\u002f", "/")
        .replace("\\u0026", "&")
        .replace("&amp;", "&")
}

fn floor_char_boundary(s: &str, mut index: usize) -> usize {
    if index >= s.len() {
        return s.len();
    }
    while index > 0 && !s.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn extract_quoted_url_in_slice(slice: &str) -> Option<String> {
    let mut rest = slice;
    while let Some(pos) = rest.find("https:") {
        let candidate_start = &rest[pos..];
        let end = candidate_start
            .find(['"', '\'', '<', '>', ' ', '\r', '\n', '}'])
            .unwrap_or(candidate_start.len());
        let raw = &candidate_start[..end];
        let unescaped = unescape_json_url(raw);
        let lower = unescaped.to_ascii_lowercase();
        if (lower.contains(".m3u8") || lower.contains(".mp4"))
            && let Ok(parsed) = url::Url::parse(&unescaped)
            && is_allowed_media_host(&parsed)
        {
            return Some(parsed.into());
        }
        let advance = pos + "https:".len();
        if advance >= rest.len() {
            break;
        }
        rest = &rest[advance..];
    }
    None
}

/// Extracts a square motion artwork HLS `.m3u8` or `.mp4` URL from an Apple Music album page
/// or `editorialVideo` JSON snippet.
#[allow(dead_code)]
pub(crate) fn extract_motion_video_url(html_or_json: &str) -> Option<String> {
    const MARKERS: [&str; 3] = [
        "motionDetailSquare",
        "motionSquareVideo1x1",
        "editorialVideo",
    ];
    for marker in MARKERS {
        let mut offset = 0usize;
        while let Some(rel) = html_or_json[offset..].find(marker) {
            let start = offset + rel;
            let end = floor_char_boundary(html_or_json, start.saturating_add(4096));
            if let Some(url) = extract_quoted_url_in_slice(&html_or_json[start..end]) {
                return Some(url);
            }
            offset = start + marker.len();
            if offset >= html_or_json.len() {
                break;
            }
        }
    }
    None
}

fn parse_m3u8_attr<'a>(attrs: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("{key}=");
    let pos = attrs.find(&needle)?;
    let rest = &attrs[pos + needle.len()..];
    if let Some(stripped) = rest.strip_prefix('"') {
        let end = stripped.find('"')?;
        Some(&stripped[..end])
    } else {
        let end = rest.find(',').unwrap_or(rest.len());
        Some(rest[..end].trim())
    }
}

/// Selects the best Windows-Media-Foundation-friendly variant playlist from an HLS master playlist.
/// Prefers H.264 (`avc1`) over HEVC (`hvc1`/`hev1`) and square resolution near 720×720.
#[allow(dead_code)]
pub(crate) fn select_hls_variant_url(master_m3u8: &str, base_url: &str) -> Option<String> {
    let base = url::Url::parse(base_url).ok()?;
    let lines: Vec<&str> = master_m3u8.lines().map(str::trim).collect();
    let mut best: Option<((u8, u8, i32, u64), String)> = None;
    let mut saw_stream_inf = false;

    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        if let Some(attrs) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            saw_stream_inf = true;
            let mut j = i + 1;
            while j < lines.len() && (lines[j].is_empty() || lines[j].starts_with('#')) {
                j += 1;
            }
            if j < lines.len() {
                if let Ok(resolved) = base.join(lines[j])
                    && is_allowed_media_host(&resolved)
                {
                    let codecs = parse_m3u8_attr(attrs, "CODECS")
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let codec_rank: u8 = if codecs.contains("avc1") {
                        0
                    } else if codecs.is_empty() {
                        1
                    } else {
                        2
                    };
                    let (w, h) = parse_m3u8_attr(attrs, "RESOLUTION")
                        .and_then(|res| {
                            let (ws, hs) = res.split_once('x').or_else(|| res.split_once('X'))?;
                            Some((ws.parse::<u32>().ok()?, hs.parse::<u32>().ok()?))
                        })
                        .unwrap_or((720, 720));
                    let non_square_penalty: u8 = u8::from(w != h);
                    let size_distance = if w > 1280 {
                        (w as i32 - 720) + 1000
                    } else {
                        (w as i32 - 720).abs()
                    };
                    let bandwidth = parse_m3u8_attr(attrs, "BANDWIDTH")
                        .and_then(|b| b.parse::<u64>().ok())
                        .unwrap_or(0);
                    let score = (codec_rank, non_square_penalty, size_distance, bandwidth);
                    if best.as_ref().is_none_or(|(best_score, _)| score < *best_score) {
                        best = Some((score, resolved.into()));
                    }
                }
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }

    if let Some((_, url)) = best {
        return Some(url);
    }
    if !saw_stream_inf
        && (master_m3u8.contains("#EXTINF:") || master_m3u8.contains("#EXT-X-MAP:"))
        && is_allowed_media_host(&base)
    {
        return Some(base.into());
    }
    None
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HlsSegments {
    pub init: Option<String>,
    pub media: Vec<String>,
}

/// Parses an HLS media playlist for CMAF/fMP4 (`#EXT-X-MAP` + media segments) or direct `.mp4` segments.
#[allow(dead_code)]
pub(crate) fn parse_hls_cmaf_segments(media_m3u8: &str, base_url: &str) -> Option<HlsSegments> {
    let base = url::Url::parse(base_url).ok()?;
    let mut init: Option<String> = None;
    let mut media: Vec<String> = Vec::new();

    for raw_line in media_m3u8.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(attrs) = line.strip_prefix("#EXT-X-MAP:") {
            if let Some(uri) = parse_m3u8_attr(attrs, "URI")
                && let Ok(resolved) = base.join(uri)
                && is_allowed_media_host(&resolved)
            {
                init = Some(resolved.into());
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if media.len() >= MAX_HLS_SEGMENTS {
            break;
        }
        if let Ok(resolved) = base.join(line)
            && is_allowed_media_host(&resolved)
        {
            media.push(resolved.into());
        }
    }

    if media.is_empty() {
        return None;
    }
    let direct_mp4 = media.iter().all(|u| {
        let lower = u.to_ascii_lowercase();
        lower.contains(".mp4") || lower.contains(".m4s") || lower.contains(".m4v")
    });
    if init.is_none() && !direct_mp4 {
        return None;
    }
    Some(HlsSegments { init, media })
}

#[cfg(any(test, all(windows, any(feature = "online", feature = "online_sources"))))]
fn looks_like_mp4(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && matches!(&bytes[4..8], b"ftyp" | b"styp" | b"moov")
}

/// Prunes cached `.mp4` files by mtime (oldest first) so the directory stays within
/// `max_files` and `max_bytes`. Also removes stale `.tmp` files.
#[cfg(any(test, all(windows, any(feature = "online", feature = "online_sources"))))]
#[allow(dead_code)]
pub(crate) fn prune_cache_dir(dir: &Path, max_files: usize, max_bytes: u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total_bytes: u64 = 0;

    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if ext == "tmp" {
            if now
                .duration_since(modified)
                .unwrap_or_default()
                .as_secs()
                >= 60
            {
                let _ = fs::remove_file(&path);
            }
            continue;
        }
        if ext != "mp4" {
            continue;
        }
        let len = meta.len();
        total_bytes = total_bytes.saturating_add(len);
        files.push((path, len, modified));
    }

    if files.len() <= max_files && total_bytes <= max_bytes {
        return;
    }
    files.sort_by_key(|(_, _, modified)| *modified);
    let mut remaining_count = files.len();
    for (path, len, _) in files {
        if remaining_count <= max_files && total_bytes <= max_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            remaining_count = remaining_count.saturating_sub(1);
            total_bytes = total_bytes.saturating_sub(len);
        }
    }
}

#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
async fn fetch_bytes_capped(
    client: &zed_reqwest::Client,
    url_str: &str,
    max_bytes: usize,
) -> Option<Vec<u8>> {
    let parsed = url::Url::parse(url_str).ok()?;
    if !is_allowed_media_host(&parsed) {
        return None;
    }
    let mut resp = client.get(parsed).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    if resp
        .content_length()
        .is_some_and(|len| len > max_bytes as u64)
    {
        return None;
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.ok()? {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return None;
        }
        buf.extend_from_slice(&chunk);
    }
    Some(buf)
}

#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
async fn fetch_online_motion_mp4(artist: &str, album: &str, title: &str) -> Option<Vec<u8>> {
    let client = &*DYNAMIC_COVER_HTTP;
    let query_term = if !album.trim().is_empty() {
        format!("{} {}", artist.trim(), album.trim())
    } else {
        format!("{} {}", artist.trim(), title.trim())
    };
    let query_term = query_term.trim();
    if query_term.is_empty() {
        return None;
    }
    let entity = if !album.trim().is_empty() {
        "album"
    } else {
        "song"
    };
    let search_url = url::Url::parse_with_params(
        "https://itunes.apple.com/search",
        &[("term", query_term), ("entity", entity), ("limit", "5")],
    )
    .ok()?;
    let search_bytes = fetch_bytes_capped(client, search_url.as_str(), MAX_PLAYLIST_BYTES).await?;
    let search_json: serde_json::Value = serde_json::from_slice(&search_bytes).ok()?;
    let results = search_json.get("results")?.as_array()?;

    let want_artist = normalize_token(artist);
    let want_album = normalize_token(album);
    let mut best_album_url: Option<String> = None;
    let mut best_rank: u8 = u8::MAX;
    for item in results {
        let Some(view_url) = item.get("collectionViewUrl").and_then(|v| v.as_str()) else {
            continue;
        };
        let item_artist = item
            .get("artistName")
            .and_then(|v| v.as_str())
            .map(normalize_token)
            .unwrap_or_default();
        let item_album = item
            .get("collectionName")
            .and_then(|v| v.as_str())
            .map(normalize_token)
            .unwrap_or_default();
        let artist_match = !want_artist.is_empty()
            && (item_artist == want_artist
                || item_artist.contains(&want_artist)
                || want_artist.contains(&item_artist));
        let album_match = !want_album.is_empty()
            && (item_album == want_album
                || item_album.contains(&want_album)
                || want_album.contains(&item_album));
        let rank = match (artist_match, album_match) {
            (true, true) => 0,
            (true, false) => 1,
            (false, true) => 2,
            (false, false) => 3,
        };
        if rank < best_rank {
            best_rank = rank;
            best_album_url = Some(view_url.to_owned());
            if rank == 0 {
                break;
            }
        }
    }
    // Avoid picking a totally unrelated album when both artist and album were supplied.
    if !want_artist.is_empty() && !want_album.is_empty() && best_rank > 2 {
        return None;
    }
    let album_page_url = best_album_url?;

    let html_bytes = fetch_bytes_capped(client, &album_page_url, MAX_HTML_BYTES).await?;
    let html = String::from_utf8_lossy(&html_bytes);
    let media_url = extract_motion_video_url(&html)?;

    let lower = media_url.to_ascii_lowercase();
    if lower.contains(".mp4") && !lower.contains(".m3u8") {
        let data = fetch_bytes_capped(client, &media_url, MAX_DOWNLOAD_BYTES).await?;
        return looks_like_mp4(&data).then_some(data);
    }

    let master_bytes = fetch_bytes_capped(client, &media_url, MAX_PLAYLIST_BYTES).await?;
    let master_text = String::from_utf8_lossy(&master_bytes);
    let variant_url = select_hls_variant_url(&master_text, &media_url)?;

    let media_playlist_text = if variant_url == media_url {
        master_text.into_owned()
    } else {
        let bytes = fetch_bytes_capped(client, &variant_url, MAX_PLAYLIST_BYTES).await?;
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let segments = parse_hls_cmaf_segments(&media_playlist_text, &variant_url)?;

    let mut out = Vec::new();
    if let Some(init_url) = &segments.init {
        let init_bytes = fetch_bytes_capped(client, init_url, MAX_DOWNLOAD_BYTES).await?;
        if init_bytes.len() > MAX_DOWNLOAD_BYTES {
            return None;
        }
        out.extend_from_slice(&init_bytes);
    }
    for seg_url in &segments.media {
        let remaining = MAX_DOWNLOAD_BYTES.saturating_sub(out.len());
        if remaining == 0 {
            return None;
        }
        let seg_bytes = fetch_bytes_capped(client, seg_url, remaining).await?;
        if out.len().saturating_add(seg_bytes.len()) > MAX_DOWNLOAD_BYTES {
            return None;
        }
        out.extend_from_slice(&seg_bytes);
    }
    looks_like_mp4(&out).then_some(out)
}

#[cfg(windows)]
fn negative_cache_contains(key: &str) -> bool {
    use meliora_core::sync::RecoveredMutex;
    NEGATIVE_CACHE.lock_recovered().contains(key)
}

#[cfg(windows)]
fn negative_cache_insert(key: String) {
    use meliora_core::sync::RecoveredMutex;
    let mut cache = NEGATIVE_CACHE.lock_recovered();
    if cache.len() >= NEGATIVE_CACHE_CAP {
        cache.clear();
    }
    cache.insert(key);
}

#[cfg(windows)]
async fn resolve_dynamic_cover_path(
    track_path: Option<PathBuf>,
    artist: String,
    album: String,
    title: String,
) -> Option<PathBuf> {
    // 1. Local sidecar video beside the active file.
    if let Some(local_path) = track_path {
        let sidecar = meliora_core::RUNTIME
            .spawn_blocking(move || find_local_sidecar_video(&local_path))
            .await
            .ok()
            .flatten();
        if sidecar.is_some() {
            return sidecar;
        }
    }

    // 2. Cached or fetched online animated artwork.
    let key = cache_key_for_track(&artist, &album, &title)?;
    if negative_cache_contains(&key) {
        return None;
    }

    let cache_dir = meliora_core::paths::data_dir()
        .join("cache")
        .join("dynamic_covers");
    let dest = cache_dir.join(format!("{key}.mp4"));

    let cached_hit = {
        let dest_check = dest.clone();
        meliora_core::RUNTIME
            .spawn_blocking(move || {
                fs::metadata(&dest_check)
                    .ok()
                    .filter(|m| m.is_file() && m.len() > 0)
                    .map(|_| dest_check)
            })
            .await
            .ok()
            .flatten()
    };
    if cached_hit.is_some() {
        return cached_hit;
    }

    #[cfg(any(feature = "online", feature = "online_sources"))]
    {
        let fetched = tokio::time::timeout(
            NETWORK_TIMEOUT,
            fetch_online_motion_mp4(&artist, &album, &title),
        )
        .await
        .ok()
        .flatten();
        if let Some(bytes) = fetched {
            let save_key = key.clone();
            let saved = meliora_core::RUNTIME
                .spawn_blocking(move || {
                    fs::create_dir_all(&cache_dir).ok()?;
                    let tmp = cache_dir.join(format!("{save_key}.mp4.tmp"));
                    fs::write(&tmp, &bytes).ok()?;
                    if fs::rename(&tmp, &dest).is_err() {
                        let _ = fs::remove_file(&dest);
                        if fs::rename(&tmp, &dest).is_err() {
                            let _ = fs::remove_file(&tmp);
                            return None;
                        }
                    }
                    prune_cache_dir(&cache_dir, MAX_CACHE_FILES, MAX_CACHE_BYTES);
                    Some(dest)
                })
                .await
                .ok()
                .flatten();
            if saved.is_some() {
                return saved;
            }
        }
        negative_cache_insert(key);
        None
    }
    #[cfg(not(any(feature = "online", feature = "online_sources")))]
    {
        negative_cache_insert(key);
        None
    }
}

#[cfg(windows)]
#[derive(Clone, Debug, PartialEq, Eq)]
struct TrackQuery {
    epoch: u64,
    path: Option<PathBuf>,
    title: String,
    artist: String,
    album: String,
}

#[cfg(windows)]
#[derive(Default)]
pub(super) struct DynamicCoverController {
    query: Option<TrackQuery>,
    resolved_path: Option<PathBuf>,
    resolve_done: bool,
    resolve_task: Option<Task<()>>,
    resolve_generation: u64,
    worker: Option<Worker>,
    wake_task: Option<Task<()>>,
    worker_generation: u64,
    frame: Option<Arc<RenderImage>>,
    resume_ms: u64,
    failed: bool,
}

#[cfg(windows)]
impl DynamicCoverController {
    /// Suspends active decoding and releases any retained GPU frame via `cx.defer`.
    /// Preserves the resolved path so reopening or finishing a brief transition resumes cleanly.
    pub fn suspend(&mut self, cx: &mut App) {
        self.worker_generation = 0;
        self.wake_task = None;
        if let Some(worker) = self.worker.take() {
            self.resume_ms = worker.position_ms();
        }
        if let Some(old) = self.frame.take() {
            cx.defer(move |cx| cx.drop_image(old, None));
        }
    }

    /// Suspends active decoding inside a `Render` pass, dropping the GPU tile synchronously.
    pub fn suspend_with_window(&mut self, window: &mut Window, _cx: &mut App) {
        self.worker_generation = 0;
        self.wake_task = None;
        if let Some(worker) = self.worker.take() {
            self.resume_ms = worker.position_ms();
        }
        if let Some(old) = self.frame.take() {
            let _ = window.drop_image(old);
        }
    }

    /// Full teardown on `ImmersiveView::deactivate()`: stops decoding, cancels any
    /// in-flight network/sidecar lookup, and drops the retained GPU tile.
    pub fn reset(&mut self, cx: &mut App) {
        self.suspend(cx);
        self.resolve_task = None;
        self.resolve_generation = self.resolve_generation.wrapping_add(1);
        self.query = None;
        self.resolved_path = None;
        self.resolve_done = false;
        self.resume_ms = 0;
        self.failed = false;
    }

    fn retire_if_terminal(&mut self, generation: u64, cx: &mut App) {
        if generation != self.worker_generation {
            return;
        }
        if let Some(status) = self.worker.as_ref().and_then(Worker::terminal_status) {
            if let Some(worker) = self.worker.take() {
                self.resume_ms = worker.position_ms();
            }
            self.wake_task = None;
            if matches!(status, Status::Failed(_)) {
                self.failed = true;
            }
            if let Some(old) = self.frame.take() {
                cx.defer(move |cx| cx.drop_image(old, None));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        epoch: u64,
        track_path: Option<PathBuf>,
        title: &str,
        artist: &str,
        album: &str,
        window: &mut Window,
        cx: &mut Context<ImmersiveView>,
    ) -> Option<Arc<RenderImage>> {
        let hwnd = HasWindowHandle::window_handle(window)
            .ok()
            .and_then(|h| match h.as_raw() {
                RawWindowHandle::Win32(w) => Some(w.hwnd.get() as usize),
                _ => None,
            });
        let Some(hwnd) = hwnd.filter(|&h| video_worker::visible(h)) else {
            self.suspend_with_window(window, cx);
            return None;
        };

        let next_query = TrackQuery {
            epoch,
            path: track_path,
            title: title.to_owned(),
            artist: artist.to_owned(),
            album: album.to_owned(),
        };
        let same_epoch = self.query.as_ref().is_some_and(|q| q.epoch == epoch);
        if !same_epoch {
            self.suspend_with_window(window, cx);
            self.resolve_task = None;
            self.resolve_generation = self.resolve_generation.wrapping_add(1);
            self.resolved_path = None;
            self.resolve_done = false;
            self.resume_ms = 0;
            self.failed = false;
            self.query = Some(next_query.clone());
        } else if self.resolved_path.is_none() && self.query.as_ref() != Some(&next_query) {
            // Metadata (artist/album) arrived after Frame 0; re-trigger resolution cleanly.
            self.resolve_task = None;
            self.resolve_generation = self.resolve_generation.wrapping_add(1);
            self.resolve_done = false;
            self.query = Some(next_query.clone());
        }

        if !self.resolve_done && self.resolve_task.is_none() {
            let generation = self.resolve_generation;
            let q = next_query;
            self.resolve_task = Some(cx.spawn(async move |weak, cx| {
                let job = meliora_core::RUNTIME.spawn(async move {
                    resolve_dynamic_cover_path(q.path, q.artist, q.album, q.title).await
                });
                struct AbortOnDrop(tokio::task::AbortHandle);
                impl Drop for AbortOnDrop {
                    fn drop(&mut self) {
                        self.0.abort();
                    }
                }
                let _abort = AbortOnDrop(job.abort_handle());
                let resolved = job.await.ok().flatten();
                let _ = weak.update(cx, |this, cx| {
                    if this.dynamic_cover.resolve_generation != generation {
                        return;
                    }
                    this.dynamic_cover.resolve_task = None;
                    this.dynamic_cover.resolve_done = true;
                    this.dynamic_cover.resolved_path = resolved;
                    if this.dynamic_cover.resolved_path.is_some() {
                        cx.notify();
                    }
                });
            }));
        }

        if let Some(worker) = &self.worker {
            let (status, frame) = worker.take();
            self.resume_ms = worker.position_ms();
            if matches!(status, Status::Failed(_) | Status::Suspended) {
                self.worker = None;
                self.wake_task = None;
                if matches!(status, Status::Failed(_)) {
                    self.failed = true;
                }
                if let Some(old) = self.frame.take() {
                    let _ = window.drop_image(old);
                }
            }
            if let Some(frame) = frame
                && let Some(old) = self.frame.replace(frame)
            {
                let _ = window.drop_image(old);
            }
        }

        if self.worker.is_none() && !self.failed {
            if let Some(path) = self.resolved_path.clone() {
                match Worker::start_loop(path, Clock::new(self.resume_ms, true, 0, Instant::now()), hwnd) {
                    Ok((worker, mut rx)) => {
                        self.worker = Some(worker);
                        self.worker_generation = WORKER_GENERATION.fetch_add(1, Ordering::Relaxed);
                        let generation = self.worker_generation;
                        self.wake_task = Some(cx.spawn(async move |weak, cx| {
                            while rx.next().await.is_some() {
                                if weak
                                    .update(cx, |this, cx| {
                                        this.dynamic_cover.retire_if_terminal(generation, cx);
                                        cx.notify();
                                    })
                                    .is_err()
                                {
                                    break;
                                }
                            }
                        }));
                    }
                    Err(_) => {
                        // Silent fallback to static artwork.
                        self.failed = true;
                    }
                }
            }
        }

        self.frame.clone()
    }
}

#[cfg(not(windows))]
#[derive(Default)]
pub(super) struct DynamicCoverController;

#[cfg(not(windows))]
impl DynamicCoverController {
    pub fn suspend(&mut self, _cx: &mut App) {}
    pub fn suspend_with_window(&mut self, _window: &mut Window, _cx: &mut App) {}
    pub fn reset(&mut self, _cx: &mut App) {}
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        _epoch: u64,
        _track_path: Option<PathBuf>,
        _title: &str,
        _artist: &str,
        _album: &str,
        _window: &mut Window,
        _cx: &mut Context<ImmersiveView>,
    ) -> Option<Arc<RenderImage>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_discovery_prefers_track_stem_then_standard_names() {
        let dir = std::env::temp_dir().join(format!(
            "listenfree_dyn_cover_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let track = dir.join("01 - Midnight.flac");
        fs::write(&track, b"audio").unwrap();

        // No sidecar yet.
        assert_eq!(find_local_sidecar_video(&track), None);

        // folder.mp4 found.
        let folder_mp4 = dir.join("folder.mp4");
        fs::write(&folder_mp4, b"0000ftypmp42").unwrap();
        assert_eq!(find_local_sidecar_video(&track), Some(folder_mp4.clone()));

        // cover.mp4 outranks folder.mp4.
        let cover_mp4 = dir.join("Cover.MP4");
        fs::write(&cover_mp4, b"0000ftypmp42").unwrap();
        assert_eq!(find_local_sidecar_video(&track), Some(cover_mp4.clone()));

        // Exact track stem outranks cover.mp4.
        let stem_mp4 = dir.join("01 - Midnight.mp4");
        fs::write(&stem_mp4, b"0000ftypmp42").unwrap();
        assert_eq!(find_local_sidecar_video(&track), Some(stem_mp4));

        // Remote HTTP track path never touches local filesystem.
        assert_eq!(
            find_local_sidecar_video(Path::new("https://example.invalid/stream.mp3")),
            None
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cache_key_normalizes_whitespace_and_case() {
        let a = cache_key_for_track("  Taylor  Swift ", "1989 (Deluxe)", "Style").unwrap();
        let b = cache_key_for_track("taylor swift", "  1989 (deluxe)  ", "Blank Space").unwrap();
        assert_eq!(a, b);
        assert_eq!(a.len(), 32);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
        // Falls back to artist + title when album is empty.
        assert!(cache_key_for_track("Artist", "", "Single Track").is_some());
        // Empty metadata yields None.
        assert!(cache_key_for_track("", "", "").is_none());
        assert!(cache_key_for_track("", "", "Ambiguous Title Only").is_none());
    }

    #[test]
    fn extracts_editorial_video_and_selects_avc_cmaf_hls_segments() {
        let html = r#"
        <script id="serialized-server-data" type="application/json">
        {"editorialVideo":{"motionDetailSquare":{"video":"https:\/\/mvod.itunes.apple.com\/itunes-assets\/HLSVideo126\/v4\/aa\/bb\/cc\/master.m3u8"}}}
        </script>
        "#;
        let master_url = extract_motion_video_url(html).unwrap();
        assert_eq!(
            master_url,
            "https://mvod.itunes.apple.com/itunes-assets/HLSVideo126/v4/aa/bb/cc/master.m3u8"
        );

        let master_m3u8 = "\
#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=3500000,RESOLUTION=1080x1080,CODECS=\"hvc1.1.6.L120.90\"
hevc_1080.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=2100000,RESOLUTION=720x720,CODECS=\"avc1.640028\"
avc_720.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=384x384,CODECS=\"avc1.64001f\"
avc_384.m3u8
";
        let variant = select_hls_variant_url(master_m3u8, &master_url).unwrap();
        assert_eq!(
            variant,
            "https://mvod.itunes.apple.com/itunes-assets/HLSVideo126/v4/aa/bb/cc/avc_720.m3u8"
        );

        let media_m3u8 = "\
#EXTM3U
#EXT-X-VERSION:7
#EXT-X-MAP:URI=\"init_720.mp4\"
#EXTINF:4.000,
seg_000.m4s
#EXTINF:4.000,
seg_001.m4s
#EXT-X-ENDLIST
";
        let segments = parse_hls_cmaf_segments(media_m3u8, &variant).unwrap();
        assert_eq!(
            segments.init.as_deref(),
            Some("https://mvod.itunes.apple.com/itunes-assets/HLSVideo126/v4/aa/bb/cc/init_720.mp4")
        );
        assert_eq!(
            segments.media,
            vec![
                "https://mvod.itunes.apple.com/itunes-assets/HLSVideo126/v4/aa/bb/cc/seg_000.m4s",
                "https://mvod.itunes.apple.com/itunes-assets/HLSVideo126/v4/aa/bb/cc/seg_001.m4s",
            ]
        );
    }

    #[test]
    fn rejects_non_apple_or_insecure_motion_urls() {
        let untrusted = r#"{"motionDetailSquare":{"video":"https://evil.example.com/cover.mp4"}}"#;
        assert_eq!(extract_motion_video_url(untrusted), None);
        let insecure = r#"{"motionDetailSquare":{"video":"http://mvod.itunes.apple.com/cover.mp4"}}"#;
        assert_eq!(extract_motion_video_url(insecure), None);
    }
}
