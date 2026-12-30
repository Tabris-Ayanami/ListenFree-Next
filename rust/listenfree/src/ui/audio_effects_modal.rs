//! Dedicated Apple Liquid Glass Audio Effects & Spatial Soundstage overlay
//! (`AudioEffectsModal`), separate from Settings.
//!
//! Hosts:
//! - Tab 1: Full Parametric Equalizer (`EqualizerView`) on a translucent glass
//!   canvas with Liquid Glass power/compensation switches, presets, and reset.
//! - Tab 2: Spatial Audio & Soundstage scene cards, reactive declarative GPUI
//!   `canvas` soundstage radar/halo visual (0 idle frames), and 6 Liquid Glass
//!   acoustic parameter sliders with live readouts and double-click reset.
//! - Unified Compact Footer: ReplayGain mode Liquid Glass segmented control +
//!   conditional Pre-amp slider calling BOTH `save_settings` AND
//!   `PlaybackInterface::update_settings`.
//!
//! Lazily created when `Models::show_audio_effects` becomes `true` and dropped
//! on close so `EqualizerView::on_release` decrements `spectrum_viewers` back
//! to zero and flushes any pending debounced edits.

use std::{f32::consts::PI, time::Duration};

use cntp_i18n::tr;
use gpui::{
    App, AppContext, BorderStyle, Bounds, ColorExt, Context, Corners, Edges, Element, ElementId,
    Entity, FocusHandle, FontWeight, GlobalElementId, InspectorElementId, InteractiveElement,
    IntoElement, KeyDownEvent, LayoutId, MouseButton, ParentElement, PathBuilder, Pixels,
    Refineable, Render, Role, Rgba, SharedString, StatefulInteractiveElement, Style,
    StyleRefinement, Styled, Task, Window, canvas, div, point, prelude::FluentBuilder, px, quad,
    rgb, rgba, size,
};
use meliora_playback::interface::PlaybackInterface;
use meliora_settings::{
    Settings, SettingsGlobal,
    equalizer::{EqBandKind, EqBandSettings, EqualizerSettings},
    replaygain::ReplayGainMode,
    save_settings,
    spatial::{
        DEFAULT_BASS_BOOST_DB, DEFAULT_CROSSFEED, DEFAULT_ROOM_MIX, DEFAULT_ROOM_SIZE,
        DEFAULT_STEREO_WIDTH, DEFAULT_VOCAL_CLARITY_DB, MAX_BASS_BOOST_DB, MAX_CROSSFEED,
        MAX_ROOM_MIX, MAX_ROOM_SIZE, MAX_STEREO_WIDTH, MAX_VOCAL_CLARITY_DB, MIN_BASS_BOOST_DB,
        MIN_CROSSFEED, MIN_ROOM_MIX, MIN_ROOM_SIZE, MIN_STEREO_WIDTH, MIN_VOCAL_CLARITY_DB,
        SpatialAudioSettings, SpatialPreset,
    },
};
use meliora_ui_core::{
    components::slider::{SLIDER_CHANGE_INTERVAL, slider},
    glass::{self, Material},
};

use crate::ui::{
    components::{
        icons::{LISTENFREE_CLOSE, icon},
        modal::ModalActive,
        segmented_control::segmented_control,
        tooltip::build_tooltip,
    },
    equalizer::view::EqualizerView,
    models::Models,
    theme::Theme,
};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum EffectsTab {
    #[default]
    Equalizer,
    Spatial,
}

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

fn spatial_scene_meta(preset: SpatialPreset, zh: bool) -> (&'static str, &'static str) {
    match preset {
        SpatialPreset::Off => {
            if zh {
                ("关闭", "原声直通")
            } else {
                ("Off", "Bit-exact bypass")
            }
        }
        SpatialPreset::ConcertHall => {
            if zh {
                ("音乐厅", "宽广厅堂混响")
            } else {
                ("Concert Hall", "Expansive hall")
            }
        }
        SpatialPreset::Theater => {
            if zh {
                ("剧场", "临场立体人声")
            } else {
                ("Theater", "Rich stage presence")
            }
        }
        SpatialPreset::Club => {
            if zh {
                ("俱乐部", "澎湃低频律动")
            } else {
                ("Club", "Deep punchy bass")
            }
        }
        SpatialPreset::Studio => {
            if zh {
                ("录音室", "精准近场监听")
            } else {
                ("Studio", "Tight near-field")
            }
        }
        SpatialPreset::Surround3D => {
            if zh {
                ("3D 环绕", "全景声场延展")
            } else {
                ("3D Surround", "Panoramic wrap")
            }
        }
        SpatialPreset::HeadphoneNatural => {
            if zh {
                ("耳机自然声场", "自然串扰减疲劳")
            } else {
                ("Headphone Natural", "Meier crossfeed")
            }
        }
        SpatialPreset::Custom => {
            if zh {
                ("自定义声场", "精细声学调校")
            } else {
                ("Custom", "Tuned acoustic stage")
            }
        }
    }
}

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

fn apply_spatial_immediate(
    settings: &Entity<Settings>,
    cx: &mut App,
    mutate: impl FnOnce(&mut SpatialAudioSettings),
) {
    let next = settings.update(cx, |s, cx| {
        mutate(&mut s.playback.spatial);
        s.playback.spatial.sanitize();
        save_settings(cx, s);
        let spatial = s.playback.spatial;
        cx.notify();
        spatial
    });
    if cx.has_global::<PlaybackInterface>() {
        cx.global::<PlaybackInterface>().set_spatial_audio(next);
    }
}

/// GPU-refracted Liquid Glass droplet thumb for compact modal toggle switches.
struct LiquidSwitchThumb {
    style: StyleRefinement,
    dark: bool,
}

impl Styled for LiquidSwitchThumb {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl IntoElement for LiquidSwitchThumb {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for LiquidSwitchThumb {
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
        glass::paint_liquid_glass_thumb(window, bounds, radius, self.dark, 0.0, 0.25);
        let inset = px(1.0);
        let w = (bounds.size.width - inset * 2.0).max(px(0.0));
        let h = (bounds.size.height - inset * 2.0).max(px(0.0));
        if f32::from(w) > 0.0 && f32::from(h) > 0.0 {
            let inner = Bounds {
                origin: point(bounds.origin.x + inset, bounds.origin.y + inset),
                size: size(w, h),
            };
            let radii = Corners::all(h / 2.0).clamp_radii_for_quad_size(inner.size);
            window.paint_quad(quad(
                inner,
                radii,
                Rgba::new(1.0, 1.0, 1.0, if self.dark { 0.34 } else { 0.30 }),
                Edges::all(px(0.0)),
                rgb(0x000000),
                BorderStyle::Solid,
            ));
        }
    }
}

fn liquid_toggle_switch(
    id: &'static str,
    label: &'static str,
    checked: bool,
    dark: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let track_bg = if checked {
        theme.button_primary
    } else if dark {
        rgba(0x59636c_8a)
    } else {
        rgba(0xa9b1ba_82)
    };
    let track_border = if dark {
        rgba(0xffffff_30)
    } else {
        rgba(0x1c242d_1e)
    };
    let thumb_left = if checked { 18.0 } else { 2.0 };
    div()
        .id(id)
        .role(Role::Switch)
        .flex()
        .items_center()
        .gap(px(9.0))
        .px(px(11.0))
        .py(px(5.0))
        .rounded_full()
        .backdrop_filter(Material::GlassPill.filters())
        .shadow(vec![glass::pill_shadow(dark)])
        .border_1()
        .border_color(if checked {
            theme.button_primary.opacity(0.55)
        } else {
            glass::rim_border(dark)
        })
        .bg(if checked {
            glass::pill_tint(dark, true)
        } else {
            glass::pill_tint(dark, false)
        })
        .cursor_pointer()
        .hover(move |s| s.bg(glass::pill_hover_tint(dark, checked)))
        .child(
            div()
                .relative()
                .w(px(36.0))
                .h(px(20.0))
                .rounded_full()
                .bg(track_bg)
                .border_1()
                .border_color(track_border)
                .flex_shrink_0()
                .child(
                    LiquidSwitchThumb {
                        style: StyleRefinement::default(),
                        dark,
                    }
                    .absolute()
                    .top(px(1.0))
                    .left(px(thumb_left))
                    .w(px(16.0))
                    .h(px(16.0)),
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

fn glass_action_pill(
    id: &'static str,
    label: &'static str,
    dark: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px(px(13.0))
        .py(px(5.5))
        .rounded_full()
        .backdrop_filter(Material::GlassPill.filters())
        .shadow(vec![glass::pill_shadow(dark)])
        .border_1()
        .border_color(glass::rim_border(dark))
        .bg(glass::pill_tint(dark, false))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text)
        .cursor_pointer()
        .hover(move |s| s.bg(glass::pill_hover_tint(dark, false)))
        .child(label)
}

fn push_circle_path(builder: &mut PathBuilder, cx: f32, cy: f32, radius: f32, steps: usize) {
    for i in 0..=steps {
        let angle = (i as f32 / steps as f32) * 2.0 * PI;
        let pt = point(px(cx + angle.cos() * radius), px(cy + angle.sin() * radius));
        if i == 0 {
            builder.move_to(pt);
        } else {
            builder.line_to(pt);
        }
    }
}

fn push_arc_path(
    builder: &mut PathBuilder,
    cx: f32,
    cy: f32,
    radius: f32,
    start_angle: f32,
    end_angle: f32,
    steps: usize,
) {
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let angle = start_angle + (end_angle - start_angle) * t;
        let pt = point(px(cx + angle.cos() * radius), px(cy + angle.sin() * radius));
        if i == 0 {
            builder.move_to(pt);
        } else {
            builder.line_to(pt);
        }
    }
}

/// Purely reactive declarative GPUI `canvas` visualizing the current Spatial
/// Audio soundstage (0 idle animation frames; redraws strictly on parameter change).
fn soundstage_radar(
    spatial: SpatialAudioSettings,
    accent: Rgba,
    dark: bool,
    zh: bool,
    theme: &Theme,
) -> impl IntoElement {
    let enabled = spatial.enabled;
    let active_scale = if enabled { 1.0_f32 } else { 0.25_f32 };
    let (scene_title, _) = spatial_scene_meta(
        if enabled {
            spatial.preset
        } else {
            SpatialPreset::Off
        },
        zh,
    );
    let telemetry: SharedString = if enabled {
        if zh {
            format!(
                "宽度 {:.0}% · 混响 {:.0}% · 串扰 {:.0}%",
                spatial.stereo_width * 100.0,
                spatial.room_mix * 100.0,
                spatial.crossfeed * 100.0
            )
            .into()
        } else {
            format!(
                "Width {:.0}% · Reverb {:.0}% · Crossfeed {:.0}%",
                spatial.stereo_width * 100.0,
                spatial.room_mix * 100.0,
                spatial.crossfeed * 100.0
            )
            .into()
        }
    } else if zh {
        "原声直通 · 零处理开销".into()
    } else {
        "Bit-exact bypass · 0 DSP overhead".into()
    };

    let radar_canvas = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let w: f32 = bounds.size.width.into();
            let h: f32 = bounds.size.height.into();
            if w <= 8.0 || h <= 8.0 {
                return;
            }
            let ox: f32 = bounds.origin.x.into();
            let oy: f32 = bounds.origin.y.into();
            let cx = ox + w * 0.5;
            let cy = oy + h * 0.58;
            let max_r = (h * 0.48).min(w * 0.34).max(24.0);

            // 1. Subtle concentric polar radar rings & crosshairs.
            let ring_color = if dark {
                Rgba::new(1.0, 1.0, 1.0, 0.12)
            } else {
                Rgba::new(0.14, 0.20, 0.28, 0.13)
            };
            let axis_color = if dark {
                Rgba::new(1.0, 1.0, 1.0, 0.08)
            } else {
                Rgba::new(0.14, 0.20, 0.28, 0.08)
            };
            let mut axes = PathBuilder::stroke(px(1.0));
            axes.move_to(point(px(cx - max_r * 1.35), px(cy)));
            axes.line_to(point(px(cx + max_r * 1.35), px(cy)));
            axes.move_to(point(px(cx), px(cy - max_r * 1.08)));
            axes.line_to(point(px(cx), px(cy + max_r * 0.62)));
            if let Ok(path) = axes.build() {
                window.paint_path(path, axis_color);
            }
            for frac in [0.36_f32, 0.68, 1.0] {
                let mut ring = PathBuilder::stroke(px(1.0));
                push_circle_path(&mut ring, cx, cy, max_r * frac, 56);
                if let Ok(path) = ring.build() {
                    window.paint_path(path, ring_color);
                }
            }

            // 2. Reverb ambient room halo (radius ~ room_size, intensity ~ room_mix).
            let room_r = max_r * (0.42 + 0.56 * spatial.room_size.clamp(0.0, 1.0));
            let room_alpha =
                (0.05 + 0.24 * spatial.room_mix.clamp(0.0, 1.0)) * active_scale;
            if room_alpha > 0.01 {
                let mut halo_fill = PathBuilder::fill();
                push_circle_path(&mut halo_fill, cx, cy, room_r, 56);
                if let Ok(path) = halo_fill.build() {
                    window.paint_path(
                        path,
                        Rgba::new(accent.red, accent.green, accent.blue, room_alpha),
                    );
                }
                let mut halo_ring = PathBuilder::stroke(px(1.4));
                push_circle_path(&mut halo_ring, cx, cy, room_r, 56);
                if let Ok(path) = halo_ring.build() {
                    window.paint_path(
                        path,
                        Rgba::new(
                            accent.red,
                            accent.green,
                            accent.blue,
                            (0.22 + 0.55 * spatial.room_mix) * active_scale,
                        ),
                    );
                }
            }

            // 3. Bass boost warm sub-aura around listener center.
            let bass_norm = (spatial.bass_boost_db / MAX_BASS_BOOST_DB).clamp(0.0, 1.0);
            if bass_norm > 0.01 && enabled {
                let bass_r = max_r * (0.28 + 0.34 * bass_norm);
                let mut bass_fill = PathBuilder::fill();
                push_circle_path(&mut bass_fill, cx, cy, bass_r, 40);
                if let Ok(path) = bass_fill.build() {
                    window.paint_path(path, Rgba::new(0.98, 0.56, 0.26, 0.16 * bass_norm));
                }
                let mut bass_stroke = PathBuilder::stroke(px(1.3));
                push_circle_path(&mut bass_stroke, cx, cy, bass_r, 40);
                if let Ok(path) = bass_stroke.build() {
                    window.paint_path(path, Rgba::new(0.98, 0.62, 0.32, 0.48 * bass_norm));
                }
            }

            // 4. Mid-Side stereo soundstage fan (angle sweeps from mono 6° to wide 86°).
            let width_norm = (spatial.stereo_width / MAX_STEREO_WIDTH).clamp(0.0, 1.0);
            let half_spread = (0.10 + 1.38 * width_norm).min(1.48); // radians from -PI/2 (up)
            let start_ang = -PI * 0.5 - half_spread;
            let end_ang = -PI * 0.5 + half_spread;
            let stage_r = max_r * (0.72 + 0.24 * width_norm);

            let mut fan = PathBuilder::fill();
            fan.move_to(point(px(cx), px(cy)));
            let fan_steps = 36;
            for i in 0..=fan_steps {
                let t = i as f32 / fan_steps as f32;
                let a = start_ang + (end_ang - start_ang) * t;
                fan.line_to(point(px(cx + a.cos() * stage_r), px(cy + a.sin() * stage_r)));
            }
            fan.line_to(point(px(cx), px(cy)));
            if let Ok(path) = fan.build() {
                window.paint_path(
                    path,
                    Rgba::new(
                        accent.red,
                        accent.green,
                        accent.blue,
                        (if dark { 0.24 } else { 0.18 }) * active_scale,
                    ),
                );
            }

            // Luminous wave crest arc along the soundstage boundary.
            let mut crest = PathBuilder::stroke(px(2.2));
            push_arc_path(&mut crest, cx, cy, stage_r, start_ang, end_ang, 36);
            if let Ok(path) = crest.build() {
                window.paint_path(
                    path,
                    Rgba::new(
                        accent.red,
                        accent.green,
                        accent.blue,
                        0.85 * active_scale,
                    ),
                );
            }

            // Left & Right virtual speaker vectors + glass beacons.
            let left_pt = point(
                px(cx + start_ang.cos() * stage_r),
                px(cy + start_ang.sin() * stage_r),
            );
            let right_pt = point(
                px(cx + end_ang.cos() * stage_r),
                px(cy + end_ang.sin() * stage_r),
            );
            let mut rays = PathBuilder::stroke(px(1.2));
            rays.move_to(point(px(cx), px(cy)));
            rays.line_to(left_pt);
            rays.move_to(point(px(cx), px(cy)));
            rays.line_to(right_pt);
            if let Ok(path) = rays.build() {
                window.paint_path(
                    path,
                    Rgba::new(accent.red, accent.green, accent.blue, 0.45 * active_scale),
                );
            }

            // 5. Meier crossfeed bridge arc between L and R ear paths.
            let cf = spatial.crossfeed.clamp(0.0, 1.0);
            if cf > 0.01 && enabled {
                let bridge_r = stage_r * 0.52;
                let mut bridge = PathBuilder::stroke(px(1.4 + 1.2 * cf));
                push_arc_path(&mut bridge, cx, cy, bridge_r, start_ang, end_ang, 28);
                if let Ok(path) = bridge.build() {
                    window.paint_path(path, Rgba::new(0.32, 0.84, 0.72, 0.30 + 0.60 * cf));
                }
            }

            // 6. Vocal clarity forward center presence beam.
            let vocal_norm = (spatial.vocal_clarity_db / MAX_VOCAL_CLARITY_DB).clamp(0.0, 1.0);
            if vocal_norm > 0.01 && enabled {
                let beam_r = max_r * (0.45 + 0.48 * vocal_norm);
                let mut beam = PathBuilder::stroke(px(2.0 + 1.5 * vocal_norm));
                beam.move_to(point(px(cx), px(cy)));
                beam.line_to(point(px(cx), px(cy - beam_r)));
                if let Ok(path) = beam.build() {
                    window.paint_path(path, Rgba::new(0.95, 0.98, 1.0, 0.35 + 0.55 * vocal_norm));
                }
            }

            // 7. L / R beacon nodes & center listener orb.
            for beacon in [left_pt, right_pt] {
                let br = px(4.5);
                window.paint_quad(quad(
                    Bounds::new(
                        point(beacon.x - br, beacon.y - br),
                        size(br * 2.0, br * 2.0),
                    ),
                    Corners::all(br),
                    Rgba::new(accent.red, accent.green, accent.blue, 0.90 * active_scale),
                    Edges::all(px(1.2)),
                    Rgba::new(1.0, 1.0, 1.0, 0.75 * active_scale),
                    BorderStyle::Solid,
                ));
            }
            let lr = px(6.5);
            window.paint_quad(quad(
                Bounds::new(point(px(cx) - lr, px(cy) - lr), size(lr * 2.0, lr * 2.0)),
                Corners::all(lr),
                if dark {
                    Rgba::new(0.94, 0.97, 1.0, 0.90)
                } else {
                    Rgba::new(0.16, 0.22, 0.30, 0.88)
                },
                Edges::all(px(1.5)),
                Rgba::new(accent.red, accent.green, accent.blue, 0.75 * active_scale),
                BorderStyle::Solid,
            ));
        },
    )
    .size_full();

    div()
        .relative()
        .w_full()
        .h(px(138.0))
        .flex_shrink_0()
        .rounded(px(16.0))
        .overflow_hidden()
        .bg(if dark {
            rgba(0x0d121a_48)
        } else {
            rgba(0xffffff_42)
        })
        .border_1()
        .border_color(glass::rim_border(dark))
        .child(radar_canvas)
        .child(
            div()
                .absolute()
                .top(px(10.0))
                .left(px(12.0))
                .px(px(9.0))
                .py(px(3.0))
                .rounded_full()
                .bg(glass::pill_tint(dark, enabled))
                .border_1()
                .border_color(if enabled {
                    accent.opacity(0.55)
                } else {
                    glass::rim_border(dark)
                })
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if enabled {
                    theme.text
                } else {
                    theme.text_secondary
                })
                .child(scene_title),
        )
        .child(
            div()
                .absolute()
                .top(px(10.0))
                .right(px(12.0))
                .px(px(9.0))
                .py(px(3.0))
                .rounded_full()
                .bg(if dark {
                    rgba(0x161d28_66)
                } else {
                    rgba(0xffffff_72)
                })
                .border_1()
                .border_color(if dark {
                    rgba(0xffffff_1c)
                } else {
                    rgba(0x1c242d_14)
                })
                .text_size(px(11.0))
                .text_color(theme.text_secondary)
                .child(telemetry),
        )
        .child(
            div()
                .absolute()
                .bottom(px(8.0))
                .left(px(14.0))
                .text_size(px(10.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_secondary)
                .child("L"),
        )
        .child(
            div()
                .absolute()
                .bottom(px(8.0))
                .right(px(14.0))
                .text_size(px(10.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_secondary)
                .child("R"),
        )
}

#[allow(clippy::too_many_arguments)]
fn spatial_slider_card(
    id: &'static str,
    title: &'static str,
    readout: String,
    value: f32,
    min: f32,
    max: f32,
    default_value: f32,
    enabled: bool,
    dark: bool,
    theme: &Theme,
    settings: Entity<Settings>,
    weak_self: gpui::WeakEntity<AudioEffectsModal>,
    apply: impl Fn(&mut SpatialAudioSettings, f32) + Clone + 'static,
) -> impl IntoElement {
    let range = (max - min).max(f32::EPSILON);
    let norm = ((value - min) / range).clamp(0.0, 1.0);
    let settings_drag = settings.clone();
    let weak_drag = weak_self.clone();
    let apply_drag = apply.clone();

    div()
        .flex_1()
        .min_w(px(0.0))
        .rounded(px(14.0))
        .px(px(12.0))
        .py(px(8.0))
        .bg(if dark {
            rgba(0x0d121a_44)
        } else {
            rgba(0xffffff_4a)
        })
        .border_1()
        .border_color(if dark {
            rgba(0xffffff_20)
        } else {
            rgba(0xffffff_8c)
        })
        .when(!enabled, |d| d.opacity(0.72))
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text)
                        .child(title),
                )
                .child(
                    div()
                        .px(px(7.0))
                        .py(px(1.5))
                        .rounded_full()
                        .bg(if dark {
                            rgba(0xffffff_12)
                        } else {
                            rgba(0x1c242d_0c)
                        })
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if enabled {
                            theme.text
                        } else {
                            theme.text_secondary
                        })
                        .child(readout),
                ),
        )
        .child(
            slider()
                .id(id)
                .w_full()
                .h(px(18.0))
                .rounded_full()
                .change_interval(SLIDER_CHANGE_INTERVAL)
                .value(norm)
                .on_change(move |t, _, cx| {
                    let next_val = (min + range * t).clamp(min, max);
                    let next_spatial = settings_drag.update(cx, |s, _| {
                        s.playback.spatial.enabled = true;
                        s.playback.spatial.preset = SpatialPreset::Custom;
                        apply_drag(&mut s.playback.spatial, next_val);
                        s.playback.spatial.sanitize();
                        s.playback.spatial
                    });
                    if cx.has_global::<PlaybackInterface>() {
                        cx.global::<PlaybackInterface>()
                            .set_spatial_audio(next_spatial);
                    }
                    if let Some(this) = weak_drag.upgrade() {
                        this.update(cx, |this, cx| {
                            cx.notify();
                            this.schedule_settings_save(cx);
                        });
                    }
                })
                .on_double_click(move |_, cx| {
                    apply_spatial_immediate(&settings, cx, |spatial| {
                        spatial.preset = SpatialPreset::Custom;
                        apply(spatial, default_value);
                    });
                    if let Some(this) = weak_self.upgrade() {
                        this.update(cx, |_, cx| cx.notify());
                    }
                }),
        )
}

pub(crate) struct AudioEffectsModal {
    tab: EffectsTab,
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
            meliora_ui_core::canvas_background::observe_palette(cx, |_, cx| cx.notify()).detach();
            cx.on_release(|this: &mut Self, cx| {
                if this.save_task.take().is_some() {
                    this.settings
                        .update(cx, |settings, cx| save_settings(cx, settings));
                }
            })
            .detach();
            Self {
                tab: EffectsTab::Equalizer,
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

    fn schedule_settings_save(&mut self, cx: &mut Context<Self>) {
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

    fn render_eq_tab(
        &self,
        eq_settings: &EqualizerSettings,
        dark: bool,
        zh: bool,
        theme: &Theme,
    ) -> impl IntoElement {
        let eq_enabled = eq_settings.enabled;
        let eq_comp = eq_settings.volume_compensation;
        let settings_for_enable = self.settings.clone();
        let eq_for_enable = self.eq.clone();
        let settings_for_comp = self.settings.clone();
        let eq_for_comp = self.eq.clone();
        let settings_for_reset = self.settings.clone();
        let eq_for_reset = self.eq.clone();

        let hint_text: SharedString = if zh {
            "点击曲线添加频点 · 拖动调节 · 右键删除"
        } else {
            "Click curve to add · Drag to tune · Right-click to remove"
        }
        .into();

        let mut presets_row = div().flex().flex_wrap().items_center().gap(px(6.0));
        for (preset_idx, preset) in EQ_PRESETS.iter().enumerate() {
            let active = preset_matches(eq_settings, preset);
            let settings_for_preset = self.settings.clone();
            let eq_for_preset = self.eq.clone();
            let label = if zh { preset.label_zh } else { preset.label_en };
            let hover_bg = if active {
                theme.button_primary_hover
            } else {
                glass::pill_hover_tint(dark, false)
            };
            let hover_text = theme.text;
            presets_row = presets_row.child(
                div()
                    .id(("eq-preset", preset_idx))
                    .px(px(11.0))
                    .py(px(4.5))
                    .rounded_full()
                    .text_xs()
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .cursor_pointer()
                    .backdrop_filter(Material::GlassPill.filters())
                    .shadow(vec![glass::pill_shadow(dark)])
                    .border_1()
                    .border_color(if active {
                        rgba(0xffffff_4a)
                    } else {
                        glass::rim_border(dark)
                    })
                    .bg(if active {
                        theme.button_primary
                    } else {
                        glass::pill_tint(dark, false)
                    })
                    .text_color(if active {
                        theme.button_primary_text
                    } else {
                        theme.text_secondary
                    })
                    .hover(move |s| {
                        if active {
                            s.bg(hover_bg)
                        } else {
                            s.bg(hover_bg).text_color(hover_text)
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

        div()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .px(px(18.0))
                    .pt(px(12.0))
                    .pb(px(10.0))
                    .flex()
                    .flex_col()
                    .gap(px(9.0))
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
                                        liquid_toggle_switch(
                                            "eq-power-toggle",
                                            if zh { "启用均衡器" } else { "Enable Equalizer" },
                                            eq_enabled,
                                            dark,
                                            theme,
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
                                        liquid_toggle_switch(
                                            "eq-comp-toggle",
                                            if zh {
                                                "音量补偿"
                                            } else {
                                                "Volume Compensation"
                                            },
                                            eq_comp,
                                            dark,
                                            theme,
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
                                glass_action_pill(
                                    "eq-reset-button",
                                    if zh { "重置" } else { "Reset" },
                                    dark,
                                    theme,
                                )
                                .tooltip(build_tooltip(if zh {
                                    "清空所有均衡器频点"
                                } else {
                                    "Clear all EQ bands"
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
                                        },
                                    );
                                }),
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
                    ),
            )
            .child(
                // Translucent glass canvas hosts EqualizerView directly with zero opaque box behind it.
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .px(px(18.0))
                    .pb(px(12.0))
                    .flex()
                    .flex_col()
                    .child(self.eq.clone()),
            )
    }

    fn render_spatial_tab(
        &self,
        spatial: SpatialAudioSettings,
        dark: bool,
        zh: bool,
        theme: &Theme,
        weak_self: gpui::WeakEntity<Self>,
    ) -> impl IntoElement {
        let enabled = spatial.enabled;
        let settings_power = self.settings.clone();
        let settings_reset = self.settings.clone();
        let accent = theme.button_primary;

        let build_scene_card = |idx: usize, preset: SpatialPreset| {
            let active = if preset == SpatialPreset::Off {
                !enabled
            } else {
                enabled && spatial.preset == preset
            };
            let (name, desc) = spatial_scene_meta(preset, zh);
            let settings_card = self.settings.clone();
            div()
                .id(("spatial-scene", idx))
                .flex_1()
                .min_w(px(0.0))
                .px(px(11.0))
                .py(px(8.0))
                .rounded(px(14.0))
                .cursor_pointer()
                .backdrop_filter(Material::GlassCard.filters())
                .shadow(vec![glass::pill_shadow(dark)])
                .border_1()
                .border_color(if active {
                    accent.opacity(0.85)
                } else {
                    glass::rim_border(dark)
                })
                .bg(if active {
                    accent.opacity(if dark { 0.28 } else { 0.18 })
                } else {
                    glass::pill_tint(dark, false)
                })
                .hover(move |s| {
                    if active {
                        s.bg(accent.opacity(if dark { 0.34 } else { 0.24 }))
                    } else {
                        s.bg(glass::pill_hover_tint(dark, false))
                    }
                })
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    apply_spatial_immediate(&settings_card, cx, |s| s.apply_preset(preset));
                })
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(if active {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(theme.text)
                                .truncate()
                                .child(name),
                        )
                        .when(active, |row| {
                            row.child(
                                div()
                                    .size(px(6.0))
                                    .rounded_full()
                                    .bg(accent)
                                    .flex_shrink_0(),
                            )
                        }),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(theme.text_secondary)
                        .truncate()
                        .child(desc),
                )
        };

        let mut row1 = div().w_full().flex().items_stretch().gap(px(8.0));
        for (idx, &preset) in SpatialPreset::SCENES[..4].iter().enumerate() {
            row1 = row1.child(build_scene_card(idx, preset));
        }
        let mut row2 = div().w_full().flex().items_stretch().gap(px(8.0));
        for (offset, &preset) in SpatialPreset::SCENES[4..].iter().enumerate() {
            row2 = row2.child(build_scene_card(offset + 4, preset));
        }

        let fmt_db = |v: f32| {
            if v.abs() < 0.05 {
                "0.0 dB".to_owned()
            } else {
                format!("+{v:.1} dB")
            }
        };

        let sliders_grid = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(10.0))
                    .child(spatial_slider_card(
                        "spatial-stereo-width",
                        if zh { "声场宽度" } else { "Stereo Width" },
                        format!("{:.0}%", spatial.stereo_width * 100.0),
                        spatial.stereo_width,
                        MIN_STEREO_WIDTH,
                        MAX_STEREO_WIDTH,
                        DEFAULT_STEREO_WIDTH,
                        enabled,
                        dark,
                        theme,
                        self.settings.clone(),
                        weak_self.clone(),
                        |s, v| s.stereo_width = v,
                    ))
                    .child(spatial_slider_card(
                        "spatial-room-size",
                        if zh { "空间规模" } else { "Room Size" },
                        format!("{:.0}%", spatial.room_size * 100.0),
                        spatial.room_size,
                        MIN_ROOM_SIZE,
                        MAX_ROOM_SIZE,
                        DEFAULT_ROOM_SIZE,
                        enabled,
                        dark,
                        theme,
                        self.settings.clone(),
                        weak_self.clone(),
                        |s, v| s.room_size = v,
                    )),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(10.0))
                    .child(spatial_slider_card(
                        "spatial-room-mix",
                        if zh { "混响深度" } else { "Reverb Mix" },
                        format!("{:.0}%", spatial.room_mix * 100.0),
                        spatial.room_mix,
                        MIN_ROOM_MIX,
                        MAX_ROOM_MIX,
                        DEFAULT_ROOM_MIX,
                        enabled,
                        dark,
                        theme,
                        self.settings.clone(),
                        weak_self.clone(),
                        |s, v| s.room_mix = v,
                    ))
                    .child(spatial_slider_card(
                        "spatial-crossfeed",
                        if zh { "耳机串扰" } else { "Crossfeed" },
                        format!("{:.0}%", spatial.crossfeed * 100.0),
                        spatial.crossfeed,
                        MIN_CROSSFEED,
                        MAX_CROSSFEED,
                        DEFAULT_CROSSFEED,
                        enabled,
                        dark,
                        theme,
                        self.settings.clone(),
                        weak_self.clone(),
                        |s, v| s.crossfeed = v,
                    )),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(10.0))
                    .child(spatial_slider_card(
                        "spatial-bass-boost",
                        if zh { "重低音增强" } else { "Bass Boost" },
                        fmt_db(spatial.bass_boost_db),
                        spatial.bass_boost_db,
                        MIN_BASS_BOOST_DB,
                        MAX_BASS_BOOST_DB,
                        DEFAULT_BASS_BOOST_DB,
                        enabled,
                        dark,
                        theme,
                        self.settings.clone(),
                        weak_self.clone(),
                        |s, v| s.bass_boost_db = v,
                    ))
                    .child(spatial_slider_card(
                        "spatial-vocal-clarity",
                        if zh { "人声清澈度" } else { "Vocal Clarity" },
                        fmt_db(spatial.vocal_clarity_db),
                        spatial.vocal_clarity_db,
                        MIN_VOCAL_CLARITY_DB,
                        MAX_VOCAL_CLARITY_DB,
                        DEFAULT_VOCAL_CLARITY_DB,
                        enabled,
                        dark,
                        theme,
                        self.settings.clone(),
                        weak_self,
                        |s, v| s.vocal_clarity_db = v,
                    )),
            );

        div()
            .id("spatial-tab-scroll")
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_y_scroll()
            .px(px(18.0))
            .py(px(12.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        liquid_toggle_switch(
                            "spatial-power-toggle",
                            if zh {
                                "启用空间音效"
                            } else {
                                "Enable Spatial Audio"
                            },
                            enabled,
                            dark,
                            theme,
                        )
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            let next = !enabled;
                            apply_spatial_immediate(&settings_power, cx, |s| {
                                s.enabled = next;
                                if next && s.preset == SpatialPreset::Off {
                                    s.preset = SpatialPreset::Custom;
                                }
                            });
                        }),
                    )
                    .child(
                        glass_action_pill(
                            "spatial-reset-button",
                            if zh { "重置" } else { "Reset" },
                            dark,
                            theme,
                        )
                        .tooltip(build_tooltip(if zh {
                            "恢复所有声场参数为默认直通状态"
                        } else {
                            "Reset all spatial soundstage parameters to bypass"
                        }))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            apply_spatial_immediate(&settings_reset, cx, |s| {
                                *s = SpatialAudioSettings::default();
                            });
                        }),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(7.0))
                    .child(row1)
                    .child(row2),
            )
            .child(soundstage_radar(spatial, accent, dark, zh, theme))
            .child(sliders_grid)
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

        let theme = meliora_ui_core::canvas_background::accent_theme(cx).clone();
        let bg = theme.background_primary;
        let dark = 0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5;
        let zh = {
            let lang = &self.settings.read(cx).interface.language;
            lang.is_empty() || lang.starts_with("zh")
        };

        let (eq_settings, spatial_settings, rg_settings) = {
            let s = self.settings.read(cx);
            (
                s.playback.equalizer.clone(),
                s.playback.spatial,
                s.playback.replaygain,
            )
        };
        let rg_mode = rg_settings.mode;
        let settings_for_mode = self.settings.clone();
        let settings_for_preamp = self.settings.clone();
        let settings_for_preamp_reset = self.settings.clone();
        let weak_self = cx.entity().downgrade();
        let weak_for_tab = weak_self.clone();
        let weak_for_preamp = weak_self.clone();

        let vp = window.viewport_size();
        let card_w = (f32::from(vp.width) - 48.0).clamp(460.0, 860.0);
        let card_h = (f32::from(vp.height) - 48.0).clamp(500.0, 720.0);

        let divider_col = if dark {
            rgba(0xffffff_1a)
        } else {
            rgba(0x1c242d_14)
        };

        let title_text: SharedString = if zh {
            "音效与声场"
        } else {
            "Audio Effects & Spatial"
        }
        .into();
        let subtitle_text: SharedString = if zh {
            "参数均衡器 · 空间声场 · 响度均衡"
        } else {
            "Parametric EQ · Spatial Soundstage · ReplayGain"
        }
        .into();

        let tab_switcher = segmented_control("audio-effects-tab")
            .fit_content()
            .option(EffectsTab::Equalizer, if zh { "均衡器" } else { "Equalizer" })
            .option(
                EffectsTab::Spatial,
                if zh { "空间音效" } else { "Spatial Audio" },
            )
            .selected(self.tab)
            .on_change(move |tab, _, cx| {
                if let Some(this) = weak_for_tab.upgrade() {
                    this.update(cx, |this, cx| {
                        if this.tab != *tab {
                            this.tab = *tab;
                            cx.notify();
                        }
                    });
                }
            });

        let close_btn = div()
            .id("audio-effects-close")
            .size(px(32.0))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .backdrop_filter(Material::GlassPill.filters())
            .shadow(vec![glass::pill_shadow(dark)])
            .border_1()
            .border_color(glass::rim_border(dark))
            .bg(glass::pill_tint(dark, false))
            .hover(move |s| s.bg(glass::pill_hover_tint(dark, false)))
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

        let preamp_norm = ((rg_settings.preamp_db as f32 + 6.0) / 12.0).clamp(0.0, 1.0);
        let footer = div()
            .w_full()
            .flex_shrink_0()
            .rounded_b(px(23.0))
            .px(px(18.0))
            .py(px(10.0))
            .border_t_1()
            .border_color(divider_col)
            .bg(if dark {
                rgba(0x0d121a_38)
            } else {
                rgba(0xffffff_3c)
            })
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(14.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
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
                                let playback = settings_for_mode.update(cx, |settings, cx| {
                                    settings.playback.replaygain.mode = *mode;
                                    save_settings(cx, settings);
                                    let pb = settings.playback.clone();
                                    cx.notify();
                                    pb
                                });
                                if cx.has_global::<PlaybackInterface>() {
                                    cx.global::<PlaybackInterface>().update_settings(playback);
                                }
                            }),
                    ),
            )
            .when(rg_mode != ReplayGainMode::Off, |row| {
                row.child(
                    div()
                        .flex_1()
                        .min_w(px(210.0))
                        .max_w(px(300.0))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_secondary)
                                .flex_shrink_0()
                                .child(tr!("RG_PREAMP_LABEL")),
                        )
                        .child(
                            div().flex_1().min_w(px(100.0)).child(
                                slider()
                                    .id("effects-rg-preamp-track")
                                    .w_full()
                                    .h(px(18.0))
                                    .rounded_full()
                                    .change_interval(SLIDER_CHANGE_INTERVAL)
                                    .value(preamp_norm)
                                    .on_change(move |t, _, cx| {
                                        let db = (-6.0 + 12.0 * t).clamp(-6.0, 6.0) as f64;
                                        let playback =
                                            settings_for_preamp.update(cx, |settings, _| {
                                                settings.playback.replaygain.preamp_db = db;
                                                settings.playback.clone()
                                            });
                                        if cx.has_global::<PlaybackInterface>() {
                                            cx.global::<PlaybackInterface>()
                                                .update_settings(playback);
                                        }
                                        if let Some(this) = weak_for_preamp.upgrade() {
                                            this.update(cx, |this, cx| {
                                                cx.notify();
                                                this.schedule_settings_save(cx);
                                            });
                                        }
                                    })
                                    .on_double_click(move |_, cx| {
                                        let playback = settings_for_preamp_reset.update(
                                            cx,
                                            |settings, cx| {
                                                settings.playback.replaygain.preamp_db = 0.0;
                                                save_settings(cx, settings);
                                                let pb = settings.playback.clone();
                                                cx.notify();
                                                pb
                                            },
                                        );
                                        if cx.has_global::<PlaybackInterface>() {
                                            cx.global::<PlaybackInterface>()
                                                .update_settings(playback);
                                        }
                                    }),
                            ),
                        )
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded_full()
                                .bg(glass::pill_tint(dark, false))
                                .border_1()
                                .border_color(glass::rim_border(dark))
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .flex_shrink_0()
                                .child(format!("{:+.1} dB", rg_settings.preamp_db)),
                        ),
                )
            });

        let card = div()
            .id("audio-effects-card")
            .role(Role::Dialog)
            .track_focus(&self.focus_handle)
            .w(px(card_w))
            .h(px(card_h))
            .rounded(px(24.0))
            .backdrop_filter(Material::Sheet.filters())
            .bg(Material::Sheet.tint_color(theme.background_primary))
            .border_1()
            .border_color(glass::rim_border(dark))
            .shadow(vec![glass::contact_shadow(dark)])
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
                    .rounded_t(px(23.0))
                    .px(px(20.0))
                    .py(px(13.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .border_b_1()
                    .border_color(divider_col)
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
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(tab_switcher)
                            .child(close_btn),
                    ),
            )
            .map(|card| match self.tab {
                EffectsTab::Equalizer => {
                    card.child(self.render_eq_tab(&eq_settings, dark, zh, &theme))
                }
                EffectsTab::Spatial => card.child(self.render_spatial_tab(
                    spatial_settings,
                    dark,
                    zh,
                    &theme,
                    weak_self,
                )),
            })
            .child(footer);

        div()
            .id("audio-effects-modal-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .bg(if dark {
                rgba(0x000000_48)
            } else {
                rgba(0x0f1722_2c)
            })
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
