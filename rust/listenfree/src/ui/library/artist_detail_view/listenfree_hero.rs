//! ListenFree-style `CollectionPage.qml` `artistStickyHeader` rendered in GPUI.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/CollectionPage.qml` (lines 43-49, 175-300)
//! - `music_player_desktop/AppShell.qml` (lines 150-157, 791-805, 1960-2003)
//! - `music_player_desktop/components/ArtistBackdrop.qml` (line 72)
//! - `music_player_desktop/components/CoverArt.qml` (lines 60-76)
//! - `music_player_desktop/components/RoundIconButton.qml` (lines 14-15, 35-64, 123)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 80-86)
//! - `music_player_desktop/shaders/artist-list-mask.frag` (lines 1-14)
//!
//! Explicit boundaries & honest differences:
//! - **Top list fade mask**: the shared opaque artwork field is composited
//!   over the scrolled list with the original smoothstep ramp in artist_backdrop.
//!   Hero controls are painted above that fade; the former hard gradient and
//!   separator are no longer used.
//! - **Artist backdrop, portrait, and signature**: Meliora SQLite has no
//!   artist-visual, portrait, or signature source. `artistArtworkReady` and
//!   `signature_ready` stay `false` without fabricating images; the default
//!   rounded square cover (`y: 70`, `side: min(108, heroHeight - 198)`, `r: 16`,
//!   `heroHeight > 230`, `showShadow: false`) and centered `artistNameFallback`
//!   are rendered over the actual local cover field and scrolling fade mask.
//! - **Artist favorite button**: exact QML slot and motion, connected to the
//!   original local collection snapshot in My Lists; no bulk song-like mutation.
//! - **Wheel forwarding units**: `artistStickyHeader` forwards wheel deltas via
//!   `ev.delta.pixel_delta(window.line_height()).y`, matching
//!   `meliora-ui-core/src/components/scrollbar.rs:660` (rather than Qt's
//!   `angleDelta.y * 0.65`), and stops propagation only when the offset moves
//!   so scrollbar double-scrolling never occurs.
//! - **Preserved Meliora `all_tracks` utilities**: `Add to queue`
//!   (`CIRCLE_PLUS`) and `Shuffle` (`SHUFFLE`) remain available via
//!   [`render_all_tracks_utility_buttons`] inside the scrolling content body so
//!   `artistStickyHeader` keeps exact 3-slot QML geometry without dropping
//!   existing functionality.

use std::{rc::Rc, sync::Arc, time::Instant};

use cntp_i18n::tr;
use gpui::{
    AnyElement, App, BoxShadow, Filter, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ObjectFit, ParentElement, RenderImage, ScrollHandle, ScrollWheelEvent, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, div, hsla, img, point,
    prelude::FluentBuilder, px, rgb, rgba,
};
use meliora_ui_core::glass::{self, Material};
use meliora_library::{local_collection::LocalCollectionKey,types::Track};
use meliora_playback::{
    interface::{PlaybackInterface, replace_queue},
    queue::QueueItemData,
};

use crate::ui::{
    components::{
        icons::{
            CIRCLE_PLUS, CROSS, LISTENFREE_HEART, LISTENFREE_HEART_FILLED, LISTENFREE_MUSIC, LISTENFREE_PAUSE,
            LISTENFREE_PLAY, SHUFFLE, icon,
        },
        input::PlayPause,
        managed_image::{ManagedImageKey, managed_image},
        tooltip::build_tooltip,
    },
    design::ICON_MD,
    library::EscapeBack,
    models::PlaybackInfo,
    theme::Theme,
    util::reduced_motion_enabled,
};

use super::hero_layout::{self, ArtistHeroArtworkSource, ArtistHeroLayout, ArtistPlayButtonAction};

pub(crate) type TrackListingProvider = Rc<dyn Fn(&mut App) -> Vec<QueueItemData> + 'static>;

pub(crate) struct ArtistHeroProps {
    pub(crate) artist_id: i64,
    pub(crate) favorite_host:gpui::Entity<super::super::local_favorites::LocalFavorites>,
    pub(crate) favorite_tracks:Arc<Vec<Track>>,
    pub(crate) favorite_ready:bool,
    pub(crate) display_name: SharedString,
    pub(crate) signature_image: Option<Arc<RenderImage>>,
    pub(crate) cover_source: Option<ArtistHeroArtworkSource>,
    pub(crate) has_available_tracks: bool,
    pub(crate) current_track_in_artist: bool,
    pub(crate) is_playing: bool,
    pub(crate) two_column: bool,
    pub(crate) metrics: ArtistHeroLayout,
    pub(crate) scroll_handle: ScrollHandle,
    pub(crate) queue_provider: TrackListingProvider,
}

struct PlayButtonMotion {
    hovered: bool,
    pressed: bool,
    scale: f32,
    target: f32,
    transition: Option<(Instant, f32)>,
}

impl PlayButtonMotion {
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
            let (next, done) = hero_layout::interpolate_round_button_scale(
                from,
                self.target,
                now.saturating_duration_since(start).as_secs_f32() * 1000.0,
                hero_layout::ROUND_BUTTON_SCALE_DURATION_MS,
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
            hero_layout::ROUND_BUTTON_PRESSED_SCALE
        } else if self.hovered {
            hero_layout::ROUND_BUTTON_HOVER_SCALE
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

fn render_default_cover(
    cover_source: Option<ArtistHeroArtworkSource>,
    m: &ArtistHeroLayout,
    window: &Window,
) -> AnyElement {
    let thumb_pixels = hero_layout::small_artwork_pixels(window.scale_factor());

    div()
        .id("artist-default-cover")
        .absolute()
        .left(px(m.cover_x))
        .top(px(m.cover_y))
        .size(px(m.cover_size))
        .rounded(px(m.cover_radius))
        .bg(rgb(hero_layout::PLACEHOLDER_SURFACE_RGB))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .child(
            icon(LISTENFREE_MUSIC)
                .size(px(m.cover_glyph_size))
                .text_color(rgba(hero_layout::PLACEHOLDER_GLYPH_RGBA)),
        )
        .when_some(cover_source, |this, source| {
            this.when_some(source.album_id, |this, album_id| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size(px(m.cover_size))
                        .child(
                            managed_image(
                                ("artist-hero-album-art", album_id as u64),
                                ManagedImageKey::Album(album_id),
                            )
                            .size(px(m.cover_size))
                            .rounded(px(m.cover_radius))
                            .thumb_max(thumb_pixels)
                            .object_fit(ObjectFit::Cover),
                        ),
                )
            })
            .when_some(source.track_id, |this, track_id| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size(px(m.cover_size))
                        .child(
                            managed_image(
                                ("artist-hero-track-art", track_id as u64),
                                ManagedImageKey::Track(track_id),
                            )
                            .size(px(m.cover_size))
                            .rounded(px(m.cover_radius))
                            .thumb_max(thumb_pixels)
                            .object_fit(ObjectFit::Cover),
                        ),
                )
            })
        })
        .into_any_element()
}

fn render_play_button(
    artist_id: i64,
    m: &ArtistHeroLayout,
    caps: hero_layout::ArtistHeroCapabilities,
    queue_provider: TrackListingProvider,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let action = hero_layout::resolve_play_button_action(caps);
    let enabled = action != ArtistPlayButtonAction::Disabled;
    let show_pause = caps.current_track_in_artist && caps.is_playing;
    let play_icon = if show_pause {
        LISTENFREE_PAUSE
    } else {
        LISTENFREE_PLAY
    };
    let tooltip_text: SharedString = if !enabled {
        tr!("LIKE_UNAVAILABLE").into()
    } else if show_pause {
        tr!("PAUSE").into()
    } else {
        tr!("PLAY").into()
    };

    let motion =
        window.use_keyed_state(("artist-hero-play-motion", artist_id as u64), cx, |_, _| {
            PlayButtonMotion::new()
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

    let visual_diameter = m.play_diameter * scale;
    let visual_inset = (m.play_diameter - visual_diameter) * 0.5;
    let play_shadow = if pressed {
        BoxShadow {
            color: hsla(0.0, 0.0, 0.0, 0.24),
            offset: point(px(0.0), px(1.5)),
            blur_radius: px(5.0),
            spread_radius: px(-1.0),
            inset: false,
        }
    } else if hovered {
        BoxShadow {
            color: hsla(0.0, 0.0, 0.0, 0.34),
            offset: point(px(0.0), px(4.0)),
            blur_radius: px(12.0),
            spread_radius: px(-1.0),
            inset: false,
        }
    } else {
        glass::pill_shadow(true)
    };
    let play_surface = if pressed {
        rgba(0xff_ff_ff_ee)
    } else if hovered {
        rgba(0xf6_fa_f8_e2)
    } else {
        rgba((hero_layout::PLAY_SURFACE_RGB << 8) | 0xff)
    };
    let play_border = if pressed {
        rgba(0xff_ff_ff_f2)
    } else if hovered {
        rgba(0xff_ff_ff_e8)
    } else {
        rgba(0xff_ff_ff_66)
    };
    let hover = motion.clone();
    let down = motion.clone();
    let up = motion.clone();
    let up_out = motion;

    div()
        .id("artist-play-button")
        .absolute()
        .left(px(m.play_x))
        .top(px(m.play_y))
        .size(px(m.play_diameter))
        .rounded_full()
        .tooltip(build_tooltip(tooltip_text))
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
                .on_click(move |_, window, cx| match action {
                    ArtistPlayButtonAction::TogglePlayPause => {
                        window.dispatch_action(Box::new(PlayPause), cx);
                    }
                    ArtistPlayButtonAction::ReplaceQueueAndPlay => {
                        replace_queue(queue_provider(cx), cx);
                    }
                    ArtistPlayButtonAction::Disabled => {}
                })
        })
        .when(!enabled, |this| {
            this.opacity(hero_layout::ROUND_BUTTON_DISABLED_OPACITY)
                .cursor_default()
        })
        .child(
            div()
                .absolute()
                .left(px(visual_inset))
                .top(px(visual_inset))
                .size(px(visual_diameter))
                .rounded_full()
                .when(hovered || pressed, |d| {
                    d.backdrop_filter(vec![Filter::LiquidGlass {
                        blur: px(if pressed { 1.8 } else { 2.4 }),
                        edge: px(if pressed { 7.5 } else { 9.0 }),
                        thickness: px(if pressed { 13.0 } else { 16.0 }),
                        reflection: if pressed { 0.90 } else { 0.95 },
                        light_x: Filter::DEFAULT_GLASS_LIGHT_X,
                    }])
                })
                .bg(play_surface)
                .border_1()
                .border_color(play_border)
                .shadow(vec![play_shadow])
                .flex()
                .items_center()
                .justify_center()
                .child(
                    icon(play_icon)
                        .size(px(m.play_glyph_size * scale))
                        .text_color(rgb(hero_layout::PLAY_GLYPH_RGB)),
                ),
        )
        .into_any_element()
}

fn render_favorite_button(artist_id:i64,m:&ArtistHeroLayout,
    host:gpui::Entity<super::super::local_favorites::LocalFavorites>,tracks:Arc<Vec<Track>>,ready:bool,
    window:&mut Window,cx:&mut App)->AnyElement{
    let key=LocalCollectionKey::Artist(artist_id);
    let saved=host.read(cx).saved(key);
    let enabled=ready&&host.read(cx).can_mutate();
    let language=&cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.language;
    let cn=language.is_empty()||language.starts_with("zh");
    let label:SharedString=match (enabled,saved,cn){
        (false,_,true)=>"暂时无法收藏艺术家",
        (false,_,false)=>"Artist collection is not available yet",
        (_,true,true)=>"取消收藏艺术家",
        (_,true,false)=>"Remove favorite artist",
        (_,false,true)=>"收藏艺术家",
        (_,false,false)=>"Save artist collection",
    }.into();
    let motion=window.use_keyed_state(("artist-favorite-motion",artist_id as u64),cx,|_,_|PlayButtonMotion::new());
    let reduced=reduced_motion_enabled(cx);
    let (scale,hovered,pressed,animating)=motion.update(cx,|s,_|{
        s.retarget(enabled,reduced);
        let animating=s.advance(Instant::now(),reduced);
        (s.scale,s.hovered,s.pressed,animating)
    });
    if animating{window.request_animation_frame();}
    let visual=m.favorite_diameter*scale;
    let inset=(m.favorite_diameter-visual)*0.5;
    let hover=motion.clone();let down=motion.clone();let up=motion.clone();let out=motion;
    div().id("artist-favorite-button").absolute().left(px(m.favorite_x)).top(px(m.favorite_y))
        .size(px(m.favorite_diameter)).rounded_full().tooltip(build_tooltip(label))
        .when(enabled,|d|d.cursor_pointer()
            .on_hover(move|yes,_,cx|{let reduced=reduced_motion_enabled(cx);hover.update(cx,|s,cx|{
                s.hovered=*yes;if !*yes{s.pressed=false;}s.retarget(true,reduced);cx.notify();
            });})
            .on_mouse_down(MouseButton::Left,move|_,_,cx|{let reduced=reduced_motion_enabled(cx);down.update(cx,|s,cx|{
                s.pressed=true;s.retarget(true,reduced);cx.notify();
            });})
            .on_mouse_up(MouseButton::Left,move|_,_,cx|{let reduced=reduced_motion_enabled(cx);up.update(cx,|s,cx|{
                s.pressed=false;s.retarget(true,reduced);cx.notify();
            });})
            .on_mouse_up_out(MouseButton::Left,move|_,_,cx|{let reduced=reduced_motion_enabled(cx);out.update(cx,|s,cx|{
                s.pressed=false;s.retarget(true,reduced);cx.notify();
            });})
            .on_click(move|_,_,cx|{host.update(cx,|host,cx|host.toggle(key,tracks.iter().map(|t|t.id).collect(),cx));}))
        .when(!enabled,|d|d.opacity(hero_layout::ROUND_BUTTON_DISABLED_OPACITY).cursor_default())
        .child({
            let (fav_filters, fav_bg, fav_border, fav_shadow) = if pressed {
                (
                    vec![Filter::LiquidGlass {
                        blur: px(1.8),
                        edge: px(7.0),
                        thickness: px(12.0),
                        reflection: 0.88,
                        light_x: Filter::DEFAULT_GLASS_LIGHT_X,
                    }],
                    rgba(if saved { 0xff_ff_ff_4c } else { 0xff_ff_ff_32 }),
                    rgba(0xff_ff_ff_7a),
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
                    rgba(if saved { 0xff_ff_ff_44 } else { 0xff_ff_ff_22 }),
                    rgba(0xff_ff_ff_68),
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
                    rgba(if saved { 0xff_ff_ff_3c } else { 0x1c_24_2e_48 }),
                    if saved {
                        rgba(0xff_ff_ff_66)
                    } else {
                        glass::rim_border(true)
                    },
                    glass::pill_shadow(true),
                )
            };
            div()
                .absolute()
                .left(px(inset))
                .top(px(inset))
                .size(px(visual))
                .rounded_full()
                .backdrop_filter(fav_filters)
                .shadow(vec![fav_shadow])
                .bg(fav_bg)
                .border_1()
                .border_color(fav_border)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    icon(if saved {
                        LISTENFREE_HEART_FILLED
                    } else {
                        LISTENFREE_HEART
                    })
                    .size(px(m.favorite_glyph_size * scale))
                    .text_color(rgb(hero_layout::FAVORITE_GLYPH_RGB)),
                )
        })
        .into_any_element()
}

/// Preserved light-on-dark close button for `two_column` split mode over the
/// `#253a35` hero surface (keeps exact `artist_detail_close` element ID and
/// `EscapeBack` action without losing contrast in Meliora's light theme).
fn render_two_column_close_button(_theme: &Theme) -> AnyElement {
    div()
        .id("artist_detail_close")
        .absolute()
        .top(px(12.0))
        .right(px(18.0))
        .size(px(28.0))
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
        .on_click(|_, window, cx| {
            window.dispatch_action(Box::new(EscapeBack), cx);
        })
        .child(
            icon(CROSS)
                .size(ICON_MD)
                .text_color(rgb(hero_layout::FAVORITE_GLYPH_RGB)),
        )
        .into_any_element()
}

/// Circular Liquid Glass utility button matching `#artist-favorite-button`
/// (same diameter, frosted dark glass pill, specular rim, and tactile droplet
/// lens hover/press feedback).
fn render_artist_glass_circle_button(
    id: &'static str,
    icon_path: &'static str,
    tooltip: impl Into<SharedString>,
    enabled: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let diameter = hero_layout::FAVORITE_BUTTON_DIAMETER;
    let glyph_size = crate::ui::library::playlist_view::layout::round_button_glyph_size(diameter);
    div()
        .id(id)
        .size(px(diameter))
        .rounded_full()
        .flex_shrink_0()
        .backdrop_filter(Material::GlassPill.filters())
        .shadow(vec![glass::pill_shadow(true)])
        .bg(rgba(0x1c_24_2e_48))
        .border_1()
        .border_color(glass::rim_border(true))
        .flex()
        .items_center()
        .justify_center()
        .tooltip(build_tooltip(tooltip))
        .when(enabled, |this| {
            this.cursor_pointer()
                .hover(|style| {
                    glass::droplet_hover(style, true)
                        .bg(rgba(0xff_ff_ff_22))
                        .border_color(rgba(0xff_ff_ff_68))
                })
                .active(|style| {
                    glass::droplet_active(style, true)
                        .bg(rgba(0xff_ff_ff_32))
                        .border_color(rgba(0xff_ff_ff_7a))
                })
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(on_click)
        })
        .when(!enabled, |this| {
            this.opacity(hero_layout::ROUND_BUTTON_DISABLED_OPACITY)
                .cursor_default()
        })
        .child(
            icon(icon_path)
                .size(px(glyph_size))
                .text_color(rgb(hero_layout::FAVORITE_GLYPH_RGB)),
        )
        .into_any_element()
}

/// Preserves existing Meliora `all_tracks` Add-to-queue and Shuffle controls in
/// the scrolling body styled identically to `#artist-favorite-button`.
pub(crate) fn render_all_tracks_utility_buttons(
    has_available_tracks: bool,
    queue_provider: TrackListingProvider,
) -> AnyElement {
    let add_provider = queue_provider.clone();
    let shuffle_provider = queue_provider;

    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(hero_layout::RIGHT_ACTIONS_GAP))
        .child(render_artist_glass_circle_button(
            "artist-all-queue-button",
            CIRCLE_PLUS,
            tr!("ADD_TO_QUEUE"),
            has_available_tracks,
            move |_, _, cx| {
                let queue_items = add_provider(cx);
                cx.global::<PlaybackInterface>().queue_list(queue_items);
            },
        ))
        .child(render_artist_glass_circle_button(
            "artist-all-shuffle-button",
            SHUFFLE,
            tr!("SHUFFLE"),
            has_available_tracks,
            move |_, _, cx| {
                if cx.has_global::<PlaybackInfo>()
                    && !(*cx.global::<PlaybackInfo>().shuffling.read(cx))
                {
                    cx.global::<PlaybackInterface>().toggle_shuffle();
                }
                replace_queue(shuffle_provider(cx), cx);
            },
        ))
        .into_any_element()
}

pub(crate) fn render_artist_sticky_hero(
    props: ArtistHeroProps,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let m = props.metrics;
    let caps = hero_layout::resolve_artist_hero_capabilities(
        props.has_available_tracks,
        props.current_track_in_artist,
        props.is_playing,
    );
    let wheel_scroll_handle = props.scroll_handle;

    div()
        .id("artist-sticky-header")
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(m.hero_height))
        .overflow_hidden()
        .occlude()
        // The page's actual artwork field and list alpha mask remain
        // visible through the sticky hero. No independent gradient seam.
        .on_scroll_wheel(move |ev: &ScrollWheelEvent, window, cx| {
            let max_scroll: f32 = wheel_scroll_handle.max_offset().y.max(px(0.0)).into();
            let current = wheel_scroll_handle.offset();
            let dy: f32 = ev.delta.pixel_delta(window.line_height()).y.into();
            let current_y: f32 = current.y.into();
            let next_y = hero_layout::apply_hero_wheel_delta(current_y, dy, max_scroll);
            if (next_y - current_y).abs() > hero_layout::WHEEL_EPSILON_PX {
                wheel_scroll_handle.set_offset(point(current.x, px(next_y)));
                window.prevent_default();
                cx.stop_propagation();
                window.refresh();
            }
        })
        .when(m.cover_visible, |this| {
            this.child(render_default_cover(props.cover_source, &m, window))
        })
        .when(props.two_column, |this| {
            this.child(render_two_column_close_button(theme))
        })
        .child(render_play_button(
            props.artist_id,
            &m,
            caps,
            props.queue_provider,
            window,
            cx,
        ))
        .when(m.title_width > 0.0, |this| {
            let sig_img = if m.signature_visible {
                props.signature_image
            } else {
                None
            };
            this.child(
                div()
                    .id("artist-name-fallback")
                    .absolute()
                    .left(px(m.title_x))
                    .top(px(m.title_y))
                    .w(px(m.title_width))
                    .h(px(m.title_height))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .map(|slot| {
                        if let Some(signature) = sig_img {
                            slot.child(
                                img(signature)
                                    .id("artist-signature")
                                    .w(px(m.signature_width))
                                    .h(px(m.signature_height))
                                    .object_fit(ObjectFit::Contain),
                            )
                        } else {
                            slot.child(
                                div()
                                    .w_full()
                                    .text_center()
                                    .text_size(px(m.title_font_size))
                                    .line_height(px(m.title_line_height))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(hero_layout::TITLE_COLOR_RGB))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(props.display_name),
                            )
                        }
                    }),
            )
        })
        .child(render_favorite_button(props.artist_id,&m,props.favorite_host,props.favorite_tracks,
            props.favorite_ready,window,cx))

        .into_any_element()
}
