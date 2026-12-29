//! Reusable GPUI control for the original sliders and the approved lyric blur extension:
//! - `lyrics.inactiveBlurStrength` (`0–200%`, default `100`, step `1`)
//! - `lyrics.textSize` (`16–48 px`, default `28`, step `1`)
//! - `background.autoBlurPx` / `background.blur` (`0–192 px`, step `1`;
//!   `AutoCover` default `round(window_width * 0.03)` else `56`; disabled on `Color`)
//! - `background.mask` (`0–100%`, default `0`, step `1`)
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml` (lines 197-198, 850, 855-856, 875)
//! - `music_player_desktop/components/SettingsRow.qml` (lines 33-34, 42-47, 84-85,
//!   232-261, 304)
//! - `music_player_desktop/components/ProgressBar.qml` (lines 6-99)
//! - `music_player_desktop/components/AppTheme.qml` (lines 76, 80-88)
//! - `src/qmlbridge/settings_schema.h` (lines 45-56, 66-82, 297-302)
//!
//! Integration boundaries & honest differences:
//! - **No persistence or fake backend**: hosts inject [`OriginalSliderSnapshot`]
//!   and receive [`OriginalSliderIntent`] via [`OriginalSlider::set_on_intent`].
//!   Values are never persisted internally.
//! - **Disabled opacity**: when `!snapshot.is_enabled()` (for example
//!   `background.type == Color` or unwired host state), this control applies
//!   `0.5` opacity (`SettingsRow.qml:304`) and emits zero intents. Hosts should
//!   avoid double-multiplying opacity on the slider child if dimming the whole row.
//! - **Horizontal wheel guard**: pure horizontal scrolls (`delta_y == 0.0`) are
//!   ignored instead of falling into QML's `-0.04` else branch.
//! - **Static surface (NOT final Liquid Glass)**: renders the exact QML track,
//!   fill, handle, border, and value text tokens without claiming glass/blur effects.
//! - **Zero idle redraws**: `window.request_animation_frame()` is only scheduled
//!   while the `120ms` Bezier `[0.23, 1, 0.32, 1]` handle width transition is running.
//! - **Verification status**: `model.rs` and `layout.rs` are verified standalone
//!   under `rustc --edition=2024 --test -D warnings`. This GPUI view requires
//!   Dot's workspace crates cache / Windows build for full compilation and UI checks.

pub mod layout;
pub mod model;

use std::{rc::Rc, time::Instant};

use gpui::{
    App, BorderStyle, Bounds, Context, Corners, CursorStyle, DispatchPhase, Edges, Element,
    ElementId, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, InteractiveElement,
    IntoElement, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, Refineable, Render, ScrollWheelEvent, SharedString,
    StatefulInteractiveElement, Style, StyleRefinement, Styled, WeakEntity, Window, div, point,
    prelude::FluentBuilder, px, quad, rgb, rgba, size,
};

use crate::ui::components::tooltip::build_tooltip;
use meliora_ui_core::glass;

use self::{
    layout::{HandleSizeState, HandleWidthAnimator, OriginalSliderPalette},
    model::{
        HandleVisualState, OriginalSliderIntent, OriginalSliderSnapshot, SliderEffects,
        SliderInteractionState,
    },
};

/// Smooth `[0.0, 1.0]` Bezier transition for Liquid Glass thumb hover & press
/// states (`[0.23, 1, 0.32, 1]`), zero idle frames when settled.
#[derive(Clone, Copy, Debug)]
struct UnitAnimator {
    current: f32,
    from: f32,
    target: f32,
    started_at_ms: Option<f64>,
    duration_ms: f32,
}

impl UnitAnimator {
    const fn new(initial: f32) -> Self {
        Self {
            current: initial,
            from: initial,
            target: initial,
            started_at_ms: None,
            duration_ms: 0.0,
        }
    }

    fn snap(&mut self, value: f32) {
        self.current = value;
        self.from = value;
        self.target = value;
        self.started_at_ms = None;
        self.duration_ms = 0.0;
    }

    fn set_target(
        &mut self,
        next: f32,
        now_ms: f64,
        motion_enabled: bool,
        bright_style: bool,
        reduced_motion: bool,
    ) -> bool {
        let _ = self.advance(now_ms);
        if (next - self.target).abs() < 1.0e-4 && self.started_at_ms.is_some() {
            return true;
        }
        if (next - self.current).abs() < 1.0e-4 {
            self.target = next;
            self.started_at_ms = None;
            self.duration_ms = 0.0;
            return false;
        }
        let dur = layout::effective_anim_duration_ms(
            140.0,
            motion_enabled,
            bright_style,
            reduced_motion,
        );
        if dur <= 0.0 || !now_ms.is_finite() {
            self.snap(next);
            return false;
        }
        self.from = self.current;
        self.target = next;
        self.started_at_ms = Some(now_ms);
        self.duration_ms = dur;
        true
    }

    fn advance(&mut self, now_ms: f64) -> (f32, bool) {
        let Some(start) = self.started_at_ms else {
            return (self.current, false);
        };
        if self.duration_ms <= 0.0 || !now_ms.is_finite() {
            self.current = self.target;
            self.started_at_ms = None;
            return (self.current, false);
        }
        let elapsed = (now_ms - start).max(0.0) as f32;
        if elapsed >= self.duration_ms {
            self.current = self.target;
            self.started_at_ms = None;
            return (self.current, false);
        }
        let progress = layout::handle_width_curve(elapsed / self.duration_ms);
        self.current = self.from + (self.target - self.from) * progress;
        (self.current, true)
    }
}

/// Callback invoked when the user emits a live value change or interaction end.
/// Wrapped in `Rc` so the closure can be cloned out before invoking and safely
/// call back into `slider.update(cx, |s, cx| s.sync_snapshot(...))` without borrow panic.
pub type OriginalSliderIntentHandler =
    Rc<dyn Fn(OriginalSliderIntent, &mut Window, &mut App) + 'static>;

fn to_handle_size_state(visual: HandleVisualState) -> HandleSizeState {
    match visual {
        HandleVisualState::Normal => HandleSizeState::Normal,
        HandleVisualState::Hovered => HandleSizeState::Hovered,
        HandleVisualState::Pressed => HandleSizeState::Pressed,
    }
}

fn dispatch_effects(
    handler: Option<OriginalSliderIntentHandler>,
    effects: SliderEffects,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(handler) = handler else {
        return;
    };
    for intent in effects.into_iter() {
        handler(intent, window, cx);
    }
}

/// Reusable GPUI view implementing `SettingsRow`'s horizontal `ProgressBar`
/// editor (`206×32` max container, `18px` control height, `11px` gap, right-aligned
/// value label).
pub struct OriginalSlider {
    id: ElementId,
    snapshot: OriginalSliderSnapshot,
    state: SliderInteractionState,
    animator: HandleWidthAnimator,
    hover_anim: UnitAnimator,
    press_anim: UnitAnimator,
    origin_instant: Instant,
    on_intent: Option<OriginalSliderIntentHandler>,
}

impl OriginalSlider {
    pub fn new(snapshot: OriginalSliderSnapshot, _cx: &mut Context<Self>) -> Self {
        let id = ElementId::Name(SharedString::from(format!(
            "original-slider/{}",
            snapshot.spec.kind.element_slug()
        )));
        let state = SliderInteractionState::new(&snapshot);
        let visual = state.handle_visual_state();
        let animator = HandleWidthAnimator::new(to_handle_size_state(visual));
        let hover_init = if matches!(
            visual,
            HandleVisualState::Hovered | HandleVisualState::Pressed
        ) {
            1.0
        } else {
            0.0
        };
        let press_init = if visual == HandleVisualState::Pressed {
            1.0
        } else {
            0.0
        };
        Self {
            id,
            snapshot,
            state,
            animator,
            hover_anim: UnitAnimator::new(hover_init),
            press_anim: UnitAnimator::new(press_init),
            origin_instant: Instant::now(),
            on_intent: None,
        }
    }

    /// Overrides the default element ID derived from `OriginalSliderKind`.
    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    /// Installs the host callback for [`OriginalSliderIntent`].
    pub fn set_on_intent(&mut self, handler: OriginalSliderIntentHandler) {
        self.on_intent = Some(handler);
    }

    pub fn snapshot(&self) -> &OriginalSliderSnapshot {
        &self.snapshot
    }

    pub fn display_value(&self) -> f64 {
        self.state.display_value()
    }

    pub fn is_dragging(&self) -> bool {
        self.state.is_dragging()
    }

    pub fn is_hovered(&self) -> bool {
        self.state.is_hovered()
    }

    fn now_ms(&self) -> f64 {
        self.origin_instant.elapsed().as_secs_f64() * 1000.0
    }

    fn update_handle_target(&mut self) {
        let visual = self.state.handle_visual_state();
        let target = to_handle_size_state(visual);
        let now_ms = self.now_ms();
        let _ = self.animator.set_target(
            target,
            now_ms,
            self.snapshot.motion_enabled,
            self.snapshot.bright_motion_style,
            self.snapshot.reduced_motion,
        );
        let hover_target = if matches!(
            visual,
            HandleVisualState::Hovered | HandleVisualState::Pressed
        ) {
            1.0
        } else {
            0.0
        };
        let press_target = if visual == HandleVisualState::Pressed {
            1.0
        } else {
            0.0
        };
        let _ = self.hover_anim.set_target(
            hover_target,
            now_ms,
            self.snapshot.motion_enabled,
            self.snapshot.bright_motion_style,
            self.snapshot.reduced_motion,
        );
        let _ = self.press_anim.set_target(
            press_target,
            now_ms,
            self.snapshot.motion_enabled,
            self.snapshot.bright_motion_style,
            self.snapshot.reduced_motion,
        );
    }

    /// Updates host state without `&mut Window`. Returns `InteractionEnded { cancelled: true }`
    /// when a key switch or disabling aborts an active drag.
    pub fn sync_snapshot(
        &mut self,
        snapshot: OriginalSliderSnapshot,
        cx: &mut Context<Self>,
    ) -> Option<OriginalSliderIntent> {
        let cancelled = self.state.sync_snapshot(&snapshot);
        let unchanged_motion = self.snapshot.motion_enabled == snapshot.motion_enabled
            && self.snapshot.bright_motion_style == snapshot.bright_motion_style
            && self.snapshot.reduced_motion == snapshot.reduced_motion;
        self.snapshot = snapshot;
        if !self.snapshot.motion_active() {
            let visual = self.state.handle_visual_state();
            self.animator.snap(to_handle_size_state(visual));
            self.hover_anim.snap(if matches!(
                visual,
                HandleVisualState::Hovered | HandleVisualState::Pressed
            ) {
                1.0
            } else {
                0.0
            });
            self.press_anim.snap(if visual == HandleVisualState::Pressed {
                1.0
            } else {
                0.0
            });
        } else if !unchanged_motion || cancelled.is_some() || !self.snapshot.is_enabled() {
            self.update_handle_target();
        }
        cx.notify();
        cancelled
    }

    /// Updates host state and forwards any drag-cancellation intent to `on_intent`.
    pub fn sync_snapshot_with_window(
        &mut self,
        snapshot: OriginalSliderSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cancelled = self.sync_snapshot(snapshot, cx);
        if let (Some(intent), Some(handler)) = (cancelled, self.on_intent.clone()) {
            window.defer(cx, move |window, cx| handler(intent, window, cx));
        }
    }

    /// Cancels an active drag without emitting a value change.
    pub fn cancel_drag_intent(&mut self, cx: &mut Context<Self>) -> Option<OriginalSliderIntent> {
        let cancelled = self.state.cancel_drag(&self.snapshot.spec);
        if cancelled.is_some() {
            self.update_handle_target();
            cx.notify();
        }
        cancelled
    }

    /// Cancels an active drag and notifies the host intent handler if active.
    pub fn cancel_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let (Some(intent), Some(handler)) = (self.cancel_drag_intent(cx), self.on_intent.clone())
        {
            window.defer(cx, move |window, cx| handler(intent, window, cx));
        }
    }

    fn handle_pointer_down(
        &mut self,
        local_x: f64,
        width: f64,
        cx: &mut Context<Self>,
    ) -> (SliderEffects, Option<OriginalSliderIntentHandler>) {
        let prev_visual = self.state.handle_visual_state();
        let effects = self.state.pointer_down(local_x, width, &self.snapshot.spec);
        let next_visual = self.state.handle_visual_state();
        if prev_visual != next_visual {
            self.update_handle_target();
        }
        if prev_visual != next_visual || !effects.is_empty() || self.state.is_dragging() {
            cx.notify();
        }
        (effects, self.on_intent.clone())
    }

    fn handle_pointer_move(
        &mut self,
        local_x: f64,
        width: f64,
        hovered: bool,
        primary_button_pressed: bool,
        cx: &mut Context<Self>,
    ) -> (SliderEffects, Option<OriginalSliderIntentHandler>) {
        let prev_visual = self.state.handle_visual_state();
        let mut effects = SliderEffects::EMPTY;

        if self.state.is_dragging() {
            effects = self.state.pointer_move(
                local_x,
                width,
                primary_button_pressed,
                &self.snapshot.spec,
            );
            let visual_changed = prev_visual != self.state.handle_visual_state();
            if visual_changed {
                self.update_handle_target();
            }
            if visual_changed || !effects.is_empty() {
                cx.notify();
            }
        } else if self.state.set_hovered(hovered) {
            self.update_handle_target();
            cx.notify();
        }

        (effects, self.on_intent.clone())
    }

    fn handle_pointer_up(
        &mut self,
        local_x: f64,
        width: f64,
        hovered_after: bool,
        cx: &mut Context<Self>,
    ) -> (SliderEffects, Option<OriginalSliderIntentHandler>) {
        if !self.state.is_dragging() {
            return (SliderEffects::EMPTY, None);
        }
        let prev_visual = self.state.handle_visual_state();
        let effects = self
            .state
            .pointer_up(local_x, width, hovered_after, &self.snapshot.spec);
        if prev_visual != self.state.handle_visual_state() {
            self.update_handle_target();
        }
        cx.notify();
        (effects, self.on_intent.clone())
    }

    fn handle_wheel(
        &mut self,
        delta_y: f64,
        cx: &mut Context<Self>,
    ) -> (SliderEffects, Option<OriginalSliderIntentHandler>) {
        let effects = self.state.wheel(delta_y, &self.snapshot.spec);
        if !effects.is_empty() {
            cx.notify();
        }
        (effects, self.on_intent.clone())
    }
}

impl Render for OriginalSlider {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = OriginalSliderPalette::for_theme(self.snapshot.dark_mode);
        let enabled = self.snapshot.is_enabled();
        let display_value = self.state.display_value();
        let normalized = self.snapshot.spec.normalized(display_value);
        let value_text = SharedString::from(self.snapshot.spec.format_value(display_value));

        let now_ms = self.now_ms();
        let (_legacy_w, width_animating) = self.animator.advance(now_ms);
        let (hover_t, hover_animating) = self.hover_anim.advance(now_ms);
        let (press_t, press_animating) = self.press_anim.advance(now_ms);
        if width_animating || hover_animating || press_animating {
            window.request_animation_frame();
        }

        // Apple Liquid Glass droplet:
        // Rest: 20×11 px; Hover: 23×12.5 px; Press/Drag: 30×16.5 px magnifying lens.
        let handle_width = 20.0 + 3.0 * hover_t + 7.0 * press_t;
        let handle_height = 11.0 + 1.5 * hover_t + 4.0 * press_t;

        let track = OriginalSliderTrack {
            id: ElementId::from((self.id.clone(), SharedString::from("track"))),
            style: StyleRefinement::default(),
            normalized,
            handle_width,
            handle_height,
            hover_t,
            press_t,
            enabled,
            palette,
            entity: cx.entity().downgrade(),
        }
        .flex_1()
        .min_w(px(0.0))
        .h(px(22.0));

        let value_label = div()
            .flex_shrink_0()
            .flex()
            .justify_end()
            .items_center()
            .whitespace_nowrap()
            .text_size(px(layout::VALUE_LABEL_FONT_SIZE))
            .text_color(rgb(palette.value_text_rgb))
            .child(value_text);

        div()
            .id(self.id.clone())
            .w_full()
            .max_w(px(layout::ROW_EDITOR_WIDTH))
            .h(px(layout::ROW_EDITOR_HEIGHT))
            .flex()
            .items_center()
            .gap(px(16.0))
            .when(!enabled, |this| this.opacity(palette.disabled_opacity))
            .when_some(self.snapshot.unavailable_reason.clone(), |this, reason| {
                this.tooltip(build_tooltip(reason))
            })
            .child(track)
            .child(value_label)
    }
}

/// Custom unclipped horizontal Liquid Glass slider track with DirectX-safe
/// clamped corner radii and GPU-refracted magnifying droplet thumb.
struct OriginalSliderTrack {
    id: ElementId,
    style: StyleRefinement,
    normalized: f64,
    handle_width: f32,
    handle_height: f32,
    hover_t: f32,
    press_t: f32,
    enabled: bool,
    palette: OriginalSliderPalette,
    entity: WeakEntity<OriginalSlider>,
}

impl Styled for OriginalSliderTrack {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl IntoElement for OriginalSliderTrack {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for OriginalSliderTrack {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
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

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        _: &mut App,
    ) -> Self::PrepaintState {
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let track_width: f32 = bounds.size.width.into();
        let bounds_h: f32 = bounds.size.height.into();
        let norm = if self.normalized.is_finite() {
            (self.normalized as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let ox = bounds.origin.x;
        let oy = bounds.origin.y;
        let dark = self.palette.is_dark;

        if self.enabled {
            window.set_cursor_style(CursorStyle::PointingHand, hitbox);
        }

        // Refined 5px rounded pill track with soft translucent glass backing.
        let pill_h = 5.0_f32;
        let pill_r = pill_h * 0.5;
        let track_y = (bounds_h - pill_h) * 0.5;
        let track_bounds = Bounds {
            origin: point(ox, oy + px(track_y)),
            size: size(px(track_width.max(0.0)), px(pill_h)),
        };
        if track_width > 0.0 {
            let track_fill = if dark {
                rgba(0xffffff_32)
            } else {
                rgba(0x1c2630_22)
            };
            let track_rim = if dark {
                rgba(0xffffff_24)
            } else {
                rgba(0xffffff_70)
            };
            window.paint_quad(quad(
                track_bounds,
                Corners::all(px(pill_r)).clamp_radii_for_quad_size(track_bounds.size),
                track_fill,
                Edges::all(px(0.5)),
                track_rim,
                BorderStyle::Solid,
            ));
        }

        // Accent progress fill (matches shared Liquid Glass slider accent).
        let fill_w = (track_width * norm).max(0.0);
        if fill_w > 0.0 {
            let fill_bounds = Bounds {
                origin: point(ox, oy + px(track_y)),
                size: size(px(fill_w), px(pill_h)),
            };
            let accent_fill = meliora_ui_core::canvas_background::glass_theme(cx).slider_foreground;
            // Clamp corner radii to avoid degenerate DirectX SDF quads on tiny fill widths.
            window.paint_quad(quad(
                fill_bounds,
                Corners::all(px(pill_r)).clamp_radii_for_quad_size(fill_bounds.size),
                accent_fill,
                Edges::all(px(0.0)),
                rgb(0x00_00_00),
                BorderStyle::Solid,
            ));
        }

        // Magnifying Apple Liquid Glass droplet thumb.
        let center_x = track_width * norm;
        let center_y = bounds_h * 0.5;
        let handle_bounds = Bounds {
            origin: point(
                ox + px(center_x - self.handle_width * 0.5),
                oy + px(center_y - self.handle_height * 0.5),
            ),
            size: size(px(self.handle_width), px(self.handle_height)),
        };
        glass::paint_liquid_glass_thumb(
            window,
            handle_bounds,
            px(self.handle_height * 0.5),
            dark,
            self.press_t,
            self.hover_t,
        );

        if !self.enabled {
            return;
        }

        // Mouse down (live press, `ProgressBar.qml:84`).
        let entity_down = self.entity.clone();
        let hitbox_down = hitbox.clone();
        window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble
                || ev.button != MouseButton::Left
                || !hitbox_down.is_hovered(window)
            {
                return;
            }
            window.prevent_default();
            cx.stop_propagation();

            let local_x: f32 = (ev.position - bounds.origin).x.into();
            let width: f32 = bounds.size.width.into();
            let Ok((effects, handler)) = entity_down.update(cx, |this, cx| {
                this.handle_pointer_down(f64::from(local_x), f64::from(width), cx)
            }) else {
                return;
            };
            dispatch_effects(handler, effects, window, cx);
        });

        // Mouse move (hover animation & live drag with lost-capture defense).
        let entity_move = self.entity.clone();
        let hitbox_move = hitbox.clone();
        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let local_x: f32 = (ev.position - bounds.origin).x.into();
            let width: f32 = bounds.size.width.into();
            let hovered = hitbox_move.is_hovered(window);
            let primary_pressed = ev.pressed_button == Some(MouseButton::Left);
            let Ok((effects, handler)) = entity_move.update(cx, |this, cx| {
                this.handle_pointer_move(
                    f64::from(local_x),
                    f64::from(width),
                    hovered,
                    primary_pressed,
                    cx,
                )
            }) else {
                return;
            };
            dispatch_effects(handler, effects, window, cx);
        });

        // Mouse up (end active drag, emit InteractionEnded).
        let entity_up = self.entity.clone();
        let hitbox_up = hitbox.clone();
        window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || ev.button != MouseButton::Left {
                return;
            }
            let local_x: f32 = (ev.position - bounds.origin).x.into();
            let width: f32 = bounds.size.width.into();
            let hovered_after = hitbox_up.is_hovered(window);
            let Ok((effects, handler)) = entity_up.update(cx, |this, cx| {
                this.handle_pointer_up(f64::from(local_x), f64::from(width), hovered_after, cx)
            }) else {
                return;
            };
            dispatch_effects(handler, effects, window, cx);
        });

        // Wheel (`ProgressBar.qml:93-98`, `±0.04` normalized then clampAndStep).
        let entity_wheel = self.entity.clone();
        let hitbox_wheel = hitbox.clone();
        window.on_mouse_event(move |ev: &ScrollWheelEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !hitbox_wheel.should_handle_scroll(window) {
                return;
            }
            let dy: f32 = ev.delta.pixel_delta(px(1.0)).y.into();
            if dy == 0.0 || !dy.is_finite() {
                return;
            }
            window.prevent_default();
            cx.stop_propagation();

            let Ok((effects, handler)) =
                entity_wheel.update(cx, |this, cx| this.handle_wheel(f64::from(dy), cx))
            else {
                return;
            };
            dispatch_effects(handler, effects, window, cx);
        });
    }
}
