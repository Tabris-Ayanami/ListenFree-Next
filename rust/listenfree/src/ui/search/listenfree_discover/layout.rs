//! Pure device-independent layout, palette, virtualization, wheel, scroll-clamping,
//! and animation helpers for ListenFree's original `DiscoverPage.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/DiscoverPage.qml` (lines 1-261)
//! - `music_player_desktop/components/CoverArt.qml` (lines 60-76)
//! - `music_player_desktop/components/SongRow.qml` (lines 31-149)
//! - `music_player_desktop/components/RoundIconButton.qml` (lines 15-53, 130)
//! - `music_player_desktop/components/UiButton.qml` (lines 13-22, 49-51)
//! - `music_player_desktop/components/ScrollPosition.qml` (lines 11-50)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 56-92)
//!
//! Zero GPUI or external crate dependencies so this module compiles and tests
//! standalone under `rustc --edition=2024 --test -D warnings`.

use std::ops::Range;

// ---------------------------------------------------------------------------
// Exact QML geometry, typography, color, and motion constants
// ---------------------------------------------------------------------------

/// `DiscoverPage.qml:109-110`: scroll margins and bottom floating-player clearance.
pub const SCROLL_MARGIN_LEFT: f32 = 26.0;
pub const SCROLL_MARGIN_RIGHT: f32 = 26.0;
pub const SCROLL_MARGIN_TOP: f32 = 18.0;
pub const SCROLL_BOTTOM_CLEARANCE: f32 = 128.0;

/// `DiscoverPage.qml:115`: spacing between top-level sections.
pub const SECTION_SPACING: f32 = 28.0;

/// `DiscoverPage.qml:78-80`: default section `Heading` size.
pub const HEADING_FONT_SIZE: f32 = 22.0;

/// `DiscoverPage.qml:118-137`: recommendation section geometry.
pub const RECOMMENDATIONS_SPACING: f32 = 18.0;
pub const RECOMMENDATIONS_HEADER_HEIGHT: f32 = 34.0;
pub const RECOMMENDATION_COLUMNS: usize = 6;
pub const RECOMMENDATION_COL_SPACING: f32 = 18.0;
pub const RECOMMENDATION_ROW_SPACING: f32 = 20.0;
pub const MAX_RECOMMENDATIONS: usize = 12;
pub const REFRESH_DIAMETER: f32 = 32.0;
pub const REFRESH_SOURCE_GAP: f32 = 14.0;
pub const SOURCE_LABEL_FONT_SIZE: f32 = 12.0;
pub const ERROR_LABEL_FONT_SIZE: f32 = 12.0;
pub const EMPTY_NOTICE_FONT_SIZE: f32 = 13.0;

/// `DiscoverPage.qml:85, 89, 103-104`: `CollectionCard` geometry.
pub const COLLECTION_CARD_SPACING: f32 = 6.0;
pub const COLLECTION_CARD_TITLE_FONT_SIZE: f32 = 14.0;
pub const COLLECTION_CARD_CAPTION_FONT_SIZE: f32 = 11.0;
pub const COLLECTION_CARD_TITLE_LINE_HEIGHT: f32 = 20.0;
pub const COLLECTION_CARD_CAPTION_LINE_HEIGHT: f32 = 16.0;
pub const COLLECTION_CARD_TEXT_EXTRA_HEIGHT: f32 = COLLECTION_CARD_SPACING
    + COLLECTION_CARD_TITLE_LINE_HEIGHT
    + COLLECTION_CARD_SPACING
    + COLLECTION_CARD_CAPTION_LINE_HEIGHT;
pub const COVER_CORNER_RADIUS: f32 = 12.0;
pub const COLLECTION_SOURCE_PIXEL_SIZE: u32 = 320;
pub const DAILY_SOURCE_PIXEL_SIZE: u32 = 256;
pub const SONG_ROW_SOURCE_PIXEL_SIZE: u32 = 64;
pub const MAX_ARTWORK_PIXEL_SIZE: u32 = 2400;

/// `CoverArt.qml:74-75`: bare placeholder backing (`#8597a5`) and glyph (`#e0ffffff`).
pub const PLACEHOLDER_BG_RGB: u32 = 0x85_97_A5;
/// GPUI `rgba` byte order: `0xRR_GG_BB_AA`.
pub const PLACEHOLDER_GLYPH_RGBA: u32 = 0xFF_FF_FF_E0;
pub const PLACEHOLDER_GLYPH_RATIO: f32 = 0.5;
pub const PLACEHOLDER_GLYPH_MAX_SIZE: f32 = 30.0;

/// `DiscoverPage.qml:146-200`: chart stage, preview row, and all-charts grid.
pub const CHART_STAGE_HEIGHT: f32 = 382.0;
pub const CHART_SLIDE_GAP: f32 = 24.0;
pub const CHART_PREVIEW_SPACING: f32 = 20.0;
pub const CHART_PREVIEW_RADIUS: f32 = 18.0;
pub const CHART_PREVIEW_MAX_COUNT: usize = 2;
pub const CHART_PREVIEW_TITLE_X: f32 = 20.0;
pub const CHART_PREVIEW_TITLE_Y: f32 = 20.0;
pub const CHART_PREVIEW_MORE_RIGHT: f32 = 16.0;
pub const CHART_PREVIEW_MORE_Y: f32 = 18.0;
pub const CHART_PREVIEW_MORE_HEIGHT: f32 = 30.0;
pub const CHART_PREVIEW_MORE_RADIUS: f32 = 15.0;
pub const CHART_PREVIEW_TRACKS_X: f32 = 10.0;
pub const CHART_PREVIEW_TRACKS_Y: f32 = 68.0;
pub const CHART_PREVIEW_TRACKS_INSET: f32 = 20.0;

pub const CHART_BACK_DIAMETER: f32 = 30.0;
pub const CHART_ALL_HEADING_X: f32 = 40.0;
pub const CHART_ALL_HEADING_FONT_SIZE: f32 = 20.0;
pub const CHART_ALL_HINT_Y: f32 = 6.0;
pub const CHART_ALL_HINT_FONT_SIZE: f32 = 11.0;
pub const CHART_GRID_Y: f32 = 40.0;
pub const CHART_GRID_ROWS: usize = 2;
pub const CHART_GRID_CELL_WIDTH: f32 = 146.0;
pub const CHART_GRID_CACHE_BUFFER_PX: f32 = CHART_GRID_CELL_WIDTH;
pub const CHART_GRID_CARD_W_PADDING: f32 = 18.0;
pub const CHART_GRID_CARD_H_PADDING: f32 = 50.0;

/// `DiscoverPage.qml:206-232`: daily recommendations horizontal list.
pub const DAILY_SECTION_SPACING: f32 = 16.0;
pub const DAILY_HEADER_HEIGHT: f32 = 30.0;
pub const DAILY_LIST_HEIGHT: f32 = 208.0;
pub const DAILY_ITEM_WIDTH: f32 = 156.0;
pub const DAILY_ITEM_COVER_SIZE: f32 = 156.0;
pub const DAILY_ITEM_SPACING: f32 = 18.0;
pub const DAILY_ITEM_STRIDE: f32 = DAILY_ITEM_WIDTH + DAILY_ITEM_SPACING;
pub const DAILY_CACHE_BUFFER_PX: f32 = 180.0;
pub const DAILY_TITLE_FONT_SIZE: f32 = 14.0;
pub const DAILY_ARTIST_FONT_SIZE: f32 = 12.0;

/// `DiscoverPage.qml:240-255`: search history section and pill flow.
pub const HISTORY_SECTION_SPACING: f32 = 16.0;
pub const HISTORY_HEADER_HEIGHT: f32 = 30.0;
pub const HISTORY_CLEAR_HEIGHT: f32 = 30.0;
pub const HISTORY_CLEAR_RADIUS: f32 = 15.0;
pub const HISTORY_CLEAR_DISABLED_OPACITY: f32 = 0.4;
pub const HISTORY_PILL_HEIGHT: f32 = 32.0;
pub const HISTORY_PILL_RADIUS: f32 = 16.0;
pub const HISTORY_PILL_SPACING: f32 = 8.0;
pub const HISTORY_PILL_MIN_WIDTH: f32 = 76.0;
pub const HISTORY_PILL_PAD_X: f32 = 28.0;
pub const HISTORY_HINT_FONT_SIZE: f32 = 12.0;

/// `SongRow.qml:31, 52-59, 65-66, 107-108, 126, 132`.
pub const SONG_ROW_COMPACT_BREAKPOINT: f32 = 620.0;
pub const SONG_ROW_NORMAL_HEIGHT: f32 = 62.0;
pub const SONG_ROW_COMPACT_HEIGHT: f32 = 60.0;
pub const SONG_ROW_RADIUS: f32 = 10.0;
pub const SONG_ROW_COVER_RADIUS: f32 = 7.0;
pub const SONG_ROW_NORMAL_COVER: f32 = 40.0;
pub const SONG_ROW_COMPACT_COVER: f32 = 34.0;
pub const SONG_ROW_NORMAL_NUMBER_W: f32 = 38.0;
pub const SONG_ROW_COMPACT_NUMBER_W: f32 = 28.0;
pub const SONG_ROW_COVER_OFFSET_EXTRA: f32 = 6.0;
pub const SONG_ROW_TITLE_OFFSET_EXTRA: f32 = 16.0;
pub const SONG_ROW_NORMAL_ACTIONS_W: f32 = 102.0;
pub const SONG_ROW_COMPACT_ACTIONS_W: f32 = 84.0;
pub const SONG_ROW_NORMAL_TIME_W: f32 = 58.0;
pub const SONG_ROW_COMPACT_TIME_W: f32 = 38.0;
pub const SONG_ROW_ALBUM_MIN_W: f32 = 115.0;
pub const SONG_ROW_ALBUM_RATIO: f32 = 0.23;
pub const SONG_ROW_RIGHT_PAD: f32 = 8.0;
pub const SONG_ROW_MIN_TITLE_W: f32 = 36.0;
pub const SONG_ROW_ACTION_DISABLED_OPACITY: f32 = 0.3;

/// `DiscoverPage.qml:61-68, 90-91`, `RoundIconButton.qml:45-53`, `UiButton.qml:19-22`.
pub const RECOMMENDATION_FADE_OUT_MS: f32 = 100.0;
pub const RECOMMENDATION_FADE_IN_MS: f32 = 220.0;
pub const CHART_SLIDE_DURATION_MS: f32 = 280.0;
pub const COLLECTION_CARD_PRESS_SCALE: f32 = 0.98;
pub const COLLECTION_CARD_SCALE_MS: f32 = 100.0;
pub const ROUND_BTN_GLYPH_RATIO: f32 = 0.52;
pub const ROUND_BTN_HOVER_SCALE: f32 = 1.025;
pub const ROUND_BTN_PRESS_SCALE: f32 = 0.96;
pub const ROUND_BTN_SCALE_MS: f32 = 120.0;
pub const ROUND_BTN_DISABLED_OPACITY: f32 = 0.38;
pub const UI_BTN_PRESS_SCALE: f32 = 0.97;
pub const UI_BTN_SCALE_MS: f32 = 100.0;
pub const UI_BTN_COLOR_MS: f32 = 110.0;
pub const UI_BTN_FONT_SIZE: f32 = 14.0;

/// `AppTheme.qml:82`.
pub const MOTION_SCALE_ELEGANT: f32 = 1.0;
pub const MOTION_SCALE_BRIGHT: f32 = 0.72;

/// `DiscoverPage.qml:63, 67`: `Easing.BezierSpline [0.32, 0.72, 0.0, 1.0]`.
pub const DISCOVER_BEZIER: (f64, f64, f64, f64) = (0.32, 0.72, 0.0, 1.0);
/// `RoundIconButton.qml:51`: `Easing.BezierSpline [0.23, 1.0, 0.32, 1.0]`.
pub const ROUND_BTN_BEZIER: (f64, f64, f64, f64) = (0.23, 1.0, 0.32, 1.0);

/// `DiscoverPage.qml:74`: angleDelta multiplier.
pub const WHEEL_ANGLE_MULTIPLIER: f32 = 0.8;
/// `ScrollPosition.qml:50`: debounced persistence delay.
pub const SCROLL_SAVE_DEBOUNCE_MS: u64 = 250;

// ---------------------------------------------------------------------------
// Theme palette (`AppTheme.qml:56-92`, `DiscoverPage.qml:158`, `CoverArt.qml:74-75`)
// ---------------------------------------------------------------------------

/// Color tokens matching `AppTheme.qml` (`canvasDark` drives foreground contrast).
/// Alpha-bearing values use GPUI `rgba` byte order `0xRR_GG_BB_AA`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiscoverPalette {
    pub dark_mode: bool,
    pub canvas_dark: bool,
    pub canvas_text_rgb: u32,
    pub canvas_secondary_rgb: u32,
    pub canvas_selected_rgba: u32,
    pub canvas_hover_rgba: u32,
    pub accent_rgb: u32,
    pub action_surface_rgba: u32,
    pub action_hover_rgba: u32,
    pub action_pressed_rgba: u32,
    pub action_border_rgba: u32,
    pub chart_preview_bg_rgba: u32,
    pub placeholder_bg_rgb: u32,
    pub placeholder_glyph_rgba: u32,
}

impl DiscoverPalette {
    pub const fn for_theme(dark_mode: bool, canvas_dark: bool) -> Self {
        let (canvas_text_rgb, canvas_secondary_rgb, canvas_selected_rgba, canvas_hover_rgba) =
            if canvas_dark {
                (0xF9_FB_FF, 0xD4_DC_E5, 0xFF_FF_FF_28, 0xFF_FF_FF_12)
            } else {
                (0x20_26_2B, 0x4E_58_64, 0xFF_FF_FF_50, 0xFF_FF_FF_24)
            };
        let (action_surface_rgba, action_hover_rgba, action_pressed_rgba, action_border_rgba) =
            if canvas_dark {
                (0xFF_FF_FF_24, 0xFF_FF_FF_38, 0xFF_FF_FF_50, 0xFF_FF_FF_24)
            } else {
                (0x60_6A_74_18, 0x60_6A_74_29, 0x60_6A_74_40, 0x60_6A_74_16)
            };
        let chart_preview_bg_rgba = if canvas_dark {
            0xFF_FF_FF_20
        } else {
            0xFF_FF_FF_26
        };
        let accent_rgb = if dark_mode { 0xB5_BD_C5 } else { 0x58_63_6D };
        Self {
            dark_mode,
            canvas_dark,
            canvas_text_rgb,
            canvas_secondary_rgb,
            canvas_selected_rgba,
            canvas_hover_rgba,
            accent_rgb,
            action_surface_rgba,
            action_hover_rgba,
            action_pressed_rgba,
            action_border_rgba,
            chart_preview_bg_rgba,
            placeholder_bg_rgb: PLACEHOLDER_BG_RGB,
            placeholder_glyph_rgba: PLACEHOLDER_GLYPH_RGBA,
        }
    }
}

// ---------------------------------------------------------------------------
// Basic sanitization & geometry types
// ---------------------------------------------------------------------------

#[inline]
pub fn finite_non_negative(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DiscoverRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl DiscoverRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// Resolves content width inside `discoverScroll` (`DiscoverPage.qml:109`).
#[inline]
pub fn scroll_content_width(page_width: f32) -> f32 {
    (finite_non_negative(page_width) - SCROLL_MARGIN_LEFT - SCROLL_MARGIN_RIGHT).max(0.0)
}

/// Resolves decode size hint matching `AppTheme.qml:31-34` (capped at `2400`).
pub fn resolve_source_pixel_size(base_pixels: u32, device_pixel_ratio: f32) -> u32 {
    let base = if base_pixels == 0 {
        COLLECTION_SOURCE_PIXEL_SIZE
    } else {
        base_pixels
    };
    let dpr = if device_pixel_ratio.is_finite() && device_pixel_ratio > 1.0 {
        device_pixel_ratio
    } else {
        1.0
    };
    ((base as f32 * dpr).ceil() as u32).clamp(1, MAX_ARTWORK_PIXEL_SIZE)
}

/// `CoverArt.qml:75`: `Math.min(30, parent.width * 0.5)`.
#[inline]
pub fn placeholder_glyph_size(cover_size: f32) -> f32 {
    (finite_non_negative(cover_size) * PLACEHOLDER_GLYPH_RATIO).min(PLACEHOLDER_GLYPH_MAX_SIZE)
}

// ---------------------------------------------------------------------------
// Recommendations 6-column grid (`DiscoverPage.qml:116-142`)
// ---------------------------------------------------------------------------

/// `DiscoverPage.qml:136`: `(recommendationGrid.width - 5 * 18) / 6`.
#[inline]
pub fn recommendation_card_width(content_width: f32) -> f32 {
    let w = finite_non_negative(content_width);
    let gaps = (RECOMMENDATION_COLUMNS.saturating_sub(1) as f32) * RECOMMENDATION_COL_SPACING;
    ((w - gaps) / RECOMMENDATION_COLUMNS as f32).max(0.0)
}

#[inline]
pub fn recommendation_row_count(item_count: usize) -> usize {
    let capped = item_count.min(MAX_RECOMMENDATIONS);
    capped.div_ceil(RECOMMENDATION_COLUMNS)
}

#[inline]
pub fn recommendation_card_height(card_width: f32) -> f32 {
    finite_non_negative(card_width) + COLLECTION_CARD_TEXT_EXTRA_HEIGHT
}

/// Returns the recommendation grid height (excluding header/error/empty notice).
pub fn recommendation_grid_height(content_width: f32, item_count: usize) -> f32 {
    let rows = recommendation_row_count(item_count);
    if rows == 0 {
        return 0.0;
    }
    let card_h = recommendation_card_height(recommendation_card_width(content_width));
    rows as f32 * card_h + (rows.saturating_sub(1) as f32) * RECOMMENDATION_ROW_SPACING
}

/// Computes `(frame_rect, artwork_rect)` inside the recommendation grid (origin at grid top-left).
pub fn recommendation_card_rects(
    content_width: f32,
    index: usize,
    item_count: usize,
) -> Option<(DiscoverRect, DiscoverRect)> {
    let capped = item_count.min(MAX_RECOMMENDATIONS);
    if index >= capped {
        return None;
    }
    let card_w = recommendation_card_width(content_width);
    let card_h = recommendation_card_height(card_w);
    let col = index % RECOMMENDATION_COLUMNS;
    let row = index / RECOMMENDATION_COLUMNS;
    let x = col as f32 * (card_w + RECOMMENDATION_COL_SPACING);
    let y = row as f32 * (card_h + RECOMMENDATION_ROW_SPACING);
    Some((
        DiscoverRect::new(x, y, card_w, card_h),
        DiscoverRect::new(x, y, card_w, card_w),
    ))
}

// ---------------------------------------------------------------------------
// Chart stage (`DiscoverPage.qml:143-202`)
// ---------------------------------------------------------------------------

/// `DiscoverPage.qml:157`: `(chartStage.width - 20) / 2`.
#[inline]
pub fn chart_preview_width(stage_width: f32) -> f32 {
    ((finite_non_negative(stage_width) - CHART_PREVIEW_SPACING) / 2.0).max(0.0)
}

/// `DiscoverPage.qml:149, 181`: returns `(previews_x, all_charts_x)`.
#[inline]
pub fn chart_stage_offsets(stage_width: f32, progress: f32) -> (f32, f32) {
    let w = finite_non_negative(stage_width);
    let p = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let travel = w + CHART_SLIDE_GAP;
    (-p * travel, (1.0 - p) * travel)
}

/// Resolved geometry for `discoverChartsGrid` (`DiscoverPage.qml:187-198`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartGridGeometry {
    pub grid_width: f32,
    pub grid_height: f32,
    pub cell_width: f32,
    pub cell_height: f32,
    pub card_width: f32,
    pub card_height: f32,
    pub total_items: usize,
    pub total_columns: usize,
    pub content_width: f32,
    pub max_scroll_x: f32,
}

/// Computes geometry for the 2-row `FlowTopToBottom` virtualized charts grid.
pub fn compute_chart_grid_geometry(
    stage_width: f32,
    stage_height: f32,
    total_items: usize,
) -> ChartGridGeometry {
    let grid_width = finite_non_negative(stage_width);
    let grid_height = (finite_non_negative(stage_height) - CHART_GRID_Y).max(0.0);
    let cell_width = CHART_GRID_CELL_WIDTH;
    let cell_height = grid_height / CHART_GRID_ROWS as f32;
    let card_width = (cell_width - CHART_GRID_CARD_W_PADDING)
        .min(cell_height - CHART_GRID_CARD_H_PADDING)
        .max(0.0);
    let card_height = card_width + COLLECTION_CARD_TEXT_EXTRA_HEIGHT;
    let total_columns = total_items.div_ceil(CHART_GRID_ROWS);
    let content_width = total_columns as f32 * cell_width;
    let max_scroll_x = (content_width - grid_width).max(0.0);
    ChartGridGeometry {
        grid_width,
        grid_height,
        cell_width,
        cell_height,
        card_width,
        card_height,
        total_items,
        total_columns,
        content_width,
        max_scroll_x,
    }
}

/// Computes the virtualized column range including `cacheBuffer: cellWidth (146)`.
pub fn visible_chart_column_range(
    scroll_x: f32,
    grid_width: f32,
    total_columns: usize,
) -> Range<usize> {
    if total_columns == 0 || !grid_width.is_finite() || grid_width <= 0.0 {
        return 0..0;
    }
    let sx = finite_non_negative(scroll_x);
    let start_x = (sx - CHART_GRID_CACHE_BUFFER_PX).max(0.0);
    let end_x = sx + grid_width + CHART_GRID_CACHE_BUFFER_PX;
    let start_col = (start_x / CHART_GRID_CELL_WIDTH).floor() as usize;
    let end_col = ((end_x / CHART_GRID_CELL_WIDTH).ceil() as usize).min(total_columns);
    if start_col >= end_col {
        0..0
    } else {
        start_col..end_col
    }
}

/// Returns the virtualized item index range for `FlowTopToBottom` (2 items per column).
pub fn visible_chart_item_range(
    scroll_x: f32,
    geom: &ChartGridGeometry,
) -> Range<usize> {
    let cols = visible_chart_column_range(scroll_x, geom.grid_width, geom.total_columns);
    if cols.is_empty() {
        return 0..0;
    }
    let start = (cols.start * CHART_GRID_ROWS).min(geom.total_items);
    let end = (cols.end * CHART_GRID_ROWS).min(geom.total_items);
    start..end
}

/// Computes `(frame_rect, artwork_rect)` inside `discoverChartsGrid` content coordinates.
pub fn chart_card_rects(
    geom: &ChartGridGeometry,
    index: usize,
) -> Option<(DiscoverRect, DiscoverRect)> {
    if index >= geom.total_items {
        return None;
    }
    let col = index / CHART_GRID_ROWS;
    let row = index % CHART_GRID_ROWS;
    let x = col as f32 * geom.cell_width;
    let y = row as f32 * geom.cell_height;
    Some((
        DiscoverRect::new(x, y, geom.card_width, geom.card_height),
        DiscoverRect::new(x, y, geom.card_width, geom.card_width),
    ))
}

// ---------------------------------------------------------------------------
// Daily horizontal list (`DiscoverPage.qml:212-235`)
// ---------------------------------------------------------------------------

#[inline]
pub fn daily_content_width(item_count: usize) -> f32 {
    if item_count == 0 {
        0.0
    } else {
        item_count as f32 * DAILY_ITEM_WIDTH
            + (item_count.saturating_sub(1) as f32) * DAILY_ITEM_SPACING
    }
}

/// Virtualized index range for `discoverDailyTracks` (`cacheBuffer: 180`).
pub fn visible_daily_range(scroll_x: f32, viewport_width: f32, item_count: usize) -> Range<usize> {
    if item_count == 0 || !viewport_width.is_finite() || viewport_width <= 0.0 {
        return 0..0;
    }
    let sx = finite_non_negative(scroll_x);
    let start_x = (sx - DAILY_CACHE_BUFFER_PX).max(0.0);
    let end_x = sx + viewport_width + DAILY_CACHE_BUFFER_PX;
    let start = (start_x / DAILY_ITEM_STRIDE).floor() as usize;
    let end = ((end_x / DAILY_ITEM_STRIDE).ceil() as usize).min(item_count);
    if start >= end {
        0..0
    } else {
        start..end
    }
}

#[inline]
pub fn daily_item_x(index: usize) -> f32 {
    index as f32 * DAILY_ITEM_STRIDE
}

// ---------------------------------------------------------------------------
// Search history pill flow (`DiscoverPage.qml:237-256`)
// ---------------------------------------------------------------------------

/// Estimates the height of the wrapping `Flow` of `32px` pills with `8px` spacing.
pub fn estimate_history_flow_height(pill_widths: &[f32], container_width: f32) -> f32 {
    if pill_widths.is_empty() {
        return 0.0;
    }
    let max_w = finite_non_negative(container_width);
    let mut rows = 1usize;
    let mut line_x = 0.0f32;
    for raw_w in pill_widths {
        let w = finite_non_negative(*raw_w).max(HISTORY_PILL_MIN_WIDTH);
        if line_x == 0.0 {
            line_x = w;
        } else if max_w > 0.0 && line_x + HISTORY_PILL_SPACING + w > max_w {
            rows += 1;
            line_x = w;
        } else {
            line_x += HISTORY_PILL_SPACING + w;
        }
    }
    rows as f32 * HISTORY_PILL_HEIGHT + (rows.saturating_sub(1) as f32) * HISTORY_PILL_SPACING
}

/// Estimates a pill width for scroll clamping prior to font shaping.
pub fn estimate_history_pill_width(label: &str) -> f32 {
    let text_w: f32 = label
        .chars()
        .map(|ch| if ch.is_ascii() { 8.0 } else { 14.0 })
        .sum();
    (text_w + HISTORY_PILL_PAD_X).max(HISTORY_PILL_MIN_WIDTH)
}

// ---------------------------------------------------------------------------
// Vertical section stack & scroll clamping (`DiscoverPage.qml:106-115, 259`)
// ---------------------------------------------------------------------------

/// Resolved height breakdown for `discoverScroll` used by navigation/scroll clamping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiscoverVerticalLayout {
    pub page_width: f32,
    pub page_height: f32,
    pub content_width: f32,
    pub recommendations_y: f32,
    pub recommendations_height: f32,
    pub recommendations_grid_y: f32,
    pub chart_stage_y: f32,
    pub chart_stage_height: f32,
    pub daily_section_y: f32,
    pub daily_section_height: f32,
    pub history_section_y: f32,
    pub history_section_height: f32,
    pub sections_height: f32,
    pub content_height: f32,
    pub viewport_height: f32,
    pub max_scroll_y: f32,
}

#[allow(clippy::too_many_arguments)]
pub fn compute_vertical_layout(
    page_width: f32,
    page_height: f32,
    recommendation_count: usize,
    has_home_error: bool,
    history_pill_widths: &[f32],
    history_empty: bool,
) -> DiscoverVerticalLayout {
    let pw = finite_non_negative(page_width);
    let ph = finite_non_negative(page_height);
    let content_width = scroll_content_width(pw);

    let rec_error_h = if has_home_error {
        18.0 + RECOMMENDATIONS_SPACING
    } else {
        0.0
    };
    let rec_grid_h = recommendation_grid_height(content_width, recommendation_count);
    let rec_empty_h = if recommendation_count == 0 {
        20.0 + RECOMMENDATIONS_SPACING
    } else {
        0.0
    };
    let rec_grid_y = RECOMMENDATIONS_HEADER_HEIGHT + RECOMMENDATIONS_SPACING + rec_error_h;
    let recommendations_height = RECOMMENDATIONS_HEADER_HEIGHT
        + rec_error_h
        + if recommendation_count > 0 {
            RECOMMENDATIONS_SPACING + rec_grid_h
        } else {
            rec_empty_h
        };

    let recommendations_y = 0.0;
    let chart_stage_y = recommendations_y + recommendations_height + SECTION_SPACING;
    let daily_section_height = DAILY_HEADER_HEIGHT + DAILY_SECTION_SPACING + DAILY_LIST_HEIGHT;
    let daily_section_y = chart_stage_y + CHART_STAGE_HEIGHT + SECTION_SPACING;

    let history_body_h = if history_empty {
        18.0
    } else {
        estimate_history_flow_height(history_pill_widths, content_width)
    };
    let history_section_height = HISTORY_HEADER_HEIGHT + HISTORY_SECTION_SPACING + history_body_h;
    let history_section_y = daily_section_y + daily_section_height + SECTION_SPACING;

    let sections_height = history_section_y + history_section_height;
    let content_height = sections_height + SCROLL_BOTTOM_CLEARANCE;
    let viewport_height = (ph - SCROLL_MARGIN_TOP).max(0.0);
    let max_scroll_y = (content_height - viewport_height).max(0.0);

    DiscoverVerticalLayout {
        page_width: pw,
        page_height: ph,
        content_width,
        recommendations_y,
        recommendations_height,
        recommendations_grid_y: recommendations_y + rec_grid_y,
        chart_stage_y,
        chart_stage_height: CHART_STAGE_HEIGHT,
        daily_section_y,
        daily_section_height,
        history_section_y,
        history_section_height,
        sections_height,
        content_height,
        viewport_height,
        max_scroll_y,
    }
}

/// Clamps a scroll offset to `[0, max(0, content_size - viewport_size)]`.
#[inline]
pub fn clamp_scroll_offset(offset: f32, content_size: f32, viewport_size: f32) -> f32 {
    let max_offset = (finite_non_negative(content_size) - finite_non_negative(viewport_size)).max(0.0);
    finite_non_negative(offset).min(max_offset)
}

/// `DiscoverPage.qml:73-77`: converts wheel deltas into horizontal `contentX`.
/// Returns `(next_x, consumed)`.
pub fn horizontal_wheel_scroll(
    current_x: f32,
    content_width: f32,
    viewport_width: f32,
    pixel_x: f32,
    pixel_y: f32,
    angle_x: f32,
    angle_y: f32,
) -> (f32, bool) {
    let px_x = if pixel_x.is_finite() { pixel_x } else { 0.0 };
    let px_y = if pixel_y.is_finite() { pixel_y } else { 0.0 };
    let ang_x = if angle_x.is_finite() { angle_x } else { 0.0 };
    let ang_y = if angle_y.is_finite() { angle_y } else { 0.0 };
    let delta = if px_x != 0.0 {
        px_x
    } else if px_y != 0.0 {
        px_y
    } else if ang_x != 0.0 {
        ang_x * WHEEL_ANGLE_MULTIPLIER
    } else {
        ang_y * WHEEL_ANGLE_MULTIPLIER
    };
    let max_x = (finite_non_negative(content_width) - finite_non_negative(viewport_width)).max(0.0);
    let next_x = (finite_non_negative(current_x) - delta).clamp(0.0, max_x);
    let consumed = max_x > 0.0 && delta != 0.0;
    (next_x, consumed)
}

// ---------------------------------------------------------------------------
// SongRow geometry (`SongRow.qml:31, 52-59, 65-66, 107-108, 126, 132`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiscoverSongRowMetrics {
    pub row_width: f32,
    pub compact: bool,
    pub row_height: f32,
    pub row_radius: f32,
    pub number_width: f32,
    pub cover_x: f32,
    pub cover_size: f32,
    pub cover_radius: f32,
    pub title_x: f32,
    pub title_width: f32,
    pub actions_x: f32,
    pub actions_width: f32,
    pub action_slot_width: f32,
    pub album_x: f32,
    pub album_width: f32,
    pub time_x: f32,
    pub time_width: f32,
    pub title_font_size: f32,
    pub subtitle_font_size: f32,
    pub album_font_size: f32,
    pub time_font_size: f32,
}

pub fn compute_song_row_metrics(row_width: f32) -> DiscoverSongRowMetrics {
    let w = finite_non_negative(row_width);
    let compact = w > 0.0 && w < SONG_ROW_COMPACT_BREAKPOINT;
    let (row_height, number_width, cover_size, actions_width, time_width, title_font_size) =
        if compact {
            (
                SONG_ROW_COMPACT_HEIGHT,
                SONG_ROW_COMPACT_NUMBER_W,
                SONG_ROW_COMPACT_COVER,
                SONG_ROW_COMPACT_ACTIONS_W,
                SONG_ROW_COMPACT_TIME_W,
                12.0,
            )
        } else {
            (
                SONG_ROW_NORMAL_HEIGHT,
                SONG_ROW_NORMAL_NUMBER_W,
                SONG_ROW_NORMAL_COVER,
                SONG_ROW_NORMAL_ACTIONS_W,
                SONG_ROW_NORMAL_TIME_W,
                14.0,
            )
        };
    let cover_x = number_width + SONG_ROW_COVER_OFFSET_EXTRA;
    let title_x = number_width + cover_size + SONG_ROW_TITLE_OFFSET_EXTRA;
    let album_width = if compact {
        0.0
    } else {
        SONG_ROW_ALBUM_MIN_W.max(w * SONG_ROW_ALBUM_RATIO)
    };
    let title_width =
        (w - title_x - actions_width - album_width - time_width - 16.0).max(SONG_ROW_MIN_TITLE_W);
    let actions_x = title_x + title_width;
    let album_x = actions_x + actions_width + 8.0;
    let time_x = (w - time_width - SONG_ROW_RIGHT_PAD).max(0.0);

    DiscoverSongRowMetrics {
        row_width: w,
        compact,
        row_height,
        row_radius: SONG_ROW_RADIUS,
        number_width,
        cover_x,
        cover_size,
        cover_radius: SONG_ROW_COVER_RADIUS,
        title_x,
        title_width,
        actions_x,
        actions_width,
        action_slot_width: actions_width / 3.0,
        album_x,
        album_width,
        time_x,
        time_width,
        title_font_size,
        subtitle_font_size: 11.0,
        album_font_size: 12.0,
        time_font_size: 11.0,
    }
}

// ---------------------------------------------------------------------------
// Easing & animations (`DiscoverPage.qml:59-68, 90-91`, `AppTheme.qml:80-86`)
// ---------------------------------------------------------------------------

/// `AppTheme.qml:84-86`: returns `0.0` when motion is disabled or reduced motion is on.
pub fn effective_duration_ms(
    base_ms: f32,
    motion_enabled: bool,
    bright_style: bool,
    reduced_motion: bool,
) -> f32 {
    if !motion_enabled || reduced_motion || !base_ms.is_finite() || base_ms <= 0.0 {
        return 0.0;
    }
    let scale = if bright_style {
        MOTION_SCALE_BRIGHT
    } else {
        MOTION_SCALE_ELEGANT
    };
    (base_ms * scale + 0.5).floor().max(0.0)
}

#[inline]
pub fn ease_out_cubic(t: f32) -> f32 {
    let x = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        1.0
    };
    1.0 - (1.0 - x).powi(3)
}

#[inline]
fn cubic_bezier_coord(u: f64, p1: f64, p2: f64) -> f64 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

#[inline]
fn cubic_bezier_deriv(u: f64, p1: f64, p2: f64) -> f64 {
    let inv = 1.0 - u;
    3.0 * inv * inv * p1 + 6.0 * inv * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
}

/// Evaluates CSS/Qt cubic-bezier `(x1, y1, x2, y2)` at normalized progress `t`.
pub fn cubic_bezier_ease(t: f32, bezier: (f64, f64, f64, f64)) -> f32 {
    if !t.is_finite() || t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let (x1, y1, x2, y2) = bezier;
    let target = t as f64;
    let mut u = target;
    for _ in 0..8 {
        let err = cubic_bezier_coord(u, x1, x2) - target;
        if err.abs() < 1.0e-7 {
            return cubic_bezier_coord(u, y1, y2).clamp(0.0, 1.0) as f32;
        }
        let d = cubic_bezier_deriv(u, x1, x2);
        if d.abs() < 1.0e-6 {
            break;
        }
        let next = u - err / d;
        if !(0.0..=1.0).contains(&next) {
            break;
        }
        u = next;
    }
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if cubic_bezier_coord(mid, x1, x2) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    cubic_bezier_coord(0.5 * (lo + hi), y1, y2).clamp(0.0, 1.0) as f32
}

/// Easing profile used by scalar animators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EasingKind {
    Linear,
    OutCubic,
    DiscoverBezier,
    RoundButtonBezier,
}

impl EasingKind {
    pub fn apply(self, t: f32) -> f32 {
        match self {
            Self::Linear => {
                if t.is_finite() {
                    t.clamp(0.0, 1.0)
                } else {
                    1.0
                }
            }
            Self::OutCubic => ease_out_cubic(t),
            Self::DiscoverBezier => cubic_bezier_ease(t, DISCOVER_BEZIER),
            Self::RoundButtonBezier => cubic_bezier_ease(t, ROUND_BTN_BEZIER),
        }
    }
}

/// Continuous scalar animator supporting mid-flight reversal without jumping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScalarAnimator {
    current: f32,
    from: f32,
    target: f32,
    started_at_ms: Option<f64>,
    duration_ms: f32,
    base_duration_ms: f32,
    easing: EasingKind,
    scale_by_remaining_distance: bool,
}

impl ScalarAnimator {
    pub const fn new(
        initial: f32,
        base_duration_ms: f32,
        easing: EasingKind,
        scale_by_remaining_distance: bool,
    ) -> Self {
        Self {
            current: initial,
            from: initial,
            target: initial,
            started_at_ms: None,
            duration_ms: 0.0,
            base_duration_ms,
            easing,
            scale_by_remaining_distance,
        }
    }

    #[inline]
    pub const fn value(&self) -> f32 {
        self.current
    }

    #[inline]
    pub const fn target(&self) -> f32 {
        self.target
    }

    #[inline]
    pub const fn is_animating(&self) -> bool {
        self.started_at_ms.is_some()
    }

    pub fn snap(&mut self, value: f32) {
        self.current = value;
        self.from = value;
        self.target = value;
        self.started_at_ms = None;
        self.duration_ms = 0.0;
    }

    /// Retargets smoothly from the current animated value. Returns `true` if animating.
    pub fn set_target(
        &mut self,
        target: f32,
        now_ms: f64,
        motion_enabled: bool,
        bright_style: bool,
        reduced_motion: bool,
    ) -> bool {
        let _ = self.advance(now_ms, motion_enabled, reduced_motion);
        if (target - self.target).abs() < 1.0e-4 && self.started_at_ms.is_some() {
            return true;
        }
        if (target - self.current).abs() < 1.0e-4 {
            self.snap(target);
            return false;
        }
        let distance_factor = if self.scale_by_remaining_distance {
            (target - self.current).abs().clamp(0.0, 1.0)
        } else {
            1.0
        };
        let dur = effective_duration_ms(
            self.base_duration_ms * distance_factor,
            motion_enabled,
            bright_style,
            reduced_motion,
        );
        if dur <= 0.0 || !now_ms.is_finite() {
            self.snap(target);
            return false;
        }
        self.from = self.current;
        self.target = target;
        self.started_at_ms = Some(now_ms);
        self.duration_ms = dur;
        true
    }

    /// Advances to `now_ms`. Returns `(value, still_animating)`.
    pub fn advance(
        &mut self,
        now_ms: f64,
        motion_enabled: bool,
        reduced_motion: bool,
    ) -> (f32, bool) {
        if !motion_enabled || reduced_motion {
            if self.started_at_ms.is_some() || (self.current - self.target).abs() >= 1.0e-4 {
                self.snap(self.target);
            }
            return (self.current, false);
        }
        let Some(start) = self.started_at_ms else {
            return (self.current, false);
        };
        if self.duration_ms <= 0.0 || !now_ms.is_finite() {
            self.snap(self.target);
            return (self.current, false);
        }
        let elapsed = (now_ms - start).max(0.0) as f32;
        if elapsed >= self.duration_ms {
            self.snap(self.target);
            return (self.current, false);
        }
        let eased = self.easing.apply((elapsed / self.duration_ms).clamp(0.0, 1.0));
        let next = self.from + (self.target - self.from) * eased;
        if (next - self.target).abs() <= 5.0e-4 {
            self.snap(self.target);
            (self.current, false)
        } else {
            self.current = next;
            (self.current, true)
        }
    }
}

/// Phase of `DiscoverPage.qml:59-64` sequential recommendation swap transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecommendationTransitionPhase {
    Idle,
    FadingOut,
    FadingIn,
}

/// State machine for `recommendationTransition` (`100ms` fade-out → swap → `220ms` fade-in).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecommendationTransition {
    phase: RecommendationTransitionPhase,
    opacity: f32,
    from_opacity: f32,
    started_at_ms: Option<f64>,
    duration_ms: f32,
}

impl Default for RecommendationTransition {
    fn default() -> Self {
        Self::new()
    }
}

impl RecommendationTransition {
    pub const fn new() -> Self {
        Self {
            phase: RecommendationTransitionPhase::Idle,
            opacity: 1.0,
            from_opacity: 1.0,
            started_at_ms: None,
            duration_ms: 0.0,
        }
    }

    #[inline]
    pub const fn phase(&self) -> RecommendationTransitionPhase {
        self.phase
    }

    #[inline]
    pub const fn opacity(&self) -> f32 {
        self.opacity
    }

    #[inline]
    pub const fn is_running(&self) -> bool {
        !matches!(self.phase, RecommendationTransitionPhase::Idle)
    }

    /// Forces completion immediately (used when hidden or reduced motion enabled).
    pub fn finish_immediately(&mut self) {
        self.phase = RecommendationTransitionPhase::Idle;
        self.opacity = 1.0;
        self.from_opacity = 1.0;
        self.started_at_ms = None;
        self.duration_ms = 0.0;
    }

    /// Begins a swap transition. Returns `true` if the caller should swap rows right now.
    pub fn begin(
        &mut self,
        had_rows: bool,
        visible: bool,
        now_ms: f64,
        motion_enabled: bool,
        bright_style: bool,
        reduced_motion: bool,
    ) -> bool {
        if !visible || !motion_enabled || reduced_motion || !now_ms.is_finite() {
            self.finish_immediately();
            return true;
        }
        let fade_out_ms = if had_rows {
            effective_duration_ms(
                RECOMMENDATION_FADE_OUT_MS,
                motion_enabled,
                bright_style,
                reduced_motion,
            )
        } else {
            0.0
        };
        if fade_out_ms > 0.0 && self.opacity > 0.001 {
            self.phase = RecommendationTransitionPhase::FadingOut;
            self.from_opacity = self.opacity;
            self.started_at_ms = Some(now_ms);
            self.duration_ms = fade_out_ms * self.opacity.clamp(0.0, 1.0);
            false
        } else {
            self.opacity = 0.0;
            self.from_opacity = 0.0;
            self.phase = RecommendationTransitionPhase::FadingIn;
            self.started_at_ms = Some(now_ms);
            self.duration_ms = effective_duration_ms(
                RECOMMENDATION_FADE_IN_MS,
                motion_enabled,
                bright_style,
                reduced_motion,
            );
            true
        }
    }

    /// Advances the transition. Returns `(should_swap_now, still_running)`.
    pub fn advance(
        &mut self,
        now_ms: f64,
        visible: bool,
        motion_enabled: bool,
        bright_style: bool,
        reduced_motion: bool,
    ) -> (bool, bool) {
        if self.phase == RecommendationTransitionPhase::Idle {
            return (false, false);
        }
        if !visible || !motion_enabled || reduced_motion || !now_ms.is_finite() {
            let need_swap = self.phase == RecommendationTransitionPhase::FadingOut;
            self.finish_immediately();
            return (need_swap, false);
        }
        let Some(start) = self.started_at_ms else {
            let need_swap = self.phase == RecommendationTransitionPhase::FadingOut;
            self.finish_immediately();
            return (need_swap, false);
        };
        let elapsed = (now_ms - start).max(0.0) as f32;
        match self.phase {
            RecommendationTransitionPhase::Idle => (false, false),
            RecommendationTransitionPhase::FadingOut => {
                if self.duration_ms <= 0.0 || elapsed >= self.duration_ms {
                    let fade_in_ms = effective_duration_ms(
                        RECOMMENDATION_FADE_IN_MS,
                        motion_enabled,
                        bright_style,
                        reduced_motion,
                    );
                    self.opacity = 0.0;
                    self.from_opacity = 0.0;
                    if fade_in_ms <= 0.0 {
                        self.finish_immediately();
                        (true, false)
                    } else {
                        self.phase = RecommendationTransitionPhase::FadingIn;
                        self.started_at_ms = Some(start + self.duration_ms as f64);
                        self.duration_ms = fade_in_ms;
                        // Apply any overshoot elapsed time into the fade-in phase cleanly.
                        let (_, running) =
                            self.advance(now_ms, visible, motion_enabled, bright_style, reduced_motion);
                        (true, running)
                    }
                } else {
                    let t = (elapsed / self.duration_ms).clamp(0.0, 1.0);
                    self.opacity = self.from_opacity * (1.0 - t);
                    (false, true)
                }
            }
            RecommendationTransitionPhase::FadingIn => {
                if self.duration_ms <= 0.0 || elapsed >= self.duration_ms {
                    self.finish_immediately();
                    (false, false)
                } else {
                    let t = (elapsed / self.duration_ms).clamp(0.0, 1.0);
                    let eased = cubic_bezier_ease(t, DISCOVER_BEZIER);
                    self.opacity = self.from_opacity + (1.0 - self.from_opacity) * eased;
                    (false, true)
                }
            }
        }
    }
}
