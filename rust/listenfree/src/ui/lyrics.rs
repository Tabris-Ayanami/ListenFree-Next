pub(crate) mod krc;
pub(crate) mod lrc;
mod chinese_conversion;
#[cfg(feature = "online_sources")]
pub(crate) mod matched_online;
use meliora_settings::interface::LyricChineseConversion;
use std::sync::atomic::{AtomicBool, Ordering};
#[allow(dead_code, unused_imports)] // Controlled component; real authorized match/save host not yet attached.
pub(crate) mod listenfree_match;
// The production adapter uses these descriptors; unused per-row geometry helpers are retained.
#[allow(dead_code)]
pub(crate) mod original_presentation;
pub(crate) mod presentation_motion;
pub(crate) mod karaoke;
pub(crate) mod row_stagger;
use row_stagger::{ROW_MIN_HEIGHT, ROW_VERTICAL_PAD, ROW_RADIUS, row_spacing, wrap_lyric_row};
use karaoke::{LyricPlayhead, word_elements_with_halo};
use presentation_motion::{LyricBlurMotion, LyricSpringFollow, scroll_params_for_style, virtual_lyric_count, virtual_lyric_index, lyric_index_from_virtual, lyric_edge_margin};
use original_presentation::{LyricAlignment, LyricLineAnchor};

/// GPUI shapes/wraps the real text; its flex justify distributes each
/// wrapped visual word row independently, including the final short row.
pub(crate) fn lyric_text_align(d: Div, alignment: &str) -> Div {
    match LyricAlignment::parse_lossy(alignment) {
        LyricAlignment::Left => d.text_left(),
        LyricAlignment::Center => d.text_center(),
        LyricAlignment::Right => d.text_right(),
    }
}
pub(crate) fn lyric_flow_align(d: Div, alignment: &str) -> Div {
    match LyricAlignment::parse_lossy(alignment) {
        LyricAlignment::Left => d.justify_start(),
        LyricAlignment::Center => d.justify_center(),
        LyricAlignment::Right => d.justify_end(),
    }
}
pub(crate) fn lyric_anchor_ratio(cx: &App) -> f32 {
    let options = cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.lyric_display_options();
    LyricLineAnchor::parse_lossy(options.anchor).ratio()
}


use lrc::{LrcLine, LrcWord, parse_lrc};

#[cfg(feature = "kugou")]
use crate::ui::kugou::{OnlineLyric, fetch_online_lyric};

use crate::ui::design::ICON_MD;
use crate::ui::{
    components::{
        icons::{MICROPHONE, icon},
        managed_image::{ImageCacheMode, ManagedImageKey},
        scrollbar::ScrollableHandle,
    },
    models::{CurrentTrack, Models, PlaybackInfo},
    scroll_follow::ease_out_cubic,
    theme::Theme,
    util::{extract_accent, reduced_motion_enabled},
};
use meliora_core::sync::RecoveredRwLock;
use meliora_playback::{interface::PlaybackInterface, thread::PlaybackState};
// 取色的在线分支（resolve_accent）读旁表 cover_url；offline 构建无该分支。
#[cfg(feature = "online_sources")]
use crate::ui::queue_metadata;
use cntp_i18n::tr;
use gpui::prelude::FluentBuilder;
use gpui::*;
use rustc_hash::FxHashMap;
#[cfg(feature = "kugou")]
use std::path::Path;
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

const LYRICS_ACTIVE_LINE_ANIMATION_DURATION: Duration = Duration::from_millis(320);
const LYRICS_USER_INTERACTION_TIMEOUT: Duration = Duration::from_millis(original_presentation::RETURN_TO_FOCUS_DELAY_MS as u64);
/// 上下渐隐遮罩高度：掩盖滚动边缘的硬裁切，越靠面板边缘越透明。
const LYRICS_FADE_MASK_HEIGHT: f32 = 56.0;
/// 按曲目歌词缓存容量（LRU 逐出）：覆盖来回切歌重访的最近曲目。
const LYRIC_CACHE_CAP: usize = 16;
/// 封面取色解码尺寸：256px 对饱和度加权主色已绰绰有余（约 2.1 万个采样
/// 点）。取色图从不绘制——`use_cache=false` 解码即弃，零 RENDER_CACHE
/// 条目、零图集瓦片，像素在提取任务结束时就地释放。
const ACCENT_THUMB_PX: u32 = 256;

/// 单曲歌词加载结果：纯文本原文 + 解析后的时间行（行数据 Arc 共享）。
type CachedLyric = (Option<String>, Option<Arc<Vec<LrcLine>>>);

/// 在线"无歌词"负结果的存活期：TTL 内重访免重发 search 请求，过期后允许
/// 重拉一次——注册表晚到的误判（同 URL 稍后进注册表就能取到歌词）与厂商
/// 补录歌词都会在 TTL 边界自愈，而不是像永久负缓存那样一直给过期的
/// "无歌词"。
const LYRIC_NEGATIVE_TTL: Duration = Duration::from_secs(10 * 60);

/// 单曲歌词缓存条目。
enum LyricCacheEntry {
    /// 正结果：拿来即绘（在线正结果的原文已按 parsed 优先裁剪，见
    /// `cache_lyrics`）。
    Positive(CachedLyric),
    /// 在线负结果（确认无歌词 / 拉取失败）：键为当时的流 URL。
    Negative(Instant),
}

pub struct Lyrics {
    /// 纯文本回退分支的全文（无可解析时间行时）。SharedString（Arc<str>）
    /// 在 `apply_loaded_lyrics` 落地时一次转换，render 每帧克隆只是引用
    /// 计数 bump，滚动逐帧重绘零拷贝。
    content: Option<SharedString>,
    /// Arc 共享：面板、`lyric_cache` 与沉浸页镜像引用同一份行数据，
    /// 传递全程只付引用计数（LrcLine 含逐字 Vec，深拷贝代价可观）。
    parsed: Option<Arc<Vec<LrcLine>>>,
    /// 每次应用加载（本地、缓存命中或在线抓取）都自增：让其他消费者（沉浸视图）
    /// 能镜像 `parsed`，无关的 notify 不会重复克隆它。
    parsed_generation: u64,
    /// Source snapshot never converted in-place; Off instantly restores it.
    original_display: chinese_conversion::DisplaySnapshot,
    conversion_generation: u64,
    conversion_cancel: Option<Arc<AtomicBool>>,
    converter: Option<Arc<opencc_fmmseg::OpenCC>>,
    last_active_line: Option<usize>,
    /// 每次切歌自增；后台加载只有代际仍匹配才落地，所以快速切换绝不会应用
    /// 过期歌词。
    load_generation: usize,
    /// 面板与沉浸页都不可见期间发生过曲目切换：隐藏时整段加载被门控跳过
    /// （每曲 1-3 个在线请求 + KRC 解密解析，或本地 sidecar 读 + 2 次 DB
    /// 查询，全是白付），只置脏；可见性观察者（面板打开 / 沉浸页激活）
    /// 补跑完整加载路径。
    load_pending: bool,
    /// 有界 LRU 缓存，存最近加载的歌词，键为曲目路径（在线曲目是流 URL）：
    /// 来回切歌时直接从缓存取回，不再重读 sidecar 文件 + DB 查询（也不再发出
    /// 那 1-3 个在线请求）。命中即续命——大库歌词面板
    /// 往返切换时不让在屏热条目被插入顺序挤掉。库扫描完成时清空（它是 DB
    /// 歌词的唯一写入方）。在线条目以流 URL 为键，所以同一首歌换了新 URL
    /// 会再抓一次。
    lyric_cache: FxHashMap<PathBuf, LyricCacheEntry>,
    /// 由旧到新的访问序，供 LRU 逐出；键集合与 `lyric_cache` 保持一致。
    lyric_cache_order: Vec<PathBuf>,
    /// 最新的播放位置快照（ms），由位置观察者刷新；驱动逐字卡拉OK进度。
    position_ms: u64,
    karaoke_clock: LyricPlayhead,
    scroll_handle: ScrollHandle,
    /// LRC 分支用的虚拟化变高列表状态：每帧只构建并测量「可见 + 过绘带」内的
    /// 行（准则 §10——屏幕外的歌词不许付渲染代价）。每次切歌在
    /// `apply_loaded_lyrics` 里重置。纯文本回退分支仍用 `scroll_handle`。
    list_state: ListState,
    follow_pending: bool,
    lyric_viewport_signature: Option<(gpui::Size<gpui::Pixels>, gpui::Pixels, u32)>,
    follow_frame_scheduled: bool,
    scroll_follow: LyricSpringFollow,
    blur_motion: LyricBlurMotion,
    follow_seek: bool,
    follow_stagger: bool,
    lyric_edge: Pixels,
    last_user_interaction_at: Option<Instant>,
    return_to_focus_task: Option<gpui::Task<()>>,
    line_emphasis_start_values: Vec<f32>,
    line_emphasis_target_values: Vec<f32>,
    /// `start_line_emphasis_animation` 的复用缓冲：与 start_values 轮换，
    /// 稳态行切换不再新建 Vec。
    emphasis_scratch: Vec<f32>,
    line_emphasis_started_at: Option<Instant>,
    playback_state: Entity<PlaybackState>,
    /// 每首歌主题色（与沉浸页同一提取器，取自当前封面）：活动行高亮与逐字
    /// 扫色的终点色。提取中或无封面时为 None，回退主题文本色。
    accent: Option<Rgba>,
    /// 当前 `accent` 对应的封面键；键未变化时跳过重复提取。
    accent_for: Option<ManagedImageKey>,
}

/// Called by the original source settings workflow, after revocation,
/// selection change and reconnect. Do not keep old authorized lyrics or
/// let a callback from the prior grant update any lyrics surface.
#[cfg(feature = "online_sources")]
pub(crate) fn source_capability_changed(cx: &mut App) {
    crate::ui::library::dismiss_lyric_match_on_source_change(cx);
    let Some(model) = cx.try_global::<crate::ui::desktop_lyrics::DesktopLyricsState>()
        .map(|state| state.lyrics.clone()) else { return };
    model.update(cx, |this, cx| {
        let track = cx.global::<PlaybackInfo>().current_track.read(cx).clone();
        if !track.as_ref().is_some_and(|t| meliora_core::online_sources::is_reserved_queue_path(t.get_path())) { return; }
        this.load_generation = this.load_generation.wrapping_add(1);
        this.reset_track_state();
        this.load_pending = !Lyrics::visible(cx);
        if !this.load_pending { this.load_lyrics_for_track(track, cx); }
        else { cx.notify(); }
    });
}

#[cfg(feature="online_sources")]
pub(crate) fn bili_capability_changed(cx:&mut App) {
    let Some(track)=cx.global::<PlaybackInfo>().current_track.read(cx).as_ref()else{return;};
    if Lyrics::authorized_bili_item(track.get_path(),cx).is_none(){return;}
    let path=track.get_path().clone();
    cx.defer(|cx|{
        if let Some(window)=crate::ui::app::find_main_window(cx) {
            let _=window.update(cx,|main,_,cx|{
                if main.lyric_match.as_ref().is_some_and(|d|!d.read(cx).snapshot().into_editor) {
                    main.lyric_match=None;
                    main.immersive_view.update(cx,|v,cx|v.restore_focus_after_editor(cx));
                    cx.notify();
                }
            });
        }
    });
    refresh_matched_online(&path,cx);
}

#[cfg(feature = "online_sources")]
pub(crate) fn refresh_matched_online(path: &std::path::Path, cx: &mut App) {
    let Some(model) = cx.try_global::<crate::ui::desktop_lyrics::DesktopLyricsState>()
        .map(|state| state.lyrics.clone()) else {return};
    model.update(cx, |this,cx| {
        let track=cx.global::<PlaybackInfo>().current_track.read(cx).clone();
        if !track.as_ref().is_some_and(|t| t.get_path()==path) {return;}
        this.load_generation=this.load_generation.wrapping_add(1);
        this.load_pending=!Lyrics::visible(cx);
        if this.load_pending {this.reset_track_state();cx.notify();}
        else {this.load_lyrics_for_track(track,cx);}
    });
}

pub(crate) fn refresh_matched_local(path:&std::path::Path,cx:&mut App) {
    let Some(model)=cx.try_global::<crate::ui::desktop_lyrics::DesktopLyricsState>().map(|s|s.lyrics.clone())else{return;};
    model.update(cx,|this,cx|{
        this.lyric_cache.remove(path);
        this.lyric_cache_order.retain(|p|p!=path);
        let track=cx.global::<PlaybackInfo>().current_track.read(cx).clone();
        if !track.as_ref().is_some_and(|t|t.get_path()==path){return;}
        this.load_generation=this.load_generation.wrapping_add(1);
        let visible=*cx.global::<Models>().show_lyrics.read(cx)||*cx.global::<Models>().immersive.read(cx)||crate::ui::desktop_lyrics::is_open(cx);
        this.load_pending=!visible;
        if visible {this.load_lyrics_for_track(track,cx);}else{this.reset_track_state();cx.notify();}
    });
}

impl Lyrics {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let playback_info = cx.global::<PlaybackInfo>().clone();
            let current_track = playback_info.current_track.clone();
            let position = playback_info.position;

            let settings = cx.global::<meliora_settings::SettingsGlobal>().model.clone();
            let mut shown_options = settings.read(cx).interface.lyric_display_options();
            cx.observe(&settings, move |this: &mut Lyrics, model, cx| {
                let next = model.read(cx).interface.lyric_display_options();
                if next != shown_options {
                    if next.same_except_blur(shown_options) {
                        shown_options = next;
                        cx.notify();
                        return;
                    }
                    let conversion_changed = shown_options.chinese_conversion != next.chinese_conversion;
                    shown_options = next;
                    if conversion_changed { this.refresh_chinese_conversion(cx); }
                    if let Some(lines) = &this.parsed {
                        this.list_state.remeasure_items(0..virtual_lyric_count(lines.len()));
                    }
                    this.follow_stagger = false;
                    this.follow_pending = this.last_active_line.is_some();
                    cx.notify();
                }
            }).detach();
            let initial_track = current_track.read(cx).clone();

            // 顶栏 `topBarCurrentLyric` 在主窗存活期间始终可见，因此歌词在主窗
            // 期间后台加载；仅在歌词面板/沉浸页/桌面歌词可见时触发面板重绘。
            let startup_visible = true;

            cx.observe(&current_track, |this: &mut Lyrics, ct, cx| {
                cx.defer(crate::ui::library::pending_local_lyrics::pump);
                let track = ct.read(cx).clone();
                // 每首歌主题色跟随曲目切换；放在所有提前 return 的分支之前，
                // 在线歌词路径同样生效。
                this.resolve_accent(cx);

                if track.is_none() {
                    this.load_generation = this.load_generation.wrapping_add(1);
                    this.load_pending = false;
                    this.reset_track_state();
                    this.sync_top_bar_lyric(cx);
                    return;
                }
                this.load_pending = false;
                this.load_lyrics_for_track(track, cx);
            })
            .detach();

            // 队列改写（在线曲目的 cover_url 晚到、position 变化）也重解析
            // 主题色；封面键未变化时 resolve_accent 直接返回，重复触发无成本。
            let queue = cx.global::<Models>().queue.clone();
            cx.observe(&queue, |this: &mut Lyrics, _, cx| {
                cx.defer(crate::ui::library::pending_local_lyrics::pump);
                this.resolve_accent(cx);
                #[cfg(feature = "online_sources")]
                if this.load_pending && Lyrics::visible(cx) {
                    let track = cx.global::<PlaybackInfo>().current_track.read(cx).clone();
                    if track.as_ref().is_some_and(|t| meliora_core::online_sources::is_reserved_queue_path(t.get_path()))
                        && track.as_ref().is_some_and(|t| Lyrics::authorized_item(t.get_path(),cx).is_some() || Lyrics::authorized_bili_item(t.get_path(),cx).is_some())
                    {
                        this.load_pending = false;
                        this.load_lyrics_for_track(track, cx);
                    }
                }
            })
            .detach();

            // 面板打开瞬间补一次主题色解析与挂起的歌词加载：隐藏期间曲目
            // 可能已切换多轮（取色与加载都被可见性门控短路），这里补齐。
            // 键未变 / 无挂起时直接早退，重复开关面板无成本。
            let show_lyrics = cx.global::<Models>().show_lyrics.clone();
            cx.observe(&show_lyrics, |this: &mut Lyrics, flag, cx| {
                this.karaoke_clock.reset(this.position_ms, Instant::now());
                if *flag.read(cx) {
                    this.ensure_loaded(cx);
                    cx.notify();
                }
            })
            .detach();

            // 沉浸页激活同理：右半屏就是歌词视图（镜像 parsed_lines），
            // 挂起的加载在此补跑；重复激活无成本早退。
            let immersive = cx.global::<Models>().immersive.clone();
            cx.observe(&immersive, |this: &mut Lyrics, flag, cx| {
                if *flag.read(cx) {
                    this.load_pending_lyrics(cx);
                }
            })
            .detach();

            cx.observe(&position, |this: &mut Lyrics, pos, cx| {
                let previous_pos_ms = this.position_ms;
                let pos_ms = *pos.read(cx);
                this.position_ms = pos_ms;
                // 面板隐藏时实体仍存活（RightSidebar 持有），但 notify 只会
                // 白白调度一次整窗 draw（所有视图走缓存重放）。状态照常更新，
                // 重新显示时由下一次 render 的动画调度接管。
                let visible = *cx.global::<Models>().show_lyrics.read(cx) && !*cx.global::<Models>().immersive.read(cx);
                let timing = cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.lyric_display_options();
                let running = visible && *this.playback_state.read(cx) == PlaybackState::Playing
                    && timing.word_timing && !reduced_motion_enabled(cx);
                let before = this.karaoke_clock.position();
                if let Some(interface) = cx.try_global::<PlaybackInterface>() {
                    this.karaoke_clock.sync_seek_revision(interface.seek_revision());
                }
                let seek = this.karaoke_clock.observe(pos_ms, Instant::now(), running);
                if seek {
                    this.last_user_interaction_at = None;
                    this.blur_motion.clear_browsing();
                    this.return_to_focus_task = None;
                    this.scroll_follow.cancel();
                    this.follow_seek = true;
                    this.follow_stagger = false;
                    this.follow_pending = this.last_active_line.is_some();
                }
                if let Some(parsed) = &this.parsed {
                    let idx = parsed.partition_point(|l| l.time_ms <= pos_ms);
                    let new_line = if idx == 0 { None } else { Some(idx - 1) };
                    if new_line != this.last_active_line {
                        // 某行停用后一旦滚出过绘带，它在列表 SumTree 里会保留
                        // 最后一次测量到的高度；重新测量它，总高度（以及滚动条）
                        // 才不会漂移一个 emphasis 档位差。
                        if let Some(prev) = this.last_active_line {
                            this.list_state.remeasure_items(virtual_lyric_index(prev)..virtual_lyric_index(prev) + 1);
                        }
                        let reduced_motion = reduced_motion_enabled(cx);
                        this.follow_seek |= pos_ms.abs_diff(previous_pos_ms) > 650;
                        this.follow_stagger = !this.follow_seek && this.last_active_line.is_some() && new_line.is_some();
                        if !this.has_recent_user_interaction() { this.start_line_emphasis_animation(new_line, reduced_motion); }
                        this.last_active_line = new_line;
                        this.follow_pending = new_line.is_some();
                        this.sync_top_bar_lyric(cx);

                        if new_line.is_none() {
                            this.scroll_follow.cancel();
                        }

                        if visible {
                            cx.notify();
                        }
                    } else if visible && (seek || (timing.word_timing && this.last_active_line.is_some_and(|line| {
                        parsed.get(line).is_some_and(|l| {
                            if running {
                                this.karaoke_clock.needs_frame(&l.words) || karaoke::visual_changed(&l.words, before, this.karaoke_clock.position(), true, timing.karaoke)
                            } else if timing.karaoke {
                                karaoke::visual_changed(&l.words, previous_pos_ms as f64, pos_ms as f64, false, true)
                            } else { false }
                        })
                    }))) {
                        if seek { this.start_line_emphasis_animation(this.last_active_line, reduced_motion_enabled(cx)); }
                        cx.notify();
                    }
                }
            })
            .detach();

            let playback_state = cx.global::<PlaybackInfo>().playback_state.clone();

            cx.observe(&playback_state, |this, _state, cx| {
                cx.defer(crate::ui::library::pending_local_lyrics::pump);
                this.karaoke_clock.reset(this.position_ms, Instant::now());
                if let Some(lines) = &this.parsed {
                    this.list_state.remeasure_items(0..virtual_lyric_count(lines.len()));
                }
                this.follow_pending = this.last_active_line.is_some();

                if *cx.global::<Models>().show_lyrics.read(cx) {
                    cx.notify();
                }
            })
            .detach();

            // 库扫描是 DB 歌词的唯一写入方：一次扫描完成时丢弃按曲目缓存的
            // 歌词，让重扫到的歌词被重新读取，而不是从缓存里取到过期内容
            // （与 `build_models` 里的专辑缓存重置同理）。
            let scan_state = cx.global::<Models>().scan_state.clone();
            cx.observe(&scan_state, |this, scan_event, cx| {
                if scan_event.read(cx).is_complete_with_changes() {
                    this.lyric_cache.clear();
                    this.lyric_cache_order.clear();
                    // A rescan can add or change lyrics for the *current*
                    // local track without a track-change notification.
                    // Invalidate any in-flight old result, then re-read only
                    // when a lyrics surface is visible (or on next open).
                    let track = cx.global::<PlaybackInfo>().current_track.read(cx).clone();
                    if track
                        .as_ref()
                        .is_some_and(|t| !crate::ui::availability::is_online_path(t.get_path()))
                    {
                        this.load_generation = this.load_generation.wrapping_add(1);
                        let visible = *cx.global::<Models>().show_lyrics.read(cx)
                            || *cx.global::<Models>().immersive.read(cx)
                            || crate::ui::desktop_lyrics::is_open(cx);
                        this.load_pending = !visible;
                        if visible {
                            this.load_lyrics_for_track(track, cx);
                        }
                    }
                }
            })
            .detach();

            // 内容以空状态起步（渲染同切歌已在途的状态）；歌词在上面于线程外落地。
            let mut this = Self {
                content: None,
                parsed: None,
                load_generation: 0,
                load_pending: !startup_visible,
                parsed_generation: 0,
                original_display: (None, None),
                conversion_generation: 0,
                conversion_cancel: None,
                converter: None,
                lyric_cache: FxHashMap::default(),
                lyric_cache_order: Vec::new(),
                last_active_line: None,
                position_ms: *position.read(cx),
                karaoke_clock: LyricPlayhead::new(*position.read(cx), Instant::now()),
                scroll_handle: ScrollHandle::new(),
                list_state: ListState::new(0, ListAlignment::Top, px(400.0)),
                follow_pending: false,
                lyric_viewport_signature: None,
                follow_frame_scheduled: false,
                scroll_follow: LyricSpringFollow::default(),
                blur_motion: LyricBlurMotion::default(),
                follow_seek: false,
                follow_stagger: false,
                lyric_edge: px(0.0),
                last_user_interaction_at: None,
                return_to_focus_task: None,
                line_emphasis_start_values: Vec::new(),
                line_emphasis_target_values: Vec::new(),
                emphasis_scratch: Vec::new(),
                line_emphasis_started_at: None,
                playback_state,
                accent: None,
                accent_for: None,
            };
            this.resolve_accent(cx);
            if startup_visible {
                this.load_lyrics_for_track(initial_track, cx);
            }
            this
        })
    }

    /// 当前曲目已解析的歌词行，供自己渲染歌词的消费者使用（沉浸视图镜像这份
    /// 而不是二次加载——含在线抓取）。与 `self.parsed` 及按曲目缓存 Arc 共享：
    /// 克隆只是一次引用计数自增，不复制任何行数据。配合
    /// [`Self::parsed_generation`] 廉价地检测变化。
    pub(crate) fn parsed_lines(&self) -> Option<Arc<Vec<LrcLine>>> {
        self.parsed.clone()
    }

    /// 当前曲目的纯文本回退歌词（无时间轴 LRC/KRC 时由 `apply_loaded_lyrics` 保留）。
    /// `SharedString` 克隆只增引用计数。
    pub(crate) fn content_text(&self) -> Option<SharedString> {
        self.content.clone()
    }

    /// 当前曲目的每首歌主题色（取自封面），桌面歌词悬浮窗与沉浸页共用。
    /// 提取中或无封面时为 None，消费方回退主题文本色。
    pub(crate) fn accent(&self) -> Option<Rgba> {
        self.accent
    }

    /// 每次应用加载都自增的代际计数；见 [`Self::parsed_lines`]。
    pub(crate) fn parsed_generation(&self) -> u64 {
        self.parsed_generation
    }

    /// One blocking job per local cache miss. Prefer a saved LRC (including
    /// explicit plain text), then sibling word-timed YRC/QRC sidecars, and use
    /// a matching tag only to recover word spans or as embedded fallback.
    fn read_local_lyrics(path: &std::path::Path) -> Option<CachedLyric> {
        use crate::ui::library::track_editor_io::playback_embedded_lyrics;
        use meliora_core::media::text::{LOCAL_LYRIC_LIMIT, read_local_lrc, read_local_qrc, read_local_yrc};
        // Native Apple Music / AMLL TTML sidecar next to the audio file (preserves duet & syllable spans).
        let ttml_path = path.with_extension("ttml");
        if let Ok(meta) = std::fs::metadata(&ttml_path)
            && meta.is_file()
            && meta.len() <= LOCAL_LYRIC_LIMIT as u64
            && let Ok(raw) = std::fs::read_to_string(&ttml_path)
            && let Some(parsed) = lrc::parse_ttml(&raw)
        {
            return Some((Some(raw), Some(Arc::new(parsed))));
        }
        if let Some(raw) = read_local_lrc(path) {
            let mut parsed = parse_lyrics(&raw);
            if let Some(rows) = parsed.as_mut()
                && rows.iter().any(|r| !r.text.is_empty() && r.words.is_empty())
                && let Some(tag) = playback_embedded_lyrics(path)
                && (tag.contains('<') || tag.contains('(') || tag.contains("[awlrc:"))
                && let Some(full) = parse_lyrics(&tag)
            {
                lrc::restore_matching_timing(rows, full);
            }
            return Some((Some(raw), parsed.map(Arc::new)));
        }
        if let Some(raw) = read_local_yrc(path).or_else(|| read_local_qrc(path)) {
            let parsed = parse_lyrics(&raw).map(Arc::new);
            return Some((Some(raw), parsed));
        }
        let raw = playback_embedded_lyrics(path)?;
        let parsed = parse_lyrics(&raw).map(Arc::new);
        Some((Some(raw), parsed))
    }

    /// PortableSession::loadLyrics checks pending writes, the LRC and the
    /// live audio tag. A scan may predate a tag edit or a sidecar removal.
    pub(crate) async fn load_lyrics_off_thread(
        pool: &sqlx::SqlitePool,
        path: PathBuf,
    ) -> CachedLyric {
        use meliora_core::media::text::{LOCAL_LYRIC_LIMIT, read_local_krc};
        if let Some(raw) = crate::ui::library::pending_local_lyrics::visible_pending(pool, &path).await {
            let parsed = parse_lyrics(&raw).map(Arc::new);
            return (Some(raw), parsed);
        }
        let audio = path.clone();
        if let Ok(Some(loaded)) = meliora_core::RUNTIME
            .spawn_blocking(move || Self::read_local_lyrics(&audio)).await
        {
            return loaded;
        }

        // Offline files and formats only understood by the scanner can
        // still have usable indexed lyrics. Keep legacy plain KRC last.
        if let Ok(Some(track)) = meliora_library::db::get_track_by_path(pool, &path).await
            && let Ok(Some(content)) = meliora_library::db::lyrics_for_track(pool, track.id).await
            && content.len() <= LOCAL_LYRIC_LIMIT && !content.trim().is_empty()
            && !content.starts_with("krc1") && !content.contains('\0')
        {
            let parsed = parse_lyrics(&content).map(Arc::new);
            return (Some(content), parsed);
        }
        if let Ok(Some(krc)) = meliora_core::RUNTIME
            .spawn_blocking(move || read_local_krc(&path)).await
            && let Some(parsed) = krc::parse_krc(&krc)
        {
            return (Some(krc), Some(Arc::new(parsed)));
        }
        (None, None)
    }

    /// 在共享运行时上跑 [`Self::load_lyrics_off_thread`] 并等待结果（启动与
    /// 切歌路径共用）。`None` 路径（没有当前曲目）短路返回空对，panic 或
    /// join 失败同样如此——UI 随后保持空状态。
    async fn load_lyrics_via_runtime(
        pool: sqlx::SqlitePool,
        path: Option<PathBuf>,
    ) -> (Option<String>, Option<Arc<Vec<LrcLine>>>) {
        meliora_core::RUNTIME
            .spawn(async move {
                match path {
                    Some(path) => Self::load_lyrics_off_thread(&pool, path).await,
                    None => (None, None),
                }
            })
            .await
            .unwrap_or((None, None))
    }

    /// 为新选中的曲目重置歌词显示状态。
    #[cfg_attr(not(feature = "kugou"), allow(dead_code))]
    fn reset_track_state(&mut self) {
        self.cancel_conversion();
        self.original_display = (None, None);
        self.content = None;
        self.parsed = None;
        self.parsed_generation += 1;
        self.last_active_line = None;
        self.position_ms = 0;
        self.karaoke_clock.reset(0, Instant::now());
        self.follow_pending = false;
        self.scroll_follow.cancel();
        self.blur_motion.reset();
        self.follow_seek = false;
        self.follow_stagger = false;
        self.last_user_interaction_at = None;
        self.return_to_focus_task = None;
        self.line_emphasis_started_at = None;
        self.line_emphasis_start_values.clear();
        self.line_emphasis_target_values.clear();
        self.list_state.reset_with_uniform_height(0, px(60.0));
        self.scroll_handle.set_offset(gpui::Point {
            x: px(0.0),
            y: px(0.0),
        });
    }

    fn sync_top_bar_lyric(&self, cx: &mut Context<Self>) {
        let next = self
            .last_active_line
            .and_then(|idx| self.parsed.as_ref()?.get(idx))
            .map(|line| line.text.trim())
            .filter(|text| !text.is_empty())
            .map(|text| SharedString::from(text.to_owned()))
            .unwrap_or_default();
        let entity = cx.global::<PlaybackInfo>().current_lyric_line.clone();
        if *entity.read(cx) != next {
            entity.write(cx, next);
        }
    }

    /// 把一份加载完成的歌词（缓存命中或后台加载结果）应用为当前曲目的歌词
    /// 状态，并通知视图。
    fn apply_loaded_lyrics(
        &mut self,
        content: Option<String>,
        parsed: Option<Arc<Vec<LrcLine>>>,
        cx: &mut Context<Self>,
    ) {
        // 解析成功即丢弃全文（与 cache_lyrics 的裁剪同判据：content 私有
        // 字段只有这里是写点，读点仅 render 的三态门控与纯文本回退分支，
        // 后者只在 parsed 为 None 时可达）——保留只会让 LRC/DB 大文本随本
        // 实体驻留整个会话。parsed 为 None 时才转 SharedString（Arc<str>）：
        // render 每帧克隆只是引用计数 bump，滚动逐帧重绘不再对全文做两份
        // memcpy。
        self.content = if parsed.is_some() {
            None
        } else {
            content.map(|raw| {
                let plain=raw.strip_prefix("[awlrc:").and_then(|s|s.split_once(']')).map(|(_,tail)|tail.trim_start_matches(['\r','\n']));
                SharedString::from(plain.unwrap_or(raw.as_str()))
            })
        };
        self.parsed = parsed;
        self.original_display = (self.content.clone(), self.parsed.clone());
        self.lyric_viewport_signature = None;
        self.parsed_generation += 1;
        let line_count = self.parsed.as_ref().map_or(0, |parsed| parsed.len());
        self.last_active_line = None;
        self.follow_pending = false;
        self.scroll_follow.cancel();
        self.blur_motion.reset();
        self.follow_seek = false;
        self.follow_stagger = false;
        self.last_user_interaction_at = None;
        self.return_to_focus_task = None;
        // clear + resize 复用容量：切歌时行数通常相近，稳态零分配。
        self.line_emphasis_start_values.clear();
        self.line_emphasis_target_values.clear();
        self.line_emphasis_start_values.resize(line_count, 0.0);
        self.line_emphasis_target_values.resize(line_count, 0.0);
        // 切歌等于一张新列表：用统一的高度提示重建，好让滚动条在首次绘制
        // 收敛它之前大致正确。`reset` 同时把视图送回顶部，这本就是原有的
        // 按曲目滚动行为。
        self.list_state
            .reset_with_uniform_height(virtual_lyric_count(line_count), px(90.0));
        if self.parsed.is_none() {
            // 纯文本回退分支仍然经 `scroll_handle` 滚动
            self.scroll_handle.set_offset(gpui::Point {
                x: px(0.0),
                y: px(0.0),
            });
        } else {
            // 用实时位置给活动行播种：在暂停期间应用的待加载歌词（隐藏期间
            // 切了歌之后才打开面板）等不到位置 tick，若把列表留在第 0 行
            // 就会一直显示错的歌词，直到恢复播放。
            let position_ms = *cx.global::<PlaybackInfo>().position.read(cx);
            self.position_ms = position_ms;
            self.karaoke_clock.reset(position_ms, Instant::now());
            let parsed = self
                .parsed
                .as_deref()
                .map(Vec::as_slice)
                .unwrap_or_default();
            let index = parsed.partition_point(|line| line.time_ms <= position_ms);
            let active = index.checked_sub(1);
            self.last_active_line = active;
            self.follow_pending = active.is_some();
            let reduced_motion = reduced_motion_enabled(cx);
            self.start_line_emphasis_animation(active, reduced_motion);
        }
        self.refresh_chinese_conversion(cx);
        self.sync_top_bar_lyric(cx);
        cx.notify();
    }

    fn cancel_conversion(&mut self) {
        self.conversion_generation = self.conversion_generation.wrapping_add(1);
        if let Some(token) = self.conversion_cancel.take() {
            token.store(true, Ordering::Relaxed);
        }
    }

    fn publish_converted_display(&mut self, snapshot: chinese_conversion::DisplaySnapshot, cx: &mut Context<Self>) {
        let same_parsed = match (&self.parsed, &snapshot.1) {
            (Some(a), Some(b)) => Arc::ptr_eq(a,b),
            (None,None) => true,
            _ => false,
        };
        if same_parsed && self.content == snapshot.0 { return; }
        (self.content, self.parsed) = snapshot;
        self.parsed_generation = self.parsed_generation.wrapping_add(1);
        if let Some(lines) = &self.parsed {
            self.list_state.remeasure_items(0..virtual_lyric_count(lines.len()));
        }
        self.lyric_viewport_signature = None;
        self.follow_pending = self.last_active_line.is_some();
        self.follow_stagger = false;
        self.sync_top_bar_lyric(cx);
        cx.notify();
    }

    fn refresh_chinese_conversion(&mut self, cx: &mut Context<Self>) {
        let mode = cx.global::<meliora_settings::SettingsGlobal>().model.read(cx)
            .interface.lyrics_chinese_conversion;
        self.cancel_conversion();
        self.publish_converted_display(self.original_display.clone(), cx);
        if mode == LyricChineseConversion::Off {
            self.converter = None;
            return;
        }
        let original = self.original_display.clone();
        if original.0.is_none() && original.1.is_none() { return; }
        let generation = self.conversion_generation;
        let token = Arc::new(AtomicBool::new(false));
        self.conversion_cancel = Some(token.clone());
        let cc = self.converter.clone();
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME.spawn_blocking(move || {
                if token.load(Ordering::Relaxed) { return Err("cancelled".to_owned()); }
                let cc = match cc { Some(cc) => cc, None => chinese_conversion::converter()? };
                let converted = chinese_conversion::convert_document(&cc, mode, &original, &token)?;
                Ok::<_, String>((cc, converted))
            }).await;
            this.update(cx, |this, cx| {
                if generation != this.conversion_generation { return; }
                this.conversion_cancel = None;
                let model = cx.global::<meliora_settings::SettingsGlobal>().model.clone();
                if model.read(cx).interface.lyrics_chinese_conversion != mode { return; }
                match result {
                    Ok(Ok((cc, converted))) => {
                        this.converter = Some(cc);
                        this.publish_converted_display(converted, cx);
                    }
                    _ => {
                        // Fail honestly and restore the reversible Off setting.
                        this.converter = None;
                        let chinese = model.read(cx).interface.language.starts_with("zh");
                        model.update(cx, |settings,cx| {
                            settings.interface.lyrics_chinese_conversion = LyricChineseConversion::Off;
                            meliora_settings::save_settings(cx, settings);
                            cx.notify();
                        });
                        meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::error(
                            (if chinese { "无法转换歌词，已恢复原文。" } else { "Lyric conversion failed; original text restored." }).into()
                        ));
                    }
                }
            }).ok();
        }).detach();
    }

    /// 缓存查询：正结果原样返回；在线负结果在 TTL 内返回空（免重发
    /// search 请求），过期视为未命中（条目保留，重拉落地后被覆盖）。命中
    /// 即 LRU 续命。
    fn cached_lyrics(&mut self, key: &std::path::Path) -> Option<CachedLyric> {
        let hit = match self.lyric_cache.get(key) {
            Some(LyricCacheEntry::Positive(loaded)) => Some(loaded.clone()),
            Some(LyricCacheEntry::Negative(at)) => {
                (at.elapsed() < LYRIC_NEGATIVE_TTL).then_some((None, None))
            }
            None => None,
        };
        if hit.is_some() {
            // 直接按 &Path 比对，命中时把原 PathBuf 从队列里摘下再挂回尾部，
            // 不再为 LRU 续命克隆一份路径。
            if let Some(idx) = self
                .lyric_cache_order
                .iter()
                .position(|k| k.as_path() == key)
            {
                let path = self.lyric_cache_order.remove(idx);
                self.lyric_cache_order.push(path);
            }
        }
        hit
    }

    /// 把加载好的歌词插入有界 LRU 缓存：命中会先把键挪到顺序表尾部（见
    /// `cached_lyrics`），超过 [`LYRIC_CACHE_CAP`] 时逐出最久未用的条目。
    fn cache_lyrics(&mut self, path: PathBuf, loaded: (Option<String>, Option<Arc<Vec<LrcLine>>>)) {
        // 在线"无歌词"不再裸跳过而是带 TTL 负缓存（见 LYRIC_NEGATIVE_TTL）；
        // 本地路径的空结果仍按正结果缓存——sidecar/DB 本来就没有，重访
        // 直接命中，行为与旧版一致。
        let entry = if loaded.0.is_none()
            && loaded.1.is_none()
            && crate::ui::availability::is_online_path(&path)
        {
            LyricCacheEntry::Negative(Instant::now())
        } else {
            // 解析成功后全文不再被任何消费方读取（渲染的纯文本回退分支仅在
            // parsed 为 None 时走）：缓存丢弃原文只留解析行，省 16 条 × 数百
            // KB 的 KRC/LRC 原文冗余驻留。命中后 apply_loaded_lyrics 收到的
            // content 即 None——渲染门控以 parsed 优先判定（见 render 的三态
            // 分支），纯文本回退仍以 content 为准，行为不变。
            let loaded = match loaded.1 {
                Some(_) => (None, loaded.1),
                None => loaded,
            };
            LyricCacheEntry::Positive(loaded)
        };
        if let Some(idx) = self.lyric_cache_order.iter().position(|k| *k == path) {
            self.lyric_cache_order.remove(idx);
        }
        self.lyric_cache_order.push(path.clone());
        self.lyric_cache.insert(path, entry);
        while self.lyric_cache_order.len() > LYRIC_CACHE_CAP {
            let oldest = self.lyric_cache_order.remove(0);
            self.lyric_cache.remove(&oldest);
        }
    }

    /// 播放镜像所指「此刻正在播放」曲目的路径字符串：在线抓取路径会拿它与
    /// 自己出发时的路径比对，于是用户已经离开的那首歌的陈旧响应会被丢弃，
    /// 而不是覆盖当前歌词。
    #[cfg_attr(not(feature = "kugou"), allow(dead_code))]
    fn current_track_path(cx: &App) -> Option<String> {
        cx.global::<PlaybackInfo>()
            .current_track
            .read(cx)
            .as_ref()
            .map(|t| t.get_path().to_string_lossy().into_owned())
    }

    /// 解析当前曲目的封面键并在封面变化时重提取每首歌主题色（与沉浸页
    /// 同一提取器）。取色图从不绘制：`use_cache=false` 解码即弃——零
    /// RENDER_CACHE 条目、零图集瓦片，256px 像素缓冲在提取任务结束时
    /// 就地释放；键未变化时直接返回，重复触发无成本。
    /// 任一消费者变为可见（侧栏面板、沉浸视图、桌面歌词窗口）：把隐藏期间
    /// 跳过的那些活补上。
    pub(crate) fn ensure_loaded(&mut self, cx: &mut Context<Self>) {
        self.resolve_accent(cx);
        self.load_pending_lyrics(cx);
    }

    fn resolve_accent(&mut self, cx: &mut Context<Self>) {
        // 可见性门控：取色结果由歌词面板与桌面歌词窗消费（沉浸页有独立
        // 的提取链）；两者都关闭时每次切歌的封面解码/提取是纯白付。与
        // 位置观察者"隐藏时状态照常更新"的取舍不同——这边省的是每曲
        // 一次的全图解码。打开任一消费者时由可见性观察者补一次解析。
        if !*cx.global::<Models>().show_lyrics.read(cx) && !crate::ui::desktop_lyrics::is_open(cx) {
            return;
        }
        let queue = cx.global::<Models>().queue.clone();
        let item = {
            let queue = queue.read(cx);
            // queue.position 的 0 是双义值（停止哨兵 vs 队头在播）：停止态取队头
            // 封面取色会把「没在播」错当首曲，按契约加播放态守卫。
            if *self.playback_state.read(cx) == PlaybackState::Stopped {
                None
            } else {
                queue.data.read_recovered().get(queue.position).cloned()
            }
        };
        let mut cover_key = None;
        if let Some(item) = &item {
            // 取色只需要小图：在线曲目用缩略图变体（而非沉浸页背景的
            // 大图变体），本地曲目读内嵌/sidecar 封面。句柄取自旁表
            // （P2-B step 4）：这里只一次性读 cover_url，不驻留句柄。
            #[cfg(feature = "online_sources")]
            if let Some(key) = queue_metadata::queue_ui_data(cx, item)
                .read(cx).as_ref().and_then(|data| ManagedImageKey::queue_cover(data, false))
            {
                cover_key = Some(key);
            }
            if cover_key.is_none() {
                cover_key = Some(ManagedImageKey::track_file(item.get_path()));
            }
        }
        if self.accent_for.as_ref() == cover_key.as_ref() {
            return;
        }
        // 换封面的瞬间先回到主题回退色，新主题色异步落地。
        self.accent = None;
        self.accent_for = cover_key.clone();
        let Some(key) = cover_key else {
            return;
        };

        let pool = cx.global::<crate::ui::app::Pool>().0.clone();
        let key_for_guard = key.clone();
        cx.spawn(async move |this, cx| {
            let accent = meliora_core::RUNTIME
                .spawn(async move {
                    key.retrieve(pool, ACCENT_THUMB_PX, ImageCacheMode::None)
                        .await
                        .ok()
                        .flatten()
                        .and_then(|image| extract_accent(&image))
                })
                .await
                .unwrap_or_else(|error| {
                    tracing::warn!(%error, "lyrics: accent task failed");
                    None
                });
            this.update(cx, |this, cx| {
                if this.accent_for.as_ref() == Some(&key_for_guard) {
                    this.accent = accent;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// 把抓取到的在线歌词应用为当前曲目的歌词并存进按曲目缓存。调用方已经用
    /// [`Self::current_track_path`] 确认用户没切歌；`expected` 是发起这次抓取时
    /// 的路径。
    #[cfg_attr(not(feature = "kugou"), allow(dead_code))]
    fn apply_online_lyrics(
        &mut self,
        expected: Option<&str>,
        loaded: (Option<String>, Option<Arc<Vec<LrcLine>>>),
        cx: &mut Context<Self>,
    ) {
        self.reset_track_state();
        // 主流（解析成功）不再克隆全文传给 apply——apply 端同判据丢弃，全文
        // memcpy 白付；parsed 为 None 时仍克隆，缓存拿到的是原始 loaded
        // （负缓存判定与"解析成功裁原文"由 cache_lyrics 自行处理）。
        let content = if loaded.1.is_some() {
            None
        } else {
            loaded.0.clone()
        };
        self.apply_loaded_lyrics(content, loaded.1.clone(), cx);
        if let Some(key) = expected.map(PathBuf::from) {
            self.cache_lyrics(key, loaded);
        }
    }

    /// 可见性恢复（面板打开 / 沉浸页激活）时补跑被门控跳过的加载。
    /// 无挂起时零成本早退；有挂起则对当前曲目走 [`Self::load_lyrics_for_track`]
    /// ——reset_track_state 在其中同步清态，打开瞬间不回放上一首的行。
    fn load_pending_lyrics(&mut self, cx: &mut Context<Self>) {
        if !self.load_pending {
            return;
        }
        self.load_pending = false;
        let track = cx.global::<PlaybackInfo>().current_track.read(cx).clone();
        self.load_lyrics_for_track(track, cx);
    }

    #[cfg(feature = "online_sources")]
    fn visible(cx: &App) -> bool {
        *cx.global::<Models>().show_lyrics.read(cx)
            || *cx.global::<Models>().immersive.read(cx)
            || crate::ui::desktop_lyrics::is_open(cx)
    }

    #[cfg(feature = "online_sources")]
    pub(crate) fn authorized_item(path: &std::path::Path, cx: &App) -> Option<(
        meliora_core::online_sources::lx_resolver::AuthorizedLxTrack,
        meliora_core::online_sources::OnlineDisplay,
    )> {
        use meliora_core::online_sources::OnlineIdentity;
        let queue = cx.global::<Models>().queue.read(cx);
        let data = queue.data.read_recovered();
        let item = data.get(queue.position)?;
        if item.get_path() != path { return None; }
        let Some(OnlineIdentity::AuthorizedLx(key)) = item.online_identity() else { return None; };
        if key.queue_marker() != path { return None; }
        Some((key.clone(), item.persisted_display()?))
    }

    #[cfg(feature = "online_sources")]
    pub(crate) fn authorized_bili_item(path:&std::path::Path,cx:&App)->Option<(
        meliora_core::online_sources::bilibili_playback::AuthorizedBiliTrack,
        meliora_core::online_sources::OnlineDisplay,
    )> {
        use meliora_core::online_sources::OnlineIdentity;
        let queue=cx.global::<Models>().queue.read(cx);
        let data=queue.data.read_recovered();
        let item=data.get(queue.position)?;
        if item.get_path()!=path {return None;}
        let Some(OnlineIdentity::AuthorizedBili(key))=item.online_identity() else{return None;};
        if key.queue_marker()!=path{return None;}
        Some((key.clone(),item.persisted_display()?))
    }

    #[cfg(feature="online_sources")]
    fn load_bili_matched(&mut self,path:PathBuf,key:meliora_core::online_sources::bilibili_playback::AuthorizedBiliTrack,
        generation:usize,cx:&mut Context<Self>) {
        use meliora_core::online_sources::{catalog_search::CatalogProvider,lx_resolver::selection_for_lyrics};
        if !cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.bilibili_source_enabled{return;}
        let pool=cx.global::<crate::ui::app::Pool>().0.clone();
        let expected=key.clone();
        self.load_pending=false;
        cx.spawn(async move|this,cx|{
            let result=meliora_core::RUNTIME.spawn(async move{
                // Only explicit saved overrides for the authenticated video.
                // Do not derive or request media, subtitles, or lyrics at load.
                if !key.current(){return None;}
                let selection=selection_for_lyrics(CatalogProvider::Netease).or_else(||selection_for_lyrics(CatalogProvider::Kuwo)).or_else(||selection_for_lyrics(CatalogProvider::Kugou)).or_else(||selection_for_lyrics(CatalogProvider::Migu)).or_else(||selection_for_lyrics(CatalogProvider::Tencent))?;
                let approved=meliora_core::source_store::ApprovedSource::capture_for_selection(
                    &meliora_core::source_store::profile_store(),&selection).ok()?;
                let target=matched_online::MatchedTarget::Bili{track:key,lyric_source:selection};
                let raw=matched_online::load(&pool,&target).await.ok().flatten()?;
                let parsed=parse_lyrics(&raw).map(Arc::new);
                Some((raw,parsed,approved.grant().clone()))
            }).await.ok().flatten();
            let Some((raw,parsed,grant))=result else{return;};
            this.update(cx,|this,cx|{
                if this.load_generation!=generation ||
                    !cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.bilibili_source_enabled ||
                    !cx.global::<PlaybackInfo>().current_track.read(cx).as_ref().is_some_and(|t|t.get_path()==&path) ||
                    Self::authorized_bili_item(&path,cx).is_none_or(|(k,_)|k!=expected)||
                    !expected.current() || !grant.is_current(){return;}
                if !Self::visible(cx){this.load_pending=true;return;}
                this.position_ms=*cx.global::<PlaybackInfo>().position.read(cx);
                this.apply_loaded_lyrics(Some(raw),parsed,cx);
            }).ok();
        }).detach();
    }

    #[cfg(feature = "online_sources")]
    fn load_authorized_lyrics(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        use meliora_core::online_sources::lx_resolver::can_request_lyrics;
        self.reset_track_state();
        self.position_ms = *cx.global::<PlaybackInfo>().position.read(cx);
        self.load_generation = self.load_generation.wrapping_add(1);
        let generation = self.load_generation;
        cx.notify();
        let Some((key, display)) = Self::authorized_item(&path, cx) else {
            if let Some((key,_))=Self::authorized_bili_item(&path,cx) {
                self.load_bili_matched(path,key,generation,cx);
                return;
            }
            // SongChanged can arrive before QueuePositionChanged. Revisit
            // on the queue notification, but never look up another item.
            self.load_pending = true;
            return;
        };
        let automatic=can_request_lyrics(&key);
        if !automatic && !meliora_core::online_sources::lx_resolver::lyric_match_probe_available(){return;}
        self.load_pending = false;
        let catalog = key.catalog_from_display(&display);
        let expected = key.clone();
        let pool = cx.global::<crate::ui::app::Pool>().0.clone();
        // Explicit user-selected overrides are keyed by exact authorization,
        // not by a CDN URL or an automatic response cache.
        // No persistent/cross-generation cache for automatic results. The session and its broker
        // independently check authorization, including during result return.
        cx.spawn(async move |this, cx| {
            let saved_key = key.clone();
            if let Some((raw, parsed, grant)) = meliora_core::RUNTIME.spawn(async move {
                let approved=meliora_core::source_store::ApprovedSource::capture_for_selection(
                    &meliora_core::source_store::profile_store(),saved_key.selection()).ok()?;
                let target=matched_online::MatchedTarget::Lx(saved_key);
                let raw=matched_online::load(&pool,&target).await.ok().flatten()?;
                let parsed=parse_lyrics(&raw).map(Arc::new);
                Some((raw,parsed,approved.grant().clone()))
            }).await.ok().flatten() {
                this.update(cx, |this,cx| {
                    if this.load_generation != generation ||
                        !cx.global::<PlaybackInfo>().current_track.read(cx).as_ref().is_some_and(|t| t.get_path()==&path) ||
                        Self::authorized_item(&path,cx).is_none_or(|(k,_)| k!=expected) ||
                        !meliora_core::online_sources::lx_resolver::lyric_match_probe_available() || !grant.is_current() {
                        return;
                    }
                    if !Self::visible(cx) {this.load_pending=true;return;}
                    this.position_ms=*cx.global::<PlaybackInfo>().position.read(cx);
                    this.apply_loaded_lyrics(Some(raw),parsed,cx);
                }).ok();
                return;
            }
            if !automatic{return;}
            let result = meliora_core::RUNTIME.spawn(async move {
                let store = meliora_core::source_store::profile_store();
                let result = key.resolve_lyrics(&store, &catalog).await.ok()?;
                let parsed = lrc::parse_authorized_lyrics(&result.lyrics).map(Arc::new);
                Some((result, parsed))
            }).await.ok().flatten();
            let Some((result, parsed)) = result else { return };
            this.update(cx, |this, cx| {
                let current = cx.global::<PlaybackInfo>().current_track.read(cx);
                if this.load_generation != generation
                    || !current.as_ref().is_some_and(|t| *t.get_path() == path)
                    || Self::authorized_item(&path, cx).is_none_or(|(key, _)| key != expected)
                    || !result.is_current(&expected)
                { return; }
                if !Self::visible(cx) { this.load_pending = true; return; }
                let content = if parsed.is_none() && !result.lyrics.lyric.trim().is_empty() {
                    Some(result.lyrics.lyric)
                } else { None };
                this.position_ms = *cx.global::<PlaybackInfo>().position.read(cx);
                this.apply_loaded_lyrics(content, parsed, cx);
            }).ok();
        }).detach();
    }

    /// 当前曲目的完整歌词加载路径：在线分发（kugou 注册表）+
    /// 本地 sidecar/DB + 每曲缓存命中。切歌观察者与可见性补跑共用；调用方
    /// 保证面板或沉浸页可见。
    fn load_lyrics_for_track(&mut self, track: Option<CurrentTrack>, cx: &mut Context<Self>) {
        #[cfg(feature = "online_sources")]
        if let Some(path) = track.as_ref().map(|t| t.get_path())
            .filter(|p| meliora_core::online_sources::is_reserved_queue_path(p))
        {
            self.load_authorized_lyrics(path.clone(), cx);
            return;
        }
        #[cfg(feature = "kugou")]
        if track
            .as_ref()
            .is_some_and(|t| crate::ui::availability::is_online_path(t.get_path()))
        {
            // 让已在途的本地（sidecar/DB）加载失效：下面的在线抓取由「当前路径」
            // 检查守护，而本地加载由这个代际守护。
            self.load_generation += 1;

            // 在线流：派给持有它的那个音源。没匹配上任何注册表的在线路径会
            // 落到下面的本地歌词处理。
            let path = track.as_ref().map(|t| t.get_path().as_path());
            if path
                .and_then(crate::ui::kugou::online_track_matching_path)
                .is_some()
            {
                self.reset_track_state();
                self.fetch_online_lyrics(path, cx);
                return;
            }
        }

        // 同步清空，好让快速切换绝不会露出上一首的行；随后在主线程之外解析
        // sidecar/DB——原来的同步路径每次切歌都要在 UI 线程上做一趟文件读加
        // 两次 DB 查询。
        self.reset_track_state();
        self.last_user_interaction_at = None;
        self.return_to_focus_task = None;
        self.load_generation += 1;
        let generation = self.load_generation;

        // 有界的按曲目缓存：切回最近播过的歌时直接从缓存取回已加载的歌词，
        // 不再重读 sidecar 文件 + DB 查询。
        if let Some(loaded) = track
            .as_ref()
            .and_then(|t| self.cached_lyrics(t.get_path()))
        {
            self.apply_loaded_lyrics(loaded.0, loaded.1, cx);
            return;
        }

        // 先广播已清空状态，避免异步读取期间右侧面板或经典播放页继续停留在上一首。
        cx.notify();

        let pool = cx.global::<crate::ui::app::Pool>().0.clone();
        let track_path = track.as_ref().map(|t| t.get_path().clone());
        let cache_key = track_path.clone();

        cx.spawn(async move |this, cx| {
            let loaded = Self::load_lyrics_via_runtime(pool, track_path).await;

            this.update(cx, |this, cx| {
                if this.load_generation != generation {
                    return;
                }
                if let Some(path) = cache_key {
                    this.cache_lyrics(path, loaded.clone());
                }
                this.apply_loaded_lyrics(loaded.0, loaded.1, cx);
            })
            .ok();
        })
        .detach();
    }

    /// 抓取 `path` 处正在播放的在线（酷狗）曲目歌词并换上。带守卫，上一首
    /// 的陈旧响应不会覆盖当前曲目。
    #[cfg(feature = "kugou")]
    fn fetch_online_lyrics(&mut self, path: Option<&Path>, cx: &mut Context<Self>) {
        // 有界的按曲目缓存：切回最近播过的歌时跳过搜索 + 抓取的网络往返
        // （下面的流映射查询只为这次抓取服务）。已确认无歌词的新负条目同样跳过。
        if let Some(loaded) = path.and_then(|key| self.cached_lyrics(key)) {
            self.apply_loaded_lyrics(loaded.0, loaded.1, cx);
            return;
        }

        let Some(track) = path.and_then(crate::ui::kugou::online_track_matching_path) else {
            return;
        };
        let expected = path.map(|p| p.to_string_lossy().into_owned());
        cx.notify();

        cx.spawn(async move |this, cx| {
            let lyric = fetch_online_lyric(&track).await;

            // 在 UI 线程之外解析：KRC 是两趟全文扫描加 JSON 块反序列化，而
            // 上面的抓取本就跑在运行时上，所以这里继续留在那里，不必为了
            // 解析回到主线程。
            let (parsed, content) = meliora_core::RUNTIME
                .spawn(async move {
                    let parsed = match &lyric {
                        // 在线 LRC 与本地走同一入口；不伪造缺失的逐字时间戳。
                        Some(OnlineLyric::Lrc(lrc)) => parse_lyrics(lrc),
                        Some(OnlineLyric::Krc(krc)) => krc::parse_krc(krc),
                        None => None,
                    }
                    .map(Arc::new);
                    let content = lyric.as_ref().map(|lyric| lyric.describe());
                    (parsed, content)
                })
                .await
                .unwrap_or_default();

            this.update(cx, |this, cx| {
                // 用户已经切歌就忽略这次结果
                if Self::current_track_path(cx) != expected {
                    return;
                }

                this.apply_online_lyrics(expected.as_deref(), (content, parsed), cx);
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Lyrics {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::Lyrics);
        let theme = cx.global::<Theme>();

        let playback_state = *self.playback_state.read(cx);
        let reduced_motion = reduced_motion_enabled(cx);
        let text_size = cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.lyric_display_options().primary_size();

        let muted = theme.text_secondary;
        let normal = theme.text;

        // 遮罩必须与面板底色（window_chrome 根背景）一致才能无缝渐隐。
        let panel_bg = theme.background_primary;
        let panel_bg_transparent = Rgba {
            alpha: 0.0,
            ..panel_bg
        };
        let fade_masks = || {
            (
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(LYRICS_FADE_MASK_HEIGHT))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(panel_bg, 0.0),
                        linear_color_stop(panel_bg_transparent, 1.0),
                    )),
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w_full()
                    .h(px(LYRICS_FADE_MASK_HEIGHT))
                    .bg(linear_gradient(
                        0.0,
                        linear_color_stop(panel_bg, 0.0),
                        linear_color_stop(panel_bg_transparent, 1.0),
                    )),
            )
        };

        let lyric_display = cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.lyric_display_options();
        let viewport_width = self.list_state.viewport_bounds().size.width.as_f32();
        let panel_width = if viewport_width > 0.0 {
            viewport_width
        } else {
            cx.global::<Models>().queue_width.read(cx).as_f32()
        };
        let blur_frame_time = Instant::now();
        let running = self.word_clock_running(cx);
        self.karaoke_clock.configure(running, blur_frame_time);
        self.karaoke_clock.advance(blur_frame_time);
        self.blur_motion.update(
            self.parsed.as_ref().map_or(0, |lines| lines.len()), self.last_active_line,
            panel_width, lyric_display.inactive_blur && lyric_display.inactive_blur_strength > 0,
            reduced_motion, blur_frame_time,
        );
        let dpi_key = (window.scale_factor() * 100.0).round() as u32;
        let viewport_signature = (window.viewport_size(), *cx.global::<Models>().queue_width.read(cx), dpi_key);
        let geometry_changed = self.lyric_viewport_signature != Some(viewport_signature);
        if geometry_changed {
            if self.lyric_edge <= px(0.0) {
                let measured = self.list_state.viewport_bounds().size.height;
                self.lyric_edge = lyric_edge_margin(if measured > px(0.0) { measured } else { window.viewport_size().height });
            }
            self.lyric_viewport_signature = Some(viewport_signature);
            self.scroll_follow.cancel();
            self.follow_stagger = false;
            self.follow_pending = self.last_active_line.is_some();
            if let Some(lines) = &self.parsed {
                self.list_state.remeasure_items(0..virtual_lyric_count(lines.len()));
            }
        }
        if geometry_changed && self.parsed.is_some() {
            // Wait until the resized list has been measured, then target the
            // active line with the new real viewport and wrapped row heights.
            self.schedule_follow_frame(window, cx);
        } else if reduced_motion {
            if self.follow_pending || self.scroll_follow.is_active() || self.needs_animation_frame()
            {
                self.advance_animations(window, cx, true);
            }
        } else if self.needs_animation_frame() || self.word_frame_needed() {
            self.schedule_follow_frame(window, cx);
        }

        // 三态渲染门控：parsed 与 content 至少有一个非空才进入歌词分支，
        // 判定以 parsed 优先。缓存命中路径的 content 为 None（缓存丢弃了
        // 解析后的原文，见 cache_lyrics），不能拿 content 当"有无歌词"
        // 的判据，否则 LRC 曲目会掉进"无歌词"占位。
        let inner: AnyElement = if self.content.is_none() && self.parsed.is_none() {
            div()
                .h_full()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .text_color(muted)
                        .child(icon(MICROPHONE).size(ICON_MD))
                        .child(tr!("NO_LYRICS", "No lyrics")),
                )
                .into_any_element()
        // LRC
        } else if self.parsed.is_some() {
            let this_entity = cx.entity();
            let (fade_top, fade_bottom) = fade_masks();

            // 虚拟化变高列表：`render_item` 只对「可见 + 过绘」的行运行，于是
            // 整首歌词不再按卡拉OK重绘频率重建每一行的元素（准则 §10）。
            // 视图状态经实体句柄读取——等到列表给条目排版时（paint 阶段），
            // 本视图的 render lease 早已释放。
            let lyrics_list = list(self.list_state.clone(), move |virtual_index, _window, cx| {
                let this = this_entity.read(cx);
                let Some(idx) = lyric_index_from_virtual(virtual_index, this.parsed.as_ref().map_or(0, |lines| lines.len())) else {
                    return div().w_full().h(this.lyric_edge).into_any_element();
                };
                let Some(line) = this.parsed.as_ref().and_then(|parsed| parsed.get(idx)) else {
                    return div().into_any_element();
                };
                let lyric_options = lyric_display;
                let time_ms = line.time_ms;
                let seek_view = this_entity.downgrade();
                let count = this.parsed.as_ref().map_or(0, |lines| lines.len());
                let offset = this.scroll_follow.row_offset(virtual_index);
                let row = if line.text.is_empty() {
                    // 空白的间奏行同样可点击，这样跳到纯器乐段开头也能生效
                    div()
                        .id(("lyric", idx))
                        .on_click(move |_, _, cx| {
                            if let Some(view) = seek_view.upgrade() {
                                view.update(cx, |view, cx| {
                                    view.last_user_interaction_at = None;
                                    view.blur_motion.clear_browsing();
                                    view.follow_seek = true;
                                    view.follow_stagger = false;
                                    view.karaoke_clock.mark_seek();
                                    view.start_line_emphasis_animation(view.last_active_line, reduced_motion_enabled(cx));
                                    view.return_to_focus_task = None;
                                    view.scroll_follow.cancel();
                                    view.follow_pending = view.last_active_line.is_some();
                                    cx.notify();
                                });
                            }
                            let interface = cx.global::<PlaybackInterface>();
                            interface.seek(time_ms as f64 / 1000_f64 + 0.1);
                        })
                        .cursor_pointer()
                        .h(px(ROW_MIN_HEIGHT))
                        .w_full()
                        .into_any_element()
                } else {
                    let emphasis = this.line_emphasis_for(idx);
                    let is_active = Some(idx) == this.blur_motion.focus(this.last_active_line);
                    let blur_radius = this.blur_motion.scaled_radius_at(idx, blur_frame_time, lyric_options.inactive_blur_strength);
                    let use_theme_lyric = lyric_options.glow_style
                        == meliora_settings::interface::LyricGlowStyle::ThemeAccent;
                    let theme_color = use_theme_lyric
                        .then(|| {
                            meliora_ui_core::canvas_background::cover_palette(cx)
                                .map(|p| p.lyric_glow)
                                .or(this.accent)
                        })
                        .flatten();
                    let highlight = theme_color.unwrap_or(normal);
                    let text_color = lerp_color(muted, highlight, emphasis);
                    let has_duet = this
                        .parsed
                        .as_ref()
                        .is_some_and(|lines| lines.iter().any(|l| l.is_duet));
                    let row_alignment = if has_duet {
                        if line.is_duet { "Right" } else { "Left" }
                    } else {
                        lyric_options.alignment
                    };
                    // 几何（字号、行高、内边距）必须走离散网格：字形图集瓦片以
                    // 精确 f32 字号「加上」字形原点的亚像素小数相位
                    // （RenderGlyphParams）为键，而字形瓦片永不逐出。连续的
                    // emphasis 插值过去会把每条可见行的每个中间字号重光栅化到
                    // 全新的 4 MB subpixel 页上并永久驻留——即 2026-09-27 那次
                    // 6.5 h 会话泄漏（歌词面板活动期 non_heap +2.5 MB/min，
                    // 全是字形页；同日探针：几分钟内 sub 瓦片 510 → 12 213）。
                    // 四档固定字号重复用同样的字形原点，于是瓦片集合被
                    // 「字符集 × 网格档位」封住上界。颜色、滚动时序与不透明度
                    // 照旧连续动画。
                    let snapped_emphasis = (emphasis * 3.0).round() / 3.0;
                    let raw_font_size = lerp(
                        if playback_state == PlaybackState::Playing { lyric_options.primary_inactive_size() } else { lyric_options.primary_size() },
                        lyric_options.primary_size(),
                        snapped_emphasis,
                    );
                    let font_size = if line.is_bg {
                        (raw_font_size * 0.80).round().max(12.0)
                    } else {
                        raw_font_size
                    };


                    div()
                        .id(("lyric", idx))
                        .on_click(move |_, _, cx| {
                            if let Some(view) = seek_view.upgrade() {
                                view.update(cx, |view, cx| {
                                    view.last_user_interaction_at = None;
                                    view.blur_motion.clear_browsing();
                                    view.follow_seek = true;
                                    view.follow_stagger = false;
                                    view.karaoke_clock.mark_seek();
                                    view.start_line_emphasis_animation(view.last_active_line, reduced_motion_enabled(cx));
                                    view.return_to_focus_task = None;
                                    view.scroll_follow.cancel();
                                    view.follow_pending = view.last_active_line.is_some();
                                    cx.notify();
                                });
                            }
                            let interface = cx.global::<PlaybackInterface>();
                            // 加一点偏移，确保它落到下一帧
                            interface.seek(time_ms as f64 / 1000_f64 + 0.1);
                        })
                        .cursor_pointer()
                        .w_full()
                        .overflow_x_hidden()
                        .px(px(18.0))
                        .py(px(ROW_VERTICAL_PAD))
                        .min_h(px(ROW_MIN_HEIGHT))
                        .rounded(px(ROW_RADIUS))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .when(has_duet, |d| {
                            if line.is_duet {
                                d.items_end()
                            } else {
                                d.items_start()
                            }
                        })
                        .when(line.is_bg, |d| d.opacity(0.76))
                        .hover(|s| s.bg(Rgba::new(1.0, 1.0, 1.0, 0.07)))
                        .text_size(px(font_size))
                        // The QML Text uses intrinsic line metrics; do not let the
                        // formerly fixed 16px rem clip the 48px setting.
                        .line_height(px((font_size * 1.28).round()))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(text_color)
                        .child(
                            lyric_text_align(div(), row_alignment)
                                .when(has_duet, |d| d.max_w(relative(0.86)))
                                .when(!has_duet, |d| d.w_full())
                                .when(blur_radius > 0.008, |d| d.blur(px(blur_radius)))
                                .flex()
                                .flex_col()
                                .child(if is_active && lyric_options.word_timing && !line.words.is_empty() {
                                    // Use the same real shaped word and atlas coverage; the GPUI
                                    // glyph shaders evaluate the original spatial soft edge.
                                    lyric_flow_align(div(), row_alignment)
                                        .w_full()
                                        .flex()
                                        .flex_wrap()
                                        .children(word_elements_with_halo(
                                            &line.words, this.karaoke_clock.position(), highlight, theme_color, emphasis,
                                            !reduced_motion, lyric_options.karaoke,
                                        ))
                                        .into_any_element()
                                } else {
                                    line.text.clone().into_any_element()
                                })
                                .children(lyric_options.secondary_lines(line.translation.as_ref(), line.romanization.as_ref()).into_iter().flatten().enumerate().map(|(aux_idx, translation)| {
                                        lyric_text_align(div(), row_alignment)
                                            .w_full()
                                            .mt(px(if aux_idx == 0 { 7.0 } else { 0.0 }))
                                            .text_size(px(lyric_options.secondary_size()))
                                            .line_height(px((lyric_options.secondary_size() * 1.28).round()))
                                            .font_weight(FontWeight::NORMAL)
                                            .text_color(muted)
                                            .child(translation.clone())
                                })),
                        )
                        .into_any_element()
                };
                wrap_lyric_row(idx, count, offset, row)
            });

            div()
                .h_full()
                .w_full()
                .id("lyrics-scroll-container")
                .relative()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        if playback_state == PlaybackState::Playing {
                            this.register_user_interaction(false, cx);
                        }
                        cx.notify();
                    }),
                )
                .on_scroll_wheel(cx.listener(move |this, event: &ScrollWheelEvent, _, cx| {
                    this.register_user_interaction(matches!(event.delta, ScrollDelta::Pixels(_)), cx);
                    cx.notify();
                }))
                .child(lyrics_list.flex().flex_col().w_full().h_full())
                .child(fade_top)
                .child(fade_bottom)
                .into_any_element()
        } else {
            let text = self.content.clone().unwrap();
            let scroll_handle = self.scroll_handle.clone();
            let (fade_top, fade_bottom) = fade_masks();

            div()
                .h_full()
                .w_full()
                .relative()
                .child(
                    lyric_text_align(div(), cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.lyric_display_options().alignment)
                        .id("lyrics-plain-text")
                        .h_full()
                        .w_full()
                        .overflow_y_scroll()
                        .track_scroll(&scroll_handle)
                        .px(px(16.0))
                        .py(px(14.0))
                        .text_size(px(text_size))
                        .line_height(px((text_size * 1.28).round()))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(normal)
                        .child(text),
                )
                .child(fade_top)
                .child(fade_bottom)
                .into_any_element()
        };

        div().h_full().w_full().flex().flex_col().child(inner)
    }
}

impl Lyrics {
    fn schedule_follow_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.follow_frame_scheduled {
            return;
        }

        self.follow_frame_scheduled = true;
        cx.on_next_animation_frame(window, |this, window, cx| {
            this.follow_frame_scheduled = false;
            let reduced_motion = reduced_motion_enabled(cx);
            this.advance_animations(window, cx, reduced_motion);
        });
    }

    fn advance_animations(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        reduced_motion: bool,
    ) {
        if !*cx.global::<Models>().show_lyrics.read(cx) || *cx.global::<Models>().immersive.read(cx) {
            self.karaoke_clock.configure(false, Instant::now());
            return;
        }
        let now = Instant::now();
        let running = self.word_clock_running(cx);
        self.karaoke_clock.configure(running, now);
        let mut changed = self.karaoke_clock.advance(now);
        if self.refresh_lyric_edge(window, cx) { return; }

        if self.has_recent_user_interaction() {
            self.scroll_follow.cancel();
        } else {
            changed |= self.advance_follow_animation(window, cx, reduced_motion);
        }

        changed |= self.advance_line_emphasis_animation(reduced_motion);
        changed |= self.blur_motion.tick(Instant::now());

        if !reduced_motion && (self.needs_animation_frame() || self.word_frame_needed()) {
            self.schedule_follow_frame(window, cx);
        }

        if changed {
            cx.notify();
        }
    }

    fn refresh_lyric_edge(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let count = self.parsed.as_ref().map_or(0, |lines| lines.len());
        let height = self.list_state.viewport_bounds().size.height;
        if count == 0 || height <= px(0.0) { return false; }
        let margin = lyric_edge_margin(height);
        if self.lyric_edge == margin { return false; }
        self.lyric_edge = margin;
        self.scroll_follow.cancel();
        self.follow_stagger = false;
        let last = virtual_lyric_count(count) - 1;
        self.list_state.remeasure_items(0..1);
        self.list_state.remeasure_items(last..last + 1);
        self.follow_pending = self.last_active_line.is_some();
        if self.follow_pending && !self.has_recent_user_interaction() {
            self.schedule_follow_frame(window, cx);
        }
        cx.notify();
        true
    }

    fn advance_follow_animation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        reduced_motion: bool,
    ) -> bool {
        let snap = reduced_motion || !cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.lyrics_spring_scrolling;
        let mut changed = false;
        if self.follow_pending {
            match self.compute_follow_target(lyric_anchor_ratio(cx)) {
                FollowTarget::PendingLayout => {
                    self.scroll_follow.cancel();
                    self.follow_stagger = false;
                    self.schedule_follow_frame(window, cx);
                    // ListState navigation is imperative and does not notify
                    // its owner. Repaint the newly revealed virtual range.
                    return self.list_state.viewport_bounds().size.height > px(0.0);
                }
                FollowTarget::NoScrollNeeded => {
                    self.follow_pending = false;
                    self.follow_seek = false;
                    self.follow_stagger = false;
                    self.scroll_follow.cancel();
                    return false;
                }
                FollowTarget::Target(target_scroll_top) => {
                    let scroll_handle: ScrollableHandle = self.list_state.clone().into();
                    let style = crate::ui::util::motion_style(cx);
                    let params = scroll_params_for_style(self.parsed.as_deref().map(Vec::as_slice), self.last_active_line, self.position_ms, self.follow_seek, style);
                    let stagger = (!self.follow_seek && self.follow_stagger).then_some(
                        (&self.list_state, self.parsed.as_ref().map_or(0, |lines| lines.len()), self.last_active_line));
                    changed |= self.scroll_follow.follow_to_with_style(&scroll_handle, target_scroll_top, snap, params, stagger, style);
                    self.follow_seek = false;
                    self.follow_stagger = false;
                    self.follow_pending = false;
                }
            }
        }

        let scroll_handle: ScrollableHandle = self.list_state.clone().into();
        changed | self.scroll_follow.advance_or_snap(&scroll_handle, snap)
    }

    fn compute_follow_target(&self, anchor_ratio: f32) -> FollowTarget {
        let Some(active_line) = self.last_active_line else {
            return FollowTarget::NoScrollNeeded;
        };

        let viewport = self.list_state.viewport_bounds();
        if viewport.size.height <= px(0.0) {
            return FollowTarget::PendingLayout;
        }

        // 滚动顶部之上的行 `bounds_for_item` 返回 None，所以用户已经滚过去的
        // 新活动行会一直挂着不办：直接 reveal 它，而不是从屏幕外动画进来。
        let Some(item_bounds) = self.list_state.bounds_for_item(virtual_lyric_index(active_line)) else {
            // Distant seeks/first render: the target is unmeasured. A logical
            // item offset reveals it independently of estimated row heights.
            self.list_state.scroll_to(gpui::ListOffset {
                item_ix: virtual_lyric_index(active_line),
                offset_in_item: px(0.0),
            });
            return FollowTarget::PendingLayout;
        };
        // The inert edge rows are part of the measured virtual list, so these
        // bounds are the actual painted lyric origin (no extra padding).
        let paint_top = item_bounds.origin.y;
        let row_height = (item_bounds.size.height - row_spacing(active_line, self.parsed.as_ref().map_or(0, |lines| lines.len()))).max(px(0.0));
        if paint_top + row_height <= viewport.top() || paint_top >= viewport.bottom() {
            self.list_state.scroll_to_reveal_item(virtual_lyric_index(active_line));
            return FollowTarget::PendingLayout;
        }

        let max_scroll_top = self.list_state.max_offset_for_scrollbar().y.max(px(0.0));
        let current_scroll_top = -self.list_state.scroll_px_offset_for_scrollbar().y;
        match crate::ui::immersive::listenfree_layout::compute_lyric_scroll_target(
            paint_top.as_f32(),
            row_height.as_f32(),
            viewport.origin.y.as_f32(),
            viewport.size.height.as_f32(),
            current_scroll_top.as_f32(),
            max_scroll_top.as_f32(),
            anchor_ratio,
        ) {
            Some(target) => FollowTarget::Target(px(target)),
            None => FollowTarget::NoScrollNeeded,
        }
    }

    fn start_line_emphasis_animation(&mut self, active_line: Option<usize>, reduced_motion: bool) {
        let line_count = self.parsed.as_ref().map_or(0, |parsed| parsed.len());
        // 长度变化等价于旧版的 `vec![0.0; line_count]`（全零），但复用容量。
        if self.line_emphasis_target_values.len() != line_count {
            self.line_emphasis_target_values.clear();
            self.line_emphasis_target_values.resize(line_count, 0.0);
        }

        // 当前插值写进复用缓冲，再与 start_values 轮换：旧缓冲的容量留给
        // 下一次行切换，整条路径不再新建 Vec。
        let mut scratch = std::mem::take(&mut self.emphasis_scratch);
        scratch.clear();
        scratch.resize(line_count, 0.0);
        for (idx, slot) in scratch.iter_mut().enumerate() {
            *slot = self.line_emphasis_for(idx);
        }
        std::mem::swap(&mut scratch, &mut self.line_emphasis_start_values);
        self.emphasis_scratch = scratch;

        self.line_emphasis_target_values.fill(0.0);
        if let Some(active_line) = active_line
            && active_line < self.line_emphasis_target_values.len()
        {
            self.line_emphasis_target_values[active_line] = 1.0;
        }

        let has_change = self.line_emphasis_has_change();

        if reduced_motion {
            self.line_emphasis_start_values
                .clone_from(&self.line_emphasis_target_values);
            self.line_emphasis_started_at = None;
        } else {
            self.line_emphasis_started_at = has_change.then(Instant::now);
        }
    }

    fn advance_line_emphasis_animation(&mut self, reduced_motion: bool) -> bool {
        if reduced_motion {
            let changed =
                self.line_emphasis_has_change() || self.line_emphasis_started_at.is_some();
            self.line_emphasis_start_values
                .clone_from(&self.line_emphasis_target_values);
            self.line_emphasis_started_at = None;
            return changed;
        }

        let Some(started_at) = self.line_emphasis_started_at else {
            return false;
        };

        if started_at.elapsed() < LYRICS_ACTIVE_LINE_ANIMATION_DURATION {
            return true;
        }

        self.line_emphasis_start_values
            .clone_from(&self.line_emphasis_target_values);
        self.line_emphasis_started_at = None;
        true
    }

    /// 是否还有某一行的 emphasis 起始值与目标值不同：决定帧循环要不要继续重绘。
    fn line_emphasis_has_change(&self) -> bool {
        self.line_emphasis_start_values
            .iter()
            .zip(self.line_emphasis_target_values.iter())
            .any(|(start, target)| (start - target).abs() > f32::EPSILON)
    }

    fn line_emphasis_for(&self, idx: usize) -> f32 {
        let target = self
            .line_emphasis_target_values
            .get(idx)
            .copied()
            .unwrap_or(0.0);
        let start = self
            .line_emphasis_start_values
            .get(idx)
            .copied()
            .unwrap_or(target);

        let Some(started_at) = self.line_emphasis_started_at else {
            return target;
        };

        let progress = (started_at.elapsed().as_secs_f32()
            / LYRICS_ACTIVE_LINE_ANIMATION_DURATION.as_secs_f32())
        .clamp(0.0, 1.0);
        let eased_progress = ease_out_cubic(progress);
        lerp(start, target, eased_progress)
    }

    fn register_user_interaction(&mut self, continuous: bool, cx: &mut Context<Self>) {
        self.blur_motion.browse(self.last_active_line, continuous);
        let now = Instant::now();
        self.last_user_interaction_at = Some(now);
        self.scroll_follow.cancel();
        self.follow_stagger = false;
        self.follow_pending = self.last_active_line.is_some();
        // Keep at most one timer; no idle repaint loop while browsing.
        self.return_to_focus_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LYRICS_USER_INTERACTION_TIMEOUT).await;
            let _ = this.update(cx, |this, cx| {
                if this.last_user_interaction_at == Some(now) {
                    this.last_user_interaction_at = None;
                    this.blur_motion.clear_browsing();
                    this.start_line_emphasis_animation(this.last_active_line, reduced_motion_enabled(cx));
                    // QML resumeFollow schedules a playback layout; distant rows
                    // still reveal immediately when measurements are absent.
                    this.follow_stagger = true;
                    this.follow_pending = this.last_active_line.is_some();
                    cx.notify();
                }
            });
        }));
    }

    fn has_recent_user_interaction(&self) -> bool {
        self.last_user_interaction_at
            .is_some_and(|at| at.elapsed() < LYRICS_USER_INTERACTION_TIMEOUT)
    }

    // 交互窗口期间由滚轮/点击事件自己驱动重绘，且 `scroll_follow` 已取消，
    // 所以待处理的重新跟随绝不能让帧循环空转：它由窗口过期后的第一帧消费
    // （下一次行变化或卡拉OK位置 tick），无条件把它计入会让每次交互之后
    // 整个 5s 窗口都在空转。
    fn word_clock_running(&self, cx: &App) -> bool {
        *cx.global::<Models>().show_lyrics.read(cx) && !*cx.global::<Models>().immersive.read(cx)
            && *self.playback_state.read(cx) == PlaybackState::Playing
            && !reduced_motion_enabled(cx)
            && cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.lyric_display_options().word_timing
    }

    fn word_frame_needed(&self) -> bool {
        self.blur_motion.focus(self.last_active_line) == self.last_active_line
            && self.last_active_line.and_then(|i| self.parsed.as_ref()?.get(i))
                .is_some_and(|line| self.karaoke_clock.needs_frame(&line.words))
    }

    fn needs_animation_frame(&self) -> bool {
        self.line_emphasis_started_at.is_some()
            || self.blur_motion.animating(Instant::now())
            || (self.follow_pending && !self.has_recent_user_interaction())
            || self.scroll_follow.is_active()
    }
}

enum FollowTarget {
    PendingLayout,
    NoScrollNeeded,
    Target(Pixels),
}

/// 统一歌词解析：优先保留真实逐字时间（AWLRC / Kuwo / LX / YRC / QRC），
/// 再回退普通 LRC 与 KRC 明文；无时间行返回 `None`。
/// 不伪造缺失的逐字时间：普通 LRC 保持 `words` 为空并按整行呈现，只有真实
/// 携带字级时间标签的歌词（如 YRC/QRC/KRC/LX/增强 LRC）才保留 `words`。
pub(crate) fn parse_lyrics(content: &str) -> Option<Vec<LrcLine>> {
    lrc::parse_ttml(content)
        .or_else(|| lrc::parse_awlrc_bundle(content))
        .or_else(|| lrc::parse_kuwo_timed(content))
        .or_else(|| lrc::parse_lxlyric(content))
        .or_else(|| lrc::parse_yrc(content))
        .or_else(|| lrc::parse_qrc(content))
        .or_else(|| lrc::parse_lrc(content))
        .or_else(|| krc::parse_krc(content))
}

fn lerp(start: f32, end: f32, progress: f32) -> f32 {
    start + (end - start) * progress
}

/// 单个字的卡拉OK 完成进度 0..1（按播放位置与字时间窗求交）。
pub(crate) fn word_progress(word: &LrcWord, pos_ms: u64) -> f32 {
    if pos_ms <= word.time_ms {
        0.0
    } else if pos_ms >= word.time_ms.saturating_add(word.duration_ms) {
        1.0
    } else {
        (pos_ms - word.time_ms) as f32 / word.duration_ms.max(1) as f32
    }
}

pub(crate) fn lerp_color(start: Rgba, end: Rgba, progress: f32) -> Rgba {
    Rgba::new(
        lerp(start.red, end.red, progress),
        lerp(start.green, end.green, progress),
        lerp(start.blue, end.blue, progress),
        lerp(start.alpha, end.alpha, progress),
    )
}

#[cfg(test)]
mod allocation_bench {
    use std::path::{Path, PathBuf};

    use meliora_test_support::alloc_guard::count_allocations;

    /// 生产路径的形状：clone_from + 轮换缓冲。
    fn reused_step(start: &mut Vec<f32>, scratch: &mut Vec<f32>, target: &Vec<f32>, n: usize) {
        start.clone_from(target);
        scratch.clear();
        scratch.resize(n, 0.0);
        for slot in scratch.iter_mut() {
            *slot = 1.0;
        }
        std::mem::swap(scratch, start);
    }

    /// 优化前的形状：每轮 collect 一个新 Vec，再 clone 一次 target。
    fn legacy_step(start: &mut Vec<f32>, target: &[f32], n: usize) {
        *start = (0..n).map(|_| 1.0).collect();
        *start = target.to_owned();
    }

    fn lru_reused(order: &mut Vec<PathBuf>, key: &Path) {
        if let Some(idx) = order.iter().position(|k| k.as_path() == key) {
            let path = order.remove(idx);
            order.push(path);
        }
    }

    fn lru_legacy(order: &mut Vec<PathBuf>, key: &Path) {
        let owned = key.to_path_buf();
        if let Some(idx) = order.iter().position(|k| *k == owned) {
            order.remove(idx);
            order.push(owned);
        }
    }

    #[test]
    fn emphasis_buffer_reuse_paired_allocation_bench() {
        const N: usize = 64;
        const ROUNDS: usize = 100;
        let target: Vec<f32> = vec![0.0; N];
        let mut start = Vec::with_capacity(N);
        let mut scratch = Vec::with_capacity(N);
        let mut legacy_start = Vec::with_capacity(N);

        let mut new_counts = Vec::new();
        let mut old_counts = Vec::new();
        for _ in 0..2 {
            let (_, allocations) = count_allocations(|| {
                for _ in 0..ROUNDS {
                    reused_step(&mut start, &mut scratch, &target, N);
                }
            });
            new_counts.push(allocations);
            let (_, allocations) = count_allocations(|| {
                for _ in 0..ROUNDS {
                    legacy_step(&mut legacy_start, &target, N);
                }
            });
            old_counts.push(allocations);
        }
        eprintln!(
            "emphasis buffer allocations/{ROUNDS} rounds: reuse={new_counts:?} legacy={old_counts:?}"
        );
        assert!(new_counts.iter().all(|&n| n == 0));
        assert!(old_counts.iter().all(|&n| n >= ROUNDS as u64));
    }

    #[test]
    fn lru_touch_paired_allocation_bench() {
        const ROUNDS: usize = 1000;
        let key = PathBuf::from("song.flac");
        let mut order: Vec<PathBuf> = (0..16)
            .map(|i| PathBuf::from(format!("s{i}.flac")))
            .collect();
        order.push(key.clone());

        let (_, legacy_allocations) = count_allocations(|| {
            for _ in 0..ROUNDS {
                lru_legacy(&mut order, &key);
            }
        });
        let (_, reuse_allocations) = count_allocations(|| {
            for _ in 0..ROUNDS {
                lru_reused(&mut order, &key);
            }
        });
        eprintln!(
            "LRU touch allocations/{ROUNDS}: legacy={legacy_allocations} reuse={reuse_allocations}"
        );
        assert!(legacy_allocations >= ROUNDS as u64);
        assert_eq!(reuse_allocations, 0);
    }
}

#[cfg(test)]
#[tokio::test]
async fn original_local_lyric_priority_keeps_matched_text_and_krc_fallback() {
    use meliora_library::testing::{create_test_pool,insert_metadata,track_metadata};
    let (dir,pool)=create_test_pool("listenfree-lyric-priority").await;
    let path=dir.join("synthetic.flac");
    let mut meta=track_metadata("Synthetic","Synthetic","Synthetic",1);
    meta.lyrics=Some("[00:01.000]embedded chosen".into());
    let mut conn=pool.acquire().await.unwrap();
    insert_metadata(&mut conn,&meta,camino::Utf8Path::from_path(&path).unwrap()).await.unwrap();
    drop(conn);
    let local_lrc=path.with_extension("lrc");let krc=path.with_extension("krc");
    std::fs::write(&local_lrc,"[00:01.000]sidecar chosen").unwrap();
    std::fs::write(&krc,"[1000,100]<0,100,0>old krc").unwrap();
    let (_,lines)=Lyrics::load_lyrics_off_thread(&pool,path.clone()).await;
    assert_eq!(lines.unwrap()[0].text.as_str(),"sidecar chosen");
    std::fs::write(&local_lrc,"explicit plain text").unwrap();
    let (raw,lines)=Lyrics::load_lyrics_off_thread(&pool,path.clone()).await;
    assert_eq!(raw.as_deref(),Some("explicit plain text"));assert!(lines.is_none());
    std::fs::remove_file(&local_lrc).unwrap();
    let (_,lines)=Lyrics::load_lyrics_off_thread(&pool,path.clone()).await;
    assert_eq!(lines.unwrap()[0].text.as_str(),"embedded chosen");
    let other=dir.join("no_tags.flac");std::fs::write(other.with_extension("krc"),"[1000,100]<0,100,0>fallback").unwrap();
    let (_,lines)=Lyrics::load_lyrics_off_thread(&pool,other).await;
    assert_eq!(lines.unwrap()[0].text.as_str(),"fallback");
    assert!(krc.exists()); // Never remove the owner's old sidecar.
}

#[cfg(test)]
#[tokio::test]
async fn local_yrc_qrc_and_encrypted_krc1_sidecars_load_word_timings() {
    use flate2::{Compression, write::ZlibEncoder};
    use meliora_library::testing::create_test_pool;
    use std::io::Write;
    let (dir, pool) = create_test_pool("listenfree-local-word-sidecars").await;

    let yrc_track = dir.join("song_yrc.flac");
    std::fs::write(
        yrc_track.with_extension("yrc"),
        "[1000,1500](1000,400,0)你(1400,500,-1)好",
    )
    .unwrap();
    let (_, yrc_lines) = Lyrics::load_lyrics_off_thread(&pool, yrc_track).await;
    let yrc_lines = yrc_lines.unwrap();
    assert_eq!(yrc_lines[0].text.as_str(), "你好");
    assert_eq!(yrc_lines[0].words.len(), 2);
    assert_eq!(yrc_lines[0].words[1].time_ms, 1400);

    let qrc_track = dir.join("song_qrc.flac");
    std::fs::write(
        qrc_track.with_extension("qrc"),
        "[2000,1800]星(2000,600)河(2600,700)",
    )
    .unwrap();
    let (_, qrc_lines) = Lyrics::load_lyrics_off_thread(&pool, qrc_track).await;
    let qrc_lines = qrc_lines.unwrap();
    assert_eq!(qrc_lines[0].text.as_str(), "星河");
    assert_eq!(qrc_lines[0].words.len(), 2);
    assert_eq!(qrc_lines[0].words[1].duration_ms, 700);

    let krc_track = dir.join("song_krc1.flac");
    let krc_plain = "[3000,1600]<0,500,0>天<500,600,0>空\n";
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(krc_plain.as_bytes()).unwrap();
    let compressed = enc.finish().unwrap();
    let key: [u8; 16] = [
        64, 71, 97, 119, 94, 50, 116, 71, 81, 54, 49, 45, 206, 210, 110, 105,
    ];
    let mut krc1 = b"krc1".to_vec();
    for (i, b) in compressed.into_iter().enumerate() {
        krc1.push(b ^ key[i % key.len()]);
    }
    std::fs::write(krc_track.with_extension("krc"), krc1).unwrap();
    let (_, krc_lines) = Lyrics::load_lyrics_off_thread(&pool, krc_track).await;
    let krc_lines = krc_lines.unwrap();
    assert_eq!(krc_lines[0].text.as_str(), "天空");
    assert_eq!(krc_lines[0].words.len(), 2);
    assert_eq!(krc_lines[0].words[1].time_ms, 3500);
    assert_eq!(krc_lines[0].words[1].duration_ms, 600);
}
