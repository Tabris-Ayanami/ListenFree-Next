//! ListenFree-style `CollectionPage.qml` `albumSections` and `TrackCell`
//! (`SongRow.qml` with `lightText: true`) rendered directly in GPUI for
//! `ArtistDetailView`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/CollectionPage.qml` (lines 116-133, 190-247)
//! - `music_player_desktop/components/SongRow.qml` (lines 31-149)
//! - `music_player_desktop/components/CoverArt.qml` (lines 60-76)
//! - `music_player_desktop/components/ArtistBackdrop.qml` (line 72)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 88)
//!
//! Explicit boundaries & honest differences:
//! - **Static backdrop & surface**: Meliora does not yet expose the shared
//!   blurred `ArtistBackdrop.qml` or `shaders/artist-list-mask.frag` shader
//!   mask. This view paints `ArtistBackdrop.qml:72` `#253a35` behind the exact
//!   `#22ffffff` / `r: 24` section surfaces so `lightText: true` rows match
//!   ListenFree contrast cleanly without fabricating fake glass/shader effects.
//! - **Download row action**: stays in exact `SongRow.qml:117-119` order
//!   (`download -> favorite -> playNext`), honestly disabled (`opacity: 0.3`)
//!   with truthful tooltips.
//! - **Preserved Meliora album/track actions**: clicking an album section
//!   header opens `ViewSwitchMessage::Release(album_id, None)` and right-click
//!   opens `AlbumContextMenu` (Play, Play Next, Shuffle, Add to Queue, Add to
//!   Playlist, Rescan, Show in File Manager). Track cells preserve drag-to-queue,
//!   middle-click Play Next, single-click select / double-click play, Enter play,
//!   live `toggle_like`, and `TrackContextMenu` (including Go to Album).

use std::{rc::Rc, sync::Arc};

use cntp_i18n::{tr, trn};
use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, Entity, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, MouseButton, ObjectFit, ParentElement, Render, Rgba,
    SharedString, StatefulInteractiveElement, Styled, StyledImage, TextAlign, Window, div, img,
    prelude::FluentBuilder, px, rgb, rgba,
};
use meliora_library::types::{Album, Track};
use meliora_ui_core::selection::{
    TrackSelectionState, is_primary_modifier, should_activate_double_click,
};

use crate::ui::{
    availability::is_online_path,
    components::{
        context::context,
        drag_drop::{DragPreview, TrackDragData},
        icons::{
            LISTENFREE_HEART, LISTENFREE_HEART_FILLED, LISTENFREE_MUSIC, LISTENFREE_PLAY, icon,
        },
        managed_image::{ManagedImageKey, managed_image},
        table::table_data::elevated_menu_element,
        tooltip::build_tooltip,
    },
    library::{
        NavigationHistory, ViewSwitchMessage,
        context_menus::{
            AlbumContextMenuContext, TrackContextMenuContext,
            album::AlbumContextMenu,
            batch::{BatchContextMenu, BatchContextMenuData},
            play_from_track_listing, play_track_next, track::TrackContextMenu,
        },
    },
    models::{
        HasLikedState, PlaybackInfo, is_song_liked, is_track_available_snapshot,
        subscribe_liked_updates, toggle_like,
    },
    util::format_duration,
};

use super::album_sections::{
    self as layout, SectionBox, SectionKey, SectionsLayout, SongCellMetrics,
};

/// Original `ListenFree-desktop@09e69cfe` SVGs bundled under `assets/icons/`
/// (see `ATTRIBUTION-ListenFree.md`).
const LISTENFREE_DOWNLOAD: &str = "!bundled:icons/listenfree-download.svg";
const LISTENFREE_PLAY_NEXT: &str = "!bundled:icons/listenfree-playNext.svg";

/// Resolved album section metadata held in memory by `ArtistDetailView` so
/// rendering and context menus never issue UI-thread DB queries.
#[derive(Clone)]
pub(crate) struct ArtistAlbumGroup {
    pub(crate) key: SectionKey,
    /// Trimmed non-empty album title when known; `None` displays `UNKNOWN_ALBUM`.
    pub(crate) title: Option<SharedString>,
    /// Loaded `Album` row for `AlbumContextMenu` (absent for unknown/deleted albums).
    pub(crate) album: Option<Arc<Album>>,
    /// First track in the section used for fallback cover art.
    pub(crate) cover_track_id: Option<i64>,
    /// Indices into `ArtistDetailView::deduped_tracks`.
    pub(crate) deduped_indices: Vec<usize>,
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

fn cover_image_layer(
    id: (&'static str, u64),
    key: ManagedImageKey,
    uri: SharedString,
    size: f32,
    radius: f32,
    thumb_pixels: u32,
) -> AnyElement {
    if thumb_pixels <= 70 {
        img(uri)
            .absolute()
            .inset_0()
            .size(px(size))
            .rounded(px(radius))
            .object_fit(ObjectFit::Cover)
            .into_any_element()
    } else {
        // Existing decoder switches from the 70px stored thumb to original bytes
        // above 72; request at least 73px so high-DPI covers are never upscaled.
        managed_image(id, key)
            .thumb_max(thumb_pixels.max(73))
            .absolute()
            .inset_0()
            .size(px(size))
            .rounded(px(radius))
            .object_fit(ObjectFit::Cover)
            .into_any_element()
    }
}

#[allow(clippy::too_many_arguments)]
fn cell_action_button(
    id: (&'static str, u64),
    slot_width: f32,
    icon_path: &'static str,
    glyph_color: Rgba,
    enabled: bool,
    tooltip_text: SharedString,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let btn = div()
        .id(id)
        .size(px(layout::SONG_ACTION_BUTTON_SIZE))
        .rounded(px(layout::SONG_ACTION_BUTTON_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .tooltip(build_tooltip(tooltip_text))
        .when(enabled, |this| {
            this.cursor_pointer()
                .hover(|s| s.bg(rgba(layout::SONG_ACTION_HOVER_RGBA)))
                .active(|s| s.bg(rgba(layout::SONG_ACTION_PRESSED_RGBA)))
                .on_click(on_click)
        })
        .when(!enabled, |this| {
            this.opacity(layout::SONG_ACTION_DISABLED_OPACITY)
                .cursor_default()
        })
        .child(
            icon(icon_path)
                .size(px(layout::SONG_ACTION_ICON_SIZE))
                .text_color(glyph_color),
        );

    div()
        .w(px(slot_width))
        .h(px(layout::SONG_ACTIONS_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .child(btn)
        .into_any_element()
}

/// Renders one album section's `#22ffffff` (`r: 24`) card surface positioned
/// absolutely inside the shared `ScrollHandle` canvas.
pub(crate) fn render_section_surface(
    section_index: usize,
    section: &SectionBox,
    sections_layout: &SectionsLayout,
) -> AnyElement {
    div()
        .id(("artist-album-surface", section_index as u64))
        .absolute()
        .left(px(sections_layout.surface_x))
        .top(px(section.y))
        .w(px(sections_layout.surface_width))
        .h(px(section.height))
        .rounded(px(layout::SECTION_SURFACE_RADIUS))
        .bg(rgba(layout::SECTION_SURFACE_BG_RGBA))
        .into_any_element()
}

/// Renders the `CollectionPage.qml:229-236` section header (`58×58` `Small`
/// cover, `21px DemiBold` title, `12px` track count), wiring click-to-open and
/// `AlbumContextMenu` when the section represents a real SQLite album.
pub(crate) fn render_section_header(
    section_index: usize,
    group: &ArtistAlbumGroup,
    section: &SectionBox,
    sections_layout: &SectionsLayout,
    nav_model: Entity<NavigationHistory>,
    window: &Window,
) -> AnyElement {
    let cover_pixels = layout::small_artwork_pixels(window.scale_factor());
    let title_text: SharedString = group
        .title
        .clone()
        .unwrap_or_else(|| tr!("UNKNOWN_ALBUM").into());
    let count_text: SharedString = trn!(
        "LF_ARTIST_SECTION_TRACK_COUNT",
        "{{count}} track",
        "{{count}} tracks",
        count = section.track_count as i64
    )
    .into();
    let album_id = match group.key {
        SectionKey::Album(id) => Some(id),
        SectionKey::UnknownAlbum => None,
    };

    let cover = div()
        .relative()
        .flex_shrink_0()
        .size(px(layout::SECTION_COVER_SIZE))
        .rounded(px(layout::SECTION_COVER_RADIUS))
        .overflow_hidden()
        .bg(rgb(layout::PLACEHOLDER_SURFACE_RGB))
        .flex()
        .items_center()
        .justify_center()
        .child(
            icon(LISTENFREE_MUSIC)
                .size(px(layout::placeholder_glyph_size(
                    layout::SECTION_COVER_SIZE,
                )))
                .text_color(rgba(layout::PLACEHOLDER_GLYPH_RGBA)),
        )
        .when_some(group.cover_track_id, |this, track_id| {
            this.child(
                managed_image(
                    ("artist-section-track-art", track_id as u64),
                    ManagedImageKey::Track(track_id),
                )
                .thumb_max(cover_pixels.max(73))
                .absolute()
                .inset_0()
                .size(px(layout::SECTION_COVER_SIZE))
                .rounded(px(layout::SECTION_COVER_RADIUS))
                .object_fit(ObjectFit::Cover),
            )
        })
        .when_some(album_id, |this, id| {
            this.child(
                managed_image(
                    ("artist-section-album-art", id as u64),
                    ManagedImageKey::Album(id),
                )
                .thumb_max(cover_pixels.max(73))
                .absolute()
                .inset_0()
                .size(px(layout::SECTION_COVER_SIZE))
                .rounded(px(layout::SECTION_COVER_RADIUS))
                .object_fit(ObjectFit::Cover),
            )
        });

    let header_inner = div()
        .id(("artist-album-header", section_index as u64))
        .w_full()
        .h(px(layout::SECTION_COVER_SIZE))
        .rounded(px(layout::SECTION_HEADER_HOVER_RADIUS))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(layout::SECTION_HEADER_GAP))
        .overflow_hidden()
        .when_some(album_id, |this, id| {
            this.cursor_pointer()
                .hover(|s| s.bg(rgba(layout::SECTION_HEADER_HOVER_BG_RGBA)))
                .tooltip(build_tooltip(tr!("GO_TO_ALBUM")))
                .on_click(move |_, _, cx| {
                    nav_model.update(cx, |_, cx| {
                        cx.emit(ViewSwitchMessage::Release(id, None));
                    });
                })
        })
        .child(cover)
        .child(
            div()
                .w(px(sections_layout.header_text_width))
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(layout::SECTION_HEADER_TEXT_GAP))
                .overflow_hidden()
                .child(
                    div()
                        .w_full()
                        .text_size(px(layout::SECTION_TITLE_FONT_SIZE))
                        .line_height(px(layout::SECTION_TITLE_LINE_HEIGHT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(layout::SECTION_TITLE_COLOR_RGB))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(title_text),
                )
                .child(
                    div()
                        .w_full()
                        .text_size(px(layout::SECTION_COUNT_FONT_SIZE))
                        .line_height(px(layout::SECTION_COUNT_LINE_HEIGHT))
                        .text_color(rgb(layout::SECTION_COUNT_COLOR_RGB))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(count_text),
                ),
        );

    if let (Some(id), Some(album)) = (album_id, group.album.clone()) {
        div()
            .absolute()
            .left(px(sections_layout.body_x))
            .top(px(section.header_y))
            .w(px(sections_layout.body_width))
            .h(px(layout::SECTION_COVER_SIZE))
            .child(
                context(("artist-album-context", id as u64))
                    .with(header_inner)
                    .menu_on_open(move |_, cx| {
                        elevated_menu_element(
                            cx,
                            AlbumContextMenu::new(
                                Rc::new((*album).clone()),
                                AlbumContextMenuContext {
                                    show_go_to_artist: false,
                                },
                            ),
                        )
                    }),
            )
            .into_any_element()
    } else {
        div()
            .absolute()
            .left(px(sections_layout.body_x))
            .top(px(section.header_y))
            .w(px(sections_layout.body_width))
            .h(px(layout::SECTION_COVER_SIZE))
            .child(header_inner)
            .into_any_element()
    }
}

/// Virtualized `SongRow.qml` (`lightText: true`) cell rendered inside an album
/// section grid. Precomputes strings, thumbnail URIs, and drag payload once.
pub(crate) struct ArtistTrackCell {
    track: Rc<Track>,
    ordinal_text: SharedString,
    title_text: SharedString,
    subtitle_normal: SharedString,
    subtitle_compact: SharedString,
    album_display: SharedString,
    duration_text: SharedString,
    album_cover_uri: Option<SharedString>,
    track_cover_uri: SharedString,
    drag_data: TrackDragData,
    queue_tracks: Arc<Vec<Track>>,
    visual_tracks: Arc<Vec<Track>>,
    is_local: bool,
    is_available: bool,
    is_liked: Option<i64>,
    is_current: bool,
    is_selected: bool,
    is_hovered: bool,
    list_focused_flag: bool,
    selection: Entity<TrackSelectionState<i64>>,
    list_focus_handle: FocusHandle,
    cell_layout: Entity<SongCellMetrics>,
}

impl HasLikedState for ArtistTrackCell {
    fn is_liked(&self) -> Option<i64> {
        self.is_liked
    }

    fn set_liked(&mut self, item_id: Option<i64>) {
        self.is_liked = item_id;
    }
}

impl ArtistTrackCell {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        cx: &mut App,
        track: Track,
        local_index: usize,
        album_title: Option<&SharedString>,
        queue_tracks: Arc<Vec<Track>>,
        visual_tracks: Arc<Vec<Track>>,
        selection: Entity<TrackSelectionState<i64>>,
        list_focused: Entity<bool>,
        list_focus_handle: FocusHandle,
        cell_layout: Entity<SongCellMetrics>,
    ) -> Entity<Self> {
        let track_id = track.id;
        let album_id = track.album_id;
        let ordinal_text: SharedString = (local_index + 1).to_string().into();
        let title_text: SharedString = if track.title.0.trim().is_empty() {
            tr!("UNKNOWN_TRACK").into()
        } else {
            track.title.0.clone()
        };
        let artist: SharedString = track
            .artist_names
            .as_ref()
            .filter(|name| !name.0.trim().is_empty())
            .map(|name| name.0.clone())
            .unwrap_or_else(|| tr!("UNKNOWN_ARTIST").into());
        let album_for_subtitle = album_title.map(|s| s.as_ref());
        let subtitle_normal: SharedString =
            layout::format_song_subtitle(artist.as_ref(), album_for_subtitle, false).into();
        let subtitle_compact: SharedString =
            layout::format_song_subtitle(artist.as_ref(), album_for_subtitle, true).into();
        let album_display: SharedString = album_title
            .cloned()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| tr!("UNKNOWN_ALBUM").into());
        let duration_text: SharedString = format_duration(track.duration, false).into();
        let album_cover_uri =
            album_id.map(|id| SharedString::from(format!("!db://album/{id}/thumb")));
        let track_cover_uri = SharedString::from(format!("!db://track/{track_id}/thumb"));
        let drag_data = TrackDragData::from_track(
            track_id,
            album_id,
            track.location.clone(),
            track.title.0.clone(),
        );
        let is_local = !is_online_path(&track.location);
        let is_available = track_id > 0 && is_track_available_snapshot(cx, &track);
        let is_liked = if track_id > 0 {
            is_song_liked(cx, track_id)
        } else {
            None
        };
        let is_current = cx.has_global::<PlaybackInfo>()
            && cx
                .global::<PlaybackInfo>()
                .current_track
                .read(cx)
                .as_ref()
                .is_some_and(|cur| *cur == track.location);
        let is_selected = selection.read(cx).contains(&track_id);
        let list_focused_flag = *list_focused.read(cx);

        cx.new(|cx| {
            if track_id > 0 {
                subscribe_liked_updates(cx, move |_| Some(track_id));
            }
            if cx.has_global::<PlaybackInfo>() {
                let current_track = cx.global::<PlaybackInfo>().current_track.clone();
                cx.observe(&current_track, |this: &mut Self, model, cx| {
                    let now_current = model
                        .read(cx)
                        .as_ref()
                        .is_some_and(|cur| *cur == this.track.location);
                    if now_current != this.is_current {
                        this.is_current = now_current;
                        cx.notify();
                    }
                })
                .detach();
            }
            cx.observe(&cell_layout, |_, _, cx| cx.notify()).detach();
            cx.observe(&selection, |this: &mut Self, model, cx| {
                let now_selected = model.read(cx).contains(&this.track.id);
                if now_selected != this.is_selected {
                    this.is_selected = now_selected;
                    cx.notify();
                }
            })
            .detach();
            cx.observe(&list_focused, |this: &mut Self, model, cx| {
                let now_focused = *model.read(cx);
                if now_focused != this.list_focused_flag {
                    this.list_focused_flag = now_focused;
                    if this.is_selected {
                        cx.notify();
                    }
                }
            })
            .detach();

            Self {
                track: Rc::new(track),
                ordinal_text,
                title_text,
                subtitle_normal,
                subtitle_compact,
                album_display,
                duration_text,
                album_cover_uri,
                track_cover_uri,
                drag_data,
                queue_tracks,
                visual_tracks,
                is_local,
                is_available,
                is_liked,
                is_current,
                is_selected,
                is_hovered: false,
                list_focused_flag,
                selection,
                list_focus_handle,
                cell_layout,
            }
        })
    }
}

impl Render for ArtistTrackCell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::TrackRow);
        let m = *self.cell_layout.read(cx);
        let track_id = self.track.id;
        let is_available = self.is_available;
        let is_liked = self.is_liked.is_some();
        // QML reserves the geometry but only shows the actions on hover.
        let show_actions = self.is_hovered;

        let primary_color = rgb(layout::SONG_ROW_PRIMARY_TEXT_RGB);
        let secondary_color = rgb(layout::SONG_ROW_SECONDARY_TEXT_RGB);
        let muted_color = rgb(layout::SONG_ROW_MUTED_TEXT_RGB);
        let number_color = if self.is_current {
            rgb(layout::SONG_ROW_CURRENT_ACCENT_RGB)
        } else {
            muted_color
        };

        let row_bg = if self.is_current {
            Some(rgba(layout::SONG_ROW_CURRENT_BG_RGBA))
        } else if self.is_selected {
            Some(rgba(layout::SONG_ROW_SELECTED_BG_RGBA))
        } else if self.is_hovered {
            Some(rgba(layout::SONG_ROW_HOVER_BG_RGBA))
        } else {
            None
        };
        let border_color = if self.is_selected && self.list_focused_flag {
            rgba(0xFF_FF_FF_66)
        } else if self.is_selected {
            rgba(layout::SONG_ROW_SELECTED_BORDER_RGBA)
        } else {
            rgba(0x00_00_00_00)
        };

        let subtitle = if m.compact {
            self.subtitle_compact.clone()
        } else {
            self.subtitle_normal.clone()
        };
        let download_tip: SharedString = if self.is_local {
            tr!("LOCAL_DOWNLOAD_UNAVAILABLE").into()
        } else {
            tr!("PLAYLIST_HEADER_DOWNLOAD_UNAVAILABLE").into()
        };
        let like_tip: SharedString = if is_liked {
            tr!("UNLIKE").into()
        } else {
            tr!("LIKE").into()
        };

        let thumb_pixels = layout::thumbnail_artwork_pixels(window.scale_factor());
        let has_album_cover = self.album_cover_uri.is_some() && self.track.album_id.is_some();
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
                            .size(px(layout::placeholder_glyph_size(m.cover_size)))
                            .text_color(rgba(layout::PLACEHOLDER_GLYPH_RGBA)),
                    )
                    .when_some(
                        self.album_cover_uri.clone().zip(self.track.album_id),
                        |this, (uri, album_id)| {
                            this.child(cover_image_layer(
                                ("artist-row-album-art", track_id as u64),
                                ManagedImageKey::Album(album_id),
                                uri,
                                m.cover_size,
                                m.cover_radius,
                                thumb_pixels,
                            ))
                        },
                    )
                    .when(
                        layout::should_stack_track_cover(has_album_cover, thumb_pixels),
                        |this| {
                            this.child(cover_image_layer(
                                ("artist-row-track-art", track_id as u64),
                                ManagedImageKey::Track(track_id),
                                self.track_cover_uri.clone(),
                                m.cover_size,
                                m.cover_radius,
                                thumb_pixels,
                            ))
                        },
                    ),
            );

        let number_or_play = if self.is_hovered {
            let selection = self.selection.clone();
            let focus_handle = self.list_focus_handle.clone();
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
                        .id(("artist-song-play", track_id as u64))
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
                            this.opacity(layout::SONG_PLAY_DISABLED_OPACITY)
                                .cursor_default()
                        })
                        .child(
                            icon(LISTENFREE_PLAY)
                                .size(px(layout::SONG_PLAY_ICON_SIZE))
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
        let can_favorite = track_id > 0 && is_available;
        let actions_slot = div()
            .absolute()
            .left(px(m.actions_x))
            .top_0()
            .bottom_0()
            .w(px(m.actions_width))
            .flex()
            .items_center()
            .when(show_actions, |this| {
                // Exact SongRow.qml:117-119 action order: download -> favorite -> playNext.
                this.child(cell_action_button(
                    ("artist-song-download", track_id as u64),
                    m.action_slot_width,
                    LISTENFREE_DOWNLOAD,
                    secondary_color,
                    false,
                    download_tip,
                    |_, _, cx| {
                        cx.stop_propagation();
                    },
                ))
                .child(cell_action_button(
                    ("artist-song-favorite", track_id as u64),
                    m.action_slot_width,
                    if is_liked {
                        LISTENFREE_HEART_FILLED
                    } else {
                        LISTENFREE_HEART
                    },
                    if is_liked {
                        rgb(layout::SONG_ROW_CURRENT_ACCENT_RGB)
                    } else {
                        secondary_color
                    },
                    can_favorite,
                    like_tip,
                    cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        if can_favorite {
                            toggle_like(track_id, cx.entity(), cx);
                        }
                    }),
                ))
                .child(cell_action_button(
                    ("artist-song-next", track_id as u64),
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
        let focus_handle = self.list_focus_handle.clone();
        let focus_for_rclick = self.list_focus_handle.clone();
        let track_for_click = self.track.clone();
        let track_for_aux = self.track.clone();
        let queue_for_click = self.queue_tracks.clone();
        let visual_for_click = self.visual_tracks.clone();
        let drag_title = self.drag_data.display_name.clone();

        let row_inner = div()
            .id(("artist-track-cell", track_id as u64))
            .relative()
            .w_full()
            .h(px(m.row_height))
            .rounded(px(m.row_radius))
            .border_1()
            .border_color(border_color)
            .overflow_x_hidden()
            .when_some(row_bg, |this, bg| this.bg(bg))
            .when(!is_available, |this| {
                this.opacity(layout::SONG_ROW_UNAVAILABLE_OPACITY)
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
                let ordered: Vec<i64> = visual_for_click.iter().map(|t| t.id).collect();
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
                    .gap(px(layout::SONG_TITLE_SUBTITLE_GAP))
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
                            .child(self.title_text.clone()),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_size(px(m.subtitle_font_size))
                            .text_color(secondary_color)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(subtitle),
                    ),
            )
            .child(actions_slot)
            .when(m.show_album_column, |this| {
                this.child(
                    div()
                        .absolute()
                        .left(px(m.album_x))
                        .top_0()
                        .bottom_0()
                        .w(px(m.album_width))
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
                                .child(self.album_display.clone()),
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
        let visual_for_menu = self.visual_tracks.clone();
        context(("artist-song-context", track_id as u64))
            .with(row_inner)
            .menu_on_open(move |_, cx| {
                let selected_tracks: Option<Vec<Track>> = {
                    let sel = selection_for_menu.read(cx);
                    if sel.len() > 1 && sel.contains(&track_id) {
                        Some(
                            visual_for_menu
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
                    show_go_to_album: true,
                    show_go_to_artist: false,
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
            })
    }
}
