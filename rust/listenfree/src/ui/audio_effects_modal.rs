//! Dedicated Audio Effects overlay panel (`AudioEffectsModal`), separate from
//! Settings. Hosts Meliora's full Parametric Equalizer (`EqualizerView`) along
//! with ReplayGain mode & Pre-amp controls.
//!
//! Lazily created when `Models::show_audio_effects` becomes `true` and dropped
//! on close so `EqualizerView::on_release` decrements `spectrum_viewers` back
//! to zero and flushes any pending debounced edits.

use std::time::Duration;

use cntp_i18n::tr;
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Task, Window, div, prelude::FluentBuilder, px, rgb, rgba,
};
use meliora_settings::{Settings, SettingsGlobal, replaygain::ReplayGainMode, save_settings};

use crate::ui::{
    components::{
        icons::{LISTENFREE_CLOSE, icon},
        labeled_slider::labeled_slider,
        modal::ModalActive,
        segmented_control::segmented_control,
        tooltip::build_tooltip,
    },
    equalizer::view::EqualizerView,
    models::Models,
    theme::Theme,
};

pub(crate) struct AudioEffectsModal {
    eq: Entity<EqualizerView>,
    settings: Entity<Settings>,
    focus_handle: FocusHandle,
    first_render: bool,
    save_task: Option<Task<()>>,
}

impl AudioEffectsModal {
    pub(crate) fn new(cx: &mut App) -> Entity<Self> {
        let eq = EqualizerView::new(cx);
        let settings = cx.global::<SettingsGlobal>().model.clone();
        cx.new(|cx| {
            cx.observe(&settings, |_, _, cx| cx.notify()).detach();
            cx.on_release(|this: &mut Self, cx| {
                if this.save_task.take().is_some() {
                    this.settings
                        .update(cx, |settings, cx| save_settings(cx, settings));
                }
            })
            .detach();
            Self {
                eq,
                settings,
                focus_handle: cx.focus_handle(),
                first_render: true,
                save_task: None,
            }
        })
    }

    fn close(cx: &mut App) {
        let show = cx.global::<Models>().show_audio_effects.clone();
        if *show.read(cx) {
            show.update(cx, |v, cx| {
                *v = false;
                cx.notify();
            });
        }
    }

    fn schedule_preamp_save(&mut self, cx: &mut Context<Self>) {
        drop(self.save_task.take());
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.save_task = None;
                this.settings
                    .update(cx, |settings, cx| save_settings(cx, settings));
            });
        }));
    }
}

impl Render for AudioEffectsModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        cx.global::<ModalActive>()
            .mark(window.window_handle().window_id());
        if self.first_render {
            self.first_render = false;
            self.focus_handle.focus(window, cx);
        }

        let theme = cx.global::<Theme>();
        let bg = theme.background_primary;
        let dark = 0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5;
        let zh = {
            let lang = &self.settings.read(cx).interface.language;
            lang.is_empty() || lang.starts_with("zh")
        };

        let rg_settings = self.settings.read(cx).playback.replaygain;
        let rg_mode = rg_settings.mode;
        let settings_for_mode = self.settings.clone();
        let settings_for_preamp = self.settings.clone();
        let weak_self = cx.entity().downgrade();

        let vp = window.viewport_size();
        let card_w = (f32::from(vp.width) - 48.0).clamp(360.0, 780.0);
        let card_h = (f32::from(vp.height) - 48.0).clamp(380.0, 640.0);

        let surface_bg = if dark {
            rgba(0x1b2029_f2)
        } else {
            rgba(0xf7f8fa_f5)
        };
        let border_col = if dark {
            rgba(0xffffff_22)
        } else {
            rgba(0x1c242d_1f)
        };
        let section_bg = if dark {
            rgba(0xffffff_0a)
        } else {
            rgba(0x000000_08)
        };
        let title_text: SharedString = if zh { "音效设置" } else { "Audio Effects" }.into();
        let subtitle_text: SharedString = if zh {
            "参数均衡器（PEQ）与响度均衡（ReplayGain）"
        } else {
            "Parametric Equalizer (PEQ) & ReplayGain"
        }
        .into();

        let close_btn = div()
            .id("audio-effects-close")
            .size(px(30.0))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .bg(if dark {
                rgba(0xffffff_14)
            } else {
                rgba(0x000000_0c)
            })
            .hover(|s| {
                s.bg(if dark {
                    rgba(0xffffff_26)
                } else {
                    rgba(0x000000_18)
                })
            })
            .tooltip(build_tooltip(tr!("CLOSE")))
            .on_click(|_, _, cx| {
                cx.stop_propagation();
                Self::close(cx);
            })
            .child(
                icon(LISTENFREE_CLOSE)
                    .size(px(14.0))
                    .text_color(theme.text),
            );

        let replaygain_panel = div()
            .w_full()
            .flex_shrink_0()
            .rounded(px(14.0))
            .bg(section_bg)
            .border_1()
            .border_color(border_col)
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_secondary)
                            .child(tr!("RG_MODE_LABEL")),
                    )
                    .child(
                        segmented_control("effects-rg-mode")
                            .fit_content()
                            .option(ReplayGainMode::Off, tr!("RG_OFF"))
                            .option(ReplayGainMode::Auto, tr!("RG_AUTO"))
                            .option(ReplayGainMode::Track, tr!("RG_TRACK"))
                            .option(ReplayGainMode::Album, tr!("RG_ALBUM"))
                            .selected(rg_mode)
                            .on_change(move |mode, _, cx| {
                                settings_for_mode.update(cx, |settings, cx| {
                                    settings.playback.replaygain.mode = *mode;
                                    save_settings(cx, settings);
                                    cx.notify();
                                });
                            }),
                    ),
            )
            .when(rg_mode != ReplayGainMode::Off, |row| {
                row.child(
                    div()
                        .flex_1()
                        .min_w(px(200.0))
                        .max_w(px(300.0))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_secondary)
                                .child(tr!("RG_PREAMP_LABEL")),
                        )
                        .child(
                            labeled_slider("effects-rg-preamp")
                                .slider_id("effects-rg-preamp-track")
                                .min(-6.0)
                                .max(6.0)
                                .value(rg_settings.preamp_db as f32)
                                .default_value(0.0)
                                .format_value(|v| format!("{:+.1} dB", v).into())
                                .on_change(move |v, _, cx| {
                                    settings_for_preamp.update(cx, |settings, _| {
                                        settings.playback.replaygain.preamp_db = v as f64;
                                    });
                                    if let Some(this) = weak_self.upgrade() {
                                        this.update(cx, |this, cx| {
                                            cx.notify();
                                            this.schedule_preamp_save(cx);
                                        });
                                    }
                                }),
                        ),
                )
            });

        let card = div()
            .id("audio-effects-card")
            .role(Role::Dialog)
            .track_focus(&self.focus_handle)
            .w(px(card_w))
            .h(px(card_h))
            .rounded(px(20.0))
            .backdrop_filter(crate::ui::controls::island_glass_filters())
            .bg(surface_bg)
            .border_1()
            .border_color(border_col)
            .shadow_lg()
            .occlude()
            .overflow_hidden()
            .text_color(theme.text)
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(|ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    Self::close(cx);
                    cx.stop_propagation();
                }
            })
            .child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .px(px(20.0))
                    .pt(px(16.0))
                    .pb(px(10.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(border_col)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text)
                                    .child(title_text),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.text_secondary)
                                    .child(subtitle_text),
                            ),
                    )
                    .child(close_btn),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .overflow_hidden()
                    .bg(if dark {
                        rgb(0x161a21)
                    } else {
                        theme.background_primary
                    })
                    .child(self.eq.clone()),
            )
            .child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .px(px(16.0))
                    .py(px(12.0))
                    .border_t_1()
                    .border_color(border_col)
                    .child(replaygain_panel),
            );

        div()
            .id("audio-effects-modal-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x000000_68))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                Self::close(cx);
                cx.stop_propagation();
            })
            .child(card)
    }
}
