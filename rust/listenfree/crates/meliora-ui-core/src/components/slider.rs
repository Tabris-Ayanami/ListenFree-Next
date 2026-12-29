use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::*;
use palette::IntoColor;

use crate::theme::Theme;

type ClickHandler = dyn FnMut(f32, &mut Window, &mut App);
type DoubleClickHandler = dyn FnMut(&mut Window, &mut App);
type PreviewFormatter = dyn Fn(f32) -> SharedString;

/// Explicit commit behavior; preserve the old default for unrelated controls.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum ChangePolicy {
    #[default]
    Throttled,
    ReleaseOnly,
    Live,
}

impl ChangePolicy {
    fn press(self) -> bool {
        self != Self::ReleaseOnly
    }

    fn movement(self, changed: bool, due: bool) -> bool {
        match self {
            Self::Throttled => due,
            Self::ReleaseOnly => false,
            Self::Live => changed,
        }
    }

    fn release(self, changed: bool, flush_throttled: bool) -> bool {
        match self {
            Self::Throttled => flush_throttled,
            Self::ReleaseOnly => true,
            Self::Live => changed,
        }
    }
}

#[derive(Clone, Copy)]
struct OriginalProgress {
    thickness: f32,
    bottom: bool,
    compact: bool,
    dark: bool,
    motion_ms: u64,
    show_handle: bool,
    handle_color: Option<Rgba>,
}
#[derive(Clone, Copy)]
struct HandleWidth { from: f32, target: f32, started: Instant }
impl HandleWidth {
    fn value(self, now: Instant, duration: u64) -> (f32, bool) {
        if duration == 0 || self.from == self.target {
            return (self.target, false);
        }
        let x = (now.saturating_duration_since(self.started).as_secs_f32() * 1000.0
            / duration as f32)
            .clamp(0.0, 1.0);
        if x <= 0.0 {
            return (self.from, true);
        }
        if x >= 1.0 {
            return (self.target, false);
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..18 {
            let t = (lo + hi) * 0.5;
            let u = 1.0 - t;
            if 3.0 * u * u * t * 0.23 + 3.0 * u * t * t * 0.32 + t * t * t < x {
                lo = t;
            } else {
                hi = t;
            }
        }
        let t = (lo + hi) * 0.5;
        let eased = 1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t);
        (self.from + (self.target - self.from) * eased, true)
    }
}

/// 每个滑条的拖动记账，作为 keyed element state 保存。
#[derive(Clone)]
struct SliderDragState {
    dragging: bool,
    last_emit: Instant,
    drag_value: f32,
    /// 拖动结束的时刻。在 prop（引擎回显）追上 `drag_value` 或这段宽限期过期之前，填充条继续
    /// 按 `drag_value` 绘制，因此回显缓慢的（在线）音源上滑块绝不会弹回过期位置。
    released_at: Option<Instant>,
    hover_ratio: Option<f32>,
    last_hover_emit: Instant,
    original_hover: bool,
    hover_t: Option<HandleWidth>,
    press_t: Option<HandleWidth>,
}

impl SliderDragState {
    fn new() -> Self {
        Self {
            dragging: false,
            last_emit: Instant::now(),
            drag_value: 0.0,
            released_at: None,
            hover_ratio: None,
            last_hover_emit: Instant::now(),
            original_hover:false,
            hover_t: None,
            press_t: None,
        }
    }
}

/// 松开之后等待引擎回显落地期间，填充条还可以继续绘制被拖动值的时长。
const ECHO_GRACE: Duration = Duration::from_millis(600);
/// 回显落在拖动目标这个比例内就算追上（0.5% 的进度条 ≈ 5 分钟曲目上的 1.5 s）。
const ECHO_EPSILON: f32 = 0.005;
/// 未设置 `change_interval` 时使用的发射间隔：拖动期间每毫秒至多一次 `on_change`。
const DEFAULT_CHANGE_INTERVAL: Duration = Duration::from_millis(1);
/// 滑条变更事件的防抖：没有它，拖动期间的每次鼠标移动都会往播放通道发一条命令
/// （SetVolume / 跳转定位）。
pub const SLIDER_CHANGE_INTERVAL: Duration = Duration::from_millis(33);
/// 进度条上下的命中区留白，于是光标偏离细轨道几个像素时拖动仍然有效。
const HITBOX_VERTICAL_PAD: Pixels = px(4.0);

/// 给定 `bounds` 内鼠标位置的归一化 `[0, 1]` 滑条值。
fn normalized_value(position: Point<Pixels>, bounds: Bounds<Pixels>) -> f32 {
    let x: f32 = (position - bounds.origin).x.into();
    let width: f32 = bounds.size.width.into();
    (x / width).clamp(0.0, 1.0)
}

pub struct Slider {
    pub(self) id: Option<ElementId>,
    pub(self) style: StyleRefinement,
    pub(self) value: f32,
    pub(self) on_change: Option<Rc<RefCell<ClickHandler>>>,
    pub(self) on_double_click: Option<Rc<RefCell<DoubleClickHandler>>>,
    pub(self) change_interval: Option<Duration>,
    change_policy: ChangePolicy,
    pub(self) preview_formatter: Option<Rc<PreviewFormatter>>,
    original_progress: Option<OriginalProgress>,
}

impl Slider {
    /// 设置元素 id。**交互必需**：拖动状态以此 id 为键（`use_keyed_state`）；没有它时每个鼠标
    /// 处理器都被静默跳过（绘制与光标仍然正常，所以这个故障看不见）。无处理器的滑条
    /// （纯展示条）可以省略。
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn value(mut self, value: f32) -> Self {
        self.value = value;
        self
    }

    pub fn on_change(mut self, func: impl FnMut(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(RefCell::new(func)));
        self
    }

    pub fn on_double_click(mut self, func: impl FnMut(&mut Window, &mut App) + 'static) -> Self {
        self.on_double_click = Some(Rc::new(RefCell::new(func)));
        self
    }

    pub fn preview_formatter(mut self, formatter: impl Fn(f32) -> SharedString + 'static) -> Self {
        self.preview_formatter = Some(Rc::new(formatter));
        self
    }

    /// 开启悬停时间预知气泡（展示格式例如 `02:35` 或 `1:05:12`）。
    pub fn time_preview(self, duration_ms: u64) -> Self {
        if duration_ms > 0 {
            self.preview_formatter(move |ratio: f32| {
                let ms = (ratio as f64 * duration_ms as f64) as u64;
                let secs = ms / 1000;
                let minutes = secs / 60;
                let seconds = secs % 60;
                if minutes >= 60 {
                    let hours = minutes / 60;
                    let mins = minutes % 60;
                    format!("{hours}:{mins:02}:{seconds:02}").into()
                } else {
                    format!("{minutes:02}:{seconds:02}").into()
                }
            })
        } else {
            self
        }
    }

    /// Preview immediately while held; send exactly one value on normal release.
    /// Capture loss cancels without sending any seek.
    pub fn commit_on_release(mut self) -> Self {
        self.change_policy = ChangePolicy::ReleaseOnly;
        self
    }

    /// Apply every changed pointer value while held, including the final value.
    /// No timer or idle redraw; use for live controls whose operation is cheap.
    pub fn live_change(mut self) -> Self {
        self.change_policy = ChangePolicy::Live;
        self
    }

    /// Original QML horizontal ProgressBar: a full interaction surface, thin
    /// aligned track, and independently animated capsule handle. Other slider
    /// users keep their established paint and interaction paths.
    pub fn original_progress(mut self, thickness: f32, bottom: bool, compact: bool, dark: bool, motion_ms: u64) -> Self {
        self.original_progress = Some(OriginalProgress {
            thickness,
            bottom,
            compact,
            dark,
            motion_ms,
            show_handle: true,
            handle_color: None,
        });
        self
    }

    /// Override the capsule handle fill color (e.g. `FloatingPlayer.qml` uses
    /// `#f5f7f8` in dark mode and the accent color in light mode).
    pub fn original_handle_color(mut self, color: Rgba) -> Self {
        if let Some(p) = &mut self.original_progress {
            p.handle_color = Some(color);
        }
        self
    }

    /// Original immersive progress strip has no capsule handle.
    pub fn original_progress_no_handle(mut self) -> Self {
        if let Some(p)=&mut self.original_progress{p.show_handle=false;}self
    }

    pub fn change_interval(mut self, interval: Duration) -> Self {
        self.change_interval = Some(interval);
        self
    }
}

impl Styled for Slider {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl IntoElement for Slider {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Slider {
    type RequestLayoutState = ();

    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        self.id.clone()
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.refine(&self.style);
        (window.request_layout(style, [], cx), ())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        _: &mut App,
    ) -> Self::PrepaintState {
        let hitbox_bounds = if self.original_progress.is_some() {bounds} else {bounds.extend(Edges {
            top: HITBOX_VERTICAL_PAD,
            bottom: HITBOX_VERTICAL_PAD,
            ..Default::default()
        })};

        window.insert_hitbox(hitbox_bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let theme = cx.global::<Theme>();
        let default_background = theme.slider_background;
        let default_foreground = theme.slider_foreground;
        let theme_dark = {
            let bg = theme.background_primary;
            0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
        };

        let track_bounds = if let Some(original)=self.original_progress {
            let h=px(original.thickness).min(bounds.size.height);
            Bounds { origin:point(bounds.origin.x,if original.bottom {bounds.origin.y+bounds.size.height-h}else{bounds.origin.y+(bounds.size.height-h)/2.}), size:size(bounds.size.width,h) }
        } else if f32::from(bounds.size.height) > 8.0 {
            let h = px(5.0).min(bounds.size.height);
            Bounds {
                origin: point(bounds.origin.x, bounds.origin.y + (bounds.size.height - h) / 2.0),
                size: size(bounds.size.width, h),
            }
        } else {
            bounds
        };
        let mut corners = Corners::default();
        corners.refine(&self.style.corner_radii);
        // 绘制前先钳位到轨道的半高/半宽：调用方用 `rounded_full` 做药丸形进度条，其相对半径
        // 解析成一个巨大哨兵值，不钳位时会让 DirectX quad SDF 在整个 quad 上退化成 alpha 0，
        // 也就是滑条完全看不见（沉浸页，2026-09-28）。
        let corner_radii = corners
            .to_pixels(window.rem_size())
            .clamp_radii_for_quad_size(track_bounds.size);

        let mut borders = Edges::default();
        borders.refine(&self.style.border_widths);
        let border_widths = borders.to_pixels(window.rem_size());
        let border_color = self.style.border_color.unwrap_or_default();
        let foreground = self
            .style
            .text
            .color
            .unwrap_or(default_foreground.into_color());
        let prop_value = self.value;

        let paint_fill = move |value: f32, window: &mut Window| {
            let mut inner_bounds = track_bounds;
            inner_bounds.size.width = track_bounds.size.width * value;
            window.paint_quad(quad(
                inner_bounds,
                corner_radii,
                foreground,
                border_widths,
                border_color,
                BorderStyle::Solid,
            ));
        };

        window.set_cursor_style(CursorStyle::PointingHand, hitbox);

        window.paint_quad(quad(
            track_bounds,
            corner_radii,
            self.style
                .background
                .clone()
                .and_then(|v| v.color())
                .unwrap_or(default_background.into()),
            Edges::all(px(0.0)),
            rgb(0x000000),
            BorderStyle::Solid,
        ));

        // 拖动状态，在本次绘制阶段（填充位置）与下面的鼠标处理器之间共享。以滑条 id 为键。
        // 重绘双驱动：拖动/按下期间由鼠标事件路径自 notify（值变化才发，gpui 按帧合并，
        // knob 以显示刷新率跟手——上层的位置量子守卫不拦指针路径），松开后的宽限窗口仍由
        // `on_change` 回调的副作用（引擎回显、设置写入）驱动。空闲播放节奏不受影响：
        // 不拖动时这里零 notify，不重建任何帧泵。
        let drag_entity = self
            .id
            .clone()
            .map(|id| window.use_keyed_state(id, cx, |_, _| SliderDragState::new()));

        // 拖动期间（以及松开后直到引擎回显落地）填充必须来自指尖位置——在线曲目上回显滞后，
        // 否则滑块会在拖动中与松开后往回跳。
        let fill = match drag_entity.as_ref() {
            Some(state) => {
                let state = state.read(cx);
                let echo_pending = state.released_at.is_some_and(|at| {
                    at.elapsed() < ECHO_GRACE
                        && (prop_value - state.drag_value).abs() > ECHO_EPSILON
                });
                if state.dragging || echo_pending {
                    state.drag_value
                } else {
                    prop_value
                }
            }
            None => prop_value,
        };
        paint_fill(fill, window);

        let show_liquid_thumb = match self.original_progress {
            Some(original) => original.show_handle,
            None => self.on_change.is_some(),
        };
        if show_liquid_thumb {
            let hover = hitbox.is_hovered(window);
            let drag = drag_entity.as_ref().is_some_and(|s| s.read(cx).dragging);
            let dark = self.original_progress.map_or(theme_dark, |o| o.dark);
            let compact = self.original_progress.is_some_and(|o| o.compact);
            let motion_ms = self.original_progress.map_or_else(
                || {
                    if crate::util::reduced_motion_enabled(cx) {
                        0
                    } else {
                        crate::util::motion_duration_ms(cx, 150)
                    }
                },
                |o| if o.motion_ms == 0 { 0 } else { o.motion_ms.max(130) },
            );
            let target_hover = if hover || drag { 1.0 } else { 0.0 };
            let target_press = if drag { 1.0 } else { 0.0 };
            let now = Instant::now();
            let (hover_t, press_t, active) = drag_entity.as_ref().map_or(
                (target_hover, target_press, false),
                |entity| {
                    entity.update(cx, |s, _| {
                        let step = |slot: &mut Option<HandleWidth>, target: f32| {
                            let mut m = slot.unwrap_or(HandleWidth {
                                from: target,
                                target,
                                started: now,
                            });
                            let (cur, _) = m.value(now, motion_ms);
                            if (target - m.target).abs() > 1e-4 {
                                m = HandleWidth {
                                    from: cur,
                                    target,
                                    started: now,
                                };
                            }
                            let (val, moving) = m.value(now, motion_ms);
                            *slot = Some(if moving {
                                m
                            } else {
                                HandleWidth {
                                    from: target,
                                    target,
                                    started: now,
                                }
                            });
                            (val, moving)
                        };
                        let (ht, ha) = step(&mut s.hover_t, target_hover);
                        let (pt, pa) = step(&mut s.press_t, target_press);
                        (ht, pt, ha || pa)
                    })
                },
            );
            if active {
                window.request_animation_frame();
            }

            // Apple Liquid Glass droplet capsule: petite at rest (comparable to
            // classic ListenFree handle), subtly lifts on hover, and magnifies
            // into a clear refractive droplet (~17.5×10.5 / ~21×12) when held.
            let (base_w, hover_dw, press_dw, base_h, hover_dh, press_dh) = if compact {
                (11.0_f32, 2.0_f32, 4.5_f32, 6.5_f32, 1.0_f32, 3.0_f32)
            } else {
                (14.0_f32, 2.0_f32, 5.0_f32, 8.0_f32, 1.2_f32, 2.8_f32)
            };
            let w = base_w + hover_dw * hover_t + press_dw * press_t;
            let h = base_h + hover_dh * hover_t + press_dh * press_t;
            let width = px(w);
            let height = px(h);
            let y = track_bounds.origin.y + (track_bounds.size.height - height) / 2.0;
            let center_x = track_bounds.origin.x + track_bounds.size.width * fill;
            let knob = Bounds {
                origin: point(center_x - width / 2.0, y),
                size: size(width, height),
            };
            crate::glass::paint_liquid_glass_thumb(
                window,
                knob,
                height / 2.0,
                dark,
                press_t,
                hover_t,
            );
        }

        // 绘制悬停时间预知气泡与当前位置指示刻度针
        let preview_ratio = if let Some(state_rc) = drag_entity.as_ref() {
            let state = state_rc.read(cx);
            if state.dragging {
                Some(state.drag_value)
            } else if hitbox.is_hovered(window) {
                state.hover_ratio
            } else {
                None
            }
        } else {
            None
        };

        if let (Some(ratio), Some(formatter)) = (preview_ratio, self.preview_formatter.as_ref()) {
            let dark_preview = self.original_progress.map_or(theme_dark, |o| o.dark);
            let preview_text = formatter(ratio);
            let font = window.text_style().font();
            let text_color = if dark_preview {
                hsla(0.0, 0.0, 0.98, 0.96)
            } else {
                hsla(0.6, 0.12, 0.14, 0.96)
            };
            let run = TextRun {
                len: preview_text.len(),
                font,
                color: text_color,
                background_color: None,
                underline: None,
                strikethrough: None,
                letter_spacing: None,
            };
            let shaped = window
                .text_system()
                .shape_line(preview_text, px(11.0), &[run], None);

            let bubble_pad_h = px(9.0);
            let bubble_w = shaped.width + bubble_pad_h * 2.0;
            let bubble_h = px(22.0);
            let cursor_x = track_bounds.origin.x + track_bounds.size.width * ratio;
            let bubble_x = (cursor_x - bubble_w / 2.0)
                .max(track_bounds.origin.x)
                .min(track_bounds.origin.x + track_bounds.size.width - bubble_w);
            let bubble_y = track_bounds.origin.y - bubble_h - px(10.0);

            let bubble_bounds = Bounds {
                origin: point(bubble_x, bubble_y),
                size: size(bubble_w, bubble_h),
            };
            let bubble_radii = Corners::all(bubble_h / 2.0);
            window.paint_drop_shadows(
                bubble_bounds,
                bubble_radii,
                &[crate::glass::pill_shadow(dark_preview)],
            );
            window.paint_backdrop_filter(
                bubble_bounds,
                bubble_radii,
                &crate::glass::Material::GlassPill.filters(),
            );
            window.paint_quad(quad(
                bubble_bounds,
                bubble_radii,
                crate::glass::pill_tint(dark_preview, !dark_preview),
                Edges::all(px(1.0)),
                crate::glass::rim_border(dark_preview),
                BorderStyle::Solid,
            ));

            // 绘制气泡中的时间文本
            let text_origin = point(bubble_x + bubble_pad_h, bubble_y + px(3.5));
            let _ = shaped.paint(text_origin, px(15.0), TextAlign::Left, None, window, cx);

            // 绘制轨道上的清晰高光指示刻度针
            let tick_w = px(1.5);
            let tick_x = (cursor_x - tick_w / 2.0)
                .max(track_bounds.origin.x)
                .min(track_bounds.origin.x + track_bounds.size.width - tick_w);
            window.paint_quad(quad(
                Bounds {
                    origin: point(tick_x, track_bounds.origin.y - px(2.0)),
                    size: size(tick_w, track_bounds.size.height + px(4.0)),
                },
                Corners::all(px(0.75)),
                if dark_preview {
                    Rgba::new(1.0, 1.0, 1.0, 0.82)
                } else {
                    Rgba::new(0.15, 0.20, 0.28, 0.70)
                },
                Edges::all(px(0.0)),
                rgb(0x000000),
                BorderStyle::Solid,
            ));
        }

        debug_assert!(
            self.id.is_some() || (self.on_change.is_none() && self.on_double_click.is_none()),
            "Slider: on_change/on_double_click set without .id() — keyed drag state cannot \
             be created and all mouse handling (click, drag, double-click) silently no-ops; \
             call .id(...) on interactive sliders"
        );
        debug_assert!(
            self.on_double_click.is_none() || self.on_change.is_some(),
            "Slider: on_double_click without on_change is never registered"
        );

        let (Some(func), Some(drag_entity)) = (self.on_change.as_ref(), drag_entity) else {
            return;
        };

        let on_double_click = self.on_double_click.clone();
        let change_interval = self.change_interval;
        let change_policy = self.change_policy;
        let min_interval = change_interval.unwrap_or(DEFAULT_CHANGE_INTERVAL);

        let drag_state_down = drag_entity.clone();
        let hitbox_down = hitbox.clone();
        let func_down = func.clone();

        window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
            if phase != gpui::DispatchPhase::Bubble {
                return;
            }
            if ev.button != MouseButton::Left {
                return;
            }
            if !hitbox_down.is_hovered(window) {
                return;
            }

            window.prevent_default();
            cx.stop_propagation();

            if ev.click_count == 2
                && (on_double_click.is_some() || change_policy == ChangePolicy::Throttled)
            {
                if let Some(on_double_click) = on_double_click.as_ref() {
                    (on_double_click.borrow_mut())(window, cx);
                }
                drag_state_down.update(cx, |state, _| state.dragging = false);
                return;
            }

            let value = normalized_value(ev.position, bounds);

            if change_policy.press() {
                (func_down.borrow_mut())(value, window, cx);
            }
            drag_state_down.update(cx, |state, cx_state| {
                state.dragging = true;
                state.released_at = None;
                state.last_emit = Instant::now();
                state.drag_value = value;
                // 同档内点跳：emit 已发出 seek，但回显要跨过上层量子档才回 notify——
                // 不补这一下，填充在 250ms 内停在旧位置（2026-11-08 修）。
                cx_state.notify();
            });
        });

        let drag_state_move = drag_entity.clone();
        let func_move = func.clone();
        let has_preview = self.preview_formatter.is_some();
        let track_hover_thumb = self.original_progress.map_or(true, |p| p.show_handle);
        let hitbox_move = hitbox.clone();

        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
            if phase != gpui::DispatchPhase::Bubble {
                return;
            }
            let is_hovered = hitbox_move.is_hovered(window);
            let emit = drag_state_move.update(cx, |state, cx_state| {
                let now = Instant::now();
                let mut emit_val = None;
                let mut hover_changed = false;

                if state.dragging {
                    // 防御粘滞拖拽：拖拽期间鼠标捕获被第三方抢走时 WM_CAPTURE
                    // CHANGED 不被处理、MouseUpEvent 永远不到，dragging 会卡在
                    // true——此后松开按钮的普通移动仍持续改音量/跳转定位。OS 的
                    // pressed_button 在捕获丢失后如实报告"无按下键"，据此提前
                    // 结束拖拽（根治需上游处理 WM_CAPTURECHANGED）。
                    if ev.pressed_button.is_none() {
                        state.dragging = false;
                        state.hover_ratio = None;
                        state.released_at = None;
                        cx_state.notify();
                        return None;
                    }
                    let value = normalized_value(ev.position, bounds);
                    let value_changed = state.drag_value != value;
                    state.drag_value = value;
                    state.hover_ratio = Some(value);

                    let due = now.duration_since(state.last_emit) >= min_interval;
                    let emit = change_policy.movement(value_changed, due);
                    if emit {
                        state.last_emit = now;
                    }
                    emit_val = emit.then_some(value);
                    // 拖动期自供帧：不依赖引擎回显穿透上层位置守卫（慢拖/微调时回显
                    // 被量子档吞掉，knob 会冻结成 4Hz 跳步）。值变化才 notify，纯纵向
                    // 移动零开销；gpui 按帧合并，无事件风暴。
                    if value_changed {
                        cx_state.notify();
                    }
                } else if has_preview {
                    if is_hovered {
                        let value = normalized_value(ev.position, bounds);
                        let ratio_diff = state.hover_ratio.map_or(1.0, |old| (old - value).abs());
                        if ratio_diff > 0.001
                            && now.duration_since(state.last_hover_emit)
                                >= Duration::from_millis(20)
                        {
                            state.hover_ratio = Some(value);
                            state.last_hover_emit = now;
                            hover_changed = true;
                        }
                    } else if state.hover_ratio.is_some() {
                        state.hover_ratio = None;
                        hover_changed = true;
                    }
                }

                if track_hover_thumb && state.original_hover != is_hovered {
                    state.original_hover = is_hovered;
                    hover_changed = true;
                }
                if hover_changed {
                    cx_state.notify();
                }

                emit_val
            });

            if let Some(value) = emit {
                (func_move.borrow_mut())(value, window, cx);
            }
        });

        let drag_state_up = drag_entity;
        let func_release = func.clone();
        let flush_on_release = change_interval.is_some();
        let hitbox_up = hitbox.clone();

        window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
            if phase != gpui::DispatchPhase::Bubble {
                return;
            }
            if ev.button != MouseButton::Left {
                return;
            }
            let flushed = drag_state_up.update(cx, |state, cx_state| {
                if !state.dragging {
                    return None;
                }
                let final_value = if change_policy == ChangePolicy::Throttled {
                    state.drag_value
                } else {
                    normalized_value(ev.position, bounds)
                };
                let changed = final_value != state.drag_value;
                state.drag_value = final_value;
                state.released_at = Some(Instant::now());
                state.dragging = false;
                if !hitbox_up.is_hovered(window) {
                    state.hover_ratio = None;
                }
                cx_state.notify();
                change_policy.release(changed, flush_on_release).then_some(final_value)
            });

            if let Some(value) = flushed {
                (func_release.borrow_mut())(value, window, cx);
            }
        });
    }
}

pub fn slider() -> Slider {
    Slider {
        id: None,
        style: StyleRefinement::default(),
        value: 0.0,
        on_change: None,
        on_double_click: None,
        change_interval: None,
        change_policy: ChangePolicy::default(),
        preview_formatter: None,
        original_progress:None,
    }
}

#[cfg(test)]
mod commit_policy_tests {
    use super::{ChangePolicy,HandleWidth};
    #[test]
    fn original_progress_handle_has_exact_endpoints_and_no_idle_animation() {
        let start=std::time::Instant::now();
        let motion=HandleWidth{from:10.,target:12.,started:start};
        let (mid,moving)=motion.value(start+std::time::Duration::from_millis(40),120);
        assert!(mid>11.5&&mid<12.&&moving);
        assert_eq!(motion.value(start+std::time::Duration::from_millis(120),120),(12.,false));
        assert_eq!(motion.value(start+std::time::Duration::from_secs(5),120),(12.,false));
        assert_eq!(motion.value(start,0),(12.,false));
        let steady=HandleWidth{from:10.,target:10.,started:start};
        assert_eq!(steady.value(start,120),(10.,false));
        // Mid-flight retarget reverses continuously from the sampled on-screen width.
        let reversed = HandleWidth { from: mid, target: 10., started: start + std::time::Duration::from_millis(40) };
        let (rev_start, rev_moving) = reversed.value(start + std::time::Duration::from_millis(40), 120);
        assert!((rev_start - mid).abs() < 1e-5 && rev_moving);
        assert_eq!(reversed.value(start + std::time::Duration::from_millis(160), 120), (10., false));
    }

    #[test]
    fn seek_is_preview_only_until_release() {
        let policy = ChangePolicy::ReleaseOnly;
        assert!(!policy.press());
        assert!(!policy.movement(true, false));
        assert!(!policy.movement(true, true));
        assert!(policy.release(false, false));
        assert!(policy.release(true, true));
    }

    #[test]
    fn live_volume_emits_changed_value_before_release() {
        let policy = ChangePolicy::Live;
        assert!(policy.press());
        assert!(policy.movement(true, false));
        assert!(!policy.movement(false, true));
        assert!(!policy.release(false, false));
        assert!(policy.release(true, false));
    }

    #[test]
    fn existing_throttle_contract_is_unchanged() {
        let policy = ChangePolicy::Throttled;
        assert!(policy.press());
        assert!(!policy.movement(true, false));
        assert!(policy.movement(true, true));
        assert!(policy.release(false, true));
        assert!(!policy.release(true, false));
    }
}
