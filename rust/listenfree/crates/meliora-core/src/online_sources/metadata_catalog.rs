//! ListenFree metadata-only matching: multi-source public catalog endpoints
//! (NetEase, QQ, KuGou, Kuwo, Migu, iTunes) plus LRCLIB public lyrics search,
//! MusicTag-inspired filename parsing, normalization, and relevance scoring.
//! No audio URLs, accounts, scripts or media authorization.
use super::catalog_search::{self as catalog, CatalogCategory, CatalogError, CatalogProvider};
use chrono::Datelike;
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use tokio::task::JoinSet;
use unicode_normalization::{
    UnicodeNormalization,
    char::{decompose_canonical, is_combining_mark},
};
use url::Url;

const MAX_RESPONSE: usize = 8 * 1024 * 1024;
const MAX_LRCLIB_RESPONSE: usize = 2 * 1024 * 1024;
const SOURCE_SEARCH_TIMEOUT: Duration = Duration::from_secs(8);
const LRCLIB_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Provider {
    All,
    NetEase,
    Qq,
    Kugou,
    Kuwo,
    Migu,
    Itunes,
}

impl Provider {
    pub const ALL_SOURCES: [Self; 6] = [
        Self::NetEase,
        Self::Qq,
        Self::Kugou,
        Self::Kuwo,
        Self::Migu,
        Self::Itunes,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::NetEase => "wy",
            Self::Qq => "tx",
            Self::Kugou => "kg",
            Self::Kuwo => "kw",
            Self::Migu => "mg",
            Self::Itunes => "itunes",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Song {
    pub provider: Provider,
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: Option<u64>,
    pub cover: Option<String>,
    pub year: Option<String>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub genre: Option<String>,
    pub album_artist: Option<String>,
}

impl Song {
    pub fn key(&self) -> String {
        format!("{}:{}", self.provider.id(), self.id)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Seed {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LrclibCandidate {
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: Option<u64>,
    pub synced_lyrics: Option<String>,
    pub plain_lyrics: Option<String>,
    pub instrumental: bool,
}

fn valid_query(q: &str) -> bool {
    !q.trim().is_empty()
        && q.chars().count() <= 200
        && !q.chars().any(char::is_control)
        && !q.starts_with('/')
        && !q.starts_with('\\')
        && !(q.as_bytes().get(1) == Some(&b':')
            && q.as_bytes()
                .get(2)
                .is_some_and(|b| matches!(b, b'/' | b'\\')))
        && !q.contains("://")
}

async fn read_bounded_json(
    mut res: zed_reqwest::Response,
    max_bytes: usize,
) -> Result<Value, CatalogError> {
    if !res.status().is_success() {
        return Err(CatalogError::Http);
    }
    if res
        .content_length()
        .is_some_and(|n| n > max_bytes as u64)
    {
        return Err(CatalogError::Limit);
    }
    let mut data = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| CatalogError::Network)? {
        if chunk.len() > max_bytes.saturating_sub(data.len()) {
            return Err(CatalogError::Limit);
        }
        data.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&data).map_err(|_| CatalogError::UnsupportedResponse)
}

async fn request_netease_detail(url: Url) -> Result<Value, CatalogError> {
    let req = catalog::client()?
        .get(url)
        .header("User-Agent", "ListenFree Next")
        .header("Referer", "https://music.163.com/")
        .timeout(SOURCE_SEARCH_TIMEOUT);
    let res = req.send().await.map_err(|_| CatalogError::Network)?;
    read_bounded_json(res, MAX_RESPONSE).await
}

fn metadata_rows(provider: Provider, page: catalog::CatalogPage) -> Vec<Song> {
    page.rows
        .into_iter()
        .map(|v| Song {
            provider,
            id: v.id,
            title: v.title,
            artist: v.artist,
            album: v.album,
            duration_ms: v.duration_ms,
            cover: v.artwork,
            year: None,
            track_number: None,
            disc_number: None,
            genre: None,
            album_artist: None,
        })
        .collect()
}

fn itunes_cover_url(v: &Value) -> Option<String> {
    let raw = v.as_str()?.trim();
    if raw.is_empty() || raw.len() > 2048 {
        return None;
    }
    let upgraded = if raw.contains("100x100bb.png") {
        raw.replace("100x100bb.png", "1200x1200bb.jpg")
    } else if raw.contains("100x100bb.jpg") {
        raw.replace("100x100bb.jpg", "1200x1200bb.jpg")
    } else if raw.contains("100x100bb") {
        raw.replace("100x100bb", "1200x1200bb")
    } else {
        raw.to_owned()
    };
    let url = Url::parse(&upgraded).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port_or_known_default() != Some(443)
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    let valid_host = matches!(
        host,
        "is1-ssl.mzstatic.com"
            | "is2-ssl.mzstatic.com"
            | "is3-ssl.mzstatic.com"
            | "is4-ssl.mzstatic.com"
            | "is5-ssl.mzstatic.com"
    );
    if !valid_host {
        return None;
    }
    let path = url.path();
    let lower = path.to_ascii_lowercase();
    if !path
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"/_-.=".contains(&b))
        || ![".jpg", ".jpeg", ".png", ".webp"]
            .iter()
            .any(|ext| lower.ends_with(ext))
    {
        return None;
    }
    Some(url.to_string())
}

fn parse_year_prefix(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.len() >= 4 && trimmed.as_bytes()[..4].iter().all(u8::is_ascii_digit) {
        let yr = &trimmed[..4];
        if let Ok(n) = yr.parse::<u32>()
            && (1900..=2100).contains(&n)
        {
            return Some(yr.to_owned());
        }
    }
    None
}

fn parse_positive_u32(v: &Value, max: u32) -> Option<u32> {
    let n = v
        .as_u64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))?;
    let val = u32::try_from(n).ok()?;
    (1..=max).contains(&val).then_some(val)
}

fn parse_itunes_search(root: &Value) -> Result<Vec<Song>, CatalogError> {
    let items = root
        .get("results")
        .and_then(Value::as_array)
        .ok_or(CatalogError::UnsupportedResponse)?;
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(items.len().min(25));
    for v in items.iter().take(40) {
        let kind = v.get("kind").and_then(Value::as_str).unwrap_or("");
        let wrapper = v.get("wrapperType").and_then(Value::as_str).unwrap_or("");
        if !kind.is_empty() && kind != "song" {
            continue;
        }
        if kind.is_empty() && wrapper != "track" {
            continue;
        }
        let Some(id) = v.get("trackId").and_then(catalog::id) else {
            continue;
        };
        if !seen.insert(id.clone()) {
            continue;
        }
        let title = catalog::text(&v["trackName"]);
        if title.is_empty() {
            continue;
        }
        let artist = catalog::text(&v["artistName"]);
        let album = catalog::text(&v["collectionName"]);
        let album_artist = {
            let s = catalog::text(&v["collectionArtistName"]);
            (!s.is_empty()).then_some(s)
        };
        let duration_ms = catalog::number(&v["trackTimeMillis"]).filter(|&d| d > 0);
        let year = v
            .get("releaseDate")
            .and_then(Value::as_str)
            .and_then(parse_year_prefix);
        let track_number = parse_positive_u32(&v["trackNumber"], 999);
        let disc_number = parse_positive_u32(&v["discNumber"], 99);
        let genre = {
            let s = catalog::text(&v["primaryGenreName"]);
            (!s.is_empty()).then_some(s)
        };
        let cover = v
            .get("artworkUrl100")
            .and_then(itunes_cover_url)
            .or_else(|| v.get("artworkUrl60").and_then(itunes_cover_url));
        out.push(Song {
            provider: Provider::Itunes,
            id,
            title,
            artist,
            album,
            duration_ms,
            cover,
            year,
            track_number,
            disc_number,
            genre,
            album_artist,
        });
    }
    Ok(out)
}

async fn search_itunes(query: &str) -> Result<Vec<Song>, CatalogError> {
    let mut url = Url::parse("https://itunes.apple.com/search").expect("static");
    url.query_pairs_mut()
        .append_pair("media", "music")
        .append_pair("entity", "song")
        .append_pair("limit", "25")
        .append_pair("term", query);
    let req = catalog::client()?
        .get(url)
        .header("User-Agent", "ListenFree Next")
        .timeout(SOURCE_SEARCH_TIMEOUT);
    let res = req.send().await.map_err(|_| CatalogError::Network)?;
    let root = read_bounded_json(res, MAX_RESPONSE).await?;
    parse_itunes_search(&root)
}

async fn search_single(provider: Provider, query: &str) -> Result<Vec<Song>, CatalogError> {
    match provider {
        Provider::Itunes => search_itunes(query).await,
        Provider::NetEase => Ok(metadata_rows(
            Provider::NetEase,
            catalog::search(CatalogProvider::Netease, CatalogCategory::Songs, query, 1).await?,
        )),
        Provider::Qq => Ok(metadata_rows(
            Provider::Qq,
            catalog::search(CatalogProvider::Tencent, CatalogCategory::Songs, query, 1).await?,
        )),
        Provider::Kugou => Ok(metadata_rows(
            Provider::Kugou,
            catalog::search(CatalogProvider::Kugou, CatalogCategory::Songs, query, 1).await?,
        )),
        Provider::Kuwo => Ok(metadata_rows(
            Provider::Kuwo,
            catalog::search(CatalogProvider::Kuwo, CatalogCategory::Songs, query, 1).await?,
        )),
        Provider::Migu => Ok(metadata_rows(
            Provider::Migu,
            catalog::search(CatalogProvider::Migu, CatalogCategory::Songs, query, 1).await?,
        )),
        Provider::All => Err(CatalogError::InvalidQuery),
    }
}

pub async fn search(provider: Provider, query: &str) -> Result<Vec<Song>, CatalogError> {
    let query = query.trim();
    if !valid_query(query) {
        return Err(CatalogError::InvalidQuery);
    }
    // Explicit integration-only diagnostic build. No fixture branch exists in
    // ordinary online_sources or the Windows build script.
    #[cfg(feature = "listenfree_source_smoke")]
    if std::env::var("LISTENFREE_METADATA_SMOKE").as_deref() == Ok("1")
        && query == "LF diagnostic match"
    {
        return Ok(diagnostic_rows(if provider == Provider::All {
            Provider::NetEase
        } else {
            provider
        }));
    }

    if provider != Provider::All {
        return search_single(provider, query).await;
    }

    let mut set = JoinSet::new();
    for src in Provider::ALL_SOURCES {
        let q = query.to_owned();
        set.spawn(async move {
            match tokio::time::timeout(SOURCE_SEARCH_TIMEOUT, search_single(src, &q)).await {
                Ok(res) => res,
                Err(_) => Err(CatalogError::Network),
            }
        });
    }

    let mut merged = Vec::new();
    let mut seen = HashSet::new();
    let mut any_ok = false;
    let mut last_err = None;

    while let Some(joined) = set.join_next().await {
        match joined {
            Ok(Ok(rows)) => {
                any_ok = true;
                for song in rows {
                    if seen.insert((song.provider, song.id.clone())) {
                        merged.push(song);
                    }
                }
            }
            Ok(Err(err)) => {
                last_err = Some(err);
            }
            Err(_) => {
                last_err = Some(CatalogError::Network);
            }
        }
    }

    if any_ok {
        Ok(merged)
    } else {
        Err(last_err.unwrap_or(CatalogError::Network))
    }
}

fn apply_netease_detail(enriched: &mut Song, data: &Value) {
    let Some(entry) = data
        .get("songs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|v| v.get("id").and_then(catalog::id).as_deref() == Some(&enriched.id))
    else {
        return;
    };
    if enriched.year.is_none() {
        let publish_ms = entry
            .pointer("/album/publishTime")
            .or_else(|| entry.pointer("/al/publishTime"))
            .or_else(|| entry.get("publishTime"))
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok()))
            })
            .filter(|&ms| ms > 0);
        if let Some(ms) = publish_ms
            && let Some(dt) = chrono::DateTime::from_timestamp_millis(ms)
        {
            let yr = dt.year();
            if (1900..=2100).contains(&yr) {
                enriched.year = Some(yr.to_string());
            }
        }
    }
    if enriched.track_number.is_none() {
        enriched.track_number = entry.get("no").and_then(|v| parse_positive_u32(v, 999));
    }
    if enriched.disc_number.is_none() {
        enriched.disc_number = entry.get("cd").and_then(|v| parse_positive_u32(v, 99));
    }
    if enriched.cover.is_none() {
        enriched.cover = entry
            .pointer("/album/picUrl")
            .or_else(|| entry.pointer("/al/picUrl"))
            .and_then(catalog::artwork);
    }
    if enriched.album_artist.is_none() {
        let album_artist = entry
            .pointer("/album/artist/name")
            .or_else(|| entry.pointer("/album/artists/0/name"))
            .map(catalog::text)
            .filter(|s| !s.is_empty());
        enriched.album_artist = album_artist;
    }
}

/// Fetches public track detail metadata (year, track number, disc number, album
/// artist, and missing cover) when the search result omits them (e.g. NetEase).
pub async fn enrich_song_detail(song: &Song) -> Song {
    let mut enriched = song.clone();
    if enriched.provider != Provider::NetEase
        || enriched.id.is_empty()
        || enriched.id.len() > 64
        || !enriched.id.bytes().all(|b| b.is_ascii_digit())
    {
        return enriched;
    }
    if enriched.year.is_some()
        && enriched.track_number.is_some()
        && enriched.disc_number.is_some()
        && enriched.cover.is_some()
    {
        return enriched;
    }
    let mut url = Url::parse("https://music.163.com/api/song/detail/").expect("static");
    url.query_pairs_mut()
        .append_pair("ids", &format!("[{}]", enriched.id))
        .append_pair("id", &enriched.id);
    if let Ok(data) = request_netease_detail(url).await {
        apply_netease_detail(&mut enriched, &data);
    }
    enriched
}

/// Only the exact candidate's published cover. The original NetEase metadata
/// search may omit artwork, so the fixed public song-detail endpoint is used,
/// with an explicit returned ID check (never a media URL).
pub async fn preview_cover(song: &Song) -> Result<Option<bytes::Bytes>, CatalogError> {
    #[cfg(feature = "listenfree_source_smoke")]
    if std::env::var("LISTENFREE_METADATA_SMOKE").as_deref() == Ok("1")
        && song.id.starts_with("LF-DIAGNOSTIC-")
    {
        let image = image::RgbImage::from_fn(144, 144, |x, y| {
            if (x / 24 + y / 24) % 2 == 0 {
                image::Rgb([18, 110, 190])
            } else {
                image::Rgb([230, 180, 38])
            }
        });
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image)
            .write_to(&mut out, image::ImageFormat::Png)
            .map_err(|_| CatalogError::UnsupportedResponse)?;
        return Ok(Some(out.into_inner().into()));
    }
    let cover = if let Some(url) = song.cover.as_ref() {
        Some(url.clone())
    } else if song.provider == Provider::NetEase
        && song.id.len() <= 64
        && song.id.bytes().all(|b| b.is_ascii_digit())
    {
        let mut url = Url::parse("https://music.163.com/api/song/detail/").expect("static");
        url.query_pairs_mut()
            .append_pair("ids", &format!("[{}]", song.id))
            .append_pair("id", &song.id);
        let data = request_netease_detail(url).await?;
        data.get("songs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|v| v.get("id").and_then(catalog::id).as_deref() == Some(&song.id))
            .and_then(|v| {
                v.pointer("/album/picUrl")
                    .or_else(|| v.pointer("/al/picUrl"))
            })
            .and_then(catalog::artwork)
    } else {
        None
    };
    match cover {
        Some(url) => catalog::fetch_catalog_cover(&url).await,
        None => Ok(None),
    }
}

fn parse_lrclib_search(root: &Value, seed: &Seed) -> Result<Vec<LrclibCandidate>, CatalogError> {
    let items = root
        .as_array()
        .ok_or(CatalogError::UnsupportedResponse)?;
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(items.len().min(25));
    for v in items.iter().take(30) {
        let Some(id) = v.get("id").and_then(Value::as_u64) else {
            continue;
        };
        if !seen.insert(id) {
            continue;
        }
        let instrumental = v
            .get("instrumental")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if instrumental {
            continue;
        }
        let synced_lyrics = v
            .get("syncedLyrics")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 512 * 1024)
            .map(str::to_owned);
        let plain_lyrics = v
            .get("plainLyrics")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 512 * 1024)
            .map(str::to_owned);
        if synced_lyrics.is_none() && plain_lyrics.is_none() {
            continue;
        }
        let title = {
            let t = catalog::text(&v["trackName"]);
            if t.is_empty() {
                catalog::text(&v["name"])
            } else {
                t
            }
        };
        if title.is_empty() {
            continue;
        }
        let artist = catalog::text(&v["artistName"]);
        let album = catalog::text(&v["albumName"]);
        let duration_ms = v
            .get("duration")
            .and_then(Value::as_f64)
            .filter(|d| d.is_finite() && *d > 0.0 && *d < 86_400.0)
            .map(|d| (d * 1000.0).round() as u64);
        out.push(LrclibCandidate {
            id,
            title,
            artist,
            album,
            duration_ms,
            synced_lyrics,
            plain_lyrics,
            instrumental,
        });
    }
    out.sort_by(|a, b| {
        let sa = score_fields(seed, &a.title, &a.artist, &a.album, a.duration_ms);
        let sb = score_fields(seed, &b.title, &b.artist, &b.album, b.duration_ms);
        sb.cmp(&sa)
            .then_with(|| b.synced_lyrics.is_some().cmp(&a.synced_lyrics.is_some()))
    });
    Ok(out)
}

/// Public LRCLIB search (`https://lrclib.net/api/search?q=<query>`), bounded
/// to 10s timeout and 2 MiB JSON payload.
pub async fn search_lrclib(
    query: &str,
    seed: &Seed,
) -> Result<Vec<LrclibCandidate>, CatalogError> {
    let query = query.trim();
    if !valid_query(query) {
        return Err(CatalogError::InvalidQuery);
    }
    let mut url = Url::parse("https://lrclib.net/api/search").expect("static");
    url.query_pairs_mut().append_pair("q", query);
    let req = catalog::client()?
        .get(url)
        .header("User-Agent", "ListenFree Next (https://github.com/listenfree)")
        .timeout(LRCLIB_TIMEOUT);
    let res = req.send().await.map_err(|_| CatalogError::Network)?;
    let root = read_bounded_json(res, MAX_LRCLIB_RESPONSE).await?;
    parse_lrclib_search(&root, seed)
}

#[cfg(feature = "listenfree_source_smoke")]
fn diagnostic_rows(provider: Provider) -> Vec<Song> {
    (1..=2)
        .map(|n| Song {
            provider,
            id: format!("LF-DIAGNOSTIC-{n}"),
            title: format!("[DIAGNOSTIC] Matched title {n}"),
            artist: "Synthetic artist".into(),
            album: "Synthetic album".into(),
            duration_ms: Some(45000),
            cover: None,
            year: Some("2025".into()),
            track_number: Some(n),
            disc_number: Some(1),
            genre: Some("Pop".into()),
            album_artist: Some("Synthetic artist".into()),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Smart Filename Metadata Parser & Placeholder Detection (MusicTag-style)
// ---------------------------------------------------------------------------

pub fn is_placeholder_tag(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower: String = trimmed.nfkc().flat_map(char::to_lowercase).collect();
    let compact = lower.trim();
    if matches!(
        compact,
        "未知歌曲"
            | "未知标题"
            | "未知曲目"
            | "未知艺术家"
            | "未知歌手"
            | "未知专辑"
            | "未知"
            | "无标题"
            | "unknown"
            | "unknown artist"
            | "unknown album"
            | "unknown title"
            | "unknown track"
            | "<unknown>"
            | "[unknown]"
            | "untitled"
            | "no title"
            | "no artist"
            | "none"
    ) {
        return true;
    }
    for prefix in [
        "audio track",
        "audiotrack",
        "track",
        "音轨",
        "曲目",
    ] {
        if let Some(rest) = compact.strip_prefix(prefix) {
            let rest = rest.trim_start_matches([' ', '_', '-', '#', '.']);
            if !rest.is_empty() && rest.len() <= 3 && rest.bytes().all(|b| b.is_ascii_digit()) {
                return true;
            }
        }
    }
    false
}

fn strip_audio_extension(name: &str) -> &str {
    const AUDIO_EXTS: &[&str] = &[
        "flac", "mp3", "m4a", "aac", "ogg", "opus", "wav", "wave", "wv", "ape", "aiff", "aif",
        "aifc", "alac", "wma", "dsf", "dff", "mp4", "m4b", "mpc", "mka", "tak", "tta", "spx",
    ];
    if let Some((stem, ext)) = name.rsplit_once('.')
        && !stem.is_empty()
        && AUDIO_EXTS.iter().any(|e| ext.eq_ignore_ascii_case(e))
    {
        return stem;
    }
    name
}

fn strip_leading_track_index(s: &str) -> &str {
    let trimmed = s.trim_start();
    let bytes = trimmed.as_bytes();
    // Optional CD/Disc prefix: e.g., `1-02 `, `01-02. `, `1-02 - `
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() && i < 3 {
        i += 1;
    }
    if i == 0 || i > 3 {
        return trimmed;
    }
    // Check `disc-track` like `1-02 ` (do not confuse with `01 - Song`)
    let mut idx = i;
    if idx < bytes.len() && bytes[idx] == b'-' {
        let mut j = idx + 1;
        while j < bytes.len() && bytes[j].is_ascii_digit() && (j - idx - 1) < 3 {
            j += 1;
        }
        if j > idx + 1 && j < bytes.len() && !bytes[j].is_ascii_digit() {
            idx = j;
        }
    }
    // After the track digits, require a track separator (`.`, `_`, space+dash, space)
    let rest = &trimmed[idx..];
    if rest.is_empty() {
        return trimmed;
    }
    if let Some(after) = rest.strip_prefix('.') {
        let candidate = after.trim_start_matches([' ', '_', '-']);
        if !candidate.is_empty() {
            return candidate;
        }
    }
    if let Some(after) = rest.strip_prefix('_') {
        let candidate = after.trim_start_matches([' ', '_']);
        if !candidate.is_empty() {
            return candidate;
        }
    }
    let after_ws = rest.trim_start();
    if after_ws.len() < rest.len() {
        // Separated by whitespace; also consume optional `-` / `–` / `—` + whitespace
        for dash in ["-", "–", "—"] {
            if let Some(after_dash) = after_ws.strip_prefix(dash) {
                let candidate = after_dash.trim_start();
                if !candidate.is_empty() {
                    return candidate;
                }
            }
        }
        if !after_ws.is_empty() {
            return after_ws;
        }
    }
    trimmed
}

fn is_audio_noise_token(token: &str) -> bool {
    let t = token.trim().to_ascii_lowercase();
    if t.is_empty() {
        return true;
    }
    if matches!(
        t.as_str(),
        "flac"
            | "mp3"
            | "aac"
            | "alac"
            | "wav"
            | "ape"
            | "ogg"
            | "opus"
            | "dsd"
            | "dsd64"
            | "dsd128"
            | "dsd256"
            | "mqa"
            | "hi"
            | "res"
            | "hires"
            | "hi-res"
            | "lossless"
            | "无损"
            | "無損"
            | "高解析"
            | "母带"
            | "母帶"
            | "臻品母带"
            | "超清母带"
            | "sq"
            | "hq"
            | "hr"
            | "cd"
            | "web"
            | "sacd"
            | "vinyl"
            | "explicit"
            | "clean"
            | "official"
            | "audio"
            | "video"
            | "mv"
            | "lyric"
            | "lyrics"
            | "hd"
            | "4k"
            | "1080p"
            | "final"
            | "master"
            | "dolby"
            | "atmos"
            | "v0"
            | "cbr"
            | "vbr"
            | "rip"
    ) {
        return true;
    }
    if t.ends_with("kbps") || t.ends_with("khz") || t.ends_with("bit") || t.ends_with("hz") {
        let num = t
            .trim_end_matches("kbps")
            .trim_end_matches("khz")
            .trim_end_matches("bit")
            .trim_end_matches("hz");
        if !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            return true;
        }
    }
    if matches!(t.as_str(), "128k" | "192k" | "256k" | "320k" | "24" | "16" | "44.1" | "48" | "96" | "192") {
        return true;
    }
    false
}

fn is_audio_noise_group(inner: &str) -> bool {
    let mut saw_token = false;
    for part in inner.split(|c: char| {
        c.is_whitespace() || matches!(c, '-' | '_' | '/' | '·' | ',' | '+' | '|')
    }) {
        if part.is_empty() {
            continue;
        }
        saw_token = true;
        if !is_audio_noise_token(part) {
            return false;
        }
    }
    saw_token
}

fn strip_bracketed_audio_noise(input: &str) -> String {
    let pairs = [('(', ')'), ('（', '）'), ('[', ']'), ('【', '】')];
    let mut cur = input.to_owned();
    loop {
        let mut changed = false;
        let chars: Vec<(usize, char)> = cur.char_indices().collect();
        let mut i = 0;
        let mut out = String::with_capacity(cur.len());
        while i < chars.len() {
            let (start_byte, ch) = chars[i];
            if let Some((_, close)) = pairs.iter().find(|(o, _)| *o == ch) {
                if let Some(rel_end) = chars[i + 1..].iter().position(|(_, c)| *c == *close) {
                    let end_idx = i + 1 + rel_end;
                    let inner_start = start_byte + ch.len_utf8();
                    let inner_end = chars[end_idx].0;
                    let inner = &cur[inner_start..inner_end];
                    if is_audio_noise_group(inner) {
                        changed = true;
                        out.push(' ');
                        i = end_idx + 1;
                        continue;
                    }
                }
            }
            out.push(ch);
            i += 1;
        }
        cur = out;
        if !changed {
            break;
        }
    }
    cur
}

fn strip_trailing_noise_suffix(input: &str) -> String {
    let mut s = input.trim().to_owned();
    loop {
        let lower = s.to_ascii_lowercase();
        let mut stripped = false;
        for suffix in [
            "_final",
            "-final",
            " final",
            "_master",
            "_lossless",
            "_flac",
            "_mp3",
            "_320k",
            "_320kbps",
            "_hires",
            "_hi-res",
            "_rip",
        ] {
            if lower.ends_with(suffix) && s.len() > suffix.len() {
                s.truncate(s.len() - suffix.len());
                s = s.trim().to_owned();
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }
    s
}

fn collapse_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// MusicTag-style filename metadata parser.
/// Strips directory prefix, audio extension, leading track index (`01. `, `1-02 `),
/// bracketed/trailing audio noise (`[FLAC]`, `(Hi-Res)`, `(320kbps)`, `【无损】`, `_final`),
/// normalizes underscores when no spaces exist, and splits `"Artist - Title"`.
pub fn parse_filename_seed(filename_or_stem: &str) -> (Option<String>, Option<String>) {
    let base = filename_or_stem
        .trim()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim();
    if base.is_empty() || base.starts_with('.') {
        return (None, None);
    }
    let no_ext = strip_audio_extension(base);
    let no_noise = strip_trailing_noise_suffix(&strip_bracketed_audio_noise(no_ext));
    let no_idx = strip_leading_track_index(&no_noise);
    let normalized = if !no_idx.contains(' ') && no_idx.contains('_') {
        no_idx.replace('_', " ")
    } else {
        no_idx.to_owned()
    };
    let cleaned = collapse_spaces(&strip_trailing_noise_suffix(&normalized));
    if cleaned.is_empty() {
        return (None, None);
    }
    for sep in [" - ", " — ", " – "] {
        if let Some((left, right)) = cleaned.split_once(sep) {
            let a = left.trim();
            let t = right.trim();
            if !a.is_empty() && !t.is_empty() {
                return (Some(a.to_owned()), Some(t.to_owned()));
            }
        }
    }
    (None, Some(cleaned))
}

// ---------------------------------------------------------------------------
// MusicTag Normalization, Version Stripping, Multi-Artist & Relevance Scoring
// ---------------------------------------------------------------------------

/// Compact Traditional → Simplified Chinese folding table covering high-frequency
/// CJK music vocabulary, titles, and artist names.
const fn tc_to_sc(c: char) -> char {
    match c {
        '萬' => '万',
        '與' => '与',
        '專' => '专',
        '業' => '业',
        '叢' => '丛',
        '東' => '东',
        '絲' => '丝',
        '兩' => '两',
        '嚴' => '严',
        '喪' => '丧',
        '個' => '个',
        '臨' => '临',
        '為' => '为',
        '麗' => '丽',
        '舉' => '举',
        '義' => '义',
        '烏' => '乌',
        '樂' => '乐',
        '習' => '习',
        '鄉' => '乡',
        '書' => '书',
        '買' => '买',
        '亂' => '乱',
        '爭' => '争',
        '於' => '于',
        '雲' => '云',
        '亞' => '亚',
        '產' => '产',
        '親' => '亲',
        '億' => '亿',
        '僅' => '仅',
        '從' => '从',
        '倫' => '伦',
        '艙' => '舱',
        '優' => '优',
        '會' => '会',
        '傳' => '传',
        '傷' => '伤',
        '偽' => '伪',
        '伴' => '伴',
        '體' => '体',
        '餘' => '余',
        '傑' => '杰',
        '們' => '们',
        '價' => '价',
        '眾' => '众',
        '兒' => '儿',
        '黨' => '党',
        '蘭' => '兰',
        '關' => '关',
        '興' => '兴',
        '茲' => '兹',
        '養' => '养',
        '獸' => '兽',
        '內' => '内',
        '寫' => '写',
        '軍' => '军',
        '農' => '农',
        '決' => '决',
        '況' => '况',
        '凍' => '冻',
        '淨' => '净',
        '凄' => '凄',
        '涼' => '凉',
        '準' => '准',
        '幾' => '几',
        '鳳' => '凤',
        '憑' => '凭',
        '凱' => '凯',
        '擊' => '击',
        '劃' => '划',
        '劉' => '刘',
        '則' => '则',
        '剛' => '刚',
        '創' => '创',
        '刪' => '删',
        '別' => '别',
        '制' => '制',
        '劇' => '剧',
        '劍' => '剑',
        '劑' => '剂',
        '勸' => '劝',
        '辦' => '办',
        '務' => '务',
        '動' => '动',
        '勵' => '励',
        '勁' => '劲',
        '勞' => '劳',
        '勢' => '势',
        '區' => '区',
        '醫' => '医',
        '華' => '华',
        '協' => '协',
        '單' => '单',
        '賣' => '卖',
        '衛' => '卫',
        '卻' => '却',
        '廠' => '厂',
        '廳' => '厅',
        '歷' => '历',
        '曆' => '历',
        '壓' => '压',
        '厭' => '厌',
        '雙' => '双',
        '發' => '发',
        '髮' => '发',
        '變' => '变',
        '敘' => '叙',
        '疊' => '叠',
        '隻' => '只',
        '葉' => '叶',
        '號' => '号',
        '嘆' => '叹',
        '聽' => '听',
        '啟' => '启',
        '吳' => '吴',
        '員' => '员',
        '鳴' => '鸣',
        '詠' => '咏',
        '響' => '响',
        '啞' => '哑',
        '喚' => '唤',
        '喬' => '乔',
        '囉' => '啰',
        '園' => '园',
        '圓' => '圆',
        '圖' => '图',
        '團' => '团',
        '圍' => '围',
        '國' => '国',
        '聖' => '圣',
        '場' => '场',
        '壞' => '坏',
        '塊' => '块',
        '堅' => '坚',
        '壇' => '坛',
        '執' => '执',
        '報' => '报',
        '塵' => '尘',
        '墊' => '垫',
        '墜' => '坠',
        '墮' => '堕',
        '牆' => '墙',
        '聲' => '声',
        '處' => '处',
        '備' => '备',
        '複' => '复',
        '復' => '复',
        '夠' => '够',
        '夢' => '梦',
        '夥' => '伙',
        '夾' => '夹',
        '奪' => '夺',
        '奮' => '奋',
        '獎' => '奖',
        '奧' => '奥',
        '妳' => '你',
        '妝' => '妆',
        '媽' => '妈',
        '娛' => '娱',
        '嬰' => '婴',
        '孫' => '孙',
        '學' => '学',
        '寧' => '宁',
        '寶' => '宝',
        '實' => '实',
        '寵' => '宠',
        '審' => '审',
        '寬' => '宽',
        '尋' => '寻',
        '導' => '导',
        '對' => '对',
        '將' => '将',
        '爾' => '尔',
        '層' => '层',
        '屬' => '属',
        '岡' => '冈',
        '島' => '岛',
        '峽' => '峡',
        '嵐' => '岚',
        '嶺' => '岭',
        '嶽' => '岳',
        '嶼' => '屿',
        '巔' => '颠',
        '歲' => '岁',
        '師' => '师',
        '帳' => '帐',
        '帶' => '带',
        '幫' => '帮',
        '廣' => '广',
        '莊' => '庄',
        '慶' => '庆',
        '廬' => '庐',
        '庫' => '库',
        '應' => '应',
        '廢' => '废',
        '開' => '开',
        '異' => '异',
        '棄' => '弃',
        '張' => '张',
        '強' => '强',
        '彈' => '弹',
        '彎' => '弯',
        '歸' => '归',
        '當' => '当',
        '錄' => '录',
        '彥' => '彦',
        '徹' => '彻',
        '徑' => '径',
        '徵' => '征',
        '憶' => '忆',
        '態' => '态',
        '懷' => '怀',
        '懸' => '悬',
        '戀' => '恋',
        '懼' => '惧',
        '慘' => '惨',
        '懲' => '惩',
        '懶' => '懒',
        '憂' => '忧',
        '憊' => '惫',
        '憲' => '宪',
        '愛' => '爱',
        '慣' => '惯',
        '慮' => '虑',
        '慾' => '欲',
        '憐' => '怜',
        '憤' => '愤',
        '戲' => '戏',
        '戰' => '战',
        '戶' => '户',
        '拋' => '抛',
        '擁' => '拥',
        '擇' => '择',
        '擋' => '挡',
        '擔' => '担',
        '據' => '据',
        '擠' => '挤',
        '擬' => '拟',
        '擴' => '扩',
        '擺' => '摆',
        '擾' => '扰',
        '攝' => '摄',
        '攤' => '摊',
        '攪' => '搅',
        '攬' => '揽',
        '敗' => '败',
        '數' => '数',
        '敵' => '敌',
        '斷' => '断',
        '無' => '无',
        '舊' => '旧',
        '時' => '时',
        '晉' => '晋',
        '晝' => '昼',
        '暈' => '晕',
        '暉' => '晖',
        '暢' => '畅',
        '暫' => '暂',
        '曉' => '晓',
        '曖' => '暧',
        '曠' => '旷',
        '朧' => '胧',
        '極' => '极',
        '構' => '构',
        '槍' => '枪',
        '楓' => '枫',
        '榮' => '荣',
        '樓' => '楼',
        '標' => '标',
        '樞' => '枢',
        '樣' => '样',
        '樹' => '树',
        '樸' => '朴',
        '橋' => '桥',
        '機' => '机',
        '橫' => '横',
        '檔' => '档',
        '檢' => '检',
        '欄' => '栏',
        '權' => '权',
        '楊' => '杨',
        '歡' => '欢',
        '殘' => '残',
        '殞' => '陨',
        '殺' => '杀',
        '毀' => '毁',
        '畢' => '毕',
        '氣' => '气',
        '匯' => '汇',
        '漢' => '汉',
        '沒' => '没',
        '溝' => '沟',
        '溫' => '温',
        '滄' => '沧',
        '滅' => '灭',
        '滿' => '满',
        '漁' => '渔',
        '漸' => '渐',
        '潔' => '洁',
        '潛' => '潜',
        '潤' => '润',
        '潰' => '溃',
        '澤' => '泽',
        '濃' => '浓',
        '濟' => '济',
        '濤' => '涛',
        '濫' => '滥',
        '濱' => '滨',
        '濾' => '滤',
        '瀉' => '泻',
        '瀏' => '浏',
        '瀕' => '濒',
        '瀟' => '潇',
        '瀧' => '泷',
        '瀨' => '濑',
        '灘' => '滩',
        '灣' => '湾',
        '淚' => '泪',
        '災' => '灾',
        '煙' => '烟',
        '煩' => '烦',
        '煥' => '焕',
        '煉' => '炼',
        '熱' => '热',
        '燈' => '灯',
        '燒' => '烧',
        '燙' => '烫',
        '營' => '营',
        '燦' => '灿',
        '燭' => '烛',
        '爐' => '炉',
        '爛' => '烂',
        '爺' => '爷',
        '牽' => '牵',
        '狀' => '状',
        '猶' => '犹',
        '獨' => '独',
        '獄' => '狱',
        '獅' => '狮',
        '獵' => '猎',
        '獻' => '献',
        '瑪' => '玛',
        '現' => '现',
        '瑋' => '玮',
        '瑤' => '瑶',
        '瑣' => '琐',
        '環' => '环',
        '璽' => '玺',
        '瓊' => '琼',
        '畫' => '画',
        '療' => '疗',
        '瘋' => '疯',
        '癡' => '痴',
        '盡' => '尽',
        '監' => '监',
        '盤' => '盘',
        '盧' => '卢',
        '睜' => '睁',
        '瞞' => '瞒',
        '瞭' => '了',
        '碼' => '码',
        '確' => '确',
        '礙' => '碍',
        '礦' => '矿',
        '礫' => '砾',
        '禮' => '礼',
        '禱' => '祷',
        '種' => '种',
        '稱' => '称',
        '穩' => '稳',
        '積' => '积',
        '穎' => '颖',
        '窮' => '穷',
        '窺' => '窥',
        '竄' => '窜',
        '竅' => '窍',
        '競' => '竞',
        '筆' => '笔',
        '籌' => '筹',
        '簽' => '签',
        '簡' => '简',
        '簫' => '箫',
        '籃' => '篮',
        '籟' => '籁',
        '籠' => '笼',
        '籬' => '篱',
        '範' => '范',
        '粵' => '粤',
        '糧' => '粮',
        '紀' => '纪',
        '約' => '约',
        '紅' => '红',
        '級' => '级',
        '純' => '纯',
        '紙' => '纸',
        '紛' => '纷',
        '紡' => '纺',
        '緊' => '紧',
        '細' => '细',
        '紳' => '绅',
        '紹' => '绍',
        '終' => '终',
        '組' => '组',
        '絆' => '绊',
        '結' => '结',
        '絕' => '绝',
        '給' => '给',
        '統' => '统',
        '經' => '经',
        '綜' => '综',
        '綠' => '绿',
        '維' => '维',
        '綱' => '纲',
        '網' => '网',
        '綴' => '缀',
        '綵' => '彩',
        '綸' => '纶',
        '綿' => '绵',
        '緒' => '绪',
        '線' => '线',
        '締' => '缔',
        '緣' => '缘',
        '編' => '编',
        '緩' => '缓',
        '緬' => '缅',
        '緯' => '纬',
        '練' => '练',
        '縛' => '缚',
        '縣' => '县',
        '縫' => '缝',
        '縮' => '缩',
        '縱' => '纵',
        '總' => '总',
        '績' => '绩',
        '繃' => '绷',
        '織' => '织',
        '繞' => '绕',
        '繪' => '绘',
        '繫' => '系',
        '繭' => '茧',
        '繳' => '缴',
        '繼' => '继',
        '續' => '续',
        '纏' => '缠',
        '纖' => '纤',
        '纜' => '缆',
        '羅' => '罗',
        '罰' => '罚',
        '罵' => '骂',
        '罷' => '罢',
        '羈' => '羁',
        '聞' => '闻',
        '聯' => '联',
        '聰' => '聪',
        '職' => '职',
        '肅' => '肃',
        '勝' => '胜',
        '脫' => '脱',
        '腦' => '脑',
        '腳' => '脚',
        '腸' => '肠',
        '騰' => '腾',
        '膩' => '腻',
        '臉' => '脸',
        '臘' => '腊',
        '臟' => '脏',
        '臺' => '台',
        '艦' => '舰',
        '艱' => '艰',
        '艷' => '艳',
        '藝' => '艺',
        '節' => '节',
        '葦' => '苇',
        '蒼' => '苍',
        '蘇' => '苏',
        '蘋' => '苹',
        '菸' => '烟',
        '蔥' => '葱',
        '蓋' => '盖',
        '蓮' => '莲',
        '藍' => '蓝',
        '藥' => '药',
        '蕭' => '萧',
        '薩' => '萨',
        '虛' => '虚',
        '虧' => '亏',
        '蛻' => '蜕',
        '螢' => '萤',
        '蟲' => '虫',
        '蠻' => '蛮',
        '補' => '补',
        '裝' => '装',
        '裡' => '里',
        '裏' => '里',
        '製' => '制',
        '褲' => '裤',
        '襲' => '袭',
        '襯' => '衬',
        '見' => '见',
        '規' => '规',
        '視' => '视',
        '覺' => '觉',
        '覽' => '览',
        '觀' => '观',
        '觸' => '触',
        '計' => '计',
        '訂' => '订',
        '訊' => '讯',
        '討' => '讨',
        '訓' => '训',
        '託' => '托',
        '記' => '记',
        '設' => '设',
        '許' => '许',
        '訴' => '诉',
        '診' => '诊',
        '詞' => '词',
        '詢' => '询',
        '試' => '试',
        '詩' => '诗',
        '話' => '话',
        '該' => '该',
        '詳' => '详',
        '誇' => '夸',
        '誌' => '志',
        '認' => '认',
        '誕' => '诞',
        '語' => '语',
        '誤' => '误',
        '說' => '说',
        '誰' => '谁',
        '課' => '课',
        '調' => '调',
        '談' => '谈',
        '請' => '请',
        '論' => '论',
        '謎' => '谜',
        '謝' => '谢',
        '謠' => '谣',
        '謙' => '谦',
        '謹' => '谨',
        '證' => '证',
        '識' => '识',
        '譜' => '谱',
        '譚' => '谭',
        '譯' => '译',
        '議' => '议',
        '護' => '护',
        '讀' => '读',
        '讓' => '让',
        '讚' => '赞',
        '貝' => '贝',
        '負' => '负',
        '財' => '财',
        '貢' => '贡',
        '貧' => '贫',
        '貨' => '货',
        '貫' => '贯',
        '責' => '责',
        '貯' => '贮',
        '貴' => '贵',
        '貸' => '贷',
        '費' => '费',
        '貼' => '贴',
        '貿' => '贸',
        '賀' => '贺',
        '資' => '资',
        '賈' => '贾',
        '賞' => '赏',
        '賢' => '贤',
        '賦' => '赋',
        '質' => '质',
        '賴' => '赖',
        '賺' => '赚',
        '賽' => '赛',
        '贈' => '赠',
        '贊' => '赞',
        '贏' => '赢',
        '贖' => '赎',
        '趕' => '赶',
        '趙' => '赵',
        '趨' => '趋',
        '躍' => '跃',
        '車' => '车',
        '軌' => '轨',
        '軒' => '轩',
        '軟' => '软',
        '較' => '较',
        '載' => '载',
        '輔' => '辅',
        '輕' => '轻',
        '輝' => '辉',
        '輩' => '辈',
        '輪' => '轮',
        '輯' => '辑',
        '輸' => '输',
        '轉' => '转',
        '轟' => '轰',
        '辭' => '辞',
        '迴' => '回',
        '這' => '这',
        '連' => '连',
        '進' => '进',
        '遊' => '游',
        '運' => '运',
        '過' => '过',
        '達' => '达',
        '違' => '违',
        '遙' => '遥',
        '遜' => '逊',
        '遠' => '远',
        '適' => '适',
        '遲' => '迟',
        '遷' => '迁',
        '選' => '选',
        '遺' => '遗',
        '邁' => '迈',
        '還' => '还',
        '邊' => '边',
        '邏' => '逻',
        '鄧' => '邓',
        '鄭' => '郑',
        '鄰' => '邻',
        '釋' => '释',
        '釐' => '厘',
        '針' => '针',
        '釣' => '钓',
        '鈴' => '铃',
        '銀' => '银',
        '銅' => '铜',
        '銘' => '铭',
        '銷' => '销',
        '鋒' => '锋',
        '錯' => '错',
        '鋼' => '钢',
        '錢' => '钱',
        '錦' => '锦',
        '錫' => '锡',
        '鍵' => '键',
        '鍾' => '钟',
        '鐘' => '钟',
        '鎖' => '锁',
        '鎮' => '镇',
        '鏡' => '镜',
        '鐵' => '铁',
        '鑒' => '鉴',
        '鑽' => '钻',
        '長' => '长',
        '門' => '门',
        '閃' => '闪',
        '閉' => '闭',
        '問' => '问',
        '閒' => '闲',
        '間' => '间',
        '悶' => '闷',
        '閩' => '闽',
        '閣' => '阁',
        '閱' => '阅',
        '闡' => '阐',
        '闊' => '阔',
        '陣' => '阵',
        '陰' => '阴',
        '陳' => '陈',
        '陸' => '陆',
        '陽' => '阳',
        '階' => '阶',
        '際' => '际',
        '隨' => '随',
        '隱' => '隐',
        '雜' => '杂',
        '雞' => '鸡',
        '離' => '离',
        '難' => '难',
        '電' => '电',
        '霧' => '雾',
        '靈' => '灵',
        '靜' => '静',
        '靚' => '靓',
        '頁' => '页',
        '頂' => '顶',
        '項' => '项',
        '順' => '顺',
        '須' => '须',
        '預' => '预',
        '頑' => '顽',
        '頒' => '颁',
        '頓' => '顿',
        '頗' => '颇',
        '領' => '领',
        '頭' => '头',
        '頻' => '频',
        '顆' => '颗',
        '題' => '题',
        '額' => '额',
        '顏' => '颜',
        '顔' => '颜',
        '願' => '愿',
        '顛' => '颠',
        '類' => '类',
        '顧' => '顾',
        '顯' => '显',
        '風' => '风',
        '飄' => '飘',
        '飛' => '飞',
        '飲' => '饮',
        '飯' => '饭',
        '飾' => '饰',
        '餅' => '饼',
        '館' => '馆',
        '馬' => '马',
        '駐' => '驻',
        '駕' => '驾',
        '駛' => '驶',
        '駝' => '驼',
        '駭' => '骇',
        '駿' => '骏',
        '騎' => '骑',
        '騙' => '骗',
        '騷' => '骚',
        '驅' => '驱',
        '驕' => '骄',
        '驗' => '验',
        '驚' => '惊',
        '驛' => '驿',
        '驟' => '骤',
        '駒' => '驹',
        '鬆' => '松',
        '鬧' => '闹',
        '鬱' => '郁',
        '魚' => '鱼',
        '魯' => '鲁',
        '鮮' => '鲜',
        '鯨' => '鲸',
        '鳥' => '鸟',
        '鴉' => '鸦',
        '鴨' => '鸭',
        '鴻' => '鸿',
        '鴿' => '鸽',
        '鵝' => '鹅',
        '鵲' => '鹊',
        '鵬' => '鹏',
        '鶴' => '鹤',
        '鷹' => '鹰',
        '麥' => '麦',
        '麵' => '面',
        '黃' => '黄',
        '點' => '点',
        '齊' => '齐',
        '齋' => '斋',
        '齒' => '齿',
        '齡' => '龄',
        '龍' => '龙',
        '龜' => '龟',
        _ => c,
    }
}

fn is_kana_or_hangul(c: char) -> bool {
    matches!(
        c as u32,
        0x3040..=0x30FF | 0x31F0..=0x31FF | 0xAC00..=0xD7AF | 0x1100..=0x11FF
    )
}

fn normalize(s: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    let mut emit = |ch: char| {
        if matches!(ch, '\'' | '\u{2019}' | '\x60') || is_combining_mark(ch) {
            return;
        }
        let ch = tc_to_sc(ch);
        if ch.is_alphanumeric() {
            if space && !out.is_empty() {
                out.push(' ');
            }
            out.push(ch);
            space = false;
        } else {
            space = true;
        }
    };
    for c in s.nfkc().take(4096) {
        if is_combining_mark(c) {
            continue;
        }
        if !c.is_ascii() && !is_kana_or_hangul(c) {
            decompose_canonical(c, |d| {
                if !is_combining_mark(d) {
                    for lc in d.to_lowercase() {
                        emit(lc);
                    }
                }
            });
        } else {
            for lc in c.to_lowercase() {
                emit(lc);
            }
        }
    }
    out
}

fn similarity(a: &str, b: &str) -> f64 {
    let (na, nb) = (normalize(a), normalize(b));
    if na.is_empty() || nb.is_empty() {
        return 0.0;
    }
    if na == nb {
        return 1.0;
    }
    let chars = |s: &str| s.chars().filter(|c| *c != ' ').collect::<Vec<_>>();
    let (ca, cb) = (chars(&na), chars(&nb));
    if ca.is_empty() || cb.is_empty() {
        return 0.0;
    }
    if ca == cb {
        return 1.0;
    }
    // 1-char CJK / short title fix: bigram window is empty when len < 2.
    if ca.len() < 2 || cb.len() < 2 {
        let (short, long) = if ca.len() <= cb.len() {
            (&ca, &cb)
        } else {
            (&cb, &ca)
        };
        if long.contains(&short[0]) {
            return (2.0 / (1.0 + long.len() as f64)).max(0.45);
        }
        return 0.0;
    }
    let mut counts = HashMap::new();
    for pair in ca.windows(2) {
        *counts.entry((pair[0], pair[1])).or_insert(0usize) += 1;
    }
    let mut matches = 0;
    for pair in cb.windows(2) {
        if let Some(n) = counts.get_mut(&(pair[0], pair[1]))
            && *n > 0
        {
            *n -= 1;
            matches += 1;
        }
    }
    2.0 * matches as f64 / ((ca.len() - 1) + (cb.len() - 1)) as f64
}

const CJK_VERSION_SUFFIXES: &[&str] = &[
    "现场版",
    "纯音乐",
    "伴奏版",
    "重制版",
    "完整版",
    "正式版",
    "吉他版",
    "钢琴版",
    "粤语版",
    "国语版",
    "主题曲",
    "片尾曲",
    "片头曲",
    "插曲",
    "伴奏",
    "现场",
    "重制",
    "翻唱",
    "铃声",
    "原版",
];

fn is_english_version_word(word: &str) -> bool {
    matches!(
        word,
        "live"
            | "remaster"
            | "remastered"
            | "instrumental"
            | "karaoke"
            | "acoustic"
            | "mono"
            | "stereo"
            | "radioedit"
            | "extended"
            | "mix"
            | "remix"
            | "dj"
            | "cover"
            | "demo"
            | "version"
            | "ver"
            | "feat"
            | "ft"
            | "ost"
            | "edit"
            | "ringtone"
    )
}

fn is_unwanted_version_tag(tag: &str) -> bool {
    matches!(
        tag,
        "dj" | "remix"
            | "cover"
            | "karaoke"
            | "instrumental"
            | "ringtone"
            | "翻唱"
            | "伴奏"
            | "伴奏版"
            | "铃声"
            | "纯音乐"
    )
}

fn extract_version_tags_from_text(text: &str, versions: &mut Vec<String>) {
    let norm = normalize(text).replace("radio edit", "radioedit");
    for word in norm.split_whitespace() {
        if is_english_version_word(word) {
            versions.push(word.to_owned());
            continue;
        }
        let mut matched_cjk = false;
        for &kw in CJK_VERSION_SUFFIXES {
            if word.contains(kw) {
                versions.push(kw.to_owned());
                matched_cjk = true;
            }
        }
        // Catch compact patterns like `dj版` or `remix版`.
        if !matched_cjk {
            if word.starts_with("dj") && word.chars().count() <= 4 {
                versions.push("dj".to_owned());
            } else if word.contains("remix") {
                versions.push("remix".to_owned());
            } else if word.contains("cover") {
                versions.push("cover".to_owned());
            } else if word.contains("live") {
                versions.push("live".to_owned());
            }
        }
    }
}

fn split_bracketed_segments(s: &str) -> (String, Vec<String>) {
    let pairs = [('(', ')'), ('（', '）'), ('[', ']'), ('【', '】')];
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut outside = String::with_capacity(s.len());
    let mut brackets = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let (start_byte, ch) = chars[i];
        if let Some((_, close)) = pairs.iter().find(|(o, _)| *o == ch) {
            if let Some(rel_end) = chars[i + 1..].iter().position(|(_, c)| *c == *close) {
                let end_idx = i + 1 + rel_end;
                let inner_start = start_byte + ch.len_utf8();
                let inner_end = chars[end_idx].0;
                brackets.push(s[inner_start..inner_end].to_owned());
                outside.push(' ');
                i = end_idx + 1;
                continue;
            }
        }
        outside.push(ch);
        i += 1;
    }
    if normalize(&outside).is_empty() {
        // The entire title was inside brackets (e.g. "(Everything I Do)").
        (s.to_owned(), Vec::new())
    } else {
        (outside, brackets)
    }
}

fn strip_versions(s: &str) -> (String, Vec<String>) {
    let (outside, brackets) = split_bracketed_segments(s);
    let mut versions = Vec::new();
    for inner in &brackets {
        extract_version_tags_from_text(inner, &mut versions);
    }

    let normalized = normalize(&outside).replace("radio edit", "radioedit");
    let mut base = Vec::new();
    for raw_word in normalized.split_whitespace() {
        if is_english_version_word(raw_word) {
            versions.push(raw_word.to_owned());
            continue;
        }
        if CJK_VERSION_SUFFIXES.contains(&raw_word) {
            versions.push(raw_word.to_owned());
            continue;
        }
        // Strip unspaced trailing CJK version suffixes (e.g., "稻香现场版" -> "稻香").
        let mut word = raw_word;
        loop {
            let mut trimmed_any = false;
            for &suffix in CJK_VERSION_SUFFIXES {
                if let Some(prefix) = word.strip_suffix(suffix)
                    && !prefix.is_empty()
                {
                    versions.push(suffix.to_owned());
                    word = prefix;
                    trimmed_any = true;
                    break;
                }
            }
            if !trimmed_any {
                break;
            }
        }
        if !word.is_empty() {
            base.push(word.to_owned());
        }
    }
    versions.sort();
    versions.dedup();
    (base.join(" "), versions)
}

fn split_artists(raw: &str) -> Vec<String> {
    let mut replaced = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if matches!(ch, '/' | '、' | ',' | '，' | '&' | '＆' | '×' | ';' | '；') {
            replaced.push('\n');
        } else {
            replaced.push(ch);
        }
    }
    let mut tokens = Vec::new();
    for seg in replaced.split('\n') {
        // Also split on space-delimited `feat.` / `ft.` / `and` / `with` / `x`.
        let mut cur = Vec::new();
        for w in seg.split_whitespace() {
            let lw = w.trim_end_matches('.').to_ascii_lowercase();
            if matches!(lw.as_str(), "feat" | "ft" | "featuring" | "and" | "with" | "x") {
                if !cur.is_empty() {
                    let norm = normalize(&cur.join(" "));
                    if !norm.is_empty() && !tokens.contains(&norm) {
                        tokens.push(norm);
                    }
                    cur.clear();
                }
            } else {
                cur.push(w);
            }
        }
        if !cur.is_empty() {
            let norm = normalize(&cur.join(" "));
            if !norm.is_empty() && !tokens.contains(&norm) {
                tokens.push(norm);
            }
        }
    }
    tokens
}

fn artist_similarity(a: &str, b: &str) -> f64 {
    let direct = similarity(a, b);
    if direct >= 0.999 {
        return 1.0;
    }
    let pa = split_artists(a);
    let pb = split_artists(b);
    if pa.is_empty() || pb.is_empty() {
        return direct;
    }
    let avg_a = pa
        .iter()
        .map(|x| {
            pb.iter()
                .map(|y| similarity(x, y))
                .fold(0.0_f64, f64::max)
        })
        .sum::<f64>()
        / pa.len() as f64;
    let avg_b = pb
        .iter()
        .map(|y| {
            pa.iter()
                .map(|x| similarity(x, y))
                .fold(0.0_f64, f64::max)
        })
        .sum::<f64>()
        / pb.len() as f64;
    let set_sim = 0.65 * avg_a.max(avg_b) + 0.35 * avg_a.min(avg_b);
    direct.max(set_sim)
}

fn title_similarity(wanted: &str, found: &str) -> f64 {
    let (a, av) = strip_versions(wanted);
    let (b, bv) = strip_versions(found);
    let raw = similarity(wanted, found);
    let base = similarity(&a, &b);
    let has_unwanted_extra = bv
        .iter()
        .any(|v| is_unwanted_version_tag(v) && !av.contains(v));
    if has_unwanted_extra {
        return (raw.max(base) - 0.30).max(0.0);
    }
    let penalty = if av == bv { 0.0 } else { 0.18 };
    raw.max((base - penalty).max(0.0))
}

fn duration_similarity(wanted_ms: Option<u64>, found_ms: Option<u64>) -> f64 {
    match (wanted_ms, found_ms) {
        (Some(a), Some(b)) if a > 0 && b > 0 => {
            let d = a.abs_diff(b) as f64 / 1000.0;
            if d <= 2.0 {
                1.0
            } else if d <= 5.0 {
                0.9
            } else if d <= 10.0 {
                0.7
            } else if d <= 20.0 {
                0.35
            } else {
                (1.0 - d / (a.max(b) as f64 / 1000.0) * 3.0).max(0.0)
            }
        }
        _ => 0.55,
    }
}

/// Weighted title, multi-artist, duration and album relevance (0..=100).
pub fn score(seed: &Seed, song: &Song) -> u8 {
    score_fields(seed, &song.title, &song.artist, &song.album, song.duration_ms)
}

pub fn score_fields(
    seed: &Seed,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: Option<u64>,
) -> u8 {
    let title_sim = title_similarity(&seed.title, title);
    let artist_sim = if seed.artist.trim().is_empty()
        || artist.trim().is_empty()
        || is_placeholder_tag(&seed.artist)
    {
        0.55
    } else {
        artist_similarity(&seed.artist, artist)
    };
    let album_sim = if seed.album.trim().is_empty()
        || album.trim().is_empty()
        || is_placeholder_tag(&seed.album)
    {
        0.55
    } else {
        similarity(&seed.album, album)
    };
    let duration = duration_similarity(seed.duration_ms, duration_ms);
    (title_sim * 45.0 + artist_sim * 25.0 + duration * 22.0 + album_sim * 8.0)
        .round()
        .clamp(0.0, 100.0) as u8
}

/// Dynamic scoring that adapts when `seed.title` is missing/placeholder OR
/// when the user manually edited `active_query` away from the initial seed.
pub fn score_with_query(seed: &Seed, active_query: &str, song: &Song) -> u8 {
    let norm_query = normalize(active_query);
    if norm_query.is_empty() {
        return score(seed, song);
    }
    let clean_seed_title = if is_placeholder_tag(&seed.title) {
        ""
    } else {
        seed.title.trim()
    };
    let clean_seed_artist = if is_placeholder_tag(&seed.artist) {
        ""
    } else {
        seed.artist.trim()
    };
    let wanted_title = normalize(clean_seed_title);
    let wanted_artist = normalize(clean_seed_artist);
    let seed_missing = wanted_title.is_empty();
    let query_matches_seed = !seed_missing
        && (norm_query == wanted_title
            || norm_query == format!("{wanted_title} {wanted_artist}").trim()
            || norm_query == format!("{wanted_artist} {wanted_title}").trim());

    if !seed_missing && query_matches_seed {
        return score(seed, song);
    }

    let (parsed_a, parsed_b) = parse_filename_seed(active_query);
    let duration = duration_similarity(seed.duration_ms, song.duration_ms);
    let (_, qv) = strip_versions(active_query);
    let (_, sv) = strip_versions(&song.title);
    let unwanted_penalty = if sv
        .iter()
        .any(|v| is_unwanted_version_tag(v) && !qv.contains(v))
    {
        24.0
    } else {
        0.0
    };

    if let (Some(left), Some(right)) = (&parsed_a, &parsed_b) {
        let seed_at = Seed {
            title: right.clone(),
            artist: left.clone(),
            album: String::new(),
            duration_ms: seed.duration_ms,
        };
        let seed_ta = Seed {
            title: left.clone(),
            artist: right.clone(),
            album: String::new(),
            duration_ms: seed.duration_ms,
        };
        let field_best = score(&seed_at, song).max(score(&seed_ta, song));
        // If duration matched and both title+artist matched cleanly, allow up to 100
        // even without an album tag in the query.
        let bonus_best = {
            let ta_sim = title_similarity(&seed_at.title, &song.title) * 0.65
                + artist_similarity(&seed_at.artist, &song.artist) * 0.35;
            let at_sim = title_similarity(&seed_ta.title, &song.title) * 0.65
                + artist_similarity(&seed_ta.artist, &song.artist) * 0.35;
            let best_pair = ta_sim.max(at_sim);
            let dur_w = if seed.duration_ms.is_some() && song.duration_ms.is_some() {
                duration * 22.0
            } else {
                best_pair * 22.0
            };
            (best_pair * 78.0 + dur_w - unwanted_penalty)
                .round()
                .clamp(0.0, 100.0) as u8
        };
        return field_best.max(bonus_best);
    }

    let q_clean = parsed_b.unwrap_or_else(|| active_query.trim().to_owned());
    let combined_ta = format!("{} {}", song.title, song.artist);
    let combined_at = format!("{} {}", song.artist, song.title);
    let text_sim = title_similarity(&q_clean, &song.title)
        .max(similarity(&q_clean, &combined_ta))
        .max(similarity(&q_clean, &combined_at));
    let dur_component = if seed.duration_ms.is_some() && song.duration_ms.is_some() {
        duration * 22.0
    } else {
        text_sim * 22.0
    };
    let combined_score = (text_sim * 78.0 + dur_component - unwanted_penalty)
        .round()
        .clamp(0.0, 100.0) as u8;

    let synth_seed = Seed {
        title: q_clean,
        artist: if seed_missing {
            clean_seed_artist.to_owned()
        } else {
            String::new()
        },
        album: String::new(),
        duration_ms: seed.duration_ms,
    };
    combined_score.max(score(&synth_seed, song))
}

/// Rank lyric candidates with MusicTag normalization, multi-artist tolerance,
/// and unwanted-version filtering.
pub fn lyric_candidate_score(
    seed: &Seed,
    query: &str,
    query_from_filename: bool,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: Option<u64>,
) -> Option<u8> {
    let term = normalize(query);
    let wanted_title = if is_placeholder_tag(&seed.title) {
        String::new()
    } else {
        normalize(&seed.title)
    };
    let wanted_artist = if is_placeholder_tag(&seed.artist) {
        String::new()
    } else {
        normalize(&seed.artist)
    };
    let found_artist = normalize(artist);
    let manual = query_from_filename
        || wanted_title.is_empty()
        || (term != wanted_title
            && term != format!("{wanted_title} {wanted_artist}").trim()
            && term != format!("{wanted_artist} {wanted_title}").trim());
    let text = title_similarity(query, title)
        .max(similarity(query, &format!("{title} {artist}")))
        .max(similarity(query, &format!("{artist} {title}")));
    if manual {
        return (text >= 0.45).then_some((100.0 * text).round().clamp(0.0, 100.0) as u8);
    }
    let title_sim = title_similarity(&seed.title, title);
    let score = score_fields(seed, title, artist, album, duration_ms);
    if title_sim < 0.55 || score < 55 {
        return None;
    }
    if !wanted_artist.is_empty() && !found_artist.is_empty() {
        let a = format!(" {wanted_artist} ");
        let b = format!(" {found_artist} ");
        if !a.contains(&b) && !b.contains(&a) && artist_similarity(&seed.artist, artist) < 0.3 {
            return None;
        }
    }
    if let (Some(a), Some(b)) = (seed.duration_ms, duration_ms)
        && a > 0
        && b > 0
        && a.abs_diff(b) > 20_000.max(a / 10)
    {
        return None;
    }
    Some(score)
}

#[cfg(test)]
#[test]
fn original_lyric_rank_rejects_wrong_recording_and_accepts_manual_query() {
    let seed = Seed {
        title: "Synthetic Title".into(),
        artist: "Synthetic Artist".into(),
        album: "Test Album".into(),
        duration_ms: Some(90_000),
    };
    assert!(
        lyric_candidate_score(
            &seed,
            "Synthetic Title Synthetic Artist",
            false,
            "Synthetic Title",
            "Synthetic Artist",
            "Test Album",
            Some(91_000),
        )
        .is_some()
    );
    assert!(
        lyric_candidate_score(
            &seed,
            "Synthetic Title Synthetic Artist",
            false,
            "Synthetic Title",
            "Unrelated",
            "",
            Some(90_000),
        )
        .is_none()
    );
    assert!(
        lyric_candidate_score(
            &seed,
            "Synthetic Title Synthetic Artist",
            false,
            "Synthetic Title",
            "Synthetic Artist",
            "",
            Some(180_000),
        )
        .is_none()
    );
    assert!(
        lyric_candidate_score(&seed, "Other Query", false, "Other Query", "", "", None).is_some()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_song(provider: Provider, id: &str, title: &str, artist: &str, album: &str, duration_ms: Option<u64>) -> Song {
        Song {
            provider,
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            duration_ms,
            cover: None,
            year: None,
            track_number: None,
            disc_number: None,
            genre: None,
            album_artist: None,
        }
    }

    #[test]
    fn strict_qq_metadata() {
        let data = json!({"code":0,"req":{"code":0,"data":{"body":{"song":{"list":[
            {"mid":"Ab123","name":"Étude","singer":[{"name":"A"}],"album":{"name":"Book","mid":"AlbumX"},"interval":62},
            {"mid":"Ab123","name":"duplicate"},{"mid":"../bad","name":"bad"}
        ]}}}}});
        let page =
            super::super::qq_catalog::parse_search(&data["req"]["data"], CatalogCategory::Songs)
                .unwrap();
        let rows = metadata_rows(Provider::Qq, page);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key(), "tx:Ab123");
        assert_eq!(rows[0].duration_ms, Some(62000));
        assert_eq!(
            rows[0].cover.as_deref(),
            Some("https://y.gtimg.cn/music/photo_new/T002R500x500M000AlbumX.jpg")
        );
        assert!(super::super::qq_catalog::parse_search(&json!("opaque"), CatalogCategory::Songs).is_err());
        assert!(!valid_query("C:\\private\\secret.flac"));
    }

    #[tokio::test]
    #[ignore = "real public metadata service; no music, lyrics or account requests"]
    async fn live_metadata_probe() {
        for provider in [Provider::NetEase, Provider::Qq, Provider::Itunes] {
            match search(provider, "Beethoven").await {
                Ok(rows) => println!(
                    "{}: {} public rows, {} published cover references",
                    provider.id(),
                    rows.len(),
                    rows.iter().filter(|s| s.cover.is_some()).count()
                ),
                Err(error) => println!("{}: {error}", provider.id()),
            }
        }
    }

    #[test]
    fn original_score_weights() {
        let seed = Seed {
            title: "Etude".into(),
            artist: "A".into(),
            album: "B".into(),
            duration_ms: Some(62000),
        };
        let mut song = mk_song(Provider::Qq, "test", "Etude", "A", "B", Some(62000));
        assert_eq!(score(&seed, &song), 100);
        song.title = "Etude Live".into();
        assert!(score(&seed, &song) < 100);
        song.title = "Ｅｔｕｄｅ".into();
        assert_eq!(score(&seed, &song), 100);
    }

    #[test]
    fn musictag_diacritics_and_tc_sc_folding() {
        assert_eq!(normalize("Étude"), normalize("Etude"));
        assert_eq!(normalize("Café"), normalize("Cafe"));
        assert_eq!(normalize("愛在西元前"), normalize("爱在西元前"));
        assert_eq!(normalize("周傑倫 夢見風雲"), normalize("周杰伦 梦见风云"));
        assert_eq!(normalize("陳奕迅 聽說"), normalize("陈奕迅 听说"));
        assert_eq!(similarity("Café", "Cafe"), 1.0);
        assert_eq!(similarity("愛你", "爱你"), 1.0);
    }

    #[test]
    fn musictag_single_char_cjk_and_version_stripping() {
        assert_eq!(similarity("默", "默"), 1.0);
        assert!(similarity("默", "沉默") > 0.4);
        let (base, vers) = strip_versions("默 (Live)");
        assert_eq!(base, "默");
        assert!(vers.contains(&"live".to_string()));
        assert!(title_similarity("默", "默 (Live)") >= 0.80);

        let (base2, vers2) = strip_versions("稻香现场版");
        assert_eq!(base2, "稻香");
        assert!(vers2.contains(&"现场版".to_string()));

        // Unwanted versions (DJ/Cover/伴奏/翻唱) get stronger penalty than normal studio/live
        let studio = title_similarity("晴天", "晴天");
        let live = title_similarity("晴天", "晴天 (Live)");
        let dj = title_similarity("晴天", "晴天 (DJ Remix)");
        let karaoke = title_similarity("晴天", "晴天伴奏");
        assert_eq!(studio, 1.0);
        assert!(live > dj);
        assert!(live > karaoke);
        assert!(dj <= 0.71);
        assert!(karaoke <= 0.71);
    }

    #[test]
    fn musictag_multi_artist_order_insensitivity() {
        assert_eq!(artist_similarity("周杰伦 / 费玉清", "费玉清、周杰伦"), 1.0);
        assert!(artist_similarity("周杰伦", "周杰伦、费玉清") >= 0.78);
        assert_eq!(artist_similarity("Jay Chou feat. Lara", "Lara & Jay Chou"), 1.0);
        assert!(artist_similarity("周杰伦", "林俊杰") < 0.2);
    }

    #[test]
    fn musictag_filename_parser_and_placeholder_detection() {
        assert!(is_placeholder_tag("未知歌曲"));
        assert!(is_placeholder_tag("Unknown Artist"));
        assert!(is_placeholder_tag("Track 01"));
        assert!(is_placeholder_tag("Audio Track 12"));
        assert!(is_placeholder_tag("Untitled"));
        assert!(!is_placeholder_tag("七里香"));
        assert!(!is_placeholder_tag(""));

        assert_eq!(
            parse_filename_seed("01. 周杰伦 - 晴天 [FLAC] (24bit-96kHz).flac"),
            (Some("周杰伦".into()), Some("晴天".into()))
        );
        assert_eq!(
            parse_filename_seed("1-02 Jay_Chou_-_Qi_Li_Xiang_final.mp3"),
            (Some("Jay Chou".into()), Some("Qi Li Xiang".into()))
        );
        assert_eq!(
            parse_filename_seed(r"F:\Music\03 - 稻香 【无损】 (Hi-Res).wav"),
            (None, Some("稻香".into()))
        );
        assert_eq!(
            parse_filename_seed("05_陈奕迅 - 十年 (320kbps).mp3"),
            (Some("陈奕迅".into()), Some("十年".into()))
        );
    }

    #[test]
    fn musictag_dynamic_query_scoring_for_untagged_and_manual_search() {
        let untagged = Seed {
            title: "未知歌曲".into(),
            artist: "未知艺术家".into(),
            album: String::new(),
            duration_ms: Some(269_000),
        };
        let exact = mk_song(Provider::NetEase, "1", "晴天", "周杰伦", "叶惠美", Some(269_000));
        let cover = mk_song(Provider::NetEase, "2", "晴天 (DJ翻唱版)", "某主播", "翻唱集", Some(240_000));
        let s_exact = score_with_query(&untagged, "01. 周杰伦 - 晴天 [FLAC]", &exact);
        let s_cover = score_with_query(&untagged, "01. 周杰伦 - 晴天 [FLAC]", &cover);
        assert!(s_exact >= 95, "expected >=95 got {s_exact}");
        assert!(s_exact > s_cover + 20, "exact={s_exact} cover={s_cover}");

        // Manual search override on an already tagged file
        let tagged = Seed {
            title: "Wrong Old Tag".into(),
            artist: "Wrong Artist".into(),
            album: String::new(),
            duration_ms: Some(299_000),
        };
        let target = mk_song(Provider::Itunes, "9", "七里香", "周杰伦", "七里香", Some(299_000));
        assert!(score_with_query(&tagged, "七里香 周杰伦", &target) >= 95);
    }

    #[test]
    fn itunes_and_lrclib_and_netease_detail_parsing() {
        let itunes_json = json!({
            "results": [{
                "wrapperType": "track",
                "kind": "song",
                "trackId": 1440857781,
                "trackName": "七里香",
                "artistName": "周杰伦",
                "collectionName": "七里香",
                "collectionArtistName": "周杰伦",
                "trackTimeMillis": 299000,
                "releaseDate": "2004-08-03T07:00:00Z",
                "trackNumber": 2,
                "discNumber": 1,
                "primaryGenreName": "Mandopop",
                "artworkUrl100": "https://is1-ssl.mzstatic.com/image/thumb/Music/v4/aa/bb/cc/100x100bb.jpg"
            }]
        });
        let songs = parse_itunes_search(&itunes_json).unwrap();
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].year.as_deref(), Some("2004"));
        assert_eq!(songs[0].track_number, Some(2));
        assert_eq!(songs[0].disc_number, Some(1));
        assert_eq!(songs[0].genre.as_deref(), Some("Mandopop"));
        assert_eq!(songs[0].album_artist.as_deref(), Some("周杰伦"));
        assert_eq!(
            songs[0].cover.as_deref(),
            Some("https://is1-ssl.mzstatic.com/image/thumb/Music/v4/aa/bb/cc/1200x1200bb.jpg")
        );

        let mut ne = mk_song(Provider::NetEase, "186016", "晴天", "周杰伦", "叶惠美", Some(269000));
        let detail = json!({
            "songs": [{
                "id": 186016,
                "no": 3,
                "cd": "01",
                "album": {
                    "publishTime": 1059580800000i64,
                    "picUrl": "https://p1.music.126.net/abc/123.jpg",
                    "artist": {"name": "周杰伦"}
                }
            }]
        });
        apply_netease_detail(&mut ne, &detail);
        assert_eq!(ne.year.as_deref(), Some("2003"));
        assert_eq!(ne.track_number, Some(3));
        assert_eq!(ne.disc_number, Some(1));
        assert_eq!(ne.album_artist.as_deref(), Some("周杰伦"));
        assert_eq!(ne.cover.as_deref(), Some("https://p1.music.126.net/abc/123.jpg"));

        let lrclib_json = json!([
            {
                "id": 1001,
                "trackName": "晴天",
                "artistName": "周杰伦",
                "albumName": "叶惠美",
                "duration": 269.0,
                "instrumental": false,
                "syncedLyrics": "[00:28.00]故事的小黄花",
                "plainLyrics": "故事的小黄花"
            },
            {
                "id": 1002,
                "trackName": "晴天",
                "artistName": "周杰伦",
                "albumName": "叶惠美",
                "duration": 269.0,
                "instrumental": true,
                "syncedLyrics": null,
                "plainLyrics": null
            }
        ]);
        let seed = Seed {
            title: "晴天".into(),
            artist: "周杰伦".into(),
            album: "叶惠美".into(),
            duration_ms: Some(269_000),
        };
        let lrc = parse_lrclib_search(&lrclib_json, &seed).unwrap();
        assert_eq!(lrc.len(), 1);
        assert_eq!(lrc[0].id, 1001);
        assert_eq!(lrc[0].duration_ms, Some(269_000));
        assert!(lrc[0].synced_lyrics.is_some());
    }
}
