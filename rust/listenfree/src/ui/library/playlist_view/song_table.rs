//! ListenFree-style `CollectionPage.qml` song table header and virtualized row
//! component rendered directly in GPUI for `PlaylistView`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/CollectionPage.qml` (lines 102-113)
//! - `music_player_desktop/components/SongTable.qml` (lines 63-95, 147-189)
//! - `music_player_desktop/components/SongRow.qml` (lines 31-149)
//! - `music_player_desktop/components/CoverArt.qml` (lines 60-76, 100-103)
//! - `music_player_desktop/components/IconGlyph.qml`
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 61-64, 88, 104-107)
//!
//! Explicit engineering choices & honest differences:
//! - **Row thumbnails (`!db://.../thumb`)**: `ManagedImage`'s global
//!   `RENDER_CACHE_MAX` is 16 active tiles across the whole app. Using
//!   `img("!db://.../thumb")` leverages the view's 100-entry `meliora_cache` and
//!   `db::thumb_cache` without thrashing `RENDER_CACHE`. Known trade-off: the
//!   scanner's stored 70px BMP is used only when it meets the QML Thumbnail
//!   tier. Higher DPR uses the existing bounded full-art ManagedImage path.
//! - **Cover fallback layering**: missing DB covers resolve to a 1×1 transparent
//!   PNG, so stacking `placeholder -> playlist fallback -> album -> track`
//!   reproduces `CoverArt.qml`'s `fallbackArtwork` behavior with zero blocking
//!   DB queries in the row render path.
//! - **State colors**: text roles follow `AppTheme.canvasText`/`canvasSecondary`;
//!   dark row states and accent use original AppTheme values. Keep the existing
//!   keyboard focus outline, and light row state contrast on the current white
//!   Meliora canvas (original light canvas itself has not yet been migrated).
//! - **Column header album alignment**: matches `SongTable.qml:178` (`columnX(1)`)
//!   literally while row album text keeps `SongRow.qml:123`'s `+8px` / `-16px`
//!   inset inside the same column band.
//! - **Local/playlist download**: disabled (`opacity: 0.3`) with truthful
//!   tooltip; no fake download success is emitted.
//! - **Keyboard-accessible hover actions**: shown when `hovered || selected`,
//!   matching Local Songs (`table_item.rs:346`).

use std::{rc::Rc, sync::Arc};

use cntp_i18n::tr;
use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, Div, Entity, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, MouseButton, ObjectFit, ParentElement, Render, Rgba,
    SharedString, StatefulInteractiveElement, Styled, StyledImage, TextAlign, Window, div, img,
    prelude::FluentBuilder, px, rgb, rgba,
};
use meliora_library::{
    db::PlaylistTrackSortMethod,
    mixed_playlist::MixedPlaylistRow,
    types::Track,
};
use meliora_ui_core::selection::{
    TrackSelectionState, is_primary_modifier, should_activate_double_click,
};

use crate::ui::{
    availability::{is_online_path, is_track_available},
    components::{
        context::context,
        drag_drop::{
            DragDropItemState, DragDropListManager, DragPreview, DropIndicator, TrackDragData,
        },
        icons::{
            LISTENFREE_HEART, LISTENFREE_HEART_FILLED, LISTENFREE_MUSIC, LISTENFREE_PLAY, icon,
        },
        managed_image::{ManagedImageKey, managed_image},
        table::table_data::elevated_menu_element,
        tooltip::build_tooltip,
    },
    library::context_menus::{
        PlaylistMenuInfo, TrackContextMenuContext,
        batch::{BatchContextMenu, BatchContextMenuData},
        play_track_next,
        track::TrackContextMenu,
    },
    models::{
        HasLikedState, PlaybackInfo, is_song_liked, is_track_available_snapshot,
        subscribe_liked_updates, toggle_like,
    },
    theme::Theme,
    util::format_duration,
};

use super::layout::PlaylistCoverSource;
use super::song_table_layout::{
    self as layout, SongSortDirection, SongTableColumn, SongTableLayout,
};

/// Original `ListenFree-desktop@09e69cfe` icons bundled under `assets/icons/`
/// (see `ATTRIBUTION-ListenFree.md`), referenced locally to avoid editing
/// shared `crates/meliora-ui-core/src/components/icons.rs`.
const LISTENFREE_DOWNLOAD: &str = "!bundled:icons/listenfree-download.svg";
const LISTENFREE_PLAY_NEXT: &str = "!bundled:icons/listenfree-playNext.svg";

fn is_dark_theme(theme: &Theme) -> bool {
    let bg = theme.background_primary;
    if bg.alpha == 0.0 {
        // Original canvas text is white on dark backgrounds and dark on light.
        let text = theme.text;
        return 0.2126 * text.red + 0.7152 * text.green + 0.0722 * text.blue > 0.5;
    }
    0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
}

/// Maps existing `PlaylistTrackSortMethod` to the 3-column QML header indicator.
/// `Custom`, `Artist*`, and `RecentlyAdded*` remain available via the preserved
/// header dropdown and show no column arrow on the 3 QML columns.
pub(crate) fn sort_method_to_table_state(
    method: PlaylistTrackSortMethod,
) -> (Option<SongTableColumn>, SongSortDirection) {
    match method {
        PlaylistTrackSortMethod::TitleAsc => {
            (Some(SongTableColumn::Title), SongSortDirection::Ascending)
        }
        PlaylistTrackSortMethod::TitleDesc => {
            (Some(SongTableColumn::Title), SongSortDirection::Descending)
        }
        PlaylistTrackSortMethod::AlbumAsc => {
            (Some(SongTableColumn::Album), SongSortDirection::Ascending)
        }
        PlaylistTrackSortMethod::AlbumDesc => {
            (Some(SongTableColumn::Album), SongSortDirection::Descending)
        }
        PlaylistTrackSortMethod::DurationAsc => (
            Some(SongTableColumn::Duration),
            SongSortDirection::Ascending,
        ),
        PlaylistTrackSortMethod::DurationDesc => (
            Some(SongTableColumn::Duration),
            SongSortDirection::Descending,
        ),
        PlaylistTrackSortMethod::Custom
        | PlaylistTrackSortMethod::ArtistAsc
        | PlaylistTrackSortMethod::ArtistDesc
        | PlaylistTrackSortMethod::RecentlyAdded
        | PlaylistTrackSortMethod::RecentlyAddedAsc => (None, SongSortDirection::None),
    }
}

/// Maps a 3-state QML column sort back to `PlaylistTrackSortMethod`.
pub(crate) fn table_state_to_sort_method(
    state: (Option<SongTableColumn>, SongSortDirection),
) -> PlaylistTrackSortMethod {
    match state {
        (Some(SongTableColumn::Title), SongSortDirection::Ascending) => {
            PlaylistTrackSortMethod::TitleAsc
        }
        (Some(SongTableColumn::Title), SongSortDirection::Descending) => {
            PlaylistTrackSortMethod::TitleDesc
        }
        (Some(SongTableColumn::Album), SongSortDirection::Ascending) => {
            PlaylistTrackSortMethod::AlbumAsc
        }
        (Some(SongTableColumn::Album), SongSortDirection::Descending) => {
            PlaylistTrackSortMethod::AlbumDesc
        }
        (Some(SongTableColumn::Duration), SongSortDirection::Ascending) => {
            PlaylistTrackSortMethod::DurationAsc
        }
        (Some(SongTableColumn::Duration), SongSortDirection::Descending) => {
            PlaylistTrackSortMethod::DurationDesc
        }
        _ => PlaylistTrackSortMethod::Custom,
    }
}

/// Advances the 3-state column sort for `clicked` from the current `sort_method`.
pub(crate) fn next_sort_method_for_column(
    current: PlaylistTrackSortMethod,
    clicked: SongTableColumn,
) -> PlaylistTrackSortMethod {
    let current_state = sort_method_to_table_state(current);
    table_state_to_sort_method(layout::cycle_column_sort(current_state, clicked))
}

/// Identify the selected row before applying the original song activation behavior.
pub(crate) fn play_from_playlist_item(
    cx: &mut App,
    track: &Track,
    rows: &[MixedPlaylistRow],
    playlist_item_id: i64,
) {
    if !is_track_available(track) {
        return;
    }
    if !rows
        .iter()
        .any(|row| row.local().is_some_and(|r| r.playlist_item_id == playlist_item_id && r.track_id == track.id))
    {
        return;
    }
    super::activate_mixed_playlist_row(cx, rows, playlist_item_id, true, Some(track.duration));
}

fn row_cover_layer(
    id: (&'static str, u64),
    source: PlaylistCoverSource,
    uri: SharedString,
    metrics: &SongTableLayout,
    thumb_pixels: u32,
) -> AnyElement {
    if thumb_pixels <= 70 {
        img(uri)
            .absolute()
            .inset_0()
            .w(px(metrics.cover_size))
            .h(px(metrics.cover_size))
            .rounded(px(metrics.cover_radius))
            .object_fit(ObjectFit::Cover)
            .into_any_element()
    } else {
        let key = match source {
            PlaylistCoverSource::Album(id) => ManagedImageKey::Album(id),
            PlaylistCoverSource::Track(id) => ManagedImageKey::Track(id),
        };
        // The existing decoder switches from the stored thumb to original bytes
        // above 72; request at least 73px rather than ever upscaling the 70px BMP.
        managed_image(id, key)
            .thumb_max(thumb_pixels.max(73))
            .absolute()
            .inset_0()
            .w(px(metrics.cover_size))
            .h(px(metrics.cover_size))
            .rounded(px(metrics.cover_radius))
            .object_fit(ObjectFit::Cover)
            .into_any_element()
    }
}

fn select_single_item_and_focus(
    selection: &Entity<TrackSelectionState<i64>>,
    item_id: i64,
    table_focus_handle: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) {
    selection.update(cx, |sel, cx| {
        if sel.select_single(item_id) {
            cx.notify();
        }
    });
    table_focus_handle.focus(window, cx);
}

#[allow(clippy::too_many_arguments)]
fn song_action_button(
    id: (&'static str, u64),
    slot_width: f32,
    icon_path: &'static str,
    glyph_color: Rgba,
    hover_bg: Rgba,
    active_bg: Rgba,
    enabled: bool,
    tooltip: SharedString,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let mut btn = div()
        .id(id)
        .w(px(layout::ACTION_BUTTON_SIZE))
        .h(px(layout::ACTION_BUTTON_SIZE))
        .rounded(px(layout::ACTION_BUTTON_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .tooltip(build_tooltip(tooltip))
        .on_click(on_click)
        .child(
            icon(icon_path)
                .size(px(layout::ACTION_ICON_SIZE))
                .text_color(glyph_color),
        );

    if enabled {
        btn = btn
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg))
            .active(move |s| s.bg(active_bg));
    } else {
        btn = btn
            .opacity(layout::ACTION_DISABLED_OPACITY)
            .cursor_default();
    }

    div()
        .w(px(slot_width))
        .h(px(layout::ACTIONS_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .child(btn)
}

fn render_header_column(
    id: &'static str,
    x: f32,
    width: f32,
    label: SharedString,
    column: SongTableColumn,
    sort_state: (Option<SongTableColumn>, SongSortDirection),
    heading_color: Rgba,
    align_right: bool,
    on_sort: Rc<dyn Fn(SongTableColumn, &mut App) + 'static>,
) -> AnyElement {
    let suffix = layout::column_sort_suffix(sort_state, column);
    let text: SharedString = if suffix.is_empty() {
        label
    } else {
        format!("{label}{suffix}").into()
    };

    div()
        .id(id)
        .absolute()
        .left(px(x))
        .top_0()
        .bottom_0()
        .w(px(width))
        .flex()
        .items_center()
        .when(align_right, |this| this.justify_end())
        .overflow_hidden()
        .cursor_pointer()
        .on_click(move |_, _, cx| on_sort(column, cx))
        .child(
            div()
                .w_full()
                .text_size(px(layout::HEADER_LABEL_FONT_SIZE))
                .text_color(heading_color)
                .when(align_right, |this| this.text_align(TextAlign::Right))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(text),
        )
        .into_any_element()
}

/// Renders the `SongTable.qml` 34px header row with 3-state sortable headings.
pub(crate) fn render_song_table_header(
    metrics: &SongTableLayout,
    sort_method: PlaylistTrackSortMethod,
    theme: &Theme,
    on_sort: impl Fn(SongTableColumn, &mut App) + 'static,
) -> AnyElement {
    let text_colors = layout::song_table_text_colors(is_dark_theme(theme));
    let heading_color = rgb(text_colors.heading_rgb);
    let sort_state = sort_method_to_table_state(sort_method);
    let on_sort: Rc<dyn Fn(SongTableColumn, &mut App) + 'static> = Rc::new(on_sort);

    div()
        .id("playlist-song-table-header")
        .relative()
        .w_full()
        .h(px(metrics.header_height))
        .flex_shrink_0()
        .overflow_x_hidden()
        .child(
            div()
                .absolute()
                .left(px(metrics.header_num_x))
                .top_0()
                .bottom_0()
                .w(px(metrics.header_num_width))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(layout::HEADER_NUM_FONT_SIZE))
                .text_color(heading_color)
                .child("#"),
        )
        .child(render_header_column(
            "playlist-col-title",
            metrics.title_x,
            metrics.title_width,
            tr!("SONG_COL_TITLE_ARTIST").into(),
            SongTableColumn::Title,
            sort_state,
            heading_color,
            false,
            on_sort.clone(),
        ))
        .when(!metrics.tight, |this| {
            this.child(render_header_column(
                "playlist-col-album",
                metrics.header_album_x,
                metrics.header_album_width,
                tr!("SORT_ALBUM").into(),
                SongTableColumn::Album,
                sort_state,
                heading_color,
                false,
                on_sort.clone(),
            ))
        })
        .child(render_header_column(
            "playlist-col-duration",
            metrics.time_x,
            metrics.time_width,
            tr!("SORT_DURATION").into(),
            SongTableColumn::Duration,
            sort_state,
            heading_color,
            true,
            on_sort,
        ))
        .into_any_element()
}

/// Unified ListenFree `SongRow.qml` + drag-reorder row entity for `PlaylistView`.
/// Keeps precomputed strings, URIs, and drag payload so steady rendering does zero
/// string formatting or path allocations.
pub struct PlaylistSongRow {
    track: Rc<Track>,
    idx: usize,
    playlist_id: i64,
    playlist_item_id: i64,
    row_number_text: SharedString,
    title_text: SharedString,
    subtitle_normal: SharedString,
    subtitle_compact: SharedString,
    album_text: SharedString,
    duration_text: SharedString,
    cover_layers: layout::RowCoverLayers,
    fallback_cover_uri: Option<SharedString>,
    album_cover_uri: Option<SharedString>,
    track_cover_uri: Option<SharedString>,
    is_local: bool,
    is_available: bool,
    is_liked: Option<i64>,
    is_current: bool,
    is_selected: bool,
    is_hovered: bool,
    list_focused_flag: bool,
    queue_snapshot: Arc<Vec<MixedPlaylistRow>>,
    table_layout: Entity<SongTableLayout>,
    selection: Entity<TrackSelectionState<i64>>,
    table_focus_handle: FocusHandle,
    drag_drop_manager: Entity<DragDropListManager>,
    drag_data: Option<TrackDragData>,
    drag_title: SharedString,
}

impl HasLikedState for PlaylistSongRow {
    fn is_liked(&self) -> Option<i64> {
        self.is_liked
    }

    fn set_liked(&mut self, item_id: Option<i64>) {
        self.is_liked = item_id;
    }
}

impl PlaylistSongRow {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        cx: &mut App,
        track: Track,
        idx: usize,
        playlist_id: i64,
        playlist_item_id: i64,
        fallback_cover: Option<PlaylistCoverSource>,
        album_label: Option<(String, String)>,
        queue_snapshot: Arc<Vec<MixedPlaylistRow>>,
        table_layout: Entity<SongTableLayout>,
        selection: Entity<TrackSelectionState<i64>>,
        list_focused: Entity<bool>,
        table_focus_handle: FocusHandle,
        drag_drop_manager: Entity<DragDropListManager>,
        list_id: gpui::ElementId,
        drag_enabled: bool,
        row_generation: u64,
    ) -> Entity<Self> {
        let track_id = track.id;
        let album_id = track.album_id;

        let drag_title: SharedString = track.title.0.clone();
        let title_text: SharedString = if track.title.0.trim().is_empty() {
            tr!("UNKNOWN_TRACK").into()
        } else {
            track.title.0.clone()
        };
        let artist: SharedString = track
            .artist_names
            .as_ref()
            .filter(|v| !v.0.trim().is_empty())
            .map(|v| v.0.clone())
            .or_else(|| {
                album_label
                    .as_ref()
                    .filter(|(_, artist)| !artist.trim().is_empty())
                    .map(|(_, artist)| SharedString::from(artist.clone()))
            })
            .unwrap_or_else(|| tr!("UNKNOWN_ARTIST").into());
        let album_raw = album_label.map(|(title, _)| SharedString::from(title));
        let album_compact_source = album_raw
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("");
        let subtitle_normal: SharedString =
            layout::format_row_subtitle(artist.as_ref(), album_compact_source, false).into();
        let subtitle_compact: SharedString =
            layout::format_row_subtitle(artist.as_ref(), album_compact_source, true).into();
        let album_text: SharedString = album_raw
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| tr!("UNKNOWN_ALBUM").into());
        let duration_text: SharedString = format_duration(track.duration, false).into();
        let row_number_text: SharedString = (idx + 1).to_string().into();

        let cover_layers = layout::resolve_row_cover_layers(track_id, album_id, fallback_cover);
        let fallback_cover_uri = cover_layers
            .fallback
            .map(|s| SharedString::from(layout::cover_source_thumb_uri(s)));
        let album_cover_uri = cover_layers
            .album
            .map(|s| SharedString::from(layout::cover_source_thumb_uri(s)));
        let track_cover_uri = cover_layers
            .track
            .map(|s| SharedString::from(layout::cover_source_thumb_uri(s)));

        let is_local = !is_online_path(&track.location);
        let is_available = track_id > 0 && is_track_available_snapshot(cx, &track);
        let is_liked = if track_id > 0 {
            is_song_liked(cx, track_id)
        } else {
            None
        };
        let is_current = track_id > 0
            && cx.has_global::<PlaybackInfo>()
            && cx
                .global::<PlaybackInfo>()
                .current_track
                .read(cx)
                .as_ref()
                .is_some_and(|cur| *cur == track.location);
        let is_selected = selection.read(cx).contains(&playlist_item_id);
        let list_focused_flag = *list_focused.read(cx);

        let drag_data = if drag_enabled {
            Some(
                TrackDragData::from_track(
                    track_id,
                    album_id,
                    track.location.clone(),
                    drag_title.clone(),
                )
                .with_reorder_info(list_id, idx)
                .with_playlist_entry_snapshot(playlist_item_id,row_generation),
            )
        } else {
            None
        };

        cx.new(|cx| {
            if track_id > 0 {
                subscribe_liked_updates(cx, |this: &Self| {
                    (this.track.id > 0).then_some(this.track.id)
                });
            }

            if track_id > 0 && cx.has_global::<PlaybackInfo>() {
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

            cx.observe(&table_layout, |_, _, cx| cx.notify()).detach();

            cx.observe(&selection, |this: &mut Self, model, cx| {
                let now_selected = model.read(cx).contains(&this.playlist_item_id);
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
                idx,
                playlist_id,
                playlist_item_id,
                row_number_text,
                title_text,
                subtitle_normal,
                subtitle_compact,
                album_text,
                duration_text,
                cover_layers,
                fallback_cover_uri,
                album_cover_uri,
                track_cover_uri,
                is_local,
                is_available,
                is_liked,
                is_current,
                is_selected,
                is_hovered: false,
                list_focused_flag,
                queue_snapshot,
                table_layout,
                selection,
                table_focus_handle,
                drag_drop_manager,
                drag_data,
                drag_title,
            }
        })
    }
}

impl Render for PlaylistSongRow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::TrackRow);
        let m = *self.table_layout.read(cx);
        let item_state = DragDropItemState::for_index(self.drag_drop_manager.read(cx), self.idx);
        let theme = meliora_ui_core::canvas_background::theme(cx);
        let dark = is_dark_theme(theme);
        let text_colors = layout::song_table_text_colors(dark);

        let primary_color = rgb(text_colors.primary_rgb);
        let secondary_color = rgb(text_colors.secondary_rgb);
        let muted_color = rgb(text_colors.muted_rgb);
        let liked_color = rgb(if dark { 0xb5bdc5 } else { 0x58636d });
        let hover_bg = if dark {
            rgba(0x495661e0)
        } else {
            theme.nav_button_hover
        };
        let active_bg = if dark {
            rgba(0xffffff30)
        } else {
            theme.nav_button_active
        };
        let number_color = if self.is_current {
            liked_color
        } else {
            muted_color
        };

        let row_bg = if self.is_selected || self.is_current {
            Some(if dark {
                rgba(layout::QML_CANVAS_SELECTED_DARK_RGBA)
            } else if self.is_selected {
                theme.queue_item_selected
            } else {
                theme.queue_item_current
            })
        } else if self.is_hovered {
            Some(if dark {
                rgba(layout::QML_CANVAS_HOVER_DARK_RGBA)
            } else {
                theme.nav_button_hover
            })
        } else {
            None
        };
        let border_color = if self.is_selected && self.list_focused_flag {
            theme.text_link
        } else if self.is_selected {
            theme.nav_button_active_border
        } else {
            Rgba::new(0.0, 0.0, 0.0, 0.0)
        };

        let caps =
            layout::resolve_row_capabilities(self.is_local, self.is_available, self.track.id);
        let is_liked = self.is_liked.is_some();
        let show_actions = self.is_hovered || self.is_selected;
        let subtitle = if m.tight {
            self.subtitle_compact.clone()
        } else {
            self.subtitle_normal.clone()
        };

        let download_tip: SharedString = if caps.download_is_local {
            tr!("LOCAL_DOWNLOAD_UNAVAILABLE").into()
        } else {
            tr!("PLAYLIST_HEADER_DOWNLOAD_UNAVAILABLE").into()
        };
        let like_tip: SharedString = if is_liked {
            tr!("UNLIKE").into()
        } else {
            tr!("LIKE").into()
        };
        let play_next_tip: SharedString = tr!("PLAY_NEXT").into();

        // Exact Thumbnail tier: 64 logical pixels × DPR (capped by existing QML helper).
        let thumb_pixels =
            crate::ui::library::artist_view::listenfree_grid_geometry::artwork_pixels_for_tile(
                m.cover_size,
                window.scale_factor(),
            );
        // Cover: inset placeholder prevents DirectX rounded-SDF AA bleed around
        // cover edges, beneath deduplicated fallback -> album -> track layers.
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
                    .w(px(m.cover_size))
                    .h(px(m.cover_size))
                    .rounded(px(m.cover_radius))
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .inset(px(1.0))
                            .rounded(px((m.cover_radius - 1.0).max(0.0)))
                            .bg(rgb(layout::PLACEHOLDER_SURFACE_RGB))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                icon(LISTENFREE_MUSIC)
                                    .size(px(layout::placeholder_glyph_size(m.cover_size)))
                                    .text_color(rgba(layout::PLACEHOLDER_GLYPH_RGBA)),
                            ),
                    )
                    .when_some(
                        self.fallback_cover_uri
                            .clone()
                            .zip(self.cover_layers.fallback),
                        |this, (uri, source)| {
                            this.child(row_cover_layer(
                                ("playlist-fallback-cover", self.playlist_item_id as u64),
                                source,
                                uri,
                                &m,
                                thumb_pixels,
                            ))
                        },
                    )
                    .when_some(
                        self.album_cover_uri.clone().zip(self.cover_layers.album),
                        |this, (uri, source)| {
                            this.child(row_cover_layer(
                                ("playlist-album-cover", self.playlist_item_id as u64),
                                source,
                                uri,
                                &m,
                                thumb_pixels,
                            ))
                        },
                    )
                    .when_some(
                        self.track_cover_uri.clone().zip(self.cover_layers.track),
                        |this, (uri, source)| {
                            this.child(row_cover_layer(
                                ("playlist-track-cover", self.playlist_item_id as u64),
                                source,
                                uri,
                                &m,
                                thumb_pixels,
                            ))
                        },
                    ),
            );

        // Leading ordinal / hover Play slot (`SongRow.qml:79-96`).
        let number_or_play = if self.is_hovered {
            let play_btn = div()
                .id(("playlist-song-play", self.playlist_item_id as u64))
                .w(px(m.number_width))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .tooltip(build_tooltip(tr!("PLAY_NOW")))
                .when(caps.can_play, |this| {
                    let selection = self.selection.clone();
                    let table_focus_handle = self.table_focus_handle.clone();
                    let track = self.track.clone();
                    let snapshot = self.queue_snapshot.clone();
                    let item_id = self.playlist_item_id;
                    this.cursor_pointer().on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        select_single_item_and_focus(
                            &selection,
                            item_id,
                            &table_focus_handle,
                            window,
                            cx,
                        );
                        play_from_playlist_item(cx, &track, &snapshot, item_id);
                    })
                })
                .when(!caps.can_play, |this| {
                    this.opacity(layout::PLAY_DISABLED_OPACITY).cursor_default()
                })
                .child(
                    icon(LISTENFREE_PLAY)
                        .size(px(layout::PLAY_ICON_SIZE))
                        .text_color(primary_color),
                );
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(px(m.number_width))
                .child(play_btn)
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
                .child(self.row_number_text.clone())
                .into_any_element()
        };

        let track_id = self.track.id;
        let track_for_next = self.track.clone();
        let can_favorite = caps.can_favorite;
        let can_play_next = caps.can_play_next;

        // Reserved hover action cluster (`SongRow.qml:110-120`): download -> favorite -> play_next.
        let actions_slot = div()
            .absolute()
            .left(px(m.actions_x))
            .top_0()
            .bottom_0()
            .w(px(m.actions_width))
            .flex()
            .items_center()
            .when(show_actions, |this| {
                this.child(song_action_button(
                    ("playlist-song-download", self.playlist_item_id as u64),
                    m.action_slot_width,
                    LISTENFREE_DOWNLOAD,
                    secondary_color,
                    hover_bg,
                    active_bg,
                    caps.can_download,
                    download_tip,
                    |_, _, cx| {
                        cx.stop_propagation();
                    },
                ))
                .child(song_action_button(
                    ("playlist-song-favorite", self.playlist_item_id as u64),
                    m.action_slot_width,
                    if is_liked {
                        LISTENFREE_HEART_FILLED
                    } else {
                        LISTENFREE_HEART
                    },
                    if is_liked {
                        liked_color
                    } else {
                        secondary_color
                    },
                    hover_bg,
                    active_bg,
                    can_favorite,
                    like_tip,
                    cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        if can_favorite {
                            toggle_like(track_id, cx.entity(), cx);
                        }
                    }),
                ))
                .child(song_action_button(
                    ("playlist-song-next", self.playlist_item_id as u64),
                    m.action_slot_width,
                    LISTENFREE_PLAY_NEXT,
                    secondary_color,
                    hover_bg,
                    active_bg,
                    can_play_next,
                    play_next_tip,
                    move |_, _, cx| {
                        cx.stop_propagation();
                        if can_play_next {
                            play_track_next(cx, &track_for_next);
                        }
                    },
                ))
            });

        let selection = self.selection.clone();
        let selection_for_rclick = self.selection.clone();
        let selection_for_menu = self.selection.clone();
        let table_focus_handle = self.table_focus_handle.clone();
        let focus_for_rclick = self.table_focus_handle.clone();
        let track_for_click = self.track.clone();
        let snapshot_for_click = self.queue_snapshot.clone();
        let track_for_aux = self.track.clone();
        let item_id = self.playlist_item_id;
        let can_play = caps.can_play;

        let row_inner = div()
            .id(("playlist-song-row", self.playlist_item_id as u64))
            .relative()
            .w_full()
            .h(px(m.row_height))
            .rounded(px(m.row_radius))
            .border_1()
            .border_color(border_color)
            .overflow_x_hidden()
            .when_some(row_bg, |this, bg| this.bg(bg))
            .when(!self.is_available, |this| {
                this.opacity(layout::ROW_UNAVAILABLE_OPACITY)
                    .cursor_default()
            })
            .when(self.is_available, |this| this.cursor_pointer())
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.is_hovered != *hovered {
                    this.is_hovered = *hovered;
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                selection_for_rclick.update(cx, |sel, cx| {
                    if sel.right_click(item_id) {
                        cx.notify();
                    }
                });
                focus_for_rclick.focus(window, cx);
            })
            .on_click(move |ev: &ClickEvent, window, cx| {
                let mods = ev.modifiers();
                let ctrl = is_primary_modifier(mods.control, mods.platform);
                let shift = mods.shift;
                let ordered: Vec<i64> = snapshot_for_click
                    .iter()
                    .map(MixedPlaylistRow::selection_key)
                    .collect();
                selection.update(cx, |sel, cx| {
                    if sel.click(item_id, ctrl, shift, &ordered) {
                        cx.notify();
                    }
                });
                table_focus_handle.focus(window, cx);
                if should_activate_double_click(ev.click_count(), ctrl, shift)
                    && layout::should_play_on_click(ev.click_count(), can_play)
                {
                    play_from_playlist_item(cx, &track_for_click, &snapshot_for_click, item_id);
                }
            })
            .on_aux_click(move |ev, _, cx| {
                if can_play && ev.is_middle_click() {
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
                                .child(self.album_text.clone()),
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
        let snapshot_for_menu = self.queue_snapshot.clone();
        let is_available = self.is_available;
        let playlist_id = self.playlist_id;
        let playlist_item_id = self.playlist_item_id;
        let row_with_menu = context(("playlist-song-context", playlist_item_id as u64))
            .with(row_inner)
            .menu_on_open(move |_, cx| {
                let batch_data = {
                    let app: &App = cx;
                    let sel = selection_for_menu.read(app);
                    if sel.len() > 1 && sel.contains(&playlist_item_id) {
                        Some(BatchContextMenuData::from_mixed_playlist(
                            &snapshot_for_menu,
                            sel,
                            playlist_id,
                            app,
                        ))
                    } else {
                        None
                    }
                };
                if let Some(batch_data) = batch_data {
                    return elevated_menu_element(cx, BatchContextMenu::new(batch_data));
                }
                let is_liked = if track_for_menu.id > 0 {
                    is_song_liked(cx, track_for_menu.id)
                } else {
                    None
                };
                let snapshot = snapshot_for_menu.clone();
                let menu_context = TrackContextMenuContext {
                    show_go_to_album: true,
                    show_go_to_artist: true,
                    play_from_here: Some(Rc::new(move |cx, track| {
                        play_from_playlist_item(cx, track, &snapshot, playlist_item_id);
                    })),
                };
                elevated_menu_element(
                    cx,
                    TrackContextMenu::new(
                        track_for_menu.clone(),
                        is_available,
                        is_liked,
                        menu_context,
                        Some(PlaylistMenuInfo {
                            id: playlist_id,
                            item_id: playlist_item_id,
                        }),
                    ),
                )
            });

        let drag_title = self.drag_title.clone();
        let mut outer = div()
            .id(("playlist-track-item", self.playlist_item_id as u64))
            .w_full()
            .h(px(m.row_height))
            .relative()
            .when(item_state.is_being_dragged, |d| d.opacity(0.5))
            .drag_over::<TrackDragData>(move |style, _, _, _| style.bg(rgba(0x88888822)));

        if let Some(drag_data) = self.drag_data.clone() {
            outer = outer.on_drag(drag_data, move |_, _, _, cx| {
                DragPreview::new(cx, drag_title.clone())
            });
        }

        outer.child(row_with_menu).child(DropIndicator::with_state(
            item_state.is_drop_target_before,
            item_state.is_drop_target_after,
            theme.button_primary,
        ))
    }
}
