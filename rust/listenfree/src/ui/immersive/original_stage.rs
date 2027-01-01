//! Original ImmersiveStage.qml: real transport, bottom hotzone, Fume article,
//! Liquid Glass settings/sources sheets, and online + local MV integration.
use super::*;
use meliora_settings::interface::ImmersivePreferences;
use meliora_ui_core::glass;
use palette::IntoColor;

#[cfg(all(windows, feature = "online_sources"))]
use meliora_core::online_sources::mv::{MvCandidate, MvSource};
#[cfg(all(windows, feature = "online_sources"))]
use meliora_ui_core::components::textbox::Textbox;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Popup {
    Settings,
    Sources,
}

pub(super) struct OriginalStage {
    #[cfg(windows)]
    pub video: video_backdrop::VideoBackdrop,
    pub fume: fume_view::FumeView,
    folia: folia_view::FoliaView,
    shown: bool,
    from: f32,
    header_from: f32,
    header_hovered: bool,
    header_changed: Instant,
    changed: Instant,
    last_touch: Instant,
    drag: bool,
    pub(super) popup: Option<Popup>,
    tab: usize,
    hide_task: Option<Task<()>>,
    #[cfg(all(windows, feature = "online_sources"))]
    mv_search_input: Option<Entity<Textbox>>,
    #[cfg(all(windows, feature = "online_sources"))]
    mv_search_prefilled: Option<(u64, String)>,
}

impl Default for OriginalStage {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            #[cfg(windows)]
            video: Default::default(),
            fume: Default::default(),
            folia: Default::default(),
            shown: true,
            from: 1.,
            header_from: 1.,
            header_hovered: false,
            header_changed: now,
            changed: now,
            last_touch: now,
            drag: false,
            popup: None,
            tab: 0,
            hide_task: None,
            #[cfg(all(windows, feature = "online_sources"))]
            mv_search_input: None,
            #[cfg(all(windows, feature = "online_sources"))]
            mv_search_prefilled: None,
        }
    }
}

impl OriginalStage {
    fn alpha(&self, ms: u64) -> (f32, bool) {
        let to = if self.shown { 1. } else { 0. };
        if ms == 0 {
            return (to, false);
        }
        let t = (self.changed.elapsed().as_secs_f32() * 1000. / ms as f32).clamp(0., 1.);
        (
            self.from + (to - self.from) * t,
            t < 1. && (to - self.from).abs() > 0.001,
        )
    }
    fn header_shown(&self) -> bool {
        self.shown || self.header_hovered
    }
    fn header_alpha(&self, reduced: bool) -> (f32, bool) {
        let to = if self.header_shown() { 1. } else { 0. };
        if reduced {
            return (to, false);
        }
        let t = (self.header_changed.elapsed().as_secs_f32() * 1000. / 180.).clamp(0., 1.);
        (
            self.header_from + (to - self.header_from) * t,
            t < 1. && (to - self.header_from).abs() > 0.001,
        )
    }
    fn set_shown(&mut self, shown: bool, ms: u64) {
        if self.shown != shown {
            let was_header = self.header_shown();
            let header_from = self.header_alpha(ms == 0).0;
            self.from = self.alpha(ms).0;
            self.shown = shown;
            self.changed = Instant::now();
            if was_header != self.header_shown() {
                self.header_from = header_from;
                self.header_changed = self.changed;
            }
        }
    }
    /// The top-right window-control hot zone is independent of the bottom
    /// transport timer. Keep the window controls visible while the pointer
    /// remains over them, even if the transport has already auto-hidden.
    fn set_header_hovered(&mut self, hovered: bool, reduced: bool) -> bool {
        if self.header_hovered == hovered {
            return false;
        }
        let was_header = self.header_shown();
        let header_from = self.header_alpha(reduced).0;
        self.header_hovered = hovered;
        if was_header != self.header_shown() {
            self.header_from = header_from;
            self.header_changed = Instant::now();
            true
        } else {
            false
        }
    }
    pub fn reset(&mut self, _cx: &mut App) {
        #[cfg(windows)]
        self.video.reset(_cx);
        *self = Default::default();
    }
}

fn header_hot_zone(width: f32, x: f32, y: f32) -> bool {
    // The visible three buttons occupy 86 logical px + 9px right inset.
    // Include a generous approach region without covering the whole header.
    x >= (width - 144.).max(0.) && x < width && (0. .. 56.).contains(&y)
}

fn change_pref(cx: &mut App, change: impl FnOnce(&mut ImmersivePreferences)) {
    let model = cx.global::<SettingsGlobal>().model.clone();
    model.update(cx, |s, cx| {
        change(&mut s.interface.immersive);
        meliora_settings::save_settings(cx, s);
        cx.notify();
    });
}

fn button(id: &'static str, path: &'static str, diameter: f32, glyph: f32) -> Stateful<Div> {
    ImmersiveView::classic_round_button(id, diameter, true)
        .child(icon(path).size(px(glyph)).text_color(gpui::rgb(0xffffff)))
}

/// Circular Apple Liquid Glass close button for Original Stage sheets.
fn glass_close_button(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(32.))
        .rounded_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(glass::rim_border(true))
        .bg(glass::pill_tint(true, false))
        .shadow(vec![glass::pill_shadow(true)])
        .cursor_pointer()
        .hover(|d| d.bg(glass::pill_hover_tint(true, false)))
        .active(|d| d.bg(glass::pill_tint(true, true)))
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            cx.stop_propagation();
            window.prevent_default();
        })
        .child(
            icon("!bundled:icons/listenfree-close.svg")
                .size(px(16.))
                .text_color(gpui::rgb(0xf4f7fc)),
        )
}

/// Compact Liquid Glass pill button used in MV controls and actions.
#[cfg(windows)]
fn glass_pill_action(
    id: &'static str,
    label: &'static str,
    active: bool,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(34.))
        .px(px(14.))
        .rounded_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.5))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if active {
            gpui::rgb(0xf8fbff)
        } else {
            gpui::rgba(0xe8eef8e0)
        })
        .border_1()
        .border_color(if active {
            gpui::rgba(0xa8ccffaa)
        } else {
            glass::rim_border(true)
        })
        .bg(glass::pill_tint(true, active))
        .shadow(vec![glass::pill_shadow(true)])
        .opacity(if enabled { 1. } else { 0.45 })
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(move |d| {
                    d.bg(glass::pill_hover_tint(true, active))
                        .text_color(gpui::rgb(0xffffff))
                })
                .active(|d| d.bg(glass::pill_tint(true, true)))
        })
        .child(label)
}

/// Translucent Liquid Glass inner selection card for Settings & Sources sheets.
fn choice(label: &str, detail: &str, symbol: &str, selected: bool, enabled: bool) -> Stateful<Div> {
    div()
        .id(SharedString::from(label))
        .overflow_hidden()
        .flex()
        .items_center()
        .h(px(62.))
        .gap(px(12.))
        .px(px(12.))
        .rounded(px(14.))
        .border_1()
        .border_color(if selected {
            gpui::rgba(0xa8ccff99)
        } else {
            gpui::rgba(0xffffff1a)
        })
        .bg(if selected {
            gpui::rgba(0xffffff24)
        } else {
            gpui::rgba(0xffffff0e)
        })
        .when(selected, |d| d.shadow(vec![glass::pill_shadow(true)]))
        .opacity(if enabled { 1. } else { 0.48 })
        .when(enabled, |d| {
            d.cursor_pointer().hover(move |d| {
                d.bg(if selected {
                    gpui::rgba(0xffffff2d)
                } else {
                    gpui::rgba(0xffffff1a)
                })
                .border_color(if selected {
                    gpui::rgba(0xbad8ffbb)
                } else {
                    gpui::rgba(0xffffff2e)
                })
            })
        })
        .child(
            div()
                .size(px(36.))
                .flex_shrink_0()
                .rounded(px(10.))
                .border_1()
                .border_color(if selected {
                    gpui::rgba(0xb4d4ff58)
                } else {
                    gpui::rgba(0xffffff18)
                })
                .bg(if selected {
                    gpui::rgba(0x9ec5ff36)
                } else {
                    gpui::rgba(0xffffff14)
                })
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(18.))
                .text_color(if selected {
                    gpui::rgb(0xf2f7ff)
                } else {
                    gpui::rgb(0xc1d0e4)
                })
                .child(symbol.to_owned()),
        )
        .child(
            div()
                .min_w(px(0.))
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(gpui::rgb(0xf4f7fc))
                        .text_ellipsis()
                        .child(label.to_owned()),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(gpui::rgba(0xd2ddeb9c))
                        .text_ellipsis()
                        .child(if enabled {
                            detail.to_owned()
                        } else {
                            format!("{detail} · 不可用")
                        }),
                ),
        )
}

#[cfg(all(windows, feature = "online_sources"))]
fn format_mv_duration(ms: Option<u64>) -> String {
    let Some(ms) = ms.filter(|&v| v > 0) else {
        return "--:--".into();
    };
    let total_secs = ms / 1000;
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

impl ImmersiveView {
    pub(super) fn original_stage_ms(cx: &App) -> u64 {
        if reduced_motion_enabled(cx) { 0 } else { 220 }
    }

    pub(super) fn original_stage_touch(&mut self, cx: &mut Context<Self>) {
        let ms = Self::original_stage_ms(cx);
        self.original_stage.last_touch = Instant::now();
        let changed = !self.original_stage.shown;
        self.original_stage.set_shown(true, ms);
        if changed {
            cx.notify();
        }
        if self.original_stage.hide_task.is_some() {
            return;
        }
        self.original_stage.hide_task = Some(cx.spawn(async move |weak, cx| loop {
            let remaining = weak
                .read_with(cx, |this, cx| {
                    let delay = Duration::from_secs(
                        cx.global::<SettingsGlobal>()
                            .model
                            .read(cx)
                            .interface
                            .immersive
                            .delay() as u64,
                    );
                    delay
                        .saturating_sub(this.original_stage.last_touch.elapsed())
                        .max(Duration::from_millis(50))
                })
                .unwrap_or(Duration::from_millis(50));
            cx.background_executor().timer(remaining).await;
            let stop = weak
                .update(cx, |this, cx| {
                    if !this.active || this.stage_mode != ImmersiveStageMode::Original {
                        this.original_stage.hide_task = None;
                        return true;
                    }
                    let delay = Duration::from_secs(
                        cx.global::<SettingsGlobal>()
                            .model
                            .read(cx)
                            .interface
                            .immersive
                            .delay() as u64,
                    );
                    if this.original_stage.drag
                        || this.original_stage.popup.is_some()
                        || *cx.global::<Models>().detail_show_queue.read(cx)
                    {
                        this.original_stage.last_touch = Instant::now();
                        return false;
                    }
                    if this.original_stage.last_touch.elapsed() >= delay {
                        this.original_stage
                            .set_shown(false, Self::original_stage_ms(cx));
                        this.original_stage.hide_task = None;
                        cx.notify();
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(true);
            if stop {
                break;
            }
        }));
    }

    pub(super) fn original_stage_popup(&mut self, popup: Option<Popup>, cx: &mut Context<Self>) {
        if popup.is_some() {
            cx.global::<Models>()
                .detail_show_queue
                .clone()
                .write(cx, false);
        }
        self.original_stage.popup = popup;
        self.original_stage.tab = 0;
        #[cfg(all(windows, feature = "online_sources"))]
        if popup == Some(Popup::Sources) {
            self.ensure_mv_search_input(cx);
        }
        if popup.is_none() {
            self.focus_pending = true;
        }
        self.original_stage_touch(cx);
        cx.notify();
    }

    #[cfg(all(windows, feature = "online_sources"))]
    fn ensure_mv_search_input(&mut self, cx: &mut Context<Self>) {
        let textbox = self
            .original_stage
            .mv_search_input
            .get_or_insert_with(|| {
                let weak = cx.entity().downgrade();
                let tb = Textbox::new_with_submit(
                    cx,
                    gpui::StyleRefinement::default(),
                    move |cx| {
                        if let Some(view) = weak.upgrade() {
                            view.update(cx, |this, cx| this.run_mv_search(None, cx));
                        }
                    },
                );
                let input = tb.read(cx).input_model();
                input.update(cx, |input, cx| {
                    input.set_placeholder(cx, "输入歌名、歌手或 BV 号搜索 MV…".into());
                    input.set_placeholder_contrast(
                        gpui::hsla(0.0, 0.0, 1.0, 0.44),
                        gpui::hsla(0.0, 0.0, 1.0, 0.62),
                        cx,
                    );
                });
                tb
            })
            .clone();

        let default_query = self.mv_track_hint(cx).default_query();
        let should_prefill = match &self.original_stage.mv_search_prefilled {
            None => true,
            Some((prev_epoch, prev_q)) => {
                *prev_epoch != self.track_epoch
                    || (prev_q.is_empty() && !default_query.is_empty())
            }
        };
        if should_prefill {
            let next_value: SharedString = default_query.clone().into();
            textbox.update(cx, |tb, cx| tb.set_value(cx, next_value));
            self.original_stage.mv_search_prefilled = Some((self.track_epoch, default_query));
        }
    }

    #[cfg(all(windows, feature = "online_sources"))]
    fn run_mv_search(
        &mut self,
        override_mode: Option<video_backdrop::MvSearchMode>,
        cx: &mut Context<Self>,
    ) {
        self.ensure_mv_search_input(cx);
        let hint = self.mv_track_hint(cx);
        let typed = self
            .original_stage
            .mv_search_input
            .as_ref()
            .map(|tb| tb.read(cx).value(cx).trim().to_owned())
            .unwrap_or_default();
        let query = if typed.is_empty() {
            hint.default_query()
        } else {
            typed
        };
        if query.is_empty() {
            return;
        }
        let mode = override_mode.unwrap_or_else(|| self.original_stage.video.search_mode());
        let epoch = self.track_epoch;
        self.original_stage
            .video
            .start_search(epoch, mode, query, hint, false, false, cx);
        cx.notify();
    }

    #[cfg(all(windows, feature = "online_sources"))]
    fn run_mv_auto_match(&mut self, cx: &mut Context<Self>) {
        self.ensure_mv_search_input(cx);
        let hint = self.mv_track_hint(cx);
        let default_query = hint.default_query();
        if !default_query.is_empty()
            && let Some(tb) = self.original_stage.mv_search_input.clone()
        {
            let next_value: SharedString = default_query.clone().into();
            tb.update(cx, |tb, cx| tb.set_value(cx, next_value));
            self.original_stage.mv_search_prefilled =
                Some((self.track_epoch, default_query.clone()));
        }
        change_pref(cx, |s| s.background = "mv".into());
        let epoch = self.track_epoch;
        self.original_stage.video.start_search(
            epoch,
            video_backdrop::MvSearchMode::Auto,
            default_query,
            hint,
            true,
            true,
            cx,
        );
        cx.notify();
    }

    #[cfg(all(windows, feature = "online_sources"))]
    fn select_online_mv(&mut self, candidate: MvCandidate, cx: &mut Context<Self>) {
        change_pref(cx, |s| s.background = "mv".into());
        let epoch = self.track_epoch;
        self.original_stage
            .video
            .select_candidate(epoch, candidate, cx);
        cx.notify();
    }

    fn original_stage_info(&mut self, cx: &mut Context<Self>) {
        #[cfg(feature = "online_sources")]
        if crate::ui::library::mixed_catalog::current_catalog(cx).is_some() {
            crate::ui::library::track_editor_host::open_current_catalog_info(cx);
            return;
        }
        let path = self
            .current_track
            .read(cx)
            .as_ref()
            .map(|t| t.get_path().clone())
            .filter(|p| p.is_absolute() && !meliora_core::media::is_http_path(p));
        if let Some(path) = path {
            let id = self.current_library_track.as_ref().map_or(0, |t| t.id);
            crate::ui::library::track_editor_host::open_path(cx, id, path);
        }
    }

    pub(super) fn render_original_stage(
        &mut self,
        pos: u64,
        duration: u64,
        playing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = window.viewport_size();
        let (w, h) = (view.width.as_f32(), view.height.as_f32());
        let pref = cx
            .global::<SettingsGlobal>()
            .model
            .read(cx)
            .interface
            .immersive
            .clone();
        let reduced = reduced_motion_enabled(cx);
        if self.original_stage.popup.is_some() {
            if let Some(active) = cx.try_global::<crate::ui::components::modal::ModalActive>() {
                active.mark(window.window_handle().window_id());
            }
            #[cfg(all(windows, feature = "online_sources"))]
            if self.original_stage.popup == Some(Popup::Sources) {
                self.ensure_mv_search_input(cx);
            }
        }
        if self.original_stage.hide_task.is_none() && self.original_stage.shown {
            self.original_stage_touch(cx);
        }
        let (alpha, moving) = self.original_stage.alpha(Self::original_stage_ms(cx));
        let (header_alpha, header_moving) = self.original_stage.header_alpha(reduced);
        if moving || header_moving {
            window.request_animation_frame();
        }
        let title = self
            .track_name
            .clone()
            .unwrap_or_else(|| tr!("NO_TRACK").into());
        let artist = self.artist_name.clone().unwrap_or_default();
        let art = self.image_key.clone();
        let epoch = self.track_epoch;
        let orbit_energy = if matches!(pref.lyric_style.as_str(), "claddagh" | "diorama") && playing
        {
            self.spectrum_data.as_ref().map_or(0., |entity| {
                let data = entity.read(cx);
                if data.post.is_empty() {
                    0.
                } else {
                    let sum = (0..32)
                        .map(|i| {
                            ((data.post[i * (data.post.len() - 1) / 31] + 60.) / 60.).clamp(0., 1.)
                        })
                        .sum::<f32>();
                    (sum / 32. * 2.5).min(1.)
                }
            })
        } else {
            0.
        };
        let current_track_path = self
            .current_track
            .read(cx)
            .as_ref()
            .map(|t| t.get_path().clone());
        let article_fallback = art.as_ref().and_then(|key| {
            self.artwork_snapshot
                .for_current_track(key, current_track_path.as_deref())
        });
        let article = if let Some(style) = folia_layout::Style::parse(&pref.lyric_style) {
            self.original_stage.fume.reset();
            let weak = cx.entity().downgrade();
            self.original_stage.folia.render(
                style,
                self.parsed.clone(),
                title.clone(),
                artist.clone(),
                art.clone(),
                article_fallback,
                epoch,
                pos,
                playing,
                reduced,
                self.lyrics_stage_options.word_timing,
                self.lyrics_stage_options.translation,
                orbit_energy,
                move |time, cx| {
                    if duration > 0
                        && weak
                            .read_with(cx, |this, _| this.track_epoch == epoch)
                            .unwrap_or(false)
                    {
                        seek_to_fraction(time as f64 / duration as f64, duration, cx);
                    }
                },
                window,
                cx,
            )
        } else {
            self.original_stage.folia.reset();
            self.original_stage.fume.render(
                self.parsed.clone(),
                title.clone(),
                artist.clone(),
                pos,
                playing,
                reduced,
                self.lyrics_stage_options.word_timing,
                window,
                cx,
            )
        };
        let queue_open = *cx.global::<Models>().detail_show_queue.read(cx);
        let queue = button(
            "immersive-original-queue",
            "!bundled:icons/listenfree-queue.svg",
            34.,
            22.,
        )
        .when(queue_open, |d| {
            d.bg(glass::pill_tint(true, true))
                .border_color(glass::rim_border(true))
                .shadow(vec![glass::pill_shadow(true)])
        })
        .tooltip(build_tooltip("播放列表"))
        .on_click(cx.listener(|this, _, _, cx| {
            let model = cx.global::<Models>().detail_show_queue.clone();
            let next = !*model.read(cx);
            if next {
                this.original_stage.popup = None;
            }
            model.write(cx, next);
            this.original_stage_touch(cx);
        }));
        let exit = button(
            "immersive-original-back",
            "!bundled:icons/listenfree-chevronLeft.svg",
            34.,
            22.,
        )
        .tooltip(build_tooltip("退出沉浸式"))
        .on_click(cx.listener(|this, _, _, cx| {
            this.set_stage_mode(ImmersiveStageMode::Classic, cx);
        }));
        let eq = button(
            "immersive-original-eq",
            "!bundled:icons/listenfree-equalizer.svg",
            34.,
            22.,
        )
        .tooltip(build_tooltip("音效"))
        .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenEqualizer), cx));
        let previous = button("immersive-original-prev", LISTENFREE_PREVIOUS, 32., 22.)
            .on_click(|_, _, cx| cx.global::<PlaybackInterface>().previous());
        let play = button(
            "immersive-original-play",
            if playing {
                LISTENFREE_PAUSE
            } else {
                LISTENFREE_PLAY
            },
            52.,
            38.,
        )
        .on_click(|_, _, cx| cx.global::<PlaybackInterface>().toggle_play_pause());
        let next = button("immersive-original-next", LISTENFREE_NEXT, 32., 22.)
            .on_click(|_, _, cx| cx.global::<PlaybackInterface>().next());
        let source = button(
            "immersive-original-source",
            "!bundled:icons/listenfree-sourceSwap.svg",
            34.,
            22.,
        )
        .tooltip(build_tooltip("MV 与歌词换源"))
        .on_click(cx.listener(|this, _, _, cx| this.original_stage_popup(Some(Popup::Sources), cx)));
        let settings = button(
            "immersive-original-settings",
            "!bundled:icons/listenfree-adjustments.svg",
            34.,
            22.,
        )
        .tooltip(build_tooltip("沉浸设置"))
        .on_click(
            cx.listener(|this, _, _, cx| this.original_stage_popup(Some(Popup::Settings), cx)),
        );
        let measure = |window: &mut Window, text: SharedString, sz: f32, weight: FontWeight| {
            let text = if text.contains(['\n', '\r']) {
                SharedString::from(text.replace(['\n', '\r'], " "))
            } else {
                text
            };
            let mut font = window.text_style().font();
            font.family = meliora_ui_core::ui_font::family(cx);
            font.weight = weight;
            let run = gpui::TextRun {
                len: text.len(),
                font,
                color: gpui::rgb(0xffffff).into_color(),
                background_color: None,
                underline: None,
                strikethrough: None,
                letter_spacing: None,
            };
            window
                .text_system()
                .shape_line(text, px(sz), &[run], None)
                .width()
                .as_f32()
        };
        let title_width = measure(window, title.clone(), 15., FontWeight::SEMIBOLD)
            .max(measure(window, artist.clone(), 11., FontWeight::NORMAL))
            .min((w * 0.18).clamp(80., 180.));
        let title_info = div()
            .id("immersive-original-info")
            .w(px(title_width))
            .flex()
            .flex_col()
            .items_end()
            .gap(px(3.))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.original_stage_info(cx)))
            .child(
                div()
                    .w_full()
                    .text_right()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(gpui::rgb(0xffffff))
                    .text_ellipsis()
                    .child(title),
            )
            .child(
                div()
                    .w_full()
                    .text_right()
                    .text_size(px(11.))
                    .text_color(gpui::rgba(0xffffffbf))
                    .text_ellipsis()
                    .child(artist),
            );
        let cover_fallback = art.as_ref().and_then(|key| {
            self.artwork_snapshot
                .for_current_track(key, current_track_path.as_deref())
        });
        let cover = div()
            .id("immersive-original-info-cover")
            .size(px(42.))
            .flex_shrink_0()
            .relative()
            .rounded(px(7.))
            .overflow_hidden()
            .bg(gpui::rgb(0x8597a5))
            .flex()
            .justify_center()
            .items_center()
            .when(cover_fallback.is_none(), |d| {
                d.child(icon(MUSIC).size(px(21.)).text_color(gpui::rgba(0xffffffe0)))
            })
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.original_stage_info(cx)))
            .when_some(art, |d, key| {
                d.child(
                    div().absolute().inset_0().child(
                        managed_image(("immersive-original-cover", epoch), key)
                            .thumb_max(128)
                            .fallback_frame(cover_fallback.clone())
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    ),
                )
            });
        let is_live_radio = crate::ui::radio_wave::current_track_is_live_radio(cx);
        let strip = if is_live_radio {
            let strip_h = if self.original_stage.shown { 14.0 } else { 8.0 };
            let amp = if self.original_stage.shown { 4.2 } else { 2.4 };
            div()
                .absolute()
                .bottom(px(2.0))
                .left(px(16.0))
                .right(px(16.0))
                .h(px(strip_h))
                .child(crate::ui::radio_wave::live_wave_bar(
                    ("immersive-original-live-wave", epoch),
                    2.6,
                    amp,
                    gpui::rgba(0xffffffe8),
                    Some(gpui::rgba(0xffffff44)),
                    playing,
                    reduced,
                    window,
                ))
                .into_any_element()
        } else if self.original_stage.shown && duration > 0 {
            let weak = cx.entity().downgrade();
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .w_full()
                .h(px(16.))
                .child(
                    slider()
                        .id(("immersive-original-progress", epoch))
                        .w_full()
                        .h_full()
                        .original_progress(5., true, true, true, 0)
                        .original_progress_no_handle()
                        .commit_on_release()
                        .value(progress_fraction(pos, duration))
                        .bg(gpui::rgba(0xffffff57))
                        .text_color(gpui::rgba(0xffffffea))
                        .on_change(move |v, _, cx| {
                            if weak
                                .read_with(cx, |this, _| this.track_epoch == epoch)
                                .unwrap_or(false)
                            {
                                seek_to_fraction(v as f64, duration, cx);
                            }
                        }),
                )
                .into_any_element()
        } else {
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .w_full()
                .h(px(2.))
                .bg(gpui::rgba(0xffffff57))
                .child(
                    div()
                        .h_full()
                        .w(relative(progress_fraction(pos, duration)))
                        .bg(gpui::rgba(0xffffffea)),
                )
                .into_any_element()
        };
        let mut traffic = div()
            .absolute()
            .right(px(9.))
            .top(px(7.))
            .opacity(header_alpha);
        #[cfg(not(target_os = "macos"))]
        {
            traffic = traffic.child(crate::ui::header::traffic_cluster(window, cx));
        }
        let root = div()
            .id("immersive-original-stage")
            .absolute()
            .inset_0()
            .overflow_hidden()
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    if this.original_stage.popup.is_some() {
                        this.original_stage_popup(None, cx);
                    } else {
                        this.set_stage_mode(ImmersiveStageMode::Classic, cx);
                    }
                    cx.stop_propagation();
                }
            }))
            .on_mouse_move(cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                if event.position.y.as_f32() >= h - if this.original_stage.shown { 125. } else { 26. }
                {
                    this.original_stage_touch(cx);
                }
            }))
            .capture_any_mouse_down(cx.listener(
                move |this, event: &gpui::MouseDownEvent, _, cx| {
                    if event.button == MouseButton::Left
                        && event.position.y.as_f32() >= h - 16.
                        && this.original_stage.shown
                    {
                        this.original_stage.drag = true;
                        this.original_stage_touch(cx);
                    }
                },
            ))
            .capture_any_mouse_up(cx.listener(|this, event: &gpui::MouseUpEvent, _, cx| {
                if event.button == MouseButton::Left && this.original_stage.drag {
                    this.original_stage.drag = false;
                    this.original_stage_touch(cx);
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.original_stage.drag = false;
                }),
            )
            .child(article)
            .when(pref.visualization == "spectrum", |d| {
                d.child(self.original_spectrum(pref.height(), playing, cx))
            })
            .when(pref.visualization == "ambient", |d| {
                d.child(div().absolute().inset_0().bg(gpui::immersive_rim(
                    self.original_bands(playing, cx),
                    window.scale_factor(),
                )))
            })
            .when(header_alpha > 0.001 || self.original_stage.header_shown(), |d| {
                d.when(self.original_stage.header_shown(), |d| {
                    d.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .w(px((w - 130.).max(0.)))
                            .h(px(38.))
                            .window_control_area(gpui::WindowControlArea::Drag),
                    )
                })
                .child(traffic)
            })
            .when(alpha > 0.001, |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .h(px(100.))
                        .w_full()
                        .opacity(alpha)
                        .child(
                            div()
                                .absolute()
                                .left(px(28.))
                                .top(px(33.))
                                .flex()
                                .gap(px(14.))
                                .child(queue)
                                .child(exit)
                                .child(eq),
                        )
                        .child(
                            div()
                                .absolute()
                                .left(px(w / 2. - 86.))
                                .top(px(24.))
                                .flex()
                                .items_center()
                                .gap(px(28.))
                                .child(previous)
                                .child(play)
                                .child(next),
                        )
                        .child(
                            div()
                                .absolute()
                                .right(px(28.))
                                .top(px(29.))
                                .flex()
                                .items_center()
                                .gap(px(12.))
                                .child(source)
                                .child(settings)
                                .child(title_info)
                                .child(cover),
                        ),
                )
            })
            .when(!self.original_stage.shown && alpha > 0.001, |d| {
                d.child(div().absolute().bottom_0().left_0().w_full().h(px(100.)).occlude())
            })
            .child(strip)
            // Observe the pointer in capture phase: the traffic-light cluster
            // occludes its ancestors, so a regular on_hover on the root would
            // lose the hot zone precisely when the user reaches a button.
            .when(cfg!(not(target_os = "macos")), |d| {
                let weak = cx.entity().downgrade();
                d.child(canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let moved = weak.clone();
                        window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                            if phase != gpui::DispatchPhase::Capture { return; }
                            let local = event.position - bounds.origin;
                            let hover = bounds.contains(&event.position)
                                && header_hot_zone(bounds.size.width.as_f32(), local.x.as_f32(), local.y.as_f32());
                            let _ = moved.update(cx, |this, cx| {
                                if !this.active || this.stage_mode != ImmersiveStageMode::Original { return; }
                                let hover = hover && this.original_stage.popup.is_none();
                                let reduced = reduced_motion_enabled(cx);
                                if this.original_stage.set_header_hovered(hover, reduced) { cx.notify(); }
                            });
                        });
                        window.on_mouse_event(move |_: &gpui::MouseExitEvent, phase, _, cx| {
                            if phase != gpui::DispatchPhase::Capture { return; }
                            let _ = weak.update(cx, |this, cx| {
                                let reduced = reduced_motion_enabled(cx);
                                if this.original_stage.set_header_hovered(false, reduced) { cx.notify(); }
                            });
                        });
                    },
                ).absolute().inset_0())
            });
        root.when_some(self.original_stage.popup, |d, popup| {
            d.child(self.render_original_popup(popup, &pref, w, h, cx))
        })
        .into_any_element()
    }

    fn original_bands(&self, playing: bool, cx: &App) -> [f32; 3] {
        let mut energy = [0.; 3];
        if !playing {
            return energy;
        }
        if let Some(data) = &self.spectrum_data {
            let data = data.read(cx);
            if !data.post.is_empty() {
                for i in 0..32 {
                    let idx = i * (data.post.len() - 1) / 31;
                    let value = ((data.post[idx] + 60.) / 60.).clamp(0., 1.);
                    let range = if i < 10 {
                        0
                    } else if i < 22 {
                        1
                    } else {
                        2
                    };
                    energy[range] += value;
                }
            }
        }
        [
            (energy[0] * 0.22).min(1.),
            (energy[1] * 0.2).min(1.),
            (energy[2] * 0.28).min(1.),
        ]
    }

    fn original_spectrum(&self, height: u16, playing: bool, cx: &App) -> AnyElement {
        let bands = self.spectrum_data.as_ref().map(|s| s.read(cx).post.clone());
        div()
            .absolute()
            .bottom_0()
            .left_0()
            .w_full()
            .h(px(height as f32))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        if !playing {
                            return;
                        }
                        let Some(bands) = &bands else {
                            return;
                        };
                        if bands.is_empty() {
                            return;
                        }
                        let cell = bounds.size.width.as_f32() / 32.;
                        let bar = (cell - 2.).max(1.);
                        for i in 0..32 {
                            let sample = i as f32 * (bands.len() - 1) as f32 / 31.;
                            let a = sample.floor() as usize;
                            let b = (a + 1).min(bands.len() - 1);
                            let db = bands[a] + (bands[b] - bands[a]) * sample.fract();
                            let value = ((db + 60.) / 60.).clamp(0., 1.);
                            let ht = height as f32 * value;
                            if ht <= 0. {
                                continue;
                            }
                            let rect = gpui::Bounds::new(
                                point(
                                    bounds.origin.x + px(i as f32 * cell + (cell - bar) / 2.),
                                    bounds.origin.y + bounds.size.height - px(ht),
                                ),
                                gpui::size(px(bar), px(ht)),
                            );
                            window.paint_quad(gpui::fill(
                                rect,
                                linear_gradient(
                                    0.,
                                    linear_color_stop(gpui::rgba(0xb4d5f42d), 0.),
                                    linear_color_stop(gpui::rgba(0xb4d5f4aa), 1.),
                                ),
                            ));
                        }
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }

    #[cfg(windows)]
    fn choose_local_mv(&mut self, cx: &mut Context<Self>) {
        let epoch = self.track_epoch;
        let picker = self.original_stage.video.begin_picker();
        let future = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择本地 MV".into()),
        });
        cx.spawn(async move |weak, cx| {
            let Ok(Ok(Some(paths))) = future.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = weak.update(cx, |this, cx| {
                if !this.active
                    || this.stage_mode != ImmersiveStageMode::Original
                    || this.track_epoch != epoch
                {
                    return;
                }
                if this.original_stage.video.select(picker, epoch, path, cx) {
                    change_pref(cx, |s| s.background = "mv".into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    #[cfg(windows)]
    fn render_mv_source(&self, cx: &mut Context<Self>) -> AnyElement {
        #[cfg(feature = "online_sources")]
        let (wy_active, bili_active, auto_active) = {
            let mode = self.original_stage.video.search_mode();
            (
                mode == video_backdrop::MvSearchMode::Netease,
                mode == video_backdrop::MvSearchMode::Bilibili,
                mode == video_backdrop::MvSearchMode::Auto,
            )
        };
        #[cfg(not(feature = "online_sources"))]
        let (wy_active, bili_active, auto_active) = (false, false, false);

        let online_enabled = cfg!(feature = "online_sources");

        let wy_btn = glass_pill_action("mv-wy", "网易云", wy_active, online_enabled)
            .tooltip(build_tooltip("搜索网易云音乐官方 MV"));
        let bili_btn = glass_pill_action("mv-bili", "B 站", bili_active, online_enabled)
            .tooltip(build_tooltip("搜索 B 站高清 MV（H.264）"));
        let auto_btn = glass_pill_action("mv-auto", "自动匹配", auto_active, online_enabled)
            .tooltip(build_tooltip("同时检索网易云与 B 站并自动匹配当前歌曲 MV"));
        let local_btn = glass_pill_action("mv-local", "选择本地视频", false, true)
            .tooltip(build_tooltip("支持 MP4 / MKV / WebM / MOV / AVI / M4V"))
            .on_click(cx.listener(|this, _, _, cx| this.choose_local_mv(cx)));

        #[cfg(feature = "online_sources")]
        let wy_btn = wy_btn.on_click(cx.listener(|this, _, _, cx| {
            this.run_mv_search(Some(video_backdrop::MvSearchMode::Netease), cx);
        }));
        #[cfg(feature = "online_sources")]
        let bili_btn = bili_btn.on_click(cx.listener(|this, _, _, cx| {
            this.run_mv_search(Some(video_backdrop::MvSearchMode::Bilibili), cx);
        }));
        #[cfg(feature = "online_sources")]
        let auto_btn = auto_btn.on_click(cx.listener(|this, _, _, cx| {
            this.run_mv_auto_match(cx);
        }));

        // Interactive Liquid Glass search capsule backed by real `Textbox`.
        let search_row = {
            #[cfg(feature = "online_sources")]
            let field = if let Some(tb) = &self.original_stage.mv_search_input {
                let input = tb.read(cx).input_model();
                let focus = tb.read(cx).focus_handle();
                div()
                    .id("mv-search-field")
                    .track_focus(&focus)
                    .flex_1()
                    .min_w_0()
                    .h(px(38.))
                    .px(px(14.))
                    .rounded_full()
                    .border_1()
                    .border_color(glass::rim_border(true))
                    .bg(gpui::rgba(0xffffff14))
                    .flex()
                    .items_center()
                    .cursor(gpui::CursorStyle::IBeam)
                    .on_click(move |_, window, cx| focus.focus(window, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.))
                            .text_color(gpui::rgb(0xf4f7fc))
                            .child(input),
                    )
                    .into_any_element()
            } else {
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(38.))
                    .px(px(14.))
                    .rounded_full()
                    .border_1()
                    .border_color(glass::rim_border(true))
                    .bg(gpui::rgba(0xffffff14))
                    .into_any_element()
            };
            #[cfg(not(feature = "online_sources"))]
            let field = div()
                .flex_1()
                .min_w_0()
                .h(px(38.))
                .px(px(14.))
                .rounded_full()
                .border_1()
                .border_color(gpui::rgba(0xffffff22))
                .bg(gpui::rgba(0xffffff0e))
                .flex()
                .items_center()
                .text_size(px(13.))
                .text_color(gpui::rgba(0xffffff77))
                .child("当前构建未启用在线源")
                .into_any_element();

            let search_btn = glass_pill_action("mv-search", "搜索", true, online_enabled)
                .h(px(38.))
                .w(px(82.));
            #[cfg(feature = "online_sources")]
            let search_btn = search_btn.on_click(cx.listener(|this, _, _, cx| {
                this.run_mv_search(None, cx);
            }));
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(field)
                .child(search_btn)
        };

        // Live status + download progress bar + cancel button.
        let status_strip = {
            #[cfg(feature = "online_sources")]
            let downloading = self
                .original_stage
                .video
                .downloading_info()
                .map(|(_, progress)| progress);
            #[cfg(not(feature = "online_sources"))]
            let downloading: Option<()> = None;

            #[cfg_attr(not(feature = "online_sources"), allow(unused_mut))]
            let mut card = div()
                .w_full()
                .px(px(14.))
                .py(px(10.))
                .rounded(px(14.))
                .border_1()
                .border_color(gpui::rgba(0xffffff1a))
                .bg(gpui::rgba(0xffffff0d))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.))
                                .text_color(gpui::rgba(0xe3ecf8cc))
                                .text_ellipsis()
                                .child(self.original_stage.video.status()),
                        )
                        .when(downloading.is_some(), |row| {
                            #[cfg(feature = "online_sources")]
                            {
                                row.child(
                                    glass_pill_action("mv-cancel", "取消", false, true)
                                        .h(px(26.))
                                        .px(px(12.))
                                        .text_size(px(11.5))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.original_stage.video.cancel_download(cx);
                                        })),
                                )
                            }
                            #[cfg(not(feature = "online_sources"))]
                            {
                                row
                            }
                        }),
                );

            #[cfg(feature = "online_sources")]
            if let Some(progress) = downloading {
                let frac = progress.fraction().unwrap_or(0.18);
                card = card.child(
                    div()
                        .w_full()
                        .h(px(5.))
                        .rounded_full()
                        .overflow_hidden()
                        .bg(gpui::rgba(0xffffff1e))
                        .child(
                            div()
                                .h_full()
                                .w(relative(frac.clamp(0.04, 1.0)))
                                .rounded_full()
                                .bg(gpui::rgba(0x9ec5ffee)),
                        ),
                );
            }
            card
        };

        // Scrollable online MV candidate list.
        let candidates_list = {
            #[cfg(feature = "online_sources")]
            {
                let video = &self.original_stage.video;
                let active_key = video.active_candidate_key().map(str::to_owned);
                let downloading_key = video.downloading_info().map(|(c, _)| c.ui_key());
                let candidates = video.candidates();
                let mut list_col = div()
                    .id("mv-candidate-list")
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(6.));

                if candidates.is_empty() {
                    let msg = if video.is_searching() {
                        "正在检索在线 MV，请稍候…".to_owned()
                    } else if let Some(err) = video.search_error() {
                        format!("搜索未成功（{err}），可修改关键词重试或选择本地视频")
                    } else if video.searched_once() {
                        "未找到匹配的在线 MV，可修改关键词搜索或选择本地视频".to_owned()
                    } else {
                        "点击「自动匹配」或在上方搜索网易云 / B 站 MV，也可以直接选择本地视频"
                            .to_owned()
                    };
                    list_col = list_col.child(
                        div()
                            .w_full()
                            .flex_1()
                            .min_h(px(140.))
                            .rounded(px(16.))
                            .border_1()
                            .border_color(gpui::rgba(0xffffff14))
                            .bg(gpui::rgba(0xffffff08))
                            .px(px(20.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.5))
                            .text_color(gpui::rgba(0xd0dcea96))
                            .child(msg),
                    );
                } else {
                    for (idx, cand) in candidates.iter().enumerate() {
                        let key = cand.ui_key();
                        let is_active = active_key.as_deref() == Some(key.as_str());
                        let is_downloading = downloading_key.as_deref() == Some(key.as_str());
                        let highlighted = is_active || is_downloading;
                        let (badge_bg, badge_border, badge_fg) = match cand.source {
                            MvSource::Netease => (
                                gpui::rgba(0xe04f5f38),
                                gpui::rgba(0xff849158),
                                gpui::rgb(0xffcfd4),
                            ),
                            MvSource::Bilibili => (
                                gpui::rgba(0x36a2eb38),
                                gpui::rgba(0x7acbff58),
                                gpui::rgb(0xc6e9ff),
                            ),
                        };
                        let click_cand = cand.clone();
                        let subtitle = if cand.artist.trim().is_empty() {
                            cand.source.label_zh().to_owned()
                        } else {
                            cand.artist.clone()
                        };
                        let state_pill = if is_downloading {
                            Some("缓冲中")
                        } else if is_active {
                            Some("播放中")
                        } else {
                            None
                        };

                        list_col = list_col.child(
                            div()
                                .id(("mv-candidate-row", idx))
                                .w_full()
                                .min_h(px(54.))
                                .px(px(12.))
                                .py(px(8.))
                                .rounded(px(13.))
                                .border_1()
                                .border_color(if highlighted {
                                    gpui::rgba(0xa8ccff99)
                                } else {
                                    gpui::rgba(0xffffff16)
                                })
                                .bg(if highlighted {
                                    gpui::rgba(0xffffff22)
                                } else {
                                    gpui::rgba(0xffffff0c)
                                })
                                .when(highlighted, |d| d.shadow(vec![glass::pill_shadow(true)]))
                                .cursor_pointer()
                                .hover(move |d| {
                                    d.bg(if highlighted {
                                        gpui::rgba(0xffffff2a)
                                    } else {
                                        gpui::rgba(0xffffff18)
                                    })
                                    .border_color(if highlighted {
                                        gpui::rgba(0xbcd8ffbb)
                                    } else {
                                        gpui::rgba(0xffffff2a)
                                    })
                                })
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.select_online_mv(click_cand.clone(), cx);
                                }))
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .h(px(22.))
                                        .px(px(8.))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(badge_border)
                                        .bg(badge_bg)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(badge_fg)
                                        .child(cand.source.label_zh()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(gpui::rgb(0xf4f7fc))
                                                .text_ellipsis()
                                                .child(cand.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(gpui::rgba(0xd0dcea9a))
                                                .text_ellipsis()
                                                .child(subtitle),
                                        ),
                                )
                                .when_some(state_pill, |row, tag| {
                                    row.child(
                                        div()
                                            .flex_shrink_0()
                                            .h(px(22.))
                                            .px(px(9.))
                                            .rounded_full()
                                            .border_1()
                                            .border_color(gpui::rgba(0xa8ccff77))
                                            .bg(gpui::rgba(0x9ec5ff2e))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(10.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(gpui::rgb(0xe8f3ff))
                                            .child(tag),
                                    )
                                })
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .text_size(px(11.5))
                                        .text_color(gpui::rgba(0xd8e3f2aa))
                                        .child(format_mv_duration(cand.duration_ms)),
                                ),
                        );
                    }
                }
                list_col.into_any_element()
            }
            #[cfg(not(feature = "online_sources"))]
            {
                div().flex_1().into_any_element()
            }
        };

        let offset_ms = self.original_stage.video.offset();
        let has_video = self.original_stage.video.has_video();

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(wy_btn)
                    .child(bili_btn)
                    .child(auto_btn)
                    .child(div().flex_1())
                    .child(local_btn),
            )
            .child(search_row)
            .child(status_strip)
            .child(candidates_list)
            .child(
                div()
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(gpui::rgba(0xffffff1a))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        glass_pill_action("mv-offset-minus", "画面 −0.5s", false, true).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.original_stage.video.shift(-500);
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        div()
                            .id("mv-offset-reset")
                            .min_w(px(62.))
                            .h(px(34.))
                            .px(px(10.))
                            .rounded_full()
                            .border_1()
                            .border_color(gpui::rgba(0xffffff1a))
                            .bg(gpui::rgba(0xffffff0e))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.5))
                            .text_color(gpui::rgb(0xedf3ff))
                            .when(offset_ms != 0, |d| {
                                d.cursor_pointer()
                                    .tooltip(build_tooltip("点击重置画面偏移为 0.0 s"))
                                    .hover(|d| d.bg(gpui::rgba(0xffffff1e)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.original_stage.video.reset_offset();
                                        cx.notify();
                                    }))
                            })
                            .child(format!("{:+.1} s", offset_ms as f64 / 1000.)),
                    )
                    .child(
                        glass_pill_action("mv-offset-plus", "画面 +0.5s", false, true).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.original_stage.video.shift(500);
                                cx.notify();
                            }),
                        ),
                    )
                    .child(div().flex_1())
                    .when(has_video, |row| {
                        row.child(
                            glass_pill_action("mv-clear", "清除画面", false, true).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.original_stage.video.clear_video(cx);
                                    cx.notify();
                                }),
                            ),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_original_popup(
        &self,
        popup: Popup,
        pref: &ImmersivePreferences,
        w: f32,
        h: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let settings_popup = popup == Popup::Settings;
        let pw = if settings_popup {
            810f32.min((w - 32.).max(0.))
        } else {
            980f32.min((w - 48.).max(0.))
        };
        let ph = if settings_popup {
            584f32.min((h - 32.).max(0.))
        } else {
            680f32.min((h - 48.).max(0.))
        };
        let tab = self.original_stage.tab;

        let names = if settings_popup {
            vec!["歌词样式", "可视化", "背景"]
        } else {
            vec!["MV", "歌词"]
        };

        // Liquid Glass pill tabs (segmented horizontal rail for Settings, vertical rail for Sources).
        let mut tabs = if settings_popup {
            div()
                .absolute()
                .left(px(24.))
                .right(px(24.))
                .top(px(88.))
                .h(px(38.))
                .p(px(3.))
                .rounded_full()
                .border_1()
                .border_color(glass::rim_border(true))
                .bg(glass::pill_tint(true, false))
                .shadow(vec![glass::pill_shadow(true)])
                .flex()
                .items_center()
                .gap(px(4.))
        } else {
            div()
                .absolute()
                .left(px(24.))
                .top(px(104.))
                .w(px(108.))
                .p(px(5.))
                .rounded(px(18.))
                .border_1()
                .border_color(gpui::rgba(0xffffff22))
                .bg(glass::pill_tint(true, false))
                .shadow(vec![glass::pill_shadow(true)])
                .flex()
                .flex_col()
                .gap(px(5.))
        };

        for (i, name) in names.iter().enumerate() {
            let active = tab == i;
            tabs = tabs.child(
                div()
                    .id(("immersive-tab", i))
                    .when(settings_popup, |d| d.flex_1().h(px(30.)).rounded_full())
                    .when(!settings_popup, |d| d.w_full().h(px(44.)).rounded(px(13.)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if active {
                        gpui::rgb(0xf8fbff)
                    } else {
                        gpui::rgba(0xd6e0eeaa)
                    })
                    .when(active, |d| {
                        d.border_1()
                            .border_color(glass::rim_border(true))
                            .bg(glass::pill_tint(true, true))
                            .shadow(vec![glass::pill_shadow(true)])
                    })
                    .when(!active, |d| {
                        d.hover(|d| {
                            d.bg(glass::pill_hover_tint(true, false))
                                .text_color(gpui::rgb(0xf8fbff))
                        })
                    })
                    .cursor_pointer()
                    .child(*name)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.original_stage.tab = i;
                        cx.notify();
                    })),
            );
        }

        let mv_fixed_layout = popup == Popup::Sources && tab == 0 && cfg!(windows);
        let mut body = div()
            .id("immersive-options-scroll")
            .absolute()
            .left(px(if settings_popup { 24. } else { 150. }))
            .right(px(24.))
            .top(px(if settings_popup { 140. } else { 104. }))
            .bottom(px(if settings_popup { 84. } else { 24. }))
            .when(mv_fixed_layout, |d| d.overflow_hidden())
            .when(!mv_fixed_layout, |d| d.overflow_y_scroll())
            .flex()
            .flex_col()
            .gap(px(8.));

        if popup == Popup::Sources {
            if tab == 0 {
                #[cfg(windows)]
                {
                    body = body.child(self.render_mv_source(cx));
                }
                #[cfg(not(windows))]
                {
                    body = body.child(
                        div()
                            .text_size(px(13.))
                            .text_color(gpui::rgba(0xd4deecbb))
                            .child("沉浸 MV 画面播放依赖 Windows Media Foundation，当前平台暂不支持"),
                    );
                }
            } else {
                body = body.child(
                    choice("歌词匹配", "选择来源、搜索和预览后应用", "词", false, true).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.original_stage_popup(None, cx);
                            crate::ui::library::lyric_match_host::open_current(
                                Some(this.focus_handle.clone()),
                                cx,
                            );
                        }),
                    ),
                );
            }
        } else if tab == 0 {
            let opts = [
                ("classic", "流光", "逐字扫光 · 轻盈浮动", "Aa"),
                ("cadenza", "心象", "字距呼吸 · 层叠余辉", "心"),
                ("partita", "云阶", "错落分组 · 阶梯排版", "阶"),
                ("fume", "浮名", "纸面游走 · 逐字印记", "名"),
                ("cappella", "群唱", "对话气泡 · 交替吟唱", "···"),
                ("tilt", "倾诉", "斜向长句 · 字符交错", "斜"),
                ("claddagh", "回环", "椭圆轨道 · 逐字聚焦", "∞"),
                ("diorama", "镜台", "空间镜头 · 字形残影", "◇"),
                ("monet", "莫奈", "柔色画布 · 纵向诗行", "墨"),
                ("pendolo", "时计", "轮轴弧线 · 擒纵节奏", "◷"),
                ("sonnet", "商籁", "海报构图 · 片段蒙太奇", "S"),
                ("tempera", "凝彩", "色块构成 · 字符入场", "▧"),
                ("still", "静止", "安静阅读 · 前后诗句", "静"),
            ];
            let cols = if pw < 660. { 2 } else { 3 };
            for row in opts.chunks(cols) {
                let mut el = div().w_full().flex().gap(px(8.));
                for &(key, label, detail, symbol) in row {
                    let enabled = key == "fume" || folia_layout::Style::parse(key).is_some();
                    let mut ch = choice(label, detail, symbol, pref.lyric_style == key, enabled)
                        .w(px(((pw - 48.) - (cols - 1) as f32 * 8.) / cols as f32));
                    if enabled {
                        ch = ch.on_click(move |_, _, cx| {
                            change_pref(cx, |s| s.lyric_style = key.into())
                        });
                    }
                    el = el.child(ch);
                }
                body = body.child(el);
            }
        } else if tab == 1 {
            for (key, label, detail, symbol) in [
                ("none", "关闭", "只保留歌词与背景", "—"),
                ("spectrum", "柱状频谱", "贴着底边，随各频段实时起伏", "▥"),
                ("ambient", "氛围灯", "12 px 贴边光晕，跟随低、中、高频呼吸", "◌"),
            ] {
                let ch = choice(label, detail, symbol, pref.visualization == key, true)
                    .on_click(move |_, _, cx| change_pref(cx, |s| s.visualization = key.into()));
                body = body.child(ch);
            }
            if pref.visualization == "spectrum" {
                let current = pref.height();
                body = body.child(
                    div()
                        .mt(px(4.))
                        .px(px(14.))
                        .py(px(12.))
                        .rounded(px(14.))
                        .border_1()
                        .border_color(gpui::rgba(0xffffff1a))
                        .bg(gpui::rgba(0xffffff0e))
                        .flex()
                        .items_center()
                        .gap(px(18.))
                        .text_size(px(12.5))
                        .text_color(gpui::rgb(0xeaf0f9))
                        .child(format!("频谱高度  {current} px"))
                        .child(
                            slider()
                                .id("immersive-original-height")
                                .w(px(350f32.min(pw * 0.42)))
                                .h(px(6.))
                                .rounded_full()
                                .commit_on_release()
                                .value((current - 40) as f32 / 200.)
                                .on_change(|v, _, cx| {
                                    change_pref(cx, |s| {
                                        s.visual_height = (40. + v * 200.).round() as u16
                                    })
                                }),
                        ),
                );
            }
        } else {
            let mv_detail = if cfg!(all(windows, feature = "online_sources")) {
                "自动匹配网易云 / B 站 MV · 支持本地视频"
            } else {
                "播放本地视频 · 暂无画面时显示封面"
            };
            for (key, label, detail, symbol) in [
                ("aura", "动态流转", "封面色彩交融，缓慢流动的光场", "≈"),
                ("blur", "模糊专辑", "柔和纹理铺满屏幕", "▦"),
                ("mv", "MV 画面", mv_detail, "▷"),
            ] {
                let enabled = key != "mv" || cfg!(windows);
                let mut ch = choice(label, detail, symbol, pref.background == key, enabled)
                    .h(px(72.));
                if enabled {
                    ch = ch.on_click(move |_, _, cx| {
                        change_pref(cx, |s| s.background = key.into())
                    });
                }
                body = body.child(ch);
            }
        }

        let panel = div()
            .id("immersive-original-popup")
            .w(px(pw))
            .h(px(ph))
            .rounded(px(24.))
            .relative()
            .overflow_hidden()
            .occlude()
            .backdrop_filter(glass::Material::Sheet.filters())
            .bg(glass::Material::Sheet.tint(0x161d28ff))
            .border_1()
            .border_color(glass::rim_border(true))
            .shadow(vec![glass::contact_shadow(true)])
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .absolute()
                    .left(px(24.))
                    .right(px(24.))
                    .top(px(20.))
                    .flex()
                    .justify_between()
                    .items_start()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(if settings_popup { 20. } else { 22. }))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(gpui::rgb(0xf4f7fc))
                                    .child(if settings_popup { "沉浸设置" } else { "换源" }),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(gpui::rgba(0xd4dfee9e))
                                    .child(if settings_popup {
                                        "让文字、光与音乐一起流动"
                                    } else {
                                        "选择 MV 与歌词来源"
                                    }),
                            ),
                    )
                    .child(glass_close_button("immersive-original-popup-close").on_click(
                        cx.listener(|this, _, _, cx| this.original_stage_popup(None, cx)),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .left(px(24.))
                    .right(px(24.))
                    .top(px(if settings_popup { 74. } else { 84. }))
                    .h(px(1.))
                    .bg(gpui::rgba(0xffffff18)),
            )
            .child(tabs)
            .child(body)
            .when(settings_popup, |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom(px(20.))
                        .left(px(24.))
                        .right(px(24.))
                        .h(px(46.))
                        .px(px(14.))
                        .rounded(px(14.))
                        .border_1()
                        .border_color(gpui::rgba(0xffffff18))
                        .bg(gpui::rgba(0xffffff0c))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .text_size(px(12.5))
                        .text_color(gpui::rgb(0xedf3ff))
                        .child("控件自动隐藏")
                        .child(
                            slider()
                                .id("immersive-original-hide-delay")
                                .flex_1()
                                .h(px(6.))
                                .rounded_full()
                                .commit_on_release()
                                .value((pref.delay() - 1) as f32 / 9.)
                                .on_change(|v, _, cx| {
                                    change_pref(cx, |s| {
                                        s.hide_delay = (1. + v * 9.).round() as u8
                                    })
                                }),
                        )
                        .child(format!("{} s", pref.delay())),
                )
            });

        div()
            .id("immersive-original-modal")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000058))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.original_stage_popup(None, cx)),
            )
            .child(panel)
            .into_any_element()
    }
}


#[cfg(test)]
mod header_visibility_tests {
    use super::*;

    #[test]
    fn top_right_hot_zone_matches_window_controls_at_supported_widths() {
        for width in [320., 800., 1200., 2560.] {
            assert!(header_hot_zone(width, width - 10., 22.));
            assert!(header_hot_zone(width, width - 100., 45.));
            assert!(!header_hot_zone(width, width - 145., 22.));
            assert!(!header_hot_zone(width, width - 10., 56.));
        }
    }

    #[test]
    fn header_reveals_without_transport_and_stays_visible_on_auto_hide() {
        let mut stage = OriginalStage::default();
        stage.set_shown(false, 0);
        assert_eq!(stage.header_alpha(true).0, 0.);
        assert!(stage.set_header_hovered(true, true));
        assert_eq!(stage.header_alpha(true).0, 1.);
        assert_eq!(stage.alpha(0).0, 0.);
        stage.set_shown(true, 0);
        stage.set_shown(false, 0);
        assert_eq!(stage.header_alpha(true).0, 1.);
        assert!(stage.set_header_hovered(false, true));
        assert_eq!(stage.header_alpha(true).0, 0.);
    }

    #[test]
    fn top_pointer_does_not_reset_bottom_and_reversals_keep_header_alpha() {
        let mut stage = OriginalStage::default();
        stage.set_shown(false, 220);
        stage.header_changed = Instant::now() - Duration::from_millis(90);
        let before = stage.header_alpha(false).0;
        assert!(stage.set_header_hovered(true, false));
        let after = stage.header_alpha(false).0;
        assert!((before - after).abs() < 0.05);
        assert!(!stage.shown);
        assert!(!stage.set_header_hovered(true, false));
    }
}
