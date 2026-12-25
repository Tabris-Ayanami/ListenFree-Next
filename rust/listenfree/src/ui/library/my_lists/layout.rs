//! Pure layout, 5-column responsive geometry, tab-indicator easing, filtering,
//! name validation, capability, and navigation-state helpers for the
//! ListenFree-style `MyListsView` page ("我的收藏").
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/MyListsPage.qml`
//! - `music_player_desktop/components/ArtworkTile.qml`
//! - `music_player_desktop/components/CoverArt.qml`
//! - `music_player_desktop/components/SegmentedTabBar.qml`
//! - `music_player_desktop/components/UiButton.qml`
//! - `music_player_desktop/components/RoundIconButton.qml`
//! - `music_player_desktop/components/AppTheme.qml`
//! - `music_player_desktop/AppShell.qml` (lines 200, 1250, 1848-1878)
//! - `src/qmlbridge/collection_service.cpp` (lines 173-206)
//!
//! Reuses shared artwork-tier sizing, corner-radius, placeholder glyph,
//! interaction scale/easing, and row-range helpers directly from
//! [`crate::ui::library::artist_view::listenfree_grid_geometry`] rather than
//! duplicating them. Kept free of `gpui`, `meliora_*`, and `cntp_i18n` imports
//! so it can be verified standalone with `rustc --edition=2024 --test -D warnings`.

use std::ops::Range;

use crate::ui::library::artist_view::listenfree_grid_geometry as grid_geo;

// ---------------------------------------------------------------------------
// QML layout constants (MyListsPage.qml, SegmentedTabBar.qml, UiButton.qml,
// RoundIconButton.qml, ArtworkTile.qml)
// ---------------------------------------------------------------------------

/// Header title block origin & typography (`MyListsPage.qml:59-62`).
pub(crate) const HEADER_TITLE_X: f32 = 32.0;
pub(crate) const HEADER_TITLE_Y: f32 = 24.0;
pub(crate) const HEADER_TITLE_SPACING: f32 = 6.0;
pub(crate) const HEADER_TITLE_FONT_SIZE: f32 = 25.0;
pub(crate) const HEADER_COUNT_FONT_SIZE: f32 = 11.0;

/// Header right action cluster (`MyListsPage.qml:64-68`).
pub(crate) const HEADER_ACTIONS_RIGHT: f32 = 32.0;
pub(crate) const HEADER_ACTIONS_Y: f32 = 29.0;
pub(crate) const HEADER_ACTIONS_GAP: f32 = 10.0;

/// Create playlist button matching `UiButton.qml` (lines 13-16, 34-43).
pub(crate) const CREATE_BUTTON_MIN_WIDTH: f32 = 76.0;
pub(crate) const CREATE_BUTTON_HEIGHT: f32 = 38.0;
pub(crate) const CREATE_BUTTON_RADIUS: f32 = 10.0;
pub(crate) const CREATE_BUTTON_ICON_SIZE: f32 = 16.0;
pub(crate) const CREATE_BUTTON_GAP: f32 = 8.0;
pub(crate) const CREATE_BUTTON_FONT_SIZE: f32 = 14.0;
pub(crate) const CREATE_BUTTON_PADDING_X: f32 = 14.0;

/// Refresh online playlist button matching `RoundIconButton.qml` (lines 14-15, 123).
pub(crate) const REFRESH_BUTTON_DIAMETER: f32 = 36.0;
pub(crate) const REFRESH_BUTTON_GLYPH_RATIO: f32 = 0.52;
pub(crate) const REFRESH_BUTTON_DISABLED_OPACITY: f32 = 0.38;

/// Segmented tab bar glass container & cells (`MyListsPage.qml:70-85`,
/// `SegmentedTabBar.qml:10-13, 21-22, 39-43, 72`).
pub(crate) const TAB_BAR_X: f32 = 32.0;
pub(crate) const TAB_BAR_Y: f32 = 82.0;
pub(crate) const TAB_BAR_WIDTH: f32 = 168.0;
pub(crate) const TAB_BAR_HEIGHT: f32 = 38.0;
pub(crate) const TAB_BAR_RADIUS: f32 = 19.0;
pub(crate) const TAB_BAR_BLUR_PX: f32 = 20.0;
pub(crate) const TAB_CELL_WIDTH: f32 = 82.0;
pub(crate) const TAB_CELL_HEIGHT: f32 = 34.0;
pub(crate) const TAB_OUTER_PADDING: f32 = 2.0;
pub(crate) const TAB_CELL_RADIUS: f32 = TAB_CELL_HEIGHT / 2.0;
pub(crate) const TAB_FONT_SIZE: f32 = 13.0;
pub(crate) const TAB_SLIDE_DURATION_MS: f32 = 220.0;
pub(crate) const TAB_SLIDE_BEZIER: [f32; 4] = [0.77, 0.0, 0.175, 1.0];

/// Grid container & 5-column responsive metrics (`MyListsPage.qml:87-95`).
pub(crate) const GRID_X: f32 = 24.0;
pub(crate) const GRID_Y: f32 = 132.0;
pub(crate) const GRID_HORIZONTAL_MARGIN: f32 = 48.0;
pub(crate) const GRID_BOTTOM_MARGIN: f32 = 96.0;
pub(crate) const GRID_COLUMNS: usize = 5;

/// `MyListsPage.qml:93-95` intermediate formula constants.
pub(crate) const PREV_TILE_WIDTH_INSET: f32 = 32.0;
pub(crate) const ROW_BUDGET_DIVISOR: f32 = 3.5;
pub(crate) const MIN_ROW_BUDGET: f32 = 120.0;
pub(crate) const PREV_TILE_HEIGHT_INSET: f32 = 48.0;

/// Parameterized `ArtworkTile.qml` vertical offsets (lines 17, 29, 36).
pub(crate) const TILE_EXTRA_HEIGHT: f32 = 43.0;
pub(crate) const TILE_TITLE_GAP: f32 = 7.0;
pub(crate) const TILE_SUBTITLE_GAP: f32 = 26.0;

/// Empty state message typography (`MyListsPage.qml:120`).
pub(crate) const EMPTY_MESSAGE_FONT_SIZE: f32 = 14.0;

/// Context menu dimensions (`MyListsPage.qml:125, 127`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const CONTEXT_MENU_WIDTH: f32 = 190.0;
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const CONTEXT_MENU_PADDING: f32 = 6.0;
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const CONTEXT_MENU_RADIUS: f32 = 12.0;

/// Create / rename popup dimensions (`MyListsPage.qml:138-145`).
pub(crate) const NAME_POPUP_WIDTH: f32 = 350.0;
pub(crate) const NAME_POPUP_HEIGHT: f32 = 160.0;
pub(crate) const NAME_POPUP_PADDING: f32 = 20.0;
pub(crate) const NAME_POPUP_SPACING: f32 = 14.0;
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const NAME_POPUP_RADIUS: f32 = 16.0;
pub(crate) const NAME_POPUP_TITLE_FONT_SIZE: f32 = 18.0;
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const NAME_FIELD_RADIUS: f32 = 8.0;

/// Initial fallback page size used only on frame 0 before the `canvas` probe
/// commits the real measured container bounds (1200-216 × 660-58).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const FALLBACK_PAGE_WIDTH: f32 = 984.0;
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const FALLBACK_PAGE_HEIGHT: f32 = 602.0;

/// Epsilon safety factor for `UniformGrid`'s `floor(width / min_item_width)`
/// column calculation (`uniform_grid.rs:34`) so floating-point rounding never
/// drops the 5-column grid down to 4 columns.
const UNIFORM_GRID_COL_EPSILON_FACTOR: f32 = 0.999;

// ---------------------------------------------------------------------------
// Tabs & navigation state (MyListsPage.qml:14-20, 41)
// ---------------------------------------------------------------------------

/// Top-level tab selection inside `MyListsPage.qml` (`collectionTab`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum CollectionTab {
    #[default]
    Playlists = 0,
    Radio = 1,
}

impl CollectionTab {
    pub(crate) const fn index(self) -> usize {
        match self {
            Self::Playlists => 0,
            Self::Radio => 1,
        }
    }

    pub(crate) const fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Radio,
            _ => Self::Playlists,
        }
    }

    pub(crate) const fn is_radio(self) -> bool {
        matches!(self, Self::Radio)
    }

    /// `MyListsPage.qml:65`: create/refresh controls are visible only on the
    /// playlists tab.
    pub(crate) const fn shows_playlist_actions(self) -> bool {
        !self.is_radio()
    }
}

/// Snapshot matching `MyListsPage.qml:15-19` (`saveNavigationState` /
/// `restoreNavigationState`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct MyListsNavigationState {
    pub(crate) tab: CollectionTab,
    pub(crate) scroll_y: f32,
}

/// Resolves the next tab and whether the grid scroll offset must reset to 0
/// (`MyListsPage.qml:41`: `onCollectionTabChanged: grid.contentY = 0`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn switch_tab_state(
    current: MyListsNavigationState,
    next_tab: CollectionTab,
) -> MyListsNavigationState {
    if current.tab == next_tab {
        current
    } else {
        MyListsNavigationState {
            tab: next_tab,
            scroll_y: 0.0,
        }
    }
}

// ---------------------------------------------------------------------------
// 5-column responsive geometry (MyListsPage.qml:87-95)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GridRect {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

/// Resolved grid & card metrics derived directly from `MyListsPage.qml:87-95`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MyListsGridLayout {
    pub(crate) page_width: f32,
    pub(crate) page_height: f32,
    pub(crate) grid_x: f32,
    pub(crate) grid_y: f32,
    pub(crate) grid_width: f32,
    pub(crate) grid_height: f32,
    pub(crate) bottom_margin: f32,
    pub(crate) columns: usize,
    pub(crate) cell_width: f32,
    pub(crate) cell_height: f32,
    pub(crate) row_budget: f32,
    pub(crate) previous_tile_size: f32,
    pub(crate) tile_size: f32,
    pub(crate) tile_height: f32,
    pub(crate) tile_offset_x: f32,
    pub(crate) corner_radius: f32,
    pub(crate) placeholder_glyph_size: f32,
    pub(crate) uniform_grid_min_item_width: f32,
}

#[inline]
fn finite_non_negative(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

/// `RoundIconButton.qml:15`: `glyphSize: diameter * .52`.
pub(crate) const fn refresh_button_glyph_size() -> f32 {
    REFRESH_BUTTON_DIAMETER * REFRESH_BUTTON_GLYPH_RATIO
}

/// `ArtworkTile.qml:17`: `height: size + 43`.
pub(crate) fn tile_height(tile_size: f32) -> f32 {
    finite_non_negative(tile_size) + TILE_EXTRA_HEIGHT
}

/// `ArtworkTile.qml:29`: `y: tile.size + 7`.
pub(crate) fn tile_title_y(tile_size: f32) -> f32 {
    finite_non_negative(tile_size) + TILE_TITLE_GAP
}

/// `ArtworkTile.qml:36`: `y: tile.size + 26`.
pub(crate) fn tile_subtitle_y(tile_size: f32) -> f32 {
    finite_non_negative(tile_size) + TILE_SUBTITLE_GAP
}

/// Computes `UniformGrid`'s `min_item_width` so `floor(grid_width / min_item_width)`
/// locks to `GRID_COLUMNS` (5) for all widths `>= 5.0` without floating-point drift.
pub(crate) fn uniform_grid_min_item_width(grid_width: f32) -> f32 {
    let width = finite_non_negative(grid_width);
    if width <= 0.0 {
        return 1.0;
    }
    ((width / GRID_COLUMNS as f32) * UNIFORM_GRID_COL_EPSILON_FACTOR).max(1.0)
}

/// Replicates `uniform_grid.rs:34` column selection (`gap == 0.0`) for verification.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn uniform_grid_columns_for_width(grid_width: f32, min_item_width: f32) -> usize {
    let width = finite_non_negative(grid_width);
    let min_w = finite_non_negative(min_item_width).max(1.0);
    (width / min_w).floor().max(1.0) as usize
}

/// Computes exact `MyListsPage.qml:87-95` 5-column responsive geometry, clamping
/// ultra-narrow, zero, negative, and non-finite dimensions to avoid negative sizes.
pub(crate) fn compute_my_lists_grid_layout(page_width: f32, page_height: f32) -> MyListsGridLayout {
    let page_w = finite_non_negative(page_width);
    let page_h = finite_non_negative(page_height);
    let grid_width = (page_w - GRID_HORIZONTAL_MARGIN).max(0.0);
    let grid_height = (page_h - GRID_Y).max(0.0);
    let cell_width = grid_width / GRID_COLUMNS as f32;

    // MyListsPage.qml:93-95:
    //   rowBudget = Math.max(120, (height - bottomMargin) / 3.5)
    //   previousTileSize = Math.min(cellWidth - 32, rowBudget - 48)
    //   tileSize = cellWidth - (cellWidth - previousTileSize) / 3
    //   cellHeight = tileSize + 43 + Math.max(0, rowBudget - previousTileSize - 43) / 3
    // The trailing `.max(0.0)` on `previous_tile_size` only triggers when
    // `cell_width < 32.0` (`page_width < 208.0`), preventing negative card sizes.
    let usable_height = (grid_height - GRID_BOTTOM_MARGIN).max(0.0);
    let row_budget = (usable_height / ROW_BUDGET_DIVISOR).max(MIN_ROW_BUDGET);
    let previous_tile_size = (cell_width - PREV_TILE_WIDTH_INSET)
        .min(row_budget - PREV_TILE_HEIGHT_INSET)
        .max(0.0);
    let tile_size = (cell_width - (cell_width - previous_tile_size) / 3.0)
        .max(0.0)
        .min(cell_width);
    let extra_row_space = (row_budget - previous_tile_size - TILE_EXTRA_HEIGHT).max(0.0) / 3.0;
    let resolved_tile_height = tile_height(tile_size);
    let cell_height = resolved_tile_height + extra_row_space;
    let tile_offset_x = ((cell_width - tile_size) / 2.0).max(0.0);

    MyListsGridLayout {
        page_width: page_w,
        page_height: page_h,
        grid_x: GRID_X,
        grid_y: GRID_Y,
        grid_width,
        grid_height,
        bottom_margin: GRID_BOTTOM_MARGIN,
        columns: GRID_COLUMNS,
        cell_width,
        cell_height,
        row_budget,
        previous_tile_size,
        tile_size,
        tile_height: resolved_tile_height,
        tile_offset_x,
        corner_radius: grid_geo::tile_corner_radius(tile_size, false),
        placeholder_glyph_size: grid_geo::placeholder_glyph_size(tile_size),
        uniform_grid_min_item_width: uniform_grid_min_item_width(grid_width),
    }
}

/// Number of virtualized rows needed for `item_count` cards at `columns`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn row_count(item_count: usize, columns: usize) -> usize {
    grid_geo::row_count(item_count, columns)
}

/// Item indices rendered in virtualized `row_index`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn row_item_range(row_index: usize, item_count: usize, columns: usize) -> Range<usize> {
    grid_geo::row_item_range(row_index, item_count, columns)
}

/// `GridView.contentHeight` excluding `bottomMargin`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn total_content_height(item_count: usize, layout: &MyListsGridLayout) -> f32 {
    row_count(item_count, layout.columns) as f32 * layout.cell_height
}

/// Scrollable span including `bottomMargin: 96` clearance above the floating island.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn total_scrollable_height(item_count: usize, layout: &MyListsGridLayout) -> f32 {
    let content = total_content_height(item_count, layout);
    if content > 0.0 {
        content + layout.bottom_margin
    } else {
        0.0
    }
}

/// Grid-local rectangle for cell `index`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn cell_rect(
    layout: &MyListsGridLayout,
    index: usize,
    item_count: usize,
) -> Option<GridRect> {
    if index >= item_count {
        return None;
    }
    let cols = layout.columns.max(1);
    let row = index / cols;
    let col = index % cols;
    Some(GridRect {
        x: col as f32 * layout.cell_width,
        y: row as f32 * layout.cell_height,
        width: layout.cell_width,
        height: layout.cell_height,
    })
}

/// Grid-local rectangle for the centered `ArtworkTile` inside cell `index`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn tile_rect(
    layout: &MyListsGridLayout,
    index: usize,
    item_count: usize,
) -> Option<GridRect> {
    let cell = cell_rect(layout, index, item_count)?;
    Some(GridRect {
        x: cell.x + layout.tile_offset_x,
        y: cell.y,
        width: layout.tile_size,
        height: layout.tile_height,
    })
}

/// Grid-local rectangle for the square cover image inside cell `index`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn artwork_rect(
    layout: &MyListsGridLayout,
    index: usize,
    item_count: usize,
) -> Option<GridRect> {
    let tile = tile_rect(layout, index, item_count)?;
    Some(GridRect {
        x: tile.x,
        y: tile.y,
        width: layout.tile_size,
        height: layout.tile_size,
    })
}

/// Clamps scroll restoration within `[0, max(0, content - viewport + bottomMargin)]`.
pub(crate) fn clamp_navigation_scroll(
    saved_offset: f32,
    item_count: usize,
    layout: &MyListsGridLayout,
) -> f32 {
    grid_geo::clamp_scroll_offset(
        saved_offset,
        total_content_height(item_count, layout),
        layout.grid_height,
        layout.bottom_margin,
    )
}

// ---------------------------------------------------------------------------
// SegmentedTabBar indicator easing (SegmentedTabBar.qml:40-44)
// ---------------------------------------------------------------------------

#[inline]
fn cubic_bezier_sample(p1: f32, p2: f32, u: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

/// Evaluates CSS/QML `Easing.BezierSpline` curve `(x1, y1, x2, y2)` at `t`.
pub(crate) fn ease_cubic_bezier(t: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if !t.is_finite() {
        return 1.0;
    }
    let target_x = t.clamp(0.0, 1.0);
    if target_x <= 0.0 {
        return 0.0;
    }
    if target_x >= 1.0 {
        return 1.0;
    }
    // `cubic_bezier_sample(x1, x2, u)` is strictly monotonic on [0, 1] for
    // valid easing control points in [0, 1]; bisection converges cleanly.
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if cubic_bezier_sample(x1, x2, mid) < target_x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    cubic_bezier_sample(y1, y2, 0.5 * (lo + hi)).clamp(0.0, 1.0)
}

/// Advances the segmented tab indicator using `SegmentedTabBar.qml`'s 220ms
/// `[0.77, 0.0, 0.175, 1.0]` BezierSpline curve. Returns `(progress, finished)`.
pub(crate) fn interpolate_tab_indicator(
    from: f32,
    to: f32,
    elapsed_ms: f32,
    duration_ms: f32,
    reduced_motion: bool,
) -> (f32, bool) {
    if reduced_motion
        || !from.is_finite()
        || !to.is_finite()
        || !elapsed_ms.is_finite()
        || !duration_ms.is_finite()
        || duration_ms <= 0.0
        || elapsed_ms >= duration_ms
    {
        return (to, true);
    }
    let t = (elapsed_ms.max(0.0) / duration_ms).clamp(0.0, 1.0);
    let eased = ease_cubic_bezier(
        t,
        TAB_SLIDE_BEZIER[0],
        TAB_SLIDE_BEZIER[1],
        TAB_SLIDE_BEZIER[2],
        TAB_SLIDE_BEZIER[3],
    );
    let next = from + (to - from) * eased;
    if t >= 1.0 || (next - to).abs() <= 0.0005 {
        (to, true)
    } else {
        (next, false)
    }
}

/// Horizontal pixel offset of the active pill inside the 168×38 tab bar.
pub(crate) fn tab_indicator_x(progress: f32) -> f32 {
    let p = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    TAB_OUTER_PADDING + p * TAB_CELL_WIDTH
}

// ---------------------------------------------------------------------------
// Filtering, empty state, validation & system-playlist protection
// ---------------------------------------------------------------------------

/// Matches `MyListsPage.qml:26-28` visible text filtering across display title,
/// raw stored name, and subtitle. Full per-track search is deferred until a
/// lightweight index/query is wired by #36.
pub(crate) fn matches_playlist_filter(
    display_title: &str,
    raw_name: &str,
    subtitle: &str,
    filter_text: &str,
) -> bool {
    let term = filter_text.trim();
    if term.is_empty() {
        return true;
    }
    let needle = term.to_lowercase();
    format!("{display_title} {subtitle}")
        .to_lowercase()
        .contains(&needle)
        || format!("{raw_name} {subtitle}")
            .to_lowercase()
            .contains(&needle)
}

/// Empty-state priority for `MyListsView`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EmptyStateKind {
    LoadFailed,
    RadioUnavailable,
    NoRadioFavorites,
    NoSearchMatch,
    NoPlaylists,
}

/// Radio tab reads the real directory favorite store independently of local
/// playlist loading. A corrupt store is never described as an empty one.
pub(crate) fn resolve_radio_empty_state(
    visible_count: usize, load_failed: bool, filter_text: &str,
) -> Option<EmptyStateKind> {
    if load_failed { return Some(EmptyStateKind::LoadFailed); }
    if visible_count > 0 { return None; }
    if filter_text.trim().is_empty() { Some(EmptyStateKind::NoRadioFavorites) }
    else { Some(EmptyStateKind::NoSearchMatch) }
}

/// Resolves which empty-state message should show centered in the grid.
pub(crate) fn resolve_empty_state(
    tab: CollectionTab,
    visible_count: usize,
    load_failed: bool,
    filter_text: &str,
) -> Option<EmptyStateKind> {
    if tab.is_radio() {
        return Some(EmptyStateKind::RadioUnavailable);
    }
    if load_failed && visible_count == 0 {
        return Some(EmptyStateKind::LoadFailed);
    }
    if visible_count > 0 {
        return None;
    }
    if !filter_text.trim().is_empty() {
        Some(EmptyStateKind::NoSearchMatch)
    } else {
        Some(EmptyStateKind::NoPlaylists)
    }
}

/// Result of validating create/rename input (`MyListsPage.qml:145`,
/// `collection_service.cpp:175, 191`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PlaylistNameValidation {
    Valid(String),
    Empty,
}

pub(crate) fn validate_playlist_name(raw: &str) -> PlaylistNameValidation {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        PlaylistNameValidation::Empty
    } else {
        PlaylistNameValidation::Valid(trimmed.to_string())
    }
}

/// Context-menu actions permitted for a playlist entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PlaylistMenuCapabilities {
    pub(crate) can_open: bool,
    pub(crate) can_refresh_online: bool,
    pub(crate) can_rename: bool,
    pub(crate) can_remove: bool,
}

/// System playlists (such as Liked Songs) remain openable but cannot be renamed
/// or deleted. Online refresh stays unavailable for local SQLite playlists.
pub(crate) const fn playlist_menu_capabilities(is_system: bool) -> PlaylistMenuCapabilities {
    PlaylistMenuCapabilities {
        can_open: true,
        can_refresh_online: false,
        can_rename: !is_system,
        can_remove: !is_system,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn constants_match_pinned_qml_reference() {
        assert_eq!(HEADER_TITLE_X, 32.0);
        assert_eq!(HEADER_TITLE_Y, 24.0);
        assert_eq!(HEADER_TITLE_SPACING, 6.0);
        assert_eq!(HEADER_TITLE_FONT_SIZE, 25.0);
        assert_eq!(HEADER_COUNT_FONT_SIZE, 11.0);
        assert_eq!(HEADER_ACTIONS_RIGHT, 32.0);
        assert_eq!(HEADER_ACTIONS_Y, 29.0);
        assert_eq!(HEADER_ACTIONS_GAP, 10.0);

        assert_eq!(CREATE_BUTTON_MIN_WIDTH, 76.0);
        assert_eq!(CREATE_BUTTON_HEIGHT, 38.0);
        assert_eq!(CREATE_BUTTON_RADIUS, 10.0);
        assert_eq!(CREATE_BUTTON_ICON_SIZE, 16.0);
        assert_eq!(CREATE_BUTTON_GAP, 8.0);
        assert_eq!(CREATE_BUTTON_FONT_SIZE, 14.0);

        assert_eq!(REFRESH_BUTTON_DIAMETER, 36.0);
        assert!(approx_eq(refresh_button_glyph_size(), 18.72, 0.001));
        assert!(approx_eq(REFRESH_BUTTON_DISABLED_OPACITY, 0.38, 0.001));

        assert_eq!(TAB_BAR_X, 32.0);
        assert_eq!(TAB_BAR_Y, 82.0);
        assert_eq!(TAB_BAR_WIDTH, 168.0);
        assert_eq!(TAB_BAR_HEIGHT, 38.0);
        assert_eq!(TAB_BAR_RADIUS, 19.0);
        assert_eq!(TAB_CELL_WIDTH, 82.0);
        assert_eq!(TAB_CELL_HEIGHT, 34.0);
        assert_eq!(TAB_OUTER_PADDING, 2.0);
        assert_eq!(
            TAB_CELL_WIDTH * 2.0 + TAB_OUTER_PADDING * 2.0,
            TAB_BAR_WIDTH
        );
        assert_eq!(TAB_CELL_HEIGHT + TAB_OUTER_PADDING * 2.0, TAB_BAR_HEIGHT);
        assert_eq!(TAB_CELL_RADIUS, 17.0);
        assert_eq!(TAB_FONT_SIZE, 13.0);
        assert_eq!(TAB_SLIDE_DURATION_MS, 220.0);
        assert_eq!(TAB_SLIDE_BEZIER, [0.77, 0.0, 0.175, 1.0]);

        assert_eq!(GRID_X, 24.0);
        assert_eq!(GRID_Y, 132.0);
        assert_eq!(GRID_HORIZONTAL_MARGIN, 48.0);
        assert_eq!(GRID_BOTTOM_MARGIN, 96.0);
        assert_eq!(GRID_COLUMNS, 5);
        assert_eq!(TILE_EXTRA_HEIGHT, 43.0);
        assert_eq!(TILE_TITLE_GAP, 7.0);
        assert_eq!(TILE_SUBTITLE_GAP, 26.0);
        assert_eq!(EMPTY_MESSAGE_FONT_SIZE, 14.0);
        assert_eq!(CONTEXT_MENU_WIDTH, 190.0);
        assert_eq!(CONTEXT_MENU_PADDING, 6.0);
        assert_eq!(CONTEXT_MENU_RADIUS, 12.0);
        assert_eq!(NAME_POPUP_WIDTH, 350.0);
        assert_eq!(NAME_POPUP_HEIGHT, 160.0);
        assert_eq!(NAME_POPUP_PADDING, 20.0);
        assert_eq!(NAME_POPUP_SPACING, 14.0);
        assert_eq!(NAME_POPUP_RADIUS, 16.0);
        assert_eq!(NAME_POPUP_TITLE_FONT_SIZE, 18.0);
        assert_eq!(NAME_FIELD_RADIUS, 8.0);
    }

    #[test]
    fn exact_qml_five_column_formulas_for_target_viewports() {
        // Test both full window sizes (800×600, 1000×660, 2560×1600) and
        // realistic content-area sizes with the 216px sidebar and 58px toolbar.
        let cases = [
            (800.0_f32, 600.0_f32),
            (584.0, 542.0),
            (1000.0, 660.0),
            (784.0, 602.0),
            (2560.0, 1600.0),
            (2344.0, 1542.0),
        ];

        for (w, h) in cases {
            let layout = compute_my_lists_grid_layout(w, h);
            let qml_grid_w = w - 48.0;
            let qml_grid_h = h - 132.0;
            let qml_cell_w = qml_grid_w / 5.0;
            let qml_budget = 120.0_f32.max((qml_grid_h - 96.0) / 3.5);
            let qml_prev = (qml_cell_w - 32.0).min(qml_budget - 48.0);
            let qml_tile = qml_cell_w - (qml_cell_w - qml_prev) / 3.0;
            let qml_cell_h = qml_tile + 43.0 + (qml_budget - qml_prev - 43.0).max(0.0) / 3.0;

            assert_eq!(layout.columns, 5);
            assert!(approx_eq(layout.grid_width, qml_grid_w, 0.001));
            assert!(approx_eq(layout.grid_height, qml_grid_h, 0.001));
            assert!(approx_eq(layout.cell_width, qml_cell_w, 0.001));
            assert!(approx_eq(layout.row_budget, qml_budget, 0.001));
            assert!(approx_eq(layout.previous_tile_size, qml_prev, 0.001));
            assert!(approx_eq(layout.tile_size, qml_tile, 0.001));
            assert!(approx_eq(layout.tile_height, qml_tile + 43.0, 0.001));
            assert!(approx_eq(layout.cell_height, qml_cell_h, 0.001));
            assert!(approx_eq(layout.corner_radius, qml_tile / 10.0, 0.001));
            assert!(approx_eq(
                tile_title_y(layout.tile_size),
                qml_tile + 7.0,
                0.001
            ));
            assert!(approx_eq(
                tile_subtitle_y(layout.tile_size),
                qml_tile + 26.0,
                0.001
            ));
            assert_eq!(
                uniform_grid_columns_for_width(
                    layout.grid_width,
                    layout.uniform_grid_min_item_width
                ),
                5
            );
        }

        // Spot-check concrete expected numbers at 800×600, 1000×660, 2560×1600.
        let l800 = compute_my_lists_grid_layout(800.0, 600.0);
        assert!(approx_eq(l800.cell_width, 150.4, 0.01));
        assert!(approx_eq(l800.previous_tile_size, 72.0, 0.01));
        assert!(approx_eq(l800.tile_size, 124.267, 0.01));
        assert!(approx_eq(l800.cell_height, 168.933, 0.01));

        let l1000 = compute_my_lists_grid_layout(1000.0, 660.0);
        assert!(approx_eq(l1000.cell_width, 190.4, 0.01));
        assert!(approx_eq(l1000.previous_tile_size, 75.429, 0.01));
        assert!(approx_eq(l1000.tile_size, 152.076, 0.01));
        assert!(approx_eq(l1000.cell_height, 196.743, 0.01));

        let l2560 = compute_my_lists_grid_layout(2560.0, 1600.0);
        assert!(approx_eq(l2560.cell_width, 502.4, 0.01));
        assert!(approx_eq(l2560.previous_tile_size, 344.0, 0.01));
        assert!(approx_eq(l2560.tile_size, 449.6, 0.01));
        assert!(approx_eq(l2560.cell_height, 494.267, 0.01));
    }

    #[test]
    fn narrow_and_degenerate_viewports_never_produce_negative_or_nan_sizes() {
        let cases = [
            (208.0, 300.0), // cell_width == 32.0 exact boundary
            (200.0, 300.0), // cell_width < 32.0
            (160.0, 132.0), // zero grid height
            (53.0, 100.0),  // grid_width == 5.0
            (50.0, 50.0),   // grid_width == 2.0
            (0.0, 0.0),
            (-100.0, -50.0),
            (f32::NAN, 600.0),
            (800.0, f32::NAN),
            (f32::INFINITY, f32::NEG_INFINITY),
        ];

        for (w, h) in cases {
            let layout = compute_my_lists_grid_layout(w, h);
            assert!(layout.grid_width.is_finite() && layout.grid_width >= 0.0);
            assert!(layout.grid_height.is_finite() && layout.grid_height >= 0.0);
            assert!(layout.cell_width.is_finite() && layout.cell_width >= 0.0);
            assert!(layout.cell_height.is_finite() && layout.cell_height >= TILE_EXTRA_HEIGHT);
            assert!(layout.previous_tile_size.is_finite() && layout.previous_tile_size >= 0.0);
            assert!(layout.tile_size.is_finite() && layout.tile_size >= 0.0);
            assert!(layout.tile_size <= layout.cell_width + 0.0001);
            assert!(layout.tile_height.is_finite() && layout.tile_height >= TILE_EXTRA_HEIGHT);
            assert!(layout.tile_offset_x.is_finite() && layout.tile_offset_x >= 0.0);
            assert!(layout.corner_radius.is_finite() && layout.corner_radius >= 0.0);
            assert!(
                layout.placeholder_glyph_size.is_finite() && layout.placeholder_glyph_size >= 0.0
            );
            assert!(
                layout.uniform_grid_min_item_width.is_finite()
                    && layout.uniform_grid_min_item_width >= 1.0
            );
        }
    }

    #[test]
    fn uniform_grid_min_item_width_locks_five_columns_across_widths() {
        for width in [
            5.0_f32, 5.01, 10.0, 50.0, 100.0, 159.9, 160.0, 536.0, 752.0, 952.0, 1234.5, 2296.0,
            2512.0, 3840.0, 10000.0,
        ] {
            let min_w = uniform_grid_min_item_width(width);
            assert_eq!(
                uniform_grid_columns_for_width(width, min_w),
                5,
                "width={width}, min_w={min_w}"
            );
        }
    }

    #[test]
    fn rects_empty_and_large_playlist_collection_virtualization() {
        let layout = compute_my_lists_grid_layout(1000.0, 660.0);
        assert_eq!(row_count(0, layout.columns), 0);
        assert_eq!(row_item_range(0, 0, layout.columns), 0..0);
        assert_eq!(total_content_height(0, &layout), 0.0);
        assert_eq!(total_scrollable_height(0, &layout), 0.0);
        assert_eq!(cell_rect(&layout, 0, 0), None);
        assert_eq!(clamp_navigation_scroll(500.0, 0, &layout), 0.0);

        // First tile sits at top of column 0, horizontally centered.
        let t0 = tile_rect(&layout, 0, 7).unwrap();
        let a0 = artwork_rect(&layout, 0, 7).unwrap();
        assert!(approx_eq(t0.x, layout.tile_offset_x, 0.001));
        assert_eq!(t0.y, 0.0);
        assert_eq!(a0.width, layout.tile_size);
        assert_eq!(a0.height, layout.tile_size);
        assert_eq!(row_count(7, layout.columns), 2);
        assert_eq!(row_item_range(1, 7, layout.columns), 5..7);

        let total = total_scrollable_height(7, &layout);
        assert!(approx_eq(total, 2.0 * layout.cell_height + 96.0, 0.001));
        assert_eq!(
            clamp_navigation_scroll(1000.0, 20, &layout),
            (4.0 * layout.cell_height - layout.grid_height + layout.bottom_margin).max(0.0)
        );
    }

    #[test]
    fn tab_indicator_easing_and_navigation_state_match_qml() {
        assert_eq!(CollectionTab::from_index(0), CollectionTab::Playlists);
        assert_eq!(CollectionTab::from_index(1), CollectionTab::Radio);
        assert_eq!(CollectionTab::from_index(99), CollectionTab::Playlists);
        assert!(CollectionTab::Playlists.shows_playlist_actions());
        assert!(!CollectionTab::Radio.shows_playlist_actions());

        let initial = MyListsNavigationState {
            tab: CollectionTab::Playlists,
            scroll_y: 240.0,
        };
        assert_eq!(switch_tab_state(initial, CollectionTab::Playlists), initial);
        assert_eq!(
            switch_tab_state(initial, CollectionTab::Radio),
            MyListsNavigationState {
                tab: CollectionTab::Radio,
                scroll_y: 0.0,
            }
        );

        assert_eq!(tab_indicator_x(0.0), 2.0);
        assert_eq!(tab_indicator_x(1.0), 84.0);
        assert_eq!(tab_indicator_x(f32::NAN), 2.0);

        // Exact samples for cubic-bezier(0.77, 0.0, 0.175, 1.0)
        // (verified independently: 0.2 -> 0.030531, 0.5 -> 0.595971, 0.8 -> 0.974362).
        assert_eq!(ease_cubic_bezier(0.0, 0.77, 0.0, 0.175, 1.0), 0.0);
        assert_eq!(ease_cubic_bezier(1.0, 0.77, 0.0, 0.175, 1.0), 1.0);
        let mid = ease_cubic_bezier(0.5, 0.77, 0.0, 0.175, 1.0);
        assert!(approx_eq(mid, 0.595971, 0.001));
        let early = ease_cubic_bezier(0.2, 0.77, 0.0, 0.175, 1.0);
        let late = ease_cubic_bezier(0.8, 0.77, 0.0, 0.175, 1.0);
        assert!(approx_eq(early, 0.030531, 0.001));
        assert!(approx_eq(late, 0.974362, 0.001));

        let (p, done) = interpolate_tab_indicator(0.0, 1.0, 110.0, 220.0, false);
        assert!(!done && approx_eq(p, 0.595971, 0.001));
        assert_eq!(
            interpolate_tab_indicator(0.0, 1.0, 10.0, 220.0, true),
            (1.0, true)
        );
        assert_eq!(
            interpolate_tab_indicator(0.0, 1.0, 220.0, 220.0, false),
            (1.0, true)
        );
    }

    #[test]
    fn filtering_empty_states_validation_and_system_playlist_guards() {
        assert!(matches_playlist_filter(
            "喜欢的歌曲",
            "Liked Songs",
            "3 首歌曲",
            ""
        ));
        assert!(matches_playlist_filter(
            "喜欢的歌曲",
            "Liked Songs",
            "3 首歌曲",
            "   "
        ));
        assert!(matches_playlist_filter(
            "喜欢的歌曲",
            "Liked Songs",
            "3 首歌曲",
            " liked "
        ));
        assert!(matches_playlist_filter(
            "夜航西飞",
            "夜航西飞",
            "12 首歌曲",
            "夜航"
        ));
        assert!(matches_playlist_filter(
            "Chill Mix",
            "Chill Mix",
            "42 tracks",
            "42"
        ));
        assert!(!matches_playlist_filter(
            "Chill Mix",
            "Chill Mix",
            "42 tracks",
            "jazz"
        ));

        assert_eq!(
            resolve_empty_state(CollectionTab::Radio, 0, false, ""),
            Some(EmptyStateKind::RadioUnavailable)
        );
        assert_eq!(
            resolve_empty_state(CollectionTab::Radio, 0, false, "fm"),
            Some(EmptyStateKind::RadioUnavailable)
        );
        assert_eq!(
            resolve_empty_state(CollectionTab::Playlists, 0, true, ""),
            Some(EmptyStateKind::LoadFailed)
        );
        assert_eq!(
            resolve_empty_state(CollectionTab::Playlists, 0, false, "abc"),
            Some(EmptyStateKind::NoSearchMatch)
        );
        assert_eq!(
            resolve_empty_state(CollectionTab::Playlists, 0, false, "  "),
            Some(EmptyStateKind::NoPlaylists)
        );
        assert_eq!(
            resolve_empty_state(CollectionTab::Playlists, 3, false, ""),
            None
        );

        assert_eq!(validate_playlist_name(""), PlaylistNameValidation::Empty);
        assert_eq!(
            validate_playlist_name("   \t\n "),
            PlaylistNameValidation::Empty
        );
        assert_eq!(
            validate_playlist_name("  通勤歌单 \n"),
            PlaylistNameValidation::Valid("通勤歌单".to_string())
        );

        assert_eq!(
            playlist_menu_capabilities(true),
            PlaylistMenuCapabilities {
                can_open: true,
                can_refresh_online: false,
                can_rename: false,
                can_remove: false,
            }
        );
        assert_eq!(
            playlist_menu_capabilities(false),
            PlaylistMenuCapabilities {
                can_open: true,
                can_refresh_online: false,
                can_rename: true,
                can_remove: true,
            }
        );
    }

    #[test]
    fn reuses_shared_artwork_motion_and_tier_sizing() {
        let mut hover = grid_geo::TileInteractionState::default();
        assert_eq!(grid_geo::target_tile_scale(hover), 1.0);
        hover.hovered = true;
        assert_eq!(grid_geo::target_tile_scale(hover), 1.025);
        hover.pressed = true;
        assert_eq!(grid_geo::target_tile_scale(hover), 0.96);

        let (mid, done) = grid_geo::interpolate_tile_scale(1.0, 0.96, 75.0, 150.0);
        assert!(!done);
        assert!(approx_eq(mid, 0.965, 0.001));
        assert_eq!(grid_geo::artwork_pixels_for_tile(124.27, 1.25), 160);
        assert_eq!(grid_geo::artwork_pixels_for_tile(152.08, 1.0), 320);
        assert_eq!(grid_geo::artwork_pixels_for_tile(449.6, 1.0), 640);
    }
}


#[cfg(test)]
#[test]
fn real_radio_favorites_have_original_empty_and_filter_states() {
    assert_eq!(resolve_radio_empty_state(3,false,""),None);
    assert_eq!(resolve_radio_empty_state(0,false,""),Some(EmptyStateKind::NoRadioFavorites));
    assert_eq!(resolve_radio_empty_state(0,false,"jazz"),Some(EmptyStateKind::NoSearchMatch));
    assert_eq!(resolve_radio_empty_state(0,true,""),Some(EmptyStateKind::LoadFailed));
}
