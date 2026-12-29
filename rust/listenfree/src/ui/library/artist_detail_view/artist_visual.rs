//! Apple Music artist editorial portrait & signature fetcher with bounded disk
//! and in-memory caching, CN storefront redirect recovery, and NetEase fallback.
//!
//! Works under `#[cfg(feature = "online_sources")]` with a clean no-op fallback
//! when `online_sources` is disabled. All pure parsing, URL expansion, redirect
//! rewriting, host allowlisting, and cache-pruning helpers compile unconditionally
//! so unit tests always exercise the full contract.

use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use gpui::{Context, RenderImage, Task};
use image::{Frame, RgbaImage, imageops::FilterType};
use meliora_core::sync::RecoveredMutex;
use meliora_ui_core::components::managed_image::{queue_orphan_tile_drop, rgb_to_bgr};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use smallvec::smallvec;
use url::Url;

use super::hero_layout::DEFAULT_ARTIST_IMAGE_ASPECT;

/// Minimum and maximum clamped aspect ratios for editorial artist portraits.
pub(crate) const MIN_PORTRAIT_ASPECT: f32 = 1.15;
pub(crate) const MAX_PORTRAIT_ASPECT: f32 = 2.35;

/// Disk cache bounds (`<data_dir>/cache/artist_visuals/`).
const MAX_DISK_CACHE_ARTISTS: usize = 120;
const MAX_DISK_CACHE_BYTES: u64 = 150 * 1024 * 1024;
/// In-memory fast cache bound (prevents unbounded GPU tile retention; disk
/// cache still serves revisits instantaneously).
const MAX_MEMORY_CACHE_ENTRIES: usize = 4;

/// Negative cache TTLs.
const DISK_NEGATIVE_TTL_SECS: u64 = 6 * 3600;
const MEMORY_NOT_FOUND_TTL: Duration = Duration::from_secs(10 * 60);
const MEMORY_TRANSIENT_ERR_TTL: Duration = Duration::from_secs(90);

/// Decoded dimension guards & caps.
const MIN_PORTRAIT_SIDE_PX: u32 = 120;
const MAX_PORTRAIT_DECODE_DIM: u32 = 1280;
const MIN_SIGNATURE_WIDTH_PX: u32 = 32;
const MIN_SIGNATURE_HEIGHT_PX: u32 = 12;
const MAX_SIGNATURE_DECODE_WIDTH: u32 = 960;

#[cfg(feature = "online_sources")]
const PER_REQUEST_TIMEOUT: Duration = Duration::from_secs(12);
#[cfg(feature = "online_sources")]
const TOTAL_FETCH_BUDGET: Duration = Duration::from_secs(25);
#[cfg(feature = "online_sources")]
const MAX_JSON_BYTES: usize = 512 * 1024;
#[cfg(feature = "online_sources")]
const MAX_HTML_BYTES: usize = 4 * 1024 * 1024;
#[cfg(feature = "online_sources")]
const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
#[cfg(feature = "online_sources")]
const MAX_REDIRECT_HOPS: usize = 5;

#[cfg(feature = "online_sources")]
const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) \
    AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[cfg(feature = "online_sources")]
static ARTIST_VISUAL_HTTP: LazyLock<zed_reqwest::Client> = LazyLock::new(|| {
    zed_reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(PER_REQUEST_TIMEOUT)
        .redirect_policy(zed_reqwest::redirect::Policy::none())
        .pool_max_idle_per_host(2)
        .pool_idle_timeout(Duration::from_secs(30))
        .user_agent(BROWSER_USER_AGENT)
        .build()
        .unwrap_or_else(|_| zed_reqwest::Client::new())
});

static NEXT_PORTRAIT_ID: AtomicU64 = AtomicU64::new(1);
static TMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(1);

fn next_portrait_id() -> u64 {
    NEXT_PORTRAIT_ID.fetch_add(1, Ordering::Relaxed)
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

// ---------------------------------------------------------------------------
// Artist Name Normalization & Cache Key
// ---------------------------------------------------------------------------

/// Collapses whitespace and lowercases an artist name for stable cache keys
/// and matching.
pub(crate) fn normalize_artist_name(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Compact alphanumeric/CJK representation for punctuation-insensitive matching
/// (e.g. `"G.E.M."` matches `"GEM"`, `"AC/DC"` matches `"ACDC"`).
fn compact_artist_name(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn has_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c as u32,
            0x3040..=0x30FF // Hiragana & Katakana
                | 0x3400..=0x4DBF // CJK Unified Ideographs Ext A
                | 0x4E00..=0x9FFF // CJK Unified Ideographs
                | 0xAC00..=0xD7AF // Hangul Syllables
                | 0xF900..=0xFAFF // CJK Compatibility Ideographs
        )
    })
}

fn is_placeholder_artist_name(normalized: &str) -> bool {
    normalized.is_empty()
        || matches!(
            normalized,
            "unknown artist" | "未知艺术家" | "various artists" | "群星"
        )
}

/// Deterministic SHA-256 hex cache key (32 lowercase hex chars) for an artist.
pub(crate) fn artist_cache_key(artist_name: &str) -> Option<String> {
    let normalized = normalize_artist_name(artist_name);
    if is_placeholder_artist_name(&normalized) {
        return None;
    }
    let digest = Sha256::digest(normalized.as_bytes());
    let mut key = String::with_capacity(32);
    for byte in &digest[..16] {
        use std::fmt::Write as _;
        let _ = write!(&mut key, "{byte:02x}");
    }
    Some(key)
}

fn artist_name_match_rank(query: &str, candidate: &str) -> Option<u8> {
    let q = normalize_artist_name(query);
    let c = normalize_artist_name(candidate);
    if q.is_empty() || c.is_empty() {
        return None;
    }
    if q == c {
        return Some(0);
    }
    let qc = compact_artist_name(&q);
    let cc = compact_artist_name(&c);
    if !qc.is_empty() && qc == cc {
        return Some(1);
    }
    if c.contains(&q) || q.contains(&c) {
        return Some(2);
    }
    if !qc.is_empty() && !cc.is_empty() && (cc.contains(&qc) || qc.contains(&cc)) {
        return Some(3);
    }
    None
}

// ---------------------------------------------------------------------------
// Host Allowlist Validation
// ---------------------------------------------------------------------------

fn valid_https_host(url: &Url) -> Option<String> {
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let host = url.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    Some(host)
}

pub(crate) fn is_allowed_apple_api_or_page_host(url: &Url) -> bool {
    let Some(host) = valid_https_host(url) else {
        return false;
    };
    host == "itunes.apple.com" || host == "music.apple.com"
}

pub(crate) fn is_allowed_apple_artwork_host(url: &Url) -> bool {
    let Some(host) = valid_https_host(url) else {
        return false;
    };
    host.ends_with(".mzstatic.com") && host.len() > ".mzstatic.com".len()
}

pub(crate) fn is_allowed_netease_artwork_host(url: &Url) -> bool {
    let Some(host) = valid_https_host(url) else {
        return false;
    };
    host.ends_with(".music.126.net") && host.len() > ".music.126.net".len()
}

pub(crate) fn is_allowed_netease_api_host(url: &Url) -> bool {
    valid_https_host(url).is_some_and(|host| host == "music.163.com")
}

// ---------------------------------------------------------------------------
// CN Storefront Redirect Rewrite
// ---------------------------------------------------------------------------

/// Detects Apple Music geo-storefront redirects that strip `/artist/<id>`
/// (for example `GET https://music.apple.com/us/artist/300117743` returning
/// `302 Location: /cn` or landing on `https://music.apple.com/cn/new`).
///
/// Returns `Some(https://music.apple.com/<storefront>/artist/<artist_id>)` so
/// the caller can immediately fetch the localized artist page without loop.
pub(crate) fn rewrite_storefront_redirect(
    current_url: &Url,
    target_url: &Url,
    artist_id: u64,
) -> Option<Url> {
    if artist_id == 0 {
        return None;
    }
    let host = valid_https_host(target_url)?;
    if host != "music.apple.com" {
        return None;
    }
    let target_path_lower = target_url.path().to_ascii_lowercase();
    if target_path_lower.contains("/artist/") {
        return None;
    }
    let storefront = target_url
        .path_segments()?
        .find(|seg| !seg.is_empty())?
        .to_ascii_lowercase();
    if storefront.len() != 2 || !storefront.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let current_prefix = format!("/{storefront}/artist/");
    if current_url
        .path()
        .to_ascii_lowercase()
        .starts_with(&current_prefix)
    {
        return None;
    }
    Url::parse(&format!(
        "https://music.apple.com/{storefront}/artist/{artist_id}"
    ))
    .ok()
}

// ---------------------------------------------------------------------------
// iTunes Search Parsing
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AppleArtistMatch {
    pub(crate) artist_id: u64,
    pub(crate) artist_url: String,
    pub(crate) strong_match: bool,
}

/// Parses an `itunes.apple.com/search?entity=musicArtist` response.
pub(crate) fn parse_itunes_artist_search(
    json_bytes: &[u8],
    target_artist: &str,
) -> Option<AppleArtistMatch> {
    let root: serde_json::Value = serde_json::from_slice(json_bytes).ok()?;
    let results = root.get("results")?.as_array()?;
    let mut best: Option<(u8, usize, AppleArtistMatch)> = None;
    let query_has_cjk = has_cjk(target_artist);

    for (index, item) in results.iter().enumerate() {
        let artist_id = item
            .get("artistId")
            .and_then(|v| v.as_u64())
            .or_else(|| {
                item.get("artistLinkUrl")
                    .and_then(|v| v.as_str())
                    .and_then(extract_apple_artist_id_from_url)
            })
            .filter(|&id| id > 0);
        let Some(artist_id) = artist_id else {
            continue;
        };
        let item_name = item
            .get("artistName")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let rank = match artist_name_match_rank(target_artist, item_name) {
            Some(r) => r,
            // iTunes US storefront frequently returns romanized names (e.g.
            // "Jay Chou") as the #1 result for CJK artist queries ("周杰伦").
            None if query_has_cjk && index == 0 && !item_name.is_empty() && !has_cjk(item_name) => {
                4
            }
            None => continue,
        };
        let artist_url = item
            .get("artistLinkUrl")
            .and_then(|v| v.as_str())
            .and_then(normalize_apple_artist_url)
            .unwrap_or_else(|| format!("https://music.apple.com/us/artist/{artist_id}"));
        let candidate = AppleArtistMatch {
            artist_id,
            artist_url,
            strong_match: rank <= 2,
        };
        if best
            .as_ref()
            .is_none_or(|(best_rank, best_idx, _)| (rank, index) < (*best_rank, *best_idx))
        {
            best = Some((rank, index, candidate));
        }
    }
    best.map(|(_, _, m)| m)
}

/// Fallback parser for `itunes.apple.com/search?entity=song` matching `artistName`
/// to obtain `artistId` and `artistViewUrl`.
pub(crate) fn parse_itunes_song_fallback(
    json_bytes: &[u8],
    target_artist: &str,
) -> Option<AppleArtistMatch> {
    let root: serde_json::Value = serde_json::from_slice(json_bytes).ok()?;
    let results = root.get("results")?.as_array()?;
    let mut votes: FxHashMap<u64, (u8, usize, String)> = FxHashMap::default();

    for item in results {
        let Some(item_artist) = item.get("artistName").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(rank) = artist_name_match_rank(target_artist, item_artist) else {
            continue;
        };
        let artist_id = item
            .get("artistId")
            .and_then(|v| v.as_u64())
            .or_else(|| {
                item.get("artistViewUrl")
                    .and_then(|v| v.as_str())
                    .and_then(extract_apple_artist_id_from_url)
            })
            .filter(|&id| id > 0);
        let Some(artist_id) = artist_id else {
            continue;
        };
        let artist_url = item
            .get("artistViewUrl")
            .and_then(|v| v.as_str())
            .and_then(normalize_apple_artist_url)
            .unwrap_or_else(|| format!("https://music.apple.com/us/artist/{artist_id}"));
        let entry = votes.entry(artist_id).or_insert((rank, 0, artist_url));
        entry.0 = entry.0.min(rank);
        entry.1 += 1;
    }

    votes
        .into_iter()
        .min_by(|(id_a, (rank_a, count_a, _)), (id_b, (rank_b, count_b, _))| {
            rank_a
                .cmp(rank_b)
                .then_with(|| count_b.cmp(count_a))
                .then_with(|| id_a.cmp(id_b))
        })
        .map(|(artist_id, (rank, _, artist_url))| AppleArtistMatch {
            artist_id,
            artist_url,
            strong_match: rank <= 2,
        })
}

fn extract_apple_artist_id_from_url(raw: &str) -> Option<u64> {
    let url = Url::parse(raw).ok()?;
    if !is_allowed_apple_api_or_page_host(&url) {
        return None;
    }
    let last = url.path_segments()?.rev().find(|s| !s.is_empty())?;
    let digits = last.strip_prefix("id").unwrap_or(last);
    digits.parse::<u64>().ok().filter(|&id| id > 0)
}

fn normalize_apple_artist_url(raw: &str) -> Option<String> {
    let mut url = Url::parse(raw).ok()?;
    if !is_allowed_apple_api_or_page_host(&url) {
        return None;
    }
    if url.host_str()?.eq_ignore_ascii_case("itunes.apple.com") {
        let _ = url.set_host(Some("music.apple.com"));
    }
    url.set_query(None);
    url.set_fragment(None);
    Some(url.into())
}

// ---------------------------------------------------------------------------
// Apple Music Artwork URL Template Expansion & HTML/JSON Extraction
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExtractedAppleArtistVisuals {
    pub(crate) portrait_url: Option<String>,
    pub(crate) signature_url: Option<String>,
}

fn unescape_json_url(raw: &str) -> String {
    raw.replace("\\/", "/")
        .replace("\\u002F", "/")
        .replace("\\u002f", "/")
        .replace("\\u0026", "&")
        .replace("&amp;", "&")
}

/// Expands an Apple Music `{w}x{h}` / `{w}x{h}{c}.{f}` artwork URL template and
/// validates that the resulting HTTPS URL resides on `*.mzstatic.com`.
pub(crate) fn expand_apple_artwork_url(
    raw: &str,
    declared_w: Option<u32>,
    declared_h: Option<u32>,
    prefer_wide: bool,
    is_signature: bool,
) -> Option<String> {
    let unescaped = unescape_json_url(raw.trim());
    if unescaped.is_empty() {
        return None;
    }
    // Reject Apple social share cards (`cw.png`) that bake an Apple Music badge.
    if unescaped.to_ascii_lowercase().ends_with("cw.png") {
        return None;
    }

    let (target_w, target_h, target_crop, target_ext) = if is_signature {
        ("900", "260", "bb", "png")
    } else {
        let is_wide = match (declared_w, declared_h) {
            (Some(w), Some(h)) if w > 0 && h > 0 => (w as f32 / h as f32) > 1.15,
            _ => prefer_wide,
        };
        if is_wide {
            ("1600", "1000", "bb", "jpg")
        } else {
            ("1400", "1400", "bb", "jpg")
        }
    };

    let mut expanded = unescaped
        .replace("{w}", target_w)
        .replace("{h}", target_h)
        .replace("{c}", target_crop)
        .replace("{f}", target_ext);

    if expanded.contains('{') || expanded.contains('}') {
        return None;
    }

    if is_signature {
        // Ensure transparent PNG output for artist signatures/wordmarks.
        for ext in [".jpg", ".jpeg", ".webp"] {
            if expanded.to_ascii_lowercase().ends_with(ext) {
                let keep = expanded.len() - ext.len();
                expanded.truncate(keep);
                expanded.push_str(".png");
                break;
            }
        }
    }

    let parsed = Url::parse(&expanded).ok()?;
    if !is_allowed_apple_artwork_host(&parsed) {
        return None;
    }
    Some(parsed.into())
}

/// Extracts the inner text of `<script ... id="serialized-server-data" ...>...</script>`.
pub(crate) fn extract_serialized_server_data_json(html: &str) -> Option<&str> {
    let mut search_from = 0usize;
    while let Some(rel) = html[search_from..].find("serialized-server-data") {
        let marker_pos = search_from + rel;
        let script_start = html[..marker_pos].rfind("<script")?;
        let tag_end_rel = html[script_start..].find('>')?;
        let tag_end = script_start + tag_end_rel;
        if tag_end >= marker_pos {
            let content_start = tag_end + 1;
            if let Some(close_rel) = html[content_start..].find("</script>") {
                let slice = html[content_start..content_start + close_rel].trim();
                if !slice.is_empty() {
                    return Some(slice);
                }
            }
        }
        search_from = marker_pos + "serialized-server-data".len();
    }
    None
}

#[derive(Default)]
struct AppleArtworkCollector {
    best_portrait: Option<(u8, String)>,
    best_signature: Option<(u8, String)>,
}

impl AppleArtworkCollector {
    fn consider_portrait(&mut self, priority: u8, url: String) {
        if self
            .best_portrait
            .as_ref()
            .is_none_or(|(best_p, _)| priority < *best_p)
        {
            self.best_portrait = Some((priority, url));
        }
    }

    fn consider_signature(&mut self, priority: u8, url: String) {
        if self
            .best_signature
            .as_ref()
            .is_none_or(|(best_p, _)| priority < *best_p)
        {
            self.best_signature = Some((priority, url));
        }
    }
}

fn extract_artwork_obj_url(
    val: &serde_json::Value,
    prefer_wide: bool,
    is_signature: bool,
) -> Option<String> {
    match val {
        serde_json::Value::String(s) => {
            expand_apple_artwork_url(s, None, None, prefer_wide, is_signature)
        }
        serde_json::Value::Object(map) => {
            let declared_w = map.get("width").and_then(|v| v.as_u64()).map(|n| n as u32);
            let declared_h = map.get("height").and_then(|v| v.as_u64()).map(|n| n as u32);
            for field in ["url", "template"] {
                if let Some(raw) = map.get(field).and_then(|v| v.as_str())
                    && let Some(url) = expand_apple_artwork_url(
                        raw,
                        declared_w,
                        declared_h,
                        prefer_wide,
                        is_signature,
                    )
                {
                    return Some(url);
                }
            }
            if let Some(dict) = map.get("dictionary") {
                return extract_artwork_obj_url(dict, prefer_wide, is_signature);
            }
            None
        }
        _ => None,
    }
}

fn is_non_hero_item_object(map: &serde_json::Map<String, serde_json::Value>) -> bool {
    for key in ["itemKind", "type", "kind", "sectionKind"] {
        if let Some(val) = map.get(key).and_then(|v| v.as_str()) {
            let lower = val.to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "song"
                    | "songs"
                    | "album"
                    | "albums"
                    | "playlist"
                    | "playlists"
                    | "music-video"
                    | "musicvideo"
                    | "tracklockup"
                    | "albumlockup"
                    | "posterlockup"
                    | "artistlockup"
                    | "similarartists"
                    | "relatedartists"
            ) {
                return true;
            }
        }
    }
    if let Some(id) = map.get("id").and_then(|v| v.as_str()) {
        let lower = id.to_ascii_lowercase();
        if lower.contains("similar-artists")
            || lower.contains("related-artists")
            || lower.contains("featured-albums")
            || lower.contains("top-songs")
        {
            return true;
        }
    }
    false
}

fn is_artist_header_context(map: &serde_json::Map<String, serde_json::Value>) -> bool {
    for key in ["itemKind", "type", "kind", "pageType"] {
        if let Some(val) = map.get(key).and_then(|v| v.as_str()) {
            let lower = val.to_ascii_lowercase();
            if lower.contains("artistheader")
                || lower == "artist"
                || lower == "artists"
                || lower.contains("artistdetail")
            {
                return true;
            }
        }
    }
    map.contains_key("editorialArtwork")
}

fn walk_apple_json(
    value: &serde_json::Value,
    in_editorial: bool,
    in_artist_header: bool,
    in_non_hero: bool,
    depth: usize,
    out: &mut AppleArtworkCollector,
) {
    if depth > 24 {
        return;
    }
    match value {
        serde_json::Value::Array(items) => {
            for item in items {
                walk_apple_json(
                    item,
                    in_editorial,
                    in_artist_header,
                    in_non_hero,
                    depth + 1,
                    out,
                );
            }
        }
        serde_json::Value::Object(map) => {
            let non_hero = in_non_hero || is_non_hero_item_object(map);
            let artist_header = !non_hero && (in_artist_header || is_artist_header_context(map));

            for (key, val) in map {
                if !non_hero {
                    match key.as_str() {
                        "centeredFullscreenBackground" => {
                            if let Some(url) = extract_artwork_obj_url(val, true, false) {
                                out.consider_portrait(0, url);
                            }
                            continue;
                        }
                        "bannerUber" => {
                            if let Some(url) = extract_artwork_obj_url(val, true, false) {
                                out.consider_portrait(1, url);
                            }
                            continue;
                        }
                        "artistPortrait" => {
                            if let Some(url) = extract_artwork_obj_url(val, true, false) {
                                out.consider_portrait(2, url);
                            }
                            continue;
                        }
                        "subscriptionHero" => {
                            if let Some(url) = extract_artwork_obj_url(val, true, false) {
                                out.consider_portrait(3, url);
                            }
                            continue;
                        }
                        "storeFlowcase" => {
                            if let Some(url) = extract_artwork_obj_url(val, true, false) {
                                out.consider_portrait(4, url);
                            }
                            continue;
                        }
                        "heroArtwork" | "backgroundArtwork" => {
                            if let Some(url) = extract_artwork_obj_url(val, true, false) {
                                out.consider_portrait(5, url);
                            }
                            continue;
                        }
                        "artwork" if in_editorial || artist_header => {
                            if let Some(url) = extract_artwork_obj_url(val, false, false) {
                                out.consider_portrait(6, url);
                            }
                            continue;
                        }
                        "artistSignature" => {
                            if let Some(url) = extract_artwork_obj_url(val, true, true) {
                                out.consider_signature(0, url);
                            }
                            continue;
                        }
                        "wordmark" => {
                            if let Some(url) = extract_artwork_obj_url(val, true, true) {
                                out.consider_signature(1, url);
                            }
                            continue;
                        }
                        "titleLogo" => {
                            if let Some(url) = extract_artwork_obj_url(val, true, true) {
                                out.consider_signature(2, url);
                            }
                            continue;
                        }
                        "textLogo" => {
                            if let Some(url) = extract_artwork_obj_url(val, true, true) {
                                out.consider_signature(3, url);
                            }
                            continue;
                        }
                        "logo" if in_editorial || artist_header => {
                            if let Some(url) = extract_artwork_obj_url(val, true, true) {
                                out.consider_signature(4, url);
                            }
                            continue;
                        }
                        _ => {}
                    }
                }

                let child_editorial = in_editorial || key == "editorialArtwork";
                let child_header = artist_header
                    || (!non_hero && matches!(key.as_str(), "header" | "hero" | "seoData" | "artist"));
                walk_apple_json(
                    val,
                    child_editorial,
                    child_header,
                    non_hero,
                    depth + 1,
                    out,
                );
            }
        }
        _ => {}
    }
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

fn scan_html_marker_url(
    html: &str,
    marker: &str,
    prefer_wide: bool,
    is_signature: bool,
) -> Option<String> {
    let mut offset = 0usize;
    while let Some(rel) = html[offset..].find(marker) {
        let start = offset + rel + marker.len();
        let end = floor_char_boundary(html, start.saturating_add(1536));
        let slice = &html[start..end];
        let mut rest = slice;
        while let Some(pos) = rest.find("https:") {
            let cand = &rest[pos..];
            let url_end = cand
                .find(['"', '\'', '<', '>', ' ', '\r', '\n', '}'])
                .unwrap_or(cand.len());
            if let Some(url) =
                expand_apple_artwork_url(&cand[..url_end], None, None, prefer_wide, is_signature)
            {
                return Some(url);
            }
            let next = pos + "https:".len();
            if next >= rest.len() {
                break;
            }
            rest = &rest[next..];
        }
        offset = start;
        if offset >= html.len() {
            break;
        }
    }
    None
}

/// Parses an Apple Music artist HTML page (preferring `serialized-server-data`
/// JSON and falling back to bounded marker scanning) for the highest-priority
/// editorial portrait URL and optional transparent artist signature URL.
pub(crate) fn extract_apple_artist_visuals(html: &str) -> ExtractedAppleArtistVisuals {
    let mut collector = AppleArtworkCollector::default();

    if let Some(json_str) = extract_serialized_server_data_json(html)
        && let Ok(root) = serde_json::from_str::<serde_json::Value>(json_str)
    {
        walk_apple_json(&root, false, false, false, 0, &mut collector);
    }

    if collector.best_portrait.is_none() {
        const PORTRAIT_MARKERS: [(&str, bool); 6] = [
            ("centeredFullscreenBackground", true),
            ("bannerUber", true),
            ("artistPortrait", true),
            ("subscriptionHero", true),
            ("storeFlowcase", true),
            ("heroArtwork", true),
        ];
        for (idx, (marker, wide)) in PORTRAIT_MARKERS.iter().enumerate() {
            if let Some(url) = scan_html_marker_url(html, marker, *wide, false) {
                collector.consider_portrait(idx as u8, url);
                break;
            }
        }
    }

    if collector.best_signature.is_none() {
        const SIG_MARKERS: [&str; 4] = ["artistSignature", "wordmark", "titleLogo", "textLogo"];
        for (idx, marker) in SIG_MARKERS.iter().enumerate() {
            if let Some(url) = scan_html_marker_url(html, marker, true, true) {
                collector.consider_signature(idx as u8, url);
                break;
            }
        }
    }

    ExtractedAppleArtistVisuals {
        portrait_url: collector.best_portrait.map(|(_, url)| url),
        signature_url: collector.best_signature.map(|(_, url)| url),
    }
}

// ---------------------------------------------------------------------------
// NetEase Fallback Parsing
// ---------------------------------------------------------------------------

/// NetEase's default blank silhouette artist avatar ID (skip so we never show a
/// generic gray silhouette instead of the local album cover fallback).
const NETEASE_DEFAULT_AVATAR_ID: &str = "5639395138885805";

/// Parses `https://music.163.com/api/search/get/web?s=<artist>&type=100&limit=5`
/// and returns a validated `https://*.music.126.net/...?param=1200y1200` URL.
pub(crate) fn parse_netease_artist_portrait(
    json_bytes: &[u8],
    target_artist: &str,
) -> Option<String> {
    let root: serde_json::Value = serde_json::from_slice(json_bytes).ok()?;
    let artists = root.pointer("/result/artists")?.as_array()?;
    let mut best: Option<(u8, usize, String)> = None;

    for (index, item) in artists.iter().enumerate() {
        let mut best_rank = item
            .get("name")
            .and_then(|v| v.as_str())
            .and_then(|name| artist_name_match_rank(target_artist, name));

        for alias_key in ["alias", "transNames"] {
            if let Some(aliases) = item.get(alias_key).and_then(|v| v.as_array()) {
                for alias in aliases.iter().filter_map(|v| v.as_str()) {
                    if let Some(r) = artist_name_match_rank(target_artist, alias) {
                        best_rank = Some(best_rank.map_or(r, |cur| cur.min(r)));
                    }
                }
            }
        }
        let Some(rank) = best_rank.filter(|&r| r <= 2) else {
            continue;
        };

        let raw_url = ["picUrl", "img1v1Url"].into_iter().find_map(|field| {
            item.get(field)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.contains(NETEASE_DEFAULT_AVATAR_ID))
        });
        let Some(raw_url) = raw_url else {
            continue;
        };
        let Some(validated) = normalize_netease_artwork_url(raw_url) else {
            continue;
        };
        if best
            .as_ref()
            .is_none_or(|(best_r, best_i, _)| (rank, index) < (*best_r, *best_i))
        {
            best = Some((rank, index, validated));
        }
    }
    best.map(|(_, _, url)| url)
}

pub(crate) fn normalize_netease_artwork_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains(NETEASE_DEFAULT_AVATAR_ID) {
        return None;
    }
    let upgraded = if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("https://{rest}")
    } else {
        trimmed.to_owned()
    };
    let mut parsed = Url::parse(&upgraded).ok()?;
    if !is_allowed_netease_artwork_host(&parsed) {
        return None;
    }
    parsed.set_query(Some("param=1200y1200"));
    parsed.set_fragment(None);
    Some(parsed.into())
}

// ---------------------------------------------------------------------------
// Image Decoding (BGRA Channel Order for GPUI RenderImage)
// ---------------------------------------------------------------------------

/// Decodes raw portrait bytes into a BGRA `RenderImage` and its clamped natural
/// aspect ratio (`(w / h).clamp(1.15, 2.35)`).
pub(crate) fn decode_portrait_bgra(bytes: &[u8]) -> Option<(Arc<RenderImage>, f32)> {
    let img = meliora_core::media::decode_image_limited(bytes).ok()?;
    let (nat_w, nat_h) = (img.width(), img.height());
    if nat_w < MIN_PORTRAIT_SIDE_PX || nat_h < MIN_PORTRAIT_SIDE_PX {
        return None;
    }
    let aspect = (nat_w as f32 / nat_h as f32).clamp(MIN_PORTRAIT_ASPECT, MAX_PORTRAIT_ASPECT);
    let scaled = if nat_w > MAX_PORTRAIT_DECODE_DIM || nat_h > MAX_PORTRAIT_DECODE_DIM {
        img.resize(
            MAX_PORTRAIT_DECODE_DIM,
            MAX_PORTRAIT_DECODE_DIM,
            FilterType::Lanczos3,
        )
    } else {
        img
    };
    let mut rgba: RgbaImage = scaled.to_rgba8();
    rgb_to_bgr(&mut rgba);
    Some((Arc::new(RenderImage::new(smallvec![Frame::new(rgba)])), aspect))
}

/// Decodes raw signature PNG/WebP bytes into a transparent BGRA `RenderImage`.
pub(crate) fn decode_signature_bgra(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let img = meliora_core::media::decode_image_limited(bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    if w < MIN_SIGNATURE_WIDTH_PX || h < MIN_SIGNATURE_HEIGHT_PX {
        return None;
    }
    let scaled = if w > MAX_SIGNATURE_DECODE_WIDTH {
        img.resize(MAX_SIGNATURE_DECODE_WIDTH, h, FilterType::Lanczos3)
    } else {
        img
    };
    let mut rgba: RgbaImage = scaled.to_rgba8();
    // Require meaningful visible glyph pixels (not an empty transparent canvas).
    if !rgba.pixels().any(|p| p[3] > 24) {
        return None;
    }
    rgb_to_bgr(&mut rgba);
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(rgba)])))
}

// ---------------------------------------------------------------------------
// Bounded Disk Cache (`<data_dir>/cache/artist_visuals/`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub(crate) struct ArtistVisualCacheMeta {
    #[serde(default)]
    pub(crate) portrait_ext: Option<String>,
    #[serde(default)]
    pub(crate) signature_ext: Option<String>,
    #[serde(default)]
    pub(crate) aspect: Option<f32>,
    #[serde(default)]
    pub(crate) not_found_ts: Option<u64>,
}

fn cache_dir() -> PathBuf {
    meliora_core::paths::data_dir()
        .join("cache")
        .join("artist_visuals")
}

fn sanitize_ext(ext: &str, fallback: &str) -> String {
    let lower = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    if matches!(lower.as_str(), "jpg" | "jpeg" | "png" | "webp") {
        if lower == "jpeg" {
            "jpg".to_owned()
        } else {
            lower
        }
    } else {
        fallback.to_owned()
    }
}

fn write_file_atomic(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let seq = TMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        "{}.{}.{}.tmp",
        dest.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("visual"),
        std::process::id(),
        seq
    );
    let tmp = dest.with_file_name(tmp_name);
    fs::write(&tmp, bytes)?;
    if fs::rename(&tmp, dest).is_err() {
        let _ = fs::remove_file(dest);
        if let Err(err) = fs::rename(&tmp, dest) {
            let _ = fs::remove_file(&tmp);
            return Err(err);
        }
    }
    Ok(())
}

fn extract_artist_group_key(file_name: &str) -> Option<&str> {
    if let Some(stem) = file_name.strip_suffix(".json")
        && !stem.is_empty()
    {
        return Some(stem);
    }
    if let Some((prefix, _)) = file_name.split_once("_portrait.")
        && !prefix.is_empty()
    {
        return Some(prefix);
    }
    if let Some((prefix, _)) = file_name.split_once("_sig.")
        && !prefix.is_empty()
    {
        return Some(prefix);
    }
    None
}

/// Prunes cached artist visual files by oldest group mtime so the directory
/// stays within `max_artists` groups and `max_bytes` total size. Also cleans up
/// stale `.tmp` files.
pub(crate) fn prune_artist_cache_dir(dir: &Path, max_artists: usize, max_bytes: u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    let mut groups: FxHashMap<String, (Vec<PathBuf>, u64, SystemTime)> = FxHashMap::default();
    let mut total_bytes: u64 = 0;

    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().unwrap_or(UNIX_EPOCH);
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.ends_with(".tmp") {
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
        let Some(group_key) = extract_artist_group_key(name) else {
            continue;
        };
        let len = meta.len();
        total_bytes = total_bytes.saturating_add(len);
        let slot = groups
            .entry(group_key.to_owned())
            .or_insert_with(|| (Vec::new(), 0, UNIX_EPOCH));
        slot.0.push(path);
        slot.1 = slot.1.saturating_add(len);
        if modified > slot.2 {
            slot.2 = modified;
        }
    }

    if groups.len() <= max_artists && total_bytes <= max_bytes {
        return;
    }

    let mut ordered: Vec<(String, Vec<PathBuf>, u64, SystemTime)> = groups
        .into_iter()
        .map(|(k, (paths, bytes, mtime))| (k, paths, bytes, mtime))
        .collect();
    ordered.sort_by_key(|(_, _, _, mtime)| *mtime);

    let mut remaining_groups = ordered.len();
    for (_, paths, bytes, _) in ordered {
        if remaining_groups <= max_artists && total_bytes <= max_bytes {
            break;
        }
        for path in paths {
            let _ = fs::remove_file(&path);
        }
        remaining_groups = remaining_groups.saturating_sub(1);
        total_bytes = total_bytes.saturating_sub(bytes);
    }
}

#[cfg(feature = "online_sources")]
enum DiskCacheLookup {
    Hit {
        portrait: Arc<RenderImage>,
        signature: Option<Arc<RenderImage>>,
        aspect: f32,
    },
    NegativeHit,
    Miss,
}

#[cfg(feature = "online_sources")]
fn load_from_disk_cache(dir: &Path, key: &str) -> DiskCacheLookup {
    let meta_path = dir.join(format!("{key}.json"));
    let Ok(meta_bytes) = fs::read(&meta_path) else {
        return DiskCacheLookup::Miss;
    };
    let Ok(meta) = serde_json::from_slice::<ArtistVisualCacheMeta>(&meta_bytes) else {
        return DiskCacheLookup::Miss;
    };

    if let Some(ext) = meta.portrait_ext.as_deref() {
        let safe_ext = sanitize_ext(ext, "jpg");
        let portrait_path = dir.join(format!("{key}_portrait.{safe_ext}"));
        if let Ok(bytes) = fs::read(&portrait_path)
            && let Some((portrait, decoded_aspect)) = decode_portrait_bgra(&bytes)
        {
            let signature = meta.signature_ext.as_deref().and_then(|sig_ext| {
                let safe_sig = sanitize_ext(sig_ext, "png");
                let sig_path = dir.join(format!("{key}_sig.{safe_sig}"));
                let sig_bytes = fs::read(sig_path).ok()?;
                decode_signature_bgra(&sig_bytes)
            });
            // Refresh meta mtime for LRU ordering.
            let _ = write_file_atomic(&meta_path, &meta_bytes);
            let aspect = meta
                .aspect
                .filter(|a| a.is_finite() && *a > 0.0)
                .map(|a| a.clamp(MIN_PORTRAIT_ASPECT, MAX_PORTRAIT_ASPECT))
                .unwrap_or(decoded_aspect);
            return DiskCacheLookup::Hit {
                portrait,
                signature,
                aspect,
            };
        }
    }

    if let Some(ts) = meta.not_found_ts {
        let now = unix_now_secs();
        if now.saturating_sub(ts) < DISK_NEGATIVE_TTL_SECS {
            return DiskCacheLookup::NegativeHit;
        }
    }

    DiskCacheLookup::Miss
}

#[cfg(feature = "online_sources")]
fn save_found_to_disk_cache(
    dir: &Path,
    key: &str,
    portrait_bytes: &[u8],
    portrait_ext: &str,
    signature_bytes: Option<(&[u8], &str)>,
    aspect: f32,
) {
    let p_ext = sanitize_ext(portrait_ext, "jpg");
    let portrait_path = dir.join(format!("{key}_portrait.{p_ext}"));
    if write_file_atomic(&portrait_path, portrait_bytes).is_err() {
        return;
    }

    let sig_ext = signature_bytes.and_then(|(bytes, ext)| {
        let s_ext = sanitize_ext(ext, "png");
        let sig_path = dir.join(format!("{key}_sig.{s_ext}"));
        write_file_atomic(&sig_path, bytes).ok().map(|()| s_ext)
    });

    let meta = ArtistVisualCacheMeta {
        portrait_ext: Some(p_ext),
        signature_ext: sig_ext,
        aspect: Some(aspect),
        not_found_ts: None,
    };
    if let Ok(json) = serde_json::to_vec(&meta) {
        let _ = write_file_atomic(&dir.join(format!("{key}.json")), &json);
    }
    prune_artist_cache_dir(dir, MAX_DISK_CACHE_ARTISTS, MAX_DISK_CACHE_BYTES);
}

#[cfg(feature = "online_sources")]
fn save_not_found_to_disk_cache(dir: &Path, key: &str) {
    let meta = ArtistVisualCacheMeta {
        portrait_ext: None,
        signature_ext: None,
        aspect: None,
        not_found_ts: Some(unix_now_secs()),
    };
    if let Ok(json) = serde_json::to_vec(&meta) {
        let _ = write_file_atomic(&dir.join(format!("{key}.json")), &json);
    }
    prune_artist_cache_dir(dir, MAX_DISK_CACHE_ARTISTS, MAX_DISK_CACHE_BYTES);
}

// ---------------------------------------------------------------------------
// Bounded In-Memory Fast Cache
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct CachedArtistVisual {
    portrait: Option<Arc<RenderImage>>,
    portrait_id: u64,
    signature: Option<Arc<RenderImage>>,
    aspect: f32,
    negative_until: Option<Instant>,
}

impl CachedArtistVisual {
    fn retire_tiles(self) {
        // Always route through the orphan-tile drain funnel even if another
        // view still holds a clone; the funnel waits until the tile is unreferenced
        // and guarantees the D3D11 atlas slot is eventually reclaimed.
        if let Some(img) = self.portrait {
            queue_orphan_tile_drop(img);
        }
        if let Some(sig) = self.signature {
            queue_orphan_tile_drop(sig);
        }
    }
}

/// Drops all cached artist portraits/signatures from RAM and schedules their
/// GPU atlas tiles for deferred reclamation (invoked under memory pressure).
pub(crate) fn clear_memory_cache() {
    let drained: Vec<CachedArtistVisual> = {
        let mut cache = MEMORY_CACHE.lock_recovered();
        cache.usage.clear();
        cache.entries.drain().map(|(_, v)| v).collect()
    };
    for entry in drained {
        entry.retire_tiles();
    }
}

#[derive(Default)]
struct MemoryVisualCache {
    entries: FxHashMap<String, CachedArtistVisual>,
    usage: VecDeque<String>,
}

static MEMORY_CACHE: LazyLock<Mutex<MemoryVisualCache>> =
    LazyLock::new(|| Mutex::new(MemoryVisualCache::default()));

fn memory_cache_get(key: &str) -> Option<CachedArtistVisual> {
    let mut cache = MEMORY_CACHE.lock_recovered();
    let hit = cache.entries.get(key)?.clone();
    if let Some(until) = hit.negative_until
        && Instant::now() >= until
    {
        if let Some(expired) = cache.entries.remove(key) {
            expired.retire_tiles();
        }
        if let Some(pos) = cache.usage.iter().position(|k| k == key) {
            cache.usage.remove(pos);
        }
        return None;
    }
    if let Some(pos) = cache.usage.iter().position(|k| k == key) {
        cache.usage.remove(pos);
        cache.usage.push_back(key.to_owned());
    }
    Some(hit)
}

#[cfg(feature = "online_sources")]
fn memory_cache_insert(key: String, value: CachedArtistVisual) {
    let mut cache = MEMORY_CACHE.lock_recovered();
    if let Some(old) = cache.entries.insert(key.clone(), value) {
        old.retire_tiles();
        if let Some(pos) = cache.usage.iter().position(|k| k == &key) {
            cache.usage.remove(pos);
        }
        cache.usage.push_back(key);
    } else {
        cache.usage.push_back(key);
        while cache.usage.len() > MAX_MEMORY_CACHE_ENTRIES {
            let Some(oldest) = cache.usage.pop_front() else {
                break;
            };
            if let Some(evicted) = cache.entries.remove(&oldest) {
                evicted.retire_tiles();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Online Fetch Pipeline (feature = "online_sources")
// ---------------------------------------------------------------------------

#[cfg(feature = "online_sources")]
enum HttpFetchError {
    Network,
    Status(u16),
    Rejected,
}

#[cfg(feature = "online_sources")]
async fn read_body_capped(
    mut resp: zed_reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, HttpFetchError> {
    if resp
        .content_length()
        .is_some_and(|len| len > max_bytes as u64)
    {
        return Err(HttpFetchError::Rejected);
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|_| HttpFetchError::Network)? {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(HttpFetchError::Rejected);
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

#[cfg(feature = "online_sources")]
async fn http_get_allowed(
    url: Url,
    allow_host: fn(&Url) -> bool,
    referer: Option<&str>,
    max_bytes: usize,
) -> Result<(Vec<u8>, Option<String>), HttpFetchError> {
    let mut current = url;
    for _ in 0..=MAX_REDIRECT_HOPS {
        if !allow_host(&current) {
            return Err(HttpFetchError::Rejected);
        }
        let mut req = ARTIST_VISUAL_HTTP
            .get(current.clone())
            .header("Accept-Language", "zh-CN,zh;q=0.9,en-US;q=0.8,en;q=0.7");
        if let Some(ref_val) = referer {
            req = req.header("Referer", ref_val);
        }
        let resp = req.send().await.map_err(|_| HttpFetchError::Network)?;
        if resp.status().is_redirection() {
            let Some(location) = resp
                .headers()
                .get(zed_reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
            else {
                return Err(HttpFetchError::Status(resp.status().as_u16()));
            };
            let next = current.join(location).map_err(|_| HttpFetchError::Rejected)?;
            current = next;
            continue;
        }
        if !resp.status().is_success() {
            return Err(HttpFetchError::Status(resp.status().as_u16()));
        }
        let content_type = resp
            .headers()
            .get(zed_reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let bytes = read_body_capped(resp, max_bytes).await?;
        return Ok((bytes, content_type));
    }
    Err(HttpFetchError::Rejected)
}

#[cfg(feature = "online_sources")]
async fn fetch_apple_artist_page_html(
    initial_url: &str,
    artist_id: u64,
) -> Result<String, HttpFetchError> {
    let mut current = Url::parse(initial_url).map_err(|_| HttpFetchError::Rejected)?;
    for _ in 0..=MAX_REDIRECT_HOPS {
        if !is_allowed_apple_api_or_page_host(&current) {
            return Err(HttpFetchError::Rejected);
        }
        let resp = ARTIST_VISUAL_HTTP
            .get(current.clone())
            .header(
                "Accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            )
            .header("Accept-Language", "zh-CN,zh;q=0.9,en-US;q=0.8,en;q=0.7")
            .send()
            .await
            .map_err(|_| HttpFetchError::Network)?;

        if resp.status().is_redirection() {
            let Some(location) = resp
                .headers()
                .get(zed_reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
            else {
                return Err(HttpFetchError::Status(resp.status().as_u16()));
            };
            let target = current.join(location).map_err(|_| HttpFetchError::Rejected)?;
            if let Some(rewritten) = rewrite_storefront_redirect(&current, &target, artist_id) {
                current = rewritten;
            } else {
                current = target;
            }
            continue;
        }

        if !resp.status().is_success() {
            return Err(HttpFetchError::Status(resp.status().as_u16()));
        }

        // Handle post-redirect storefront landing if an intermediary followed 302.
        if let Some(rewritten) = rewrite_storefront_redirect(&current, resp.url(), artist_id) {
            current = rewritten;
            continue;
        }

        let bytes = read_body_capped(resp, MAX_HTML_BYTES).await?;
        return Ok(String::from_utf8_lossy(&bytes).into_owned());
    }
    Err(HttpFetchError::Rejected)
}

#[cfg(feature = "online_sources")]
fn infer_image_ext(url: &str, content_type: Option<&str>, fallback: &str) -> String {
    if let Some(ct) = content_type {
        let lower = ct.to_ascii_lowercase();
        if lower.contains("image/png") {
            return "png".to_owned();
        }
        if lower.contains("image/webp") {
            return "webp".to_owned();
        }
        if lower.contains("image/jpeg") || lower.contains("image/jpg") {
            return "jpg".to_owned();
        }
    }
    if let Ok(parsed) = Url::parse(url)
        && let Some(ext) = Path::new(parsed.path()).extension().and_then(|e| e.to_str())
    {
        return sanitize_ext(ext, fallback);
    }
    fallback.to_owned()
}

#[cfg(feature = "online_sources")]
struct FetchedRawVisuals {
    portrait_bytes: Vec<u8>,
    portrait_ext: String,
    signature: Option<(Vec<u8>, String)>,
}

#[cfg(feature = "online_sources")]
enum OnlineFetchOutcome {
    Found(FetchedRawVisuals),
    NotFound,
    TransientError,
}

#[cfg(feature = "online_sources")]
async fn query_itunes_search(
    artist_name: &str,
    entity: &str,
    limit: &str,
    country: Option<&str>,
) -> Result<Vec<u8>, HttpFetchError> {
    let mut url = Url::parse("https://itunes.apple.com/search").map_err(|_| HttpFetchError::Rejected)?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("term", artist_name);
        pairs.append_pair("entity", entity);
        pairs.append_pair("limit", limit);
        if let Some(cc) = country {
            pairs.append_pair("country", cc);
        }
    }
    let (bytes, _) =
        http_get_allowed(url, is_allowed_apple_api_or_page_host, None, MAX_JSON_BYTES).await?;
    Ok(bytes)
}

#[cfg(feature = "online_sources")]
async fn fetch_apple_artist_visuals_online(artist_name: &str) -> OnlineFetchOutcome {
    let mut had_network_error = false;
    let cjk = has_cjk(artist_name);

    // 1. iTunes Search API (`entity=musicArtist`, preferring CN catalog for CJK names).
    let mut best_match: Option<AppleArtistMatch> = None;
    let countries: &[Option<&str>] = if cjk { &[Some("cn"), None] } else { &[None] };
    for &country in countries {
        match query_itunes_search(artist_name, "musicArtist", "6", country).await {
            Ok(bytes) => {
                if let Some(found) = parse_itunes_artist_search(&bytes, artist_name) {
                    let is_strong = found.strong_match;
                    if best_match.as_ref().is_none_or(|cur| !cur.strong_match && is_strong) {
                        best_match = Some(found);
                    }
                    if is_strong {
                        break;
                    }
                }
            }
            Err(HttpFetchError::Network) => had_network_error = true,
            Err(_) => {}
        }
    }

    // Fallback to `entity=song&limit=10` if no strong artist match yet.
    if best_match.as_ref().is_none_or(|m| !m.strong_match) {
        let country = if cjk { Some("cn") } else { None };
        match query_itunes_search(artist_name, "song", "10", country).await {
            Ok(bytes) => {
                if let Some(found) = parse_itunes_song_fallback(&bytes, artist_name)
                    && (best_match.is_none() || found.strong_match)
                {
                    best_match = Some(found);
                }
            }
            Err(HttpFetchError::Network) => had_network_error = true,
            Err(_) => {}
        }
    }

    let Some(artist_match) = best_match else {
        return if had_network_error {
            OnlineFetchOutcome::TransientError
        } else {
            OnlineFetchOutcome::NotFound
        };
    };

    // 2. Fetch Apple Music artist web page with CN storefront redirect fix.
    let canonical_page_url = format!(
        "https://music.apple.com/us/artist/{}",
        artist_match.artist_id
    );
    let html = match fetch_apple_artist_page_html(&canonical_page_url, artist_match.artist_id).await
    {
        Ok(html) => html,
        Err(HttpFetchError::Network) => return OnlineFetchOutcome::TransientError,
        Err(_) => {
            // Retry with the original `artistLinkUrl` if distinct from canonical `/us/artist/<id>`.
            if artist_match.artist_url != canonical_page_url {
                match fetch_apple_artist_page_html(&artist_match.artist_url, artist_match.artist_id)
                    .await
                {
                    Ok(html) => html,
                    Err(HttpFetchError::Network) => return OnlineFetchOutcome::TransientError,
                    Err(_) => return OnlineFetchOutcome::NotFound,
                }
            } else {
                return OnlineFetchOutcome::NotFound;
            }
        }
    };

    // 3. Extract editorial portrait and optional transparent signature URLs.
    let extracted = extract_apple_artist_visuals(&html);
    let Some(portrait_url) = extracted.portrait_url else {
        return OnlineFetchOutcome::NotFound;
    };

    let Ok(parsed_portrait) = Url::parse(&portrait_url) else {
        return OnlineFetchOutcome::NotFound;
    };
    let (portrait_bytes, portrait_ct) = match http_get_allowed(
        parsed_portrait,
        is_allowed_apple_artwork_host,
        Some("https://music.apple.com/"),
        MAX_IMAGE_BYTES,
    )
    .await
    {
        Ok(res) => res,
        Err(HttpFetchError::Network) => return OnlineFetchOutcome::TransientError,
        Err(_) => return OnlineFetchOutcome::NotFound,
    };
    let portrait_ext = infer_image_ext(&portrait_url, portrait_ct.as_deref(), "jpg");

    let signature = if let Some(sig_url) = extracted.signature_url
        && let Ok(parsed_sig) = Url::parse(&sig_url)
        && let Ok((sig_bytes, sig_ct)) = http_get_allowed(
            parsed_sig,
            is_allowed_apple_artwork_host,
            Some("https://music.apple.com/"),
            MAX_IMAGE_BYTES,
        )
        .await
    {
        let sig_ext = infer_image_ext(&sig_url, sig_ct.as_deref(), "png");
        Some((sig_bytes, sig_ext))
    } else {
        None
    };

    OnlineFetchOutcome::Found(FetchedRawVisuals {
        portrait_bytes,
        portrait_ext,
        signature,
    })
}

#[cfg(feature = "online_sources")]
async fn fetch_netease_artist_visual_online(artist_name: &str) -> OnlineFetchOutcome {
    let Ok(mut url) = Url::parse("https://music.163.com/api/search/get/web") else {
        return OnlineFetchOutcome::NotFound;
    };
    url.query_pairs_mut()
        .append_pair("s", artist_name)
        .append_pair("type", "100")
        .append_pair("limit", "5");

    let (json_bytes, _) = match http_get_allowed(
        url,
        is_allowed_netease_api_host,
        Some("https://music.163.com/"),
        MAX_JSON_BYTES,
    )
    .await
    {
        Ok(res) => res,
        Err(HttpFetchError::Network) => return OnlineFetchOutcome::TransientError,
        Err(_) => return OnlineFetchOutcome::NotFound,
    };

    let Some(portrait_url) = parse_netease_artist_portrait(&json_bytes, artist_name) else {
        return OnlineFetchOutcome::NotFound;
    };
    let Ok(parsed_url) = Url::parse(&portrait_url) else {
        return OnlineFetchOutcome::NotFound;
    };
    let (portrait_bytes, portrait_ct) = match http_get_allowed(
        parsed_url,
        is_allowed_netease_artwork_host,
        Some("https://music.163.com/"),
        MAX_IMAGE_BYTES,
    )
    .await
    {
        Ok(res) => res,
        Err(HttpFetchError::Network) => return OnlineFetchOutcome::TransientError,
        Err(_) => return OnlineFetchOutcome::NotFound,
    };
    let portrait_ext = infer_image_ext(&portrait_url, portrait_ct.as_deref(), "jpg");

    OnlineFetchOutcome::Found(FetchedRawVisuals {
        portrait_bytes,
        portrait_ext,
        signature: None,
    })
}

#[cfg(feature = "online_sources")]
async fn resolve_artist_visual(key: String, artist_name: String) -> Option<CachedArtistVisual> {
    let dir = cache_dir();
    let disk_dir = dir.clone();
    let disk_key = key.clone();
    let disk_lookup = meliora_core::RUNTIME
        .spawn_blocking(move || load_from_disk_cache(&disk_dir, &disk_key))
        .await
        .ok()
        .unwrap_or(DiskCacheLookup::Miss);

    match disk_lookup {
        DiskCacheLookup::Hit {
            portrait,
            signature,
            aspect,
        } => {
            let entry = CachedArtistVisual {
                portrait: Some(portrait),
                portrait_id: next_portrait_id(),
                signature,
                aspect,
                negative_until: None,
            };
            memory_cache_insert(key, entry.clone());
            return Some(entry);
        }
        DiskCacheLookup::NegativeHit => {
            let entry = CachedArtistVisual {
                portrait: None,
                portrait_id: 0,
                signature: None,
                aspect: DEFAULT_ARTIST_IMAGE_ASPECT,
                negative_until: Some(Instant::now() + MEMORY_NOT_FOUND_TTL),
            };
            memory_cache_insert(key, entry);
            return None;
        }
        DiskCacheLookup::Miss => {}
    }

    let fetched = tokio::time::timeout(TOTAL_FETCH_BUDGET, async {
        let apple = fetch_apple_artist_visuals_online(&artist_name).await;
        match apple {
            OnlineFetchOutcome::Found(raw) => OnlineFetchOutcome::Found(raw),
            OnlineFetchOutcome::NotFound => {
                fetch_netease_artist_visual_online(&artist_name).await
            }
            OnlineFetchOutcome::TransientError => {
                // Still try NetEase if Apple Music timed out / was unreachable.
                match fetch_netease_artist_visual_online(&artist_name).await {
                    OnlineFetchOutcome::Found(raw) => OnlineFetchOutcome::Found(raw),
                    _ => OnlineFetchOutcome::TransientError,
                }
            }
        }
    })
    .await
    .unwrap_or(OnlineFetchOutcome::TransientError);

    match fetched {
        OnlineFetchOutcome::Found(raw) => {
            let save_dir = dir;
            let save_key = key.clone();
            let decoded = meliora_core::RUNTIME
                .spawn_blocking(move || {
                    let (portrait, aspect) = decode_portrait_bgra(&raw.portrait_bytes)?;
                    let signature = raw
                        .signature
                        .as_ref()
                        .and_then(|(bytes, _)| decode_signature_bgra(bytes));
                    let sig_for_disk = signature
                        .as_ref()
                        .and(raw.signature.as_ref())
                        .map(|(b, e)| (b.as_slice(), e.as_str()));
                    save_found_to_disk_cache(
                        &save_dir,
                        &save_key,
                        &raw.portrait_bytes,
                        &raw.portrait_ext,
                        sig_for_disk,
                        aspect,
                    );
                    Some((portrait, signature, aspect))
                })
                .await
                .ok()
                .flatten();

            if let Some((portrait, signature, aspect)) = decoded {
                let entry = CachedArtistVisual {
                    portrait: Some(portrait),
                    portrait_id: next_portrait_id(),
                    signature,
                    aspect,
                    negative_until: None,
                };
                memory_cache_insert(key, entry.clone());
                return Some(entry);
            }
            let entry = CachedArtistVisual {
                portrait: None,
                portrait_id: 0,
                signature: None,
                aspect: DEFAULT_ARTIST_IMAGE_ASPECT,
                negative_until: Some(Instant::now() + MEMORY_TRANSIENT_ERR_TTL),
            };
            memory_cache_insert(key, entry);
            None
        }
        OnlineFetchOutcome::NotFound => {
            let save_dir = dir;
            let save_key = key.clone();
            let _ = meliora_core::RUNTIME
                .spawn_blocking(move || save_not_found_to_disk_cache(&save_dir, &save_key))
                .await;
            let entry = CachedArtistVisual {
                portrait: None,
                portrait_id: 0,
                signature: None,
                aspect: DEFAULT_ARTIST_IMAGE_ASPECT,
                negative_until: Some(Instant::now() + MEMORY_NOT_FOUND_TTL),
            };
            memory_cache_insert(key, entry);
            None
        }
        OnlineFetchOutcome::TransientError => {
            let entry = CachedArtistVisual {
                portrait: None,
                portrait_id: 0,
                signature: None,
                aspect: DEFAULT_ARTIST_IMAGE_ASPECT,
                negative_until: Some(Instant::now() + MEMORY_TRANSIENT_ERR_TTL),
            };
            memory_cache_insert(key, entry);
            None
        }
    }
}

// ---------------------------------------------------------------------------
// GPUI Controller Entity
// ---------------------------------------------------------------------------

pub(super) struct ArtistVisualController {
    active_key: Option<String>,
    portrait: Option<Arc<RenderImage>>,
    portrait_id: u64,
    signature: Option<Arc<RenderImage>>,
    aspect: f32,
    task: Option<Task<()>>,
    generation: u64,
}

impl ArtistVisualController {
    pub(super) fn new() -> Self {
        Self {
            active_key: None,
            portrait: None,
            portrait_id: 0,
            signature: None,
            aspect: DEFAULT_ARTIST_IMAGE_ASPECT,
            task: None,
            generation: 0,
        }
    }

    fn retire_images(&mut self) {
        if let Some(img) = self.portrait.take()
            && Arc::strong_count(&img) == 1
        {
            queue_orphan_tile_drop(img);
        }
        if let Some(sig) = self.signature.take()
            && Arc::strong_count(&sig) == 1
        {
            queue_orphan_tile_drop(sig);
        }
        self.portrait_id = 0;
    }

    pub(super) fn portrait(&self) -> Option<(u64, Arc<RenderImage>)> {
        self.portrait
            .as_ref()
            .map(|img| (self.portrait_id, img.clone()))
    }

    pub(super) fn signature(&self) -> Option<Arc<RenderImage>> {
        self.signature.clone()
    }

    pub(super) fn aspect(&self) -> f32 {
        self.aspect
    }

    pub(super) fn is_portrait_ready(&self) -> bool {
        self.portrait.is_some()
    }

    pub(super) fn is_signature_ready(&self) -> bool {
        self.signature.is_some()
    }

    pub(super) fn refresh(&mut self, artist_name: &str, cx: &mut Context<Self>) {
        let Some(key) = artist_cache_key(artist_name) else {
            if self.active_key.take().is_some() || self.portrait.is_some() || self.signature.is_some()
            {
                self.generation = self.generation.wrapping_add(1);
                self.task = None;
                self.retire_images();
                self.aspect = DEFAULT_ARTIST_IMAGE_ASPECT;
                cx.notify();
            }
            return;
        };

        if self.active_key.as_deref() == Some(key.as_str()) {
            return;
        }

        self.active_key = Some(key.clone());
        self.generation = self.generation.wrapping_add(1);
        self.task = None;
        self.retire_images();
        self.aspect = DEFAULT_ARTIST_IMAGE_ASPECT;

        // Instant hit from bounded in-memory fast cache (0 network, 0 disk, 0 flicker).
        if let Some(cached) = memory_cache_get(&key) {
            if cached.portrait.is_some() {
                self.portrait = cached.portrait;
                self.portrait_id = cached.portrait_id;
                self.signature = cached.signature;
                self.aspect = cached.aspect;
                cx.notify();
            }
            return;
        }

        #[cfg(feature = "online_sources")]
        {
            let generation = self.generation;
            let name_owned = artist_name.trim().to_owned();
            self.task = Some(cx.spawn(async move |owner, cx| {
                let job = meliora_core::RUNTIME
                    .spawn(async move { resolve_artist_visual(key, name_owned).await });
                struct AbortOnDrop(tokio::task::AbortHandle);
                impl Drop for AbortOnDrop {
                    fn drop(&mut self) {
                        self.0.abort();
                    }
                }
                let _abort = AbortOnDrop(job.abort_handle());
                let resolved = job.await.ok().flatten();
                let _ = owner.update(cx, |this, cx| {
                    if this.generation != generation {
                        return;
                    }
                    this.task = None;
                    if let Some(visual) = resolved {
                        this.retire_images();
                        this.portrait = visual.portrait;
                        this.portrait_id = visual.portrait_id;
                        this.signature = visual.signature;
                        this.aspect = visual.aspect;
                        cx.notify();
                    }
                });
            }));
        }
    }
}

impl Drop for ArtistVisualController {
    fn drop(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.task = None;
        self.retire_images();
    }
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba};
    use std::io::Cursor;

    #[test]
    fn apple_music_json_parses_centered_fullscreen_background_and_signature() {
        let html = r#"
        <!doctype html>
        <html><head>
        <script type="application/json" id="serialized-server-data">
        [
          {
            "data": {
              "seoData": {
                "artwork": {
                  "url": "https://is1-ssl.mzstatic.com/image/thumb/Music115/v4/aa/bb/cc/square/{w}x{h}bb.{f}",
                  "width": 1000,
                  "height": 1000
                }
              },
              "sections": [
                {
                  "itemKind": "artistHeader",
                  "items": [
                    {
                      "editorialArtwork": {
                        "bannerUber": {
                          "url": "https://is1-ssl.mzstatic.com/image/thumb/Features126/v4/11/22/33/banner/{w}x{h}sr.jpg",
                          "width": 2400,
                          "height": 1200
                        },
                        "centeredFullscreenBackground": {
                          "template": "https://is1-ssl.mzstatic.com/image/thumb/Features211/v4/44/55/66/hero/{w}x{h}{c}.{f}",
                          "width": 4320,
                          "height": 1080
                        },
                        "artistSignature": {
                          "url": "https://is1-ssl.mzstatic.com/image/thumb/Features211/v4/77/88/99/sig/{w}x{h}bb.jpg",
                          "width": 1200,
                          "height": 300
                        }
                      }
                    }
                  ]
                },
                {
                  "id": "top-songs",
                  "itemKind": "song",
                  "items": [
                    {
                      "artwork": {
                        "url": "https://is1-ssl.mzstatic.com/image/thumb/Music126/v4/song/{w}x{h}bb.jpg"
                      }
                    }
                  ]
                }
              ]
            }
          }
        ]
        </script>
        </head></html>
        "#;

        let extracted = extract_apple_artist_visuals(html);
        assert_eq!(
            extracted.portrait_url.as_deref(),
            Some("https://is1-ssl.mzstatic.com/image/thumb/Features211/v4/44/55/66/hero/1600x1000bb.jpg")
        );
        assert_eq!(
            extracted.signature_url.as_deref(),
            Some("https://is1-ssl.mzstatic.com/image/thumb/Features211/v4/77/88/99/sig/900x260bb.png")
        );
    }

    #[test]
    fn apple_music_json_falls_back_to_banner_uber_and_wordmark() {
        let html = r#"
        <script id="serialized-server-data" type="application/json">
        {
          "data": [{
            "data": {
              "header": {
                "editorialArtwork": {
                  "bannerUber": {
                    "url": "https:\/\/is2-ssl.mzstatic.com\/image\/thumb\/Features\/banner\/{w}x{h}bb.{f}",
                    "width": 2000,
                    "height": 1000
                  },
                  "wordmark": {
                    "template": "https:\/\/is2-ssl.mzstatic.com\/image\/thumb\/Features\/mark\/{w}x{h}{c}.{f}"
                  }
                }
              }
            }
          }]
        }
        </script>
        "#;

        let extracted = extract_apple_artist_visuals(html);
        assert_eq!(
            extracted.portrait_url.as_deref(),
            Some("https://is2-ssl.mzstatic.com/image/thumb/Features/banner/1600x1000bb.jpg")
        );
        assert_eq!(
            extracted.signature_url.as_deref(),
            Some("https://is2-ssl.mzstatic.com/image/thumb/Features/mark/900x260bb.png")
        );
    }

    #[test]
    fn url_template_expansion_handles_wide_square_signature_and_rejects_untrusted_hosts() {
        // Wide editorial template
        assert_eq!(
            expand_apple_artwork_url(
                "https://is1-ssl.mzstatic.com/image/thumb/a/{w}x{h}bb.{f}",
                Some(2400),
                Some(1200),
                false,
                false,
            )
            .as_deref(),
            Some("https://is1-ssl.mzstatic.com/image/thumb/a/1600x1000bb.jpg")
        );
        // Square portrait template
        assert_eq!(
            expand_apple_artwork_url(
                "https://is1-ssl.mzstatic.com/image/thumb/a/{w}x{h}bb.jpg",
                Some(1400),
                Some(1400),
                true,
                false,
            )
            .as_deref(),
            Some("https://is1-ssl.mzstatic.com/image/thumb/a/1400x1400bb.jpg")
        );
        // Signature preserves transparent PNG extension
        assert_eq!(
            expand_apple_artwork_url(
                "https://is1-ssl.mzstatic.com/image/thumb/sig/{w}x{h}{c}.{f}",
                None,
                None,
                true,
                true,
            )
            .as_deref(),
            Some("https://is1-ssl.mzstatic.com/image/thumb/sig/900x260bb.png")
        );
        // Reject untrusted hosts, HTTP, credentials, custom ports, and Apple social cards
        assert_eq!(
            expand_apple_artwork_url(
                "https://evil.mzstatic.com.attacker.invalid/a/{w}x{h}bb.jpg",
                None,
                None,
                true,
                false,
            ),
            None
        );
        assert_eq!(
            expand_apple_artwork_url(
                "http://is1-ssl.mzstatic.com/image/thumb/a/{w}x{h}bb.jpg",
                None,
                None,
                true,
                false,
            ),
            None
        );
        assert_eq!(
            expand_apple_artwork_url(
                "https://user@is1-ssl.mzstatic.com/image/thumb/a/{w}x{h}bb.jpg",
                None,
                None,
                true,
                false,
            ),
            None
        );
        assert_eq!(
            expand_apple_artwork_url(
                "https://is1-ssl.mzstatic.com:8443/image/thumb/a/{w}x{h}bb.jpg",
                None,
                None,
                true,
                false,
            ),
            None
        );
        assert_eq!(
            expand_apple_artwork_url(
                "https://is1-ssl.mzstatic.com/image/thumb/a/1200x630cw.png",
                None,
                None,
                true,
                false,
            ),
            None
        );
    }

    #[test]
    fn cn_storefront_redirect_rewrites_stripped_artist_path() {
        let req_us = Url::parse("https://music.apple.com/us/artist/300117743").unwrap();
        let redir_cn = Url::parse("https://music.apple.com/cn").unwrap();
        let rewritten = rewrite_storefront_redirect(&req_us, &redir_cn, 300117743).unwrap();
        assert_eq!(
            rewritten.as_str(),
            "https://music.apple.com/cn/artist/300117743"
        );

        // Also handles `/cn/new` or `/jp/browse` landing pages.
        let redir_jp = Url::parse("https://music.apple.com/jp/new").unwrap();
        assert_eq!(
            rewrite_storefront_redirect(&req_us, &redir_jp, 300117743)
                .unwrap()
                .as_str(),
            "https://music.apple.com/jp/artist/300117743"
        );

        // Normal slug redirect preserving `/artist/` is NOT rewritten.
        let slug_redir =
            Url::parse("https://music.apple.com/cn/artist/jay-chou/300117743").unwrap();
        assert_eq!(
            rewrite_storefront_redirect(&rewritten, &slug_redir, 300117743),
            None
        );

        // Prevent infinite loop when already requesting `/cn/artist/<id>`.
        assert_eq!(
            rewrite_storefront_redirect(&rewritten, &redir_cn, 300117743),
            None
        );

        // Reject off-domain redirects.
        let evil = Url::parse("https://evil.example.com/cn").unwrap();
        assert_eq!(rewrite_storefront_redirect(&req_us, &evil, 300117743), None);
    }

    #[test]
    fn itunes_artist_and_song_fallback_matching() {
        let artist_json = br#"{
            "resultCount": 2,
            "results": [
                {"artistName": "Other Artist", "artistId": 111, "artistLinkUrl": "https://music.apple.com/us/artist/other/111?uo=4"},
                {"artistName": "Taylor Swift", "artistId": 159260351, "artistLinkUrl": "https://music.apple.com/us/artist/taylor-swift/159260351?uo=4"}
            ]
        }"#;
        let m = parse_itunes_artist_search(artist_json, "  taylor  swift ").unwrap();
        assert_eq!(m.artist_id, 159260351);
        assert!(m.strong_match);
        assert_eq!(
            m.artist_url,
            "https://music.apple.com/us/artist/taylor-swift/159260351"
        );

        let song_json = r#"{
            "resultCount": 3,
            "results": [
                {"artistName": "周杰伦", "artistId": 300117743, "artistViewUrl": "https://music.apple.com/cn/artist/jay-chou/300117743?uo=4"},
                {"artistName": "周杰伦", "artistId": 300117743, "artistViewUrl": "https://music.apple.com/cn/artist/jay-chou/300117743?uo=4"},
                {"artistName": "周杰伦 翻唱", "artistId": 999, "artistViewUrl": "https://music.apple.com/cn/artist/cover/999"}
            ]
        }"#
        .as_bytes();
        let fallback = parse_itunes_song_fallback(song_json, "周杰伦").unwrap();
        assert_eq!(fallback.artist_id, 300117743);
        assert!(fallback.strong_match);
    }

    #[test]
    fn netease_fallback_parses_valid_portrait_and_rejects_default_or_untrusted_host() {
        let valid_json = r#"{
            "code": 200,
            "result": {
                "artists": [
                    {
                        "name": "陈奕迅",
                        "alias": ["Eason Chan"],
                        "picUrl": "http://p1.music.126.net/abc123/999999.jpg?param=200y200"
                    }
                ]
            }
        }"#
        .as_bytes();
        assert_eq!(
            parse_netease_artist_portrait(valid_json, "Eason Chan").as_deref(),
            Some("https://p1.music.126.net/abc123/999999.jpg?param=1200y1200")
        );

        // Skips default blank avatar ID and rejects disallowed host.
        let bad_json = r#"{
            "code": 200,
            "result": {
                "artists": [
                    {
                        "name": "陈奕迅",
                        "picUrl": "https://p1.music.126.net/5639395138885805.jpg",
                        "img1v1Url": "https://evil.example.com/pic.jpg"
                    }
                ]
            }
        }"#
        .as_bytes();
        assert_eq!(parse_netease_artist_portrait(bad_json, "陈奕迅"), None);
    }

    #[test]
    fn decode_portrait_bgra_swaps_red_and_blue_for_gpui_and_clamps_aspect() {
        // Construct a pure red 320x160 PNG (RGBA: R=240, G=30, B=10, A=255).
        let red_rgba = RgbaImage::from_pixel(320, 160, Rgba([240, 30, 10, 255]));
        let mut png_bytes = Vec::new();
        red_rgba
            .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .unwrap();

        let (render_img, aspect) = decode_portrait_bgra(&png_bytes).unwrap();
        assert!((aspect - 2.0).abs() < 0.001);
        let bytes = render_img.as_bytes(0).unwrap();
        // GPUI RenderImage expects BGRA: p[0]=B=10, p[1]=G=30, p[2]=R=240, p[3]=A=255.
        assert_eq!(&bytes[0..4], &[10, 30, 240, 255]);

        // Extreme wide image clamps aspect to MAX_PORTRAIT_ASPECT (2.35).
        let wide = RgbaImage::from_pixel(600, 150, Rgba([50, 100, 200, 255]));
        let mut wide_png = Vec::new();
        wide.write_to(&mut Cursor::new(&mut wide_png), ImageFormat::Png)
            .unwrap();
        let (_, wide_aspect) = decode_portrait_bgra(&wide_png).unwrap();
        assert!((wide_aspect - MAX_PORTRAIT_ASPECT).abs() < 0.001);

        // Square image clamps aspect to MIN_PORTRAIT_ASPECT (1.15).
        let sq = RgbaImage::from_pixel(200, 200, Rgba([50, 100, 200, 255]));
        let mut sq_png = Vec::new();
        sq.write_to(&mut Cursor::new(&mut sq_png), ImageFormat::Png)
            .unwrap();
        let (_, sq_aspect) = decode_portrait_bgra(&sq_png).unwrap();
        assert!((sq_aspect - MIN_PORTRAIT_ASPECT).abs() < 0.001);
    }

    #[test]
    fn cache_key_normalizes_and_disk_prune_enforces_artist_and_byte_limits() {
        let k1 = artist_cache_key("  Jay  Chou ").unwrap();
        let k2 = artist_cache_key("jay chou").unwrap();
        assert_eq!(k1, k2);
        assert_eq!(k1.len(), 32);
        assert!(artist_cache_key("   ").is_none());
        assert!(artist_cache_key("未知艺术家").is_none());

        let dir = std::env::temp_dir().join(format!(
            "listenfree_artist_visual_prune_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        for idx in 0..4 {
            let key = format!("artist{idx:026}");
            fs::write(dir.join(format!("{key}.json")), b"{}").unwrap();
            fs::write(dir.join(format!("{key}_portrait.jpg")), vec![1u8; 64]).unwrap();
            std::thread::sleep(Duration::from_millis(15));
        }

        prune_artist_cache_dir(&dir, 2, 1024 * 1024);
        let remaining_jsons = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".json"))
            .count();
        assert_eq!(remaining_jsons, 2);

        let _ = fs::remove_dir_all(&dir);
    }
}
