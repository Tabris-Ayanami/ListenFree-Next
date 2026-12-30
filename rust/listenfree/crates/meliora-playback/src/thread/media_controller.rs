use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use meliora_core::media::{http_source::MediaAccess,local_write_lease::MediaLease};
use tracing::{debug, info};

use meliora_core::{
    devices::format::ChannelSpec,
    media::{
        errors::{
            ChannelRetrievalError, FrameDurationError, PlaybackReadError, PlaybackStartError,
            SeekError, TrackDurationError,
        },
        lookup_table::try_open_media,
        metadata::Metadata,
        pipeline::{ChannelProducers, DecodeResult},
        traits::{MediaProviderFeatures, MediaStream},
    },
};

type StreamParts = (Box<dyn MediaStream>, Option<u64>, Option<MediaLease>);

pub struct CompleteMetadata {
    pub metadata: Box<Metadata>,
    pub album_art: Option<Arc<[u8]>>,
}

/// 打开流的目的：只有真正起播才允许产生「整曲磁盘缓存」这类副作用。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OpenPurpose {
    Playback,
    Prepare,
}

/// 在播放线程之外打开好的媒体流，曲目切换时可立即挂上（无缝切歌前进）。
pub struct PreparedMedia {
    /// Stable requested marker for LX; actual refreshed path for legacy.
    pub(crate) path: PathBuf,
    pub(crate) transport_path: PathBuf,
    pub(crate) stream: Box<dyn MediaStream>,
    pub(crate) duration_ms: Option<u64>,
    pub(crate) access: MediaAccess,
    pub(crate) lease: Option<MediaLease>,
    pub(super) head: Option<super::prepared_head::PreparedHead>,
    pub(super) consumed_head: usize,
}

/// 媒体流管理的控制器。
///
/// 本组件负责与媒体提供者及流的所有交互：开合文件、解码音频、读取元数据。
pub struct MediaController {
    media_stream: Option<Box<dyn MediaStream>>,
    current_path: Option<PathBuf>,
    access: MediaAccess,
    lease: Option<MediaLease>,
}

impl MediaController {
    pub fn new() -> Self {
        Self {
            media_stream: None,
            current_path: None,
            access: MediaAccess::default(),
            lease: None,
        }
    }

    /// 当前是否已有媒体流处于打开状态。
    pub fn has_stream(&self) -> bool {
        self.media_stream.is_some()
    }

    /// 把媒体文件打开成独立的流，不触碰控制器状态；[`Self::open`]（播放线程）与
    /// 无缝切歌预备（后台线程）共用。`refresh` 给 HTTP 源装上流中 URL 刷新钩子
    /// （签名 URL 过期时在填充线程自愈）。
    pub(super) fn open_stream(
        path: &Path,
        refresh: Option<meliora_core::media::http_source::MediaUrlRefresh>,
        purpose: OpenPurpose,
        access: MediaAccess,
    ) -> Result<StreamParts, PlaybackStartError> {
        Self::open_stream_with_transport(path, refresh, purpose, access, None)
            .map(|(stream, _)| stream)
    }

    /// A refreshed Bili URL replaces the previous transport in its broker.
    /// Give preparation the actual validated transport for attach, while
    /// keeping queue identity and the visible path on the opaque marker.
    pub(super) fn open_stream_with_transport(
        path: &Path,
        refresh: Option<meliora_core::media::http_source::MediaUrlRefresh>,
        purpose: OpenPurpose,
        access: MediaAccess,
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<(StreamParts, Option<PathBuf>), PlaybackStartError> {
        #[cfg(feature = "online_sources")]
        if !access.validate_path(path) {return Err(PlaybackStartError::MediaError("media access denied".into()));}
        let lease=meliora_core::media::local_write_lease::reader(path).map_err(|e|PlaybackStartError::MediaError(format!("Cannot coordinate local tag access: {e}")))?;
        // 远端 HTTP(S) 流绕过基于文件的提供者查找
        #[cfg(feature = "online_sources")]
        let (src, renewed) = if meliora_core::media::is_http_path(path) {
            use meliora_core::media::http_source::{ExpiredMediaLink, open_http_media_with_access};
            let cancelled = || cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire));
            let first = open_http_media_with_access(
                path, refresh.clone(), purpose == OpenPurpose::Playback, access.clone(),
            );
            if first.as_ref().is_err_and(|error| error.is::<ExpiredMediaLink>())
                && !cancelled()
                && access.can_resolve_queue_marker()
                && access.validate_path(path)
                && let Some(fresh) = refresh.as_ref().and_then(|resolve| resolve())
                && !cancelled()
                && fresh.as_os_str() != path.as_os_str()
                && access.can_resolve_queue_marker()
                && access.validate_path(&fresh)
            {
                // Consume the one open-time renewal allowance (no recursive
                // third open GET or ambient cache fallback), while keeping the
                // refresh hook attached to the opened stream so mid-stream
                // expiry after a long pause can still self-heal.
                let second = open_http_media_with_access(&fresh, refresh.clone(), false, access);
                (second.map(Some), Some(fresh))
            } else {
                (first.map(Some), None)
            }
        } else {
            (try_open_media(path, MediaProviderFeatures::PROVIDES_DECODER), None)
        };
        #[cfg(not(feature = "online_sources"))]
        let _ = (refresh, purpose, access, cancel);
        #[cfg(not(feature = "online_sources"))]
        let (src, renewed) = (try_open_media(path, MediaProviderFeatures::PROVIDES_DECODER), None);

        let src =
            src.map_err(|e| PlaybackStartError::MediaError(format!("Unable to open media: {e}")))?;

        let Some(mut media_stream) = src else {
            return Err(PlaybackStartError::MediaError(
                "No media provider found".to_string(),
            ));
        };

        media_stream.start_playback().map_err(|e| {
            PlaybackStartError::MediaError(format!("Unable to start playback: {e}"))
        })?;

        media_stream
            .channels()
            .map_err(|e| PlaybackStartError::MediaError(format!("Unable to get channels: {e}")))?;

        let duration_ms = media_stream.duration_ms().ok();
        Ok(((media_stream, duration_ms, lease), renewed))
    }

    /// 打开媒体文件并准备好播放。
    ///
    /// 返回已知的曲目时长（毫秒），用于配置音频管线与设备。
    pub fn open(
        &mut self,
        path: &Path,
        refresh: Option<meliora_core::media::http_source::MediaUrlRefresh>,
        access: MediaAccess,
    ) -> Result<Option<u64>, PlaybackStartError> {
        debug!(
            "Opening track '{}'",
            meliora_core::media::redact_media_path(&path.to_string_lossy())
        );

        // 先关掉已有的流
        self.close();

        let (media_stream, duration_ms, lease) =
            Self::open_stream(path, refresh, OpenPurpose::Playback, access.clone())?;
        self.access = access;

        self.media_stream = Some(media_stream);
        self.lease=lease;
        self.current_path = Some(path.to_path_buf());

        info!(
            path = %meliora_core::media::redact_media_path(&path.to_string_lossy()),
            ?duration_ms,
            "media prepared for playback"
        );

        Ok(duration_ms)
    }

    /// 挂上由 [`AudioEngine::prepare_next`] 预先打开的流。预备阶段已完成全部校验
    /// （start + channels），所以这里不可能被网络阻塞。
    pub fn attach_prepared(
        &mut self,
        prepared: PreparedMedia,
    ) -> Result<Option<u64>, PlaybackStartError> {
        #[cfg(feature = "online_sources")]
        if !prepared.access.validate_path(&prepared.transport_path) {
            return Err(PlaybackStartError::MediaError("media access denied".into()));
        }
        info!(
            path = %meliora_core::media::redact_media_path(&prepared.transport_path.to_string_lossy()),
            "attaching pre-opened media stream"
        );
        self.close();

        let duration_ms = prepared.duration_ms;
        self.media_stream = Some(match prepared.head {Some(head)=>super::prepared_head::PrefixedMedia::wrap(prepared.stream,head,prepared.consumed_head),None=>prepared.stream});
        self.lease=prepared.lease;
        // 预打开阶段刻意不带缓存副作用；流挂上时按最终路径补布防（缓存
        // 已存在则 audio_cache 自行短路）。
        #[cfg(feature = "online_sources")]
        {
            if prepared.access.allows_shared_cache()
                && meliora_core::media::is_http_path(&prepared.transport_path)
            {
                meliora_core::media::http_source::spawn_audio_cache_for_path(&prepared.transport_path, false);
            }
        }
        self.access = prepared.access;
        self.current_path = Some(prepared.path);
        Ok(duration_ms)
    }

    /// 关闭当前媒体流（若有）。
    pub fn close(&mut self) {
        if let Some(mut stream) = self.media_stream.take() {
            stream.stop_playback();
            stream.close();
        }

        self.lease=None; // decoder has already closed the file
        self.current_path = None;
        self.access = MediaAccess::default();
    }

    pub fn set_queue_path(&mut self, path: PathBuf) {
        self.current_path = Some(path);
    }
    #[cfg(feature = "online_sources")]
    pub fn restricted(&self) -> bool {
        matches!(self.access, MediaAccess::Approved { .. } | MediaAccess::Bilibili { .. })
    }
    #[cfg(feature = "online_sources")]
    pub fn is_authorized(&self) -> bool { self.access.is_authorized() }

    #[cfg(feature="online_sources")]
    pub fn smart_decoder_duration(&self)->Option<u64>{
        self.media_stream.as_ref()?.duration_ms().ok().filter(|d|*d>0)
    }
    #[cfg(feature="online_sources")]
    pub fn smart_authorized_online(&self)->bool{
        self.current_path.as_ref().is_some_and(|p|meliora_core::online_sources::is_reserved_queue_path(p))
            && self.access.can_resolve_queue_marker()
            && !matches!(self.access, MediaAccess::Radio { .. })
    }
    pub fn current_path(&self) -> Option<&Path> {
        self.current_path.as_deref()
    }

    /// 跳转定位到指定时刻，单位秒。
    pub fn seek(&mut self, time: f64) -> Result<(), SeekError> {
        if let Some(stream) = &mut self.media_stream {
            stream.seek(time)
        } else {
            Err(SeekError::InvalidState)
        }
    }

    /// 把音频样本解码进给定的环形缓冲生产者。
    pub fn decode_into(
        &mut self,
        output: &mut ChannelProducers,
    ) -> Result<DecodeResult, PlaybackReadError> {
        let stream = self
            .media_stream
            .as_mut()
            .ok_or(PlaybackReadError::NeverStarted)?;

        stream.decode_into(output)
    }

    /// 检查元数据是否更新，有则返回。
    ///
    /// 有更新时返回 (metadata, 可选封面图) 二元组；没有更新则返回 None。
    pub fn check_metadata_update(&mut self) -> Option<CompleteMetadata> {
        let stream = self.media_stream.as_mut()?;

        if !stream.metadata_updated() {
            return None;
        }

        let mut metadata = stream.read_metadata().ok()?;
        if let Some(path) = &self.current_path
            && !meliora_core::media::is_http_path(path)
        {
            metadata.fill_from_filename(path);
        }
        let image = stream.read_image().ok().flatten().map(Arc::from);

        Some(CompleteMetadata {
            metadata: Box::new(metadata),
            album_art: image,
        })
    }

    pub fn position_ms(&self) -> Result<u64, TrackDurationError> {
        self.media_stream
            .as_ref()
            .ok_or(TrackDurationError::NeverStarted)?
            .position_ms()
    }

    pub fn channels(&self) -> Result<ChannelSpec, ChannelRetrievalError> {
        self.media_stream
            .as_ref()
            .ok_or(ChannelRetrievalError::NeverStarted)?
            .channels()
    }

    pub fn frame_duration(&self) -> Result<u64, FrameDurationError> {
        self.media_stream
            .as_ref()
            .ok_or(FrameDurationError::NeverStarted)?
            .frame_duration()
    }

    pub fn sample_rate(&self) -> Result<u32, ChannelRetrievalError> {
        self.media_stream
            .as_ref()
            .ok_or(ChannelRetrievalError::NeverStarted)?
            .sample_rate()
    }

    pub fn set_looping(&mut self, enabled: bool) {
        if let Some(stream) = &mut self.media_stream {
            stream.set_looping(enabled);
        }
    }
}
