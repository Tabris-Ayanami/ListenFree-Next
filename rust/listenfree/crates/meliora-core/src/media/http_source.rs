//! 远程音频 URL 的 HTTP(S) 媒体源（例如酷狗直链）。
//!
//! 在 HTTP range 请求之上实现 symphonia 的 [`MediaSource`]（Read + Seek），
//! 于是远程曲目无需先整曲下载即可解码。顺序播放只开一次不设尾的 `Range`
//! 请求并逐块流式读取；跳转定位则丢弃响应体，在下一次读取时从目标偏移
//! 重新请求。
//!
//! URL 以不透明字符串承载在现有 `QueueItemData` 的 path 字段里，
//! 因此队列/会话的序列化无需改动。

use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    ffi::OsStr,
    hash::{Hash, Hasher},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use symphonia::core::io::MediaSource;
use tokio::sync::{Mutex as AsyncMutex, Semaphore};
use url::Url;
use zed_reqwest::{
    StatusCode,
    header::{CONTENT_RANGE, RANGE},
};

use crate::media::{symphonia::SymphoniaProvider, traits::MediaStream};
use crate::sync::RecoveredMutex;

/// 媒体流式传输共用的 client。连接池让顺序读取保持廉价；
/// 不设整体请求超时，因为一次开放尾的 range 响应要贯穿整首曲子保持打开。
static HTTP_CLIENT: LazyLock<zed_reqwest::Client> = LazyLock::new(|| {
    zed_reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        // 流式传输每首歌换一次主机；不显式设上限时，连接池默认 90 秒空闲
        // keep-alive 且每台主机不限空闲连接数（每条都钉住 hyper 的读缓冲）。
        .pool_max_idle_per_host(1)
        .pool_idle_timeout(Duration::from_secs(30))
        .user_agent(concat!("Meliora/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_else(|error| {
            // 与其他 HTTP client 保持一致：后端拒绝这套调优参数时，
            // 应降级为默认配置，而不是中断播放。
            tracing::warn!(%error, "media: falling back to the default HTTP client");
            zed_reqwest::Client::new()
        })
});

// 喂解码器期间等待任意单个网络事件（响应头、一个 body 块）的上限。
// 这个常量现在住在 `media::download` 里、紧挨 `http_download_to_file`——
// 同为按事件限时，只留一份定义。client 刻意不带总请求超时——range 响应体
// 要贯穿整曲打开——但下面的读取跑在播放线程上：没有这个上限，一个在
// body 中途卡停的服务端会永久阻塞播放主循环，命令不再被消费，
// 无进展跳曲也永不触发，于是 UI 显示"播放中"却一片静音。
// 把它以 IO 错误浮出，引擎就能像对待任何其他解码失败一样跳过这首。
use super::download::STREAM_IO_TIMEOUT;

/// 后台填充线程专用的更紧的按事件上限：填充路径上的每个网络事件
/// （`start_body` 请求、一个 body 块）都跑在那里，所以一次事件卡停只换来
/// 一次重连（零位移 seek → 全新的 ranged 请求），而不是在一次阻塞读取上
/// 烧掉 consumer 卡停预算的三分之一。健康的 CDN 每个事件远在 1 秒内送达；
/// consumer 的 30 秒卡停预算容忍约 4 轮重连。`connect`（在播放/准备线程上
/// 内联打开）保持较宽的 [`STREAM_IO_TIMEOUT`]。
const FILL_IO_TIMEOUT: Duration = Duration::from_secs(5);

/// 流中途的 URL 刷新钩子：当一次重新请求被 HTTP 4xx 拒绝时调用一次
/// （开流时还有效的签名 URL 在播放途中过期了）。返回新 URL；
/// provider 已无法给出时返回 `None`。由播放层构造（provider 身份与质量
/// 设置在那一侧），并在打开时安装到源上；跑在填充线程上，
/// 对该 provider 调用的阻塞由钩子自身限时。
pub type MediaUrlRefresh = Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>;

/// Upstream CDN rejection indicating a signed/expiring media URL needs renewal.
/// Local authorization, origin/DNS policy denials, revoked grants, and redirects
/// never produce this error.
#[derive(Debug, thiserror::Error)]
#[error("remote URL expired or rejected by CDN")]
pub struct ExpiredMediaLink;

fn expired_link(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|cause| cause.is::<ExpiredMediaLink>())
}

/// Identity-bound transport authority, supplied by the trusted provider layer,
/// never inferred from a script result URL. Restricted media cannot use the
/// ambient client, shared disk cache or a local filesystem fallback.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MediaAccess {
    #[default]
    Legacy,
    Denied,
    Approved {
        script_id: String,
        broker: Arc<crate::online_sources::lx_https::ApprovedHttpsBroker>,
    },
    Bilibili { broker: Arc<crate::online_sources::bilibili_playback::BiliMediaBroker> },
    Radio {
        track: Arc<crate::online_sources::radio_playback::AuthorizedRadioTrack>,
    },
    #[cfg(feature = "listenfree_source_smoke")]
    Fixture {
        origin: String,
    },
}

impl MediaAccess {
    pub fn allows_shared_cache(&self) -> bool {
        matches!(self, Self::Legacy)
    }

    /// Only exact active authority (or the explicitly compiled diagnostic
    /// fixture) may resolve a reserved queue key; never legacy ambient HTTP.
    pub fn can_resolve_queue_marker(&self) -> bool {
        match self {
            Self::Approved { .. } | Self::Bilibili { .. } | Self::Radio { .. } => {
                self.is_authorized()
            }
            #[cfg(feature = "listenfree_source_smoke")]
            Self::Fixture { .. } => true,
            _ => false,
        }
    }

    pub fn is_authorized(&self) -> bool {
        match self {
            Self::Denied => false,
            Self::Approved { broker, .. } => broker.is_current(),
            Self::Bilibili { broker } => broker.is_current(),
            Self::Radio { track } => track.valid(),
            _ => true,
        }
    }

    pub fn validate_path(&self, path: &Path) -> bool {
        if crate::online_sources::is_reserved_queue_path(path) { return false; }
        let Some(raw) = path.to_str() else {
            return matches!(self, Self::Legacy);
        };
        match self {
            Self::Legacy => true,
            Self::Denied => false,
            Self::Bilibili { broker } => broker.validates(raw),
            Self::Radio { track } => {
                track.valid() && crate::online_sources::radio_playback::valid_public_radio_url(raw)
            }
            Self::Approved { script_id, broker } => {
                broker.bound_to(script_id) && broker.validate_media_url(raw).is_ok()
            }
            #[cfg(feature = "listenfree_source_smoke")]
            Self::Fixture { origin } => {
                raw == format!("{origin}/expired.flac") || raw == format!("{origin}/fresh.flac")
            }
        }
    }

    async fn client(&self, url: &Url) -> io::Result<zed_reqwest::Client> {
        if !self.validate_path(Path::new(url.as_str())) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "media origin not approved",
            ));
        }
        match self {
            Self::Legacy => Ok(HTTP_CLIENT.clone()),
            Self::Denied => Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "media access denied",
            )),
            Self::Bilibili { broker } => broker.client(url).await.ok_or_else(||io::Error::new(io::ErrorKind::PermissionDenied,"Bilibili media grant denied")),
            Self::Radio { .. } => zed_reqwest::Client::builder()
                .redirect_policy(zed_reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(10))
                .user_agent("ListenFree Next")
                .build()
                .map_err(|_| io::Error::other("radio media client unavailable")),
            Self::Approved { broker, .. } => {
                broker.media_client(url.as_str()).await.map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "media DNS/origin policy denied",
                    )
                })
            }
            #[cfg(feature = "listenfree_source_smoke")]
            Self::Fixture { .. } => zed_reqwest::Client::builder()
                .no_proxy()
                .redirect_policy(zed_reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(4))
                .build()
                .map_err(|_| io::Error::other("fixture media client unavailable")),
        }
    }

    // Explicit user-initiated download uses the same exact origin/DNS and
    // revocation policy as playback, never the ambient legacy client.
    pub(crate) async fn get_download_response(
        &self, url: &Url, resume: Option<(u64, &str)>,
    ) -> io::Result<zed_reqwest::Response> {
        if !self.can_resolve_queue_marker() || matches!(self, Self::Radio { .. }) {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "download grant unavailable"));
        }
        let range=resume.map(|(offset,_)|format!("bytes={offset}-"));
        self.get_response(url, range, resume.map(|(_,validator)|validator)).await
    }

    async fn get_range(&self,url:&Url,range:Option<String>)->io::Result<zed_reqwest::Response>{
        self.get_response(url,range,None).await
    }

    async fn client_for_hop(&self, url: &Url, hop: usize) -> io::Result<zed_reqwest::Client> {
        if hop > 0
            && let Self::Bilibili { broker } = self
        {
            return broker.redirect_client(url).await.ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Bilibili redirect target denied",
                )
            });
        }
        self.client(url).await
    }

    async fn get_response(
        &self,
        url: &Url,
        range: Option<String>,
        validator: Option<&str>,
    ) -> io::Result<zed_reqwest::Response> {
        let mut current = url.clone();
        let allow_public_redirects =
            matches!(self, Self::Approved { broker, .. } if !broker.is_origin_restricted())
                || matches!(self, Self::Bilibili { .. } | Self::Radio { .. });
        for hop in 0..=5usize {
            let client = self.client_for_hop(&current, hop).await?;
            let mut req = client.get(current.clone());
            if !matches!(self, Self::Legacy) {
                req = req.header("Accept-Encoding", "identity");
            }
            if matches!(self, Self::Approved { broker, .. } if !broker.is_origin_restricted()) {
                req = req.header(
                    "User-Agent",
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                );
            }
            if let Self::Bilibili { broker } = self {
                req = req
                    .header("Referer", broker.referer())
                    .header("User-Agent", "ListenFree Next");
            }
            if let Some(range) = range.as_deref() {
                req = req.header(RANGE, range);
            }
            if let Some(validator) = validator {
                req = req.header("If-Range", validator);
            }
            let response = req
                .send()
                .await
                .map_err(|e| io::Error::other(format!("HTTP request failed: {}", e.without_url())))?;
            if allow_public_redirects
                && hop < 5
                && matches!(
                    response.status(),
                    StatusCode::MOVED_PERMANENTLY
                        | StatusCode::FOUND
                        | StatusCode::SEE_OTHER
                        | StatusCode::TEMPORARY_REDIRECT
                        | StatusCode::PERMANENT_REDIRECT
                )
            {
                if !self.is_authorized() {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "media grant revoked",
                    ));
                }
                let Some(location) = response
                    .headers()
                    .get(zed_reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                else {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "redirect missing location",
                    ));
                };
                current = current.join(location).map_err(|_| {
                    io::Error::new(io::ErrorKind::PermissionDenied, "invalid redirect URL")
                })?;
                continue;
            }
            self.check_status(response.status())?;
            return Ok(response);
        }
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "too many redirects",
        ))
    }

    fn is_expired_cdn_status(&self, status: StatusCode) -> bool {
        if !self.can_resolve_queue_marker() {
            return false;
        }
        match self {
            // Real music CDNs (NetEase, QQ, KuWo, KuGou, Migu, Bilibili *.bilivideo.com)
            // commonly return 403 Forbidden (and occasionally 401/404/410) when signed
            // media URLs expire. Local grant/SSRF/origin/redirect denials fail before
            // reaching check_status and never produce ExpiredMediaLink.
            Self::Approved { .. } | Self::Bilibili { .. } | Self::Radio { .. } => matches!(
                status,
                StatusCode::UNAUTHORIZED
                    | StatusCode::FORBIDDEN
                    | StatusCode::NOT_FOUND
                    | StatusCode::GONE
            ),
            #[cfg(feature = "listenfree_source_smoke")]
            Self::Fixture { .. } => status == StatusCode::GONE,
            Self::Legacy | Self::Denied => false,
        }
    }

    fn check_status(&self, status: StatusCode) -> io::Result<()> {
        if !self.is_authorized() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "media grant revoked",
            ));
        }
        // error_for_status accepts redirects. Never decode or follow a 3xx.
        if self.is_expired_cdn_status(status) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                ExpiredMediaLink,
            ));
        }
        if !status.is_success() {
            let kind = if status.is_client_error() || status.is_redirection() {
                io::ErrorKind::PermissionDenied
            } else {
                io::ErrorKind::Other
            };
            return Err(io::Error::new(
                kind,
                format!("remote URL rejected (HTTP {status})"),
            ));
        }
        Ok(())
    }
}

/// Explicit restricted media entry point. Cache population and cache lookup
/// are deliberately excluded until there is identity-bound cache authority.
pub fn open_http_media_with_access(
    path: &Path,
    refresh: Option<MediaUrlRefresh>,
    populate_cache: bool,
    access: MediaAccess,
) -> anyhow::Result<Box<dyn MediaStream>> {
    anyhow::ensure!(!crate::online_sources::is_reserved_queue_path(path), "reserved queue marker");
    if access.allows_shared_cache() {
        return open_http_media_inner(path, refresh, populate_cache);
    }
    anyhow::ensure!(access.validate_path(path), "media origin not approved");
    let url = Url::parse(
        path.to_str()
            .ok_or_else(|| anyhow::anyhow!("invalid media path"))?,
    )
    .map_err(|_| anyhow::anyhow!("invalid media URL"))?;
    if let MediaAccess::Radio { track } = &access
        && track.is_live()
    {
        return crate::media::radio_stream::open_live_radio_media(&url);
    }
    // Bilibili DASH uses fragmented audio MP4 even when the provider labels
    // the URL .m4a/.mp4. Select its EOF/seek compatibility path by authority.
    let ext=if matches!(&access,MediaAccess::Bilibili{..}){Some("m4s".to_owned())}else{url_extension(&url)};
    let source = HttpRangeSource::connect_with_access(url, refresh, access)
        .map_err(|e| {
            if expired_link(&e) {
                anyhow::Error::new(ExpiredMediaLink)
            } else {
                anyhow::anyhow!("restricted media open failed: {e}")
            }
        })?;
    let source = crate::media::prefetch::PrefetchSource::new(source);
    SymphoniaProvider
        .open_source(Box::new(source), ext.as_deref().map(OsStr::new))
        .map_err(|e| anyhow::anyhow!("failed to probe remote media: {e}"))
}

/// 单次封面下载（`http_cover_bytes`）的请求级上限。
const COVER_FETCH_TIMEOUT: Duration = Duration::from_secs(15);

/// `http_cover_bytes` 收集响应体的硬上限。正常封面（2048px 档，现行阶梯
/// 最大档）只有几 MB，超限只可能是异常/重定向 CDN 响应；Content-Length 超限在收集开始
/// 前拒绝，头缺失（chunked）时在收集途中截断，而不是收集完再丢弃——写
/// 盘路径的容量检查发生在收集之后，拦不住内存峰值。
const COVER_MAX_BYTES: u64 = 64 * 1024 * 1024;

/// 下载一个小远程资源的字节（例如酷狗专辑封面图）。
/// 只有「服务端明确说没有」——404/410、空响应体、超容量——才返回 `Ok(None)`；
/// 其余非成功状态（403/429/5xx）与发送/IO 错误以 `Err` 原样传播，由调用方
/// （`cover_art.rs` 的尺寸梯队）区分：`Ok(None)` 是真落空、可入会话负缓存，
/// `Err` 是瞬态失败、不得把档位拉黑一整场会话。
/// 用一次全新请求配较短超时，使封面抓取绝不会被上面那个长连接的流式
/// client 拖住。
///
/// 返回聚合缓冲本体（`bytes::Bytes`，clone 即引用计数），调用方按需取用，
/// 不再整体复制。
pub async fn http_cover_bytes(url: &str) -> anyhow::Result<Option<bytes::Bytes>> {
    // 复用带连接池的共用 client（rustls 配置 + 连接池），配 per-request
    // timeout。每张封面新建一个 Client 会为每首歌重建一套 rustls 配置和
    // 连接池，并在每次抓取后把空闲连接的拆除工作留给 runtime。
    let request = HTTP_CLIENT.get(url).timeout(COVER_FETCH_TIMEOUT);

    let mut response = match request.send().await {
        Ok(response) if response.status().is_success() => response,
        Ok(response) => {
            // 404/410 是「这档确实不存在」，交给上层按会话负缓存；403（限流）、
            // 429、5xx 是瞬态，不能把整个档位拉黑一整场会话。
            return match response.status() {
                StatusCode::NOT_FOUND | StatusCode::GONE => Ok(None),
                status => Err(anyhow::anyhow!("cover fetch failed: HTTP {status}")),
            };
        }
        Err(error) => return Err(error.into()),
    };
    // Content-Length 超限直接按 "无图" 返回，不开始收集；头缺失或被压缩
    // 代理改写成 chunked 时该检查失效，由收集循环按累计大小兜底截断。
    let content_len = response.content_length();
    if content_len.is_some_and(|len| len > COVER_MAX_BYTES) {
        return Ok(None);
    }
    // 响应缺失 Content-Length（chunked 传输）时给 64KiB 起步容量，避免从 0 开始多次倍增 realloc。
    let mut collected =
        Vec::with_capacity(content_len.map(|len| len as usize).unwrap_or(64 * 1024));
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                if collected.len() as u64 + chunk.len() as u64 > COVER_MAX_BYTES {
                    return Ok(None);
                }
                collected.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(error) => return Err(error.into()),
        }
    }
    if collected.is_empty() {
        return Ok(None);
    }
    Ok(Some(bytes::Bytes::from(collected)))
}

/// 共享 client 的只读访问器：零散的冷路径请求（下载等）复用同一份 rustls
/// 配置与连接池，而不是每次调用重建。client 刻意不带总超时（流式 range
/// 响应要保持打开整曲时长），调用处必须自带 per-request timeout。
pub fn shared_http_client() -> &'static zed_reqwest::Client {
    &HTTP_CLIENT
}

// ---------------------------------------------------------------------------
// 在线图片磁盘缓存
//
// 封面/头像 URL 稳定且会反复渲染，同一张图每次会话都重新下载既费流量
// 又拖慢加载。把它们以原始字节落盘（对齐 KugouMusic.NET 的
// BoundedDiskCachedWebImageLoader）：256MB 容量上限，超过按最旧删除，
// 另设 30 天过期窗口清理带签名参数的过期 URL。磁盘读/写/清扫全部走
// `spawn_blocking`，任何失败都静默降级——缓存只是优化，显示不依赖它。
// ---------------------------------------------------------------------------

/// 缓存子目录（相对 `paths::data_dir()`）。
const IMAGE_CACHE_DIR: &str = "image-cache";
/// 磁盘缓存总容量上限。
const IMAGE_CACHE_MAX_BYTES: u64 = 256 * 1024 * 1024;
/// 超过该寿命的缓存文件会被清扫（URL 常带签名参数，旧的应作废）。
const IMAGE_CACHE_MAX_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// 累计写盘触发一次全量清扫的阈值，避免每次写盘都遍历缓存目录。
const IMAGE_CACHE_WRITES_BEFORE_PRUNE: u64 = 64;
/// 清扫的低水位：删到上限的 90%，避免反复触发。
const IMAGE_CACHE_LOW_WATERMARK_FACTOR: u64 = 9;

/// 距上次清扫的写盘计数。
static CACHE_WRITES_SINCE_PRUNE: AtomicU64 = AtomicU64::new(0);
/// 清扫是否正在运行（防止并发触发多次全量遍历）。
static CACHE_PRUNE_RUNNING: AtomicBool = AtomicBool::new(false);

fn image_cache_dir() -> PathBuf {
    crate::paths::data_dir().join(IMAGE_CACHE_DIR)
}

/// URL 的 64 位散列作为磁盘文件名（非加密；仅用于标识，与内存缓存同源）。
fn image_cache_key(url: &str) -> String {
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// 读盘命中则返回原始字节，否则返回 `None`。
async fn read_cached_cover(url: &str) -> Option<Vec<u8>> {
    let path = image_cache_dir().join(image_cache_key(url));
    crate::RUNTIME
        .spawn_blocking(move || std::fs::read(&path).ok())
        .await
        .ok()
        .flatten()
        .filter(|bytes| !bytes.is_empty())
}

/// 写盘（先写临时文件再 rename，避免留下半截文件）；best effort。
/// 按值收聚合字节（`Bytes` 类 clone 即引用计数），闭包直接 move 落盘，
/// 不再为写盘整体复制一遍。
async fn write_cached_cover(url: &str, bytes: impl AsRef<[u8]> + Send + 'static) {
    let slice = bytes.as_ref();
    if slice.is_empty() || slice.len() as u64 > IMAGE_CACHE_MAX_BYTES {
        return;
    }

    let dir = image_cache_dir();
    let file = image_cache_key(url);
    let path = dir.join(&file);
    let write = crate::RUNTIME.spawn_blocking(move || -> std::io::Result<()> {
        if path.exists() {
            return Ok(());
        }
        std::fs::create_dir_all(&dir)?;
        let tmp = dir.join(format!("{file}.tmp"));
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    });
    if write.await.is_ok() {
        record_cache_write();
    }
}

/// 累计写盘，达到阈值后异步触发一次全量清扫。
fn record_cache_write() {
    let writes = CACHE_WRITES_SINCE_PRUNE.fetch_add(1, Ordering::Relaxed) + 1;
    if writes < IMAGE_CACHE_WRITES_BEFORE_PRUNE {
        return;
    }
    // 已有清扫在跑就直接跳过；清扫结束时计数会被重置。
    if CACHE_PRUNE_RUNNING.swap(true, Ordering::Relaxed) {
        return;
    }
    crate::RUNTIME.spawn(async {
        let _ = crate::RUNTIME.spawn_blocking(prune_image_cache).await;
        CACHE_WRITES_SINCE_PRUNE.store(0, Ordering::Relaxed);
        CACHE_PRUNE_RUNNING.store(false, Ordering::Relaxed);
    });
}

/// 启动时 fire-and-forget 做一次全量清扫（缓存很小时很便宜）。
/// 周期性清扫只在缓存写入之后触发，所以长时间没有封面抓取会让陈旧条目
/// 一直留到撞上 256MB 上限；开机扫一次就把它们限制在 30 天的寿命窗口内。
pub fn prune_image_cache_background() {
    crate::RUNTIME.spawn(async {
        // 启动分级：全量清扫要 read_dir + metadata 数千个缓存文件，t=0 跑会
        // 撞首帧窗口。对齐本文件/启动路径的分级先例（updater
        // STARTUP_CHECK_DELAY 8s），这里推迟 30s，让首帧与库扫描先行。
        tokio::time::sleep(Duration::from_secs(30)).await;
        let _ = crate::RUNTIME.spawn_blocking(prune_image_cache).await;
    });
}

/// 全量清扫（阻塞，跑在 spawn_blocking）：
/// 1. 删除超过寿命的文件；2. 总大小超限时按最旧删除到低水位。
fn prune_image_cache() {
    let dir = image_cache_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };

    let now = SystemTime::now();
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            continue;
        }
        // `write_cached_cover` 的 rename 被打断会留下 `.tmp`；它们没有散列命名、
        // 也永远不会被读回，所以直接删掉
        if path.extension() == Some(OsStr::new("tmp")) {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        let modified = meta.modified().unwrap_or(UNIX_EPOCH);
        if now
            .duration_since(modified)
            .is_ok_and(|age| age > IMAGE_CACHE_MAX_AGE)
        {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        files.push((path, meta.len(), modified));
    }

    let total: u64 = files.iter().map(|(_, len, _)| *len).sum();
    if total <= IMAGE_CACHE_MAX_BYTES {
        return;
    }
    let low_watermark = IMAGE_CACHE_MAX_BYTES / 10 * IMAGE_CACHE_LOW_WATERMARK_FACTOR;
    files.sort_by_key(|(_, _, modified)| *modified);
    let mut used = total;
    for (path, len, _) in files {
        if used <= low_watermark {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            used -= len;
        }
    }
}

/// 封面下载的全局并发上限。快速滚动在线列表时一次可能同时挂载几十个
/// 封面元素，无上限时就是 N 个元素打 N 个并发 HTTP 请求；这里把真正
/// 在途的下载限制在 4 个。许可只在 RUNTIME 的 async 上下文里 await，
/// 不阻塞线程。
static COVER_FETCH_PERMITS: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(4));

/// 正在下载中的封面 URL → per-URL 闸门。同一 URL 的并发调用合并为一次
/// 下载：第一个拿到闸门的调用者负责下载并写盘，其余调用者等待闸门
/// 释放后重读磁盘缓存命中，不再发重复请求。调用方都在 RUNTIME 上
/// （async），闸门用 tokio 的 `AsyncMutex` 才能跨 await 持有；查表的
/// std Mutex 只在无 await 的同步临界区里短暂持有。
static INFLIGHT_COVERS: LazyLock<Mutex<HashMap<String, Arc<AsyncMutex<()>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 取出（或新建）`url` 的闸门；查表临界区不含任何 await。
/// 返回值第二项只有条目创建者才是 Some——携带 RAII 守卫，Drop 时回收
/// 表条目（含任务被 abort 的路径：守卫随 future 丢弃而执行，堵住
/// "managed_image 中止取回 → 条目永久残留"的无界增长缺口）。
fn inflight_cover_gate(url: &str) -> (Arc<AsyncMutex<()>>, Option<InflightCoverGuard>) {
    let mut inflight = INFLIGHT_COVERS.lock_recovered();
    // 同一封面的并发请求是滚动在线列表的常见形态：先用 &str 零分配查表，
    // 只为真正的新建路径分配 String（HashMap<String, _> 支持 Borrow<str>）。
    if let Some(gate) = inflight.get(url) {
        return (gate.clone(), None);
    }
    let gate = Arc::new(AsyncMutex::new(()));
    inflight.insert(url.to_string(), gate.clone());
    (
        gate.clone(),
        Some(InflightCoverGuard {
            url: url.to_string(),
            gate,
        }),
    )
}

/// 创建者的 RAII 守卫：Drop（作用域结束或任务被 abort）时按代际回收表
/// 条目。等待方不持有守卫——它们从不回收条目，语义与手工版本一致。
struct InflightCoverGuard {
    url: String,
    gate: Arc<AsyncMutex<()>>,
}

impl Drop for InflightCoverGuard {
    fn drop(&mut self) {
        release_inflight_cover_gate(&self.url, &self.gate);
    }
}

/// 下载结束后回收闸门条目，防止 in-flight 表无限增长。只有表中仍是
/// 自己这一代闸门时才移除（避免误删后来者新建的）；等待方拿到闸门后
/// 也会走到这里，保证条目最终一定被清掉。
fn release_inflight_cover_gate(url: &str, gate: &Arc<AsyncMutex<()>>) {
    let mut inflight = INFLIGHT_COVERS.lock_recovered();
    if inflight
        .get(url)
        .is_some_and(|current| Arc::ptr_eq(current, gate))
    {
        inflight.remove(url);
    }
}

/// 带磁盘缓存的封面/头像加载：先读盘，未命中才下载并写盘。
/// 语义与 `http_cover_bytes` 一致（`Ok(None)` 表示无图或下载失败）。
///
/// 并发控制：同 URL 的并发调用经 per-URL 闸门合并为一次下载，等待方
/// 复用磁盘缓存结果；不同 URL 的在途下载受 `COVER_FETCH_PERMITS`
/// 限制。下载失败仍返回 `Ok(None)`，调用方走无图占位回退。
pub async fn http_cover_bytes_cached(url: &str) -> anyhow::Result<Option<bytes::Bytes>> {
    if let Some(bytes) = read_cached_cover(url).await {
        return Ok(Some(bytes.into()));
    }

    let (gate, _creator_guard) = inflight_cover_gate(url);
    let _gate = gate.lock().await;

    // 拿到闸门后再查一次盘：前一个持有者可能已经把这张图下载写盘了。
    if let Some(bytes) = read_cached_cover(url).await {
        return Ok(Some(bytes.into()));
    }

    // 真正的 HTTP 下载限制在 4 个并发（写盘不占许可）。所有退出路径的
    // 闸门条目回收由 _creator_guard 的 Drop 负责（含任务被 abort）。
    let bytes = {
        let _permit = COVER_FETCH_PERMITS
            .acquire()
            .await
            .expect("semaphore is never closed");
        http_cover_bytes(url).await?
    };
    if let Some(bytes) = &bytes {
        write_cached_cover(url, bytes.clone()).await;
    }
    Ok(bytes)
}

/// Generic bounded disk-cached + in-flight-coalesced cover fetcher used by
/// scoped catalog artwork (`ManagedImageKey::CatalogCover`) without bypassing
/// the caller's URL validation and scoped HTTP client.
#[cfg(feature = "online_sources")]
pub(crate) async fn fetch_or_cache_cover_bytes<E, F, Fut>(
    cache_key: &str,
    fetch: F,
) -> Result<Option<bytes::Bytes>, E>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<Option<bytes::Bytes>, E>>,
{
    if let Some(bytes) = read_cached_cover(cache_key).await {
        return Ok(Some(bytes.into()));
    }
    let (gate, _creator_guard) = inflight_cover_gate(cache_key);
    let _gate = gate.lock().await;
    if let Some(bytes) = read_cached_cover(cache_key).await {
        return Ok(Some(bytes.into()));
    }
    let bytes = fetch().await?;
    if let Some(bytes) = &bytes {
        write_cached_cover(cache_key, bytes.clone()).await;
    }
    Ok(bytes)
}

/// 打开 `path` 里存放的 HTTP(S) URL，并用 Symphonia 解码 provider 探测它。
/// `refresh` 为源装上流中途 URL 刷新钩子（过期签名 URL 的自愈）。
pub fn open_http_media(
    path: &Path,
    refresh: Option<MediaUrlRefresh>,
) -> anyhow::Result<Box<dyn MediaStream>> {
    open_http_media_inner(path, refresh, true)
}

/// 无缝切歌的后台预打开：不布防整曲磁盘缓存。预打开在起播 3s 后就发生，
/// 若也触发缓存，单槽下载任务会 abort 当前曲的在途缓存，并为一首还没播放
/// 的曲目全速拉完整曲；真正起播时由 `MediaController::attach_prepared` 补上。
pub fn open_http_media_without_cache(
    path: &Path,
    refresh: Option<MediaUrlRefresh>,
) -> anyhow::Result<Box<dyn MediaStream>> {
    open_http_media_inner(path, refresh, false)
}

/// 起播后按需布防整曲缓存。`known_miss` 表示调用方刚查过缓存且确认未命中，
/// 好让 `spawn_background_cache_task` 跳过重复的目录扫描。
pub fn spawn_audio_cache_for_path(path: &Path, known_miss: bool) {
    if crate::online_sources::is_reserved_queue_path(path) { return; }
    let Some(text) = path.as_os_str().to_str() else {
        return;
    };
    let Ok(url) = Url::parse(text) else {
        return;
    };
    let ext = url_extension(&url);
    crate::media::audio_cache::spawn_background_cache_task(path, url, ext, known_miss);
}

fn open_http_media_inner(
    path: &Path,
    refresh: Option<MediaUrlRefresh>,
    populate_cache: bool,
) -> anyhow::Result<Box<dyn MediaStream>> {
    anyhow::ensure!(!crate::online_sources::is_reserved_queue_path(path), "reserved queue marker");
    // 优先探测本地音频磁盘缓存：若已完整缓存，直接走本地文件毫秒级秒开（跳过网络连接、TLS 握手与流式等待）。
    let cached_path = crate::media::audio_cache::get_cached_audio_path(path);
    open_http_media_with_cache(cached_path, path, refresh, populate_cache)
}

/// 命中探测结果可注入的展开形态：`cached_path` 是调用方按 key 探到的本地
/// 条目（生产传 [`get_cached_audio_path`] 的结果，`None` 即未命中/开关关闭；
/// 离线单测经目录可注入的 `get_cached_audio_path_in` 用 TestDir 植入条目，
/// 钉住坏条目自愈路径而不碰真实数据目录）。
fn open_http_media_with_cache(
    cached_path: Option<PathBuf>,
    path: &Path,
    refresh: Option<MediaUrlRefresh>,
    populate_cache: bool,
) -> anyhow::Result<Box<dyn MediaStream>> {
    if let Some(cached_path) = cached_path {
        tracing::info!(
            cached = %cached_path.display(),
            path = %crate::media::redact_media_path(&path.to_string_lossy()),
            "audio cache hit: opening local file directly"
        );
        let opened = std::fs::File::open(&cached_path)
            .map_err(|e| anyhow::anyhow!("failed to open cached audio: {e}"))
            .and_then(|file| {
                SymphoniaProvider
                    .open_source(Box::new(file), cached_path.extension())
                    .map_err(|e| anyhow::anyhow!("failed to probe cached audio: {e}"))
            });
        match opened {
            Ok(stream) => return Ok(stream),
            Err(err) => {
                // 坏条目自愈：写侧只校验 HTTP is_success，进程崩溃/磁盘异常会
                // 留下探不开的条目。此前 Err 直接上抛，该曲目「永久打不开」
                // 直至 30 天清扫/手动清空；现在删掉坏条目并落入下方网络路径——
                // 坏条目从永久失败降级为一次重下载（瞬时失败同样判坏，对缓存
                // 可接受，代价只是这一次多付一整曲）。
                tracing::warn!(
                    cached = %cached_path.display(),
                    err = %err,
                    "cached audio failed to open; deleting broken entry and falling back to the network"
                );
                let _ = std::fs::remove_file(&cached_path);
            }
        }
    }

    let text = path
        .as_os_str()
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("track path is not valid UTF-8"))?;
    // 错误文本在源头脱敏：URL 路径段本身就是取流能力（2026-10-21 决议），
    // 而 MediaError 包装与下游 ?err Debug 字段都原样携带内嵌文本，日志层
    // 截不住。本地路径原样返回（排查需要全貌），见 media.rs 契约注释。
    let display = crate::media::redact_media_path(text);
    let url =
        Url::parse(text).map_err(|e| anyhow::anyhow!("invalid track URL '{display}': {e}"))?;
    let ext = url_extension(&url);

    let source = HttpRangeSource::connect(url, refresh)
        .map_err(|e| anyhow::anyhow!("failed to open '{display}': {e}"))?;

    // 连接成功才布防：打不开的 URL 不再白付一整曲下载（全速后台 GET）。
    if populate_cache {
        // 上面的 `get_cached_audio_path` 已经按 key 扫过目录且未命中。
        spawn_audio_cache_for_path(path, true);
    }

    // 后台填充 + 重连，让网络抖动绝不会把播放主循环按在一次同步读取上
    // （见 prefetch.rs）。
    let source = crate::media::prefetch::PrefetchSource::new(source);

    SymphoniaProvider
        .open_source(Box::new(source), ext.as_deref().map(OsStr::new))
        .map_err(|e| anyhow::anyhow!("failed to probe remote media: {e}"))
}

/// [`url_extension`] 认可为"短"扩展名的长度上限；更长的名字交给内容探测。
const MAX_URL_EXTENSION_LEN: usize = 8;

/// 从 URL 的 path 分量里取出可能的文件扩展名。凡不像短小字母数字扩展名的
/// 一律返回 `None`，让 symphonia 改从内容探测格式。
fn url_extension(url: &Url) -> Option<String> {
    let file_name = url.path().rsplit('/').next()?;
    let (_, ext) = file_name.rsplit_once('.')?;
    if ext.is_empty()
        || ext.len() > MAX_URL_EXTENSION_LEN
        || !ext.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return None;
    }
    Some(ext.to_ascii_lowercase())
}

/// 从 `Content-Range: bytes 0-123/456` 头里解析出总长度。
fn content_range_total(value: &str) -> Option<u64> {
    value.rsplit('/').next()?.trim().parse().ok()
}

/// 由 range 请求支撑的、可在远程 HTTP(S) 资源上 seek 的字节流。
///
/// 响应体被包在互斥锁里：symphonia 要求媒体源是 `Sync`，
/// 尽管实际只有播放线程会碰它。
struct HttpRangeSource {
    url: Url,
    access: MediaAccess,
    /// 下一次 `read` 返回的首字节的逻辑位置。
    pos: u64,
    /// 资源总长度（服务端上报时）。
    total_len: Option<u64>,
    /// 服务端是否支持 `Range` 请求。
    range_supported: bool,
    /// 当前已打开的响应体（若有）。
    body: Option<Mutex<zed_reqwest::Response>>,
    /// 已收到但尚未被 `read` 消费的字节。
    pending: Vec<u8>,
    pending_offset: usize,
    /// 针对被拒（过期）签名 URL 的流中途刷新钩子，由播放层构造；
    /// 不知道 provider 身份时为 `None`。
    refresh: Option<MediaUrlRefresh>,
    /// 本源已尝试的流中途刷新次数：有界上限，既允许长暂停后多次续期，
    /// 又避免每个退避周期都去锤一个失败的 provider API。
    refresh_attempts: u8,
    /// 当前 URL 被 4xx 拒绝，且刷新（若有）也救不回来：重试永远不会成功，
    /// 因此填充线程必须停手。
    url_dead: bool,
}

/// 单条流生命周期内允许的流中途签名 URL 刷新次数上限。
const MAX_MIDSTREAM_REFRESHES: u8 = 3;

impl HttpRangeSource {
    /// 打开资源，并用一次 `bytes=0-` 请求探测 range 支持。
    /// 响应体保留为初始流。
    fn connect(url: Url, refresh: Option<MediaUrlRefresh>) -> Result<Self, String> {
        Self::connect_with_access(url, refresh, MediaAccess::Legacy).map_err(|e| e.to_string())
    }

    fn connect_with_access(
        url: Url,
        refresh: Option<MediaUrlRefresh>,
        access: MediaAccess,
    ) -> io::Result<Self> {
        let response = crate::RUNTIME
            .block_on(async {
                tokio::time::timeout(
                    STREAM_IO_TIMEOUT,
                    access.get_range(&url, Some("bytes=0-".into())),
                )
                .await
            })
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut,
                format!("request timed out after {STREAM_IO_TIMEOUT:?}")))??;

        let range_supported = response.status() == StatusCode::PARTIAL_CONTENT;
        let total_len = if range_supported {
            response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|value| value.to_str().ok())
                .and_then(content_range_total)
        } else {
            response.content_length()
        };

        tracing::info!(
            url = %crate::media::redact_media_path(url.as_str()),
            ?total_len,
            range_supported,
            "opened remote media stream"
        );

        Ok(Self {
            url,
            access,
            pos: 0,
            total_len,
            range_supported,
            body: Some(Mutex::new(response)),
            pending: Vec::new(),
            pending_offset: 0,
            refresh,
            refresh_attempts: 0,
            url_dead: false,
        })
    }

    /// 为当前位置发起一次 range 请求。位置已到/已过资源末尾时返回 `false`。
    fn start_body(&mut self) -> io::Result<bool> {
        if let Some(len) = self.total_len
            && self.pos >= len
        {
            return Ok(false);
        }
        if !self.range_supported && self.pos != 0 {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "remote server does not support range requests",
            ));
        }

        let mut last_err = match self.send_range_request() {
            Ok(response) => return self.accept_body(response).map(|_| true),
            Err(err) => err,
        };

        // Preserve legacy transport behavior. Restricted streams may renew
        // only on an upstream CDN expiry response (ExpiredMediaLink), never
        // on a local grant revocation, SSRF, scheme, or origin policy denial.
        let legacy = matches!(self.access, MediaAccess::Legacy);
        if Self::client_rejected(&last_err)
            && self.refresh_attempts < MAX_MIDSTREAM_REFRESHES
            && (legacy || (expired_link(&last_err) && self.access.can_resolve_queue_marker()))
            && let Some(hook) = self.refresh.clone()
        {
            self.refresh_attempts += 1;
            if let Some(fresh) = hook()
                && (legacy || self.access.validate_path(&fresh))
                && let Ok(url) = Url::parse(fresh.to_string_lossy().as_ref())
                && (legacy || url != self.url)
            {
                self.url = url;
                tracing::info!(
                    url = %crate::media::redact_media_path(self.url.as_str()),
                    attempt = self.refresh_attempts,
                    "refreshed expired media URL mid-stream"
                );
                match self.send_range_request() {
                    Ok(response) => return self.accept_body(response).map(|_| true),
                    Err(err) => {
                        self.refresh = None;
                        last_err = err;
                    }
                }
            } else {
                self.refresh = None;
            }
        }
        if Self::client_rejected(&last_err) {
            self.url_dead = true;
        }
        Err(last_err)
    }

    /// 从当前位置发起一次 ranged GET。客户端拒绝（4xx）会以 `PermissionDenied`
    /// 浮出，这样刷新逻辑无需解析错误字符串就能把它归类。
    fn send_range_request(&self) -> io::Result<zed_reqwest::Response> {
        let range = self.range_supported.then(|| format!("bytes={}-", self.pos));
        crate::RUNTIME
            .block_on(async {
                tokio::time::timeout(FILL_IO_TIMEOUT, self.access.get_range(&self.url, range)).await
            })
            .map_err(|_| io::Error::other("HTTP request timed out"))?
    }

    fn client_rejected(err: &io::Error) -> bool {
        err.kind() == io::ErrorKind::PermissionDenied
    }

    /// 把一次成功的 range 响应存为当前活动响应体。若服务端忽略 `Range`、
    /// 对非零偏移回一整份 body 的 200，则返回错误。
    fn accept_body(&mut self, response: zed_reqwest::Response) -> io::Result<()> {
        // 忽略 Range 头的服务端会回 200，body 从第 0 字节开始；
        // 只有当我们请求的就是第 0 字节时它才可用。
        if response.status() != StatusCode::PARTIAL_CONTENT && self.pos != 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "server ignored the range request",
            ));
        }
        self.body = Some(Mutex::new(response));
        self.url_dead = false;
        Ok(())
    }

    /// 把已缓冲的字节拷进 `buf`，并推进逻辑位置。
    fn take_pending(&mut self, buf: &mut [u8]) -> usize {
        let available = &self.pending[self.pending_offset..];
        let count = available.len().min(buf.len());
        buf[..count].copy_from_slice(&available[..count]);
        self.pending_offset += count;
        if self.pending_offset == self.pending.len() {
            self.pending.clear();
            self.pending_offset = 0;
        }
        self.pos += count as u64;
        count
    }
}

impl Read for HttpRangeSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }

        if self.pending_offset < self.pending.len() {
            return Ok(self.take_pending(buf));
        }

        loop {
            if self.body.is_none() && !self.start_body()? {
                return Ok(0);
            }

            // 在独立作用域里取下一个块，好让 body 锁在下面触碰 `self` 之前
            // 就释放；这里的超时限定的是单个填充线程事件——此处卡停触发的
            // 是一次重连（见 FILL_IO_TIMEOUT），而不是播放线程的阻塞
            let chunk = {
                let Some(body) = self.body.as_ref() else {
                    return Ok(0);
                };
                let mut body = body.lock_recovered();
                crate::RUNTIME
                    .block_on(async { tokio::time::timeout(FILL_IO_TIMEOUT, body.chunk()).await })
            };

            match chunk {
                Ok(Ok(Some(chunk))) if !chunk.is_empty() => {
                    if matches!(&self.access,MediaAccess::Bilibili{..}) && !self.access.is_authorized() {
                        self.body=None;
                        return Err(io::Error::new(io::ErrorKind::PermissionDenied,"media grant revoked"));
                    }
                    // 复用缓冲的容量而不是替换整个 Vec：否则每个 body 块都要
                    // 丢掉一次旧分配，把活儿重新交给分配器，
                    // 而网络块每秒有几十个。
                    self.pending.clear();
                    self.pending.extend_from_slice(&chunk);
                    self.pending_offset = 0;
                    return Ok(self.take_pending(buf));
                }
                Ok(Ok(Some(_))) => continue,
                Ok(Ok(None)) => {
                    // 响应体正常耗尽 ≠ 真 EOF：无 Content-Length 定界的响应
                    // （chunked / 连接关闭定界——开放尾 Range 响应在部分
                    // CDN/代理上是这种形态）上，服务端提前断开与正常结束无法
                    // 由传输层区分。total_len 已知而 pos 未达时按错误返回，走
                    // 填充线程的零位移 seek 重连路径续传而非把歌截短；反复提前
                    // 关闭经既有退避升级为跳曲。带 Content-Length 的响应由
                    // 传输层在字节数不足时报 Ok(Err)，到不了这里。
                    self.body = None;
                    if let Some(len) = self.total_len
                        && self.pos < len
                    {
                        return Err(io::Error::other(
                            "remote stream ended before the advertised length was read",
                        ));
                    }
                    return Ok(0);
                }
                Ok(Err(e)) => {
                    self.body = None;
                    return Err(io::Error::other(format!(
                        "HTTP stream failed: {}",
                        e.without_url()
                    )));
                }
                Err(_) => {
                    self.body = None;
                    return Err(io::Error::other(format!(
                        "remote stream stalled: no data for {FILL_IO_TIMEOUT:?}"
                    )));
                }
            }
        }
    }
}

impl Seek for HttpRangeSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let target = match pos {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::Current(delta) => self.pos.checked_add_signed(delta),
            // 允许跳到末尾之后，读回来就是 EOF
            SeekFrom::End(delta) => self.total_len.and_then(|len| len.checked_add_signed(delta)),
        };

        let Some(target) = target else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek target is out of range",
            ));
        };

        // 丢掉已打开的流与全部缓冲字节；下一次读取会从新偏移重新请求。
        self.body = None;
        self.pending.clear();
        self.pending_offset = 0;
        self.pos = target;

        Ok(target)
    }
}

impl MediaSource for HttpRangeSource {
    fn is_seekable(&self) -> bool {
        self.range_supported
    }

    fn byte_len(&self) -> Option<u64> {
        self.total_len
    }
}

impl crate::media::prefetch::FillSource for HttpRangeSource {
    fn url_dead(&self) -> bool {
        self.url_dead
    }

    fn suspend_idle(&mut self) {
        // 仅当服务端支持 Range 续传时主动断开空闲连接：
        // 丢弃尚未被消费的局部 chunk，使下一次 read 从精确的 self.pos 位置平滑发起
        // Range: bytes={pos}- 续传。这消除了服务端 Keep-Alive 超时强制 RST 引发
        // 的 decoding response body 报错，避免不必要的惩罚性重连睡眠。
        if self.range_supported {
            self.body = None;
            self.pending.clear();
            self.pending_offset = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::is_http_path;

    #[test]
    fn restricted_access_denies_ambient_paths_even_before_cache_lookup() {
        use crate::online_sources::{OnlineIdentity, media_access};
        let identity = OnlineIdentity::ListenFreeSource {
            script_id: "not-approved".into(),
            source: "kw".into(),
            track_id: "test".into(),
            quality: "flac".into(),
        };
        assert_eq!(media_access(&identity), MediaAccess::Denied);
        use crate::source_store::{ApprovedSource, PendingSource, approve_origins, revoke_origins};
        let path = std::env::temp_dir().join(format!(
            "lf-media-grant-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        std::fs::create_dir(&path).unwrap();
        let source = path.join("s.js");
        let store = path.join("store");
        std::fs::write(&source, "/* synthetic */").unwrap();
        let record = PendingSource::inspect(&source)
            .unwrap()
            .import(&store)
            .unwrap();
        approve_origins(
            &store,
            &record.digest,
            &["https://cdn.example.com".to_owned()],
        )
        .unwrap();
        let grant = ApprovedSource::capture_with_origins(&store, &record.digest).unwrap();
        let broker = Arc::new(
            crate::online_sources::lx_https::ApprovedHttpsBroker::from_grant(grant.grant().clone())
                .unwrap(),
        );
        let mismatched = MediaAccess::Approved {
            script_id: "wrong-digest".into(),
            broker: broker.clone(),
        };
        assert!(!mismatched.validate_path(Path::new("https://cdn.example.com/a")));
        let approved = MediaAccess::Approved {
            script_id: record.digest.clone(),
            broker,
        };
        for denied in [
            "http://cdn.example.com/a",
            "https://other.example.com/a",
            "https://127.0.0.1/a",
            "https://cdn.example.com:444/a",
            "C:/music/a.flac",
            "https://user:secret@cdn.example.com/a",
            "https://cdn.example.com/a#fragment",
        ] {
            assert!(!approved.validate_path(Path::new(denied)));
            assert!(
                open_http_media_with_access(Path::new(denied), None, true, approved.clone())
                    .is_err()
            );
        }
        assert!(approved.validate_path(Path::new("https://cdn.example.com/a?signature=synthetic")));
        assert!(!approved.allows_shared_cache());
        let expired = |access: &MediaAccess, status| {
            expired_link(&access.check_status(status).unwrap_err())
        };
        for status in [
            StatusCode::UNAUTHORIZED,
            StatusCode::FORBIDDEN,
            StatusCode::NOT_FOUND,
            StatusCode::GONE,
        ] {
            assert!(expired(&approved, status), "approved CDN {status} must trigger renewal");
            assert!(!expired(&MediaAccess::Legacy, status));
            assert!(!expired(&MediaAccess::Denied, status));
        }
        for status in [
            StatusCode::FOUND,
            StatusCode::TOO_MANY_REQUESTS,
            StatusCode::SERVICE_UNAVAILABLE,
        ] {
            assert!(!expired(&approved, status), "{status} must not trigger renewal");
        }
        revoke_origins(&store, &record.digest).unwrap();
        for status in [
            StatusCode::UNAUTHORIZED,
            StatusCode::FORBIDDEN,
            StatusCode::NOT_FOUND,
            StatusCode::GONE,
        ] {
            assert!(
                !expired(&approved, status),
                "revoked grant must never treat {status} as renewable"
            );
        }
        assert!(!approved.validate_path(Path::new("https://cdn.example.com/a")));
        std::fs::remove_dir_all(path).unwrap();
        assert!(
            open_http_media_with_access(
                Path::new("https://cdn.example.com/a"),
                None,
                true,
                MediaAccess::Denied
            )
            .is_err()
        );
    }

    #[test]
    fn bilibili_and_approved_cdn_403_trigger_expired_link_while_policy_denials_stay_non_refreshable() {
        use crate::online_sources::{
            account::synthetic_bili_grant,
            bilibili_playback::{AuthorizedBiliTrack, BiliCatalogKey, BiliMediaBroker},
        };
        let dir = meliora_test_support::TestDir::new("http-source-403-refresh");
        let root = dir.path().join("provider-accounts");
        std::fs::create_dir(&root).unwrap();
        let credential = root.join("bilibili.dpapi");
        std::fs::write(&credential, b"synthetic ciphertext").unwrap();
        let config = dir.path().join("settings.json");
        std::fs::write(&config, b"{\"interface\":{\"bilibili_source_enabled\":true}}").unwrap();
        let grant = synthetic_bili_grant(&root, &credential);
        let track = AuthorizedBiliTrack::new(
            BiliCatalogKey::parse("BV1abcdefgh0_42").unwrap(),
            grant.revision().into(),
        )
        .unwrap();
        let broker = Arc::new(BiliMediaBroker::for_test(
            track,
            grant,
            Some("https://fixture.bilivideo.com/diagnostic.m4s?token=synthetic"),
        ));
        let bili = MediaAccess::Bilibili { broker };

        for status in [
            StatusCode::UNAUTHORIZED,
            StatusCode::FORBIDDEN,
            StatusCode::NOT_FOUND,
            StatusCode::GONE,
        ] {
            let err = bili.check_status(status).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
            assert!(expired_link(&err), "Bilibili CDN {status} must produce ExpiredMediaLink");
        }
        for status in [
            StatusCode::FOUND,
            StatusCode::TOO_MANY_REQUESTS,
            StatusCode::INTERNAL_SERVER_ERROR,
            StatusCode::SERVICE_UNAVAILABLE,
        ] {
            let err = bili.check_status(status).unwrap_err();
            assert!(!expired_link(&err), "Bilibili {status} must not trigger ExpiredMediaLink");
        }

        // Local policy / SSRF / unapproved-host denials fail with PermissionDenied
        // and NEVER produce ExpiredMediaLink.
        for bad in [
            "https://127.0.0.1/diagnostic.m4s",
            "http://fixture.bilivideo.com/diagnostic.m4s",
            "https://fixture.bilivideo.com/other.m4s",
        ] {
            let err = crate::RUNTIME
                .block_on(bili.client_for_hop(&Url::parse(bad).unwrap(), 0))
                .unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
            assert!(!expired_link(&err), "local denial for {bad} must not refresh");
        }
        for bad_redirect in [
            "http://fixture.bilivideo.com/edge.m4s",
            "https://127.0.0.1/edge.m4s",
            "https://192.168.1.1/edge.m4s",
            "https://localhost/edge.m4s",
        ] {
            let err = crate::RUNTIME
                .block_on(bili.client_for_hop(&Url::parse(bad_redirect).unwrap(), 1))
                .unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
            assert!(!expired_link(&err), "redirect denial for {bad_redirect} must not refresh");
        }

        // Once the local grant is revoked, even 403/410 must become non-refreshable.
        std::fs::write(&config, b"{\"interface\":{\"bilibili_source_enabled\":false}}").unwrap();
        for status in [StatusCode::FORBIDDEN, StatusCode::GONE] {
            let err = bili.check_status(status).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
            assert!(!expired_link(&err), "revoked Bilibili grant must not refresh on {status}");
        }
    }

    #[cfg(feature = "listenfree_source_smoke")]
    #[test]
    fn restricted_fixture_cannot_follow_redirect_or_refresh_to_unapproved_path() {
        use std::{
            io::{Read as _, Write as _},
            net::TcpListener,
            thread,
        };
        // Only this origin and the two exact synthetic track paths are allowed.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let target = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        target.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let forbidden = format!("http://{}/private.flac", target.local_addr().unwrap());
        let location = forbidden.clone();
        let access = MediaAccess::Fixture {
            origin: origin.clone(),
        };
        let worker = thread::spawn(move || {
            for i in 0..3 {
                let deadline = std::time::Instant::now() + Duration::from_secs(5);
                let mut conn = loop {
                    match listener.accept() {
                        Ok((conn, _)) => break conn,
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            assert!(
                                std::time::Instant::now() < deadline,
                                "missing fixture request"
                            );
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(e) => panic!("fixture accept failed: {e}"),
                    }
                };
                conn.set_nonblocking(false).unwrap();
                conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut req = Vec::new();
                while !req.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    conn.read_exact(&mut byte).unwrap();
                    req.push(byte[0]);
                }
                let req = String::from_utf8(req).unwrap();
                match i {
                    0 => {
                        assert!(req.starts_with("GET /fresh.flac "));
                        write!(conn, "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                    }
                    1 => {
                        assert!(req.starts_with("GET /expired.flac "));
                        conn.write_all(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-1/2\r\nContent-Length: 2\r\nConnection: close\r\n\r\nab").unwrap();
                    }
                    _ => {
                        assert!(req.starts_with("GET /expired.flac "));
                        conn.write_all(b"HTTP/1.1 410 Gone\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                    }
                }
            }
        });
        assert!(
            HttpRangeSource::connect_with_access(
                Url::parse(&format!("{origin}/fresh.flac")).unwrap(),
                None,
                access.clone()
            )
            .is_err()
        );
        let mut source = HttpRangeSource::connect_with_access(
            Url::parse(&format!("{origin}/expired.flac")).unwrap(),
            Some(Arc::new(move || Some(PathBuf::from(&forbidden)))),
            access,
        )
        .unwrap();
        source.seek(SeekFrom::Start(1)).unwrap();
        assert_eq!(
            source.read(&mut [0]).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(source.url_dead);
        worker.join().unwrap();
        assert!(matches!(target.accept(), Err(e) if e.kind() == io::ErrorKind::WouldBlock));
    }

    #[test]
    fn is_http_path_matches_schemes_case_insensitively() {
        assert!(is_http_path(Path::new("http://example.com/a.mp3")));
        assert!(is_http_path(Path::new("HTTPS://example.com/a.mp3")));
        assert!(!is_http_path(Path::new("ftp://example.com/a.mp3")));
        assert!(!is_http_path(Path::new("C:\\music\\a.mp3")));
        assert!(!is_http_path(Path::new("music/a.mp3")));
    }

    /// Explicit diagnostic only: use a locally generated tone in a fragmented
    /// MP4/M4S, never an external provider's audio or account. The real
    /// range source, prefetch and decoder are exercised together.
    #[test]
    #[ignore = "requires LISTENFREE_TEST_BILI_FMP4 synthetic audio-only fixture"]
    fn synthetic_bili_fragmented_mp4_decodes_over_http_range() {
        use crate::media::pipeline::{ChannelBuffers,DecodeResult};
        use std::net::TcpListener;
        use std::io::Write;
        use std::sync::atomic::{AtomicBool,Ordering};
        let path=std::env::var_os("LISTENFREE_TEST_BILI_FMP4").expect("synthetic fMP4 fixture");
        let bytes=std::fs::read(path).unwrap();
        assert!(bytes.len()<2*1024*1024 && bytes.windows(4).any(|x|x==b"moof"));
        let server=TcpListener::bind("127.0.0.1:0").unwrap();
        server.set_nonblocking(true).unwrap();
        let url=Url::parse(&format!("http://{}/diagnostic.m4s",server.local_addr().unwrap())).unwrap();
        let stop=Arc::new(AtomicBool::new(false));
        let worker_stop=stop.clone();
        let worker=std::thread::spawn(move||{
            while !worker_stop.load(Ordering::Relaxed) {
                let (mut conn,_)=match server.accept(){
                    Ok(v)=>v,Err(e) if e.kind()==io::ErrorKind::WouldBlock=>{std::thread::sleep(Duration::from_millis(2));continue;},
                    Err(e)=>panic!("{e}"),
                };
                // Winsock accepted sockets inherit the nonblocking listener mode.
                conn.set_nonblocking(false).unwrap();
                conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                conn.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut request=Vec::new();
                while !request.ends_with(b"\r\n\r\n") && request.len()<8192 {
                    let mut b=[0];if conn.read_exact(&mut b).is_err(){break;} request.push(b[0]);
                }
                let request=String::from_utf8_lossy(&request).to_ascii_lowercase();
                if !request.starts_with("get /diagnostic.m4s ") {continue;}
                let start=request.lines().find_map(|l|l.strip_prefix("range: bytes="))
                    .and_then(|l|l.split_once('-')).and_then(|(s,_)|s.parse::<usize>().ok()).unwrap_or(0);
                if start>=bytes.len(){let _=write!(conn,"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");continue;}
                let _=write!(conn,"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",start,bytes.len()-1,bytes.len(),bytes.len()-start);
                let _=conn.write_all(&bytes[start..]);
            }
        });
        let result=std::panic::catch_unwind(||{
            let source=HttpRangeSource::connect(url,None).unwrap();
            let prefetch=crate::media::prefetch::PrefetchSource::new(source);
            let mut stream=SymphoniaProvider.open_source(Box::new(prefetch),Some(OsStr::new("m4s"))).unwrap();
            stream.start_playback().unwrap();
            let channels=usize::from(stream.channels().unwrap().count());
            let (mut producers,mut consumers)=ChannelBuffers::new(channels,65_536).split();
            // Seek before the demuxer has seen every fragment, then move
            // backward while it still has a pending atom.
            stream.seek(1.25).expect("forward seek across fragments");
            let mut seek_samples=0usize;
            for _ in 0..6 {
                let DecodeResult::Decoded{frames,..}=stream.decode_into(&mut producers).unwrap() else{break;};
                assert_eq!(consumers.try_read_to_staging(frames),frames);
                seek_samples+=consumers.staging()[0][..frames].iter().filter(|s|s.abs()>1e-5).count();
            }
            assert!(seek_samples>1000,"forward fragmented seek resumed no PCM");
            stream.seek(0.0).expect("backward seek across fragments");
            let mut samples=0usize;
            let mut nonzero=0usize;
            while let DecodeResult::Decoded{frames,..}=stream.decode_into(&mut producers).unwrap(){
                assert_eq!(consumers.try_read_to_staging(frames),frames);
                samples+=frames;
                nonzero+=consumers.staging()[0][..frames].iter().filter(|s|s.abs()>1e-5).count();
            }
            assert!(samples>30_000 && nonzero>10_000,"decoded {samples}, nonzero {nonzero}");
            eprintln!("synthetic fMP4 decoded {samples} frames, {nonzero} nonzero on first channel");
            stream.seek(0.75).expect("fragmented MP4 seek");
            let mut after_seek=0usize;
            for _ in 0..12{
                let DecodeResult::Decoded{frames,..}=stream.decode_into(&mut producers).unwrap() else{break;};
                assert_eq!(consumers.try_read_to_staging(frames),frames);
                after_seek+=consumers.staging()[0][..frames].iter().filter(|s|s.abs()>1e-5).count();
            }
            assert!(after_seek>1000,"seek must resume nonzero PCM: {after_seek}");
            eprintln!("seek to 0.75s decoded {after_seek} nonzero samples");
            stream.close();
        });
        stop.store(true,Ordering::Relaxed);
        worker.join().unwrap();
        result.unwrap();
    }

    #[test]
    fn url_extension_ignores_query_and_strips_long_values() {
        let url = Url::parse("https://cdn.example.com/path/track.mp3?sign=abc").unwrap();
        assert_eq!(url_extension(&url).as_deref(), Some("mp3"));

        let url = Url::parse("https://cdn.example.com/track").unwrap();
        assert_eq!(url_extension(&url), None);

        let url = Url::parse("https://cdn.example.com/track.m4a").unwrap();
        assert_eq!(url_extension(&url).as_deref(), Some("m4a"));
    }

    #[test]
    fn content_range_total_parses_length() {
        assert_eq!(content_range_total("bytes 0-0/123456"), Some(123456));
        assert_eq!(content_range_total("bytes 0-/123456"), Some(123456));
        assert_eq!(content_range_total("bytes 0-0/*"), None);
        assert_eq!(content_range_total("garbage"), None);
    }

    #[test]
    fn broken_cache_entry_falls_back_to_network_and_is_removed() {
        let dir = meliora_test_support::TestDir::new("http-source-broken-cache");
        let url = "http://127.0.0.1:1/x.flac";
        let key = crate::media::audio_cache::audio_cache_key_for_path(Path::new(url)).unwrap();
        let garbage = dir.join(&format!("{key}.flac"));
        std::fs::write(&garbage, vec![0u8; 4096]).unwrap();

        // TestDir 植入 >1024B 垃圾条目并经目录可注入形态命中（gate-free：运行
        // 时开关属于 get_cached_audio_path 的公开短路语义，不与拨动全局开关的
        // 用例竞争）。populate_cache=false 让任何意外成功的连接也绝不向真实
        // 缓存目录布防下载。
        let hit = crate::media::audio_cache::get_cached_audio_path_in(dir.path(), Path::new(url));
        assert!(hit.is_some(), "植入的垃圾条目必须被命中探测找到");
        let result = open_http_media_with_cache(hit, Path::new(url), None, false);

        // 开曲返回 Err：垃圾条目探不开被删，回落网络路径后 127.0.0.1:1（环回
        // 保留端口）连接即刻被拒、无 DNS 等待。
        assert!(result.is_err(), "回落网络路径后开曲必须失败");
        assert!(!garbage.exists(), "探不开的坏条目必须被删除以自愈");
    }

    // Real HTTP + production Range/Prefetch/Symphonia path. No public network,
    // personal media, or disk cache; a deterministic WAV serves as the oracle.
    #[test]
    fn http_range_seek_and_refresh_preserve_decoded_pcm() {
        range_seek_and_refresh_preserve_decoded_pcm(None);
    }

    #[test]
    #[ignore = "requires a separately built pinned SourceHost executable"]
    fn lx_sourcehost_live_http_range_and_refresh_preserve_decoded_pcm() {
        let exe =
            std::env::var_os("LISTENFREE_TEST_SOURCEHOST").expect("build pinned SourceHost first");
        range_seek_and_refresh_preserve_decoded_pcm(Some(std::fs::canonicalize(exe).unwrap()));
    }

    fn range_seek_and_refresh_preserve_decoded_pcm(host: Option<PathBuf>) {
        use crate::media::pipeline::{ChannelBuffers, DecodeResult};
        use std::{
            io::{Read as _, Write},
            net::{TcpListener, TcpStream},
            sync::atomic::{AtomicUsize, Ordering},
            thread,
        };

        const RATE: u32 = 48_000;
        const SECONDS: u32 = 120;
        let samples = RATE * SECONDS;
        let mut wav = Vec::with_capacity(44 + samples as usize * 2);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + samples * 2).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&RATE.to_le_bytes());
        wav.extend_from_slice(&(RATE * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(samples * 2).to_le_bytes());
        for i in 0..samples {
            // Distinct reproducible phase at each location, not silence.
            let x = (i.wrapping_mul(31).wrapping_add(i / 997) & 0x7fff) as i16 - 16384;
            wav.extend_from_slice(&x.to_le_bytes());
        }
        let data = Arc::new(wav);
        let dir = meliora_test_support::TestDir::new("real-http-range-pcm");
        let local_path = dir.join("reference.wav");
        std::fs::write(&local_path, data.as_slice()).unwrap();

        struct LoopbackServer {
            addr: std::net::SocketAddr,
            quit: Arc<AtomicBool>,
            worker: Option<thread::JoinHandle<()>>,
            requests: Arc<Mutex<Vec<(String, usize)>>>,
        }
        impl Drop for LoopbackServer {
            fn drop(&mut self) {
                self.quit.store(true, Ordering::Release);
                if let Some(worker) = self.worker.take() {
                    worker.join().unwrap();
                }
            }
        }
        fn serve_one(
            mut conn: TcpStream,
            data: &Arc<Vec<u8>>,
            requests: &Arc<Mutex<Vec<(String, usize)>>>,
        ) -> io::Result<()> {
            // Only accept() is polled. A full request and a multi-MB body
            // need blocking I/O with timeouts even when the client is local.
            conn.set_nonblocking(false)?;
            conn.set_read_timeout(Some(Duration::from_secs(2)))?;
            conn.set_write_timeout(Some(Duration::from_secs(2)))?;
            let mut request = Vec::new();
            let mut buf = [0; 1024];
            while !request.ends_with(b"\r\n\r\n") && request.len() < 8192 {
                let n = conn.read(&mut buf)?;
                if n == 0 {
                    return Ok(());
                }
                request.extend_from_slice(&buf[..n]);
            }
            let text = String::from_utf8_lossy(&request);
            let mut lines = text.lines();
            let path = lines
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("");
            let start = lines
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    if !name.eq_ignore_ascii_case("range") {
                        return None;
                    }
                    value
                        .trim()
                        .strip_prefix("bytes=")?
                        .split_once('-')?
                        .0
                        .parse::<usize>()
                        .ok()
                })
                .unwrap_or(0);
            requests.lock_recovered().push((path.to_owned(), start));
            if matches!(path, "/resolve-expired" | "/resolve-fresh") {
                let host = conn.local_addr()?;
                let name = if path == "/resolve-expired" {
                    "expired.wav"
                } else {
                    "fresh.wav"
                };
                let body = serde_json::json!({"url":format!("http://{host}/{name}")}).to_string();
                return write!(
                    conn,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
            if path == "/expired.wav" && start > 0 {
                return conn.write_all(
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
            if (path != "/expired.wav" && path != "/fresh.wav") || start >= data.len() {
                return conn.write_all(b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
            write!(
                conn,
                "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/wav\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                start,
                data.len() - 1,
                data.len(),
                data.len() - start
            )?;
            conn.write_all(&data[start..])
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let quit = Arc::new(AtomicBool::new(false));
        let worker = {
            let quit = quit.clone();
            let requests = requests.clone();
            let data = data.clone();
            thread::spawn(move || {
                let mut handlers = Vec::new();
                while !quit.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((conn, _)) => {
                            let data = data.clone();
                            let requests = requests.clone();
                            handlers.push(thread::spawn(move || {
                                // A deliberate seek cancels the former response. A broken
                                // pipe there is expected, not a media failure.
                                let _ = serve_one(conn, &data, &requests);
                            }));
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(2))
                        }
                        Err(e) => panic!("loopback listener: {e}"),
                    }
                }
                for handler in handlers {
                    handler.join().unwrap();
                }
            })
        };
        let server = LoopbackServer {
            addr,
            quit,
            worker: Some(worker),
            requests,
        };

        let base = format!("http://{}", server.addr);
        let resolve = move |fresh: bool| -> Option<PathBuf> {
            let media_path = if fresh { "fresh.wav" } else { "expired.wav" };
            let Some(host) = host.as_ref() else {
                return Some(PathBuf::from(format!("{base}/{media_path}")));
            };
            let broker =
                crate::online_sources::lx_host::FixtureBroker::new(&format!("{base}/")).ok()?;
            let resolver_url =
                format!("{base}/resolve-{}", if fresh { "fresh" } else { "expired" });
            let script = format!(
                r#"lx.on('request', e => new Promise((resolve,reject)=>{{
                if (e.info.musicInfo.id !== 'stable-synthetic-track') return reject(Error('identity changed'));
                lx.request({},{{}},(err,response,body)=>err||response.statusCode!==200?reject(Error('network')):resolve(body.url));
            }}));lx.send('inited',{{sources:{{kw:{{name:'Synthetic',type:'music',actions:['musicUrl'],qualitys:['flac']}}}}}});"#,
                serde_json::json!(resolver_url)
            );
            let event = serde_json::json!({"source":"kw","action":"musicUrl","info":{"type":"flac","musicInfo":{"id":"stable-synthetic-track"}}});
            let result = crate::RUNTIME
                .block_on(
                    crate::online_sources::lx_host::Session::run_trusted_fixture(
                        host,
                        Arc::new(broker),
                        &script,
                        event,
                    ),
                )
                .ok()?;
            result.as_str().map(PathBuf::from)
        };
        let url = resolve(false).unwrap();
        let refreshed = Arc::new(AtomicUsize::new(0));
        let hook: MediaUrlRefresh = {
            let refreshed = refreshed.clone();
            Arc::new(move || {
                refreshed.fetch_add(1, Ordering::AcqRel);
                resolve(true)
            })
        };
        let mut stream = open_http_media_with_cache(None, &url, Some(hook), false).unwrap();
        let mut local = SymphoniaProvider
            .open_source(
                Box::new(std::fs::File::open(local_path).unwrap()),
                Some(OsStr::new("wav")),
            )
            .unwrap();
        for source in [&mut stream, &mut local] {
            source.start_playback().unwrap();
            assert_eq!(source.sample_rate().unwrap(), RATE);
            assert_eq!(source.duration_ms().unwrap(), u64::from(SECONDS) * 1000);
        }
        fn pcm_prefix(source: &mut dyn MediaStream) -> Vec<u64> {
            let (mut producer, mut consumer) = ChannelBuffers::new(1, 32768).split();
            let mut result = Vec::new();
            for _ in 0..64 {
                match source.decode_into(&mut producer).unwrap() {
                    DecodeResult::Decoded { frames, rate } => {
                        assert_eq!(rate, RATE);
                        assert_eq!(consumer.try_read_to_staging(frames), frames);
                        result.extend(consumer.staging()[0].iter().map(|f| f.to_bits()));
                    }
                    DecodeResult::Eof => break,
                }
                if result.len() >= 1024 {
                    break;
                }
            }
            assert!(result.len() >= 1024);
            result.truncate(1024);
            result
        }
        let beginning = pcm_prefix(stream.as_mut());
        assert_eq!(beginning, pcm_prefix(local.as_mut()));
        // >6 MiB past start, forcing a new actual range request outside the prefetch buffer.
        for time in [95.0, 4.0] {
            stream.seek(time).unwrap();
            local.seek(time).unwrap();
            let network = pcm_prefix(stream.as_mut());
            assert_eq!(network, pcm_prefix(local.as_mut()), "seek {time}");
            assert_ne!(network, beginning);
        }
        stream.stop_playback();
        stream.close();
        local.close();
        drop(stream);
        assert_eq!(refreshed.load(Ordering::Acquire), 1);
        let requests = server.requests.lock_recovered();
        assert!(
            requests
                .iter()
                .any(|(path, start)| path == "/expired.wav" && *start == 0)
        );
        assert!(
            requests
                .iter()
                .any(|(path, start)| path == "/expired.wav" && *start > 6 * 1024 * 1024)
        );
        assert!(
            requests
                .iter()
                .any(|(path, start)| path == "/fresh.wav" && *start > 6 * 1024 * 1024)
        );
        assert!(
            requests
                .iter()
                .any(|(path, start)| path == "/fresh.wav" && *start < 6 * 1024 * 1024)
        );
    }
}
