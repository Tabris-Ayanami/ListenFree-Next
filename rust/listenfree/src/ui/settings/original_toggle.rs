//! Direct SettingsSwitch.qml / SettingsCheckBox.qml semantics.
//! The existing Settings model remains the owner of every checked value.
use gpui::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Role, Rgba, StatefulInteractiveElement, Styled, Toggled, Window, div,
    prelude::FluentBuilder, px, rgb, rgba,
};
use std::time::{Duration, Instant};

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
    let focused = handle.is_focused(window);
    let track = window.use_keyed_state((element_id, "original-toggle-motion"), cx, |_, _| Motion::new(kind, checked, dark));
    let reduced = meliora_ui_core::util::reduced_motion_enabled(cx);
    let color_ms = if reduced { 0 } else { meliora_ui_core::util::motion_duration_ms(cx, 100) };
    let knob_ms = if reduced { 0 } else { meliora_ui_core::util::motion_duration_ms(cx, 150) };
    let (background, x, animating) = track.update(cx, |state, _| state.step(Instant::now(), kind, checked, dark, color_ms, knob_ms));
    if animating { window.request_animation_frame(); }

    let accent = rgb(accent(dark));
    let border = if focused { accent } else if kind == ToggleKind::Check && !checked { rgb(0xb7bbc0) } else { accent };
    let capture = handle.clone();
    div()
        .id(key).relative().flex_shrink_0().cursor_pointer()
        .w(px(if kind == ToggleKind::Switch { 48. } else { 20. }))
        .h(px(if kind == ToggleKind::Switch { 26. } else { 20. }))
        .rounded(px(if kind == ToggleKind::Switch { 13. } else { 5. }))
        .bg(background).opacity(0.96).hover(|d| d.opacity(1.))
        .track_focus(&handle).tab_index(0).key_context("OriginalMotionControl")
        .role(if kind == ToggleKind::Switch { Role::Switch } else { Role::CheckBox })
        .aria_label(label).aria_toggled(if checked { Toggled::True } else { Toggled::False })
        .when(kind == ToggleKind::Switch, |d| d.child(div().absolute().left(px(x)).top(px(2.))
            .size(px(22.)).rounded(px(11.)).bg(rgb(0xffffff)).border_1().border_color(rgba(0x00000016))))
        .when(kind == ToggleKind::Check && checked, |d| d.child(div().absolute().inset_0().flex()
            .items_center().justify_center().text_color(rgb(0xffffff)).text_size(px(14.))
            .line_height(px(20.)).font_weight(FontWeight::BOLD).child("✓")))
        // This border is independent of layout, like the QML Rectangle:
        // gaining focus must not move the knob or the checkmark.
        .when(focused || kind == ToggleKind::Check, |d| d.child(div().absolute().inset_0()
            .rounded(px(if kind == ToggleKind::Switch { 13. } else { 5. }))
            .when(focused, |d| d.border_2()).when(!focused, |d| d.border_1()).border_color(border)))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| capture.focus(window, cx))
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
