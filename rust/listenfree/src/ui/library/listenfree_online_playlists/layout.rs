//! Pure layout geometry, QML color tokens, easing curves, and animation tracks
//! for ListenFree's original online `PlaylistPage.qml`.
//!
//! Zero external dependencies so this module compiles and runs offline via
//! `rustc --edition=2024 --test -D warnings`.
//!
//! Pinned semantic reference:
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`
//! - `music_player_desktop/pages/PlaylistPage.qml`
//! - `music_player_desktop/components/ArtworkTile.qml`
//! - `music_player_desktop/components/CoverArt.qml`
//! - `music_player_desktop/components/SegmentedTabBar.qml`
//! - `music_player_desktop/components/RoundIconButton.qml`
//! - `music_player_desktop/components/UiButton.qml`
//! - `music_player_desktop/components/AppTheme.qml`

use std::ops::Range;

// ---------------------------------------------------------------------------
// Toolbar geometry (`PlaylistPage.qml:67-176`)
// ---------------------------------------------------------------------------

pub const TOOLBAR_X: f32 = 10.0;
pub const TOOLBAR_Y_INITIAL: f32 = -10.0;
pub const TOOLBAR_Y_ENTERED: f32 = 14.0;
pub const TOOLBAR_WIDTH_INSET: f32 = 18.0;
pub const TOOLBAR_HEIGHT: f32 = 48.0;

pub const FILTER_BTN_SIZE: f32 = 44.0;
pub const FILTER_BTN_RADIUS: f32 = 22.0;
pub const FILTER_BTN_GLYPH_SIZE: f32 = FILTER_BTN_SIZE * 0.52;

pub const MODE_TABS_X: f32 = 49.0;
pub const MODE_TABS_WIDTH: f32 = 115.0;
pub const MODE_TABS_HEIGHT: f32 = 44.0;
pub const MODE_TABS_RADIUS: f32 = 22.0;
pub const MODE_TABS_CELL_WIDTH: f32 = 53.5;
pub const MODE_TABS_CELL_HEIGHT: f32 = 36.0;
pub const MODE_TABS_OUTER_PADDING: f32 = 4.0;
pub const MODE_TABS_CELL_RADIUS: f32 = MODE_TABS_CELL_HEIGHT * 0.5;
pub const MODE_TABS_FONT_SIZE: f32 = 13.0;

pub const PLATFORM_TABS_WIDTH: f32 = 383.0;
pub const PLATFORM_TABS_HEIGHT: f32 = 44.0;
pub const PLATFORM_TABS_RADIUS: f32 = 22.0;
pub const PLATFORM_TABS_CELL_WIDTH: f32 = 75.0;
pub const PLATFORM_TABS_CELL_HEIGHT: f32 = 36.0;
pub const PLATFORM_TABS_OUTER_PADDING: f32 = 4.0;
pub const PLATFORM_TABS_CELL_RADIUS: f32 = PLATFORM_TABS_CELL_HEIGHT * 0.5;
pub const PLATFORM_TABS_COUNT: usize = 5;

pub const SHARE_BTN_WIDTH: f32 = 104.0;
pub const SHARE_BTN_HEIGHT: f32 = 44.0;
pub const SHARE_BTN_RADIUS: f32 = 22.0;
pub const SHARE_BTN_GAP_FROM_PLATFORMS: f32 = 12.0;
pub const SHARE_BTN_FONT_SIZE: f32 = 14.0;

/// Minimum toolbar width for single-row QML placement without overlapping
/// `modeTabs` (right edge `164.0`) + `12px` gap + `shareButton` (`104.0`) +
/// `12px` gap + `platformTabs` (`383.0`).
pub const TOOLBAR_MIN_GAP: f32 = 12.0;
pub const TOOLBAR_SINGLE_ROW_MIN_WIDTH: f32 =
    MODE_TABS_X + MODE_TABS_WIDTH + TOOLBAR_MIN_GAP + SHARE_BTN_WIDTH + SHARE_BTN_GAP_FROM_PLATFORMS + PLATFORM_TABS_WIDTH; // 675.0
pub const PAGE_SINGLE_ROW_MIN_WIDTH: f32 = TOOLBAR_SINGLE_ROW_MIN_WIDTH + TOOLBAR_WIDTH_INSET; // 693.0
pub const NARROW_TOOLBAR_ROW_GAP: f32 = 8.0;
pub const NARROW_TOOLBAR_EXTRA_HEIGHT: f32 = PLATFORM_TABS_HEIGHT + NARROW_TOOLBAR_ROW_GAP; // 52.0

// ---------------------------------------------------------------------------
// Status line & empty state (`PlaylistPage.qml:178-188`)
// ---------------------------------------------------------------------------

pub const STATUS_X: f32 = 22.0;
pub const STATUS_Y: f32 = 65.0;
pub const STATUS_WIDTH_INSET: f32 = 44.0;
pub const STATUS_HEIGHT: f32 = 22.0;
pub const STATUS_FONT_SIZE: f32 = 12.0;

pub const EMPTY_STATE_FONT_SIZE: f32 = 16.0;
pub const EMPTY_STATE_SUB_FONT_SIZE: f32 = 12.0;
pub const EMPTY_STATE_GAP: f32 = 8.0;

// ---------------------------------------------------------------------------
// Five-column grid & ArtworkTile (`PlaylistPage.qml:189-220`, `ArtworkTile.qml`)
// ---------------------------------------------------------------------------

pub const GRID_X: f32 = 24.0;
pub const GRID_Y: f32 = 100.0;
pub const GRID_WIDTH_INSET: f32 = 48.0;
pub const GRID_BOTTOM_MARGIN: f32 = 96.0;
pub const GRID_COLUMNS: usize = 5;
/// Qt Quick `GridView` default `cacheBuffer` (`320px`).
pub const GRID_CACHE_BUFFER_PX: f32 = 320.0;

pub const GRID_HEIGHT_BASIS_MIN: f32 = 120.0;
pub const GRID_HEIGHT_BASIS_DIVISOR: f32 = 3.5;
pub const TILE_PREV_WIDTH_INSET: f32 = 32.0;
pub const TILE_PREV_HEIGHT_INSET: f32 = 48.0;
pub const TILE_TEXT_ALLOWANCE: f32 = 43.0;
pub const TILE_TITLE_Y_OFFSET: f32 = 7.0;
pub const TILE_TITLE_FONT_SIZE: f32 = 13.0;
pub const TILE_SUBTITLE_Y_OFFSET: f32 = 26.0;
pub const TILE_SUBTITLE_FONT_SIZE: f32 = 10.0;
pub const TILE_COVER_RADIUS_DIVISOR: f32 = 10.0;
pub const TILE_SOURCE_PIXEL_SIZE: u32 = 320;
pub const MAX_ARTWORK_PIXEL_SIZE: u32 = 2400;

pub const TILE_HOVER_SCALE: f32 = 1.025;
pub const TILE_PRESS_SCALE: f32 = 0.96;
pub const TILE_SCALE_MS: f32 = 150.0;

// Cover placeholder (`CoverArt.qml:62-63, 69-76`)
pub const PLACEHOLDER_BG_RGB: u32 = 0x8597a5;
pub const PLACEHOLDER_GLYPH_RGBA: u32 = 0xffffffe0;
pub const PLACEHOLDER_GLYPH_MAX_SIZE: f32 = 30.0;

// ---------------------------------------------------------------------------
// Filter popover (`PlaylistPage.qml:222-278, 346-394`)
// ---------------------------------------------------------------------------

pub const FILTER_POPOVER_X: f32 = 10.0;
pub const FILTER_POPOVER_Y_OPEN: f32 = 66.0;
pub const FILTER_POPOVER_Y_CLOSED: f32 = 78.0;
pub const FILTER_POPOVER_MAX_WIDTH: f32 = 820.0;
pub const FILTER_POPOVER_WIDTH_INSET: f32 = 20.0;
pub const FILTER_POPOVER_HEIGHT: f32 = 392.0;
pub const FILTER_POPOVER_RADIUS: f32 = 16.0;
pub const FILTER_POPOVER_PADDING: f32 = 18.0;
pub const FILTER_POPOVER_GROUP_SPACING: f32 = 14.0;
pub const FILTER_POPOVER_SHADOW_OPACITY: f32 = 0.28;
pub const FILTER_POPOVER_CLOSED_SCALE: f32 = 0.975;
pub const FILTER_POPOVER_MOTION_MS: f32 = 240.0;
pub const FILTER_POPOVER_OPACITY_MS: f32 = 180.0;
pub const FILTER_POPOVER_MIN_VISIBLE_OPACITY: f32 = 0.001;
pub const FILTER_POPOVER_BOTTOM_SAFE_MARGIN: f32 = 10.0;

pub const FILTER_GROUP_TITLE_HEIGHT: f32 = 26.0;
pub const FILTER_GROUP_TITLE_FONT_SIZE: f32 = 12.0;
pub const FILTER_CHIP_HEIGHT: f32 = 32.0;
pub const FILTER_CHIP_RADIUS: f32 = 10.0;
pub const FILTER_CHIP_PAD_X: f32 = 14.0; // `implicitWidth + 28`
pub const FILTER_CHIP_SPACING: f32 = 8.0;
pub const FILTER_CHIP_FONT_SIZE: f32 = 12.0;
pub const FILTER_CHIP_COLOR_MS: f32 = 100.0;

// ---------------------------------------------------------------------------
// Five-source share modal (`PlaylistPage.qml:280-344`)
// ---------------------------------------------------------------------------

pub const SHARE_DIALOG_MAX_WIDTH: f32 = 540.0;
pub const SHARE_DIALOG_MARGIN_X: f32 = 48.0;
pub const SHARE_DIALOG_HEIGHT: f32 = 290.0;
pub const SHARE_DIALOG_MARGIN_Y: f32 = 24.0;
pub const SHARE_DIALOG_PADDING: f32 = 24.0;
pub const SHARE_DIALOG_RADIUS: f32 = 24.0;
pub const SHARE_DIALOG_SHADOW_OPACITY: f32 = 0.18;
pub const SHARE_DIALOG_SCRIM_RGBA: u32 = 0x0e152058;
pub const SHARE_DIALOG_SCRIM_RADIUS: f32 = 32.0; // `AppTheme.normalWindowCornerRadius`

pub const SHARE_TITLE_FONT_SIZE: f32 = 23.0;
pub const SHARE_DESC_Y: f32 = 36.0;
pub const SHARE_DESC_FONT_SIZE: f32 = 12.0;
pub const SHARE_CLOSE_DIAMETER: f32 = 30.0;
pub const SHARE_CLOSE_GLYPH_SIZE: f32 = SHARE_CLOSE_DIAMETER * 0.52;

pub const SHARE_SOURCES_Y: f32 = 72.0;
pub const SHARE_SOURCES_HEIGHT: f32 = 40.0;
pub const SHARE_SOURCES_OUTER_PADDING: f32 = 4.0;
pub const SHARE_SOURCES_CELL_HEIGHT: f32 = 32.0;
pub const SHARE_SOURCES_RADIUS: f32 = SHARE_SOURCES_HEIGHT * 0.5;
pub const SHARE_SOURCES_CELL_RADIUS: f32 = SHARE_SOURCES_CELL_HEIGHT * 0.5;

pub const SHARE_LINK_Y: f32 = 128.0;
pub const SHARE_LINK_HEIGHT: f32 = 44.0;
pub const SHARE_LINK_PAD_X: f32 = 14.0;
pub const SHARE_LINK_RADIUS: f32 = 14.0;
pub const SHARE_LINK_FONT_SIZE: f32 = 13.0;

pub const SHARE_BUTTONS_SPACING: f32 = 10.0;
pub const SHARE_BUTTON_HEIGHT: f32 = 38.0;
pub const SHARE_BUTTON_MIN_WIDTH: f32 = 76.0;
pub const SHARE_BUTTON_RADIUS: f32 = SHARE_BUTTON_HEIGHT * 0.5;
pub const SHARE_SUBMIT_DISABLED_OPACITY: f32 = 0.45;

// ---------------------------------------------------------------------------
// Animations & wheel (`PlaylistPage.qml`, `SegmentedTabBar.qml`, `RoundIconButton.qml`)
// ---------------------------------------------------------------------------

pub const ENTRY_SLIDE_MS: f32 = 280.0;
pub const ENTRY_FADE_MS: f32 = 210.0;

pub const TAB_SLIDE_MS: f32 = 220.0;
pub const TAB_SLIDE_BEZIER: [f64; 4] = [0.77, 0.0, 0.175, 1.0];
pub const TAB_COLOR_MS: f32 = 150.0;

pub const ROUND_BTN_HOVER_SCALE: f32 = 1.025;
pub const ROUND_BTN_PRESS_SCALE: f32 = 0.96;
pub const ROUND_BTN_SCALE_MS: f32 = 120.0;
pub const ROUND_BTN_SCALE_BEZIER: [f64; 4] = [0.23, 1.0, 0.32, 1.0];
pub const ROUND_BTN_DISABLED_OPACITY: f32 = 0.38;

pub const UI_BTN_PRESS_SCALE: f32 = 0.97;
pub const UI_BTN_COLOR_MS: f32 = 110.0;
pub const UI_BTN_SCALE_MS: f32 = 100.0;

pub const MOTION_SCALE_ELEGANT: f32 = 1.0;
pub const MOTION_SCALE_BRIGHT: f32 = 0.72;

pub const WHEEL_LINE_PX: f32 = 50.0;
pub const WHEEL_ANGLE_MULTIPLIER: f32 = 0.8;

// ---------------------------------------------------------------------------
// Primitives & geometry types
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnlinePlaylistRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl OnlinePlaylistRect {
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

    pub fn overlaps(self, other: Self) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }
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
pub fn placeholder_glyph_size(cover_size: f32) -> f32 {
    let s = finite_non_negative(cover_size);
    (s * 0.5).min(PLACEHOLDER_GLYPH_MAX_SIZE)
}

#[inline]
pub fn resolve_source_pixel_size(tier_pixels: u32, dpr: f32) -> u32 {
    let scale = if dpr.is_finite() { dpr.max(1.0) } else { 1.0 };
    let px = (tier_pixels as f32 * scale).ceil().max(1.0);
    (px as u32).min(MAX_ARTWORK_PIXEL_SIZE)
}

/// Exact QML wheel translation (`Pixels` pass through, `Lines` scale by `50 * 0.8`).
#[inline]
pub fn vertical_wheel_scroll(delta_px_y: f32, delta_lines_y: f32) -> f32 {
    let px = if delta_px_y.is_finite() {
        delta_px_y
    } else {
        0.0
    };
    let lines = if delta_lines_y.is_finite() {
        delta_lines_y
    } else {
        0.0
    };
    -(px + lines * WHEEL_LINE_PX) * WHEEL_ANGLE_MULTIPLIER
}

/// Exact horizontal wheel translation for the narrow-window platform strip.
#[inline]
pub fn horizontal_wheel_scroll(delta_px_x: f32, delta_lines_x: f32, delta_px_y: f32, delta_lines_y: f32) -> f32 {
    let px_x = if delta_px_x.is_finite() { delta_px_x } else { 0.0 };
    let ln_x = if delta_lines_x.is_finite() { delta_lines_x } else { 0.0 };
    let px_y = if delta_px_y.is_finite() { delta_px_y } else { 0.0 };
    let ln_y = if delta_lines_y.is_finite() { delta_lines_y } else { 0.0 };
    let raw_x = px_x + ln_x * WHEEL_LINE_PX;
    let raw = if raw_x.abs() > 0.001 {
        raw_x
    } else {
        px_y + ln_y * WHEEL_LINE_PX
    };
    -raw * WHEEL_ANGLE_MULTIPLIER
}

// ---------------------------------------------------------------------------
// Palette (`AppTheme.qml`, `PlaylistPage.qml`, `RoundIconButton.qml`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnlinePlaylistPalette {
    pub dark_mode: bool,
    pub canvas_dark: bool,
    pub canvas_text_rgb: u32,
    pub canvas_secondary_rgb: u32,
    pub text_primary_rgb: u32,
    pub text_secondary_rgb: u32,
    pub text_muted_rgb: u32,
    pub accent_rgb: u32,
    pub toolbar_glass_tint_rgba: u32,
    pub toolbar_border_rgba: u32,
    pub tab_selected_rgba: u32,
    pub tab_hover_rgba: u32,
    pub share_btn_open_rgba: u32,
    pub share_btn_hover_rgba: u32,
    pub round_btn_surface_rgba: u32,
    pub round_btn_border_rgba: u32,
    pub round_btn_glyph_rgb: u32,
    pub action_surface_rgba: u32,
    pub action_hover_rgba: u32,
    pub action_pressed_rgba: u32,
    pub action_border_rgba: u32,
    pub popover_bg_rgba: u32,
    pub popover_edge_rgba: u32,
    pub chip_selected_bg_rgba: u32,
    pub chip_idle_bg_rgba: u32,
    pub chip_hover_bg_rgba: u32,
    pub chip_border_rgba: u32,
    pub modal_bg_rgba: u32,
    pub modal_scrim_rgba: u32,
    pub field_bg_rgba: u32,
    pub field_border_rgba: u32,
    pub field_focus_border_rgb: u32,
    pub control_bg_rgba: u32,
    pub placeholder_bg_rgb: u32,
    pub placeholder_glyph_rgba: u32,
}

impl OnlinePlaylistPalette {
    pub const fn for_theme(dark_mode: bool, dark_artwork_canvas: bool) -> Self {
        let canvas_dark = dark_mode || dark_artwork_canvas;
        let (
            canvas_text_rgb,
            canvas_secondary_rgb,
            toolbar_glass_tint_rgba,
            toolbar_border_rgba,
            action_surface_rgba,
            action_hover_rgba,
            action_pressed_rgba,
            action_border_rgba,
        ) = if canvas_dark {
            // `canvasDark`: tint `#20262c` @ `0.12` (alpha `31` = `0x1f`)
            (
                0xf9fbff,
                0xd4dce5,
                0x20262c1f,
                0xffffff38,
                0xffffff24,
                0xffffff38,
                0xffffff50,
                0xffffff24,
            )
        } else {
            // light canvas: tint `#f2f4f6` @ `0.16` (alpha `41` = `0x29`)
            (
                0x20262b,
                0x4e5864,
                0xf2f4f629,
                0x0000002c,
                0x606a7418,
                0x606a7429,
                0x606a7440,
                0x606a7416,
            )
        };

        let (
            text_primary_rgb,
            text_secondary_rgb,
            text_muted_rgb,
            accent_rgb,
            tab_selected_rgba,
            round_btn_surface_rgba,
            round_btn_border_rgba,
            round_btn_glyph_rgb,
            popover_bg_rgba,
            popover_edge_rgba,
            chip_idle_bg_rgba,
            chip_hover_bg_rgba,
            modal_bg_rgba,
            field_bg_rgba,
            field_border_rgba,
        ) = if dark_mode {
            (
                0xf3f6f8,
                0xbdc6cd,
                0x89959f,
                0xb5bdc5,
                0x434f59d4, // `#d4434f59`
                0xffffff18,
                0xffffff15,
                0xeef2f5,
                0x2d3740f0, // `#f02d3740`
                0xffffff56, // `#56ffffff`
                0x37424cb9, // `#b937424c`
                0x495661e0, // `#e0495661`
                0x252d36e0, // `#252d36` @ `0.88` (alpha `224` = `0xe0`)
                0x222a32cf, // `#cf222a32`
                0xffffff58, // `#58ffffff`
            )
        } else {
            (
                0x20262b,
                0x68747c,
                0x858d93,
                0x58636d,
                0xf7f8fad9, // `#d9f7f8fa`
                0x606a7422,
                0x2838470b,
                0x394149,
                0xfffffff2, // `#f2ffffff`
                0xffffff8f, // `#8fffffff`
                0xf6f6f6c8, // `#c8f6f6f6`
                0xffffffef, // `#efffffff`
                0xf7f8fbe0, // `#f7f8fb` @ `0.88`
                0xffffffe9, // `#e9ffffff`
                0xd7e3ecb9, // `#b9d7e3ec`
            )
        };

        Self {
            dark_mode,
            canvas_dark,
            canvas_text_rgb,
            canvas_secondary_rgb,
            text_primary_rgb,
            text_secondary_rgb,
            text_muted_rgb,
            accent_rgb,
            toolbar_glass_tint_rgba,
            toolbar_border_rgba,
            tab_selected_rgba,
            tab_hover_rgba: 0xffffff24,
            share_btn_open_rgba: 0xffffff35,
            share_btn_hover_rgba: 0xffffff24,
            round_btn_surface_rgba,
            round_btn_border_rgba,
            round_btn_glyph_rgb,
            action_surface_rgba,
            action_hover_rgba,
            action_pressed_rgba,
            action_border_rgba,
            popover_bg_rgba,
            popover_edge_rgba,
            // `Qt.rgba(.20, .61, .83, .20)` -> R=51(0x33), G=156(0x9c), B=212(0xd4), A=51(0x33)
            chip_selected_bg_rgba: 0x339cd433,
            chip_idle_bg_rgba,
            chip_hover_bg_rgba,
            chip_border_rgba: field_border_rgba,
            modal_bg_rgba,
            modal_scrim_rgba: SHARE_DIALOG_SCRIM_RGBA,
            field_bg_rgba,
            field_border_rgba,
            field_focus_border_rgb: text_muted_rgb,
            control_bg_rgba: chip_idle_bg_rgba,
            placeholder_bg_rgb: PLACEHOLDER_BG_RGB,
            placeholder_glyph_rgba: PLACEHOLDER_GLYPH_RGBA,
        }
    }

    pub const fn ui_button_bg_rgba(self, hovered: bool, pressed: bool) -> u32 {
        if pressed {
            self.action_pressed_rgba
        } else if hovered {
            self.action_hover_rgba
        } else {
            self.action_surface_rgba
        }
    }

    pub const fn share_trigger_bg_rgba(self, share_open: bool, hovered: bool) -> u32 {
        if share_open {
            self.share_btn_open_rgba
        } else if hovered {
            self.share_btn_hover_rgba
        } else {
            0x00000000
        }
    }

    pub const fn chip_bg_rgba(self, selected: bool, hovered: bool) -> u32 {
        if selected {
            self.chip_selected_bg_rgba
        } else if hovered {
            self.chip_hover_bg_rgba
        } else {
            self.chip_idle_bg_rgba
        }
    }

    pub const fn chip_border_rgba(self, selected: bool) -> u32 {
        if selected {
            (self.accent_rgb << 8) | 0xff
        } else {
            self.chip_border_rgba
        }
    }
}

// ---------------------------------------------------------------------------
// Easing & animation tracks
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EasingKind {
    OutCubic,
    CubicBezier([f64; 4]),
}

#[inline]
pub fn effective_duration_ms(base_ms: f32, motion_enabled: bool, reduce_motion: bool, bright: bool) -> f32 {
    if !motion_enabled || reduce_motion || base_ms <= 0.0 || !base_ms.is_finite() {
        return 0.0;
    }
    let scale = if bright {
        MOTION_SCALE_BRIGHT
    } else {
        MOTION_SCALE_ELEGANT
    };
    (base_ms * scale).round().max(0.0)
}

#[inline]
pub fn ease_progress(t: f64, kind: EasingKind) -> f64 {
    let u = t.clamp(0.0, 1.0);
    if u <= 0.0 {
        return 0.0;
    }
    if u >= 1.0 {
        return 1.0;
    }
    match kind {
        EasingKind::OutCubic => {
            let inv = 1.0 - u;
            1.0 - inv * inv * inv
        }
        EasingKind::CubicBezier([x1, y1, x2, y2]) => cubic_bezier_ease(u, x1, y1, x2, y2),
    }
}

/// Evaluates CSS/Qt cubic-bezier `(0,0) -> (x1,y1) -> (x2,y2) -> (1,1)`.
pub fn cubic_bezier_ease(x: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let target = x.clamp(0.0, 1.0);
    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let sample_x = |t: f64| {
        let mt = 1.0 - t;
        3.0 * mt * mt * t * x1 + 3.0 * mt * t * t * x2 + t * t * t
    };
    let sample_y = |t: f64| {
        let mt = 1.0 - t;
        3.0 * mt * mt * t * y1 + 3.0 * mt * t * t * y2 + t * t * t
    };
    let mut t = target;
    for _ in 0..24 {
        let sx = sample_x(t);
        let diff = sx - target;
        if diff.abs() < 1e-6 {
            break;
        }
        if diff < 0.0 {
            lo = t;
        } else {
            hi = t;
        }
        t = 0.5 * (lo + hi);
    }
    sample_y(t).clamp(0.0, 1.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScalarTrack {
    from: f32,
    current: f32,
    target: f32,
    start_ms: f64,
    duration_ms: f32,
    easing: EasingKind,
    active: bool,
}

impl ScalarTrack {
    pub const fn settled(value: f32, easing: EasingKind) -> Self {
        Self {
            from: value,
            current: value,
            target: value,
            start_ms: 0.0,
            duration_ms: 0.0,
            easing,
            active: false,
        }
    }

    pub fn value(&self) -> f32 {
        self.current
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn snap(&mut self, value: f32) {
        self.from = value;
        self.current = value;
        self.target = value;
        self.duration_ms = 0.0;
        self.active = false;
    }

    pub fn retarget(&mut self, next_target: f32, now_ms: f64, duration_ms: f32) {
        if (next_target - self.target).abs() <= 1e-4 && (self.active || (next_target - self.current).abs() <= 1e-4) {
            if duration_ms <= 0.0 {
                self.snap(next_target);
            }
            return;
        }
        if duration_ms <= 0.0 || !duration_ms.is_finite() {
            self.snap(next_target);
            return;
        }
        // Reverse cleanly from current live position with zero discontinuity.
        self.from = self.current;
        self.target = next_target;
        self.start_ms = now_ms;
        self.duration_ms = duration_ms;
        self.active = true;
    }

    pub fn advance(&mut self, now_ms: f64) -> (f32, bool) {
        if !self.active {
            return (self.current, false);
        }
        if self.duration_ms <= 0.0 {
            self.snap(self.target);
            return (self.current, false);
        }
        let elapsed = (now_ms - self.start_ms).max(0.0);
        let raw_t = (elapsed / self.duration_ms as f64).clamp(0.0, 1.0);
        let eased = ease_progress(raw_t, self.easing) as f32;
        self.current = self.from + (self.target - self.from) * eased;
        if raw_t >= 1.0 {
            self.snap(self.target);
            (self.current, false)
        } else {
            (self.current, true)
        }
    }
}

#[inline]
pub fn lerp_rgba(a: u32, b: u32, t: f32) -> u32 {
    let u = t.clamp(0.0, 1.0);
    let mix = |shift: u32| -> u32 {
        let ca = ((a >> shift) & 0xff) as f32;
        let cb = ((b >> shift) & 0xff) as f32;
        (ca + (cb - ca) * u).round().clamp(0.0, 255.0) as u32
    };
    (mix(24) << 24) | (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorTrack {
    from: u32,
    current: u32,
    target: u32,
    start_ms: f64,
    duration_ms: f32,
    active: bool,
}

impl ColorTrack {
    pub const fn settled(color: u32) -> Self {
        Self {
            from: color,
            current: color,
            target: color,
            start_ms: 0.0,
            duration_ms: 0.0,
            active: false,
        }
    }

    pub fn value(&self) -> u32 {
        self.current
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn snap(&mut self, color: u32) {
        self.from = color;
        self.current = color;
        self.target = color;
        self.duration_ms = 0.0;
        self.active = false;
    }

    pub fn retarget(&mut self, next_target: u32, now_ms: f64, duration_ms: f32) {
        if next_target == self.target && (self.active || next_target == self.current) {
            if duration_ms <= 0.0 {
                self.snap(next_target);
            }
            return;
        }
        if duration_ms <= 0.0 || !duration_ms.is_finite() {
            self.snap(next_target);
            return;
        }
        self.from = self.current;
        self.target = next_target;
        self.start_ms = now_ms;
        self.duration_ms = duration_ms;
        self.active = true;
    }

    pub fn advance(&mut self, now_ms: f64) -> (u32, bool) {
        if !self.active {
            return (self.current, false);
        }
        let elapsed = (now_ms - self.start_ms).max(0.0);
        let raw_t = (elapsed / self.duration_ms as f64).clamp(0.0, 1.0);
        let eased = ease_progress(raw_t, EasingKind::OutCubic) as f32;
        self.current = lerp_rgba(self.from, self.target, eased);
        if raw_t >= 1.0 {
            self.snap(self.target);
            (self.current, false)
        } else {
            (self.current, true)
        }
    }
}

// ---------------------------------------------------------------------------
// Toolbar layout (exact QML + narrow-window non-overlapping fallback)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnlinePlaylistToolbarLayout {
    pub bounds: OnlinePlaylistRect,
    pub filter_button: OnlinePlaylistRect,
    pub mode_tabs: OnlinePlaylistRect,
    pub share_button: OnlinePlaylistRect,
    pub platform_tabs: OnlinePlaylistRect,
    pub platform_tabs_visible_width: f32,
    pub wrapped: bool,
    pub has_overlap: bool,
}

/// Exact single-row QML coordinates (`PlaylistPage.qml:67-176`) without wrapping,
/// useful for verifying exact subpixel parity and detecting when `< 693px` overlaps.
pub fn compute_exact_qml_toolbar(page_width: f32, toolbar_y: f32) -> OnlinePlaylistToolbarLayout {
    let pw = finite_non_negative(page_width);
    let tw = (pw - TOOLBAR_WIDTH_INSET).max(0.0);
    let bounds = OnlinePlaylistRect::new(TOOLBAR_X, toolbar_y, tw, TOOLBAR_HEIGHT);
    let filter_button = OnlinePlaylistRect::new(0.0, 0.0, FILTER_BTN_SIZE, FILTER_BTN_SIZE);
    let mode_tabs = OnlinePlaylistRect::new(MODE_TABS_X, 0.0, MODE_TABS_WIDTH, MODE_TABS_HEIGHT);
    let platform_x = tw - PLATFORM_TABS_WIDTH;
    let platform_tabs =
        OnlinePlaylistRect::new(platform_x, 0.0, PLATFORM_TABS_WIDTH, PLATFORM_TABS_HEIGHT);
    let share_x = platform_x - SHARE_BTN_WIDTH - SHARE_BTN_GAP_FROM_PLATFORMS;
    let share_button = OnlinePlaylistRect::new(share_x, 0.0, SHARE_BTN_WIDTH, SHARE_BTN_HEIGHT);
    let has_overlap = mode_tabs.overlaps(share_button)
        || share_button.overlaps(platform_tabs)
        || share_button.x < 0.0
        || platform_tabs.x < 0.0;
    OnlinePlaylistToolbarLayout {
        bounds,
        filter_button,
        mode_tabs,
        share_button,
        platform_tabs,
        platform_tabs_visible_width: PLATFORM_TABS_WIDTH.min(tw),
        wrapped: false,
        has_overlap,
    }
}

/// Responsive toolbar matching exact QML coordinates for `page_width >= 693px`,
/// and wrapping the platform capsule to row 2 below `693px` so controls never collide.
pub fn compute_toolbar_layout(page_width: f32, toolbar_y: f32) -> OnlinePlaylistToolbarLayout {
    let pw = finite_non_negative(page_width);
    let tw = (pw - TOOLBAR_WIDTH_INSET).max(0.0);
    if tw >= TOOLBAR_SINGLE_ROW_MIN_WIDTH {
        return compute_exact_qml_toolbar(pw, toolbar_y);
    }
    let bounds = OnlinePlaylistRect::new(
        TOOLBAR_X,
        toolbar_y,
        tw,
        TOOLBAR_HEIGHT + NARROW_TOOLBAR_EXTRA_HEIGHT,
    );
    let filter_button = OnlinePlaylistRect::new(0.0, 0.0, FILTER_BTN_SIZE, FILTER_BTN_SIZE);
    let mode_tabs = OnlinePlaylistRect::new(MODE_TABS_X, 0.0, MODE_TABS_WIDTH, MODE_TABS_HEIGHT);
    let row1_min_share_x = mode_tabs.right() + TOOLBAR_MIN_GAP;
    let share_w = if tw >= row1_min_share_x + SHARE_BTN_WIDTH {
        SHARE_BTN_WIDTH
    } else {
        (tw - row1_min_share_x).max(0.0)
    };
    let share_x = (tw - share_w).max(row1_min_share_x);
    let share_button = OnlinePlaylistRect::new(share_x, 0.0, share_w, SHARE_BTN_HEIGHT);
    let platform_tabs = OnlinePlaylistRect::new(
        0.0,
        PLATFORM_TABS_HEIGHT + NARROW_TOOLBAR_ROW_GAP,
        PLATFORM_TABS_WIDTH,
        PLATFORM_TABS_HEIGHT,
    );
    let has_overlap = mode_tabs.overlaps(share_button) || filter_button.overlaps(mode_tabs);
    OnlinePlaylistToolbarLayout {
        bounds,
        filter_button,
        mode_tabs,
        share_button,
        platform_tabs,
        platform_tabs_visible_width: tw.min(PLATFORM_TABS_WIDTH),
        wrapped: true,
        has_overlap,
    }
}

// ---------------------------------------------------------------------------
// Five-column grid formula (`PlaylistPage.qml:193-198`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnlinePlaylistGridMetrics {
    pub columns: usize,
    pub cell_width: f32,
    pub height_basis: f32,
    pub previous_tile_size: f32,
    pub tile_size: f32,
    pub cell_height: f32,
    pub tile_height: f32,
    pub cover_radius: f32,
    pub bottom_margin: f32,
}

/// Exact QML formula from `PlaylistPage.qml:195-197`:
/// ```text
/// cellWidth        = width / 5
/// heightBasis      = max(120, (height - 96) / 3.5)
/// previousTileSize = min(cellWidth - 32, heightBasis - 48)
/// tileSize         = cellWidth - (cellWidth - previousTileSize) / 3
/// cellHeight       = tileSize + 43 + max(0, heightBasis - previousTileSize - 43) / 3
/// ```
/// Degenerate tiny viewports clamp only the final rendered size to non-negative values.
pub fn compute_grid_metrics(viewport_width: f32, viewport_height: f32) -> OnlinePlaylistGridMetrics {
    let w = finite_non_negative(viewport_width);
    let h = finite_non_negative(viewport_height);
    let cell_width = w / GRID_COLUMNS as f32;
    let usable_h = (h - GRID_BOTTOM_MARGIN).max(0.0);
    let height_basis = (usable_h / GRID_HEIGHT_BASIS_DIVISOR).max(GRID_HEIGHT_BASIS_MIN);
    let previous_tile_size =
        (cell_width - TILE_PREV_WIDTH_INSET).min(height_basis - TILE_PREV_HEIGHT_INSET);
    let raw_tile_size = cell_width - (cell_width - previous_tile_size) / 3.0;
    let tile_size = raw_tile_size.max(0.0);
    let extra_h = (height_basis - previous_tile_size - TILE_TEXT_ALLOWANCE).max(0.0) / 3.0;
    let cell_height = (tile_size + TILE_TEXT_ALLOWANCE + extra_h).max(TILE_TEXT_ALLOWANCE);
    OnlinePlaylistGridMetrics {
        columns: GRID_COLUMNS,
        cell_width,
        height_basis,
        previous_tile_size,
        tile_size,
        cell_height,
        tile_height: tile_size + TILE_TEXT_ALLOWANCE,
        cover_radius: tile_size / TILE_COVER_RADIUS_DIVISOR,
        bottom_margin: GRID_BOTTOM_MARGIN,
    }
}

// ---------------------------------------------------------------------------
// Complete page layout
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnlinePlaylistPageLayout {
    pub page_width: f32,
    pub page_height: f32,
    pub toolbar: OnlinePlaylistToolbarLayout,
    pub status: OnlinePlaylistRect,
    pub grid: OnlinePlaylistRect,
    pub metrics: OnlinePlaylistGridMetrics,
    pub filter_popover: OnlinePlaylistRect,
    pub share_dialog: OnlinePlaylistShareDialogLayout,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnlinePlaylistShareDialogLayout {
    pub card: OnlinePlaylistRect,
    pub content: OnlinePlaylistRect,
    pub close_button: OnlinePlaylistRect,
    pub source_tabs: OnlinePlaylistRect,
    pub source_cell_width: f32,
    pub link_input: OnlinePlaylistRect,
    pub cancel_button: OnlinePlaylistRect,
    pub submit_button: OnlinePlaylistRect,
}

pub fn compute_filter_popover_rect(page_width: f32, page_height: f32, y: f32) -> OnlinePlaylistRect {
    let pw = finite_non_negative(page_width);
    let ph = finite_non_negative(page_height);
    let w = (pw - FILTER_POPOVER_WIDTH_INSET)
        .max(0.0)
        .min(FILTER_POPOVER_MAX_WIDTH);
    let max_h = (ph - y - FILTER_POPOVER_BOTTOM_SAFE_MARGIN).max(0.0);
    let h = if ph >= FILTER_POPOVER_Y_OPEN + FILTER_POPOVER_HEIGHT + FILTER_POPOVER_BOTTOM_SAFE_MARGIN {
        FILTER_POPOVER_HEIGHT
    } else {
        FILTER_POPOVER_HEIGHT.min(max_h)
    };
    OnlinePlaylistRect::new(FILTER_POPOVER_X, y, w, h)
}

pub fn compute_share_dialog_layout(
    page_width: f32,
    page_height: f32,
) -> OnlinePlaylistShareDialogLayout {
    let pw = finite_non_negative(page_width);
    let ph = finite_non_negative(page_height);
    let card_w = (pw - SHARE_DIALOG_MARGIN_X)
        .max(0.0)
        .min(SHARE_DIALOG_MAX_WIDTH);
    let max_h = (ph - SHARE_DIALOG_MARGIN_Y * 2.0).max(0.0);
    let card_h = if ph >= SHARE_DIALOG_HEIGHT + SHARE_DIALOG_MARGIN_Y * 2.0 {
        SHARE_DIALOG_HEIGHT
    } else {
        SHARE_DIALOG_HEIGHT.min(max_h)
    };
    let card_x = ((pw - card_w) * 0.5).max(0.0);
    let card_y = ((ph - card_h) * 0.5).max(0.0);
    let pad = SHARE_DIALOG_PADDING.min(card_w * 0.5).min(card_h * 0.5);
    let content_w = (card_w - pad * 2.0).max(0.0);
    let content_h = (card_h - pad * 2.0).max(0.0);
    let source_cell_width = ((content_w - SHARE_SOURCES_OUTER_PADDING * 2.0).max(0.0)) / PLATFORM_TABS_COUNT as f32;
    let submit_x = (content_w - SHARE_BUTTON_MIN_WIDTH).max(0.0);
    let cancel_x = (submit_x - SHARE_BUTTONS_SPACING - SHARE_BUTTON_MIN_WIDTH).max(0.0);
    let btn_y = (content_h - SHARE_BUTTON_HEIGHT).max(0.0);

    OnlinePlaylistShareDialogLayout {
        card: OnlinePlaylistRect::new(card_x, card_y, card_w, card_h),
        content: OnlinePlaylistRect::new(pad, pad, content_w, content_h),
        close_button: OnlinePlaylistRect::new(
            (content_w - SHARE_CLOSE_DIAMETER).max(0.0),
            0.0,
            SHARE_CLOSE_DIAMETER,
            SHARE_CLOSE_DIAMETER,
        ),
        source_tabs: OnlinePlaylistRect::new(0.0, SHARE_SOURCES_Y, content_w, SHARE_SOURCES_HEIGHT),
        source_cell_width,
        link_input: OnlinePlaylistRect::new(0.0, SHARE_LINK_Y, content_w, SHARE_LINK_HEIGHT),
        cancel_button: OnlinePlaylistRect::new(
            cancel_x,
            btn_y,
            SHARE_BUTTON_MIN_WIDTH,
            SHARE_BUTTON_HEIGHT,
        ),
        submit_button: OnlinePlaylistRect::new(
            submit_x,
            btn_y,
            SHARE_BUTTON_MIN_WIDTH,
            SHARE_BUTTON_HEIGHT,
        ),
    }
}

pub fn compute_page_layout(
    page_width: f32,
    page_height: f32,
    toolbar_y: f32,
    filter_popover_y: f32,
) -> OnlinePlaylistPageLayout {
    let pw = finite_non_negative(page_width);
    let ph = finite_non_negative(page_height);
    let toolbar = compute_toolbar_layout(pw, toolbar_y);
    let extra_y = if toolbar.wrapped {
        NARROW_TOOLBAR_EXTRA_HEIGHT
    } else {
        0.0
    };
    let status = OnlinePlaylistRect::new(
        STATUS_X,
        STATUS_Y + extra_y,
        (pw - STATUS_WIDTH_INSET).max(0.0),
        STATUS_HEIGHT,
    );
    let grid_y = GRID_Y + extra_y;
    let grid = OnlinePlaylistRect::new(
        GRID_X,
        grid_y,
        (pw - GRID_WIDTH_INSET).max(0.0),
        (ph - grid_y).max(0.0),
    );
    let metrics = compute_grid_metrics(grid.width, grid.height);
    let popover_y = filter_popover_y + extra_y;
    let filter_popover = compute_filter_popover_rect(pw, ph, popover_y);
    let share_dialog = compute_share_dialog_layout(pw, ph);

    OnlinePlaylistPageLayout {
        page_width: pw,
        page_height: ph,
        toolbar,
        status,
        grid,
        metrics,
        filter_popover,
        share_dialog,
    }
}

// ---------------------------------------------------------------------------
// Virtual grid indexing, rects, and morph coordinates
// ---------------------------------------------------------------------------

#[inline]
pub fn grid_row_count(item_count: usize, columns: usize) -> usize {
    if item_count == 0 || columns == 0 {
        0
    } else {
        item_count.div_ceil(columns)
    }
}

#[inline]
pub fn items_content_height(item_count: usize, columns: usize, cell_height: f32) -> f32 {
    grid_row_count(item_count, columns) as f32 * finite_non_negative(cell_height)
}

#[inline]
pub fn total_scroll_height(item_count: usize, columns: usize, cell_height: f32) -> f32 {
    let items_h = items_content_height(item_count, columns, cell_height);
    if item_count == 0 {
        0.0
    } else {
        items_h + GRID_BOTTOM_MARGIN
    }
}

#[inline]
pub fn max_scroll_offset(viewport_height: f32, content_height: f32) -> f32 {
    (finite_non_negative(content_height) - finite_non_negative(viewport_height)).max(0.0)
}

#[inline]
pub fn clamp_scroll_offset(scroll_y: f32, viewport_height: f32, content_height: f32) -> f32 {
    let max_y = max_scroll_offset(viewport_height, content_height);
    if scroll_y.is_finite() {
        scroll_y.clamp(0.0, max_y)
    } else {
        0.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisibleGridWindow {
    pub visible_rows: Range<usize>,
    pub prefetch_rows: Range<usize>,
}

pub fn compute_visible_window(
    scroll_y: f32,
    grid_height: f32,
    cell_height: f32,
    item_count: usize,
    columns: usize,
) -> VisibleGridWindow {
    let rows = grid_row_count(item_count, columns);
    if rows == 0 || cell_height <= 0.0 || !cell_height.is_finite() {
        return VisibleGridWindow {
            visible_rows: 0..0,
            prefetch_rows: 0..0,
        };
    }
    let sy = finite_non_negative(scroll_y);
    let vh = finite_non_negative(grid_height);
    let vis_start = (sy / cell_height).floor().max(0.0) as usize;
    let vis_end = (((sy + vh) / cell_height).ceil().max(0.0) as usize).min(rows);
    let pre_start = ((sy - GRID_CACHE_BUFFER_PX) / cell_height)
        .floor()
        .max(0.0) as usize;
    let pre_end = (((sy + vh + GRID_CACHE_BUFFER_PX) / cell_height)
        .ceil()
        .max(0.0) as usize)
        .min(rows);
    VisibleGridWindow {
        visible_rows: vis_start.min(rows)..vis_end.max(vis_start.min(rows)),
        prefetch_rows: pre_start.min(rows)..pre_end.max(pre_start.min(rows)),
    }
}

pub fn row_item_range(row: usize, item_count: usize, columns: usize) -> Range<usize> {
    if columns == 0 || item_count == 0 {
        return 0..0;
    }
    let start = row.saturating_mul(columns).min(item_count);
    let end = start.saturating_add(columns).min(item_count);
    start..end
}

/// Cell bounds relative to the grid content origin.
pub fn cell_rect(metrics: &OnlinePlaylistGridMetrics, index: usize, item_count: usize) -> Option<OnlinePlaylistRect> {
    if index >= item_count || metrics.columns == 0 {
        return None;
    }
    let row = index / metrics.columns;
    let col = index % metrics.columns;
    Some(OnlinePlaylistRect::new(
        col as f32 * metrics.cell_width,
        row as f32 * metrics.cell_height,
        metrics.cell_width,
        metrics.cell_height,
    ))
}

/// Exact page-coordinate `(frame_rect, artwork_rect)` for `collectionTransitionRequested`
/// (`PlaylistPage.qml:214-216`: `card.mapToItem(page,0,0)` / `card.artworkItem.mapToItem(page,0,0)`).
pub fn tile_rects_in_page(
    layout: &OnlinePlaylistPageLayout,
    scroll_y: f32,
    index: usize,
    item_count: usize,
) -> Option<(OnlinePlaylistRect, OnlinePlaylistRect)> {
    let cell = cell_rect(&layout.metrics, index, item_count)?;
    let sy = if scroll_y.is_finite() { scroll_y } else { 0.0 };
    let tile_x = layout.grid.x + cell.x + (cell.width - layout.metrics.tile_size) * 0.5;
    let tile_y = layout.grid.y + cell.y - sy;
    let frame_rect = OnlinePlaylistRect::new(
        tile_x,
        tile_y,
        layout.metrics.tile_size,
        layout.metrics.tile_height,
    );
    let artwork_rect = OnlinePlaylistRect::new(
        tile_x,
        tile_y,
        layout.metrics.tile_size,
        layout.metrics.tile_size,
    );
    Some((frame_rect, artwork_rect))
}

// ---------------------------------------------------------------------------
// Filter chip Flow packing (`PlaylistPage.qml:362-368`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowChipPlacement {
    pub index: usize,
    pub rect: OnlinePlaylistRect,
}

pub fn compute_chip_flow_layout(container_width: f32, chip_widths: &[f32]) -> (Vec<FlowChipPlacement>, f32) {
    let max_w = finite_non_negative(container_width);
    let mut placements = Vec::with_capacity(chip_widths.len());
    let mut x = 0.0_f32;
    let mut y = 0.0_f32;
    for (idx, raw_w) in chip_widths.iter().enumerate() {
        let w = finite_non_negative(*raw_w);
        if x > 0.0 && x + w > max_w {
            x = 0.0;
            y += FILTER_CHIP_HEIGHT + FILTER_CHIP_SPACING;
        }
        placements.push(FlowChipPlacement {
            index: idx,
            rect: OnlinePlaylistRect::new(x, y, w, FILTER_CHIP_HEIGHT),
        });
        x += w + FILTER_CHIP_SPACING;
    }
    let total_height = if chip_widths.is_empty() {
        0.0
    } else {
        y + FILTER_CHIP_HEIGHT
    };
    (placements, total_height)
}

#[inline]
pub fn estimate_chip_width(label: &str) -> f32 {
    let mut text_w = 0.0_f32;
    for ch in label.chars() {
        if ch.is_ascii() {
            text_w += 7.0;
        } else {
            text_w += FILTER_CHIP_FONT_SIZE;
        }
    }
    (text_w + FILTER_CHIP_PAD_X * 2.0).max(FILTER_CHIP_PAD_X * 2.0 + 12.0)
}
