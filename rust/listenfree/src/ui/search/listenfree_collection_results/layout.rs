//! Pure device-independent layout, palette, virtualization, scroll-clamping, and
//! interaction-motion helpers for ListenFree's original `SearchPage` collection
//! results grid (`searchCollectionGrid` for playlists and albums).
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SearchPage.qml` (lines 13-38, 100-125, 178-198)
//! - `music_player_desktop/components/ArtworkTile.qml` (lines 4-44)
//! - `music_player_desktop/components/CoverArt.qml` (lines 60-76)
//! - `music_player_desktop/components/ScrollPosition.qml` (lines 11-50)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 56-62, 80-86)
//!
//! Zero GPUI or external crate dependencies so this module compiles and tests
//! standalone under `rustc --edition=2024 --test -D warnings`.

use std::ops::Range;

// ---------------------------------------------------------------------------
// Exact QML geometry, typography, color, and motion constants
// ---------------------------------------------------------------------------

/// `SearchPage.qml:102`: `x: 8; y: 58; width: parent.width - 16`.
pub const GRID_X: f32 = 8.0;
pub const GRID_Y: f32 = 58.0;
pub const GRID_HORIZONTAL_INSET: f32 = 8.0;
pub const GRID_WIDTH_PADDING: f32 = 16.0;

/// `SearchPage.qml:106`: `cacheBuffer: 120`.
pub const GRID_CACHE_BUFFER_PX: f32 = 120.0;

/// `SearchPage.qml:108`: `Math.max(3, Math.min(5, Math.floor(width / 145)))`.
pub const MIN_COLUMNS: usize = 3;
pub const MAX_COLUMNS: usize = 5;
pub const COLUMN_DIVISOR: f32 = 145.0;

/// `SearchPage.qml:109, 114`:
/// `cellHeight: cellWidth - 28/3 + 54`
/// `ArtworkTile { x: 14/3; y: 2; size: cell.width - 28/3 }`
pub const TILE_INSET_X: f32 = 14.0 / 3.0;
pub const TILE_INSET_Y: f32 = 2.0;
pub const TILE_WIDTH_LOSS: f32 = 28.0 / 3.0;
pub const CELL_EXTRA_HEIGHT: f32 = 54.0;

/// `ArtworkTile.qml:17, 25, 28-40`.
pub const TILE_HEIGHT_EXTRA: f32 = 43.0;
pub const TILE_CORNER_RADIUS_DIVISOR: f32 = 10.0;
pub const TILE_TITLE_OFFSET_Y: f32 = 7.0;
pub const TILE_SUBTITLE_OFFSET_Y: f32 = 26.0;
pub const TILE_TITLE_FONT_SIZE: f32 = 13.0;
pub const TILE_SUBTITLE_FONT_SIZE: f32 = 10.0;

/// `ArtworkTile.qml:11` (`sourcePixelSize: 320`) & `AppTheme.qml:33` cap.
pub const DEFAULT_SOURCE_PIXEL_SIZE: u32 = 320;
pub const MAX_ARTWORK_PIXEL_SIZE: u32 = 2400;

/// `CoverArt.qml:74-75`: bare rounded backing (`#8597a5`) and glyph (`#e0ffffff`).
pub const PLACEHOLDER_BG_RGB: u32 = 0x85_97_A5;
/// GPUI `rgba` byte order: `0xRR_GG_BB_AA`.
pub const PLACEHOLDER_GLYPH_RGBA: u32 = 0xFF_FF_FF_E0;
pub const PLACEHOLDER_GLYPH_RATIO: f32 = 0.5;
pub const PLACEHOLDER_GLYPH_MAX_SIZE: f32 = 30.0;

/// `SearchPage.qml:187-196` empty-result column.
pub const EMPTY_SPACING: f32 = 8.0;
pub const EMPTY_TITLE_FONT_SIZE: f32 = 16.0;
pub const EMPTY_SUBTITLE_FONT_SIZE: f32 = 12.0;

/// `SearchPage.qml:132`: `height: 56 + 110` (must match #78 pagination footer).
pub const FOOTER_CONTROLS_HEIGHT: f32 = 56.0;
pub const FOOTER_PLAYER_CLEARANCE: f32 = 110.0;
pub const FOOTER_TOTAL_HEIGHT: f32 = FOOTER_CONTROLS_HEIGHT + FOOTER_PLAYER_CLEARANCE;

/// `ArtworkTile.qml:18-19` & `AppTheme.qml:80-86`.
pub const SCALE_REST: f32 = 1.0;
pub const SCALE_HOVER: f32 = 1.025;
pub const SCALE_PRESSED: f32 = 0.96;
pub const INTERACTION_DURATION_BASE_MS: f32 = 150.0;
pub const MOTION_SCALE_ELEGANT: f32 = 1.0;
pub const MOTION_SCALE_BRIGHT: f32 = 0.72;

/// `ScrollPosition.qml:50` debounced persistence delay.
pub const SCROLL_SAVE_DEBOUNCE_MS: u64 = 250;

// ---------------------------------------------------------------------------
// Theme palette (`AppTheme.qml:56-62`, `CoverArt.qml:74-75`)
// ---------------------------------------------------------------------------

/// Color tokens matching `AppTheme.qml` (`canvasDark` drives text contrast).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollectionPalette {
    pub dark_mode: bool,
    pub canvas_dark: bool,
    /// `AppTheme.qml:61`: `canvasDark ? "#f9fbff" : "#20262b"`.
    pub canvas_text_rgb: u32,
    /// `AppTheme.qml:62`: `canvasDark ? "#d4dce5" : "#4e5864"`.
    pub canvas_secondary_rgb: u32,
    /// `CoverArt.qml:74`: `#8597a5`.
    pub placeholder_bg_rgb: u32,
    /// `CoverArt.qml:75`: `#e0ffffff` (GPUI `0xRR_GG_BB_AA`).
    pub placeholder_glyph_rgba: u32,
}

impl CollectionPalette {
    pub const fn for_theme(dark_mode: bool, canvas_dark: bool) -> Self {
        let (canvas_text_rgb, canvas_secondary_rgb) = if canvas_dark {
            (0xF9_FB_FF, 0xD4_DC_E5)
        } else {
            (0x20_26_2B, 0x4E_58_64)
        };
        Self {
            dark_mode,
            canvas_dark,
            canvas_text_rgb,
            canvas_secondary_rgb,
            placeholder_bg_rgb: PLACEHOLDER_BG_RGB,
            placeholder_glyph_rgba: PLACEHOLDER_GLYPH_RGBA,
        }
    }
}

// ---------------------------------------------------------------------------
// Geometry types & calculations (`SearchPage.qml:102-119`, `ArtworkTile.qml`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    /// Translates a grid-local rectangle into `SearchPage` coordinates.
    pub fn to_page_coords(self, layout: &CollectionGridLayout) -> Self {
        Self {
            x: self.x + layout.grid_x,
            y: self.y + layout.grid_y,
            width: self.width,
            height: self.height,
        }
    }
}

/// Complete resolved geometry for `searchCollectionGrid`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollectionGridLayout {
    pub page_width: f32,
    pub page_height: f32,
    pub grid_x: f32,
    pub grid_y: f32,
    pub grid_width: f32,
    pub grid_height: f32,
    pub columns: usize,
    pub cell_width: f32,
    pub cell_height: f32,
    pub tile_inset_x: f32,
    pub tile_inset_y: f32,
    pub tile_size: f32,
    pub tile_height: f32,
    pub corner_radius: f32,
    pub placeholder_glyph_size: f32,
    pub title_y: f32,
    pub subtitle_y: f32,
    pub cache_buffer_px: f32,
}

/// Bounded row windows and footer visibility for virtualized painting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisibleCollectionWindow {
    /// Rows intersecting the visible viewport `[scroll_y, scroll_y + grid_height]`.
    pub paint_range: Range<usize>,
    /// Rows intersecting `[scroll_y - cache_buffer, scroll_y + grid_height + cache_buffer]`.
    pub prefetch_range: Range<usize>,
    /// Whether the footer band `[items_height, items_height + footer_height]`
    /// intersects the prefetch viewport.
    pub footer_visible: bool,
}

/// Scaled visual metrics for one `ArtworkTile` during hover/press animation.
/// The outer interactive hitbox remains unscaled at `(tile_size, tile_height)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaledTileMetrics {
    pub scale: f32,
    pub visual_left: f32,
    pub visual_top: f32,
    pub visual_width: f32,
    pub visual_height: f32,
    pub artwork_size: f32,
    pub corner_radius: f32,
    pub glyph_size: f32,
    pub title_y: f32,
    pub subtitle_y: f32,
    pub title_font_size: f32,
    pub subtitle_font_size: f32,
}

#[inline]
pub fn finite_non_negative(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

#[inline]
fn sanitize_dpr(device_pixel_ratio: f32) -> f32 {
    if device_pixel_ratio.is_finite() {
        device_pixel_ratio.max(1.0)
    } else {
        1.0
    }
}

/// `SearchPage.qml:108`: `Math.max(3, Math.min(5, Math.floor(width / 145)))`.
pub fn column_count(grid_width: f32) -> usize {
    let w = finite_non_negative(grid_width) as f64;
    let raw = (w / COLUMN_DIVISOR as f64).floor();
    if !raw.is_finite() || raw <= MIN_COLUMNS as f64 {
        MIN_COLUMNS
    } else if raw >= MAX_COLUMNS as f64 {
        MAX_COLUMNS
    } else {
        raw as usize
    }
}

/// `ArtworkTile.qml:25` (`portrait: false`): `width / 10`.
pub fn tile_corner_radius(tile_size: f32) -> f32 {
    finite_non_negative(tile_size) / TILE_CORNER_RADIUS_DIVISOR
}

/// `CoverArt.qml:75`: `Math.min(30, parent.width * 0.5)`.
pub fn placeholder_glyph_size(tile_size: f32) -> f32 {
    (finite_non_negative(tile_size) * PLACEHOLDER_GLYPH_RATIO).min(PLACEHOLDER_GLYPH_MAX_SIZE)
}

/// Resolves an unscaled decode hint from either an explicit host value or
/// `ArtworkTile.qml:11` (`320`), scaled by DPR and capped per `AppTheme.qml:33`.
///
/// Deliberately independent of hover/press animation scale so pointer
/// interactions never thrash image decoder caches.
pub fn resolve_source_pixel_size(explicit_source_pixel_size: u32, device_pixel_ratio: f32) -> u32 {
    if explicit_source_pixel_size > 0 {
        return explicit_source_pixel_size.min(MAX_ARTWORK_PIXEL_SIZE);
    }
    let dpr = sanitize_dpr(device_pixel_ratio);
    ((DEFAULT_SOURCE_PIXEL_SIZE as f32) * dpr)
        .ceil()
        .min(MAX_ARTWORK_PIXEL_SIZE as f32) as u32
}

/// Tier-based decode hint helper mirroring `CoverArt.qml:60` + `AppTheme.qml:31-34`.
pub fn artwork_pixels_for_tile(tile_size: f32, device_pixel_ratio: f32) -> u32 {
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
    (tier_base * sanitize_dpr(device_pixel_ratio))
        .ceil()
        .min(MAX_ARTWORK_PIXEL_SIZE as f32) as u32
}

/// Computes exact `searchCollectionGrid` geometry from the enclosing `SearchPage` size.
pub fn compute_collection_grid_layout(page_width: f32, page_height: f32) -> CollectionGridLayout {
    let page_w = finite_non_negative(page_width);
    let page_h = finite_non_negative(page_height);
    let grid_width = (page_w - GRID_WIDTH_PADDING).max(0.0);
    let grid_height = (page_h - GRID_Y).max(0.0);
    build_layout(page_w, page_h, grid_width, grid_height)
}

/// Computes exact `searchCollectionGrid` geometry from measured grid bounds directly,
/// avoiding `+16/-16` float round-trip drift inside `Element::prepaint`.
pub fn compute_collection_grid_layout_for_grid_size(
    grid_width: f32,
    grid_height: f32,
) -> CollectionGridLayout {
    let gw = finite_non_negative(grid_width);
    let gh = finite_non_negative(grid_height);
    build_layout(gw + GRID_WIDTH_PADDING, gh + GRID_Y, gw, gh)
}

fn build_layout(
    page_width: f32,
    page_height: f32,
    grid_width: f32,
    grid_height: f32,
) -> CollectionGridLayout {
    let columns = column_count(grid_width);
    let cell_width = grid_width / columns as f32;
    // Bit-identical to QML `cellWidth - 28/3 + 54` whenever `cellWidth >= 28/3`
    // (i.e. `grid_width >= 28px`, `page_width >= 44px`), while avoiding negative
    // tile sizes on degenerate zero-width layouts.
    let tile_size = (cell_width - TILE_WIDTH_LOSS).max(0.0);
    let cell_height = tile_size + CELL_EXTRA_HEIGHT;
    let tile_height = tile_size + TILE_HEIGHT_EXTRA;
    let corner_radius = tile_corner_radius(tile_size);
    let glyph_size = placeholder_glyph_size(tile_size);

    CollectionGridLayout {
        page_width,
        page_height,
        grid_x: GRID_X,
        grid_y: GRID_Y,
        grid_width,
        grid_height,
        columns,
        cell_width,
        cell_height,
        tile_inset_x: TILE_INSET_X,
        tile_inset_y: TILE_INSET_Y,
        tile_size,
        tile_height,
        corner_radius,
        placeholder_glyph_size: glyph_size,
        title_y: tile_size + TILE_TITLE_OFFSET_Y,
        subtitle_y: tile_size + TILE_SUBTITLE_OFFSET_Y,
        cache_buffer_px: GRID_CACHE_BUFFER_PX,
    }
}

/// Computes centered visual metrics for `scale` inside the fixed unscaled hitbox.
pub fn scaled_tile_metrics(layout: &CollectionGridLayout, raw_scale: f32) -> ScaledTileMetrics {
    let scale = if raw_scale.is_finite() && raw_scale > 0.0 {
        raw_scale
    } else {
        SCALE_REST
    };
    let artwork_size = layout.tile_size * scale;
    let visual_height = layout.tile_height * scale;
    ScaledTileMetrics {
        scale,
        visual_left: (layout.tile_size - artwork_size) * 0.5,
        visual_top: (layout.tile_height - visual_height) * 0.5,
        visual_width: artwork_size,
        visual_height,
        artwork_size,
        corner_radius: layout.corner_radius * scale,
        glyph_size: layout.placeholder_glyph_size * scale,
        title_y: layout.title_y * scale,
        subtitle_y: layout.subtitle_y * scale,
        title_font_size: TILE_TITLE_FONT_SIZE * scale,
        subtitle_font_size: TILE_SUBTITLE_FONT_SIZE * scale,
    }
}

// ---------------------------------------------------------------------------
// Virtualization & cell rectangles
// ---------------------------------------------------------------------------

pub fn row_count(item_count: usize, columns: usize) -> usize {
    if item_count == 0 {
        return 0;
    }
    item_count.div_ceil(columns.max(1))
}

pub fn row_item_range(row_index: usize, item_count: usize, columns: usize) -> Range<usize> {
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

pub fn items_content_height(item_count: usize, layout: &CollectionGridLayout) -> f32 {
    (row_count(item_count, layout.columns) as f64 * finite_non_negative(layout.cell_height) as f64)
        as f32
}

/// Full scrollable height including an optional inline footer positioned
/// immediately after the final row (matching Qt Quick `GridView.footer`).
pub fn total_content_height(
    item_count: usize,
    layout: &CollectionGridLayout,
    footer_height: f32,
) -> f32 {
    items_content_height(item_count, layout) + finite_non_negative(footer_height)
}

/// Grid-local rectangle for cell `index`.
pub fn cell_rect(layout: &CollectionGridLayout, index: usize, item_count: usize) -> Option<Rect> {
    if index >= item_count {
        return None;
    }
    let cols = layout.columns.max(1);
    let row = index / cols;
    let col = index % cols;
    Some(Rect {
        x: col as f32 * layout.cell_width,
        y: (row as f64 * layout.cell_height as f64) as f32,
        width: layout.cell_width,
        height: layout.cell_height,
    })
}

/// Grid-local fixed hitbox rectangle for `ArtworkTile` inside cell `index`.
pub fn tile_rect(layout: &CollectionGridLayout, index: usize, item_count: usize) -> Option<Rect> {
    let cell = cell_rect(layout, index, item_count)?;
    Some(Rect {
        x: cell.x + layout.tile_inset_x,
        y: cell.y + layout.tile_inset_y,
        width: layout.tile_size,
        height: layout.tile_height,
    })
}

/// Grid-local square cover rectangle inside `ArtworkTile` at `index`.
pub fn artwork_rect(
    layout: &CollectionGridLayout,
    index: usize,
    item_count: usize,
) -> Option<Rect> {
    let tile = tile_rect(layout, index, item_count)?;
    Some(Rect {
        x: tile.x,
        y: tile.y,
        width: layout.tile_size,
        height: layout.tile_size,
    })
}

fn row_range_for_y_span(rows: usize, start_y: f64, end_y: f64, cell_height: f64) -> Range<usize> {
    if rows == 0 || !cell_height.is_finite() || cell_height <= 0.0 || end_y <= start_y {
        return 0..0;
    }
    let s = start_y.max(0.0);
    let e = end_y.max(0.0);
    let first_f = (s / cell_height).floor();
    let last_f = (e / cell_height).ceil();
    let first = if !first_f.is_finite() || first_f <= 0.0 {
        0
    } else if first_f >= rows as f64 {
        rows
    } else {
        first_f as usize
    };
    let last_excl = if !last_f.is_finite() || last_f <= 0.0 {
        0
    } else if last_f >= rows as f64 {
        rows
    } else {
        last_f as usize
    };
    first.min(last_excl)..last_excl
}

/// Computes bounded paint and prefetch row ranges using `f64` intermediates so
/// large catalogs (10,000+ rows) do not suffer precision drift at row boundaries.
pub fn compute_visible_window(
    layout: &CollectionGridLayout,
    item_count: usize,
    scroll_y: f32,
    footer_height: f32,
) -> VisibleCollectionWindow {
    let scroll = finite_non_negative(scroll_y) as f64;
    let gh = finite_non_negative(layout.grid_height) as f64;
    let cache = finite_non_negative(layout.cache_buffer_px) as f64;
    let fh = finite_non_negative(footer_height) as f64;
    let rows = row_count(item_count, layout.columns);
    let cell_h = finite_non_negative(layout.cell_height) as f64;
    let items_h = rows as f64 * cell_h;

    if gh <= 0.0 {
        return VisibleCollectionWindow {
            paint_range: 0..0,
            prefetch_range: 0..0,
            footer_visible: false,
        };
    }

    let paint_range = row_range_for_y_span(rows, scroll, scroll + gh, cell_h);
    let raw_prefetch = row_range_for_y_span(rows, scroll - cache, scroll + gh + cache, cell_h);
    let prefetch_range =
        raw_prefetch.start.min(paint_range.start)..raw_prefetch.end.max(paint_range.end);

    let prefetch_top = (scroll - cache).max(0.0);
    let prefetch_bottom = scroll + gh + cache;
    let footer_top = items_h;
    let footer_bottom = items_h + fh;
    let footer_visible = fh > 0.0 && footer_bottom >= prefetch_top && footer_top <= prefetch_bottom;

    VisibleCollectionWindow {
        paint_range,
        prefetch_range,
        footer_visible,
    }
}

// ---------------------------------------------------------------------------
// Scroll clamping (`ScrollPosition.qml:15-19, 27-33`)
// ---------------------------------------------------------------------------

pub fn max_scroll_offset(content_height: f32, viewport_height: f32) -> f32 {
    (finite_non_negative(content_height) - finite_non_negative(viewport_height)).max(0.0)
}

pub fn clamp_scroll_offset(offset_y: f32, content_height: f32, viewport_height: f32) -> f32 {
    finite_non_negative(offset_y).min(max_scroll_offset(content_height, viewport_height))
}

// ---------------------------------------------------------------------------
// Pointer scale & OutCubic easing (`ArtworkTile.qml:18-19`, `AppTheme.qml:80-86`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TileInteractionState {
    pub hovered: bool,
    pub pressed: bool,
}

impl TileInteractionState {
    pub const fn is_idle(self) -> bool {
        !self.hovered && !self.pressed
    }
}

/// `ArtworkTile.qml:18`: `tap.pressed ? .96 : hover.hovered ? 1.025 : 1`.
pub const fn target_tile_scale(state: TileInteractionState) -> f32 {
    if state.pressed {
        SCALE_PRESSED
    } else if state.hovered {
        SCALE_HOVER
    } else {
        SCALE_REST
    }
}

/// `AppTheme.qml:84-86`: `motionEnabled ? max(0, round(baseMs * motionScale)) : 0`,
/// returning `0.0` when `reduced_motion` is active.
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

/// `Easing.OutCubic` (`ArtworkTile.qml:19`).
pub fn ease_out_cubic(progress: f32) -> f32 {
    let t = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        1.0
    };
    1.0 - (1.0 - t).powi(3)
}

/// Per-tile `OutCubic` scale animator that converges cleanly and stops
/// scheduling frames when idle (zero idle redraws).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileScaleAnimator {
    pointer: TileInteractionState,
    current: f32,
    from: f32,
    target: f32,
    started_at_ms: Option<f64>,
    duration_ms: f32,
}

impl Default for TileScaleAnimator {
    fn default() -> Self {
        Self::new()
    }
}

impl TileScaleAnimator {
    pub const fn new() -> Self {
        Self {
            pointer: TileInteractionState {
                hovered: false,
                pressed: false,
            },
            current: SCALE_REST,
            from: SCALE_REST,
            target: SCALE_REST,
            started_at_ms: None,
            duration_ms: 0.0,
        }
    }

    #[inline]
    pub const fn pointer(&self) -> TileInteractionState {
        self.pointer
    }

    #[inline]
    pub const fn scale(&self) -> f32 {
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

    /// True when the tile is at rest (`1.0`), unhovered, unpressed, and not animating,
    /// allowing sparse animator maps to prune the entry completely.
    #[inline]
    pub fn can_prune(&self) -> bool {
        self.pointer.is_idle()
            && self.started_at_ms.is_none()
            && (self.current - SCALE_REST).abs() < 1.0e-4
    }

    pub fn snap(&mut self, value: f32) {
        self.current = value;
        self.from = value;
        self.target = value;
        self.started_at_ms = None;
        self.duration_ms = 0.0;
    }

    /// Updates pointer flags and starts/retargets the `150ms OutCubic` transition
    /// (scaled by `AppTheme.motionScale`). Returns `true` when animating.
    pub fn set_pointer(
        &mut self,
        pointer: TileInteractionState,
        now_ms: f64,
        motion_enabled: bool,
        bright_style: bool,
        reduced_motion: bool,
    ) -> bool {
        let _ = self.advance(now_ms, motion_enabled, reduced_motion);
        self.pointer = pointer;
        let next = target_tile_scale(pointer);
        if (next - self.target).abs() < 1.0e-4 && self.started_at_ms.is_some() {
            return true;
        }
        if (next - self.current).abs() < 1.0e-4 {
            self.snap(next);
            return false;
        }
        let dur = effective_duration_ms(
            INTERACTION_DURATION_BASE_MS,
            motion_enabled,
            bright_style,
            reduced_motion,
        );
        if dur <= 0.0 || !now_ms.is_finite() {
            self.snap(next);
            return false;
        }
        self.from = self.current;
        self.target = next;
        self.started_at_ms = Some(now_ms);
        self.duration_ms = dur;
        true
    }

    /// Advances to `now_ms`, returning `(scale, still_animating)`.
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
        let progress = (elapsed / self.duration_ms).clamp(0.0, 1.0);
        let eased = ease_out_cubic(progress);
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
