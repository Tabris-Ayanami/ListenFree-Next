//! Reusable GPUI control for the three original ListenFree settings sliders:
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

use self::{
    layout::{HandleSizeState, HandleWidthAnimator, OriginalSliderPalette},
    model::{
        HandleVisualState, OriginalSliderIntent, OriginalSliderSnapshot, SliderEffects,
        SliderInteractionState,
    },
};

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
        let animator = HandleWidthAnimator::new(to_handle_size_state(state.handle_visual_state()));
        Self {
            id,
            snapshot,
            state,
            animator,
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
        let target = to_handle_size_state(self.state.handle_visual_state());
        let now_ms = self.now_ms();
        let _ = self.animator.set_target(
            target,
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
            self.animator
                .snap(to_handle_size_state(self.state.handle_visual_state()));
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

        let (handle_width, still_animating) = self.animator.advance(self.now_ms());
        if still_animating {
            window.request_animation_frame();
        }
        let handle_height = to_handle_size_state(self.state.handle_visual_state()).target_height();

        let track = OriginalSliderTrack {
            id: ElementId::from((self.id.clone(), SharedString::from("track"))),
            style: StyleRefinement::default(),
            normalized,
            handle_width,
            handle_height,
            enabled,
            palette,
            entity: cx.entity().downgrade(),
        }
        .flex_1()
        .min_w(px(0.0))
        .h(px(layout::SLIDER_CONTROL_HEIGHT));

        let value_label = div()
            .flex_shrink_0()
            .flex()
            .justify_end()
            .items_center()
            .whitespace_nowrap()
            .text_size(px(layout::VALUE_LABEL_FONT_SIZE))
            .text_color(rgb(palette.value_text_rgb))
            .when(cfg!(target_os = "windows"), |this| {
                this.font_family(layout::VALUE_LABEL_FONT_FAMILY)
            })
            .child(value_text);

        div()
            .id(self.id.clone())
            .w_full()
            .max_w(px(layout::ROW_EDITOR_WIDTH))
            .h(px(layout::ROW_EDITOR_HEIGHT))
            .flex()
            .items_center()
            .gap(px(layout::SLIDER_VALUE_GAP))
            .when(!enabled, |this| this.opacity(palette.disabled_opacity))
            .when_some(self.snapshot.unavailable_reason.clone(), |this, reason| {
                this.tooltip(build_tooltip(reason))
            })
            .child(track)
            .child(value_label)
    }
}

/// Custom unclipped horizontal `ProgressBar` element preserving exact QML
/// track/fill/handle geometry and DirectX-safe clamped corner radii.
struct OriginalSliderTrack {
    id: ElementId,
    style: StyleRefinement,
    normalized: f64,
    handle_width: f32,
    handle_height: f32,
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
        _cx: &mut App,
    ) {
        let track_width: f32 = bounds.size.width.into();
        let geom = layout::compute_slider_geometry(
            track_width,
            self.normalized,
            self.handle_width,
            self.handle_height,
        );
        let ox = bounds.origin.x;
        let oy = bounds.origin.y;

        if self.enabled {
            window.set_cursor_style(CursorStyle::PointingHand, hitbox);
        }

        // Track (`ProgressBar.qml:39-48`, `SettingsRow.qml:244`).
        let track_bounds = Bounds {
            origin: point(ox + px(geom.track.x), oy + px(geom.track.y)),
            size: size(px(geom.track.width), px(geom.track.height)),
        };
        if geom.track.width > 0.0 {
            window.paint_quad(quad(
                track_bounds,
                Corners::all(px(layout::TRACK_RADIUS)).clamp_radii_for_quad_size(track_bounds.size),
                rgb(self.palette.track_rgb),
                Edges::all(px(0.0)),
                rgb(0x00_00_00),
                BorderStyle::Solid,
            ));
        }

        // Fill (`ProgressBar.qml:49-57`, `SettingsRow.qml:245`).
        if geom.fill.width > 0.0 {
            let fill_bounds = Bounds {
                origin: point(ox + px(geom.fill.x), oy + px(geom.fill.y)),
                size: size(px(geom.fill.width), px(geom.fill.height)),
            };
            // Clamp corner radii to avoid degenerate DirectX SDF quads on tiny fill widths.
            window.paint_quad(quad(
                fill_bounds,
                Corners::all(px(layout::TRACK_RADIUS)).clamp_radii_for_quad_size(fill_bounds.size),
                rgb(self.palette.fill_rgb),
                Edges::all(px(0.0)),
                rgb(0x00_00_00),
                BorderStyle::Solid,
            ));
        }

        // Handle (`ProgressBar.qml:58-68`, `SettingsRow.qml:246`).
        let handle_bounds = Bounds {
            origin: point(ox + px(geom.handle.x), oy + px(geom.handle.y)),
            size: size(px(geom.handle.width), px(geom.handle.height)),
        };
        window.paint_quad(quad(
            handle_bounds,
            Corners::all(px(geom.handle_radius)).clamp_radii_for_quad_size(handle_bounds.size),
            rgb(self.palette.handle_rgb),
            Edges::all(px(layout::HANDLE_BORDER_WIDTH)),
            rgba(self.palette.handle_border_rgba),
            BorderStyle::Solid,
        ));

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
