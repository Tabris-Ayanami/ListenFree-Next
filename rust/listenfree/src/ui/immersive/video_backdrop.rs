//! Immersive MV backdrop controller (local video + online NetEase / Bilibili MV).
//!
//! Online MVs are searched/auto-matched and streamed chunk-by-chunk to the
//! bounded disk cache (`<data_dir>/cache/mv/`), then fed as a concrete local
//! `.mp4` path directly into the silent Windows Media Foundation `video_worker::Worker`
//! synchronized to the independent audio `video_clock::Clock`.
//!
//! In-flight downloads and searches are aborted immediately on track switch,
//! cancel, disabling MV background, or leaving Immersive mode, and GPUI
//! `RenderImage` tiles are explicitly dropped on replacement and teardown.

use super::*;
use futures::StreamExt;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use crate::ui::{
    video_clock::Clock,
    video_worker::{self, Status, Worker},
};

#[cfg(feature = "online_sources")]
use meliora_core::online_sources::mv::{
    self, MvCandidate, MvDownloadControl, MvError, MvProgress, MvTrackHint,
};

static PICKER_GENERATION: AtomicU64 = AtomicU64::new(1);
static WORKER_GENERATION: AtomicU64 = AtomicU64::new(1);

#[cfg(feature = "online_sources")]
struct AbortOnDrop(tokio::task::AbortHandle);
#[cfg(feature = "online_sources")]
impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[cfg(feature = "online_sources")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum MvSearchMode {
    #[default]
    Auto,
    Netease,
    Bilibili,
}

#[derive(Default)]
pub(super) struct VideoBackdrop {
    epoch: Option<u64>,
    path: Option<PathBuf>,
    active_label: Option<String>,
    #[cfg(feature = "online_sources")]
    active_candidate_key: Option<String>,
    offset: i64,
    worker: Option<Worker>,
    task: Option<Task<()>>,
    image: Option<Arc<gpui::RenderImage>>,
    status: Option<Status>,
    picker: u64,
    worker_generation: u64,

    #[cfg(feature = "online_sources")]
    search_mode: MvSearchMode,
    #[cfg(feature = "online_sources")]
    search_generation: u64,
    #[cfg(feature = "online_sources")]
    search_task: Option<Task<()>>,
    #[cfg(feature = "online_sources")]
    searching: bool,
    #[cfg(feature = "online_sources")]
    searched_once: bool,
    #[cfg(feature = "online_sources")]
    candidates: Vec<MvCandidate>,
    #[cfg(feature = "online_sources")]
    search_error: Option<String>,

    #[cfg(feature = "online_sources")]
    download_generation: u64,
    #[cfg(feature = "online_sources")]
    download_task: Option<Task<()>>,
    #[cfg(feature = "online_sources")]
    progress_task: Option<Task<()>>,
    #[cfg(feature = "online_sources")]
    download_control: Option<MvDownloadControl>,
    #[cfg(feature = "online_sources")]
    downloading_candidate: Option<MvCandidate>,
    #[cfg(feature = "online_sources")]
    download_error: Option<String>,

    #[cfg(feature = "online_sources")]
    auto_matched_signature: Option<(u64, String, String)>,
    #[cfg(feature = "online_sources")]
    user_cancelled_auto: bool,
}

impl VideoBackdrop {
    pub fn reset(&mut self, cx: &mut App) {
        #[cfg(feature = "online_sources")]
        {
            self.abort_download();
            self.abort_search();
            self.searched_once = false;
            self.candidates.clear();
            self.search_error = None;
            self.download_error = None;
            self.auto_matched_signature = None;
            self.user_cancelled_auto = false;
            self.search_mode = MvSearchMode::Auto;
            self.active_candidate_key = None;
        }
        self.release(cx);
        self.path = None;
        self.active_label = None;
        self.epoch = None;
        self.offset = 0;
        self.status = None;
        self.picker = 0;
    }

    pub fn clear_video(&mut self, cx: &mut App) {
        #[cfg(feature = "online_sources")]
        {
            self.abort_download();
            self.download_error = None;
            self.user_cancelled_auto = true;
            self.active_candidate_key = None;
        }
        self.release(cx);
        self.path = None;
        self.active_label = None;
        self.offset = 0;
        self.status = None;
    }

    fn release(&mut self, cx: &mut App) {
        self.worker_generation = 0;
        self.task = None;
        self.worker = None;
        if let Some(old) = self.image.take() {
            cx.defer(move |cx| cx.drop_image(old, None));
        }
    }

    fn release_with_window(&mut self, window: &mut Window) {
        self.worker_generation = 0;
        self.task = None;
        self.worker = None;
        if let Some(old) = self.image.take() {
            let _ = window.drop_image(old);
        }
    }

    #[cfg(feature = "online_sources")]
    fn abort_search(&mut self) {
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_task = None;
        self.searching = false;
    }

    #[cfg(feature = "online_sources")]
    fn abort_download(&mut self) {
        self.download_generation = self.download_generation.wrapping_add(1);
        if let Some(control) = self.download_control.take() {
            control.cancel();
        }
        self.download_task = None;
        self.progress_task = None;
        self.downloading_candidate = None;
    }

    #[cfg(feature = "online_sources")]
    pub fn cancel_download(&mut self, cx: &mut Context<ImmersiveView>) {
        self.abort_download();
        self.user_cancelled_auto = true;
        self.download_error = Some("已取消 MV 缓冲".into());
        cx.notify();
    }

    fn retire_if_terminal(&mut self, generation: u64, cx: &mut App) {
        if generation != self.worker_generation {
            return;
        }
        if let Some(status) = self.worker.as_ref().and_then(Worker::terminal_status) {
            self.worker = None;
            self.status = Some(status);
            // A minimized window may never draw again: retire the GPU tile from
            // the async wake, not only from the next Render callback.
            if let Some(old) = self.image.take() {
                cx.defer(move |cx| cx.drop_image(old, None));
            }
        }
    }

    pub fn has_video(&self) -> bool {
        self.path.is_some()
    }

    #[cfg(feature = "online_sources")]
    pub fn is_searching(&self) -> bool {
        self.searching
    }

    #[cfg(feature = "online_sources")]
    pub fn searched_once(&self) -> bool {
        self.searched_once
    }

    #[cfg(feature = "online_sources")]
    pub fn search_mode(&self) -> MvSearchMode {
        self.search_mode
    }

    #[cfg(feature = "online_sources")]
    pub fn search_error(&self) -> Option<&str> {
        self.search_error.as_deref()
    }

    #[cfg(feature = "online_sources")]
    pub fn candidates(&self) -> &[MvCandidate] {
        &self.candidates
    }

    #[cfg(feature = "online_sources")]
    pub fn downloading_info(&self) -> Option<(&MvCandidate, MvProgress)> {
        let cand = self.downloading_candidate.as_ref()?;
        let progress = self
            .download_control
            .as_ref()
            .map(MvDownloadControl::progress)
            .unwrap_or_default();
        Some((cand, progress))
    }

    #[cfg(feature = "online_sources")]
    pub fn active_candidate_key(&self) -> Option<&str> {
        self.active_candidate_key.as_deref()
    }

    pub fn status(&self) -> String {
        #[cfg(feature = "online_sources")]
        {
            if let Some((cand, progress)) = self.downloading_info() {
                let recv_mb = progress.received_bytes as f64 / (1024.0 * 1024.0);
                if let Some(total) = progress.total_bytes.filter(|&n| n > 0) {
                    let total_mb = total as f64 / (1024.0 * 1024.0);
                    let pct = ((progress.received_bytes as f64 / total as f64) * 100.0)
                        .clamp(0.0, 100.0)
                        .round() as u32;
                    return format!(
                        "正在缓冲 {} · {:.1} / {:.1} MB ({pct}%)",
                        cand.title, recv_mb, total_mb
                    );
                }
                if progress.received_bytes > 0 {
                    return format!("正在缓冲 {} · {:.1} MB", cand.title, recv_mb);
                }
                return format!("正在解析 {} ({}) 视频流…", cand.title, cand.source.label_zh());
            }
            if self.searching {
                return match self.search_mode {
                    MvSearchMode::Netease => "正在搜索网易云 MV…".into(),
                    MvSearchMode::Bilibili => "正在搜索 B 站 MV…".into(),
                    MvSearchMode::Auto => "正在自动匹配网易云 / B 站 MV…".into(),
                };
            }
        }
        let label = self
            .active_label
            .clone()
            .or_else(|| {
                self.path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        match &self.status {
            Some(Status::Opening) => {
                if label.is_empty() {
                    "正在加载 MV…".into()
                } else {
                    format!("正在解码 MV · {label}")
                }
            }
            Some(Status::Ready(w, h)) => {
                if label.is_empty() {
                    format!("MV 播放中 · {w}×{h}")
                } else {
                    format!("MV 播放中 · {w}×{h} · {label}")
                }
            }
            Some(Status::Ended) => "MV 已播放结束".into(),
            Some(Status::Suspended) => "视频画面已暂停，窗口恢复后继续".into(),
            Some(Status::Failed(error)) => format!("无法加载 MV：{error}"),
            None => {
                #[cfg(feature = "online_sources")]
                if let Some(err) = &self.download_error {
                    return err.clone();
                }
                #[cfg(feature = "online_sources")]
                if let Some(err) = &self.search_error {
                    return format!("在线 MV 搜索失败：{err}");
                }
                #[cfg(feature = "online_sources")]
                {
                    "支持网易云 / B 站在线 MV 自动匹配、关键词搜索或本地视频".into()
                }
                #[cfg(not(feature = "online_sources"))]
                {
                    "可选择本地视频；当前构建未启用在线源".into()
                }
            }
        }
    }

    pub fn offset(&self) -> i64 {
        self.offset
    }

    pub fn shift(&mut self, ms: i64) {
        self.offset = self.offset.saturating_add(ms);
    }

    pub fn reset_offset(&mut self) {
        self.offset = 0;
    }

    pub fn begin_picker(&mut self) -> u64 {
        self.picker = PICKER_GENERATION.fetch_add(1, Ordering::Relaxed);
        self.picker
    }

    pub fn select(&mut self, picker: u64, epoch: u64, path: PathBuf, cx: &mut App) -> bool {
        if picker != self.picker {
            return false;
        }
        #[cfg(feature = "online_sources")]
        {
            self.abort_download();
            self.download_error = None;
            self.user_cancelled_auto = true;
            self.active_candidate_key = None;
        }
        let ext = path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let allowed = matches!(ext.as_str(), "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v");
        let label = path
            .file_name()
            .map(|n| format!("{} · 本地", n.to_string_lossy()));
        self.release(cx);
        self.epoch = Some(epoch);
        self.path = Some(path);
        self.active_label = label;
        self.offset = 0;
        self.status = if allowed {
            None
        } else {
            Some(Status::Failed(
                "请选择 MP4、MKV、WebM、MOV、AVI 或 M4V 视频。".into(),
            ))
        };
        true
    }

    #[cfg(feature = "online_sources")]
    fn activate_cached_candidate(
        &mut self,
        epoch: u64,
        cand: &MvCandidate,
        path: PathBuf,
        cx: &mut App,
    ) {
        self.release(cx);
        self.epoch = Some(epoch);
        self.path = Some(path);
        self.active_label = Some(format!("{} · {}", cand.title, cand.source.label_zh()));
        self.active_candidate_key = Some(cand.ui_key());
        self.offset = 0;
        self.status = None;
        self.download_error = None;
    }

    #[cfg(feature = "online_sources")]
    pub fn start_search(
        &mut self,
        epoch: u64,
        mode: MvSearchMode,
        query: String,
        hint: MvTrackHint,
        auto_play_best: bool,
        manual_auto_click: bool,
        cx: &mut Context<ImmersiveView>,
    ) {
        self.abort_search();
        self.epoch = Some(epoch);
        self.search_mode = mode;
        self.searching = true;
        self.search_error = None;
        if auto_play_best {
            self.user_cancelled_auto = false;
            self.download_error = None;
        }
        let generation = self.search_generation;
        self.search_task = Some(cx.spawn(async move |weak, cx| {
            let task = meliora_core::RUNTIME.spawn(async move {
                if auto_play_best {
                    mv::auto_match(&hint).await
                } else {
                    match mode {
                        MvSearchMode::Netease => mv::search_netease(&query, Some(&hint)).await,
                        MvSearchMode::Bilibili => mv::search_bilibili(&query, Some(&hint)).await,
                        MvSearchMode::Auto => mv::search_all(&query, Some(&hint)).await,
                    }
                }
            });
            let _abort = AbortOnDrop(task.abort_handle());
            let result = task.await.unwrap_or(Err(MvError::Network));

            let _ = weak.update(cx, |this, cx| {
                if !this.active
                    || this.stage_mode != ImmersiveStageMode::Original
                    || this.track_epoch != epoch
                    || this.original_stage.video.search_generation != generation
                {
                    return;
                }
                let video = &mut this.original_stage.video;
                video.searching = false;
                video.searched_once = true;
                video.search_task = None;
                match result {
                    Ok(rows) => {
                        video.candidates = rows;
                        video.search_error = None;
                        if auto_play_best {
                            let min_score = if manual_auto_click { 30 } else { 45 };
                            let queue: Vec<MvCandidate> = video
                                .candidates
                                .iter()
                                .filter(|c| c.score >= min_score)
                                .take(3)
                                .cloned()
                                .collect();
                            if queue.is_empty() {
                                video.download_error = Some(if video.candidates.is_empty() {
                                    "未找到匹配的在线 MV，可尝试手动搜索或选择本地视频".into()
                                } else {
                                    "未找到高匹配度 MV，请在下方列表手动点选".into()
                                });
                            } else {
                                video.start_download_queue(epoch, queue, cx);
                            }
                        }
                    }
                    Err(err) => {
                        video.search_error = Some(err.to_string());
                    }
                }
                cx.notify();
            });
        }));
    }

    #[cfg(feature = "online_sources")]
    pub fn select_candidate(
        &mut self,
        epoch: u64,
        candidate: MvCandidate,
        cx: &mut Context<ImmersiveView>,
    ) {
        self.user_cancelled_auto = false;
        self.start_download_queue(epoch, vec![candidate], cx);
    }

    #[cfg(feature = "online_sources")]
    fn start_download_queue(
        &mut self,
        epoch: u64,
        queue: Vec<MvCandidate>,
        cx: &mut Context<ImmersiveView>,
    ) {
        let Some(first) = queue.first() else {
            return;
        };

        // Fast path: reuse cached `.mp4` on disk immediately without network I/O.
        if let Some(cached) = mv::lookup_cached(first) {
            self.abort_download();
            self.activate_cached_candidate(epoch, first, cached, cx);
            cx.notify();
            return;
        }

        self.abort_download();
        self.epoch = Some(epoch);
        self.download_error = None;
        let generation = self.download_generation;
        let control = MvDownloadControl::new();
        self.download_control = Some(control.clone());
        self.downloading_candidate = Some(first.clone());

        // Gentle 120ms progress ticker while downloading; terminates as soon as download completes/cancels.
        self.progress_task = Some(cx.spawn(async move |weak, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let keep_going = weak
                .update(cx, |this, cx| {
                    let active = this.active
                        && this.stage_mode == ImmersiveStageMode::Original
                        && this.track_epoch == epoch
                        && this.original_stage.video.download_generation == generation
                        && this.original_stage.video.downloading_candidate.is_some();
                    if active {
                        cx.notify();
                    }
                    active
                })
                .unwrap_or(false);
            if !keep_going {
                break;
            }
        }));

        self.download_task = Some(cx.spawn(async move |weak, cx| {
            let dl_control = control.clone();
            let task = meliora_core::RUNTIME.spawn(async move {
                let mut last_err = MvError::NoStream;
                for cand in queue {
                    if dl_control.is_cancelled() {
                        return Err(MvError::Cancelled);
                    }
                    dl_control.reset_progress();
                    match mv::download_to_cache(&cand, &dl_control).await {
                        Ok(path) => return Ok((cand, path)),
                        Err(MvError::Cancelled) => return Err(MvError::Cancelled),
                        Err(err) => {
                            last_err = err;
                        }
                    }
                }
                Err(last_err)
            });
            let _abort = AbortOnDrop(task.abort_handle());
            let result = task.await.unwrap_or(Err(MvError::Network));

            let _ = weak.update(cx, |this, cx| {
                if !this.active
                    || this.stage_mode != ImmersiveStageMode::Original
                    || this.track_epoch != epoch
                    || this.original_stage.video.download_generation != generation
                {
                    return;
                }
                let video = &mut this.original_stage.video;
                video.download_task = None;
                video.progress_task = None;
                video.download_control = None;
                video.downloading_candidate = None;
                match result {
                    Ok((cand, path)) => {
                        video.activate_cached_candidate(epoch, &cand, path, cx);
                    }
                    Err(MvError::Cancelled) => {
                        video.download_error = Some("已取消 MV 缓冲".into());
                    }
                    Err(err) => {
                        video.download_error = Some(format!("MV 加载失败：{err}"));
                    }
                }
                cx.notify();
            });
        }));
    }

    pub fn render(
        &mut self,
        epoch: u64,
        enabled: bool,
        #[cfg(feature = "online_sources")] hint: Option<MvTrackHint>,
        pos: u64,
        playing: bool,
        window: &mut Window,
        cx: &mut Context<ImmersiveView>,
    ) -> Option<Arc<gpui::RenderImage>> {
        if self.epoch != Some(epoch) {
            #[cfg(feature = "online_sources")]
            let saved_mode = self.search_mode;
            self.release_with_window(window);
            self.reset(cx);
            self.epoch = Some(epoch);
            #[cfg(feature = "online_sources")]
            {
                self.search_mode = saved_mode;
            }
        }
        let handle = HasWindowHandle::window_handle(window)
            .ok()
            .and_then(|h| match h.as_raw() {
                RawWindowHandle::Win32(w) => Some(w.hwnd.get() as usize),
                _ => None,
            });
        let visible = handle.is_some_and(video_worker::visible);
        if !enabled {
            #[cfg(feature = "online_sources")]
            {
                if self.downloading_candidate.is_some() {
                    self.abort_download();
                }
                self.auto_matched_signature = None;
                self.user_cancelled_auto = false;
                self.active_candidate_key = None;
            }
            if self.path.is_some() || self.image.is_some() || self.worker.is_some() {
                self.release_with_window(window);
                self.path = None;
                self.active_label = None;
                self.offset = 0;
                self.status = None;
            }
            return None;
        }

        // Auto-match once per track signature when entering Original Immersive
        // with `background == "mv"` or switching tracks while in MV background.
        #[cfg(feature = "online_sources")]
        if self.path.is_none()
            && self.downloading_candidate.is_none()
            && !self.searching
            && !self.user_cancelled_auto
            && let Some(hint) = hint
            && hint.is_searchable()
        {
            let sig = (epoch, hint.title.clone(), hint.artist.clone());
            if self.auto_matched_signature.as_ref() != Some(&sig) {
                self.auto_matched_signature = Some(sig);
                let query = hint.default_query();
                self.start_search(epoch, MvSearchMode::Auto, query, hint, true, false, cx);
            }
        }

        if !visible {
            if self.worker.is_some() || self.image.is_some() {
                self.release_with_window(window);
                self.status = Some(Status::Suspended);
            }
            return None;
        }
        if let Some(worker) = &self.worker {
            if worker.sync(pos, playing, self.offset)
                && let Some(old) = self.image.take()
            {
                let _ = window.drop_image(old);
            }
            let (status, frame) = worker.take();
            if matches!(status, Status::Failed(_) | Status::Suspended) {
                if let Some(old) = self.image.take() {
                    let _ = window.drop_image(old);
                }
                self.worker = None;
                self.task = None;
            }
            self.status = Some(status);
            if let Some(frame) = frame
                && let Some(old) = self.image.replace(frame)
            {
                let _ = window.drop_image(old);
            }
        }
        if self.worker.is_none()
            && !matches!(self.status, Some(Status::Failed(_)))
            && let (Some(path), Some(handle)) = (self.path.clone(), handle)
        {
            match Worker::start(
                path,
                Clock::new(pos, playing, self.offset, Instant::now()),
                handle,
            ) {
                Ok((worker, mut rx)) => {
                    self.status = Some(Status::Opening);
                    self.worker = Some(worker);
                    self.worker_generation = WORKER_GENERATION.fetch_add(1, Ordering::Relaxed);
                    let generation = self.worker_generation;
                    self.task = Some(cx.spawn(async move |weak, cx| {
                        while rx.next().await.is_some() {
                            if weak
                                .update(cx, |this, cx| {
                                    this.original_stage.video.retire_if_terminal(generation, cx);
                                    cx.notify();
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                    }));
                }
                Err(error) => self.status = Some(Status::Failed(error)),
            }
        }
        self.image.clone()
    }
}
