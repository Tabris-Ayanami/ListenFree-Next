//! Pure device-independent layout, palette, virtualization, wheel, scroll-clamping,
//! and animation helpers for ListenFree's original `RadioPage.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/RadioPage.qml` (lines 1-198)
//! - `music_player_desktop/components/SegmentedTabBar.qml` (lines 1-93)
//! - `music_player_desktop/components/CoverArt.qml` (lines 60-76)
//! - `music_player_desktop/components/SongRow.qml` (lines 31-149)
//! - `music_player_desktop/components/UiButton.qml` (lines 13-55)
//! - `music_player_desktop/components/RoundIconButton.qml` (lines 15-146)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 56-114)
//! - `music_player_desktop/components/ScrollPosition.qml` (lines 11-50)
//!
//! Zero GPUI or external crate dependencies so this module compiles and tests
//! standalone under `rustc --edition=2024 --test -D warnings`.

use std::ops::Range;

// ---------------------------------------------------------------------------
// Exact QML geometry, typography, color, and motion constants
// ---------------------------------------------------------------------------

/// `RadioPage.qml:35`: sources bar geometry (`x: 24, y: 14, w: parent - 48, h: 72`).
pub const PAGE_MARGIN_X: f32 = 24.0;
pub const SOURCES_Y: f32 = 14.0;
pub const SOURCES_WIDTH_INSET: f32 = 48.0;
pub const SOURCES_HEIGHT: f32 = 72.0;
pub const SOURCES_RADIUS: f32 = 22.0;
pub const SOURCES_INNER_MARGIN: f32 = 4.0;
pub const SOURCE_SLOT_COUNT: usize = 3;
pub const SOURCE_SLOT_HEIGHT: f32 = SOURCES_HEIGHT - SOURCES_INNER_MARGIN * 2.0; // 64.0
pub const SOURCE_SLOT_RADIUS: f32 = 18.0;
pub const SOURCE_SLOT_WEIGHT_SELECTED: f32 = 2.0;
pub const SOURCE_SLOT_WEIGHT_IDLE: f32 = 1.0;
pub const SOURCE_SLOT_WEIGHT_SUM: f32 = 4.0;
pub const SOURCE_SLOT_TEXT_X: f32 = 18.0;
pub const SOURCE_SLOT_TEXT_INSET: f32 = 36.0;
pub const SOURCE_SLOT_TEXT_SPACING: f32 = 5.0;
pub const SOURCE_TITLE_FONT_SIZE: f32 = 16.0;
pub const SOURCE_DESC_FONT_SIZE: f32 = 11.0;

/// `RadioPage.qml:38-40`: GlassSurface metadata (sampling belongs to shared layer).
pub const SOURCES_GLASS_BLUR: f32 = 20.0;
pub const SOURCES_GLASS_DARK_TINT_RGB: u32 = 0x20_26_2C;
pub const SOURCES_GLASS_LIGHT_TINT_RGB: u32 = 0xF2_F4_F6;
pub const SOURCES_GLASS_DARK_TINT_STRENGTH: f32 = 0.12;
pub const SOURCES_GLASS_LIGHT_TINT_STRENGTH: f32 = 0.16;

/// `RadioPage.qml:74-100`: filter bar (`y: sources.y + sources.height + 18`, `h: 36`).
pub const FILTERS_GAP_TOP: f32 = 18.0;
pub const FILTERS_HEIGHT: f32 = 36.0;
pub const FILTERS_ROW_SPACING: f32 = 8.0;
pub const TITLE_FONT_SIZE: f32 = 20.0;
pub const TITLE_MAX_WIDTH: f32 = 260.0;
pub const TITLE_MAX_WIDTH_RATIO: f32 = 0.4;
pub const BACK_BUTTON_SIZE: f32 = 36.0;
pub const BACK_BUTTON_RADIUS: f32 = 18.0;
pub const FAVORITES_BUTTON_HEIGHT: f32 = 36.0;
pub const FAVORITES_BUTTON_RADIUS: f32 = 18.0;
pub const FAVORITES_BUTTON_MIN_WIDTH: f32 = 76.0;
pub const FAVORITES_BUTTON_ICON_PAD: f32 = 48.0;
pub const REFRESH_BUTTON_SIZE: f32 = 36.0;
pub const REFRESH_BUTTON_RADIUS: f32 = 18.0;

/// `RadioPage.qml:87-93`, `SegmentedTabBar.qml:9-25, 79`: NetEase broadcast/podcast tabs.
pub const MODE_TAB_COUNT: usize = 2;
pub const MODE_TAB_CELL_WIDTH: f32 = 52.0;
pub const MODE_TAB_CELL_HEIGHT: f32 = 28.0;
pub const MODE_TAB_CELL_RADIUS: f32 = MODE_TAB_CELL_HEIGHT * 0.5; // 14.0
pub const MODE_TAB_OUTER_PADDING: f32 = 3.0;
pub const MODE_TAB_RADIUS: f32 = 17.0;
pub const MODE_TAB_TOTAL_WIDTH: f32 =
    MODE_TAB_COUNT as f32 * MODE_TAB_CELL_WIDTH + MODE_TAB_OUTER_PADDING * 2.0; // 110.0
pub const MODE_TAB_TOTAL_HEIGHT: f32 = MODE_TAB_CELL_HEIGHT + MODE_TAB_OUTER_PADDING * 2.0; // 34.0
pub const MODE_TAB_FONT_SIZE: f32 = 13.0;
pub const MODE_TAB_TEXT_INSET: f32 = 12.0;

/// `RadioPage.qml:101-119`: category capsules strip.
pub const CATEGORIES_GAP_TOP: f32 = 10.0;
pub const CATEGORIES_HEIGHT: f32 = 30.0;
pub const CATEGORY_PILL_HEIGHT: f32 = 30.0;
pub const CATEGORY_PILL_RADIUS: f32 = 15.0;
pub const CATEGORY_PILL_SPACING: f32 = 6.0;
pub const CATEGORY_PILL_MIN_WIDTH: f32 = 76.0;
pub const CATEGORY_PILL_TEXT_PAD: f32 = 28.0;
pub const CATEGORY_PILL_FONT_SIZE: f32 = 14.0;

/// `RadioPage.qml:120-127`: status line (`x: 26`, `y: categories.y + categories.height + 10`, `h: 20`).
pub const STATUS_X: f32 = 26.0;
pub const STATUS_GAP_TOP: f32 = 10.0;
pub const STATUS_HEIGHT: f32 = 20.0;
pub const STATUS_FONT_SIZE: f32 = 11.0;

/// `RadioPage.qml:128-145`: virtualized station/podcast/program grid.
pub const LIST_GAP_TOP: f32 = 8.0;
pub const STATION_COLUMN_BREAKPOINT: f32 = 360.0;
pub const STATION_CELL_HEIGHT: f32 = 98.0;
pub const PROGRAM_CELL_HEIGHT: f32 = 66.0;
pub const CELL_MULTI_COL_RIGHT_MARGIN: f32 = 10.0;
pub const CELL_BOTTOM_MARGIN: f32 = 8.0;
pub const LIST_BOTTOM_MARGIN: f32 = 102.0;

/// `RadioPage.qml:161-184`: station/podcast card metrics.
pub const CARD_RADIUS: f32 = 14.0;
pub const CARD_COVER_X: f32 = 10.0;
pub const CARD_COVER_SIZE: f32 = 64.0;
pub const CARD_COVER_RADIUS: f32 = 10.0;
pub const CARD_TEXT_X: f32 = 86.0;
pub const CARD_TEXT_RIGHT_RESERVE: f32 = 48.0;
pub const CARD_TEXT_MIN_WIDTH: f32 = 30.0;
pub const CARD_TEXT_SPACING: f32 = 6.0;
pub const CARD_TITLE_FONT_SIZE: f32 = 14.0;
pub const CARD_SUBTITLE_FONT_SIZE: f32 = 11.0;
pub const CARD_META_FONT_SIZE: f32 = 10.0;
pub const CARD_FAVORITE_SIZE: f32 = 30.0;
pub const CARD_FAVORITE_RIGHT_MARGIN: f32 = 9.0;
pub const CARD_BASE_BG_ALPHA: u8 = 9; // Math.round(0.035 * 255) = 9

/// `CoverArt.qml:60-76`, `AppTheme.qml:31-34`.
pub const THUMBNAIL_SOURCE_PIXEL_SIZE: u32 = 64;
pub const MAX_ARTWORK_PIXEL_SIZE: u32 = 2400;
pub const PLACEHOLDER_BG_RGB: u32 = 0x85_97_A5;
pub const PLACEHOLDER_GLYPH_RGBA: u32 = 0xFF_FF_FF_E0;
pub const PLACEHOLDER_GLYPH_RATIO: f32 = 0.5;
pub const PLACEHOLDER_GLYPH_MAX_SIZE: f32 = 30.0;

/// `SongRow.qml:31, 52-59, 65-66, 107-108, 126, 132`.
pub const PROGRAM_ROW_HEIGHT: f32 = PROGRAM_CELL_HEIGHT - CELL_BOTTOM_MARGIN; // 58.0
pub const SONG_ROW_COMPACT_BREAKPOINT: f32 = 620.0;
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

/// `RadioPage.qml:187-196`: pagination footer & empty state.
pub const FOOTER_HEIGHT: f32 = 58.0;
pub const FOOTER_BUTTON_HEIGHT: f32 = 34.0;
pub const FOOTER_BUTTON_RADIUS: f32 = 17.0;
pub const FOOTER_PAGE_WIDTH: f32 = 28.0;
pub const FOOTER_SPACING: f32 = 8.0;
pub const FOOTER_DISABLED_OPACITY: f32 = 0.4;
pub const FOOTER_PAGE_FONT_SIZE: f32 = 13.0;
pub const EMPTY_STATE_FONT_SIZE: f32 = 14.0;

/// `UiButton.qml:13-22, 41, 50` and `RoundIconButton.qml:16, 45-53, 130`.
pub const UI_BTN_COMPACT_SIZE: f32 = 36.0;
pub const UI_BTN_COMPACT_ICON: f32 = 18.0;
pub const UI_BTN_REGULAR_ICON: f32 = 16.0;
pub const UI_BTN_ICON_GAP: f32 = 8.0;
pub const UI_BTN_FONT_SIZE: f32 = 14.0;
pub const UI_BTN_PRESS_SCALE: f32 = 0.97;
pub const UI_BTN_SCALE_MS: f32 = 100.0;
pub const UI_BTN_COLOR_MS: f32 = 110.0;
pub const ROUND_BTN_GLYPH_RATIO: f32 = 0.52;
pub const ROUND_BTN_HOVER_SCALE: f32 = 1.025;
pub const ROUND_BTN_PRESS_SCALE: f32 = 0.96;
pub const ROUND_BTN_SCALE_MS: f32 = 120.0;
pub const ROUND_BTN_DISABLED_OPACITY: f32 = 0.38;

/// `RadioPage.qml:54, 58`, `SegmentedTabBar.qml:38, 43-45`, `AppTheme.qml:82`.
pub const SOURCE_WEIGHT_DURATION_MS: f32 = 260.0;
pub const SOURCE_COLOR_DURATION_MS: f32 = 150.0;
pub const MODE_TAB_SLIDE_DURATION_MS: f32 = 220.0;
pub const MODE_TAB_COLOR_DURATION_MS: f32 = 150.0;
pub const MOTION_SCALE_ELEGANT: f32 = 1.0;
pub const MOTION_SCALE_BRIGHT: f32 = 0.72;

/// `RadioPage.qml:54`: `Easing.BezierSpline [.32, .72, 0, 1]`.
pub const SOURCE_WEIGHT_BEZIER: (f64, f64, f64, f64) = (0.32, 0.72, 0.0, 1.0);
/// `SegmentedTabBar.qml:45`: `Easing.BezierSpline [0.77, 0, 0.175, 1]`.
pub const MODE_TAB_BEZIER: (f64, f64, f64, f64) = (0.77, 0.0, 0.175, 1.0);
/// `RoundIconButton.qml:51`: `Easing.BezierSpline [0.23, 1, 0.32, 1]`.
pub const ROUND_BTN_BEZIER: (f64, f64, f64, f64) = (0.23, 1.0, 0.32, 1.0);

/// `ScrollPosition.qml:50` & `RadioPage.qml:30`.
pub const SCROLL_SAVE_DEBOUNCE_MS: u64 = 250;
pub const FILTER_DEBOUNCE_MS: u64 = 300;
pub const FILTER_MAX_CHARS: usize = 160;
pub const WHEEL_PIXELS_PER_LINE: f32 = 50.0;
pub const WHEEL_ANGLE_MULTIPLIER: f32 = 0.8;

// ---------------------------------------------------------------------------
// Geometry primitives
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RadioRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl RadioRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }
}

/// RGBA color encoded in `0xRR_GG_BB_AA` byte order matching GPUI `rgba(...)`.
#[inline]
pub const fn pack_rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | (a as u32)
}

#[inline]
pub const fn rgb_with_alpha(rgb: u32, a: u8) -> u32 {
    ((rgb & 0x00_FF_FF_FF) << 8) | (a as u32)
}

#[inline]
pub fn lerp_rgba(from: u32, to: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    let ch = |shift: u32| -> u8 {
        let a = ((from >> shift) & 0xFF) as f32;
        let b = ((to >> shift) & 0xFF) as f32;
        (a * inv + b * t).round().clamp(0.0, 255.0) as u8
    };
    pack_rgba(ch(24), ch(16), ch(8), ch(0))
}

#[inline]
pub fn finite_non_negative(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

// ---------------------------------------------------------------------------
// Theme palette (`AppTheme.qml:56-114`, `RadioPage.qml:39-40, 57, 62-63, 174`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadioPalette {
    pub dark_mode: bool,
    pub canvas_dark: bool,
    pub text_primary_rgb: u32,
    pub text_secondary_rgb: u32,
    pub text_muted_rgb: u32,
    pub canvas_text_rgb: u32,
    pub canvas_secondary_rgb: u32,
    pub canvas_selected_rgba: u32,
    pub canvas_hover_rgba: u32,
    pub tab_selected_rgba: u32,
    pub action_surface_rgba: u32,
    pub action_hover_rgba: u32,
    pub action_pressed_rgba: u32,
    pub action_border_rgba: u32,
    pub accent_rgb: u32,
    pub sources_glass_tint_rgba: u32,
    pub card_base_bg_rgba: u32,
    pub round_btn_surface_rgba: u32,
    pub round_btn_border_rgba: u32,
    pub round_btn_glyph_rgb: u32,
    pub placeholder_bg_rgb: u32,
    pub placeholder_glyph_rgba: u32,
}

impl RadioPalette {
    pub fn from_flags(dark_mode: bool, canvas_dark: bool, accent_override: Option<u32>) -> Self {
        let text_primary_rgb = if dark_mode { 0xF3_F6_F8 } else { 0x20_26_2B };
        let text_secondary_rgb = if dark_mode { 0xBD_C6_CD } else { 0x68_74_7C };
        let text_muted_rgb = if dark_mode { 0x89_95_9F } else { 0x85_8D_93 };
        let canvas_text_rgb = if canvas_dark { 0xF9_FB_FF } else { 0x20_26_2B };
        let canvas_secondary_rgb = if canvas_dark { 0xD4_DC_E5 } else { 0x4E_58_64 };
        let canvas_selected_rgba = if canvas_dark {
            0xFF_FF_FF_28
        } else {
            0xFF_FF_FF_50
        };
        let canvas_hover_rgba = if canvas_dark {
            0xFF_FF_FF_12
        } else {
            0xFF_FF_FF_24
        };
        let tab_selected_rgba = if dark_mode {
            0x43_4F_59_D4
        } else {
            0xF7_F8_FA_D9
        };
        let action_surface_rgba = if canvas_dark {
            0xFF_FF_FF_24
        } else {
            0x60_6A_74_18
        };
        let action_hover_rgba = if canvas_dark {
            0xFF_FF_FF_38
        } else {
            0x60_6A_74_29
        };
        let action_pressed_rgba = if canvas_dark {
            0xFF_FF_FF_50
        } else {
            0x60_6A_74_40
        };
        let action_border_rgba = if canvas_dark {
            0xFF_FF_FF_24
        } else {
            0x60_6A_74_16
        };
        let default_accent = if dark_mode { 0xB5_BD_C5 } else { 0x58_63_6D };
        let accent_rgb = accent_override
            .map(|c| c & 0x00_FF_FF_FF)
            .unwrap_or(default_accent);

        let (glass_rgb, glass_strength) = if canvas_dark {
            (SOURCES_GLASS_DARK_TINT_RGB, SOURCES_GLASS_DARK_TINT_STRENGTH)
        } else {
            (SOURCES_GLASS_LIGHT_TINT_RGB, SOURCES_GLASS_LIGHT_TINT_STRENGTH)
        };
        let glass_alpha = (glass_strength * 255.0).round() as u8;
        let sources_glass_tint_rgba = rgb_with_alpha(glass_rgb, glass_alpha);
        let card_base_bg_rgba = rgb_with_alpha(canvas_text_rgb, CARD_BASE_BG_ALPHA);

        let round_btn_surface_rgba = if canvas_dark {
            0xFF_FF_FF_18
        } else {
            0x60_6A_74_22
        };
        let round_btn_border_rgba = if canvas_dark {
            0xFF_FF_FF_15
        } else {
            0x28_38_47_0B
        };
        let round_btn_glyph_rgb = if canvas_dark { 0xEE_F2_F5 } else { 0x39_41_49 };

        Self {
            dark_mode,
            canvas_dark,
            text_primary_rgb,
            text_secondary_rgb,
            text_muted_rgb,
            canvas_text_rgb,
            canvas_secondary_rgb,
            canvas_selected_rgba,
            canvas_hover_rgba,
            tab_selected_rgba,
            action_surface_rgba,
            action_hover_rgba,
            action_pressed_rgba,
            action_border_rgba,
            accent_rgb,
            sources_glass_tint_rgba,
            card_base_bg_rgba,
            round_btn_surface_rgba,
            round_btn_border_rgba,
            round_btn_glyph_rgb,
            placeholder_bg_rgb: PLACEHOLDER_BG_RGB,
            placeholder_glyph_rgba: PLACEHOLDER_GLYPH_RGBA,
        }
    }

    pub const fn source_slot_bg(self, selected: bool, pressed: bool, hovered: bool) -> u32 {
        if selected {
            self.tab_selected_rgba
        } else if pressed {
            self.canvas_selected_rgba
        } else if hovered {
            self.canvas_hover_rgba
        } else {
            0x00_00_00_00
        }
    }

    pub const fn ui_button_bg(self, pressed: bool, hovered: bool, selected: bool) -> u32 {
        if pressed {
            self.action_pressed_rgba
        } else if hovered || selected {
            self.action_hover_rgba
        } else {
            self.action_surface_rgba
        }
    }

    pub const fn card_bg(self, current: bool, hovered: bool) -> u32 {
        if current {
            self.canvas_selected_rgba
        } else if hovered {
            self.canvas_hover_rgba
        } else {
            self.card_base_bg_rgba
        }
    }
}

// ---------------------------------------------------------------------------
// Artwork decode size & placeholder helpers
// ---------------------------------------------------------------------------

pub fn resolve_source_pixel_size(base_px: u32, dpr: f32) -> u32 {
    let scale = if dpr.is_finite() && dpr > 1.0 {
        dpr
    } else {
        1.0
    };
    let scaled = (base_px.max(1) as f64 * scale as f64).ceil() as u32;
    scaled.clamp(1, MAX_ARTWORK_PIXEL_SIZE)
}

pub fn placeholder_glyph_size(cover_size: f32) -> f32 {
    let s = finite_non_negative(cover_size);
    (s * PLACEHOLDER_GLYPH_RATIO).min(PLACEHOLDER_GLYPH_MAX_SIZE)
}

// ---------------------------------------------------------------------------
// Page vertical layout & slot/grid geometry
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadioPageLayout {
    pub page_width: f32,
    pub page_height: f32,
    pub sources: RadioRect,
    pub filters: RadioRect,
    pub title_max_width: f32,
    pub categories: RadioRect,
    pub categories_visible: bool,
    pub status: RadioRect,
    pub list: RadioRect,
    pub columns: usize,
    pub cell_width: f32,
    pub cell_height: f32,
    pub cell_right_margin: f32,
    pub cell_bottom_margin: f32,
    pub card_width: f32,
    pub card_height: f32,
    pub cache_buffer_px: f32,
}

/// Exact column formula from `RadioPage.qml:133`:
/// `page.programs ? 1 : Math.max(1, Math.floor(width / 360))`.
pub fn grid_columns(list_width: f32, programs: bool) -> usize {
    if programs {
        return 1;
    }
    let w = finite_non_negative(list_width);
    let raw = (w / STATION_COLUMN_BREAKPOINT).floor();
    if raw >= 1.0 { raw as usize } else { 1 }
}

/// Exact title width cap from `RadioPage.qml:84`:
/// `Math.min(titleMetrics.advanceWidth, 260, filters.width * 0.4)`.
pub fn clamp_filter_title_width(advance_width: f32, filters_width: f32) -> f32 {
    let adv = finite_non_negative(advance_width);
    let fw = finite_non_negative(filters_width);
    adv.min(TITLE_MAX_WIDTH).min(fw * TITLE_MAX_WIDTH_RATIO)
}

/// Exact `RadioPage.qml` vertical stack and grid metrics.
pub fn compute_page_layout(
    page_width: f32,
    page_height: f32,
    categories_visible: bool,
    programs: bool,
) -> RadioPageLayout {
    let pw = finite_non_negative(page_width);
    let ph = finite_non_negative(page_height);
    let inner_w = (pw - SOURCES_WIDTH_INSET).max(0.0);

    let sources = RadioRect::new(PAGE_MARGIN_X, SOURCES_Y, inner_w, SOURCES_HEIGHT);
    let filters_y = sources.bottom() + FILTERS_GAP_TOP;
    let filters = RadioRect::new(PAGE_MARGIN_X, filters_y, inner_w, FILTERS_HEIGHT);
    let title_max_width = TITLE_MAX_WIDTH.min(inner_w * TITLE_MAX_WIDTH_RATIO);

    let categories_y = filters.bottom() + CATEGORIES_GAP_TOP;
    let categories_h = if categories_visible {
        CATEGORIES_HEIGHT
    } else {
        0.0
    };
    let categories = RadioRect::new(PAGE_MARGIN_X, categories_y, inner_w, categories_h);

    let status_y = categories.bottom() + STATUS_GAP_TOP;
    let status = RadioRect::new(STATUS_X, status_y, inner_w, STATUS_HEIGHT);

    let list_y = status.bottom() + LIST_GAP_TOP;
    let list_h = (ph - list_y).max(0.0);
    let list = RadioRect::new(PAGE_MARGIN_X, list_y, inner_w, list_h);

    let columns = grid_columns(inner_w, programs);
    let cell_width = if columns > 0 {
        inner_w / columns as f32
    } else {
        0.0
    };
    let cell_height = if programs {
        PROGRAM_CELL_HEIGHT
    } else {
        STATION_CELL_HEIGHT
    };
    let cell_right_margin = if columns > 1 {
        CELL_MULTI_COL_RIGHT_MARGIN
    } else {
        0.0
    };
    let cell_bottom_margin = CELL_BOTTOM_MARGIN;
    let card_width = (cell_width - cell_right_margin).max(0.0);
    let card_height = (cell_height - cell_bottom_margin).max(0.0);

    RadioPageLayout {
        page_width: pw,
        page_height: ph,
        sources,
        filters,
        title_max_width,
        categories,
        categories_visible,
        status,
        list,
        columns,
        cell_width,
        cell_height,
        cell_right_margin,
        cell_bottom_margin,
        card_width,
        card_height,
        cache_buffer_px: list_h,
    }
}

/// Computes the 3 source slot rectangles from animated weights.
///
/// For any steady state or 2-slot switch, `weights` sum to `4.0` identically,
/// matching `(sources.width - 8) * weight / 4`. If a 3rd slot is clicked mid-flight,
/// dividing by the actual positive sum prevents temporary overflow or blank gap
/// while preserving each slot's continuous animated weight.
pub fn compute_source_slot_rects(sources_width: f32, weights: [f32; SOURCE_SLOT_COUNT]) -> [RadioRect; SOURCE_SLOT_COUNT] {
    let inner_w = (finite_non_negative(sources_width) - SOURCES_INNER_MARGIN * 2.0).max(0.0);
    let sum: f32 = weights.iter().map(|w| finite_non_negative(*w)).sum();
    let denom = if sum > f32::EPSILON {
        sum
    } else {
        SOURCE_SLOT_WEIGHT_SUM
    };
    let mut cursor_x = SOURCES_INNER_MARGIN;
    let mut rects = [RadioRect::default(); SOURCE_SLOT_COUNT];
    for (i, raw_w) in weights.iter().enumerate() {
        let w = inner_w * (finite_non_negative(*raw_w) / denom);
        rects[i] = RadioRect::new(cursor_x, SOURCES_INNER_MARGIN, w, SOURCE_SLOT_HEIGHT);
        cursor_x += w;
    }
    rects
}

pub fn source_text_width(slot_width: f32) -> f32 {
    (finite_non_negative(slot_width) - SOURCE_SLOT_TEXT_INSET).max(0.0)
}

pub fn card_text_width(card_width: f32) -> f32 {
    (finite_non_negative(card_width) - CARD_TEXT_X - CARD_TEXT_RIGHT_RESERVE)
        .max(CARD_TEXT_MIN_WIDTH)
}

// ---------------------------------------------------------------------------
// SongRow geometry for podcast programs (`SongRow.qml:31, 52-59, 65-66`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadioProgramRowMetrics {
    pub row_width: f32,
    pub row_height: f32,
    pub row_radius: f32,
    pub compact: bool,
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
}

pub fn compute_program_row_metrics(row_width: f32) -> RadioProgramRowMetrics {
    let rw = finite_non_negative(row_width);
    let compact = rw < SONG_ROW_COMPACT_BREAKPOINT;
    let number_width = if compact {
        SONG_ROW_COMPACT_NUMBER_W
    } else {
        SONG_ROW_NORMAL_NUMBER_W
    };
    let cover_size = if compact {
        SONG_ROW_COMPACT_COVER
    } else {
        SONG_ROW_NORMAL_COVER
    };
    let cover_x = number_width + SONG_ROW_COVER_OFFSET_EXTRA;
    let title_x = number_width + cover_size + SONG_ROW_TITLE_OFFSET_EXTRA;
    let time_width = if compact {
        SONG_ROW_COMPACT_TIME_W
    } else {
        SONG_ROW_NORMAL_TIME_W
    };
    let album_width = if compact {
        0.0
    } else {
        (rw * SONG_ROW_ALBUM_RATIO).max(SONG_ROW_ALBUM_MIN_W)
    };
    let actions_width = if compact {
        SONG_ROW_COMPACT_ACTIONS_W
    } else {
        SONG_ROW_NORMAL_ACTIONS_W
    };
    let title_width =
        (rw - title_x - actions_width - album_width - time_width - 16.0).max(SONG_ROW_MIN_TITLE_W);
    let actions_x = title_x + title_width;
    let action_slot_width = actions_width / 3.0;
    let album_x = actions_x + actions_width + SONG_ROW_RIGHT_PAD;
    let time_x = (rw - time_width - SONG_ROW_RIGHT_PAD).max(0.0);

    RadioProgramRowMetrics {
        row_width: rw,
        row_height: PROGRAM_ROW_HEIGHT,
        row_radius: SONG_ROW_RADIUS,
        compact,
        number_width,
        cover_x,
        cover_size,
        cover_radius: SONG_ROW_COVER_RADIUS,
        title_x,
        title_width,
        actions_x,
        actions_width,
        action_slot_width,
        album_x,
        album_width: if compact {
            0.0
        } else {
            (album_width - 16.0).max(0.0)
        },
        time_x,
        time_width,
    }
}

// ---------------------------------------------------------------------------
// Virtualization, content height, footer, and scroll clamping
// ---------------------------------------------------------------------------

pub fn grid_row_count(item_count: usize, columns: usize) -> usize {
    let cols = columns.max(1);
    item_count.div_ceil(cols)
}

pub fn items_content_height(item_count: usize, columns: usize, cell_height: f32) -> f32 {
    grid_row_count(item_count, columns) as f32 * finite_non_negative(cell_height)
}

pub fn footer_height(visible: bool) -> f32 {
    if visible { FOOTER_HEIGHT } else { 0.0 }
}

/// Content height matching QML `stationList.contentHeight` (items + footer).
pub fn list_content_height(
    item_count: usize,
    columns: usize,
    cell_height: f32,
    show_footer: bool,
) -> f32 {
    items_content_height(item_count, columns, cell_height) + footer_height(show_footer)
}

/// Total scrollable height including `bottomMargin: 102`.
pub fn total_scroll_height(
    item_count: usize,
    columns: usize,
    cell_height: f32,
    show_footer: bool,
) -> f32 {
    list_content_height(item_count, columns, cell_height, show_footer) + LIST_BOTTOM_MARGIN
}

/// Exact clamp from `RadioPage.qml:17`:
/// `Math.max(0, Math.min(state.y, contentHeight - height + bottomMargin))`.
pub fn clamp_scroll_offset(raw_y: f32, content_height: f32, viewport_height: f32) -> f32 {
    if !raw_y.is_finite() {
        return 0.0;
    }
    let ch = finite_non_negative(content_height);
    let vh = finite_non_negative(viewport_height);
    let max_y = (ch + LIST_BOTTOM_MARGIN - vh).max(0.0);
    raw_y.clamp(0.0, max_y)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RadioVisibleWindow {
    pub visible_rows: Range<usize>,
    pub prefetch_rows: Range<usize>,
    pub footer_visible: bool,
}

/// Computes strictly visible and buffered (`cacheBuffer: height`) row ranges.
pub fn compute_visible_window(
    scroll_y: f32,
    layout: &RadioPageLayout,
    item_count: usize,
    show_footer: bool,
) -> RadioVisibleWindow {
    let rows = grid_row_count(item_count, layout.columns);
    let ch = layout.cell_height;
    let vh = layout.list.height;
    if rows == 0 || ch <= 0.0 || vh <= 0.0 {
        let fh = footer_height(show_footer);
        let items_h = items_content_height(item_count, layout.columns, ch);
        let top = finite_non_negative(scroll_y);
        let buf_top = (top - layout.cache_buffer_px).max(0.0);
        let buf_bot = top + vh + layout.cache_buffer_px;
        let footer_vis = show_footer && fh > 0.0 && items_h + fh >= buf_top && items_h <= buf_bot;
        return RadioVisibleWindow {
            visible_rows: 0..0,
            prefetch_rows: 0..0,
            footer_visible: footer_vis,
        };
    }

    let clamped_y = finite_non_negative(scroll_y);
    let vis_start = ((clamped_y / ch).floor() as isize).clamp(0, rows as isize) as usize;
    let vis_end = (((clamped_y + vh) / ch).ceil() as isize).clamp(0, rows as isize) as usize;

    let buf_top = (clamped_y - layout.cache_buffer_px).max(0.0);
    let buf_bot = clamped_y + vh + layout.cache_buffer_px;
    let pre_start = ((buf_top / ch).floor() as isize).clamp(0, rows as isize) as usize;
    let pre_end = (((buf_bot) / ch).ceil() as isize).clamp(0, rows as isize) as usize;

    let items_h = rows as f32 * ch;
    let fh = footer_height(show_footer);
    let footer_visible = show_footer && fh > 0.0 && items_h + fh >= buf_top && items_h <= buf_bot;

    RadioVisibleWindow {
        visible_rows: vis_start..vis_end.max(vis_start),
        prefetch_rows: pre_start..pre_end.max(pre_start),
        footer_visible,
    }
}

pub fn row_item_range(row: usize, item_count: usize, columns: usize) -> Range<usize> {
    let cols = columns.max(1);
    let start = row.saturating_mul(cols).min(item_count);
    let end = start.saturating_add(cols).min(item_count);
    start..end
}

pub fn cell_rect(layout: &RadioPageLayout, index: usize, item_count: usize) -> Option<RadioRect> {
    if index >= item_count || layout.columns == 0 {
        return None;
    }
    let row = index / layout.columns;
    let col = index % layout.columns;
    Some(RadioRect::new(
        col as f32 * layout.cell_width,
        row as f32 * layout.cell_height,
        layout.card_width,
        layout.card_height,
    ))
}

/// Converts wheel deltas for the horizontal categories strip (`ScrollDelta::Pixels`
/// passes through; `ScrollDelta::Lines` scales by `50 * 0.8 = 40px/line`).
pub fn horizontal_wheel_scroll(
    pixel_dx: f32,
    pixel_dy: f32,
    line_dx: f32,
    line_dy: f32,
) -> f32 {
    let px_delta = if pixel_dx.abs() >= pixel_dy.abs() {
        pixel_dx
    } else {
        pixel_dy
    };
    let line_delta = if line_dx.abs() >= line_dy.abs() {
        line_dx
    } else {
        line_dy
    };
    if px_delta.abs() > f32::EPSILON {
        -px_delta
    } else if line_delta.abs() > f32::EPSILON {
        -line_delta * WHEEL_PIXELS_PER_LINE * WHEEL_ANGLE_MULTIPLIER
    } else {
        0.0
    }
}

// ---------------------------------------------------------------------------
// Easing curves and zero-idle-redraw animators
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EasingKind {
    Linear,
    OutCubic,
    SourceWeightBezier,
    ModeTabBezier,
    RoundBtnBezier,
}

impl EasingKind {
    pub fn apply(self, t: f32) -> f32 {
        let clamped = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => clamped,
            Self::OutCubic => ease_out_cubic(clamped),
            Self::SourceWeightBezier => {
                cubic_bezier_ease(clamped, SOURCE_WEIGHT_BEZIER)
            }
            Self::ModeTabBezier => cubic_bezier_ease(clamped, MODE_TAB_BEZIER),
            Self::RoundBtnBezier => cubic_bezier_ease(clamped, ROUND_BTN_BEZIER),
        }
    }
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

/// Evaluates CSS/QML `cubic-bezier(x1, y1, x2, y2)` via Newton-Raphson with
/// bisection fallback so monotonic curves converge accurately.
pub fn cubic_bezier_ease(t: f32, curve: (f64, f64, f64, f64)) -> f32 {
    let x = t.clamp(0.0, 1.0) as f64;
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let (x1, y1, x2, y2) = curve;
    let sample_x = |u: f64| -> f64 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * x1 + 3.0 * inv * u * u * x2 + u * u * u
    };
    let sample_dx = |u: f64| -> f64 {
        let inv = 1.0 - u;
        3.0 * inv * inv * x1 + 6.0 * inv * u * (x2 - x1) + 3.0 * u * u * (1.0 - x2)
    };
    let sample_y = |u: f64| -> f64 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * y1 + 3.0 * inv * u * u * y2 + u * u * u
    };

    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let mut u = x;
    for _ in 0..8 {
        let err = sample_x(u) - x;
        if err.abs() < 1e-6 {
            return sample_y(u).clamp(0.0, 1.0) as f32;
        }
        if err < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        let slope = sample_dx(u);
        if slope.abs() < 1e-6 {
            break;
        }
        let next = u - err / slope;
        if next > lo && next < hi {
            u = next;
        } else {
            u = 0.5 * (lo + hi);
        }
    }
    for _ in 0..16 {
        let mid = 0.5 * (lo + hi);
        let err = sample_x(mid) - x;
        if err.abs() < 1e-6 {
            return sample_y(mid).clamp(0.0, 1.0) as f32;
        }
        if err < 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    sample_y(0.5 * (lo + hi)).clamp(0.0, 1.0) as f32
}

/// `AppTheme.qml:84-86`: returns `0.0` when animations are disabled or reduced motion is active.
pub fn effective_duration_ms(
    base_ms: f32,
    motion_enabled: bool,
    reduce_motion: bool,
    motion_scale: f32,
) -> f32 {
    if !motion_enabled || reduce_motion || base_ms <= 0.0 {
        0.0
    } else {
        (base_ms * motion_scale.max(0.0)).round().max(0.0)
    }
}

/// Retargetable scalar animator supporting rapid mid-flight reversals without jumps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScalarAnimator {
    current: f32,
    from: f32,
    target: f32,
    start_ms: f64,
    duration_ms: f32,
    easing: EasingKind,
    active: bool,
}

impl ScalarAnimator {
    pub const fn new(initial: f32, easing: EasingKind) -> Self {
        Self {
            current: initial,
            from: initial,
            target: initial,
            start_ms: 0.0,
            duration_ms: 0.0,
            easing,
            active: false,
        }
    }

    pub const fn value(self) -> f32 {
        self.current
    }

    pub const fn target(self) -> f32 {
        self.target
    }

    pub const fn is_active(self) -> bool {
        self.active
    }

    pub fn snap(&mut self, value: f32) {
        self.current = value;
        self.from = value;
        self.target = value;
        self.duration_ms = 0.0;
        self.active = false;
    }

    pub fn set_target(&mut self, next: f32, now_ms: f64, duration_ms: f32) -> bool {
        if self.active {
            self.advance(now_ms);
        }
        if (self.target - next).abs() <= f32::EPSILON && (self.current - next).abs() <= f32::EPSILON
        {
            self.current = next;
            self.target = next;
            self.active = false;
            return false;
        }
        if duration_ms <= 0.0 {
            self.snap(next);
            return true;
        }
        self.from = self.current;
        self.target = next;
        self.start_ms = now_ms;
        self.duration_ms = duration_ms;
        self.active = true;
        true
    }

    pub fn advance(&mut self, now_ms: f64) -> bool {
        if !self.active {
            return false;
        }
        if self.duration_ms <= 0.0 {
            self.snap(self.target);
            return false;
        }
        let elapsed = (now_ms - self.start_ms).max(0.0) as f32;
        if elapsed >= self.duration_ms {
            self.snap(self.target);
            return false;
        }
        let t = (elapsed / self.duration_ms).clamp(0.0, 1.0);
        let eased = self.easing.apply(t);
        self.current = self.from + (self.target - self.from) * eased;
        true
    }
}

/// Retargetable linear RGBA color animator matching QML `ColorAnimation`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorAnimator {
    current: u32,
    from: u32,
    target: u32,
    start_ms: f64,
    duration_ms: f32,
    active: bool,
}

impl ColorAnimator {
    pub const fn new(initial: u32) -> Self {
        Self {
            current: initial,
            from: initial,
            target: initial,
            start_ms: 0.0,
            duration_ms: 0.0,
            active: false,
        }
    }

    pub const fn value(self) -> u32 {
        self.current
    }

    pub const fn target(self) -> u32 {
        self.target
    }

    pub const fn is_active(self) -> bool {
        self.active
    }

    pub fn snap(&mut self, color: u32) {
        self.current = color;
        self.from = color;
        self.target = color;
        self.duration_ms = 0.0;
        self.active = false;
    }

    pub fn set_target(&mut self, next: u32, now_ms: f64, duration_ms: f32) -> bool {
        if self.active {
            self.advance(now_ms);
        }
        if self.target == next && self.current == next {
            self.active = false;
            return false;
        }
        if duration_ms <= 0.0 {
            self.snap(next);
            return true;
        }
        self.from = self.current;
        self.target = next;
        self.start_ms = now_ms;
        self.duration_ms = duration_ms;
        self.active = true;
        true
    }

    pub fn advance(&mut self, now_ms: f64) -> bool {
        if !self.active {
            return false;
        }
        if self.duration_ms <= 0.0 {
            self.snap(self.target);
            return false;
        }
        let elapsed = (now_ms - self.start_ms).max(0.0) as f32;
        if elapsed >= self.duration_ms {
            self.snap(self.target);
            return false;
        }
        let t = (elapsed / self.duration_ms).clamp(0.0, 1.0);
        self.current = lerp_rgba(self.from, self.target, t);
        true
    }
}
