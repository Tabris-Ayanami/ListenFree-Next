//! Real Dynamic Cover (animated album artwork) controller for Now Playing on Windows.
//!
//! Resolution order (strictly non-blocking, fail-closed, silent fallback to static artwork):
//! 1. Local sidecar video beside the active track (`<stem>.mp4`, `cover.mp4`, `artwork.mp4`,
//!    `folder.mp4`, `animated_cover.mp4`).
//! 2. Online animated artwork via Apple Music public catalog (`itunes.apple.com` album + song
//!    fallback -> Apple Music album page with geo-storefront redirect recovery ->
//!    `editorialVideo` `motionDetailSquare` / `motionSquareVideo1x1` HLS/CMAF with
//!    `#EXT-X-BYTERANGE` support or direct `.mp4`), bounded to <= 12 MiB and 25 s total budget,
//!    stored in a bounded local disk cache (`<data_dir>/cache/dynamic_covers/`, max 32 files /
//!    80 MiB LRU).
//!
//! Decoding reuses `video_worker::Worker::start_loop` (native Windows Media Foundation silent
//! hardware video decode, zero FFmpeg dependency). GPU `RenderImage` tiles are explicitly
//! dropped on frame replacement, track switch, transition, setting toggle, or window hide.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

#[cfg(any(test, all(windows, any(feature = "online", feature = "online_sources"))))]
use std::time::SystemTime;

#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
use std::time::Duration;

#[cfg(windows)]
use std::sync::{LazyLock, Mutex};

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
const MAX_HTML_BYTES: usize = 4 * 1024 * 1024;
#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
const MAX_PLAYLIST_BYTES: usize = 256 * 1024;
const MAX_HLS_SEGMENTS: usize = 24;
#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
const REQUEST_TIMEOUT: Duration = Duration::from_secs(12);
#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
const TOTAL_FETCH_TIMEOUT: Duration = Duration::from_secs(25);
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
        .connect_timeout(Duration::from_secs(6))
        .timeout(REQUEST_TIMEOUT)
        .pool_max_idle_per_host(2)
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
/// Always incorporates `title` so generic or compilation album tags (e.g. "Pop (Explicit)")
/// never collide in disk cache or negative cache.
#[allow(dead_code)]
pub(crate) fn cache_key_for_track(artist: &str, album: &str, title: &str) -> Option<String> {
    let a = normalize_token(artist);
    let b = normalize_token(album);
    let t = normalize_token(title);
    if (a.is_empty() && b.is_empty()) || (b.is_empty() && t.is_empty()) {
        return None;
    }
    let seed = format!("{a}|{b}|{t}");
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

/// Parses an exact attribute key from a comma-separated HLS attribute list,
/// respecting quoted strings so e.g. `"BANDWIDTH"` never falsely matches `"AVERAGE-BANDWIDTH"`.
#[allow(dead_code)]
pub(crate) fn parse_m3u8_attr<'a>(attrs: &'a str, key: &str) -> Option<&'a str> {
    let mut rest = attrs;
    while !rest.is_empty() {
        rest = rest.trim_start_matches(|c: char| c == ',' || c.is_ascii_whitespace());
        if rest.is_empty() {
            break;
        }
        let eq = rest.find('=')?;
        let name = rest[..eq].trim();
        let after_eq = &rest[eq + 1..];
        let (val, next) = if let Some(quoted) = after_eq.strip_prefix('"') {
            let end_quote = quoted.find('"')?;
            (&quoted[..end_quote], &quoted[end_quote + 1..])
        } else {
            match after_eq.find(',') {
                Some(comma) => (after_eq[..comma].trim(), &after_eq[comma + 1..]),
                None => (after_eq.trim(), ""),
            }
        };
        if name == key {
            return Some(val);
        }
        rest = next;
    }
    None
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ByteRange {
    pub start: u64,
    pub len: u64,
}

impl ByteRange {
    #[allow(dead_code)]
    pub fn end_inclusive(self) -> Option<u64> {
        self.len.checked_sub(1).and_then(|d| self.start.checked_add(d))
    }

    #[allow(dead_code)]
    pub fn end_exclusive(self) -> Option<u64> {
        self.start.checked_add(self.len)
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HlsSegment {
    pub url: String,
    pub byte_range: Option<ByteRange>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HlsSegments {
    pub init: Option<HlsSegment>,
    pub media: Vec<HlsSegment>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HlsFetchOp {
    pub url: String,
    pub byte_range: Option<ByteRange>,
}

fn parse_byte_range(spec: &str, prev_end: Option<u64>) -> Option<ByteRange> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (len_s, start) = match trimmed.split_once('@') {
        Some((l, off)) => (l.trim(), off.trim().parse::<u64>().ok()?),
        None => (trimmed, prev_end.unwrap_or(0)),
    };
    let len = len_s.parse::<u64>().ok().filter(|&n| n > 0)?;
    start.checked_add(len)?;
    Some(ByteRange { start, len })
}

/// Parses an HLS media playlist for CMAF/fMP4 (`#EXT-X-MAP` + `#EXT-X-BYTERANGE` + media segments)
/// or direct `.mp4` segments.
#[allow(dead_code)]
pub(crate) fn parse_hls_cmaf_segments(media_m3u8: &str, base_url: &str) -> Option<HlsSegments> {
    let base = url::Url::parse(base_url).ok()?;
    let mut init: Option<HlsSegment> = None;
    let mut media: Vec<HlsSegment> = Vec::new();
    let mut pending_byterange: Option<ByteRange> = None;
    let mut prev_media_end: Option<u64> = None;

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
                let byte_range = parse_m3u8_attr(attrs, "BYTERANGE")
                    .and_then(|spec| parse_byte_range(spec, Some(0)));
                init = Some(HlsSegment {
                    url: resolved.into(),
                    byte_range,
                });
            }
            continue;
        }
        if let Some(spec) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            pending_byterange = parse_byte_range(spec, prev_media_end);
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if media.len() >= MAX_HLS_SEGMENTS {
            break;
        }
        let byte_range = pending_byterange.take();
        if let Some(br) = byte_range {
            prev_media_end = br.end_exclusive();
        }
        if let Ok(resolved) = base.join(line)
            && is_allowed_media_host(&resolved)
        {
            media.push(HlsSegment {
                url: resolved.into(),
                byte_range,
            });
        }
    }

    if media.is_empty() {
        return None;
    }
    let direct_mp4 = media.iter().all(|s| {
        let lower = s.url.to_ascii_lowercase();
        lower.contains(".mp4") || lower.contains(".m4s") || lower.contains(".m4v")
    });
    if init.is_none() && !direct_mp4 {
        return None;
    }
    Some(HlsSegments { init, media })
}

/// Plans optimal HTTP fetches for parsed HLS/CMAF segments:
/// - When `init` (if present) and all `media` entries share the exact same `.mp4` URI
///   (Apple Music's standard single-file CMAF `.mp4`), downloads that `.mp4` URL **ONCE**.
/// - Otherwise emits per-segment fetches, coalescing contiguous `#EXT-X-BYTERANGE` slices
///   on the same URI into a single `Range` request.
#[allow(dead_code)]
pub(crate) fn plan_hls_fetches(segments: &HlsSegments) -> Vec<HlsFetchOp> {
    if segments.media.is_empty() {
        return Vec::new();
    }
    let first_uri = segments
        .init
        .as_ref()
        .map_or(segments.media[0].url.as_str(), |s| s.url.as_str());
    let all_same_uri = segments
        .init
        .as_ref()
        .is_none_or(|s| s.url == first_uri)
        && segments.media.iter().all(|s| s.url == first_uri);
    if all_same_uri && first_uri.to_ascii_lowercase().contains(".mp4") {
        return vec![HlsFetchOp {
            url: first_uri.to_owned(),
            byte_range: None,
        }];
    }

    let mut ops: Vec<HlsFetchOp> = Vec::with_capacity(segments.media.len() + 1);
    for seg in segments.init.iter().chain(segments.media.iter()) {
        if let Some(last) = ops.last_mut()
            && last.url == seg.url
            && let (Some(prev_r), Some(next_r)) = (last.byte_range, seg.byte_range)
            && prev_r.end_exclusive() == Some(next_r.start)
            && let Some(merged_len) = prev_r.len.checked_add(next_r.len)
        {
            last.byte_range = Some(ByteRange {
                start: prev_r.start,
                len: merged_len,
            });
            continue;
        }
        ops.push(HlsFetchOp {
            url: seg.url.clone(),
            byte_range: seg.byte_range,
        });
    }
    ops
}

/// Detects Apple Music geo-storefront 302 redirects (e.g. `music.apple.com/us/album/<slug>/<id>`
/// redirecting to `music.apple.com/cn` and dropping `/album/<id>`), and builds the rewritten
/// storefront album URL `https://music.apple.com/<storefront>/album/<id>`.
#[allow(dead_code)]
pub(crate) fn rewrite_storefront_redirect(
    requested_url: &str,
    final_url: &str,
    collection_id: Option<u64>,
) -> Option<String> {
    let req = url::Url::parse(requested_url).ok()?;
    let fin = url::Url::parse(final_url).ok()?;
    if fin.scheme() != "https" || fin.host_str() != Some("music.apple.com") {
        return None;
    }
    let req_path = req.path();
    let fin_path = fin.path();
    if !req_path.contains("/album/") || fin_path.contains("/album/") {
        return None;
    }
    let storefront = fin
        .path_segments()?
        .find(|s| !s.is_empty())?
        .to_ascii_lowercase();
    if !(2..=5).contains(&storefront.len())
        || !storefront
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b == b'-')
    {
        return None;
    }
    let id = collection_id
        .filter(|&id| id > 0)
        .map(|id| id.to_string())
        .or_else(|| {
            let last = req.path_segments()?.rfind(|s| !s.is_empty())?;
            let digits = last.strip_prefix("id").unwrap_or(last);
            (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
                .then(|| digits.to_owned())
        })?;
    let rewritten = format!("https://music.apple.com/{storefront}/album/{id}");
    if requested_url.starts_with(&rewritten) {
        return None;
    }
    Some(rewritten)
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AlbumCandidate {
    pub collection_id: Option<u64>,
    pub view_url: String,
}

fn strip_parenthetical(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth = 0u32;
    for ch in raw.chars() {
        match ch {
            '(' | '[' | '（' | '【' => depth = depth.saturating_add(1),
            ')' | ']' | '）' | '】' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    normalize_token(&out)
}

fn token_overlap_ratio(a: &str, b: &str) -> f32 {
    let a_set: HashSet<&str> = a.split_whitespace().collect();
    let b_set: HashSet<&str> = b.split_whitespace().collect();
    if a_set.is_empty() || b_set.is_empty() {
        return 0.0;
    }
    let shared = a_set.intersection(&b_set).count();
    (2 * shared) as f32 / (a_set.len() + b_set.len()) as f32
}

fn is_generic_compilation_album(album_lower: &str) -> bool {
    const GENERIC_HINTS: [&str; 12] = [
        "now that's what i call",
        "greatest hits",
        "best of",
        "top 40",
        "pop hits",
        "workout",
        "party hits",
        "compilation",
        "pop (explicit)",
        "various artists",
        "essential ",
        "hits of ",
    ];
    GENERIC_HINTS.iter().any(|hint| album_lower.contains(hint))
}

/// Ranks `itunes.apple.com/search?entity=album` results, returning only strong album matches
/// (up to 2 distinct `collectionId`s).
#[allow(dead_code)]
pub(crate) fn rank_album_candidates(
    results: &[serde_json::Value],
    artist: &str,
    album: &str,
) -> Vec<AlbumCandidate> {
    let want_artist = normalize_token(artist);
    let want_album = normalize_token(album);
    if want_album.is_empty() {
        return Vec::new();
    }
    let want_album_base = strip_parenthetical(album);
    let mut scored: Vec<(i32, AlbumCandidate)> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();

    for item in results {
        let Some(view_url) = item.get("collectionViewUrl").and_then(|v| v.as_str()) else {
            continue;
        };
        let collection_id = item.get("collectionId").and_then(|v| v.as_u64());
        let item_artist = item
            .get("artistName")
            .and_then(|v| v.as_str())
            .map(normalize_token)
            .unwrap_or_default();
        let item_album_raw = item
            .get("collectionName")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let item_album = normalize_token(item_album_raw);
        let item_album_base = strip_parenthetical(item_album_raw);

        let artist_score = if want_artist.is_empty() {
            20
        } else if item_artist == want_artist {
            80
        } else if !item_artist.is_empty()
            && (item_artist.contains(&want_artist) || want_artist.contains(&item_artist))
        {
            50
        } else if token_overlap_ratio(&want_artist, &item_artist) >= 0.5 {
            30
        } else {
            continue;
        };

        let album_score = if item_album == want_album {
            100
        } else if !want_album_base.is_empty() && item_album_base == want_album_base {
            85
        } else if !item_album.is_empty()
            && (item_album.contains(&want_album) || want_album.contains(&item_album))
        {
            60
        } else {
            continue;
        };

        let dedup = collection_id
            .map(|id| id.to_string())
            .unwrap_or_else(|| view_url.to_owned());
        if !seen_ids.insert(dedup) {
            continue;
        }
        let penalty = if is_generic_compilation_album(&item_album) && !is_generic_compilation_album(&want_album) {
            -25
        } else {
            0
        };
        scored.push((
            artist_score + album_score + penalty,
            AlbumCandidate {
                collection_id,
                view_url: view_url.to_owned(),
            },
        ));
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored.into_iter().take(2).map(|(_, c)| c).collect()
}

/// Ranks `itunes.apple.com/search?entity=song` results for fallback when the track's album tag
/// is missing, generic/compilation (e.g. `"Pop (Explicit)"`), or has no motion artwork.
/// Scores exact title+artist match, penalizes remix/live/acoustic/karaoke/instrumental unless
/// present in `title`, and returns up to top 3 distinct `collectionId` candidates.
#[allow(dead_code)]
pub(crate) fn rank_song_fallback_candidates(
    results: &[serde_json::Value],
    artist: &str,
    title: &str,
) -> Vec<AlbumCandidate> {
    const VERSION_PENALTIES: [(&str, i32); 12] = [
        ("karaoke", 90),
        ("tribute", 90),
        ("instrumental", 75),
        ("remix", 65),
        ("acoustic", 55),
        ("live", 55),
        ("cover", 75),
        ("sped up", 65),
        ("slowed", 65),
        ("lullaby", 80),
        ("mashup", 75),
        ("medley", 70),
    ];

    let want_artist = normalize_token(artist);
    let want_title = normalize_token(title);
    let want_title_base = strip_parenthetical(title);
    if want_title.is_empty() {
        return Vec::new();
    }

    let mut best_by_collection: HashMap<String, (i32, AlbumCandidate)> = HashMap::new();

    for item in results {
        let Some(view_url) = item.get("collectionViewUrl").and_then(|v| v.as_str()) else {
            continue;
        };
        let collection_id = item.get("collectionId").and_then(|v| v.as_u64());
        let item_title_raw = item
            .get("trackName")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let item_title = normalize_token(item_title_raw);
        let item_title_base = strip_parenthetical(item_title_raw);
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

        let title_score = if item_title == want_title {
            100
        } else if !want_title_base.is_empty() && item_title_base == want_title_base {
            80
        } else if !item_title.is_empty()
            && (item_title.contains(&want_title) || want_title.contains(&item_title))
        {
            50
        } else if token_overlap_ratio(&want_title_base, &item_title_base) >= 0.65 {
            35
        } else {
            continue;
        };

        let artist_score = if want_artist.is_empty() {
            20
        } else if item_artist == want_artist {
            85
        } else if !item_artist.is_empty()
            && (item_artist.contains(&want_artist) || want_artist.contains(&item_artist))
        {
            55
        } else if token_overlap_ratio(&want_artist, &item_artist) >= 0.5 {
            30
        } else {
            continue;
        };

        let mut penalty = 0i32;
        for (kw, cost) in VERSION_PENALTIES {
            let in_wanted = want_title.contains(kw);
            if !in_wanted && (item_title.contains(kw) || item_album.contains(kw)) {
                penalty += cost;
            }
        }
        if is_generic_compilation_album(&item_album) {
            penalty += 30;
        }
        // Prefer full albums over bare "- Single" releases when studio albums exist,
        // because Apple Music motion artwork is most commonly authored on flagship albums.
        let album_bonus = if item_album.ends_with("- single") || item_album.ends_with("(single)") {
            0
        } else if !item_album.is_empty() {
            12
        } else {
            0
        };

        let total = title_score + artist_score + album_bonus - penalty;
        if total < 60 {
            continue;
        }

        let key = collection_id
            .map(|id| id.to_string())
            .unwrap_or_else(|| view_url.to_owned());
        let candidate = AlbumCandidate {
            collection_id,
            view_url: view_url.to_owned(),
        };
        match best_by_collection.get(&key) {
            Some((prev, _)) if *prev >= total => {}
            _ => {
                best_by_collection.insert(key, (total, candidate));
            }
        }
    }

    let mut ranked: Vec<(i32, AlbumCandidate)> = best_by_collection.into_values().collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.view_url.cmp(&b.1.view_url)));
    ranked.into_iter().take(3).map(|(_, c)| c).collect()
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
#[derive(Debug, Clone, Copy)]
enum FetchError {
    /// Confirmed absent (no catalog match, no editorialVideo on album page, unsupported asset).
    NotFound(&'static str),
    /// Transient transport/timeout/5xx/429 error — must NOT poison NEGATIVE_CACHE.
    Transient(&'static str),
}

#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
async fn fetch_bytes_capped_ex(
    client: &zed_reqwest::Client,
    url_str: &str,
    max_bytes: usize,
    byte_range: Option<ByteRange>,
) -> Result<(Vec<u8>, url::Url), FetchError> {
    let parsed = url::Url::parse(url_str).map_err(|_| FetchError::NotFound("invalid_url"))?;
    if !is_allowed_media_host(&parsed) {
        return Err(FetchError::NotFound("disallowed_host"));
    }
    let mut req = client.get(parsed);
    if let Some(range) = byte_range {
        let end = range
            .end_inclusive()
            .ok_or(FetchError::NotFound("invalid_byterange"))?;
        req = req.header("Range", format!("bytes={}-{end}", range.start));
    }
    let mut resp = req
        .send()
        .await
        .map_err(|_| FetchError::Transient("http_send_failed"))?;
    let final_url = resp.url().clone();
    if !is_allowed_media_host(&final_url) {
        return Err(FetchError::NotFound("redirected_disallowed_host"));
    }
    let status = resp.status();
    if !status.is_success() {
        let code = status.as_u16();
        return if code == 408 || code == 429 || code >= 500 {
            Err(FetchError::Transient("http_retryable_status"))
        } else {
            Err(FetchError::NotFound("http_client_status"))
        };
    }
    // If server ignored Range and returned 200 OK, cap the read to MAX_DOWNLOAD_BYTES so we can
    // slice out the requested byte subrange safely.
    let read_cap = if byte_range.is_some() && status.as_u16() == 200 {
        MAX_DOWNLOAD_BYTES
    } else {
        max_bytes
    };
    if resp
        .content_length()
        .is_some_and(|len| len > read_cap as u64)
    {
        return Err(FetchError::NotFound("content_length_exceeded"));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|_| FetchError::Transient("chunk_read_failed"))?
    {
        if buf.len().saturating_add(chunk.len()) > read_cap {
            return Err(FetchError::NotFound("body_size_exceeded"));
        }
        buf.extend_from_slice(&chunk);
    }
    if let Some(range) = byte_range
        && status.as_u16() == 200
    {
        let start = usize::try_from(range.start).map_err(|_| FetchError::NotFound("range_oob"))?;
        let end = usize::try_from(
            range
                .end_exclusive()
                .ok_or(FetchError::NotFound("range_oob"))?,
        )
        .map_err(|_| FetchError::NotFound("range_oob"))?;
        if end > buf.len() || (end - start) > max_bytes {
            return Err(FetchError::NotFound("range_slice_oob"));
        }
        buf = buf[start..end].to_vec();
    }
    Ok((buf, final_url))
}

#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
async fn fetch_bytes_capped(
    client: &zed_reqwest::Client,
    url_str: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, FetchError> {
    fetch_bytes_capped_ex(client, url_str, max_bytes, None)
        .await
        .map(|(buf, _)| buf)
}

#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
async fn fetch_album_motion_mp4(
    client: &zed_reqwest::Client,
    candidate: &AlbumCandidate,
) -> Result<Vec<u8>, FetchError> {
    let (mut html_bytes, final_url) =
        fetch_bytes_capped_ex(client, &candidate.view_url, MAX_HTML_BYTES, None).await?;
    if let Some(retry_url) = rewrite_storefront_redirect(
        &candidate.view_url,
        final_url.as_str(),
        candidate.collection_id,
    ) {
        tracing::debug!(
            requested = %candidate.view_url,
            redirected = %final_url,
            retry = %retry_url,
            "dynamic_cover: geo-storefront redirect dropped /album/, retrying storefront album URL"
        );
        let (retry_bytes, _) =
            fetch_bytes_capped_ex(client, &retry_url, MAX_HTML_BYTES, None).await?;
        html_bytes = retry_bytes;
    }

    let html = String::from_utf8_lossy(&html_bytes);
    let media_url = extract_motion_video_url(&html)
        .ok_or(FetchError::NotFound("no_editorial_video_in_html"))?;

    let lower = media_url.to_ascii_lowercase();
    if lower.contains(".mp4") && !lower.contains(".m3u8") {
        let data = fetch_bytes_capped(client, &media_url, MAX_DOWNLOAD_BYTES).await?;
        return looks_like_mp4(&data)
            .then_some(data)
            .ok_or(FetchError::NotFound("direct_mp4_invalid_header"));
    }

    let master_bytes = fetch_bytes_capped(client, &media_url, MAX_PLAYLIST_BYTES).await?;
    let master_text = String::from_utf8_lossy(&master_bytes);
    let variant_url = select_hls_variant_url(&master_text, &media_url)
        .ok_or(FetchError::NotFound("no_hls_variant"))?;

    let media_playlist_text = if variant_url == media_url {
        master_text.into_owned()
    } else {
        let bytes = fetch_bytes_capped(client, &variant_url, MAX_PLAYLIST_BYTES).await?;
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let segments = parse_hls_cmaf_segments(&media_playlist_text, &variant_url)
        .ok_or(FetchError::NotFound("no_hls_cmaf_segments"))?;
    let plan = plan_hls_fetches(&segments);
    if plan.is_empty() {
        return Err(FetchError::NotFound("empty_hls_fetch_plan"));
    }

    let mut out = Vec::new();
    for op in plan {
        let remaining = MAX_DOWNLOAD_BYTES.saturating_sub(out.len());
        if remaining == 0 {
            return Err(FetchError::NotFound("mp4_cap_reached"));
        }
        let (part, _) = fetch_bytes_capped_ex(client, &op.url, remaining, op.byte_range).await?;
        if out.len().saturating_add(part.len()) > MAX_DOWNLOAD_BYTES {
            return Err(FetchError::NotFound("mp4_cap_exceeded"));
        }
        out.extend_from_slice(&part);
    }
    looks_like_mp4(&out)
        .then_some(out)
        .ok_or(FetchError::NotFound("assembled_mp4_invalid_header"))
}

#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
async fn search_itunes(
    client: &zed_reqwest::Client,
    term: &str,
    entity: &str,
    limit: &str,
) -> Result<Vec<serde_json::Value>, FetchError> {
    let search_url = url::Url::parse_with_params(
        "https://itunes.apple.com/search",
        &[("term", term), ("entity", entity), ("limit", limit)],
    )
    .map_err(|_| FetchError::NotFound("invalid_search_url"))?;
    let search_bytes = fetch_bytes_capped(client, search_url.as_str(), MAX_PLAYLIST_BYTES).await?;
    let search_json: serde_json::Value = serde_json::from_slice(&search_bytes)
        .map_err(|_| FetchError::Transient("itunes_json_parse_error"))?;
    Ok(search_json
        .get("results")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default())
}

#[cfg(all(windows, any(feature = "online", feature = "online_sources")))]
async fn fetch_online_motion_mp4(
    artist: &str,
    album: &str,
    title: &str,
) -> Result<Vec<u8>, FetchError> {
    let client = &*DYNAMIC_COVER_HTTP;
    let mut tried_ids: HashSet<u64> = HashSet::new();
    let mut saw_transient = false;

    // Stage 1: strong album match when album tag is present.
    if !album.trim().is_empty() {
        let album_term = format!("{} {}", artist.trim(), album.trim());
        let album_term = album_term.trim();
        if !album_term.is_empty() {
            match search_itunes(client, album_term, "album", "8").await {
                Ok(results) => {
                    let candidates = rank_album_candidates(&results, artist, album);
                    tracing::debug!(
                        artist,
                        album,
                        candidates = candidates.len(),
                        "dynamic_cover: album search ranked candidates"
                    );
                    for cand in candidates {
                        if let Some(id) = cand.collection_id {
                            tried_ids.insert(id);
                        }
                        match fetch_album_motion_mp4(client, &cand).await {
                            Ok(bytes) => return Ok(bytes),
                            Err(FetchError::Transient(reason)) => {
                                saw_transient = true;
                                tracing::debug!(
                                    url = %cand.view_url,
                                    reason,
                                    "dynamic_cover: transient failure fetching album candidate"
                                );
                            }
                            Err(FetchError::NotFound(reason)) => {
                                tracing::debug!(
                                    url = %cand.view_url,
                                    reason,
                                    "dynamic_cover: album candidate has no motion cover"
                                );
                            }
                        }
                    }
                }
                Err(FetchError::Transient(reason)) => {
                    saw_transient = true;
                    tracing::debug!(artist, album, reason, "dynamic_cover: album search transient error");
                }
                Err(FetchError::NotFound(_)) => {}
            }
        }
    }

    // Stage 2: song fallback (handles missing, generic/compilation albums such as "Pop (Explicit)",
    // or matched album pages without motionDetailSquare).
    let song_term = format!("{} {}", artist.trim(), title.trim());
    let song_term = song_term.trim();
    if !title.trim().is_empty() && !song_term.is_empty() {
        match search_itunes(client, song_term, "song", "15").await {
            Ok(results) => {
                let candidates = rank_song_fallback_candidates(&results, artist, title);
                tracing::debug!(
                    artist,
                    title,
                    candidates = candidates.len(),
                    "dynamic_cover: song fallback ranked distinct album candidates"
                );
                for cand in candidates {
                    if let Some(id) = cand.collection_id
                        && !tried_ids.insert(id)
                    {
                        continue;
                    }
                    match fetch_album_motion_mp4(client, &cand).await {
                        Ok(bytes) => return Ok(bytes),
                        Err(FetchError::Transient(reason)) => {
                            saw_transient = true;
                            tracing::debug!(
                                url = %cand.view_url,
                                reason,
                                "dynamic_cover: transient failure fetching song-fallback candidate"
                            );
                        }
                        Err(FetchError::NotFound(reason)) => {
                            tracing::debug!(
                                url = %cand.view_url,
                                reason,
                                "dynamic_cover: song-fallback candidate has no motion cover"
                            );
                        }
                    }
                }
            }
            Err(FetchError::Transient(reason)) => {
                saw_transient = true;
                tracing::debug!(artist, title, reason, "dynamic_cover: song search transient error");
            }
            Err(FetchError::NotFound(_)) => {}
        }
    }

    if saw_transient {
        Err(FetchError::Transient("candidate_fetch_transient"))
    } else {
        Err(FetchError::NotFound("no_motion_cover_found"))
    }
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
        match tokio::time::timeout(
            TOTAL_FETCH_TIMEOUT,
            fetch_online_motion_mp4(&artist, &album, &title),
        )
        .await
        {
            Ok(Ok(bytes)) => {
                let byte_len = bytes.len();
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
                if let Some(path) = saved {
                    tracing::debug!(
                        artist,
                        album,
                        title,
                        bytes = byte_len,
                        path = %path.display(),
                        "dynamic_cover: fetched and cached online motion artwork"
                    );
                    return Some(path);
                }
                tracing::debug!(artist, album, title, "dynamic_cover: failed to persist motion cover to disk");
                None
            }
            Ok(Err(FetchError::NotFound(reason))) => {
                tracing::debug!(
                    artist,
                    album,
                    title,
                    reason,
                    "dynamic_cover: confirmed absent, recording in negative cache"
                );
                negative_cache_insert(key);
                None
            }
            Ok(Err(FetchError::Transient(reason))) => {
                tracing::debug!(
                    artist,
                    album,
                    title,
                    reason,
                    "dynamic_cover: transient failure (not cached negatively)"
                );
                None
            }
            Err(_) => {
                tracing::debug!(
                    artist,
                    album,
                    title,
                    timeout_secs = TOTAL_FETCH_TIMEOUT.as_secs(),
                    "dynamic_cover: timed out (not cached negatively)"
                );
                None
            }
        }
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
    fn cache_key_normalizes_whitespace_and_case_and_separates_compilations() {
        let a = cache_key_for_track("  Taylor  Swift ", "1989 (Deluxe)", "  Style ").unwrap();
        let b = cache_key_for_track("taylor swift", "  1989 (deluxe)  ", "style").unwrap();
        assert_eq!(a, b);
        assert_eq!(a.len(), 32);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
        // Distinct titles sharing a generic/compilation album must NEVER collide.
        let c1 = cache_key_for_track("Ed Sheeran", "Pop (Explicit)", "Shape of You").unwrap();
        let c2 = cache_key_for_track("Ed Sheeran", "Pop (Explicit)", "Perfect").unwrap();
        assert_ne!(c1, c2);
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
#EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=3000000,BANDWIDTH=3500000,RESOLUTION=1080x1080,CODECS=\"hvc1.1.6.L120.90\"
hevc_1080.m3u8
#EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=1800000,BANDWIDTH=2100000,RESOLUTION=720x720,CODECS=\"avc1.640028\"
avc_720.m3u8
#EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=800000,BANDWIDTH=900000,RESOLUTION=384x384,CODECS=\"avc1.64001f\"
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
            segments.init.as_ref().map(|s| s.url.as_str()),
            Some("https://mvod.itunes.apple.com/itunes-assets/HLSVideo126/v4/aa/bb/cc/init_720.mp4")
        );
        assert_eq!(
            segments.media.iter().map(|s| s.url.as_str()).collect::<Vec<_>>(),
            vec![
                "https://mvod.itunes.apple.com/itunes-assets/HLSVideo126/v4/aa/bb/cc/seg_000.m4s",
                "https://mvod.itunes.apple.com/itunes-assets/HLSVideo126/v4/aa/bb/cc/seg_001.m4s",
            ]
        );
    }

    #[test]
    fn single_uri_ext_x_byterange_dedups_to_one_download_and_merges_multi_uri_ranges() {
        let base = "https://mvod.itunes.apple.com/itunes-assets/HLSVideo126/v4/aa/bb/cc/avc_720.m3u8";
        let single_file_m3u8 = "\
#EXTM3U
#EXT-X-VERSION:7
#EXT-X-MAP:URI=\"motion_720.mp4\",BYTERANGE=\"740@0\"
#EXTINF:2.000,
#EXT-X-BYTERANGE:500000@800
motion_720.mp4
#EXTINF:2.000,
#EXT-X-BYTERANGE:480000
motion_720.mp4
#EXTINF:2.000,
#EXT-X-BYTERANGE:510000
motion_720.mp4
#EXT-X-ENDLIST
";
        let parsed = parse_hls_cmaf_segments(single_file_m3u8, base).unwrap();
        assert_eq!(
            parsed.init.as_ref().unwrap().byte_range,
            Some(ByteRange { start: 0, len: 740 })
        );
        assert_eq!(
            parsed.media[0].byte_range,
            Some(ByteRange { start: 800, len: 500_000 })
        );
        assert_eq!(
            parsed.media[1].byte_range,
            Some(ByteRange { start: 500_800, len: 480_000 })
        );
        assert_eq!(
            parsed.media[2].byte_range,
            Some(ByteRange { start: 980_800, len: 510_000 })
        );

        let plan = plan_hls_fetches(&parsed);
        assert_eq!(plan.len(), 1);
        assert_eq!(
            plan[0].url,
            "https://mvod.itunes.apple.com/itunes-assets/HLSVideo126/v4/aa/bb/cc/motion_720.mp4"
        );
        assert_eq!(plan[0].byte_range, None);

        // Distinct init + sliced media file: contiguous slices merge, gaps stay separate.
        let split_m3u8 = "\
#EXTM3U
#EXT-X-MAP:URI=\"init.mp4\",BYTERANGE=\"600@0\"
#EXTINF:2.000,
#EXT-X-BYTERANGE:1000@0
track.m4s
#EXTINF:2.000,
#EXT-X-BYTERANGE:1500
track.m4s
#EXTINF:2.000,
#EXT-X-BYTERANGE:1200@5000
track.m4s
";
        let split_parsed = parse_hls_cmaf_segments(split_m3u8, base).unwrap();
        let split_plan = plan_hls_fetches(&split_parsed);
        assert_eq!(split_plan.len(), 3);
        assert_eq!(split_plan[0].byte_range, Some(ByteRange { start: 0, len: 600 }));
        assert_eq!(split_plan[1].byte_range, Some(ByteRange { start: 0, len: 2500 }));
        assert_eq!(split_plan[2].byte_range, Some(ByteRange { start: 5000, len: 1200 }));
    }

    #[test]
    fn rewrites_cn_storefront_redirect_preserving_album_id() {
        let req = "https://music.apple.com/us/album/divide-deluxe/1193701079?uo=4";
        let fin = "https://music.apple.com/cn";
        assert_eq!(
            rewrite_storefront_redirect(req, fin, Some(1193701079)).as_deref(),
            Some("https://music.apple.com/cn/album/1193701079")
        );
        // Works even when collection_id is omitted and must be parsed from path.
        assert_eq!(
            rewrite_storefront_redirect(req, "https://music.apple.com/jp/", None).as_deref(),
            Some("https://music.apple.com/jp/album/1193701079")
        );
        // No rewrite when final URL already preserved /album/.
        assert_eq!(
            rewrite_storefront_redirect(req, "https://music.apple.com/cn/album/1193701079", Some(1193701079)),
            None
        );
        // Reject untrusted redirect host.
        assert_eq!(
            rewrite_storefront_redirect(req, "https://evil.example.com/cn", Some(1193701079)),
            None
        );
    }

    #[test]
    fn song_fallback_ranks_studio_album_over_remix_live_karaoke_and_compilations() {
        let results = vec![
            serde_json::json!({
                "trackName": "Shape of You (Karaoke Version)",
                "artistName": "Ed Sheeran",
                "collectionName": "Karaoke Hits",
                "collectionId": 1001,
                "collectionViewUrl": "https://music.apple.com/us/album/karaoke/1001"
            }),
            serde_json::json!({
                "trackName": "Shape of You (Major Lazer Remix)",
                "artistName": "Ed Sheeran",
                "collectionName": "Shape of You Remixes",
                "collectionId": 1002,
                "collectionViewUrl": "https://music.apple.com/us/album/remixes/1002"
            }),
            serde_json::json!({
                "trackName": "Shape of You",
                "artistName": "Ed Sheeran",
                "collectionName": "Pop Hits 2017",
                "collectionId": 1003,
                "collectionViewUrl": "https://music.apple.com/us/album/pop-hits/1003"
            }),
            serde_json::json!({
                "trackName": "Shape of You",
                "artistName": "Ed Sheeran",
                "collectionName": "÷ (Deluxe)",
                "collectionId": 1193701079,
                "collectionViewUrl": "https://music.apple.com/us/album/divide-deluxe/1193701079"
            }),
            serde_json::json!({
                "trackName": "Shape of You (Live)",
                "artistName": "Ed Sheeran",
                "collectionName": "÷ (Deluxe)",
                "collectionId": 1193701079,
                "collectionViewUrl": "https://music.apple.com/us/album/divide-deluxe/1193701079"
            }),
            serde_json::json!({
                "trackName": "Shape of You",
                "artistName": "Unrelated Cover Band",
                "collectionName": "Acoustic Covers",
                "collectionId": 1005,
                "collectionViewUrl": "https://music.apple.com/us/album/covers/1005"
            }),
        ];

        let ranked = rank_song_fallback_candidates(&results, "Ed Sheeran", "Shape of You");
        assert!(!ranked.is_empty());
        assert_eq!(ranked[0].collection_id, Some(1193701079));
        // Duplicate collectionId 1193701079 appears at most once, and unrelated artist is excluded.
        let ids: Vec<Option<u64>> = ranked.iter().map(|c| c.collection_id).collect();
        assert_eq!(ids.iter().filter(|&&id| id == Some(1193701079)).count(), 1);
        assert!(!ids.contains(&Some(1005)));
        assert!(ranked.len() <= 3);

        // When the user actually plays a Remix track, Remix is no longer penalized.
        let remix_ranked =
            rank_song_fallback_candidates(&results, "Ed Sheeran", "Shape of You (Major Lazer Remix)");
        assert_eq!(remix_ranked[0].collection_id, Some(1002));
    }

    #[test]
    fn parse_m3u8_attr_distinguishes_bandwidth_from_average_bandwidth() {
        let attrs = r#"AVERAGE-BANDWIDTH=1650000,BANDWIDTH=2400000,CODECS="avc1.640028,mp4a.40.2",RESOLUTION=720x720"#;
        assert_eq!(parse_m3u8_attr(attrs, "AVERAGE-BANDWIDTH"), Some("1650000"));
        assert_eq!(parse_m3u8_attr(attrs, "BANDWIDTH"), Some("2400000"));
        assert_eq!(parse_m3u8_attr(attrs, "CODECS"), Some("avc1.640028,mp4a.40.2"));
        assert_eq!(parse_m3u8_attr(attrs, "RESOLUTION"), Some("720x720"));
        assert_eq!(parse_m3u8_attr(attrs, "FRAME-RATE"), None);
    }

    #[test]
    fn rejects_non_apple_or_insecure_motion_urls() {
        let untrusted = r#"{"motionDetailSquare":{"video":"https://evil.example.com/cover.mp4"}}"#;
        assert_eq!(extract_motion_video_url(untrusted), None);
        let insecure = r#"{"motionDetailSquare":{"video":"http://mvod.itunes.apple.com/cover.mp4"}}"#;
        assert_eq!(extract_motion_video_url(insecure), None);
    }
}
