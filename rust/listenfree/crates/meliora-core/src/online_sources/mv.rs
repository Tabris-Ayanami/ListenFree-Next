//! Online MV search, auto-matching, stream URL resolution, and bounded
//! streaming disk cache for Immersive Mode.
//!
//! Supported providers:
//! - NetEase Cloud Music (`wy`): direct song `mvid`, `/api/search/get/web`
//!   (`type=1004`, with `/api/cloudsearch/pc` fallback), `/api/mv/detail`,
//!   and `/api/mv/url` over vetted public `*.vod.126.net` / `*.music.126.net` /
//!   `*.126.net` video CDNs.
//! - Bilibili (`bili`): direct `bvid` view, WBI `/x/web-interface/wbi/search/type`
//!   (both logged-in and anonymous), and `/x/player/wbi/playurl` preferring
//!   progressive H.264 `.mp4` (`fnval=1&qn=80`) with strict H.264 (`codecid == 7`)
//!   DASH fallback (`fnval=16&qn=80`, never HEVC/AV1), passing desktop UA and
//!   video `Referer` while never forwarding account cookies to CDNs.
//!
//! Downloaded streams are written chunk-by-chunk to `<data_dir>/cache/mv/<key>.mp4.tmp`
//! and atomically renamed to `<key>.mp4` so an MV is never buffered whole in RAM.

use super::{
    account::{BiliCatalogSession, NeteaseCatalogSession},
    bilibili_catalog,
    catalog_search::{self as catalog, CatalogError},
    lx_https,
    metadata_catalog::{self, Seed},
};
use crate::source_origin_policy::checked_public_url;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::io::AsyncWriteExt;
use unicode_normalization::UnicodeNormalization;
use url::Url;
use zed_reqwest::header::LOCATION;

pub const MAX_MV_FILE_BYTES: u64 = 200 * 1024 * 1024; // 200 MiB
pub const MAX_MV_CACHE_BYTES: u64 = 600 * 1024 * 1024; // 600 MiB
pub const MAX_MV_CACHE_FILES: usize = 10;

const MAX_QUERY_CHARS: usize = 200;
const MAX_REDIRECTS: usize = 5;
const CHUNK_READ_TIMEOUT: Duration = Duration::from_secs(20);
const STREAM_BUF_CAPACITY: usize = 64 * 1024;
const MIN_VALID_MP4_BYTES: u64 = 4096;
const STALE_TMP_AGE: Duration = Duration::from_secs(15 * 60);
const WBI_CACHE_TTL: Duration = Duration::from_secs(20 * 60);
const DESKTOP_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) \
    AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MvError {
    #[error("无效的 MV 搜索词或标识")]
    InvalidQuery,
    #[error("MV 网络请求失败")]
    Network,
    #[error("MV 服务返回错误状态")]
    Http,
    #[error("MV 响应格式不受支持")]
    UnsupportedResponse,
    #[error("未找到可播放的 H.264 MV 流")]
    NoStream,
    #[error("MV 文件超过 200 MiB 缓存上限")]
    TooLarge,
    #[error("已取消 MV 下载")]
    Cancelled,
    #[error("MV 缓存写入失败")]
    Io,
    #[error("账号凭证状态不可用")]
    Account,
}

impl From<CatalogError> for MvError {
    fn from(err: CatalogError) -> Self {
        match err {
            CatalogError::InvalidQuery => Self::InvalidQuery,
            CatalogError::Network => Self::Network,
            CatalogError::Http => Self::Http,
            CatalogError::Limit | CatalogError::UnsupportedResponse | CatalogError::OverseasCatalog => {
                Self::UnsupportedResponse
            }
            CatalogError::Service => Self::NoStream,
            CatalogError::Account => Self::Account,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MvSource {
    Netease,
    Bilibili,
}

impl MvSource {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Netease => "wy",
            Self::Bilibili => "bili",
        }
    }

    pub const fn label_zh(self) -> &'static str {
        match self {
            Self::Netease => "网易云",
            Self::Bilibili => "B 站",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MvCandidate {
    pub source: MvSource,
    pub id: String,
    pub cid: Option<u64>,
    pub title: String,
    pub artist: String,
    pub cover_url: Option<String>,
    pub duration_ms: Option<u64>,
    pub score: u8,
}

impl MvCandidate {
    /// Stable UI key (`wy:<id>` or `bili:<bvid>`).
    pub fn ui_key(&self) -> String {
        format!("{}:{}", self.source.id(), self.id)
    }

    /// Filesystem-safe cache stem when identity is complete (`wy_<id>` or `bili_<bvid>_<cid>`).
    pub fn cache_key(&self) -> Option<String> {
        match self.source {
            MvSource::Netease => {
                valid_numeric_id(&self.id).then(|| format!("wy_{}", self.id))
            }
            MvSource::Bilibili => {
                let cid = self.cid.filter(|&c| c > 0)?;
                valid_bvid(&self.id).then(|| format!("bili_{}_{}", self.id, cid))
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MvTrackHint {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: Option<u64>,
    pub netease_song_id: Option<String>,
    pub bilibili_bvid: Option<String>,
    pub bilibili_cid: Option<u64>,
}

impl MvTrackHint {
    pub fn default_query(&self) -> String {
        let title = self.title.trim();
        let artist = self.artist.trim();
        match (title.is_empty(), artist.is_empty()) {
            (false, false) => format!("{title} {artist}"),
            (false, true) => title.to_owned(),
            (true, false) => artist.to_owned(),
            (true, true) => String::new(),
        }
    }

    pub fn is_searchable(&self) -> bool {
        !self.title.trim().is_empty()
            || self.netease_song_id.as_deref().is_some_and(valid_numeric_id)
            || self.bilibili_bvid.as_deref().is_some_and(valid_bvid)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MvProgress {
    pub received_bytes: u64,
    pub total_bytes: Option<u64>,
}

impl MvProgress {
    pub fn fraction(self) -> Option<f32> {
        let total = self.total_bytes.filter(|&n| n > 0)?;
        Some((self.received_bytes as f64 / total as f64).clamp(0.0, 1.0) as f32)
    }
}

/// Lock-free cancellation and byte progress handle shared between the async
/// MV downloader and the GPUI render loop.
#[derive(Clone, Default)]
pub struct MvDownloadControl {
    cancel: Arc<AtomicBool>,
    received_bytes: Arc<AtomicU64>,
    total_bytes: Arc<AtomicU64>,
}

impl MvDownloadControl {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }

    pub fn progress(&self) -> MvProgress {
        let received_bytes = self.received_bytes.load(Ordering::Acquire);
        let total = self.total_bytes.load(Ordering::Acquire);
        MvProgress {
            received_bytes,
            total_bytes: (total > 0).then_some(total),
        }
    }

    pub fn reset_progress(&self) {
        self.received_bytes.store(0, Ordering::Release);
        self.total_bytes.store(0, Ordering::Release);
    }

    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }

    pub fn received_atomic(&self) -> Arc<AtomicU64> {
        self.received_bytes.clone()
    }

    pub fn total_atomic(&self) -> Arc<AtomicU64> {
        self.total_bytes.clone()
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedMvStream {
    pub cache_key: String,
    pub cid: Option<u64>,
    pub urls: Vec<Url>,
    pub referer: Option<String>,
    pub allow_netease_vod_http: bool,
}

pub fn cache_dir() -> PathBuf {
    crate::paths::data_dir().join("cache").join("mv")
}

/// Returns an existing cached `.mp4` path if present and valid, touching its
/// modification time so LRU eviction keeps recently used MVs.
pub fn lookup_cached(candidate: &MvCandidate) -> Option<PathBuf> {
    let key = candidate.cache_key()?;
    lookup_cached_by_key(&cache_dir(), &key)
}

fn lookup_cached_by_key(dir: &Path, key: &str) -> Option<PathBuf> {
    if !valid_cache_key(key) {
        return None;
    }
    let path = dir.join(format!("{key}.mp4"));
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return None;
    }
    let len = meta.len();
    if len < MIN_VALID_MP4_BYTES || len > MAX_MV_FILE_BYTES {
        return None;
    }
    touch_mtime(&path);
    Some(path)
}

fn touch_mtime(path: &Path) {
    if let Ok(file) = fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

fn valid_cache_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 96
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn valid_numeric_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|b| b.is_ascii_digit())
        && id.bytes().any(|b| b != b'0')
}

fn valid_bvid(id: &str) -> bool {
    id.len() == 12
        && id.starts_with("BV")
        && id.as_bytes()[2..].iter().all(u8::is_ascii_alphanumeric)
}

fn sanitize_query(raw: &str) -> Result<String, MvError> {
    let q = raw.trim();
    if q.is_empty()
        || q.chars().count() > MAX_QUERY_CHARS
        || q.chars().any(char::is_control)
        || catalog::looks_like_local_path(q)
    {
        return Err(MvError::InvalidQuery);
    }
    Ok(q.to_owned())
}

// ---------------------------------------------------------------------------
// NetEase Cloud Music (`wy`) MV search & stream resolution
// ---------------------------------------------------------------------------

fn parse_netease_mv_row(v: &Value) -> Option<MvCandidate> {
    let id = catalog::id(v.get("id")?)?;
    let title = catalog::text(v.get("name").unwrap_or(&Value::Null));
    if title.is_empty() {
        return None;
    }
    let artists_joined = v
        .get("artists")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .take(12)
                .map(|a| catalog::text(&a["name"]))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("、")
        })
        .filter(|s| !s.is_empty());
    let artist = artists_joined.unwrap_or_else(|| {
        catalog::text(
            v.get("artistName")
                .or_else(|| v.pointer("/artist/name"))
                .unwrap_or(&Value::Null),
        )
    });
    let cover_url = v
        .get("cover")
        .or_else(|| v.get("imgurl"))
        .or_else(|| v.get("imgurl16v9"))
        .or_else(|| v.get("picUrl"))
        .and_then(catalog::artwork);
    let duration_ms = v
        .get("duration")
        .or_else(|| v.get("dt"))
        .and_then(catalog::number)
        .filter(|&ms| ms > 0);
    Some(MvCandidate {
        source: MvSource::Netease,
        id,
        cid: None,
        title,
        artist,
        cover_url,
        duration_ms,
        score: 0,
    })
}

fn parse_netease_mv_search(raw: &[u8]) -> Result<Vec<MvCandidate>, MvError> {
    let root: Value = serde_json::from_slice(raw).map_err(|_| MvError::UnsupportedResponse)?;
    if catalog::number(&root["code"]) != Some(200) {
        return Err(MvError::NoStream);
    }
    let Some(result) = root.get("result") else {
        return Ok(Vec::new());
    };
    let rows = match result.get("mvs") {
        Some(Value::Array(arr)) => arr,
        Some(Value::Null) | None => return Ok(Vec::new()),
        _ => return Err(MvError::UnsupportedResponse),
    };
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(rows.len().min(20));
    for row in rows.iter().take(30) {
        if let Some(cand) = parse_netease_mv_row(row)
            && seen.insert(cand.id.clone())
        {
            out.push(cand);
        }
    }
    Ok(out)
}

fn parse_netease_song_mvid(raw: &[u8], expected_song_id: &str) -> Option<String> {
    let root: Value = serde_json::from_slice(raw).ok()?;
    if catalog::number(&root["code"]) != Some(200) {
        return None;
    }
    let songs = root.get("songs")?.as_array()?;
    let song = songs
        .iter()
        .find(|s| s.get("id").and_then(catalog::id).as_deref() == Some(expected_song_id))
        .or_else(|| songs.first())?;
    song.get("mvid")
        .or_else(|| song.get("mv"))
        .and_then(catalog::id)
}

fn is_netease_video_cdn_host(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    h.ends_with(".vod.126.net") || h.ends_with(".music.126.net") || h.ends_with(".126.net")
}

fn is_netease_vod_http_fallback_host(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    h.ends_with(".vod.126.net")
}

/// Validates a NetEase MV CDN URL. Upgrades `http://` -> `https://` as the
/// primary URL and appends the vetted public `*.vod.126.net` HTTP URL as an
/// explicit fallback if TLS fails on an edge node.
fn expand_netease_mv_urls(raw: &str) -> Vec<Url> {
    let Some(u) = checked_public_url(raw) else {
        return Vec::new();
    };
    let Some(host) = u.host_str() else {
        return Vec::new();
    };
    if !matches!(u.host(), Some(url::Host::Domain(_))) || !is_netease_video_cdn_host(host) {
        return Vec::new();
    }
    if u.scheme() == "https" {
        return vec![u];
    }
    let mut out = Vec::with_capacity(2);
    if u.port_or_known_default() == Some(80) {
        let mut upgraded = u.clone();
        if upgraded.set_port(None).is_ok() && upgraded.set_scheme("https").is_ok() {
            out.push(upgraded);
        }
    }
    if is_netease_vod_http_fallback_host(host) {
        out.push(u);
    }
    out
}

fn parse_netease_mv_detail(raw: &[u8]) -> Option<(Option<MvCandidate>, Vec<Url>)> {
    let root: Value = serde_json::from_slice(raw).ok()?;
    if catalog::number(&root["code"]) != Some(200) {
        return None;
    }
    let data = root.get("data")?;
    let candidate = parse_netease_mv_row(data);
    let mut urls = Vec::new();
    let mut seen = HashSet::new();
    if let Some(brs) = data.get("brs").and_then(Value::as_object) {
        for key in ["1080", "720", "480", "240"] {
            if let Some(raw_url) = brs.get(key).and_then(Value::as_str) {
                for u in expand_netease_mv_urls(raw_url) {
                    if seen.insert(u.as_str().to_owned()) {
                        urls.push(u);
                    }
                }
            }
        }
    }
    Some((candidate, urls))
}

fn parse_netease_mv_url_reply(raw: &[u8]) -> Vec<Url> {
    let Ok(root) = serde_json::from_slice::<Value>(raw) else {
        return Vec::new();
    };
    if catalog::number(&root["code"]) != Some(200) {
        return Vec::new();
    }
    let Some(raw_url) = root.pointer("/data/url").and_then(Value::as_str) else {
        return Vec::new();
    };
    expand_netease_mv_urls(raw_url)
}

async fn netease_direct_mv_for_song(song_id: &str) -> Result<Option<MvCandidate>, MvError> {
    if !valid_numeric_id(song_id) {
        return Ok(None);
    }
    let session = NeteaseCatalogSession::new()?;
    let mut song_url = Url::parse("https://music.163.com/api/song/detail/").expect("static");
    song_url
        .query_pairs_mut()
        .append_pair("ids", &format!("[{song_id}]"))
        .append_pair("id", song_id);
    let song_raw = session.get(song_url).await?;
    if !session.current() {
        return Err(MvError::Account);
    }
    let Some(mvid) = parse_netease_song_mvid(&song_raw, song_id) else {
        return Ok(None);
    };
    let mut detail_url = Url::parse("https://music.163.com/api/mv/detail").expect("static");
    detail_url
        .query_pairs_mut()
        .append_pair("id", &mvid)
        .append_pair("type", "mp4");
    if let Ok(detail_raw) = session.get(detail_url).await
        && session.current()
        && let Some((Some(cand), _)) = parse_netease_mv_detail(&detail_raw)
    {
        return Ok(Some(cand));
    }
    Ok(None)
}

async fn netease_search_raw(query: &str) -> Result<Vec<MvCandidate>, MvError> {
    let query = sanitize_query(query)?;
    let session = NeteaseCatalogSession::new()?;

    let mut web_url = Url::parse("https://music.163.com/api/search/get/web").expect("static");
    web_url
        .query_pairs_mut()
        .append_pair("s", &query)
        .append_pair("type", "1004")
        .append_pair("limit", "20")
        .append_pair("offset", "0");

    let primary = match session.get(web_url).await {
        Ok(raw) if session.current() => parse_netease_mv_search(&raw),
        Ok(_) => return Err(MvError::Account),
        Err(CatalogError::Account) => return Err(MvError::Account),
        Err(e) => Err(e.into()),
    };
    if let Ok(rows) = &primary
        && !rows.is_empty()
    {
        return Ok(rows.clone());
    }

    // Fallback to `/api/cloudsearch/pc` when `/api/search/get/web` fails or returns empty.
    let mut cloud_url = Url::parse("https://music.163.com/api/cloudsearch/pc").expect("static");
    cloud_url
        .query_pairs_mut()
        .append_pair("s", &query)
        .append_pair("type", "1004")
        .append_pair("limit", "20")
        .append_pair("offset", "0");
    match session.get(cloud_url).await {
        Ok(raw) if session.current() => parse_netease_mv_search(&raw),
        Ok(_) => Err(MvError::Account),
        Err(CatalogError::Account) => Err(MvError::Account),
        Err(e) => primary.or(Err(e.into())),
    }
}

async fn resolve_netease_stream(mvid: &str) -> Result<ResolvedMvStream, MvError> {
    if !valid_numeric_id(mvid) {
        return Err(MvError::InvalidQuery);
    }
    let session = NeteaseCatalogSession::new()?;
    let mut urls = Vec::new();
    let mut seen = HashSet::new();

    let mut detail_url = Url::parse("https://music.163.com/api/mv/detail").expect("static");
    detail_url
        .query_pairs_mut()
        .append_pair("id", mvid)
        .append_pair("type", "mp4");
    if let Ok(raw) = session.get(detail_url).await
        && session.current()
        && let Some((_, detail_urls)) = parse_netease_mv_detail(&raw)
    {
        for u in detail_urls {
            if seen.insert(u.as_str().to_owned()) {
                urls.push(u);
            }
        }
    }

    if urls.is_empty() {
        for res in ["1080", "720", "480"] {
            let mut api_url = Url::parse("https://music.163.com/api/mv/url").expect("static");
            api_url
                .query_pairs_mut()
                .append_pair("id", mvid)
                .append_pair("r", res);
            if let Ok(raw) = session.get(api_url).await
                && session.current()
            {
                for u in parse_netease_mv_url_reply(&raw) {
                    if seen.insert(u.as_str().to_owned()) {
                        urls.push(u);
                    }
                }
                if !urls.is_empty() {
                    break;
                }
            }
        }
    }

    if urls.is_empty() {
        return Err(MvError::NoStream);
    }
    Ok(ResolvedMvStream {
        cache_key: format!("wy_{mvid}"),
        cid: None,
        urls,
        referer: Some("https://music.163.com/".into()),
        allow_netease_vod_http: true,
    })
}

// ---------------------------------------------------------------------------
// Bilibili (`bili`) MV search & H.264 stream resolution
// ---------------------------------------------------------------------------

struct CachedWbiKey {
    mixin: String,
    revision: u64,
    authenticated: bool,
    fetched_at: Instant,
}

fn wbi_cache() -> &'static Mutex<Option<CachedWbiKey>> {
    static CACHE: OnceLock<Mutex<Option<CachedWbiKey>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

async fn bili_wbi_mixin(session: &BiliCatalogSession, force_refresh: bool) -> Result<String, MvError> {
    let revision = session.revision();
    let authenticated = session.has_account();
    if !force_refresh
        && let Ok(guard) = wbi_cache().lock()
        && let Some(entry) = guard.as_ref()
        && entry.revision == revision
        && entry.authenticated == authenticated
        && entry.fetched_at.elapsed() < WBI_CACHE_TTL
    {
        return Ok(entry.mixin.clone());
    }
    let nav_url = Url::parse("https://api.bilibili.com/x/web-interface/nav").expect("static");
    let nav = session.get_mv(nav_url, "https://www.bilibili.com/").await?;
    session.verify_navigation(&nav)?;
    if !matches!(nav["code"].as_i64(), Some(0 | -101)) {
        return Err(MvError::UnsupportedResponse);
    }
    let mixin = bilibili_catalog::mixin(&nav).ok_or(MvError::UnsupportedResponse)?;
    if session.current()
        && let Ok(mut guard) = wbi_cache().lock()
    {
        *guard = Some(CachedWbiKey {
            mixin: mixin.clone(),
            revision,
            authenticated,
            fetched_at: Instant::now(),
        });
    }
    Ok(mixin)
}

fn parse_bili_duration_ms(v: &Value) -> Option<u64> {
    if let Some(secs) = v.as_u64() {
        return (secs > 0).then(|| secs.saturating_mul(1000));
    }
    let s = v.as_str()?.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(secs) = s.parse::<u64>() {
        return (secs > 0).then(|| secs.saturating_mul(1000));
    }
    let parts: Vec<u64> = s
        .split(':')
        .map(|p| p.trim().parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    let total_secs = match parts.as_slice() {
        [m, sec] => m.checked_mul(60)?.checked_add(*sec)?,
        [h, m, sec] => h
            .checked_mul(3600)?
            .checked_add(m.checked_mul(60)?)?
            .checked_add(*sec)?,
        _ => return None,
    };
    (total_secs > 0).then(|| total_secs.saturating_mul(1000))
}

fn bili_cover_url(v: &Value) -> Option<String> {
    let raw = v.as_str()?;
    let normalized = if raw.starts_with("//") {
        format!("https:{raw}")
    } else {
        raw.to_owned()
    };
    let mut url = Url::parse(&normalized).ok()?;
    if url.scheme() == "http"
        && matches!(
            url.host_str(),
            Some("i0.hdslb.com" | "i1.hdslb.com" | "i2.hdslb.com" | "i3.hdslb.com")
        )
        && url.port_or_known_default() == Some(80)
    {
        url.set_port(None).ok()?;
        url.set_scheme("https").ok()?;
    }
    catalog::catalog_cover_url(url.as_str()).map(|u| u.to_string())
}

fn parse_bili_mv_search(root: &Value) -> Result<Vec<MvCandidate>, MvError> {
    if root["code"].as_i64() != Some(0) {
        return Err(MvError::NoStream);
    }
    let data = &root["data"];
    let rows = match data.get("result") {
        Some(Value::Array(rows)) => rows,
        Some(Value::Null) | None => return Ok(Vec::new()),
        _ => return Err(MvError::UnsupportedResponse),
    };
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(rows.len().min(20));
    for row in rows.iter().take(30) {
        let Some(bvid) = row.get("bvid").and_then(Value::as_str) else {
            continue;
        };
        if !valid_bvid(bvid) || !seen.insert(bvid.to_owned()) {
            continue;
        }
        let title = catalog::text(&row["title"]);
        if title.is_empty() {
            continue;
        }
        let artist = catalog::text(&row["author"]);
        let cover_url = bili_cover_url(&row["pic"]);
        let duration_ms = parse_bili_duration_ms(&row["duration"]);
        out.push(MvCandidate {
            source: MvSource::Bilibili,
            id: bvid.to_owned(),
            cid: None,
            title,
            artist,
            cover_url,
            duration_ms,
            score: 0,
        });
    }
    Ok(out)
}

fn parse_bili_view_candidate(expected_bvid: &str, root: &Value) -> Result<MvCandidate, MvError> {
    if root["code"].as_i64() != Some(0) {
        return Err(MvError::NoStream);
    }
    let data = &root["data"];
    if !valid_bvid(expected_bvid) || data["bvid"].as_str() != Some(expected_bvid) {
        return Err(MvError::UnsupportedResponse);
    }
    let cid = catalog::number(&data["cid"])
        .filter(|&n| n > 0)
        .or_else(|| {
            data.pointer("/pages/0/cid")
                .and_then(catalog::number)
                .filter(|&n| n > 0)
        })
        .ok_or(MvError::UnsupportedResponse)?;
    let title = catalog::text(&data["title"]);
    if title.is_empty() {
        return Err(MvError::UnsupportedResponse);
    }
    let artist = catalog::text(&data["owner"]["name"]);
    let cover_url = bili_cover_url(&data["pic"]);
    let duration_ms = parse_bili_duration_ms(&data["duration"]);
    Ok(MvCandidate {
        source: MvSource::Bilibili,
        id: expected_bvid.to_owned(),
        cid: Some(cid),
        title,
        artist,
        cover_url,
        duration_ms,
        score: 0,
    })
}

fn is_bili_cdn_host(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    h.ends_with(".bilivideo.com")
        || h.ends_with(".bilivideo.cn")
        || h.ends_with(".akamaized.net")
        || h.ends_with(".hdslb.com")
}

/// Validates a Bilibili CDN URL (HTTPS only; upgrades default-port `http://` on
/// vetted Bilibili CDN domains to `https://` and never uses plain HTTP).
fn validate_bili_cdn_url(raw: &str) -> Option<Url> {
    let mut u = checked_public_url(raw)?;
    if !matches!(u.host(), Some(url::Host::Domain(_))) {
        return None;
    }
    let host = u.host_str()?.to_owned();
    if !is_bili_cdn_host(&host) {
        return None;
    }
    if u.scheme() == "http" {
        if u.port_or_known_default() != Some(80) {
            return None;
        }
        u.set_port(None).ok()?;
        u.set_scheme("https").ok()?;
    }
    if u.scheme() != "https" || u.port_or_known_default() != Some(443) {
        return None;
    }
    Some(u)
}

/// Extracts progressive H.264 `.mp4` URLs from a Bilibili `fnval=1` playurl reply.
/// Rejects multi-segment or `.flv` replies so the caller falls back to H.264 DASH.
fn select_bili_durl_urls(root: &Value) -> Vec<Url> {
    if root["code"].as_i64() != Some(0) {
        return Vec::new();
    }
    let Some(durl) = root.pointer("/data/durl").and_then(Value::as_array) else {
        return Vec::new();
    };
    if durl.len() != 1 {
        return Vec::new();
    }
    let first = &durl[0];
    let mut urls = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |raw: &str| {
        if let Some(u) = validate_bili_cdn_url(raw) {
            let path_lower = u.path().to_ascii_lowercase();
            if !path_lower.ends_with(".flv") && seen.insert(u.as_str().to_owned()) {
                urls.push(u);
            }
        }
    };
    if let Some(u) = first.get("url").and_then(Value::as_str) {
        push(u);
    }
    for key in ["backup_url", "backupUrl"] {
        if let Some(arr) = first.get(key).and_then(Value::as_array) {
            for item in arr.iter().take(6) {
                if let Some(u) = item.as_str() {
                    push(u);
                }
            }
        }
    }
    urls
}

/// Extracts ONLY H.264/AVC1 (`codecid == 7`) video-only DASH `.m4s` stream URLs
/// from a Bilibili `fnval=16` playurl reply. Never selects HEVC (`12`) or AV1 (`13`).
fn select_bili_dash_h264_urls(root: &Value) -> Vec<Url> {
    if root["code"].as_i64() != Some(0) {
        return Vec::new();
    }
    let Some(videos) = root.pointer("/data/dash/video").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut candidates: Vec<(bool, u64, u64, Vec<Url>)> = Vec::new();
    for row in videos.iter().take(48) {
        if row.get("codecid").and_then(Value::as_u64) != Some(7) {
            continue;
        }
        if let Some(codecs) = row.get("codecs").and_then(Value::as_str) {
            let lower = codecs.trim().to_ascii_lowercase();
            if !lower.is_empty() && !lower.starts_with("avc") {
                continue;
            }
        }
        let mut urls = Vec::new();
        let mut seen = HashSet::new();
        let mut push = |raw: &str| {
            if let Some(u) = validate_bili_cdn_url(raw)
                && seen.insert(u.as_str().to_owned())
            {
                urls.push(u);
            }
        };
        for key in ["baseUrl", "base_url"] {
            if let Some(u) = row.get(key).and_then(Value::as_str) {
                push(u);
            }
        }
        for key in ["backupUrl", "backup_url"] {
            if let Some(arr) = row.get(key).and_then(Value::as_array) {
                for item in arr.iter().take(6) {
                    if let Some(u) = item.as_str() {
                        push(u);
                    }
                }
            }
        }
        if urls.is_empty() {
            continue;
        }
        let qn = row.get("id").and_then(Value::as_u64).unwrap_or(0);
        let bandwidth = row.get("bandwidth").and_then(Value::as_u64).unwrap_or(0);
        // Prefer <= 1080p (qn <= 80), highest qn then highest bandwidth;
        // if all streams exceed 1080p, pick lowest qn so file size stays reasonable.
        let within_1080p = qn <= 80;
        let qn_rank = if within_1080p { qn } else { u64::MAX - qn };
        candidates.push((within_1080p, qn_rank, bandwidth, urls));
    }
    candidates.sort_by(|a, b| (b.0, b.1, b.2).cmp(&(a.0, a.1, a.2)));
    candidates
        .into_iter()
        .next()
        .map(|(_, _, _, urls)| urls)
        .unwrap_or_default()
}

fn bili_signed_search_url(query: &str, mixin: &str, wts: u64) -> Url {
    let params = BTreeMap::from([
        ("keyword", query.to_owned()),
        ("search_type", "video".to_owned()),
        ("order", "totalrank".to_owned()),
        ("page_size", "20".to_owned()),
        ("page", "1".to_owned()),
        ("wts", wts.to_string()),
    ]);
    bilibili_catalog::sign_query("/x/web-interface/wbi/search/type", params, mixin)
}

fn bili_signed_playurl(bvid: &str, cid: u64, fnval: u32, mixin: &str, wts: u64) -> Url {
    let params = BTreeMap::from([
        ("bvid", bvid.to_owned()),
        ("cid", cid.to_string()),
        ("qn", "80".to_owned()),
        ("fnval", fnval.to_string()),
        ("fnver", "0".to_owned()),
        ("wts", wts.to_string()),
    ]);
    bilibili_catalog::sign_query("/x/player/wbi/playurl", params, mixin)
}

fn unix_secs() -> Result<u64, MvError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|_| MvError::Network)
}

async fn bili_view_candidate(
    session: &BiliCatalogSession,
    bvid: &str,
) -> Result<MvCandidate, MvError> {
    if !valid_bvid(bvid) {
        return Err(MvError::InvalidQuery);
    }
    let mut url = Url::parse("https://api.bilibili.com/x/web-interface/view").expect("static");
    url.query_pairs_mut().append_pair("bvid", bvid);
    let referer = format!("https://www.bilibili.com/video/{bvid}");
    let reply = session.get_mv(url, &referer).await?;
    parse_bili_view_candidate(bvid, &reply)
}

async fn bili_search_raw(query: &str) -> Result<Vec<MvCandidate>, MvError> {
    let query = sanitize_query(query)?;
    let session = BiliCatalogSession::new()?;
    if valid_bvid(&query) {
        let direct = bili_view_candidate(&session, &query).await?;
        return Ok(vec![direct]);
    }
    let mut mixin = bili_wbi_mixin(&session, false).await?;
    let wts = unix_secs()?;
    let url = bili_signed_search_url(&query, &mixin, wts);
    let mut reply = session.get_mv(url, "https://www.bilibili.com/").await?;
    if matches!(reply["code"].as_i64(), Some(-403 | -352)) {
        mixin = bili_wbi_mixin(&session, true).await?;
        let retry_url = bili_signed_search_url(&query, &mixin, unix_secs()?);
        reply = session.get_mv(retry_url, "https://www.bilibili.com/").await?;
    }
    parse_bili_mv_search(&reply)
}

async fn bili_direct_candidate(hint: &MvTrackHint) -> Result<Option<MvCandidate>, MvError> {
    let Some(bvid) = hint.bilibili_bvid.as_deref().filter(|id| valid_bvid(id)) else {
        return Ok(None);
    };
    let session = BiliCatalogSession::new()?;
    match bili_view_candidate(&session, bvid).await {
        Ok(mut cand) => {
            if let Some(cid) = hint.bilibili_cid.filter(|&c| c > 0) {
                cand.cid = Some(cid);
            }
            Ok(Some(cand))
        }
        Err(_) => {
            if let Some(cid) = hint.bilibili_cid.filter(|&c| c > 0) {
                Ok(Some(MvCandidate {
                    source: MvSource::Bilibili,
                    id: bvid.to_owned(),
                    cid: Some(cid),
                    title: if hint.title.trim().is_empty() {
                        bvid.to_owned()
                    } else {
                        hint.title.clone()
                    },
                    artist: hint.artist.clone(),
                    cover_url: None,
                    duration_ms: hint.duration_ms,
                    score: 100,
                }))
            } else {
                Ok(None)
            }
        }
    }
}

async fn resolve_bilibili_stream(
    bvid: &str,
    known_cid: Option<u64>,
) -> Result<ResolvedMvStream, MvError> {
    if !valid_bvid(bvid) {
        return Err(MvError::InvalidQuery);
    }
    let session = BiliCatalogSession::new()?;
    let cid = match known_cid.filter(|&c| c > 0) {
        Some(c) => c,
        None => bili_view_candidate(&session, bvid)
            .await?
            .cid
            .ok_or(MvError::NoStream)?,
    };
    let cache_key = format!("bili_{bvid}_{cid}");
    let referer = format!("https://www.bilibili.com/video/{bvid}");

    // Early disk cache hit before invoking `playurl`.
    if lookup_cached_by_key(&cache_dir(), &cache_key).is_some() {
        return Ok(ResolvedMvStream {
            cache_key,
            cid: Some(cid),
            urls: Vec::new(),
            referer: Some(referer),
            allow_netease_vod_http: false,
        });
    }

    let mut mixin = bili_wbi_mixin(&session, false).await?;

    // 1. Primary: progressive H.264 `.mp4` (`fnval=1&qn=80`).
    let mut durl_reply = session
        .get_mv(bili_signed_playurl(bvid, cid, 1, &mixin, unix_secs()?), &referer)
        .await?;
    if matches!(durl_reply["code"].as_i64(), Some(-403 | -352)) {
        mixin = bili_wbi_mixin(&session, true).await?;
        durl_reply = session
            .get_mv(bili_signed_playurl(bvid, cid, 1, &mixin, unix_secs()?), &referer)
            .await?;
    }
    let mut urls = select_bili_durl_urls(&durl_reply);

    // 2. Fallback: DASH H.264-only (`fnval=16&qn=80`, strictly `codecid == 7`).
    if urls.is_empty() {
        let dash_reply = session
            .get_mv(bili_signed_playurl(bvid, cid, 16, &mixin, unix_secs()?), &referer)
            .await?;
        urls = select_bili_dash_h264_urls(&dash_reply);
    }

    if urls.is_empty() {
        return Err(MvError::NoStream);
    }
    Ok(ResolvedMvStream {
        cache_key,
        cid: Some(cid),
        urls,
        referer: Some(referer),
        allow_netease_vod_http: false,
    })
}

// ---------------------------------------------------------------------------
// Candidate ranking & public search / auto-match APIs
// ---------------------------------------------------------------------------

fn norm_lower(s: &str) -> String {
    s.nfkc().flat_map(char::to_lowercase).collect()
}

fn has_official_mv_tag(title_lower: &str) -> i32 {
    if title_lower.contains("official mv")
        || title_lower.contains("official music video")
        || title_lower.contains("官方mv")
        || title_lower.contains("官方 mv")
        || title_lower.contains("原版mv")
        || title_lower.contains("音乐录影带")
    {
        return 14;
    }
    if title_lower.contains("【mv】")
        || title_lower.contains("[mv]")
        || title_lower.contains("(mv)")
        || title_lower.contains("（mv）")
        || title_lower.contains("m/v")
        || title_lower
            .split(|c: char| !c.is_alphanumeric())
            .any(|tok| tok == "mv")
    {
        return 7;
    }
    0
}

fn non_mv_penalty(title_lower: &str, wanted_title_lower: &str) -> i32 {
    const HEAVY: [&str; 17] = [
        "cover",
        "翻唱",
        "reaction",
        "反应",
        "教学",
        "tutorial",
        "琴谱",
        "钢琴",
        "piano",
        "吉他",
        "guitar",
        "伴奏",
        "karaoke",
        "ktv",
        "鬼畜",
        "混剪",
        "饭拍",
    ];
    const MEDIUM: [&str; 7] = [
        "instrumental",
        "纯音乐",
        "remix",
        "dj",
        "mad",
        "amv",
        "剪辑",
    ];
    const LIGHT: [&str; 2] = ["live", "现场"];

    let mut penalty = 0i32;
    if HEAVY
        .iter()
        .any(|kw| title_lower.contains(kw) && !wanted_title_lower.contains(kw))
    {
        penalty += 26;
    }
    if MEDIUM
        .iter()
        .any(|kw| title_lower.contains(kw) && !wanted_title_lower.contains(kw))
    {
        penalty += 14;
    }
    if LIGHT
        .iter()
        .any(|kw| title_lower.contains(kw) && !wanted_title_lower.contains(kw))
    {
        penalty += 6;
    }
    penalty
}

/// Ranks MV candidates against `hint` using `metadata_catalog::score_fields`
/// plus bonuses for exact `mvid`/`bvid`, official MV markers, and duration match.
pub fn rank_candidates(
    hint: &MvTrackHint,
    candidates: Vec<MvCandidate>,
    exact_netease_mvid: Option<&str>,
) -> Vec<MvCandidate> {
    let seed = Seed {
        title: hint.title.clone(),
        artist: hint.artist.clone(),
        album: hint.album.clone(),
        duration_ms: hint.duration_ms,
    };
    let wanted_title_lower = norm_lower(&hint.title);
    let mut best_by_key: HashMap<(MvSource, String), (bool, i32, MvCandidate)> = HashMap::new();

    for mut cand in candidates {
        let exact = match cand.source {
            MvSource::Netease => exact_netease_mvid == Some(cand.id.as_str()),
            MvSource::Bilibili => hint.bilibili_bvid.as_deref() == Some(cand.id.as_str()),
        };
        let base = if hint.title.trim().is_empty() && hint.artist.trim().is_empty() {
            50i32
        } else {
            metadata_catalog::score_fields(&seed, &cand.title, &cand.artist, "", cand.duration_ms)
                as i32
        };
        let title_lower = norm_lower(&cand.title);
        let mut raw = base;
        if exact {
            raw += 45;
        }
        raw += has_official_mv_tag(&title_lower);
        if cand.source == MvSource::Netease {
            raw += 5;
        }
        raw -= non_mv_penalty(&title_lower, &wanted_title_lower);

        if let (Some(want_ms), Some(got_ms)) = (hint.duration_ms, cand.duration_ms)
            && want_ms > 0
            && got_ms > 0
        {
            let diff = want_ms.abs_diff(got_ms);
            if diff <= 3_000 {
                raw += 8;
            } else if diff <= 8_000 {
                raw += 4;
            } else if diff > 60_000
                || got_ms > want_ms.saturating_mul(22) / 10
                || got_ms < want_ms.saturating_mul(45) / 100
            {
                raw -= 24;
            }
        }

        cand.score = if exact {
            100
        } else {
            raw.clamp(0, 100) as u8
        };

        let key = (cand.source, cand.id.clone());
        match best_by_key.get(&key) {
            Some((prev_exact, prev_raw, _)) if (*prev_exact, *prev_raw) >= (exact, raw) => {}
            _ => {
                best_by_key.insert(key, (exact, raw, cand));
            }
        }
    }

    let mut ranked: Vec<(bool, i32, MvCandidate)> = best_by_key.into_values().collect();
    ranked.sort_by(|a, b| {
        (
            b.0,
            b.1,
            b.2.source == MvSource::Netease,
            b.2.score,
        )
            .cmp(&(
                a.0,
                a.1,
                a.2.source == MvSource::Netease,
                a.2.score,
            ))
    });
    ranked.into_iter().map(|(_, _, c)| c).collect()
}

pub async fn search_netease(
    query: &str,
    hint: Option<&MvTrackHint>,
) -> Result<Vec<MvCandidate>, MvError> {
    let rows = netease_search_raw(query).await?;
    Ok(match hint {
        Some(h) if !h.title.trim().is_empty() || !h.artist.trim().is_empty() => {
            rank_candidates(h, rows, None)
        }
        _ => rows,
    })
}

pub async fn search_bilibili(
    query: &str,
    hint: Option<&MvTrackHint>,
) -> Result<Vec<MvCandidate>, MvError> {
    let rows = bili_search_raw(query).await?;
    Ok(match hint {
        Some(h) if !h.title.trim().is_empty() || !h.artist.trim().is_empty() => {
            rank_candidates(h, rows, None)
        }
        _ => rows,
    })
}

pub async fn search_all(
    query: &str,
    hint: Option<&MvTrackHint>,
) -> Result<Vec<MvCandidate>, MvError> {
    let query = sanitize_query(query)?;
    let (wy_res, bili_res) = tokio::join!(netease_search_raw(&query), bili_search_raw(&query));
    let mut combined = Vec::new();
    let mut first_err = None;
    match wy_res {
        Ok(rows) => combined.extend(rows),
        Err(e) => first_err = Some(e),
    }
    match bili_res {
        Ok(rows) => combined.extend(rows),
        Err(e) => {
            if first_err.is_none() {
                first_err = Some(e);
            }
        }
    }
    if combined.is_empty()
        && let Some(err) = first_err
    {
        return Err(err);
    }
    if let Some(h) = hint
        && (!h.title.trim().is_empty() || !h.artist.trim().is_empty())
    {
        Ok(rank_candidates(h, combined, None))
    } else {
        Ok(combined)
    }
}

/// Concurrently queries NetEase + Bilibili (including direct `mvid` / `bvid`
/// lookups when track IDs are known) and ranks all MV candidates.
pub async fn auto_match(hint: &MvTrackHint) -> Result<Vec<MvCandidate>, MvError> {
    if !hint.is_searchable() {
        return Err(MvError::InvalidQuery);
    }
    let query = hint.default_query();
    let bili_mv_query = if query.is_empty() {
        String::new()
    } else if norm_lower(&query).contains("mv") {
        query.clone()
    } else {
        format!("{query} MV")
    };

    let wy_fut = async {
        let mut out = Vec::new();
        let mut exact_mvid: Option<String> = None;
        if let Some(song_id) = hint.netease_song_id.as_deref()
            && let Ok(Some(direct)) = netease_direct_mv_for_song(song_id).await
        {
            exact_mvid = Some(direct.id.clone());
            out.push(direct);
        }
        let search_res = if !query.is_empty() {
            netease_search_raw(&query).await
        } else {
            Ok(Vec::new())
        };
        match search_res {
            Ok(rows) => {
                out.extend(rows);
                Ok((out, exact_mvid))
            }
            Err(e) if out.is_empty() => Err(e),
            Err(_) => Ok((out, exact_mvid)),
        }
    };

    let bili_fut = async {
        let mut out = Vec::new();
        if let Ok(Some(direct)) = bili_direct_candidate(hint).await {
            out.push(direct);
        }
        let search_res = if !bili_mv_query.is_empty() {
            match bili_search_raw(&bili_mv_query).await {
                Ok(rows) if !rows.is_empty() => Ok(rows),
                Ok(_) if bili_mv_query != query => bili_search_raw(&query).await,
                other => other,
            }
        } else {
            Ok(Vec::new())
        };
        match search_res {
            Ok(rows) => {
                out.extend(rows);
                Ok(out)
            }
            Err(e) if out.is_empty() => Err(e),
            Err(_) => Ok(out),
        }
    };

    let (wy_res, bili_res) = tokio::join!(wy_fut, bili_fut);
    let mut combined = Vec::new();
    let mut exact_mvid = None;
    let mut first_err = None;

    match wy_res {
        Ok((rows, direct_id)) => {
            exact_mvid = direct_id;
            combined.extend(rows);
        }
        Err(e) => first_err = Some(e),
    }
    match bili_res {
        Ok(rows) => combined.extend(rows),
        Err(e) => {
            if first_err.is_none() {
                first_err = Some(e);
            }
        }
    }

    if combined.is_empty() {
        return match first_err {
            Some(err) => Err(err),
            None => Ok(Vec::new()),
        };
    }
    Ok(rank_candidates(hint, combined, exact_mvid.as_deref()))
}

pub async fn resolve_stream(candidate: &MvCandidate) -> Result<ResolvedMvStream, MvError> {
    match candidate.source {
        MvSource::Netease => resolve_netease_stream(&candidate.id).await,
        MvSource::Bilibili => resolve_bilibili_stream(&candidate.id, candidate.cid).await,
    }
}

// ---------------------------------------------------------------------------
// Bounded streaming disk cache (`<data_dir>/cache/mv/`)
// ---------------------------------------------------------------------------

struct TempFileGuard {
    path: Option<PathBuf>,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn defuse(&mut self) {
        self.path = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

fn validate_redirect_url(
    current: &Url,
    location: &str,
    allow_netease_vod_http: bool,
) -> Result<Url, MvError> {
    let joined = current.join(location).map_err(|_| MvError::Http)?;
    let checked = checked_public_url(joined.as_str()).ok_or(MvError::Http)?;
    if checked.scheme() == "https" {
        return Ok(checked);
    }
    if allow_netease_vod_http
        && checked.scheme() == "http"
        && matches!(checked.host(), Some(url::Host::Domain(_)))
        && checked
            .host_str()
            .is_some_and(is_netease_vod_http_fallback_host)
    {
        return Ok(checked);
    }
    Err(MvError::Http)
}

async fn stream_url_to_file(
    initial_url: &Url,
    referer: Option<&str>,
    allow_netease_vod_http: bool,
    tmp_path: &Path,
    control: &MvDownloadControl,
) -> Result<(), MvError> {
    if control.is_cancelled() {
        return Err(MvError::Cancelled);
    }
    let mut current = initial_url.clone();
    let mut response = None;

    for hop in 0..=MAX_REDIRECTS {
        if control.is_cancelled() {
            return Err(MvError::Cancelled);
        }
        let client = if current.scheme() == "https" {
            lx_https::pinned_public_https(&current, None)
                .await
                .map_err(|_| MvError::Network)?
        } else if allow_netease_vod_http {
            lx_https::pinned_public_http(&current, None)
                .await
                .map_err(|_| MvError::Network)?
        } else {
            return Err(MvError::Http);
        };
        let mut req = client
            .get(current.clone())
            .header("User-Agent", DESKTOP_UA)
            .header("Accept", "*/*");
        if let Some(r) = referer {
            req = req.header("Referer", r);
        }
        let reply = tokio::time::timeout(CHUNK_READ_TIMEOUT, req.send())
            .await
            .map_err(|_| MvError::Network)?
            .map_err(|_| MvError::Network)?;

        if reply.status().is_redirection() {
            if hop == MAX_REDIRECTS {
                return Err(MvError::Http);
            }
            let loc = reply
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or(MvError::Http)?;
            current = validate_redirect_url(&current, loc, allow_netease_vod_http)?;
            continue;
        }
        if !reply.status().is_success() {
            return Err(MvError::Http);
        }
        response = Some(reply);
        break;
    }

    let mut response = response.ok_or(MvError::Http)?;
    if let Some(mime) = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
    {
        let lower = mime.to_ascii_lowercase();
        if lower.starts_with("text/") || lower.contains("json") || lower.contains("html") {
            return Err(MvError::UnsupportedResponse);
        }
    }

    let expected_len = response.content_length();
    if let Some(len) = expected_len {
        if len > MAX_MV_FILE_BYTES {
            return Err(MvError::TooLarge);
        }
        control.total_bytes.store(len, Ordering::Release);
    } else {
        control.total_bytes.store(0, Ordering::Release);
    }
    control.received_bytes.store(0, Ordering::Release);

    let file = tokio::fs::File::create(tmp_path)
        .await
        .map_err(|_| MvError::Io)?;
    let mut writer = tokio::io::BufWriter::with_capacity(STREAM_BUF_CAPACITY, file);
    let mut received: u64 = 0;
    let mut first_chunk_checked = false;

    loop {
        if control.is_cancelled() {
            return Err(MvError::Cancelled);
        }
        let next = tokio::time::timeout(CHUNK_READ_TIMEOUT, response.chunk())
            .await
            .map_err(|_| MvError::Network)?
            .map_err(|_| MvError::Network)?;
        let Some(chunk) = next else {
            break;
        };
        if control.is_cancelled() {
            return Err(MvError::Cancelled);
        }
        if chunk.is_empty() {
            continue;
        }
        if !first_chunk_checked {
            first_chunk_checked = true;
            let trimmed = chunk.iter().copied().skip_while(|b| b.is_ascii_whitespace()).next();
            if matches!(trimmed, Some(b'<' | b'{')) {
                return Err(MvError::UnsupportedResponse);
            }
        }
        received = received.saturating_add(chunk.len() as u64);
        if received > MAX_MV_FILE_BYTES {
            return Err(MvError::TooLarge);
        }
        writer
            .write_all(&chunk)
            .await
            .map_err(|_| MvError::Io)?;
        control.received_bytes.store(received, Ordering::Release);
    }

    writer.flush().await.map_err(|_| MvError::Io)?;
    drop(writer);

    if control.is_cancelled() {
        return Err(MvError::Cancelled);
    }
    if received < MIN_VALID_MP4_BYTES {
        return Err(MvError::UnsupportedResponse);
    }
    if let Some(expected) = expected_len
        && received < expected
    {
        return Err(MvError::Network);
    }
    Ok(())
}

/// Downloads and caches `candidate` to `<data_dir>/cache/mv/<key>.mp4`,
/// streaming chunks directly to `<key>.mp4.tmp` and atomically renaming.
/// Reuses an existing cached `.mp4` immediately when available.
pub async fn download_to_cache(
    candidate: &MvCandidate,
    control: &MvDownloadControl,
) -> Result<PathBuf, MvError> {
    if control.is_cancelled() {
        return Err(MvError::Cancelled);
    }
    let dir = cache_dir();

    // Fast path: cache hit without any network request when full key is known.
    if let Some(key) = candidate.cache_key()
        && let Some(cached) = lookup_cached_by_key(&dir, &key)
    {
        return Ok(cached);
    }

    let resolved = resolve_stream(candidate).await?;
    if control.is_cancelled() {
        return Err(MvError::Cancelled);
    }
    if !valid_cache_key(&resolved.cache_key) {
        return Err(MvError::InvalidQuery);
    }
    if let Some(cached) = lookup_cached_by_key(&dir, &resolved.cache_key) {
        return Ok(cached);
    }
    if resolved.urls.is_empty() {
        return Err(MvError::NoStream);
    }

    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|_| MvError::Io)?;

    let final_path = dir.join(format!("{}.mp4", resolved.cache_key));
    let primary_tmp = dir.join(format!("{}.mp4.tmp", resolved.cache_key));
    // If a recently cancelled download still holds the primary `.tmp` handle on
    // Windows, fall back to a unique sibling temp path in the same directory.
    let tmp_path = match fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&primary_tmp)
    {
        Ok(_) => primary_tmp,
        Err(_) => dir.join(format!(
            "{}.{:08x}.mp4.tmp",
            resolved.cache_key,
            rand::random::<u32>()
        )),
    };
    let mut guard = TempFileGuard::new(tmp_path.clone());

    let mut last_err = MvError::NoStream;
    let mut succeeded = false;
    for url in &resolved.urls {
        if control.is_cancelled() {
            return Err(MvError::Cancelled);
        }
        control.reset_progress();
        match stream_url_to_file(
            url,
            resolved.referer.as_deref(),
            resolved.allow_netease_vod_http,
            &tmp_path,
            control,
        )
        .await
        {
            Ok(()) => {
                succeeded = true;
                break;
            }
            Err(MvError::Cancelled) => return Err(MvError::Cancelled),
            Err(MvError::TooLarge) => return Err(MvError::TooLarge),
            Err(err) => {
                tracing::debug!(
                    target: "meliora::mv",
                    host = url.host_str().unwrap_or(""),
                    error = %err,
                    "MV CDN candidate failed, trying next URL"
                );
                last_err = err;
            }
        }
    }
    if !succeeded {
        return Err(last_err);
    }

    if let Err(err) = tokio::fs::rename(&tmp_path, &final_path).await {
        // Another caller may have completed or locked the exact same cached file.
        if let Some(cached) = lookup_cached_by_key(&dir, &resolved.cache_key) {
            return Ok(cached);
        }
        tracing::warn!(target: "meliora::mv", error = %err, "atomic rename of MV cache failed");
        return Err(MvError::Io);
    }
    guard.defuse();
    touch_mtime(&final_path);

    let prune_dir = dir.clone();
    let keep = final_path.clone();
    let _ = tokio::task::spawn_blocking(move || {
        prune_cache_dir(&prune_dir, MAX_MV_CACHE_BYTES, MAX_MV_CACHE_FILES, Some(&keep));
    })
    .await;

    Ok(final_path)
}

/// Evicts oldest cached `.mp4` files by mtime until total size `<= max_bytes`
/// and file count `<= max_files`, never removing `keep`. Also cleans stale
/// orphaned `.mp4.tmp` files.
pub fn prune_cache_dir(dir: &Path, max_bytes: u64, max_files: usize, keep: Option<&Path>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total_bytes: u64 = 0;

    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.file_type().is_symlink() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
        if name.ends_with(".mp4.tmp") {
            if now.duration_since(mtime).unwrap_or_default() >= STALE_TMP_AGE {
                let _ = fs::remove_file(&path);
            }
            continue;
        }
        if !name.ends_with(".mp4") {
            continue;
        }
        let len = meta.len();
        total_bytes = total_bytes.saturating_add(len);
        files.push((path, len, mtime));
    }

    if files.len() <= max_files && total_bytes <= max_bytes {
        return;
    }

    // Oldest modification time first; tie-break by path for deterministic tests.
    files.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(&b.0)));

    let mut remaining_files = files.len();
    for (path, len, _) in files {
        if remaining_files <= max_files && total_bytes <= max_bytes {
            break;
        }
        if keep.is_some_and(|k| k == path) {
            continue;
        }
        if fs::remove_file(&path).is_ok() {
            remaining_files = remaining_files.saturating_sub(1);
            total_bytes = total_bytes.saturating_sub(len);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    #[test]
    fn netease_search_detail_and_cdn_validation() {
        let search_json = json!({
            "code": 200,
            "result": {
                "mvCount": 2,
                "mvs": [
                    {
                        "id": 10945198,
                        "name": "<em>稻香</em> (Official MV)",
                        "artistName": "周杰伦",
                        "artists": [{"id": 6452, "name": "周杰伦"}],
                        "cover": "http://p1.music.126.net/abcdef123456/109951163000000000.jpg",
                        "duration": 223000
                    },
                    {
                        "id": 10945198,
                        "name": "Duplicate should be skipped",
                        "artistName": "周杰伦",
                        "duration": 223000
                    },
                    {
                        "id": 0,
                        "name": "Invalid zero id",
                        "artistName": "X"
                    }
                ]
            }
        });
        let rows = parse_netease_mv_search(&serde_json::to_vec(&search_json).unwrap()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source, MvSource::Netease);
        assert_eq!(rows[0].id, "10945198");
        assert_eq!(rows[0].title, "稻香 (Official MV)");
        assert_eq!(rows[0].artist, "周杰伦");
        assert_eq!(rows[0].duration_ms, Some(223_000));
        assert_eq!(
            rows[0].cover_url.as_deref(),
            Some("https://p1.music.126.net/abcdef123456/109951163000000000.jpg")
        );

        let song_detail = json!({
            "code": 200,
            "songs": [{"id": 186016, "mvid": 5302267}]
        });
        assert_eq!(
            parse_netease_song_mvid(&serde_json::to_vec(&song_detail).unwrap(), "186016").as_deref(),
            Some("5302267")
        );

        let mv_detail = json!({
            "code": 200,
            "data": {
                "id": 5302267,
                "name": "晴天",
                "artistName": "周杰伦",
                "duration": 269000,
                "brs": {
                    "480": "http://vodkgeyttp8.vod.126.net/cloudmusic/480.mp4",
                    "1080": "http://vodkgeyttp8.vod.126.net/cloudmusic/1080.mp4",
                    "720": "https://vodkgeyttp9.vod.126.net/cloudmusic/720.mp4"
                }
            }
        });
        let (cand, urls) =
            parse_netease_mv_detail(&serde_json::to_vec(&mv_detail).unwrap()).unwrap();
        assert_eq!(cand.unwrap().id, "5302267");
        // Highest bitrate (1080p) upgraded to HTTPS first, then vetted vod.126.net HTTP fallback.
        assert_eq!(
            urls[0].as_str(),
            "https://vodkgeyttp8.vod.126.net/cloudmusic/1080.mp4"
        );
        assert_eq!(
            urls[1].as_str(),
            "http://vodkgeyttp8.vod.126.net/cloudmusic/1080.mp4"
        );
        assert_eq!(
            urls[2].as_str(),
            "https://vodkgeyttp9.vod.126.net/cloudmusic/720.mp4"
        );

        // Untrusted / SSRF URLs are rejected.
        assert!(expand_netease_mv_urls("https://evil.invalid/a.mp4").is_empty());
        assert!(expand_netease_mv_urls("http://127.0.0.1/a.mp4").is_empty());
        assert!(expand_netease_mv_urls("http://vod.126.net.evil.com/a.mp4").is_empty());
        // Non-vod music.126.net upgrades to HTTPS without retaining HTTP fallback.
        let music_urls = expand_netease_mv_urls("http://m7.music.126.net/clip.mp4");
        assert_eq!(music_urls.len(), 1);
        assert_eq!(music_urls[0].scheme(), "https");
    }

    #[test]
    fn bilibili_search_and_h264_only_stream_selection() {
        let search = json!({
            "code": 0,
            "data": {
                "result": [
                    {
                        "bvid": "BV1xx411c7mD",
                        "title": "【官方MV】<em class=\"keyword\">晴天</em> - 周杰伦",
                        "author": "杰威尔音乐",
                        "pic": "//i0.hdslb.com/bfs/archive/0123456789abcdef0123456789abcdef01234567.jpg",
                        "duration": "4:29"
                    },
                    {
                        "bvid": "BV1yy411c7mE",
                        "title": "Long Concert",
                        "author": "Live",
                        "pic": "http://i1.hdslb.com/bfs/archive/abcdef0123456789abcdef0123456789abcdef01.jpg",
                        "duration": "1:02:05"
                    },
                    {
                        "bvid": "invalid_id",
                        "title": "Skip Me",
                        "author": "Bad"
                    }
                ]
            }
        });
        let rows = parse_bili_mv_search(&search).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "【官方MV】晴天 - 周杰伦");
        assert_eq!(rows[0].duration_ms, Some((4 * 60 + 29) * 1000));
        assert_eq!(rows[1].duration_ms, Some((3600 + 120 + 5) * 1000));
        assert!(rows[0].cover_url.as_deref().unwrap().starts_with("https://i0.hdslb.com/"));

        // Progressive durl selection accepts mp4 and rejects flv.
        let durl_ok = json!({
            "code": 0,
            "data": {
                "durl": [{
                    "url": "https://cn-sh-fx.bilivideo.com/upgcxcode/video.mp4?e=1",
                    "backup_url": ["https://upos-hz-mirrorakam.akamaized.net/upgcxcode/video.mp4?e=2"]
                }]
            }
        });
        let durl_urls = select_bili_durl_urls(&durl_ok);
        assert_eq!(durl_urls.len(), 2);
        assert!(durl_urls[0].host_str().unwrap().ends_with(".bilivideo.com"));

        let durl_flv = json!({
            "code": 0,
            "data": {
                "durl": [{"url": "https://cn-sh-fx.bilivideo.com/upgcxcode/video.flv?e=1"}]
            }
        });
        assert!(select_bili_durl_urls(&durl_flv).is_empty());

        // DASH fallback strictly picks codecid == 7 (H.264/avc1), NEVER HEVC (12) or AV1 (13).
        let dash = json!({
            "code": 0,
            "data": {
                "dash": {
                    "video": [
                        {
                            "id": 80,
                            "codecid": 13,
                            "codecs": "av01.0.08M.08",
                            "bandwidth": 3_000_000,
                            "baseUrl": "https://cn-sh.bilivideo.com/av1.m4s"
                        },
                        {
                            "id": 80,
                            "codecid": 12,
                            "codecs": "hev1.1.6.L120.90",
                            "bandwidth": 2_500_000,
                            "baseUrl": "https://cn-sh.bilivideo.com/hevc.m4s"
                        },
                        {
                            "id": 64,
                            "codecid": 7,
                            "codecs": "avc1.640028",
                            "bandwidth": 1_200_000,
                            "baseUrl": "https://cn-sh.bilivideo.com/h264_720.m4s"
                        },
                        {
                            "id": 80,
                            "codecid": 7,
                            "codecs": "avc1.640032",
                            "bandwidth": 2_200_000,
                            "baseUrl": "https://cn-sh.bilivideo.com/h264_1080.m4s",
                            "backupUrl": ["https://upos.bilivideo.cn/h264_1080_bak.m4s"]
                        }
                    ]
                }
            }
        });
        let dash_urls = select_bili_dash_h264_urls(&dash);
        assert_eq!(dash_urls.len(), 2);
        assert_eq!(dash_urls[0].as_str(), "https://cn-sh.bilivideo.com/h264_1080.m4s");
        assert_eq!(dash_urls[1].as_str(), "https://upos.bilivideo.cn/h264_1080_bak.m4s");

        // When only HEVC/AV1 exist, returns empty (never passes incompatible codec to MF).
        let hevc_only = json!({
            "code": 0,
            "data": {
                "dash": {
                    "video": [
                        {"id": 80, "codecid": 12, "codecs": "hev1.1", "bandwidth": 2_000_000, "baseUrl": "https://cn-sh.bilivideo.com/hevc.m4s"},
                        {"id": 80, "codecid": 13, "codecs": "av01.0", "bandwidth": 2_000_000, "baseUrl": "https://cn-sh.bilivideo.com/av1.m4s"}
                    ]
                }
            }
        });
        assert!(select_bili_dash_h264_urls(&hevc_only).is_empty());

        // CDN validation rejects non-Bilibili / private hosts.
        assert!(validate_bili_cdn_url("https://evil.invalid/a.mp4").is_none());
        assert!(validate_bili_cdn_url("https://127.0.0.1/a.mp4").is_none());
        assert!(validate_bili_cdn_url("https://a.hdslb.com/v.mp4").is_some());
    }

    #[test]
    fn ranking_prefers_exact_match_and_official_mv_over_covers() {
        let hint = MvTrackHint {
            title: "晴天".into(),
            artist: "周杰伦".into(),
            album: "叶惠美".into(),
            duration_ms: Some(269_000),
            netease_song_id: Some("186016".into()),
            bilibili_bvid: None,
            bilibili_cid: None,
        };
        let candidates = vec![
            MvCandidate {
                source: MvSource::Bilibili,
                id: "BV1cover00001".into(),
                cid: None,
                title: "晴天 钢琴教学 翻唱 Cover".into(),
                artist: "某UP主".into(),
                cover_url: None,
                duration_ms: Some(480_000),
                score: 0,
            },
            MvCandidate {
                source: MvSource::Bilibili,
                id: "BV1mv00000002".into(),
                cid: None,
                title: "周杰伦 - 晴天 (Official MV)".into(),
                artist: "杰威尔音乐".into(),
                cover_url: None,
                duration_ms: Some(271_000),
                score: 0,
            },
            MvCandidate {
                source: MvSource::Netease,
                id: "5302267".into(),
                cid: None,
                title: "晴天".into(),
                artist: "周杰伦".into(),
                cover_url: None,
                duration_ms: Some(269_000),
                score: 0,
            },
        ];

        let ranked = rank_candidates(&hint, candidates, Some("5302267"));
        assert_eq!(ranked[0].id, "5302267");
        assert_eq!(ranked[0].score, 100);
        assert_eq!(ranked[1].id, "BV1mv00000002");
        assert_eq!(ranked[2].id, "BV1cover00001");
        assert!(ranked[1].score > ranked[2].score);

        // Exact Bilibili bvid beats everything when playing a Bilibili track.
        let bili_hint = MvTrackHint {
            title: "Demo".into(),
            artist: "Author".into(),
            bilibili_bvid: Some("BV1exact00001".into()),
            ..Default::default()
        };
        let ranked_bili = rank_candidates(
            &bili_hint,
            vec![
                MvCandidate {
                    source: MvSource::Netease,
                    id: "99".into(),
                    cid: None,
                    title: "Demo (Official MV)".into(),
                    artist: "Author".into(),
                    cover_url: None,
                    duration_ms: None,
                    score: 0,
                },
                MvCandidate {
                    source: MvSource::Bilibili,
                    id: "BV1exact00001".into(),
                    cid: Some(12345),
                    title: "Demo".into(),
                    artist: "Author".into(),
                    cover_url: None,
                    duration_ms: None,
                    score: 0,
                },
            ],
            None,
        );
        assert_eq!(ranked_bili[0].id, "BV1exact00001");
        assert_eq!(ranked_bili[0].score, 100);
    }

    #[test]
    fn cache_pruning_enforces_lru_file_count_and_byte_limits() {
        let dir = meliora_test_support::TestDir::new("mv-cache-prune");
        let base = SystemTime::now() - Duration::from_secs(1000);
        let write_entry = |name: &str, size: usize, age_offset_secs: u64| -> PathBuf {
            let path = dir.path().join(name);
            let mut f = fs::File::create(&path).unwrap();
            f.write_all(&vec![0xAB; size]).unwrap();
            f.set_modified(base + Duration::from_secs(age_offset_secs))
                .unwrap();
            path
        };

        let p1 = write_entry("wy_1.mp4", 100, 10);
        let p2 = write_entry("wy_2.mp4", 100, 20);
        let p3 = write_entry("wy_3.mp4", 100, 30);
        let p4 = write_entry("wy_4.mp4", 100, 40);
        let stale_tmp = write_entry("wy_old.mp4.tmp", 50, 0);

        // Limit to 2 files and 250 bytes, explicitly keeping p1 even though it is oldest.
        prune_cache_dir(dir.path(), 250, 2, Some(&p1));
        assert!(p1.exists(), "protected keep file must survive pruning");
        assert!(!p2.exists(), "oldest unprotected file must be evicted");
        assert!(!p3.exists(), "second oldest unprotected file must be evicted");
        assert!(p4.exists(), "newest file must survive pruning");
        assert!(!stale_tmp.exists(), "stale .mp4.tmp file must be cleaned up");

        // Now prune strictly by byte limit (150 bytes -> only 1 file of 100 bytes can remain).
        prune_cache_dir(dir.path(), 150, 10, Some(&p4));
        assert!(!p1.exists());
        assert!(p4.exists());
    }
}
