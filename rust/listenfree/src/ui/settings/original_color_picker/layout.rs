//! Exact QML geometry, palette tokens, hit-testing, and motion helpers for
//! ListenFree's original `ColorPickerPopup.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/components/ColorPickerPopup.qml` (lines 30-172)
//! - `music_player_desktop/components/RoundIconButton.qml` (lines 14-56)
//! - `music_player_desktop/components/AppTheme.qml` (lines 35-39, 76, 80-88,
//!   99-112)
//!
//! Zero GPUI or external crate dependencies so this module compiles and runs
//! standalone under `rustc --edition=2024 --test -D warnings`.

use super::model::{FAVORITE_COUNT, PALETTE_COLUMNS, PALETTE_COUNT, PALETTE_ROWS};

// ---------------------------------------------------------------------------
// Popup shell & modal overlay (`ColorPickerPopup.qml:30-36`, `AppTheme.qml:38`)
// ---------------------------------------------------------------------------
pub const POPUP_WIDTH: f32 = 376.0;
pub const POPUP_HEIGHT: f32 = 506.0;
pub const POPUP_PADDING: f32 = 22.0;
pub const POPUP_BORDER_WIDTH: f32 = 1.0;
pub const POPUP_RADIUS: f32 = 28.0;
pub const CONTENT_WIDTH: f32 = POPUP_WIDTH - POPUP_PADDING * 2.0; // 332.0
pub const CONTENT_HEIGHT: f32 = POPUP_HEIGHT - POPUP_PADDING * 2.0; // 462.0

/// Inner padding passed to a `border-box` GPUI container with `border_1()`.
pub const POPUP_INNER_PADDING: f32 = POPUP_PADDING - POPUP_BORDER_WIDTH; // 21.0

// ---------------------------------------------------------------------------
// Header (`ColorPickerPopup.qml:39-40`, `RoundIconButton.qml:15-16, 46-54`)
// ---------------------------------------------------------------------------
pub const TITLE_Y: f32 = 2.0;
pub const TITLE_FONT_SIZE: f32 = 17.0;
pub const CLOSE_DIAMETER: f32 = 28.0;
pub const CLOSE_GLYPH_SIZE: f32 = CLOSE_DIAMETER * 0.52; // 14.56
pub const CLOSE_X: f32 = CONTENT_WIDTH - CLOSE_DIAMETER; // 304.0
pub const CLOSE_Y: f32 = -3.0;
pub const CLOSE_HOVER_SCALE: f32 = 1.025;
pub const CLOSE_PRESSED_SCALE: f32 = 0.96;
pub const CLOSE_SCALE_ANIM_MS: f32 = 120.0;
/// Exact `RoundIconButton.qml:50-51` easing curve (`[0.23, 1, 0.32, 1, 1, 1]`).
pub const CLOSE_SCALE_BEZIER: [f64; 4] = [0.23, 1.0, 0.32, 1.0];
pub const BRIGHT_MOTION_SCALE: f32 = 0.72;

// ---------------------------------------------------------------------------
// Tabs (`ColorPickerPopup.qml:41-60`)
// ---------------------------------------------------------------------------
pub const TABS_Y: f32 = 42.0;
pub const TABS_WIDTH: f32 = CONTENT_WIDTH; // 332.0
pub const TABS_HEIGHT: f32 = 32.0;
pub const TABS_RADIUS: f32 = 16.0;
pub const TABS_MARGIN: f32 = 2.0;
pub const TAB_WIDTH: f32 = (TABS_WIDTH - TABS_MARGIN * 2.0) * 0.5; // 164.0
pub const TAB_HEIGHT: f32 = 28.0;
pub const TAB_RADIUS: f32 = 14.0;
pub const TAB_FONT_SIZE: f32 = 12.0;

// ---------------------------------------------------------------------------
// Palette grid (`ColorPickerPopup.qml:61-88`)
// ---------------------------------------------------------------------------
pub const PALETTE_Y: f32 = 90.0;
pub const PALETTE_WIDTH: f32 = CONTENT_WIDTH; // 332.0
pub const PALETTE_HEIGHT: f32 = 240.0;
pub const PALETTE_RADIUS: f32 = 10.0;
pub const PALETTE_CELL_HEIGHT: f32 = 24.0;
pub const SWATCH_FOCUS_BORDER_WIDTH: f32 = 2.0;

// ---------------------------------------------------------------------------
// Value tab (`ColorPickerPopup.qml:89-135`)
// ---------------------------------------------------------------------------
pub const VALUE_COL_Y: f32 = 92.0;
pub const VALUE_ROW_SPACING: f32 = 16.0;

pub const HEX_ROW_HEIGHT: f32 = 34.0;
pub const HEX_ROW_SPACING: f32 = 12.0;
pub const HEX_LABEL_WIDTH: f32 = 46.0;
pub const HEX_LABEL_FONT_SIZE: f32 = 11.0;
pub const HEX_FIELD_WIDTH: f32 = 152.0;
pub const HEX_FIELD_HEIGHT: f32 = 34.0;
pub const HEX_FIELD_RADIUS: f32 = 9.0;
pub const HEX_FIELD_BORDER_WIDTH: f32 = 1.0;
pub const HEX_FIELD_LEFT_PADDING: f32 = 12.0;
pub const HEX_FIELD_FONT_SIZE: f32 = 14.0;
pub const HEX_FIELD_FONT_FAMILY_WINDOWS: &str = "Consolas";

pub const CHANNEL_ROW_HEIGHT: f32 = 38.0;
pub const CHANNEL_ROW_SPACING: f32 = 12.0;
pub const CHANNEL_LABEL_WIDTH: f32 = 24.0;
pub const CHANNEL_LABEL_FONT_SIZE: f32 = 12.0;
pub const RGB_SLIDER_WIDTH: f32 = 208.0;
pub const RGB_SLIDER_HEIGHT: f32 = 38.0;
pub const RGB_TRACK_HEIGHT: f32 = 6.0;
pub const RGB_TRACK_RADIUS: f32 = 3.0;
pub const RGB_HANDLE_SIZE: f32 = 20.0;
pub const RGB_HANDLE_RADIUS: f32 = 10.0;
pub const RGB_HANDLE_BORDER_WIDTH: f32 = 1.0;

pub const NUMBER_FIELD_WIDTH: f32 = 64.0;
pub const NUMBER_FIELD_HEIGHT: f32 = 36.0;
pub const NUMBER_FIELD_RADIUS: f32 = 9.0;
pub const NUMBER_FIELD_BORDER_WIDTH: f32 = 1.0;
pub const NUMBER_FIELD_FONT_SIZE: f32 = 13.0;

// ---------------------------------------------------------------------------
// Opacity section (`ColorPickerPopup.qml:136-152`)
// ---------------------------------------------------------------------------
pub const OPACITY_LABEL_Y: f32 = 347.0;
pub const OPACITY_LABEL_FONT_SIZE: f32 = 11.0;
pub const ALPHA_SLIDER_Y: f32 = 365.0;
pub const ALPHA_SLIDER_RIGHT_RESERVE: f32 = 58.0;
pub const ALPHA_SLIDER_WIDTH: f32 = CONTENT_WIDTH - ALPHA_SLIDER_RIGHT_RESERVE; // 274.0
pub const ALPHA_SLIDER_HEIGHT: f32 = 30.0;
pub const ALPHA_TRACK_HEIGHT: f32 = 16.0;
pub const ALPHA_CHECKER_SIZE: f32 = 8.0;
pub const ALPHA_CHECKER_COLS: usize = 36;
pub const ALPHA_CHECKER_ROWS: usize = 2;
pub const ALPHA_HANDLE_SIZE: f32 = 26.0;
pub const ALPHA_HANDLE_RADIUS: f32 = 13.0;
pub const ALPHA_HANDLE_BORDER_WIDTH: f32 = 3.0;
pub const ALPHA_PERCENT_Y: f32 = 370.0;
pub const ALPHA_PERCENT_FONT_SIZE: f32 = 13.0;

// ---------------------------------------------------------------------------
// Footer (`ColorPickerPopup.qml:153-171`)
// ---------------------------------------------------------------------------
pub const DIVIDER_Y: f32 = 407.0;
pub const DIVIDER_HEIGHT: f32 = 1.0;
pub const PREVIEW_Y: f32 = 425.0;
pub const PREVIEW_SIZE: f32 = 38.0;
pub const PREVIEW_RADIUS: f32 = 10.0;
pub const PREVIEW_BORDER_WIDTH: f32 = 1.0;

pub const FAVORITES_X: f32 = 56.0;
pub const FAVORITES_Y: f32 = 430.0;
pub const FAVORITES_SPACING: f32 = 12.0;
pub const FAVORITE_SIZE: f32 = 28.0;
pub const FAVORITE_RADIUS: f32 = 14.0;
pub const FAVORITE_FOCUS_BORDER_WIDTH: f32 = 2.0;

// ---------------------------------------------------------------------------
// Typography (`AppTheme.qml:76`)
// ---------------------------------------------------------------------------
pub const FONT_FAMILY_WINDOWS: &str = "Microsoft YaHei UI";

/// Simple axis-aligned rectangle in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn right(self) -> f32 {
        self.x + self.width
    }

    pub const fn bottom(self) -> f32 {
        self.y + self.height
    }

    /// Half-open hit test `[x, x + width) × [y, y + height)`.
    pub fn contains(self, px: f32, py: f32) -> bool {
        px.is_finite()
            && py.is_finite()
            && px >= self.x
            && px < self.right()
            && py >= self.y
            && py < self.bottom()
    }
}

/// Scales a logical rect by a DPI scale factor (`1.0`, `1.25`, `1.5`, etc.).
pub fn compute_scaled_rect(rect: Rect, scale: f32) -> Rect {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    Rect::new(rect.x * s, rect.y * s, rect.width * s, rect.height * s)
}

/// Popup placement inside the host viewport. When the viewport is narrower than
/// `376px` or shorter than `506px`, scrolling is enabled while the popup keeps
/// its exact un-reflowed `376×506` geometry anchored at `(0, 0)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopupPlacement {
    pub card_rect: Rect,
    pub content_rect: Rect,
    pub scroll_x: bool,
    pub scroll_y: bool,
    pub scroll_content_width: f32,
    pub scroll_content_height: f32,
}

pub fn compute_popup_placement(viewport_w: f32, viewport_h: f32) -> PopupPlacement {
    let vw = if viewport_w.is_finite() && viewport_w > 0.0 {
        viewport_w
    } else {
        POPUP_WIDTH
    };
    let vh = if viewport_h.is_finite() && viewport_h > 0.0 {
        viewport_h
    } else {
        POPUP_HEIGHT
    };
    let scroll_x = vw < POPUP_WIDTH;
    let scroll_y = vh < POPUP_HEIGHT;
    let card_x = if scroll_x {
        0.0
    } else {
        (vw - POPUP_WIDTH) * 0.5
    };
    let card_y = if scroll_y {
        0.0
    } else {
        (vh - POPUP_HEIGHT) * 0.5
    };
    let card_rect = Rect::new(card_x, card_y, POPUP_WIDTH, POPUP_HEIGHT);
    let content_rect = Rect::new(
        card_x + POPUP_PADDING,
        card_y + POPUP_PADDING,
        CONTENT_WIDTH,
        CONTENT_HEIGHT,
    );
    PopupPlacement {
        card_rect,
        content_rect,
        scroll_x,
        scroll_y,
        scroll_content_width: vw.max(POPUP_WIDTH),
        scroll_content_height: vh.max(POPUP_HEIGHT),
    }
}

/// Returns `true` when a viewport point falls outside the popup card.
pub fn hit_test_outside_popup(viewport_x: f32, viewport_y: f32, placement: PopupPlacement) -> bool {
    viewport_x.is_finite()
        && viewport_y.is_finite()
        && !placement.card_rect.contains(viewport_x, viewport_y)
}

/// Exact rect of the 28×28 close button in `contentItem` coordinates.
pub const fn close_button_rect() -> Rect {
    Rect::new(CLOSE_X, CLOSE_Y, CLOSE_DIAMETER, CLOSE_DIAMETER)
}

pub fn hit_test_close_button(content_x: f32, content_y: f32) -> bool {
    close_button_rect().contains(content_x, content_y)
}

/// Exact rect of tab `0` (Palette) or `1` (Value) in `contentItem` coordinates.
pub fn tab_rect(tab_index: usize) -> Option<Rect> {
    if tab_index >= 2 {
        return None;
    }
    let x = TABS_MARGIN + (tab_index as f32) * TAB_WIDTH;
    let y = TABS_Y + TABS_MARGIN;
    Some(Rect::new(x, y, TAB_WIDTH, TAB_HEIGHT))
}

pub fn hit_test_tab(content_x: f32, content_y: f32) -> Option<usize> {
    (0..2).find(|&idx| tab_rect(idx).is_some_and(|r| r.contains(content_x, content_y)))
}

/// Exact palette cell rect in `contentItem` coordinates. Computing left and
/// right edges from column indices avoids cumulative rounding drift across 12
/// columns of width `332 / 12`.
pub fn swatch_rect(index: usize) -> Option<Rect> {
    if index >= PALETTE_COUNT {
        return None;
    }
    let row = index / PALETTE_COLUMNS;
    let col = index % PALETTE_COLUMNS;
    let x0 = (col as f32) * PALETTE_WIDTH / (PALETTE_COLUMNS as f32);
    let x1 = ((col + 1) as f32) * PALETTE_WIDTH / (PALETTE_COLUMNS as f32);
    let y = PALETTE_Y + (row as f32) * PALETTE_CELL_HEIGHT;
    Some(Rect::new(x0, y, x1 - x0, PALETTE_CELL_HEIGHT))
}

/// Hit-tests the 12×10 palette grid in `contentItem` coordinates.
pub fn hit_test_swatch(content_x: f32, content_y: f32) -> Option<usize> {
    let palette = Rect::new(0.0, PALETTE_Y, PALETTE_WIDTH, PALETTE_HEIGHT);
    if !palette.contains(content_x, content_y) {
        return None;
    }
    let col = (((content_x - palette.x) / PALETTE_WIDTH) * (PALETTE_COLUMNS as f32))
        .floor()
        .clamp(0.0, (PALETTE_COLUMNS - 1) as f32) as usize;
    let row = (((content_y - palette.y) / PALETTE_HEIGHT) * (PALETTE_ROWS as f32))
        .floor()
        .clamp(0.0, (PALETTE_ROWS - 1) as f32) as usize;
    Some(row * PALETTE_COLUMNS + col)
}

/// Exact rect of RGB slider `0..3` in `contentItem` coordinates.
pub fn rgb_slider_rect(channel_index: usize) -> Option<Rect> {
    if channel_index >= 3 {
        return None;
    }
    let x = CHANNEL_LABEL_WIDTH + CHANNEL_ROW_SPACING;
    let y = VALUE_COL_Y
        + HEX_ROW_HEIGHT
        + VALUE_ROW_SPACING
        + (channel_index as f32) * (CHANNEL_ROW_HEIGHT + VALUE_ROW_SPACING);
    Some(Rect::new(x, y, RGB_SLIDER_WIDTH, RGB_SLIDER_HEIGHT))
}

/// Exact rect of the shared opacity slider in `contentItem` coordinates.
pub const fn alpha_slider_rect() -> Rect {
    Rect::new(0.0, ALPHA_SLIDER_Y, ALPHA_SLIDER_WIDTH, ALPHA_SLIDER_HEIGHT)
}

/// Exact handle left offset matching QML `visualPosition * (availableWidth - handleWidth)`.
pub fn slider_handle_x(normalized: f32, slider_w: f32, handle_w: f32) -> f32 {
    let n = if normalized.is_finite() {
        normalized.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let travel = (slider_w - handle_w).max(0.0);
    n * travel
}

/// Inverse mapping from slider-local pointer `x` to normalized `[0.0, 1.0]`,
/// aligned with the center of the draggable handle.
pub fn slider_normalized_from_x(local_x: f32, slider_w: f32, handle_w: f32) -> f64 {
    if !local_x.is_finite() || !slider_w.is_finite() || !handle_w.is_finite() {
        return 0.0;
    }
    let travel = slider_w - handle_w;
    if travel <= 0.0 {
        return 0.0;
    }
    ((f64::from(local_x) - f64::from(handle_w) * 0.5) / f64::from(travel)).clamp(0.0, 1.0)
}

/// Dark (`#999999`) checkerboard cell rects clipped strictly to the `274×16`
/// opacity slider background (`ColorPickerPopup.qml:142-145`).
pub fn alpha_checker_dark_cells() -> Vec<Rect> {
    let mut cells = Vec::new();
    for row in 0..ALPHA_CHECKER_ROWS {
        let y = (row as f32) * ALPHA_CHECKER_SIZE;
        let h = (ALPHA_TRACK_HEIGHT - y).clamp(0.0, ALPHA_CHECKER_SIZE);
        if h <= 0.0 {
            continue;
        }
        for col in 0..ALPHA_CHECKER_COLS {
            if (col + row) % 2 == 0 {
                continue;
            }
            let x = (col as f32) * ALPHA_CHECKER_SIZE;
            if x >= ALPHA_SLIDER_WIDTH {
                break;
            }
            let w = (ALPHA_SLIDER_WIDTH - x).min(ALPHA_CHECKER_SIZE);
            if w > 0.0 {
                cells.push(Rect::new(x, y, w, h));
            }
        }
    }
    cells
}

/// Exact rect of the 38×38 preview swatch in `contentItem` coordinates.
pub const fn preview_rect() -> Rect {
    Rect::new(0.0, PREVIEW_Y, PREVIEW_SIZE, PREVIEW_SIZE)
}

/// Exact rect of favorite quick swatch `0..7` in `contentItem` coordinates.
pub fn favorite_rect(index: usize) -> Option<Rect> {
    if index >= FAVORITE_COUNT {
        return None;
    }
    let x = FAVORITES_X + (index as f32) * (FAVORITE_SIZE + FAVORITES_SPACING);
    Some(Rect::new(x, FAVORITES_Y, FAVORITE_SIZE, FAVORITE_SIZE))
}

pub fn hit_test_favorite(content_x: f32, content_y: f32) -> Option<usize> {
    (0..FAVORITE_COUNT)
        .find(|&idx| favorite_rect(idx).is_some_and(|r| r.contains(content_x, content_y)))
}

/// Mirrors `AppTheme.duration(baseMs)` (`AppTheme.qml:83-87`).
pub fn effective_duration_ms(base_ms: f32, motion_enabled: bool, bright_style: bool) -> f32 {
    if !motion_enabled || !base_ms.is_finite() || base_ms <= 0.0 {
        return 0.0;
    }
    let scale = if bright_style {
        BRIGHT_MOTION_SCALE
    } else {
        1.0
    };
    (base_ms * scale).round().max(0.0)
}

fn cubic_bezier_coord(u: f64, p1: f64, p2: f64) -> f64 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

fn cubic_bezier_deriv(u: f64, p1: f64, p2: f64) -> f64 {
    let inv = 1.0 - u;
    3.0 * inv * inv * p1 + 6.0 * inv * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
}

/// Evaluates a single-segment CSS/Qt cubic Bezier `(0, 0) -> (x1, y1) -> (x2, y2) -> (1, 1)`
/// via bounded Newton-Raphson with bisection fallback.
pub fn cubic_bezier_ease(t: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    if !t.is_finite() || t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let mut u = t;
    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    for _ in 0..8 {
        let err = cubic_bezier_coord(u, x1, x2) - t;
        if err.abs() < 1.0e-10 {
            return cubic_bezier_coord(u, y1, y2);
        }
        if err < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        let d = cubic_bezier_deriv(u, x1, x2);
        if d.abs() < 1.0e-10 {
            break;
        }
        let next = u - err / d;
        u = if next > lo && next < hi {
            next
        } else {
            0.5 * (lo + hi)
        };
    }
    for _ in 0..52 {
        let mid = 0.5 * (lo + hi);
        let x = cubic_bezier_coord(mid, x1, x2);
        if (x - t).abs() < 1.0e-10 {
            return cubic_bezier_coord(mid, y1, y2);
        }
        if x < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    cubic_bezier_coord(0.5 * (lo + hi), y1, y2)
}

/// Evaluates `RoundIconButton.qml`'s exact close-button scale easing curve
/// (`cubic-bezier(0.23, 1, 0.32, 1)`).
pub fn close_scale_ease(t: f32) -> f32 {
    if !t.is_finite() {
        return 0.0;
    }
    let [x1, y1, x2, y2] = CLOSE_SCALE_BEZIER;
    cubic_bezier_ease(f64::from(t), x1, y1, x2, y2) as f32
}

/// Exact dark/light palette tokens from `ColorPickerPopup.qml`, `AppTheme.qml`,
/// and `RoundIconButton.qml` (`0x00RRGGBB` for `rgb()`, `0xRRGGBBAA` for `rgba()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorPickerPalette {
    pub overlay_scrim_rgba: u32,
    pub popup_bg_rgb: u32,
    pub popup_border_rgba: u32,
    pub tabs_bg_rgb: u32,
    pub tab_active_bg_rgb: u32,
    pub text_primary_rgb: u32,
    pub text_secondary_rgb: u32,
    pub accent_rgb: u32,
    pub divider_rgba: u32,
    pub field_bg_rgba: u32,
    pub close_glyph_rgb: u32,
    pub close_hover_rgba: u32,
    pub close_pressed_rgba: u32,
    pub slider_track_start_rgb: u32,
    pub rgb_track_end_rgb: [u32; 3],
    pub rgb_handle_rgb: u32,
    pub rgb_handle_border_rgba: u32,
    pub checker_light_rgb: u32,
    pub checker_dark_rgb: u32,
    pub swatch_focus_border_rgb: u32,
    pub alpha_handle_border_rgb: u32,
}

impl ColorPickerPalette {
    pub const fn for_theme(dark_mode: bool) -> Self {
        if dark_mode {
            Self {
                overlay_scrim_rgba: 0x00_00_00_33, // #33000000
                popup_bg_rgb: 0x25_2B_34,          // #252b34
                popup_border_rgba: 0xFF_FF_FF_56,  // #56ffffff
                tabs_bg_rgb: 0x36_3C_45,           // #363c45
                tab_active_bg_rgb: 0x53_5C_69,     // #535c69
                text_primary_rgb: 0xF3_F6_F8,      // #f3f6f8
                text_secondary_rgb: 0xBD_C6_CD,    // #bdc6cd
                accent_rgb: 0xB5_BD_C5,            // #b5bdc5
                divider_rgba: 0xFF_FF_FF_2E,       // #2effffff
                field_bg_rgba: 0x22_2A_32_CF,      // #cf222a32
                // Contrast fix vs QML line 40 (which omitted `darkMode: AppTheme.darkMode`):
                // uses RoundIconButton.qml's own dark-mode glyph token `#eef2f5`.
                close_glyph_rgb: 0xEE_F2_F5,        // #eef2f5
                close_hover_rgba: 0xFF_FF_FF_38,    // #38ffffff
                close_pressed_rgba: 0xFF_FF_FF_50,  // #50ffffff
                slider_track_start_rgb: 0x30_38_44, // #303844
                rgb_track_end_rgb: [0xFF_67_67, 0x50_C8_79, 0x4A_97_EF],
                rgb_handle_rgb: 0xFF_FF_FF,
                rgb_handle_border_rgba: 0x00_00_00_22, // #22000000
                checker_light_rgb: 0xFF_FF_FF,
                checker_dark_rgb: 0x99_99_99,
                swatch_focus_border_rgb: 0xFF_FF_FF,
                alpha_handle_border_rgb: 0xFF_FF_FF,
            }
        } else {
            Self {
                overlay_scrim_rgba: 0x00_00_00_33,  // #33000000
                popup_bg_rgb: 0xFC_FC_FE,           // #fcfcfe
                popup_border_rgba: 0xFF_FF_FF_8F,   // #8fffffff
                tabs_bg_rgb: 0xED_ED_F0,            // #ededf0
                tab_active_bg_rgb: 0xFF_FF_FF,      // white
                text_primary_rgb: 0x20_26_2B,       // #20262b
                text_secondary_rgb: 0x68_74_7C,     // #68747c
                accent_rgb: 0x58_63_6D,             // #58636d
                divider_rgba: 0x00_00_00_26,        // #26000000
                field_bg_rgba: 0xFF_FF_FF_E9,       // #e9ffffff
                close_glyph_rgb: 0x39_41_49,        // #394149
                close_hover_rgba: 0x60_6A_74_29,    // #29606a74
                close_pressed_rgba: 0x60_6A_74_40,  // #40606a74
                slider_track_start_rgb: 0x30_38_44, // #303844
                rgb_track_end_rgb: [0xFF_67_67, 0x50_C8_79, 0x4A_97_EF],
                rgb_handle_rgb: 0xFF_FF_FF,
                rgb_handle_border_rgba: 0x00_00_00_22, // #22000000
                checker_light_rgb: 0xFF_FF_FF,
                checker_dark_rgb: 0x99_99_99,
                swatch_focus_border_rgb: 0xFF_FF_FF,
                alpha_handle_border_rgb: 0xFF_FF_FF,
            }
        }
    }
}
