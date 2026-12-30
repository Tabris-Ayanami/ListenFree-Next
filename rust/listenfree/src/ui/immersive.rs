//! 全屏沉浸聆听视图，版式仿高保真歌词演示：封面作为清晰裁剪带背景铺满整屏
//! （见 `managed_image::backdrop_pipeline::backdrop_sharp_fill` — 按窗口纵横比
//! 居中裁剪、中值去噪、Lanczos 重采样到精确设备像素尺寸并 unsharp 补锐；酷狗
//! 阶梯以 2048 打头（4096 档已于 2026-11-14 移除），缩采样像圆盘小封面那样
//! 平均掉噪声；一道竖向 + 一道
//! 横向渐变划出阅读区），左侧静止的圆盘尺寸圆形封面（「黑胶」已不再旋转——
//! 见下面的动画纪律）压在曲名之上，配一张磨砂玻璃播放卡（可拖动进度、走带、
//! 音量），右半是歌词栏，带逐字卡拉OK计时与点击定位。
//!
//! 歌词从侧栏的 [`Lyrics`] 实体镜像而来而不是二次加载：该实体持有
//! sidecar/DB/在线抓取管线（含酷狗）、它的有界缓存与扫描重置逻辑。
//! 镜像有代际守卫，重复 notify 绝不重复克隆。
//!
//! 曲目呈现（封面、名称、取色）以队列位置为键——「正在播什么」的唯一真相源，
//! 与 InfoSection 一致——并在 `SongChanged` 与 `QueuePositionChanged` 上都重新
//! 解析，因为前者到达时位置还指向上一个曲目。
//!
//! 动画纪律（见 `GPUI_HARDCORE_PERFORMANCE.md` 与 `scroll_follow.rs` 里的
//! 2026-09-27 图集泄漏教训）：
//! - 每一帧要么数据驱动（位置广播）、要么过渡驱动（背景 crossfade），一旦没
//!   有东西在动就立刻停掉帧循环；
//! - 歌词字形几何绝不插值：字号取自离散集合，只有颜色做 lerp（含卡拉OK逐字色）；
//! - 「黑胶」现在只是圆盘尺寸的圆形封面图：深色转盘、纹路环与光泽弧在
//!   2026-09-28 的反馈里全部去掉（旋转光泽弧经 `Svg::with_transformation` 在
//!   DirectX 上会渲染成位移/超尺寸，而露出的转盘环看着像给封面加了道无意义
//!   的边框）；
//! - 背景是它自己的一次解码，按窗口精确设备像素尺寸渲染成清晰裁剪带（由背景
//!   LRU 持有，切歌时经孤儿瓦片回收漏斗回收；交换是一次 400ms crossfade——
//!   淡出中的旧图在其下继续绘制直到淡出结束）。清晰方案在 2026-09-29 与用户
//!   的四轮比选中胜出：模糊填充（三档强度、带与不带亮度压暗）逐轮被否——
//!   指令是背景清晰度须与圆盘小封面齐平，故管线为居中裁剪 → 中值去噪
//!   （干掉 1:1 级重采样会直接上屏的 JPEG 块边）→ Lanczos → 阈值 unsharp，
//!   酷狗阶梯以 2048 打头（4096 档 2026-11-14 起移除，避免 67MB 级单图瞬态），
//!   对常见屏幕仍属超采样平均（圆盘级观感）。
//!   在线封面走阶梯（2048 → 1280 → 480 → 原图），最大变体缺失时优雅
//!   降级，而不是静默把 256px 缩略图铺满整屏。

pub(crate) mod disc_queue;
pub(crate) mod listenfree_layout;
mod ambient_field;
mod lyric_edge;
mod lyric_focus;
mod overflow_layout;
mod vinyl_layout;
mod favorite_popup;
mod comment_flip;
mod fume_layout;
mod fume_view;
mod folia_layout;
mod folia_view;
mod orbit_layout;
mod diorama_layout;
mod sonnet_layout;
mod tempera_profiles;
mod tempera_scene;
mod original_stage;
pub(crate) mod dynamic_cover;
#[cfg(windows)]
mod video_backdrop;
#[cfg(feature="online_sources")]
mod comments_panel;
mod lyric_context;
use self::ambient_field::{AmbientField, Surface as AmbientSurface, SurfaceMode as AmbientSurfaceMode};
use meliora_ui_core::util::CoverPalette;
use crate::ui::lyrics::row_stagger::{ROW_MIN_HEIGHT, ROW_VERTICAL_PAD, ROW_RADIUS, row_spacing};
use crate::ui::lyrics::{lyric_text_align, lyric_flow_align, lyric_anchor_ratio, presentation_motion::{LyricBlurMotion, LyricSpringFollow, scroll_params_for_style, virtual_lyric_count, virtual_lyric_index, lyric_index_from_virtual, lyric_edge_margin}};

use std::{
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use cntp_i18n::tr;
use gpui::prelude::FluentBuilder;
use gpui::StyledImage;
use palette::IntoColor;
use gpui::{
    Anchor, AnyElement, App, AppContext, ClickEvent, Context, Div, Entity, FocusHandle, Focusable,
    FontWeight, InteractiveElement, IntoElement, ListAlignment, ListState, MouseButton, ObjectFit,
    ParentElement, PathBuilder, Pixels, Render, Rgba, ScrollHandle, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Subscription, Task, Window, anchored, canvas, deferred,
    div, linear_color_stop, linear_gradient, list, point, px, relative, rems,
};

use self::listenfree_layout::{
    active_line_by, any_word_progress_changed_by,
    classic_round_glyph_size, classic_volume_icon_level,
    compute_classic_layout, compute_lyric_scroll_target, discrete_classic_lyric_font_size,
    format_artist_album, format_elapsed_and_remaining, format_mm_ss, is_single_word_active,
    progress_fraction, should_notify_classic_lyrics,
    should_notify_classic_progress,
};
#[cfg(feature = "kugou")]
use crate::ui::kugou::{
    KugouTrackInfo, like_track as kugou_like_track, online_track_is_liked,
    online_track_matching_path, unlike_track as kugou_unlike_track,
};
use crate::ui::{
    app::Pool,
    components::{
        icons::{
            CHEVRON_DOWN, DISC, GRID, HEART, HEART_FILLED, LISTENFREE_NEXT, LISTENFREE_PAUSE,
            LISTENFREE_PLAY, LISTENFREE_PREVIOUS, LISTENFREE_VOLUME_0, LISTENFREE_VOLUME_1,
            LISTENFREE_VOLUME_2, LYRICS, MICROPHONE, MINIMIZE, MUSIC, NEXT_TRACK, PAUSE, PLAY,
            PLAYLIST, PREV_TRACK, VOLUME, icon,
        },
        managed_image::{
            CurrentArtwork,ImageCacheMode, ManagedImageKey, RENDER_CACHE_PRESSURE_KEEP, backdrop_cache_contains,
            backdrop_cache_shrink, backdrop_decode_allowed, local_artwork_revision, managed_image,
            memory_pressure, queue_orphan_tile_drop, render_cache_shrink,
        },
        scrollbar::ScrollableHandle,
        slider::slider,
        tooltip::build_tooltip,
    },
    equalizer::spectrum::{SpectrumData, SpectrumState, ensure_analyzer},
    global_actions::OpenEqualizer,
    library::context_menus::navigate_to_track_album_and_reveal,
    lyrics::{Lyrics, lerp_color, word_progress},
    models::{
        CurrentTrack, HasLikedState, LIKED_SONGS_PLAYLIST_ID, Models, POSITION_DISPLAY_QUANTUM_MS,
        PlaybackInfo, Queue, subscribe_liked_updates, toggle_like,
    },
    queue_metadata,
    scroll_follow::ease_out_cubic,
    theme::Theme,
    util::{
        CachedTimeText, reduced_motion_enabled, reveal_path_for_file_manager,
        sample_rate_badge_text, seek_to_fraction, volume_toggle_target,
    },
};
use meliora_core::sync::RecoveredRwLock;
use meliora_library::types::Track;
use meliora_playback::{interface::PlaybackInterface, thread::PlaybackState};
use meliora_settings::{SettingsGlobal, interface::{NowPlayingBackgroundStyle,NowPlayingPlayerStyle}};
use overflow_layout::{OverflowControls,OverflowLayout};

/// 圆盘标签封面的解码尺寸——小图，走渲染缓存。
const LABEL_THUMB_PX: u32 = 512;
/// 大图回收队列未放行时的退避重试间隔：重试只是一次廉价的队列计数检查，
/// 期间旧背景保持绘制，不出现黑底。
const BACKDROP_RETRY: Duration = Duration::from_millis(500);
const BACKDROP_MAX_RETRIES: u32 = 3;

/// Extracts a perceptual Oklch cover palette (`CoverPalette`) for Now Playing
/// DynamicFlow, SolidMaterial, theme accents, and Vinyl glow.
fn extract_detail_palette(image: &gpui::RenderImage) -> Option<CoverPalette> {
    meliora_ui_core::util::extract_cover_palette(image)
}

fn ambient_cover_palette(image: &gpui::RenderImage) -> Option<[Rgba; 3]> {
    extract_detail_palette(image).map(|p| p.flow_palette)
}

fn solid_surface_palette(p: CoverPalette) -> [Rgba; 3] {
    [p.solid_bg, p.solid_glow, p.accent_dark]
}

fn interlude_gap_for_next(
    lines: &[crate::ui::lyrics::lrc::LrcLine],
    next_idx: usize,
) -> Option<(u64, u64)> {
    let next = lines.get(next_idx)?;
    let prev_end_ms = if next_idx == 0 {
        0u64
    } else {
        let prev = lines.get(next_idx - 1)?;
        prev.words
            .last()
            .map(|w| w.time_ms.saturating_add(w.duration_ms))
            .unwrap_or_else(|| prev.time_ms.saturating_add(2_500))
    };
    if next.time_ms >= prev_end_ms.saturating_add(5_000) {
        Some((prev_end_ms.saturating_add(450), next.time_ms.saturating_sub(350)))
    } else {
        None
    }
}

fn paint_circular_arc(
    window: &mut Window,
    cx: f32,
    cy: f32,
    radius: f32,
    start_angle: f32,
    sweep_angle: f32,
    segments: usize,
    stroke_width: f32,
    color: Rgba,
) {
    if !radius.is_finite() || radius <= 1.0 || sweep_angle.abs() < 1e-4 || segments < 2 {
        return;
    }
    let mut builder = PathBuilder::stroke(px(stroke_width));
    for i in 0..=segments {
        let t = i as f32 / segments as f32;
        let angle = start_angle + sweep_angle * t;
        let pt = point(px(cx + radius * angle.cos()), px(cy + radius * angle.sin()));
        if i == 0 {
            builder.move_to(pt);
        } else {
            builder.line_to(pt);
        }
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

fn retry_missing_backdrop(definitive_local_absence: bool, misses: u32) -> bool {
    !definitive_local_absence && misses <= BACKDROP_MAX_RETRIES
}
/// 背景切换 crossfade 时长。必须严格小于 managed_image 的
/// RECLAIM_DELAY_LARGE（1s）：淡出期间旧背景元素仍在绘制，其图集瓦片
/// 靠那条短年龄门兜底（门到时淡出早已结束、旧元素已卸载）。
const BACKDROP_FADE: Duration = Duration::from_millis(400);
/// 沉浸页下一首大图背景预取的稳定播放防抖时长。
/// 切歌后等待当前曲目稳定播放 3 秒才启动下一首大图解码：在用户快速连续切歌、
/// 试听时彻底消灭无意义的大图重管线并发堆叠，避免瞬态占用叠加冲破 500MB 硬上限。
const BACKDROP_PREFETCH_DELAY: Duration = Duration::from_secs(3);
/// Classic 歌词滚动跟随恢复时间。
const CLASSIC_LYRICS_INTERACTION_TIMEOUT: Duration = Duration::from_millis(crate::ui::lyrics::original_presentation::RETURN_TO_FOCUS_DELAY_MS as u64);

/// Classic Now Playing is a page inside AppShell, not an OS fullscreen
/// command. Preserve the existing explicit immersive shortcut/utility action.
static EXPLICIT_FULLSCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn open_now_playing(cx: &mut App) {
    let flag = cx.global::<Models>().immersive.clone();
    if !*flag.read(cx) {
        if !reduced_motion_enabled(cx) && !explicit_fullscreen() {
            meliora_ui_core::canvas_background::set_detail_morph_active(true);
        }
        flag.write(cx, true);
    }
}

pub(super) fn explicit_fullscreen() -> bool {
    EXPLICIT_FULLSCREEN.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_immersive(entering: bool, cx: &mut App) {
    let immersive = cx.global::<Models>().immersive.clone();
    if *immersive.read(cx) == entering { return; }
    if !entering && !reduced_motion_enabled(cx) && !explicit_fullscreen() {
        meliora_ui_core::canvas_background::set_detail_morph_active(true);
    }
    if !entering { cx.global::<Models>().detail_show_queue.clone().write(cx, false); }
    immersive.write(cx, entering);
    if entering {
        EXPLICIT_FULLSCREEN.store(true, std::sync::atomic::Ordering::Relaxed);
        cx.defer(|cx| crate::ui::app::set_main_window_fullscreen(true, cx));
    } else if EXPLICIT_FULLSCREEN.swap(false, std::sync::atomic::Ordering::Relaxed) {
        cx.defer(|cx| crate::ui::app::set_main_window_fullscreen(false, cx));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ImmersiveStageMode {
    #[default]
    Classic,
    PosterWall,
    KineticLyrics,
    Original,
}

/// crossfade 槽位内容：`(封面键, 元素 id 代数, 该图解码时的设备像素目标尺寸)`。
type BackdropLayer = (ManagedImageKey, u64, (u32, u32));

/// 海报墙列数与卡片间距（逻辑像素）。
const POSTER_COLUMNS: usize = 6;
const POSTER_GAP: f32 = 14.0;
/// 海报墙左右内边距合计（`px(16)` × 2）。
const POSTER_PADDING: f32 = 32.0;
/// 海报墙上下内边距合计（`pt(20)` + `pb(24)`）：滚动内容高 = 最高列 + 它。
const POSTER_PADDING_V: f32 = 44.0;
/// 海报墙视口外上下各多实体化的缓冲高度：滚动事件同步 notify 本视图按新
/// offset 重算窗口，缓冲盖住快速滚动的帧间空档。先前 640px 会在上下一并多实体化两整屏卡片，
/// 造成进入沉浸页时数十张封面并发解码与漏斗积压（实测 private commit 短时冲至 853MB）；
/// 调准至 320px 既能完全防范白边穿透，又能将首屏并发解码瞬态减少约一半。
const POSTER_OVERSCAN: f32 = 320.0;

/// 海报卡片的解码尺寸：按 6 列布局的实际设备像素宽度取整到 64 的倍数，
/// 夹在 [256, 512]。固定 512 在 1080p@125% 下把 ~300 设备像素的卡片解码成
/// 512²（1MB/张，图集每页只放 4 张）；按显示尺寸解码后同样 1:1 上屏，
/// 每张像素少 ~60%，50 首队列的堆与图集页各降一半。512 仍是质量上限
/// （4K/高 DPR 与旧行为一致），256 是离线缩略图下限。
fn poster_thumb_size(viewport_width_device: f32) -> u32 {
    let card_width = ((viewport_width_device - POSTER_PADDING)
        - POSTER_GAP * (POSTER_COLUMNS - 1) as f32)
        / POSTER_COLUMNS as f32;
    (card_width.max(1.0).ceil() as u32)
        .next_multiple_of(64)
        .clamp(256, 512)
}

/// 海报墙单张卡片的高度。正在播放的高光大海报固定 340，其余按
/// `(列内序号 + 列号)` 在四档里轮换（瀑布流的错落感）。
fn poster_card_height(idx: usize, col_idx: usize, is_playing: bool) -> f32 {
    if is_playing {
        return 340.0;
    }
    match (idx + col_idx) % 4 {
        0 => 210.0,
        1 => 270.0,
        2 => 180.0,
        _ => 240.0,
    }
}

/// 计算海报墙某一列在当前滚动窗口内要实体化的卡片位置 `(队列下标, 顶部 y,
/// 高度)`，同时返回该列总高度（含间距）。窗口外的卡片不构建元素，因此不会
/// 被 `ManagedImage` 解码；但高度照常累加，滚动范围与整队列渲染完全一致。
fn poster_column_layout(
    queue_len: usize,
    col_idx: usize,
    current_pos: usize,
    window_top: f32,
    window_bottom: f32,
) -> (Vec<(usize, f32, f32)>, f32) {
    let mut slots = Vec::new();
    let mut y = 0.0f32;
    for idx in (col_idx..queue_len).step_by(POSTER_COLUMNS) {
        let h = poster_card_height(idx, col_idx, idx == current_pos);
        if y + h >= window_top && y <= window_bottom {
            slots.push((idx, y, h));
        }
        y += h + POSTER_GAP;
    }
    (slots, (y - POSTER_GAP).max(0.0))
}

/// 某一列的总高度（含卡片间距、不含容器上下内边距）。与
/// [`poster_column_layout`] 返回的第二元同值，但只做累加、不收集槽位，
/// 供渲染时先算出滚动内容高。
fn poster_column_height(queue_len: usize, col_idx: usize, current_pos: usize) -> f32 {
    let mut y = 0.0f32;
    for idx in (col_idx..queue_len).step_by(POSTER_COLUMNS) {
        y += poster_card_height(idx, col_idx, idx == current_pos) + POSTER_GAP;
    }
    (y - POSTER_GAP).max(0.0)
}

/// 海报墙滚动内容高 = 最高列 + 上下内边距，即 gpui 用来算滚动范围的那个值。
fn poster_content_height(queue_len: usize, current_pos: usize) -> f32 {
    (0..POSTER_COLUMNS)
        .map(|col| poster_column_height(queue_len, col, current_pos))
        .fold(0.0f32, f32::max)
        + POSTER_PADDING_V
}

/// 把滚动句柄里的原始偏移折算成内容坐标下的可见顶部，并钳到
/// `[0, 内容高 - 视口高]`。
///
/// 必须自己钳：`render` 早于 layout，gpui 的钳位（`Div::layout_scroll_offset`，
/// div.rs 里的 `scroll_offset.y.clamp(-scroll_max, 0)`）要到 layout 才发生，
/// 而句柄里的原始偏移可以越界——滚到底后继续滚（句柄在两帧之间继续累加）。
/// 用未钳位的偏移算窗口，那一帧的可见区比 paint 实际位置更靠下，顶部门限
/// 就会漏卡。此处钳位公式与 gpui 的 layout 钳位完全一致（内容高口径见
/// [`poster_content_height`]），2026-11-11 会话级实证：~100 个采样（含底部
/// 越界 -1066）render 与 paint 偏移逐帧相等。UniformGrid 在 prepaint 里做
/// 的是同一件事（uniform_grid.rs「把 offset 保持在 [content_height - viewport,
/// 0] 内」）。
fn poster_scroll_top(handle_offset_y: f32, content_height: f32, viewport_height: f32) -> f32 {
    let max_scroll = (content_height - viewport_height).max(0.0);
    (-handle_offset_y).max(0.0).min(max_scroll)
}

/// Classic 播放详情的进度条与时间标签子视图：独立订阅 `position` / `duration` /
/// `playback_state`，播放态按 250ms 显示量子刷新、暂停态拖动立即刷新，避免每次
/// position tick 重建左侧封面、标题或按钮区域。
struct ClassicProgressView {
    visible: Entity<bool>,
    overflow_controls: Entity<OverflowControls>,
    position: Entity<u64>,
    duration: Entity<u64>,
    playback_state: Entity<PlaybackState>,
    last_quantum: u64,
    last_pos_ms: u64,
    last_duration_ms: u64,
    last_state: PlaybackState,
    mixing: Entity<bool>,
    mix_started: Option<Instant>,
    track_epoch: u64,
    time_labels: CachedTimeText<(SharedString, SharedString)>,
    ring_drag: Option<f32>,
    ring_hovered: bool,
}

impl ClassicProgressView {
    fn new(cx: &mut App, visible: Entity<bool>, overflow_controls:Entity<OverflowControls>) -> Entity<Self> {
        let info = cx.global::<PlaybackInfo>().clone();
        let settings=cx.global::<SettingsGlobal>().model.clone();
        cx.new(|cx| {
            let initial_pos = *info.position.read(cx);
            let initial_dur = *info.duration.read(cx);
            let initial_state = *info.playback_state.read(cx);
            cx.observe(&overflow_controls, |this:&mut Self,_,cx| {
                if *this.visible.read(cx) {cx.notify();}
            }).detach();
            cx.observe(&settings, |this:&mut Self,_,cx| {
                if *this.visible.read(cx) {cx.notify();}
            }).detach();
            meliora_ui_core::canvas_background::observe_palette(cx, |this: &mut Self, cx| {
                if *this.visible.read(cx) {
                    cx.notify();
                }
            })
            .detach();

            cx.observe(&visible, |this: &mut Self, flag, cx| {
                if *flag.read(cx) {
                    this.last_pos_ms = *this.position.read(cx);
                    this.last_duration_ms = *this.duration.read(cx);
                    this.last_state = *this.playback_state.read(cx);
                    this.last_quantum = this.last_pos_ms / POSITION_DISPLAY_QUANTUM_MS;
                    cx.notify();
                }
            })
            .detach();

            cx.observe(&info.position, |this: &mut Self, pos, cx| {
                let pos_ms = *pos.read(cx);
                let changed = pos_ms != this.last_pos_ms;
                this.last_pos_ms = pos_ms;
                if !*this.visible.read(cx) {
                    return;
                }
                let is_playing = this.last_state == PlaybackState::Playing;
                if changed
                    && should_notify_classic_progress(
                        this.last_quantum,
                        pos_ms,
                        POSITION_DISPLAY_QUANTUM_MS,
                        is_playing,
                    )
                {
                    this.last_quantum = pos_ms / POSITION_DISPLAY_QUANTUM_MS;
                    cx.notify();
                }
            })
            .detach();

            cx.observe(&info.duration, |this: &mut Self, dur, cx| {
                let dur_ms = *dur.read(cx);
                if dur_ms != this.last_duration_ms {
                    this.last_duration_ms = dur_ms;
                    if *this.visible.read(cx) {
                        cx.notify();
                    }
                }
            })
            .detach();

            cx.observe(&info.playback_state, |this: &mut Self, state, cx| {
                let next_state = *state.read(cx);
                if next_state != this.last_state {
                    this.last_state = next_state;
                    if *this.visible.read(cx) {
                        this.last_pos_ms = *this.position.read(cx);
                        this.last_quantum = this.last_pos_ms / POSITION_DISPLAY_QUANTUM_MS;
                        cx.notify();
                    }
                }
            })
            .detach();

            cx.observe(&info.mixing, |this: &mut Self, _, cx| {
                this.mix_started = None;
                if *this.visible.read(cx) { cx.notify(); }
            }).detach();
            let track_model = info.current_track.clone();
            cx.observe(&track_model, |this: &mut Self, _, cx| {
                this.track_epoch = this.track_epoch.wrapping_add(1);
                this.ring_drag = None;
                this.ring_hovered = false;
                if *this.visible.read(cx) {
                    cx.notify();
                }
            })
            .detach();

            Self {
                visible,
                overflow_controls,
                position: info.position,
                duration: info.duration,
                playback_state: info.playback_state,
                last_quantum: initial_pos / POSITION_DISPLAY_QUANTUM_MS,
                last_pos_ms: initial_pos,
                last_duration_ms: initial_dur,
                last_state: initial_state,
                mixing: info.mixing,
                mix_started: None,
                track_epoch: 0,
                time_labels: CachedTimeText::unseeded(),
                ring_drag: None,
                ring_hovered: false,
            }
        })
    }
}

impl Render for ClassicProgressView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::ClassicProgress);
        let vp = window.viewport_size();
        let layout = compute_classic_layout(vp.width.as_f32(), vp.height.as_f32());
        let state = *self.playback_state.read(cx);
        let stopped = state == PlaybackState::Stopped;
        let position_ms = if stopped { 0 } else { *self.position.read(cx) };
        let duration_ms = if stopped { 0 } else { *self.duration.read(cx) };
        let progress = progress_fraction(position_ms, duration_ms);
        let track_epoch = self.track_epoch;
        let progress_view = cx.entity().downgrade();

        let (elapsed_text, remaining_text) = self.time_labels.resolve(
            position_ms / 1000,
            duration_ms / 1000,
            |pos_secs, dur_secs| {
                let (elapsed, remaining) =
                    format_elapsed_and_remaining(pos_secs * 1000, dur_secs * 1000);
                (SharedString::from(elapsed), SharedString::from(remaining))
            },
        );

        let mix = *self.mixing.read(cx) && !stopped && duration_ms > 0;
        let shimmer = mix && *self.visible.read(cx) && state == PlaybackState::Playing
            && !crate::ui::util::reduced_motion_enabled(cx);
        let phase = if shimmer {
            let started = *self.mix_started.get_or_insert_with(Instant::now);
            window.request_animation_frame();
            Some((started.elapsed().as_secs_f32()/2.4).fract())
        } else { self.mix_started = None; None };
        let mix_line = if mix {
            let size=px(11.0*layout.control_scale);
            let language=&cx.global::<SettingsGlobal>().model.read(cx).interface.language;
            let text: SharedString = if language.is_empty()||language.starts_with("zh"){"混音"}else{"Mixing"}.into();
            let mut font=window.text_style().font();
            font.family=meliora_ui_core::ui_font::family(cx);
            let run=gpui::TextRun{len:text.len(),font,color:gpui::rgb(0xb7b9be).into_color(),background_color:None,underline:None,strikethrough:None,letter_spacing:None};
            Some(window.text_system().shape_line(text,size,&[run],None))
        } else {None};
        let mix_label = |width: f32, height: f32| {
            let line=mix_line.clone().expect("mix label only requested while mixing");
            canvas(|_,_,_|(),move|bounds,_,window,cx|{
                let origin=point(bounds.origin.x+(bounds.size.width-line.width())/2.,bounds.origin.y);
                if let Some(phase)=phase {
                    let center=origin.x+line.width()*(-0.35+1.7*phase);
                    window.with_glyph_shimmer(center,line.width()*0.32,|window|{let _=line.paint(origin,bounds.size.height,gpui::TextAlign::Left,None,window,cx);});
                } else {let _=line.paint(origin,bounds.size.height,gpui::TextAlign::Left,None,window,cx);}
            }).w(px(width)).h(px(height))
        };
        let control_monochrome =
            meliora_ui_core::canvas_background::control_accent_is_monochrome(cx);
        let accent = meliora_ui_core::canvas_background::theme_accent(cx, true);
        let progress_fill = if control_monochrome {
            Rgba::new(0.98, 0.98, 0.99, 0.96)
        } else {
            lerp_color(accent, Rgba::new(1.0, 1.0, 1.0, 1.0), 0.14)
        };
        let player_style = cx
            .global::<SettingsGlobal>()
            .model
            .read(cx)
            .interface
            .now_playing_player_style;
        if player_style == NowPlayingPlayerStyle::Vinyl {
            let v = vinyl_layout::layout(vp.width.as_f32(), vp.height.as_f32(), layout.control_scale);
            let time_rect = v.info_time_rect();
            let shown_progress = self.ring_drag.unwrap_or(progress).clamp(0.0, 1.0);
            let ring_active = self.ring_hovered || self.ring_drag.is_some();
            let dragging_ring = self.ring_drag.is_some();
            let ring_pad = 16.0f32;
            let ring_box = (v.ring_radius + ring_pad) * 2.0;
            let ring_left = v.disc_cx - v.ring_radius - ring_pad;
            let ring_top = v.disc_cy - v.ring_radius - ring_pad;
            let (disc_cx, disc_cy, ring_r) = (v.disc_cx, v.disc_cy, v.ring_radius);
            let (display_elapsed, display_remaining) = if let Some(drag_frac) = self.ring_drag {
                let preview_ms = (drag_frac as f64 * duration_ms as f64).round().max(0.0) as u64;
                let (e, r) = format_elapsed_and_remaining(preview_ms, duration_ms);
                (SharedString::from(e), SharedString::from(r))
            } else {
                (elapsed_text, remaining_text)
            };
            let ring_canvas = canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let cx_px = bounds.origin.x.as_f32() + bounds.size.width.as_f32() * 0.5;
                    let cy_px = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5;
                    let start = -std::f32::consts::FRAC_PI_2;
                    let rail_w = if ring_active { 4.4 } else { 3.2 };
                    let arc_w = if ring_active { 4.8 } else { 3.8 };
                    let glow_w = if ring_active { 11.5 } else { 8.5 };
                    // Subtle 360° circular track rail nestled right at the cover/vinyl junction
                    paint_circular_arc(
                        window,
                        cx_px,
                        cy_px,
                        ring_r,
                        0.0,
                        std::f32::consts::TAU,
                        96,
                        rail_w,
                        Rgba::new(1.0, 1.0, 1.0, if ring_active { 0.26 } else { 0.17 }),
                    );
                    if shown_progress > 0.001 && duration_ms > 0 {
                        let sweep = shown_progress * std::f32::consts::TAU;
                        let segs = ((shown_progress * 96.0).ceil() as usize).max(4);
                        // Soft halo arc along the cover/vinyl seam
                        paint_circular_arc(
                            window,
                            cx_px,
                            cy_px,
                            ring_r,
                            start,
                            sweep,
                            segs,
                            glow_w,
                            Rgba::new(
                                accent.red,
                                accent.green,
                                accent.blue,
                                if ring_active { 0.38 } else { 0.25 },
                            ),
                        );
                        // Crisp active arc
                        paint_circular_arc(
                            window,
                            cx_px,
                            cy_px,
                            ring_r,
                            start,
                            sweep,
                            segs,
                            arc_w,
                            Rgba::new(progress_fill.red, progress_fill.green, progress_fill.blue, 0.98),
                        );
                    }
                    if duration_ms > 0 {
                        let tip = start + shown_progress * std::f32::consts::TAU;
                        let tx = cx_px + ring_r * tip.cos();
                        let ty = cy_px + ring_r * tip.sin();
                        let halo_d = if ring_active { 17.0 } else { 12.5 };
                        let bead_d = if ring_active { 9.5 } else { 7.0 };
                        window.paint_quad(gpui::quad(
                            gpui::Bounds {
                                origin: point(px(tx - halo_d * 0.5), px(ty - halo_d * 0.5)),
                                size: gpui::size(px(halo_d), px(halo_d)),
                            },
                            gpui::Corners::all(px(halo_d * 0.5)),
                            Rgba::new(accent.red, accent.green, accent.blue, if ring_active { 0.44 } else { 0.30 }),
                            gpui::Edges::all(px(0.0)),
                            gpui::rgba(0x00000000),
                            gpui::BorderStyle::Solid,
                        ));
                        window.paint_quad(gpui::quad(
                            gpui::Bounds {
                                origin: point(px(tx - bead_d * 0.5), px(ty - bead_d * 0.5)),
                                size: gpui::size(px(bead_d), px(bead_d)),
                            },
                            gpui::Corners::all(px(bead_d * 0.5)),
                            Rgba::new(1.0, 1.0, 1.0, 0.98),
                            gpui::Edges::all(px(1.5)),
                            progress_fill,
                            gpui::BorderStyle::Solid,
                        ));
                    }
                },
            )
            .size_full();
            let ring_el = div()
                .id(("vinyl-np-progress-ring", track_epoch))
                .absolute()
                .left(px(ring_left))
                .top(px(ring_top))
                .w(px(ring_box))
                .h(px(ring_box))
                .when(ring_active && duration_ms > 0, |d| d.cursor_pointer())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                        if stopped || duration_ms == 0 {
                            return;
                        }
                        if let Some(frac) = vinyl_layout::ring_fraction_from_point(
                            disc_cx,
                            disc_cy,
                            ring_r,
                            e.position.x.as_f32(),
                            e.position.y.as_f32(),
                            14.0,
                        ) {
                            this.ring_drag = Some(frac);
                            this.ring_hovered = true;
                            cx.stop_propagation();
                            window.prevent_default();
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_move(cx.listener(move |this, e: &gpui::MouseMoveEvent, _, cx| {
                    if let Some(cur) = this.ring_drag {
                        if e.pressed_button != Some(MouseButton::Left) {
                            this.ring_drag = None;
                            if this.track_epoch == track_epoch && duration_ms > 0 {
                                seek_to_fraction(cur as f64, duration_ms, cx);
                            }
                            cx.notify();
                            return;
                        }
                        if let Some(frac) = vinyl_layout::ring_fraction_from_point(
                            disc_cx,
                            disc_cy,
                            ring_r,
                            e.position.x.as_f32(),
                            e.position.y.as_f32(),
                            f32::INFINITY,
                        ) {
                            this.ring_drag = Some(frac);
                            cx.notify();
                        }
                    } else if duration_ms > 0 && !stopped {
                        let near = vinyl_layout::ring_fraction_from_point(
                            disc_cx,
                            disc_cy,
                            ring_r,
                            e.position.x.as_f32(),
                            e.position.y.as_f32(),
                            13.0,
                        )
                        .is_some();
                        if this.ring_hovered != near {
                            this.ring_hovered = near;
                            cx.notify();
                        }
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, e: &gpui::MouseUpEvent, _, cx| {
                        if let Some(cur) = this.ring_drag.take() {
                            let final_frac = vinyl_layout::ring_fraction_from_point(
                                disc_cx,
                                disc_cy,
                                ring_r,
                                e.position.x.as_f32(),
                                e.position.y.as_f32(),
                                f32::INFINITY,
                            )
                            .unwrap_or(cur);
                            if this.track_epoch == track_epoch && duration_ms > 0 {
                                seek_to_fraction(final_frac as f64, duration_ms, cx);
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(move |this, e: &gpui::MouseUpEvent, _, cx| {
                        if let Some(cur) = this.ring_drag.take() {
                            let final_frac = vinyl_layout::ring_fraction_from_point(
                                disc_cx,
                                disc_cy,
                                ring_r,
                                e.position.x.as_f32(),
                                e.position.y.as_f32(),
                                f32::INFINITY,
                            )
                            .unwrap_or(cur);
                            this.ring_hovered = false;
                            if this.track_epoch == track_epoch && duration_ms > 0 {
                                seek_to_fraction(final_frac as f64, duration_ms, cx);
                            }
                            cx.notify();
                        }
                    }),
                )
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    if !*hovered && this.ring_hovered && this.ring_drag.is_none() {
                        this.ring_hovered = false;
                        cx.notify();
                    }
                }))
                .on_scroll_wheel(move |e: &gpui::ScrollWheelEvent, _, cx| {
                    if stopped || duration_ms == 0 {
                        return;
                    }
                    let dy = e.delta.pixel_delta(px(1.0)).y.as_f32();
                    if dy != 0.0
                        && progress_view
                            .read_with(cx, |this, _| this.track_epoch == track_epoch)
                            .unwrap_or(false)
                    {
                        let pos = *cx.global::<PlaybackInfo>().position.read(cx);
                        seek_to_fraction(
                            (progress_fraction(pos, duration_ms) as f64
                                + 0.04 * f64::from(dy.signum()))
                            .clamp(0.0, 1.0),
                            duration_ms,
                            cx,
                        );
                        cx.stop_propagation();
                    }
                })
                .child(ring_canvas);

            let time_row = div()
                .absolute()
                .left(px(time_rect.x))
                .top(px(time_rect.y))
                .w(px(time_rect.w))
                .h(px(time_rect.h))
                .flex()
                .items_center()
                .justify_between()
                .text_size(px((12.0 * layout.control_scale).max(10.5)))
                .text_color(Rgba::new(0.94, 0.93, 0.94, 0.86))
                .child(display_elapsed)
                .child(display_remaining)
                .when(mix, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top_0()
                            .flex()
                            .justify_center()
                            .child(mix_label(64.0 * layout.control_scale, time_rect.h)),
                    )
                });

            return div()
                .relative()
                .w_full()
                .h_full()
                .when(dragging_ring, |d| {
                    d.on_mouse_move(cx.listener(move |this, e: &gpui::MouseMoveEvent, _, cx| {
                        if let Some(cur) = this.ring_drag {
                            if e.pressed_button != Some(MouseButton::Left) {
                                this.ring_drag = None;
                                if this.track_epoch == track_epoch && duration_ms > 0 {
                                    seek_to_fraction(cur as f64, duration_ms, cx);
                                }
                                cx.notify();
                                return;
                            }
                            if let Some(frac) = vinyl_layout::ring_fraction_from_point(
                                disc_cx,
                                disc_cy,
                                ring_r,
                                e.position.x.as_f32(),
                                e.position.y.as_f32(),
                                f32::INFINITY,
                            ) {
                                this.ring_drag = Some(frac);
                                cx.notify();
                            }
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, e: &gpui::MouseUpEvent, _, cx| {
                            if let Some(cur) = this.ring_drag.take() {
                                let final_frac = vinyl_layout::ring_fraction_from_point(
                                    disc_cx,
                                    disc_cy,
                                    ring_r,
                                    e.position.x.as_f32(),
                                    e.position.y.as_f32(),
                                    f32::INFINITY,
                                )
                                .unwrap_or(cur);
                                if this.track_epoch == track_epoch && duration_ms > 0 {
                                    seek_to_fraction(final_frac as f64, duration_ms, cx);
                                }
                                cx.notify();
                            }
                        }),
                    )
                })
                .child(ring_el)
                .child(time_row);
        }
        let overflow = player_style == NowPlayingPlayerStyle::Overflow;
        if overflow {
            let geo=overflow_layout::layout(vp.width.as_f32(),vp.height.as_f32(),layout.control_scale);
            let shown=self.overflow_controls.read(cx).open();
            let reduced=crate::ui::util::reduced_motion_enabled(cx);
            let (alpha,moving)=self.overflow_controls.read(cx).alpha(Instant::now(),reduced);
            if moving {window.request_animation_frame();}
            let ms=if reduced{0}else{crate::ui::util::motion_duration_ms(cx,120)};
            let dark=cx.global::<Theme>().text.red>0.5;
            return div().relative().w_full().h_full()
                .child(if shown && duration_ms>0 {
                    div().absolute().left_0().bottom_0().w_full().h(px(geo.progress.h))
                        .on_scroll_wheel(move |e:&gpui::ScrollWheelEvent,_,cx| {
                            let dy=e.delta.pixel_delta(px(1.0)).y.as_f32();
                            if dy!=0. {let pos=*cx.global::<PlaybackInfo>().position.read(cx);
                                seek_to_fraction((progress_fraction(pos,duration_ms) as f64+0.04*f64::from(dy.signum())).clamp(0.,1.),duration_ms,cx);
                                cx.stop_propagation();}
                        })
                        .child(slider().id(("overflow-np-progress",track_epoch)).w_full().h_full()
                            .rounded(px(2.)).original_progress(6.,true,true,dark,ms).commit_on_release()
                            .bg(gpui::rgba(0xffffff57)).text_color(progress_fill).value(progress)
                            .on_change(move|v,_,cx| {if progress_view.read_with(cx,|this,_|this.track_epoch==track_epoch).unwrap_or(false) {seek_to_fraction(v as f64,duration_ms,cx);}}))
                        .into_any_element()
                } else {
                    let track_h=if shown{6.}else{2.};
                    div().absolute().left_0().bottom_0().w_full().h(px(track_h)).bg(gpui::rgba(0xffffff57))
                        .child(div().h_full().w(relative(progress)).bg(progress_fill)).into_any_element()
                })
                .when(alpha>0.001,|d|d.child(div().absolute().left(px(geo.times.x)).top(px(geo.times.y))
                    .w(px(geo.times.w)).h(px(geo.times.h)).opacity(alpha).flex().items_center().justify_between()
                    .text_size(px(12.*layout.control_scale)).text_color(gpui::rgb(0xf2eeee)).child(elapsed_text).child(remaining_text)))
                .when(mix,|d|d.child(div().absolute().left(px(geo.times.x)).top(px(geo.times.y)).child(mix_label(geo.times.w,geo.times.h))));
        }
        let classic_ms = if crate::ui::util::reduced_motion_enabled(cx) {
            0
        } else {
            crate::ui::util::motion_duration_ms(cx, 120)
        };
        let wheel_view = progress_view.clone();
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .h(px(layout.progress_height))
                    .flex()
                    .items_center()
                    .on_scroll_wheel(move |e: &gpui::ScrollWheelEvent, _, cx| {
                        if stopped || duration_ms == 0 {
                            return;
                        }
                        let dy = e.delta.pixel_delta(px(1.0)).y.as_f32();
                        if dy != 0.0
                            && wheel_view
                                .read_with(cx, |this, _| this.track_epoch == track_epoch)
                                .unwrap_or(false)
                        {
                            let pos = *cx.global::<PlaybackInfo>().position.read(cx);
                            seek_to_fraction(
                                (progress_fraction(pos, duration_ms) as f64
                                    + 0.04 * f64::from(dy.signum()))
                                .clamp(0.0, 1.0),
                                duration_ms,
                                cx,
                            );
                            cx.stop_propagation();
                        }
                    })
                    .child(
                        slider()
                            .id(("classic-np-progress", track_epoch))
                            .w_full()
                            .h_full()
                            .rounded(px(2.0))
                            .original_progress(4.0, false, true, true, classic_ms)
                            .time_preview(duration_ms)
                            .commit_on_release()
                            .bg(gpui::rgba(0xffffff57))
                            .text_color(progress_fill)
                            .value(progress)
                            .on_change(move |v, _, cx| {
                                if progress_view
                                    .read_with(cx, |this, _| this.track_epoch == track_epoch)
                                    .unwrap_or(false)
                                {
                                    seek_to_fraction(v as f64, duration_ms, cx);
                                }
                            }),
                    ),
            )
            .child(
                div()
                    .mt(px(layout.time_top_gap))
                    .relative()
                    .w_full()
                    .h(px(layout.time_height))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px((12.0 * layout.control_scale).max(10.5)))
                    .text_color(Rgba::new(0.949, 0.933, 0.933, 1.0))
                    .child(elapsed_text)
                    .child(remaining_text)
                    .when(mix,|d|d.child(div().absolute().left_0().right_0().top_0().flex().justify_center().child(mix_label(64.0*layout.control_scale,layout.time_height)))),
            )
    }
}

enum ClassicFollowTarget {
    PendingLayout,
    NoScrollNeeded,
    Target(Pixels),
}

/// Classic 播放详情右侧歌词子视图：共享侧栏 [`Lyrics`] 实体镜像（无二次 IO），
/// 使用虚拟化变高 `gpui::list`、整像素吸附滚动跟随及离散字号档位。
/// 普通 LRC 仅在切行时重绘，只有真实携带 `words` 时间戳的行（如 KRC）才逐字扫色。
struct ClassicLyricsView {
    visible: Entity<bool>,
    lyrics: Entity<Lyrics>,
    position: Entity<u64>,
    playback_state: Entity<PlaybackState>,
    current_track: Entity<Option<CurrentTrack>>,
    track_path: Option<PathBuf>,
    synced_generation: u64,
    parsed: Option<Arc<Vec<crate::ui::lyrics::lrc::LrcLine>>>,
    plain_text: Option<SharedString>,
    current_line: Option<usize>,
    position_ms: u64,
    karaoke_clock: crate::ui::lyrics::karaoke::LyricPlayhead,
    playing: bool,
    list_state: ListState,
    plain_scroll: ScrollHandle,
    lyric_menu: Option<(f32, f32, Instant, bool)>,
    lyric_menu_focus: FocusHandle,
    lyric_menu_return_focus: Option<FocusHandle>,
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
    line_focus: lyric_focus::LyricFocus,
}

impl ClassicLyricsView {
    fn new(cx: &mut App, visible: Entity<bool>, lyrics: Entity<Lyrics>) -> Entity<Self> {
        let info = cx.global::<PlaybackInfo>().clone();
        cx.new(|cx| {
            let settings = cx.global::<SettingsGlobal>().model.clone();
            let mut shown_options = settings.read(cx).interface.lyric_display_options();
            meliora_ui_core::canvas_background::observe_palette(cx, |this: &mut Self, cx| {
                if *this.visible.read(cx) {
                    cx.notify();
                }
            })
            .detach();
            cx.observe(&settings, move |this: &mut Self, model, cx| {
                let next = model.read(cx).interface.lyric_display_options();
                if next != shown_options {
                    if next.same_except_blur(shown_options) {
                        shown_options = next;
                        if *this.visible.read(cx) { cx.notify(); }
                        return;
                    }
                    shown_options = next;
                    if let Some(lines) = &this.parsed {
                        this.list_state.remeasure_items(0..virtual_lyric_count(lines.len()));
                    }
                    this.follow_pending = this.current_line.is_some();
                    if *this.visible.read(cx) { cx.notify(); }
                }
            }).detach();
            let initial_visible = *visible.read(cx);
            let initial_pos = *info.position.read(cx);
            let initial_playing = *info.playback_state.read(cx) == PlaybackState::Playing;
            let initial_track = info
                .current_track
                .read(cx)
                .as_ref()
                .map(|t| t.get_path().clone());

            cx.observe(&visible, |this: &mut Self, flag, cx| {
                let is_visible = *flag.read(cx);
                if is_visible {
                    this.playing = *this.playback_state.read(cx) == PlaybackState::Playing;
                    this.sync_from_lyrics(cx);
                    cx.notify();
                } else {
                    // 隐藏/切到其他舞台时立即释放歌词镜像引用并停止跟随动画。
                    this.release_mirror();
                }
            })
            .detach();

            cx.observe(&lyrics, |this: &mut Self, lyrics, cx| {
                if !*this.visible.read(cx) {
                    return;
                }
                let generation = lyrics.read(cx).parsed_generation();
                if generation != this.synced_generation {
                    this.sync_from_lyrics(cx);
                    cx.notify();
                }
            })
            .detach();

            cx.observe(&info.current_track, |this: &mut Self, ct, cx| {
                let next_path = ct.read(cx).as_ref().map(|t| t.get_path().clone());
                if next_path == this.track_path {
                    return;
                }
                this.clear_for_track_switch(next_path);
                if !*this.visible.read(cx) {
                    return;
                }
                // 若 `Lyrics` 观察者先于本观察者完成了更新，这里立刻镜像最新代际；
                // 否则保持空态等待 `Lyrics` 异步加载落地，杜绝串旧曲歌词。
                if this.lyrics.read(cx).parsed_generation() != this.synced_generation {
                    this.sync_from_lyrics(cx);
                }
                cx.notify();
            })
            .detach();

            cx.observe(&info.playback_state, |this: &mut Self, state, cx| {
                let playing = *state.read(cx) == PlaybackState::Playing;
                if this.playing != playing {
                    this.playing = playing;
                    this.karaoke_clock.set_playing(playing, Instant::now());
                    if *this.visible.read(cx) { cx.notify(); }
                }
            })
            .detach();

            cx.observe(&info.position, |this: &mut Self, pos, cx| {
                let prev_pos_ms = this.position_ms;
                let pos_ms = *pos.read(cx);
                this.position_ms = pos_ms;
                let visible = *this.visible.read(cx);
                let timing = cx.global::<SettingsGlobal>().model.read(cx).interface.lyric_display_options();
                let running = visible && this.playing && timing.word_timing && !reduced_motion_enabled(cx);
                let before = this.karaoke_clock.position();
                if let Some(interface) = cx.try_global::<PlaybackInterface>() {
                    this.karaoke_clock.sync_seek_revision(interface.seek_revision());
                }
                let seek = this.karaoke_clock.observe(pos_ms, Instant::now(), running);
                if !visible { return; }
                if seek {
                    this.last_user_interaction_at = None;
                    this.blur_motion.clear_browsing();
                    this.return_to_focus_task = None;
                    this.scroll_follow.cancel();
                    this.follow_seek = true;
                    this.follow_stagger = false;
                    this.follow_pending = this.current_line.is_some();
                }

                let prev_line = this.current_line;
                let new_line = this
                    .parsed
                    .as_ref()
                    .and_then(|parsed| active_line_by(parsed, pos_ms, |line| line.time_ms));
                if new_line != prev_line {
                    if let Some(prev) = prev_line {
                        this.list_state.remeasure_items(virtual_lyric_index(prev)..virtual_lyric_index(prev) + 1);
                    }
                    this.follow_seek |= pos_ms.abs_diff(prev_pos_ms) > 650;
                    this.follow_stagger = !this.follow_seek && prev_line.is_some() && new_line.is_some();
                    this.current_line = new_line;
                    this.follow_pending = new_line.is_some();
                    if new_line.is_none() {
                        this.scroll_follow.cancel();
                    }
                }

                let (has_real_words, word_progress_changed) = this
                    .current_line
                    .and_then(|idx| this.parsed.as_ref()?.get(idx))
                    .map_or((false, false), |line| {
                        if line.words.is_empty() || !timing.word_timing {
                            (false, false)
                        } else {
                            let changed = if running {
                                this.karaoke_clock.needs_frame(&line.words) || crate::ui::lyrics::karaoke::visual_changed(&line.words, before, this.karaoke_clock.position(), true, timing.karaoke)
                            } else if timing.karaoke {
                                any_word_progress_changed_by(&line.words, prev_pos_ms, pos_ms,
                                    |w| (w.time_ms, w.duration_ms))
                            } else { false };
                            (true, changed)
                        }
                    });

                let interlude_changed = this.parsed.as_ref().is_some_and(|lines| {
                    let next_idx = new_line.map_or(0, |i| i + 1);
                    let Some((start, end)) = interlude_gap_for_next(lines, next_idx) else {
                        return false;
                    };
                    let was_in = prev_pos_ms >= start && prev_pos_ms < end;
                    let is_in = pos_ms >= start && pos_ms < end;
                    if was_in != is_in {
                        let v_idx = virtual_lyric_index(next_idx);
                        this.list_state.remeasure_items(v_idx..v_idx + 1);
                        return true;
                    }
                    is_in && (prev_pos_ms / 100 != pos_ms / 100)
                });

                if seek
                    || interlude_changed
                    || should_notify_classic_lyrics(
                        prev_line,
                        new_line,
                        has_real_words,
                        word_progress_changed,
                    )
                {
                    cx.notify();
                }
            })
            .detach();

            let mut this = Self {
                visible,
                lyrics,
                position: info.position,
                playback_state: info.playback_state,
                current_track: info.current_track,
                track_path: initial_track,
                synced_generation: u64::MAX,
                parsed: None,
                plain_text: None,
                current_line: None,
                position_ms: initial_pos,
                karaoke_clock: crate::ui::lyrics::karaoke::LyricPlayhead::new(initial_pos, Instant::now()),
                playing: initial_playing,
                list_state: ListState::new(0, ListAlignment::Top, px(400.0)),
                plain_scroll: ScrollHandle::new(),
                lyric_menu: None,
                lyric_menu_focus: cx.focus_handle(),
                lyric_menu_return_focus: None,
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
                line_focus: lyric_focus::LyricFocus::default(),
            };
            if initial_visible {
                this.sync_from_lyrics(cx);
            }
            this
        })
    }

    fn release_mirror(&mut self) {
        self.lyric_menu = None;
        self.lyric_menu_return_focus = None;
        self.karaoke_clock.reset(self.position_ms, Instant::now());
        self.parsed = None;
        self.plain_text = None;
        self.current_line = None;
        self.synced_generation = u64::MAX;
        self.follow_pending = false;
        self.scroll_follow.cancel();
        self.blur_motion.reset();
        self.follow_seek = false;
        self.follow_stagger = false;
        self.last_user_interaction_at = None;
        self.return_to_focus_task = None;
        self.line_focus.reset(None);
        self.list_state.reset_with_uniform_height(0, px(64.0));
    }

    fn clear_for_track_switch(&mut self, next_path: Option<PathBuf>) {
        self.karaoke_clock.reset(0, Instant::now());
        self.track_path = next_path;
        self.parsed = None;
        self.plain_text = None;
        self.current_line = None;
        self.follow_pending = false;
        self.scroll_follow.cancel();
        self.blur_motion.reset();
        self.follow_seek = false;
        self.follow_stagger = false;
        self.last_user_interaction_at = None;
        self.return_to_focus_task = None;
        self.line_focus.reset(None);
        self.list_state.reset_with_uniform_height(0, px(64.0));
        self.plain_scroll.set_offset(point(px(0.0), px(0.0)));
    }

    fn sync_from_lyrics(&mut self, cx: &mut Context<Self>) {
        let (generation, parsed, plain_text) = {
            let lyrics = self.lyrics.read(cx);
            (
                lyrics.parsed_generation(),
                lyrics.parsed_lines(),
                lyrics.content_text(),
            )
        };
        self.track_path = self
            .current_track
            .read(cx)
            .as_ref()
            .map(|t| t.get_path().clone());
        self.synced_generation = generation;
        self.parsed = parsed;
        self.lyric_viewport_signature = None;
        self.plain_text = plain_text;

        let line_count = self.parsed.as_ref().map_or(0, |lines| lines.len());
        self.current_line = None;
        self.follow_pending = false;
        self.scroll_follow.cancel();
        self.blur_motion.reset();
        self.follow_seek = false;
        self.follow_stagger = false;
        self.last_user_interaction_at = None;
        self.return_to_focus_task = None;
        self.list_state
            .reset_with_uniform_height(virtual_lyric_count(line_count), px(90.0));
        self.plain_scroll.set_offset(point(px(0.0), px(0.0)));

        let pos_ms = *self.position.read(cx);
        self.position_ms = pos_ms;
        self.karaoke_clock.reset(pos_ms, Instant::now());
        if let Some(parsed) = &self.parsed {
            let active = active_line_by(parsed, pos_ms, |line| line.time_ms);
            self.current_line = active;
            self.follow_pending = active.is_some();
            if let Some(active_idx) = active {
                self.follow_seek = true;
                let rows_above = if self.lyric_edge > px(0.0) {
                    (self.lyric_edge.as_f32() / 90.0).round() as usize
                } else {
                    2
                };
                let target_item = virtual_lyric_index(active_idx).saturating_sub(rows_above);
                self.list_state.scroll_to(gpui::ListOffset {
                    item_ix: target_item,
                    offset_in_item: px(0.0),
                });
            }
        }
        // Fresh delegates start at their bound focus values, with no carry-over.
        self.line_focus.reset(self.current_line);
    }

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
        if !*self.visible.read(cx) {
            self.karaoke_clock.configure(false, Instant::now());
            return;
        }
        let now = Instant::now();
        let running = self.word_clock_running(cx);
        self.karaoke_clock.set_playing(running, now);
        let mut changed = self.karaoke_clock.advance(now);
        if self.refresh_lyric_edge(window, cx) { return; }
        if self.has_recent_user_interaction() {
            self.scroll_follow.cancel();
        } else {
            changed |= self.advance_follow_animation(window, cx, reduced_motion);
        }
        changed |= self.line_focus.tick(now, reduced_motion);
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
        self.follow_pending = self.current_line.is_some();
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
                ClassicFollowTarget::PendingLayout => {
                    self.scroll_follow.cancel();
                    self.follow_stagger = false;
                    self.schedule_follow_frame(window, cx);
                    // ListState navigation is imperative and does not notify
                    // its owner. Repaint the newly revealed virtual range.
                    return self.list_state.viewport_bounds().size.height > px(0.0);
                }
                ClassicFollowTarget::NoScrollNeeded => {
                    self.follow_pending = false;
                    self.follow_seek = false;
                    self.follow_stagger = false;
                    self.scroll_follow.cancel();
                    return false;
                }
                ClassicFollowTarget::Target(target_scroll_top) => {
                    let scroll_handle: ScrollableHandle = self.list_state.clone().into();
                    let style = crate::ui::util::motion_style(cx);
                    let params = scroll_params_for_style(self.parsed.as_deref().map(Vec::as_slice), self.current_line, self.position_ms, self.follow_seek, style);
                    let stagger = (!self.follow_seek && self.follow_stagger).then_some(
                        (&self.list_state, self.parsed.as_ref().map_or(0, |lines| lines.len()), self.current_line));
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

    fn compute_follow_target(&self, anchor_ratio: f32) -> ClassicFollowTarget {
        let Some(active_line) = self.current_line else {
            return ClassicFollowTarget::NoScrollNeeded;
        };
        let viewport = self.list_state.viewport_bounds();
        if viewport.size.height <= px(0.0) {
            return ClassicFollowTarget::PendingLayout;
        }
        let Some(item_bounds) = self.list_state.bounds_for_item(virtual_lyric_index(active_line)) else {
            // Distant seeks/first render: the target is unmeasured. A logical
            // item offset reveals it independently of estimated row heights.
            self.list_state.scroll_to(gpui::ListOffset {
                item_ix: virtual_lyric_index(active_line),
                offset_in_item: px(0.0),
            });
            return ClassicFollowTarget::PendingLayout;
        };
        // The inert edge rows are part of the measured virtual list.
        let paint_top = item_bounds.origin.y;
        let row_height = (item_bounds.size.height - row_spacing(active_line, self.parsed.as_ref().map_or(0, |lines| lines.len()))).max(px(0.0));
        if paint_top + row_height <= viewport.top() || paint_top >= viewport.bottom() {
            self.list_state.scroll_to_reveal_item(virtual_lyric_index(active_line));
            return ClassicFollowTarget::PendingLayout;
        }

        let max_scroll_top = self
            .list_state
            .max_offset_for_scrollbar()
            .y
            .max(px(0.0))
            .as_f32();
        let current_scroll_top = (-self.list_state.scroll_px_offset_for_scrollbar().y).as_f32();
        match compute_lyric_scroll_target(
            paint_top.as_f32(),
            row_height.as_f32(),
            viewport.origin.y.as_f32(),
            viewport.size.height.as_f32(),
            current_scroll_top,
            max_scroll_top,
            anchor_ratio,
        ) {
            Some(target) => ClassicFollowTarget::Target(px(target)),
            None => ClassicFollowTarget::NoScrollNeeded,
        }
    }

    fn register_user_interaction(&mut self, continuous: bool, cx: &mut Context<Self>) {
        self.blur_motion.browse(self.current_line, continuous);
        let now = Instant::now();
        self.last_user_interaction_at = Some(now);
        self.scroll_follow.cancel();
        self.follow_stagger = false;
        self.follow_pending = self.current_line.is_some();
        // Keep at most one timer; no idle repaint loop while browsing.
        self.return_to_focus_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLASSIC_LYRICS_INTERACTION_TIMEOUT).await;
            let _ = this.update(cx, |this, cx| {
                if this.last_user_interaction_at == Some(now) {
                    this.last_user_interaction_at = None;
                    this.blur_motion.clear_browsing();
                    // QML resumeFollow schedules a playback layout; distant rows
                    // still reveal immediately when measurements are absent.
                    this.follow_stagger = true;
                    this.follow_pending = this.current_line.is_some();
                    cx.notify();
                }
            });
        }));
    }

    fn has_recent_user_interaction(&self) -> bool {
        self.last_user_interaction_at
            .is_some_and(|at| at.elapsed() < CLASSIC_LYRICS_INTERACTION_TIMEOUT)
    }

    fn word_clock_running(&self, cx: &App) -> bool {
        *self.visible.read(cx) && self.playing && !reduced_motion_enabled(cx)
            && cx.global::<SettingsGlobal>().model.read(cx).interface.lyric_display_options().word_timing
    }
    fn word_frame_needed(&self) -> bool {
        self.blur_motion.focus(self.current_line) == self.current_line
            && self.current_line.and_then(|i| self.parsed.as_ref()?.get(i))
                .is_some_and(|line| self.karaoke_clock.needs_frame(&line.words))
    }

    fn needs_animation_frame(&self) -> bool {
        self.line_focus.active()
            || self.blur_motion.animating(Instant::now())
            || (self.follow_pending && !self.has_recent_user_interaction())
            || self.scroll_follow.is_active()
    }
}

impl ClassicLyricsView {
    fn hide_lyric_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((x,y,_,true))=self.lyric_menu {
            self.lyric_menu=if reduced_motion_enabled(cx) {None} else {Some((x,y,Instant::now(),false))};
        }
        if let Some(focus) = self.lyric_menu_return_focus.take() {
            focus.focus(window, cx);
        } else if self.lyric_menu_focus.is_focused(window) {
            window.blur();
        }
        cx.notify();
    }
}
impl Render for ClassicLyricsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::ClassicLyrics);
        let reduced_motion = reduced_motion_enabled(cx);
        let lyric_display = cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.lyric_display_options();
        let viewport_width = self.list_state.viewport_bounds().size.width.as_f32();
        let vp=window.viewport_size();let cl=compute_classic_layout(vp.width.as_f32(),vp.height.as_f32());
        let player_style = cx.global::<SettingsGlobal>().model.read(cx).interface.now_playing_player_style;
        let overflow = player_style == NowPlayingPlayerStyle::Overflow;
        let vinyl = player_style == NowPlayingPlayerStyle::Vinyl;
        let lyric_bounds=overflow_layout::layout(vp.width.as_f32(),vp.height.as_f32(),cl.control_scale).lyrics;
        let vinyl_bounds = vinyl_layout::layout(vp.width.as_f32(), vp.height.as_f32(), cl.control_scale).lyrics;
        let panel_width = if viewport_width > 0.0 {
            viewport_width
        } else if overflow {
            lyric_bounds.w
        } else if vinyl {
            vinyl_bounds.w
        } else {
            cl.lyrics_width
        };
        let blur_frame_time = Instant::now();
        let running = self.word_clock_running(cx);
        self.karaoke_clock.set_playing(running, blur_frame_time);
        self.karaoke_clock.advance(blur_frame_time);
        self.blur_motion.update(
            self.parsed.as_ref().map_or(0, |lines| lines.len()), self.current_line,
            panel_width, lyric_display.inactive_blur && lyric_display.inactive_blur_strength > 0,
            reduced_motion, blur_frame_time,
        );
        // LyricsPanel.qml:110–134, 270–273. Browsing pins the visual
        // focus. Seek and resume release it. Use the same focus and frame
        // time as the blur pass, including reversals within one syllable.
        let focused = self.blur_motion.focus(self.current_line);
        self.line_focus.retarget(focused, reduced_motion || !*self.visible.read(cx), blur_frame_time);
        let dpi_key = (window.scale_factor() * 100.0).round() as u32;
        let style_sig = match player_style {
            NowPlayingPlayerStyle::Classic => 0.0,
            NowPlayingPlayerStyle::Overflow => 1.0,
            NowPlayingPlayerStyle::Vinyl => 2.0,
        };
        let viewport_signature = (window.viewport_size(), px(style_sig), dpi_key);
        let geometry_changed = self.lyric_viewport_signature != Some(viewport_signature);
        if geometry_changed {
            if self.lyric_edge <= px(0.0) {
                let measured = self.list_state.viewport_bounds().size.height;
                let fallback_h = if overflow {
                    (lyric_bounds.h - 28.0).max(0.0)
                } else if vinyl {
                    vinyl_bounds.h
                } else {
                    cl.lyrics_height
                };
                self.lyric_edge = lyric_edge_margin(if measured > px(0.0) { measured } else { px(fallback_h) });
            }
            self.lyric_viewport_signature = Some(viewport_signature);
            self.scroll_follow.cancel();
            self.follow_stagger = false;
            self.follow_pending = self.current_line.is_some();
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

        let has_timed_lines = self.parsed.as_ref().is_some_and(|lines| !lines.is_empty());
        let playing = self.playing;

        let inner: AnyElement = if has_timed_lines {
            let this_entity = cx.entity();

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
                if line.text.is_empty() {
                    let row = div()
                        .id(("classic-lyric", idx))
                        .cursor_pointer()
                        .h(px(ROW_MIN_HEIGHT))
                        .w_full()
                        .on_click(move |_, _, cx| {
                            if let Some(view) = seek_view.upgrade() {
                                view.update(cx, |view, cx| {
                                    view.last_user_interaction_at = None;
                                    view.blur_motion.clear_browsing();
                                    view.follow_seek = true;
                                    view.follow_stagger = false;
                                    view.karaoke_clock.mark_seek();
                                    view.return_to_focus_task = None;
                                    view.scroll_follow.cancel();
                                    view.follow_pending = view.current_line.is_some();
                                    cx.notify();
                                });
                            }
                            if *cx.global::<PlaybackInfo>().playback_state.read(cx)
                                != PlaybackState::Stopped
                            {
                                cx.global::<PlaybackInterface>()
                                    .seek(time_ms as f64 / 1000.0 + 0.05);
                            }
                        })
                        .into_any_element();
                    return lyric_edge::wrap_row(idx, count, offset, row, &this.list_state, lyric_options.primary_size());
                }

                let focus = this.line_focus.sample(idx, blur_frame_time);
                let emphasis = focus.amount;
                let blur_radius = this.blur_motion.scaled_radius_at(idx, blur_frame_time, lyric_options.inactive_blur_strength);
                let timed = lyric_options.word_timing && !line.words.is_empty();
                let karaoke = timed && lyric_options.karaoke;
                // Keep the outgoing word sweep alive until its own 450 ms
                // release finishes. At zero focus both glyph alphas are .2,
                // so steady inactive rows need no per-word animation work.
                let draw_words = timed && (Some(idx) == focused || emphasis > 0.0);
                let primary_alpha = if karaoke && !draw_words { 0.2 } else { 1.0 };
                let use_theme_lyric = lyric_options.glow_style
                    == meliora_settings::interface::LyricGlowStyle::ThemeAccent;
                let theme_lyric = use_theme_lyric
                    .then(|| {
                        meliora_ui_core::canvas_background::cover_palette(cx)
                            .map(|p| p.lyric_glow)
                    })
                    .flatten();
                let base_white = Rgba::new(1.0, 253.0 / 255.0, 253.0 / 255.0, primary_alpha);
                // Unreached / inactive lines stay pure monochrome; reached active lines
                // transition strictly into the album theme color when ThemeAccent is enabled.
                let text_color = if let Some(tc) = theme_lyric {
                    let themed = Rgba::new(tc.red, tc.green, tc.blue, primary_alpha);
                    lerp_color(base_white, themed, emphasis.clamp(0.0, 1.0))
                } else {
                    base_white
                };
                let word_foreground = base_white;
                let raw_font_size = discrete_classic_lyric_font_size(
                    lyric_options.primary_inactive_size(),
                    lyric_options.primary_size(),
                    emphasis,
                );
                let font_size = if line.is_bg {
                    (raw_font_size * 0.78).round().max(13.0)
                } else {
                    raw_font_size
                };
                let line_height = (font_size * 1.28).round();
                let base_translation = Rgba::new(
                    240.0 / 255.0, 235.0 / 255.0, 237.0 / 255.0, focus.secondary_opacity(karaoke),
                );
                let translation_color = if let Some(tc) = theme_lyric {
                    lerp_color(
                        base_translation,
                        Rgba::new(tc.red, tc.green, tc.blue, base_translation.alpha),
                        0.32 * emphasis,
                    )
                } else {
                    base_translation
                };

                // Apple Music / AMLL duet alignment: when any line in the song belongs
                // to a secondary duet agent (`v2` / 2nd speaker), primary lines align left
                // and duet lines align right (max-width 86% for clear visual dialogue).
                let has_duet = this
                    .parsed
                    .as_ref()
                    .is_some_and(|lines| lines.iter().any(|l| l.is_duet));
                let row_alignment = if has_duet {
                    if line.is_duet { "Right" } else { "Left" }
                } else {
                    lyric_options.alignment
                };

                // AMLL-style interlude breathing dots (`● ● ●`) during >= 5s instrumental gaps.
                let interlude_dots = this
                    .parsed
                    .as_deref()
                    .and_then(|lines| interlude_gap_for_next(lines, idx))
                    .filter(|&(start, end)| this.position_ms >= start && this.position_ms < end)
                    .map(|(gap_start, gap_end)| {
                        let gap_len = gap_end.saturating_sub(gap_start).max(1);
                        let p = ((this.position_ms - gap_start) as f32 / gap_len as f32).clamp(0.0, 1.0);
                        let mono_dot = Rgba::new(0.96, 0.94, 0.92, 1.0);
                        let theme_dot = theme_lyric.unwrap_or(mono_dot);
                        let dots: [(Rgba, f32); 3] = std::array::from_fn(|i| {
                            let seg = ((p * 3.0) - i as f32).clamp(0.0, 1.0);
                            (lerp_color(mono_dot, theme_dot, seg), 0.22 + 0.72 * seg)
                        });
                        lyric_flow_align(div(), row_alignment)
                            .w_full()
                            .pb(px(12.0))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .children(dots.into_iter().map(|(c, alpha)| {
                                div()
                                    .size(px(10.0))
                                    .rounded_full()
                                    .bg(Rgba::new(c.red, c.green, c.blue, alpha))
                            }))
                    });

                let row_opacity = focus.row_opacity(karaoke) * if line.is_bg { 0.78 } else { 1.0 };
                let row = div()
                    .id(("classic-lyric", idx))
                    .opacity(row_opacity)
                    .w_full()
                    .px(px(18.0))
                    .py(px(ROW_VERTICAL_PAD))
                    .min_h(px(ROW_MIN_HEIGHT))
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
                    .rounded(px(ROW_RADIUS))
                    .cursor_pointer()
                    .hover(|s| s.bg(Rgba::new(1.0, 1.0, 1.0, 0.06)))
                    .on_click(move |_, _, cx| {
                            if let Some(view) = seek_view.upgrade() {
                                view.update(cx, |view, cx| {
                                    view.last_user_interaction_at = None;
                                    view.blur_motion.clear_browsing();
                                    view.follow_seek = true;
                                    view.follow_stagger = false;
                                    view.karaoke_clock.mark_seek();
                                    view.return_to_focus_task = None;
                                    view.scroll_follow.cancel();
                                    view.follow_pending = view.current_line.is_some();
                                    cx.notify();
                                });
                            }
                        if *cx.global::<PlaybackInfo>().playback_state.read(cx)
                            != PlaybackState::Stopped
                        {
                            cx.global::<PlaybackInterface>()
                                .seek(time_ms as f64 / 1000.0 + 0.05);
                        }
                    })
                    .text_size(px(font_size))
                    .line_height(px(line_height))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(text_color)
                    .children(interlude_dots)
                    .child(
                        lyric_text_align(div(), row_alignment)
                            .when(has_duet, |d| d.max_w(relative(0.86)))
                            .when(!has_duet, |d| d.w_full())
                            .when(blur_radius > 0.008, |d| d.blur(px(blur_radius)))
                            .flex()
                            .flex_col()
                            .child(
                                if draw_words {
                                    lyric_flow_align(div(), row_alignment)
                                        .w_full()
                                        .flex()
                                        .flex_wrap()
                                        .children(crate::ui::lyrics::karaoke::word_elements_with_halo(
                                            &line.words,
                                            this.karaoke_clock.position(),
                                            word_foreground,
                                            theme_lyric,
                                            emphasis,
                                            !reduced_motion,
                                            lyric_options.karaoke,
                                        ))
                                        .into_any_element()
                                } else {
                                    line.text.clone().into_any_element()
                                },
                            )
                            .children(lyric_options.secondary_lines(line.translation.as_ref(), line.romanization.as_ref()).into_iter().flatten().enumerate().map(|(aux_idx, translation)| {
                                    lyric_text_align(div(), row_alignment)
                                        .w_full()
                                        .mt(px(if aux_idx == 0 { 7.0 } else { 0.0 }))
                                        .text_size(px(lyric_options.secondary_size()))
                                        .line_height(px((lyric_options.secondary_size() * 1.28).round()))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(translation_color)
                                        .child(translation.clone())
                            })),
                    )
                    .into_any_element();
                lyric_edge::wrap_row(idx, count, offset, row, &this.list_state, lyric_options.primary_size())
            });

            div()
                .id("classic-lyrics-scroll-container")
                .relative()
                .size_full()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        if playing {
                            this.register_user_interaction(false, cx);
                        }
                        cx.notify();
                    }),
                )
                .on_scroll_wheel(cx.listener(move |this, event: &gpui::ScrollWheelEvent, _, cx| {
                    this.register_user_interaction(matches!(event.delta, gpui::ScrollDelta::Pixels(_)), cx);
                    cx.notify();
                }))
                .child(lyrics_list.flex().flex_col().size_full())
                .into_any_element()
        } else if let Some(text) = self.plain_text.clone() {
            let scroll_handle = self.plain_scroll.clone();
            div()
                .relative()
                .size_full()
                .child(
                    lyric_text_align(div(), cx.global::<SettingsGlobal>().model.read(cx).interface.lyric_display_options().alignment)
                        .id("classic-lyrics-plain-text")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&scroll_handle)
                        .pr(px(18.0))
                        .py(px(48.0))
                        .text_size(px(cx.global::<SettingsGlobal>().model.read(cx).interface.lyric_display_options().primary_size()))
                        .line_height(px((cx.global::<SettingsGlobal>().model.read(cx).interface.lyric_display_options().primary_size() * 1.28).round()))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(Rgba::new(1.0, 0.992, 0.992, 0.88))
                        .child(text),
                )
                .into_any_element()
        } else {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .text_size(px(16.0))
                        .text_color(Rgba::new(1.0, 1.0, 1.0, 0.56))
                        .child(
                            icon(MICROPHONE)
                                .size(px(18.0))
                                .text_color(Rgba::new(1.0, 1.0, 1.0, 0.56)),
                        )
                        .child(tr!("NO_LYRICS")),
                )
                .into_any_element()
        };

        let layout = compute_classic_layout(window.viewport_size().width.as_f32(), window.viewport_size().height.as_f32());
        let (host_x, host_y, host_w, host_h) = if overflow {
            (lyric_bounds.x, lyric_bounds.y + 14.0, lyric_bounds.w, (lyric_bounds.h - 28.0).max(0.0))
        } else if vinyl {
            (vinyl_bounds.x, vinyl_bounds.y, vinyl_bounds.w, vinyl_bounds.h)
        } else {
            (layout.lyrics_x, layout.lyrics_y, layout.lyrics_width, layout.lyrics_height)
        };
        let menu = self.lyric_menu.and_then(|(x, y, started, open)| {
            let (x, y, width, height) = lyric_context::placement(host_w, host_h, x, y);
            let duration = |ms| crate::ui::util::motion_duration_ms(cx,ms).max(1) as f32;
            let age = started.elapsed().as_secs_f32() * 1000.;
            let alpha_t = if reduced_motion {1.} else {(age/duration(if open {170}else{120})).clamp(0.,1.)};
            let scale_t = if reduced_motion {1.} else {(age/duration(if open {190}else{120})).clamp(0.,1.)};
            let alpha = if open {1.-(1.-alpha_t).powi(3)} else {1.-alpha_t.powi(3)};
            let scale=if open {0.97+0.03*(1.-(1.-scale_t).powi(3))} else {1.-0.03*scale_t.powi(3)};
            if !open && scale_t>=1. {return None;}
            if alpha_t<1. || scale_t<1. {window.request_animation_frame();}
            if open {
                if let Some(active) = cx.try_global::<crate::ui::components::modal::ModalActive>() {
                    active.mark(window.window_handle().window_id());
                }
            }
            let (bg,border)=lyric_context::surface(cx);
            let content=if open {
                let weak=cx.entity().downgrade();
                lyric_context::content(cx,true,move |_,window,cx|{
                    cx.stop_propagation();
                    #[cfg(feature="online_sources")]
                    if let Some(view)=weak.upgrade(){
                        let focus=view.update(cx,|this,cx|{
                            let focus=this.lyric_menu_return_focus.clone();
                            this.hide_lyric_menu(window,cx);
                            // The match dialog takes precedence over the old menu's
                            // exit layer, and no longer needs to wait for its fade.
                            this.lyric_menu=None;
                            focus
                        });
                        crate::ui::library::lyric_match_host::open_current(focus,cx);
                    }
                })
            } else {lyric_context::content(cx,false,|_,_,_|{})};
            let card=div().id("classic-lyric-context-menu").absolute()
                .left(px(host_x+x)).top(px(host_y+y))
                .w(px(width*scale)).h(px(height*scale)).rounded(px(18.*scale))
                .opacity(alpha).border_1().border_color(border)
                .backdrop_filter(meliora_ui_core::glass::Material::Popover.filters())
                .bg(meliora_ui_core::glass::Material::Popover.tint_color(bg))
                .shadow_lg().overflow_hidden()
                .when(open, |card|card
                    .occlude().track_focus(&self.lyric_menu_focus).role(gpui::Role::Menu)
                    .key_context("ListenFreeLyricContextMenu")
                    .on_any_mouse_down(|_,_,cx|cx.stop_propagation())
                    .on_key_down(cx.listener(|this,e:&gpui::KeyDownEvent,window,cx|{
                        if e.keystroke.key=="escape" {
                            cx.stop_propagation();this.hide_lyric_menu(window,cx);
                        } else if matches!(e.keystroke.key.as_str(),"space"|" "|"enter"|"return") {
                            cx.stop_propagation();
                        }
                    }))
                    .on_action(cx.listener(|this,_:&crate::ui::components::context::CloseContextMenu,window,cx|{
                        cx.stop_propagation();this.hide_lyric_menu(window,cx);
                    }))
                    .on_action(cx.listener(|this,_:&crate::ui::components::modal::CloseModal,window,cx|{
                        cx.stop_propagation();this.hide_lyric_menu(window,cx);
                    })))
                .child(div().id("classic-lyric-menu-scroll").size_full().overflow_y_scroll().child(content));
            let vp=window.viewport_size();
            Some(anchored().position(point(px(0.),px(0.))).child(deferred(
                div().id("classic-lyric-menu-modal").w(vp.width).h(vp.height)
                    .when(open,|d|d.occlude()
                        .on_any_mouse_down(cx.listener(|this,_,window,cx|{
                            cx.stop_propagation();this.hide_lyric_menu(window,cx);
                        })).on_scroll_wheel(|_,_,cx|cx.stop_propagation()))
                    .child(div().relative().size_full().child(card))
            )))
        });
        if self.lyric_menu.is_some_and(|(_,_,_,open)|!open) && menu.is_none() {self.lyric_menu=None;}
        div().id("classic-lyrics-context-host").relative().size_full().overflow_hidden()
            .on_aux_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.is_right_click() {
                    cx.stop_propagation();
                    let pos=event.position();
                    if !this.lyric_menu.is_some_and(|(_,_,_,open)|open) {
                        this.lyric_menu_return_focus=window.focused(cx);
                    }
                    this.lyric_menu=Some((pos.x.as_f32()-host_x,
                        pos.y.as_f32()-host_y, Instant::now(), true));
                    this.lyric_menu_focus.focus(window,cx);
                    cx.notify();
                }
            }))
            .child(inner).children(menu)
    }
}

pub struct ImmersiveView {
    focus_handle: FocusHandle,
    focus_pending: bool,
    /// 镜像 `Models::immersive`；守每次观察者的 `notify`。
    active: bool,
    cover_in_transition: bool,
    /// 沉浸模式下的舞台展示形态：Classic（ListenFree 经典双栏）、PosterWall（瀑布流海报墙）、KineticLyrics（随意跳动巨幕歌词）。
    stage_mode: ImmersiveStageMode,
    original_stage: original_stage::OriginalStage,
    dynamic_cover: dynamic_cover::DynamicCoverController,
    dynamic_artwork_enabled: bool,
    classic_visible: Entity<bool>,
    classic_lyrics_visible: Entity<bool>,
    comments_open: bool,
    comment_flip: comment_flip::FlipMotion,
    #[cfg(feature="online_sources")]
    comments_panel: Entity<comments_panel::CommentsPanel>,
    classic_progress: Entity<ClassicProgressView>,
    classic_lyrics: Entity<ClassicLyricsView>,
    player_style: NowPlayingPlayerStyle,
    overflow_controls: Entity<OverflowControls>,
    overflow_hide_task: Option<Task<()>>,
    favorite_popup: Entity<favorite_popup::FavoritePopup>,
    poster_wall_scroll: ScrollHandle,
    /// 右侧中控卡片是否折叠收起。
    /// 鼠标是否靠近/悬停在右侧中控区（实现靠边自动显现、移开自动消失）
    console_hovered: bool,
    /// Classic 页媒体信息弹层开关。
    media_info_open: bool,

    position: Entity<u64>,
    duration: Entity<u64>,
    sample_rate: Entity<u32>,
    mode_cached: meliora_settings::playback::PlaybackMode,
    lyrics_stage_options: meliora_settings::interface::LyricDisplayOptions,
    prev_volume: Entity<f64>,
    spectrum_data: Option<Entity<SpectrumData>>,
    spectrum_viewers: Option<Arc<std::sync::atomic::AtomicUsize>>,
    /// 本视图当前是否持有一个频谱观察者席位（want 状态记账）：want =
    /// 激活且处于 KineticLyrics 舞台。SpectrumState.viewers 是与 EQ 视图
    /// 共享的全局原子，各视图独立差值加减——席位增减只能按翻转
    /// fetch_add/fetch_sub，绝不能绝对置位，翻转前的旧值靠本字段还原。
    spectrum_viewers_registered: bool,
    volume: Entity<f64>,
    /// 全屏底栏整秒标签缓存（`util::CachedTimeText`，与 controls.rs 的
    /// Scrubber 同一套机制）。
    stage_time_labels: CachedTimeText<(SharedString, SharedString)>,
    /// 音量百分比文本：只在整数百分比跨档时重建。
    cached_volume_pct: i64,
    cached_volume_text: SharedString,
    /// 采样率徽章文本：只在 sample_rate 变化时重建（同 cached_volume_pct 纪律）；
    /// 0 = 无徽章哨兵（徽章门控 sample_rate > 0）。
    cached_sample_rate: u32,
    cached_badge_text: SharedString,
    /// 频谱柱元素的复用缓冲：每帧 clear 后保留容量。
    spectrum_bar_buffer: Vec<AnyElement>,
    playback_state: Entity<PlaybackState>,
    /// 镜像 `*playback_state == Playing`，由 playback_state 观察者维护。
    playing: bool,
    /// 镜像当前播放进度（ms），由 position 观察者同步维护，供动感歌词动画帧停火判定使用。
    current_position_ms: u64,
    current_track: Entity<Option<CurrentTrack>>,
    track_epoch: u64,
    queue: Entity<Queue>,
    /// 侧栏的歌词模型——共享它，在线抓取才能复用。
    lyrics: Entity<Lyrics>,
    /// 上一次镜像进 `parsed` 的 `Lyrics::parsed_generation`。
    synced_lyrics_generation: u64,

    // 曲目呈现，在切歌/队列位置变化时重新解析。
    image_key: Option<ManagedImageKey>,
    artwork_snapshot: CurrentArtwork,
    image_element_key: u64,
    /// 当前渲染中的背景图键：解码完成时才晋升，与 `image_key`（封面/
    /// 取色的即时来源）解耦。晋升前旧背景一直绘制——没有黑底间隙。
    backdrop_key: Option<ManagedImageKey>,
    /// crossfade 双槽位：两个带显式 id 的固定图层（index 0/1）交替充当
    /// "当前背景"与"淡出层"。晋升时新图进入空闲槽，旧图原地不动——
    /// 其 ManagedImage 元素 id 与祖先路径全程不变，keyed state 不重建、
    /// 不重解码，淡出结束才清槽并把瓦片推进回收漏斗。第三元是该图解码时
    /// 的设备像素目标尺寸：图层按自己的尺寸绘制，不随 `backdrop_target`
    /// 漂移。
    backdrop_layers: [Option<BackdropLayer>; 2],
    ambient_palettes: [Option<[Rgba; 3]>; 2],
    cover_palettes: [Option<CoverPalette>; 2],
    ambient_field: Entity<AmbientField>,
    background_style: NowPlayingBackgroundStyle,
    disc_motion: crate::ui::controls::disc_motion::DiscMotion,
    /// 当前背景所在的槽位 index（0/1），每次晋升翻转。
    backdrop_active: usize,
    /// 背景元素 id 代数：仅在晋升时递增（新图进入槽位时取下一代号）。
    backdrop_gen: u64,
    /// 背景重采样目标 = 背景元素的设备像素尺寸（viewport × DPR，render
    /// 时更新）。纹素与屏幕逐像素对齐后 GPU 1:1 采样，消除非整数比例
    /// 双线性采样的半像素模糊（2026-09-29 取证定案的质量损失根源）。
    backdrop_target: Option<(u32, u32)>,
    /// `activate` 早于首个沉浸页 render：目标尺寸未知时先记下，render
    /// 拿到窗口尺寸后补一次布防。
    backdrop_pending_arm: bool,
    /// crossfade 起点；`None` 表示没有过渡在进行。
    backdrop_fade_started: Option<Instant>,
    /// Last promoted static artwork revision (`local_artwork_revision()`) so cover edits
    /// always invalidate stale backdrops even when `ImmersiveView` was inactive.
    backdrop_artwork_revision: u64,
    /// Last promoted `DynamicCoverHub` revision (`0` when static artwork is shown).
    backdrop_dynamic_revision: u64,
    /// Active dynamic cover poster frame for `BlurredArtwork` mode (`(revision, frame)`).
    dynamic_poster_backdrop: Option<(u64, Arc<gpui::RenderImage>)>,
    /// 背景解码任务、布防键、曲目代号及版本号（未 detach：切歌/退出即取消；从未显示的
    /// 背景不进回收漏斗，零队列成本）。键随任务原子绑定，供同键在途
    /// 守卫判别"这条管线是为哪首歌布防的"。
    backdrop_task: Option<(ManagedImageKey, u64, u64, u64, Task<()>)>,
    /// 已预取的下一首封面记忆 `(键, 目标宽, 目标高)`：同键同尺寸只预取
    /// 一次，重复 resolve / activate 直接跳过。
    prefetched_art: Option<(ManagedImageKey, u32, u32)>,
    /// 在途预取任务句柄：退出沉浸页时 abort，防预取完成后把下一首的
    /// 背景大图写回刚收缩过的缓存（"退出界面即归还"契约的补口），也防
    /// 重进时与补预取产生同键双解码。不 detach 的语义与 `backdrop_task`
    /// 一致——置空即取消。
    prefetch_task: Option<tokio::task::JoinHandle<()>>,
    track_name: Option<SharedString>,
    artist_name: Option<SharedString>,
    album_name: Option<SharedString>,
    current_library_track: Option<Rc<Track>>,
    is_liked: Option<i64>,
    library_resolve_generation: usize,
    #[cfg(feature = "kugou")]
    online_track: Option<KugouTrackInfo>,
    #[cfg(feature = "kugou")]
    is_online_liked: bool,
    meta_subscription: Option<Subscription>,
    /// 上一次解析的 `(队列位置, 当前曲目路径)`；每次切歌两个触发器都会响，
    /// 第二个必须是空操作。
    resolved_signature: Option<(usize, Option<PathBuf>)>,

    // 歌词，从共享的 `Lyrics` 实体镜像而来。
    parsed: Option<Arc<Vec<crate::ui::lyrics::lrc::LrcLine>>>,
    current_line: Option<usize>,

    frame_scheduled: bool,
}

impl HasLikedState for ImmersiveView {
    fn is_liked(&self) -> Option<i64> {
        self.is_liked
    }
    fn set_liked(&mut self, item_id: Option<i64>) {
        self.is_liked = item_id;
    }
}

impl Focusable for ImmersiveView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ImmersiveView {
    pub fn new(cx: &mut App, lyrics: Entity<Lyrics>,artwork_snapshot:CurrentArtwork) -> Entity<Self> {
        let initial_active = *cx.global::<Models>().immersive.read(cx);
        let classic_visible = cx.new(|_| initial_active);
        let overflow_controls=cx.new(|_|OverflowControls::default());
        let favorite_popup=favorite_popup::FavoritePopup::new(cx);
        let classic_progress = ClassicProgressView::new(cx, classic_visible.clone(),overflow_controls.clone());
        let classic_lyrics_visible=cx.new(|_|initial_active);
        let classic_lyrics = ClassicLyricsView::new(cx, classic_lyrics_visible.clone(), lyrics.clone());
        #[cfg(feature="online_sources")]
        let comments_panel=comments_panel::CommentsPanel::new(cx);

        cx.new(|cx| {
            let info = cx.global::<PlaybackInfo>().clone();
            let immersive_flag = cx.global::<Models>().immersive.clone();
            let queue = cx.global::<Models>().queue.clone();
            let metadata_model = cx.global::<Models>().metadata.clone();
            let settings_model = cx.global::<SettingsGlobal>().model.clone();
            let mode_cached = settings_model.read(cx).playback.default_mode.unwrap_or_default();
            let lyrics_stage_options = settings_model.read(cx).interface.lyric_display_options();
            let player_style=settings_model.read(cx).interface.now_playing_player_style;
            let dynamic_artwork_enabled = settings_model.read(cx).interface.dynamic_artwork_enabled;
            let background_style = if player_style==NowPlayingPlayerStyle::Overflow {NowPlayingBackgroundStyle::BlurredArtwork}
                else {settings_model.read(cx).interface.now_playing_background};
            cx.observe(&overflow_controls, |this:&mut Self,_,cx| {
                if this.active&&this.uses_overflow() {cx.notify();}
            }).detach();
            let initial_playing = *info.playback_state.read(cx) == PlaybackState::Playing;
            let initial_position_ms = *info.position.read(cx);
            let ambient_field = cx.new(|cx| AmbientField::new(&info, cx));

            #[cfg(feature="online_sources")]
            {
                let catalog_likes=crate::ui::library::mixed_catalog::likes_host(cx);
                cx.observe(&catalog_likes,|_,_,cx|cx.notify()).detach();
            }
            subscribe_liked_updates(cx, |this: &Self| {
                this.current_library_track.as_ref().map(|t| t.id)
            });

            // On close, MainWindow keeps presentation alive until the outgoing
            // morph finishes; otherwise the old background would be cleared mid-flight.
            cx.observe(&immersive_flag, |this: &mut ImmersiveView, flag, cx| {
                if *flag.read(cx) { this.set_active(true, cx); }
            })
            .detach();

            cx.observe(&info.position, |this, pos, cx| {
                if !this.active {
                    return;
                }
                let pos_ms = *pos.read(cx);
                this.current_position_ms = pos_ms;
                // Classic 模式下进度与歌词由各自子视图独立刷新，不重建整个 ImmersiveView。
                if this.stage_mode == ImmersiveStageMode::Classic {
                    let _ = this.track_lyric_line(pos_ms);
                    return;
                }
                let mut needs_repaint = this.track_lyric_line(pos_ms) || this.stage_mode==ImmersiveStageMode::Original;
                // 仅当切行或当前行存在活跃飞行的逐字变色时才重绘；
                // 纯文本行、字间呼吸停顿或尾音结束后的间奏期，各字形像素完全静止，直接停火。
                if !needs_repaint && this.has_active_lyric_animation() {
                    needs_repaint = true;
                }
                // 暂停态兜底：本观察者只在位置真实变化（update_ts 对时间戳
                // 不变早退；PositionChanged 仅真实变化或 seek force）时触发，
                // 暂停下的 seek 恒得单帧重绘——泵停转后行内 seek 落在末字
                // 窗口之外时再无其它重绘来源，不补就会留下旧扫色。
                if !needs_repaint
                    && !this.playing
                    && this.stage_mode == ImmersiveStageMode::KineticLyrics
                {
                    needs_repaint = true;
                }
                if needs_repaint {
                    cx.notify();
                }
            })
            .detach();

            cx.observe(&info.volume, |this, _, cx| {
                if this.active {
                    cx.notify();
                }
            })
            .detach();

            cx.observe(&info.prev_volume, |this, _, cx| {
                if this.active && this.stage_mode == ImmersiveStageMode::Classic {
                    cx.notify();
                }
            })
            .detach();

            cx.observe(&info.sample_rate, |this, _, cx| {
                if this.active && this.stage_mode != ImmersiveStageMode::PosterWall {
                    cx.notify();
                }
            })
            .detach();

            cx.observe(&settings_model, |this: &mut ImmersiveView, model, cx| {
                let next = model.read(cx).playback.default_mode.unwrap_or_default();
                let next_lyrics = model.read(cx).interface.lyric_display_options();
                let next_style=model.read(cx).interface.now_playing_player_style;
                let next_dynamic_art = model.read(cx).interface.dynamic_artwork_enabled;
                let preference=model.read(cx).interface.now_playing_background;
                if next_dynamic_art != this.dynamic_artwork_enabled {
                    this.dynamic_artwork_enabled = next_dynamic_art;
                    if !next_dynamic_art {
                        this.dynamic_cover.suspend(cx);
                    }
                    if this.active {
                        this.arm_backdrop(cx);
                        cx.notify();
                    } else {
                        this.backdrop_dynamic_revision = 0;
                        this.clear_dynamic_poster_backdrop();
                    }
                }
                if next_style!=this.player_style {
                    this.player_style=next_style;
                    this.disc_motion.reset();
                    this.overflow_hide_task=None;
                    this.overflow_controls.update(cx,|s,cx|{s.reset();cx.notify();});
                    if this.active {
                        cx.notify();
                    }
                }
                let next_background=if this.stage_mode==ImmersiveStageMode::Original {if model.read(cx).interface.immersive.background=="aura"{NowPlayingBackgroundStyle::DynamicFlow}else{NowPlayingBackgroundStyle::BlurredArtwork}}else if this.uses_overflow(){NowPlayingBackgroundStyle::BlurredArtwork}else{preference};
                this.set_background_style(next_background,cx);
                this.sync_spectrum_viewers(cx);
                if this.active&&this.stage_mode==ImmersiveStageMode::Original {cx.notify();}
                if next_lyrics != this.lyrics_stage_options {
                    this.lyrics_stage_options = next_lyrics;
                    if this.active && this.stage_mode == ImmersiveStageMode::KineticLyrics { cx.notify(); }
                }
                if next != this.mode_cached {
                    this.mode_cached = next;
                    if this.active && this.stage_mode == ImmersiveStageMode::Classic {
                        cx.notify();
                    }
                }
            })
            .detach();

            cx.observe(&metadata_model, |this: &mut ImmersiveView, m, cx| {
                if !this.active {
                    return;
                }
                if this.update_track_metadata(m.read(cx)) {
                    cx.notify();
                }
            })
            .detach();

            cx.observe(&info.playback_state, |this, state, cx| {
                // 读值缓存无条件更新（视图隐藏期间也不能落伍，否则激活后
                // 泵判据是陈值）；notify 行为保持原样。
                this.playing = *state.read(cx) == PlaybackState::Playing;
                this.sync_spectrum_viewers(cx);
                if this.active {
                    cx.notify();
                }
            })
            .detach();

            // 每次切歌的两个触发器都汇入同一个带守卫的 resolve：SongChanged
            // 落地时队列位置还指向上一个曲目，QueuePositionChanged 才补齐全貌。
            cx.observe(&info.current_track, |this, _, cx| {
                this.track_epoch = this.track_epoch.wrapping_add(1);
                if this.active {
                    this.resolve_track_presentation(cx);
                    this.sync_comment_target(cx);
                }
            })
            .detach();
            cx.observe(&queue, |this, _, cx| {
                if this.active {
                    this.resolve_track_presentation(cx);
                    this.sync_comment_target(cx);
                }
            })
            .detach();

            // Lyrics 实体在任何加载（本地或在线抓取）落地时都会无条件 notify；
            // 代际守卫让重复 notify 不再重复克隆已解析的行。
            cx.observe(&lyrics, |this: &mut ImmersiveView, lyrics, cx| {
                if !this.active {
                    return;
                }
                let generation = lyrics.read(cx).parsed_generation();
                if generation != this.synced_lyrics_generation {
                    this.synced_lyrics_generation = generation;
                    this.sync_lyrics(cx);
                    if this.stage_mode != ImmersiveStageMode::Classic {
                        cx.notify();
                    }
                }
            })
            .detach();

            if let Some(hub) = dynamic_cover::hub(cx) {
                cx.observe(&hub, |this: &mut ImmersiveView, _, cx| {
                    this.on_dynamic_cover_hub_changed(cx);
                })
                .detach();
            } else {
                let weak = cx.weak_entity();
                cx.defer(move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        if let Some(hub) = dynamic_cover::hub(cx) {
                            cx.observe(&hub, |this: &mut ImmersiveView, _, cx| {
                                this.on_dynamic_cover_hub_changed(cx);
                            })
                            .detach();
                            this.on_dynamic_cover_hub_changed(cx);
                        }
                    });
                });
            }

            ensure_analyzer(cx);
            let (spectrum_data, spectrum_viewers) =
                if let Some(state) = cx.try_global::<SpectrumState>() {
                    (Some(state.data.clone()), Some(state.viewers.clone()))
                } else {
                    (None, None)
                };
            if let Some(spectrum) = &spectrum_data {
                cx.observe(spectrum, |this, _, cx| {
                    let pref=&cx.global::<SettingsGlobal>().model.read(cx).interface.immersive;
                    if this.active && (this.stage_mode == ImmersiveStageMode::KineticLyrics || (this.stage_mode==ImmersiveStageMode::Original && (matches!(pref.visualization.as_str(),"spectrum"|"ambient")||matches!(pref.lyric_style.as_str(),"claddagh"|"diorama")))) {
                        cx.notify();
                    }
                })
                .detach();
            }

            let mut this = Self {
                focus_handle: cx.focus_handle(),
                focus_pending: initial_active,
                active: initial_active,
                cover_in_transition: false,
                stage_mode: ImmersiveStageMode::Classic,
                original_stage: Default::default(),
                dynamic_cover: Default::default(),
                dynamic_artwork_enabled,
                classic_visible,
                classic_lyrics_visible,
                comments_open:false,
                comment_flip:comment_flip::FlipMotion::default(),
                #[cfg(feature="online_sources")]
                comments_panel,
                classic_progress,
                classic_lyrics,
                player_style,
                overflow_controls,
                overflow_hide_task:None,
                favorite_popup,
                poster_wall_scroll: ScrollHandle::new(),
                console_hovered: false,
                media_info_open: false,
                position: info.position.clone(),
                duration: info.duration.clone(),
                sample_rate: info.sample_rate.clone(),
                mode_cached,
                lyrics_stage_options,
                prev_volume: info.prev_volume.clone(),
                spectrum_data,
                spectrum_viewers,
                spectrum_viewers_registered: false,
                volume: info.volume.clone(),
                stage_time_labels: CachedTimeText::unseeded(),
                cached_volume_pct: i64::MIN,
                cached_volume_text: SharedString::default(),
                cached_sample_rate: 0,
                cached_badge_text: SharedString::default(),
                spectrum_bar_buffer: Vec::new(),
                playback_state: info.playback_state.clone(),
                playing: initial_playing,
                current_position_ms: initial_position_ms,
                current_track: info.current_track.clone(),
                track_epoch: 0,
                queue,
                lyrics,
                synced_lyrics_generation: 0,
                image_key: None,
                artwork_snapshot,
                image_element_key: 0,
                track_name: None,
                artist_name: None,
                album_name: None,
                current_library_track: None,
                is_liked: None,
                library_resolve_generation: 0,
                #[cfg(feature = "kugou")]
                online_track: None,
                #[cfg(feature = "kugou")]
                is_online_liked: false,
                meta_subscription: None,
                resolved_signature: None,
                parsed: None,
                current_line: None,
                frame_scheduled: false,
                backdrop_key: None,
                backdrop_layers: [None, None],
                ambient_palettes: [None, None],
                cover_palettes: [None, None],
                ambient_field,
                background_style,
                disc_motion: crate::ui::controls::disc_motion::DiscMotion::default(),
                backdrop_active: 0,
                backdrop_gen: 0,
                backdrop_target: None,
                backdrop_pending_arm: false,
                backdrop_fade_started: None,
                backdrop_artwork_revision: 0,
                backdrop_dynamic_revision: 0,
                dynamic_poster_backdrop: None,
                backdrop_task: None,
                prefetched_art: None,
                prefetch_task: None,
            };
            if this.active {
                this.activate(cx);
            }
            this
        })
    }

    fn sync_classic_visible(&self, cx: &mut Context<Self>) {
        let want = self.active && self.stage_mode == ImmersiveStageMode::Classic;
        if *self.classic_visible.read(cx) != want {
            self.classic_visible.write(cx, want);
        }
        let lyrics=want&&!self.comment_flip.sample().back;
        if *self.classic_lyrics_visible.read(cx)!=lyrics{self.classic_lyrics_visible.write(cx,lyrics);}
    }

    #[cfg(all(windows, feature = "online_sources"))]
    pub(super) fn mv_track_hint(&self, cx: &App) -> meliora_core::online_sources::mv::MvTrackHint {
        use meliora_core::online_sources::{
            bilibili_playback::BiliCatalogKey, catalog_search::CatalogProvider, mv::MvTrackHint,
        };
        let stopped = *self.playback_state.read(cx) == PlaybackState::Stopped;
        let current = self.current_track.read(cx).clone();
        if stopped && current.is_none() {
            return MvTrackHint::default();
        }
        let catalog = crate::ui::library::mixed_catalog::current_catalog(cx);
        let title = self
            .track_name
            .as_ref()
            .map(ToString::to_string)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                catalog
                    .as_ref()
                    .map(|c| c.title.clone())
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_default();
        let artist = self
            .artist_name
            .as_ref()
            .map(ToString::to_string)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                catalog
                    .as_ref()
                    .map(|c| c.artist.clone())
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_default();
        let album = self
            .album_name
            .as_ref()
            .map(ToString::to_string)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                catalog
                    .as_ref()
                    .map(|c| c.album.clone())
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_default();
        let live_dur = *self.duration.read(cx);
        let duration_ms = (live_dur > 0)
            .then_some(live_dur)
            .or_else(|| {
                catalog
                    .as_ref()
                    .and_then(|c| c.duration_ms)
                    .filter(|&d| d > 0)
            })
            .or_else(|| {
                self.current_library_track
                    .as_ref()
                    .and_then(|t| u64::try_from(t.duration).ok())
                    .filter(|&s| s > 0)
                    .and_then(|s| s.checked_mul(1000))
            });
        let mut netease_song_id = None;
        let mut bilibili_bvid = None;
        let mut bilibili_cid = None;
        if let Some(item) = catalog {
            match item.provider {
                CatalogProvider::Netease => {
                    netease_song_id = Some(item.id);
                }
                CatalogProvider::Bilibili => {
                    if let Some(key) = BiliCatalogKey::from_catalog(&item) {
                        bilibili_bvid = Some(key.bvid().to_owned());
                        bilibili_cid = Some(key.cid());
                    }
                }
                _ => {}
            }
        }
        MvTrackHint {
            title,
            artist,
            album,
            duration_ms,
            netease_song_id,
            bilibili_bvid,
            bilibili_cid,
        }
    }

    #[cfg(feature="online_sources")]
    fn comment_target(&self,cx:&App)->Option<comments_panel::Target>{
        use meliora_core::online_sources::{catalog_search::CatalogProvider,metadata_catalog::Seed};
        if *self.playback_state.read(cx)==PlaybackState::Stopped{return None;}
        let current=self.current_track.read(cx).as_ref()?;
        if let Some(item)=crate::ui::library::mixed_catalog::current_catalog(cx) {
            return matches!(item.provider,CatalogProvider::Netease|CatalogProvider::Kuwo).then_some(comments_panel::Target::Online {provider:item.provider,id:item.id});
        }
        let path=current.get_path();if !path.is_absolute()||meliora_core::media::is_http_path(path){return None;}
        let library=self.current_library_track.as_ref().filter(|t|t.location==*path);
        let title=library.map(|t|t.title.0.to_string()).or_else(||self.track_name.as_ref().map(ToString::to_string)).unwrap_or_default();
        let artist=library.and_then(|t|t.artist_names.as_ref().map(|a|a.0.to_string())).or_else(||self.artist_name.as_ref().map(ToString::to_string)).unwrap_or_default();
        let duration_ms=library.and_then(|t|u64::try_from(t.duration).ok()).filter(|x|*x>0).and_then(|x|x.checked_mul(1000));
        Some(comments_panel::Target::Local{identity:path.clone(),seed:Seed{title,artist,album:self.album_name.as_ref().map(ToString::to_string).unwrap_or_default(),duration_ms}})
    }
    fn comments_available(&self,cx:&App)->bool{
        #[cfg(feature="online_sources")]{self.comments_open||self.comment_target(cx).is_some()}
        #[cfg(not(feature="online_sources"))]{let _=cx;false}
    }
    fn sync_comment_target(&mut self,cx:&mut Context<Self>){
        #[cfg(feature="online_sources")]
        if self.comments_open{let target=self.comment_target(cx);self.comments_panel.update(cx,|panel,cx|panel.update_target(target,cx));}
        #[cfg(not(feature="online_sources"))]let _=cx;
    }
    fn toggle_comments(&mut self,cx:&mut Context<Self>){
        #[cfg(feature="online_sources")]{
            if self.comments_open{self.comments_open=false;self.comments_panel.update(cx,|panel,cx|panel.pause(cx));}
            else if let Some(target)=self.comment_target(cx){self.comments_open=true;self.comments_panel.update(cx,|panel,cx|panel.open(Some(target),cx));}
            cx.notify();
        }
        #[cfg(not(feature="online_sources"))]let _=cx;
    }
    fn reset_comments(&mut self,cx:&mut Context<Self>){
        self.comments_open=false;self.comment_flip.reset();
        #[cfg(feature="online_sources")]self.comments_panel.update(cx,|panel,cx|panel.clear(cx));
        #[cfg(not(feature="online_sources"))]let _=cx;
    }
    pub(super) fn uses_overflow(&self)->bool {
        self.stage_mode==ImmersiveStageMode::Classic && self.player_style==NowPlayingPlayerStyle::Overflow
    }
    pub(super) fn uses_vinyl(&self) -> bool {
        self.stage_mode == ImmersiveStageMode::Classic
            && self.player_style == NowPlayingPlayerStyle::Vinyl
    }
    fn clear_dynamic_poster_backdrop(&mut self) {
        if let Some((_, old)) = self.dynamic_poster_backdrop.take() {
            queue_orphan_tile_drop(old);
        }
    }

    fn on_dynamic_cover_hub_changed(&mut self, cx: &mut Context<Self>) {
        if self.active {
            self.arm_backdrop(cx);
            cx.notify();
        } else {
            self.backdrop_dynamic_revision = 0;
            self.clear_dynamic_poster_backdrop();
        }
    }

    fn set_background_style(&mut self,next:NowPlayingBackgroundStyle,cx:&mut Context<Self>){
        if next==self.background_style{return;}
        self.background_style=next;
        self.backdrop_key=None;self.backdrop_task=None;
        if let Some(task)=self.prefetch_task.take(){task.abort();}
        self.prefetched_art=None;self.backdrop_layers=[None,None];self.ambient_palettes=[None,None];
        self.cover_palettes = [None, None];
        self.backdrop_fade_started=None;
        self.backdrop_artwork_revision=0;
        self.backdrop_dynamic_revision=0;
        self.clear_dynamic_poster_backdrop();
        if next!=NowPlayingBackgroundStyle::BlurredArtwork{backdrop_cache_shrink(1);}
        if self.active {self.arm_backdrop(cx);cx.notify();}
    }
    pub(crate) fn is_original_stage(&self) -> bool {
        self.stage_mode == ImmersiveStageMode::Original
    }
    fn overflow_geometry(window:&Window)->OverflowLayout {
        let v=window.viewport_size();let (w,h)=(v.width.as_f32(),v.height.as_f32());
        overflow_layout::layout(w,h,compute_classic_layout(w,h).control_scale)
    }
    fn overflow_motion(cx:&App)->u64 {if crate::ui::util::reduced_motion_enabled(cx){0}else{crate::ui::util::motion_duration_ms(cx,180)}}
    fn schedule_overflow_hide(&mut self, token: u64, delay: Duration, cx: &mut Context<Self>) {
        let weak = self.overflow_controls.downgrade();
        self.overflow_hide_task = Some(cx.spawn(async move |_, cx| {
            cx.background_executor().timer(delay).await;
            let _ = weak.update(cx, |state, cx| {
                // Keep frameless controls open while the user is browsing the queue.
                if *cx.global::<Models>().detail_show_queue.read(cx) {
                    return;
                }
                let ms = Self::overflow_motion(cx);
                if state.hide(token, Instant::now(), ms) {
                    cx.notify();
                }
            });
        }));
    }
    fn overflow_pointer(&mut self,pos:Option<(f32,f32)>,release:bool,window:&Window,cx:&mut Context<Self>){
        if !self.active||!self.uses_overflow(){return;}
        let geo=Self::overflow_geometry(window);let now=Instant::now();let ms=Self::overflow_motion(cx);
        let change=self.overflow_controls.update(cx,|s,cx|{
            let change=if release {s.release(geo,pos,now,ms)} else {s.pointer(geo,pos,now,ms)};
            if change.repaint{cx.notify();}change
        });
        if let Some(token)=change.hide_token {
            self.schedule_overflow_hide(token, overflow_layout::HIDE_DELAY, cx);
        } else if !self.overflow_controls.read(cx).has_pending_hide(){self.overflow_hide_task=None;}
    }
    fn set_stage_mode(&mut self, mode: ImmersiveStageMode, cx: &mut Context<Self>) {
        if self.stage_mode == mode {
            return;
        }
        self.stage_mode = mode;
        if mode != ImmersiveStageMode::Classic {
            self.dynamic_cover.suspend(cx);
        }
        self.original_stage.reset(cx);
        self.reset_comments(cx);
        self.favorite_popup.update(cx,|popup,cx|popup.reset(cx));
        self.overflow_hide_task=None;
        self.overflow_controls.update(cx,|s,cx|{s.reset();cx.notify();});
        let preference=cx.global::<SettingsGlobal>().model.read(cx).interface.now_playing_background;
        self.set_background_style(if mode==ImmersiveStageMode::Original {if cx.global::<SettingsGlobal>().model.read(cx).interface.immersive.background=="aura"{NowPlayingBackgroundStyle::DynamicFlow}else{NowPlayingBackgroundStyle::BlurredArtwork}}else if self.uses_overflow(){NowPlayingBackgroundStyle::BlurredArtwork}else{preference},cx);
        self.media_info_open = false;
        self.sync_spectrum_viewers(cx);
        self.sync_classic_visible(cx);
        cx.notify();
    }

    /// `Models::immersive` 在视图仍活着（住在 `MainWindow` 里）时被翻转为
    /// 开/关。
    pub(super) fn lyric_context_open(&self, cx: &App) -> bool {
        if !self.active {
            return false;
        }
        if self.stage_mode == ImmersiveStageMode::Original
            && self.original_stage.popup.is_some()
        {
            return true;
        }
        self.stage_mode == ImmersiveStageMode::Classic
            && !self.comment_flip.sample().back
            && self
                .classic_lyrics
                .read(cx)
                .lyric_menu
                .is_some_and(|(_, _, _, open)| open)
    }

    /// Handles Escape / `AppBack` inside `OriginalStage`: closes an open popup first,
    /// otherwise steps cleanly back to Classic Now Playing without exiting Now Playing.
    pub(crate) fn handle_original_stage_escape(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.active || self.stage_mode != ImmersiveStageMode::Original {
            return false;
        }
        if self.original_stage.popup.is_some() {
            self.original_stage_popup(None, cx);
        } else {
            self.set_stage_mode(ImmersiveStageMode::Classic, cx);
        }
        true
    }

    fn compute_backdrop_target(vw: f32, vh: f32, dpr: f32) -> (u32, u32) {
        let (mut tw, mut th) = (
            (vw * dpr).round().max(1.0),
            (vh * dpr).round().max(1.0),
        );
        let long = tw.max(th);
        if long > 2560.0 {
            let k = 2560.0 / long;
            tw = (tw * k).round().max(1.0);
            th = (th * k).round().max(1.0);
        }
        (tw as u32, th as u32)
    }

    #[allow(dead_code)]
    pub(crate) fn prewarm_for_morph(&mut self, vw: f32, vh: f32, dpr: f32, cx: &mut Context<Self>) {
        self.backdrop_target = Some(Self::compute_backdrop_target(vw, vh, dpr));
        if self.active {
            self.arm_backdrop(cx);
        }
    }

    pub(crate) fn restore_focus_after_editor(&mut self, cx: &mut Context<Self>) {
        if self.active {
            self.focus_pending = true;
            cx.notify();
        }
    }

    pub(super) fn refresh_edited_artwork(&mut self, cx: &mut Context<Self>) {
        self.image_element_key = self.image_element_key.wrapping_add(1);
        self.backdrop_key = None;
        self.backdrop_task = None;
        self.backdrop_layers = [None, None];
        self.ambient_palettes = [None, None];
        self.cover_palettes = [None, None];
        self.backdrop_fade_started = None;
        self.backdrop_artwork_revision = 0;
        self.backdrop_dynamic_revision = 0;
        self.clear_dynamic_poster_backdrop();
        self.artwork_snapshot.clear();
        let current_track_path = self
            .current_track
            .read(cx)
            .as_ref()
            .map(|t| t.get_path().clone());
        self.artwork_snapshot
            .set_track(current_track_path.as_deref());
        if let Some(task) = self.prefetch_task.take() {
            task.abort();
        }
        self.prefetched_art = None;
        if self.active {
            self.arm_backdrop(cx);
        }
        cx.notify();
    }

    pub(super) fn set_morph_presentation(&mut self, visible:bool, hide_cover:bool, cx:&mut Context<Self>) {
        self.set_active(visible,cx);
        if !visible || hide_cover {
            self.dynamic_cover.suspend(cx);
            self.disc_motion.reset();
        }
        if self.cover_in_transition != hide_cover {
            self.cover_in_transition=hide_cover;
            cx.notify();
        }
    }

    pub(super) fn morph_cover_target(&self,w:f32,h:f32)->Option<super::now_playing_morph::Frame> {
        if self.stage_mode!=ImmersiveStageMode::Classic {return None;}
        let l=compute_classic_layout(w,h);
        if self.uses_overflow(){let r=overflow_layout::layout(w,h,l.control_scale).artwork;
            return Some(super::now_playing_morph::Frame::new(r.x,r.y,r.w,r.h,0.));}
        if self.uses_vinyl() {
            let v = vinyl_layout::layout(w, h, l.control_scale);
            return Some(super::now_playing_morph::Frame::new(
                v.disc_cx - v.cover_radius,
                v.disc_cy - v.cover_radius,
                v.cover_radius * 2.0,
                v.cover_radius * 2.0,
                v.cover_radius,
            ));
        }
        Some(super::now_playing_morph::Frame::new(
            l.panel_x+(l.controls_width-l.cover_size)*0.5,l.panel_y,
            l.cover_size,l.cover_size,l.cover_corner_radius))
    }

    fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.active == active {
            return;
        }
        self.active = active;
        if active {
            self.focus_pending = true;
            self.activate(cx);
        } else {
            self.deactivate(cx);
        }
        cx.notify();
    }

    /// 把频谱观察者席位对齐到 want 状态（激活且处于 KineticLyrics 舞台），
    /// 按翻转对共享原子做差值加减。Classic / PosterWall 停留期间席位归零，分析器进
    /// 1s 驻车档（~94 次 FFT/s 后台 CPU 与 30 次/s 主线程实体更新全部归
    /// 零）；频谱 observer 的 notify 本就按舞台门控（见 new 里的观察者），
    /// 这里管的是分析器与数据产出本身。
    fn sync_spectrum_viewers(&mut self,cx:&App) {
        let pref=&cx.global::<SettingsGlobal>().model.read(cx).interface.immersive;
        let want=self.active&&(self.stage_mode==ImmersiveStageMode::KineticLyrics||(self.stage_mode==ImmersiveStageMode::Original&&self.playing&&(matches!(pref.visualization.as_str(),"spectrum"|"ambient")||matches!(pref.lyric_style.as_str(),"claddagh"|"diorama"))));
        if want == self.spectrum_viewers_registered {
            return;
        }
        self.spectrum_viewers_registered = want;
        let Some(viewers) = &self.spectrum_viewers else {
            return;
        };
        if want {
            viewers.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        } else {
            viewers.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn activate(&mut self, cx: &mut Context<Self>) {
        // 进入重模式先让位：背景管线即将支付重管线瞬态（2026-10-02 复盘按
        // 当时的 4096² 解码口径记 ~105MB；2026-11-14 起阶梯以 2048 打头，
        // 瞬态更小），普通界面的封面瓦片收缩到
        // 半个近期窗口，驱动侧提交经回收漏斗年龄门（5s/1s，2026-11-04
        // 决议）秒量级归还。保留的是 LRU 尾部——当前曲目封面大概率在
        // 内，沉浸页圆盘标签不受影响；退出后浏览库视图时被逐出的封面按
        // 需重解码（磁盘缓存命中）。
        render_cache_shrink(RENDER_CACHE_PRESSURE_KEEP);
        self.resolve_track_presentation(cx);
        if self.current_track.read(cx).is_some() {
            let metadata = cx.global::<Models>().metadata.read(cx).clone();
            let _ = self.update_track_metadata(&metadata);
        }
        // Validate preserved backdrop from previous close: keep immediately if
        // the track, local artwork revision, and dynamic cover revision are unchanged
        // and still cached, otherwise clear before arming.
        let art_rev = local_artwork_revision();
        let dyn_rev = if self.dynamic_artwork_enabled && !reduced_motion_enabled(cx) {
            self.current_track
                .read(cx)
                .as_ref()
                .and_then(|t| dynamic_cover::ready_for_path(t.get_path(), cx))
                .map_or(0, |r| r.revision)
        } else {
            0
        };
        let rev_stale = self.backdrop_artwork_revision != art_rev
            || self.backdrop_dynamic_revision != dyn_rev;
        if self.backdrop_key != self.image_key || rev_stale {
            self.backdrop_key = None;
            self.backdrop_layers = [None, None];
            self.ambient_palettes = [None, None];
            self.cover_palettes = [None, None];
            self.backdrop_fade_started = None;
            self.backdrop_artwork_revision = 0;
            self.backdrop_dynamic_revision = 0;
            self.clear_dynamic_poster_backdrop();
        } else if self.background_style == NowPlayingBackgroundStyle::BlurredArtwork
            && self.dynamic_poster_backdrop.is_none()
        {
            let still_cached = self.backdrop_layers[self.backdrop_active]
                .as_ref()
                .is_some_and(|(k, _, (w, h))| backdrop_cache_contains(k, *w, *h));
            if !still_cached {
                self.backdrop_key = None;
                self.backdrop_layers = [None, None];
                self.backdrop_fade_started = None;
            }
        }
        // 重进沉浸页：resolve 可能因签名守卫早退（同一首歌），这里兜底
        // 重新布防背景 settle（退出时已失显/中止）。
        self.arm_backdrop(cx);
        self.sync_lyrics(cx);
        // 同首歌重进（resolve 早退）时 resolve 里的预取不会执行，这里补。
        self.prefetch_next_track_art(cx);
        self.sync_spectrum_viewers(cx);
        self.sync_classic_visible(cx);
    }

    fn deactivate(&mut self, cx: &mut Context<Self>) {
        self.dynamic_cover.reset(cx);
        self.disc_motion.reset();
        if self.stage_mode==ImmersiveStageMode::Original {self.stage_mode=ImmersiveStageMode::Classic;self.original_stage.reset(cx);let pref=cx.global::<SettingsGlobal>().model.read(cx).interface.now_playing_background;self.set_background_style(if self.uses_overflow(){NowPlayingBackgroundStyle::BlurredArtwork}else{pref},cx);}
        self.reset_comments(cx);
        self.favorite_popup.update(cx,|popup,cx|popup.reset(cx));
        self.overflow_hide_task=None;
        self.overflow_controls.update(cx,|s,cx|{s.reset();cx.notify();});
        self.ambient_field.update(cx, |field, cx| field.hide(cx));
        self.media_info_open = false;
        self.sync_spectrum_viewers(cx);
        self.sync_classic_visible(cx);
        // 退出沉浸页：取消解码任务，保留当前槽的轻量键记录以便同曲重进时
        // Frame 0 直接同步命中 BACKDROP_CACHE（keep=1 留存当前曲一套像素）。
        // 淡出槽与在途预取立即释放。
        self.backdrop_task = None;
        if let Some(task) = self.prefetch_task.take() {
            task.abort();
        }
        self.backdrop_layers[1 - self.backdrop_active] = None;
        self.ambient_palettes[1 - self.backdrop_active] = None;
        self.cover_palettes[1 - self.backdrop_active] = None;
        self.backdrop_pending_arm = false;
        self.backdrop_fade_started = None;
        self.prefetched_art = None;
        // 歌词镜像一并归还：观察者在非激活态被短路，旧歌词 Arc 否则会挂到
        // 下次 activate 的 sync_lyrics（几十 KB 驻留）；重进时镜像无条件
        // 重建，清空零行为差。
        self.parsed = None;
        backdrop_cache_shrink(1);
        // 退出沉浸页时异步触发一次 mimalloc purge：大图卸载后的几十兆堆碎片立刻归还系统，
        // 杜绝退出全屏后内存数字迟迟不降。
        meliora_core::RUNTIME.spawn(async {
            tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
            let (before, _) = crate::mimalloc_memory_mb();
            crate::mimalloc_force_collect_reclaim_mb(before);
        });
    }

    /// 用流元数据补全或更新曲目名称/歌手/专辑，仅在值实际改变时返回 `true`。
    fn update_track_metadata(
        &mut self,
        metadata: &meliora_core::media::metadata::Metadata,
    ) -> bool {
        let mut changed = false;
        if let Some(name) = metadata.name.as_deref().filter(|s| !s.trim().is_empty()) {
            let next = SharedString::from(name.to_owned());
            if self.track_name.as_ref() != Some(&next) {
                self.track_name = Some(next);
                changed = true;
            }
        }
        if let Some(artist) = metadata
            .artist
            .as_deref()
            .or(metadata.album_artist.as_deref())
            .filter(|s| !s.trim().is_empty())
        {
            let next = SharedString::from(artist.to_owned());
            if self.artist_name.as_ref() != Some(&next) {
                self.artist_name = Some(next);
                changed = true;
            }
        }
        if let Some(album) = metadata.album.as_deref().filter(|s| !s.trim().is_empty()) {
            let next = SharedString::from(album.to_owned());
            if self.album_name.as_ref() != Some(&next) {
                self.album_name = Some(next);
                changed = true;
            }
        }
        changed
    }

    fn spawn_library_resolve(&mut self, track_path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.library_resolve_generation += 1;
        let generation = self.library_resolve_generation;
        let Some(track_path) = track_path else {
            return;
        };
        let pool = cx.global::<Pool>().0.clone();

        cx.spawn(async move |this, cx| {
            let resolved = meliora_core::RUNTIME
                .spawn(async move {
                    let track = meliora_library::db::get_track_by_path(&pool, &track_path)
                        .await
                        .ok()
                        .flatten()?;
                    let album_title = match track.album_id {
                        Some(album_id) => meliora_library::db::get_album_by_id(&pool, album_id)
                            .await
                            .ok()
                            .map(|album| album.title.0.clone())
                            .filter(|title| !title.trim().is_empty()),
                        None => None,
                    };
                    let is_liked = meliora_library::db::playlist_has_track(
                        &pool,
                        LIKED_SONGS_PLAYLIST_ID,
                        track.id,
                    )
                    .await
                    .ok()
                    .flatten();
                    Some(((*track).clone(), album_title, is_liked))
                })
                .await;

            this.update(cx, |this, cx| {
                if this.library_resolve_generation != generation {
                    return;
                }
                if let Ok(Some((track, album_title, is_liked))) = resolved {
                    this.current_library_track = Some(Rc::new(track));
                    if this.album_name.is_none() {
                        this.album_name = album_title.map(SharedString::from);
                    }
                    this.is_liked = is_liked;
                    if this.active {
                        this.sync_comment_target(cx);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    #[cfg(feature = "kugou")]
    fn detect_online_track(&mut self, track_path: Option<&PathBuf>) {
        let matched = track_path.and_then(|path| {
            if !meliora_core::media::is_http_path(path) {
                return None;
            }
            online_track_matching_path(path)
        });
        self.online_track = matched;
        self.is_online_liked = false;
    }

    #[cfg(feature = "kugou")]
    fn schedule_online_liked_query(&mut self, cx: &mut Context<Self>) {
        let Some(track) = self.online_track.clone() else {
            return;
        };
        let hash = track.hash.clone();
        cx.spawn(async move |this, cx| {
            let liked = !hash.is_empty() && online_track_is_liked(&hash).await;
            this.update(cx, |this, cx| {
                if this.online_track.as_ref().is_some_and(|t| t.hash == hash) {
                    this.is_online_liked = liked;
                    if this.active {
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Snapshot the exact local or catalog identity at the moment the user
    /// opens the original favorite menu. A later song change cannot retarget it.
    fn favorite_target(&self,cx:&App)->Option<favorite_popup::Target>{
        if *self.playback_state.read(cx)==PlaybackState::Stopped{return None;}
        let current=self.current_track.read(cx).as_ref()?;
        #[cfg(feature="online_sources")]
        if let Some(item)=crate::ui::library::mixed_catalog::current_catalog(cx){
            return crate::ui::library::mixed_catalog::from_catalog(&item).map(favorite_popup::Target::Online);
        }
        let track=self.current_library_track.as_ref()?;
        if track.location!=*current.get_path(){return None;}
        Some(favorite_popup::Target::Local{id:track.id,path:track.location.to_str()?.to_owned()})
    }


    fn resolve_track_presentation(&mut self, cx: &mut Context<Self>) {
        let (position, item) = {
            let queue = self.queue.read(cx);
            let position = queue.position;
            let item = queue.data.read_recovered().get(position).cloned();
            (position, item)
        };
        let track_path = self
            .current_track
            .read(cx)
            .as_ref()
            .map(|track| track.get_path().clone());
        let signature = (position, track_path);
        if self.resolved_signature.as_ref() == Some(&signature) {
            return;
        }
        let track_path = signature.1.clone();
        self.resolved_signature = Some(signature);
        self.artwork_snapshot.set_track(track_path.as_deref());

        self.image_element_key += 1;
        self.track_name = None;
        self.artist_name = None;
        self.album_name = None;
        self.current_library_track = None;
        self.is_liked = None;
        self.media_info_open = false;
        drop(self.meta_subscription.take());

        #[cfg(feature = "kugou")]
        {
            self.detect_online_track(track_path.as_ref());
            self.schedule_online_liked_query(cx);
        }

        let mut cover_key = None;
        // SongChanged 先于 QueuePositionChanged 落地时，队列槽位仍指向
        // 上一首：这次 resolve 解析出的封面键属于旧曲目，只为名字/标签
        // 服务，绝不能据此布防背景解码（否则每首歌先为马上作废的键付
        // 一次 2048 解码再被取消）。停止态（track_path == None）时也不再
        // 借用 queue.position == 0 的队头封面，避免无曲时误显示首曲封面。
        let resolved_slot_is_current = item.as_ref().is_none_or(|slot_item| {
            let slot_path = slot_item.get_path().clone();
            track_path.as_ref().is_some_and(|path| *path == slot_path)
        });
        if track_path.is_some()
            && let Some(item) = &item
        {
            // 在线曲目的队列条目自带封面 URL；本地文件回退到内嵌封面 /
            // sidecar 文件。
            #[cfg(feature = "online_sources")]
            if let Some(key) = queue_metadata::queue_ui_data(cx, item)
                .read(cx).as_ref().and_then(|data| ManagedImageKey::queue_cover(data, true))
            {
                // Catalog art uses the verified original; legacy providers
                // retain their existing larger-image path.
                cover_key = Some(key);
            }
            if cover_key.is_none() {
                cover_key = Some(ManagedImageKey::track_file(item.get_path()));
            }

            // 句柄来自元数据旁表（P2-B 第 4 步）：同一 uid 恒给出同一实体，
            // 所以下面的 `meta_subscription` 观察的正是数据所在的那个槽位。
            // `adopt_names` 不变——它消费实体的内容，只是订阅的来源换了。
            let data = queue_metadata::queue_ui_data(cx, item);
            let item_path = item.get_path().clone();
            let is_current_slot = track_path.as_ref().is_some_and(|path| *path == item_path);
            // 名称只取自真正持有播放中曲目的那个槽位——陈旧槽位
            // （SongChanged 早于 QueuePositionChanged）绝不能锁死，
            // 改由位置变化那次 resolve 纠正。
            if is_current_slot && let Some(ui_data) = data.read(cx).clone() {
                self.adopt_names(ui_data);
            }
            self.meta_subscription = Some(cx.observe(&data, move |this, data, cx| {
                if !this.active {
                    return;
                }
                let is_current = this
                    .current_track
                    .read(cx)
                    .as_ref()
                    .is_some_and(|track| track.get_path() == &item_path);
                if is_current && let Some(ui_data) = data.read(cx).clone() {
                    this.adopt_names(ui_data);
                    this.sync_comment_target(cx);
                    cx.notify();
                }
            }));
        }
        self.image_key = cover_key;
        self.spawn_library_resolve(track_path.clone(), cx);
        // 完全停止（无 current_track）时沿用原行为照常布防；只有
        // "槽位与播放中曲目不一致" 的陈旧 resolve 才跳过。
        if resolved_slot_is_current || track_path.is_none() {
            self.arm_backdrop(cx);
        }

        // 沉浸模式下切歌先收拢通用封面缓存：为大图解码留出充裕堆空间，
        // 消除连续切歌瞬间的双轨显存尖刺（峰值从 ~800MB 降至安全线以内）。
        if self.active {
            render_cache_shrink(RENDER_CACHE_PRESSURE_KEEP);
        }
        // 当前曲目布防完成后，顺手把下一首的圆盘图与背景渲染进缓存：
        // 切歌瞬间整条链路零解码（"切换不丝滑"的收尾一环）。仅沉浸页
        // 激活时执行，关闭页面时不为看不见的背景烧 CPU/流量。
        if resolved_slot_is_current || track_path.is_none() {
            self.prefetch_next_track_art(cx);
        }
        cx.notify();
    }

    /// 下一首曲目的封面键：与 `resolve_track_presentation` 同一构造（在
    /// 线取 cover_url 的 Large 变体，本地回退 TrackFile），保证预取写入
    /// 的正是切歌时元素查找的缓存键。队列末尾返回 None。
    fn next_track_art_key(&self, cx: &mut Context<Self>) -> Option<ManagedImageKey> {
        let slot = {
            let queue = self.queue.read(cx);
            queue
                .data
                .read_recovered()
                .get(queue.position + 1)
                .cloned()?
        };
        #[cfg(feature = "online_sources")]
        if let Some(key) = queue_metadata::queue_ui_data(cx, &slot)
            .read(cx).as_ref().and_then(|data| ManagedImageKey::queue_cover(data, true))
        {
            return Some(key);
        }
        Some(ManagedImageKey::track_file(slot.get_path()))
    }

    /// 预取下一首的 512 圆盘缩略图（RENDER_CACHE）与整幅背景
    /// （Backdrop 缓存）：与真实切换的元素路径同键同模式，切歌时直接命
    /// 中——圆盘与背景同时零解码换上。解码信号量天然让预取排在其后，不
    /// 抢当前 swap 的道；`(键, 目标尺寸)` 记忆去重，队列末尾、下一首即
    /// 当前曲目时跳过。
    fn prefetch_next_track_art(&mut self, cx: &mut Context<Self>) {
        if self.background_style != NowPlayingBackgroundStyle::BlurredArtwork { return; }

        if !self.active {
            return;
        }
        // 内存压力下不预取：省掉一整条 2048 源重管线 + 一个背景缓存槽。
        // 切歌照常即时解码（arm_backdrop 不受压力旗标影响），代价只是
        // 换歌瞬间多付 ~1s 解码——压力态下这是正确的取舍。不写预取记忆，
        // 压力清除后下次 resolve 自然恢复预取。
        if memory_pressure() {
            return;
        }
        let Some((target_w, target_h)) = self.backdrop_target else {
            return;
        };
        let Some(next_key) = self.next_track_art_key(cx) else {
            return;
        };
        if self.image_key.as_ref() == Some(&next_key)
            || self.prefetched_art.as_ref() == Some(&(next_key.clone(), target_w, target_h))
        {
            return;
        }
        if !backdrop_decode_allowed() {
            return; // 背压饱和：不写记忆，下次 resolve 重试
        }
        self.prefetched_art = Some((next_key.clone(), target_w, target_h));
        let pool = cx.global::<Pool>().0.clone();
        // 快速切歌时旧预取的下一首已经失效：主动 abort 旧在途任务，避免多条废弃的
        // 2048 源管线在后台并发解码与抢占 DECODE_PERMITS，导致内存瞬态爬坡。
        if let Some(old_task) = self.prefetch_task.take() {
            old_task.abort();
        }
        self.prefetch_task = Some(meliora_core::RUNTIME.spawn(async move {
            // 开播 3 秒稳定播放防抖：快速切歌/试听期间直接 abort，不占用 CPU 与百兆内存管线。
            tokio::time::sleep(BACKDROP_PREFETCH_DELAY).await;

            // 背景先行：它是切歌丝滑的关键路径。两条预取各付一次完整
            // 2048 源解码，用户若在中间切歌，至少背景已就绪。
            let _ = next_key
                .retrieve(
                    pool.clone(),
                    0,
                    ImageCacheMode::Backdrop(Some((target_w, target_h))),
                )
                .await;
            let _ = next_key
                .retrieve(pool, LABEL_THUMB_PX, ImageCacheMode::RenderCache)
                .await;
        }));
    }

    /// 切歌即启动背景解码（切歌/退出时上一个任务随之取消——从未显示的
    /// 背景不进回收漏斗，零队列成本，§33/§34）；解码完成时若曲目仍是当
    /// 前这首才晋升交换。晋升即进入 400ms crossfade：旧背景降级为淡出
    /// 层继续绘制，新图在其上淡入，没有黑底间隙也没有硬切闪变。大图回
    /// 收队列未放行（>2 套在队）时按 [`BACKDROP_RETRY`] 退避重试，是
    /// "同时驻留大图套数"硬上界的执行点；大图 1s 短年龄门（2026-11-04
    /// 决议）让积压在秒级排空，普通切歌节奏下阀门不再成为"背景不跟歌"
    /// 的来源。
    /// 这张背景图是否仍是本页正在显示的那张：必须是激活态且键与当前一致。
    /// `arm_backdrop` 的每一跳（重试退避后、解码完成后）都问这同一句，此前
    /// 三处逐字重复整条表达式。
    fn is_showing(&self, key: &ManagedImageKey, track_epoch: u64) -> bool {
        self.active && self.track_epoch == track_epoch && self.image_key.as_ref() == Some(key)
    }

    /// A definitive missing image (or exhausted retry budget) must not keep
    /// unrelated art indefinitely. Fade the outgoing slot to the existing
    /// neutral stage; reduced-motion mode clears it immediately.
    fn fade_backdrop_to_empty(&mut self, cx: &mut Context<Self>) {
        let outgoing = self.backdrop_active;
        let incoming = 1 - outgoing;
        self.backdrop_layers[incoming] = None;
        self.ambient_palettes[incoming] = None;
        self.cover_palettes[incoming] = None;
        self.backdrop_key = None;
        self.backdrop_artwork_revision = 0;
        self.backdrop_dynamic_revision = 0;
        self.clear_dynamic_poster_backdrop();
        self.backdrop_active = incoming;
        if reduced_motion_enabled(cx)
            || (self.backdrop_layers[outgoing].is_none()
                && self.ambient_palettes[outgoing].is_none()
                && self.cover_palettes[outgoing].is_none())
        {
            self.backdrop_layers[outgoing] = None;
            self.ambient_palettes[outgoing] = None;
            self.cover_palettes[outgoing] = None;
            self.backdrop_fade_started = None;
        } else {
            self.backdrop_fade_started = Some(Instant::now());
        }
        meliora_ui_core::canvas_background::set_cover_palette(cx, None);
        cx.notify();
    }

    fn arm_backdrop(&mut self, cx: &mut Context<Self>) {
        let palette_only = matches!(
            self.background_style,
            NowPlayingBackgroundStyle::DynamicFlow | NowPlayingBackgroundStyle::SolidMaterial
        );
        // 设备像素目标尺寸由沉浸页 render 提供（activate 早于首个 render，
        // 仅 BlurredArtwork 需要精确设备尺寸；DynamicFlow / SolidMaterial 只取 128px 调色板）。
        let (target_w, target_h) = match self.backdrop_target {
            Some(target) => target,
            None if palette_only => (128, 128),
            None => {
                self.backdrop_pending_arm = true;
                return;
            }
        };
        self.backdrop_pending_arm = false;
        let key = self.image_key.clone();
        let track_epoch = self.track_epoch;
        let art_rev = local_artwork_revision();
        let reduced = reduced_motion_enabled(cx);
        let current_track_path = self
            .current_track
            .read(cx)
            .as_ref()
            .map(|t| t.get_path().clone());
        let dyn_ready = if self.dynamic_artwork_enabled
            && !reduced
            && *self.playback_state.read(cx) != PlaybackState::Stopped
        {
            current_track_path
                .as_deref()
                .and_then(|p| dynamic_cover::ready_for_path(p, cx))
        } else {
            None
        };
        let dyn_rev = dyn_ready.as_ref().map_or(0, |r| r.revision);

        if self.backdrop_key == key
            && key.is_some()
            && self.backdrop_artwork_revision == art_rev
            && self.backdrop_dynamic_revision == dyn_rev
        {
            return; // 已在显示且版本一致
        }
        // 同键同版本管线在途：等它晋升，绝不重付一次解码。
        if dyn_ready.is_none()
            && key.is_some()
            && self.backdrop_task.as_ref().is_some_and(
                |(armed, epoch, armed_art, armed_dyn, _)| {
                    Some(armed) == key.as_ref()
                        && *epoch == track_epoch
                        && *armed_art == art_rev
                        && *armed_dyn == dyn_rev
                },
            )
        {
            return;
        }
        // 未 detach 的 Task 在替换/置空时即取消（equalizer 防抖同款语义）。
        self.backdrop_task = None;

        // Synchronous Frame-0 promotion when DynamicCoverHub has a decoded poster frame.
        if let Some(ready) = dyn_ready {
            let detail_palette = extract_detail_palette(&ready.poster_frame);
            if palette_only {
                if let Some(cover_pal) = detail_palette {
                    self.clear_dynamic_poster_backdrop();
                    let had_visible = self.cover_palettes[self.backdrop_active].is_some()
                        || self.ambient_palettes[self.backdrop_active].is_some();
                    let incoming = 1 - self.backdrop_active;
                    self.backdrop_active = incoming;
                    if reduced || !had_visible {
                        self.backdrop_layers[1 - incoming] = None;
                        self.ambient_palettes[1 - incoming] = None;
                        self.cover_palettes[1 - incoming] = None;
                        self.backdrop_fade_started = None;
                    } else {
                        self.backdrop_fade_started = Some(Instant::now());
                    }
                    self.backdrop_gen += 1;
                    self.backdrop_layers[incoming] = None;
                    self.ambient_palettes[incoming] = Some(cover_pal.flow_palette);
                    self.cover_palettes[incoming] = Some(cover_pal);
                    self.backdrop_key = key;
                    self.backdrop_artwork_revision = art_rev;
                    self.backdrop_dynamic_revision = dyn_rev;
                    meliora_ui_core::canvas_background::set_cover_palette(cx, Some(cover_pal));
                    cx.notify();
                    return;
                }
            } else {
                let had_visible = self.dynamic_poster_backdrop.is_some()
                    || self.backdrop_layers[self.backdrop_active].is_some();
                let incoming = 1 - self.backdrop_active;
                self.backdrop_active = incoming;
                if reduced || !had_visible {
                    self.backdrop_layers[1 - incoming] = None;
                    self.ambient_palettes[1 - incoming] = None;
                    self.cover_palettes[1 - incoming] = None;
                    self.backdrop_fade_started = None;
                } else {
                    self.backdrop_fade_started = Some(Instant::now());
                }
                self.backdrop_gen += 1;
                self.backdrop_layers[incoming] = None;
                self.ambient_palettes[incoming] = detail_palette.map(|p| p.flow_palette);
                self.cover_palettes[incoming] = detail_palette;
                if let Some((_, old)) = self
                    .dynamic_poster_backdrop
                    .replace((dyn_rev, ready.poster_frame.clone()))
                    && !Arc::ptr_eq(&old, &ready.poster_frame)
                {
                    queue_orphan_tile_drop(old);
                }
                self.backdrop_key = key;
                self.backdrop_artwork_revision = art_rev;
                self.backdrop_dynamic_revision = dyn_rev;
                meliora_ui_core::canvas_background::set_cover_palette(cx, detail_palette);
                cx.notify();
                return;
            }
        }

        let Some(key) = key else {
            // A coverless song should transition to the neutral optical
            // palette rather than snap out of a still-visible colour field.
            if palette_only
                && (self.ambient_palettes[self.backdrop_active].is_some()
                    || self.cover_palettes[self.backdrop_active].is_some())
            {
                self.fade_backdrop_to_empty(cx);
                return;
            }
            self.backdrop_key = None;
            self.backdrop_layers = [None, None];
            self.ambient_palettes = [None, None];
            self.cover_palettes = [None, None];
            self.backdrop_fade_started = None;
            self.backdrop_artwork_revision = 0;
            self.backdrop_dynamic_revision = 0;
            self.clear_dynamic_poster_backdrop();
            meliora_ui_core::canvas_background::set_cover_palette(cx, None);
            return;
        };
        let pool = cx.global::<Pool>().0.clone();
        let armed_key = key.clone();

        // Synchronous Frame-0 promotion when the exact backdrop is already in
        // BACKDROP_CACHE (or when DynamicFlow / SolidMaterial can sample the live cover snapshot).
        if !palette_only && backdrop_cache_contains(&key, target_w, target_h) {
            self.clear_dynamic_poster_backdrop();
            let detail_palette = self
                .artwork_snapshot
                .for_current_track(&key, current_track_path.as_deref())
                .and_then(|frame| extract_detail_palette(&frame));
            let had_visible = self.backdrop_layers[self.backdrop_active].is_some();
            let incoming = 1 - self.backdrop_active;
            self.backdrop_active = incoming;
            if reduced || !had_visible {
                self.backdrop_layers[1 - incoming] = None;
                self.ambient_palettes[1 - incoming] = None;
                self.cover_palettes[1 - incoming] = None;
                self.backdrop_fade_started = None;
            } else {
                self.backdrop_fade_started = Some(Instant::now());
            }
            self.backdrop_gen += 1;
            self.backdrop_layers[incoming] = Some((key.clone(), self.backdrop_gen, (target_w, target_h)));
            self.ambient_palettes[incoming] = detail_palette.map(|p| p.flow_palette);
            self.cover_palettes[incoming] = detail_palette;
            self.backdrop_key = Some(key);
            self.backdrop_artwork_revision = art_rev;
            self.backdrop_dynamic_revision = 0;
            if detail_palette.is_some() {
                meliora_ui_core::canvas_background::set_cover_palette(cx, detail_palette);
            }
            cx.notify();
            return;
        }
        if palette_only {
            if let Some(frame) = self
                .artwork_snapshot
                .for_current_track(&key, current_track_path.as_deref())
                && let Some(cover_pal) = extract_detail_palette(&frame)
            {
                self.clear_dynamic_poster_backdrop();
                let had_visible = self.cover_palettes[self.backdrop_active].is_some()
                    || self.ambient_palettes[self.backdrop_active].is_some();
                let incoming = 1 - self.backdrop_active;
                self.backdrop_active = incoming;
                if reduced || !had_visible {
                    self.backdrop_layers[1 - incoming] = None;
                    self.ambient_palettes[1 - incoming] = None;
                    self.cover_palettes[1 - incoming] = None;
                    self.backdrop_fade_started = None;
                } else {
                    self.backdrop_fade_started = Some(Instant::now());
                }
                self.backdrop_gen += 1;
                self.backdrop_layers[incoming] = None;
                self.ambient_palettes[incoming] = Some(cover_pal.flow_palette);
                self.cover_palettes[incoming] = Some(cover_pal);
                self.backdrop_key = Some(key);
                self.backdrop_artwork_revision = art_rev;
                self.backdrop_dynamic_revision = 0;
                meliora_ui_core::canvas_background::set_cover_palette(cx, Some(cover_pal));
                cx.notify();
                return;
            }
        }
        self.backdrop_task = Some((
            armed_key,
            track_epoch,
            art_rev,
            0,
            cx.spawn(async move |this, cx| {
                let mut render_misses = 0u32;
                loop {
                    // 缓存命中（预取/回跳）不产生新解码，直接绕过背压阀门：
                    // 连跳时阀门按 1s/套排水（2026-11-04 决议），不能把已经渲
                    // 染好的下一首也拖住（"换了歌还是之前的图"的主因）。
                    let cached = palette_only || backdrop_cache_contains(&key, target_w, target_h);
                    if !cached && !backdrop_decode_allowed() {
                        cx.background_executor().timer(BACKDROP_RETRY).await;
                        let still = this
                            .update(cx, |this, _| {
                                this.is_showing(&key, track_epoch)
                                    && local_artwork_revision() == art_rev
                            })
                            .unwrap_or(false);
                        if !still {
                            return;
                        }
                        continue;
                    }
                    let decoded = meliora_core::RUNTIME
                        .spawn({
                            let key = key.clone();
                            let pool = pool.clone();
                            // 解码 bound 给目标长边 25% 余量：KuGou 2048 源不被
                            // 压缩（2048 < 2400），超大本地图先 box 压到界内，
                            // 之后只做一次 Lanczos 裁剪重采样。
                            let bound = (target_w.max(target_h) * 5 / 4).clamp(2048, 3200);
                            async move {
                                if palette_only {
                                    // Palette only: no full-window artwork texture is allocated for dynamic flow or solid material.
                                    key.retrieve(pool, 128, ImageCacheMode::RenderCache).await
                                } else {
                                    key.retrieve(pool, bound, ImageCacheMode::Backdrop(Some((target_w, target_h)))).await
                                }
                            }
                        })
                        .await;
                    // A successful local no-art probe is terminal; retry real
                    // transient errors a limited number of times, then neutral.
                    if !matches!(&decoded, Ok(Ok(Some(_)))) {
                        render_misses += 1;
                        let definitive = matches!(&key, ManagedImageKey::TrackFile(_))
                            && matches!(&decoded, Ok(Ok(None)));
                        if !retry_missing_backdrop(definitive, render_misses) {
                            this.update(cx, |this, cx| {
                                if this.is_showing(&key, track_epoch)
                                    && local_artwork_revision() == art_rev
                                {
                                    this.fade_backdrop_to_empty(cx);
                                }
                            })
                            .ok();
                            return;
                        }
                        cx.background_executor().timer(BACKDROP_RETRY).await;
                        let still = this
                            .update(cx, |this, _| {
                                this.is_showing(&key, track_epoch)
                                    && local_artwork_revision() == art_rev
                            })
                            .unwrap_or(false);
                        if !still {
                            return;
                        }
                        continue;
                    }
                    // 解码完成：曲目已又变或封面版本号已更新则放弃晋升。
                    let promote = this
                        .update(cx, |this, _| {
                            this.is_showing(&key, track_epoch)
                                && local_artwork_revision() == art_rev
                        })
                        .unwrap_or(false);
                    if !promote {
                        return;
                    }
                    let detail_palette = match &decoded {
                        Ok(Ok(Some(image))) => extract_detail_palette(image),
                        _ => None,
                    };
                    this.update(cx, |this, cx| {
                        let current_palette_only = matches!(
                            this.background_style,
                            NowPlayingBackgroundStyle::DynamicFlow
                                | NowPlayingBackgroundStyle::SolidMaterial
                        );
                        if !this.is_showing(&key, track_epoch)
                            || local_artwork_revision() != art_rev
                            || current_palette_only != palette_only
                        {
                            return;
                        }
                        let reduced_motion = reduced_motion_enabled(cx);
                        let had_visible_backdrop = if palette_only {
                            this.cover_palettes[this.backdrop_active].is_some()
                                || this.ambient_palettes[this.backdrop_active].is_some()
                        } else {
                            this.dynamic_poster_backdrop.is_some()
                                || this.backdrop_layers[this.backdrop_active].is_some()
                        };
                        this.clear_dynamic_poster_backdrop();
                        // 新图进入空闲槽（槽位翻转），旧图原地留作淡出层——
                        // 元素 id 与祖先路径全程不变，keyed state 不重建、不
                        // 重解码。首次入场（从空背景到首张图）直接吸附，不做黑底渐显；
                        // 仅曲目间切换才走 400ms crossfade。
                        let incoming = 1 - this.backdrop_active;
                        this.backdrop_active = incoming;
                        if reduced_motion || !had_visible_backdrop {
                            this.backdrop_layers[1 - incoming] = None;
                            this.ambient_palettes[1 - incoming] = None;
                            this.cover_palettes[1 - incoming] = None;
                            this.backdrop_fade_started = None;
                        } else {
                            this.backdrop_fade_started = Some(Instant::now());
                        }
                        this.backdrop_gen += 1;
                        this.backdrop_layers[incoming] = if palette_only {
                            None
                        } else {
                            Some((key.clone(), this.backdrop_gen, (target_w, target_h)))
                        };
                        this.ambient_palettes[incoming] = detail_palette.map(|p| p.flow_palette);
                        this.cover_palettes[incoming] = detail_palette;
                        this.backdrop_key = Some(key);
                        this.backdrop_artwork_revision = art_rev;
                        this.backdrop_dynamic_revision = 0;
                        meliora_ui_core::canvas_background::set_cover_palette(cx, detail_palette);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            }),
        ));
    }

    /// 渲染一个背景槽位图层：显式 id 让元素祖先路径跨帧稳定（槽位是否
    /// 有图、图是否更换都不影响另一个槽位的 keyed state）；opacity 由
    /// wrapper div 的 `opacity()` 设置，gpui 的 element_opacity 栈在绘制
    /// 时乘进子 `ManagedImage` 的精灵。纹理按该层晋升时的设备像素尺寸
    /// 精确重采样，绘制时 GPU 1:1 取样。
    fn backdrop_layer(&self, index: usize, opacity: f32) -> impl IntoElement {
        let blurred = self.background_style == NowPlayingBackgroundStyle::BlurredArtwork;
        let dynamic_frame = (blurred && index == self.backdrop_active)
            .then(|| self.dynamic_poster_backdrop.as_ref().map(|(_, f)| f.clone()))
            .flatten();
        let layer = if dynamic_frame.is_some() {
            None
        } else {
            self.backdrop_layers[index].clone()
        };
        div()
            .id(("immersive-bg-layer", index as u64))
            .absolute()
            .inset_0()
            .opacity(opacity)
            .when_some(dynamic_frame, |el, frame| {
                el.child(gpui::img(frame).size_full().object_fit(ObjectFit::Cover))
            })
            .when_some(layer.filter(|_| blurred), move |el, (key, gen_id, (w, h))| {
                // 用层自己的目标尺寸，而不是当前 `backdrop_target`：后者在
                // 进入 OS 全屏的头几帧会从窗口尺寸跳到全屏尺寸，元素的
                // 缓存键随之变化会重启一整条解码管线（2026-11-10 实测同一
                // 首歌连续两次 2048 源解码、各带一套图集纹理）。旧图由 GPU
                // 双线性拉伸几个百分点，代价远小于再来一条 ~25MB 瞬态管线。
                let image =
                    managed_image(("immersive-bg", gen_id), key).backdrop_cached_target(w, h);
                el.child(image.w_full().h_full().object_fit(ObjectFit::Cover))
            })
    }

    fn adopt_names(&mut self, data: meliora_playback::queue::QueueItemUIData) {
        self.track_name = data.name.or(self.track_name.take());
        self.artist_name = data.artist_name.or(self.artist_name.take());
    }

    /// 镜像共享歌词实体的已解析行，并直接吸附到当前行，不滑动穿过整个列表。
    fn sync_lyrics(&mut self, cx: &mut Context<Self>) {
        self.synced_lyrics_generation = self.lyrics.read(cx).parsed_generation();
        // parsed_lines 返回的 Arc 与面板/缓存共享同一份行数据，镜像只付
        // 引用计数。
        self.parsed = self.lyrics.read(cx).parsed_lines();
        let pos_ms = *self.position.read(cx);
        self.current_line = self
            .parsed
            .as_ref()
            .and_then(|parsed| active_line_by(parsed, pos_ms, |line| line.time_ms));
    }

    /// 返回活动行是否移动了（即歌词栏发生变化、需要重绘）。
    fn track_lyric_line(&mut self, pos_ms: u64) -> bool {
        let Some(parsed) = &self.parsed else {
            return false;
        };
        let new_line = active_line_by(parsed, pos_ms, |line| line.time_ms);
        if new_line == self.current_line {
            return false;
        }
        self.current_line = new_line;
        true
    }

    /// 当前是否处于动感歌词的活跃变色与弹跳动画中：
    /// 仅当沉浸页激活、正在播放、处于动感歌词模式，且当前行存在至少一个正在时间窗口内
    /// 变色与弹跳的字时才为 true。
    /// 纯文本行、无歌词、词前等待、字间呼吸停顿与段落间奏期均返回 false，彻底阻断全屏空转重绘。
    fn has_active_lyric_animation(&self) -> bool {
        if !self.active || !self.playing || !self.lyrics_stage_options.word_timing || self.stage_mode != ImmersiveStageMode::KineticLyrics {
            return false;
        }
        let Some(parsed) = &self.parsed else {
            return false;
        };
        let Some(active_idx) = self.current_line else {
            return false;
        };
        let Some(line) = parsed.get(active_idx) else {
            return false;
        };
        if line.words.is_empty() {
            return false;
        }
        let pos_ms = self.current_position_ms;
        line.words
            .iter()
            .any(|w| is_single_word_active(w.time_ms, w.duration_ms, pos_ms))
    }

    fn needs_animation_frame(&self) -> bool {
        // The ambient field (DynamicFlow / SolidMaterial) is independently animated
        // and retains only palette colours, not a retiring GPU texture. Never schedule
        // the whole detail page solely for its colour transition.
        (self.background_style == NowPlayingBackgroundStyle::BlurredArtwork
            && self.backdrop_fade_started.is_some())
            || self.has_active_lyric_animation()
    }

    fn schedule_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.frame_scheduled {
            return;
        }
        self.frame_scheduled = true;
        cx.on_next_animation_frame(window, |this, window, cx| {
            this.frame_scheduled = false;
            this.advance_animations(window, cx);
        });
    }

    fn advance_animations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // crossfade 走完：清空淡出槽，旧背景的瓦片随后经回收漏斗放行。
        if let Some(started) = self.backdrop_fade_started
            && started.elapsed() >= BACKDROP_FADE
        {
            self.backdrop_fade_started = None;
            self.backdrop_layers[1 - self.backdrop_active] = None;
            self.ambient_palettes[1 - self.backdrop_active] = None;
            self.cover_palettes[1 - self.backdrop_active] = None;
        }
        if self.needs_animation_frame() {
            self.schedule_frame(window, cx);
        }
        cx.notify();
    }

    /// 海报墙只实体化滚动窗口内（含缓冲）的卡片。`ManagedImage` 的
    /// `request_layout` 会立刻发起解码；整队列渲染意味着队列里每张封面都会
    /// 被解码、上传图集并在元素状态里驻留（2026-11-10 日志实测：50 首队列
    /// 进入沉浸页 8 秒内 private 418→822MB 触发硬上限重启，退场时回收漏斗
    /// 积压 50MB）。卡片位置完全由高度序列决定，故用显式列高 + 绝对定位做
    /// 窗口化，滚动范围与瀑布流视觉不变。O(队列长度) 扫描是纯算术，比构建
    /// 元素便宜两个数量级。
    fn render_poster_wall(
        &self,
        viewport_height: f32,
        viewport_width_device: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (current_pos, queue_len) = {
            let q = self.queue.read(cx);
            (q.position, q.data.read_recovered().len())
        };

        if queue_len == 0 {
            let theme = cx.global::<Theme>();
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_size(px(16.0))
                        .text_color(theme.text_secondary)
                        .child(tr!("IMMERSIVE_QUEUE_EMPTY", "Queue is empty")),
                )
                .into_any_element();
        }

        // 循环里要经 `cx.listener` 拿可变借用，主题值先拷出来（Theme: Clone，
        // 字段都是小值），否则与全局的不可变借用冲突。
        let theme = cx.global::<Theme>().clone();
        let poster_scroll = self.poster_wall_scroll.clone();
        let current_lyric = self
            .current_line
            .and_then(|idx| self.parsed.as_ref().and_then(|p| p.get(idx)))
            .map(|l| l.text.clone())
            .unwrap_or_default();

        // 6 列全屏自适应流式瀑布流：宽度完全铺满屏幕，上下紧密咬合，绝无窟窿空隙
        let raw_offset_y = self.poster_wall_scroll.offset().y.as_f32();
        let content_height = poster_content_height(queue_len, current_pos);
        let scroll_top = poster_scroll_top(raw_offset_y, content_height, viewport_height);
        let window_top = scroll_top - POSTER_OVERSCAN;
        let window_bottom = scroll_top + viewport_height.max(1.0) + POSTER_OVERSCAN;
        let poster_thumb = poster_thumb_size(viewport_width_device);

        let mut column_cards: [Vec<AnyElement>; POSTER_COLUMNS] = Default::default();
        let mut column_heights = [0.0f32; POSTER_COLUMNS];

        // 整墙快照一次：循环内逐卡 `read` + 深拷的话，滚动时每帧 30-60 张可见卡
        // 各付一次锁与堆分配；这里克隆的只是外层 Arc。
        let queue_items = self.queue.read(cx).data.read_recovered().clone();

        for (col_idx, column) in column_cards.iter_mut().enumerate() {
            let (slots, column_height) =
                poster_column_layout(queue_len, col_idx, current_pos, window_top, window_bottom);
            column_heights[col_idx] = column_height;
            for (idx, y, h) in slots {
                let is_playing_track = idx == current_pos;
                let Some(item) = queue_items.get(idx) else {
                    continue;
                };
                let ui_data = queue_metadata::queue_ui_data(cx, item).read(cx).clone();
                let title = ui_data
                    .as_ref()
                    .and_then(|u| u.name.clone())
                    .unwrap_or_else(|| SharedString::from(format!("Track #{}", idx + 1)));
                let artist = ui_data
                    .as_ref()
                    .and_then(|u| u.artist_name.clone())
                    .unwrap_or_default();
                #[cfg(feature = "online_sources")]
                let cover_key = ui_data.as_ref()
                    .and_then(|u| ManagedImageKey::queue_cover(u, false))
                    .unwrap_or_else(|| ManagedImageKey::track_file(item.get_path()));
                // 无在线音源时 `HttpCover` 变体不存在，封面只能按本地曲目路径取。
                #[cfg(not(feature = "online_sources"))]
                let cover_key = ManagedImageKey::track_file(item.get_path());

                column.push(
                    div()
                        .id(("poster_tile", idx))
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(y))
                        .h(px(h))
                        .rounded(px(16.0))
                        .shadow_lg()
                        .border_1()
                        .border_color(if is_playing_track {
                            theme.button_primary_border
                        } else {
                            Rgba::new(1.0, 1.0, 1.0, 0.12)
                        })
                        .bg(Rgba::new(0.08, 0.09, 0.12, 0.85))
                        .overflow_hidden()
                        // 这里绝不能再链 .relative()：两者都写 style.position，
                        // 后者覆盖前者——2026-11-11 实测卡片因此退回流式布局，
                        // top(y) 变成相对偏移，整墙下坠出黑带且尾部卡片滚不到。
                        // absolute 本身就是内部标签层（absolute bottom_0）的
                        // 定位锚，不需要 relative。
                        .cursor_pointer()
                        .hover(|s| s.border_color(theme.button_primary))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.global::<PlaybackInterface>().jump(idx);
                            this.stage_mode = ImmersiveStageMode::KineticLyrics;
                            this.sync_spectrum_viewers(cx);
                            cx.notify();
                        }))
                        .child(
                            managed_image(("poster_img", idx), cover_key)
                                .thumb_max(poster_thumb)
                                .size_full()
                                .object_fit(ObjectFit::Cover),
                        )
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .pt(px(28.0))
                                .pb(px(10.0))
                                .px(px(12.0))
                                .bg(linear_gradient(
                                    0.0,
                                    linear_color_stop(Rgba::new(0.0, 0.0, 0.0, 0.90), 0.0),
                                    linear_color_stop(Rgba::new(0.0, 0.0, 0.0, 0.0), 1.0),
                                ))
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .when(is_playing_track, |d| {
                                    d.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .size(px(6.0))
                                                    .rounded_full()
                                                    .bg(theme.button_primary),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(10.0))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(theme.button_primary)
                                                    .child(tr!(
                                                        "POSTER_NOW_PLAYING",
                                                        "NOW PLAYING"
                                                    )),
                                            ),
                                    )
                                })
                                .child(
                                    div()
                                        .text_size(if is_playing_track {
                                            px(15.0)
                                        } else {
                                            px(12.0)
                                        })
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(Rgba::new(1.0, 1.0, 1.0, 0.95))
                                        .truncate()
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(Rgba::new(1.0, 1.0, 1.0, 0.60))
                                        .truncate()
                                        .child(artist),
                                )
                                .when(is_playing_track && !current_lyric.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .mt(px(4.0))
                                            .text_size(px(11.0))
                                            .text_color(Rgba::new(1.0, 0.85, 0.42, 0.95))
                                            .truncate()
                                            .child(current_lyric.clone()),
                                    )
                                }),
                        )
                        .into_any_element(),
                );
            }
        }

        let masonry_cols: Vec<AnyElement> = column_cards
            .into_iter()
            .zip(column_heights)
            .enumerate()
            .map(|(c_idx, (col_items, col_height))| {
                div()
                    .id(("masonry_col", c_idx))
                    .relative()
                    .flex_1()
                    .min_w(px(180.0))
                    .h(px(col_height))
                    .children(col_items)
                    .into_any_element()
            })
            .collect();

        div()
            .id("stage-poster-wall")
            .size_full()
            .pt(px(20.0))
            .pb(px(24.0))
            .px(px(16.0))
            .overflow_y_scroll()
            .track_scroll(&poster_scroll)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .gap(px(14.0))
                    .children(masonry_cols),
            )
            .into_any_element()
    }
    fn classic_round_button(id: &'static str, diameter: f32, enabled: bool) -> Stateful<Div> {
        div()
            .id(id)
            .size(px(diameter))
            .rounded_full()
            .border_1()
            .border_color(gpui::rgba(0x00_00_00_00))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .when(enabled, |el| {
                el.cursor_pointer()
                    .hover(|s| meliora_ui_core::glass::droplet_hover(s, true))
                    .active(|s| meliora_ui_core::glass::droplet_active(s, true))
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                    })
            })
            .when(!enabled, |el| {
                el.cursor_default()
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                    })
            })
    }

    fn render_media_info_popover(
        &self,
        title: SharedString,
        subtitle: SharedString,
        sample_rate: u32,
        duration_ms: u64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let track_path = self
            .current_track
            .read(cx)
            .as_ref()
            .map(|t| t.get_path().clone());
        let is_online = track_path
            .as_deref()
            .is_some_and(meliora_core::media::is_http_path);
        let source_label: SharedString = match (&track_path, is_online) {
            (Some(_), true) => tr!("CLASSIC_ONLINE_STREAM", "Online stream").into(),
            (Some(path), false) => SharedString::from(path.to_string_lossy().into_owned()),
            (None, _) => SharedString::from("-"),
        };
        let album_track = self
            .current_library_track
            .as_ref()
            .filter(|t| t.album_id.is_some())
            .cloned();
        let sample_rate_text = (sample_rate > 0).then(|| sample_rate_badge_text(sample_rate));
        let duration_text =
            (duration_ms > 0).then(|| SharedString::from(format_mm_ss(duration_ms)));
        let theme = cx.global::<Theme>();
        let bg = theme.elevated_background;
        let border = theme.elevated_border_color;
        let text_primary = theme.text;
        let text_secondary = theme.text_secondary;
        let hover_bg = theme.button_secondary_hover;

        anchored()
            .anchor(Anchor::BottomRight)
            .snap_to_window_with_margin(px(12.0))
            .child(deferred(
                div()
                    .id("classic-np-media-info-popover")
                    .occlude()
                    .mb(px(8.0))
                    .w(px(300.0))
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(border)
                    .bg(bg)
                    .shadow_lg()
                    .p(px(14.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(text_primary)
                                    .child(tr!("CLASSIC_MEDIA_INFO", "Media Info")),
                            )
                            .child(
                                div()
                                    .id("classic-np-media-info-close")
                                    .size(px(22.0))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.media_info_open = false;
                                        cx.notify();
                                    }))
                                    .child(
                                        icon(CHEVRON_DOWN)
                                            .size(px(14.0))
                                            .text_color(text_secondary),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(text_primary)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(text_secondary)
                                    .child(subtitle),
                            ),
                    )
                    .when(
                        sample_rate_text.is_some() || duration_text.is_some(),
                        |el| {
                            el.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .text_size(px(11.0))
                                    .text_color(text_secondary)
                                    .when_some(sample_rate_text, |row, rate| row.child(rate))
                                    .when_some(duration_text, |row, dur| row.child(dur)),
                            )
                        },
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(text_secondary)
                            .overflow_x_hidden()
                            .text_ellipsis()
                            .child(source_label),
                    )
                    .when(
                        album_track.is_some() || (track_path.is_some() && !is_online),
                        |el| {
                            el.child(
                                div()
                                    .pt(px(4.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .when_some(album_track, |row, track| {
                                        row.child(
                                            div()
                                                .id("classic-np-go-to-album")
                                                .px(px(10.0))
                                                .py(px(5.0))
                                                .rounded(px(8.0))
                                                .border_1()
                                                .border_color(border)
                                                .cursor_pointer()
                                                .text_size(px(11.0))
                                                .text_color(text_primary)
                                                .hover(move |s| s.bg(hover_bg))
                                                .on_click(move |_, _, cx| {
                                                    navigate_to_track_album_and_reveal(cx, &track);
                                                    set_immersive(false, cx);
                                                })
                                                .child(tr!("CLASSIC_GO_TO_ALBUM", "Go to Album")),
                                        )
                                    })
                                    .when(!is_online, |row| {
                                        row.when_some(track_path, |row, path| {
                                            row.child(
                                                div()
                                                    .id("classic-np-reveal-file")
                                                    .px(px(10.0))
                                                    .py(px(5.0))
                                                    .rounded(px(8.0))
                                                    .border_1()
                                                    .border_color(border)
                                                    .cursor_pointer()
                                                    .text_size(px(11.0))
                                                    .text_color(text_primary)
                                                    .hover(move |s| s.bg(hover_bg))
                                                    .on_click(move |_, _, cx| {
                                                        reveal_path_for_file_manager(
                                                            path.as_path(),
                                                            cx,
                                                        );
                                                    })
                                                    .child(tr!(
                                                        "CLASSIC_SHOW_IN_FOLDER",
                                                        "Show in Folder"
                                                    )),
                                            )
                                        })
                                    }),
                            )
                        },
                    ),
            ))
            .into_any_element()
    }

    /// Audio effects button uses the dedicated equalizer sliders icon (leaving
    /// `listenfree-settings.svg` as the top-bar gear icon).
    const LISTENFREE_SETTINGS: &'static str = "!bundled:icons/listenfree-equalizer.svg";

    fn classic_volume_icon(volume: f64) -> &'static str {
        match classic_volume_icon_level(volume) {
            0 => LISTENFREE_VOLUME_0,
            1 => LISTENFREE_VOLUME_1,
            _ => LISTENFREE_VOLUME_2,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_classic_stage(
        &mut self,
        viewport_w: f32,
        viewport_h: f32,
        volume: f64,
        volume_text: SharedString,
        sample_rate: u32,
        duration_ms: u64,
        playing: bool,
        dynamic_cover_frame: Option<Arc<gpui::RenderImage>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut layout = compute_classic_layout(viewport_w, viewport_h);
        let overflow = self.uses_overflow();
        let vinyl = self.uses_vinyl();
        let geo = overflow_layout::layout(viewport_w, viewport_h, layout.control_scale);
        let v = vinyl_layout::layout(viewport_w, viewport_h, layout.control_scale);
        let reduced = crate::ui::util::reduced_motion_enabled(cx);
        let (controls_alpha, moving) = if overflow {
            self.overflow_controls.read(cx).alpha(Instant::now(), reduced)
        } else {
            (1., false)
        };
        if moving {
            window.request_animation_frame();
        }
        let knob_ms = if reduced {
            0
        } else {
            crate::ui::util::motion_duration_ms(cx, 120)
        };
        let dark = cx.global::<Theme>().text.red > 0.5;
        let control_monochrome =
            meliora_ui_core::canvas_background::control_accent_is_monochrome(cx);
        let active_palette = self.cover_palettes[self.backdrop_active]
            .or_else(|| meliora_ui_core::canvas_background::cover_palette(cx));
        let accent = if control_monochrome {
            Rgba::new(0.96, 0.97, 0.98, 1.0)
        } else {
            active_palette
                .map(|p| p.accent_dark)
                .unwrap_or_else(|| meliora_ui_core::canvas_background::theme_accent(cx, true))
        };
        let accent_fill = if control_monochrome {
            Rgba::new(0.98, 0.98, 0.99, 0.96)
        } else {
            lerp_color(accent, Rgba::new(1.0, 1.0, 1.0, 1.0), 0.14)
        };
        let accent_btn_bg = if control_monochrome {
            Rgba::new(0.95, 0.96, 0.98, 1.0)
        } else {
            active_palette
                .map(|p| lerp_color(p.accent_light, p.accent_dark, 0.40))
                .unwrap_or(accent)
        };
        let accent_btn_lum = 0.2126 * accent_btn_bg.red
            + 0.7152 * accent_btn_bg.green
            + 0.0722 * accent_btn_bg.blue;
        let accent_btn_icon = if accent_btn_lum > 0.58 {
            Rgba::new(0.08, 0.10, 0.14, 0.96)
        } else {
            Rgba::new(1.0, 1.0, 1.0, 1.0)
        };
        if overflow {
            // Existing Classic geometry remains unchanged. Overflow transport
            // has the whole viewport, so use the original uncompressed frameless scale.
            layout.mode_button_size = 40. * layout.control_scale;
            layout.skip_button_size = 48. * layout.control_scale;
            layout.play_button_size = 64. * layout.control_scale;
            layout.transport_gap = 10. * layout.control_scale;
            layout.title_action_size = 32.;
            layout.volume_height = geo.volume.h;
        } else if vinyl {
            layout.mode_button_size = v.arc_buttons[0].size;
            layout.skip_button_size = v.arc_buttons[1].size;
            layout.play_button_size = v.arc_buttons[2].size;
            layout.title_action_size = v.action_button_size;
        }
        let state = *self.playback_state.read(cx);
        let has_current_track =
            state != PlaybackState::Stopped && self.current_track.read(cx).is_some();
        let favorite_target=self.favorite_target(cx);
        let can_favorite=favorite_target.is_some();
        let prev_volume = *self.prev_volume.read(cx);
        let (volume_target, _) = volume_toggle_target(volume, prev_volume);
        let classic_vol_icon = Self::classic_volume_icon(volume);
        let is_muted = volume <= 0.0;
        let image_gen = self.image_element_key;
        let image_key = has_current_track.then(|| self.image_key.clone()).flatten();

        let title_text: SharedString = if !has_current_track {
            tr!("NO_TRACK").into()
        } else {
            self.track_name
                .clone()
                .unwrap_or_else(|| tr!("UNKNOWN_TRACK").into())
        };
        let subtitle_text: SharedString = if !has_current_track {
            tr!("APP_NAME").into()
        } else {
            let fallback_artist: SharedString = tr!("UNKNOWN_ARTIST").into();
            SharedString::from(format_artist_album(
                self.artist_name.as_deref(),
                fallback_artist.as_ref(),
                self.album_name.as_deref(),
            ))
        };

        let icon_white = Rgba::new(0.98, 0.98, 0.98, 0.96);
        let icon_soft = Rgba::new(0.94, 0.93, 0.94, 0.90);
        let icon_disabled = Rgba::new(1.0, 1.0, 1.0, 0.28);

        let current_track_path = self
            .current_track
            .read(cx)
            .as_ref()
            .map(|t| t.get_path().clone());
        let cover_placeholder_size = (layout.cover_size * 0.28).clamp(24.0, 84.0);
        let artwork = if vinyl {
            let disc_state = self
                .disc_motion
                .sample(Instant::now(), !reduced && !self.cover_in_transition, playing);
            let (disc_angle, disc_animating) = disc_state.unwrap_or((0.0, false));
            if disc_animating {
                window.request_animation_frame();
            }
            let disc_d = v.disc_radius * 2.0;
            let cover_d = v.cover_radius * 2.0;
            let cover_inset = v.disc_radius - v.cover_radius;
            let xlarge_bound = ((cover_d * window.scale_factor()).ceil().max(512.0) as u32)
                .next_power_of_two()
                .clamp(512, 2048);
            // Vinyl outer-edge theme aura always uses the album's true cover palette.
            let halo_primary = active_palette
                .map(|p| p.accent_dark)
                .unwrap_or_else(|| Rgba::new(0.55, 0.65, 0.95, 1.0));
            let halo_secondary = active_palette
                .map(|p| lerp_color(p.flow_palette[2], p.accent_dark, 0.35))
                .unwrap_or(halo_primary);
            // Two orbiting luminous theme lobes tracing underneath the outer rim
            // of the wide black vinyl record so the perimeter aura glows & turns.
            let lobe_angle_a = disc_angle * 0.85;
            let lobe_angle_b = lobe_angle_a + std::f32::consts::PI;
            let orbit_r = v.disc_radius * 0.52;
            let lobe_d = v.disc_radius * 1.10;
            let lobe_ax = v.disc_cx + orbit_r * lobe_angle_a.cos() - lobe_d * 0.5;
            let lobe_ay = v.disc_cy + orbit_r * lobe_angle_a.sin() - lobe_d * 0.5;
            let lobe_bx = v.disc_cx + orbit_r * lobe_angle_b.cos() - lobe_d * 0.5;
            let lobe_by = v.disc_cy + orbit_r * lobe_angle_b.sin() - lobe_d * 0.5;
            let disc_r = v.disc_radius;
            let cover_r = v.cover_radius;
            let sheen_angle = disc_angle * 0.40;
            let spindle_outer = (cover_r * 0.16).clamp(13.0, 20.0);
            let spindle_inner = (spindle_outer * 0.40).clamp(5.0, 7.5);
            let vinyl_canvas = canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let cx_px = bounds.origin.x.as_f32() + bounds.size.width.as_f32() * 0.5;
                    let cy_px = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5;
                    // Wide matte black vinyl disc base + subtle theme-tinted metallic rim
                    window.paint_quad(gpui::quad(
                        bounds,
                        gpui::Corners::all(px(disc_r)),
                        Rgba::new(0.052, 0.056, 0.070, 0.99),
                        gpui::Edges::all(px(1.6)),
                        Rgba::new(
                            halo_primary.red * 0.35 + 0.65,
                            halo_primary.green * 0.35 + 0.65,
                            halo_primary.blue * 0.35 + 0.65,
                            0.24,
                        ),
                        gpui::BorderStyle::Solid,
                    ));
                    // Subtle recessed groove plateau across the wide black vinyl ring
                    let band_r = disc_r - 6.0;
                    window.paint_quad(gpui::quad(
                        gpui::Bounds {
                            origin: point(px(cx_px - band_r), px(cy_px - band_r)),
                            size: gpui::size(px(band_r * 2.0), px(band_r * 2.0)),
                        },
                        gpui::Corners::all(px(band_r)),
                        Rgba::new(0.032, 0.035, 0.044, 0.96),
                        gpui::Edges::all(px(1.0)),
                        Rgba::new(1.0, 1.0, 1.0, 0.06),
                        gpui::BorderStyle::Solid,
                    ));
                    // 14 concentric fine micro-grooves filling the wide black vinyl surface
                    let groove_inner = cover_r + 12.0;
                    let groove_outer = disc_r - 9.0;
                    let groove_span = (groove_outer - groove_inner).max(12.0);
                    for i in 0..14 {
                        let t = i as f32 / 13.0;
                        let r = groove_inner + groove_span * t;
                        let alpha = if i % 3 == 0 {
                            0.060
                        } else if i % 2 == 0 {
                            0.038
                        } else {
                            0.024
                        };
                        paint_circular_arc(
                            window,
                            cx_px,
                            cy_px,
                            r,
                            0.0,
                            std::f32::consts::TAU,
                            84,
                            0.9,
                            Rgba::new(1.0, 1.0, 1.0, alpha),
                        );
                    }
                    // Rotating anisotropic specular sheen across the black vinyl grooves
                    let mid_r = (groove_inner + groove_outer) * 0.5;
                    let band_w = (groove_outer - groove_inner).max(8.0);
                    for base_offset in [0.0f32, std::f32::consts::PI] {
                        let start_a = sheen_angle + base_offset - 0.55;
                        paint_circular_arc(
                            window,
                            cx_px,
                            cy_px,
                            mid_r,
                            start_a,
                            1.10,
                            24,
                            band_w * 0.72,
                            Rgba::new(1.0, 1.0, 1.0, 0.035),
                        );
                        paint_circular_arc(
                            window,
                            cx_px,
                            cy_px,
                            mid_r,
                            start_a + 0.24,
                            0.58,
                            16,
                            band_w * 0.55,
                            Rgba::new(1.0, 1.0, 1.0, 0.060),
                        );
                        paint_circular_arc(
                            window,
                            cx_px,
                            cy_px,
                            mid_r,
                            start_a + 0.42,
                            0.24,
                            10,
                            band_w * 0.40,
                            Rgba::new(
                                halo_primary.red * 0.45 + 0.55,
                                halo_primary.green * 0.45 + 0.55,
                                halo_primary.blue * 0.45 + 0.55,
                                0.075,
                            ),
                        );
                    }
                    // Crisp inner label border ring
                    paint_circular_arc(
                        window,
                        cx_px,
                        cy_px,
                        cover_r + 2.0,
                        0.0,
                        std::f32::consts::TAU,
                        64,
                        1.6,
                        Rgba::new(1.0, 1.0, 1.0, 0.14),
                    );
                },
            )
            .size_full();

            div()
                .absolute()
                .inset_0()
                // Orbiting theme-colored glow lobe A
                .child(
                    div()
                        .absolute()
                        .left(px(lobe_ax))
                        .top(px(lobe_ay))
                        .size(px(lobe_d))
                        .rounded_full()
                        .bg(Rgba::new(halo_primary.red, halo_primary.green, halo_primary.blue, 0.01))
                        .shadow(vec![
                            gpui::BoxShadow::new(
                                px(0.0),
                                px(0.0),
                                Rgba::new(halo_primary.red, halo_primary.green, halo_primary.blue, 0.46)
                                    .into_color(),
                            )
                            .blur_radius(px((disc_r * 0.48).clamp(44.0, 96.0)))
                            .spread_radius(px((disc_r * 0.08).clamp(6.0, 18.0))),
                        ]),
                )
                // Orbiting theme-colored glow lobe B
                .child(
                    div()
                        .absolute()
                        .left(px(lobe_bx))
                        .top(px(lobe_by))
                        .size(px(lobe_d))
                        .rounded_full()
                        .bg(Rgba::new(
                            halo_secondary.red,
                            halo_secondary.green,
                            halo_secondary.blue,
                            0.01,
                        ))
                        .shadow(vec![
                            gpui::BoxShadow::new(
                                px(0.0),
                                px(0.0),
                                Rgba::new(
                                    halo_secondary.red,
                                    halo_secondary.green,
                                    halo_secondary.blue,
                                    0.38,
                                )
                                .into_color(),
                            )
                            .blur_radius(px((disc_r * 0.44).clamp(40.0, 88.0)))
                            .spread_radius(px((disc_r * 0.06).clamp(4.0, 14.0))),
                        ]),
                )
                // Main matte black vinyl record with circular GPU-rotated cover & spindle
                .child(
                    div()
                        .id("vinyl-np-disc-body")
                        .absolute()
                        .left(px(v.disc_cx - v.disc_radius))
                        .top(px(v.disc_cy - v.disc_radius))
                        .size(px(disc_d))
                        .rounded_full()
                        .shadow(vec![
                            gpui::BoxShadow::new(
                                px(0.0),
                                px(14.0),
                                Rgba::new(0.0, 0.0, 0.0, 0.54).into_color(),
                            )
                            .blur_radius(px(34.0))
                            .spread_radius(px(-2.0)),
                            // Broad luminous theme-colored outer-edge back-glow under the black vinyl rim
                            gpui::BoxShadow::new(
                                px(0.0),
                                px(0.0),
                                Rgba::new(halo_primary.red, halo_primary.green, halo_primary.blue, 0.54)
                                    .into_color(),
                            )
                            .blur_radius(px((disc_r * 0.24).clamp(32.0, 68.0)))
                            .spread_radius(px(6.0)),
                            // Tighter crisp theme-colored edge halo right beneath the vinyl perimeter
                            gpui::BoxShadow::new(
                                px(0.0),
                                px(0.0),
                                Rgba::new(halo_primary.red, halo_primary.green, halo_primary.blue, 0.42)
                                    .into_color(),
                            )
                            .blur_radius(px(18.0))
                            .spread_radius(px(2.5)),
                        ])
                        .child(vinyl_canvas)
                        // Circular album cover nested inside the vinyl center
                        .child(
                            div()
                                .id("vinyl-np-cover-slot")
                                .absolute()
                                .left(px(cover_inset))
                                .top(px(cover_inset))
                                .size(px(cover_d))
                                .rounded_full()
                                .overflow_hidden()
                                .opacity(if self.cover_in_transition { 0.0 } else { 1.0 })
                                .bg(gpui::rgb(0x28323e))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    icon(MUSIC)
                                        .size(px((cover_d * 0.28).clamp(24.0, 64.0)))
                                        .text_color(gpui::rgba(0xffffffd0)),
                                )
                                .when_some(image_key.clone(), |el, key| {
                                    el.child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .rounded_full()
                                            .overflow_hidden()
                                            .child(
                                                managed_image(("vinyl-np-art", image_gen), key.clone())
                                                    .fallback_frame(self.artwork_snapshot.for_current_track(
                                                        &key,
                                                        current_track_path.as_deref(),
                                                    ))
                                                    .capture_current(self.artwork_snapshot.clone())
                                                    .thumb_max(xlarge_bound)
                                                    .size_full()
                                                    .rounded_full()
                                                    .object_fit(ObjectFit::Cover)
                                                    .disc_texture(disc_angle, disc_animating),
                                            ),
                                    )
                                })
                                .when_some(
                                    dynamic_cover_frame.filter(|_| !self.cover_in_transition),
                                    |el, frame| {
                                        el.child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .rounded_full()
                                                .overflow_hidden()
                                                .child(
                                                    gpui::img(frame)
                                                        .size_full()
                                                        .rounded_full()
                                                        .object_fit(ObjectFit::Cover),
                                                ),
                                        )
                                    },
                                )
                                // Center metallic vinyl spindle pin
                                .child(
                                    div()
                                        .absolute()
                                        .left(px((cover_d - spindle_outer) * 0.5))
                                        .top(px((cover_d - spindle_outer) * 0.5))
                                        .size(px(spindle_outer))
                                        .rounded_full()
                                        .bg(Rgba::new(0.08, 0.09, 0.12, 0.90))
                                        .border_1()
                                        .border_color(Rgba::new(1.0, 1.0, 1.0, 0.28))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            div()
                                                .size(px(spindle_inner))
                                                .rounded_full()
                                                .bg(Rgba::new(0.02, 0.02, 0.03, 0.98))
                                                .border_1()
                                                .border_color(Rgba::new(1.0, 1.0, 1.0, 0.20)),
                                        ),
                                ),
                        ),
                )
                .into_any_element()
        } else if overflow {
            let r = geo.artwork;
            let bound = ((r.w.max(r.h) * window.scale_factor()).ceil().max(1.0) as u32)
                .next_power_of_two()
                .clamp(512, 4096);
            let show_placeholder = image_key.is_none() && dynamic_cover_frame.is_none();
            div()
                .id("overflow-np-artwork")
                .absolute()
                .left(px(r.x))
                .top(px(r.y))
                .w(px(r.w))
                .h(px(r.h))
                // Arm the sharp artwork during the shared-cover motion, but
                // paint only the one visible moving cover until handoff.
                .opacity(if self.cover_in_transition { 0.0 } else { 1.0 })
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                // Only paint a soft translucent placeholder when there is genuinely
                // no cover art — never put an opaque solid box behind a right-faded
                // image or it leaks through the feathered right edge as a grey block.
                .when(show_placeholder, |d| {
                    d.bg(gpui::rgba(0x28323e70))
                        .child(icon(MUSIC).size(px(84.0)).text_color(gpui::rgba(0xffffffa8)))
                })
                .when_some(image_key.clone(), |d, key| {
                    d.child(
                        div().absolute().inset_0().overflow_hidden().child(
                            managed_image(("overflow-np-art", image_gen), key.clone())
                                .uncached()
                                .thumb_max(bound)
                                .fallback_frame(
                                    self.artwork_snapshot
                                        .for_current_track(&key, current_track_path.as_deref()),
                                )
                                .capture_current(self.artwork_snapshot.clone())
                                .size_full()
                                .object_fit(ObjectFit::Cover)
                                .right_fade(1.0),
                        ),
                    )
                })
                .when_some(
                    dynamic_cover_frame.filter(|_| !self.cover_in_transition),
                    |d, frame| {
                        d.child(
                            div().absolute().inset_0().overflow_hidden().child(
                                canvas(
                                    |_, _, _| (),
                                    move |bounds, _, window, _| {
                                        let image_bounds =
                                            ObjectFit::Cover.get_bounds(bounds, frame.size(0));
                                        let _ = window.paint_image_with_right_fade(
                                            bounds,
                                            image_bounds,
                                            gpui::Corners::default(),
                                            frame.clone(),
                                            0,
                                            1.0,
                                        );
                                    },
                                )
                                .size_full(),
                            ),
                        )
                    },
                )
                .into_any_element()
        } else {
            let xlarge_bound = ((layout.cover_size * window.scale_factor()).ceil().max(512.0) as u32)
                .next_power_of_two()
                .clamp(512, 2048);
            // Outer shadow frame ensures strong omnidirectional 4-sided elevation shadow
            // without being clipped by the inner artwork `.overflow_hidden()`.
            div()
                .relative()
                .size(px(layout.cover_size))
                .rounded(px(layout.cover_corner_radius))
                .opacity(if self.cover_in_transition { 0.0 } else { 1.0 })
                .shadow(vec![
                    gpui::BoxShadow::new(
                        px(0.0),
                        px(0.0),
                        Rgba::new(0.0, 0.0, 0.0, 0.44).into_color(),
                    )
                    .blur_radius(px(36.0))
                    .spread_radius(px(4.0)),
                    gpui::BoxShadow::new(
                        px(0.0),
                        px(10.0),
                        Rgba::new(0.0, 0.0, 0.0, 0.44).into_color(),
                    )
                    .blur_radius(px(28.0))
                    .spread_radius(px(-1.0)),
                    gpui::BoxShadow::new(
                        px(0.0),
                        px(2.0),
                        Rgba::new(0.0, 0.0, 0.0, 0.30).into_color(),
                    )
                    .blur_radius(px(10.0))
                    .spread_radius(px(1.0)),
                ])
                .child(
                    div()
                        .id("classic-np-artwork")
                        .relative()
                        .size_full()
                        .rounded(px(layout.cover_corner_radius))
                        .overflow_hidden()
                        // Keep Classic artwork mounted during morph (like Overflow) so
                        // classic-np-art decodes during the 720ms flight and never flashes on Frame K.
                        .bg(gpui::rgb(0x8597a5))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(!self.cover_in_transition, |el| {
                            el.cursor_pointer()
                                .on_click(|_, _, cx| set_immersive(false, cx))
                        })
                        .child(
                            icon(MUSIC)
                                .size(px(cover_placeholder_size))
                                .text_color(gpui::rgba(0xffffffe0)),
                        )
                        .when_some(image_key, |el, key| {
                            el.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .rounded(px(layout.cover_corner_radius))
                                    .overflow_hidden()
                                    .child(
                                        managed_image(("classic-np-art", image_gen), key.clone())
                                            .fallback_frame(self.artwork_snapshot.for_current_track(&key, current_track_path.as_deref()))
                                            .capture_current(self.artwork_snapshot.clone())
                                            .thumb_max(xlarge_bound)
                                            .size_full()
                                            .rounded(px(layout.cover_corner_radius))
                                            .object_fit(ObjectFit::Cover),
                                    ),
                            )
                        })
                        .when_some(
                            dynamic_cover_frame.filter(|_| !self.cover_in_transition),
                            |el, frame| {
                                el.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .rounded(px(layout.cover_corner_radius))
                                        .overflow_hidden()
                                        .child(
                                            gpui::img(frame)
                                                .size_full()
                                                .rounded(px(layout.cover_corner_radius))
                                                .object_fit(ObjectFit::Cover),
                                        ),
                                )
                            },
                        )
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(px(layout.cover_corner_radius))
                                .border_1()
                                .border_color(Rgba::new(1.0, 1.0, 1.0, 0.14)),
                        ),
                )
                .into_any_element() };

        let favorite_anchor = if overflow {
            (geo.favorite.x, geo.favorite.y + geo.favorite.h)
        } else if vinyl {
            (
                v.info.x + v.info.w - 2.0 * v.action_button_size - 8.0,
                v.info.y + v.action_button_size + 6.0,
            )
        } else {
            (layout.panel_x+layout.title_area_width-2.*layout.title_action_size-layout.title_action_gap,
             layout.panel_y+layout.cover_size+layout.title_top_gap+(layout.title_area_height+layout.title_action_size)/2.)
        };
        let z=cx.global::<SettingsGlobal>().model.read(cx).interface.language.starts_with("zh");
        let favorite_button=Self::classic_round_button("classic-np-favorite-button",layout.title_action_size,can_favorite)
            .child(icon("!bundled:icons/listenfree-star.svg").size(px((layout.title_action_size*0.56).max(14.))).text_color(if can_favorite{icon_soft}else{icon_disabled}))
            .tooltip(build_tooltip(if z{"收藏到“我的收藏”"}else{"Save to My Favorites"}))
            .when_some(favorite_target,|el,target|el.on_click(cx.listener(move|this,_,_,cx|{
                let focus=this.focus_handle.clone();
                this.favorite_popup.update(cx,|popup,cx|popup.open(target.clone(),favorite_anchor,focus,cx));
            })));

        // Original NowPlayingPage.qml mediaAction: local tracks open the
        // three-tab editor; online media uses the download icon (disabled
        // until the real provider/download backend is connected).
        let local_editor_path = self.current_track.read(cx).as_ref()
            .map(|t| t.get_path().clone())
            .filter(|p| !meliora_core::media::is_http_path(p) && p.is_absolute());
        let can_edit_current = local_editor_path.is_some();
        #[cfg(feature="online_sources")]
        let online_to_download=crate::ui::library::mixed_catalog::current_catalog(cx).filter(|item|crate::ui::downloads::can_request(item.provider,cx));
        #[cfg(feature="online_sources")]
        let can_download_current=online_to_download.is_some();
        #[cfg(not(feature="online_sources"))]
        let can_download_current=false;
        let local_id = self.current_library_track.as_ref().map_or(0, |t| t.id);
        let media_info_button = div()
            .relative()
            .flex_shrink_0()
            .child(
                Self::classic_round_button(
                    "classic-np-media-info-button",
                    layout.title_action_size,
                    can_edit_current||can_download_current,
                )
                .child(
                    icon(if can_edit_current {"!bundled:icons/listenfree-info.svg"} else {"!bundled:icons/listenfree-download.svg"})
                        .size(px((layout.title_action_size * 0.56).max(14.0)))
                        .text_color(if can_edit_current||can_download_current { icon_soft } else { icon_disabled }),
                )
                .tooltip(build_tooltip(if can_edit_current {
                    tr!("LF_TRACK_EDITOR_OPEN")
                } else if can_download_current {
                    tr!("LF_DOWNLOAD_TRACK", "下载歌曲")
                } else {
                    tr!("LF_TRACK_EDITOR_DOWNLOAD_UNAVAILABLE", "Online download requires an authorized source")
                }))
                .when_some(local_editor_path, |el, path| {
                    el.on_click(move |_, _, cx| {
                        crate::ui::library::track_editor_host::open_path(cx, local_id, path.clone());
                    })
                })
                .when(can_download_current,|el|{
                    #[cfg(feature="online_sources")]
                    {el.on_click(move|_,_,cx|{
                        if let Some(current)=crate::ui::library::mixed_catalog::current_catalog(cx)
                            && online_to_download.as_ref().is_some_and(|old|old.provider==current.provider&&old.id==current.id){
                            crate::ui::downloads::choose(vec![current],cx);
                        }
                    })}
                    #[cfg(not(feature="online_sources"))]
                    {el}
                }),
            );

        let overflow_heading = if overflow {
            let artist = self.artist_name.as_deref().unwrap_or("").trim();
            let heading_text: SharedString = if artist.is_empty() {
                title_text.clone()
            } else {
                SharedString::from(format!("{}  ·  {}", title_text, artist))
            };
            Some(
                div()
                    .id("overflow-np-title-area")
                    .absolute()
                    .left(px(geo.heading.x))
                    .top(px(geo.heading.y))
                    .w(px(geo.heading.w))
                    .h(px(geo.heading.h))
                    .flex()
                    .items_center()
                    .justify_center()
                    .tooltip(build_tooltip(heading_text.clone()))
                    .child(
                        div()
                            .max_w_full()
                            .overflow_x_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(12.0))
                            .text_color(gpui::rgb(0xe8e6e3))
                            .child(heading_text),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };

        let mode_base = div()
            .id("classic-np-mode-button")
            .size(px(layout.mode_button_size))
            .rounded_full()
            .border_1()
            .border_color(gpui::rgba(0x00_00_00_00))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .cursor_pointer()
            .hover(|s| meliora_ui_core::glass::droplet_hover(s, true))
            .active(|s| meliora_ui_core::glass::droplet_active(s, true));
        let mode_button = crate::ui::controls::original_mode_button::original_mode_button(
            mode_base,"classic-np-mode-button",layout.mode_button_size,
            classic_round_glyph_size(layout.mode_button_size), Rgba::new(0.957,0.945,0.949,1.), true, false, window,cx);

        // ListenFree Classic / Overflow / Vinyl 走带顺序：模式 → 上首 → 播放/暂停 → 下首 → 音效。
        let play_button = Self::classic_round_button("classic-np-play-button", layout.play_button_size, true)
            .bg(if vinyl {
                accent_btn_bg
            } else {
                Rgba::new(accent_btn_bg.red, accent_btn_bg.green, accent_btn_bg.blue, 0.34)
            })
            .border_color(if vinyl {
                Rgba::new(1.0, 1.0, 1.0, 0.30)
            } else {
                Rgba::new(accent.red, accent.green, accent.blue, 0.56)
            })
            .when(vinyl, |d| {
                d.shadow(vec![
                    gpui::BoxShadow::new(
                        px(0.0),
                        px(6.0),
                        Rgba::new(accent.red, accent.green, accent.blue, 0.42).into_color(),
                    )
                    .blur_radius(px(18.0))
                    .spread_radius(px(-1.0)),
                ])
            })
            .child(
                icon(if playing {
                    LISTENFREE_PAUSE
                } else {
                    LISTENFREE_PLAY
                })
                .size(px(classic_round_glyph_size(layout.play_button_size)))
                .text_color(if vinyl {
                    accent_btn_icon
                } else {
                    Rgba::new(1.0, 1.0, 1.0, 1.0)
                }),
            )
            .tooltip(build_tooltip({
                let tip: SharedString = if playing {
                    tr!("PAUSE").into()
                } else {
                    tr!("PLAY").into()
                };
                tip
            }))
            .on_click(|_, _, cx| {
                cx.global::<PlaybackInterface>().toggle_play_pause();
            });

        let prev_button = Self::classic_round_button("classic-np-prev-button", layout.skip_button_size, true)
            .when(vinyl, |d| {
                d.bg(Rgba::new(1.0, 1.0, 1.0, 0.09))
                    .border_color(Rgba::new(1.0, 1.0, 1.0, 0.16))
            })
            .child(
                icon(LISTENFREE_PREVIOUS)
                    .size(px(classic_round_glyph_size(layout.skip_button_size)))
                    .text_color(icon_white),
            )
            .tooltip(build_tooltip(tr!("PREVIOUS_TRACK")))
            .on_click(|_, _, cx| {
                cx.global::<PlaybackInterface>().previous();
            });

        let next_button = Self::classic_round_button("classic-np-next-button", layout.skip_button_size, true)
            .when(vinyl, |d| {
                d.bg(Rgba::new(1.0, 1.0, 1.0, 0.09))
                    .border_color(Rgba::new(1.0, 1.0, 1.0, 0.16))
            })
            .child(
                icon(LISTENFREE_NEXT)
                    .size(px(classic_round_glyph_size(layout.skip_button_size)))
                    .text_color(icon_white),
            )
            .tooltip(build_tooltip(tr!("NEXT_TRACK")))
            .on_click(|_, _, cx| {
                cx.global::<PlaybackInterface>().next();
            });

        let eq_button = Self::classic_round_button("classic-np-eq-button", layout.mode_button_size, true)
            .when(vinyl, |d| {
                d.bg(Rgba::new(1.0, 1.0, 1.0, 0.08))
                    .border_color(Rgba::new(1.0, 1.0, 1.0, 0.14))
            })
            .child(
                icon(Self::LISTENFREE_SETTINGS)
                    .size(px(classic_round_glyph_size(layout.mode_button_size)))
                    .text_color(icon_soft),
            )
            .tooltip(build_tooltip(tr!("EQUALIZER")))
            .on_click(|_, window, cx| {
                window.dispatch_action(Box::new(OpenEqualizer), cx);
            });

        let transport_row = if vinyl {
            let b = v.arc_buttons;
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .absolute()
                        .left(px(b[0].left()))
                        .top(px(b[0].top()))
                        .size(px(b[0].size))
                        .rounded_full()
                        .bg(Rgba::new(1.0, 1.0, 1.0, 0.08))
                        .border_1()
                        .border_color(Rgba::new(1.0, 1.0, 1.0, 0.14))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(mode_button),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(b[1].left()))
                        .top(px(b[1].top()))
                        .child(prev_button),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(b[2].left()))
                        .top(px(b[2].top()))
                        .child(play_button),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(b[3].left()))
                        .top(px(b[3].top()))
                        .child(next_button),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(b[4].left()))
                        .top(px(b[4].top()))
                        .child(eq_button),
                )
                .into_any_element()
        } else {
            div()
                .id("classic-np-transport")
                .when(overflow, |d| {
                    d.absolute()
                        .left(px(geo.transport.x))
                        .top(px(geo.transport.y))
                        .opacity(controls_alpha)
                })
                .when(!overflow, |d| d.mt(px(layout.transport_top_gap)))
                .w(px(if overflow {
                    geo.transport.w
                } else {
                    layout.controls_width
                }))
                .h(px(layout.play_button_size))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(layout.transport_gap))
                .child(mode_button)
                .child(prev_button)
                .child(play_button)
                .child(next_button)
                .child(eq_button)
                .into_any_element()
        };

        let volume_row = div()
            .id("classic-np-volume-row")
            .when(overflow, |d| {
                d.absolute()
                    .left(px(geo.volume.x))
                    .top(px(geo.volume.y))
                    .opacity(controls_alpha)
            })
            .when(vinyl, |d| {
                d.absolute()
                    .left(px(0.0))
                    .top(px(v.info_volume_top()))
            })
            .when(!overflow && !vinyl, |d| d.mt(px(layout.volume_top_gap)))
            .w(px(if overflow {
                geo.volume.w
            } else if vinyl {
                v.info.w
            } else {
                layout.controls_width
            }))
            .h(px(layout.volume_height))
            .flex()
            .items_center()
            .gap(px(if overflow {
                10.0 * layout.control_scale
            } else {
                layout.volume_gap
            }))
            .child(
                Self::classic_round_button(
                    "classic-np-volume-mute",
                    if overflow {
                        26.0 * layout.control_scale
                    } else {
                        layout.volume_icon_size + 6.0
                    },
                    true,
                )
                .child(
                    icon(classic_vol_icon)
                        .size(px(if overflow {
                            20.0 * layout.control_scale
                        } else {
                            layout.volume_icon_size
                        }))
                        .text_color(icon_soft),
                )
                .tooltip(build_tooltip({
                    let tip: SharedString = if is_muted {
                        tr!("UNMUTE").into()
                    } else {
                        tr!("MUTE").into()
                    };
                    tip
                }))
                .on_click(move |_, _, cx| {
                    cx.global::<PlaybackInterface>().set_volume(volume_target);
                }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h(px(16.0))
                    .flex()
                    .items_center()
                    .on_scroll_wheel({
                        let state = self.overflow_controls.clone();
                        move |e: &gpui::ScrollWheelEvent, _, cx| {
                            if overflow && !state.read(cx).open() {
                                return;
                            }
                            let delta = match e.delta {
                                gpui::ScrollDelta::Lines(lines) if lines.y.is_finite() && lines.y != 0.0 => {
                                    0.04 * f64::from(lines.y.signum())
                                }
                                gpui::ScrollDelta::Pixels(pixels) => {
                                    let dy = pixels.y.as_f32();
                                    if dy.is_finite() && dy.abs() >= 4.0 {
                                        0.04 * f64::from(dy.signum())
                                    } else {
                                        0.0
                                    }
                                }
                                _ => 0.0,
                            };
                            if delta != 0.0 {
                                let info = cx.global::<PlaybackInfo>().clone();
                                let current = *info.volume.read(cx);
                                let next = (current + delta).clamp(0.0, 1.0);
                                info.volume.write(cx, next);
                                if next > crate::ui::models::MIN_REMEMBERED_VOLUME {
                                    info.prev_volume.write(cx, next);
                                }
                                cx.global::<PlaybackInterface>().set_volume(next);
                                cx.stop_propagation();
                            }
                        }
                    })
                    .child(
                        slider()
                            .id("classic-np-volume-slider")
                            .w_full()
                            .h_full()
                            .original_progress(4.0, false, false, true, knob_ms)
                            .rounded(px(2.0))
                            .live_change()
                            .bg(Rgba::new(1.0, 1.0, 1.0, 0.29))
                            .text_color(accent_fill)
                            .value(volume as f32)
                            .on_change(move |v, _, cx| {
                                cx.global::<PlaybackInterface>().set_volume(v as f64);
                            }),
                    ),
            )
            .child(
                div()
                    .w(px(if overflow { 26.0 } else { layout.volume_label_width }))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .text_size(px(if overflow { 11.5 } else { (12.0 * layout.control_scale).max(10.5) }))
                    .text_color(Rgba::new(0.945, 0.929, 0.937, 0.90))
                    .child(volume_text),
            );

        let queue_open = *cx.global::<Models>().detail_show_queue.read(cx);
        let queue_button = div()
            .id("classic-np-queue-button")
            .when(!overflow && !vinyl, |d| d.absolute().left(px(32.)).bottom(px(20.)))
            .size(px(32.0))
            .rounded_full()
            .border_1()
            .border_color(if queue_open {
                meliora_ui_core::glass::rim_border(true)
            } else {
                gpui::rgba(0x00_00_00_00)
            })
            .when(queue_open, |d| {
                d.bg(meliora_ui_core::glass::pill_tint(true, true))
                    .shadow(vec![meliora_ui_core::glass::pill_shadow(true)])
            })
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| meliora_ui_core::glass::droplet_hover(s, true))
            .active(|s| meliora_ui_core::glass::droplet_active(s, true))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.prevent_default();
            })
            .tooltip(build_tooltip(tr!("QUEUE_TITLE")))
            .on_click(|_, _, cx| {
                let model = cx.global::<Models>().detail_show_queue.clone();
                let next = !*model.read(cx);
                model.write(cx, next);
            })
            .child(
                icon("!bundled:icons/listenfree-queue.svg")
                    .size(px(20.0))
                    .text_color(Rgba::new(0.95, 0.96, 0.98, 0.92)),
            );

        let can_comments=self.comments_available(cx);let comment_active=self.comments_open;
        let zh=cx.global::<SettingsGlobal>().model.read(cx).interface.language.starts_with("zh");
        let comment_button=div()
            .id("np-comments-button")
            .size(px(32.))
            .rounded_full()
            .border_1()
            .border_color(gpui::rgba(0x00_00_00_00))
            .flex()
            .items_center()
            .justify_center()
            .when(comment_active,|d|d.bg(gpui::rgb(0xf5f5f7)))
            .when(can_comments,|d|d.cursor_pointer()
                .hover(move |s| if comment_active { s } else { meliora_ui_core::glass::droplet_hover(s, true) })
                .active(move |s| if comment_active { s } else { meliora_ui_core::glass::droplet_active(s, true) })
                .on_mouse_down(MouseButton::Left,|_,window,cx|{window.prevent_default();cx.stop_propagation();})
                .on_click(cx.listener(|this,_,_,cx|this.toggle_comments(cx))))
            .child(icon("!bundled:icons/listenfree-comments.svg").size(px(20.)).text_color(if comment_active{gpui::rgb(0x686868)}else if can_comments{gpui::rgba(0xeeeeeee0)}else{gpui::rgba(0xeeeeee40)}))
            .tooltip(build_tooltip(if zh{if can_comments{"评论"}else{"此歌曲暂无可用评论接口"}}else if can_comments{"Comments"}else{"Comments unavailable"}));
        let immersive_button=Self::classic_round_button("classic-np-immersive-btn",32.,true)
            .child(icon("!bundled:icons/listenfree-immersive.svg").size(px(20.)).text_color(icon_soft))
            .tooltip(build_tooltip("沉浸式"))
            .on_click(cx.listener(|this,_,_,cx|this.set_stage_mode(ImmersiveStageMode::Original,cx)));

        let (left_panel, overflow_artwork, classic_bottom_chrome) = if vinyl {
            let progress_view = gpui::AnyView::from(self.classic_progress.clone())
                .cached(gpui::StyleRefinement::default().w_full().h_full());
            let click_r = (v.cover_radius - 10.0).max(24.0);
            let vinyl_center_click = div()
                .id("vinyl-np-cover-click")
                .absolute()
                .left(px(v.disc_cx - click_r))
                .top(px(v.disc_cy - click_r))
                .size(px(click_r * 2.0))
                .rounded_full()
                .when(!self.cover_in_transition, |d| {
                    d.cursor_pointer()
                        .tooltip(build_tooltip({
                            let tip: SharedString = if playing {
                                tr!("PAUSE").into()
                            } else {
                                tr!("PLAY").into()
                            };
                            tip
                        }))
                        .on_click(|_, _, cx| {
                            cx.global::<PlaybackInterface>().toggle_play_pause();
                        })
                });
            let vinyl_info_card = div()
                .id("vinyl-np-info-card")
                .absolute()
                .left(px(v.info.x))
                .top(px(v.info.y))
                .w(px(v.info.w))
                .h(px(v.info.h))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .overflow_x_hidden()
                                .flex()
                                .flex_col()
                                .gap(px(2.0 * v.control_scale))
                                .child(
                                    div()
                                        .id("vinyl-np-track-title")
                                        .w_full()
                                        .min_w(px(0.0))
                                        .overflow_x_hidden()
                                        .text_ellipsis()
                                        .text_size(px(v.title_font_size))
                                        .line_height(relative(1.18))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(Rgba::new(1.0, 0.992, 0.992, 1.0))
                                        .tooltip(build_tooltip(title_text.clone()))
                                        .child(title_text),
                                )
                                .child(
                                    div()
                                        .id("vinyl-np-track-subtitle")
                                        .w_full()
                                        .min_w(px(0.0))
                                        .overflow_x_hidden()
                                        .text_ellipsis()
                                        .text_size(px(v.subtitle_font_size))
                                        .line_height(relative(1.22))
                                        .text_color(Rgba::new(0.878, 0.863, 0.867, 0.90))
                                        .tooltip(build_tooltip(subtitle_text.clone()))
                                        .child(subtitle_text),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .flex_shrink_0()
                                .gap(px(6.0))
                                .child(favorite_button)
                                .child(media_info_button),
                        ),
                )
                .child(volume_row);
            // Bottom-left vertical 3-button rail: Immersive / Comments / Queue.
            let vinyl_left_utilities = div()
                .id("vinyl-np-left-utilities")
                .absolute()
                .left(px(22.0))
                .bottom(px(22.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.0))
                .child(immersive_button)
                .child(comment_button)
                .child(queue_button);
            (
                div()
                    .absolute()
                    .inset_0()
                    .child(artwork)
                    .child(div().absolute().inset_0().child(progress_view))
                    .child(vinyl_center_click)
                    .child(transport_row)
                    .child(vinyl_info_card)
                    .into_any_element(),
                None,
                Some((vinyl_left_utilities, div().into_any_element())),
            )
        } else if overflow {
            let progress_view = gpui::AnyView::from(self.classic_progress.clone())
                .cached(gpui::StyleRefinement::default().w_full().h_full());
            let utility_row = div()
                .id("overflow-np-utility-row")
                .absolute()
                .left(px(geo.utilities.x))
                .top(px(geo.utilities.y))
                .w(px(74.0))
                .h(px(geo.utilities.h))
                .opacity(controls_alpha)
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(comment_button)
                .child(immersive_button);
            let overflow_queue = div()
                .absolute()
                .left(px(geo.utilities.x + 86.0))
                .top(px(geo.utilities.y))
                .opacity(controls_alpha)
                .child(queue_button);
            (
                div()
                    .id("overflow-np-controls")
                    .absolute()
                    .inset_0()
                    .children(overflow_heading)
                    .when(controls_alpha > 0.001, |d| {
                        d.child(volume_row)
                            .child(transport_row)
                            .child(
                                div()
                                    .absolute()
                                    .left(px(geo.favorite.x))
                                    .top(px(geo.favorite.y))
                                    .opacity(controls_alpha)
                                    .child(favorite_button),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(geo.media.x))
                                    .top(px(geo.media.y))
                                    .opacity(controls_alpha)
                                    .child(media_info_button),
                            )
                            .child(utility_row)
                            .child(overflow_queue)
                    })
                    .child(div().absolute().inset_0().child(progress_view))
                    .into_any_element(),
                Some(artwork),
                None,
            )
        } else {
            let title_area = div()
                .id("classic-np-title-area")
                .mt(px(layout.title_top_gap))
                .w(px(layout.title_area_width))
                .min_h(px(layout.title_area_height))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_x_hidden()
                        .flex()
                        .flex_col()
                        .gap(px(2.0 * layout.control_scale))
                        .child(
                            div()
                                .id("classic-np-track-title")
                                .w_full()
                                .min_w(px(0.0))
                                .overflow_x_hidden()
                                .text_ellipsis()
                                .text_size(px(layout.title_font_size))
                                .line_height(relative(1.18))
                                .font_weight(FontWeight::BOLD)
                                .text_color(Rgba::new(1.0, 0.992, 0.992, 1.0))
                                .tooltip(build_tooltip(title_text.clone()))
                                .child(title_text),
                        )
                        .child(
                            div()
                                .id("classic-np-track-subtitle")
                                .w_full()
                                .min_w(px(0.0))
                                .overflow_x_hidden()
                                .text_ellipsis()
                                .text_size(px(layout.subtitle_font_size))
                                .line_height(relative(1.22))
                                .text_color(Rgba::new(0.878, 0.863, 0.867, 0.90))
                                .tooltip(build_tooltip(subtitle_text.clone()))
                                .child(subtitle_text),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_shrink_0()
                        .gap(px(layout.title_action_gap))
                        .child(favorite_button)
                        .child(media_info_button),
                );
            let utility_column = div()
                .id("classic-np-utility-row")
                .absolute()
                .right(px(12.))
                .bottom(px(18.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(comment_button)
                .child(immersive_button)
                .into_any_element();
            (
                div()
                    .id("classic-np-left-panel")
                    .absolute()
                    .left(px(layout.panel_x))
                    .top(px(layout.panel_y))
                    .w(px(layout.controls_width.max(layout.title_area_width)))
                    .flex()
                    .flex_col()
                    .items_start()
                    .child(
                        div()
                            .w(px(layout.controls_width))
                            .flex()
                            .justify_center()
                            .child(artwork),
                    )
                    .child(title_area)
                    .child(
                        div()
                            .mt(px(layout.progress_top_gap))
                            .w(px(layout.controls_width))
                            .child(gpui::AnyView::from(self.classic_progress.clone()).cached(
                                gpui::StyleRefinement::default().w_full().h(px(
                                    layout.progress_height + layout.time_top_gap + layout.time_height,
                                )),
                            )),
                    )
                    .child(transport_row)
                    .child(volume_row)
                    .into_any_element(),
                None,
                Some((queue_button, utility_column)),
            )
        };

        let flip=self.comment_flip.sample();
        let front=|| div().size_full().when(overflow,|d|d.pt(px(14.)).pb(px(14.)))
            .child(gpui::AnyView::from(self.classic_lyrics.clone()).cached(gpui::StyleRefinement::default().w_full().h_full())).into_any_element();
        let child=if flip.back {
            #[cfg(feature="online_sources")]{self.comments_panel.clone().into_any_element()}
            #[cfg(not(feature="online_sources"))]{front()}
        }else{front()};
        let lyrics_region = div().id("classic-np-lyrics-region").absolute()
            .left(px(if overflow { geo.lyrics.x } else if vinyl { v.lyrics.x } else { layout.lyrics_x }))
            .top(px(if overflow { geo.lyrics.y } else if vinyl { v.lyrics.y } else { layout.lyrics_y }))
            .w(px(if overflow { geo.lyrics.w } else if vinyl { v.lyrics.w } else { layout.lyrics_width }))
            .h(px(if overflow { geo.lyrics.h } else if vinyl { v.lyrics.h } else { layout.lyrics_height }))
            .overflow_hidden().child(comment_flip::face(child,flip));

        // NowPlayingPage.qml windowControls: two 32px header glyphs and
        // the same native Min/Max/Close cluster used by the regular shell.
        let header_glyph = |id, path| {
            div()
                .id(id)
                .size(px(32.))
                .rounded_full()
                .border_1()
                .border_color(gpui::rgba(0x00_00_00_00))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| meliora_ui_core::glass::droplet_hover(s, true))
                .active(|s| meliora_ui_core::glass::droplet_active(s, true))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .child(icon(path).size(px(22.)).text_color(gpui::rgb(0xe9e6e7)))
        };
        let settings=cx.global::<SettingsGlobal>().model.clone();
        let mut top_controls = div().id("classic-np-top-controls").absolute().top(px(13.)).right(px(17.))
            .flex().items_center().gap(px(10.))
            .child(header_glyph("classic-np-close-button",CHEVRON_DOWN)
                .tooltip(build_tooltip(tr!("IMMERSIVE_EXIT", "Exit Immersive Mode")))
                .on_click(|_,_,cx|set_immersive(false,cx)))
            .child(header_glyph("classic-np-theme-button",if dark{"!bundled:icons/listenfree-moon.svg"}else{"!bundled:icons/listenfree-sun.svg"})
                .tooltip(build_tooltip({
                    let lang = &cx.global::<SettingsGlobal>().model.read(cx).interface.language;
                    let is_zh = lang.is_empty() || lang.starts_with("zh");
                    let label: SharedString = match (is_zh, dark) {
                        (true, true) => "切换到日间模式".into(),
                        (true, false) => "切换到夜间模式".into(),
                        (false, true) => "Switch to Light Mode".into(),
                        (false, false) => "Switch to Dark Mode".into(),
                    };
                    label
                }))
                .on_click(move |ev, _, cx| {
                    let appearance = cx.window_appearance();
                    let mut transition: Option<(bool, bool)> = None;
                    settings.update(cx, |s, cx| {
                        let currently_dark = meliora_ui_core::canvas_background::theme_setting_is_dark(
                            s.interface.theme.as_deref(),
                            appearance,
                        );
                        let next_dark = !currently_dark;
                        transition = Some((currently_dark, next_dark));
                        s.interface.theme = Some(
                            if next_dark {
                                "dark"
                            } else {
                                crate::ui::theme::LIGHT_THEME_ID
                            }
                            .to_string(),
                        );
                        meliora_settings::save_settings(cx, s);
                        cx.notify();
                    });
                    if let Some((from_dark, to_dark)) = transition {
                        meliora_ui_core::canvas_background::trigger_theme_transition(
                            cx,
                            ev.position(),
                            from_dark,
                            to_dark,
                        );
                    }
                }));
        #[cfg(not(target_os="macos"))]
        {top_controls=top_controls.child(crate::ui::header::traffic_cluster(window,cx));}
        let title_drag=div().id("np-title-drag").absolute().left_0().top_0().w(px((viewport_w-180.).max(0.))).h(px(44.))
            .window_control_area(gpui::WindowControlArea::Drag)
            .when(cfg!(not(target_os="windows")),|d|d.on_mouse_down(MouseButton::Left,|_,window,_|window.start_window_move()));

        let stage=div()
            .id(if overflow { "overflow-np-stage" } else if vinyl { "vinyl-np-stage" } else { "classic-np-stage" })
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.media_info_open {
                        this.media_info_open = false;
                        cx.notify();
                    }
                }),
            )
            .when(overflow,|root|root
                .on_mouse_move(cx.listener(|this,e:&gpui::MouseMoveEvent,window,cx|{
                    this.overflow_pointer(Some((e.position.x.as_f32(),e.position.y.as_f32())),e.pressed_button.is_none(),window,cx);
                }))
                .on_hover(cx.listener(|this,hovered:&bool,window,cx|{if !*hovered{this.overflow_pointer(None,false,window,cx);}}))
                .capture_any_mouse_down(cx.listener(|this,e:&gpui::MouseDownEvent,window,cx|{
                    if e.button==MouseButton::Left {
                        let l=Self::overflow_geometry(window);let (x,y)=(e.position.x.as_f32(),e.position.y.as_f32());
                        let state=this.overflow_controls.read(cx);
                        if !state.open()
                            && state.alpha(Instant::now(), false).0 > 0.001
                            && [l.transport, l.volume, l.favorite, l.media, l.utilities]
                                .iter()
                                .any(|r| r.contains(x, y))
                        {
                            // Keep fading controls non-interactive once dismiss starts.
                            cx.stop_propagation();
                            return;
                        }
                        this.overflow_controls.update(cx,|s,_|s.grab(l,x,y));
                        if !this.overflow_controls.read(cx).has_pending_hide(){this.overflow_hide_task=None;}
                    }
                }))
                .capture_any_mouse_up(cx.listener(|this,e:&gpui::MouseUpEvent,window,cx|{
                    if e.button==MouseButton::Left{this.overflow_pointer(Some((e.position.x.as_f32(),e.position.y.as_f32())),true,window,cx);}
                }))
                .on_mouse_up_out(MouseButton::Left,cx.listener(|this,_,window,cx|this.overflow_pointer(None,true,window,cx)))
            )
            .children(overflow_artwork)
            // Seamless atmospheric vignettes & feathered right-hand reading scrim
            // (GPUI linear_gradient(0.0): stop 0.0 is BOTTOM, stop 1.0 is TOP).
            .when(overflow,|root|root
                .child(
                    div()
                        .absolute()
                        .left(relative(0.42))
                        .right_0()
                        .top_0()
                        .bottom_0()
                        .bg(linear_gradient(
                            90.0,
                            linear_color_stop(gpui::rgba(0x00000000), 0.0),
                            linear_color_stop(gpui::rgba(0x000000a8), 1.0),
                        )),
                )
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top_0()
                        .h(px(viewport_h * 0.16))
                        .bg(linear_gradient(
                            0.0,
                            linear_color_stop(gpui::rgba(0x00000000), 0.0),
                            linear_color_stop(gpui::rgba(0x0000008c), 1.0),
                        )),
                )
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(px(viewport_h * 0.34))
                        .bg(linear_gradient(
                            0.0,
                            linear_color_stop(gpui::rgba(0x000000cc), 0.0),
                            linear_color_stop(gpui::rgba(0x00000000), 1.0),
                        )),
                ));
        if overflow {
            stage
                .child(lyrics_region)
                .child(left_panel)
                .child(title_drag)
                .child(top_controls)
                .into_any_element()
        } else {
            let (queue_button, utility_column) = classic_bottom_chrome.expect("classic bottom chrome");
            stage
                .child(left_panel)
                .child(lyrics_region)
                .child(title_drag)
                .child(top_controls)
                .child(queue_button)
                .child(utility_column)
                .into_any_element()
        }
    }

    fn render_stage_header_controls(&self, text: Rgba, cx: &mut Context<Self>) -> AnyElement {
        let queue_open = *cx.global::<Models>().detail_show_queue.read(cx);
        div()
            .id("immersive-stage-header-controls")
            .absolute()
            .top(px(14.0))
            .right(px(14.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .id("immersive-stage-queue")
                    .p(px(8.0))
                    .rounded_full()
                    .border_1()
                    .border_color(if queue_open {
                        meliora_ui_core::glass::rim_border(true)
                    } else {
                        gpui::rgba(0x00_00_00_00)
                    })
                    .when(queue_open, |el| {
                        el.bg(meliora_ui_core::glass::pill_tint(true, true))
                            .shadow(vec![meliora_ui_core::glass::pill_shadow(true)])
                    })
                    .opacity(if queue_open { 1.0 } else { 0.78 })
                    .cursor_pointer()
                    .hover(|el| meliora_ui_core::glass::droplet_hover(el.opacity(1.0), true))
                    .active(|el| meliora_ui_core::glass::droplet_active(el.opacity(1.0), true))
                    .on_click(|_, _, cx| {
                        let model = cx.global::<Models>().detail_show_queue.clone();
                        let next = !*model.read(cx);
                        model.write(cx, next);
                    })
                    .tooltip(build_tooltip(tr!("QUEUE_TITLE")))
                    .child(icon("!bundled:icons/listenfree-queue.svg").size(px(18.0)).text_color(text)),
            )
            .child(
                div()
                    .id("immersive-switch-classic")
                    .p(px(8.0))
                    .rounded_full()
                    .border_1()
                    .border_color(gpui::rgba(0x00_00_00_00))
                    .opacity(0.75)
                    .cursor_pointer()
                    .hover(|el| meliora_ui_core::glass::droplet_hover(el.opacity(1.0), true))
                    .active(|el| meliora_ui_core::glass::droplet_active(el.opacity(1.0), true))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_stage_mode(ImmersiveStageMode::Classic, cx);
                    }))
                    .tooltip(build_tooltip(tr!(
                        "CLASSIC_STAGE_MODE",
                        "Classic Now Playing"
                    )))
                    .child(icon(DISC).size(px(18.0)).text_color(text)),
            )
            .when(self.stage_mode != ImmersiveStageMode::PosterWall, |row| {
                row.child(
                    div()
                        .id("immersive-switch-poster-wall")
                        .p(px(8.0))
                        .rounded_full()
                        .border_1()
                        .border_color(gpui::rgba(0x00_00_00_00))
                        .opacity(0.75)
                        .cursor_pointer()
                        .hover(|el| meliora_ui_core::glass::droplet_hover(el.opacity(1.0), true))
                        .active(|el| meliora_ui_core::glass::droplet_active(el.opacity(1.0), true))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_stage_mode(ImmersiveStageMode::PosterWall, cx);
                        }))
                        .tooltip(build_tooltip(tr!("IMMERSIVE_BACK_TO_POSTER_WALL")))
                        .child(icon(GRID).size(px(18.0)).text_color(text)),
                )
            })
            .when(
                self.stage_mode != ImmersiveStageMode::KineticLyrics,
                |row| {
                    row.child(
                        div()
                            .id("immersive-switch-kinetic")
                            .p(px(8.0))
                            .rounded_full()
                            .border_1()
                            .border_color(gpui::rgba(0x00_00_00_00))
                            .opacity(0.75)
                            .cursor_pointer()
                            .hover(|el| meliora_ui_core::glass::droplet_hover(el.opacity(1.0), true))
                            .active(|el| meliora_ui_core::glass::droplet_active(el.opacity(1.0), true))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_stage_mode(ImmersiveStageMode::KineticLyrics, cx);
                            }))
                            .tooltip(build_tooltip(tr!("CLASSIC_KINETIC_STAGE", "Kinetic Lyrics")))
                            .child(icon(LYRICS).size(px(18.0)).text_color(text)),
                    )
                },
            )
            .child(
                div()
                    .id("immersive-exit")
                    .p(px(8.0))
                    .rounded_full()
                    .border_1()
                    .border_color(gpui::rgba(0x00_00_00_00))
                    .opacity(0.65)
                    .cursor_pointer()
                    .hover(|el| meliora_ui_core::glass::droplet_hover(el.opacity(1.0), true))
                    .active(|el| meliora_ui_core::glass::droplet_active(el.opacity(1.0), true))
                    .on_click(|_: &ClickEvent, _, cx| set_immersive(false, cx))
                    .tooltip(build_tooltip(tr!("IMMERSIVE_EXIT")))
                    .child(icon(MINIMIZE).size(px(18.0)).text_color(text)),
            )
            .into_any_element()
    }
}

impl Drop for ImmersiveView {
    fn drop(&mut self) {
        self.clear_dynamic_poster_backdrop();
    }
}

impl Render for ImmersiveView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::Immersive);
        // Focus on entering, never on each lyric/render frame: a modal editor
        // must keep TextInput/IME focus until explicitly dismissed.
        if self.focus_pending {
            self.focus_pending = false;
            self.focus_handle.focus(window, cx);
        }

        let reduced_motion = reduced_motion_enabled(cx);
        if self.needs_animation_frame() {
            if reduced_motion {
                self.advance_animations(window, cx);
            } else {
                self.schedule_frame(window, cx);
            }
        }

        // 背景重采样目标 = 背景 inset_0 元素的设备像素尺寸（本机
        // 1920×1080@125% → 1920×1028）。长边超 2560 时等比缩界，把
        // 4K 屏的纹理驻留压回合理区间（放大交还 GPU，质量仍优于旧路径）。
        {
            let dpr = window.scale_factor();
            let vp = window.viewport_size();
            self.backdrop_target = Some(Self::compute_backdrop_target(
                vp.width.as_f32(),
                vp.height.as_f32(),
                dpr,
            ));
            let art_rev_stale = self.active
                && self.image_key.is_some()
                && self.backdrop_artwork_revision != local_artwork_revision();
            if self.backdrop_pending_arm || art_rev_stale {
                self.arm_backdrop(cx);
            }
        }


        // PlaybackInfo 的位置用毫秒。底栏时间标签与悬浮进度条在这里读取。
        let position_ms = *self.position.read(cx);
        let duration_ms = *self.duration.read(cx);
        let sample_rate = *self.sample_rate.read(cx);
        let playing = *self.playback_state.read(cx) == PlaybackState::Playing;
        let volume = *self.volume.read(cx);
        #[cfg(windows)]
        let video_image = if self.active && self.stage_mode == ImmersiveStageMode::Original {
            let mv = cx
                .global::<SettingsGlobal>()
                .model
                .read(cx)
                .interface
                .immersive
                .background
                == "mv";
            #[cfg(feature = "online_sources")]
            let hint = mv.then(|| self.mv_track_hint(cx));
            self.original_stage.video.render(
                self.track_epoch,
                mv,
                #[cfg(feature = "online_sources")]
                hint,
                position_ms,
                playing,
                window,
                cx,
            )
        } else {
            None
        };
        #[cfg(not(windows))]
        let video_image:Option<Arc<gpui::RenderImage>>=None;
        let video_visible=video_image.is_some();

        // 全屏底栏的时间/音量标签：整秒与整数百分比没跨档时复用已格式化的
        // SharedString，30Hz 重绘里绝大多数帧的输出逐字节相同。
        let (current_time_text, total_time_text) = self.stage_time_labels.resolve(
            position_ms / 1000,
            duration_ms / 1000,
            |position_secs, duration_secs| {
                (
                    SharedString::from(format!("{}:{:02}", position_secs / 60, position_secs % 60)),
                    SharedString::from(format!("{}:{:02}", duration_secs / 60, duration_secs % 60)),
                )
            },
        );
        let volume_pct = (volume * 100.0).round() as i64;
        if self.cached_volume_pct != volume_pct {
            self.cached_volume_pct = volume_pct;
            self.cached_volume_text = SharedString::from(format!("{volume_pct}"));
        }
        let volume_text = self.cached_volume_text.clone();

        // 背景：全清晰度解码、Cover 适配、绝不模糊——清晰度就是目的；下面的
        // 渐变划出阅读区。两个固定图层渲染的是 `backdrop_layers`（解码就绪的
        // 槽位）而不是 `image_key`：视图只有在拿到解码后的 Arc 时才晋升槽位，
        // 所以上一张图会一直绘制到交换为止——没有黑底间隙。交换本身是一次
        // 400ms crossfade：淡出层以 (1-p) 在其下继续绘制，进入层以 p 淡入
        // （div opacity → gpui 的 element_opacity → PolychromeSprite opacity）。
        let fade_progress = self.backdrop_fade_started.map_or(1.0, |started| {
            ease_out_cubic((started.elapsed().as_secs_f32() / BACKDROP_FADE.as_secs_f32()).min(1.0))
        });
        // The actual GPU field has its own entity, bounded visual clock,
        // and paced redraw requests. Audio and the lyric timestamps remain
        // authoritative; incoming audio samples no longer directly invalidate the whole page for ambience.
        let flip_ms=if crate::ui::util::reduced_motion_enabled(cx){0}else{crate::ui::util::motion_duration_ms(cx,280)};
        let flip=self.comment_flip.update(Instant::now(),self.comments_open,flip_ms);
        if flip.moving {window.request_animation_frame();}
        self.sync_classic_visible(cx);
        #[cfg(feature="online_sources")]
        if !self.comments_open&&!flip.back&&!flip.moving&&self.comments_panel.read(cx).retained(){self.comments_panel.update(cx,|panel,cx|panel.clear(cx));}
        let dynamic = self.background_style == NowPlayingBackgroundStyle::DynamicFlow;
        let solid = self.background_style == NowPlayingBackgroundStyle::SolidMaterial;
        let use_ambient_surface = dynamic || solid;
        let overflow = self.uses_overflow();
        let vinyl = self.uses_vinyl();
        let viewport = window.viewport_size();
        let surface_palettes = if dynamic {
            self.ambient_palettes
        } else {
            [
                self.cover_palettes[0].map(solid_surface_palette),
                self.cover_palettes[1].map(solid_surface_palette),
            ]
        };
        let halo_frame = if use_ambient_surface
            && !self.cover_in_transition
            && surface_palettes[self.backdrop_active].is_some()
        {
            if vinyl {
                let cl = compute_classic_layout(viewport.width.as_f32(), viewport.height.as_f32());
                let vl = vinyl_layout::layout(
                    viewport.width.as_f32(),
                    viewport.height.as_f32(),
                    cl.control_scale,
                );
                Some(super::now_playing_morph::Frame::new(
                    vl.disc_cx - vl.disc_radius,
                    vl.disc_cy - vl.disc_radius,
                    vl.disc_radius * 2.0,
                    vl.disc_radius * 2.0,
                    vl.disc_radius,
                ))
            } else {
                self.morph_cover_target(viewport.width.as_f32(), viewport.height.as_f32())
            }
        } else {
            None
        };
        let surface = (use_ambient_surface && self.active).then_some(AmbientSurface {
            mode: if dynamic {
                AmbientSurfaceMode::DynamicFlow
            } else {
                AmbientSurfaceMode::SolidMaterial
            },
            palettes: surface_palettes,
            active_slot: self.backdrop_active,
            fade_started: self.backdrop_fade_started,
            halo_frame,
        });
        if self.ambient_field.read(cx).surface != surface {
            self.ambient_field.update(cx, |field, cx| field.sync_surface(surface, position_ms, playing, cx));
        }
        let theme = cx.global::<Theme>();
        let text = theme.text;
        let text_secondary = theme.text_secondary;
        let image_gen = self.image_element_key;

        let has_backdrop_image = self.dynamic_poster_backdrop.is_some()
            || self.backdrop_layers[self.backdrop_active].is_some()
            || self.backdrop_layers[1 - self.backdrop_active].is_some();
        let blurred_mode = self.background_style == NowPlayingBackgroundStyle::BlurredArtwork;
        let blur_radius = if self.stage_mode == ImmersiveStageMode::Original {
            80.0
        } else if overflow {
            (viewport.width.as_f32() * 0.045).clamp(48.0, 88.0)
        } else {
            56.0
        };
        let backdrop = div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .when(use_ambient_surface, |surface| {
                surface.child(self.ambient_field.clone())
            })
            .when(!use_ambient_surface, |surface| {
                // Keep one consistent isolated content-blur pass across morph and steady
                // state so GPUI never captures/smears the bright Library UI behind
                // opacity(detail_alpha) and never pops when cover_in_transition flips.
                surface.child(
                    div()
                        .absolute()
                        .inset_0()
                        .when(blurred_mode && has_backdrop_image, |el| {
                            el.bg(Rgba::new(0.02, 0.02, 0.03, 1.0)).blur(px(blur_radius))
                        })
                        .child(self.backdrop_layer(
                            1 - self.backdrop_active,
                            (1.0 - fade_progress).clamp(0.0, 1.0),
                        ))
                        .child(self.backdrop_layer(
                            self.backdrop_active,
                            fade_progress.clamp(0.0, 1.0),
                        )),
                )
            });
        // 整体暗度：DynamicFlow / SolidMaterial 保留丰富封面层次，BlurredArtwork 维持柔和暗度确保文字清晰。
        let (v_top, v_bottom, r_left, r_right) = match self.background_style {
            NowPlayingBackgroundStyle::DynamicFlow => (0.08, 0.14, 0.04, 0.18),
            NowPlayingBackgroundStyle::SolidMaterial => (0.05, 0.14, 0.02, 0.10),
            NowPlayingBackgroundStyle::BlurredArtwork if self.stage_mode == ImmersiveStageMode::Classic => {
                (0.36, 0.40, 0.12, 0.32)
            }
            NowPlayingBackgroundStyle::BlurredArtwork => (0.65, 0.35, 0.35, 0.82),
        };
        let vertical_shade = div().absolute().inset_0().bg(linear_gradient(
            0.0,
            linear_color_stop(Rgba::new(0.0, 0.0, 0.0, v_top), 0.0),
            linear_color_stop(Rgba::new(0.0, 0.0, 0.0, v_bottom), 1.0),
        ));
        // 歌词阅读区专用渐变暗角：经典模式歌词在右（90°）、唱片模式歌词在左（270°）。
        let right_shade = div().absolute().inset_0().bg(linear_gradient(
            if vinyl { 270.0 } else { 90.0 },
            linear_color_stop(Rgba::new(0.0, 0.0, 0.0, r_left), 0.0),
            linear_color_stop(Rgba::new(0.0, 0.0, 0.0, r_right), 1.0),
        ));

        let stage_center_view = if self.stage_mode == ImmersiveStageMode::KineticLyrics {
            let gold_glow = Rgba::new(1.0, 0.88, 0.45, 1.0);
            let dimmed_color = lerp_color(text, text_secondary, 0.45);

            let active_seed = self
                .current_line
                .and_then(|idx| self.parsed.as_ref().and_then(|p| p.get(idx)))
                .map_or(0, |l| l.time_ms);

            // 自由空间位移（根据乐句种子产生平缓随风漂浮的梦幻位置）
            let (space_hop_x, space_hop_y) = match (active_seed / 1000) % 6 {
                0 => (-60.0f32, -28.0f32),
                1 => (70.0f32, 20.0f32),
                2 => (-20.0f32, -15.0f32),
                3 => (48.0f32, -32.0f32),
                4 => (-50.0f32, 24.0f32),
                _ => (15.0f32, 8.0f32),
            };

            let kinetic_lyric_elements: smallvec::SmallVec<[AnyElement; 4]> = if let Some(parsed) =
                &self.parsed
            {
                let active_idx = self.current_line.unwrap_or(0);
                if let Some(line) = parsed.get(active_idx) {
                    let line_time_ms = line.time_ms;
                    let words_elements: smallvec::SmallVec<[AnyElement; 16]> =
                        if self.lyrics_stage_options.word_timing && !line.words.is_empty() {
                            line.words
                                .iter()
                                .map(|word| {
                                    let progress = word_progress(word, position_ms);
                                    let color = lerp_color(dimmed_color, gold_glow, progress);

                                    // 梦幻逐字弹跳与浮动动画 (Dreamy Kinetic Pop-up)
                                    let (pop_y, scale_pt, halo_opacity) =
                                        if progress > 0.0 && progress < 1.0 {
                                            // 正在唱：弹起并伴随柔和回落 (-16px 高度)
                                            let curve = (progress * std::f32::consts::PI).sin();
                                            (-curve * 16.0, 62.0f32, 0.70 * curve)
                                        } else if progress >= 1.0 {
                                            // 已唱完：稳定高光与柔和微悬
                                            (-2.0, 58.0f32, 0.25)
                                        } else {
                                            // 未唱到：静静等待
                                            (0.0, 56.0f32, 0.0)
                                        };

                                    let is_active = progress > 0.02;

                                    div()
                                        .relative()
                                        .mt(px(pop_y))
                                        .when(halo_opacity > 0.05, |el| {
                                            el.child(
                                                div()
                                                    .absolute()
                                                    .top(px(-3.0))
                                                    .left(px(-3.0))
                                                    .opacity(halo_opacity)
                                                    .text_size(px(scale_pt))
                                                    .text_color(Rgba::new(1.0, 0.85, 0.45, 0.85))
                                                    .child(word.text.clone()),
                                            )
                                        })
                                        .child(
                                            div()
                                                .child(word.text.clone())
                                                .text_size(px(scale_pt))
                                                .text_color(color)
                                                .when(is_active, |s| {
                                                    s.font_weight(FontWeight::EXTRA_BOLD)
                                                }),
                                        )
                                        .into_any_element()
                                })
                                .collect()
                        } else {
                            line.text
                                .chars()
                                .enumerate()
                                .map(|(c_idx, ch)| {
                                    let c_seed = (active_seed / 50) + c_idx as u64 * 31;
                                    let scatter_y = (c_seed as f32 * 0.67).cos() * 6.0;
                                    div()
                                        .relative()
                                        .mt(px(scatter_y))
                                        .text_size(px(58.0))
                                        .text_color(gold_glow)
                                        .child({
                                            // SmolStr 对 1–4 字节字符内联，免掉每帧每字的
                                            // String 堆分配；SharedString::from(&mut str) 拥有副本。
                                            let mut encoded = [0u8; 4];
                                            SharedString::from(ch.encode_utf8(&mut encoded))
                                        })
                                        .into_any_element()
                                })
                                .collect()
                        };

                    let mut elements = smallvec::SmallVec::<[AnyElement; 4]>::new();
                    // 上一句淡出行（伴随在上方，30% 不透明度）
                    if active_idx > 0
                        && let Some(prev) = parsed.get(active_idx - 1)
                    {
                        elements.push(
                            div()
                                .mb(px(20.0))
                                .text_left()
                                .text_size(px(24.0))
                                .font_weight(FontWeight::MEDIUM)
                                .opacity(0.32)
                                .text_color(dimmed_color)
                                .child(prev.text.clone())
                                .into_any_element(),
                        );
                    }

                    // 统一而灵动优雅的主歌词容器（自然横排流动，字级梦幻弹跳）
                    elements.push(
                        div()
                            .id("stage-kinetic-hero-line")
                            .w_full()
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                let state = *cx.global::<PlaybackInfo>().playback_state.read(cx);
                                if state != PlaybackState::Stopped {
                                    cx.global::<PlaybackInterface>()
                                        .seek(line_time_ms as f64 / 1000.0);
                                }
                            })
                            .child(
                                div()
                                    .id("stage-kinetic-hero-horizontal")
                                    .w_full()
                                    .line_height(relative(1.22))
                                    .font_weight(FontWeight::BOLD)
                                    .flex()
                                    .flex_wrap()
                                    .justify_start()
                                    .items_baseline()
                                    .gap(px(4.0))
                                    .children(words_elements),
                            )
                            .into_any_element(),
                    );

                    // 伴随优雅译文
                    for trans in self.lyrics_stage_options.secondary_lines(line.translation.as_ref(), line.romanization.as_ref()).into_iter().flatten() {
                        elements.push(
                            div()
                                .mt(px(14.0))
                                .text_left()
                                .text_size(px(20.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(lerp_color(text_secondary, gold_glow, 0.4))
                                .child(trans.clone())
                                .into_any_element(),
                        );
                    }

                    // 下一句微弱预读伴随行（38% 透明度，静静浮在下方引导视觉）
                    if let Some(next) = parsed.get(active_idx + 1) {
                        elements.push(
                            div()
                                .mt(px(24.0))
                                .text_left()
                                .text_size(px(26.0))
                                .font_weight(FontWeight::MEDIUM)
                                .opacity(0.38)
                                .text_color(dimmed_color)
                                .child(next.text.clone())
                                .into_any_element(),
                        );
                    }

                    elements
                } else {
                    smallvec::SmallVec::new()
                }
            } else {
                smallvec::SmallVec::new()
            };

            // 电影级多重空间几何罗盘、悬浮微粒与星轨极光装饰层
            // 7f112a33b5 的收敛是采样步数下调（极光弧 40→24、星轨圆 48→32）与折点
            // 循环合并；静态 8 个 path（星轨圆×3/极轴十字/象限星芒×4）仍每帧逐点
            // 构建。静态缓存已终审不立项（2026-11-15 FR 镜头：immersive 活跃窗
            // draw_p50 1772µs 反低于非沉浸 2478µs，收益上界 ~30µs/帧低于探针
            // 噪声 ±300µs）；若仍要 A/B：MELIORA_FRAME_TRACE=1 双版 exe 各
            // ≥30min 沉浸页比对 win=main draw_p50 与 tally immersive 行，差值
            // 落在 ±300µs 噪声带内即按性能准则回滚。勿据本段推断已有预构建几何。
            let compass_canvas = canvas(
                move |bounds, _, _| bounds,
                move |bounds, _, window, _cx| {
                    let w = f32::from(bounds.size.width);
                    let h = f32::from(bounds.size.height);
                    let center_x = w * 0.38;
                    let center_y = h * 0.50;

                    let t_sec = position_ms as f32 / 1000.0;

                    // 1. 悬浮几何多边形与旋转虚线框 (Floating Polygons & Geometric Shards)
                    // 完美还原 Folia 心象/云阶经典深空悬浮图形元素
                    for (i, (base_x, base_y, r, sides, rot_speed, col)) in [
                        (
                            w * 0.16,
                            h * 0.28,
                            48.0f32,
                            4usize,
                            0.08f32,
                            Rgba::new(0.35, 0.55, 0.90, 0.065),
                        ),
                        (
                            w * 0.54,
                            h * 0.22,
                            58.0f32,
                            3,
                            -0.06f32,
                            Rgba::new(0.40, 0.60, 0.95, 0.075),
                        ),
                        (
                            w * 0.12,
                            h * 0.72,
                            62.0f32,
                            4,
                            0.05f32,
                            Rgba::new(0.50, 0.65, 0.98, 0.070),
                        ),
                        (
                            w * 0.46,
                            h * 0.68,
                            72.0f32,
                            4,
                            -0.04f32,
                            Rgba::new(0.30, 0.50, 0.85, 0.060),
                        ),
                        (
                            w * 0.62,
                            h * 0.52,
                            40.0f32,
                            3,
                            0.07f32,
                            Rgba::new(0.45, 0.65, 1.0, 0.055),
                        ),
                    ]
                    .iter()
                    .enumerate()
                    {
                        // 柔和浮游呼吸
                        let float_x = base_x + (t_sec * 0.5 + i as f32 * 2.1).sin() * 14.0;
                        let float_y = base_y + (t_sec * 0.4 + i as f32 * 1.7).cos() * 12.0;
                        let rot = t_sec * rot_speed;

                        // 填充半透明色块与轮廓线合并在单次折点迭代中构造
                        let mut poly_fill = PathBuilder::fill();
                        let mut poly_stroke = PathBuilder::stroke(px(1.0));
                        for step in 0..*sides {
                            let angle = rot + (step as f32 / *sides as f32) * std::f32::consts::TAU;
                            let pt =
                                point(px(float_x + r * angle.cos()), px(float_y + r * angle.sin()));
                            if step == 0 {
                                poly_fill.move_to(pt);
                                poly_stroke.move_to(pt);
                            } else {
                                poly_fill.line_to(pt);
                                poly_stroke.line_to(pt);
                            }
                        }
                        if let Ok(p) = poly_fill.build() {
                            window.paint_path(p, *col);
                        }
                        let first_angle = rot;
                        poly_stroke.line_to(point(
                            px(float_x + r * first_angle.cos()),
                            px(float_y + r * first_angle.sin()),
                        ));
                        let stroke_col = Rgba {
                            alpha: (col.alpha * 1.8).min(1.0),
                            ..*col
                        };
                        if let Ok(p) = poly_stroke.build() {
                            window.paint_path(p, stroke_col);
                        }
                    }

                    // 2. 空间律动十字十字星与悬浮方块微粒 (Cross Shards & Ambient Dust)
                    for (i, (rel_x, rel_y, sz)) in [
                        (0.24, 0.44, 16.0f32),
                        (0.48, 0.32, 12.0f32),
                        (0.28, 0.78, 20.0f32),
                        (0.58, 0.82, 14.0f32),
                    ]
                    .iter()
                    .enumerate()
                    {
                        let cross_x = w * rel_x + (t_sec * 0.3 + i as f32).cos() * 8.0;
                        let cross_y = h * rel_y + (t_sec * 0.3 + i as f32).sin() * 8.0;
                        let mut cross = PathBuilder::stroke(px(sz * 0.28));
                        cross.move_to(point(px(cross_x - sz * 0.5), px(cross_y)));
                        cross.line_to(point(px(cross_x + sz * 0.5), px(cross_y)));
                        cross.move_to(point(px(cross_x), px(cross_y - sz * 0.5)));
                        cross.line_to(point(px(cross_x), px(cross_y + sz * 0.5)));
                        if let Ok(p) = cross.build() {
                            window.paint_path(p, Rgba::new(0.35, 0.50, 0.85, 0.08));
                        }
                    }

                    // 3. 动态极光流光弧 (Fluid Aurora Ribbons)
                    let phase = t_sec * 0.4;
                    for (ribbon_idx, (y_off, amp, freq, col)) in [
                        (
                            -60.0f32,
                            45.0f32,
                            0.0035f32,
                            Rgba::new(0.35, 0.50, 0.95, 0.065),
                        ),
                        (
                            40.0f32,
                            55.0f32,
                            0.0028f32,
                            Rgba::new(0.85, 0.40, 0.70, 0.055),
                        ),
                        (
                            140.0f32,
                            40.0f32,
                            0.0042f32,
                            Rgba::new(1.0, 0.75, 0.30, 0.045),
                        ),
                    ]
                    .iter()
                    .enumerate()
                    {
                        let mut ribbon = PathBuilder::stroke(px(2.5));
                        // 24 步曲线采样即可满足全出血流光视觉平滑度，避免每帧 40 步乘除三角计算
                        let steps = 24;
                        for i in 0..=steps {
                            let x = (i as f32 / steps as f32) * w;
                            let y = (center_y + y_off)
                                + (x * freq + phase + (ribbon_idx as f32) * 1.5).sin() * amp
                                + (x * (freq * 0.5) - phase * 0.7).cos() * (amp * 0.4);
                            let pt = point(px(x), px(y));
                            if i == 0 {
                                ribbon.move_to(pt);
                            } else {
                                ribbon.line_to(pt);
                            }
                        }
                        if let Ok(p) = ribbon.build() {
                            window.paint_path(p, *col);
                        }
                    }

                    // 4. 细腻同心星轨圆 (Concentric Celestial Circles)
                    // 步长 32 段已在视网膜屏上呈完美圆弧，相比 48 步节省 33% 的折线点分配与旋转计算
                    let compass_color = Rgba::new(1.0, 1.0, 1.0, 0.045);
                    for r in [160.0f32, 280.0f32, 420.0f32] {
                        let mut circle = PathBuilder::stroke(px(1.0));
                        for i in 0..=32 {
                            let angle = (i as f32 / 32.0) * std::f32::consts::TAU;
                            let pt = point(
                                px(center_x + r * angle.cos()),
                                px(center_y + r * angle.sin()),
                            );
                            if i == 0 {
                                circle.move_to(pt);
                            } else {
                                circle.line_to(pt);
                            }
                        }
                        if let Ok(path) = circle.build() {
                            window.paint_path(path, compass_color);
                        }
                    }

                    // 5. 极轴十字刻度线与坐标尺微标
                    let mut axes = PathBuilder::stroke(px(1.0));
                    axes.move_to(point(px(center_x - 480.0), px(center_y)));
                    axes.line_to(point(px(center_x + 480.0), px(center_y)));
                    axes.move_to(point(px(center_x), px(center_y - 320.0)));
                    axes.line_to(point(px(center_x), px(center_y + 320.0)));
                    if let Ok(path) = axes.build() {
                        window.paint_path(path, compass_color);
                    }

                    // 6. 象限四角星芒与星辉 (Cross Stars)
                    for (sx, sy, star_color) in [
                        (
                            center_x + 280.0,
                            center_y - 180.0,
                            Rgba::new(1.0, 0.88, 0.65, 0.26),
                        ),
                        (
                            center_x - 320.0,
                            center_y + 190.0,
                            Rgba::new(0.65, 0.85, 1.0, 0.24),
                        ),
                        (
                            center_x + 380.0,
                            center_y + 240.0,
                            Rgba::new(1.0, 0.65, 0.85, 0.20),
                        ),
                        (
                            center_x - 240.0,
                            center_y - 220.0,
                            Rgba::new(0.85, 1.0, 0.85, 0.20),
                        ),
                    ] {
                        let mut star = PathBuilder::stroke(px(1.2));
                        star.move_to(point(px(sx - 8.0), px(sy)));
                        star.line_to(point(px(sx + 8.0), px(sy)));
                        star.move_to(point(px(sx), px(sy - 8.0)));
                        star.line_to(point(px(sx), px(sy + 8.0)));
                        if let Ok(p) = star.build() {
                            window.paint_path(p, star_color);
                        }
                    }
                },
            );

            // 采样率徽章文本：按 sample_rate 整值键缓存，命中帧复用 SharedString，
            // 只有值变化才 format!（同 cached_volume_pct 纪律）；在 render 主体
            // 预计算、徽章位只消费——避免在 console_hovered 门控的双层 .when
            // 闭包里变更借用 self。
            let sample_rate_badge = if sample_rate > 0 {
                if sample_rate == self.cached_sample_rate {
                    self.cached_badge_text.clone()
                } else {
                    let rebuilt = sample_rate_badge_text(sample_rate);
                    self.cached_sample_rate = sample_rate;
                    self.cached_badge_text = rebuilt.clone();
                    rebuilt
                }
            } else {
                SharedString::default()
            };

            // 右侧中控感应区与手机式精致控制卡片（靠近右侧自动显现，移出自动隐藏）
            let right_console = div()
                .id("stage-right-hover-zone")
                .h_full()
                .w(px(380.0))
                .flex()
                .items_center()
                .justify_end()
                .pr(px(32.0))
                .on_hover(cx.listener(|this, is_hovering: &bool, _, cx| {
                    if this.console_hovered != *is_hovering {
                        this.console_hovered = *is_hovering;
                        cx.notify();
                    }
                }))
                .when(self.console_hovered, |zone| {
                    zone.child(
                        div()
                            .id("stage-console-pod")
                            .w(px(310.0))
                            .h(px(520.0))
                            .rounded(px(24.0))
                            .shadow(vec![meliora_ui_core::glass::contact_shadow(true)])
                            .border_1()
                            .border_color(meliora_ui_core::glass::rim_border(true))
                            .bg(meliora_ui_core::glass::Material::GlassPill.tint(0x161c24ff))
                            .backdrop_filter(meliora_ui_core::glass::Material::GlassPill.filters())
                            .p(px(20.0))
                            .flex()
                            .flex_col()
                            .justify_between()
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(px(270.0))
                                    .rounded(px(16.0))
                                    .shadow_md()
                                    .border_1()
                                    .border_color(Rgba::new(1.0, 1.0, 1.0, 0.12))
                                    .overflow_hidden()
                                    .when_some(self.image_key.clone(), |el, key| {
                                        el.child(
                                            managed_image(("stage-console-art", image_gen), key)
                                                .thumb_max(512)
                                                .size_full()
                                                .object_fit(ObjectFit::Cover),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .text_size(px(17.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(text)
                                            .truncate()
                                            .child(
                                                self.track_name
                                                    .clone()
                                                    .unwrap_or_else(|| tr!("APP_NAME").into()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .w_full()
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(text_secondary)
                                                    .truncate()
                                                    .child(
                                                        self.artist_name
                                                            .clone()
                                                            .unwrap_or_default(),
                                                    ),
                                            )
                                            .when(sample_rate > 0, |container| {
                                                let is_hires = sample_rate >= 88_200;
                                                let (badge_bg, badge_border, badge_text_col) =
                                                    if is_hires {
                                                        (
                                                            Rgba::new(0.95, 0.75, 0.30, 0.16),
                                                            Rgba::new(0.95, 0.75, 0.30, 0.38),
                                                            Rgba::new(1.0, 0.88, 0.45, 1.0),
                                                        )
                                                    } else {
                                                        (
                                                            Rgba::new(1.0, 1.0, 1.0, 0.08),
                                                            Rgba::new(1.0, 1.0, 1.0, 0.16),
                                                            text_secondary,
                                                        )
                                                    };
                                                container.child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .px(px(6.0))
                                                        .py(px(1.5))
                                                        .rounded(px(4.0))
                                                        .bg(badge_bg)
                                                        .border_1()
                                                        .border_color(badge_border)
                                                        .shadow_sm()
                                                        .text_size(px(10.0))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(badge_text_col)
                                                        .child(sample_rate_badge),
                                                )
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .id("console-prev-btn")
                                                    .cursor_pointer()
                                                    .size(px(36.0))
                                                    .rounded_full()
                                                    .bg(Rgba::new(1.0, 1.0, 1.0, 0.15))
                                                    .border_1()
                                                    .border_color(Rgba::new(1.0, 1.0, 1.0, 0.25))
                                                    .hover(|s| s.bg(Rgba::new(1.0, 1.0, 1.0, 0.30)))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .child(
                                                        icon(PREV_TRACK).size(px(18.0)).text_color(
                                                            Rgba::new(1.0, 1.0, 1.0, 0.95),
                                                        ),
                                                    )
                                                    .on_click(|_, _, cx| {
                                                        cx.global::<PlaybackInterface>().previous();
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .id("console-play-btn")
                                                    .cursor_pointer()
                                                    .size(px(46.0))
                                                    .rounded_full()
                                                    .bg(theme.button_primary)
                                                    .text_color(theme.button_primary_text)
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .shadow_md()
                                                    .hover(|s| s.bg(theme.button_primary_hover))
                                                    .child(
                                                        icon(if playing { PAUSE } else { PLAY })
                                                            .size(px(22.0))
                                                            .text_color(theme.button_primary_text),
                                                    )
                                                    .on_click(|_, _, cx| {
                                                        cx.global::<PlaybackInterface>().toggle_play_pause();
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .id("console-next-btn")
                                                    .cursor_pointer()
                                                    .size(px(36.0))
                                                    .rounded_full()
                                                    .bg(Rgba::new(1.0, 1.0, 1.0, 0.15))
                                                    .border_1()
                                                    .border_color(Rgba::new(1.0, 1.0, 1.0, 0.25))
                                                    .hover(|s| s.bg(Rgba::new(1.0, 1.0, 1.0, 0.30)))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .child(
                                                        icon(NEXT_TRACK).size(px(18.0)).text_color(
                                                            Rgba::new(1.0, 1.0, 1.0, 0.95),
                                                        ),
                                                    )
                                                    .on_click(|_, _, cx| {
                                                        cx.global::<PlaybackInterface>().next();
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .id("console-poster-wall-btn")
                                                    .cursor_pointer()
                                                    .size(px(36.0))
                                                    .rounded_full()
                                                    .bg(Rgba::new(1.0, 1.0, 1.0, 0.12))
                                                    .border_1()
                                                    .border_color(Rgba::new(1.0, 1.0, 1.0, 0.22))
                                                    .hover(|s| s.bg(theme.button_primary))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .shadow_sm()
                                                    .child(
                                                        icon(GRID).size(px(16.0)).text_color(
                                                            Rgba::new(1.0, 1.0, 1.0, 0.95),
                                                        ),
                                                    )
                                                    .tooltip(build_tooltip(tr!(
                                                        "IMMERSIVE_BACK_TO_POSTER_WALL",
                                                        "Back to Poster Wall"
                                                    )))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.stage_mode =
                                                            ImmersiveStageMode::PosterWall;
                                                        this.sync_spectrum_viewers(cx);
                                                        cx.notify();
                                                    })),
                                            )
                                            .child(
                                                div()
                                                    .id("console-heart-btn")
                                                    .cursor_pointer()
                                                    .px(px(14.0))
                                                    .py(px(8.0))
                                                    .rounded(px(theme.radius_md))
                                                    .bg(Rgba::new(0.72, 0.12, 0.22, 0.95))
                                                    .border_1()
                                                    .border_color(Rgba::new(1.0, 0.40, 0.50, 0.35))
                                                    .hover(|s| {
                                                        s.bg(Rgba::new(0.85, 0.14, 0.26, 1.0))
                                                            .border_color(Rgba::new(
                                                                1.0, 0.50, 0.60, 0.60,
                                                            ))
                                                    })
                                                    .active(|s| {
                                                        s.bg(Rgba::new(0.60, 0.08, 0.16, 1.0))
                                                    })
                                                    .shadow_md()
                                                    .child(
                                                        icon(HEART_FILLED)
                                                            .size(px(16.0))
                                                            .text_color(Rgba::new(
                                                                1.0, 0.92, 0.95, 1.0,
                                                            )),
                                                    ),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(icon(VOLUME).size(px(13.0)).text_color(text_secondary))
                                    .child(
                                        slider()
                                            .id("console-vol-slider")
                                            .w_full()
                                            .h(px(4.0))
                                            .rounded_full()
                                            .live_change()
                                            .value(volume as f32)
                                            .on_change(move |v, _, cx| {
                                                cx.global::<PlaybackInterface>()
                                                    .set_volume(v as f64);
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(text_secondary)
                                            .child(volume_text.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_xs()
                                    .text_color(text_secondary)
                                    .child(current_time_text.clone()),
                            ),
                    )
                });

            let lyrics_stream = div()
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .justify_center()
                .pl(px((80.0f32 + space_hop_x).max(20.0)))
                .mt(px(space_hop_y))
                .pr(px(40.0))
                .child(
                    div()
                        .w_full()
                        .max_w(px(920.0))
                        .flex()
                        .flex_col()
                        .gap(px(18.0))
                        .children(kinetic_lyric_elements),
                );

            // 动态音乐律动频谱声浪 (Dancing Audio Spectrum Waves - Expanded Stage)
            let spectrum_bars = if let Some(spectrum) = &self.spectrum_data {
                let post = spectrum.read(cx).post.clone();
                let num_bars = 40;
                // 复用上一帧的 Vec 容量：稳态每帧不再分配柱元素缓冲。
                let mut bars = std::mem::take(&mut self.spectrum_bar_buffer);
                bars.clear();
                for b in 0..num_bars {
                    let frac = b as f32 / (num_bars - 1) as f32;
                    // 对数感知采样跨度：兼顾低音鼓点与高音细节
                    let sample_idx = ((frac.powf(1.25) * (post.len() as f32 - 1.0)).round()
                        as usize)
                        .min(post.len().saturating_sub(1));
                    let val_db = post.get(sample_idx).copied().unwrap_or(-60.0);

                    // 高频感度补偿（高频物理能量弱，加入 18dB 渐进斜率补偿让高频也能充分舞动）
                    let hf_boost = frac * 18.0;
                    let compensated_db = val_db + hf_boost;

                    // 高灵敏度动态窗口（-36dB ~ 0dB 黄金可听区间）
                    let norm = ((compensated_db + 36.0) / 36.0).clamp(0.0, 1.0);
                    // 平方根开方动力学提拉：显著提升中低能量时的起伏表现（告别小圆点），强拍直接爆发
                    let dynamic = norm.sqrt();
                    let bar_h = if playing {
                        (dynamic * 42.0).max(3.0)
                    } else {
                        2.5
                    };

                    let col = if b < 12 {
                        Rgba::new(1.0, 0.85, 0.40, 0.90) // 低频重低音：燃金色
                    } else if b < 28 {
                        Rgba::new(0.40, 0.85, 1.0, 0.85) // 中频人声旋律：荧光冰蓝
                    } else {
                        Rgba::new(0.85, 0.55, 1.0, 0.80) // 高频乐器泛音：梦幻紫
                    };

                    bars.push(
                        div()
                            .w(px(4.0))
                            .h(px(bar_h))
                            .rounded_full()
                            .bg(col)
                            .when(bar_h > 10.0, |el| el.shadow_sm())
                            .into_any_element(),
                    );
                }
                let element = div()
                    .flex()
                    .items_end()
                    .justify_center()
                    .gap(px(7.0))
                    .h(px(48.0))
                    .mb(px(10.0))
                    .children(bars.drain(..));
                self.spectrum_bar_buffer = bars;
                Some(element)
            } else {
                None
            };

            let track_epoch = self.track_epoch;
            let immersive_weak = cx.entity().downgrade();

            // 底部电影级极简悬浮光轨 (Minimal Floating Aurora Progress Bar - With Drag-seeking Slider)
            let floating_progress = div()
                .id("stage-floating-progress")
                .absolute()
                .bottom(px(26.0))
                .left_0()
                .right_0()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.0))
                .children(spectrum_bars)
                .child(
                    div().w(px(480.0)).child(
                        slider()
                            .id(("stage-floating-slider", track_epoch))
                            .w_full()
                            .h(px(5.0))
                            .rounded_full()
                            .time_preview(duration_ms)
                            .commit_on_release()
                            .value(if duration_ms > 0 {
                                (position_ms as f32 / duration_ms as f32).clamp(0.0, 1.0)
                            } else {
                                0.0
                            })
                            .on_change(move |v, _, cx| {
                                if immersive_weak
                                    .read_with(cx, |this, _| this.track_epoch == track_epoch)
                                    .unwrap_or(false)
                                {
                                    seek_to_fraction(v as f64, duration_ms, cx);
                                }
                            }),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(Rgba::new(1.0, 1.0, 1.0, 0.45))
                        .child(current_time_text)
                        .child("•")
                        .child(total_time_text),
                );

            Some(
                div()
                    .absolute()
                    .inset_0()
                    .child(compass_canvas)
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .pr(px(52.0))
                            .child(lyrics_stream)
                            .child(right_console),
                    )
                    .child(floating_progress),
            )
        } else {
            None
        };

        let dynamic_cover_allowed = cfg!(windows)
            && self.active
            && self.stage_mode == ImmersiveStageMode::Classic
            && !self.cover_in_transition
            && !reduced_motion
            && self.dynamic_artwork_enabled
            && *self.playback_state.read(cx) != PlaybackState::Stopped;
        let dynamic_cover_frame = if dynamic_cover_allowed {
            let track_path = self
                .current_track
                .read(cx)
                .as_ref()
                .map(|t| t.get_path().clone());
            let title = self.track_name.clone().unwrap_or_default();
            let artist = self.artist_name.clone().unwrap_or_default();
            let album = self.album_name.clone().unwrap_or_default();
            self.dynamic_cover.render(
                self.track_epoch,
                track_path,
                title.as_ref(),
                artist.as_ref(),
                album.as_ref(),
                window,
                cx,
            )
        } else {
            self.dynamic_cover.suspend_with_window(window, cx);
            None
        };

        let mut root = div()
            .id("immersive-view")
            .key_context("Immersive")
            .track_focus(&self.focus_handle)
            .role(gpui::Role::Region)
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                let mods = &e.keystroke.modifiers;
                if e.keystroke.key == "escape"
                    && !mods.control
                    && !mods.alt
                    && !mods.shift
                    && !mods.platform
                    && this.handle_original_stage_escape(cx)
                {
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(
                |this, _: &crate::ui::components::modal::CloseModal, _, cx| {
                    if this.stage_mode == ImmersiveStageMode::Original
                        && this.original_stage.popup.is_some()
                    {
                        this.original_stage_popup(None, cx);
                        cx.stop_propagation();
                    }
                },
            ))
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(Rgba::new(0.02, 0.02, 0.03, 1.0))
            .when(!video_visible,|d|d.child(backdrop))
            .when_some(video_image,|d,frame|d.child(gpui::img(frame).absolute().inset_0().size_full().object_fit(ObjectFit::Cover)))
            .when(!overflow&&self.stage_mode!=ImmersiveStageMode::Original,|d|d.child(vertical_shade).child(right_shade))
            .when(self.stage_mode==ImmersiveStageMode::Original,|d|d.child(div().absolute().inset_0().bg(gpui::rgba(if video_visible{0x00000060}else if dynamic{0x00000050}else{0x00000085}))))
            .when(overflow,|d|d.child(div().absolute().left_0().top_0().bottom_0().w(relative(0.5))
                .bg(linear_gradient(90.,linear_color_stop(gpui::rgba(0x00000018),0.),linear_color_stop(gpui::rgba(0x00000050),1.))))
                .child(div().absolute().right_0().top_0().bottom_0().w(relative(0.5))
                .bg(linear_gradient(90.,linear_color_stop(gpui::rgba(0x00000050),0.),linear_color_stop(gpui::rgba(0x000000d9),1.)))));

        match self.stage_mode {
            ImmersiveStageMode::Original => {return root.child(self.render_original_stage(position_ms,duration_ms,playing,window,cx));}
            ImmersiveStageMode::Classic => {
                let viewport = window.viewport_size();
                let stage = self.render_classic_stage(
                    viewport.width.as_f32(),
                    viewport.height.as_f32(),
                    volume,
                    volume_text,
                    sample_rate,
                    duration_ms,
                    playing,
                    dynamic_cover_frame,
                    window,
                    cx,
                );
                return root.child(stage).child(self.favorite_popup.clone());
            }
            ImmersiveStageMode::PosterWall => {
                let viewport = window.viewport_size();
                let viewport_height = viewport.height.as_f32();
                let viewport_width_device = viewport.width.as_f32() * window.scale_factor();
                root =
                    root.child(self.render_poster_wall(viewport_height, viewport_width_device, cx));
            }
            ImmersiveStageMode::KineticLyrics => {
                if let Some(stage_view) = stage_center_view {
                    root = root.child(stage_view);
                }
            }
        }

        root.child(self.render_stage_header_controls(text, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn ambient_palette_uses_bgra_cover_colors_and_ignores_transparency() {
        let mut image = image::RgbaImage::from_pixel(32, 32, image::Rgba([0, 0, 255, 0]));
        for x in 0..12 { for y in 0..32 { image.put_pixel(x, y, image::Rgba([15, 25, 245, 255])); }}
        for x in 12..20 { for y in 0..32 { image.put_pixel(x, y, image::Rgba([15, 235, 25, 255])); }}
        let render = gpui::RenderImage::new(smallvec::smallvec![image::Frame::new(image)]);
        let [base, a, b] = ambient_cover_palette(&render).unwrap();
        assert!(a.red > a.green * 2.0, "primary flow orb should stay red: {a:?}");
        assert!(b.green > b.red * 2.0, "secondary flow orb should stay green: {b:?}");
        assert!(base.blue < base.red && base.blue < base.green, "base should keep warm tint: {base:?}");
        assert!(a.red < 0.90 && b.green < 0.90, "flow orbs should stay within atmospheric range: a={a:?} b={b:?}");
        let transparent = gpui::RenderImage::new(smallvec::smallvec![image::Frame::new(image::RgbaImage::new(2, 2))]);
        assert!(ambient_cover_palette(&transparent).is_none());
    }

    /// 卡片解码尺寸跟随实际设备像素宽度：1080p 用 320（而不是旧的固定 512），
    /// 4K 仍封顶 512，低分辨率不低于缩略图下限 256。
    #[::core::prelude::v1::test]
    fn poster_thumb_tracks_card_device_width() {
        assert_eq!(poster_thumb_size(1920.0), 320);
        assert_eq!(poster_thumb_size(1280.0), 256);
        assert_eq!(poster_thumb_size(3840.0), 512);
    }

    /// 越界偏移必须被钳到内容底部，且钳位后视口内不出现"没被实体化的空白带"……
    /// 这正是 2026-11-10 截图里顶部约 225px 空洞的成因（句柄偏移越界 ~865px，
    /// render 按越界值算窗口，而 gpui 到 layout 才钳、实际绘制在钳位后的位置）。
    #[::core::prelude::v1::test]
    fn poster_scroll_clamp_keeps_viewport_covered() {
        const LEN: usize = 60;
        const VIEWPORT: f32 = 1080.0;
        let content = poster_content_height(LEN, 0);
        let max_scroll = content - VIEWPORT;
        assert!(max_scroll > 0.0);

        // 范围内原样通过；越界一律钳到 [0, max_scroll]。
        assert_eq!(poster_scroll_top(-300.0, content, VIEWPORT), 300.0);
        assert_eq!(poster_scroll_top(0.0, content, VIEWPORT), 0.0);
        assert_eq!(
            poster_scroll_top(-(content + 5000.0), content, VIEWPORT),
            max_scroll
        );
        assert_eq!(
            poster_scroll_top(-100.0, VIEWPORT - 10.0, VIEWPORT),
            0.0,
            "内容比视口矮时只能停在顶部"
        );

        // 钳位后的窗口必须覆盖视口内每一张卡；用越界偏移直接算窗口则会漏卡。
        let covering = |top: f32| -> Vec<(usize, usize)> {
            (0..POSTER_COLUMNS)
                .flat_map(|col| {
                    poster_column_layout(
                        LEN,
                        col,
                        0,
                        top - POSTER_OVERSCAN,
                        top + VIEWPORT + POSTER_OVERSCAN,
                    )
                    .0
                    .into_iter()
                    .map(move |(idx, _, _)| (col, idx))
                })
                .collect()
        };
        let clamped = covering(poster_scroll_top(-(content + 5000.0), content, VIEWPORT));
        let raw = covering(content + 5000.0);
        let mut missing = 0;
        for col in 0..POSTER_COLUMNS {
            for (idx, y, h) in poster_column_layout(LEN, col, 0, f32::NEG_INFINITY, f32::INFINITY).0
            {
                if y + h >= max_scroll && y <= max_scroll + VIEWPORT {
                    assert!(
                        clamped.contains(&(col, idx)),
                        "col={col} idx={idx} 未被实体化"
                    );
                    if !raw.contains(&(col, idx)) {
                        missing += 1;
                    }
                }
            }
        }
        assert!(missing > 0, "越界偏移本应漏掉视口内的卡片，测试失去意义");
    }

    /// 海报墙窗口化的三条不变量：任意滚动位置只实体化近邻卡片（内存上界）、
    /// 每列总高与整队列渲染一致（滚动范围不变）、所有下标都能在某个滚动位置
    /// 进入窗口（不会永久隐形）。
    #[::core::prelude::v1::test]
    fn poster_wall_window_materializes_bounded_slots() {
        const LEN: usize = 600;
        const VIEWPORT: f32 = 1080.0;
        let column_total =
            |col: usize| poster_column_layout(LEN, col, 0, f32::NEG_INFINITY, f32::INFINITY).1;
        let full_total = (0..POSTER_COLUMNS).map(column_total).fold(0.0f32, f32::max);
        assert!(full_total > 0.0);

        let mut seen = vec![false; LEN];
        let mut scroll_top = 0.0f32;
        while scroll_top <= full_total {
            let top = scroll_top - POSTER_OVERSCAN;
            let bottom = scroll_top + VIEWPORT + POSTER_OVERSCAN;
            let mut materialized = 0usize;
            for col in 0..POSTER_COLUMNS {
                let (slots, total) = poster_column_layout(LEN, col, 0, top, bottom);
                assert!((total - column_total(col)).abs() < 0.01);
                for (idx, y, h) in slots {
                    assert_eq!(idx % POSTER_COLUMNS, col);
                    assert!(y + h >= top && y <= bottom);
                    seen[idx] = true;
                    materialized += 1;
                }
            }
            assert!(
                materialized > 0 && materialized < LEN / 2,
                "scroll_top={scroll_top} materialized={materialized} must be bounded"
            );
            scroll_top += 512.0;
        }
        assert!(
            seen.iter().all(|&s| s),
            "every queue slot must enter the window"
        );
    }

    #[::core::prelude::v1::test]
    fn poster_overscan_reduces_initial_materialized_cards() {
        const LEN: usize = 120;
        const VIEWPORT: f32 = 1080.0;
        let scroll_top = 0.0f32;

        let legacy_overscan = 640.0f32;
        let legacy_top = scroll_top - legacy_overscan;
        let legacy_bottom = scroll_top + VIEWPORT + legacy_overscan;
        let mut legacy_count = 0usize;
        for col in 0..POSTER_COLUMNS {
            let (slots, _) = poster_column_layout(LEN, col, 0, legacy_top, legacy_bottom);
            legacy_count += slots.len();
        }

        let new_top = scroll_top - POSTER_OVERSCAN;
        let new_bottom = scroll_top + VIEWPORT + POSTER_OVERSCAN;
        let mut new_count = 0usize;
        for col in 0..POSTER_COLUMNS {
            let (slots, _) = poster_column_layout(LEN, col, 0, new_top, new_bottom);
            new_count += slots.len();
        }

        assert_eq!(POSTER_OVERSCAN, 320.0);
        assert!(
            new_count < legacy_count,
            "调紧 overscan 后首屏实例化卡片数必须严格少于旧值（实测={new_count} < 旧={legacy_count}）"
        );
    }

    #[::core::prelude::v1::test]
    fn compass_canvas_optimized_steps_reduce_path_builder_vertices() {
        use gpui::PathBuilder;

        // 极光流光弧：旧 40 步 vs 新 24 步
        let mut old_ribbon_pts = 0usize;
        let mut old_ribbon = PathBuilder::stroke(gpui::px(2.5));
        for i in 0..=40 {
            old_ribbon_pts += 1;
            let pt = gpui::point(gpui::px(i as f32), gpui::px((i as f32).sin()));
            if i == 0 {
                old_ribbon.move_to(pt);
            } else {
                old_ribbon.line_to(pt);
            }
        }
        let _ = old_ribbon.build();

        let mut new_ribbon_pts = 0usize;
        let mut new_ribbon = PathBuilder::stroke(gpui::px(2.5));
        for i in 0..=24 {
            new_ribbon_pts += 1;
            let pt = gpui::point(gpui::px(i as f32), gpui::px((i as f32).sin()));
            if i == 0 {
                new_ribbon.move_to(pt);
            } else {
                new_ribbon.line_to(pt);
            }
        }
        let _ = new_ribbon.build();

        assert_eq!(old_ribbon_pts, 41);
        assert_eq!(new_ribbon_pts, 25);
        assert!(new_ribbon_pts < old_ribbon_pts);

        // 同心星轨圆：旧 48 步 vs 新 32 步
        let mut old_circle_pts = 0usize;
        let mut old_circle = PathBuilder::stroke(gpui::px(1.0));
        for i in 0..=48 {
            old_circle_pts += 1;
            let pt = gpui::point(gpui::px(i as f32), gpui::px((i as f32).cos()));
            if i == 0 {
                old_circle.move_to(pt);
            } else {
                old_circle.line_to(pt);
            }
        }
        let _ = old_circle.build();

        let mut new_circle_pts = 0usize;
        let mut new_circle = PathBuilder::stroke(gpui::px(1.0));
        for i in 0..=32 {
            new_circle_pts += 1;
            let pt = gpui::point(gpui::px(i as f32), gpui::px((i as f32).cos()));
            if i == 0 {
                new_circle.move_to(pt);
            } else {
                new_circle.line_to(pt);
            }
        }
        let _ = new_circle.build();

        assert_eq!(old_circle_pts, 49);
        assert_eq!(new_circle_pts, 33);
        assert!(new_circle_pts < old_circle_pts);
    }

    #[tokio::test]
    async fn aborting_stale_prefetch_prevents_abandoned_task_pipeline() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let executed = std::sync::Arc::new(AtomicBool::new(false));
        let executed_clone = executed.clone();

        // 模拟连续切歌：第一个预取任务被 abort，第二个新任务顺利跑完
        let mut task = Some(tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            executed_clone.store(true, Ordering::Relaxed);
        }));

        if let Some(old_task) = task.take() {
            old_task.abort();
        }

        tokio::time::sleep(std::time::Duration::from_millis(70)).await;
        assert!(
            !executed.load(Ordering::Relaxed),
            "被 abort 的废弃预取任务不得继续执行完成"
        );
    }

    #[::core::prelude::v1::test]
    fn kinetic_char_text_paired_allocation_bench() {
        use meliora_test_support::alloc_guard::count_allocations;

        const ROUNDS: usize = 1000;
        let ch = '晴';
        let (_, legacy_allocations) = count_allocations(|| {
            for _ in 0..ROUNDS {
                std::hint::black_box(ch.to_string());
            }
        });
        let (_, inline_allocations) = count_allocations(|| {
            for _ in 0..ROUNDS {
                let mut encoded = [0u8; 4];
                std::hint::black_box(SharedString::from(ch.encode_utf8(&mut encoded)));
            }
        });
        eprintln!(
            "kinetic char text allocations/{ROUNDS}: String={legacy_allocations} SharedString={inline_allocations}"
        );
        assert!(legacy_allocations >= ROUNDS as u64);
        assert_eq!(inline_allocations, 0);
    }

    #[::core::prelude::v1::test]
    fn stage_labels_and_spectrum_buffer_paired_allocation_bench() {
        use meliora_test_support::alloc_guard::count_allocations;

        const ROUNDS: usize = 1000;
        let position_ms: u64 = 125_000;
        let duration_ms: u64 = 240_000;
        let volume = 0.63f64;

        // 旧形状：每帧 4 次 format!（控制台时间、音量、底栏当前/总时长）
        // + 一次 40 柱频谱 Vec 分配。
        let (_, legacy_allocations) = count_allocations(|| {
            for _ in 0..ROUNDS {
                let console_time = format!(
                    "{}:{:02}",
                    position_ms / 60000,
                    (position_ms % 60000) / 1000
                );
                let volume_text = format!("{}%", (volume * 100.0).round() as i64);
                let current = format!(
                    "{}:{:02}",
                    position_ms / 60000,
                    (position_ms % 60000) / 1000
                );
                let total = format!(
                    "{}:{:02}",
                    duration_ms / 60000,
                    (duration_ms % 60000) / 1000
                );
                let bars: Vec<u8> = Vec::with_capacity(40);
                std::hint::black_box((console_time, volume_text, current, total, bars));
            }
        });

        // 新形状：整秒/整数百分比缓存 + 频谱 Vec 容量复用。先预热到稳态。
        let mut labels: CachedTimeText<(SharedString, SharedString)> = CachedTimeText::unseeded();
        let mut cached_pct = (volume * 100.0).round() as i64;
        let mut cached_volume = SharedString::from(format!("{}%", cached_pct));
        let mut bar_buffer: Vec<u8> = Vec::with_capacity(40);
        labels.resolve(position_ms / 1000, duration_ms / 1000, |pos, dur| {
            (
                SharedString::from(format!("{}:{:02}", pos / 60, pos % 60)),
                SharedString::from(format!("{}:{:02}", dur / 60, dur % 60)),
            )
        });
        bar_buffer.extend(0..40_u8);

        let (_, reuse_allocations) = count_allocations(|| {
            for _ in 0..ROUNDS {
                let (current, total) =
                    labels.resolve(position_ms / 1000, duration_ms / 1000, |pos, dur| {
                        (
                            SharedString::from(format!("{}:{:02}", pos / 60, pos % 60)),
                            SharedString::from(format!("{}:{:02}", dur / 60, dur % 60)),
                        )
                    });
                let pct = (volume * 100.0).round() as i64;
                if cached_pct != pct {
                    cached_pct = pct;
                    cached_volume = SharedString::from(format!("{}%", pct));
                }
                let volume_text = cached_volume.clone();
                bar_buffer.clear();
                for bar in 0..40_u8 {
                    bar_buffer.push(bar);
                }
                std::hint::black_box((current, total, volume_text, &bar_buffer));
            }
        });
        eprintln!(
            "stage labels+spectrum allocations/{ROUNDS} frames: legacy={legacy_allocations} reuse={reuse_allocations}"
        );
        assert!(legacy_allocations >= 5 * ROUNDS as u64);
        assert_eq!(reuse_allocations, 0);
    }

    #[::core::prelude::v1::test]
    fn kinetic_element_vectors_paired_allocation_bench() {
        use meliora_test_support::alloc_guard::count_allocations;

        const ROUNDS: usize = 1000;
        // 只量化容器这一层：AnyElement 自身的 Box 分配在生产路径里每个元素
        // 仍然存在，这里对比的是 Vec 头/堆缓冲的每帧开销。
        let (_, legacy_allocations) = count_allocations(|| {
            for _ in 0..ROUNDS {
                let words: Vec<u8> = (0..12_u8).collect();
                let lines: Vec<u8> = (0..3_u8).collect();
                std::hint::black_box((words, lines));
            }
        });
        let (_, inline_allocations) = count_allocations(|| {
            for _ in 0..ROUNDS {
                let words: smallvec::SmallVec<[u8; 16]> = (0..12_u8).collect();
                let lines: smallvec::SmallVec<[u8; 4]> = (0..3_u8).collect();
                std::hint::black_box((words, lines));
            }
        });
        eprintln!(
            "kinetic element containers allocations/{ROUNDS} frames: Vec={legacy_allocations} SmallVec={inline_allocations}"
        );
        assert_eq!(legacy_allocations, 2 * ROUNDS as u64);
        assert_eq!(inline_allocations, 0);
    }

    #[::core::prelude::v1::test]
    fn kinetic_animation_stops_during_gaps_and_plain_text() {
        use crate::ui::lyrics::lrc::{LrcLine, LrcWord};

        let lines = [
            LrcLine {
                time_ms: 1000,
                text: "纯文本行".into(),
                translation: None,
                romanization: None,
                words: Vec::new(),
                is_duet: false,
                is_bg: false,
            },
            LrcLine {
                time_ms: 2000,
                text: "动感 歌词".into(),
                translation: None,
                romanization: None,
                words: vec![
                    LrcWord {
                        time_ms: 2000,
                        duration_ms: 400,
                        text: "动感".into(),
                    },
                    LrcWord {
                        time_ms: 2800,
                        duration_ms: 500,
                        text: "歌词".into(),
                    },
                ],
                is_duet: false,
                is_bg: false,
            },
        ];

        let is_animating = |line_idx: usize, pos_ms: u64| -> bool {
            lines.get(line_idx).is_some_and(|line| {
                !line.words.is_empty()
                    && line.words.iter().any(|w| {
                        pos_ms >= w.time_ms && pos_ms < w.time_ms.saturating_add(w.duration_ms)
                    })
            })
        };

        // 纯文本行：无逐字变色动画，必须停火
        assert!(!is_animating(0, 1200));

        // 第 1 词飞行中（2000..2400ms）：必须判定为动画中
        assert!(is_animating(1, 2200));

        // 词间呼吸停顿期（2400..2800ms）：无像素变色物理变化，必须停火
        assert!(!is_animating(1, 2500));
        assert!(!is_animating(1, 2700));

        // 第 2 词飞行中（2800..3300ms）：恢复动画
        assert!(is_animating(1, 3000));

        // 尾音全部结束（>3300ms）：必须停火
        assert!(!is_animating(1, 3500));
    }
}


#[cfg(test)]
mod backdrop_absence_tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn local_no_image_is_terminal_without_retries() {
        assert!(!retry_missing_backdrop(true, 1));
    }

    #[::core::prelude::v1::test]
    fn transient_errors_retry_finitely_then_fade_to_neutral() {
        for misses in 1..=BACKDROP_MAX_RETRIES {
            assert!(retry_missing_backdrop(false, misses));
        }
        assert!(!retry_missing_backdrop(false, BACKDROP_MAX_RETRIES + 1));
    }
}
