//! Pure layout, virtualization, scroll-restoration, filtering, artwork, and
//! interaction-motion helpers for the ListenFree-style `ArtistView` grid.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/LibraryPage.qml` (lines 11-15, 66-76, 95-115, 170-188, 451-496)
//! - `music_player_desktop/components/ArtworkTile.qml`
//! - `music_player_desktop/components/CoverArt.qml`
//! - `music_player_desktop/components/AppTheme.qml`
//! - `music_player_desktop/components/ScrollPosition.qml`
//! - `src/qmlbridge/portable_session.cpp` (lines 81-131)
//!
//! Boundary note:
//! - `AppShell.qml` lines 136-137 and 579-609 coordinate a shared
//!   `collectionMorph` overlay when opening an Artist detail view (waiting for
//!   `detailLoader.status === Loader.Ready` since `collectionMorphUsesGrid` is
//!   false for artists). Rust/GPUI does not yet expose that shared overlay, so
//!   card activation should route through `ViewSwitchMessage::Artist(id)`
//!   without fabricating a fake transition.
//! - Kept free of `gpui`, `meliora_*`, and `cntp_i18n` imports so it can be
//!   verified directly with `rustc --edition 2024 --test -D warnings`.

use std::ops::Range;

// ---------------------------------------------------------------------------
// QML layout constants (LibraryPage.qml, ArtworkTile.qml, CoverArt.qml)
// ---------------------------------------------------------------------------

/// `artistGrid.x: 24` (`LibraryPage.qml:455`).
pub(crate) const GRID_X: f32 = 24.0;
/// `artistGrid.y: 100` (`LibraryPage.qml:455`).
pub(crate) const GRID_Y: f32 = 100.0;
/// `artistGrid.width: parent.width - 48` (`LibraryPage.qml:455`).
pub(crate) const GRID_HORIZONTAL_MARGIN: f32 = 48.0;
/// `artistGrid.bottomMargin: 96` (`LibraryPage.qml:456`).
pub(crate) const GRID_BOTTOM_MARGIN: f32 = 96.0;

/// Fixed artwork square side length (`LibraryPage.qml:460`: `tileSize: 132`).
pub(crate) const TILE_SIZE: f32 = 132.0;
/// Minimum horizontal stride divisor (`LibraryPage.qml:458`: `Math.floor(width / 157)`).
pub(crate) const CELL_MIN_WIDTH: f32 = 157.0;
/// Grid row height (`LibraryPage.qml:459`: `cellHeight: tileSize + 46`).
pub(crate) const CELL_HEIGHT: f32 = TILE_SIZE + 46.0;
/// Delegate tile height (`ArtworkTile.qml:17`: `height: size + 43`).
pub(crate) const TILE_HEIGHT: f32 = TILE_SIZE + 43.0;
/// Artists use rounded square artwork, NOT circular portraits (`LibraryPage.qml:480`: `portrait: false`).
pub(crate) const PORTRAIT_DEFAULT: bool = false;
/// Square artwork corner radius (`ArtworkTile.qml:25`: `portrait ? width/2 : width/10`).
pub(crate) const TILE_CORNER_RADIUS: f32 = TILE_SIZE / 10.0;
/// Default artwork decode size hint (`ArtworkTile.qml:11`: `sourcePixelSize: 320`).
pub(crate) const TILE_SOURCE_PIXEL_SIZE: u32 = 320;
/// Bare placeholder surface color (`CoverArt.qml:74`: `#8597a5`).
pub(crate) const PLACEHOLDER_COLOR_ARGB: u32 = 0xFF85_97A5;
/// Placeholder glyph max dimension (`CoverArt.qml:75`: `Math.min(30, parent.width * 0.5)`).
pub(crate) const PLACEHOLDER_GLYPH_MAX_SIZE: f32 = 30.0;
/// Placeholder glyph ratio (`CoverArt.qml:75`).
pub(crate) const PLACEHOLDER_GLYPH_RATIO: f32 = 0.5;
/// Placeholder music glyph tint (`CoverArt.qml:75`: `#e0ffffff`).
pub(crate) const PLACEHOLDER_GLYPH_COLOR_ARGB: u32 = 0xE0FF_FFFF;

/// Page title position & typography (`LibraryPage.qml:171-178`).
pub(crate) const HEADER_TITLE_X: f32 = 38.0;
pub(crate) const HEADER_TITLE_Y: f32 = 18.0;
pub(crate) const HEADER_TITLE_FONT_SIZE: f32 = 24.0;
pub(crate) const HEADER_TITLE_TEXT: &str = "艺术家";
/// Grid-mode subtitle vertical gap below title (`LibraryPage.qml:182-187`).
pub(crate) const HEADER_SUBTITLE_GAP_Y: f32 = 6.0;
pub(crate) const HEADER_SUBTITLE_FONT_SIZE: f32 = 12.0;

/// Tile title & subtitle placement/typography (`ArtworkTile.qml:28-40`).
pub(crate) const TILE_TITLE_Y: f32 = TILE_SIZE + 7.0;
pub(crate) const TILE_TITLE_FONT_SIZE: f32 = 13.0;
pub(crate) const TILE_SUBTITLE_Y: f32 = TILE_SIZE + 26.0;
pub(crate) const TILE_SUBTITLE_FONT_SIZE: f32 = 10.0;

/// Empty search message font size (`LibraryPage.qml:494`).
pub(crate) const EMPTY_SEARCH_FONT_SIZE: f32 = 16.0;

/// Fallback artist name matching `portable_session.cpp:103`.
pub(crate) const UNKNOWN_ARTIST_NAME: &str = "未知艺术家";

/// Interaction scales & transition timing (`ArtworkTile.qml:18-19`, `AppTheme.qml:80-86`).
pub(crate) const SCALE_REST: f32 = 1.0;
pub(crate) const SCALE_HOVER: f32 = 1.025;
pub(crate) const SCALE_PRESSED: f32 = 0.96;
pub(crate) const INTERACTION_DURATION_MS: f32 = 150.0;
pub(crate) const MOTION_SCALE_ELEGANT: f32 = 1.0;
pub(crate) const MOTION_SCALE_BRIGHT: f32 = 0.72;

/// `ScrollPosition.qml:50` debounced persistence delay.
pub(crate) const SCROLL_SAVE_DEBOUNCE_MS: u64 = 250;

/// Shell sidebar widths matching `AppShell.qml:237` (for content-area calculations).
pub(crate) const SIDEBAR_EXPANDED_WIDTH: f32 = 216.0;
pub(crate) const SIDEBAR_COLLAPSED_WIDTH: f32 = 76.0;
/// Regular queue drawer width matching `AppShell.qml:1540`.
pub(crate) const QUEUE_REGULAR_WIDTH: f32 = 390.0;
/// Current Rust workspace default queue width (`storage_data.rs:42`).
pub(crate) const QUEUE_RUST_DEFAULT_WIDTH: f32 = 275.0;

// ---------------------------------------------------------------------------
// Geometry & virtualization structures
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GridRect {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl GridRect {
    /// Translates a grid-local rectangle into `LibraryPage` coordinates.
    pub(crate) fn to_page_coords(self, layout: &ArtistGridLayout) -> Self {
        Self {
            x: self.x + layout.grid_x,
            y: self.y + layout.grid_y,
            width: self.width,
            height: self.height,
        }
    }
}

/// Complete resolved grid metrics derived directly from `LibraryPage.qml`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ArtistGridLayout {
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
    pub(crate) tile_size: f32,
    pub(crate) tile_height: f32,
    pub(crate) tile_offset_x: f32,
    pub(crate) corner_radius: f32,
    pub(crate) cache_buffer_px: f32,
    pub(crate) display_margin_px: f32,
}

/// Row ranges to paint and prefetch for virtualized rendering (`uniform_list`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VisibleRowWindow {
    /// Visible viewport plus `displayMarginBeginning/End` (`cellHeight` = 1 row).
    pub(crate) paint_range: Range<usize>,
    /// Visible viewport plus `cacheBuffer` (`max(0, grid_height)`), always
    /// containing `paint_range` when the grid has non-zero height.
    pub(crate) prefetch_range: Range<usize>,
}

/// Pointer interaction state driving `ArtworkTile.scale`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TileInteractionState {
    pub(crate) hovered: bool,
    pub(crate) pressed: bool,
}

// ---------------------------------------------------------------------------
// Core formulas
// ---------------------------------------------------------------------------

#[inline]
fn finite_non_negative(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

/// Models the current GPUI split-pane content width (queue can reserve space).
/// In the original AppShell.qml contentLoader width is shell.width-sidebarWidth;
/// its queue overlays the page with a scrim. The UI uses measured content width
/// until the shared queue presentation is migrated, not this estimate.
pub(crate) fn compute_content_page_width(
    window_width: f32,
    sidebar_width: f32,
    right_queue_width: f32,
) -> f32 {
    let win = finite_non_negative(window_width);
    let side = finite_non_negative(sidebar_width);
    let queue = finite_non_negative(right_queue_width);
    (win - side - queue).max(0.0)
}

/// `ArtworkTile.qml:25`: `portrait ? width / 2 : width / 10`.
pub(crate) fn tile_corner_radius(size: f32, portrait: bool) -> f32 {
    let s = finite_non_negative(size);
    if portrait { s / 2.0 } else { s / 10.0 }
}

/// `CoverArt.qml:75`: `Math.min(30, parent.width * 0.5)`.
pub(crate) fn placeholder_glyph_size(tile_size: f32) -> f32 {
    (finite_non_negative(tile_size) * PLACEHOLDER_GLYPH_RATIO).min(PLACEHOLDER_GLYPH_MAX_SIZE)
}

/// Matches `CoverArt.qml:60` tier selection combined with `AppTheme.qml:31-34`.
pub(crate) fn artwork_pixels_for_tile(tile_size: f32, device_pixel_ratio: f32) -> u32 {
    let size = finite_non_negative(tile_size);
    let tier_base: f32 = if size <= 64.0 {
        64.0
    } else if size <= 128.0 {
        128.0
    } else if size <= 320.0 {
        320.0
    } else {
        640.0
    };
    let dpr = if device_pixel_ratio.is_finite() {
        device_pixel_ratio.max(1.0)
    } else {
        1.0
    };
    (tier_base * dpr).ceil().min(2400.0) as u32
}

/// Matches `LibraryPage.qml:183`: `y: titleLabel.y + titleLabel.height + 6`.
pub(crate) fn header_subtitle_y(title_height: f32) -> f32 {
    HEADER_TITLE_Y + finite_non_negative(title_height) + HEADER_SUBTITLE_GAP_Y
}

/// Computes exact `LibraryPage.qml` `artistGrid` geometry for any page size.
pub(crate) fn compute_artist_grid_layout(page_width: f32, page_height: f32) -> ArtistGridLayout {
    let page_w = finite_non_negative(page_width);
    let page_h = finite_non_negative(page_height);
    let grid_width = (page_w - GRID_HORIZONTAL_MARGIN).max(0.0);
    let grid_height = (page_h - GRID_Y).max(0.0);
    let columns = ((grid_width / CELL_MIN_WIDTH).floor() as usize).max(1);
    let cell_width = grid_width / columns as f32;
    let tile_offset_x = (cell_width - TILE_SIZE) / 2.0;

    ArtistGridLayout {
        page_width: page_w,
        page_height: page_h,
        grid_x: GRID_X,
        grid_y: GRID_Y,
        grid_width,
        grid_height,
        bottom_margin: GRID_BOTTOM_MARGIN,
        columns,
        cell_width,
        cell_height: CELL_HEIGHT,
        tile_size: TILE_SIZE,
        tile_height: TILE_HEIGHT,
        tile_offset_x,
        corner_radius: tile_corner_radius(TILE_SIZE, PORTRAIT_DEFAULT),
        cache_buffer_px: grid_height,
        display_margin_px: CELL_HEIGHT,
    }
}

/// Number of virtualized rows needed for `item_count` artists at `columns`.
pub(crate) fn row_count(item_count: usize, columns: usize) -> usize {
    if item_count == 0 {
        return 0;
    }
    let cols = columns.max(1);
    item_count.div_ceil(cols)
}

/// Item index slice rendered inside virtualized `row_index`.
pub(crate) fn row_item_range(row_index: usize, item_count: usize, columns: usize) -> Range<usize> {
    if item_count == 0 {
        return 0..0;
    }
    let cols = columns.max(1);
    let start = row_index.saturating_mul(cols);
    if start >= item_count {
        return item_count..item_count;
    }
    let end = start.saturating_add(cols).min(item_count);
    start..end
}

/// Qt `GridView.contentHeight` (excluding `bottomMargin`).
pub(crate) fn total_content_height(item_count: usize, columns: usize) -> f32 {
    row_count(item_count, columns) as f32 * CELL_HEIGHT
}

/// Full scrollable span including `bottomMargin: 96` clearance above the dock.
pub(crate) fn total_scrollable_height(item_count: usize, columns: usize) -> f32 {
    let content = total_content_height(item_count, columns);
    if content > 0.0 {
        content + GRID_BOTTOM_MARGIN
    } else {
        0.0
    }
}

/// Grid-local rectangle for the cell containing artist `index`.
pub(crate) fn cell_rect(
    layout: &ArtistGridLayout,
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

/// Grid-local rectangle for the centered `ArtworkTile` inside artist `index`'s cell.
pub(crate) fn tile_rect(
    layout: &ArtistGridLayout,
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

/// Grid-local rectangle for the square cover image inside artist `index`'s tile.
pub(crate) fn artwork_rect(
    layout: &ArtistGridLayout,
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

fn row_range_for_y_span(rows: usize, start_y: f32, end_y: f32, cell_height: f32) -> Range<usize> {
    if rows == 0 || !cell_height.is_finite() || cell_height <= 0.0 || end_y <= start_y {
        return 0..0;
    }
    let first = ((start_y.max(0.0) / cell_height).floor() as usize).min(rows);
    let last_excl = ((end_y.max(0.0) / cell_height).ceil() as usize).min(rows);
    first.min(last_excl)..last_excl
}

/// Computes bounded paint and prefetch row windows matching `LibraryPage.qml`
/// `displayMarginBeginning/End` and `cacheBuffer`.
pub(crate) fn compute_visible_row_window(
    layout: &ArtistGridLayout,
    item_count: usize,
    scroll_y: f32,
) -> VisibleRowWindow {
    let rows = row_count(item_count, layout.columns);
    if rows == 0 || layout.grid_height <= 0.0 {
        return VisibleRowWindow {
            paint_range: 0..0,
            prefetch_range: 0..0,
        };
    }
    let scroll = finite_non_negative(scroll_y);
    let paint_range = row_range_for_y_span(
        rows,
        scroll - layout.display_margin_px,
        scroll + layout.grid_height + layout.display_margin_px,
        layout.cell_height,
    );
    let raw_prefetch = row_range_for_y_span(
        rows,
        scroll - layout.cache_buffer_px,
        scroll + layout.grid_height + layout.cache_buffer_px,
        layout.cell_height,
    );
    let prefetch_range =
        raw_prefetch.start.min(paint_range.start)..raw_prefetch.end.max(paint_range.end);
    VisibleRowWindow {
        paint_range,
        prefetch_range,
    }
}

// ---------------------------------------------------------------------------
// Scroll restoration (ScrollPosition.qml)
// ---------------------------------------------------------------------------

/// Clamps a vertical scroll offset to `[0, max(0, content_height - viewport_height + bottom_margin)]`.
pub(crate) fn clamp_scroll_offset(
    offset: f32,
    content_height: f32,
    viewport_height: f32,
    bottom_margin: f32,
) -> f32 {
    let max_offset = (finite_non_negative(content_height) - finite_non_negative(viewport_height)
        + finite_non_negative(bottom_margin))
    .max(0.0);
    finite_non_negative(offset).min(max_offset)
}

/// Matches `ScrollPosition.qml:27-33` (`restoreNavigationState`), keeping
/// `bottomMargin: 96` so returning from an Artist detail view preserves bottom
/// clearance above the floating island.
pub(crate) fn restore_navigation_scroll(
    saved_offset: f32,
    item_count: usize,
    layout: &ArtistGridLayout,
) -> f32 {
    clamp_scroll_offset(
        saved_offset,
        total_content_height(item_count, layout.columns),
        layout.grid_height,
        layout.bottom_margin,
    )
}

/// Matches `ScrollPosition.qml:15-19, 35-37` (`restore` + `remember`).
/// Returns `0.0` when `remember_scroll_position` is disabled or when content
/// does not exceed the viewport height.
pub(crate) fn restore_persisted_scroll(
    saved_offset: f32,
    item_count: usize,
    layout: &ArtistGridLayout,
    remember_scroll_position: bool,
) -> f32 {
    if !remember_scroll_position {
        return 0.0;
    }
    let content_h = total_content_height(item_count, layout.columns);
    if content_h <= layout.grid_height {
        return 0.0;
    }
    clamp_scroll_offset(saved_offset, content_h, layout.grid_height, 0.0)
}

// ---------------------------------------------------------------------------
// Hover/press scale & OutCubic easing (ArtworkTile.qml, AppTheme.qml)
// ---------------------------------------------------------------------------

/// `ArtworkTile.qml:18`: `tap.pressed ? .96 : hover.hovered ? 1.025 : 1`.
pub(crate) const fn target_tile_scale(state: TileInteractionState) -> f32 {
    if state.pressed {
        SCALE_PRESSED
    } else if state.hovered {
        SCALE_HOVER
    } else {
        SCALE_REST
    }
}

/// `AppTheme.qml:84-86`: `motionEnabled ? max(0, round(baseMs * motionScale)) : 0`.
pub(crate) fn effective_duration_ms(base_ms: f32, motion_enabled: bool, bright_style: bool) -> u64 {
    if !motion_enabled || !base_ms.is_finite() || base_ms <= 0.0 {
        return 0;
    }
    let scale = if bright_style {
        MOTION_SCALE_BRIGHT
    } else {
        MOTION_SCALE_ELEGANT
    };
    (base_ms * scale).round().max(0.0) as u64
}

/// Computes remaining transition duration, scaling proportionally when
/// reversing mid-flight between `SCALE_PRESSED` and `SCALE_HOVER`.
pub(crate) fn compute_tile_scale_duration_ms(
    from: f32,
    to: f32,
    motion_enabled: bool,
    bright_style: bool,
) -> u64 {
    if !motion_enabled || !from.is_finite() || !to.is_finite() {
        return 0;
    }
    let delta = (to - from).abs();
    if delta <= 0.0005 {
        return 0;
    }
    // Reference span matches a typical press/rest step (`1.0 -> 0.96 = 0.04`).
    // Larger reversals (hover 1.025 <-> press 0.96 = 0.065) cap at full duration.
    let base_span = (SCALE_REST - SCALE_PRESSED).abs();
    let fraction = (delta / base_span).clamp(0.0, 1.0);
    effective_duration_ms(
        INTERACTION_DURATION_MS * fraction,
        motion_enabled,
        bright_style,
    )
}

/// `Easing.OutCubic` (`ArtworkTile.qml:19`).
pub(crate) fn ease_out_cubic(progress: f32) -> f32 {
    let t = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        1.0
    };
    1.0 - (1.0 - t).powi(3)
}

/// Advances a tile scale animation and returns `(next_scale, finished)`.
pub(crate) fn interpolate_tile_scale(
    from: f32,
    to: f32,
    elapsed_ms: f32,
    duration_ms: f32,
) -> (f32, bool) {
    if !from.is_finite()
        || !to.is_finite()
        || !elapsed_ms.is_finite()
        || !duration_ms.is_finite()
        || duration_ms <= 0.0
        || elapsed_ms >= duration_ms
    {
        return (to, true);
    }
    let progress = (elapsed_ms.max(0.0) / duration_ms).clamp(0.0, 1.0);
    let eased = ease_out_cubic(progress);
    let next = from + (to - from) * eased;
    if progress >= 1.0 || (next - to).abs() <= 0.0005 {
        (to, true)
    } else {
        (next, false)
    }
}

// ---------------------------------------------------------------------------
// Text, filtering, and representative album cover semantics
// ---------------------------------------------------------------------------

/// Maps `ArtistWithCounts::name` using `portable_session.cpp:103` semantics.
pub(crate) fn display_artist_name(raw_name: Option<&str>) -> &str {
    raw_name
        .filter(|name| !name.is_empty())
        .unwrap_or(UNKNOWN_ARTIST_NAME)
}

/// Matches `LibraryPage.qml:114`: `artists.length + " 位艺术家"`.
pub(crate) fn format_artist_count(count: usize) -> String {
    format!("{count} 位艺术家")
}

/// Matches `portable_session.cpp:126-127`: `"%1 首 · %2 张专辑"`.
pub(crate) fn format_artist_subtitle(track_count: i64, album_count: i64) -> String {
    let tracks = track_count.max(0);
    let albums = album_count.max(0);
    format!("{tracks} 首 · {albums} 张专辑")
}

/// Matches `LibraryPage.qml:95-99, 102-103`: trims query and performs a
/// case-insensitive substring match against the artist display name.
pub(crate) fn matches_artist_filter(display_name: &str, filter_text: &str) -> bool {
    let term = filter_text.trim();
    if term.is_empty() {
        return true;
    }
    display_name.to_lowercase().contains(&term.to_lowercase())
}

/// Matches `LibraryPage.qml:492-493` empty-search text when `artists` is empty.
/// Returns `None` if `filter_text.trim()` is empty.
pub(crate) fn empty_search_message(filter_text: &str) -> Option<String> {
    if filter_text.trim().is_empty() {
        None
    } else {
        Some(format!("没有找到“{filter_text}”"))
    }
}

/// Selects a representative album ID (suitable for `ManagedImageKey::Album(id)`)
/// from the current DB order (`release_date ASC, id ASC`). The legacy catalog
/// collected actual track artwork candidates in reverse encounter order; this
/// is a real-cover fallback using the existing Meliora album model, not an
/// assertion of identical source-selection order.
/// Returns `None` when the artist has no albums with real cover art so the UI
/// falls back cleanly to the `#8597a5` placeholder without fabricating images.
pub(crate) fn select_representative_album_id(
    albums: &[(u32, String)],
    has_cover: impl Fn(i64) -> bool,
) -> Option<i64> {
    albums
        .iter()
        .map(|(album_id, _)| i64::from(*album_id))
        .find(|album_id| has_cover(*album_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn constants_match_pinned_qml_reference() {
        assert_eq!(GRID_X, 24.0);
        assert_eq!(GRID_Y, 100.0);
        assert_eq!(GRID_HORIZONTAL_MARGIN, 48.0);
        assert_eq!(GRID_BOTTOM_MARGIN, 96.0);
        assert_eq!(TILE_SIZE, 132.0);
        assert_eq!(CELL_MIN_WIDTH, 157.0);
        assert_eq!(CELL_HEIGHT, 178.0);
        assert_eq!(TILE_HEIGHT, 175.0);
        assert!(!PORTRAIT_DEFAULT);
        assert!(approx_eq(TILE_CORNER_RADIUS, 13.2, 0.001));
        assert_eq!(TILE_SOURCE_PIXEL_SIZE, 320);
        assert_eq!(PLACEHOLDER_COLOR_ARGB, 0xFF85_97A5);
        assert_eq!(PLACEHOLDER_GLYPH_COLOR_ARGB, 0xE0FF_FFFF);
        assert_eq!(placeholder_glyph_size(TILE_SIZE), 30.0);
        assert_eq!(placeholder_glyph_size(40.0), 20.0);

        assert_eq!(HEADER_TITLE_X, 38.0);
        assert_eq!(HEADER_TITLE_Y, 18.0);
        assert_eq!(HEADER_TITLE_FONT_SIZE, 24.0);
        assert_eq!(HEADER_TITLE_TEXT, "艺术家");
        assert_eq!(HEADER_SUBTITLE_GAP_Y, 6.0);
        assert_eq!(HEADER_SUBTITLE_FONT_SIZE, 12.0);
        assert_eq!(header_subtitle_y(32.0), 56.0);

        assert_eq!(TILE_TITLE_Y, 139.0);
        assert_eq!(TILE_TITLE_FONT_SIZE, 13.0);
        assert_eq!(TILE_SUBTITLE_Y, 158.0);
        assert_eq!(TILE_SUBTITLE_FONT_SIZE, 10.0);
        assert_eq!(EMPTY_SEARCH_FONT_SIZE, 16.0);
        assert_eq!(SCROLL_SAVE_DEBOUNCE_MS, 250);
    }

    #[test]
    fn corner_radius_and_artwork_tiers_follow_qml() {
        assert!(approx_eq(tile_corner_radius(132.0, false), 13.2, 0.001));
        assert!(approx_eq(tile_corner_radius(132.0, true), 66.0, 0.001));
        assert_eq!(tile_corner_radius(f32::NAN, false), 0.0);

        assert_eq!(artwork_pixels_for_tile(64.0, 1.0), 64);
        assert_eq!(artwork_pixels_for_tile(128.0, 1.5), 192);
        assert_eq!(artwork_pixels_for_tile(132.0, 1.0), 320);
        assert_eq!(artwork_pixels_for_tile(132.0, 1.25), 400);
        assert_eq!(artwork_pixels_for_tile(132.0, 1.5), 480);
        assert_eq!(artwork_pixels_for_tile(132.0, 2.0), 640);
        assert_eq!(artwork_pixels_for_tile(500.0, 4.0), 2400);
        assert_eq!(artwork_pixels_for_tile(132.0, f32::NAN), 320);
    }

    #[test]
    fn responsive_matrix_covers_800_to_2560_with_sidebar_and_queue() {
        // (window_w, sidebar_w, queue_w, expected_cols, expected_grid_w)
        let cases = [
            // 800px window
            (800.0, SIDEBAR_EXPANDED_WIDTH, 0.0, 3, 536.0),
            (800.0, SIDEBAR_COLLAPSED_WIDTH, 0.0, 4, 676.0),
            (800.0, SIDEBAR_EXPANDED_WIDTH, QUEUE_REGULAR_WIDTH, 1, 146.0),
            (
                800.0,
                SIDEBAR_COLLAPSED_WIDTH,
                QUEUE_REGULAR_WIDTH,
                1,
                286.0,
            ),
            (
                800.0,
                SIDEBAR_EXPANDED_WIDTH,
                QUEUE_RUST_DEFAULT_WIDTH,
                1,
                261.0,
            ),
            (
                800.0,
                SIDEBAR_COLLAPSED_WIDTH,
                QUEUE_RUST_DEFAULT_WIDTH,
                2,
                401.0,
            ),
            // 1000px window
            (1000.0, SIDEBAR_EXPANDED_WIDTH, 0.0, 4, 736.0),
            (1000.0, SIDEBAR_COLLAPSED_WIDTH, 0.0, 5, 876.0),
            (
                1000.0,
                SIDEBAR_EXPANDED_WIDTH,
                QUEUE_REGULAR_WIDTH,
                2,
                346.0,
            ),
            (
                1000.0,
                SIDEBAR_COLLAPSED_WIDTH,
                QUEUE_REGULAR_WIDTH,
                3,
                486.0,
            ),
            // 1200px window
            (1200.0, SIDEBAR_EXPANDED_WIDTH, 0.0, 5, 936.0),
            (1200.0, SIDEBAR_COLLAPSED_WIDTH, 0.0, 6, 1076.0),
            (
                1200.0,
                SIDEBAR_EXPANDED_WIDTH,
                QUEUE_REGULAR_WIDTH,
                3,
                546.0,
            ),
            (
                1200.0,
                SIDEBAR_COLLAPSED_WIDTH,
                QUEUE_REGULAR_WIDTH,
                4,
                686.0,
            ),
            // 2560px window
            (2560.0, SIDEBAR_EXPANDED_WIDTH, 0.0, 14, 2296.0),
            (2560.0, SIDEBAR_COLLAPSED_WIDTH, 0.0, 15, 2436.0),
            (
                2560.0,
                SIDEBAR_EXPANDED_WIDTH,
                QUEUE_REGULAR_WIDTH,
                12,
                1906.0,
            ),
            (
                2560.0,
                SIDEBAR_COLLAPSED_WIDTH,
                QUEUE_REGULAR_WIDTH,
                13,
                2046.0,
            ),
        ];

        for (win_w, side_w, queue_w, expected_cols, expected_grid_w) in cases {
            let page_w = compute_content_page_width(win_w, side_w, queue_w);
            let layout = compute_artist_grid_layout(page_w, 740.0);
            assert_eq!(layout.grid_width, expected_grid_w);
            assert_eq!(layout.grid_height, 640.0);
            assert_eq!(layout.columns, expected_cols);
            assert_eq!(layout.tile_size, TILE_SIZE);
            assert_eq!(layout.corner_radius, TILE_CORNER_RADIUS);
            assert!(approx_eq(
                layout.cell_width * layout.columns as f32,
                layout.grid_width,
                0.01
            ));
            assert!(approx_eq(
                layout.tile_offset_x,
                (layout.cell_width - TILE_SIZE) / 2.0,
                0.001
            ));
            assert_eq!(layout.cache_buffer_px, 640.0);
            assert_eq!(layout.display_margin_px, 178.0);
            if layout.grid_width >= CELL_MIN_WIDTH {
                assert!(layout.cell_width >= CELL_MIN_WIDTH);
                assert!(layout.tile_offset_x >= 12.5);
            }
        }
    }

    #[test]
    fn empty_single_and_large_catalog_virtualization_and_rects() {
        let layout = compute_artist_grid_layout(984.0, 700.0); // 1200 - 216, 5 cols
        assert_eq!(layout.columns, 5);
        assert_eq!(layout.grid_height, 600.0);

        // Empty catalog
        assert_eq!(row_count(0, layout.columns), 0);
        assert_eq!(row_item_range(0, 0, layout.columns), 0..0);
        assert_eq!(total_content_height(0, layout.columns), 0.0);
        assert_eq!(total_scrollable_height(0, layout.columns), 0.0);
        assert_eq!(cell_rect(&layout, 0, 0), None);
        assert_eq!(
            compute_visible_row_window(&layout, 0, 0.0),
            VisibleRowWindow {
                paint_range: 0..0,
                prefetch_range: 0..0,
            }
        );

        // Single artist
        assert_eq!(row_count(1, layout.columns), 1);
        assert_eq!(row_item_range(0, 1, layout.columns), 0..1);
        assert_eq!(total_content_height(1, layout.columns), 178.0);
        assert_eq!(total_scrollable_height(1, layout.columns), 274.0);
        let tile0 = tile_rect(&layout, 0, 1).unwrap();
        assert!(approx_eq(tile0.x, (layout.cell_width - 132.0) / 2.0, 0.001));
        assert_eq!(tile0.y, 0.0);
        assert_eq!(tile0.width, 132.0);
        assert_eq!(tile0.height, 175.0);
        let art0_page = artwork_rect(&layout, 0, 1).unwrap().to_page_coords(&layout);
        assert!(approx_eq(art0_page.x, GRID_X + tile0.x, 0.001));
        assert_eq!(art0_page.y, GRID_Y);
        assert_eq!(art0_page.width, 132.0);
        assert_eq!(art0_page.height, 132.0);
        assert_eq!(tile_rect(&layout, 1, 1), None);

        // Large 10,000-artist catalog stays strictly bounded in paint & prefetch windows.
        let count = 10_000;
        assert_eq!(row_count(count, layout.columns), 2_000);
        assert_eq!(row_item_range(1999, count, layout.columns), 9995..10_000);
        let window_top = compute_visible_row_window(&layout, count, 0.0);
        assert_eq!(window_top.paint_range, 0..5);
        assert_eq!(window_top.prefetch_range, 0..7);

        let window_mid = compute_visible_row_window(&layout, count, 1780.0 * 10.0);
        assert_eq!(window_mid.paint_range, 99..105);
        assert_eq!(window_mid.prefetch_range, 96..107);
        assert!(window_mid.paint_range.len() <= 6);
        assert!(window_mid.prefetch_range.len() <= 11);

        // Zero-height viewport emits empty ranges instead of pre-warming textures.
        let hidden = compute_artist_grid_layout(984.0, 80.0);
        assert_eq!(hidden.grid_height, 0.0);
        assert_eq!(
            compute_visible_row_window(&hidden, count, 0.0),
            VisibleRowWindow {
                paint_range: 0..0,
                prefetch_range: 0..0,
            }
        );

        // Defensive guards against zero columns or overflow.
        assert_eq!(row_count(10, 0), 10);
        assert_eq!(row_item_range(usize::MAX, 10, 5), 10..10);
    }

    #[test]
    fn scroll_restore_clamps_with_and_without_bottom_margin() {
        let layout = compute_artist_grid_layout(984.0, 700.0); // 5 cols, grid_h = 600
        // 25 items -> 5 rows -> content_h = 890, viewport = 600.
        assert_eq!(restore_navigation_scroll(500.0, 25, &layout), 386.0);
        assert_eq!(restore_navigation_scroll(200.0, 25, &layout), 200.0);
        assert_eq!(restore_navigation_scroll(-50.0, 25, &layout), 0.0);
        assert_eq!(restore_navigation_scroll(f32::NAN, 25, &layout), 0.0);

        // Persisted restore omits bottomMargin and respects remember=false.
        assert_eq!(restore_persisted_scroll(500.0, 25, &layout, true), 290.0);
        assert_eq!(restore_persisted_scroll(200.0, 25, &layout, false), 0.0);
        // Short catalog (content_h = 178 <= grid_h = 600) stays at 0.
        assert_eq!(restore_persisted_scroll(120.0, 3, &layout, true), 0.0);
    }

    #[test]
    fn tile_scale_interaction_and_out_cubic_motion() {
        assert_eq!(
            target_tile_scale(TileInteractionState {
                hovered: false,
                pressed: false
            }),
            1.0
        );
        assert_eq!(
            target_tile_scale(TileInteractionState {
                hovered: true,
                pressed: false
            }),
            1.025
        );
        // Pressed takes precedence over hovered just like ArtworkTile.qml.
        assert_eq!(
            target_tile_scale(TileInteractionState {
                hovered: true,
                pressed: true
            }),
            0.96
        );

        assert_eq!(effective_duration_ms(150.0, true, false), 150);
        assert_eq!(effective_duration_ms(150.0, true, true), 108);
        assert_eq!(effective_duration_ms(150.0, false, false), 0);

        assert_eq!(compute_tile_scale_duration_ms(1.0, 0.96, true, false), 150);
        assert_eq!(compute_tile_scale_duration_ms(0.98, 1.0, true, false), 75);
        assert_eq!(
            compute_tile_scale_duration_ms(1.025, 0.96, true, false),
            150
        );
        assert_eq!(compute_tile_scale_duration_ms(1.0, 0.96, false, false), 0);

        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert!(approx_eq(ease_out_cubic(0.5), 0.875, 0.001));
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert_eq!(ease_out_cubic(f32::NAN), 1.0);

        let (mid, done_mid) = interpolate_tile_scale(1.0, 0.96, 75.0, 150.0);
        assert!(!done_mid);
        assert!(approx_eq(mid, 0.965, 0.001));

        let (end, done_end) = interpolate_tile_scale(1.0, 0.96, 150.0, 150.0);
        assert!(done_end);
        assert_eq!(end, 0.96);
    }

    #[test]
    fn text_filtering_cjk_names_and_representative_cover_fallback() {
        assert_eq!(display_artist_name(None), "未知艺术家");
        assert_eq!(display_artist_name(Some("")), "未知艺术家");
        let long_cjk = "很长很长的中文与English混合艺术家名称用于截断验证";
        assert_eq!(display_artist_name(Some(long_cjk)), long_cjk);

        assert_eq!(format_artist_count(0), "0 位艺术家");
        assert_eq!(format_artist_count(42), "42 位艺术家");
        assert_eq!(format_artist_subtitle(12, 3), "12 首 · 3 张专辑");
        assert_eq!(format_artist_subtitle(-5, -1), "0 首 · 0 张专辑");

        assert!(matches_artist_filter(long_cjk, ""));
        assert!(matches_artist_filter(long_cjk, "   "));
        assert!(matches_artist_filter(long_cjk, "english"));
        assert!(matches_artist_filter(long_cjk, " 中文 "));
        assert!(!matches_artist_filter(long_cjk, "不存在"));

        assert_eq!(empty_search_message(""), None);
        assert_eq!(empty_search_message("   "), None);
        assert_eq!(
            empty_search_message("周杰伦"),
            Some("没有找到“周杰伦”".to_string())
        );

        let albums = vec![
            (101_u32, "No Cover Yet".to_string()),
            (202_u32, "Has Real Cover".to_string()),
            (303_u32, "Later Album".to_string()),
        ];
        assert_eq!(
            select_representative_album_id(&albums, |id| id == 202 || id == 303),
            Some(202)
        );
        assert_eq!(select_representative_album_id(&albums, |_| false), None);
        assert_eq!(select_representative_album_id(&[], |_| true), None);
    }
}
