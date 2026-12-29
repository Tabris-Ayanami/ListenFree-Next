//! ListenFree-style `CollectionPage.qml` default Flow album detail window
//! (`albumDetailSurface`) rendered directly in GPUI for `ReleaseView`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/CollectionPage.qml` (lines 41-54, 129-173)
//! - `music_player_desktop/AppShell.qml` (lines 130-159, 1420-1436, 1960-2003)
//! - `music_player_desktop/components/CoverArt.qml`
//! - `music_player_desktop/components/GlassSurface.qml`
//! - `music_player_desktop/components/UiButton.qml`
//! - `music_player_desktop/components/RoundIconButton.qml`
//! - `music_player_desktop/components/SongTable.qml`
//! - `music_player_desktop/components/SongRow.qml`
//! - `music_player_desktop/components/AppTheme.qml`
//!
//! Explicit boundaries & honest differences:
//! - **GPU collection surface**: the real rounded backdrop capture and optical
//!   shader are shared with the animated collection frame; foreground rows and
//!   controls remain sharp. During the shared-cover flight this view retains
//!   its actual layout but does not paint a second glass surface or cover.
//! - **Preserved `AlbumContextMenu` trigger**: placed directly beside the
//!   top-right `d32` close button inside the reserved `y: 0..54` strip so the
//!   left `[Play] [Heart]` row keeps exact QML structure at every viewport
//!   size (including `800×600` where `cover = 153.72px`).
//! - **Preserved `TrackItem` behaviors on dark-slate rows**: `ReleaseTrackRow`
//!   renders `SongRow.qml` (`canvasText: false, lightText: true`) so rows do
//!   not paint opaque white Meliora `theme.background_primary` rectangles over
//!   the dark `AppTheme.albumWindowTint` surface in light theme, while keeping
//!   real disc/side headers, drag-and-drop, middle-click `play_next`,
//!   single-click select / double-click play, hover `Play` / `Favorite` /
//!   `PlayNext` actions (download honestly disabled), `TrackContextMenu`,
//!   current-track highlight, and unavailable dimming.
//! - **Album title wrap/clamp**: GPUI CE exposes `.line_clamp(2)`;
//!   use it with 24px DemiBold, 30px line height, wrapping and ellipsis.

use std::{cell::Cell, rc::Rc, sync::Arc, time::Instant};

use cntp_i18n::tr;
use gpui::{
    AnyElement, App, AppContext, BoxShadow, ClickEvent, Context, Entity, Filter, FocusHandle,
    FontWeight, InteractiveElement, IntoElement, Lerp, MouseButton, ObjectFit, ParentElement,
    Render, Rgba, SharedString, StatefulInteractiveElement, Styled, StyledImage, TextAlign, Window,
    canvas, div, hsla, img, point, prelude::FluentBuilder, px, relative, rgb, rgba,
};
use meliora_library::types::{Album, DBString, Track};
use meliora_playback::interface::replace_queue;
use meliora_ui_core::{
    glass::{self, Material},
    selection::{TrackSelectionState, is_primary_modifier, should_activate_double_click},
};

use crate::ui::{
    components::{
        context::context,
        drag_drop::{DragPreview, TrackDragData},
        icons::{
            CROSS, DOTS_VERTICAL, LISTENFREE_HEART, LISTENFREE_HEART_FILLED, LISTENFREE_MUSIC,
            LISTENFREE_PLAY, icon,
        },
        input::PlayPause,
        managed_image::{CurrentArtwork, ManagedImageKey, managed_image},
        popover::{PopoverPosition, popover},
        table::table_data::elevated_menu_element,
        tooltip::build_tooltip,
    },
    library::{
        EscapeBack,
        context_menus::{
            AlbumContextMenuContext, TrackContextMenuContext,
            album::AlbumContextMenu,
            batch::{BatchContextMenu, BatchContextMenuData},
            navigate_to_album_artists, play_from_track_listing, play_track_next,
            queue_items_from_tracks, track::TrackContextMenu,
        },
    },
    models::{
        HasLikedState, PlaybackInfo, is_song_liked, is_track_available_snapshot,
        subscribe_liked_updates, toggle_like,
    },
    util::{format_duration, reduced_motion_enabled},
};

use super::listenfree_layout::{
    self as layout, AlbumWindowLayout, ReleaseActionState, ReleasePlayAction,
    ReleaseTableLayout,
};

/// Original `ListenFree-desktop@09e69cfe` SVGs already bundled under
/// `assets/icons/` (see `ATTRIBUTION-ListenFree.md`).
const LISTENFREE_DOWNLOAD: &str = "!bundled:icons/listenfree-download.svg";
const LISTENFREE_PLAY_NEXT: &str = "!bundled:icons/listenfree-playNext.svg";

// ---------------------------------------------------------------------------
// Motion states (UiButton.qml & RoundIconButton.qml)
// ---------------------------------------------------------------------------

struct UiButtonMotion {
    hovered: bool,
    pressed: bool,
    color: Rgba,
    color_target: Rgba,
    color_transition: Option<(Instant, Rgba)>,
    scale: f32,
    scale_target: f32,
    scale_transition: Option<(Instant, f32)>,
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
        if let Some((start, from)) = self.color_transition {
            let progress = (now.saturating_duration_since(start).as_secs_f32() * 1000.0
                / layout::UI_BUTTON_COLOR_DURATION_MS)
                .clamp(0.0, 1.0);
            self.color = from.lerp(&self.color_target, progress);
            if progress >= 1.0 {
                self.color = self.color_target;
                self.color_transition = None;
            }
        }
        if let Some((start, from)) = self.scale_transition {
            let (scale, done) = layout::interpolate_ui_button_scale(
                from,
                self.scale_target,
                now.saturating_duration_since(start).as_secs_f32() * 1000.0,
                layout::UI_BUTTON_SCALE_DURATION_MS,
            );
            self.scale = scale;
            if done {
                self.scale_transition = None;
            }
        }
        self.color_transition.is_some() || self.scale_transition.is_some()
    }

    fn retarget(&mut self, enabled: bool, reduced: bool) {
        let now = Instant::now();
        self.advance(now, reduced);
        if !enabled {
            self.hovered = false;
            self.pressed = false;
        }
        let color = rgba(if self.pressed {
            layout::ACTION_PRESSED_RGBA
        } else if self.hovered {
            layout::ACTION_HOVER_RGBA
        } else {
            layout::ACTION_SURFACE_RGBA
        });
        let scale = if self.pressed {
            layout::UI_BUTTON_PRESSED_SCALE
        } else {
            1.0
        };
        if color != self.color_target {
            self.color_target = color;
            self.color_transition = Some((now, self.color));
        }
        if scale != self.scale_target {
            self.scale_target = scale;
            self.scale_transition = Some((now, self.scale));
        }
        if reduced || !enabled {
            self.advance(now, true);
        }
    }
}

struct RoundButtonMotion {
    hovered: bool,
    pressed: bool,
    scale: f32,
    target: f32,
    transition: Option<(Instant, f32)>,
}

impl RoundButtonMotion {
    fn new() -> Self {
        Self {
            hovered: false,
            pressed: false,
            scale: 1.0,
            target: 1.0,
            transition: None,
        }
    }

    fn advance(&mut self, now: Instant, reduced: bool) -> bool {
        if reduced {
            self.scale = self.target;
            self.transition = None;
            return false;
        }
        if let Some((start, from)) = self.transition {
            let (next, done) = layout::interpolate_round_button_scale(
                from,
                self.target,
                now.saturating_duration_since(start).as_secs_f32() * 1000.0,
                layout::ROUND_BUTTON_SCALE_DURATION_MS,
            );
            self.scale = next;
            if done {
                self.transition = None;
            }
        }
        self.transition.is_some()
    }

    fn retarget(&mut self, enabled: bool, reduced: bool) {
        if !enabled {
            self.hovered = false;
            self.pressed = false;
        }
        let next_target = if self.pressed {
            layout::ROUND_BUTTON_PRESSED_SCALE
        } else if self.hovered {
            layout::ROUND_BUTTON_HOVER_SCALE
        } else {
            1.0
        };
        if next_target != self.target {
            let now = Instant::now();
            self.advance(now, reduced);
            self.target = next_target;
            if reduced {
                self.scale = next_target;
                self.transition = None;
            } else {
                self.transition = Some((now, self.scale));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Album window chrome, cover, metadata column, and action controls
// ---------------------------------------------------------------------------

pub(crate) struct AlbumMetaProps {
    pub(crate) album_id: i64,
    pub(crate) title: SharedString,
    pub(crate) artist_name: Option<SharedString>,
    pub(crate) year_and_tracks: SharedString,
    pub(crate) cover_size: f32,
    pub(crate) cover_radius: f32,
    pub(crate) cover_glyph_size: f32,
    pub(crate) action_state: ReleaseActionState,
    pub(crate) favorite_host:Entity<super::super::local_favorites::LocalFavorites>,
    pub(crate) tracks: Arc<Vec<Track>>,
    pub(crate) track_ids: Rc<[i64]>,
    pub(crate) side_by_side_narrow: bool,
    pub(crate) hide_cover: bool,
    pub(crate) cover_probe: Rc<Cell<Option<super::super::collection_morph::Frame>>>,
    pub(crate) cover_capture:CurrentArtwork,
    pub(crate) cover_fallback:Option<CurrentArtwork>,
}

pub(crate) fn render_album_window_surface(
    m: &AlbumWindowLayout,
    dark: bool,
    draw_surface: bool,
    children: Vec<AnyElement>,
) -> AnyElement {
    use super::super::collection_morph::{self,Frame};
    let frame=Frame::new(m.window_x,m.window_y,m.window_width,m.window_height,m.window_radius);
    div()
        .absolute()
        .inset_0()
        .when(draw_surface && frame.valid(), |d| d.child(collection_morph::glass(frame,dark,1.)))
        .child(
            div()
                .id("album-detail-surface")
                .absolute()
                .left(px(m.window_x))
                .top(px(m.window_y))
                .w(px(m.window_width))
                .h(px(m.window_height))
                .rounded(px(m.window_radius))
                .overflow_hidden()
                .occlude()
                .on_click(|_, _, cx| {cx.stop_propagation();})
                .children(children),
        )
        .into_any_element()
}

pub(crate) fn render_album_cover(
    album_id: i64,
    cover_size: f32,
    cover_radius: f32,
    cover_glyph_size: f32,
    window: &Window,
    capture:CurrentArtwork,
    fallback:Option<CurrentArtwork>,
) -> AnyElement {
    let thumb_pixels = layout::large_artwork_pixels(window.scale_factor());
    let key=ManagedImageKey::Album(album_id);
    let fallback_frame=fallback.and_then(|holder| holder.for_key(&key)).or_else(||capture.for_key(&key));

    div()
        .id("release-cover-art-box")
        .relative()
        .flex_shrink_0()
        .size(px(cover_size))
        .rounded(px(cover_radius))
        .bg(rgb(layout::PLACEHOLDER_SURFACE_RGB))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .child(
            icon(LISTENFREE_MUSIC)
                .size(px(cover_glyph_size))
                .text_color(rgba(layout::PLACEHOLDER_GLYPH_RGBA)),
        )
        .child(
            div().absolute().inset_0().child(
                managed_image(
                    ("release-cover-art", album_id as u64),
                    key,
                )
                .capture_current(capture)
                .fallback_frame(fallback_frame)
                .size(px(cover_size))
                .rounded(px(cover_radius))
                .thumb_max(thumb_pixels)
                .object_fit(ObjectFit::Cover),
            ),
        )
        .into_any_element()
}

fn render_play_ui_button(
    album_id: i64,
    action_state: ReleaseActionState,
    tracks: Arc<Vec<Track>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let enabled = action_state.play_action != ReleasePlayAction::Disabled;
    let label: SharedString = if action_state.show_pause {
        tr!("PAUSE").into()
    } else {
        tr!("PLAY").into()
    };
    let tooltip_text: SharedString = if !enabled {
        tr!("LIKE_UNAVAILABLE").into()
    } else if action_state.show_pause {
        tr!("PAUSE").into()
    } else {
        tr!("PLAY").into()
    };

    let motion = window.use_keyed_state(("release-play-motion", album_id as u64), cx, |_, _| {
        UiButtonMotion::new(rgba(layout::ACTION_SURFACE_RGBA))
    });
    let reduced = reduced_motion_enabled(cx);
    let (background, hovered, pressed, scale, animating) = motion.update(cx, |s, _| {
        s.retarget(enabled, reduced);
        let animating = s.advance(Instant::now(), reduced);
        (s.color, s.hovered, s.pressed, s.scale, animating)
    });
    if animating {
        window.request_animation_frame();
    }

    let play_border = if pressed {
        rgba(0xff_ff_ff_6e)
    } else if hovered {
        rgba(0xff_ff_ff_5c)
    } else {
        rgba(layout::ACTION_BORDER_RGBA)
    };
    let inset = (1.0 - scale) * 0.5;
    let hover = motion.clone();
    let down = motion.clone();
    let up = motion.clone();
    let up_out = motion;

    div()
        .id("release-play-button")
        .relative()
        .min_w(px(layout::UI_BUTTON_MIN_WIDTH))
        .h(px(layout::UI_BUTTON_HEIGHT))
        .px(px(layout::UI_BUTTON_PADDING_X))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .text_size(px(layout::UI_BUTTON_FONT_SIZE))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .tooltip(build_tooltip(tooltip_text))
        .when(enabled, |this| {
            this.cursor_pointer()
                .on_hover(move |yes, _, cx| {
                    let reduced = reduced_motion_enabled(cx);
                    hover.update(cx, |s, cx| {
                        s.hovered = *yes;
                        if !*yes {
                            s.pressed = false;
                        }
                        s.retarget(true, reduced);
                        cx.notify();
                    });
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let reduced = reduced_motion_enabled(cx);
                    down.update(cx, |s, cx| {
                        s.pressed = true;
                        s.retarget(true, reduced);
                        cx.notify();
                    });
                })
                .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                    let reduced = reduced_motion_enabled(cx);
                    up.update(cx, |s, cx| {
                        s.pressed = false;
                        s.retarget(true, reduced);
                        cx.notify();
                    });
                })
                .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                    let reduced = reduced_motion_enabled(cx);
                    up_out.update(cx, |s, cx| {
                        s.pressed = false;
                        s.hovered = false;
                        s.retarget(true, reduced);
                        cx.notify();
                    });
                })
                .on_click(move |_, window, cx| match action_state.play_action {
                    ReleasePlayAction::TogglePlayPause => {
                        window.dispatch_action(Box::new(PlayPause), cx);
                    }
                    ReleasePlayAction::ReplaceQueueAndPlay => {
                        replace_queue(queue_items_from_tracks(&tracks), cx);
                    }
                    ReleasePlayAction::Disabled => {}
                })
        })
        .when(!enabled, |this| {
            this.opacity(layout::ROUND_BUTTON_DISABLED_OPACITY)
                .cursor_default()
        })
        .child(div().opacity(0.0).child(label.clone()))
        .child(
            div()
                .absolute()
                .left(relative(inset))
                .right(relative(inset))
                .top(px(layout::UI_BUTTON_HEIGHT * inset))
                .bottom(px(layout::UI_BUTTON_HEIGHT * inset))
                .rounded(px(layout::UI_BUTTON_RADIUS * scale))
                .backdrop_filter(Material::GlassControl.filters())
                .when(hovered || pressed, |d| {
                    d.shadow(vec![glass::pill_shadow(true)])
                })
                .border_1()
                .border_color(play_border)
                .bg(background)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(layout::UI_BUTTON_FONT_SIZE * scale))
                .text_color(rgb(layout::TITLE_COLOR_RGB))
                .child(label),
        )
        .into_any_element()
}

fn render_album_like_round_button(
    album_id: i64,
    favorite_host:Entity<super::super::local_favorites::LocalFavorites>,
    has_tracks: bool,
    track_ids: Rc<[i64]>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let key=meliora_library::local_collection::LocalCollectionKey::Album(album_id);
    let all_liked=favorite_host.read(cx).saved(key);
    let enabled=(has_tracks||all_liked)&&favorite_host.read(cx).can_mutate();
    let language=&cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.language;
    let cn=language.is_empty()||language.starts_with("zh");
    let diameter = layout::ROUND_BUTTON_DIAMETER;
    let glyph_size = layout::round_button_glyph_size(diameter);
    let motion = window.use_keyed_state(("release-like-motion", album_id as u64), cx, |_, _| {
        RoundButtonMotion::new()
    });
    let reduced = reduced_motion_enabled(cx);
    let (scale, hovered, pressed, animating) = motion.update(cx, |s, _| {
        s.retarget(enabled, reduced);
        let animating = s.advance(Instant::now(), reduced);
        (s.scale, s.hovered, s.pressed, animating)
    });
    if animating {
        window.request_animation_frame();
    }

    let visual_d = diameter * scale;
    let inset = (diameter - visual_d) * 0.5;
    let surface_rgba = if all_liked {
        layout::ROUND_DARK_PROMINENT_SURFACE_RGBA
    } else {
        layout::ROUND_DARK_SURFACE_RGBA
    };
    let (like_filters, like_bg, like_border, like_shadow) = if pressed {
        (
            vec![Filter::LiquidGlass {
                blur: px(1.8),
                edge: px(7.0),
                thickness: px(12.0),
                reflection: 0.88,
                light_x: Filter::DEFAULT_GLASS_LIGHT_X,
            }],
            rgba(if all_liked { 0xff_ff_ff_4c } else { 0xff_ff_ff_32 }),
            rgba(0xff_ff_ff_74),
            BoxShadow {
                color: hsla(0.0, 0.0, 0.0, 0.20),
                offset: point(px(0.0), px(1.0)),
                blur_radius: px(4.0),
                spread_radius: px(-1.0),
                inset: false,
            },
        )
    } else if hovered {
        (
            vec![Filter::LiquidGlass {
                blur: px(2.4),
                edge: px(8.0),
                thickness: px(15.0),
                reflection: 0.92,
                light_x: Filter::DEFAULT_GLASS_LIGHT_X,
            }],
            rgba(if all_liked { 0xff_ff_ff_42 } else { 0xff_ff_ff_22 }),
            rgba(0xff_ff_ff_66),
            BoxShadow {
                color: hsla(0.0, 0.0, 0.0, 0.28),
                offset: point(px(0.0), px(3.0)),
                blur_radius: px(8.5),
                spread_radius: px(-1.0),
                inset: false,
            },
        )
    } else {
        (
            Material::GlassPill.filters(),
            rgba(surface_rgba),
            if all_liked {
                rgba(0xff_ff_ff_5c)
            } else {
                rgba(layout::ROUND_DARK_BORDER_RGBA)
            },
            glass::pill_shadow(true),
        )
    };
    let hover = motion.clone();
    let down = motion.clone();
    let up = motion.clone();
    let up_out = motion;

    div()
        .id("release-like")
        .relative()
        .flex_shrink_0()
        .size(px(diameter))
        .rounded_full()
        .tooltip(build_tooltip(match (enabled,all_liked,cn){
            (false,_,true)=>"暂时无法收藏专辑",(false,_,false)=>"Album collection is not available yet",
            (_,true,true)=>"取消收藏专辑",(_,true,false)=>"Remove favorite album",
            (_,false,true)=>"收藏专辑",(_,false,false)=>"Save album collection",
        }))
        .when(enabled, |this| {
            this.cursor_pointer()
                .on_hover(move |yes, _, cx| {
                    let reduced = reduced_motion_enabled(cx);
                    hover.update(cx, |s, cx| {
                        if s.hovered != *yes {
                            s.hovered = *yes;
                            if !*yes {
                                s.pressed = false;
                            }
                            s.retarget(true, reduced);
                            cx.notify();
                        }
                    });
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let reduced = reduced_motion_enabled(cx);
                    down.update(cx, |s, cx| {
                        s.pressed = true;
                        s.retarget(true, reduced);
                        cx.notify();
                    });
                })
                .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                    let reduced = reduced_motion_enabled(cx);
                    up.update(cx, |s, cx| {
                        if s.pressed {
                            s.pressed = false;
                            s.retarget(true, reduced);
                            cx.notify();
                        }
                    });
                })
                .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                    let reduced = reduced_motion_enabled(cx);
                    up_out.update(cx, |s, cx| {
                        if s.pressed {
                            s.pressed = false;
                            s.retarget(true, reduced);
                            cx.notify();
                        }
                    });
                })
                .on_click(move |_, _, cx| {
                    favorite_host.update(cx,|host,cx|host.toggle(key,track_ids.to_vec(),cx));
                })
        })
        .when(!enabled, |this| {
            this.opacity(layout::ROUND_BUTTON_DISABLED_OPACITY)
                .cursor_default()
        })
        .child(
            div()
                .absolute()
                .left(px(inset))
                .top(px(inset))
                .size(px(visual_d))
                .rounded_full()
                .backdrop_filter(like_filters)
                .bg(like_bg)
                .border_1()
                .border_color(like_border)
                .shadow(vec![like_shadow])
                .flex()
                .items_center()
                .justify_center()
                .child(
                    icon(if all_liked {
                        LISTENFREE_HEART_FILLED
                    } else {
                        LISTENFREE_HEART
                    })
                    .size(px(glyph_size * scale))
                    .text_color(rgb(layout::ROUND_DARK_GLYPH_RGB)),
                ),
        )
        .into_any_element()
}

pub(crate) fn render_album_meta_column(
    props: AlbumMetaProps,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let probe=props.cover_probe.clone();
    let radius=props.cover_radius;
    let route = crate::ui::library::ViewSwitchMessage::Release(props.album_id, None);
    let hide_cover = props.hide_cover
        || crate::ui::library::collection_morph::is_target_cover_hidden(route, cx);
    let cover = div().relative().flex_shrink_0().size(px(props.cover_size))
        .child(canvas(move |bounds,_,_| {
            let frame=super::super::collection_morph::Frame::from_bounds(bounds,radius);
            probe.set(frame.valid().then_some(frame));
            bounds
        },move |_,bounds,_,cx|{
            crate::ui::library::collection_morph::report_target_cover_bounds(route, bounds, radius, cx);
        }).absolute().inset_0())
        .when(!hide_cover,|d|d.child(render_album_cover(
            props.album_id,props.cover_size,props.cover_radius,props.cover_glyph_size,window,props.cover_capture,props.cover_fallback)))
        .into_any_element();
    let play_button =
        render_play_ui_button(props.album_id, props.action_state, props.tracks, window, cx);
    let like_button = render_album_like_round_button(
        props.album_id,
        props.favorite_host,
        props.action_state.can_like_album,
        props.track_ids,
        window,
        cx,
    );

    let text_and_actions = div()
        .flex()
        .flex_col()
        .gap(px(layout::LEFT_COLUMN_SPACING))
        .min_w(px(0.0))
        .w_full()
        .child(
            div()
                .id("release-album-title")
                .w_full()
                .max_h(px(layout::TITLE_MAX_HEIGHT))
                .overflow_hidden()
                .text_size(px(layout::TITLE_FONT_SIZE))
                .line_height(px(layout::TITLE_LINE_HEIGHT))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(layout::TITLE_COLOR_RGB))
                .whitespace_normal()
                .line_clamp(layout::TITLE_MAX_LINES)
                .text_ellipsis()
                .child(props.title),
        )
        .when_some(props.artist_name, |this, artist| {
            let album_id = props.album_id;
            this.child(
                div()
                    .id(("release_view_artist", album_id as usize))
                    .w_full()
                    .text_size(px(layout::ARTIST_FONT_SIZE))
                    .line_height(px(layout::ARTIST_LINE_HEIGHT))
                    .text_color(rgb(layout::ARTIST_COLOR_RGB))
                    .whitespace_normal()
                    .cursor_pointer()
                    .hover(|s| s.text_color(rgb(layout::TITLE_COLOR_RGB)))
                    .on_click(move |ev, _, cx| {
                        navigate_to_album_artists(cx, album_id, ev.position());
                    })
                    .child(artist),
            )
        })
        .child(
            div()
                .w_full()
                .text_size(px(layout::META_FONT_SIZE))
                .line_height(px(layout::META_LINE_HEIGHT))
                .text_color(rgb(layout::META_COLOR_RGB))
                .overflow_hidden()
                .text_ellipsis()
                .child(props.year_and_tracks),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(layout::ACTION_ROW_GAP))
                .child(play_button)
                .child(like_button),
        );

    if props.side_by_side_narrow {
        div()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(16.0))
            .w_full()
            .child(cover)
            .child(div().flex_1().min_w(px(0.0)).child(text_and_actions))
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_col()
            .gap(px(layout::LEFT_COLUMN_SPACING))
            .w_full()
            .child(cover)
            .child(text_and_actions)
            .into_any_element()
    }
}

/// Bottom scroll clearance so the floating playback island never covers the bottom track
/// when `Release` draws beneath the playback island (`draws_under_playback_island`).
pub(crate) const TRACK_LIST_BOTTOM_CLEARANCE: f32 = 112.0;

pub(crate) fn render_track_list_bottom_clearance() -> AnyElement {
    div()
        .w_full()
        .pb(px(TRACK_LIST_BOTTOM_CLEARANCE))
        .into_any_element()
}

pub(crate) fn render_close_button(
    m: &AlbumWindowLayout,
    selection: Entity<TrackSelectionState<i64>>,
) -> AnyElement {
    div()
        .id("release_close")
        .absolute()
        .left(px(m.close_x))
        .top(px(m.close_y))
        .size(px(m.close_diameter))
        .rounded_full()
        .border_1()
        .border_color(rgba(0x00_00_00_00))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|style| glass::droplet_hover(style, true))
        .active(|style| glass::droplet_active(style, true))
        .tooltip(build_tooltip(tr!("CLOSE_RELEASE_DETAIL")))
        .on_click(move |_, window, cx| {
            selection.update(cx, |sel, cx| {
                if sel.clear() {
                    cx.notify();
                }
            });
            window.dispatch_action(Box::new(EscapeBack), cx);
        })
        .child(
            icon(CROSS)
                .size(px(m.close_glyph_size))
                .text_color(rgb(layout::CLOSE_GLYPH_RGB)),
        )
        .into_any_element()
}

pub(crate) fn render_album_menu_trigger(
    m: &AlbumWindowLayout,
    menu_open: bool,
    album: Arc<Album>,
    on_toggle: impl Fn(&mut App) + 'static,
    on_close: Rc<dyn Fn(&mut App) + 'static>,
) -> AnyElement {
    div()
        .absolute()
        .left(px(m.menu_x))
        .top(px(m.menu_y))
        .flex()
        .child(
            div()
                .id("release-menu-button")
                .size(px(m.menu_diameter))
                .rounded_full()
                .border_1()
                .border_color(if menu_open {
                    rgba(0xff_ff_ff_5c)
                } else {
                    rgba(0x00_00_00_00)
                })
                .when(menu_open, |d| d.bg(rgba(0xff_ff_ff_26)))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|style| glass::droplet_hover(style, true))
                .active(|style| glass::droplet_active(style, true))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    on_toggle(cx);
                })
                .child(
                    icon(DOTS_VERTICAL)
                        .size(px(m.close_glyph_size))
                        .text_color(rgb(layout::CLOSE_GLYPH_RGB)),
                ),
        )
        .when(menu_open, |this| {
            let album = Rc::new((*album).clone());
            let close_for_dismiss = on_close.clone();
            let close_for_out = on_close.clone();
            let close_for_click = on_close;
            this.child(
                popover()
                    .position(PopoverPosition::BottomRight)
                    .edge_offset(px(4.0))
                    .p(px(0.0))
                    .on_dismiss(move |_, cx| close_for_dismiss(cx))
                    .on_mouse_down_out(move |_, _, cx| close_for_out(cx))
                    .child(
                        div()
                            .id("release-menu-container")
                            .on_click(move |_, _, cx| close_for_click(cx))
                            .child(AlbumContextMenu::new(
                                album,
                                AlbumContextMenuContext::default(),
                            )),
                    ),
            )
        })
        .into_any_element()
}

// ---------------------------------------------------------------------------
// SongTable column header & light-on-slate virtualized ReleaseTrackRow
// ---------------------------------------------------------------------------

pub(crate) fn render_release_table_header(m: &ReleaseTableLayout) -> AnyElement {
    let heading_color = rgb(layout::TABLE_HEADING_COLOR_RGB);

    div()
        .id("release-song-table-header")
        .relative()
        .flex_shrink_0()
        .w_full()
        .h(px(m.header_height))
        .child(
            div()
                .absolute()
                .left(px(m.header_num_x))
                .top_0()
                .bottom_0()
                .w(px(m.header_num_width))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(layout::HEADER_NUM_FONT_SIZE))
                .text_color(heading_color)
                .child("#"),
        )
        .child(
            div()
                .absolute()
                .left(px(m.title_x))
                .top_0()
                .bottom_0()
                .w(px(m.title_width))
                .flex()
                .items_center()
                .overflow_hidden()
                .text_size(px(layout::HEADER_LABEL_FONT_SIZE))
                .text_color(heading_color)
                .whitespace_nowrap()
                .text_ellipsis()
                .child(tr!("SONG_COL_TITLE_ARTIST")),
        )
        .when(!m.tight, |this| {
            this.child(
                div()
                    .absolute()
                    .left(px(m.header_album_x))
                    .top_0()
                    .bottom_0()
                    .w(px(m.header_album_width))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .text_size(px(layout::HEADER_LABEL_FONT_SIZE))
                    .text_color(heading_color)
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(tr!("SORT_ALBUM")),
            )
        })
        .child(
            div()
                .absolute()
                // The localized heading may be wider than the QML numeric
                // duration column (e.g. English). Borrow empty action-header
                // space on tight tables, keeping the right edge unchanged.
                .left(px(if m.tight {
                    (m.time_x - 16.0).max(0.0)
                } else {
                    m.time_x
                }))
                .top_0()
                .bottom_0()
                .w(px(if m.tight {
                    m.time_width + m.time_x.min(16.0)
                } else {
                    m.time_width
                }))
                .flex()
                .items_center()
                .justify_end()
                .overflow_hidden()
                .text_size(px(layout::HEADER_LABEL_FONT_SIZE))
                .text_color(heading_color)
                .text_align(TextAlign::Right)
                .whitespace_nowrap()
                .child(tr!("SORT_DURATION")),
        )
        .into_any_element()
}

pub(crate) struct ReleaseTrackRow {
    track: Rc<Track>,
    row_index: usize,
    is_start: bool,
    vinyl_numbering: bool,
    album_title: SharedString,
    album_artist: Option<DBString>,
    queue_tracks: Arc<Vec<Track>>,
    ordinal_text: SharedString,
    duration_text: SharedString,
    album_cover_uri: Option<SharedString>,
    track_cover_uri: SharedString,
    drag_data: TrackDragData,
    is_available: bool,
    is_liked: Option<i64>,
    is_selected: bool,
    is_hovered: bool,
    selection: Entity<TrackSelectionState<i64>>,
    table_focus_handle: FocusHandle,
    table_layout: Entity<ReleaseTableLayout>,
}

impl ReleaseTrackRow {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        cx: &mut App,
        track: Track,
        row_index: usize,
        is_start: bool,
        vinyl_numbering: bool,
        album_title: SharedString,
        album_artist: Option<DBString>,
        queue_tracks: Arc<Vec<Track>>,
        selection: Entity<TrackSelectionState<i64>>,
        table_focus_handle: FocusHandle,
        table_layout: Entity<ReleaseTableLayout>,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let track_id = track.id;
            let is_selected = selection.read(cx).contains(&track_id);
            subscribe_liked_updates(cx, move |_| Some(track_id));
            cx.observe(&selection, |this: &mut Self, model, cx| {
                let now_selected = model.read(cx).contains(&this.track.id);
                if now_selected != this.is_selected {
                    this.is_selected = now_selected;
                    cx.notify();
                }
            })
            .detach();
            cx.observe(&table_layout, |_, _, cx| cx.notify()).detach();

            let ordinal_text =
                SharedString::from(layout::display_track_ordinal(track.track_number, row_index));
            let duration_text = SharedString::from(format_duration(track.duration, false));
            let album_cover_uri = track
                .album_id
                .map(|id| SharedString::from(format!("!db://album/{id}/thumb")));
            let track_cover_uri = SharedString::from(format!("!db://track/{track_id}/thumb"));
            let drag_data = TrackDragData::from_track(
                track.id,
                track.album_id,
                track.location.clone(),
                track.title.clone().0,
            );
            let is_available = is_track_available_snapshot(cx, &track);
            let is_liked = is_song_liked(cx, track_id);

            Self {
                track: Rc::new(track),
                row_index,
                is_start,
                vinyl_numbering,
                album_title,
                album_artist,
                queue_tracks,
                ordinal_text,
                duration_text,
                album_cover_uri,
                track_cover_uri,
                drag_data,
                is_available,
                is_liked,
                is_selected,
                is_hovered: false,
                selection,
                table_focus_handle,
                table_layout,
            }
        })
    }
}

impl HasLikedState for ReleaseTrackRow {
    fn is_liked(&self) -> Option<i64> {
        self.is_liked
    }

    fn set_liked(&mut self, item_id: Option<i64>) {
        self.is_liked = item_id;
    }
}

fn select_single_track_and_focus(
    selection: &Entity<TrackSelectionState<i64>>,
    track_id: i64,
    focus_handle: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) {
    focus_handle.focus(window, cx);
    selection.update(cx, |sel, cx| {
        if sel.select_single(track_id) {
            cx.notify();
        }
    });
}

fn row_action_button(
    id: (&'static str, u64),
    slot_width: f32,
    icon_path: &'static str,
    glyph_color: Rgba,
    enabled: bool,
    tooltip_text: SharedString,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .w(px(slot_width))
        .h(px(layout::ACTIONS_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .opacity(if enabled {
            1.0
        } else {
            layout::ACTION_DISABLED_OPACITY
        })
        .tooltip(build_tooltip(tooltip_text))
        .when(enabled, |this| {
            this.cursor_pointer().on_click(on_click).child(
                div()
                    .id("action-glyph")
                    .size(px(layout::ACTION_BUTTON_SIZE))
                    .rounded(px(layout::ACTION_BUTTON_RADIUS))
                    .border_1()
                    .border_color(rgba(0x00_00_00_00))
                    .hover(|s| glass::droplet_hover(s, true))
                    .active(|s| glass::droplet_active(s, true))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        icon(icon_path)
                            .size(px(layout::ACTION_ICON_SIZE))
                            .text_color(glyph_color),
                    ),
            )
        })
        .when(!enabled, |this| {
            this.cursor_default().child(
                div()
                    .size(px(layout::ACTION_BUTTON_SIZE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        icon(icon_path)
                            .size(px(layout::ACTION_ICON_SIZE))
                            .text_color(glyph_color),
                    ),
            )
        })
        .into_any_element()
}

fn row_cover_layer(
    id: (&'static str, u64),
    key: ManagedImageKey,
    uri: SharedString,
    m: &ReleaseTableLayout,
    thumb_pixels: u32,
) -> AnyElement {
    if thumb_pixels <= 70 {
        img(uri)
            .absolute()
            .inset_0()
            .w(px(m.cover_size))
            .h(px(m.cover_size))
            .rounded(px(m.cover_radius))
            .object_fit(ObjectFit::Cover)
            .into_any_element()
    } else {
        // Existing decoder switches from the 70px stored thumb to original bytes
        // above 72; request at least 73px to avoid upscaling the 70px BMP.
        managed_image(id, key)
            .thumb_max(thumb_pixels.max(73))
            .absolute()
            .inset_0()
            .size(px(m.cover_size))
            .rounded(px(m.cover_radius))
            .object_fit(ObjectFit::Cover)
            .into_any_element()
    }
}

impl Render for ReleaseTrackRow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::TrackRow);
        let m = *self.table_layout.read(cx);
        let track_id = self.track.id;
        let is_available = self.is_available;
        let is_liked = self.is_liked.is_some();
        let is_selected = self.is_selected;
        let is_current = cx
            .global::<PlaybackInfo>()
            .current_track
            .read(cx)
            .as_ref()
            .is_some_and(|current| *current == self.track.location);

        let primary_color: Rgba = rgb(layout::ROW_PRIMARY_TEXT_RGB);
        let secondary_color: Rgba = rgb(layout::ROW_SECONDARY_TEXT_RGB);
        let muted_color: Rgba = rgb(layout::ROW_MUTED_TEXT_RGB);
        let number_color: Rgba = if is_current {
            rgb(layout::ROW_CURRENT_ACCENT_RGB)
        } else {
            muted_color
        };
        let row_bg = if is_current {
            Some(rgba(layout::ROW_CURRENT_BG_RGBA))
        } else if is_selected {
            Some(rgba(layout::ROW_SELECTED_BG_RGBA))
        } else if self.is_hovered {
            Some(rgba(layout::ROW_HOVER_BG_RGBA))
        } else {
            None
        };
        let show_actions = self.is_hovered || is_selected;

        let title_text: SharedString = if self.track.title.0.trim().is_empty() {
            tr!("UNKNOWN_TRACK").into()
        } else {
            self.track.title.0.clone()
        };
        let artist_raw = self
            .track
            .artist_names
            .as_ref()
            .map(|a| a.0.as_ref())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                self.album_artist
                    .as_ref()
                    .map(|a| a.0.as_ref())
                    .filter(|s| !s.trim().is_empty())
            });
        let artist_owned = artist_raw
            .map(str::to_owned)
            .unwrap_or_else(|| tr!("UNKNOWN_ARTIST").to_string());
        let subtitle_text = SharedString::from(layout::format_song_subtitle(
            &artist_owned,
            self.album_title.as_ref(),
            m.tight,
        ));
        let album_display: SharedString = if self.album_title.trim().is_empty() {
            tr!("UNKNOWN_ALBUM").into()
        } else {
            self.album_title.clone()
        };

        let thumb_pixels = layout::thumbnail_artwork_pixels(m.cover_size, window.scale_factor());
        let cover_element = div()
            .absolute()
            .left(px(m.cover_x))
            .top_0()
            .bottom_0()
            .flex()
            .items_center()
            .child(
                div()
                    .relative()
                    .size(px(m.cover_size))
                    .rounded(px(m.cover_radius))
                    .overflow_hidden()
                    .bg(rgb(layout::PLACEHOLDER_SURFACE_RGB))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        icon(LISTENFREE_MUSIC)
                            .size(px((m.cover_size * 0.5).min(30.0)))
                            .text_color(rgba(layout::PLACEHOLDER_GLYPH_RGBA)),
                    )
                    .when_some(
                        self.album_cover_uri.clone().zip(self.track.album_id),
                        |this, (uri, album_id)| {
                            this.child(row_cover_layer(
                                ("release-row-album-art", track_id as u64),
                                ManagedImageKey::Album(album_id),
                                uri,
                                &m,
                                thumb_pixels,
                            ))
                        },
                    )
                    .when(
                        self.track.album_id.is_none() || thumb_pixels <= 70,
                        |this| {
                            this.child(row_cover_layer(
                                ("release-row-track-art", track_id as u64),
                                ManagedImageKey::Track(track_id),
                                self.track_cover_uri.clone(),
                                &m,
                                thumb_pixels,
                            ))
                        },
                    ),
            );

        let number_or_play = if self.is_hovered {
            let selection = self.selection.clone();
            let focus_handle = self.table_focus_handle.clone();
            let track = self.track.clone();
            let queue_tracks = self.queue_tracks.clone();
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(px(m.number_width))
                .child(
                    div()
                        .id(("release-song-play", track_id as u64))
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .tooltip(build_tooltip(tr!("PLAY_NOW")))
                        .when(is_available, |this| {
                            this.cursor_pointer().on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                select_single_track_and_focus(
                                    &selection,
                                    track_id,
                                    &focus_handle,
                                    window,
                                    cx,
                                );
                                play_from_track_listing(
                                    cx,
                                    &track,
                                    None,
                                    Some(queue_tracks.clone()),
                                );
                            })
                        })
                        .when(!is_available, |this| {
                            this.opacity(layout::PLAY_DISABLED_OPACITY).cursor_default()
                        })
                        .child(
                            icon(LISTENFREE_PLAY)
                                .size(px(layout::PLAY_ICON_SIZE))
                                .text_color(primary_color),
                        ),
                )
                .into_any_element()
        } else {
            div()
                .absolute()
                .left(px(m.row_num_x))
                .top_0()
                .bottom_0()
                .w(px(m.row_num_width))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(m.number_font_size))
                .text_color(number_color)
                .child(self.ordinal_text.clone())
                .into_any_element()
        };

        let track_for_next = self.track.clone();
        let actions_slot = div()
            .absolute()
            .left(px(m.actions_x))
            .top_0()
            .bottom_0()
            .w(px(m.actions_width))
            .flex()
            .items_center()
            .when(show_actions, |this| {
                this.child(row_action_button(
                    ("release-song-download", track_id as u64),
                    m.action_slot_width,
                    LISTENFREE_DOWNLOAD,
                    secondary_color,
                    false,
                    tr!("LOCAL_DOWNLOAD_UNAVAILABLE").into(),
                    |_, _, cx| {
                        cx.stop_propagation();
                    },
                ))
                .child(row_action_button(
                    ("release-song-favorite", track_id as u64),
                    m.action_slot_width,
                    if is_liked {
                        LISTENFREE_HEART_FILLED
                    } else {
                        LISTENFREE_HEART
                    },
                    if is_liked {
                        primary_color
                    } else {
                        secondary_color
                    },
                    is_available,
                    if is_liked {
                        tr!("UNLIKE").into()
                    } else {
                        tr!("LIKE").into()
                    },
                    cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        if is_available {
                            toggle_like(track_id, cx.entity(), cx);
                        }
                    }),
                ))
                .child(row_action_button(
                    ("release-song-next", track_id as u64),
                    m.action_slot_width,
                    LISTENFREE_PLAY_NEXT,
                    secondary_color,
                    is_available,
                    tr!("PLAY_NEXT").into(),
                    move |_, _, cx| {
                        cx.stop_propagation();
                        if is_available {
                            play_track_next(cx, &track_for_next);
                        }
                    },
                ))
            });

        let selection = self.selection.clone();
        let selection_for_rclick = self.selection.clone();
        let selection_for_menu = self.selection.clone();
        let focus_handle = self.table_focus_handle.clone();
        let focus_for_rclick = self.table_focus_handle.clone();
        let track_for_click = self.track.clone();
        let track_for_aux = self.track.clone();
        let queue_for_click = self.queue_tracks.clone();
        let drag_title = self.drag_data.display_name.clone();

        let row_inner = div()
            .id(("release-song-row", track_id as u64))
            .relative()
            .w_full()
            .h(px(m.row_height))
            .rounded(px(m.row_radius))
            .border_1()
            .border_color(if is_selected {
                rgba(layout::ROW_SELECTED_BORDER_RGBA)
            } else {
                rgba(0x00_00_00_00)
            })
            .overflow_x_hidden()
            .when_some(row_bg, |this, bg| this.bg(bg))
            .when(!is_available, |this| {
                this.opacity(layout::ROW_UNAVAILABLE_OPACITY)
                    .cursor_default()
            })
            .when(is_available, |this| {
                this.cursor_pointer()
                    .on_drag(self.drag_data.clone(), move |_, _, _, cx| {
                        DragPreview::new(cx, drag_title.clone())
                    })
            })
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.is_hovered != *hovered {
                    this.is_hovered = *hovered;
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                focus_for_rclick.focus(window, cx);
                selection_for_rclick.update(cx, |sel, cx| {
                    if sel.right_click(track_id) {
                        cx.notify();
                    }
                });
            })
            .on_click(move |ev: &ClickEvent, window, cx| {
                let mods = ev.modifiers();
                let ctrl = is_primary_modifier(mods.control, mods.platform);
                let shift = mods.shift;
                let ordered: Vec<i64> = queue_for_click.iter().map(|t| t.id).collect();
                focus_handle.focus(window, cx);
                selection.update(cx, |sel, cx| {
                    if sel.click(track_id, ctrl, shift, &ordered) {
                        cx.notify();
                    }
                });
                if should_activate_double_click(ev.click_count(), ctrl, shift)
                    && layout::should_play_on_click(ev.click_count(), is_available)
                {
                    play_from_track_listing(
                        cx,
                        &track_for_click,
                        None,
                        Some(queue_for_click.clone()),
                    );
                }
            })
            .on_aux_click(move |ev, _, cx| {
                if is_available && ev.is_middle_click() {
                    play_track_next(cx, &track_for_aux);
                }
            })
            .child(number_or_play)
            .child(cover_element)
            .child(
                div()
                    .absolute()
                    .left(px(m.title_x))
                    .top_0()
                    .bottom_0()
                    .w(px(m.title_width))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(layout::TITLE_SUBTITLE_GAP))
                    .overflow_hidden()
                    .child(
                        div()
                            .w_full()
                            .text_size(px(m.title_font_size))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(primary_color)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(title_text),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_size(px(m.subtitle_font_size))
                            .text_color(secondary_color)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(subtitle_text),
                    ),
            )
            .child(actions_slot)
            .when(!m.tight, |this| {
                this.child(
                    div()
                        .absolute()
                        .left(px(m.row_album_x))
                        .top_0()
                        .bottom_0()
                        .w(px(m.row_album_width))
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .child(
                            div()
                                .w_full()
                                .text_size(px(m.album_font_size))
                                .text_color(secondary_color)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(album_display),
                        ),
                )
            })
            .child(
                div()
                    .absolute()
                    .left(px(m.time_x))
                    .top_0()
                    .bottom_0()
                    .w(px(m.time_width))
                    .flex()
                    .items_center()
                    .justify_end()
                    .overflow_hidden()
                    .text_size(px(m.time_font_size))
                    .text_color(muted_color)
                    .text_align(TextAlign::Right)
                    .whitespace_nowrap()
                    .child(self.duration_text.clone()),
            );

        let track_for_menu = self.track.clone();
        let queue_for_menu = self.queue_tracks.clone();
        let row_with_menu = context(("release-song-context", track_id as u64))
            .with(row_inner)
            .menu_on_open(move |_, cx| {
                let selected_tracks: Option<Vec<Track>> = {
                    let sel = selection_for_menu.read(cx);
                    if sel.len() > 1 && sel.contains(&track_id) {
                        Some(
                            queue_for_menu
                                .iter()
                                .filter(|t| sel.contains(&t.id))
                                .cloned()
                                .collect(),
                        )
                    } else {
                        None
                    }
                };
                if let Some(selected_tracks) = selected_tracks
                    && selected_tracks.len() > 1
                {
                    let batch_data = BatchContextMenuData::from_local_tracks(&selected_tracks, cx);
                    return elevated_menu_element(cx, BatchContextMenu::new(batch_data));
                }
                let is_liked_live = is_song_liked(cx, track_for_menu.id);
                let menu_context = TrackContextMenuContext {
                    show_go_to_album: false,
                    show_go_to_artist: true,
                    play_from_here: Some(Rc::new({
                        let queue_tracks = queue_for_menu.clone();
                        move |cx, track| {
                            play_from_track_listing(cx, track, None, Some(queue_tracks.clone()))
                        }
                    })),
                };
                elevated_menu_element(
                    cx,
                    TrackContextMenu::new(
                        track_for_menu.clone(),
                        is_available,
                        is_liked_live,
                        menu_context,
                        None,
                    ),
                )
            });

        let disc_header = if self.is_start {
            self.track.disc_number.map(|num| {
                div()
                    .w_full()
                    .px(px(m.title_x))
                    .pt(px(if self.row_index == 0 { 4.0 } else { 14.0 }))
                    .pb(px(6.0))
                    .mb(px(2.0))
                    .border_b_1()
                    .border_color(rgba(layout::DISC_DIVIDER_RGBA))
                    .text_size(px(layout::META_FONT_SIZE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(layout::TABLE_HEADING_COLOR_RGB))
                    .text_ellipsis()
                    .when(self.vinyl_numbering && (1..=26).contains(&num), |this| {
                        let side = ((b'A' + (num - 1) as u8) as char).to_string();
                        this.child(tr!("TRACK_SIDE", side = side))
                    })
                    .when(!(self.vinyl_numbering && (1..=26).contains(&num)), |this| {
                        if let Some(subtitle) = &self.track.disc_subtitle {
                            this.child(tr!(
                                "TRACK_DISC_SUBTITLE",
                                num = num,
                                subtitle = subtitle.0.as_str()
                            ))
                        } else {
                            this.child(tr!("TRACK_DISC", num = num))
                        }
                    })
            })
        } else {
            None
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .when_some(disc_header, |this, header| this.child(header))
            .child(row_with_menu)
    }
}
