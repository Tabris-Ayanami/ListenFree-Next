//! Direct SettingsSwitch.qml / SettingsCheckBox.qml semantics upgraded to
//! Apple iOS 26 Liquid Glass switches and checkboxes.
//! The existing Settings model remains the owner of every checked value.
use gpui::{
    AnyElement, App, BorderStyle, Bounds, Corners, Edges, Element, ElementId, GlobalElementId,
    InspectorElementId, InteractiveElement, IntoElement, LayoutId, MouseButton, ParentElement,
    Pixels, Refineable, Role, Rgba, StatefulInteractiveElement, Style, StyleRefinement, Styled,
    Toggled, Window, div, point, prelude::FluentBuilder, px, quad, rgb, rgba, size,
};
use meliora_ui_core::{
    components::icons::{CHECK, icon},
    glass,
};
use std::time::{Duration, Instant};

/// Computes `(left, top, width, height)` for an iOS 26 Liquid Glass toggle
/// switch knob on a `48 × 26 px` track. At rest the knob is `22 × 22`; on press
/// it elongates to `28 × 23` shifting smoothly toward the center of the track.
pub(super) fn liquid_switch_knob_bounds(progress: f32, press_t: f32) -> (f32, f32, f32, f32) {
    let p = progress.clamp(0.0, 1.0);
    let pt = press_t.clamp(0.0, 1.0);
    let width = 22.0 + 6.0 * pt;
    let height = 22.0 + 1.0 * pt;
    let top = 2.0 - 0.5 * pt;
    let rest_x = 2.0 + 22.0 * p;
    let left = rest_x - (width - 22.0) * p + (p - 0.5) * pt;
    (left, top, width, height)
}

/// Reusable GPU-refracted Liquid Glass knob element for toggle switches.
/// Luminous pearlescent glass capsule at rest; clears into a magnifying Liquid
/// Glass lens on press so the active track bends cleanly through the knob.
pub(super) struct LiquidGlassKnob {
    style: StyleRefinement,
    dark: bool,
    press_t: f32,
    hover_t: f32,
}

pub(super) fn liquid_glass_switch_knob(dark: bool, press_t: f32, hover_t: f32) -> LiquidGlassKnob {
    LiquidGlassKnob {
        style: StyleRefinement::default(),
        dark,
        press_t: press_t.clamp(0.0, 1.0),
        hover_t: hover_t.clamp(0.0, 1.0),
    }
}

impl Styled for LiquidGlassKnob {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl IntoElement for LiquidGlassKnob {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for LiquidGlassKnob {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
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
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Window,
        _: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        _: &mut App,
    ) {
        let radius = bounds.size.height / 2.0;
        glass::paint_liquid_glass_thumb(
            window,
            bounds,
            radius,
            self.dark,
            self.press_t,
            self.hover_t,
        );
        // Subtle pearlescent white sheen at rest that dissolves cleanly as
        // `press_t -> 1.0` into a crystal-clear magnifying Liquid Glass lens.
        let rest_sheen = (1.0 - self.press_t).clamp(0.0, 1.0);
        if rest_sheen > 0.01 {
            let inset = px(1.0);
            let w = (bounds.size.width - inset * 2.0).max(px(0.0));
            let h = (bounds.size.height - inset * 2.0).max(px(0.0));
            if f32::from(w) > 0.0 && f32::from(h) > 0.0 {
                let inner_bounds = Bounds {
                    origin: point(bounds.origin.x + inset, bounds.origin.y + inset),
                    size: size(w, h),
                };
                let inner_radii =
                    Corners::all(h / 2.0).clamp_radii_for_quad_size(inner_bounds.size);
                let alpha = rest_sheen * if self.dark { 0.34 } else { 0.30 };
                window.paint_quad(quad(
                    inner_bounds,
                    inner_radii,
                    Rgba::new(1.0, 1.0, 1.0, alpha),
                    Edges::all(px(0.0)),
                    rgb(0x000000),
                    BorderStyle::Solid,
                ));
            }
        }
    }
}

/// Translucent Liquid Glass track color for a `48 × 26 px` switch, blending
/// smoothly from translucent glass off-state to vibrant Apple green when on.
pub(super) fn liquid_switch_track_color(base: Rgba, progress: f32, dark: bool) -> Rgba {
    let p = progress.clamp(0.0, 1.0);
    let off_alpha = if dark { 0.56 } else { 0.44 };
    let on_alpha = 0.96;
    Rgba::new(
        base.red,
        base.green,
        base.blue,
        off_alpha + (on_alpha - off_alpha) * p,
    )
}

pub(super) fn liquid_switch_track_border(checked_progress: f32, dark: bool) -> Rgba {
    let p = checked_progress.clamp(0.0, 1.0);
    if dark {
        Rgba::new(1.0, 1.0, 1.0, 0.22 - 0.08 * p)
    } else {
        Rgba::new(0.11, 0.15, 0.19, 0.12 * (1.0 - p))
    }
}

struct SwitchPointerState {
    hovered: bool,
    pressed: bool,
    hover_t: Track<1>,
    press_t: Track<1>,
}

impl SwitchPointerState {
    fn new() -> Self {
        Self {
            hovered: false,
            pressed: false,
            hover_t: Track::new([0.0]),
            press_t: Track::new([0.0]),
        }
    }

    fn step(&mut self, now: Instant, hover_ms: u64, press_ms: u64) -> (f32, f32, bool) {
        let hover_target = if self.hovered || self.pressed { 1.0 } else { 0.0 };
        let press_target = if self.pressed { 1.0 } else { 0.0 };
        let [ht] = self.hover_t.step(
            now,
            [hover_target],
            Duration::from_millis(hover_ms),
            true,
        );
        let [pt] = self.press_t.step(
            now,
            [press_target],
            Duration::from_millis(press_ms),
            true,
        );
        (ht, pt, self.hover_t.active.is_some() || self.press_t.active.is_some())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ToggleKind {
    Switch,
    Check,
}

fn accent(dark: bool) -> u32 {
    if dark { 0xb5bdc5 } else { 0x58636d }
}

fn background(kind: ToggleKind, checked: bool, dark: bool) -> u32 {
    match (kind, checked, dark) {
        (ToggleKind::Switch, true, _) => 0x34c759,
        (ToggleKind::Switch, false, true) => 0x59636c,
        (ToggleKind::Switch, false, false) => 0xc7c9cc,
        (ToggleKind::Check, true, _) => accent(dark),
        (ToggleKind::Check, false, true) => 0x46515a,
        (ToggleKind::Check, false, false) => 0xf7f7f8,
    }
}

fn components(color: u32) -> [f32; 3] {
    [(color >> 16) as f32 / 255., ((color >> 8) & 255) as f32 / 255., (color & 255) as f32 / 255.]
}

#[derive(Clone, Debug)]
struct Track<const N: usize> {
    current: [f32; N],
    from: [f32; N],
    target: [f32; N],
    active: Option<(Instant, Duration)>,
}
impl<const N: usize> Track<N> {
    fn new(target: [f32; N]) -> Self {
        Self { current: target, from: target, target, active: None }
    }
    fn step(&mut self, now: Instant, target: [f32; N], duration: Duration, cubic: bool) -> [f32; N] {
        if let Some((start, span)) = self.active {
            let t = (now.saturating_duration_since(start).as_secs_f32() / span.as_secs_f32()).clamp(0., 1.);
            let eased = if cubic { 1. - (1. - t).powi(3) } else { t };
            self.current = std::array::from_fn(|i| self.from[i] + (self.target[i] - self.from[i]) * eased);
            if t >= 1. {
                self.current = self.target;
                self.active = None;
            }
        }
        if duration.is_zero() {
            *self = Self::new(target);
        } else if target != self.target {
            self.from = self.current;
            self.target = target;
            self.active = (target != self.current).then_some((now, duration));
        }
        self.current
    }
}

fn knob_x(checked: bool) -> f32 { if checked { 24. } else { 2. } }

struct Motion {
    color: Track<3>,
    x: Track<1>,
}
impl Motion {
    fn new(kind: ToggleKind, checked: bool, dark: bool) -> Self {
        Self {
            color: Track::new(components(background(kind, checked, dark))),
            x: Track::new([knob_x(checked)]),
        }
    }
    fn step(&mut self, now: Instant, kind: ToggleKind, checked: bool, dark: bool, color_ms: u64, knob_ms: u64) -> (Rgba, f32, bool) {
        let [red, green, blue] = self.color.step(now, components(background(kind, checked, dark)), Duration::from_millis(color_ms), false);
        let [x] = self.x.step(now, [knob_x(checked)], Duration::from_millis(if kind == ToggleKind::Switch { knob_ms } else { 0 }), true);
        (Rgba::new(red, green, blue, 1.), x, self.color.active.is_some() || self.x.active.is_some())
    }
}

pub(super) fn toggle_control(
    key: &'static str,
    label: &'static str,
    kind: ToggleKind,
    checked: bool,
    dark: bool,
    activate: fn(&str, &mut App),
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let element_id: gpui::ElementId = key.into();
    let handle = window.use_keyed_state((element_id.clone(), "original-toggle-focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let focused = handle.is_focused(window) && window.last_input_was_keyboard();
    let track = window.use_keyed_state((element_id.clone(), "original-toggle-motion"), cx, |_, _| Motion::new(kind, checked, dark));
    let pointer = window.use_keyed_state((element_id, "original-toggle-pointer"), cx, |_, _| SwitchPointerState::new());
    let reduced = meliora_ui_core::util::reduced_motion_enabled(cx);
    let color_ms = if reduced { 0 } else { meliora_ui_core::util::motion_duration_ms(cx, 100) };
    let knob_ms = if reduced { 0 } else { meliora_ui_core::util::motion_duration_ms(cx, 150) };
    let press_ms = if reduced { 0 } else { meliora_ui_core::util::motion_duration_ms(cx, 130) };
    let now = Instant::now();
    let (background, x, motion_anim) = track.update(cx, |state, _| state.step(now, kind, checked, dark, color_ms, knob_ms));
    let (hover_t, press_t, ptr_anim) = pointer.update(cx, |state, _| state.step(now, color_ms, press_ms));
    if motion_anim || ptr_anim { window.request_animation_frame(); }

    let progress = ((x - 2.0) / 22.0).clamp(0.0, 1.0);
    let (knob_left, knob_top, knob_w, knob_h) = liquid_switch_knob_bounds(progress, press_t);
    let track_bg = if kind == ToggleKind::Switch {
        liquid_switch_track_color(background, progress, dark)
    } else if checked {
        meliora_ui_core::canvas_background::glass_theme(cx).slider_foreground
    } else {
        Rgba::new(background.red, background.green, background.blue, if dark { 0.56 } else { 0.85 })
    };

    let accent = rgb(accent(dark));
    let check_border = if focused {
        accent
    } else if !checked {
        if dark { rgba(0xffffff_38) } else { rgba(0x1c2630_2e) }
    } else {
        rgba(0xffffff_40)
    };
    let capture = handle.clone();
    let ptr_hover = pointer.clone();
    let ptr_down = pointer.clone();
    let ptr_up = pointer.clone();
    let ptr_out = pointer;

    div()
        .id(key).relative().flex_shrink_0().cursor_pointer()
        .w(px(if kind == ToggleKind::Switch { 48. } else { 20. }))
        .h(px(if kind == ToggleKind::Switch { 26. } else { 20. }))
        .rounded(px(if kind == ToggleKind::Switch { 13. } else { 6. }))
        .bg(track_bg)
        .track_focus(&handle).tab_index(0).key_context("OriginalMotionControl")
        .role(if kind == ToggleKind::Switch { Role::Switch } else { Role::CheckBox })
        .aria_label(label).aria_toggled(if checked { Toggled::True } else { Toggled::False })
        .on_hover(move |hovered: &bool, _, cx| {
            ptr_hover.update(cx, |s, cx| {
                if s.hovered != *hovered {
                    s.hovered = *hovered;
                    if !*hovered { s.pressed = false; }
                    cx.notify();
                }
            });
        })
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            capture.focus(window, cx);
            ptr_down.update(cx, |s, cx| {
                if !s.pressed {
                    s.pressed = true;
                    cx.notify();
                }
            });
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            ptr_up.update(cx, |s, cx| {
                if s.pressed {
                    s.pressed = false;
                    cx.notify();
                }
            });
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            ptr_out.update(cx, |s, cx| {
                if s.pressed || s.hovered {
                    s.pressed = false;
                    s.hovered = false;
                    cx.notify();
                }
            });
        })
        // Subtle inner track border (keeps layout coordinates exact).
        .when(kind == ToggleKind::Switch, |d| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(13.))
                    .border_1()
                    .border_color(liquid_switch_track_border(progress, dark)),
            )
            .child(
                liquid_glass_switch_knob(dark, press_t, hover_t)
                    .absolute()
                    .left(px(knob_left))
                    .top(px(knob_top))
                    .w(px(knob_w))
                    .h(px(knob_h)),
            )
        })
        .when(kind == ToggleKind::Check && checked, |d| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(CHECK).size(px(13.)).text_color(rgb(0xffffff))),
            )
        })
        // This border is independent of layout, like the QML Rectangle:
        // gaining focus must not move the knob or the checkmark.
        .when(focused || kind == ToggleKind::Check, |d| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(if kind == ToggleKind::Switch { 13. } else { 6. }))
                    .when(focused, |d| d.border_2().border_color(accent))
                    .when(!focused, |d| d.border_1().border_color(check_border)),
            )
        })
        .on_click(move |_, _, cx| activate(key, cx))
        // The original motion settings already bind Space/Enter to this
        // scoped action. Reuse the binding so Space cannot control playback.
        .on_action(move |_: &super::original_motion_panel::Activate, _, cx| {
            activate(key, cx);
            cx.stop_propagation();
        })
        .on_action(move |_: &crate::ui::global_actions::PlayPause, _, cx| {
            activate(key, cx);
            cx.stop_propagation();
        })
        .into_any_element()
}

/// Reusable Apple iOS 26 Liquid Glass toggle switch for custom host-managed
/// toggles (such as `app.launchAtLogin`) that use a closure instead of the
/// static `toggle` function.
pub(super) fn liquid_switch_view(
    key: &'static str,
    label: &'static str,
    checked: bool,
    enabled: bool,
    dark: bool,
    tooltip: Option<&'static str>,
    on_activate: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let element_id: gpui::ElementId = key.into();
    let handle = window
        .use_keyed_state((element_id.clone(), "custom-switch-focus"), cx, |_, cx| {
            cx.focus_handle()
        })
        .read(cx)
        .clone();
    let focused = enabled && handle.is_focused(window) && window.last_input_was_keyboard();
    let track = window.use_keyed_state(
        (element_id.clone(), "custom-switch-motion"),
        cx,
        |_, _| Motion::new(ToggleKind::Switch, checked, dark),
    );
    let pointer = window.use_keyed_state(
        (element_id, "custom-switch-pointer"),
        cx,
        |_, _| SwitchPointerState::new(),
    );
    let reduced = meliora_ui_core::util::reduced_motion_enabled(cx);
    let color_ms = if reduced { 0 } else { meliora_ui_core::util::motion_duration_ms(cx, 100) };
    let knob_ms = if reduced { 0 } else { meliora_ui_core::util::motion_duration_ms(cx, 150) };
    let press_ms = if reduced { 0 } else { meliora_ui_core::util::motion_duration_ms(cx, 130) };
    let now = Instant::now();
    let (background, x, motion_anim) =
        track.update(cx, |state, _| state.step(now, ToggleKind::Switch, checked, dark, color_ms, knob_ms));
    let (hover_t, press_t, ptr_anim) = pointer.update(cx, |state, _| {
        if !enabled {
            state.hovered = false;
            state.pressed = false;
        }
        state.step(now, color_ms, press_ms)
    });
    if motion_anim || ptr_anim {
        window.request_animation_frame();
    }

    let progress = ((x - 2.0) / 22.0).clamp(0.0, 1.0);
    let (knob_left, knob_top, knob_w, knob_h) = liquid_switch_knob_bounds(progress, press_t);
    let track_bg = liquid_switch_track_color(background, progress, dark);
    let on_activate = std::rc::Rc::new(on_activate);
    let on_click_cb = on_activate.clone();
    let on_act_cb = on_activate.clone();
    let on_pp_cb = on_activate;
    let capture = handle.clone();
    let ptr_hover = pointer.clone();
    let ptr_down = pointer.clone();
    let ptr_up = pointer.clone();
    let ptr_out = pointer;

    div()
        .id(key)
        .relative()
        .flex_shrink_0()
        .w(px(48.0))
        .h(px(26.0))
        .rounded(px(13.0))
        .bg(track_bg)
        .when(!enabled, |d| d.opacity(0.55))
        .role(Role::Switch)
        .aria_label(label)
        .aria_toggled(if checked { Toggled::True } else { Toggled::False })
        .when_some(tooltip, |d, tip| {
            d.tooltip(crate::ui::components::tooltip::build_tooltip(tip))
        })
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(13.0))
                .border_1()
                .border_color(liquid_switch_track_border(progress, dark)),
        )
        .child(
            liquid_glass_switch_knob(dark, press_t, hover_t)
                .absolute()
                .left(px(knob_left))
                .top(px(knob_top))
                .w(px(knob_w))
                .h(px(knob_h)),
        )
        .when(focused, |d| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(13.0))
                    .border_2()
                    .border_color(rgb(accent(dark))),
            )
        })
        .when(enabled, |d| {
            d.cursor_pointer()
                .track_focus(&handle)
                .tab_index(0)
                .key_context("OriginalMotionControl")
                .on_hover(move |hovered: &bool, _, cx| {
                    ptr_hover.update(cx, |s, cx| {
                        if s.hovered != *hovered {
                            s.hovered = *hovered;
                            if !*hovered { s.pressed = false; }
                            cx.notify();
                        }
                    });
                })
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    capture.focus(window, cx);
                    ptr_down.update(cx, |s, cx| {
                        if !s.pressed {
                            s.pressed = true;
                            cx.notify();
                        }
                    });
                })
                .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                    ptr_up.update(cx, |s, cx| {
                        if s.pressed {
                            s.pressed = false;
                            cx.notify();
                        }
                    });
                })
                .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                    ptr_out.update(cx, |s, cx| {
                        if s.pressed || s.hovered {
                            s.pressed = false;
                            s.hovered = false;
                            cx.notify();
                        }
                    });
                })
                .on_click(move |_, window, cx| on_click_cb(window, cx))
                .on_action(move |_: &super::original_motion_panel::Activate, window, cx| {
                    on_act_cb(window, cx);
                    cx.stop_propagation();
                })
                .on_action(move |_: &crate::ui::global_actions::PlayPause, window, cx| {
                    on_pp_cb(window, cx);
                    cx.stop_propagation();
                })
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qml_switch_geometry_and_colors() {
        assert_eq!(knob_x(false), 2.);
        assert_eq!(knob_x(true), 48. - 22. - 2.);
        assert_eq!(background(ToggleKind::Switch,true,false), 0x34c759);
        assert_eq!(background(ToggleKind::Switch,false,true), 0x59636c);
        assert_eq!(background(ToggleKind::Check,true,true), 0xb5bdc5);
        assert_eq!(background(ToggleKind::Check,false,false), 0xf7f7f8);
    }

    #[test]
    fn liquid_switch_knob_bounds_elongates_cleanly_on_press() {
        assert_eq!(liquid_switch_knob_bounds(0.0, 0.0), (2.0, 2.0, 22.0, 22.0));
        assert_eq!(liquid_switch_knob_bounds(1.0, 0.0), (24.0, 2.0, 22.0, 22.0));
        let (off_l, off_t, off_w, off_h) = liquid_switch_knob_bounds(0.0, 1.0);
        assert_eq!((off_l, off_t, off_w, off_h), (1.5, 1.5, 28.0, 23.0));
        let (on_l, on_t, on_w, on_h) = liquid_switch_knob_bounds(1.0, 1.0);
        assert_eq!((on_l, on_t, on_w, on_h), (18.5, 1.5, 28.0, 23.0));
        assert!(off_l + off_w < 48.0);
        assert!(on_l > 0.0 && on_l + on_w < 48.0);
    }

    #[test]
    fn actual_durations_reverse_continuously_and_stop() {
        let t = Instant::now();
        let mut motion = Motion::new(ToggleKind::Switch, false, false);
        assert!(!motion.step(t, ToggleKind::Switch,false,false,100,150).2);
        assert_eq!(motion.step(t, ToggleKind::Switch,true,false,100,150).1, 2.);
        let mid = t + Duration::from_millis(75);
        let (color, x, active) = motion.step(mid, ToggleKind::Switch,true,false,100,150);
        assert!(active);
        assert!((x - (2. + 22. * 0.875)).abs() < 0.001);
        let (reverse_color, reverse_x, active) = motion.step(mid, ToggleKind::Switch,false,false,100,150);
        assert_eq!(reverse_x,x);
        assert_eq!(reverse_color,color);
        assert!(active);
        let (_, end, active) = motion.step(mid+Duration::from_millis(150), ToggleKind::Switch,false,false,100,150);
        assert_eq!(end,2.);
        assert!(!active);
        let (_, end, active) = motion.step(mid+Duration::from_millis(151), ToggleKind::Switch,true,false,0,0);
        assert_eq!(end,24.);
        assert!(!active);
    }
}
