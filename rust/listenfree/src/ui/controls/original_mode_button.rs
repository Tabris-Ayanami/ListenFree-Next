use crate::ui::{
    components::{icons::icon, tooltip::tooltip_container},
    theme::Theme,
};
use gpui::{prelude::FluentBuilder, *};
use meliora_playback::interface::PlaybackInterface;
use meliora_settings::{SettingsGlobal, playback::PlaybackMode};
use std::time::{Duration, Instant};

#[derive(Default)]
struct HoldState {
    serial: u64,
    started: Option<Instant>,
    armed: bool,
    consumed: bool,
}
impl HoldState {
    fn press(&mut self) -> u64 {
        self.serial = self.serial.wrapping_add(1);
        self.started = Some(Instant::now());
        self.armed = true;
        self.consumed = false;
        self.serial
    }
    fn release(&mut self) {
        self.started = None;
    }
    fn cancel(&mut self) {
        self.release();
        self.armed = false;
    }
    fn take_click(&mut self) -> bool {
        let result = self.armed && !self.consumed;
        self.cancel();
        result
    }
    fn complete(&mut self, serial: u64) -> bool {
        if serial != self.serial || !self.armed || self.started.is_none() || self.consumed {
            return false;
        }
        self.consumed = true;
        true
    }
}

fn icon_label(mode: PlaybackMode, zh: bool) -> (&'static str, &'static str) {
    match (mode, zh) {
        (PlaybackMode::LoopAll, true) => (
            "!bundled:icons/listenfree-repeat.svg",
            "列表循环（长按开启无尽模式）",
        ),
        (PlaybackMode::LoopAll, false) => (
            "!bundled:icons/listenfree-repeat.svg",
            "Repeat all (hold for endless mode)",
        ),
        (PlaybackMode::LoopOne, true) => (
            "!bundled:icons/listenfree-repeatOne.svg",
            "单曲循环（长按开启无尽模式）",
        ),
        (PlaybackMode::LoopOne, false) => (
            "!bundled:icons/listenfree-repeatOne.svg",
            "Repeat one (hold for endless mode)",
        ),
        (PlaybackMode::Shuffle, true) => (
            "!bundled:icons/listenfree-shuffle.svg",
            "随机播放（长按开启无尽模式）",
        ),
        (PlaybackMode::Shuffle, false) => (
            "!bundled:icons/listenfree-shuffle.svg",
            "Shuffle (hold for endless mode)",
        ),
        (PlaybackMode::Endless, true) => (
            "!bundled:icons/listenfree-infinity.svg",
            "无尽模式（长按关闭）",
        ),
        (PlaybackMode::Endless, false) => (
            "!bundled:icons/listenfree-infinity.svg",
            "Endless (hold to turn off)",
        ),
        (PlaybackMode::StopAfterCurrent, true) => (
            "!bundled:icons/listenfree-stop.svg",
            "播完当前停止（长按开启无尽模式）",
        ),
        (PlaybackMode::StopAfterCurrent, false) => (
            "!bundled:icons/listenfree-stop.svg",
            "Stop after current (hold for endless mode)",
        ),
    }
}
/// QML's tooltip text is a binding of the confirmed mode. Keep an already
/// open tooltip synchronized instead of capturing an obsolete mode on hover.
struct ModeTooltip {
    settings: Entity<meliora_settings::Settings>,
}
impl Render for ModeTooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.settings.read(cx);
        let mode = settings.playback.default_mode.unwrap_or_default();
        let zh =
            settings.interface.language.is_empty() || settings.interface.language.starts_with("zh");
        let (_, label) = icon_label(mode, zh);
        tooltip_container(cx.global::<Theme>(), cx)
            .max_w(px(260.))
            .child(label)
    }
}
fn mode_tooltip(_: &mut Window, cx: &mut App) -> AnyView {
    let settings = cx.global::<SettingsGlobal>().model.clone();
    cx.new(|cx: &mut Context<ModeTooltip>| {
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();
        ModeTooltip { settings }
    })
    .into()
}
pub(crate) fn original_mode_button(
    base: Stateful<Div>,
    id: &'static str,
    diameter: f32,
    glyph: f32,
    color: Rgba,
    dark: bool,
    raised: bool,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let settings = cx.global::<SettingsGlobal>().model.read(cx);
    let mode = settings.playback.default_mode.unwrap_or_default();
    let zh =
        settings.interface.language.is_empty() || settings.interface.language.starts_with("zh");
    let (path, _) = icon_label(mode, zh);
    let state = window.use_keyed_state((ElementId::from(id), "original-mode-hold"), cx, |_, _| {
        HoldState::default()
    });
    let progress = state
        .read(cx)
        .started
        .map(|t| (t.elapsed().as_secs_f32() / 0.7).clamp(0., 1.))
        .unwrap_or(0.);
    if state.read(cx).started.is_some() && progress < 1. {
        window.request_animation_frame();
    }
    let down = state.clone();
    let up = state.clone();
    let outside = state.clone();
    let hover = state.clone();
    let click = state.clone();
    let surface=if raised {
        use super::round_button_motion::{RoundButton,RoundStyle};
        let theme=meliora_ui_core::canvas_background::glass_theme(cx);
        RoundButton::new("floating-mode-surface",diameter,glyph,path,color,true,RoundStyle::raised(theme,false)).into_any_element()
    }else{icon(path).size(px(glyph)).text_color(color).into_any_element()};
    base.relative()
        .child(surface)
        .tooltip(mode_tooltip)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            let serial = down.update(cx, |s, cx| {
                let serial = s.press();
                cx.notify();
                serial
            });
            let weak = down.downgrade();
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(700))
                    .await;
                let _ = weak.update(cx, |s, cx| {
                    if s.complete(serial) {
                        cx.global::<PlaybackInterface>().toggle_endless();
                        cx.notify();
                    }
                });
            })
            .detach();
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            up.update(cx, |s, cx| {
                s.release();
                cx.notify();
            })
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            outside.update(cx, |s, cx| {
                s.cancel();
                cx.notify();
            })
        })
        .on_hover(move |inside, _, cx| {
            if !*inside {
                hover.update(cx, |s, cx| {
                    if s.started.is_some() {
                        s.cancel();
                        cx.notify();
                    }
                })
            }
        })
        .on_click(move |_, _, cx| {
            let cycle = click.update(cx, |s, cx| {
                let result = s.take_click();
                cx.notify();
                result
            });
            if cycle {
                cx.global::<PlaybackInterface>().cycle_playback_mode();
            }
            cx.stop_propagation();
        })
        .when(progress > 0., |base| {
            let shade = if dark {
                Rgba::new(1., 1., 1., 0.16)
            } else {
                Rgba::new(0.224, 0.255, 0.286, 0.16)
            };
            let active = if dark {
                Rgba::new(1., 1., 1., 0.72)
            } else {
                Rgba::new(0.224, 0.255, 0.286, 0.7)
            };
            base.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let center = bounds.center();
                        let radius = f32::from(bounds.size.width) * 0.5 - 1.5;
                        for (frac, c) in [(1.0, shade), (progress, active)] {
                            let steps = (64.0 * frac).ceil().max(1.) as usize;
                            let mut builder = PathBuilder::stroke(px(1.5));
                            for i in 0..=steps {
                                let a = -std::f32::consts::FRAC_PI_2
                                    + std::f32::consts::TAU * frac * i as f32 / steps as f32;
                                let p = point(
                                    center.x + px(radius * a.cos()),
                                    center.y + px(radius * a.sin()),
                                );
                                if i == 0 {
                                    builder.move_to(p)
                                } else {
                                    builder.line_to(p)
                                }
                            }
                            if let Ok(path) = builder.build() {
                                window.paint_path(path, c);
                            }
                        }
                    },
                )
                .absolute()
                .left(px(-3.))
                .top(px(-3.))
                .size(px(diameter + 6.)),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn five_original_mode_glyphs_are_distinct_and_localized() {
        use PlaybackMode::*;
        let modes = [LoopAll, LoopOne, Shuffle, Endless, StopAfterCurrent];
        let mut paths = std::collections::HashSet::new();
        for mode in modes {
            let (path, zh) = icon_label(mode, true);
            assert!(paths.insert(path));
            let (en_path, en) = icon_label(mode, false);
            assert_eq!(path, en_path);
            assert_ne!(zh, en);
        }
    }
    #[::core::prelude::v1::test]
    fn hold_does_not_double_cycle_and_cancel_rejects_stale_timer() {
        let mut hold = HoldState::default();
        let old = hold.press();
        hold.cancel();
        let next = hold.press();
        assert!(!hold.complete(old));
        assert!(hold.complete(next));
        hold.release();
        assert!(!hold.take_click());
        let _ = hold.press();
        hold.release();
        assert!(hold.take_click());
        let canceled = hold.press();
        hold.cancel();
        assert!(!hold.complete(canceled));
        assert!(!hold.take_click());
    }
}
