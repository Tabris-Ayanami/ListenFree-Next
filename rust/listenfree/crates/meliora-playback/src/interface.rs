use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::Duration,
};

use cntp_i18n::tr;
use gpui::App;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::{
    core_control::CoreRequest,
    dsp::spectrum::SpectrumTapConsumer,
    events::{LocalEditReleaseReply, LocalEditReleaseToken, RepeatState},
};
use meliora_core::toasts::{Toast, emit_toast};
use meliora_settings::{
    equalizer::EqualizerSettings,
    playback::{PlaybackMode, PlaybackSettings},
    spatial::SpatialAudioSettings,
};

use super::{
    events::{PlaybackCommand, PlaybackEvent},
    queue::QueueItemData,
};

/// Thread-safe handle captured on the UI thread before spawning blocking tag
/// editor I/O so local media release & resume execute off the GPUI thread.
#[derive(Clone)]
pub struct LocalEditHandoff {
    inner: LocalEditHandoffInner,
}

#[derive(Clone)]
enum LocalEditHandoffInner {
    InProcess(UnboundedSender<PlaybackCommand>),
    Remote(crate::core_ipc::CoreLocalEditHandoff),
    RemoteError(String),
}

impl LocalEditHandoff {
    const HANDOFF_TIMEOUT: Duration = Duration::from_secs(10);

    pub fn release_local_media_for_edit(&self, path: PathBuf) -> anyhow::Result<LocalEditReleaseToken> {
        match &self.inner {
            LocalEditHandoffInner::InProcess(tx) => {
                let (reply, rx) = LocalEditReleaseReply::channel();
                let (req, core_rx) = CoreRequest::new(
                    None,
                    None,
                    Some(PlaybackCommand::ReleaseLocalMediaForEdit { path, reply }),
                );
                tx.send(PlaybackCommand::CoreRequest(req))
                    .map_err(|_| anyhow::anyhow!("playback thread unavailable"))?;
                let core_reply = core_rx
                    .recv_timeout(Self::HANDOFF_TIMEOUT)
                    .map_err(|_| anyhow::anyhow!("timed out waiting for playback thread to release media"))?;
                anyhow::ensure!(core_reply.accepted, "playback thread refused local edit release");
                rx.recv_timeout(Self::HANDOFF_TIMEOUT)
                    .map_err(|_| anyhow::anyhow!("missing local edit release token"))
            }
            LocalEditHandoffInner::Remote(remote) => remote.release(path),
            LocalEditHandoffInner::RemoteError(msg) => anyhow::bail!("{msg}"),
        }
    }

    pub fn resume_local_media_after_edit(
        &self,
        path: PathBuf,
        expected_uid: Option<u64>,
        position_ms: u64,
        paused: bool,
    ) -> anyhow::Result<()> {
        match &self.inner {
            LocalEditHandoffInner::InProcess(tx) => {
                let (req, core_rx) = CoreRequest::new(
                    None,
                    None,
                    Some(PlaybackCommand::ResumeLocalMediaAfterEdit {
                        path,
                        expected_uid,
                        position_ms,
                        paused,
                    }),
                );
                tx.send(PlaybackCommand::CoreRequest(req))
                    .map_err(|_| anyhow::anyhow!("playback thread unavailable"))?;
                let core_reply = core_rx
                    .recv_timeout(Self::HANDOFF_TIMEOUT)
                    .map_err(|_| anyhow::anyhow!("timed out waiting for playback thread to resume media"))?;
                anyhow::ensure!(core_reply.accepted, "playback thread refused local edit resume");
                Ok(())
            }
            LocalEditHandoffInner::Remote(remote) => {
                remote.resume(path, expected_uid, position_ms, paused)
            }
            LocalEditHandoffInner::RemoteError(_) => Ok(()),
        }
    }
}

/// 播放接口结构体，负责播放线程与主线程之间的通信。实现借助 GPUI 的 Global
/// trait，使任意函数（只要运行在主线程上）都能向播放线程发送命令。
///
/// 命令半边留在这里；事件半边（从通道读取 `PlaybackEvent` 并镜像进 UI models，
/// 外加按帧间隔跑的图集瓦片回收排空）在 `ui::playback_bridge`，接收端经
/// [`PlaybackInterface::take_events_rx`] 取走。
///
/// 本接口提供的函数，见播放线程的文档。
pub struct PlaybackInterface {
    cmd_tx: UnboundedSender<PlaybackCommand>,
    events_rx: Option<UnboundedReceiver<PlaybackEvent>>,
    spectrum_tap: Option<SpectrumTapConsumer>,
    remote: Option<crate::core_ipc::broker::RemoteControl>,
    seek_revision: AtomicU64,
}

impl gpui::Global for PlaybackInterface {}

/// 是否已经报告过"播放线程没了"。见 [`PlaybackInterface::send`]：toast 只发一次，
/// 之后重复的失败只进日志。
static PLAYBACK_GONE: AtomicBool = AtomicBool::new(false);

impl PlaybackInterface {
    pub fn new(
        cmd_tx: UnboundedSender<PlaybackCommand>,
        events_rx: UnboundedReceiver<PlaybackEvent>,
        spectrum_tap: SpectrumTapConsumer,
    ) -> Self {
        Self {
            cmd_tx,
            events_rx: Some(events_rx),
            spectrum_tap: Some(spectrum_tap),
            remote: None,
            seek_revision: AtomicU64::new(0),
        }
    }

    /// Explicit local independent-core mode; no device or decoder is created
    /// in the GUI. Ordinary playback keeps the existing endpoint until every
    /// remote product capability is integrated and validated.
    pub fn attach_remote(
        profile: &std::path::Path,
        queue: std::sync::Arc<std::sync::RwLock<std::sync::Arc<Vec<QueueItemData>>>>,
    ) -> anyhow::Result<Self> {
        let attached = crate::core_ipc::broker::attach(profile, queue)?;
        Ok(Self { cmd_tx: attached.commands, events_rx: Some(attached.events),
            spectrum_tap: None, remote: Some(attached.control), seek_revision: AtomicU64::new(0) })
    }
    pub fn is_remote(&self) -> bool { self.remote.is_some() }
    pub fn remote_idle_power_owned(&self) -> bool {
        self.remote.as_ref().is_some_and(|remote| remote.idle_power_owned())
    }
    pub fn remote_history_owned(&self) -> bool {
        self.remote.as_ref().is_some_and(|remote| remote.history_owned())
    }
    pub fn remote_system_media_owned(&self) -> bool {
        self.remote.as_ref().is_some_and(|remote|remote.system_media_owned())
    }

    /// Only explicit whole-player Quit obtains a shutdown ticket. Dropping
    /// this interface remains a pure disconnect.
    pub fn remote_shutdown_request(&self) -> anyhow::Result<Option<crate::core_ipc::CoreShutdownRequest>> {
        self.remote.as_ref().map(|remote| remote.shutdown_request()).transpose()
    }

    /// Capture a nonblocking exact-core request while still in the GUI.
    /// This is used only after a committed duplicate-index transaction.
    pub fn remote_duplicate_reconcile_request(&self,source_ids:Vec<i64>)->anyhow::Result<Option<crate::core_ipc::CoreDuplicateReconcileRequest>>{
        self.remote.as_ref().map(|r|r.duplicate_reconcile_request(source_ids)).transpose()
    }
    pub fn remote_tray_profile(&self) -> Option<std::path::PathBuf> {
        self.remote.as_ref().filter(|remote| remote.tray_owned()).map(|remote| remote.profile().to_owned())
    }

    #[cfg(windows)]
    pub fn remote_tray_request(&self, enabled: bool, style: meliora_settings::interface::TrayIconStyle) -> anyhow::Result<Option<crate::core_ipc::CoreTrayRequest>> {
        self.remote.as_ref().filter(|r| r.tray_owned()).map(|r|r.tray_request(enabled,style)).transpose()
    }

    #[cfg(windows)]
    pub fn remote_background_hotkeys_supported(&self)->bool {
        self.remote.as_ref().is_some_and(|remote|remote.background_hotkeys_supported())
    }
    #[cfg(windows)]
    pub fn remote_background_hotkey_request(&self,action:crate::core_ipc::CoreBackgroundHotkeyAction)->anyhow::Result<Option<crate::core_ipc::CoreBackgroundHotkeyRequest>> {
        self.remote.as_ref().filter(|remote|remote.background_hotkeys_supported()).map(|remote|remote.background_hotkey_request(action)).transpose()
    }
    pub fn remote_spectrum_profile(&self) -> Option<std::path::PathBuf> {
        self.remote.as_ref().map(|v|v.profile().to_owned())
    }

    /// 频谱抽头的消费端，频谱分析器启动时取走一次。
    pub fn take_spectrum_tap(&mut self) -> Option<SpectrumTapConsumer> {
        self.spectrum_tap.take()
    }

    /// 即发即忘地送往播放线程。无界通道发送只在接收端已消失（播放线程早已
    /// 拆除）时才失败。
    ///
    /// 失败时必须让人知道：播放线程是裸 `std::thread`，全仓没有 `catch_unwind`
    /// 边界（audit-2026-10-22 P2-4），一次 panic 之后线程就没了，而命令发送
    /// 失败此前的处理是 `let _ =` 静默丢弃——UI 停在最后一帧状态，之后每次点
    /// 播放/暂停/上一首/下一首/音量都毫无反应，用户只能重启应用。
    /// 现在至少把"播放已停止工作"变成一个用户可见的状态。
    ///
    /// toast 只发一次：用户连点十次播放，不该弹十条同样的提示；第一次之后
    /// 只留日志。
    fn send(&self, command: PlaybackCommand) {
        if let Some(remote) = &self.remote {
            if !remote.submit(command) {
                emit_toast(Toast::warning(tr!("LF_CORE_CONNECTION_UNAVAILABLE",
                    "The independent playback core is not connected.")));
            }
            return;
        }
        if self.cmd_tx.send(command).is_err() {
            if !PLAYBACK_GONE.swap(true, Ordering::Relaxed) {
                tracing::error!("playback thread is gone; playback commands are being dropped");
                emit_toast(Toast::error(tr!(
                    "PLAYBACK_THREAD_GONE",
                    "Playback has stopped responding. Please restart the app."
                )));
            } else {
                tracing::debug!("playback command dropped: thread already gone");
            }
        }
    }

    pub fn set_playback_mode(&self, mode: PlaybackMode) {
        self.send(PlaybackCommand::SetPlaybackMode(mode));
    }
    pub fn cycle_playback_mode(&self) {
        self.send(PlaybackCommand::CyclePlaybackMode);
    }
    pub fn toggle_endless(&self) {
        self.send(PlaybackCommand::ToggleEndless);
    }
    pub fn endless_candidate(&self, ticket: u64, item: Option<QueueItemData>) {
        self.send(PlaybackCommand::EndlessCandidate { ticket, item });
    }
    #[cfg(feature = "online_sources")]
    pub fn source_authorization_changed(&self) {
        self.send(PlaybackCommand::SourceAuthorizationChanged);
    }
    pub fn play(&self) {
        self.send(PlaybackCommand::Play);
    }

    pub fn toggle_play_pause(&self) {
        self.send(PlaybackCommand::TogglePlayPause);
    }

    pub fn pause(&self) {
        self.send(PlaybackCommand::Pause);
    }

    pub fn activate_track(&self, item: QueueItemData, replacement: Option<Vec<QueueItemData>>) {
        self.send(PlaybackCommand::ActivateTrack { item, replacement });
    }

    pub fn queue(&self, item: QueueItemData) {
        self.send(PlaybackCommand::Queue(item));
    }

    pub fn queue_list(&self, items: Vec<QueueItemData>) {
        self.send(PlaybackCommand::QueueList(items));
    }

    pub fn insert_at(&self, item: QueueItemData, position: usize) {
        self.send(PlaybackCommand::InsertAt { item, position });
    }

    pub fn insert_list_at(&self, items: Vec<QueueItemData>, position: usize) {
        self.send(PlaybackCommand::InsertListAt { items, position });
    }

    pub fn next(&self) {
        self.send(PlaybackCommand::Next);
    }

    pub fn previous(&self) {
        self.send(PlaybackCommand::Previous);
    }

    pub fn clear_queue(&self) {
        self.send(PlaybackCommand::ClearQueue);
    }

    pub fn jump(&self, index: usize) {
        self.send(PlaybackCommand::Jump(index));
    }

    pub fn restore_session(&self, index: usize, offset: Option<(u64, u64)>, autoplay: bool) {
        self.send(PlaybackCommand::RestoreSession { index, offset, autoplay });
    }

    pub fn seek(&self, position: f64) {
        self.seek_revision.fetch_add(1, Ordering::Relaxed);
        self.send(PlaybackCommand::Seek(position));
    }

    /// UI observers resynchronize their presentation clock on the next actual
    /// decoder event following an explicit seek, even if the jump is <650ms.
    pub fn seek_revision(&self) -> u64 { self.seek_revision.load(Ordering::Relaxed) }

    pub fn set_volume(&self, volume: f64) {
        self.send(PlaybackCommand::SetVolume(volume));
    }

    pub fn adjust_volume(&self, delta: f64) {
        if delta.is_finite() && (-1.0..=1.0).contains(&delta) {
            self.send(PlaybackCommand::AdjustVolume(delta));
        }
    }

    pub fn replace_queue(&self, items: Vec<QueueItemData>) {
        self.send(PlaybackCommand::ReplaceQueue(items));
    }

    pub fn replace_queue_with_index(&self, items: Vec<QueueItemData>, idx: usize) {
        self.send(PlaybackCommand::ReplaceQueueWithIndex(items, idx));
    }

    pub fn toggle_stop_after_current(&self) {
        self.send(PlaybackCommand::StopAfterCurrent);
    }

    pub fn toggle_shuffle(&self) {
        self.send(PlaybackCommand::ToggleShuffle);
    }

    pub fn set_repeat(&self, state: RepeatState) {
        self.send(PlaybackCommand::SetRepeat(state));
    }

    pub fn remove_item(&self, idx: usize) {
        self.send(PlaybackCommand::RemoveItem(idx));
    }

    pub fn remove_items(&self, indices: Vec<usize>) {
        self.send(PlaybackCommand::RemoveItems(indices));
    }

    pub fn move_item(&self, from: usize, to: usize) {
        self.send(PlaybackCommand::MoveItem { from, to });
    }

    pub fn move_items(&self, indices: Vec<usize>, to: usize) {
        self.send(PlaybackCommand::MoveItems { indices, to });
    }

    pub fn undo(&self) {
        self.send(PlaybackCommand::Undo);
    }

    pub fn update_settings(&self, settings: PlaybackSettings) {
        self.send(PlaybackCommand::SettingsChanged(settings));
    }

    pub fn set_equalizer(&self, settings: EqualizerSettings) {
        self.send(PlaybackCommand::SetEqualizer(settings));
    }

    pub fn set_spatial_audio(&self, settings: SpatialAudioSettings) {
        self.send(PlaybackCommand::SetSpatialAudio(settings));
    }

    /// Capture a thread-safe coordinator for releasing & resuming an open local
    /// media file around atomic tag replacement off the GPUI main thread.
    pub fn local_edit_handoff(&self) -> LocalEditHandoff {
        match &self.remote {
            Some(remote) => match remote.local_edit_handoff() {
                Ok(handoff) => LocalEditHandoff {
                    inner: LocalEditHandoffInner::Remote(handoff),
                },
                Err(err) => LocalEditHandoff {
                    inner: LocalEditHandoffInner::RemoteError(err.to_string()),
                },
            },
            None => LocalEditHandoff {
                inner: LocalEditHandoffInner::InProcess(self.cmd_tx.clone()),
            },
        }
    }

    pub fn release_local_media_for_edit(&self, path: PathBuf) -> anyhow::Result<LocalEditReleaseToken> {
        self.local_edit_handoff().release_local_media_for_edit(path)
    }

    pub fn resume_local_media_after_edit(
        &self,
        path: PathBuf,
        expected_uid: Option<u64>,
        position_ms: u64,
        paused: bool,
    ) -> anyhow::Result<()> {
        self.local_edit_handoff()
            .resume_local_media_after_edit(path, expected_uid, position_ms, paused)
    }

    pub fn set_position_broadcast_active(&self, active: bool) {
        self.send(PlaybackCommand::SetPositionBroadcastActive(active));
    }

    pub fn get_sender(&self) -> UnboundedSender<PlaybackCommand> {
        self.cmd_tx.clone()
    }

    /// 把事件通道的接收端交给 UI 侧广播循环（`ui::playback_bridge::start_broadcast`）：
    /// 它把播放事件镜像进 UI models，并驱动图集瓦片的回收排空。接收端已被
    /// 取走时返回 `None`：该循环必须只跑一次，所以那种情况下 bridge 会 panic
    /// （与原 `PlaybackInterface::start_broadcast` 同一契约）。
    pub fn take_events_rx(&mut self) -> Option<UnboundedReceiver<PlaybackEvent>> {
        self.events_rx.take()
    }
}

/// 用给定条目替换当前队列。
pub fn replace_queue(items: Vec<QueueItemData>, app: &mut App) {
    let playback_interface = app.global::<PlaybackInterface>();
    playback_interface.replace_queue(items);
}
