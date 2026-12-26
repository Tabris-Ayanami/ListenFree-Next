//! ListenFree-style `CollectionPage.qml` playlist header rendered in GPUI.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/CollectionPage.qml` (lines 70-108)
//! - `music_player_desktop/components/CoverArt.qml` (lines 60-75)
//! - `music_player_desktop/components/UiButton.qml` (lines 13-43)
//! - `music_player_desktop/components/RoundIconButton.qml` (lines 14-15, 44-52, 123)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 58-60, 74-93)
//! - `music_player_desktop/AppShell.qml` (lines 1960-2003)
//!
//! Explicit boundaries & honest differences:
//! - **Shadow**: `CollectionPage.qml:85` passes `showShadow: true`, but
//!   `CoverArt.qml:62-63` documents `showShadow` as a compatibility no-op and
//!   renders bare rounded artwork (`r=16`, no inset border/outline/shadow).
//! - **Play count**: Meliora's SQLite `Playlist` table has no play-count column,
//!   so the `11px` line is omitted rather than fabricating a number.
//! - **Download / Save buttons**: kept in their exact QML slots (`spacing: 14`,
//!   `diameter: 36`, `transparentSurface: true`, `opacity: 0.38`) with truthful
//!   tooltips and no fake toggle, delete, or no-op success actions.
//! - **Preserved Meliora utility controls**: `Add to queue` (`CIRCLE_PLUS`),
//!   sort direction toggle, and sort dropdown are preserved without deleting
//!   functionality. When the metadata row is wide enough (`>= 634px`, e.g.
//!   `1000x660` and `2560x1600`), they sit right-aligned on the bottom action
//!   row with `>= 16px` clearance; on narrower viewports (e.g. `800x600` or
//!   sidebar-deducted panes), they drop into a dedicated non-overlapping strip
//!   directly below `playlistHeader`.
//! - **UiButton motion**: use a stable hitbox and an independent visual subtree
//!   for the original 110ms linear color and 100ms OutCubic 0.97 press scale.

use std::{rc::Rc, time::Instant};

use cntp_i18n::tr;
use gpui::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, Lerp, MouseButton,
    ObjectFit, ParentElement, Rgba, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px, relative, rgb, rgba,
};
use meliora_playback::{
    interface::{PlaybackInterface, replace_queue},
    queue::QueueItemData,
};

use crate::ui::{
    components::{
        button::{ButtonSize, button},
        icons::{CIRCLE_PLUS, LISTENFREE_HEART, LISTENFREE_HEART_FILLED, LISTENFREE_MUSIC, icon},
        managed_image::{ManagedImageKey, managed_image},
        tooltip::build_tooltip,
    },
    design::ICON_MD,
    models::PlaybackInfo,
    theme::Theme,
    util::reduced_motion_enabled,
};

use super::layout::{self, PlaylistCoverSource, PlaylistHeaderColors, PlaylistHeaderLayout};

/// Original `ListenFree-desktop@09e69cfe` `download.svg` bundled locally under
/// `assets/icons/` (automatically embedded by `BundledAssets`), avoiding edits
/// to shared `crates/meliora-ui-core/src/components/icons.rs`.
const LISTENFREE_DOWNLOAD: &str = "!bundled:icons/listenfree-download.svg";

pub(crate) type TrackListingProvider = Rc<dyn Fn(&mut App) -> Vec<QueueItemData> + 'static>;

pub(crate) struct PlaylistHeaderProps {
    pub(crate) playlist_id: i64,
    pub(crate) title: SharedString,
    pub(crate) subtitle: SharedString,
    pub(crate) play_count: Option<u64>,
    pub(crate) cover_source: Option<PlaylistCoverSource>,
    pub(crate) catalog_cover_source: Option<String>,
    pub(crate) is_system_playlist: bool,
    pub(crate) track_count: usize,
    pub(crate) page_width: f32,
    pub(crate) page_height: f32,
    pub(crate) queue_provider: TrackListingProvider,
    pub(crate) download_action: Option<Rc<dyn Fn(&mut App)>>,
    pub(crate) sort_direction_button: Option<AnyElement>,
    pub(crate) sort_dropdown: AnyElement,
}

fn is_dark_theme(theme: &Theme) -> bool {
    let bg = theme.background_primary;
    0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
}

fn render_cover(
    cover_source: Option<PlaylistCoverSource>,
    catalog_cover_source: Option<String>,
    metrics: &PlaylistHeaderLayout,
    window: &Window,
) -> AnyElement {
    let side = metrics.cover_size;
    let radius = metrics.cover_radius;
    let glyph_size = layout::cover_placeholder_glyph_size(side);
    // Decode tier follows CollectionPage.qml:83 (`artworkTier: "Large"` -> 640*dpr)
    // and stays decoupled from resize wobble so ManagedImage keeps its cache key.
    let thumb_pixels = layout::large_artwork_pixels(window.scale_factor());

    let cover = div()
        .size(px(side))
        .rounded(px(radius))
        .bg(rgb(layout::PLACEHOLDER_SURFACE_RGB))
        .overflow_hidden()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .child(
            icon(LISTENFREE_MUSIC)
                .size(px(glyph_size))
                .text_color(rgba(layout::PLACEHOLDER_GLYPH_RGBA)),
        )
        .when_some(cover_source, |this, source| {
            let (elem_id, image_key) = match source {
                PlaylistCoverSource::Album(id) => (
                    ("playlist-header-album-art", id as u64),
                    ManagedImageKey::Album(id),
                ),
                PlaylistCoverSource::Track(id) => (
                    ("playlist-header-track-art", id as u64),
                    ManagedImageKey::Track(id),
                ),
            };
            this.child(
                div().absolute().top_0().left_0().size(px(side)).child(
                    managed_image(elem_id, image_key)
                        .size(px(side))
                        .rounded(px(radius))
                        .thumb_max(thumb_pixels)
                        .object_fit(ObjectFit::Cover),
                ),
            )
        });
    #[cfg(feature="online_sources")]
    let cover=cover.when_some(catalog_cover_source.as_deref().and_then(meliora_core::online_sources::catalog_search::catalog_cover_url),|this,url|{
        this.child(div().absolute().inset_0().child(crate::ui::search::online_catalog::render_catalog_cover(
            "mixed-playlist-header-cover",url.as_str(),side,radius,thumb_pixels)))
    });
    #[cfg(not(feature="online_sources"))]
    let _=catalog_cover_source;
    cover.into_any_element()
}

fn render_title_block(
    title: SharedString,
    subtitle: SharedString,
    play_count: Option<u64>,
    colors: PlaylistHeaderColors,
) -> AnyElement {
    let play_count_text = layout::format_play_count_value(play_count);

    div()
        .flex()
        .flex_col()
        .gap(px(layout::TITLE_BLOCK_GAP))
        .w_full()
        // AppTheme.fontFamily on Windows; other platforms retain system fallback.
        .overflow_hidden()
        .child(
            div()
                .w_full()
                .text_size(px(layout::TITLE_FONT_SIZE))
                .line_height(px(layout::TITLE_LINE_HEIGHT))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(colors.canvas_text_rgb))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(title),
        )
        .child(
            div()
                .w_full()
                .text_size(px(layout::SUBTITLE_FONT_SIZE))
                .line_height(px(layout::SUBTITLE_LINE_HEIGHT))
                .text_color(rgb(colors.canvas_secondary_rgb))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(subtitle),
        )
        .when_some(play_count_text, |this, count| {
            this.child(
                div()
                    .w_full()
                    .text_size(px(layout::PLAY_COUNT_FONT_SIZE))
                    .line_height(px(layout::PLAY_COUNT_LINE_HEIGHT))
                    .text_color(rgb(colors.canvas_secondary_rgb))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(format!(
                        "{count} {}",
                        tr!("PLAYLIST_HEADER_PLAYS_SUFFIX", "plays")
                    )),
            )
        })
        .into_any_element()
}

/// Original QML UiButton uses independent color and scale Behaviors. Keep
/// visual animation decoupled from the hitbox so adjacent controls never move.
struct UiButtonMotion {
    hovered: bool,
    pressed: bool,
    color: Rgba,
    color_target: Rgba,
    color_transition: Option<(Instant, Rgba, f32)>,
    scale: f32,
    scale_target: f32,
    scale_transition: Option<(Instant, f32, f32)>,
}

impl UiButtonMotion {
    fn new(color: Rgba) -> Self {
        Self {
            hovered: false,
            pressed: false,
            color,
            color_target: color,
            color_transition: None,
            scale: 1.0,
            scale_target: 1.0,
            scale_transition: None,
        }
    }

    fn advance(&mut self, now: Instant, reduced: bool) -> bool {
        if reduced {
            self.color = self.color_target;
            self.scale = self.scale_target;
            self.color_transition = None;
            self.scale_transition = None;
            return false;
        }
        if let Some((start, from, duration)) = self.color_transition {
            let progress = (now.saturating_duration_since(start).as_secs_f32() * 1000.0
                / duration)
                .clamp(0.0, 1.0);
            self.color = from.lerp(&self.color_target, progress);
            if progress >= 1.0 {
                self.color = self.color_target;
                self.color_transition = None;
            }
        }
        if let Some((start, from, duration)) = self.scale_transition {
            let (scale, done) = layout::interpolate_ui_button_scale(
                from,
                self.scale_target,
                now.saturating_duration_since(start).as_secs_f32() * 1000.0,
                duration,
            );
            self.scale = scale;
            if done {
                self.scale_transition = None;
            }
        }
        self.color_transition.is_some() || self.scale_transition.is_some()
    }

    fn retarget(&mut self, colors: PlaylistHeaderColors, enabled: bool, reduced: bool, style: meliora_settings::interface::UiMotionStyle) {
        let now = Instant::now();
        self.advance(now, reduced);
        if !enabled {
            self.hovered = false;
            self.pressed = false;
        }
        let color = rgba(if self.pressed {
            colors.action_pressed_rgba
        } else if self.hovered {
            colors.action_hover_rgba
        } else {
            colors.action_surface_rgba
        });
        let scale = if self.pressed {
            layout::UI_BUTTON_PRESSED_SCALE
        } else {
            1.0
        };
        if color != self.color_target {
            self.color_target = color;
            self.color_transition = Some((now, self.color, style.duration_ms(layout::UI_BUTTON_COLOR_DURATION_MS as u64) as f32));
        }
        if scale != self.scale_target {
            self.scale_target = scale;
            self.scale_transition = Some((now, self.scale, style.duration_ms(layout::UI_BUTTON_SCALE_DURATION_MS as u64) as f32));
        }
        if reduced || !enabled {
            self.advance(now, true);
        }
    }
}

pub(crate) fn render_ui_button(
    id: &'static str,
    playlist_id: i64,
    label: SharedString,
    enabled: bool,
    colors: PlaylistHeaderColors,
    window: &mut Window,
    cx: &mut App,
    on_click: impl Fn(&mut App) + 'static,
) -> AnyElement {
    let motion = window.use_keyed_state((id, playlist_id as u64), cx, |_, _| {
        UiButtonMotion::new(rgba(colors.action_surface_rgba))
    });
    let reduced = reduced_motion_enabled(cx);
    let style = crate::ui::util::motion_style(cx);
    let (background, scale, animating) = motion.update(cx, |s, _| {
        s.retarget(colors, enabled, reduced, style);
        let animating = s.advance(Instant::now(), reduced);
        (s.color, s.scale, animating)
    });
    if animating {
        window.request_animation_frame();
    }
    let inset = (1.0 - scale) * 0.5;
    let hover = motion.clone();
    let down = motion.clone();
    let up = motion.clone();
    let up_out = motion;
    div()
        .id(id)
        .relative()
        .min_w(px(layout::UI_BUTTON_MIN_WIDTH))
        .h(px(layout::UI_BUTTON_HEIGHT))
        .px(px(layout::UI_BUTTON_PADDING_X))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .text_size(px(layout::UI_BUTTON_FONT_SIZE))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .when(enabled, |this| {
            this.cursor_pointer()
                .on_hover(move |yes, _, cx| {
                    let reduced = reduced_motion_enabled(cx);
                    let style = crate::ui::util::motion_style(cx);
                    hover.update(cx, |s, cx| {
                        s.hovered = *yes;
                        s.retarget(colors, true, reduced, style);
                        cx.notify();
                    });
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let reduced = reduced_motion_enabled(cx);
                    let style = crate::ui::util::motion_style(cx);
                    down.update(cx, |s, cx| {
                        s.pressed = true;
                        s.retarget(colors, true, reduced, style);
                        cx.notify();
                    });
                })
                .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                    let reduced = reduced_motion_enabled(cx);
                    let style = crate::ui::util::motion_style(cx);
                    up.update(cx, |s, cx| {
                        s.pressed = false;
                        s.retarget(colors, true, reduced, style);
                        cx.notify();
                    });
                })
                .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                    let reduced = reduced_motion_enabled(cx);
                    let style = crate::ui::util::motion_style(cx);
                    up_out.update(cx, |s, cx| {
                        s.pressed = false;
                        s.hovered = false;
                        s.retarget(colors, true, reduced, style);
                        cx.notify();
                    });
                })
                .on_click(move |_, _, cx| on_click(cx))
        })
        .when(!enabled, |this| {
            this.opacity(layout::ROUND_BUTTON_DISABLED_OPACITY)
                .cursor_default()
        })
        // Invisible unscaled text determines the same intrinsic box width.
        .child(div().opacity(0.0).child(label.clone()))
        .child(
            div()
                .absolute()
                .left(relative(inset))
                .right(relative(inset))
                .top(px(layout::UI_BUTTON_HEIGHT * inset))
                .bottom(px(layout::UI_BUTTON_HEIGHT * inset))
                .rounded(px(layout::UI_BUTTON_RADIUS * scale))
                .border_1()
                .border_color(rgba(colors.action_border_rgba))
                .bg(background)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(layout::UI_BUTTON_FONT_SIZE * scale))
                .text_color(rgb(colors.canvas_text_rgb))
                .child(label),
        )
        .into_any_element()
}

fn render_disabled_round_icon_button(
    id: &'static str,
    icon_path: &'static str,
    tooltip: SharedString,
    colors: PlaylistHeaderColors,
) -> AnyElement {
    div()
        .id(id)
        .size(px(layout::ROUND_BUTTON_DIAMETER))
        .rounded_full()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .opacity(layout::ROUND_BUTTON_DISABLED_OPACITY)
        .cursor_default()
        .tooltip(build_tooltip(tooltip))
        .child(
            icon(icon_path)
                .size(px(layout::round_button_glyph_size(
                    layout::ROUND_BUTTON_DIAMETER,
                )))
                .text_color(rgb(colors.canvas_text_rgb)),
        )
        .into_any_element()
}

fn render_core_actions(
    caps: layout::PlaylistHeaderCapabilities,
    colors: PlaylistHeaderColors,
    queue_provider: &TrackListingProvider,
    download_action: Option<Rc<dyn Fn(&mut App)>>,
    stacked: bool,
    playlist_id: i64,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let play_tracks = queue_provider.clone();
    let shuffle_tracks = queue_provider.clone();
    let save_icon = if caps.saved_state.is_filled_heart() {
        LISTENFREE_HEART_FILLED
    } else {
        LISTENFREE_HEART
    };
    let save_tooltip: SharedString = if caps.is_system_playlist {
        tr!(
            "PLAYLIST_HEADER_SAVE_SYSTEM_UNAVAILABLE",
            "System playlist cannot be removed from favorites"
        )
        .into()
    } else {
        tr!(
            "PLAYLIST_HEADER_SAVE_LOCAL_UNAVAILABLE",
            "Playlist is already in My Favorites; toggle is not yet available"
        )
        .into()
    };

    let download_button=if let Some(action)=download_action{
        let zh=cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.language.starts_with("zh");
        div().id("playlist-download-button").size(px(layout::ROUND_BUTTON_DIAMETER)).rounded_full().flex().flex_shrink_0().items_center().justify_center()
            .cursor_pointer().hover(|d|d.bg(rgba(colors.action_hover_rgba))).active(|d|d.bg(rgba(colors.action_pressed_rgba)))
            .tooltip(build_tooltip(if zh{"下载歌单"}else{"Download playlist"}))
            .on_click(move|_,_,cx|action(cx))
            .child(icon(LISTENFREE_DOWNLOAD).size(px(layout::round_button_glyph_size(layout::ROUND_BUTTON_DIAMETER))).text_color(rgb(colors.canvas_text_rgb))).into_any_element()
    }else{
        render_disabled_round_icon_button("playlist-download-button",LISTENFREE_DOWNLOAD,
            tr!("PLAYLIST_HEADER_DOWNLOAD_UNAVAILABLE","No authorized online tracks available to download").into(),colors)
    };
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(layout::ACTIONS_GAP))
        .when(stacked, |this| this.flex_wrap().w_full())
        .child(render_ui_button(
            "playlist-play-all-button",
            playlist_id,
            tr!("PLAYLIST_HEADER_PLAY_ALL", "Play All").into(),
            caps.can_play_all,
            colors,
            window,
            cx,
            move |cx| {
                let tracks=play_tracks(cx); if !tracks.is_empty(){replace_queue(tracks,cx);}
            },
        ))
        .child(render_ui_button(
            "playlist-shuffle-button",
            playlist_id,
            tr!("SHUFFLE", "Shuffle").into(),
            caps.can_shuffle,
            colors,
            window,
            cx,
            move |cx| {
                let tracks=shuffle_tracks(cx);
                if tracks.is_empty(){return;}
                if cx.has_global::<PlaybackInfo>()
                    && !(*cx.global::<PlaybackInfo>().shuffling.read(cx))
                {
                    cx.global::<PlaybackInterface>().toggle_shuffle();
                }
                replace_queue(tracks, cx);
            },
        ))
        .child(download_button)
        .child(render_disabled_round_icon_button(
            "playlist-save-button",
            save_icon,
            save_tooltip,
            colors,
        ))
        .into_any_element()
}

fn render_utility_controls(
    can_add_to_queue: bool,
    queue_provider: TrackListingProvider,
    sort_direction_button: Option<AnyElement>,
    sort_dropdown: AnyElement,
    wrapped: bool,
) -> AnyElement {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(layout::UTILITY_ROW_GAP))
        .when(wrapped, |this| this.flex_wrap().justify_end())
        .child(
            button()
                .id("playlist-add-to-queue-button")
                .size(ButtonSize::Large)
                .flex_none()
                .when(!can_add_to_queue, |this| this.opacity(0.5).cursor_default())
                .when(can_add_to_queue, |this| {
                    this.on_click(move |_, _, cx| {
                        let queue_items = queue_provider(cx);
                        if !queue_items.is_empty(){cx.global::<PlaybackInterface>().queue_list(queue_items);}
                    })
                })
                .tooltip(build_tooltip(tr!("ADD_TO_QUEUE", "Add to queue")))
                .child(icon(CIRCLE_PLUS).size(ICON_MD).my_auto()),
        )
        .when_some(sort_direction_button, |this, btn| this.child(btn))
        .child(sort_dropdown)
        .into_any_element()
}

pub(crate) fn render_listenfree_playlist_header(
    props: PlaylistHeaderProps,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let metrics = layout::compute_playlist_header_layout(props.page_width, props.page_height);
    let colors = layout::header_color_roles(is_dark_theme(theme));
    let caps = layout::resolve_header_capabilities(props.is_system_playlist, props.track_count);

    let cover = render_cover(props.cover_source, props.catalog_cover_source.clone(), &metrics, window);
    let title_block = render_title_block(props.title, props.subtitle, props.play_count, colors);
    let core_actions = render_core_actions(
        caps,
        colors,
        &props.queue_provider,
        props.download_action,
        metrics.stacked,
        props.playlist_id,
        window,
        cx,
    );

    if metrics.stacked {
        let utility_controls = render_utility_controls(
            caps.can_add_to_queue,
            props.queue_provider,
            props.sort_direction_button,
            props.sort_dropdown,
            true,
        );
        return div()
            .id("playlist-header")
            .w_full()
            .flex_shrink_0()
            .px(px(metrics.header_x))
            .pt(px(metrics.header_y))
            .pb(px(layout::UTILITY_ROW_PADDING_BOTTOM))
            .flex()
            .flex_col()
            .gap(px(layout::STACKED_SECTION_GAP))
            .child(cover)
            .child(title_block)
            .child(core_actions)
            .child(utility_controls)
            .into_any_element();
    }

    if metrics.utility_inline {
        let utility_controls = render_utility_controls(
            caps.can_add_to_queue,
            props.queue_provider,
            props.sort_direction_button,
            props.sort_dropdown,
            false,
        );
        return div()
            .id("playlist-header")
            .relative()
            .flex_shrink_0()
            .mt(px(metrics.header_y))
            .mx(px(metrics.header_x))
            .h(px(metrics.header_height))
            .child(
                div()
                    .absolute()
                    .left(px(metrics.cover_x))
                    .top(px(metrics.cover_y))
                    .child(cover),
            )
            .child(
                div()
                    .absolute()
                    .left(px(metrics.meta_x))
                    .top(px(layout::TITLE_BLOCK_Y))
                    .w(px(metrics.meta_width))
                    .child(title_block),
            )
            .child(
                div()
                    .absolute()
                    .left(px(metrics.meta_x))
                    .right(px(0.0))
                    .bottom(px(layout::ACTIONS_BOTTOM_MARGIN))
                    .h(px(layout::UI_BUTTON_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(layout::UTILITY_MIN_GAP_FROM_CORE))
                    .child(core_actions)
                    .child(utility_controls),
            )
            .into_any_element();
    }

    let utility_controls = render_utility_controls(
        caps.can_add_to_queue,
        props.queue_provider,
        props.sort_direction_button,
        props.sort_dropdown,
        true,
    );
    div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .child(
            div()
                .id("playlist-header")
                .relative()
                .flex_shrink_0()
                .mt(px(metrics.header_y))
                .mx(px(metrics.header_x))
                .h(px(metrics.header_height))
                .child(
                    div()
                        .absolute()
                        .left(px(metrics.cover_x))
                        .top(px(metrics.cover_y))
                        .child(cover),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(metrics.meta_x))
                        .top(px(layout::TITLE_BLOCK_Y))
                        .w(px(metrics.meta_width))
                        .child(title_block),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(metrics.meta_x))
                        .right(px(0.0))
                        .bottom(px(layout::ACTIONS_BOTTOM_MARGIN))
                        .h(px(layout::UI_BUTTON_HEIGHT))
                        .flex()
                        .items_center()
                        .child(core_actions),
                ),
        )
        .child(
            div()
                .id("playlist-utility-bar")
                .w_full()
                .px(px(metrics.header_x))
                .pb(px(layout::UTILITY_ROW_PADDING_BOTTOM))
                .flex()
                .justify_end()
                .child(utility_controls),
        )
        .into_any_element()
}
