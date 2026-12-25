//! The shared playback FFT used by the in-process GUI or the independent core.
use crate::ui::models::PlaybackInfo;
use gpui::{App, AppContext, Entity, Global};
use meliora_playback::{
    dsp::spectrum_analysis::{Analyzer, FRAME_MS, PARKED_FRAME_MS},
    interface::PlaybackInterface,
};
use std::{
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

/// 图表要用的最新平滑曲线；空 vec 表示没东西可画。
#[derive(Default)]
pub struct SpectrumData {
    pub pre: Rc<Vec<f32>>,
    pub post: Rc<Vec<f32>>,
    /// EQ 之后的采样超过满量程时置起的闩。
    pub clipping: bool,
}

/// 与进程同寿的分析器状态；均衡器视图打开期间会给 `viewers` 加一。
pub struct SpectrumState {
    pub data: Entity<SpectrumData>,
    pub viewers: Arc<AtomicUsize>,
}

impl Global for SpectrumState {}

/// 在播放抽头上启动与进程同寿的分析器；已在运行或没有播放时是空操作。
pub fn ensure_analyzer(cx: &mut App) {
    if cx.has_global::<SpectrumState>() || !cx.has_global::<PlaybackInterface>() {
        return;
    }
    if let Some(profile) = cx.global::<PlaybackInterface>().remote_spectrum_profile() {
        ensure_remote_analyzer(profile, cx);
        return;
    }
    let Some(tap) = cx.global_mut::<PlaybackInterface>().take_spectrum_tap() else {
        return;
    };
    let viewers = tap.viewers.clone();
    let data = cx.new(|_| SpectrumData::default());
    cx.spawn({
        let data = data.clone();
        let viewers = viewers.clone();
        async move |cx| {
            let mut analyzer = Analyzer::new(tap);
            loop {
                let frame_ms = if viewers.load(Ordering::Relaxed) == 0 {
                    PARKED_FRAME_MS
                } else {
                    FRAME_MS
                };
                cx.background_executor()
                    .timer(Duration::from_millis(frame_ms))
                    .await;
                let rate = cx
                    .try_read_global::<PlaybackInfo, _>(|info, cx| *info.sample_rate.read(cx))
                    .unwrap_or(0);
                // 环形缓冲为空时这个 tick 是琐碎的，别浪费执行器的一次 hop
                let frame = if analyzer.rings_have_data() {
                    let (analyzer_back, frame) = cx
                        .background_executor()
                        .spawn(async move {
                            let frame = analyzer.tick(rate, frame_ms);
                            (analyzer, frame)
                        })
                        .await;
                    analyzer = analyzer_back;
                    frame
                } else {
                    analyzer.tick(rate, frame_ms)
                };
                let Some((pre, post, clipping)) = frame else {
                    continue;
                };
                data.update(cx, |data, cx| {
                    data.pre = Rc::new(pre);
                    data.post = Rc::new(post);
                    data.clipping = clipping;
                    cx.notify();
                });
            }
        }
    })
    .detach();
    cx.set_global(SpectrumState { data, viewers });
}

/// The core runs the same analyzer and sends its final display curves only.
/// No audio samples are transferred to the GUI. Closing the EQ window drops
/// the authenticated viewer connection so the background core parks the tap.
fn ensure_remote_analyzer(profile: std::path::PathBuf, cx: &mut App) {
    use meliora_playback::core_ipc::CoreClient;
    let viewers = Arc::new(AtomicUsize::new(0));
    let data = cx.new(|_| SpectrumData::default());
    cx.spawn({
        let data = data.clone();
        let viewers = viewers.clone();
        async move |cx| {
            let mut client: Option<CoreClient> = None;
            let mut revision = None;
            let mut was_active = false;
            loop {
                let interval = if viewers.load(Ordering::Relaxed) == 0 {
                    PARKED_FRAME_MS
                } else if client.is_some() {
                    FRAME_MS
                } else {
                    250
                };
                cx.background_executor()
                    .timer(Duration::from_millis(interval))
                    .await;
                if viewers.load(Ordering::Relaxed) == 0 {
                    client = None;
                    revision = None;
                    if was_active {
                        let _ = data.update(cx, |data, cx| {
                            data.pre = Rc::new(Vec::new());
                            data.post = Rc::new(Vec::new());
                            data.clipping = false;
                            cx.notify();
                        });
                    }
                    was_active = false;
                    continue;
                }
                was_active = true;
                let path = profile.clone();
                let task = meliora_core::RUNTIME.spawn_blocking(move || {
                    let mut connected = client.or_else(|| CoreClient::connect(&path).ok());
                    let Some(core) = &mut connected else {
                        return (None, None, None);
                    };
                    match core.spectrum(true, revision) {
                        Ok(frame) => {
                            let next_revision = frame.as_ref().map(|v| v.revision).or(revision);
                            (connected, next_revision, frame)
                        }
                        Err(_) => (None, None, None),
                    }
                });
                match task.await {
                    Ok((connected, next_revision, frame)) => {
                        client = connected;
                        revision = next_revision;
                        if let Some(frame) = frame {
                            let _ = data.update(cx, |data, cx| {
                                data.pre = Rc::new(frame.pre);
                                data.post = Rc::new(frame.post);
                                data.clipping = frame.clipping;
                                cx.notify();
                            });
                        }
                    }
                    Err(_) => {
                        client = None;
                        revision = None;
                    }
                }
            }
        }
    })
    .detach();
    cx.set_global(SpectrumState { data, viewers });
}
