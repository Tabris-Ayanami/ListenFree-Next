//! Pure layout, responsive breakpoint, column-sort cycle, cover-layer fallback,
//! and capability helpers for the ListenFree-style `PlaylistView` song table.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/CollectionPage.qml` (lines 102-113)
//! - `music_player_desktop/components/SongTable.qml` (lines 63-95, 147-189)
//! - `music_player_desktop/components/SongRow.qml` (lines 31-149)
//! - `music_player_desktop/components/CoverArt.qml` (lines 60-76, 100-103)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 61-64, 88, 104-107)
//!
//! Reuses shared song metrics and keyboard navigation helpers directly from
//! [`crate::ui::library_table::listenfree_song_layout`] and shared canvas text
//! / placeholder helpers from [`super::layout`]. Kept free of `gpui`,
//! `meliora_*`, and `cntp_i18n` imports so it can be verified standalone with
//! `rustc --edition=2024 --test -D warnings`.

use super::layout::{self, PlaylistCoverSource};
use crate::ui::library_table::listenfree_song_layout as song_geo;

// ---------------------------------------------------------------------------
// QML container & breakpoint constants
// ---------------------------------------------------------------------------

/// `SongTable.x: 24; width: parent.width - 48` (`CollectionPage.qml:104`).
pub(crate) const TABLE_X: f32 = 24.0;
/// `SongTable.height: parent.height - y - 6` (`CollectionPage.qml:104`).
pub(crate) const TABLE_BOTTOM_MARGIN: f32 = 6.0;
/// Mirrors `meliora_ui_core::components::table::table_data::TABLE_MAX_WIDTH`
/// so frame-0 fallback width matches `capped_table_width` when `!full_width`.
pub(crate) const TABLE_MAX_WIDTH: f32 = 1200.0;

/// Compact breakpoint (`SongTable.qml:71`, `SongRow.qml:31`: `width < 620`).
pub(crate) const COMPACT_BREAKPOINT_WIDTH: f32 = song_geo::COMPACT_BREAKPOINT_WIDTH;

/// `SongTable.qml:76`, `SongRow.qml:57`: `Math.max(115, width * 0.23)`.
pub(crate) const ALBUM_WIDTH_RATIO: f32 = 0.23;

/// `SongTable.qml:171`: `#` column heading inset and width.
pub(crate) const HEADER_NUM_X: f32 = 10.0;
pub(crate) const HEADER_NUM_WIDTH_NORMAL: f32 = 26.0;
pub(crate) const HEADER_NUM_WIDTH_TIGHT: f32 = 18.0;
pub(crate) const HEADER_NUM_FONT_SIZE: f32 = 12.0;
pub(crate) const HEADER_LABEL_FONT_SIZE: f32 = 11.0;

/// `SongRow.qml:81`: row ordinal text inset (`x: 2; width: numberWidth - 2`).
pub(crate) const ROW_NUM_X: f32 = 2.0;
/// `SongRow.qml:91`: hover play glyph size (`width: 16; height: 16`).
pub(crate) const PLAY_ICON_SIZE: f32 = 16.0;
/// `SongRow.qml:106`: vertical gap between title and artist subtitle.
pub(crate) const TITLE_SUBTITLE_GAP: f32 = 4.0;
/// `SongTable.qml:87`, `SongRow.qml:59`: minimum title column width.
pub(crate) const TITLE_MIN_WIDTH: f32 = 36.0;
/// `SongRow.qml:123`: album cell inset relative to header column (`x + 8`, `w - 16`).
pub(crate) const ALBUM_ROW_INSET_X: f32 = 8.0;

/// `SongRow.qml:141-144`: action button slot and icon sizing (18px in both modes).
pub(crate) const ACTIONS_HEIGHT: f32 = 34.0;
pub(crate) const ACTION_BUTTON_SIZE: f32 = 28.0;
pub(crate) const ACTION_BUTTON_RADIUS: f32 = 8.0;
pub(crate) const ACTION_ICON_SIZE: f32 = 18.0;
/// `SongRow.qml:142`: disabled action opacity.
pub(crate) const ACTION_DISABLED_OPACITY: f32 = 0.3;
/// Unavailable local row opacity matching `table_item.rs` and `track_item.rs`.
pub(crate) const ROW_UNAVAILABLE_OPACITY: f32 = 0.5;
/// Hover play button disabled opacity when a track file is unavailable.
pub(crate) const PLAY_DISABLED_OPACITY: f32 = 0.35;

/// `CoverArt.qml:101` (`artworkTier: "Thumbnail"`) + `AppTheme.qml:32`.
pub(crate) const COVER_THUMB_TIER_PX: f32 = 64.0;
/// `CoverArt.qml:74-75` placeholder colors (reused from `super::layout`).
pub(crate) const PLACEHOLDER_SURFACE_RGB: u32 = layout::PLACEHOLDER_SURFACE_RGB;
pub(crate) const PLACEHOLDER_GLYPH_RGBA: u32 = layout::PLACEHOLDER_GLYPH_RGBA;

/// Recorded `AppTheme.qml` tokens for QML traceability (GPUI `0xRRGGBBAA` format).
/// Row hover/current/selected backgrounds in `song_table.rs` use `Theme` tokens
/// (`queue_item_selected`, `queue_item_current`, `nav_button_hover`, `liked_song`,
/// `text_link`) so states remain clearly visible on `Theme::light()` (`#FFFFFF`).
#[allow(dead_code)]
pub(crate) const QML_CANVAS_SELECTED_DARK_RGBA: u32 = 0xFF_FF_FF_28;
#[allow(dead_code)]
pub(crate) const QML_CANVAS_SELECTED_LIGHT_RGBA: u32 = 0xFF_FF_FF_50;
#[allow(dead_code)]
pub(crate) const QML_CANVAS_HOVER_DARK_RGBA: u32 = 0xFF_FF_FF_12;
#[allow(dead_code)]
pub(crate) const QML_CANVAS_HOVER_LIGHT_RGBA: u32 = 0xFF_FF_FF_24;
#[allow(dead_code)]
pub(crate) const QML_ACCENT_DARK_RGB: u32 = 0xB5_BDC5;
#[allow(dead_code)]
pub(crate) const QML_ACCENT_LIGHT_RGB: u32 = 0x58_63_6D;

// ---------------------------------------------------------------------------
// Enums & data structures
// ---------------------------------------------------------------------------

/// `SongTable.qml:69`: `["title", "album", "duration"]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SongTableColumn {
    Title,
    Album,
    Duration,
}

pub(crate) const COLUMN_ORDER: [SongTableColumn; 3] = [
    SongTableColumn::Title,
    SongTableColumn::Album,
    SongTableColumn::Duration,
];

/// `SongTable.qml:64`: `0 none, 1 ascending, 2 descending`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SongSortDirection {
    None,
    Ascending,
    Descending,
}

/// `SongRow.qml:117-119`: left-to-right hover action order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SongRowAction {
    Download,
    Favorite,
    PlayNext,
}

pub(crate) const ROW_ACTION_ORDER: [SongRowAction; 3] = [
    SongRowAction::Download,
    SongRowAction::Favorite,
    SongRowAction::PlayNext,
];

/// Exact device-independent coordinates and sizes for `SongTable.qml` and `SongRow.qml`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SongTableLayout {
    pub(crate) table_width: f32,
    pub(crate) tight: bool,
    pub(crate) header_height: f32,
    pub(crate) header_num_x: f32,
    pub(crate) header_num_width: f32,
    pub(crate) row_height: f32,
    pub(crate) row_radius: f32,
    pub(crate) number_width: f32,
    pub(crate) row_num_x: f32,
    pub(crate) row_num_width: f32,
    pub(crate) cover_x: f32,
    pub(crate) cover_size: f32,
    pub(crate) cover_radius: f32,
    pub(crate) title_x: f32,
    pub(crate) title_width: f32,
    pub(crate) actions_x: f32,
    pub(crate) actions_width: f32,
    pub(crate) action_slot_width: f32,
    pub(crate) header_album_x: f32,
    pub(crate) header_album_width: f32,
    pub(crate) row_album_x: f32,
    pub(crate) row_album_width: f32,
    pub(crate) time_x: f32,
    pub(crate) time_width: f32,
    pub(crate) right_pad: f32,
    pub(crate) title_font_size: f32,
    pub(crate) subtitle_font_size: f32,
    pub(crate) album_font_size: f32,
    pub(crate) time_font_size: f32,
    pub(crate) number_font_size: f32,
}

/// Text color roles matching `AppTheme.canvasText` / `canvasSecondary` (`canvasText: true`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SongTableTextColors {
    pub(crate) primary_rgb: u32,
    pub(crate) secondary_rgb: u32,
    pub(crate) muted_rgb: u32,
    pub(crate) heading_rgb: u32,
}

/// Ordered thumbnail layers stacked above the bare `#8597a5` + music glyph placeholder.
/// Missing DB covers resolve to a 1×1 transparent PNG, so valid lower layers show through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RowCoverLayers {
    pub(crate) fallback: Option<PlaylistCoverSource>,
    pub(crate) album: Option<PlaylistCoverSource>,
    pub(crate) track: Option<PlaylistCoverSource>,
}

/// Honest per-row action capabilities for local SQLite playlist tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SongRowCapabilities {
    pub(crate) can_play: bool,
    pub(crate) can_download: bool,
    pub(crate) download_is_local: bool,
    pub(crate) can_favorite: bool,
    pub(crate) can_play_next: bool,
}

// ---------------------------------------------------------------------------
// Helpers & formulas
// ---------------------------------------------------------------------------

#[inline]
fn finite_non_negative(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

/// Clamps `TABLE_X` (`24px`) so ultra-narrow containers never go negative.
pub(crate) fn table_inset_x(container_width: f32) -> f32 {
    TABLE_X.min(finite_non_negative(container_width) * 0.5)
}

/// Frame-0 `SongTable` width estimate before the `canvas` bounds probe measures
/// the real laid-out width (respecting `capped_table_width` when `!full_width`).
pub(crate) fn fallback_table_width(page_width: f32, full_width: bool) -> f32 {
    let w = finite_non_negative(page_width);
    let outer = if full_width {
        w
    } else {
        w.min(TABLE_MAX_WIDTH)
    };
    (outer - table_inset_x(outer) * 2.0).max(0.0)
}

/// Reuses `song_geo::is_compact_width` (`width > 0 && width < 620`).
pub(crate) fn is_compact_width(table_width: f32) -> bool {
    song_geo::is_compact_width(table_width)
}

/// Computes exact `SongTable.qml` and `SongRow.qml` geometry for `table_width`.
/// For degenerate tight widths (`< 252px`), `time_x` is held after the actions
/// slot so columns never overlap; `overflow_x_hidden()` clips safely.
pub(crate) fn compute_song_table_layout(table_width: f32) -> SongTableLayout {
    let w = finite_non_negative(table_width);
    let tight = is_compact_width(table_width);
    let m = song_geo::compute_song_metrics(tight);

    let album_width = if tight {
        0.0
    } else {
        m.album_min_width.max(w * ALBUM_WIDTH_RATIO)
    };
    let title_x = m.number_width + m.cover_gap_left + m.cover_size + m.title_gap_left;
    let title_width =
        TITLE_MIN_WIDTH.max(w - title_x - m.action_width - album_width - m.time_width - 16.0);
    let actions_x = title_x + title_width;
    let header_album_x = actions_x + m.action_width;
    let row_album_x = header_album_x + ALBUM_ROW_INSET_X;
    let row_album_width = if tight {
        0.0
    } else {
        (album_width - ALBUM_ROW_INSET_X * 2.0).max(0.0)
    };
    let qml_time_x = w - m.time_width - m.right_pad;
    let min_time_x = header_album_x + album_width + 8.0;
    let time_x = qml_time_x.max(min_time_x);

    SongTableLayout {
        table_width: w,
        tight,
        header_height: m.header_height,
        header_num_x: HEADER_NUM_X,
        header_num_width: if tight {
            HEADER_NUM_WIDTH_TIGHT
        } else {
            HEADER_NUM_WIDTH_NORMAL
        },
        row_height: m.row_height,
        row_radius: m.row_radius,
        number_width: m.number_width,
        row_num_x: ROW_NUM_X,
        row_num_width: (m.number_width - ROW_NUM_X).max(0.0),
        cover_x: m.number_width + m.cover_gap_left,
        cover_size: m.cover_size,
        cover_radius: m.cover_radius,
        title_x,
        title_width,
        actions_x,
        actions_width: m.action_width,
        action_slot_width: m.action_width / 3.0,
        header_album_x,
        header_album_width: album_width,
        row_album_x,
        row_album_width,
        time_x,
        time_width: m.time_width,
        right_pad: m.right_pad,
        title_font_size: m.title_font_size,
        subtitle_font_size: m.subtitle_font_size,
        album_font_size: m.album_font_size,
        time_font_size: m.time_font_size,
        number_font_size: m.number_font_size,
    }
}

/// Reuses `super::layout::header_color_roles` for `canvasText: true` text roles
/// (`SongTable.qml:10`, `SongRow.qml:34-36`).
pub(crate) fn song_table_text_colors(is_dark: bool) -> SongTableTextColors {
    let roles = layout::header_color_roles(is_dark);
    SongTableTextColors {
        primary_rgb: roles.canvas_text_rgb,
        secondary_rgb: roles.canvas_secondary_rgb,
        muted_rgb: roles.canvas_secondary_rgb,
        heading_rgb: roles.canvas_secondary_rgb,
    }
}

/// Reuses `CoverArt.qml:75` placeholder glyph sizing (`min(30, side * 0.5)`).
pub(crate) fn placeholder_glyph_size(cover_size: f32) -> f32 {
    layout::cover_placeholder_glyph_size(cover_size)
}

/// Resolves deduplicated `!db://` cover layers for a song row (`CoverArt.qml`
/// `source` + `fallbackArtwork` semantics without blocking DB queries).
pub(crate) fn resolve_row_cover_layers(
    track_id: i64,
    album_id: Option<i64>,
    fallback: Option<PlaylistCoverSource>,
) -> RowCoverLayers {
    if track_id <= 0 {
        return RowCoverLayers {
            fallback: None,
            album: None,
            track: None,
        };
    }
    let track = Some(PlaylistCoverSource::Track(track_id));
    let album = album_id
        .filter(|id| *id > 0)
        .map(PlaylistCoverSource::Album);
    let fallback = fallback.filter(|fb| {
        let positive = match fb {
            PlaylistCoverSource::Album(id) | PlaylistCoverSource::Track(id) => *id > 0,
        };
        positive && Some(*fb) != album && Some(*fb) != track
    });
    RowCoverLayers {
        fallback,
        album,
        track,
    }
}

/// Formats the `!db://<table>/<id>/thumb` URI for a cover layer.
pub(crate) fn cover_source_thumb_uri(source: PlaylistCoverSource) -> String {
    match source {
        PlaylistCoverSource::Album(id) => format!("!db://album/{id}/thumb"),
        PlaylistCoverSource::Track(id) => format!("!db://track/{id}/thumb"),
    }
}

/// Reuses `listenfree_song_layout::format_song_subtitle` (`SongRow.qml:108`).
pub(crate) fn format_row_subtitle(artist: &str, album: &str, tight: bool) -> String {
    song_geo::format_song_subtitle(artist, album, tight)
}

/// `SongTable.qml:147-156`: three-state column header sort cycle
/// (none/other -> ascending -> descending -> none).
pub(crate) fn cycle_column_sort(
    current: (Option<SongTableColumn>, SongSortDirection),
    clicked: SongTableColumn,
) -> (Option<SongTableColumn>, SongSortDirection) {
    if current.0 != Some(clicked) || current.1 == SongSortDirection::None {
        (Some(clicked), SongSortDirection::Ascending)
    } else if current.1 == SongSortDirection::Ascending {
        (Some(clicked), SongSortDirection::Descending)
    } else {
        (None, SongSortDirection::None)
    }
}

/// `SongTable.qml:182`: heading arrow suffix (`"  ↑"`, `"  ↓"`, or `""`).
pub(crate) fn column_sort_suffix(
    current: (Option<SongTableColumn>, SongSortDirection),
    column: SongTableColumn,
) -> &'static str {
    if current.0 != Some(column) {
        return "";
    }
    match current.1 {
        SongSortDirection::Ascending => "  ↑",
        SongSortDirection::Descending => "  ↓",
        SongSortDirection::None => "",
    }
}

/// Resolves truthful action availability for a playlist row.
/// Playlist downloads are not implemented yet and local tracks never download.
pub(crate) fn resolve_row_capabilities(
    is_local: bool,
    is_available: bool,
    track_id: i64,
) -> SongRowCapabilities {
    let valid_playable = is_available && track_id > 0;
    SongRowCapabilities {
        can_play: valid_playable,
        can_download: false,
        download_is_local: is_local,
        can_favorite: valid_playable,
        can_play_next: valid_playable,
    }
}

/// Resolves a row's index by stable `playlist_item_id` (never falls back to 0).
pub(crate) fn find_item_index_by_id(item_ids: &[i64], target_item_id: i64) -> Option<usize> {
    item_ids.iter().position(|id| *id == target_item_id)
}

/// Reuses `listenfree_song_layout::should_play_on_click` (single-click selects,
/// double-click plays when available).
pub(crate) fn should_play_on_click(click_count: usize, is_available: bool) -> bool {
    song_geo::should_play_on_click(click_count, is_available)
}

/// Reuses `listenfree_song_layout::resolve_song_nav_action` for keyboard navigation.
pub(crate) use song_geo::SongNavAction;
pub(crate) fn resolve_nav_action(
    key: &str,
    has_shortcut_modifier: bool,
    current: Option<usize>,
    len: usize,
    viewport_height: f32,
    row_height: f32,
) -> Option<SongNavAction> {
    song_geo::resolve_song_nav_action(
        key,
        has_shortcut_modifier,
        current,
        len,
        viewport_height,
        row_height,
    )
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() <= 0.01
    }

    #[test]
    fn qml_formulas_match_required_viewports_and_sidebar_queue_deductions() {
        // 800x600 full page: table_w = 800 - 48 = 752 (normal)
        let w752 = fallback_table_width(800.0, false);
        assert!(approx_eq(w752, 752.0));
        let l752 = compute_song_table_layout(w752);
        assert!(!l752.tight);
        assert!(approx_eq(l752.header_height, 34.0));
        assert!(approx_eq(l752.row_height, 62.0));
        assert!(approx_eq(l752.number_width, 38.0));
        assert!(approx_eq(l752.cover_x, 44.0));
        assert!(approx_eq(l752.cover_size, 40.0));
        assert!(approx_eq(l752.cover_radius, 7.0));
        assert!(approx_eq(l752.title_x, 94.0));
        assert!(approx_eq(l752.actions_width, 102.0));
        assert!(approx_eq(l752.action_slot_width, 34.0));
        assert!(approx_eq(l752.header_album_width, 172.96));
        assert!(approx_eq(l752.title_width, 309.04));
        assert!(approx_eq(l752.actions_x, 403.04));
        assert!(approx_eq(l752.header_album_x, 505.04));
        assert!(approx_eq(l752.row_album_x, 513.04));
        assert!(approx_eq(l752.row_album_width, 156.96));
        assert!(approx_eq(l752.time_x, 686.0));
        assert!(approx_eq(l752.time_width, 58.0));
        assert!(approx_eq(
            l752.header_album_x + l752.header_album_width + 8.0,
            l752.time_x
        ));

        // 800x600 minus 216px sidebar = 584 content -> table_w = 536 (tight)
        let l536 = compute_song_table_layout(fallback_table_width(584.0, false));
        assert!(l536.tight);
        assert!(approx_eq(l536.row_height, 60.0));
        assert!(approx_eq(l536.number_width, 28.0));
        assert!(approx_eq(l536.cover_x, 34.0));
        assert!(approx_eq(l536.cover_size, 34.0));
        assert!(approx_eq(l536.title_x, 78.0));
        assert!(approx_eq(l536.actions_width, 84.0));
        assert!(approx_eq(l536.action_slot_width, 28.0));
        assert!(approx_eq(l536.header_album_width, 0.0));
        assert!(approx_eq(l536.row_album_width, 0.0));
        assert!(approx_eq(l536.time_width, 38.0));
        assert!(approx_eq(l536.title_width, 320.0));
        assert!(approx_eq(l536.actions_x, 398.0));
        assert!(approx_eq(l536.time_x, 490.0));
        assert!(approx_eq(
            l536.actions_x + l536.actions_width + 8.0,
            l536.time_x
        ));

        // 1000x660 full page: table_w = 952
        let l952 = compute_song_table_layout(fallback_table_width(1000.0, false));
        assert!(!l952.tight);
        assert!(approx_eq(l952.header_album_width, 218.96));
        assert!(approx_eq(l952.title_width, 463.04));
        assert!(approx_eq(l952.time_x, 886.0));

        // 1000x660 minus 216px sidebar = 784 -> table_w = 736 (normal)
        let l736 = compute_song_table_layout(fallback_table_width(784.0, false));
        assert!(!l736.tight);
        assert!(approx_eq(l736.header_album_width, 169.28));
        assert!(approx_eq(l736.title_width, 296.72));
        assert!(approx_eq(l736.time_x, 670.0));

        // 1000x660 minus 216px sidebar minus 300px queue = 484 -> table_w = 436 (tight)
        let l436 = compute_song_table_layout(fallback_table_width(484.0, false));
        assert!(l436.tight);
        assert!(approx_eq(l436.title_width, 220.0));
        assert!(approx_eq(l436.time_x, 390.0));

        // 2560x1600 with capped_table_width (1200): table_w = 1152
        let l_capped = compute_song_table_layout(fallback_table_width(2560.0, false));
        assert!(approx_eq(l_capped.table_width, 1152.0));
        assert!(approx_eq(l_capped.header_album_width, 264.96));
        assert!(approx_eq(l_capped.title_width, 617.04));
        assert!(approx_eq(l_capped.time_x, 1086.0));

        // 2560x1600 full_width: table_w = 2512
        let l_full = compute_song_table_layout(fallback_table_width(2560.0, true));
        assert!(approx_eq(l_full.table_width, 2512.0));
        assert!(approx_eq(l_full.header_album_width, 577.76));
        assert!(approx_eq(l_full.title_width, 1664.24));
        assert!(approx_eq(l_full.time_x, 2446.0));
        assert!(approx_eq(l_full.row_album_width, 561.76));
    }

    #[test]
    fn compact_breakpoint_620_and_ultra_narrow_cases_are_safe() {
        let l_just_under = compute_song_table_layout(619.9);
        assert!(l_just_under.tight);
        assert!(approx_eq(l_just_under.row_height, 60.0));
        assert!(approx_eq(l_just_under.header_album_width, 0.0));
        assert!(approx_eq(l_just_under.title_width, 403.9));
        assert!(approx_eq(l_just_under.time_x, 573.9));

        let l_exact = compute_song_table_layout(620.0);
        assert!(!l_exact.tight);
        assert!(approx_eq(l_exact.row_height, 62.0));
        assert!(approx_eq(l_exact.header_album_width, 142.6));
        assert!(approx_eq(l_exact.title_width, 207.4));
        assert!(approx_eq(l_exact.time_x, 554.0));

        // Exact tight floor where QML formula meets min title width (36).
        let l_floor = compute_song_table_layout(252.0);
        assert!(l_floor.tight);
        assert!(approx_eq(l_floor.title_width, 36.0));
        assert!(approx_eq(l_floor.time_x, 206.0));

        // Ultra-narrow avoids column overlap by holding time_x past actions.
        let l_narrow = compute_song_table_layout(180.0);
        assert!(l_narrow.tight);
        assert!(approx_eq(l_narrow.title_width, 36.0));
        assert!(l_narrow.time_x >= l_narrow.actions_x + l_narrow.actions_width + 8.0);

        // Degenerate inputs stay finite and non-negative.
        for bad in [0.0, -50.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let l = compute_song_table_layout(bad);
            assert!(!l.tight);
            assert!(l.table_width >= 0.0 && l.table_width.is_finite());
            assert!(l.title_width >= TITLE_MIN_WIDTH && l.title_width.is_finite());
            assert!(l.time_x >= l.header_album_x + l.header_album_width + 8.0);
            assert!(fallback_table_width(bad, false) == 0.0);
            assert!(fallback_table_width(bad, true) == 0.0);
        }
        assert!(approx_eq(table_inset_x(20.0), 10.0));
        assert!(approx_eq(table_inset_x(48.0), 24.0));
        assert!(approx_eq(table_inset_x(800.0), 24.0));
    }

    #[test]
    fn column_order_sort_cycle_and_arrows_match_qml() {
        assert_eq!(
            COLUMN_ORDER,
            [
                SongTableColumn::Title,
                SongTableColumn::Album,
                SongTableColumn::Duration,
            ]
        );
        assert_eq!(
            ROW_ACTION_ORDER,
            [
                SongRowAction::Download,
                SongRowAction::Favorite,
                SongRowAction::PlayNext,
            ]
        );

        let none = (None, SongSortDirection::None);
        assert_eq!(column_sort_suffix(none, SongTableColumn::Title), "");

        let t1 = cycle_column_sort(none, SongTableColumn::Title);
        assert_eq!(
            t1,
            (Some(SongTableColumn::Title), SongSortDirection::Ascending)
        );
        assert_eq!(column_sort_suffix(t1, SongTableColumn::Title), "  ↑");
        assert_eq!(column_sort_suffix(t1, SongTableColumn::Album), "");

        let t2 = cycle_column_sort(t1, SongTableColumn::Title);
        assert_eq!(
            t2,
            (Some(SongTableColumn::Title), SongSortDirection::Descending)
        );
        assert_eq!(column_sort_suffix(t2, SongTableColumn::Title), "  ↓");

        let t3 = cycle_column_sort(t2, SongTableColumn::Title);
        assert_eq!(t3, none);
        assert_eq!(column_sort_suffix(t3, SongTableColumn::Title), "");

        // Switching column from descending jumps directly to new column ascending.
        let a1 = cycle_column_sort(t2, SongTableColumn::Album);
        assert_eq!(
            a1,
            (Some(SongTableColumn::Album), SongSortDirection::Ascending)
        );
        let d1 = cycle_column_sort(a1, SongTableColumn::Duration);
        assert_eq!(
            d1,
            (
                Some(SongTableColumn::Duration),
                SongSortDirection::Ascending
            )
        );
    }

    #[test]
    fn cover_layers_deduplicate_and_guard_deleted_rows() {
        assert_eq!(
            resolve_row_cover_layers(0, Some(1), Some(PlaylistCoverSource::Album(2))),
            RowCoverLayers {
                fallback: None,
                album: None,
                track: None,
            }
        );
        assert_eq!(
            resolve_row_cover_layers(10, Some(5), Some(PlaylistCoverSource::Album(9))),
            RowCoverLayers {
                fallback: Some(PlaylistCoverSource::Album(9)),
                album: Some(PlaylistCoverSource::Album(5)),
                track: Some(PlaylistCoverSource::Track(10)),
            }
        );
        // Same album as playlist fallback skips duplicate fallback layer.
        assert_eq!(
            resolve_row_cover_layers(10, Some(5), Some(PlaylistCoverSource::Album(5))),
            RowCoverLayers {
                fallback: None,
                album: Some(PlaylistCoverSource::Album(5)),
                track: Some(PlaylistCoverSource::Track(10)),
            }
        );
        // Same track as playlist fallback skips duplicate fallback layer.
        assert_eq!(
            resolve_row_cover_layers(10, None, Some(PlaylistCoverSource::Track(10))),
            RowCoverLayers {
                fallback: None,
                album: None,
                track: Some(PlaylistCoverSource::Track(10)),
            }
        );
        assert_eq!(
            cover_source_thumb_uri(PlaylistCoverSource::Album(42)),
            "!db://album/42/thumb"
        );
        assert_eq!(
            cover_source_thumb_uri(PlaylistCoverSource::Track(77)),
            "!db://track/77/thumb"
        );
        assert!(approx_eq(placeholder_glyph_size(40.0), 20.0));
        assert!(approx_eq(placeholder_glyph_size(34.0), 17.0));
    }

    #[test]
    fn subtitle_cjk_capabilities_colors_and_item_lookup_behave_truthfully() {
        assert_eq!(
            format_row_subtitle("测试歌手·超长名字", "测试专辑名称非常非常长", false),
            "测试歌手·超长名字"
        );
        assert_eq!(
            format_row_subtitle("测试歌手·超长名字", "测试专辑名称非常非常长", true),
            "测试歌手·超长名字 · 测试专辑名称非常非常长"
        );
        assert_eq!(format_row_subtitle("未知艺人", "   ", true), "未知艺人");

        let local_ok = resolve_row_capabilities(true, true, 12);
        assert!(local_ok.can_play);
        assert!(!local_ok.can_download);
        assert!(local_ok.download_is_local);
        assert!(local_ok.can_favorite);
        assert!(local_ok.can_play_next);

        let online_ok = resolve_row_capabilities(false, true, 13);
        assert!(online_ok.can_play);
        assert!(!online_ok.can_download);
        assert!(!online_ok.download_is_local);

        let deleted = resolve_row_capabilities(true, false, 0);
        assert!(!deleted.can_play);
        assert!(!deleted.can_download);
        assert!(!deleted.can_favorite);
        assert!(!deleted.can_play_next);

        // Duplicate track in playlist distinguishes rows by playlist_item_id.
        let ids = [101, 205, 309];
        assert_eq!(find_item_index_by_id(&ids, 205), Some(1));
        assert_eq!(find_item_index_by_id(&ids, 999), None);

        let dark = song_table_text_colors(true);
        assert_eq!(dark.primary_rgb, 0xF9_FBFF);
        assert_eq!(dark.secondary_rgb, 0xD4_DCE5);
        assert_eq!(dark.muted_rgb, 0xD4_DCE5);
        assert_eq!(dark.heading_rgb, 0xD4_DCE5);

        let light = song_table_text_colors(false);
        assert_eq!(light.primary_rgb, 0x20_262B);
        assert_eq!(light.secondary_rgb, 0x4E_5864);
        assert_eq!(light.muted_rgb, 0x4E_5864);
        assert_eq!(light.heading_rgb, 0x4E_5864);
    }
}
