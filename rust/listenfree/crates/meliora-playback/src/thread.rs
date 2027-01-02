pub(crate) mod audio_engine;
mod device_controller;
#[cfg(feature = "online_sources")]
mod foreground_open;
mod media_controller;
mod smart_transition;
mod prepared_head;
mod queue_manager;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    thread::sleep,
    time::{Duration, Instant},
};

use tokio::sync::{
    mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    watch,
};
use tracing::{debug, error, info, warn};

use crate::{
    dsp::spectrum::spectrum_tap, events::RepeatState, session_storage::PlaybackSessionData,
};
use meliora_core::media::errors::PlaybackStartError;
#[cfg(feature = "online_sources")]
use meliora_core::media::metadata::Metadata;
use meliora_settings::{
    equalizer::EqualizerSettings,
    playback::{PlaybackMode, PlaybackSettings},
    replaygain::{ReplayGainAutoHint, ReplayGainMode, calculate_gain},
    spatial::SpatialAudioSettings,
};

#[cfg(feature = "online_sources")]
use super::queue::PersistedDisplay;
use super::{
    events::{LocalEditReleaseToken, PlaybackCommand, PlaybackEvent},
    interface::PlaybackInterface,
    queue::QueueItemData,
};

use audio_engine::{AudioEngine, EngineCycleResult, EngineState, OnlineRefresh, PrepareReport};
use queue_manager::{
    DequeueManyResult, DequeueResult, InsertResult, JumpResult, MoveResult, QueueManager,
    QueueNavigationResult, ReplaceResult, Reshuffled, ShuffleResult, UndoResult,
};

// 对位置广播节流，避免占用过多 CPU，应用未获得焦点时尤其如此
const ACTIVE_POSITION_BROADCAST_INTERVAL_MS: u64 = 33;
const BACKGROUND_POSITION_BROADCAST_INTERVAL_MS: u64 = 250;

/// 播放中连续多少个无进展周期之后跳过当前曲目。
const MAX_NO_PROGRESS_CYCLES: u32 = 50;
// PortableSession::fail: 600ms before another attempt; stop at five.
const ERROR_SKIP_DELAY: Duration = Duration::from_millis(600);
const MAX_CONSECUTIVE_FAILURES: u8 = 5;

/// 设备重建退避窗内的轮询间隔：窗口 2-15 s，100 ms 轮询 = 每窗 20-150 次
/// 重试探询，设备恢复后额外延迟 ≤100 ms（音频已死秒级，无感）。
const DEVICE_BACKOFF_POLL_INTERVAL_MS: u64 = 100;

/// 播放循环内在线 URL 刷新的上限：覆盖 LX SourceHost 冷启动 + HTTPS 解析
/// 与 Bilibili 签名请求，同时给 IPC 留出安全边际，避免无响应 API 拖死循环。
/// 只由 `build_refresh_hook` 消费（online_sources 门控）。
#[cfg(feature = "online_sources")]
const STREAM_REFRESH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(24);

/// Cancel the in-flight provider/child future as soon as an online selection
/// is superseded. The ordinary timeout remains unchanged; a committed
/// decoder retains its refresh closure without a cancelled flag.
#[cfg(feature = "online_sources")]
async fn refresh_with_cancel<F: std::future::Future>(
    future: F,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<F::Output, ()> {
    use std::sync::atomic::Ordering;
    let bounded = tokio::time::timeout(STREAM_REFRESH_TIMEOUT, future);
    let Some(cancel) = cancel else { return bounded.await.map_err(|_| ()); };
    if cancel.load(Ordering::Acquire) { return Err(()); }
    tokio::select! {
        biased;
        _ = async {
            while !cancel.load(Ordering::Acquire) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        } => Err(()),
        result = bounded => result.map_err(|_| ()),
    }
}

/// 无进展周期之后的休眠：从 2 ms 指数增长到 50 ms，让持续错误不至于占死一个核。
fn no_progress_backoff(cycles: u32) -> std::time::Duration {
    let shift = cycles.saturating_sub(1).min(5);
    let ms = (2_u64 << shift).min(50);
    std::time::Duration::from_millis(ms)
}

/// 当前曲目结束前多早就在后台预打开下一曲的媒体流（无缝切歌前进）。这段提前量
/// 覆盖最慢的在线打开（签名 URL 刷新 + 连接 + 探测）。
const PREPARE_LEAD_MS: u64 = 15_000;

/// 开播稳定延时：当前曲目稳定播放超过此阈值后，提前为本地下一曲布防预取（秒播引擎），
/// 兼顾防抖（快速连跳时不触发无谓预取）与任意时刻切歌的瞬时响应。
const STABLE_PREPARE_DELAY_MS: u64 = 3_000;

/// 在线下一曲的预解析提前窗（毫秒）：仅在当前曲目临近尾声（剩余 <= 25s，
/// 或短曲已播 >= 75%）且处于播放态时才启动在线下一曲预解析，避免刚起播 3s
/// 就为下一首在线曲目拉起 LPAC 并下载 6 MiB 后闲置过期。
const ONLINE_PREPARE_LEAD_MS: u64 = 25_000;

fn is_online_prepare_path(path: &Path) -> bool {
    if meliora_core::media::is_http_path(path) {
        return true;
    }
    #[cfg(feature = "online_sources")]
    if meliora_core::online_sources::is_reserved_queue_path(path) {
        return true;
    }
    false
}

fn online_prepare_window_open(state: PlaybackState, position_ms: u64, duration_ms: u64) -> bool {
    if state != PlaybackState::Playing || position_ms == u64::MAX || duration_ms == 0 {
        return false;
    }
    if duration_ms <= ONLINE_PREPARE_LEAD_MS {
        position_ms.saturating_mul(4) >= duration_ms.saturating_mul(3)
    } else {
        duration_ms.saturating_sub(position_ms) <= ONLINE_PREPARE_LEAD_MS
    }
}

/// 队列条目的路径是否指向可播放的东西：仍存在的本地文件，或（启用酷狗 feature 时）
/// 一个 HTTP(S) 流 URL。
fn path_playable(path: &Path) -> bool {
    #[cfg(feature = "online_sources")]
    if meliora_core::media::is_http_path(path) {
        return true;
    }

    path.exists()
}

fn same_local_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    let ca = std::fs::canonicalize(a).unwrap_or_else(|_| a.to_path_buf());
    let cb = std::fs::canonicalize(b).unwrap_or_else(|_| b.to_path_buf());
    #[cfg(windows)]
    {
        ca.to_string_lossy().to_lowercase() == cb.to_string_lossy().to_lowercase()
    }
    #[cfg(not(windows))]
    {
        ca == cb
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize,serde::Deserialize)]
pub enum PlaybackState {
    Stopped,
    Playing,
    Paused,
}

impl From<EngineState> for PlaybackState {
    fn from(state: EngineState) -> Self {
        match state {
            EngineState::Idle => PlaybackState::Stopped,
            EngineState::Playing => PlaybackState::Playing,
            EngineState::Paused => PlaybackState::Paused,
        }
    }
}

/// 播放线程通过协调音频引擎与队列管理器来编排音频播放。
#[derive(Default)]
struct EndlessState {
    ticket: u64,
    requested: bool,
    exhausted: bool,
    candidate: Option<QueueItemData>,
    waiting_next: bool,
}
impl EndlessState {
    fn invalidate(&mut self) {
        self.ticket = self.ticket.wrapping_add(1);
        self.requested = false;
        self.exhausted = false;
        self.candidate = None;
        self.waiting_next = false;
    }
}

/// The original waits at most 2.5 seconds for a manually selected decoder
/// while the current track stays audible. No cursor moves until commit.
const MANUAL_MIX_WAIT:Duration=Duration::from_millis(2500);
struct PendingManualMix {
    previous:bool,
    from_uid:u64,
    target_uid:u64,
    queue_revision:u64,
    path:PathBuf,
    deadline:Instant,
    armed:bool,
}

pub struct PlaybackThread {
    /// 播放设置，线程启动时接收。
    playback_settings: PlaybackSettings,
    commands_rx: UnboundedReceiver<PlaybackCommand>,
    events_tx: UnboundedSender<PlaybackEvent>,
    /// 当前曲目最近一次的时间戳（毫秒），用于判断位置自上次更新后是否变化。
    last_timestamp: u64,
    last_mixing: bool,
    manual_mix:Option<PendingManualMix>,
    #[cfg(feature = "online_sources")]
    pending_online_open: Option<foreground_open::PendingOnlineOpen>,
    #[cfg(feature = "online_sources")]
    online_open_workers: Arc<std::sync::atomic::AtomicUsize>,
    /// 已经发给 UI 与元数据广播服务的最近时间戳。
    last_broadcast_timestamp: u64,
    /// 位置更新是否应当按满频率发出。
    position_broadcast_active: bool,
    core_history: Option<crate::history::CoreRecorder>,
    core_power: Option<crate::idle_power::CorePowerControl>,
    engine: AudioEngine,
    queue: QueueManager,
    /// 启动时要应用的音量（从持久化设置恢复）。
    initial_volume: f64,
    core_revision:u64,
    core_volume:f64,
    /// ReplayGain 自动模式当前的取向提示。
    rg_auto_hint: ReplayGainAutoHint,
    /// 上次元数据更新缓存下来的曲目增益。
    last_track_gain: Option<f64>,
    /// 上次元数据更新缓存下来的专辑增益。
    last_album_gain: Option<f64>,
    /// 缓存的曲目/专辑样本峰值，用于防削波的增益封顶。
    last_track_peak: Option<f64>,
    last_album_peak: Option<f64>,
    /// 已知时当前曲目的时长（毫秒），驱动无缝切歌预备。
    duration_ms: Option<u64>,
    stop_after_current: bool,
    endless: EndlessState,
    /// 播放中连续的无进展周期数；驱动退避与跳过。
    no_progress_cycles: u32,
    consecutive_failures: u8,
    error_skip_at: Option<Instant>,
    error_waiting_endless: bool,
    /// 空闲等待挂起期间从通道取出的命令，交给下一次 `command_intake`，
    /// 因此唤醒它的那条命令绝不会丢。
    pending_command: Option<PlaybackCommand>,
    /// 命令批次的复用缓冲：稳态与命令密集期都不再每周期新建两个 Vec。
    command_batch: Vec<PlaybackCommand>,
    /// 启动后的首个在线打开是否要先刷新 URL：线程构造时置位（恢复出来的会话
    /// 里当前曲目是 HTTP 直链——签名 URL 跨进程必然过期）。见
    /// [`Self::open_with_resampler`] 的先行刷新分支。
    #[cfg(feature = "online_sources")]
    initial_online_open: bool,
    #[cfg(feature = "online_sources")]
    last_source_check: Instant,
    /// `restore_session(..., autoplay=false)` 恢复的在线曲目逻辑路径：
    /// 引擎保持 Stopped 不主动联网，但向快照保留 `current_path` 供 GUI / 重连核心显示。
    #[cfg(feature = "online_sources")]
    restored_online_path: Option<PathBuf>,
}

/// 就地折叠连续 Next / Seek，只保留每串最后一个。用 swap 搬运，
/// 不分配、不需要 Clone；容量由调用方的复用缓冲提供。
fn collapse_commands(batch: &mut Vec<PlaybackCommand>) {
    let mut write = 0usize;
    for read in 0..batch.len() {
        let repeats_last = write > 0
            && matches!(
                (&batch[read], &batch[write - 1]),
                (PlaybackCommand::Next, PlaybackCommand::Next)
                    | (PlaybackCommand::Seek(_), PlaybackCommand::Seek(_))
            );
        if repeats_last {
            batch.swap(write - 1, read);
        } else {
            if write != read {
                batch.swap(write, read);
            }
            write += 1;
        }
    }
    batch.truncate(write);
}

/// 引擎元数据 name/artist 双空时，用当前队列条目的持久化展示名回填。
///
/// 在线流的容器可能没有内嵌 tag（kugou 端点变形容错把缺失字段放行为空），
/// 此时托盘 tooltip 与 SMTC 会整曲显示应用名——2026-11-29 日志实证：一次
/// 换曲后 297s 无正确标题（`tray tooltip refresh text_len=7`）。队列条目的
/// 展示名是 kugou API 入队时解析的，可信。只填空字段：容器 tag 有任一
/// 真实字段时保持原样（部分 tag 缺艺术家由 UI 展示逻辑兜底，不用队列名猜）。
#[cfg(feature = "online_sources")]
fn backfill_stream_display(meta: &mut Metadata, display: Option<PersistedDisplay>) {
    let blank = |s: &Option<String>| s.as_deref().is_none_or(|v| v.trim().is_empty());
    if !blank(&meta.name) || !blank(&meta.artist) {
        return;
    }
    if let Some((name, artist, _, _)) = display {
        if blank(&meta.name) && !blank(&name) {
            meta.name = name;
        }
        if blank(&meta.artist) && !blank(&artist) {
            meta.artist = artist;
        }
    }
}

/// An explicitly resolved LX track has authoritative source display metadata.
/// Embedded CDN tags may name a different recording or generic file. Keep the
/// source display stable across URL replacement; retain actual decoder/audio
/// metadata, and use embedded values only for missing source fields.
#[cfg(feature = "online_sources")]
fn prefer_lx_stream_display(
    meta: &mut Metadata,
    display: Option<PersistedDisplay>,
    album: Option<String>,
) {
    let present = |v: &String| !v.trim().is_empty();
    if let Some((name, artist, _, _)) = display {
        if let Some(name) = name.filter(present) {
            meta.name = Some(name);
        }
        if let Some(artist) = artist.filter(present) {
            meta.artists.clear();
            meta.artists.push(artist.clone());
            meta.artist = Some(artist);
        }
    }
    if let Some(album) = album.filter(present) {
        meta.album = Some(album);
    }
}

#[cfg(test)]
mod collapse_bench {
    use super::*;
    use meliora_test_support::alloc_guard::count_allocations;

    fn template() -> Vec<PlaybackCommand> {
        let mut commands = Vec::new();
        for i in 0..8 {
            commands.push(PlaybackCommand::Play);
            commands.push(PlaybackCommand::Next);
            commands.push(PlaybackCommand::Next);
            commands.push(PlaybackCommand::Seek(i as f64));
            commands.push(PlaybackCommand::Seek(i as f64 + 0.5));
            commands.push(PlaybackCommand::Pause);
        }
        commands
    }

    /// 优化前的形状：每周期新建两个 Vec。
    fn legacy(commands: Vec<PlaybackCommand>) -> Vec<PlaybackCommand> {
        let mut collapsed = Vec::with_capacity(commands.len());
        for command in commands {
            let repeats_last = matches!(
                (&command, collapsed.last()),
                (PlaybackCommand::Next, Some(PlaybackCommand::Next))
                    | (PlaybackCommand::Seek(_), Some(PlaybackCommand::Seek(_)))
            );
            if repeats_last {
                *collapsed.last_mut().expect("matched collapsed.last()") = command;
            } else {
                collapsed.push(command);
            }
        }
        collapsed
    }

    #[test]
    fn in_place_folding_is_allocation_free_and_equivalent() {
        let source = template();
        let expected = legacy(source.clone());

        let mut batch = Vec::with_capacity(256);
        let ((), reuse_allocations) = count_allocations(|| {
            for _ in 0..2 {
                batch.clear();
                batch.extend_from_slice(&source);
                collapse_commands(&mut batch);
                std::hint::black_box(&batch);
            }
        });
        let (_, legacy_allocations) = count_allocations(|| {
            for _ in 0..2 {
                std::hint::black_box(legacy(source.clone()));
            }
        });

        eprintln!(
            "command folding allocations/2 batches: reuse={reuse_allocations} legacy={legacy_allocations}"
        );
        assert_eq!(reuse_allocations, 0, "复用缓冲的折叠必须零分配");
        assert!(legacy_allocations >= 4, "旧形状每批至少两个 Vec");
        assert_eq!(batch, expected, "折叠语义必须与旧实现逐项一致");
    }
}

impl PlaybackThread {
    /// 创建新的播放接口并启动播放线程。
    pub fn start(
        queue: Arc<RwLock<Arc<Vec<QueueItemData>>>>,
        playback_settings: PlaybackSettings,
        last_volume: f64,
        session: PlaybackSessionData,
        storage_tx: watch::Sender<PlaybackSessionData>,
    ) -> PlaybackInterface {
        Self::start_with_services(queue, playback_settings, last_volume, session, storage_tx, None, None)
    }

    pub(crate) fn start_with_services(
        queue: Arc<RwLock<Arc<Vec<QueueItemData>>>>,
        playback_settings: PlaybackSettings,
        last_volume: f64,
        session: PlaybackSessionData,
        storage_tx: watch::Sender<PlaybackSessionData>,
        core_history: Option<crate::history::CoreRecorder>,
        core_power: Option<crate::idle_power::CorePowerControl>,
    ) -> PlaybackInterface {
        let (commands_tx, commands_rx) = unbounded_channel();
        let (events_tx, events_rx) = unbounded_channel();
        let engine_events_tx = events_tx.clone();
        let (tap, tap_consumer) = spectrum_tap();

        std::thread::Builder::new()
            .name("playback".to_string())
            .spawn(move || {
                // 解码泵的 MMCSS 登记（"Playback" 任务类）：CPU 竞争场景
                // 下保住环形缓冲的生产者——2026-10-04 的 696 次 underrun
                // 就是泵线程被后台构建饿穿（见 devices::mmcss 模块文档）。
                // 守卫绑定线程闭包：泵线程与进程同寿，Drop 实际不会发生。
                let _mmcss_registration = meliora_core::devices::mmcss::register_playback_thread();
                // 恢复出来的会话里当前曲目若是在线直链，其签名 URL 跨进程
                // 必然过期：首个打开前先刷新，省掉一轮注定 403 的陈旧打开
                // （见 open_with_resampler 的先行刷新分支）。
                #[cfg(feature = "online_sources")]
                let initial_online_open = {
                    let position = session.queue_position.unwrap_or(usize::MAX);
                    session
                        .queue
                        .get(position)
                        .is_some_and(|item| meliora_core::media::is_http_path(item.get_path()))
                };
                let queue_manager =
                    QueueManager::new(queue, playback_settings.clone(), session, storage_tx);

                let mut thread = PlaybackThread {
                    playback_settings,
                    commands_rx,
                    events_tx,
                    last_timestamp: u64::MAX,
                    last_mixing: false,
                    manual_mix:None,
                    #[cfg(feature = "online_sources")]
                    pending_online_open: None,
                    #[cfg(feature = "online_sources")]
                    online_open_workers: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
                    last_broadcast_timestamp: u64::MAX,
                    position_broadcast_active: true,
                    core_history,
                    core_power,
                    engine: AudioEngine::new(engine_events_tx, tap),
                    queue: queue_manager,
                    initial_volume: last_volume,
                    core_revision:1,
                    core_volume:last_volume,
                    rg_auto_hint: ReplayGainAutoHint::PreferTrack,
                    last_track_gain: None,
                    last_album_gain: None,
                    last_track_peak: None,
                    last_album_peak: None,
                    duration_ms: None,
                    stop_after_current: false,
                    endless: EndlessState::default(),
                    no_progress_cycles: 0,
                    consecutive_failures: 0,
                    error_skip_at: None,
                    error_waiting_endless: false,
                    pending_command: None,
                    command_batch: Vec::new(),
                    #[cfg(feature = "online_sources")]
                    initial_online_open,
                    #[cfg(feature = "online_sources")]
                    last_source_check: Instant::now(),
                    #[cfg(feature = "online_sources")]
                    restored_online_path: None,
                };

                thread.run();
            })
            .expect("unable to spawn thread");

        PlaybackInterface::new(commands_tx, events_rx, tap_consumer)
    }

    /// 初始化引擎并运行主循环。
    pub fn run(&mut self) {
        #[cfg(feature = "online_sources")]
        meliora_core::media::audio_cache::set_audio_cache_enabled(
            self.playback_settings.audio_cache_enabled,
        );
        // 初始化音频引擎（媒体提供者、设备提供者、初始流）
        self.engine.configure_initial_output(&self.playback_settings);
        if let Err(e) = self.engine.initialize() {
            error!("Failed to initialize audio engine: {:?}", e);
        }

        self.engine.set_equalizer(&self.playback_settings.equalizer);
        self.engine
            .set_spatial_audio(&self.playback_settings.spatial);

        self.set_volume(self.initial_volume);
        let mode = self.playback_settings.default_mode.unwrap_or_else(|| {
            if self.queue.shuffled() { PlaybackMode::Shuffle }
            else if self.queue.repeat_state() == RepeatState::RepeatingOne { PlaybackMode::LoopOne }
            else { PlaybackMode::LoopAll }
        });
        self.set_playback_mode(mode);

        loop {
            self.main_loop();
        }
    }

    /// 收取命令并运行音频播放循环。
    pub fn main_loop(&mut self) {
        #[cfg(feature = "online_sources")]
        if self.engine.has_restricted_media() && self.last_source_check.elapsed() >= std::time::Duration::from_secs(1) {
            self.check_source_authorization();
        }
        self.command_intake();
        #[cfg(feature = "online_sources")]
        self.service_online_open();
        self.service_error_skip(Instant::now());

        // 先把设备的延后工作收尾（例如异步暂停淡出），但不因此阻塞命令收取。
        self.engine.poll();

        // 收集已完成的无缝切歌预备（若有）：先回写刷新救回的路径，再校验预备
        // 落地时 next 是否仍指向它——预备在途期间 next 可能被导航/循环模式改写
        // （后者不发任何钩子事件），陈旧预备落地即弃（L-prepared 爪2）。
        if let Some(report) = self.engine.poll_prepared()
            && report.succeeded
        {
            self.handle_prepared_report(report);
        }
        self.service_manual_mix(Instant::now());

        if self.engine.state() == EngineState::Playing {
            if self.play_audio() {
                self.no_progress_cycles = 0;
                self.maybe_prepare_next();
            } else if self.engine.in_device_backoff() {
                // 设备重建退避窗内的无产出不是曲料的错：清零计数（抖动型故障
                // 不得向 50 周期跳曲累积——干净 consume 本就经上面的分支清零，
                // 二者一致），按退避节奏轮询而不是 2 ms 空转。真无料（媒体缺失/
                // 死流/EOF）不走此分支，跳曲语义不变。
                self.no_progress_cycles = 0;
                sleep(std::time::Duration::from_millis(
                    DEVICE_BACKOFF_POLL_INTERVAL_MS,
                ));
            } else {
                self.no_progress_cycles = self.no_progress_cycles.saturating_add(1);
                if self.no_progress_cycles >= MAX_NO_PROGRESS_CYCLES {
                    warn!(
                        "engine made no progress for {} cycles; skipping track",
                        self.no_progress_cycles
                    );
                    self.no_progress_cycles = 0;
                    self.fail_track(false, true);
                } else {
                    // 我们没有阻塞等待设备，所以必须在这里休眠
                    sleep(no_progress_backoff(self.no_progress_cycles));
                }
            }
        } else {
            self.no_progress_cycles = 0;
        }

        // 冲刷防抖的队列会话快照：批量变更合并成每个防抖窗口一次全队列快照。
        self.queue.flush_pending_session();

        self.process_metadata_update();
        let mixing = self.engine.smart_mixing();
        if mixing != self.last_mixing {
            self.last_mixing = mixing;
            self.send_event(PlaybackEvent::MixingChanged(mixing));
        }

        // 没有播放时让线程挂起；放在会话冲刷之后，脏快照才不会被搁在挂起后面。
        // 旧的 10 ms 节奏只在 idle_wait 内、设备延后工作（暂停淡出截止）仍未完成时保留。
        if let Some(deadline) = self.error_skip_at {
            // Only during the original 600ms error transition, never while idle.
            sleep(deadline.saturating_duration_since(Instant::now()).min(Duration::from_millis(10)));
        } else if self.engine.state() != EngineState::Playing {
            self.idle_wait();
        }
    }

    /// 停止或暂停时让线程挂起，直到真的有活可干。阻塞在命令通道上，空闲的播放器
    /// 因此零次唤醒，而不是 100 Hz 空转；延后的暂停淡出（其 `poll` 截止尚未到）
    /// 仍沿用旧的 10 ms 节奏。唤醒它的命令会暂存给下一次 `command_intake`——
    /// 挂起发生在一轮 pass 的末尾，所以该命令在下一轮就被处理，零额外延迟。
    fn idle_wait(&mut self) {
        #[cfg(feature = "online_sources")]
        if self.pending_online_open.is_some() {
            sleep(Duration::from_millis(10));
            return;
        }
        if self.engine.has_deferred_work() {
            sleep(std::time::Duration::from_millis(10));
            return;
        }
        match self.commands_rx.blocking_recv() {
            Some(command) => self.pending_command = Some(command),
            // 发送端已全部丢弃（应用正在退出）：保持旧节奏直到进程退出，
            // 而不是在断开的通道上空转。
            None => sleep(std::time::Duration::from_millis(10)),
        }
    }

    /// 从命令通道读取进来的命令并处理。连续的 Next/Seek 串会先做折叠（见下文）。
    pub fn command_intake(&mut self) {
        let mut batch = std::mem::take(&mut self.command_batch);
        batch.clear();
        // 唤醒挂起 idle_wait 的那条命令排在批次最前，这样跨越唤醒的
        // Next/Seek 串照常折叠。
        if let Some(command) = self.pending_command.take() {
            batch.push(command);
        }
        while let Ok(command) = self.commands_rx.try_recv() {
            batch.push(command);
        }
        // 连续的 Next（快速连点）与 Seek（进度条拖动约 30 Hz 发出）只保留
        // 每串最后一个：每执行一次 Seek 都会重建音频流并重新锚定在线源。
        collapse_commands(&mut batch);

        for command in batch.drain(..) {
            let (command, core_reply)=match command {
                PlaybackCommand::CoreRequest(mut req)=>{
                    let guarded=req.expected_revision.is_none_or(|r|r==self.core_revision)
                        && req.expected_track.is_none_or(|uid|self.core_current_uid()==Some(uid));
                    let Some(inner)=req.command.take() else {
                        self.finish_core_request(req,guarded);continue;
                    };
                    if !guarded || matches!(&*inner,PlaybackCommand::CoreRequest(_)) || !self.core_command_valid(&inner) {
                        self.finish_core_request(req,false);continue;
                    }
                    (*inner,Some(req))
                }
                command=>(command,None)
            };
            #[cfg(feature = "online_sources")]
            if (matches!(&command, PlaybackCommand::Play | PlaybackCommand::Seek(_))
                || (matches!(&command, PlaybackCommand::TogglePlayPause) && self.state() != PlaybackState::Playing))
                && !self.check_source_authorization() {
                if let Some(req)=core_reply{self.finish_core_request(req,false);}
                continue;
            }
            if matches!(&command,
                PlaybackCommand::Play | PlaybackCommand::Pause | PlaybackCommand::TogglePlayPause | PlaybackCommand::Next |
                PlaybackCommand::Previous | PlaybackCommand::ClearQueue | PlaybackCommand::Jump(_) |
                PlaybackCommand::RestoreSession { .. } | PlaybackCommand::ActivateTrack { .. } |
                PlaybackCommand::ReplaceQueue(_) | PlaybackCommand::ReplaceQueueWithIndex(_, _) |
                PlaybackCommand::RemoveItem(_) | PlaybackCommand::RemoveItems(_) |
                PlaybackCommand::MoveItem { .. } | PlaybackCommand::MoveItems { .. } |
                PlaybackCommand::Undo | PlaybackCommand::Queue(_) | PlaybackCommand::QueueList(_) |
                PlaybackCommand::InsertAt { .. } | PlaybackCommand::InsertListAt { .. } |
                PlaybackCommand::Seek(_) | PlaybackCommand::SetPlaybackMode(_) |
                PlaybackCommand::CyclePlaybackMode | PlaybackCommand::ToggleEndless |
                PlaybackCommand::ToggleShuffle | PlaybackCommand::SetShuffle(_) |
                PlaybackCommand::SetRepeat(_) | PlaybackCommand::StopAfterCurrent |
                PlaybackCommand::ReleaseLocalMediaForEdit { .. } |
                PlaybackCommand::ResumeLocalMediaAfterEdit { .. }) {
                self.reset_error_sequence();
            }
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            if matches!(&command, PlaybackCommand::Stop) { self.reset_error_sequence(); }
            if self.manual_mix.is_some() && !matches!(&command,
                PlaybackCommand::Next|PlaybackCommand::Previous|
                PlaybackCommand::SetVolume(_)|PlaybackCommand::AdjustVolume(_)|
                PlaybackCommand::SetPositionBroadcastActive(_)|PlaybackCommand::SetEqualizer(_)|
                PlaybackCommand::SetSpatialAudio(_)) {
                self.cancel_manual_mix();
            }
            match command {
                PlaybackCommand::CoreRequest(_) => unreachable!("nested remote command rejected"),
                PlaybackCommand::ReconcileLocalDuplicates(redirects)=>self.reconcile_local_duplicates(&redirects),
                #[cfg(feature = "online_sources")]
                PlaybackCommand::SourceAuthorizationChanged => {
                    if self.check_source_authorization() { self.engine.invalidate_source_preparations(); }
                }
                PlaybackCommand::Play => self.play(),
                PlaybackCommand::Pause => self.pause(),
                PlaybackCommand::TogglePlayPause => self.toggle_play_pause(),
                PlaybackCommand::Queue(v) => self.queue_item(&v),
                PlaybackCommand::ActivateTrack { item, replacement } =>
                    self.activate_track(item, replacement),
                PlaybackCommand::QueueList(v) => self.queue_list(v),
                PlaybackCommand::InsertAt { item, position } => self.insert_at(&item, position),
                PlaybackCommand::InsertListAt { items, position } => {
                    self.insert_list_at(items, position)
                }
                PlaybackCommand::Next => self.next(true, false),
                PlaybackCommand::Previous => self.previous(),
                PlaybackCommand::ClearQueue => self.clear_queue(),
                PlaybackCommand::Jump(v) => self.jump(v),
                PlaybackCommand::RestoreSession { index, offset, autoplay } =>
                    self.restore_session(self.queue.current_position().unwrap_or(index), offset, autoplay),
                PlaybackCommand::Seek(v) => self.seek(v),
                PlaybackCommand::SetVolume(v) => self.set_volume(v),
                PlaybackCommand::AdjustVolume(delta) => {
                    if delta.is_finite() && (-1.0..=1.0).contains(&delta) {
                        let next = (self.core_volume + delta).clamp(0.0, 1.0);
                        if next != self.core_volume { self.set_volume(next); }
                    }
                },
                PlaybackCommand::ReplaceQueue(v) => self.replace_queue(v),
                #[cfg(any(target_os = "linux", target_os = "windows"))]
                PlaybackCommand::Stop => self.stop(),
                PlaybackCommand::ToggleShuffle => self.set_playback_mode(if self.current_mode() == PlaybackMode::Shuffle { PlaybackMode::LoopAll } else { PlaybackMode::Shuffle }),
                PlaybackCommand::SetShuffle(v) => {
                    if v { self.set_playback_mode(PlaybackMode::Shuffle); }
                    else if self.current_mode() == PlaybackMode::Shuffle { self.set_playback_mode(PlaybackMode::LoopAll); }
                },
                PlaybackCommand::SetRepeat(v) => self.set_playback_mode(match v { RepeatState::RepeatingOne => PlaybackMode::LoopOne, _ => PlaybackMode::LoopAll }),
                PlaybackCommand::SetPlaybackMode(mode) => self.set_playback_mode(mode),
                PlaybackCommand::CyclePlaybackMode => self.set_playback_mode(self.current_mode().cycle()),
                PlaybackCommand::ToggleEndless => self.set_playback_mode(self.current_mode().toggle_endless()),
                PlaybackCommand::EndlessCandidate { ticket, item } => self.receive_endless(ticket, item),
                PlaybackCommand::RemoveItem(idx) => self.remove(idx),
                PlaybackCommand::RemoveItems(indices) => self.remove_many(indices),
                PlaybackCommand::MoveItem { from, to } => self.move_item(from, to),
                PlaybackCommand::MoveItems { indices, to } => self.move_items(indices, to),
                PlaybackCommand::Undo => self.undo(),
                PlaybackCommand::SettingsChanged(settings) => self.settings_changed(settings),
                PlaybackCommand::SetEqualizer(settings) => self.set_equalizer(settings),
                PlaybackCommand::SetSpatialAudio(settings) => self.set_spatial_audio(settings),
                PlaybackCommand::ReleaseLocalMediaForEdit { path, reply } => {
                    let token = self.release_local_media_for_edit(&path);
                    reply.send(token);
                }
                PlaybackCommand::ResumeLocalMediaAfterEdit {
                    path,
                    expected_uid,
                    position_ms,
                    paused,
                } => self.resume_local_media_after_edit(&path, expected_uid, position_ms, paused),
                PlaybackCommand::SetPositionBroadcastActive(active) => {
                    self.set_position_broadcast_active(active)
                }
                PlaybackCommand::ReplaceQueueWithIndex(v, idx) => {
                    self.replace_queue_with_index(v, idx)
                }
                PlaybackCommand::StopAfterCurrent => self.set_playback_mode(if self.current_mode() == PlaybackMode::StopAfterCurrent { PlaybackMode::LoopAll } else { PlaybackMode::StopAfterCurrent }),
            }
            if let Some(req)=core_reply{self.finish_core_request(req,true);}
        }
        // drain 后容量仍在，归还给下一个周期继续复用。
        self.command_batch = batch;
    }

    fn reconcile_local_duplicates(&mut self,redirects:&[meliora_core::duplicate_identity::LocalRedirect]){
        if redirects.is_empty(){return;}
        let old_path=self.queue.current_path();let state=self.state();
        let position=self.engine.position_ms().unwrap_or(if self.last_timestamp==u64::MAX{0}else{self.last_timestamp});
        self.cancel_manual_mix();
        let count=self.queue.redirect_duplicates(redirects);
        let new_path=self.queue.current_path();
        if count>0{
            // No duplicate's speculative decoder should remain open when
            // the confirmed recycle operation follows this acknowledgment.
            self.engine.drop_prepared();
            if state!=PlaybackState::Stopped&&old_path!=new_path{
                // Original duplicate merge reopens the exact keeper and
                // resumes the actual former position/state. The old decoder
                // is released before we signal completion to the UI.
                self.engine.stop();
                if let Some(path)=new_path{
                    self.open_or_log(&path);
                    if self.state()==PlaybackState::Playing{
                        if position>0&&position!=u64::MAX{
                            let bounded=self.duration_ms.map_or(position,|duration|position.min(duration));
                            self.seek(bounded as f64/1000.);
                        }
                        if state==PlaybackState::Paused{self.pause();}
                    }
                }
            }
            self.refresh_rg_auto_hint();
            self.send_event(PlaybackEvent::QueueUpdated);
        }
    }

    fn release_local_media_for_edit(&mut self, path: &Path) -> LocalEditReleaseToken {
        self.cancel_manual_mix();
        let cooldown_path = self
            .queue
            .peek_next_path()
            .filter(|next| same_local_path(next, path))
            .unwrap_or_else(|| path.to_path_buf());
        self.engine.release_preparations_for_edit(&cooldown_path);

        let state = self.state();
        if state == PlaybackState::Stopped {
            return LocalEditReleaseToken::default();
        }
        let matches_current = self
            .engine
            .current_path()
            .is_some_and(|cur| same_local_path(cur, path))
            || self
                .queue
                .current_path()
                .is_some_and(|cur| same_local_path(&cur, path));
        if !matches_current {
            return LocalEditReleaseToken::default();
        }

        let expected_uid = self.core_current_uid();
        let position_ms = self.engine.position_ms().unwrap_or(
            if self.last_timestamp == u64::MAX {
                0
            } else {
                self.last_timestamp
            },
        );
        let paused = state == PlaybackState::Paused;
        self.stop();
        self.engine.release_preparations_for_edit(&cooldown_path);
        LocalEditReleaseToken {
            released_current: true,
            expected_uid,
            position_ms,
            paused,
        }
    }

    fn resume_local_media_after_edit(
        &mut self,
        path: &Path,
        expected_uid: Option<u64>,
        position_ms: u64,
        paused: bool,
    ) {
        if self.state() != PlaybackState::Stopped {
            return;
        }
        let Some(current_item) = self
            .queue
            .current_position()
            .and_then(|idx| self.queue.core_queue_snapshot().get(idx).cloned())
        else {
            return;
        };
        if !same_local_path(current_item.get_path(), path) {
            return;
        }
        if let Some(uid) = expected_uid
            && current_item.uid() != uid
        {
            return;
        }
        let open_path = current_item.get_path().clone();
        self.open_or_log(&open_path);
        if self.state() == PlaybackState::Playing {
            if paused {
                self.pause();
            }
            if position_ms > 0 && position_ms != u64::MAX {
                let bounded = self
                    .duration_ms
                    .map_or(position_ms, |duration| position_ms.min(duration));
                self.seek(bounded as f64 / 1000.0);
            }
        }
    }

    fn core_current_uid(&self)->Option<u64>{
        if self.state()==PlaybackState::Stopped{return None;}
        self.queue.core_queue_snapshot().get(self.queue.current_position()?).map(|item|item.uid())
    }
    fn core_command_valid(&self, command:&PlaybackCommand)->bool{
        let len=self.queue.len();
        match command{
            PlaybackCommand::Jump(idx)|PlaybackCommand::RemoveItem(idx)=>*idx<len,
            PlaybackCommand::RemoveItems(indices)=>!indices.is_empty() && indices.iter().all(|idx|*idx<len),
            PlaybackCommand::MoveItem{from,to}=>*from<len && *to<len,
            PlaybackCommand::MoveItems{indices,to}=>!indices.is_empty() && *to<len && indices.iter().all(|idx|*idx<len),
            PlaybackCommand::ReplaceQueueWithIndex(items,idx)=>*idx<items.len(),
            PlaybackCommand::Seek(pos)=>pos.is_finite() && *pos>=0.0 && self.state()!=PlaybackState::Stopped,
            PlaybackCommand::SetVolume(v)=>v.is_finite() && (0.0..=1.0).contains(v),
            PlaybackCommand::AdjustVolume(v)=>v.is_finite() && (-1.0..=1.0).contains(v),
            _=>true
        }
    }
    fn finish_core_request(&mut self, request:crate::core_control::CoreRequest,accepted:bool){
        self.queue.flush_pending_session();
        let playback_state=self.state();
        let position=self.queue.current_position();
        let queue=self.queue.core_queue_snapshot();
        let current_uid=if playback_state==PlaybackState::Stopped{None}else{position.and_then(|idx|queue.get(idx)).map(|item|item.uid())};
        // A local core snapshot is a cheap shared queue, not JSON or audio.
        // Serialization is performed later on the transport thread.
        let current_path=if current_uid.is_some(){
            position.and_then(|idx|queue.get(idx)).map(|item|item.get_path().clone())
        }else{
            #[cfg(feature = "online_sources")]
            {
                self.restored_online_path.as_ref().and_then(|restored| {
                    position
                        .and_then(|idx| queue.get(idx))
                        .map(|item| item.get_path())
                        .filter(|path| *path == restored)
                        .cloned()
                })
            }
            #[cfg(not(feature = "online_sources"))]
            { None }
        };
        request.finish(crate::core_control::CoreReply{
            accepted,queue_revision:self.core_revision,queue,position,current_uid,current_path,playback_state,
            position_ms:if playback_state==PlaybackState::Stopped{0}else{self.engine.position_ms().unwrap_or(0)},
            duration_ms:if playback_state==PlaybackState::Stopped{None}else{self.duration_ms},
            volume:self.core_volume,mode:self.current_mode(),mixing:self.engine.smart_mixing(),
        });
    }

    #[cfg(feature = "online_sources")]
    fn check_source_authorization(&mut self) -> bool {
        if !self.engine.has_restricted_media() { return true; }
        self.last_source_check = Instant::now();
        if self.engine.authorization_valid() { return true; }
        self.manual_mix=None;
        self.engine.discard_revoked_media();
        self.fail_track(false, false);
        false
    }

    /// 取当前播放状态。
    fn state(&self) -> PlaybackState {
        // Playing is the user's transport intent while a selection is opening.
        // The engine remains Idle, and no PCM/position progress is fabricated.
        #[cfg(feature = "online_sources")]
        if self.pending_online_open.is_some() { return PlaybackState::Playing; }
        self.engine.state().into()
    }

    /// 暂停播放。
    pub fn pause(&mut self) {
        #[cfg(feature = "online_sources")]
        if self.pending_online_open.is_some() {
            // There is no decoder to pause yet. Cancel and keep the logical
            // selection so Play can retry it, never resume a stale worker.
            let selected = self.queue.current_path();
            self.stop();
            self.restored_online_path = selected;
            return;
        }
        self.cancel_manual_mix();
        if self.endless.waiting_next {
            self.invalidate_endless();
            if self.state() == PlaybackState::Stopped { self.stop(); return; }
        }
        if self.state() == PlaybackState::Paused {
            return;
        }

        if self.state() == PlaybackState::Playing {
            if let Err(e) = self.engine.pause() {
                warn!("Failed to pause: {:?}", e);
            }

            self.send_event(PlaybackEvent::StateChanged(PlaybackState::Paused));
            self.queue.set_session_playing(false);
        }
    }

    /// 恢复播放。若上次播放的曲目是队列末尾，则从头重启队列。
    pub fn play(&mut self) {
        #[cfg(feature = "online_sources")]
        if !self.check_source_authorization() { return; }
        if self.endless.waiting_next { self.invalidate_endless(); }
        let current_state = self.state();

        if current_state == PlaybackState::Playing {
            return;
        }

        if current_state == PlaybackState::Paused {
            if let Err(e) = self.engine.play() {
                error!("Failed to resume playback: {:?}", e);
                return;
            }

            self.send_event(PlaybackEvent::StateChanged(PlaybackState::Playing));
            self.queue.set_session_playing(true);
            return;
        }

        // Original PortableSession::play starts the current selection after
        // StopAfterCurrent/Stop, not the first item of an unrelated queue.
        let selected = if self.playback_settings.default_mode.is_some() {
            self.queue.current_position().zip(self.queue.current_path())
                .map(|(index,path)| (path,index))
        } else { None };
        if current_state == PlaybackState::Stopped
            && let Some((path, index)) = selected.or_else(|| self.queue.first_playable_path())
        {
            // 光标先于 open 归位（F2）：open 期间的流刷新钩子（identity/display/
            // URL 回写）经 queue.current_* 解析，须指向被打开的条目而不是旧光标
            // ——次序与 jump/next 一致。
            self.queue.set_position(index);
            self.drop_stale_prepared_after_navigation();
            self.open_or_log(&path);
            self.send_event(PlaybackEvent::QueuePositionChanged(index));
        }
    }

    /// 打开媒体文件并准备好播放。
    fn open(&mut self, path: &Path) -> Result<(), PlaybackStartError> {
        self.open_with_resampler(path, false)
    }

    /// 打开曲目用于播放；失败只记日志而不向上抛：即便这首打不开，
    /// 正在进行的那次队列操作也必须走完。
    fn open_or_log(&mut self, path: &Path) {
        self.open_or_log_resampled(path, false);
    }

    /// Queue navigation must not await a remote resolver on the command pump.
    /// Reuse genuinely ready gapless media; otherwise open opaque authorized
    /// online selections asynchronously, leaving local media behavior intact.
    #[cfg(feature = "online_sources")]
    fn defer_online_open(&mut self, path: &Path) -> bool {
        self.pending_online_open.take();
        if !meliora_core::online_sources::is_reserved_queue_path(path) {
            return false;
        }
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let Some(hook) = self.build_current_refresh_hook_with_cancel(false, Some(cancel.clone())) else {
            self.fail_open_error(&PlaybackStartError::MediaError("media access denied".into()));
            return true;
        };
        if self.engine.has_prepared_access(path, &hook.access) {
            return false;
        }
        let Some(uid) = self.current_queue_uid() else {
            self.fail_open_error(&PlaybackStartError::MediaError("media access denied".into()));
            return true;
        };
        self.start_online_open_with_cancel(uid, path, hook, cancel);
        true
    }

    #[cfg(feature = "online_sources")]
    fn current_queue_uid(&self) -> Option<u64> {
        self.queue.core_queue_snapshot().get(self.queue.current_position()?).map(|item| item.uid())
    }

    #[cfg(all(test, feature = "listenfree_source_smoke"))]
    fn start_online_open(&mut self, uid: u64, path: &Path, hook: OnlineRefresh) {
        self.start_online_open_with_cancel(uid, path, hook, Arc::new(std::sync::atomic::AtomicBool::new(false)));
    }

    #[cfg(feature = "online_sources")]
    fn start_online_open_with_cancel(&mut self, uid: u64, path: &Path, hook: OnlineRefresh, cancel: Arc<std::sync::atomic::AtomicBool>) {
        self.cancel_manual_mix();
        self.pending_online_open.take();
        self.engine.stop();
        self.engine.drop_prepared();
        self.restored_online_path = None;
        self.initial_online_open = false;
        self.last_track_gain = None;
        self.last_album_gain = None;
        self.last_track_peak = None;
        self.last_album_peak = None;
        self.duration_ms = None;
        self.last_timestamp = u64::MAX;
        self.last_broadcast_timestamp = u64::MAX;
        match foreground_open::PendingOnlineOpen::spawn(uid, path.to_path_buf(), hook, cancel, &self.online_open_workers) {
            Ok(pending) => {
                self.pending_online_open = Some(pending);
                self.send_event(PlaybackEvent::SongChanged(path.to_path_buf()));
                self.send_event(PlaybackEvent::DurationChanged(0));
                self.send_event(PlaybackEvent::PositionChanged(0));
                self.send_event(PlaybackEvent::StateChanged(PlaybackState::Playing));
                self.queue.set_session_playing(true);
            }
            Err(err) => self.fail_open_error(&err),
        }
    }

    #[cfg(feature = "online_sources")]
    fn service_online_open(&mut self) {
        let Some(pending) = self.pending_online_open.as_ref() else { return; };
        if self.current_queue_uid() != Some(pending.uid)
            || self.queue.current_path().as_ref() != Some(&pending.path)
        {
            self.stop();
            return;
        }
        if !pending.access.can_resolve_queue_marker() {
            self.fail_open_error(&PlaybackStartError::MediaError("media access denied".into()));
            return;
        }
        let Some(result) = pending.poll() else { return; };
        let mut pending = self.pending_online_open.take().expect("checked pending open");
        match result {
            Ok(prepared) => {
                // Recheck authority and identity at the last point before
                // the original attach fast path can take ownership.
                if !self.build_current_refresh_hook_with_notification(false)
                    .is_some_and(|hook| hook.access == prepared.access)
                    || !prepared.access.validate_path(&prepared.transport_path)
                {
                    self.fail_open_error(&PlaybackStartError::MediaError("media access denied".into()));
                    return;
                }
                self.engine.install_foreground_prepared(prepared);
                if let Err(err) = self.open_with_resampler_announced(&pending.path, false, true) {
                    self.fail_open_error(&err);
                    return;
                }
                pending.keep_refresh_alive();
                if let Some(seek) = pending.seek {
                    self.seek(seek);
                } else if let (Some((pos, saved)), Some(duration)) = (pending.restore_offset, self.duration_ms) {
                    if pos > 0 && pos < duration && duration.abs_diff(saved) <= 1000 {
                        self.seek(pos as f64 / 1000.0);
                    }
                }
            }
            Err(err) => {
                warn!(?err, "foreground online open failed");
                let denied = matches!(&err, PlaybackStartError::MediaError(msg) if msg == "media access denied");
                let reason = if denied { "音源授权已失效" } else { "当前歌曲无法解析或打开，请检查网络或切换音源" };
                let title = self.queue.current_display().and_then(|display| display.0);
                let message = title.filter(|s| !s.trim().is_empty())
                    .map(|s| format!("《{}》：{reason}", s.trim()))
                    .unwrap_or_else(|| reason.to_owned());
                meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::warning(message.into()));
                self.fail_open_error(&err);
            }
        }
    }

    fn open_or_log_resampled(&mut self, path: &Path, preserve_resampler: bool) {
        #[cfg(feature = "online_sources")]
        if self.defer_online_open(path) { return; }
        if let Err(err) = self.open_with_resampler(path, preserve_resampler) {
            error!(
                path = %meliora_core::media::redact_media_path(&path.to_string_lossy()),
                ?err,
                "Unable to open file: {err}"
            );
            self.fail_open_error(&err);
        }
    }

    /// 过期在线流 URL 的一次性重试：持久化的酷狗直链迟早会 403（签名 URL），
    /// 所以在跳过本曲之前，先用当前条目的提供者身份重新取一个全新 URL、
    /// 更新队列条目，并返回新路径。
    #[cfg(feature = "online_sources")]
    fn refresh_expired_online_url(&mut self) -> Option<PathBuf> {
        let identity = self.queue.current_online_identity().or_else(|| {
            // 歌单条目只持久化裸的流 URL，没有提供者身份。提供者的流注册表记得
            // 这些 URL 背后的曲目（酷狗在 URL 里嵌了 `mx{mixsongid}` 标记），
            // 于是编译期注册表能为重新取链还原出完整身份。
            let path = self.queue.current_path()?;
            meliora_core::online_sources::identify_path(&path).map(|m| m.identity)
        })?;
        // Authorized queue entries never persist or return a signed transport path.
        if matches!(
            identity,
            meliora_core::online_sources::OnlineIdentity::AuthorizedLx(_)
                | meliora_core::online_sources::OnlineIdentity::AuthorizedBili(_)
                | meliora_core::online_sources::OnlineIdentity::AuthorizedRadio(_)
        ) {
            return None;
        }
        let display = self
            .queue
            .current_display()
            .unwrap_or((None, None, None, None));
        let access=meliora_core::online_sources::media_access(&identity);
        let refresh = self.build_refresh_hook(identity, display, access, true);
        let path = refresh()?;
        self.queue.replace_current_path(path.clone());
        Some(path)
    }

    #[cfg(not(feature = "online_sources"))]
    fn refresh_expired_online_url(&mut self) -> Option<PathBuf> {
        None
    }

    /// 待打开曲目的流中刷新钩子：只在 HTTP 路径且提供者身份可解析时存在
    /// （队列条目持久化的身份，或流注册表兜底）。在打开时就装到 source 上，
    /// 过期的签名 URL 于是在填充线程自愈，而不是拖到触发致命跳过。
    #[cfg(feature = "online_sources")]
    fn build_current_refresh_hook(&self) -> Option<OnlineRefresh> {
        self.build_current_refresh_hook_with_notification(true)
    }

    #[cfg(feature = "online_sources")]
    fn build_current_refresh_hook_with_notification(&self, notify: bool) -> Option<OnlineRefresh> {
        self.build_current_refresh_hook_with_cancel(notify, None)
    }

    #[cfg(feature = "online_sources")]
    fn build_current_refresh_hook_with_cancel(&self, notify: bool, cancel: Option<Arc<std::sync::atomic::AtomicBool>>) -> Option<OnlineRefresh> {
        let path = self.queue.current_path()?;
        let identity = self.queue.current_online_identity().or_else(|| {
            if !meliora_core::media::is_http_path(&path) {
                return None;
            }
            meliora_core::online_sources::identify_path(&path).map(|m| m.identity)
        })?;
        let display = self
            .queue
            .current_display()
            .unwrap_or((None, None, None, None));
        let access=meliora_core::online_sources::media_access(&identity);
        Some(OnlineRefresh {
            retry:self.build_refresh_hook_with_cancel(identity,display,access.clone(),notify,cancel),
            access,
        })
    }

    #[cfg(not(feature = "online_sources"))]
    fn build_current_refresh_hook(&self) -> Option<OnlineRefresh> {
        None
    }

    /// 所有过期 URL 刷新点共用的内核——切换时的同步重试
    /// （[`Self::refresh_expired_online_url`]）、后台预备的 on-error 钩子，
    /// 以及装到每条已打开流上的流中刷新钩子（[`Self::build_current_refresh_hook`]、
    /// [`AudioEngine::prepare_next`]）——提供者调用、它的超时与音质设置因此
    /// 只存在于这一处。返回可共享的钩子：每次调用重新取一个新路径，
    /// 提供者再也给不出时返回 `None`。
    ///
    /// 钩子会阻塞在提供者刷新上，上界是 [`STREAM_REFRESH_TIMEOUT`]，只能跑在
    /// 允许阻塞的地方：播放线程（切换间隙本就听得见）或专用的 media-prepare /
    /// fill std 线程。它们都是普通线程，所以 `block_on` 只挂住该线程本身——
    /// 绝不可能占住 tokio worker 而饿到 runtime。
    #[cfg(feature = "online_sources")]
    fn build_refresh_hook(
        &self,
        identity: meliora_core::online_sources::OnlineIdentity,
        display: meliora_core::online_sources::OnlineDisplay,
        access:meliora_core::media::http_source::MediaAccess,
        notify_on_failure: bool,
    ) -> meliora_core::media::http_source::MediaUrlRefresh {
        self.build_refresh_hook_with_cancel(identity, display, access, notify_on_failure, None)
    }

    #[cfg(feature = "online_sources")]
    fn build_refresh_hook_with_cancel(
        &self,
        identity: meliora_core::online_sources::OnlineIdentity,
        display: meliora_core::online_sources::OnlineDisplay,
        access: meliora_core::media::http_source::MediaAccess,
        notify_on_failure: bool,
        cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    ) -> meliora_core::media::http_source::MediaUrlRefresh {
        // `as_str` 返回 `&'static str`，因此音质快照能直接随闭包带走，不必借用 `self`。
        #[cfg(feature = "kugou")]
        let kugou_quality = self.playback_settings.online_quality.as_str();
        let quality = meliora_core::online_sources::lx_resolver::LxQuality::from_setting_value(
            self.playback_settings.lx_streaming_quality.as_setting_value()
        );
        let attempted = std::sync::atomic::AtomicBool::new(false);
        Arc::new(move || {
            let is_retry = attempted.swap(true, std::sync::atomic::Ordering::AcqRel);
            if let meliora_core::online_sources::OnlineIdentity::AuthorizedRadio(track) = &identity {
                let resolved = meliora_core::RUNTIME.block_on(
                    refresh_with_cancel(track.resolve_stream_url(is_retry), cancel.as_deref())
                );
                if cancel.as_ref().is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) { return None; }
                let timed_out = resolved.is_err();
                let mut err_msg = None;
                let fresh = match resolved {
                    Ok(Ok(url)) => {
                        let path = PathBuf::from(url.as_str());
                        access.validate_path(&path).then_some(path)
                    }
                    Ok(Err(err)) => {
                        err_msg = Some(err);
                        None
                    }
                    Err(_) => None,
                };
                if fresh.is_none() {
                    warn!(
                        reason = if timed_out { "timeout" } else { err_msg.as_deref().unwrap_or("no-radio-url") },
                        "failed to resolve radio playback stream"
                    );
                    if notify_on_failure {
                        let reason = if timed_out {
                            "电台连接超时，请稍后重试"
                        } else {
                            "当前电台流不可用或暂时离线"
                        };
                        let label = display
                            .0
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        let message = match label {
                            Some(title) => format!("《{title}》：{reason}"),
                            None => reason.to_owned(),
                        };
                        meliora_core::toasts::emit_toast(
                            meliora_core::toasts::Toast::warning(message.into()),
                        );
                    }
                }
                return fresh;
            }
            if let meliora_core::online_sources::OnlineIdentity::AuthorizedBili(_) = &identity {
                let meliora_core::media::http_source::MediaAccess::Bilibili { broker } = &access
                else {
                    return None;
                };
                let resolved = meliora_core::RUNTIME.block_on(
                    refresh_with_cancel(broker.resolve(quality.into()), cancel.as_deref())
                );
                if cancel.as_ref().is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) { return None; }
                let timed_out = resolved.is_err();
                let fresh = resolved.ok().flatten();
                if fresh.is_none() {
                    warn!(
                        reason = if timed_out { "timeout" } else { "no-bili-url" },
                        "failed to resolve Bilibili playback stream"
                    );
                }
                return fresh;
            }
            if let meliora_core::online_sources::OnlineIdentity::AuthorizedLx(track) = &identity {
                let track = track.clone().with_quality(quality);
                if is_retry {
                    // A prior URL was rejected/expired by the CDN; bypass the in-memory URL cache.
                    meliora_core::online_sources::lx_resolver::invalidate_url_cache(&track);
                }
                let item = track.catalog_from_display(&display);
                let store = meliora_core::source_store::profile_store();
                let resolved = meliora_core::RUNTIME.block_on(
                    refresh_with_cancel(track.resolve(&store, &item), cancel.as_deref())
                );
                if cancel.as_ref().is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) { return None; }
                let timed_out = resolved.is_err();
                let mut err_kind = None;
                let fresh = match resolved {
                    Ok(Ok(resolved)) => {
                        let (path, resolved_access) = resolved.into_transport();
                        (resolved_access == access && access.validate_path(&path)).then_some(path)
                    }
                    Ok(Err(err)) => {
                        meliora_core::online_sources::lx_resolver::invalidate_url_cache(&track);
                        err_kind = Some(err);
                        warn!(?err, "failed to resolve LX playback stream");
                        None
                    }
                    Err(_) => {
                        meliora_core::online_sources::lx_resolver::invalidate_url_cache(&track);
                        None
                    }
                };
                if fresh.is_none() {
                    if timed_out {
                        warn!(
                            timeout = ?STREAM_REFRESH_TIMEOUT,
                            "timed out resolving LX playback stream"
                        );
                    }
                    if notify_on_failure {
                        use meliora_core::online_sources::lx_host::HostError;
                        let reason = if timed_out {
                            "音源解析超时，请检查网络或切换音源"
                        } else {
                            match err_kind {
                                Some(HostError::NetworkPolicy) => "音源授权已变更或目标地址受策略限制",
                                Some(HostError::Launch) => "音源宿主启动失败，请检查设置中的音源状态",
                                _ => "音源无法获取当前歌曲的播放链接（已尝试音质降级与换源）",
                            }
                        };
                        let label = display
                            .0
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        let message = match label {
                            Some(title) => format!("《{title}》：{reason}"),
                            None => reason.to_owned(),
                        };
                        meliora_core::toasts::emit_toast(
                            meliora_core::toasts::Toast::warning(message.into()),
                        );
                    }
                }
                return fresh;
            }
            let ctx = meliora_core::online_sources::RefreshContext {
                #[cfg(not(feature = "kugou"))]
                provider_lifetime: std::marker::PhantomData,
                #[cfg(feature = "kugou")]
                kugou_quality,
                display: display.clone(),
            };
            let refreshed = meliora_core::RUNTIME.block_on(
                refresh_with_cancel(meliora_core::online_sources::refresh_online_url(&identity, &ctx), cancel.as_deref())
            );
            if cancel.as_ref().is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) { return None; }
            // 归因旗标必须在 `.ok()` 消费前取：Result::ok 按值吃掉 self，之后再
            // is_err() 即 borrow-after-move——f9f4b2e6fc 提交时漏了这一步，
            // E0382，kugou 面自该提交起编译不过（R24 测试轮与 exe 都落在它之前
            // 的内容上，故未暴露；R25 中间 check 抓获）。
            let refreshed_timed_out = refreshed.is_err();
            // Validate before persisting a replacement path or passing it
            // to another open. The stream independently checks each GET/DNS.
            let fresh = refreshed
                .ok()
                .flatten()
                .map(PathBuf::from)
                .filter(|path| access.validate_path(path));
            if fresh.is_none() {
                // 两种 None 归因不同：Err(_) = 刷新调用在 STREAM_REFRESH_TIMEOUT 内
                // 超时；Ok(None) = 无 provider 认领 identity 或 provider 产不出
                // URL——启动竞态（登录态未就绪先开曲）正属后者。原 `.ok().flatten()`
                // 把两者合并成同一条 WARN，无法归因（R24 LOG-4 案件，2026-11-21）。
                let reason = if refreshed_timed_out {
                    "timeout"
                } else {
                    "no-provider-url"
                };
                warn!(
                    identity = ?identity,
                    title = ctx.display.0.as_deref().unwrap_or("?"),
                    reason,
                    "failed to refresh expired stream URL"
                );
            }
            fresh
        })
    }

    /// 用 `next_path` 的 on-error 钩子武装后台预备：只对能解析出提供者身份的
    /// HTTP 路径存在（队列条目持久化的身份，或流注册表兜底）。钩子所需的一切
    /// 在预备任务 spawn 之前捕获完毕；它跑在专用的 media-prepare std 线程上，
    /// 在那里阻塞等待提供者刷新不会拖住播放循环。
    #[cfg(feature = "online_sources")]
    fn build_prepare_refresh(&self, next_path: &Path) -> Option<OnlineRefresh> {
        let identity = self.queue.peek_next_online_identity().or_else(|| {
            // 与切换重试同一兜底：歌单条目只持久化裸流 URL，而各提供者的流
            // 注册表记得这些 URL 背后的曲目。
            if !meliora_core::media::is_http_path(next_path) {
                return None;
            }
            meliora_core::online_sources::identify_path(next_path).map(|m| m.identity)
        })?;
        let display = self
            .queue
            .peek_next_display()
            .unwrap_or((None, None, None, None));
        let access=meliora_core::online_sources::media_access(&identity);
        Some(OnlineRefresh {
            retry:self.build_refresh_hook(identity,display,access.clone(),false),
            access,
        })
    }

    #[cfg(feature="online_sources")]
    fn manual_prepare_refresh(&self,item:&QueueItemData)->Option<OnlineRefresh>{
        let identity=item.online_identity()?.clone();
        let display=item.persisted_display().unwrap_or((None,None,None,None));
        let access=meliora_core::online_sources::media_access(&identity);
        Some(OnlineRefresh{retry:self.build_refresh_hook(identity,display,access.clone(),false),access})
    }
    #[cfg(not(feature="online_sources"))]
    fn manual_prepare_refresh(&self,_item:&QueueItemData)->Option<OnlineRefresh>{None}

    /// 本地文件从不需要 URL 刷新；预备的行为与该钩子存在之前完全一致。
    #[cfg(not(feature = "online_sources"))]
    fn build_prepare_refresh(&self, _next_path: &Path) -> Option<OnlineRefresh> {
        None
    }

    fn open_with_resampler(
        &mut self,
        path: &Path,
        preserve_resampler: bool,
    ) -> Result<(), PlaybackStartError> {
        self.open_with_resampler_announced(path, preserve_resampler, false)
    }

    fn open_with_resampler_announced(
        &mut self,
        path: &Path,
        preserve_resampler: bool,
        already_announced: bool,
    ) -> Result<(), PlaybackStartError> {
        #[cfg(feature = "online_sources")]
        {
            self.restored_online_path = None;
        }
        self.cancel_manual_mix();
        // 启动恢复出来的在线曲目先行刷新：队列里的 HTTP 直链是跨进程持久化的
        // 签名 URL，必然已过期，直接打开只会吃一轮 403 再走下面的重试——
        // 实测那一轮白等 ~575ms，刷新 ~490ms，起播从 ~1.4s 才能开始。先刷新
        // 再打开，起播提前到 ~0.7s。只对启动后的首个在线打开生效；会话中途
        // 新取的 URL 不受影响。刷新失败就原样走下面的打开 + 重试逻辑，
        // 行为与没有这个分支时完全一致。
        #[cfg(feature = "online_sources")]
        let pre_refreshed = if std::mem::take(&mut self.initial_online_open)
            && meliora_core::media::is_http_path(path)
        {
            let refreshed = self.refresh_expired_online_url();
            if refreshed.is_some() {
                info!("restored online track: pre-refreshed expired stream URL before first open");
            }
            refreshed
        } else {
            None
        };
        #[cfg(not(feature = "online_sources"))]
        let pre_refreshed: Option<std::path::PathBuf> = None;
        let path = pre_refreshed.as_deref().unwrap_or(path);

        info!(
            "Opening track '{}'",
            meliora_core::media::redact_media_path(&path.to_string_lossy())
        );

        self.last_track_gain = None;
        self.last_album_gain = None;
        self.last_track_peak = None;
        self.last_album_peak = None;
        // 同步清掉旧曲时长：失败早退时若残留，maybe_prepare_next 会按旧曲的
        // 时间窗做无谓预备。成功路径在下方照旧赋新值。
        self.duration_ms = None;

        let (duration, open_path) = {
            // 为已打开的流装上流中 URL 刷新（过期的签名 URL 会在 fill 线程上自愈）；
            // 本地文件为 None。
            let refresh = self.build_current_refresh_hook();
            match self.engine.open(path, preserve_resampler, refresh) {
                Ok(duration) => (duration, path.to_path_buf()),
                Err(first_error) => {
                    // 持久化的在线直链带签名、会过期（403）。跳过之前先用该条目的
                    // 提供者身份重新取一个新 URL，并重试打开一次。
                    #[cfg(feature = "online_sources")]
                    if meliora_core::online_sources::is_reserved_queue_path(path) { return Err(first_error); }
                    let fresh_path = if meliora_core::media::is_http_path(path) {
                        self.refresh_expired_online_url()
                    } else {
                        None
                    };
                    let Some(fresh_path) = fresh_path else {
                        return Err(first_error);
                    };
                    info!("persisted stream URL expired; retrying with refreshed URL");
                    let refresh = self.build_current_refresh_hook();
                    let duration = self.engine.open(&fresh_path, preserve_resampler, refresh)?;
                    (duration, fresh_path)
                }
            }
        };

        // [mem] 探针：每次换曲都采样，让长会话的日志能看出已提交的 private 字节是
        // 逐曲持续爬升还是回落到稳定基线（真实的存活增长，而非工作集噪声）。
        let (private, working) = meliora_core::process_memory_mb();
        tracing::info!(path = %meliora_core::media::redact_media_path(&open_path.to_string_lossy()), private_mb = private, working_mb = working, "[mem] track open");

        // 单曲循环开启时启用循环点感知解码
        self.engine
            .set_looping(self.queue.repeat_state() == RepeatState::RepeatingOne);

        if !already_announced {
            self.send_event(PlaybackEvent::SongChanged(open_path));
        }

        #[cfg(feature = "online_sources")]
        let duration = {
            let allow_catalog_duration = match self.queue.current_online_identity() {
                Some(meliora_core::online_sources::OnlineIdentity::AuthorizedBili(_)) => true,
                Some(meliora_core::online_sources::OnlineIdentity::AuthorizedRadio(t)) => {
                    !t.is_live()
                }
                _ => false,
            };
            if duration.is_none_or(|v| v == 0) && allow_catalog_duration {
                // Fragmented MP4 init atoms or streaming podcasts may not report a
                // complete duration at probe time. Fall back to catalog duration.
                self.queue
                    .current_display()
                    .and_then(|d| d.2)
                    .and_then(|s| u64::try_from(s).ok())
                    .filter(|s| *s > 0)
                    .and_then(|s| s.checked_mul(1000))
                    .or(duration)
            } else {
                duration
            }
        };
        self.duration_ms = duration;
        self.send_event(PlaybackEvent::DurationChanged(duration.unwrap_or(0)));

        self.process_metadata_update();

        self.update_ts(true);

        self.send_event(PlaybackEvent::StateChanged(PlaybackState::Playing));
        self.queue.set_session_playing(true);

        Ok(())
    }

    /// 预打开下一曲的媒体流，让 EOF 切换与中途主动切歌都能挂上就绪的流，而不是
    /// 阻塞在网络连接+格式探测上（在线源听感上的切歌间隙就出在这里）。
    /// 双门控唤醒：
    /// 1. 当前曲稳定起播（>= 3s）：提前在后台预连并缓冲下一曲，实现任意时刻切歌秒播；
    /// 2. 临近曲尾（<= 15s）：原有无缝 EOF 兜底门。
    ///
    /// 队列变更会使已预备的流失效。若下一条目是 HTTP 路径，预备会带上 URL 刷新钩子，
    /// 过期的签名 URL 在这个提前窗口内由预备线程自行救回（刷新 + 重开），不阻塞切换。
    fn maybe_prepare_next(&mut self) {
        if self.manual_mix.is_some(){return;}
        if self.should_stop_after_current() || self.playback_settings.consume {
            return;
        }
        let Some(duration) = self.duration_ms else {
            return;
        };
        let smart_next=if self.playback_settings.smart_transition&&self.playback_settings.replaygain.mode==ReplayGainMode::Off&&self.current_mode()!=PlaybackMode::LoopOne{self.queue.smart_next_path(false)}else{None};
        if let Some(next)=smart_next.as_deref(){self.engine.smart_tick(duration,Some(next),true);}
        let near_eof = duration.saturating_sub(self.last_timestamp) <= PREPARE_LEAD_MS;
        let stable_playback = self.last_timestamp >= STABLE_PREPARE_DELAY_MS;
        if !near_eof && !stable_playback {
            return;
        }
        // 在取队列锁并克隆 PathBuf 之前的廉价守卫：预备窗口内每个解码周期都会
        // 走到这里，而下一流一旦已预备/已在途，之后的每次调用都是纯开销。
        if self.engine.is_next_prepared() {
            return;
        }
        if self.current_mode() == PlaybackMode::Endless
            && (self.endless.requested || self.endless.exhausted) && self.endless.candidate.is_none() {
            return;
        }
        // 失败冷却门（路径无关）：30s 失败冷却窗内每次尝试都注定被
        // prepare_rejected 拒掉，先 peek 只是白付——纯缺失尾部的逐周期
        // O(tail) stat 扫描还要持队列 RwLock 读守卫（UI 写者全程等待）。
        // 冷却键是引擎私有状态，拿不到键值比对，布尔门是唯一形态。
        if self.engine.prepare_failure_cooldown_active() {
            return;
        }
        let queued = self.queue.peek_next_path();
        let has_queued_next = queued.is_some();
        let next_path = queued.or_else(|| {
            if self.current_mode() == PlaybackMode::Endless {
                self.endless.candidate.as_ref().map(|item|item.get_path().clone())
            } else { None }
        });
        let Some(next_path) = next_path else {
            if self.current_mode() == PlaybackMode::Endless { self.request_endless(); }
            return;
        };
        if is_online_prepare_path(&next_path)
            && !online_prepare_window_open(self.state(), self.last_timestamp, duration)
        {
            return;
        }
        // 失败冷却长达 30 s，而这里每个解码周期都跑：当 prepare_next 只会拒绝这次
        // 尝试时，先跳过注册表扫描与闭包分配。
        if self.engine.prepare_rejected(&next_path) {
            return;
        }
        let on_open_error = if has_queued_next { self.build_prepare_refresh(&next_path) } else { None };
        // Keep a bounded, exact incoming prefix ready for a manual skip as
        // well as natural transitions. The natural album guard remains
        // independent, and disabled smart playback does not acquire PCM.
        let prefill=self.playback_settings.smart_transition&&self.playback_settings.replaygain.mode==ReplayGainMode::Off
            &&self.queue.smart_next_path(true).as_deref()==Some(&next_path);
        self.engine.prepare_next_with_head(&next_path,on_open_error,prefill);
    }

    fn process_metadata_update(&mut self) {
        // `mut` 只被 online_sources 构建需要（下方 backfill 原地回填展示名）；
        // 裸 `-p meliora-playback` 独立检查中该路径被 cfg 掉，模式上的 mut 会报
        // unused_mut——cfg 条件重绑让两态皆净。
        if let Some(metadata) = self.engine.check_metadata_update() {
            self.last_track_gain = metadata.metadata.replaygain_track_gain;
            self.last_album_gain = metadata.metadata.replaygain_album_gain;
            self.last_track_peak = metadata.metadata.replaygain_track_peak;
            self.last_album_peak = metadata.metadata.replaygain_album_peak;

            self.reapply_replaygain();

            #[cfg(feature = "online_sources")]
            let mut metadata = metadata;
            #[cfg(feature = "online_sources")]
            {
                use meliora_core::online_sources::{OnlineIdentity, identify_path};
                let display = self.queue.current_display();
                if let Some(OnlineIdentity::AuthorizedLx(track)) = self.queue.current_online_identity() {
                    prefer_lx_stream_display(&mut metadata.metadata, display, Some(track.album().to_owned()));
                } else if matches!(
                    self.queue.current_online_identity(),
                    Some(
                        OnlineIdentity::AuthorizedBili(_)
                            | OnlineIdentity::AuthorizedRadio(_)
                    )
                ) {
                    prefer_lx_stream_display(&mut metadata.metadata, display, None);
                } else if let Some(identity @ OnlineIdentity::ListenFreeSource { .. }) =
                    self.queue.current_online_identity()
                {
                    let album = self
                        .queue
                        .current_path()
                        .and_then(|p| identify_path(&p))
                        .filter(|matched| matched.identity == identity)
                        .map(|matched| matched.album);
                    prefer_lx_stream_display(&mut metadata.metadata, display, album);
                } else {
                    backfill_stream_display(&mut metadata.metadata, display);
                }
            }

            self.send_event(PlaybackEvent::MetadataUpdate(metadata.metadata));
            self.send_event(PlaybackEvent::AlbumArtUpdate(metadata.album_art));
        }
    }

    fn reapply_replaygain(&mut self) {
        let gain = calculate_gain(
            &self.playback_settings.replaygain,
            self.rg_auto_hint,
            self.last_track_gain,
            self.last_album_gain,
            self.last_track_peak,
            self.last_album_peak,
        );
        if let Err(e) = self.engine.set_replaygain(gain) {
            warn!("Failed to set ReplayGain: {:?}", e);
        }
    }

    fn recompute_rg_auto_hint(&mut self) -> bool {
        // hint 只被 Auto 档的 calculate_gain 消费，而默认档是 Off：非 Auto
        // 时不做整队 `all_items_same_album` 扫描，也就不必为每次离散队列
        // 操作去抢那把与 UI/歌词面板共享的队列读锁。Off→Auto 的切换在
        // settings_changed 里补算，hint 不会停在过期值上。
        if self.playback_settings.replaygain.mode != ReplayGainMode::Auto {
            return false;
        }

        let next_hint = if !self.queue.is_shuffle_enabled() && self.queue.all_items_same_album() {
            ReplayGainAutoHint::PreferAlbum
        } else {
            ReplayGainAutoHint::PreferTrack
        };

        let changed = self.rg_auto_hint != next_hint;
        self.rg_auto_hint = next_hint;
        changed
    }

    fn refresh_rg_auto_hint(&mut self) {
        // 走到这里说明处于 Auto 档（非 Auto 时 recompute 恒返回 false）。
        if self.recompute_rg_auto_hint() {
            self.reapply_replaygain();
        }
    }

    fn cancel_manual_mix(&mut self){
        if self.manual_mix.take().is_some(){self.engine.drop_prepared();}
    }
    fn begin_manual_mix(&mut self,previous:bool,now:Instant)->bool{
        if !self.playback_settings.smart_transition||self.playback_settings.replaygain.mode!=ReplayGainMode::Off||self.state()!=PlaybackState::Playing||self.duration_ms.is_none(){
            self.cancel_manual_mix();return false;
        }
        let Some((from,item))=self.queue.manual_mix_target(previous)else{self.cancel_manual_mix();return false;};
        let path=item.get_path().clone();let target_uid=item.uid();
        if self.manual_mix.as_ref().is_some_and(|m|m.previous==previous&&m.from_uid==from&&m.target_uid==target_uid&&m.path==path){return true;}
        self.cancel_manual_mix();
        // Keep a correctly pre-opened decoder (including the natural mix),
        // but discard and rewind any different speculative target.
        self.engine.drop_prepared_unless_next(Some(&path));
        let armed=self.duration_ms.is_some_and(|duration|self.engine.smart_manual(&path,duration));
        if !armed && self.engine.prepared_for_manual(&path){
            return false; // already proved incompatible; normal navigation
        }
        if !armed && !self.engine.is_next_prepared(){
            if self.engine.prepare_rejected(&path){return false;}
            let refresh=self.manual_prepare_refresh(&item);
            self.engine.prepare_next_with_head(&path,refresh,true);
            if !self.engine.is_next_prepared(){return false;}
        }
        self.manual_mix=Some(PendingManualMix{previous,from_uid:from,target_uid,queue_revision:self.core_revision,path,deadline:now+MANUAL_MIX_WAIT,armed});
        true
    }
    fn service_manual_mix(&mut self,now:Instant){
        let Some(m)=self.manual_mix.as_ref()else{return;};
        if self.state()!=PlaybackState::Playing||!self.playback_settings.smart_transition||self.playback_settings.replaygain.mode!=ReplayGainMode::Off
            ||m.queue_revision!=self.core_revision||self.core_current_uid()!=Some(m.from_uid){
            self.cancel_manual_mix();return;
        }
        if m.armed{
            if !self.engine.manual_mix_plan_for(&m.path){self.cancel_manual_mix();}
            return;
        }
        let path=m.path.clone();
        if self.duration_ms.is_some_and(|duration|self.engine.smart_manual(&path,duration)){
            self.manual_mix.as_mut().unwrap().armed=true;return;
        }
        if now>=m.deadline||self.engine.prepared_for_manual(&path)||!self.engine.is_next_prepared(){
            self.finish_manual_mix(false);
        }
    }
    fn finish_manual_mix(&mut self,mixed:bool)->bool{
        let Some(m)=self.manual_mix.take()else{return false;};
        let Some((index,path))=self.queue.commit_manual_mix(m.previous,m.from_uid,m.target_uid,&m.path)else{
            self.engine.drop_prepared();return false;
        };
        // Retain the exact prepared decoder and any unconsumed PCM prefix.
        self.engine.drop_prepared_unless_next(Some(&path));
        self.open_or_log_resampled(&path,mixed&&m.armed);
        self.send_event(PlaybackEvent::QueuePositionChanged(index));
        true
    }

    /// 跳到队列中的下一曲。
    fn next(&mut self, user_initiated: bool, preserve_resampler: bool) {
        if user_initiated {
            self.set_stop_after_current(false);
            if self.begin_manual_mix(false,Instant::now()){return;}
        }

        if self.playback_settings.consume
            && !user_initiated
            && let Some(current_idx) = self.queue.current_position()
        {
            self.remove_with_resampler(current_idx, preserve_resampler);
            return;
        }

        if self.current_mode() == PlaybackMode::Endless && self.queue.peek_next_path().is_none() {
            if let Some(item) = self.endless.candidate.take() {
                if path_playable(item.get_path()) {
                    self.queue.queue_item(item);
                    self.refresh_rg_auto_hint();
                    self.send_event(PlaybackEvent::QueueUpdated);
                } else {
                    self.invalidate_endless();
                }
            }
            if self.queue.peek_next_path().is_none() {
                if self.endless.exhausted || self.queue.current_position().is_none() {
                    self.stop();
                    return;
                }
                self.endless.waiting_next = true;
                self.request_endless();
                // EOF has no more samples. Wait on the command channel instead
                // of spinning on EOF while the catalog provider is in flight.
                if !user_initiated {
                    self.engine.stop();
                    self.send_event(PlaybackEvent::StateChanged(PlaybackState::Stopped));
                    self.queue.set_session_playing(false);
                }
                return;
            }
        }

        match self.queue.next(user_initiated) {
            QueueNavigationResult::Changed {
                index,
                path,
                reshuffled,
            } => {
                info!("Opening next file in queue at index {}", index);
                // 与「即将打开的这首」比对而非 peek_next（那已是再下一首）：
                // 用户主动跳过单曲循环目标时旧预备不匹配→清；自然 EOF 前进时
                // 预备的恰好就是 path（gapless 的全部意义所在）→保留直挂。
                // 无条件清会在每次自然切歌误杀无缝衔接流（2026-10-25 终审
                // 抓到的回归）。Unchanged 臂不比——repeat-one 下预备的就是
                // 当前曲本身，对下一次前进仍然有效。
                self.engine.drop_prepared_unless_next(Some(&path));

                if reshuffled == Reshuffled::Reshuffled {
                    self.send_event(PlaybackEvent::QueueUpdated);
                }

                self.open_or_log_resampled(
                    &path,
                    preserve_resampler && reshuffled == Reshuffled::NotReshuffled,
                );

                self.send_event(PlaybackEvent::QueuePositionChanged(index));
            }
            QueueNavigationResult::Unchanged { path } => {
                info!("Repeating current track");
                self.open_or_log_resampled(&path, preserve_resampler);
            }
            QueueNavigationResult::EndOfQueue => {
                info!("Playback queue ended, stopping playback");
                self.stop();
            }
        }
    }

    /// 跳到队列中的上一曲。
    fn previous(&mut self) {
        self.set_stop_after_current(false);

        // 已超过 5 秒时改为跳转到开头，而不是退回上一曲
        if self.state() == PlaybackState::Playing
            && self.playback_settings.prev_track_jump_first
            && self.last_timestamp > 5_000
        {
            self.seek(0.0);
            return;
        }

        // 处理停止态——从最后一曲开始播。可播槽位未必是 `len() - 1`：末尾若
        // 有无用可播的条目，游标会停在真正打开的那曲之后，下一次 `next()`
        // 就会撞上 EndOfQueue 而不是继续播。
        if self.state() == PlaybackState::Stopped
            && (self.playback_settings.default_mode.is_none() || self.queue.current_position().is_none()) {
            if let Some((path, index)) = self.queue.last_playable_path() {
                // 光标先于 open 归位（F2）：流刷新钩子按 queue.current_* 解析，
                // 须指向被打开的条目（与 jump 次序一致）。
                self.queue.set_position(index);
                self.drop_stale_prepared_after_navigation();
                self.open_or_log(&path);
                self.send_event(PlaybackEvent::QueuePositionChanged(index));
            }
            return;
        }

        if self.begin_manual_mix(true,Instant::now()){return;}
        match self.queue.previous() {
            QueueNavigationResult::Changed {
                index,
                path,
                reshuffled,
            } => {
                info!("Opening previous file in queue at index {}", index);
                // queue.previous 已把光标移到新条目：open 之前丢弃为旧"下一曲"
                // 预备/在途的预备（L-prepared 爪1）。Unchanged 臂光标未动、
                // next 未变，不加。
                self.drop_stale_prepared_after_navigation();

                // 与 next() 同款：列表循环 + 光标在队首的回绕会整体重排队列，
                // 不补发 QueueUpdated 队列面板停留在洗牌前旧序、高亮错位
                // （第五轮 5A-1）。
                if reshuffled == Reshuffled::Reshuffled {
                    self.send_event(PlaybackEvent::QueueUpdated);
                }

                self.open_or_log(&path);
                self.send_event(PlaybackEvent::QueuePositionChanged(index));
            }
            QueueNavigationResult::Unchanged { path } => {
                info!("At beginning of queue, replaying current track");
                self.open_or_log(&path);
            }
            QueueNavigationResult::EndOfQueue => {
                // Original previous at a non-wrapping first slot restarts
                // the selected track (PortableSession::previous target=current).
                if self.playback_settings.default_mode.is_some()
                    && let Some(path) = self.queue.current_path()
                    && self.path_selectable(&path) {
                    self.open_or_log(&path);
                }
            }
        }
    }

    /// 若当前没在播任何东西，就打开并开始播放刚插入到 `first_index` 的那个条目。
    /// 不可播的路径会被跳过；无论如何调用方随后那条 QueueUpdated 仍会播报队列变更。
    fn start_playing_inserted_if_stopped(&mut self, item: &QueueItemData, first_index: usize) {
        if self.state() != PlaybackState::Stopped || !self.path_selectable(item.get_path()) {
            return;
        }
        let path = item.get_path();
        // 光标先于 open 归位（F2）：流刷新钩子按 queue.current_* 解析，须指向
        // 被打开的条目。停止态通常无预备（stop() 已 drop），此处调用属一致性
        // 防御，早退门保证零成本。
        self.queue.set_position(first_index);
        self.drop_stale_prepared_after_navigation();
        self.open_or_log(path);
        self.send_event(PlaybackEvent::QueuePositionChanged(first_index));
    }

    /// 若当前没在播任何东西，就打开并开始播放刚插入的这批里第一个可播条目：
    /// `first` 是 `(批次内下标, 条目)`，`first_index` 是这批落在队列里的起始槽位。
    fn start_playing_first_inserted_if_stopped(
        &mut self,
        first: Option<(usize, QueueItemData)>,
        first_index: usize,
    ) {
        if self.state() != PlaybackState::Stopped {
            return;
        }
        let Some((relative_idx, first)) = first else {
            return;
        };
        let path = first.get_path();
        // 光标先于 open 归位（F2），同 start_playing_inserted_if_stopped。
        let position = first_index + relative_idx;
        self.queue.set_position(position);
        self.drop_stale_prepared_after_navigation();
        self.open_or_log(path);
        self.send_event(PlaybackEvent::QueuePositionChanged(position));
    }

    /// 往队列新增一个 [`QueueItemData`]。若当前没在播任何东西，就开始播放它。
    fn queue_item(&mut self, item: &QueueItemData) {
        info!(
            "Adding file to queue: {}",
            meliora_core::media::redact_media_path(&item.get_path().to_string_lossy())
        );

        let index = self.queue.queue_item(item.clone());
        self.refresh_rg_auto_hint();
        self.start_playing_inserted_if_stopped(item, index);

        self.send_event(PlaybackEvent::QueueUpdated);
    }

    /// 往队列新增一组 [`QueueItemData`]。若当前没在播任何东西，就开始播放第一曲。
    fn queue_list(&mut self, items: Vec<QueueItemData>) {
        if items.is_empty() {
            return;
        }

        info!("Adding {} files to queue", items.len());

        // 逐曲 exists() 是同步系统调用，只有 Stopped 分支消费其结果：先判
        // 状态再探测，播放中批量入队不再阻塞 playback 线程做 N 次 stat。
        // state 在命令单线程处理内不被 queue_items 改变，判定前移语义等价。
        let first = (self.state() == PlaybackState::Stopped)
            .then(|| {
                items
                    .iter()
                    .enumerate()
                    .find(|(_, item)| self.path_selectable(item.get_path()))
                    .map(|(idx, item)| (idx, item.clone()))
            })
            .flatten();
        let first_index = self.queue.queue_items(items);
        self.refresh_rg_auto_hint();

        // `first` 已内含 Stopped 判定
        if let Some((relative_idx, first)) = first {
            let path = first.get_path();
            let position = first_index + relative_idx;
            // 随机播放开启时 `queue_items` 会把追加的整批打乱，被打开的那个条目
            // 便不再位于 `first_index + relative_idx`；经原始顺序解析出它的真实
            // 槽位，让游标跟着已打开的路径走（jump 自己会持久化状态）。
            // 光标先于 open 归位（F2）：open 期间的流刷新钩子（identity/display/
            // URL 回写）按 queue.current_* 解析，须指向被打开的条目。
            let position = match self.queue.jump_unshuffled(position) {
                JumpResult::Jumped { .. } => self.queue.current_position().unwrap_or(position),
                JumpResult::OutOfBounds => {
                    self.queue.set_position(position);
                    position
                }
            };
            self.drop_stale_prepared_after_navigation();
            self.open_or_log(path);
            self.send_event(PlaybackEvent::QueuePositionChanged(position));
        }

        self.send_event(PlaybackEvent::QueueUpdated);
    }

    /// 把队列里的一个条目从一个位置挪到另一个位置。
    fn move_item(&mut self, from: usize, to: usize) {
        match self.queue.move_item(from, to) {
            MoveResult::Moved => {
                self.send_event(PlaybackEvent::QueueUpdated);
            }
            MoveResult::MovedCurrent { new_position } => {
                self.send_event(PlaybackEvent::QueuePositionChanged(new_position));
                self.send_event(PlaybackEvent::QueueUpdated);
            }
            MoveResult::Unchanged => {}
        }
    }

    fn move_items(&mut self, indices: Vec<usize>, to: usize) {
        use crate::thread::queue_manager::MoveItemsResult;
        match self.queue.move_items(indices, to) {
            MoveItemsResult::Moved => {
                self.send_event(PlaybackEvent::QueueUpdated);
            }
            MoveItemsResult::MovedCurrent { new_position } => {
                self.send_event(PlaybackEvent::QueuePositionChanged(new_position));
                self.send_event(PlaybackEvent::QueueUpdated);
            }
            MoveItemsResult::Unchanged => {}
        }
    }

    /// 撤销最近一次队列变更。
    fn undo(&mut self) {
        let previous_state = self.state();
        let previous_shuffle = self.queue.is_shuffle_enabled();
        let previous_position = self.queue.current_position();

        match self.queue.undo_last_action() {
            UndoResult::Ok {
                current_idx,
                current_path,
                shuffle,
            } => {
                self.refresh_rg_auto_hint();

                if previous_state != PlaybackState::Stopped {
                    let should_reopen = self.engine.current_path() != Some(current_path.as_path());

                    if should_reopen {
                        self.open_or_log(&current_path);

                        if previous_state == PlaybackState::Paused {
                            self.pause();
                        }
                    }
                }

                if previous_shuffle != shuffle {
                    self.send_event(PlaybackEvent::ShuffleToggled(shuffle));
                }

                self.send_event(PlaybackEvent::QueueUpdated);

                if previous_position != Some(current_idx) {
                    self.send_event(PlaybackEvent::QueuePositionChanged(current_idx));
                }
            }
            UndoResult::OkNoCurrent { shuffle } => {
                self.refresh_rg_auto_hint();

                if previous_state != PlaybackState::Stopped {
                    self.stop();
                }

                if previous_shuffle != shuffle {
                    self.send_event(PlaybackEvent::ShuffleToggled(shuffle));
                }

                self.send_event(PlaybackEvent::QueueUpdated);

                if previous_position.is_some() {
                    self.send_event(PlaybackEvent::QueuePositionChanged(0));
                }
            }
            UndoResult::None => {}
        }
    }

    /// 移除当前播放曲目之后：打开顶替它槽位的那曲（按要求在这次切换中保留
    /// 重采样器），或者队列已无可播内容时停止。
    fn play_after_removal(&mut self, new_path: Option<PathBuf>, preserve_resampler: bool) {
        // 还有下一曲就播它
        let Some(path) = new_path else {
            self.stop();
            return;
        };
        self.open_or_log_resampled(&path, preserve_resampler);
        if let Some(pos) = self.queue.current_position() {
            self.send_event(PlaybackEvent::QueuePositionChanged(pos));
        }
    }

    /// 从队列移除一个条目。
    fn remove(&mut self, idx: usize) {
        self.remove_with_resampler(idx, false);
    }

    fn remove_with_resampler(&mut self, idx: usize, preserve_resampler: bool) {
        match self.queue.dequeue(idx) {
            DequeueResult::Removed { new_position } => {
                self.refresh_rg_auto_hint();
                self.send_event(PlaybackEvent::QueueUpdated);
                self.send_event(PlaybackEvent::QueuePositionChanged(new_position));
            }
            DequeueResult::RemovedCurrent { new_path } => {
                self.set_stop_after_current(false);
                self.refresh_rg_auto_hint();
                self.send_event(PlaybackEvent::QueueUpdated);
                self.play_after_removal(new_path, preserve_resampler);
            }
            DequeueResult::Unchanged => {}
        }
    }

    fn remove_many(&mut self, indices: Vec<usize>) {
        match self.queue.dequeue_many(indices) {
            DequeueManyResult::Removed { new_position } => {
                self.refresh_rg_auto_hint();
                self.send_event(PlaybackEvent::QueueUpdated);
                self.send_event(PlaybackEvent::QueuePositionChanged(new_position));
            }
            DequeueManyResult::RemovedCurrent { new_path } => {
                self.set_stop_after_current(false);
                self.refresh_rg_auto_hint();
                self.send_event(PlaybackEvent::QueueUpdated);
                self.play_after_removal(new_path, false);
            }
            DequeueManyResult::Unchanged => {}
        }
    }

    /// 在队列的指定位置插入一个 [`QueueItemData`]。若当前没在播任何东西，就开始播放它。
    fn insert_at(&mut self, item: &QueueItemData, position: usize) {
        info!(
            "Inserting file to queue at position {}: {}",
            position,
            meliora_core::media::redact_media_path(&item.get_path().to_string_lossy())
        );

        match self.queue.insert_item(position, item.clone()) {
            InsertResult::Inserted { first_index } => {
                self.refresh_rg_auto_hint();
                // 停止态时开始播放刚插入的条目
                self.start_playing_inserted_if_stopped(item, first_index);
            }
            InsertResult::InsertedMovedCurrent {
                first_index,
                new_position,
            } => {
                self.refresh_rg_auto_hint();
                self.send_event(PlaybackEvent::QueuePositionChanged(new_position));

                // 停止态时开始播放刚插入的条目
                self.start_playing_inserted_if_stopped(item, first_index);
            }
            InsertResult::Unchanged => {}
        }

        self.send_event(PlaybackEvent::QueueUpdated);
    }

    /// 在队列的指定位置插入一组 [`QueueItemData`]。若当前没在播任何东西，就开始播放第一曲。
    fn insert_list_at(&mut self, items: Vec<QueueItemData>, position: usize) {
        if items.is_empty() {
            return;
        }

        info!(
            "Inserting {} files to queue at position {}",
            items.len(),
            position
        );

        // 同 queue_list：exists() 探测前移到 Stopped 判定之后，只在确实
        // 需要起播时才做逐曲 stat；消费点内部的 Stopped 短路保持不变。
        let first = (self.state() == PlaybackState::Stopped)
            .then(|| {
                items
                    .iter()
                    .enumerate()
                    .find(|(_, item)| self.path_selectable(item.get_path()))
                    .map(|(idx, item)| (idx, item.clone()))
            })
            .flatten();

        match self.queue.insert_items(position, items) {
            InsertResult::Inserted { first_index } => {
                self.refresh_rg_auto_hint();
                // 停止态时开始播放这批里第一个插入的条目
                self.start_playing_first_inserted_if_stopped(first, first_index);
            }
            InsertResult::InsertedMovedCurrent {
                first_index,
                new_position,
            } => {
                self.refresh_rg_auto_hint();
                self.send_event(PlaybackEvent::QueuePositionChanged(new_position));

                // 停止态时开始播放这批里第一个插入的条目
                self.start_playing_first_inserted_if_stopped(first, first_index);
            }
            InsertResult::Unchanged => {}
        }

        self.send_event(PlaybackEvent::QueueUpdated);
    }

    /// 时间戳有变化时发出一条 [`PositionChanged`] 事件。
    fn update_ts(&mut self, force: bool) {
        if let Some(timestamp) = self.engine.position_ms() {
            self.last_timestamp = timestamp;

            if timestamp == self.last_broadcast_timestamp {
                return;
            }

            if !force {
                let min_interval = if self.position_broadcast_active {
                    ACTIVE_POSITION_BROADCAST_INTERVAL_MS
                } else {
                    BACKGROUND_POSITION_BROADCAST_INTERVAL_MS
                };

                if timestamp > self.last_broadcast_timestamp
                    && self.last_broadcast_timestamp.saturating_add(min_interval) > timestamp
                {
                    return;
                }
            }

            self.send_event(PlaybackEvent::PositionChanged(timestamp));
            self.last_broadcast_timestamp = timestamp;
        }
    }

    /// 跳转到指定时间戳（单位：秒）。
    fn seek(&mut self, timestamp: f64) {
        #[cfg(feature = "online_sources")]
        if let Some(pending) = &mut self.pending_online_open {
            if timestamp.is_finite() && timestamp >= 0.0 { pending.seek = Some(timestamp); }
            return;
        }
        self.cancel_manual_mix();
        if self.endless.waiting_next {
            self.invalidate_endless();
            if self.state() == PlaybackState::Stopped { self.stop(); return; }
        }
        if let Err(e) = self.engine.seek(timestamp) {
            warn!("Failed to seek: {:?}", e);
        } else {
            self.update_ts(true);
        }
    }

    /// Session restore is one command, not Jump/Seek/Pause raced against
    /// audio production. Never seek an unsuccessfully opened media stream.
    fn restore_session(&mut self, index: usize, offset: Option<(u64, u64)>, autoplay: bool) {
        let JumpResult::Jumped { path } = self.queue.jump(index) else { return };
        self.set_stop_after_current(false);
        self.drop_stale_prepared_after_navigation();
        #[cfg(feature = "online_sources")]
        if !autoplay && meliora_core::online_sources::is_reserved_queue_path(&path) {
            // A saved queue identity is not a request to connect while paused.
            // An explicit later Play resolves the current generation fresh, while
            // preserving the logical current_path for GUI / reattaching core clients.
            self.stop();
            self.restored_online_path = Some(path.clone());
            self.send_event(PlaybackEvent::SongChanged(path));
            self.send_event(PlaybackEvent::DurationChanged(0));
            self.send_event(PlaybackEvent::QueuePositionChanged(index));
            return;
        }
        #[cfg(feature = "online_sources")]
        if autoplay && self.defer_online_open(&path) {
            if let Some(pending) = &mut self.pending_online_open { pending.restore_offset = offset; }
            self.send_event(PlaybackEvent::QueuePositionChanged(index));
            return;
        }
        if let Err(error) = self.open(&path) {
            warn!(?error, "Unable to restore saved queue entry");
            if autoplay { self.fail_open_error(&error); } else { self.fail_track(false, false); }
            self.send_event(PlaybackEvent::QueuePositionChanged(index));
            return;
        }
        if !autoplay { self.pause(); }
        if let (Some((position_ms, saved_duration)), Some(duration)) = (offset, self.duration_ms) {
            if position_ms > 0 && position_ms < duration && duration.abs_diff(saved_duration) <= 1000 {
                self.seek(position_ms as f64 / 1000.0);
            }
        }
        self.send_event(PlaybackEvent::QueuePositionChanged(index));
    }

    /// 跳转到队列中的指定下标。
    fn jump(&mut self, index: usize) {
        self.cancel_manual_mix();
        match self.queue.jump(index) {
            JumpResult::Jumped { path } => {
                self.set_stop_after_current(false);
                // queue.jump 已置光标：open 之前丢弃为旧"下一曲"预备/在途的预备
                // （L-prepared 爪1）。
                self.drop_stale_prepared_after_navigation();
                self.open_or_log(&path);
                self.send_event(PlaybackEvent::QueuePositionChanged(index));
            }
            JumpResult::OutOfBounds => {
                warn!("Jump index {} out of bounds", index);
            }
        }
    }

    /// 忽略随机播放，跳转到队列中的指定下标：播放的是原始队列里该下标上的条目，
    /// 而不是洗牌后的条目。返回是否打开了曲目。
    fn jump_unshuffled(&mut self, index: usize) -> bool {
        self.cancel_manual_mix();
        match self.queue.jump_unshuffled(index) {
            JumpResult::Jumped { path } => {
                self.set_stop_after_current(false);
                // 同 jump：光标已落定，open 之前丢弃陈旧预备（L-prepared 爪1）。
                self.drop_stale_prepared_after_navigation();
                self.open_or_log(&path);
                // 取在（可能已洗牌的）队列里的真实位置
                if let Some(pos) = self.queue.current_position() {
                    self.send_event(PlaybackEvent::QueuePositionChanged(pos));
                }
                true
            }
            JumpResult::OutOfBounds => {
                warn!("Jump unshuffled index {} out of bounds", index);
                false
            }
        }
    }

    #[cfg(feature = "online_sources")]
    fn item_authorized_for_playback(item: &QueueItemData) -> bool {
        let path = item.get_path();
        let reserved = meliora_core::media::is_http_path(path)
            && meliora_core::online_sources::is_reserved_queue_path(path);
        if let Some(identity) = item.online_identity() {
            let access = meliora_core::online_sources::media_access(identity);
            return if reserved {
                access.can_resolve_queue_marker()
            } else {
                access.is_authorized()
            };
        }
        !reserved
    }

    #[cfg(feature = "online_sources")]
    fn filter_authorized_replacement(items: Vec<QueueItemData>) -> Vec<QueueItemData> {
        use meliora_core::online_sources::OnlineIdentity;
        let mut lx_cache = std::collections::HashMap::<
            meliora_core::source_store::SourceSelection,
            bool,
        >::new();
        items
            .into_iter()
            .filter(|item| match item.online_identity() {
                Some(OnlineIdentity::AuthorizedLx(track)) => *lx_cache
                    .entry(track.selection().clone())
                    .or_insert_with(|| Self::item_authorized_for_playback(item)),
                _ => Self::item_authorized_for_playback(item),
            })
            .collect()
    }

    /// Original AppShell.playTrack / PortableSession::openTrack. Lookup,
    /// append and actual navigation happen inside a single playback command.
    fn activate_track(&mut self, item: QueueItemData, replacement: Option<Vec<QueueItemData>>) {
        if item.song_identity().is_none() || !self.path_selectable(item.get_path()) {
            warn!("Activation refused: selected song has no playable path");
            return;
        }
        #[cfg(feature = "online_sources")]
        if !Self::item_authorized_for_playback(&item) {
            warn!("Activation refused: selected online track is not currently authorized");
            return;
        }
        if let Some(items) = replacement {
            #[cfg(feature = "online_sources")]
            let items = Self::filter_authorized_replacement(items);
            if let Some((mut items, selected_index)) = crate::queue::deduplicate_for_selection(items, &item) {
                // Retain the first matching location in the list, but use the
                // clicked song's concrete playable path/metadata. Never fall
                // back to an unrelated first track if the selected file vanishes.
                items[selected_index] = item;
                self.set_stop_after_current(false);
                self.queue.replace_queue(items);
                self.refresh_rg_auto_hint();
                if !self.jump_unshuffled(selected_index) {
                    self.stop();
                }
                self.send_event(PlaybackEvent::QueueUpdated);
                return;
            }
        }
        let index = self.queue.find_song_position(&item).unwrap_or_else(|| {
            // queue_item() would independently start playback when stopped;
            // avoid opening the same stream twice.
            let idx = self.queue.queue_item(item);
            self.refresh_rg_auto_hint();
            self.send_event(PlaybackEvent::QueueUpdated);
            idx
        });
        if self.queue.current_position() == Some(index) && self.state() != PlaybackState::Stopped {
            self.play(); // playing: no-op; paused: resume the existing offset
        } else {
            self.jump(index);
        }
    }

    /// 用给定的一组路径替换当前队列。
    fn replace_queue(&mut self, paths: Vec<QueueItemData>) {
        debug!(
            count = paths.len(),
            first = %paths
                .first()
                .map(|item| item.get_path().display().to_string())
                .unwrap_or_default(),
            "Replacing queue"
        );
        self.set_stop_after_current(false);

        match self.queue.replace_queue(paths) {
            ReplaceResult::Replaced => {
                self.refresh_rg_auto_hint();
                // 队列已替换完成，直接扫描首个可播槽位起播；此前先看返回值里的
                // 条目再重复扫一遍是同谓词恒等判断。
                if let Some(first_index) = self.queue.first_playable_index() {
                    self.jump(first_index);
                }
            }
            ReplaceResult::Empty => {
                self.refresh_rg_auto_hint();
                self.stop();
            }
        }

        self.send_event(PlaybackEvent::QueueUpdated);
    }

    fn replace_queue_with_index(&mut self, paths: Vec<QueueItemData>, idx: usize) {
        self.set_stop_after_current(false);

        match self.queue.replace_queue(paths) {
            ReplaceResult::Replaced => {
                self.refresh_rg_auto_hint();
                // 所请求的槽位可能已经没了（恢复的歌单变短，或洗牌映射不再包含它）。
                // 游标留空在过去会让正在播的东西继续播、而 UI 丢了位置；这里像
                // `replace_queue` 那样退回到第一个可播槽位。
                // `first_playable_index` 是（可能已洗牌的）播放队列的下标，
                // 所以此处用普通的 jump。
                if !self.jump_unshuffled(idx)
                    && let Some(first) = self.queue.first_playable_index()
                {
                    self.jump(first);
                }
            }
            ReplaceResult::Empty => {
                self.refresh_rg_auto_hint();
                self.stop();
            }
        }

        self.send_event(PlaybackEvent::QueueUpdated);
    }

    /// 清空当前队列。
    fn clear_queue(&mut self) {
        self.set_stop_after_current(false);

        let keep_current = self.playback_settings.keep_current_on_queue_clear
            && self.state() != PlaybackState::Stopped;
        self.queue.clear(keep_current);
        self.refresh_rg_auto_hint();

        if !keep_current {
            self.stop();
        }

        self.send_event(PlaybackEvent::QueuePositionChanged(
            self.queue.current_position().unwrap_or(0),
        ));
        self.send_event(PlaybackEvent::QueueUpdated);
    }

    /// 停止当前播放。
    fn stop(&mut self) {
        #[cfg(feature = "online_sources")]
        {
            self.pending_online_open.take();
            self.restored_online_path = None;
        }
        self.cancel_manual_mix();
        self.error_skip_at = None;
        self.error_waiting_endless = false;
        self.invalidate_endless();
        self.set_stop_after_current(false);
        self.engine.stop();
        self.engine.drop_prepared();
        self.last_track_gain = None;
        self.last_album_gain = None;
        self.last_track_peak = None;
        self.last_album_peak = None;
        self.duration_ms = None;

        self.send_event(PlaybackEvent::StateChanged(PlaybackState::Stopped));
        self.queue.set_session_playing(false);
    }

    fn path_selectable(&self, path: &Path) -> bool {
        self.playback_settings.default_mode.is_some() || path_playable(path)
    }
    fn reset_error_sequence(&mut self) {
        self.error_skip_at = None;
        if std::mem::take(&mut self.error_waiting_endless) {
            self.invalidate_endless();
        }
        self.consecutive_failures = 0;
    }
    fn fail_open_error(&mut self, error: &PlaybackStartError) {
        let device = matches!(error, PlaybackStartError::StreamError(_));
        let denied = matches!(error, PlaybackStartError::MediaError(msg) if msg == "media access denied");
        self.fail_track(device, !device && !denied);
    }
    fn fail_track(&mut self, device: bool, skip_eligible: bool) {
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        let can_skip = skip_eligible && self.playback_settings.skip_on_error
            && self.consecutive_failures < MAX_CONSECUTIVE_FAILURES
            && self.queue.len() > 1 && !self.should_stop_after_current();
        self.stop();
        if can_skip {
            self.error_skip_at = Some(Instant::now() + ERROR_SKIP_DELAY);
        } else {
            self.send_event(PlaybackEvent::PlaybackFailed { consecutive: self.consecutive_failures, device });
        }
    }
    fn service_error_skip(&mut self, now: Instant) {
        if self.error_skip_at.is_some_and(|deadline| now >= deadline) {
            self.error_skip_at = None;
            // Like PortableSession::next(), bypass a failed single-track repeat.
            let previous_failures = self.consecutive_failures;
            self.next(true, false);
            self.error_waiting_endless = self.endless.waiting_next
                && self.state() == PlaybackState::Stopped;
            if self.state() == PlaybackState::Stopped && self.error_skip_at.is_none()
                && self.consecutive_failures == previous_failures
                && !self.endless.waiting_next && self.queue.current_path().is_some() {
                self.send_event(PlaybackEvent::PlaybackFailed { consecutive: self.consecutive_failures, device: false });
            }
        }
    }

    fn consume_current_track(&mut self) {
        if self.playback_settings.consume
            && let Some(current_idx) = self.queue.current_position()
            && let DequeueResult::RemovedCurrent { .. } = self.queue.dequeue(current_idx)
        {
            self.refresh_rg_auto_hint();
            self.send_event(PlaybackEvent::QueueUpdated);
        }
    }

    fn invalidate_endless(&mut self) {
        let canceled = self.endless.requested.then_some(self.endless.ticket);
        self.endless.invalidate();
        if let Some(ticket) = canceled {
            let _ = self.events_tx.send(PlaybackEvent::EndlessCandidateCancelled(ticket));
        }
    }

    fn current_mode(&self) -> PlaybackMode { self.playback_settings.default_mode.unwrap_or_default() }

    fn should_stop_after_current(&self) -> bool {
        self.stop_after_current || self.current_mode() == PlaybackMode::StopAfterCurrent
    }

    fn set_playback_mode(&mut self, mode: PlaybackMode) {
        self.cancel_manual_mix();
        let waiting_idle = self.endless.waiting_next && self.state() == PlaybackState::Stopped;
        self.invalidate_endless();
        if waiting_idle { self.stop(); }
        self.playback_settings.default_mode = Some(mode);
        // The original five modes are mutually exclusive; obsolete Meliora
        // "always repeat" cannot force Endless/StopAfterCurrent to wrap.
        self.playback_settings.always_repeat = false;
        self.queue.update_settings(self.playback_settings.clone());
        self.set_stop_after_current(false);
        let shuffle_changed = self.queue.shuffled() != (mode == PlaybackMode::Shuffle);
        self.set_shuffle(mode == PlaybackMode::Shuffle);
        if shuffle_changed { self.queue.clear_undo_for_mode_change(); }
        self.set_repeat(match mode {
            PlaybackMode::LoopAll | PlaybackMode::Shuffle => RepeatState::Repeating,
            PlaybackMode::LoopOne => RepeatState::RepeatingOne,
            PlaybackMode::Endless | PlaybackMode::StopAfterCurrent => RepeatState::NotRepeating,
        });
        self.drop_stale_prepared_after_navigation();
        if mode == PlaybackMode::StopAfterCurrent { self.engine.drop_prepared(); }
        self.send_event(PlaybackEvent::ShuffleToggled(self.queue.shuffled()));
        self.send_event(PlaybackEvent::PlaybackModeChanged(mode));
    }

    fn effective_next_path(&self) -> Option<PathBuf> {
        self.queue.peek_next_path().or_else(|| {
            if self.current_mode() == PlaybackMode::Endless {
                self.endless.candidate.as_ref().map(|item| item.get_path().clone())
            } else { None }
        })
    }

    fn request_endless(&mut self) {
        if self.endless.requested || self.endless.exhausted || self.endless.candidate.is_some()
            || self.queue.current_position().is_none() { return; }
        self.endless.requested = true;
        let ticket = self.endless.ticket;
        self.send_event(PlaybackEvent::EndlessCandidateRequested { ticket, current: self.queue.current_path() });
    }

    fn receive_endless(&mut self, ticket: u64, item: Option<QueueItemData>) {
        if self.current_mode() != PlaybackMode::Endless
            || !self.endless.requested || self.endless.ticket != ticket { return; }
        self.endless.requested = false;
        let from_error = std::mem::take(&mut self.error_waiting_endless);
        let previous_failures = self.consecutive_failures;
        if self.queue.peek_next_path().is_some() {
            if std::mem::take(&mut self.endless.waiting_next) { self.next(false,false); }
        } else {
            self.endless.candidate = item.filter(|i| i.get_db_id().is_some() && i.get_path().is_absolute());
            self.endless.exhausted = self.endless.candidate.is_none();
            if std::mem::take(&mut self.endless.waiting_next) {
                self.next(false, false);
            }
        }
        if from_error {
            self.error_waiting_endless = self.endless.waiting_next
                && self.state() == PlaybackState::Stopped;
            if self.state() == PlaybackState::Stopped && self.error_skip_at.is_none()
                && !self.error_waiting_endless && self.consecutive_failures == previous_failures {
                self.send_event(PlaybackEvent::PlaybackFailed { consecutive: self.consecutive_failures, device: false });
            }
        }
    }

    fn toggle_stop_after_current(&mut self) {
        if self.state() != PlaybackState::Stopped {
            self.set_stop_after_current(!self.stop_after_current);
        }
    }

    fn set_stop_after_current(&mut self, stop_after_current: bool) {
        if self.stop_after_current == stop_after_current {
            return;
        }

        self.stop_after_current = stop_after_current;
        if stop_after_current{self.engine.cancel_smart_plan();}
        self.send_event(PlaybackEvent::StopAfterCurrentChanged(stop_after_current));
    }

    /// 切换随机播放模式。这会导致队列被复制一份并洗牌。
    fn toggle_shuffle(&mut self) {
        let (shuffled, new_position) = match self.queue.toggle_shuffle() {
            ShuffleResult::Shuffled => (true, None),
            ShuffleResult::Unshuffled { new_position } => (false, Some(new_position)),
        };

        self.refresh_rg_auto_hint();
        self.send_event(PlaybackEvent::ShuffleToggled(shuffled));
        self.send_event(PlaybackEvent::QueueUpdated);

        if let Some(new_position) = new_position {
            self.send_event(PlaybackEvent::QueuePositionChanged(new_position));
        }
    }

    /// 把随机播放强制设为指定值。SMTC / MPRIS 递来的是明确的开/关请求，
    /// 在那里做切换会朝反方向翻。
    fn set_shuffle(&mut self, shuffle: bool) {
        if self.queue.shuffled() == shuffle {
            return;
        }
        self.toggle_shuffle();
        // 重排改写 next 身份：旧 next 上的预备失败冷却对洗牌后的新 next 没有
        // 意义（UI 开关走的 toggle_shuffle 经 QueueUpdated 钩子清除，本入口
        // 同步语义）。
        self.engine.clear_prepare_failure_cooldown();
    }

    /// 设置播放流的音量。
    fn set_volume(&mut self, volume: f64) {
        if let Err(e) = self.engine.set_volume(volume) {
            warn!("Failed to set volume: {:?}", e);
        }

        self.core_volume=volume;
        self.send_event(PlaybackEvent::VolumeChanged(volume));
    }

    /// 设置循环模式。
    fn set_repeat(&mut self, state: RepeatState) {
        self.queue.set_repeat(state);
        self.engine.set_looping(state == RepeatState::RepeatingOne);
        if state == RepeatState::RepeatingOne { self.engine.cancel_smart_plan(); }
        // 循环模式改写 next 身份（列表循环回绕、单曲循环指向当前曲）：旧 next
        // 上的预备失败冷却对新 next 没有意义。RepeatChanged 不触发 send_event
        // 的 QueueUpdated 分支，这里显式清。
        self.engine.clear_prepare_failure_cooldown();

        self.send_event(PlaybackEvent::RepeatChanged(self.queue.repeat_state()));
    }

    /// 在播放/暂停之间切换。
    fn toggle_play_pause(&mut self) {
        match self.state() {
            PlaybackState::Playing => self.pause(),
            PlaybackState::Paused | PlaybackState::Stopped => self.play(),
        }
    }

    /// 处理播放设置发生变更。
    fn settings_changed(&mut self, mut settings: PlaybackSettings) {
        if let Some(power) = &mut self.core_power {
            power.enabled(settings.prevent_idle);
        }
        #[cfg(feature = "online_sources")]
        meliora_core::media::audio_cache::set_audio_cache_enabled(settings.audio_cache_enabled);
        settings.default_mode = self.playback_settings.default_mode;
        if self.playback_settings.default_mode.is_some() { settings.always_repeat = false; }
        let shuffle_history_changed = self.playback_settings.clear_shuffle_history != settings.clear_shuffle_history;
        #[cfg(feature = "online_sources")]
        if self.playback_settings.lx_streaming_quality != settings.lx_streaming_quality {
            if self.pending_online_open.is_some() { self.stop(); }
            self.engine.invalidate_source_preparations_for_quality();
        }
        if settings.consume && !self.playback_settings.consume { self.engine.cancel_smart_plan(); }
        settings.spatial.sanitize();
        self.engine.update_settings(&settings);
        self.queue.update_settings(settings.clone());
        self.playback_settings = settings;
        if !self.playback_settings.skip_on_error {
            let timer_cancelled = self.error_skip_at.take().is_some();
            let lookup_cancelled = std::mem::take(&mut self.error_waiting_endless);
            if lookup_cancelled { self.invalidate_endless(); }
            if timer_cancelled || lookup_cancelled {
                self.send_event(PlaybackEvent::PlaybackFailed { consecutive: self.consecutive_failures, device: false });
            }
        }
        if shuffle_history_changed {
            // At a shuffled cycle boundary, a retained order has a known next;
            // a new cycle does not. Invalidate the exact old prepared target.
            self.drop_stale_prepared_after_navigation();
            self.engine.clear_prepare_failure_cooldown();
        }
        self.send_event(PlaybackEvent::RepeatChanged(self.queue.repeat_state()));
        // 补算 hint：非 Auto 档它长期短路在 Off 上，切进 Auto 的瞬间必须
        // 有一次真实值，否则 reapply 会按上一次离开 Auto 时的陈旧 hint 取增益。
        self.recompute_rg_auto_hint();
        self.reapply_replaygain();
    }

    /// 实时应用新的均衡器设置。持久化由 save_settings 另行负责。
    fn set_equalizer(&mut self, settings: EqualizerSettings) {
        self.engine.set_equalizer(&settings);
        self.playback_settings.equalizer = settings;
    }

    /// 实时应用新的空间音效与声场设置。持久化由 save_settings 另行负责。
    fn set_spatial_audio(&mut self, mut settings: SpatialAudioSettings) {
        settings.sanitize();
        self.engine.set_spatial_audio(&settings);
        self.playback_settings.spatial = settings;
    }

    fn set_position_broadcast_active(&mut self, active: bool) {
        self.position_broadcast_active = active;
        self.update_ts(true);
    }

    /// 让引擎处理音频样本并送往设备。返回引擎在这个周期是否有前进。
    fn play_audio(&mut self) -> bool {
        match self.engine.process_cycle() {
            EngineCycleResult::Continue => {
                self.update_ts(false);
                if self.last_timestamp != u64::MAX && self.last_timestamp > 5000 { self.consecutive_failures = 0; }
                true
            }
            EngineCycleResult::Eof => {
                if self.finish_manual_mix(true){return true;}
                if self.should_stop_after_current() {
                    info!("EOF, stopping after current track");
                    self.consume_current_track();
                    self.stop();
                } else {
                    info!("EOF, moving to next song");
                    self.next(false, true);
                }
                true
            }
            EngineCycleResult::FatalError(msg) => {
                self.cancel_manual_mix();
                error!("Fatal media error in audio engine: {}", msg);
                self.fail_track(false, true);
                true
            }
            EngineCycleResult::DeviceFatalError(msg) => {
                self.cancel_manual_mix();
                error!("Fatal output error in audio engine: {}", msg);
                // Even during a previously active recovery window, the cause
                // comes from the engine's typed result, not a timing heuristic.
                self.fail_track(true, false);
                true
            }
            EngineCycleResult::SelectedOutputDisconnected => {
                self.cancel_manual_mix();
                self.pause();
                true
            }
            EngineCycleResult::NothingToDo => false,
            // 退避窗内的静默无产出：对本函数的 bool 契约而言与 NothingToDo 同义，
            // 区别只在 main_loop 是否把它计入无进展跳曲（见 in_device_backoff 分支）。
            EngineCycleResult::DeviceBackoff => false,
        }
    }

    /// 导航改写当前曲目后，为旧"下一曲"预备/在途的预备已过期：它既压制真实
    /// 下一首的 gapless 预备（maybe_prepare_next 的 is_next_prepared 早退门），
    /// 又白持一条 HTTP 连接直到下次 open 才被丢弃。与 send_event 的
    /// QueueUpdated 钩子同一判定；导航不发 QueueUpdated，故在光标落定后、
    /// open 之前显式触发。无预备时零成本（免队列锁+stat）。
    fn drop_stale_prepared_after_navigation(&mut self) {
        if !self.engine.is_next_prepared() {
            return;
        }
        let next = self.queue.peek_next_path();
        self.engine.drop_prepared_unless_next(next.as_deref());
    }

    /// 已完成预备的落地处理：刷新救回的路径回写队列条目，随后校验预备落地时
    /// next 是否仍指向它——预备在途期间 next 可能被导航/循环模式改写（后者不
    /// 发任何钩子事件）。陈旧预备压真实下一首的预备、白持连接，落地即弃；
    /// drop_prepared 的 2s 冷却键在陈旧路径上，不阻塞真下一首的重新预备。
    /// 时序：poll_prepared 先于 play_audio 与 maybe_prepare_next 执行，此处的
    /// drop 在同一轮的 is_next_prepared 早退门之前落地，真下一首当轮即可重新
    /// 布防，无空窗。
    fn handle_prepared_report(&mut self, report: PrepareReport) {
        if let Some(m)=self.manual_mix.as_ref(){
            let current=self.queue.manual_mix_target(m.previous);
            if current.as_ref().is_none_or(|(from,item)|*from!=m.from_uid||item.uid()!=m.target_uid||item.get_path()!=&m.path)||report.requested!=m.path{
                self.cancel_manual_mix();return;
            }
            let item=&current.as_ref().unwrap().1;
            #[cfg(feature="online_sources")]
            {
                let access=self.manual_prepare_refresh(item).map(|r|r.access).unwrap_or_default();
                if access!=report.access{self.cancel_manual_mix();return;}
                if report.path!=report.requested{
                    if !self.queue.replace_manual_mix_path(m.previous,m.from_uid,m.target_uid,&report.requested,report.path.clone()){
                        self.cancel_manual_mix();return;
                    }
                    self.manual_mix.as_mut().unwrap().path=report.path;
                }
            }
            #[cfg(not(feature="online_sources"))]
            {let _=item;if report.path!=report.requested{self.cancel_manual_mix();return;}}
            return;
        }

        // A queue edit can replace an item with the same URL but another
        // identity. Never write a completed refresh into that new authority.
        #[cfg(feature = "online_sources")]
        {
            let current_access = self
                .queue
                .peek_next_path()
                .and_then(|path| self.build_prepare_refresh(&path))
                .map(|hook| hook.access)
                .unwrap_or_default();
            if current_access != report.access {
                self.engine.drop_prepared();
                self.engine.clear_prepare_failure_cooldown();
                return;
            }
        }
        #[cfg(not(feature = "online_sources"))]
        let _ = &report.access;
        if report.path != report.requested {
            self.queue
                .replace_next_path(&report.requested, report.path.clone());
            // 失败冷却以*被请求的*路径为键（引擎侧 failed_prepare 记录的是
            // requested）；这次成功之后队列条目已被直改（replace_next_path
            // 不发任何事件），回写前若是失败的旧 next，冷却会无差别门禁新
            // next ≤30s——回写即身份落地，一并清。
            self.engine.clear_prepare_failure_cooldown();
        }
        let still_next = self
            .effective_next_path()
            .is_some_and(|p| p == report.path);
        if !still_next {
            self.engine.drop_prepared();
        }
    }

    fn send_event(&mut self, event: PlaybackEvent) {
        if let Some(power) = &mut self.core_power
            && let PlaybackEvent::StateChanged(state) = &event
        {
            power.state(*state);
        }
        if let Some(history) = &mut self.core_history {
            match &event {
                PlaybackEvent::SongChanged(path) => {
                    // The authoritative playback cursor is already advanced.
                    // A later queue mutation or a duplicate URL in another
                    // entry must never attribute this song to the wrong ID.
                    let queue = self.queue.core_queue_snapshot();
                    let item = self.queue.current_position().and_then(|index| queue.get(index));
                    history.song(path, item);
                }
                PlaybackEvent::StateChanged(state) => history.state(*state),
                PlaybackEvent::PositionChanged(pos) => history.position(*pos),
                PlaybackEvent::MetadataUpdate(meta) => history.metadata(meta),
                _ => {}
            }
        }

        if matches!(event,PlaybackEvent::QueueUpdated){self.cancel_manual_mix();self.core_revision=self.core_revision.wrapping_add(1);}
        if matches!(event, PlaybackEvent::QueueUpdated | PlaybackEvent::QueuePositionChanged(_) | PlaybackEvent::SongChanged(_)) {
            let canceled_wait = self.endless.waiting_next;
            self.invalidate_endless();
            if canceled_wait && self.state() == PlaybackState::Stopped {
                self.stop();
            }
        }
        // 队列变更可能改变接下来要播哪一曲：从此刻起无缝衔接的预打开（若有）就
        // 已过期——但仅限"下一条条目确实变了"的情况。别处的编辑（元数据刷新、
        // 不触及 next 的重排）留下的预打开仍然有效，不必在预备冷却窗口里重付
        // 一次完整打开。无预备时直接跳过 peek（省一次队列锁+stat）。
        if matches!(event, PlaybackEvent::QueueUpdated) && self.engine.is_next_prepared() {
            let next = self.queue.peek_next_path();
            self.engine.drop_prepared_unless_next(next.as_deref());
        }
        // 队列变更同时使预备失败冷却过期：冷却键记在旧 next 身份上，broken-next
        // 场景（预备失败 + 无预备流）上面的守卫块恒不进入，clear 必须独立判定，
        // 否则新 next 会被无差别门禁整个 30s 冷却窗。
        if matches!(event, PlaybackEvent::QueueUpdated) {
            self.engine.clear_prepare_failure_cooldown();
        }
        // Err 只代表 UI（连同它的接收端）已经没了
        #[cfg(all(windows, feature = "online_sources"))]
        let system_details = if self.core_history.is_some()
            && self.restored_online_path.is_none()
            && matches!(&event, PlaybackEvent::SongChanged(_))
        {
            let queue = self.queue.core_queue_snapshot();
            self.queue.current_position().and_then(|i| queue.get(i)).and_then(|item| {
                use meliora_core::online_sources::OnlineIdentity;
                let identity = item.online_identity()?;
                let (name, artist, _, _) = item.persisted_display()?;
                let album = match identity {
                    OnlineIdentity::AuthorizedLx(track) => Some(track.album().to_owned()).filter(|v| !v.is_empty()),
                    _ => None,
                };
                Some(PlaybackEvent::SystemMediaTrackDetails {
                    metadata: Box::new(meliora_core::media::metadata::Metadata {
                        name, artist, album, ..Default::default()
                    }),
                    cover: item.catalog_cover().map(str::to_owned),
                })
            })
        } else { None };
        let _ = self.events_tx.send(event);
        #[cfg(all(windows, feature = "online_sources"))]
        if let Some(details) = system_details {
            let _ = self.events_tx.send(details);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::harness::{configure_dummy_device, engine_lock, write_wav_i16};
    use meliora_library::testing::register_test_media_providers;
    use meliora_test_support::TestDir;

    /// 组装一个真实的 PlaybackThread（真实通道 + QueueManager + 引擎），引擎
    /// 保持 Idle（不 initialize 设备）：open 只走媒体级。按 thread.rs 构造形态
    /// 用同模块私有字段直填。
    fn thread_with_queue(
        items: Vec<QueueItemData>,
    ) -> (PlaybackThread, UnboundedReceiver<PlaybackEvent>) {
        let queue = Arc::new(RwLock::new(Arc::new(items)));
        let (storage_tx, _storage_rx) = watch::channel(PlaybackSessionData::default());
        let queue_manager = QueueManager::new(
            queue,
            PlaybackSettings::default(),
            PlaybackSessionData::default(),
            storage_tx,
        );
        let (events_tx, events_rx) = unbounded_channel();
        let thread = PlaybackThread {
            playback_settings: PlaybackSettings::default(),
            commands_rx: unbounded_channel().1,
            events_tx: events_tx.clone(),
            last_timestamp: u64::MAX,
            last_mixing: false,
            manual_mix:None,
            #[cfg(feature = "online_sources")]
            pending_online_open: None,
            #[cfg(feature = "online_sources")]
            online_open_workers: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            last_broadcast_timestamp: u64::MAX,
            position_broadcast_active: true,
            core_history: None,
            core_power: None,
            engine: AudioEngine::new(events_tx, spectrum_tap().0),
            queue: queue_manager,
            initial_volume: 1.0,
            core_revision:1,
            core_volume:1.0,
            rg_auto_hint: ReplayGainAutoHint::PreferTrack,
            last_track_gain: None,
            last_album_gain: None,
            last_track_peak: None,
            last_album_peak: None,
            duration_ms: None,
            stop_after_current: false,
            endless: EndlessState::default(),
            no_progress_cycles: 0,
            consecutive_failures: 0,
            error_skip_at: None,
            error_waiting_endless: false,
            pending_command: None,
            command_batch: Vec::new(),
            #[cfg(feature = "online_sources")]
            initial_online_open: false,
            #[cfg(feature = "online_sources")]
            last_source_check: Instant::now(),
            #[cfg(feature = "online_sources")]
            restored_online_path: None,
        };
        (thread, events_rx)
    }

    /// 建临时目录并写入 count 个有效 wav 条目。TestDir 句柄必须随条目存活到
    /// 测试结束（Drop 即删目录），故一并返回。
    fn wav_dir_items(prefix: &str, count: usize) -> (TestDir, Vec<QueueItemData>) {
        let dir = TestDir::new(prefix);
        let items = (0..count)
            .map(|i| {
                let path = dir.join(&format!("t{i}.wav"));
                write_wav_i16(&path, 44_100, 2, &[0_i16; 1_024 * 2]);
                QueueItemData::new(path, None, None)
            })
            .collect();
        (dir, items)
    }

    #[test]
    fn relative_volume_accumulates_in_command_order_and_rejects_invalid_input() {
        use crate::core_control::CoreRequest;
        let _lock = engine_lock();
        let (mut thread, _events) = thread_with_queue(Vec::new());
        let (tx, rx) = unbounded_channel();
        thread.commands_rx = rx;
        tx.send(PlaybackCommand::SetVolume(0.8)).unwrap();
        for _ in 0..6 { tx.send(PlaybackCommand::AdjustVolume(0.05)).unwrap(); }
        for _ in 0..3 { tx.send(PlaybackCommand::AdjustVolume(-0.05)).unwrap(); }
        // Saturation applies at each actual key press, not once to the net sum.
        tx.send(PlaybackCommand::AdjustVolume(f64::NAN)).unwrap();
        let (bad, reply) = CoreRequest::new(None,None,Some(PlaybackCommand::AdjustVolume(2.)));
        tx.send(PlaybackCommand::CoreRequest(bad)).unwrap();
        thread.command_intake();
        assert!((thread.core_volume - 0.85).abs() < 1e-9);
        assert!(!reply.recv_timeout(Duration::from_secs(1)).unwrap().accepted);
        tx.send(PlaybackCommand::AdjustVolume(-1.)).unwrap();
        tx.send(PlaybackCommand::AdjustVolume(0.05)).unwrap();
        let (snapshot,reply)=CoreRequest::new(None,None,None);
        tx.send(PlaybackCommand::CoreRequest(snapshot)).unwrap();
        thread.command_intake();
        let snapshot=reply.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(snapshot.accepted);
        assert!((snapshot.volume - 0.05).abs() < 1e-9);
    }

    #[test]
    fn queued_play_pause_toggles_use_actual_playback_state() {
        let _lock = engine_lock();
        configure_dummy_device(44_100, "S16", 2);
        register_test_media_providers();
        let dir = TestDir::new("lf-relative-toggle");
        let path = dir.join("diagnostic.wav");
        write_wav_i16(&path, 44_100, 2, &vec![0_i16; 44_100 * 2 * 3]);
        let (mut thread, _events)=thread_with_queue(vec![QueueItemData::new(path,None,None)]);
        thread.engine.initialize().unwrap();
        let (tx,rx)=unbounded_channel();
        thread.commands_rx=rx;
        for _ in 0..3 { tx.send(PlaybackCommand::TogglePlayPause).unwrap(); }
        thread.command_intake();
        assert_eq!(thread.state(),PlaybackState::Playing);
        for _ in 0..2 { tx.send(PlaybackCommand::TogglePlayPause).unwrap(); }
        thread.command_intake();
        assert_eq!(thread.state(),PlaybackState::Playing);
        tx.send(PlaybackCommand::TogglePlayPause).unwrap();
        thread.command_intake();
        assert_eq!(thread.state(),PlaybackState::Paused);
    }

    #[test]
    fn actual_current_and_prepared_decoders_hold_media_write_lease() {
        use meliora_core::media::local_write_lease::{try_writer,WriteLeaseError};
        let _lock=engine_lock();
        configure_dummy_device(44_100,"S16",2);
        register_test_media_providers();
        let (_dir,items)=wav_dir_items("lf-decoder-write-lease",1);
        let path=items[0].get_path().clone();
        let (mut thread,_rx)=thread_with_queue(items);
        thread.engine.initialize().unwrap();
        thread.engine.prepare_next(&path,None);
        let deadline=Instant::now()+Duration::from_secs(2);
        loop {
            if let Some(report)=thread.engine.poll_prepared(){assert!(report.succeeded);break;}
            assert!(Instant::now()<deadline,"prepare timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(try_writer(&path),Err(WriteLeaseError::Busy)));
        // Attaching the actual prepared stream transfers the reader lease.
        thread.engine.open(&path,false,None).unwrap();
        assert!(matches!(try_writer(&path),Err(WriteLeaseError::Busy)));
        thread.engine.stop();
        thread.engine.drop_prepared();
        assert!(try_writer(&path).is_ok());
    }

    #[test]
    fn local_edit_handoff_releases_and_resumes_playing_paused_and_preloaded_tracks() {
        use crate::events::LocalEditReleaseReply;
        use meliora_core::media::local_write_lease::{WriteLeaseError, try_writer};
        let _lock = engine_lock();
        configure_dummy_device(44_100, "S16", 2);
        register_test_media_providers();

        let dir = TestDir::new("lf-local-edit-handoff");
        let track_a = dir.join("a.wav");
        let track_b = dir.join("b.wav");
        write_wav_i16(&track_a, 44_100, 2, &vec![100_i16; 44_100 * 2 * 4]);
        write_wav_i16(&track_b, 44_100, 2, &vec![100_i16; 44_100 * 2 * 4]);

        let item_a = QueueItemData::new(track_a.clone(), Some(1), None);
        let item_b = QueueItemData::new(track_b.clone(), Some(2), None);
        let uid_a = item_a.uid();
        let (mut thread, _rx) = thread_with_queue(vec![item_a, item_b]);
        thread.engine.initialize().unwrap();
        let (tx, rx) = unbounded_channel();
        thread.commands_rx = rx;

        // 1) Playing track A with preloaded track B.
        thread.jump(0);
        thread.seek(1.5);
        assert_eq!(thread.state(), PlaybackState::Playing);
        thread.engine.prepare_next(&track_b, None);
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(report) = thread.engine.poll_prepared() {
                assert!(report.succeeded);
                break;
            }
            assert!(Instant::now() < deadline, "prepare timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(try_writer(&track_a), Err(WriteLeaseError::Busy)));
        assert!(matches!(try_writer(&track_b), Err(WriteLeaseError::Busy)));

        // Releasing preloaded track B drops prepared without stopping track A.
        let (reply_b, rx_b) = LocalEditReleaseReply::channel();
        tx.send(PlaybackCommand::ReleaseLocalMediaForEdit {
            path: track_b.clone(),
            reply: reply_b,
        })
        .unwrap();
        thread.command_intake();
        let tok_b = rx_b.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(!tok_b.released_current);
        assert_eq!(thread.state(), PlaybackState::Playing);
        assert!(try_writer(&track_b).is_ok());

        // 2) Releasing active playing track A stops decoder & releases lease, then resumes playing at ~1500ms.
        let (reply_a, rx_a) = LocalEditReleaseReply::channel();
        tx.send(PlaybackCommand::ReleaseLocalMediaForEdit {
            path: track_a.clone(),
            reply: reply_a,
        })
        .unwrap();
        thread.command_intake();
        let tok_a = rx_a.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(tok_a.released_current);
        assert_eq!(tok_a.expected_uid, Some(uid_a));
        assert!(!tok_a.paused);
        assert!(tok_a.position_ms.abs_diff(1500) <= 60);
        assert_eq!(thread.state(), PlaybackState::Stopped);
        assert!(try_writer(&track_a).is_ok());

        tx.send(PlaybackCommand::ResumeLocalMediaAfterEdit {
            path: track_a.clone(),
            expected_uid: tok_a.expected_uid,
            position_ms: tok_a.position_ms,
            paused: tok_a.paused,
        })
        .unwrap();
        thread.command_intake();
        assert_eq!(thread.state(), PlaybackState::Playing);
        assert!(
            thread
                .engine
                .position_ms()
                .unwrap()
                .abs_diff(tok_a.position_ms)
                <= 60
        );

        // 3) Paused track A stays paused at the same position after release + resume.
        thread.pause();
        assert_eq!(thread.state(), PlaybackState::Paused);
        let (reply_p, rx_p) = LocalEditReleaseReply::channel();
        tx.send(PlaybackCommand::ReleaseLocalMediaForEdit {
            path: track_a.clone(),
            reply: reply_p,
        })
        .unwrap();
        thread.command_intake();
        let tok_p = rx_p.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(tok_p.released_current);
        assert!(tok_p.paused);
        assert!(try_writer(&track_a).is_ok());

        // Mismatched UID must NOT resume.
        tx.send(PlaybackCommand::ResumeLocalMediaAfterEdit {
            path: track_a.clone(),
            expected_uid: Some(uid_a.wrapping_add(999)),
            position_ms: tok_p.position_ms,
            paused: tok_p.paused,
        })
        .unwrap();
        thread.command_intake();
        assert_eq!(thread.state(), PlaybackState::Stopped);

        // Matching UID restores Paused state & position.
        tx.send(PlaybackCommand::ResumeLocalMediaAfterEdit {
            path: track_a.clone(),
            expected_uid: tok_p.expected_uid,
            position_ms: tok_p.position_ms,
            paused: tok_p.paused,
        })
        .unwrap();
        thread.command_intake();
        assert_eq!(thread.state(), PlaybackState::Paused);
        assert!(
            thread
                .engine
                .position_ms()
                .unwrap()
                .abs_diff(tok_p.position_ms)
                <= 60
        );
    }

    #[test]
    fn core_queue_revision_is_checked_by_playback_thread_before_index_mutation(){
        use crate::core_control::CoreRequest;
        let (_dir,items)=wav_dir_items("lf-core-revision",3);
        let original_uids:Vec<_>=items.iter().map(|item|item.uid()).collect();
        let (mut thread,_events)=thread_with_queue(items);
        let (tx,rx)=unbounded_channel();thread.commands_rx=rx;
        let mut request=|thread:&mut PlaybackThread,revision,command|{
            let (req,result)=CoreRequest::new(revision,None,command);
            tx.send(PlaybackCommand::CoreRequest(req)).unwrap();
            thread.command_intake();result.recv_timeout(Duration::from_secs(1)).unwrap()
        };
        let before=request(&mut thread,None,None);
        assert_eq!(before.queue_revision,1);assert_eq!(before.queue.len(),3);
        let removed=request(&mut thread,Some(before.queue_revision),Some(PlaybackCommand::RemoveItem(1)));
        assert!(removed.accepted);assert!(removed.queue_revision>before.queue_revision);
        assert_eq!(removed.queue.iter().map(|q|q.uid()).collect::<Vec<_>>(),vec![original_uids[0],original_uids[2]]);
        let stale=request(&mut thread,Some(before.queue_revision),Some(PlaybackCommand::RemoveItem(0)));
        assert!(!stale.accepted);assert_eq!(stale.queue_revision,removed.queue_revision);
        assert_eq!(stale.queue.iter().map(|q|q.uid()).collect::<Vec<_>>(),vec![original_uids[0],original_uids[2]]);
        // A reconnect receives the authoritative queue and not a caller-side copy.
        let reconnected=request(&mut thread,None,None);assert_eq!(reconnected.queue_revision,removed.queue_revision);
    }

    #[cfg(feature = "listenfree_source_smoke")]
    #[test]
    fn opaque_marker_prepares_attaches_seeks_and_cancels_without_url_writeback() {
        use std::{io::{Read, Write}, net::TcpListener, sync::atomic::{AtomicBool, AtomicUsize, Ordering}, time::Duration};
        use meliora_core::media::http_source::MediaAccess;
        let _lock = engine_lock();
        configure_dummy_device(44_100, "S16", 2);
        register_test_media_providers();
        let (dir, items) = wav_dir_items("lf-opaque-marker", 1);
        let path = dir.join("diagnostic.wav");
        // Diagnostic, nonmusical alternating PCM. No external audio.
        let pcm: Vec<i16> = (0..44100*16*2).map(|n| if n % 101 < 50 { 300 } else { -300 }).collect();
        write_wav_i16(&path, 44100, 2, &pcm);
        let bytes = std::fs::read(path).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let cancelled = Arc::new(AtomicBool::new(false));
        struct StopServer(Arc<AtomicBool>);
        impl Drop for StopServer { fn drop(&mut self) { self.0.store(true, Ordering::Relaxed); } }
        let _stop = StopServer(cancelled.clone());
        let requests = Arc::new(AtomicUsize::new(0));
        let worker_requests = requests.clone();
        let expired_requests = Arc::new(AtomicUsize::new(0));
        let worker_expired = expired_requests.clone();
        let worker = std::thread::spawn(move || {
            while !cancelled.load(Ordering::Relaxed) {
                let (mut conn, _) = match listener.accept() {
                    Ok(x) => x,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(2)); continue;
                    }
                    Err(e) => panic!("diagnostic listener: {e}"),
                };
                conn.set_nonblocking(false).unwrap();
                conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                conn.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut req = Vec::new();
                while req.len() < 8192 && !req.ends_with(b"\r\n\r\n") {
                    let mut b = [0];
                    if conn.read_exact(&mut b).is_err() { break; }
                    req.push(b[0]);
                }
                let req = String::from_utf8_lossy(&req);
                if req.starts_with("GET /expired.flac ") {
                    let status = if worker_expired.fetch_add(1, Ordering::SeqCst) == 0 {
                        "403 Forbidden"
                    } else {
                        "410 Gone"
                    };
                    let _ = write!(conn, "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    continue;
                }
                if !req.starts_with("GET /fresh.flac ") { continue; }
                let offset = req.lines().find_map(|l| {
                    let l = l.to_ascii_lowercase();
                    l.strip_prefix("range: bytes=")?.split('-').next()?.parse::<usize>().ok()
                }).unwrap_or(0);
                if offset >= bytes.len() { continue; }
                worker_requests.fetch_add(1, Ordering::Relaxed);
                let _ = write!(conn, "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/wav\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", offset, bytes.len()-1, bytes.len(), bytes.len()-offset);
                let _ = conn.write_all(&bytes[offset..]);
            }
        });
        let local = items[0].get_path().clone();
        let (mut thread, _rx) = thread_with_queue(items);
        thread.engine.initialize().unwrap();
        thread.engine.open(&local, false, None).unwrap();
        let marker = PathBuf::from("https://listenfree.invalid/lx-v1/diagnostic");
        let reject = Arc::new(|| panic!("legacy hook must never be called for an opaque marker"));
        thread.engine.prepare_next(&marker, Some(OnlineRefresh { access: MediaAccess::Legacy, retry: reject }));
        let deadline = Instant::now() + Duration::from_secs(2);
        let denied = loop {
            if let Some(report) = thread.engine.poll_prepared() { break report; }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(!denied.succeeded);
        thread.engine.clear_prepare_failure_cooldown();
        use super::media_controller::{MediaController, OpenPurpose};
        let expired = PathBuf::from(format!("{origin}/expired.flac"));
        let url = PathBuf::from(format!("{origin}/fresh.flac"));
        let access = MediaAccess::Fixture { origin };
        // An explicit denial and a cancelled preparation cannot invoke the
        // resolver. An unchanged transport cannot issue a second GET.
        for cancelled in [false, true] {
            assert!(MediaController::open_stream_with_transport(
                &expired, Some(Arc::new(|| panic!("forbidden renewal"))),
                OpenPurpose::Prepare, access.clone(), Some(&AtomicBool::new(cancelled)),
            ).is_err());
        }
        let same = expired.clone();
        assert!(MediaController::open_stream(
            &expired, Some(Arc::new(move || Some(same.clone()))),
            OpenPurpose::Playback, access.clone(),
        ).is_err());
        assert_eq!(expired_requests.load(Ordering::SeqCst), 3);

        // The first signed transport is already gone before the initial GET.
        // Preparation renews it once. Attach must consume the renewed stream.
        let resolves = Arc::new(AtomicUsize::new(0));
        let count = resolves.clone();
        let retry = Arc::new(move || {
            let n = count.fetch_add(1, Ordering::Relaxed);
            Some(if n == 0 { expired.clone() } else { url.clone() })
        });
        let hook = OnlineRefresh { access, retry };
        thread.engine.prepare_next(&marker, Some(hook.clone()));
        let deadline = Instant::now() + Duration::from_secs(8);
        let report = loop {
            if let Some(r) = thread.engine.poll_prepared() { break r; }
            assert!(Instant::now() < deadline, "prepared stream never returned");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(report.succeeded);
        assert_eq!(report.requested, marker);
        assert_eq!(report.path, marker);
        assert_eq!(resolves.load(Ordering::Relaxed), 2);
        thread.engine.open(&marker, false, Some(hook.clone())).unwrap();
        assert_eq!(thread.engine.current_path(), Some(marker.as_path()));
        assert_eq!(resolves.load(Ordering::Relaxed), 2, "prepared attach must not re-resolve");
        thread.engine.seek(1.0).unwrap();
        crate::tests::harness::run_to_eof(&mut thread.engine, 5000);
        assert!(requests.load(Ordering::Relaxed) > 0);

        // The same exact one-shot renewal applies to a cold marker open.
        thread.engine.stop();
        resolves.store(0, Ordering::Relaxed);
        thread.engine.open(&marker, false, Some(hook.clone())).unwrap();
        assert_eq!(thread.engine.current_path(), Some(marker.as_path()));
        assert_eq!(resolves.load(Ordering::Relaxed), 2);
        thread.engine.prepare_next(&marker, Some(hook.clone()));
        thread.engine.drop_prepared();
        assert!(thread.engine.poll_prepared().is_none());
        assert!(!thread.engine.is_next_prepared());
        thread.engine.stop();
        thread.engine.open(&local, false, None).unwrap();
        assert_eq!(thread.engine.current_path(), Some(local.as_path()));
        thread.engine.stop();

        // The exact synthetic HTTP decoder is the incoming half of the real
        // smart mixing engine: one authorized resolution, four seconds of
        // PCM overlap, no duplicate prefix, no transport URL in the queue.
        let current:Vec<i16>=(0..44_100*12).flat_map(|_|[12000,0]).collect();
        write_wav_i16(&local,44_100,2,&current);
        thread.engine.update_settings(&PlaybackSettings{smart_transition:true,..Default::default()});
        thread.engine.open(&local,false,None).unwrap();
        let before=resolves.load(Ordering::Relaxed);
        // A preceding explicit cancellation deliberately retains the two
        // second preparation cooldown. Just like the product loop, wait for
        // the guard rather than making a one-shot request during cooldown.
        let retry_deadline=Instant::now()+Duration::from_secs(4);
        while thread.engine.prepare_rejected(&marker){
            assert!(Instant::now()<retry_deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        thread.engine.prepare_next_with_head(&marker,Some(hook.clone()),true);
        let deadline=Instant::now()+Duration::from_secs(10);
        loop{
            if let Some(report)=thread.engine.poll_prepared(){assert!(report.succeeded);break;}
            assert!(Instant::now()<deadline);std::thread::sleep(Duration::from_millis(5));
        }
        assert!(thread.engine.smart_manual(&marker,12000));
        crate::tests::harness::run_to_eof(&mut thread.engine,100_000);
        let mixed=thread.engine.smart_mix_frames();
        println!("authorized HTTP fixture manual overlap: {mixed} decoded frames");
        assert_eq!(mixed,44_100*4);
        assert_eq!(thread.engine.smart_consumed_head_for_test(),44_100*4);
        thread.engine.open(&marker,true,Some(hook.clone())).unwrap();
        assert_eq!(thread.engine.current_path(),Some(marker.as_path()));
        assert_eq!(resolves.load(Ordering::Relaxed),before+1);
        assert!(thread.engine.position_ms().unwrap_or(0)>=3900);
        thread.engine.stop();

        // A revoked incoming authority is checked before another device
        // consume, even while A is still a local file. This explicitly
        // injected grant loss exercises the real pipeline teardown.
        thread.engine.open(&local,false,None).unwrap();
        thread.engine.clear_prepare_failure_cooldown();
        thread.engine.prepare_next_with_head(&marker,Some(hook.clone()),true);
        let deadline=Instant::now()+Duration::from_secs(10);
        loop{
            if let Some(report)=thread.engine.poll_prepared(){assert!(report.succeeded);break;}
            assert!(Instant::now()<deadline);std::thread::sleep(Duration::from_millis(5));
        }
        assert!(thread.engine.smart_manual(&marker,12000));
        for _ in 0..1000{
            let _=thread.engine.process_cycle();
            if thread.engine.smart_mixing(){break;}
        }
        assert!(thread.engine.smart_mixing());
        thread.engine.revoke_prepared_access_for_test();
        let _=thread.engine.process_cycle();
        assert!(!thread.engine.smart_mixing());
        assert!(!thread.engine.is_next_prepared());
        assert_eq!(thread.engine.current_path(),Some(local.as_path()));
        thread.engine.stop();

        // The remote decoder's actual 16-second duration now drives a
        // natural six-second overlap into a local successor. No second
        // remote tail decoder or provider resolution is started.
        let before=resolves.load(Ordering::Relaxed);
        thread.engine.open(&marker,false,Some(hook.clone())).unwrap();
        assert_eq!(resolves.load(Ordering::Relaxed),before+1);
        thread.engine.prepare_next_with_head(&local,None,true);
        let deadline=Instant::now()+Duration::from_secs(10);
        loop{
            if let Some(report)=thread.engine.poll_prepared(){assert!(report.succeeded);break;}
            assert!(Instant::now()<deadline);std::thread::sleep(Duration::from_millis(5));
        }
        let mut eof=false;
        for _ in 0..100_000{
            thread.engine.smart_tick(16000,Some(&local),true);
            match thread.engine.process_cycle(){
                EngineCycleResult::Eof=>{eof=true;break;}
                EngineCycleResult::Continue|EngineCycleResult::NothingToDo|EngineCycleResult::DeviceBackoff=>{}
                other=>panic!("unexpected HTTP blend state: {other:?}"),
            }
        }
        assert!(eof);
        let mixed=thread.engine.smart_mix_frames();
        println!("authorized HTTP fixture natural overlap: {mixed} decoded frames");
        assert_eq!(mixed,44_100*6);
        assert_eq!(resolves.load(Ordering::Relaxed),before+1);
        thread.engine.open(&local,true,None).unwrap();
        assert!(thread.engine.position_ms().unwrap_or(0)>=5900);
        thread.engine.stop();
        drop(_stop);
        worker.join().unwrap();
    }

    #[cfg(feature = "online_sources")]
    #[test]
    fn restricted_queue_identity_cannot_be_prepared_or_opened_as_local_file() {
        use meliora_core::{media::http_source::MediaAccess, online_sources::OnlineIdentity};
        register_test_media_providers();
        let (_dir, mut items) = wav_dir_items("lf-restricted-media", 2);
        let path = items[1].get_path().clone();
        items[1] = items[1]
            .clone()
            .with_online_identity(OnlineIdentity::ListenFreeSource {
                script_id: "unapproved-script".into(),
                source: "kw".into(),
                track_id: "synthetic".into(),
                quality: "flac".into(),
            });
        let (mut thread, _events_rx) = thread_with_queue(items);
        thread.queue.jump(0);
        let hook = thread.build_prepare_refresh(&path).unwrap();
        assert_eq!(hook.access, MediaAccess::Denied);
        thread.handle_prepared_report(PrepareReport {
            requested: path.clone(),
            path: PathBuf::from("https://unrelated.example.com/changed"),
            succeeded: true,
            access: MediaAccess::Legacy,
        });
        assert_eq!(
            thread.queue.peek_next_path().as_deref(),
            Some(path.as_path())
        );
        thread.queue.jump(1);
        let err = thread.open_with_resampler(&path, false).unwrap_err();
        assert!(err.to_string().contains("media access denied"), "{err}");
    }


    #[cfg(feature = "online_sources")]
    #[test]
    fn cancelled_foreground_refresh_drops_waiting_future() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let cancel = Arc::new(AtomicBool::new(false));
        let stopped = Arc::new(AtomicBool::new(false));
        struct DropMark(Arc<AtomicBool>);
        impl Drop for DropMark {
            fn drop(&mut self) { self.0.store(true, Ordering::Release); }
        }
        let mark = DropMark(stopped.clone());
        let signal = cancel.clone();
        let worker = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            signal.store(true, Ordering::Release);
        });
        let start = Instant::now();
        let result = meliora_core::RUNTIME.block_on(refresh_with_cancel(async move {
            let _mark = mark;
            std::future::pending::<()>().await;
        }, Some(&cancel)));
        worker.join().unwrap();
        assert!(result.is_err());
        assert!(stopped.load(Ordering::Acquire));
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[cfg(feature = "listenfree_source_smoke")]
    #[test]
    fn foreground_online_open_does_not_block_pause_or_local_jump() {
        use meliora_core::media::http_source::MediaAccess;
        use std::sync::{Condvar, Mutex, atomic::Ordering};
        let _lock = engine_lock();
        configure_dummy_device(44_100, "S16", 2);
        register_test_media_providers();
        let (_dir, mut items) = wav_dir_items("lf-pending-online", 1);
        let local = items[0].get_path().clone();
        let marker = PathBuf::from("https://listenfree.invalid/lx-v1/diagnostic");
        items.insert(0, QueueItemData::new(marker.clone(), None, None));
        let (mut thread, mut events) = thread_with_queue(items);
        let (tx, rx) = unbounded_channel();
        thread.commands_rx = rx;
        thread.engine.initialize().unwrap();
        thread.playback_settings.default_mode = Some(PlaybackMode::LoopAll);
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        // A resolver that is still waiting when user sends commands. The
        // fixture's result is not fetched after cancellation.
        let begin = |thread: &mut PlaybackThread| {
            assert!(matches!(thread.queue.jump(0), JumpResult::Jumped { .. }));
            let uid = thread.current_queue_uid().unwrap();
            let (started_tx, started_rx) = std::sync::mpsc::sync_channel(1);
            let gate = gate.clone();
            thread.start_online_open(uid, &marker, OnlineRefresh {
                access: MediaAccess::Fixture { origin: "http://127.0.0.1:1".into() },
                retry: Arc::new(move || {
                    let _ = started_tx.try_send(());
                    let (lock, cv) = &*gate;
                    let _guard = cv.wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(5), |ready| !*ready).unwrap();
                    Some(PathBuf::from("http://127.0.0.1:1/fresh.flac"))
                }),
            });
            started_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        };
        begin(&mut thread);
        assert_eq!(thread.state(), PlaybackState::Playing);
        assert_eq!(thread.engine.state(), EngineState::Idle);

        let (req, reply) = crate::core_control::CoreRequest::new(None, None, Some(PlaybackCommand::TogglePlayPause));
        tx.send(PlaybackCommand::CoreRequest(req)).unwrap();
        let started = Instant::now();
        thread.command_intake();
        assert!(started.elapsed() < Duration::from_secs(1), "pause waited for resolver");
        let paused = reply.recv_timeout(Duration::from_millis(250)).unwrap();
        assert!(paused.accepted);
        assert_eq!(paused.playback_state, PlaybackState::Stopped);
        assert!(thread.pending_online_open.is_none());

        begin(&mut thread);
        let (req, reply) = crate::core_control::CoreRequest::new(None, None, Some(PlaybackCommand::Jump(1)));
        tx.send(PlaybackCommand::CoreRequest(req)).unwrap();
        let started = Instant::now();
        thread.command_intake();
        assert!(started.elapsed() < Duration::from_secs(1), "local jump waited for resolver");
        let switched = reply.recv_timeout(Duration::from_millis(250)).unwrap();
        assert!(switched.accepted);
        assert_eq!(switched.current_path.as_ref(), Some(&local));
        assert!(thread.pending_online_open.is_none());
        assert_eq!(thread.state(), PlaybackState::Playing);

        let (lock, cv) = &*gate;
        *lock.lock().unwrap() = true;
        cv.notify_all();
        let deadline = Instant::now() + Duration::from_secs(1);
        while thread.online_open_workers.load(Ordering::Acquire) != 0 {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        while events.try_recv().is_ok() {}
        thread.service_online_open();
        assert_eq!(thread.engine.current_path(), Some(local.as_path()));
        assert!(events.try_recv().is_err(), "late resolver must not publish stale events");
    }

    #[cfg(feature = "listenfree_source_smoke")]
    #[test]
    fn foreground_resolution_failure_uses_existing_skip_and_stop_policy() {
        use meliora_core::media::http_source::MediaAccess;
        let _lock = engine_lock();
        configure_dummy_device(44_100, "S16", 2);
        register_test_media_providers();
        let (_dir, mut items) = wav_dir_items("lf-pending-failure", 1);
        let local = items[0].get_path().clone();
        let marker = PathBuf::from("https://listenfree.invalid/lx-v1/diagnostic");
        items.insert(0, QueueItemData::new(marker.clone(), None, None));
        let (mut thread, mut events) = thread_with_queue(items);
        thread.engine.initialize().unwrap();
        thread.playback_settings.default_mode = Some(PlaybackMode::LoopAll);
        thread.playback_settings.skip_on_error = true;
        assert!(matches!(thread.queue.jump(0), JumpResult::Jumped { .. }));
        thread.start_online_open(thread.current_queue_uid().unwrap(), &marker, OnlineRefresh {
            access: MediaAccess::Fixture { origin: "http://127.0.0.1:1".into() },
            retry: Arc::new(|| None),
        });
        let deadline = Instant::now() + Duration::from_secs(1);
        while thread.pending_online_open.is_some() {
            thread.service_online_open();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(thread.state(), PlaybackState::Stopped);
        assert_eq!(thread.consecutive_failures, 1);
        let skip_at = thread.error_skip_at.expect("eligible failure schedules a skip");
        thread.service_error_skip(skip_at);
        assert_eq!(thread.engine.current_path(), Some(local.as_path()));
        assert_eq!(thread.state(), PlaybackState::Playing);

        // Without skip, report the failed selection rather than loading forever.
        thread.playback_settings.skip_on_error = false;
        assert!(matches!(thread.queue.jump(0), JumpResult::Jumped { .. }));
        thread.start_online_open(thread.current_queue_uid().unwrap(), &marker, OnlineRefresh {
            access: MediaAccess::Fixture { origin: "http://127.0.0.1:1".into() },
            retry: Arc::new(|| None),
        });
        let deadline = Instant::now() + Duration::from_secs(1);
        while thread.pending_online_open.is_some() {
            thread.service_online_open();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(thread.state(), PlaybackState::Stopped);
        assert!(thread.error_skip_at.is_none());
        assert!(std::iter::from_fn(|| events.try_recv().ok())
            .any(|event| matches!(event, PlaybackEvent::PlaybackFailed { device: false, .. })));
    }


    #[cfg(feature = "listenfree_source_smoke")]
    #[test]
    fn foreground_online_open_resolves_real_fixture_and_attaches_once() {
        use meliora_core::online_sources::lx_fixture;
        use std::{
            io::{Read, Write}, net::TcpListener,
            sync::atomic::{AtomicBool, AtomicUsize, Ordering},
        };
        let Some(exe) = std::env::var_os("LISTENFREE_TEST_SOURCEHOST") else {
            eprintln!("fixture SourceHost not supplied; run with LISTENFREE_TEST_SOURCEHOST");
            return;
        };
        let _lock = engine_lock();
        configure_dummy_device(44_100, "S16", 2);
        register_test_media_providers();
        let (dir, _) = wav_dir_items("lf-foreground-success", 1);
        let wave = dir.join("test.wav");
        write_wav_i16(&wave, 44_100, 2, &vec![123i16; 44_100 * 4]);
        let bytes = std::fs::read(wave).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        lx_fixture::install_fixture(PathBuf::from(exe), &origin).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_worker = stop.clone();
        let resolve_count = Arc::new(AtomicUsize::new(0));
        let count = resolve_count.clone();
        let answer = serde_json::json!({"url": format!("{origin}/fresh.flac")}).to_string();
        let server = std::thread::spawn(move || {
            while !stop_worker.load(Ordering::Acquire) {
                let (mut conn, _) = match listener.accept() {
                    Ok(c) => c,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(2)); continue;
                    }
                    Err(e) => panic!("fixture accept: {e}"),
                };
                conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                conn.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut request = Vec::new();
                while request.len() < 8192 && !request.ends_with(b"\r\n\r\n") {
                    let mut b = [0];
                    if conn.read_exact(&mut b).is_err() { break; }
                    request.push(b[0]);
                }
                let request = String::from_utf8_lossy(&request);
                if request.starts_with("GET /resolve ") {
                    count.fetch_add(1, Ordering::AcqRel);
                    std::thread::sleep(Duration::from_millis(200));
                    let _ = write!(conn, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", answer.len(), answer);
                } else if request.starts_with("GET /fresh.flac ") {
                    let offset = request.lines().find_map(|l| {
                        let l = l.to_ascii_lowercase();
                        l.strip_prefix("range: bytes=")?.split('-').next()?.parse::<usize>().ok()
                    }).unwrap_or(0);
                    if offset < bytes.len() {
                        let _ = write!(conn, "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/wav\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", offset, bytes.len()-1, bytes.len(), bytes.len()-offset);
                        let _ = conn.write_all(&bytes[offset..]);
                    }
                }
            }
        });
        struct StopOnDrop(Arc<AtomicBool>);
        impl Drop for StopOnDrop { fn drop(&mut self) { self.0.store(true, Ordering::Release); } }
        let stop_on_drop = StopOnDrop(stop);
        let marker = PathBuf::from("https://listenfree.invalid/lx-v1/foreground-fixture");
        let item = QueueItemData::new(marker.clone(), None, None)
            .with_online_identity(lx_fixture::fixture_identity());
        let (mut thread, mut events) = thread_with_queue(vec![item]);
        let (tx, rx) = unbounded_channel();
        thread.commands_rx = rx;
        thread.engine.initialize().unwrap();
        let (req, reply) = crate::core_control::CoreRequest::new(None, None, Some(PlaybackCommand::Jump(0)));
        tx.send(PlaybackCommand::CoreRequest(req)).unwrap();
        thread.command_intake();
        let response = reply.recv_timeout(Duration::from_millis(250)).unwrap();
        assert!(response.accepted);
        assert_eq!(response.current_path.as_ref(), Some(&marker));
        assert!(thread.pending_online_open.is_some());
        assert_eq!(thread.engine.state(), EngineState::Idle);
        let deadline = Instant::now() + Duration::from_secs(10);
        while thread.pending_online_open.is_some() {
            thread.service_online_open();
            assert!(Instant::now() < deadline, "foreground fixture did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(thread.engine.state(), EngineState::Playing);
        assert_eq!(thread.engine.current_path(), Some(marker.as_path()));
        assert_eq!(resolve_count.load(Ordering::Acquire), 1, "attach must not resolve again");
        assert_eq!(thread.duration_ms, Some(2000));
        assert_eq!(std::iter::from_fn(|| events.try_recv().ok())
            .filter(|event| matches!(event, PlaybackEvent::SongChanged(_))).count(), 1);
        assert_eq!(thread.queue.current_path(), Some(marker));
        thread.stop();
        drop(stop_on_drop);
        server.join().unwrap();
    }

    /// 收取事件流里首个 SongChanged 与首个 QueuePositionChanged 的到达序号。
    fn event_order(
        events_rx: &mut UnboundedReceiver<PlaybackEvent>,
    ) -> (Option<usize>, Option<usize>, Option<usize>) {
        let mut order = 0;
        let (mut song, mut position, mut position_value) = (None, None, None);
        while let Ok(event) = events_rx.try_recv() {
            match event {
                PlaybackEvent::SongChanged(_) if song.is_none() => song = Some(order),
                PlaybackEvent::QueuePositionChanged(idx) if position.is_none() => {
                    position = Some(order);
                    position_value = Some(idx);
                }
                _ => {}
            }
            order += 1;
        }
        (song, position, position_value)
    }

    #[test]
    fn restore_session_seeks_before_playback_and_preserves_pause() {
        register_test_media_providers();
        let dir = TestDir::new("lf-resume-position");
        let path = dir.join("t.wav");
        write_wav_i16(&path, 44_100, 2, &vec![100_i16; 44_100 * 2 * 4]);
        for (autoplay, offset, expected_ms) in [
            (false, Some((1500, 4000)), 1500),
            (true, Some((1500, 4000)), 1500),
            (false, None, 0),
            (false, Some((1500, 9000)), 0),
        ] {
            let (mut thread, _) = thread_with_queue(vec![QueueItemData::new(path.clone(), None, None)]);
            thread.restore_session(0, offset, autoplay);
            assert_eq!(thread.queue.current_position(), Some(0));
            assert_eq!(thread.state(), if autoplay { PlaybackState::Playing } else { PlaybackState::Paused });
            assert!(thread.engine.position_ms().unwrap().abs_diff(expected_ms) <= 30);
        }
    }

    #[test]
    fn activate_track_reuses_current_without_restarting_and_appends_only_new_songs() {
        register_test_media_providers();
        let dir = TestDir::new("lf-activate-track");
        let items: Vec<_> = (0..3).map(|i| {
            let path = dir.join(&format!("t{i}.wav"));
            write_wav_i16(&path, 44_100, 2, &vec![100_i16; 44_100 * 2 * 4]);
            QueueItemData::new(path, Some(i), None)
        }).collect();
        let (mut thread, mut events) = thread_with_queue(items[..2].to_vec());
        thread.activate_track(items[1].clone(), None);
        assert_eq!(thread.queue.current_position(), Some(1));
        assert_eq!(thread.queue.len(), 2);
        assert_eq!(thread.state(), PlaybackState::Playing);
        let (song, _, index) = event_order(&mut events);
        assert!(song.is_some());
        assert_eq!(index, Some(1));

        thread.seek(1.5);
        thread.pause();
        assert_eq!(thread.state(), PlaybackState::Paused);
        let position = thread.engine.position_ms().unwrap();
        assert!(position.abs_diff(1500) <= 30);
        while events.try_recv().is_ok() {}
        thread.activate_track(items[1].clone(), None);
        assert_eq!(thread.state(), PlaybackState::Playing);
        assert!(thread.engine.position_ms().unwrap().abs_diff(position) <= 30);
        assert!(event_order(&mut events).0.is_none(), "resume must not reopen");
        thread.activate_track(items[1].clone(), None);
        assert!(event_order(&mut events).0.is_none(), "playing song must not reopen");
        assert_eq!(thread.queue.len(), 2);

        thread.activate_track(items[2].clone(), None);
        assert_eq!(thread.queue.current_position(), Some(2));
        assert_eq!(thread.queue.len(), 3);
        assert!(event_order(&mut events).0.is_some());
        thread.activate_track(items[0].clone(), None);
        assert_eq!(thread.queue.current_position(), Some(0));
        assert_eq!(thread.queue.len(), 3);
        assert!(event_order(&mut events).0.is_some());
    }

    #[test]
    fn activate_track_replacement_deduplicates_and_respects_selection_even_under_shuffle() {
        register_test_media_providers();
        let (_dir, items) = wav_dir_items("lf-replace-track", 3);
        for shuffle in [false, true] {
            let (mut thread, mut events) = thread_with_queue(vec![items[2].clone()]);
            if shuffle { thread.set_shuffle(true); }
            thread.activate_track(items[1].clone(), Some(vec![
                items[0].clone(), items[0].clone(), items[1].clone(), items[2].clone(),
            ]));
            assert_eq!(thread.queue.len(), 3);
            if !shuffle { assert_eq!(thread.queue.current_position(), Some(1)); }
            let songs: Vec<_> = std::iter::from_fn(|| events.try_recv().ok()).filter_map(|ev| match ev {
                PlaybackEvent::SongChanged(path) => Some(path),
                _ => None,
            }).collect();
            assert_eq!(songs, vec![items[1].get_path().clone()]);
            // A stale list missing selection falls back to activate, not item zero.
            thread.activate_track(items[2].clone(), Some(vec![items[0].clone()]));
            assert_eq!(thread.queue.len(), 3);
            let songs: Vec<_> = std::iter::from_fn(|| events.try_recv().ok()).filter_map(|ev| match ev {
                PlaybackEvent::SongChanged(path) => Some(path),
                _ => None,
            }).collect();
            assert_eq!(songs, vec![items[2].get_path().clone()]);
        }
    }

    /// 停止态 play 先把光标归位再 open（F2）：open 期间的流刷新钩子按
    /// queue.current_* 解析，须指向被打开的条目。事件序契约与 jump 一致：
    /// SongChanged 先于 QueuePositionChanged。
    #[test]
    fn stopped_play_positions_cursor_before_open() {
        register_test_media_providers();
        let (_dir, items) = wav_dir_items("hb-thread-play-cursor", 2);
        let (mut thread, mut events_rx) = thread_with_queue(items);

        thread.play();

        assert_eq!(thread.queue.current_position(), Some(0));
        let (song, position, position_value) = event_order(&mut events_rx);
        // open 成功（真实 wav）：SongChanged 必须存在且先于 QueuePositionChanged。
        assert_eq!(position_value, Some(0));
        let song = song.expect("open succeeded; SongChanged must be emitted");
        let position = position.expect("QueuePositionChanged must be emitted");
        assert!(
            song < position,
            "SongChanged must precede QueuePositionChanged"
        );
    }

    /// 停止态 previous 从最后一个可播条目起播（F2）：光标同样先于 open 归位。
    #[test]
    fn stopped_previous_positions_cursor_on_last_playable() {
        register_test_media_providers();
        let (_dir, items) = wav_dir_items("hb-thread-prev-cursor", 2);
        let (mut thread, mut events_rx) = thread_with_queue(items);

        thread.previous();

        assert_eq!(thread.queue.current_position(), Some(1));
        let (song, position, position_value) = event_order(&mut events_rx);
        assert_eq!(position_value, Some(1));
        // open 成功（真实 wav）：与 play 路径同款次序钉——光标归位先于 open。
        let song = song.expect("open succeeded; SongChanged must be emitted");
        let position = position.expect("QueuePositionChanged must be emitted");
        assert!(
            song < position,
            "SongChanged must precede QueuePositionChanged"
        );
    }

    /// F4 线程侧契约：设备抖动故障（persistent fault）期间主循环必须把无进展
    /// 计数清零并按退避轮询，不得累积到 MAX_NO_PROGRESS_CYCLES 把曲子跳掉。
    /// 引擎侧 `DeviceBackoff` 返回值已由 error_handling 的引擎测试钉住，这里钉
    /// 的是线程消费侧的处理分支。
    #[test]
    fn device_backoff_cycles_do_not_advance_queue() {
        // 与 error_handling 的 F4 引擎侧测试同款进程内互斥：fault 闩锁在流打开
        // 时读一次进程级 env（dummy.rs open_device），并行测试 configure_dummy_device
        // 的清理清单若落在 set_var 与 open_device 之间，流就闩不上故障——短 wav
        // 被真实消费到 EOF、走 Eof 臂跳曲（2026-11-15 全量复现的 Some(1)）。
        // 锁贯穿全程，guard 存活到 remove_var 之后。
        let _guard = engine_lock();
        register_test_media_providers();
        configure_dummy_device(44_100, "S16", 2);
        // 硬故障 knob（open_device 时读取）：每个 consume 周期都失败
        unsafe {
            std::env::set_var("HB_DUMMY_PERSISTENT_FAULT", "1");
        }
        let (_dir, items) = wav_dir_items("hb-thread-device-backoff", 2);
        let (mut thread, _events_rx) = thread_with_queue(items);
        thread
            .engine
            .initialize()
            .expect("engine initialization failed");
        thread.play();
        assert_eq!(thread.queue.current_position(), Some(0));

        // 先绕过线程、直接给引擎一个周期：首次 consume 失败返回 FatalError 并
        // 立起重建退避窗（走线程路径的话 FatalError 按旧语义跳曲，那是另一条
        // 契约，不在这里测）。
        let _ = thread.engine.process_cycle();
        // 把无进展计数预置到接近上限：退避周期必须把它清零而不是继续累加，
        // 否则 50 周期后会把曲子跳掉。
        thread.no_progress_cycles = MAX_NO_PROGRESS_CYCLES - 2;

        thread.main_loop();
        unsafe {
            std::env::remove_var("HB_DUMMY_PERSISTENT_FAULT");
        }

        assert_eq!(
            thread.no_progress_cycles, 0,
            "device backoff must not accumulate the no-progress counter"
        );
        assert_eq!(
            thread.queue.current_position(),
            Some(0),
            "device backoff must not advance the queue"
        );
        thread.engine.stop();
    }

    fn manual_fixture()->(TestDir,PlaybackThread,UnboundedReceiver<PlaybackEvent>){
        register_test_media_providers();configure_dummy_device(48_000,"S16",2);
        let dir=TestDir::new("listenfree-manual-wait-real");
        let items=(0..3).map(|i|{let path=dir.join(&format!("manual{i}.wav"));let pcm=(0..48_000*16).flat_map(|_|if i==1{[12000i16,0]}else{[0,12000i16]}).collect::<Vec<_>>();
            write_wav_i16(&path,48_000,2,&pcm);QueueItemData::new(path,Some(i as i64),Some(i as i64))}).collect();
        let(mut thread,events)=thread_with_queue(items);
        let settings=PlaybackSettings{smart_transition:true,prev_track_jump_first:false,..Default::default()};
        thread.engine.configure_initial_output(&settings);thread.engine.initialize().unwrap();thread.settings_changed(settings);thread.set_playback_mode(PlaybackMode::LoopAll);
        thread.jump(1);assert_eq!(thread.queue.current_position(),Some(1));assert!(thread.play_audio());
        (dir,thread,events)
    }
    #[test]
    fn manual_previous_wait_and_mix_commit_exact_previous_occurrence(){
        let _guard=engine_lock();let(_dir,mut thread,mut events)=manual_fixture();let active=thread.queue.current_path().unwrap();
        thread.previous();
        assert_eq!(thread.queue.current_position(),Some(1));assert_eq!(thread.engine.current_path(),Some(active.as_path()));
        assert!(thread.manual_mix.as_ref().is_some_and(|m|m.previous));
        let deadline=Instant::now()+Duration::from_secs(5);
        while thread.manual_mix.as_ref().is_some_and(|m|!m.armed){
            if let Some(report)=thread.engine.poll_prepared(){assert!(report.succeeded);thread.handle_prepared_report(report);}
            thread.service_manual_mix(Instant::now());assert!(Instant::now()<deadline);std::thread::sleep(Duration::from_millis(2));
        }
        assert!(thread.manual_mix.as_ref().is_some_and(|m|m.armed));assert_eq!(thread.queue.current_position(),Some(1));
        let mut max_mix=0;for _ in 0..100_000{thread.main_loop();max_mix=max_mix.max(thread.engine.smart_mix_frames());if thread.queue.current_position()==Some(0){break;}}
        assert_eq!(thread.queue.current_position(),Some(0));assert!(thread.manual_mix.is_none());
        assert!(max_mix>48_000*3,"actual prior track PCM overlap must exceed 3 seconds");
        assert!(thread.engine.position_ms().unwrap_or(0)>=3900);
        let edges:Vec<_>=std::iter::from_fn(||events.try_recv().ok()).filter_map(|e|if let PlaybackEvent::MixingChanged(v)=e{Some(v)}else{None}).collect();assert_eq!(edges,[true,false]);
        thread.engine.stop();
    }
    #[test]
    fn manual_next_wait_is_bounded_and_seek_cancels(){
        let _guard=engine_lock();let(_dir,mut thread,_events)=manual_fixture();
        thread.next(true,false);let deadline=thread.manual_mix.as_ref().unwrap().deadline;
        thread.service_manual_mix(deadline-Duration::from_millis(1));assert_eq!(thread.queue.current_position(),Some(1));
        thread.seek(1.);assert!(thread.manual_mix.is_none());assert_eq!(thread.queue.current_position(),Some(1));
        // A different direction clears the old in-flight decoder and does
        // not consume next/previous history until its exact fallback commit.
        thread.previous();let deadline=thread.manual_mix.as_ref().unwrap().deadline;
        thread.service_manual_mix(deadline);assert!(thread.manual_mix.is_none());assert_eq!(thread.queue.current_position(),Some(0));
        thread.engine.stop();
    }

    #[test]
    fn duplicate_merge_reopens_current_at_same_position_and_releases_old_decoder(){
        let _guard=engine_lock();register_test_media_providers();configure_dummy_device(48_000,"S16",2);
        let dir=TestDir::new("lf-duplicate-active-release");let a=dir.join("old.wav");let b=dir.join("keeper.wav");
        write_wav_i16(&a,48_000,2,&vec![1000i16;48_000*8*2]);std::fs::copy(&a,&b).unwrap();
        let item=QueueItemData::new(a.clone(),Some(11),Some(1));let uid=item.uid();
        let (mut thread,_events)=thread_with_queue(vec![item,QueueItemData::new(a.clone(),Some(11),Some(1))]);
        thread.engine.initialize().unwrap();thread.set_playback_mode(PlaybackMode::LoopAll);thread.play();
        thread.seek(2.0);assert_eq!(thread.queue.current_position(),Some(0));
        let prior=thread.engine.position_ms().unwrap_or(2000);
        let redirects=vec![meliora_core::duplicate_identity::LocalRedirect{source_id:11,source_path:a.to_string_lossy().into_owned(),source_canonical:a.canonicalize().unwrap().to_string_lossy().into_owned(),keeper_id:12,keeper_path:b.to_string_lossy().into_owned(),keeper_canonical:b.canonicalize().unwrap().to_string_lossy().into_owned(),keeper_album_id:Some(2),raw_match:true}];
        thread.reconcile_local_duplicates(&redirects);
        assert_eq!(thread.queue.current_position(),Some(0));
        let snapshot=thread.queue.core_queue_snapshot();assert_eq!(snapshot.len(),2);assert_eq!(snapshot[0].uid(),uid);assert!(snapshot.iter().all(|v|v.get_db_id()==Some(12)&&v.get_path()==&b));
        assert_eq!(thread.engine.current_path(),Some(b.as_path()));assert_eq!(thread.state(),PlaybackState::Playing);
        assert!(thread.engine.position_ms().unwrap_or(0).abs_diff(prior)<100);
        // The exact old path's cross-process lease is now writable; no
        // actual user deletion or recycling is performed by this test.
        assert!(meliora_core::media::local_write_lease::try_writer(&a).is_ok());
        assert!(a.is_file()&&b.is_file());thread.engine.stop();
    }

    #[test]
    fn smart_transition_advances_real_queue_and_publishes_mix_edges() {
        let _guard = engine_lock();
        register_test_media_providers();
        configure_dummy_device(48_000, "S16", 2);
        let dir=TestDir::new("listenfree-smart-queue");
        let a=dir.join("a.wav");
        let b=dir.join("b.wav");
        let outgoing:Vec<i16>=(0..48_000*12).flat_map(|n|if n<48_000*6{[12000,0]}else{[0,0]}).collect();
        let incoming:Vec<i16>=(0..48_000*16).flat_map(|_|[0,12000]).collect();
        write_wav_i16(&a,48_000,2,&outgoing);
        write_wav_i16(&b,48_000,2,&incoming);
        let (mut thread,mut events)=thread_with_queue(vec![QueueItemData::new(a,Some(1),Some(1)),QueueItemData::new(b,Some(2),Some(2))]);
        let settings=PlaybackSettings{smart_transition:true,..Default::default()};
        thread.engine.configure_initial_output(&settings);
        thread.engine.initialize().unwrap();
        thread.settings_changed(settings);
        thread.set_playback_mode(PlaybackMode::LoopAll);
        thread.play();
        assert_eq!(thread.queue.current_position(),Some(0));
        thread.maybe_prepare_next();
        let deadline=Instant::now()+Duration::from_secs(5);
        while Instant::now()<deadline {
            if let Some(report)=thread.engine.poll_prepared(){assert!(report.succeeded);}
            thread.maybe_prepare_next();
            if thread.engine.smart_plan_armed() && thread.engine.smart_tail_end_for_test().is_some(){break;}
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(thread.engine.smart_plan_armed());
        for _ in 0..100_000 {
            thread.main_loop();
            if thread.queue.current_position()==Some(1){break;}
        }
        assert_eq!(thread.queue.current_position(),Some(1));
        let edges:Vec<_>=std::iter::from_fn(||events.try_recv().ok()).filter_map(|v|if let PlaybackEvent::MixingChanged(v)=v{Some(v)}else{None}).collect();
        assert_eq!(edges,[true,false]);
        thread.engine.stop();
    }

    #[test]
    fn original_skip_error_stops_after_five_actual_failed_opens() {
        let _guard = engine_lock();
        register_test_media_providers();
        configure_dummy_device(44_100, "S16", 2);
        let dir = TestDir::new("lf-original-error-five");
        let items = (0..6).map(|i| {
            let path = dir.join(&format!("broken-{i}.wav"));
            if i % 2 == 0 { std::fs::write(&path, b"not an audio container").unwrap(); }
            QueueItemData::new(path, None, None)
        }).collect();
        let (mut thread, mut rx) = thread_with_queue(items);
        thread.engine.initialize().unwrap();
        thread.set_playback_mode(PlaybackMode::LoopAll);
        thread.play();
        for i in 0..5 {
            assert_eq!(thread.queue.current_position(), Some(i));
            assert_eq!(usize::from(thread.consecutive_failures), i+1);
            assert_eq!(thread.state(), PlaybackState::Stopped);
            if i < 4 {
                let deadline = thread.error_skip_at.unwrap();
                thread.service_error_skip(deadline - Duration::from_millis(1));
                assert_eq!(thread.queue.current_position(), Some(i));
                thread.service_error_skip(deadline);
            }
        }
        assert!(thread.error_skip_at.is_none());
        let failures: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok())
            .filter(|e| matches!(e, PlaybackEvent::PlaybackFailed { .. })).collect();
        assert_eq!(failures, vec![PlaybackEvent::PlaybackFailed { consecutive: 5, device: false }]);
    }

    #[test]
    fn original_skip_error_toggle_applies_and_real_next_decodes() {
        let _guard = engine_lock();
        register_test_media_providers();
        configure_dummy_device(44_100, "S16", 2);
        let dir = TestDir::new("lf-original-error-toggle");
        let bad = QueueItemData::new(dir.join("missing.wav"), None, None);
        let good_path = dir.join("good.wav");
        write_wav_i16(&good_path, 44_100, 2, &vec![800_i16; 44_100 * 2 * 7]);
        let good = QueueItemData::new(good_path, None, None);
        let (mut thread, mut rx) = thread_with_queue(vec![bad, good]);
        thread.engine.initialize().unwrap();
        thread.set_playback_mode(PlaybackMode::LoopOne);
        let mut settings = thread.playback_settings.clone();
        settings.skip_on_error = false;
        thread.settings_changed(settings.clone());
        thread.play();
        assert_eq!(thread.queue.current_position(), Some(0));
        assert!(thread.error_skip_at.is_none());
        assert!(std::iter::from_fn(|| rx.try_recv().ok())
            .any(|e| e == PlaybackEvent::PlaybackFailed { consecutive: 1, device: false }));
        thread.reset_error_sequence();
        settings.skip_on_error = true;
        thread.settings_changed(settings);
        thread.play();
        let deadline = thread.error_skip_at.unwrap();
        thread.service_error_skip(deadline);
        assert_eq!(thread.queue.current_position(), Some(1));
        assert_eq!(thread.state(), PlaybackState::Playing);
        let capture = meliora_core::devices::dummy::install_capture();
        for _ in 0..100_000 {
            assert!(thread.play_audio());
            if thread.last_timestamp > 5000 && thread.last_timestamp != u64::MAX { break; }
        }
        thread.engine.stop();
        meliora_core::devices::dummy::uninstall_capture();
        assert_eq!(thread.consecutive_failures, 0);
        assert!(capture.lock().unwrap()[0].iter().any(|s| s.abs() > 0.0));
    }

    #[test]
    fn original_error_pending_canceled_by_pausing_or_disabling() {
        let _guard = engine_lock();
        register_test_media_providers();
        configure_dummy_device(44_100, "S16", 2);
        let dir = TestDir::new("lf-original-error-cancel");
        let items = (0..2).map(|i| QueueItemData::new(dir.join(&format!("missing-{i}.wav")),None,None)).collect();
        let (mut thread, mut rx) = thread_with_queue(items);
        thread.engine.initialize().unwrap();
        thread.set_playback_mode(PlaybackMode::LoopAll);
        thread.play();
        let deadline = thread.error_skip_at.unwrap();
        thread.pending_command = Some(PlaybackCommand::Pause);
        thread.command_intake();
        thread.service_error_skip(deadline);
        assert_eq!(thread.queue.current_position(), Some(0));
        assert!(thread.error_skip_at.is_none());
        thread.play();
        let deadline = thread.error_skip_at.unwrap();
        let mut settings = thread.playback_settings.clone();
        settings.skip_on_error = false;
        thread.settings_changed(settings);
        thread.service_error_skip(deadline);
        assert_eq!(thread.queue.current_position(), Some(0));
        assert!(thread.error_skip_at.is_none());
        assert!(std::iter::from_fn(|| rx.try_recv().ok())
            .any(|e| e == PlaybackEvent::PlaybackFailed { consecutive: 1, device: false }));
    }

    #[test]
    fn original_error_endless_lookup_cancels_on_disable_and_reports_exhaustion() {
        let _guard = engine_lock();
        register_test_media_providers();
        configure_dummy_device(44_100, "S16", 2);
        for disable in [false, true] {
            let dir = TestDir::new("lf-original-endless-error");
            let items = (0..2).map(|i| QueueItemData::new(dir.join(&format!("missing-{i}.wav")),None,None)).collect();
            let (mut thread, mut rx) = thread_with_queue(items);
            thread.engine.initialize().unwrap();
            thread.set_playback_mode(PlaybackMode::Endless);
            thread.jump(1);
            thread.service_error_skip(thread.error_skip_at.unwrap());
            assert!(thread.error_waiting_endless);
            let ticket = thread.endless.ticket;
            if disable {
                let mut settings = thread.playback_settings.clone();
                settings.skip_on_error = false;
                thread.settings_changed(settings);
                assert!(!thread.endless.requested);
            }
            // An empty valid reply terminates once; a revoked reply is ignored.
            thread.receive_endless(ticket, None);
            assert_eq!(thread.state(), PlaybackState::Stopped);
            assert!(!thread.error_waiting_endless);
            assert_eq!(thread.queue.len(), 2);
            assert_eq!(thread.queue.current_position(), Some(1));
            let failures: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok())
                .filter(|e| matches!(e, PlaybackEvent::PlaybackFailed { .. })).collect();
            assert_eq!(failures, vec![PlaybackEvent::PlaybackFailed { consecutive: 1, device: false }]);
        }
    }

    #[test]
    fn original_skip_error_does_not_jump_on_real_device_fault() {
        let _guard = engine_lock();
        register_test_media_providers();
        configure_dummy_device(44_100, "S16", 2);
        unsafe { std::env::set_var("HB_DUMMY_PERSISTENT_FAULT", "1"); }
        let (_dir, items) = wav_dir_items("lf-skip-device-fault", 2);
        let (mut thread, mut rx) = thread_with_queue(items);
        thread.engine.initialize().unwrap();
        thread.set_playback_mode(PlaybackMode::LoopAll);
        thread.play();
        for _ in 0..50 {
            if thread.state() == PlaybackState::Stopped { break; }
            thread.play_audio();
        }
        unsafe { std::env::remove_var("HB_DUMMY_PERSISTENT_FAULT"); }
        assert_eq!(thread.state(), PlaybackState::Stopped);
        assert_eq!(thread.queue.current_position(), Some(0));
        assert!(thread.error_skip_at.is_none());
        assert!(std::iter::from_fn(|| rx.try_recv().ok())
            .any(|e| e == PlaybackEvent::PlaybackFailed { consecutive: 1, device: true }));
    }

    #[test]
    fn original_modes_are_exclusive_and_stop_survives_manual_commands() {
        register_test_media_providers();
        let (_dir, items) = wav_dir_items("original-modes", 3);
        let (mut thread, _) = thread_with_queue(items);
        thread.jump(0);
        let current=thread.queue.current_path();
        for (mode, repeat, shuffle) in [
            (PlaybackMode::LoopAll,RepeatState::Repeating,false),
            (PlaybackMode::LoopOne,RepeatState::RepeatingOne,false),
            (PlaybackMode::Shuffle,RepeatState::Repeating,true),
            (PlaybackMode::StopAfterCurrent,RepeatState::NotRepeating,false),
            (PlaybackMode::Endless,RepeatState::NotRepeating,false),
        ] {
            thread.set_playback_mode(mode);
            assert_eq!(thread.current_mode(),mode);
            assert_eq!(thread.queue.repeat_state(),repeat);
            assert_eq!(thread.queue.shuffled(),shuffle);
            assert_eq!(thread.queue.current_path(),current);
        }
        thread.set_playback_mode(PlaybackMode::LoopOne);
        thread.jump(2);
        thread.next(true,false);
        assert_eq!(thread.queue.current_position(),Some(0));
        thread.previous();
        assert_eq!(thread.queue.current_position(),Some(2));
        thread.next(false,false);
        assert_eq!(thread.queue.current_position(),Some(2));
        thread.jump(0);
        thread.set_playback_mode(PlaybackMode::StopAfterCurrent);
        thread.next(true,false);
        assert!(thread.should_stop_after_current());
        thread.jump(0);
        assert!(thread.should_stop_after_current());
        thread.jump(1);
        thread.stop();
        assert!(thread.should_stop_after_current());
        thread.play();
        assert_eq!(thread.queue.current_position(),Some(1));
        assert!(thread.should_stop_after_current());
        thread.stop();
        let mut stale=PlaybackSettings::default();
        stale.clear_shuffle_history=false;
        thread.settings_changed(stale);
        assert_eq!(thread.current_mode(),PlaybackMode::StopAfterCurrent);
        assert_eq!(thread.queue.repeat_state(),RepeatState::NotRepeating);
    }

    #[test]
    fn original_endless_candidate_is_not_queued_until_boundary_and_old_ticket_is_rejected() {
        register_test_media_providers();
        let (_dir, items)=wav_dir_items("original-endless-candidate",3);
        let candidate=QueueItemData::new(items[2].get_path().clone(),Some(42),None);
        let (mut thread, mut events)=thread_with_queue(items[..2].to_vec());
        thread.set_playback_mode(PlaybackMode::Endless);
        thread.jump(1);
        thread.request_endless();
        let ticket=std::iter::from_fn(||events.try_recv().ok()).find_map(|e|if let PlaybackEvent::EndlessCandidateRequested{ticket,..}=e{Some(ticket)}else{None}).unwrap();
        thread.set_playback_mode(PlaybackMode::LoopAll);
        thread.receive_endless(ticket,Some(candidate.clone()));
        assert!(thread.endless.candidate.is_none());
        thread.set_playback_mode(PlaybackMode::Endless);
        thread.request_endless();
        let valid=thread.endless.ticket;
        assert_ne!(valid,ticket);
        thread.receive_endless(valid,Some(candidate.clone()));
        assert_eq!(thread.queue.len(),2);
        assert_eq!(thread.effective_next_path(),Some(candidate.get_path().clone()));
        thread.next(true,false);
        assert_eq!(thread.queue.len(),3);
        assert_eq!(thread.queue.current_path(),Some(candidate.get_path().clone()));
        assert!(thread.endless.candidate.is_none());
        thread.request_endless();
        let pending=thread.endless.ticket;
        thread.next(true,false);
        assert!(thread.endless.waiting_next);
        thread.receive_endless(pending,None);
        assert_eq!(thread.state(),PlaybackState::Stopped);
        assert_eq!(thread.current_mode(),PlaybackMode::Endless);
    }

    #[test]
    fn original_shuffle_history_setting_invalidates_prepared_wrap() {
        register_test_media_providers();
        let (_dir, items) = wav_dir_items("listenfree-shuffle-history-prepared", 4);
        let (mut thread, _events_rx) = thread_with_queue(items);
        thread.set_repeat(RepeatState::Repeating);
        thread.toggle_shuffle();
        thread.jump(3);
        thread.duration_ms = Some(1000);
        thread.last_timestamp = 0;
        assert!(thread.queue.peek_next_path().is_none());

        let mut settings = thread.playback_settings.clone();
        settings.clear_shuffle_history = false;
        thread.settings_changed(settings.clone());
        assert!(thread.queue.peek_next_path().is_some());
        thread.maybe_prepare_next();
        assert!(thread.engine.is_next_prepared());

        // A previously predictable next track is no longer the boundary
        // target after enabling a freshly shuffled cycle.
        let current = thread.queue.current_path();
        settings.clear_shuffle_history = true;
        thread.settings_changed(settings);
        assert!(thread.queue.peek_next_path().is_none());
        assert!(!thread.engine.is_next_prepared());
        assert_eq!(thread.queue.current_path(), current);
        assert_eq!(thread.queue.current_position(), Some(3));
        thread.next(false, false);
        assert_ne!(thread.queue.current_path(), current);
        thread.engine.stop();
    }

    /// 导航（jump）丢弃为旧"下一曲"布防的预备（L-prepared 爪1），且不阻塞
    /// 真实下一首的重新布防。
    #[test]
    fn navigation_drops_stale_prepare() {
        register_test_media_providers();
        let (_dir, items) = wav_dir_items("hb-thread-nav-prepared", 4);
        let (mut thread, _events_rx) = thread_with_queue(items);

        thread.jump(0);
        // 逼近曲尾，让 maybe_prepare_next 为 B（下标 1）布防。
        thread.duration_ms = Some(1_000);
        thread.last_timestamp = 0;
        thread.maybe_prepare_next();
        assert!(thread.engine.is_next_prepared());

        // 导航到 C（下标 2）：为 B 的预备已过期，jump 内的爪1 应同步丢弃。
        thread.jump(2);
        assert!(!thread.engine.is_next_prepared());

        // 真下一首 D（下标 3）不受陈旧冷却键影响，当轮即可重新布防。
        thread.maybe_prepare_next();
        assert!(thread.engine.is_next_prepared());
    }

    /// 预备落地时 next 已被（不发钩子的）导航改写：报告落地即弃，不压制
    /// 真实下一首（L-prepared 爪2）。
    #[test]
    fn stale_prepare_report_is_dropped_on_landing() {
        register_test_media_providers();
        let (_dir, items) = wav_dir_items("hb-thread-stale-report", 4);
        let (mut thread, _events_rx) = thread_with_queue(items);

        thread.jump(0);
        thread.duration_ms = Some(1_000);
        thread.last_timestamp = 0;
        thread.maybe_prepare_next();

        // 绕过爪1：直接移队列光标，模拟未发 QueueUpdated 的改写（如 set_repeat）。
        assert!(matches!(thread.queue.jump(2), JumpResult::Jumped { .. }));

        // 本地 wav 的预备线程 µs 级完成；仍给有界自旋。
        let mut report = None;
        for _ in 0..200 {
            if let Some(r) = thread.engine.poll_prepared() {
                report = Some(r);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let report = report.expect("prepare outcome must arrive within the spin budget");
        assert!(report.succeeded, "local wav prepare must succeed");

        // poll_prepared 落地后 prepared 持有 B 的流；报告处理时 next 已是 D → 弃。
        thread.handle_prepared_report(report);
        assert!(!thread.engine.is_next_prepared());
    }

    /// EOF 前进不清与「即将打开的这首」匹配的预备（终审回归钉）：next() Changed
    /// 臂的 drop 谓词按 path 比对——自然 EOF（预备==path）保留直挂、用户跳过
    /// （旧目标≠path）才清。旧写法按 peek_next 比对会把每次自然切歌的无缝
    /// 衔接流误杀成完整同步 open。
    #[test]
    fn eof_advance_predicate_keeps_matching_prepared() {
        register_test_media_providers();
        let (_dir, items) = wav_dir_items("hb-thread-eof-prepared", 3);
        // 第三首的路径：用户"跳到别处"的比对目标（items 稍后 move 进队列）
        let elsewhere = items[2].get_path().to_path_buf();
        let (mut thread, _events_rx) = thread_with_queue(items);

        thread.jump(0);
        thread.duration_ms = Some(1_000);
        thread.last_timestamp = 0;
        thread.maybe_prepare_next();
        assert!(thread.engine.is_next_prepared());

        let next_path = thread.queue.peek_next_path().expect("B prepared");
        // 自然 EOF 前进：即将打开的就是预备的这首——谓词必须保留。
        thread.engine.drop_prepared_unless_next(Some(&next_path));
        assert!(
            thread.engine.is_next_prepared(),
            "EOF advance must keep the matching prepared stream (gapless)"
        );
        // 用户跳过到别处（path 不匹配）——同一谓词必须清。
        // （current_path 访问器是 online_sources 门控的，测试直接用另一首的路径）
        thread.engine.drop_prepared_unless_next(Some(&elsewhere));
        assert!(!thread.engine.is_next_prepared());
    }

    /// 稳定起播门控（秒播引擎）：即使距离 3 分钟曲尾还非常远，开播满 3 秒后即提前布防下一曲。
    #[test]
    fn stable_playback_prefetches_next_early() {
        register_test_media_providers();
        let (_dir, items) = wav_dir_items("hb-thread-stable-prefetch", 3);
        let (mut thread, _events_rx) = thread_with_queue(items);

        thread.jump(0);
        // 当前曲目总时长 180 秒（远离 15 秒曲尾）
        thread.duration_ms = Some(180_000);

        // 开播未满 3 秒（例如连跳中途）：不预取
        thread.last_timestamp = 1_000;
        thread.maybe_prepare_next();
        assert!(!thread.engine.is_next_prepared());

        // 稳定播放满 3 秒：即刻启动后台预备
        thread.last_timestamp = 3_500;
        thread.maybe_prepare_next();
        assert!(thread.engine.is_next_prepared());
    }

    /// 预备失败冷却门（路径无关布尔门）：冷却期内 maybe_prepare_next 在取队列
    /// 锁之前就地早退，不为注定被拒的路径扫描注册表；next 身份失效源清除冷却
    /// 后当轮即可重新布防。这里钉 QueueUpdated 钩子与 set_repeat 两个失效源；
    /// 换曲 open 在引擎侧直清、落地回写在 handle_prepared_report 直清。
    #[test]
    fn prepare_failure_cooldown_gates_maybe_prepare_next() {
        register_test_media_providers();
        let (_dir, items) = wav_dir_items("hb-thread-prepare-cooldown", 3);
        let (mut thread, _events_rx) = thread_with_queue(items);

        thread.jump(0);
        thread.duration_ms = Some(180_000);
        thread.last_timestamp = 3_500;

        // 注入失败冷却（不走真实失败路径）：稳定门满足也不发起预备。
        thread.engine.force_prepare_failure_cooldown();
        thread.maybe_prepare_next();
        assert!(!thread.engine.is_next_prepared());

        // 失效源 1：QueueUpdated——send_event 的 clear 是独立判定，broken-next
        // 场景（无预备流）上面的 is_next_prepared 守卫块不进入，清除必须仍发生。
        thread.send_event(PlaybackEvent::QueueUpdated);
        assert!(!thread.engine.prepare_failure_cooldown_active());

        // 失效源 2：set_repeat——RepeatChanged 不触发 QueueUpdated 分支，靠显式清。
        thread.engine.force_prepare_failure_cooldown();
        thread.set_repeat(RepeatState::Repeating);
        assert!(!thread.engine.prepare_failure_cooldown_active());

        // 引擎级 clear（换曲 open / replace_next_path 回写走的同一个入口）之后
        // 当轮即可重新布防。
        thread.engine.clear_prepare_failure_cooldown();
        thread.maybe_prepare_next();
        assert!(thread.engine.is_next_prepared());
    }

    #[cfg(feature = "online_sources")]
    fn display(name: &str, artist: &str) -> Option<PersistedDisplay> {
        Some((Some(name.to_string()), Some(artist.to_string()), None, None))
    }

    #[cfg(feature = "online_sources")]
    #[test]
    fn backfills_both_empty_metadata_from_queue_display() {
        let mut meta = Metadata::default();
        backfill_stream_display(&mut meta, display("夜曲", "周杰伦"));
        assert_eq!(meta.name.as_deref(), Some("夜曲"));
        assert_eq!(meta.artist.as_deref(), Some("周杰伦"));
    }

    #[cfg(feature = "online_sources")]
    #[test]
    fn keeps_partial_real_tags_untouched() {
        // 容器 tag 有真实曲名但缺艺术家——保持原样，不用队列名猜。
        let mut meta = Metadata {
            name: Some("Real Title".into()),
            ..Default::default()
        };
        backfill_stream_display(&mut meta, display("队列名", "队列艺术家"));
        assert_eq!(meta.name.as_deref(), Some("Real Title"));
        assert_eq!(meta.artist, None);
    }

    #[cfg(feature = "online_sources")]
    #[test]
    fn ignores_blank_queue_display() {
        let mut meta = Metadata::default();
        backfill_stream_display(&mut meta, display("   ", ""));
        assert_eq!(meta.name, None);
        assert_eq!(meta.artist, None);
    }

    #[cfg(feature = "online_sources")]
    #[test]
    fn lx_prefers_stable_display_over_transient_container_tags() {
        let mut meta = Metadata {
            name: Some("CDN tag".into()),
            artist: Some("CDN artist".into()),
            album: Some("CDN album".into()),
            replaygain_track_gain: Some(-3.0),
            ..Default::default()
        };
        meta.artists.push("CDN artist".into());
        prefer_lx_stream_display(
            &mut meta,
            display("Resolved song", "Resolved artist"),
            Some("Resolved album".into()),
        );
        assert_eq!(meta.name.as_deref(), Some("Resolved song"));
        assert_eq!(meta.artist.as_deref(), Some("Resolved artist"));
        assert_eq!(meta.artists.as_slice(), &["Resolved artist"]);
        assert_eq!(meta.album.as_deref(), Some("Resolved album"));
        assert_eq!(meta.replaygain_track_gain, Some(-3.0));
        prefer_lx_stream_display(&mut meta, display("", " "), None);
        assert_eq!(meta.name.as_deref(), Some("Resolved song"));
    }

    #[cfg(feature = "online_sources")]
    #[test]
    fn no_queue_display_leaves_metadata_untouched() {
        let mut meta = Metadata::default();
        backfill_stream_display(&mut meta, None);
        assert_eq!(meta.name, None);
        assert_eq!(meta.artist, None);
    }

    #[cfg(feature = "online_sources")]
    fn revoked_lx_queue_item(track_id: &str, title: &str) -> QueueItemData {
        use meliora_core::online_sources::{
            catalog_search::{CatalogCategory, CatalogItem, CatalogProvider},
            lx_resolver::{AuthorizedLxTrack, LxQuality},
        };
        let selection: meliora_core::source_store::SourceSelection = serde_json::from_str(
            r#"{"digest":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","activation":"0123456789abcdef0123456789abcdef"}"#,
        )
        .unwrap();
        let catalog = CatalogItem {
            provider: CatalogProvider::Kuwo,
            category: CatalogCategory::Songs,
            id: track_id.to_owned(),
            title: title.to_owned(),
            artist: "Remote Artist".to_owned(),
            album: "Remote Album".to_owned(),
            album_id: None,
            duration_ms: Some(180_000),
            count: None,
            artwork: None,
            source_fields: None,
        };
        let track = AuthorizedLxTrack::from_catalog(selection, &catalog, LxQuality::Standard).unwrap();
        QueueItemData::from_authorized_catalog(track, &catalog).unwrap()
    }

    #[cfg(feature = "online_sources")]
    #[test]
    fn activate_track_preserves_queue_on_revoked_online_and_filters_revoked_from_mixed_replacement() {
        let _lock = engine_lock();
        configure_dummy_device(44_100, "S16", 2);
        register_test_media_providers();
        let dir = TestDir::new("lf-mixed-activate-thread");
        let existing_path = dir.join("existing.wav");
        let first_path = dir.join("first.wav");
        let last_path = dir.join("last.wav");
        for path in [&existing_path, &first_path, &last_path] {
            write_wav_i16(path, 44_100, 2, &vec![100_i16; 44_100 * 2]);
        }
        let existing = QueueItemData::new(existing_path.clone(), Some(1), None);
        let first = QueueItemData::new(first_path.clone(), Some(2), None);
        let last = QueueItemData::new(last_path.clone(), Some(3), None);
        let revoked = revoked_lx_queue_item("88888", "Same Title");

        let (mut thread, mut events) = thread_with_queue(vec![existing.clone()]);
        thread.engine.initialize().unwrap();
        thread.set_playback_mode(PlaybackMode::LoopAll);
        thread.play();
        assert_eq!(thread.state(), PlaybackState::Playing);
        assert_eq!(thread.queue.current_path().as_deref(), Some(existing_path.as_path()));
        while events.try_recv().is_ok() {}

        // Attempting to activate a revoked online item with a mixed replacement list
        // must fail closed before mutating or clearing the existing playing queue.
        thread.activate_track(
            revoked.clone(),
            Some(vec![first.clone(), revoked.clone(), last.clone()]),
        );
        assert_eq!(thread.state(), PlaybackState::Playing);
        assert_eq!(thread.queue.len(), 1);
        assert_eq!(thread.queue.current_path().as_deref(), Some(existing_path.as_path()));
        assert!(events.try_recv().is_err(), "refused activation must not emit queue/song changes");

        // Activating the LAST local WAV with a mixed replacement list containing a revoked
        // online entry must filter out the revoked entry, preserve local order, and play LAST.
        thread.activate_track(
            last.clone(),
            Some(vec![first.clone(), revoked.clone(), last.clone()]),
        );
        assert_eq!(thread.state(), PlaybackState::Playing);
        assert_eq!(thread.queue.len(), 2);
        assert_eq!(thread.queue.current_position(), Some(1));
        assert_eq!(thread.queue.current_path().as_deref(), Some(last_path.as_path()));
        let snapshot = thread.queue.core_queue_snapshot();
        assert_eq!(
            snapshot.iter().map(|q| q.get_path().to_path_buf()).collect::<Vec<_>>(),
            vec![first_path.clone(), last_path.clone()]
        );

        // Activating the FIRST local WAV plays FIRST at index 0 with the same filtered order.
        thread.activate_track(
            first.clone(),
            Some(vec![first.clone(), revoked, last.clone()]),
        );
        assert_eq!(thread.queue.len(), 2);
        assert_eq!(thread.queue.current_position(), Some(0));
        assert_eq!(thread.queue.current_path().as_deref(), Some(first_path.as_path()));
        thread.engine.stop();
    }

    #[cfg(feature = "online_sources")]
    #[test]
    fn quality_switch_and_auth_change_clear_online_prepare_cooldowns_without_dropping_local() {
        let _lock = engine_lock();
        configure_dummy_device(44_100, "S16", 2);
        register_test_media_providers();
        let (_dir, items) = wav_dir_items("lf-quality-prepare-cooldown", 2);
        let local_next = items[1].get_path().clone();
        let online_marker = revoked_lx_queue_item("77777", "Online Next").get_path().clone();

        let (mut thread, _events) = thread_with_queue(items);
        thread.engine.initialize().unwrap();

        // Prepare a local next track and confirm quality switch keeps it prepared.
        thread.engine.prepare_next(&local_next, None);
        let deadline = Instant::now() + Duration::from_secs(2);
        while thread.engine.poll_prepared().is_none() {
            assert!(Instant::now() < deadline, "local prepare timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(thread.engine.is_next_prepared());

        let mut next_settings = thread.playback_settings.clone();
        next_settings.lx_streaming_quality =
            meliora_settings::playback::LxStreamingQuality::Standard;
        thread.settings_changed(next_settings.clone());
        assert!(
            thread.engine.is_next_prepared(),
            "quality switch must not discard a prepared local file"
        );

        // Failed prepare and dropped prepare on a reserved online marker must clear
        // immediately on quality switch so the next track can retry at the new quality.
        thread.engine.force_prepare_failure_cooldown_for(online_marker.clone());
        thread.engine.force_dropped_prepare_for(online_marker.clone());
        assert!(thread.engine.prepare_failure_cooldown_active());
        assert!(thread.engine.prepare_rejected(&online_marker));

        next_settings.lx_streaming_quality =
            meliora_settings::playback::LxStreamingQuality::Lossless;
        thread.settings_changed(next_settings);
        assert!(
            !thread.engine.prepare_failure_cooldown_active(),
            "quality switch must clear online failed-prepare cooldown"
        );
        assert!(
            !thread.engine.prepare_rejected(&online_marker),
            "quality switch must clear online drop cooldown"
        );

        // SourceAuthorizationChanged must also clear denied/failed prepare cooldown
        // on reserved online markers so re-authorization unblocks pre-resolution immediately.
        thread.engine.force_prepare_failure_cooldown_for(online_marker.clone());
        thread.engine.force_dropped_prepare_for(online_marker.clone());
        thread.engine.invalidate_source_preparations();
        assert!(!thread.engine.prepare_failure_cooldown_active());
        assert!(!thread.engine.prepare_rejected(&online_marker));
        thread.engine.stop();
    }

    #[test]
    fn fail_open_error_skips_online_resolution_failure_but_stops_on_access_denied() {
        let _guard = engine_lock();
        register_test_media_providers();
        configure_dummy_device(44_100, "S16", 2);
        let (_dir, items) = wav_dir_items("lf-online-skip-eligibility", 2);
        let (mut thread, mut rx) = thread_with_queue(items);
        thread.engine.initialize().unwrap();
        thread.set_playback_mode(PlaybackMode::LoopAll);
        thread.queue.jump(0);

        // Online resolution failure (timeout / CDN / VIP / script rejection) is
        // skip-eligible so skip_on_error advances to the next playable song.
        thread.fail_open_error(&PlaybackStartError::MediaError(
            "online stream resolution failed".into(),
        ));
        assert_eq!(thread.consecutive_failures, 1);
        let deadline = thread
            .error_skip_at
            .expect("online resolution failure must schedule skip_on_error");
        thread.service_error_skip(deadline);
        assert_eq!(thread.queue.current_position(), Some(1));
        assert_eq!(thread.state(), PlaybackState::Playing);
        thread.engine.stop();

        // Genuine local authorization revocation ("media access denied") must
        // NOT skip and must emit PlaybackFailed immediately.
        while rx.try_recv().is_ok() {}
        thread.reset_error_sequence();
        thread.fail_open_error(&PlaybackStartError::MediaError(
            "media access denied".into(),
        ));
        assert!(
            thread.error_skip_at.is_none(),
            "local media access denial must not schedule skip_on_error"
        );
        assert!(std::iter::from_fn(|| rx.try_recv().ok()).any(|e| {
            e == PlaybackEvent::PlaybackFailed {
                consecutive: 1,
                device: false,
            }
        }));
    }

    #[test]
    fn online_prepare_window_defers_until_lead_window_or_short_track_threshold() {
        // Long track (4 min = 240s): defer until <= 25s remaining while Playing.
        assert!(!online_prepare_window_open(PlaybackState::Playing, 3_500, 240_000));
        assert!(!online_prepare_window_open(PlaybackState::Playing, 180_000, 240_000));
        assert!(!online_prepare_window_open(PlaybackState::Playing, 214_999, 240_000));
        assert!(online_prepare_window_open(PlaybackState::Playing, 215_000, 240_000));
        assert!(online_prepare_window_open(PlaybackState::Playing, 235_000, 240_000));

        // Short track (20s <= 25s): defer until >= 75% played (15s).
        assert!(!online_prepare_window_open(PlaybackState::Playing, 0, 20_000));
        assert!(!online_prepare_window_open(PlaybackState::Playing, 3_500, 20_000));
        assert!(!online_prepare_window_open(PlaybackState::Playing, 14_999, 20_000));
        assert!(online_prepare_window_open(PlaybackState::Playing, 15_000, 20_000));
        assert!(online_prepare_window_open(PlaybackState::Playing, 19_000, 20_000));

        // Never trigger when Paused, Stopped, timestamp uninitialized, or zero duration.
        assert!(!online_prepare_window_open(PlaybackState::Paused, 230_000, 240_000));
        assert!(!online_prepare_window_open(PlaybackState::Stopped, 230_000, 240_000));
        assert!(!online_prepare_window_open(PlaybackState::Playing, u64::MAX, 240_000));
        assert!(!online_prepare_window_open(PlaybackState::Playing, 5_000, 0));
    }

    #[cfg(feature = "online_sources")]
    #[test]
    fn online_maybe_prepare_next_defers_early_and_triggers_in_lead_window() {
        register_test_media_providers();
        let (_dir, mut items) = wav_dir_items("lf-online-prepare-defer", 1);
        let online_item = revoked_lx_queue_item("99999", "Deferred Online Next");
        items.push(online_item);
        let (mut thread, _events_rx) = thread_with_queue(items);

        thread.jump(0);
        thread.duration_ms = Some(240_000);

        // Past the 3s local stable delay, but far from EOF: online next must stay deferred.
        thread.last_timestamp = 3_500;
        thread.maybe_prepare_next();
        assert!(!thread.engine.is_next_prepared());

        thread.last_timestamp = 180_000;
        thread.maybe_prepare_next();
        assert!(!thread.engine.is_next_prepared());

        // Inside the 25s lead window, but Paused: still deferred.
        thread.pause();
        thread.last_timestamp = 220_000;
        thread.maybe_prepare_next();
        assert!(!thread.engine.is_next_prepared());

        // Resumed Playing inside the 25s lead window: pre-resolve triggers.
        thread.play();
        thread.last_timestamp = 215_000;
        thread.maybe_prepare_next();
        assert!(thread.engine.is_next_prepared());

        // Reset prepare + cooldowns and check short track (20s -> 75% = 15s).
        thread.engine.drop_prepared();
        thread.engine.invalidate_source_preparations();
        thread.duration_ms = Some(20_000);
        thread.last_timestamp = 10_000;
        thread.maybe_prepare_next();
        assert!(!thread.engine.is_next_prepared());

        thread.last_timestamp = 15_000;
        thread.maybe_prepare_next();
        assert!(thread.engine.is_next_prepared());
        thread.engine.drop_prepared();
        thread.engine.stop();
    }

    #[cfg(feature = "online_sources")]
    #[test]
    fn paused_online_restore_preserves_current_path_in_core_snapshot() {
        use crate::core_control::CoreRequest;
        let online_item = revoked_lx_queue_item("54321", "Restored Online");
        let marker = online_item.get_path().clone();
        let (mut thread, _events) = thread_with_queue(vec![online_item]);
        let (tx, rx) = unbounded_channel();
        thread.commands_rx = rx;

        thread.restore_session(0, Some((12_000, 180_000)), false);

        let (req, reply_rx) = CoreRequest::new(None, None, None);
        tx.send(PlaybackCommand::CoreRequest(req)).unwrap();
        thread.command_intake();
        let snapshot = reply_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(snapshot.accepted);
        assert_eq!(snapshot.playback_state, PlaybackState::Stopped);
        assert_eq!(snapshot.position, Some(0));
        assert_eq!(snapshot.current_uid, None);
        assert_eq!(snapshot.current_path.as_deref(), Some(marker.as_path()));

        // An explicit stop clears the restored online path from subsequent snapshots.
        thread.stop();
        let (req, reply_rx) = CoreRequest::new(None, None, None);
        tx.send(PlaybackCommand::CoreRequest(req)).unwrap();
        thread.command_intake();
        let after_stop = reply_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(after_stop.current_path, None);
    }

    #[cfg(feature = "online_sources")]
    #[test]
    fn settings_changed_syncs_audio_cache_enabled() {
        let _guard = engine_lock();
        let (mut thread, _events) = thread_with_queue(Vec::new());
        let mut settings = thread.playback_settings.clone();
        settings.audio_cache_enabled = false;
        thread.settings_changed(settings.clone());
        assert!(!meliora_core::media::audio_cache::audio_cache_enabled());

        settings.audio_cache_enabled = true;
        thread.settings_changed(settings);
        assert!(meliora_core::media::audio_cache::audio_cache_enabled());
    }
}
