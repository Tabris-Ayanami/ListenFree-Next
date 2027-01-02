pub mod errors;
pub mod local_write_lease;
// 在线音源（酷狗）共用的下载 IO 层。
#[cfg(feature = "online_sources")]
pub mod download;
#[cfg(feature = "online_sources")]
pub mod authorized_download;
// 在线音源（酷狗等）使用的 HTTP(S) range 请求媒体源。
#[cfg(feature = "online_sources")]
pub mod http_source;
// 电台直播（Icecast / Radio Browser / 网易云广播 HLS）流媒体解码源。
#[cfg(feature = "online_sources")]
pub mod radio_stream;
// 占位形态：播放层的非门控签名（OnlineRefresh / 刷新钩子 / open_stream 参数）
// 引用 MediaUrlRefresh 类型名，online_sources 缺席时模块无真实实现，只需
// 保持类型名与形态（真身见门控侧 http_source.rs:79）。2026-10-06 台账挂账，
// 2026-10-25 清偿——默认 feature 集从"编不过"恢复可编译。
#[cfg(not(feature = "online_sources"))]
pub mod http_source {
    use std::{path::PathBuf, sync::Arc};
    pub type MediaUrlRefresh = Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>;
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub enum MediaAccess {
        #[default]
        Legacy,
    }
}
pub mod lofty;
pub mod lookup_table;
pub mod metadata;
pub mod pipeline;
// 远程音源与解码器之间的后台预取。
#[cfg(feature = "online_sources")]
pub mod prefetch;
// 在线音源透明本地磁盘缓存。
#[cfg(feature = "online_sources")]
pub mod audio_cache;
pub mod symphonia;
pub mod text;
pub mod traits;

use std::{borrow::Cow, path::Path};

/// 所有内置 provider 都声明支持的扩展名；两者解析同一批格式。
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "ogg", "oga", "aac", "flac", "wav", "mp3", "m4a", "aiff", "opus",
];

/// 图像解码的维度上限（最长边）。4 倍于 4096 源档的余量，正常封面/背景/artwork
/// 远达不到。
const IMAGE_MAX_DIMENSION: u32 = 16384;
/// 图像解码的分配上限。盖住 4096² RGBA（67MB）的 3.8 倍余量；`ImageReader` 默认
/// 是 `no_limits`（vendor/image-trim/src/io/image_reader_type.rs:133），几十 KB
/// 畸形 PNG 声称 65535² 会触发 ~17GB 分配直接 abort（panic=abort 下内存看门狗/
/// 硬上限阀门全部失效）。
const IMAGE_MAX_ALLOC_BYTES: u64 = 256 * 1024 * 1024;

/// 不可信字节（CDN 封面、外挂 artwork、内嵌封面）的统一解码上限。
/// `Limits` 是 `#[non_exhaustive]`，只能从默认值改字段。
pub fn image_decode_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(IMAGE_MAX_DIMENSION);
    limits.max_image_height = Some(IMAGE_MAX_DIMENSION);
    limits.max_alloc = Some(IMAGE_MAX_ALLOC_BYTES);
    limits
}

/// 带维度/分配上限的图像解码，语义同 `image::load_from_memory`；不可信字节的
/// 解码入口一律走这里而不是裸 `load_from_memory`。
pub fn decode_image_limited(data: &[u8]) -> image::ImageResult<image::DynamicImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format()?;
    reader.limits(image_decode_limits());
    reader.decode()
}

/// System media panels accept a single ordinary still image, not the UI's
/// animated cover/rotation texture. Bound artwork size and normalize BMP/WebP
/// etc. to a conventional PNG even if the source CDN returns another format.
#[cfg(any(windows, test))]
pub fn system_media_thumbnail(data: &[u8]) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(!data.is_empty() && data.len() <= 16 * 1024 * 1024, "invalid system artwork size");
    let mut reader = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format()?;
    let mut limits = image_decode_limits();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode()?.thumbnail(512, 512);
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// `path` 承载的是 HTTP(S) URL 而非文件系统位置。
/// 无条件可用：队列元数据与可用性检查都会查它，与编译进哪个在线音源
/// feature 无关。
pub fn is_http_path(path: &Path) -> bool {
    let Some(text) = path.as_os_str().to_str() else {
        return false;
    };
    let bytes = text.as_bytes();
    (bytes.len() >= 7 && bytes[..7].eq_ignore_ascii_case(b"http://"))
        || (bytes.len() >= 8 && bytes[..8].eq_ignore_ascii_case(b"https://"))
}

/// 日志用的媒体路径脱敏：在线流 URL 的路径段本身就是取流能力（拿到即可下载，
/// 直至过期），整条写进轮转日志等于把凭据放进用户可能分享的文件——只保留
/// `scheme://host/….ext`。本地路径原样返回：那是用户自己的文件，排查时恰恰
/// 需要全貌。与 reqwest 错误的 `without_url()`（token 在 query 里）同一卫生
/// 口径。
///
/// 不用于封面 URL：封面路径的尺寸档位（`/stdmusic/2048/`，4096 档已于
/// 2026-11-14 移除）是"背景还是糊"类投诉的判读依据（AGENTS.md 沉浸页背景图
/// 内存契约），且不构成取流能力。
pub fn redact_media_path(path: &str) -> Cow<'_, str> {
    // 前缀判定必须按字节比较：str 数字切片（path[..7]）在非 char boundary
    // 处 panic——本地路径如 D:\音乐\x.mp3 的字节 7 落在多字节字符中间，而
    // release panic=abort 下任何线程 panic 都是全进程终止。与上方
    // is_http_path 字节比较同口径；命中分支的 prefix_len 落在 ASCII 边界，
    // 后续 &path[prefix_len..] 切片安全。
    let bytes = path.as_bytes();
    let prefix_len = if bytes.len() >= 7 && bytes[..7].eq_ignore_ascii_case(b"http://") {
        7
    } else if bytes.len() >= 8 && bytes[..8].eq_ignore_ascii_case(b"https://") {
        8
    } else {
        return Cow::Borrowed(path);
    };
    let scheme = &path[..prefix_len];
    // Parsing the authority is necessary: without a slash, a query or fragment
    // may immediately follow the host, and userinfo may contain credentials.
    // Never include the parser error or raw authority on malformed input.
    let Ok(url) = url::Url::parse(path) else {
        return Cow::Owned(format!("{scheme}…"));
    };
    let Some(host) = url.host_str() else {
        return Cow::Owned(format!("{scheme}…"));
    };
    let authority = url
        .port()
        .map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"));
    let stem = url.path().rsplit('/').next().unwrap_or_default();
    let ext = stem.rsplit('.').find(|_| stem.contains('.')).filter(|ext| {
        !ext.is_empty() && ext.len() <= 5 && ext.bytes().all(|b| b.is_ascii_alphanumeric())
    });
    match ext {
        Some(ext) => Cow::Owned(format!("{scheme}{authority}/….{ext}")),
        None => Cow::Owned(format!("{scheme}{authority}/…")),
    }
}

#[cfg(test)]
mod tests {
    use super::redact_media_path;

    #[test]
    fn local_paths_pass_through_unchanged() {
        assert_eq!(
            redact_media_path(r"D:\music\a b.flac"),
            r"D:\music\a b.flac"
        );
        assert_eq!(redact_media_path("/music/sub/a.flac"), "/music/sub/a.flac");
        // 多字节本地路径：字节 7 落在『乐』（字节 6-8）中间，旧代码的 str
        // 数字切片在此 panic；字节比较原样放行
        assert_eq!(redact_media_path(r"D:\音乐\x.mp3"), r"D:\音乐\x.mp3");
        assert_eq!(redact_media_path(""), "");
    }

    #[test]
    fn http_urls_keep_only_host_and_extension() {
        // 路径段（日期目录、两级哈希、文件名里的 id 串）全部是取流能力的一部分
        let redacted = redact_media_path(
            "http://fs.youthandroid2.kugou.com/202610212019/9483acfe5242699b1431979c16589b2d/v3/e3b2a274db3fdde5644b9f2c4c1dd70f/yp/full/ap3116_us840978440_df6ooy58w0ayivrdm0ciwe7r9l_pi411_mx722192798_quflac_pa967177915_ct410100_s2016918262.flac",
        );
        assert_eq!(redacted, "http://fs.youthandroid2.kugou.com/….flac");
    }

    #[test]
    fn https_query_string_and_extensionless_segments() {
        assert_eq!(
            redact_media_path("https://example.com/a/b?token=secret"),
            "https://example.com/…"
        );
        assert_eq!(redact_media_path("http://host/noext/path"), "http://host/…");
        assert_eq!(redact_media_path("http://host"), "http://host/…");
        // 尾段无点号（或"点号在中间段"）时不得把整段当扩展名
        assert_eq!(
            redact_media_path("http://host/a/verylongsegment.mp3/file"),
            "http://host/…"
        );
    }

    #[test]
    fn redacts_userinfo_query_fragment_and_malformed_authority() {
        assert_eq!(
            redact_media_path("https://user:private@example.com:8443/song.flac?token=secret"),
            "https://example.com:8443/….flac"
        );
        assert_eq!(
            redact_media_path("https://example.com?token=secret"),
            "https://example.com/…"
        );
        assert_eq!(
            redact_media_path("http://127.0.0.1:47210#secret"),
            "http://127.0.0.1:47210/…"
        );
        assert_eq!(
            redact_media_path("http://bad host?token=secret"),
            "http://…"
        );
    }

    #[test]
    fn error_text_embeds_redacted_url_not_full_stream_url() {
        // http_source.rs 错误构造口径：整串 URL 经 redact_media_path 后才嵌
        // 入 anyhow 文本——取流 URL 全文（路径段即凭据）不得落进错误链，
        // MediaError 包装与下游 ?err Debug 字段都原样携带，日志层截不住。
        let text = "https://fs.example.com/20261021/aabbcc/sig_mx722192798.flac?sign=secret";
        let err = anyhow::anyhow!(
            "failed to open '{}': request failed",
            redact_media_path(text)
        );
        let rendered = format!("{err}");
        assert!(rendered.contains("https://fs.example.com/….flac"));
        assert!(!rendered.contains("aabbcc"));
        assert!(!rendered.contains("sig_mx722192798"));
        assert!(!rendered.contains("sign=secret"));

        // 本地路径原样语义保留（排查需要全貌）
        let local = r"D:\music\a b.flac";
        let err = anyhow::anyhow!("invalid track URL '{}': x", redact_media_path(local));
        assert!(format!("{err}").contains(local));
    }
}


#[cfg(test)]
mod system_media_thumbnail_tests {
    use super::*;
    #[test]
    fn converts_static_art_to_bounded_png_and_rejects_video_or_garbage() {
        let source = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(1024, 512, image::Rgb([23, 127, 205])));
        let mut input = std::io::Cursor::new(Vec::new());
        source.write_to(&mut input, image::ImageFormat::Bmp).unwrap();
        let output = system_media_thumbnail(input.get_ref()).unwrap();
        assert_eq!(image::guess_format(&output).unwrap(), image::ImageFormat::Png);
        let decoded = decode_image_limited(&output).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (512, 256));
        assert!(system_media_thumbnail(b"not static artwork").is_err());
        assert!(system_media_thumbnail(&[]).is_err());
    }
}
