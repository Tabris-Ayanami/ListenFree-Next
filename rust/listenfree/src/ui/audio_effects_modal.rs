//! Dedicated Audio Effects overlay panel (`AudioEffectsModal`), separate from
//! Settings. Hosts Meliora's full Parametric Equalizer (`EqualizerView`) along
//! with EQ power/compensation toggles, built-in PEQ presets, reset, and
//! ReplayGain mode & Pre-amp controls.
//!
//! Lazily created when `Models::show_audio_effects` becomes `true` and dropped
//! on close so `EqualizerView::on_release` decrements `spectrum_viewers` back
//! to zero and flushes any pending debounced edits.

use std::time::Duration;

use cntp_i18n::tr;
use gpui::{
    App, AppContext, ColorExt, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Task, Window, div, prelude::FluentBuilder, px, rgb, rgba,
};
use meliora_playback::interface::PlaybackInterface;
use meliora_settings::{
    Settings, SettingsGlobal,
    equalizer::{EqBandKind, EqBandSettings, EqualizerSettings},
    replaygain::ReplayGainMode,
    save_settings,
};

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

struct EqPreset {
    label_zh: &'static str,
    label_en: &'static str,
    bands: &'static [(f64, f64, f64)],
}

const EQ_PRESETS: &[EqPreset] = &[
    EqPreset {
        label_zh: "平坦",
        label_en: "Flat",
        bands: &[],
    },
    EqPreset {
        label_zh: "流行",
        label_en: "Pop",
        bands: &[
            (60.0, 2.5, 1.0),
            (250.0, -1.0, 1.2),
            (1_000.0, 1.5, 1.0),
            (3_500.0, 3.0, 1.2),
            (10_000.0, 2.0, 0.9),
        ],
    },
    EqPreset {
        label_zh: "摇滚",
        label_en: "Rock",
        bands: &[
            (60.0, 4.0, 0.9),
            (180.0, 2.0, 1.1),
            (750.0, -2.0, 1.2),
            (3_000.0, 3.5, 1.1),
            (8_000.0, 4.0, 0.9),
        ],
    },
    EqPreset {
        label_zh: "人声",
        label_en: "Vocal",
        bands: &[
            (100.0, -2.0, 0.9),
            (400.0, -1.0, 1.2),
            (1_500.0, 3.0, 1.0),
            (3_500.0, 4.0, 1.1),
            (10_000.0, 1.0, 0.8),
        ],
    },
    EqPreset {
        label_zh: "重低音",
        label_en: "Bass Boost",
        bands: &[
            (45.0, 5.5, 0.8),
            (100.0, 4.5, 0.9),
            (250.0, 1.5, 1.1),
            (1_000.0, -0.5, 1.0),
            (8_000.0, 1.0, 0.9),
        ],
    },
    EqPreset {
        label_zh: "古典",
        label_en: "Classical",
        bands: &[
            (60.0, 2.0, 0.8),
            (250.0, 1.0, 1.0),
            (1_200.0, -1.0, 1.2),
            (4_000.0, 2.0, 1.0),
            (12_000.0, 3.5, 0.8),
        ],
    },
    EqPreset {
        label_zh: "电子",
        label_en: "Electronic",
        bands: &[
            (50.0, 5.0, 0.85),
            (140.0, 3.0, 1.0),
            (600.0, -2.5, 1.2),
            (2_800.0, 2.5, 1.1),
            (10_000.0, 4.5, 0.9),
        ],
    },
];

fn preset_matches(eq: &EqualizerSettings, preset: &EqPreset) -> bool {
    if !eq.enabled {
        return false;
    }
    if preset.bands.is_empty() {
        return eq.bands.is_empty()
            || eq
                .bands
                .iter()
                .all(|b| !b.enabled || (b.kind == EqBandKind::Bell && b.gain_db.abs() < 0.05));
    }
    if eq.bands.len() != preset.bands.len() {
        return false;
    }
    eq.bands.iter().zip(preset.bands).all(|(b, &(f, g, q))| {
        b.enabled
            && b.kind == EqBandKind::Bell
            && (b.frequency - f).abs() < 1.0
            && (b.gain_db - g).abs() < 0.05
            && (b.q - q).abs() < 0.05
    })
}

fn preset_bands(preset: &EqPreset) -> Vec<EqBandSettings> {
    preset
        .bands
        .iter()
        .map(|&(frequency, gain_db, q)| EqBandSettings {
            kind: EqBandKind::Bell,
            frequency,
            gain_db,
            q,
            enabled: true,
        })
        .collect()
}

fn apply_eq_update(
    settings: &Entity<Settings>,
    eq_view: &Entity<EqualizerView>,
    clear_selection: bool,
    cx: &mut App,
    mutate: impl FnOnce(&mut Settings),
) {
    let next_eq = settings.update(cx, |s, cx| {
        mutate(s);
        s.playback.equalizer.sanitize();
        save_settings(cx, s);
        let eq = s.playback.equalizer.clone();
        cx.notify();
        eq
    });
    if cx.has_global::<PlaybackInterface>() {
        cx.global::<PlaybackInterface>().set_equalizer(next_eq);
    }
    if clear_selection {
        eq_view.update(cx, |view, cx| view.clear_selection(cx));
    }
}

fn toggle_switch(
    id: &'static str,
    label: &'static str,
    checked: bool,
    dark: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let track_bg = if checked {
        theme.button_primary
    } else if dark {
        rgba(0xffffff_22)
    } else {
        rgba(0x1c242d_24)
    };
    let thumb_x = if checked { 15.0 } else { 2.0 };
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.0))
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(if checked {
            theme.button_primary.opacity(0.45)
        } else if dark {
            rgba(0xffffff_18)
        } else {
            rgba(0x1c242d_18)
        })
        .bg(if checked {
            theme.button_primary.opacity(if dark { 0.16 } else { 0.10 })
        } else if dark {
            rgba(0xffffff_08)
        } else {
            rgba(0x000000_05)
        })
        .cursor_pointer()
        .hover(|s| {
            s.bg(if dark {
                rgba(0xffffff_16)
            } else {
                rgba(0x000000_0e)
            })
        })
        .child(
            div()
                .relative()
                .w(px(30.0))
                .h(px(17.0))
                .rounded_full()
                .bg(track_bg)
                .flex_shrink_0()
                .child(
                    div()
                        .absolute()
                        .top(px(2.0))
                        .left(px(thumb_x))
                        .size(px(13.0))
                        .rounded_full()
                        .bg(rgb(0xffffff))
                        .shadow_sm(),
                ),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(if checked {
                    theme.text
                } else {
                    theme.text_secondary
                })
                .child(label),
        )
}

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
            cx.observe(&eq, |_, _, cx| cx.notify()).detach();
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

        let theme = cx.global::<Theme>().clone();
        let bg = theme.background_primary;
        let dark = 0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5;
        let zh = {
            let lang = &self.settings.read(cx).interface.language;
            lang.is_empty() || lang.starts_with("zh")
        };

        let (eq_settings, rg_settings) = {
            let s = self.settings.read(cx);
            (s.playback.equalizer.clone(), s.playback.replaygain)
        };
        let eq_enabled = eq_settings.enabled;
        let eq_comp = eq_settings.volume_compensation;
        let rg_mode = rg_settings.mode;
        let settings_for_enable = self.settings.clone();
        let eq_for_enable = self.eq.clone();
        let settings_for_comp = self.settings.clone();
        let eq_for_comp = self.eq.clone();
        let settings_for_reset = self.settings.clone();
        let eq_for_reset = self.eq.clone();
        let settings_for_mode = self.settings.clone();
        let settings_for_preamp = self.settings.clone();
        let weak_self = cx.entity().downgrade();

        let vp = window.viewport_size();
        let card_w = (f32::from(vp.width) - 48.0).clamp(380.0, 820.0);
        let card_h = (f32::from(vp.height) - 48.0).clamp(440.0, 690.0);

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
        let hint_text: SharedString = if zh {
            "点击曲线添加频点，拖动调节频率与增益，右键删除频点"
        } else {
            "Click the curve to add a band, drag to adjust frequency & gain, right-click to remove"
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

        let mut presets_row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.0));
        for (preset_idx, preset) in EQ_PRESETS.iter().enumerate() {
            let active = preset_matches(&eq_settings, preset);
            let settings_for_preset = self.settings.clone();
            let eq_for_preset = self.eq.clone();
            let label = if zh { preset.label_zh } else { preset.label_en };
            presets_row = presets_row.child(
                div()
                    .id(("eq-preset", preset_idx))
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded_full()
                    .text_xs()
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .cursor_pointer()
                    .border_1()
                    .border_color(if active {
                        theme.button_primary
                    } else if dark {
                        rgba(0xffffff_1a)
                    } else {
                        rgba(0x1c242d_1a)
                    })
                    .bg(if active {
                        theme.button_primary
                    } else if dark {
                        rgba(0xffffff_0c)
                    } else {
                        rgba(0x000000_08)
                    })
                    .text_color(if active {
                        theme.button_primary_text
                    } else {
                        theme.text_secondary
                    })
                    .hover(|s| {
                        if active {
                            s.bg(theme.button_primary_hover)
                        } else if dark {
                            s.bg(rgba(0xffffff_1a)).text_color(theme.text)
                        } else {
                            s.bg(rgba(0x000000_14)).text_color(theme.text)
                        }
                    })
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        apply_eq_update(&settings_for_preset, &eq_for_preset, true, cx, |s| {
                            s.playback.equalizer.enabled = true;
                            s.playback.equalizer.bands = preset_bands(preset);
                        });
                    })
                    .child(label),
            );
        }

        let eq_toolbar = div()
            .w_full()
            .flex_shrink_0()
            .px(px(16.0))
            .py(px(10.0))
            .border_b_1()
            .border_color(border_col)
            .bg(section_bg)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                toggle_switch(
                                    "eq-power-toggle",
                                    if zh { "启用均衡器" } else { "Enable Equalizer" },
                                    eq_enabled,
                                    dark,
                                    &theme,
                                )
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    let next = !eq_enabled;
                                    apply_eq_update(
                                        &settings_for_enable,
                                        &eq_for_enable,
                                        false,
                                        cx,
                                        |s| s.playback.equalizer.enabled = next,
                                    );
                                }),
                            )
                            .child(
                                toggle_switch(
                                    "eq-comp-toggle",
                                    if zh {
                                        "音量补偿"
                                    } else {
                                        "Volume compensation"
                                    },
                                    eq_comp,
                                    dark,
                                    &theme,
                                )
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    let next = !eq_comp;
                                    apply_eq_update(
                                        &settings_for_comp,
                                        &eq_for_comp,
                                        false,
                                        cx,
                                        |s| s.playback.equalizer.volume_compensation = next,
                                    );
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("eq-reset-button")
                            .px(px(12.0))
                            .py(px(5.0))
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(border_col)
                            .bg(if dark {
                                rgba(0xffffff_10)
                            } else {
                                rgba(0x000000_08)
                            })
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text)
                            .cursor_pointer()
                            .hover(|s| {
                                s.bg(if dark {
                                    rgba(0xffffff_20)
                                } else {
                                    rgba(0x000000_14)
                                })
                            })
                            .tooltip(build_tooltip(if zh {
                                "清空所有频点并重置前级增益"
                            } else {
                                "Clear all EQ bands and reset pre-amp"
                            }))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                apply_eq_update(
                                    &settings_for_reset,
                                    &eq_for_reset,
                                    true,
                                    cx,
                                    |s| {
                                        s.playback.equalizer.bands.clear();
                                        s.playback.replaygain.preamp_db = 0.0;
                                    },
                                );
                            })
                            .child(if zh { "重置" } else { "Reset" }),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(presets_row)
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.text_secondary)
                            .child(hint_text),
                    ),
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
                    .pt(px(14.0))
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
            .child(eq_toolbar)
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
