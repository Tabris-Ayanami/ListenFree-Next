//! Pure geometry, animation easing, palette, localization, reflection, and
//! Y-axis perspective math for ListenFree's original Cover Flow album view
//! (`appearance.albumLayout = "Flow"`).
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/LibraryPage.qml` (lines 1-68, 95-130, 132-151,
//!   170-188, 215-449, 489-495)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 57, 59-62,
//!   76, 80-86, 100)
//! - `music_player_desktop/components/CoverArt.qml` (lines 60, 65, 69-75)
//! - `music_player_desktop/components/GlassSurface.qml` (lines 10-14, 23-29, 86-96)
//! - `music_player_desktop/AppShell.qml` (lines 130-145, 251-259, 1410-1488)
//! - `music_player_desktop/pages/SettingsPage.qml` (line 848)
//! - `music_player_desktop/translations/en_US.json`
//!
//! Zero GPUI or external crate dependencies so this module compiles and tests
//! standalone under `rustc --edition=2024 --test -D warnings`.

// ---------------------------------------------------------------------------
// Windowing & selection constants (`LibraryPage.qml:26, 51-52, 265, 297, 403`)
// ---------------------------------------------------------------------------

/// Default initial album index (`LibraryPage.qml:26, 31`).
pub const DEFAULT_SELECTED_INDEX: usize = 1;
/// Bounded delegate window radius (`LibraryPage.qml:51-52`, max `±4` = 9 items).
pub const DELEGATE_WINDOW_RADIUS: usize = 4;
/// Radius within which the card visual `Loader` is active (`LibraryPage.qml:297`).
pub const LOADER_ACTIVE_RADIUS: usize = 3;
/// Radius within which reflection images request a cover source (`LibraryPage.qml:403`).
pub const REFLECTION_SOURCE_RADIUS: usize = 3;
/// Radius within which cards are visible at steady state and interactive (`LibraryPage.qml:252-254, 265`).
pub const INTERACTIVE_RADIUS: usize = 2;

// ---------------------------------------------------------------------------
// Page header & empty search (`LibraryPage.qml:170-188, 489-495`, `AppTheme.qml:76`)
// ---------------------------------------------------------------------------

pub const HEADER_TITLE_X: f32 = 38.0;
pub const HEADER_TITLE_Y: f32 = 18.0;
pub const HEADER_TITLE_FONT_SIZE: f32 = 24.0;
pub const HEADER_COUNT_GAP: f32 = 10.0;
pub const HEADER_COUNT_OFFSET_Y: f32 = 9.0;
pub const HEADER_COUNT_FONT_SIZE: f32 = 12.0;
pub const EMPTY_SEARCH_FONT_SIZE: f32 = 16.0;
pub const FONT_FAMILY_WINDOWS: &str = "Microsoft YaHei UI";

// ---------------------------------------------------------------------------
// Cover Flow container & card geometry (`LibraryPage.qml:117-124, 219-270, 310-357`)
// ---------------------------------------------------------------------------

/// Top offset of `#albumFlow` within `LibraryPage` (`LibraryPage.qml:219`).
pub const FLOW_TOP_Y: f32 = 82.0;
/// `layoutScale = Math.max(0.85, Math.min(1.0, width / 833, (height - 134) / 365))` (`LibraryPage.qml:223`).
pub const LAYOUT_SCALE_MIN: f32 = 0.85;
pub const LAYOUT_SCALE_MAX: f32 = 1.0;
pub const LAYOUT_SCALE_REF_WIDTH: f32 = 833.0;
pub const LAYOUT_SCALE_HEIGHT_INSET: f32 = 134.0;
/// Base card dimensions (`LibraryPage.qml:259-260`).
pub const CARD_BASE_WIDTH: f32 = 290.0;
pub const CARD_BASE_HEIGHT: f32 = 365.0;
/// `cardTop = Math.max(24, (height - 96 - 365 * layoutScale) / 2 + 16)` (`LibraryPage.qml:224`).
pub const CARD_TOP_MIN: f32 = 24.0;
pub const CARD_TOP_BOTTOM_INSET: f32 = 96.0;
pub const CARD_TOP_SHIFT_Y: f32 = 16.0;

/// Horizontal offset magnitudes before `layoutScale` (`LibraryPage.qml:121-122`).
pub const OFFSET_STEP_1: f32 = 182.0;
pub const OFFSET_STEP_2: f32 = 328.0;
pub const OFFSET_STEP_3: f32 = 450.0;
pub const OFFSET_STEP_EXTRA: f32 = 110.0;
/// Vertical drop per distance step before `layoutScale` (`LibraryPage.qml:270`).
pub const VERTICAL_STEP_Y: f32 = 16.0;
/// Base z-order (`z = 30 - distance`, `LibraryPage.qml:258`).
pub const Z_BASE: i32 = 30;
/// Y-axis rotation angle magnitude in degrees (`LibraryPage.qml:267`: left `+28`, center `0`, right `-28`).
pub const CARD_ROTATION_DEG: f32 = 28.0;

/// Unscaled card and artwork corner radii (`LibraryPage.qml:312, 327`).
pub const CARD_CORNER_RADIUS: f32 = 24.0;
pub const COVER_CORNER_RADIUS: f32 = 18.0;
/// Cover margins scaled by `layoutScale` (`LibraryPage.qml:323, 325`).
pub const COVER_BOTTOM_MARGIN: f32 = 8.0;
pub const COVER_SIDE_MARGIN_TOTAL: f32 = 16.0;
/// Text layout (`LibraryPage.qml:334-354`).
pub const TITLE_TOP_MARGIN: f32 = 12.0;
pub const TITLE_SIDE_MARGIN_TOTAL: f32 = 24.0;
pub const TITLE_FONT_SIZE: f32 = 22.0;
pub const ARTIST_TOP_MARGIN: f32 = 45.0;
pub const ARTIST_FONT_SIZE: f32 = 13.0;
pub const CARD_TEXT_SCALE_MAX: f32 = 1.25;

/// `CoverArt.qml:74-75` placeholder backing and glyph.
pub const COVER_PLACEHOLDER_BG_RGB: u32 = 0x85_97_A5;
pub const COVER_PLACEHOLDER_GLYPH_RGBA: u32 = 0xFF_FF_FF_E0;
pub const COVER_PLACEHOLDER_MAX_GLYPH: f32 = 30.0;

/// `AppTheme.qml:32-33`, `LibraryPage.qml:44` (`Large` artwork tier).
pub const ARTWORK_LARGE_BASE_PX: f32 = 640.0;
pub const ARTWORK_MAX_DECODE_PX: f32 = 2400.0;

/// `GlassSurface.qml:14, 90, 93-95` non-frosted glass card chrome.
pub const GLASS_SHADOW_OFFSET_Y: f32 = 7.0;
pub const GLASS_EDGE_ALPHA_SCALE: f32 = 0.55;
pub const GLASS_GRADIENT_MID_STOP: f32 = 0.52;
pub const GLASS_LIGHTER_FACTOR: f32 = 1.08;
pub const GLASS_DARKER_FACTOR: f32 = 1.06;

/// Default transition tint fallback when an album supplies no color (`LibraryPage.qml:367`).
pub const DEFAULT_COLLECTION_TINT_RGB: u32 = 0xEF_B5_2C;

// ---------------------------------------------------------------------------
// Reflection constants (`LibraryPage.qml:380-448`)
// ---------------------------------------------------------------------------

/// `reflectionClip.y = cardTop + 362 * layoutScale` (`LibraryPage.qml:382`).
pub const REFLECTION_TOP_OFFSET: f32 = 362.0;
/// `reflectionClip.opacity = 0.18` (`LibraryPage.qml:386`).
pub const REFLECTION_LAYER_OPACITY: f32 = 0.18;
/// `reflectionImage.width = 274 * layoutScale` (`LibraryPage.qml:396`).
pub const REFLECTION_BASE_SIZE: f32 = 274.0;
/// Three-stop vertical reflection fade mask midpoint (`LibraryPage.qml:444`).
pub const REFLECTION_GRADIENT_MID_STOP: f32 = 0.48;

// ---------------------------------------------------------------------------
// Animation constants (`LibraryPage.qml:267-308, 414-435`, `AppTheme.qml:80-86`)
// ---------------------------------------------------------------------------

pub const MOTION_DURATION_MS: f32 = 240.0;
pub const MOTION_BEZIER: [f64; 4] = [0.77, 0.0, 0.175, 1.0];
pub const OPACITY_DURATION_MS: f32 = 150.0;
pub const ANGLE_DURATION_MS: f32 = 240.0;
pub const HOVER_SCALE: f32 = 1.016;
pub const HOVER_DURATION_MS: f32 = 120.0;
pub const HOVER_BEZIER: [f64; 4] = [0.23, 1.0, 0.32, 1.0];
pub const BRIGHT_MOTION_SCALE: f32 = 0.72;

/// Configurable pinhole camera focal distance in logical pixels for the
/// true Y-axis 3D perspective quad projection contract consumed by Dot's GPU
/// backend. This is NOT claimed as an extracted QML literal; hosts may override
/// it via `FlowConfig::perspective_distance_px`.
pub const DEFAULT_PERSPECTIVE_DISTANCE_PX: f32 = 1024.0;

// ---------------------------------------------------------------------------
// Geometry primitives
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointF32 {
    pub x: f32,
    pub y: f32,
}

impl PointF32 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SizeF32 {
    pub width: f32,
    pub height: f32,
}

impl SizeF32 {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RectF32 {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl RectF32 {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn center(self) -> PointF32 {
        PointF32::new(self.x + self.width * 0.5, self.y + self.height * 0.5)
    }

    pub fn offset_y(self, dy: f32) -> Self {
        Self {
            y: self.y + dy,
            ..self
        }
    }

    /// Returns `true` when `point` lies inside or on the boundary of a finite,
    /// positive-area rectangle.
    pub fn contains_point(self, point: PointF32) -> bool {
        if !self.x.is_finite()
            || !self.y.is_finite()
            || !self.width.is_finite()
            || !self.height.is_finite()
            || !point.x.is_finite()
            || !point.y.is_finite()
            || self.width <= 0.0
            || self.height <= 0.0
        {
            return false;
        }
        let px = point.x as f64;
        let py = point.y as f64;
        let left = self.x as f64;
        let top = self.y as f64;
        let right = left + self.width as f64;
        let bottom = top + self.height as f64;
        px >= left && px <= right && py >= top && py <= bottom
    }
}

/// Perspective-projected four corners of a card or inner artwork quad on a
/// Y-axis-rotated plane (`top_left`, `top_right`, `bottom_right`, `bottom_left`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlowQuad {
    pub top_left: PointF32,
    pub top_right: PointF32,
    pub bottom_right: PointF32,
    pub bottom_left: PointF32,
}

impl FlowQuad {
    pub fn left_edge_height(self) -> f32 {
        (self.bottom_left.y - self.top_left.y).abs()
    }

    pub fn right_edge_height(self) -> f32 {
        (self.bottom_right.y - self.top_right.y).abs()
    }

    pub fn is_finite(self) -> bool {
        [
            self.top_left.x,
            self.top_left.y,
            self.top_right.x,
            self.top_right.y,
            self.bottom_right.x,
            self.bottom_right.y,
            self.bottom_left.x,
            self.bottom_left.y,
        ]
        .into_iter()
        .all(f32::is_finite)
    }

    /// Translates all four corners vertically by `dy`.
    pub fn offset_y(self, dy: f32) -> Self {
        Self {
            top_left: PointF32::new(self.top_left.x, self.top_left.y + dy),
            top_right: PointF32::new(self.top_right.x, self.top_right.y + dy),
            bottom_right: PointF32::new(self.bottom_right.x, self.bottom_right.y + dy),
            bottom_left: PointF32::new(self.bottom_left.x, self.bottom_left.y + dy),
        }
    }

    /// Axis-aligned bounding rectangle enclosing all four projected corners.
    ///
    /// For Y-axis rotation this matches `mapped_diagonal_rect().x/width` exactly
    /// while enclosing both the receding and closer vertical edges symmetrically
    /// for both positive (`+28°`) and negative (`-28°`) angles.
    pub fn bounding_rect(self) -> RectF32 {
        if !self.is_finite() {
            return RectF32::default();
        }
        let min_x = self
            .top_left
            .x
            .min(self.top_right.x)
            .min(self.bottom_right.x)
            .min(self.bottom_left.x);
        let max_x = self
            .top_left
            .x
            .max(self.top_right.x)
            .max(self.bottom_right.x)
            .max(self.bottom_left.x);
        let min_y = self
            .top_left
            .y
            .min(self.top_right.y)
            .min(self.bottom_right.y)
            .min(self.bottom_left.y);
        let max_y = self
            .top_left
            .y
            .max(self.top_right.y)
            .max(self.bottom_right.y)
            .max(self.bottom_left.y);
        RectF32::new(min_x, min_y, max_x - min_x, max_y - min_y)
    }

    /// Two-corner diagonal rectangle matching literal QML `mappedRect(item)`
    /// (`LibraryPage.qml:132-137`, mapping only `topLeft` and `bottomRight`).
    /// Note: when `angle_deg != 0`, the closer off-diagonal corner (`top_right`
    /// for negative angle, `bottom_left` for positive angle) extends outside this rect.
    pub fn mapped_diagonal_rect(self) -> RectF32 {
        if !self.is_finite() {
            return RectF32::default();
        }
        let min_x = self.top_left.x.min(self.bottom_right.x);
        let max_x = self.top_left.x.max(self.bottom_right.x);
        let min_y = self.top_left.y.min(self.bottom_right.y);
        let max_y = self.top_left.y.max(self.bottom_right.y);
        RectF32::new(min_x, min_y, max_x - min_x, max_y - min_y)
    }

    /// Winding-independent point-in-convex-quad test computed in `f64` precision.
    ///
    /// Rejects non-finite inputs and degenerate zero-area/collapsed quads. Uses a
    /// perpendicular tolerance scaled by edge length (`1e-4 px`) so `f32`-rounded
    /// points lying on slanted projected edges are classified consistently inside.
    pub fn contains_point(self, point: PointF32) -> bool {
        if !self.is_finite() || !point.x.is_finite() || !point.y.is_finite() {
            return false;
        }
        let verts = [
            (self.top_left.x as f64, self.top_left.y as f64),
            (self.top_right.x as f64, self.top_right.y as f64),
            (self.bottom_right.x as f64, self.bottom_right.y as f64),
            (self.bottom_left.x as f64, self.bottom_left.y as f64),
        ];
        let mut twice_area = 0.0_f64;
        for i in 0..4 {
            let (x0, y0) = verts[i];
            let (x1, y1) = verts[(i + 1) % 4];
            twice_area += x0 * y1 - x1 * y0;
        }
        if twice_area.abs() <= 1e-3 {
            return false;
        }

        let px = point.x as f64;
        let py = point.y as f64;
        let mut has_pos = false;
        let mut has_neg = false;
        for i in 0..4 {
            let (x0, y0) = verts[i];
            let (x1, y1) = verts[(i + 1) % 4];
            let ex = x1 - x0;
            let ey = y1 - y0;
            let edge_len = ex.hypot(ey);
            if edge_len <= 1e-6 {
                return false;
            }
            let cross = ex * (py - y0) - ey * (px - x0);
            let tol = 1e-4 * edge_len;
            if cross > tol {
                has_pos = true;
            } else if cross < -tol {
                has_neg = true;
            }
            if has_pos && has_neg {
                return false;
            }
        }
        true
    }
}

// ---------------------------------------------------------------------------
// Locale strings (`LibraryPage.qml:112, 115, 493`, `translations/en_US.json`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlowLocale {
    #[default]
    ZhCn,
    EnUs,
}

impl FlowLocale {
    pub fn from_tag(tag: &str) -> Self {
        if tag.trim().to_ascii_lowercase().starts_with("en") {
            Self::EnUs
        } else {
            Self::ZhCn
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlowStrings {
    pub albums_title: &'static str,
    pub albums_count_suffix: &'static str,
    pub empty_search_prefix: &'static str,
    pub empty_search_suffix: &'static str,
}

impl FlowStrings {
    pub const fn for_locale(locale: FlowLocale) -> Self {
        match locale {
            FlowLocale::ZhCn => Self {
                albums_title: "专辑",
                albums_count_suffix: " 张专辑",
                empty_search_prefix: "没有找到“",
                empty_search_suffix: "”",
            },
            FlowLocale::EnUs => Self {
                albums_title: "Albums",
                albums_count_suffix: " albums",
                empty_search_prefix: "No results for “",
                empty_search_suffix: "”",
            },
        }
    }

    pub fn format_album_count(self, count: usize) -> String {
        format!("{count}{}", self.albums_count_suffix)
    }

    pub fn format_empty_search(self, filter_text: &str) -> String {
        format!(
            "{}{}{}",
            self.empty_search_prefix, filter_text, self.empty_search_suffix
        )
    }
}

// ---------------------------------------------------------------------------
// Palette tokens (GPUI byte order: `rgba` is `0xRR_GG_BB_AA`)
// ---------------------------------------------------------------------------

/// Literal colors extracted from `LibraryPage.qml`, `AppTheme.qml`,
/// `GlassSurface.qml`, and `CoverArt.qml`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlowPalette {
    pub header_title_rgb: u32,
    pub header_count_rgb: u32,
    pub empty_search_rgb: u32,
    pub card_active_tint_rgba: u32,
    pub card_inactive_tint_rgba: u32,
    pub card_active_edge_rgba: u32,
    pub card_inactive_edge_rgba: u32,
    pub card_shadow_base_rgba: u32,
    pub card_active_shadow_opacity_milli: u16,
    pub card_inactive_shadow_opacity_milli: u16,
    pub card_title_rgb: u32,
    pub card_artist_active_rgb: u32,
    pub card_artist_inactive_rgb: u32,
    pub placeholder_bg_rgb: u32,
    pub placeholder_glyph_rgba: u32,
    pub reflection_stop_0_rgba: u32,
    pub reflection_stop_mid_rgba: u32,
    pub reflection_stop_1_rgba: u32,
}

impl FlowPalette {
    pub const fn for_theme(dark_mode: bool, canvas_dark: bool) -> Self {
        let (header_title_rgb, header_count_rgb) = if canvas_dark {
            (0xF9_FB_FF, 0xD4_DC_E5) // AppTheme.qml:61-62
        } else {
            (0x20_26_2B, 0x4E_58_64) // AppTheme.qml:61-62
        };
        let (
            empty_search_rgb,
            card_active_tint_rgba,
            card_inactive_tint_rgba,
            card_shadow_base_rgba,
            reflection_stop_0_rgba,
            reflection_stop_mid_rgba,
            reflection_stop_1_rgba,
        ) = if dark_mode {
            (
                0xBD_C6_CD,    // AppTheme.qml:100
                0x47_53_5D_B1, // AppTheme.qml:57 (#b147535d)
                0x31_3A_42_8C, // LibraryPage.qml:313 (#8c313a42)
                0x00_00_00_52, // GlassSurface.qml:26 (#52000000)
                0x15_1B_21_16, // LibraryPage.qml:443 (#16151b21)
                0x15_1B_21_B8, // LibraryPage.qml:444 (#b8151b21)
                0x15_1B_21_FF, // LibraryPage.qml:445 (#ff151b21)
            )
        } else {
            (
                0x68_74_7C,    // AppTheme.qml:100
                0x77_7F_84_8A, // AppTheme.qml:57 (#8a777f84)
                0x7F_87_8C_64, // LibraryPage.qml:313 (#647f878c)
                0x00_00_00_26, // GlassSurface.qml:26 (#26000000)
                0xD7_D9_DB_16, // LibraryPage.qml:443 (#16d7d9db)
                0xD7_D9_DB_B8, // LibraryPage.qml:444 (#b8d7d9db)
                0xD8_DA_DC_FF, // LibraryPage.qml:445 (#ffd8dadc)
            )
        };

        Self {
            header_title_rgb,
            header_count_rgb,
            empty_search_rgb,
            card_active_tint_rgba,
            card_inactive_tint_rgba,
            card_active_edge_rgba: 0xFF_FF_FF_D9, // LibraryPage.qml:314 (#d9ffffff)
            card_inactive_edge_rgba: 0xFF_FF_FF_AA, // LibraryPage.qml:314 (#aaffffff)
            card_shadow_base_rgba,
            card_active_shadow_opacity_milli: 220, // LibraryPage.qml:315 (.22)
            card_inactive_shadow_opacity_milli: 130, // LibraryPage.qml:315 (.13)
            card_title_rgb: 0xF8_F8_F8,            // LibraryPage.qml:338
            card_artist_active_rgb: 0xE4_E7_E9,    // LibraryPage.qml:352
            card_artist_inactive_rgb: 0xC8_CB_D0,  // LibraryPage.qml:352
            placeholder_bg_rgb: COVER_PLACEHOLDER_BG_RGB,
            placeholder_glyph_rgba: COVER_PLACEHOLDER_GLYPH_RGBA,
            reflection_stop_0_rgba,
            reflection_stop_mid_rgba,
            reflection_stop_1_rgba,
        }
    }

    pub fn card_tint_rgba(self, active: bool) -> u32 {
        if active {
            self.card_active_tint_rgba
        } else {
            self.card_inactive_tint_rgba
        }
    }

    /// `Qt.alpha(edgeColor, edgeColor.a * 0.55)` (`GlassSurface.qml:90`).
    pub fn card_edge_rgba(self, active: bool) -> u32 {
        let base = if active {
            self.card_active_edge_rgba
        } else {
            self.card_inactive_edge_rgba
        };
        let a = ((base & 0xFF) as f32 * GLASS_EDGE_ALPHA_SCALE)
            .round()
            .clamp(0.0, 255.0) as u32;
        (base & 0xFF_FF_FF_00) | a
    }

    /// Combined shadow color matching `GlassSurface.qml:26-27` (`color` × `shadowOpacity`).
    pub fn card_shadow_rgba(self, active: bool) -> u32 {
        let opacity = if active {
            self.card_active_shadow_opacity_milli as f32 / 1000.0
        } else {
            self.card_inactive_shadow_opacity_milli as f32 / 1000.0
        };
        let base_a = (self.card_shadow_base_rgba & 0xFF) as f32;
        let combined_a = (base_a * opacity).round().clamp(0.0, 255.0) as u32;
        (self.card_shadow_base_rgba & 0xFF_FF_FF_00) | combined_a
    }

    pub const fn reflection_stops(self) -> [(f32, u32); 3] {
        [
            (0.0, self.reflection_stop_0_rgba),
            (REFLECTION_GRADIENT_MID_STOP, self.reflection_stop_mid_rgba),
            (1.0, self.reflection_stop_1_rgba),
        ]
    }
}

/// Scales an `0xRR_GG_BB_AA` color's HSL lightness by `factor` (matching `Qt.lighter` /
/// `Qt.darker` in `GlassSurface.qml:93-95`).
pub fn scale_rgba_lightness(rgba: u32, factor: f32) -> u32 {
    if !factor.is_finite() || factor <= 0.0 {
        return rgba;
    }
    let r = ((rgba >> 24) & 0xFF) as f32 / 255.0;
    let g = ((rgba >> 16) & 0xFF) as f32 / 255.0;
    let b = ((rgba >> 8) & 0xFF) as f32 / 255.0;
    let a = rgba & 0xFF;

    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let delta = max - min;

    let (h, s) = if delta <= 1e-6 {
        (0.0, 0.0)
    } else {
        let s = if l > 0.5 {
            delta / (2.0 - max - min)
        } else {
            delta / (max + min)
        };
        let mut h = if (max - r).abs() <= 1e-6 {
            (g - b) / delta + if g < b { 6.0 } else { 0.0 }
        } else if (max - g).abs() <= 1e-6 {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        h /= 6.0;
        (h, s)
    };

    let l2 = (l * factor).clamp(0.0, 1.0);
    let (r2, g2, b2) = if s <= 1e-6 {
        (l2, l2, l2)
    } else {
        let q = if l2 < 0.5 {
            l2 * (1.0 + s)
        } else {
            l2 + s - l2 * s
        };
        let p = 2.0 * l2 - q;
        (
            hue_to_rgb(p, q, h + 1.0 / 3.0),
            hue_to_rgb(p, q, h),
            hue_to_rgb(p, q, h - 1.0 / 3.0),
        )
    };

    let ri = (r2 * 255.0).round().clamp(0.0, 255.0) as u32;
    let gi = (g2 * 255.0).round().clamp(0.0, 255.0) as u32;
    let bi = (b2 * 255.0).round().clamp(0.0, 255.0) as u32;
    (ri << 24) | (gi << 16) | (bi << 8) | a
}

fn hue_to_rgb(p: f32, q: f32, mut t: f32) -> f32 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        p + (q - p) * 6.0 * t
    } else if t < 0.5 {
        q
    } else if t < 2.0 / 3.0 {
        p + (q - p) * (2.0 / 3.0 - t) * 6.0
    } else {
        p
    }
}

// ---------------------------------------------------------------------------
// Cover target resolution (strictly local / non-networking)
// ---------------------------------------------------------------------------

/// Decoded artwork target shared identically between a card's primary `CoverArt`
/// and its reflection (`LibraryPage.qml:402-405`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CoverTarget {
    None,
    LibraryAlbum(i64),
    LocalFile(String),
    AssetUri(String),
}

/// Resolves a local/bundled artwork URI without issuing any network fetch.
/// `http://`, `https://`, and `image://` URIs intentionally return `None`.
pub fn resolve_cover_target(
    album_id: i64,
    cover_uri: Option<&str>,
    request_artwork: bool,
) -> CoverTarget {
    if !request_artwork {
        return CoverTarget::None;
    }
    if let Some(raw) = cover_uri.map(str::trim).filter(|s| !s.is_empty()) {
        let lower = raw.to_ascii_lowercase();
        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("image://")
        {
            return CoverTarget::None;
        }
        if raw.starts_with("!db://") || raw.starts_with("!bundled:") {
            return CoverTarget::AssetUri(raw.to_string());
        }
        if let Some(path) = strip_file_uri(raw) {
            return CoverTarget::LocalFile(path);
        }
        return CoverTarget::LocalFile(raw.to_string());
    }
    if album_id > 0 {
        CoverTarget::LibraryAlbum(album_id)
    } else {
        CoverTarget::None
    }
}

fn strip_file_uri(raw: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    if !lower.starts_with("file://") {
        return None;
    }
    let rest = &raw[7..];
    let stripped = if rest.len() >= 3
        && rest.as_bytes()[0] == b'/'
        && rest.as_bytes()[1].is_ascii_alphabetic()
        && rest.as_bytes()[2] == b':'
    {
        &rest[1..]
    } else {
        rest
    };
    Some(stripped.to_string())
}

// ---------------------------------------------------------------------------
// Sanitization & responsive layout metrics (`LibraryPage.qml:219-263, 323-354, 382-398`)
// ---------------------------------------------------------------------------

pub fn finite_non_negative(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

pub fn sanitize_dpr(dpr: f32) -> f32 {
    if dpr.is_finite() && dpr >= 1.0 {
        dpr
    } else {
        1.0
    }
}

pub fn sanitize_perspective_distance(distance_px: f32) -> f32 {
    if distance_px.is_finite() && distance_px >= 1.0 {
        distance_px
    } else {
        DEFAULT_PERSPECTIVE_DISTANCE_PX
    }
}

/// `AppTheme.artworkPixels("Large", dpr)` (`AppTheme.qml:31-34`, `LibraryPage.qml:44`).
pub fn artwork_large_pixels(dpr: f32) -> u32 {
    let scaled = (ARTWORK_LARGE_BASE_PX * sanitize_dpr(dpr)).ceil();
    scaled.min(ARTWORK_MAX_DECODE_PX) as u32
}

/// `1.0 / Screen.devicePixelRatio` (`GlassSurface.qml:88`).
pub fn physical_border_width(dpr: f32) -> f32 {
    1.0 / sanitize_dpr(dpr)
}

/// Precomputed layout metrics derived purely from `(page_width, page_height)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowMetrics {
    pub page_width: f32,
    pub page_height: f32,
    pub flow_y: f32,
    pub flow_width: f32,
    pub flow_height: f32,
    pub layout_scale: f32,
    pub card_width: f32,
    pub card_height: f32,
    pub card_base_x: f32,
    pub card_top: f32,
    pub cover_size: f32,
    pub cover_bottom_margin: f32,
    pub title_top_margin: f32,
    pub title_width: f32,
    pub title_font_size: f32,
    pub artist_top_margin: f32,
    pub artist_font_size: f32,
    pub reflection_clip_y: f32,
    pub reflection_clip_height: f32,
    pub reflection_size: f32,
    pub reflection_base_x: f32,
}

/// Computes exact Cover Flow metrics matching `LibraryPage.qml:219-263, 323-354, 382-398`.
pub fn compute_flow_metrics(page_width: f32, page_height: f32) -> FlowMetrics {
    let page_width = finite_non_negative(page_width);
    let page_height = finite_non_negative(page_height);
    let flow_width = page_width;
    let flow_height = (page_height - FLOW_TOP_Y).max(0.0);

    let width_ratio = flow_width / LAYOUT_SCALE_REF_WIDTH;
    let height_ratio = (flow_height - LAYOUT_SCALE_HEIGHT_INSET) / CARD_BASE_HEIGHT;
    let layout_scale = LAYOUT_SCALE_MAX
        .min(width_ratio)
        .min(height_ratio)
        .max(LAYOUT_SCALE_MIN);

    let card_width = CARD_BASE_WIDTH * layout_scale;
    let card_height = CARD_BASE_HEIGHT * layout_scale;
    let card_base_x = flow_width * 0.5 - card_width * 0.5;
    let card_top = ((flow_height - CARD_TOP_BOTTOM_INSET - CARD_BASE_HEIGHT * layout_scale) * 0.5
        + CARD_TOP_SHIFT_Y)
        .max(CARD_TOP_MIN);

    let cover_size = (card_width - COVER_SIDE_MARGIN_TOTAL * layout_scale).max(0.0);
    let cover_bottom_margin = COVER_BOTTOM_MARGIN * layout_scale;
    let text_scale = layout_scale.min(CARD_TEXT_SCALE_MAX);
    let title_top_margin = TITLE_TOP_MARGIN * layout_scale;
    let title_width = (card_width - TITLE_SIDE_MARGIN_TOTAL).max(0.0);
    let title_font_size = TITLE_FONT_SIZE * text_scale;
    let artist_top_margin = ARTIST_TOP_MARGIN * layout_scale;
    let artist_font_size = ARTIST_FONT_SIZE * text_scale;

    let reflection_clip_y = card_top + REFLECTION_TOP_OFFSET * layout_scale;
    let reflection_clip_height = (flow_height - reflection_clip_y).max(0.0);
    let reflection_size = REFLECTION_BASE_SIZE * layout_scale;
    let reflection_base_x = flow_width * 0.5 - reflection_size * 0.5;

    FlowMetrics {
        page_width,
        page_height,
        flow_y: FLOW_TOP_Y,
        flow_width,
        flow_height,
        layout_scale,
        card_width,
        card_height,
        card_base_x,
        card_top,
        cover_size,
        cover_bottom_margin,
        title_top_margin,
        title_width,
        title_font_size,
        artist_top_margin,
        artist_font_size,
        reflection_clip_y,
        reflection_clip_height,
        reflection_size,
        reflection_base_x,
    }
}

/// Computes the unprojected artwork square inside a scaled card rectangle.
pub fn cover_rect_for_card(card_rect: RectF32, layout_scale: f32) -> RectF32 {
    let scale_factor = if layout_scale > 0.0 && CARD_BASE_WIDTH > 0.0 {
        card_rect.width / (CARD_BASE_WIDTH * layout_scale)
    } else {
        1.0
    };
    let size = ((CARD_BASE_WIDTH - COVER_SIDE_MARGIN_TOTAL) * layout_scale * scale_factor).max(0.0);
    let bottom_margin = COVER_BOTTOM_MARGIN * layout_scale * scale_factor;
    RectF32::new(
        card_rect.x + (card_rect.width - size) * 0.5,
        card_rect.y + card_rect.height - bottom_margin - size,
        size,
        size,
    )
}

/// `LibraryPage.qml:249-251`, `400`.
pub const fn spatial_scale(distance: usize) -> f32 {
    match distance {
        0 => 1.0,
        1 => 0.88,
        2 => 0.76,
        _ => 0.68,
    }
}

/// `LibraryPage.qml:252-254`.
pub const fn spatial_opacity(distance: usize) -> f32 {
    match distance {
        0 => 1.0,
        1 => 0.86,
        2 => 0.50,
        _ => 0.0,
    }
}

/// `LibraryPage.qml:401` (distinct from card opacity: `0.82` and `0.42`).
pub const fn reflection_item_opacity(distance: usize) -> f32 {
    match distance {
        0 => 1.0,
        1 => 0.82,
        2 => 0.42,
        _ => 0.0,
    }
}

/// `LibraryPage.qml:258` (`z: 30 - distance`).
pub fn z_index(distance: usize) -> i32 {
    Z_BASE.saturating_sub(distance.min(i32::MAX as usize) as i32)
}

/// `LibraryPage.qml:267` (`relativeIndex === 0 ? 0 : relativeIndex < 0 ? 28 : -28`).
pub const fn rotation_angle_deg(relative_index: i64) -> f32 {
    if relative_index == 0 {
        0.0
    } else if relative_index < 0 {
        CARD_ROTATION_DEG
    } else {
        -CARD_ROTATION_DEG
    }
}

/// `LibraryPage.qml:117-124`.
pub fn album_offset_x(relative_index: i64, layout_scale: f32) -> f32 {
    let distance = relative_index.unsigned_abs();
    if distance == 0 {
        return 0.0;
    }
    let magnitude = match distance {
        1 => OFFSET_STEP_1,
        2 => OFFSET_STEP_2,
        d => OFFSET_STEP_3 + (d.saturating_sub(3) as f32) * OFFSET_STEP_EXTRA,
    };
    let sign = if relative_index < 0 { -1.0 } else { 1.0 };
    sign * magnitude * layout_scale
}

/// `LibraryPage.qml:270` (`distance * 16 * albumFlow.layoutScale`).
pub fn vertical_offset_y(distance: usize, layout_scale: f32) -> f32 {
    (distance as f32) * VERTICAL_STEP_Y * layout_scale
}

/// Computes `cardRect` centered on its unprojected position with `scale` and translation offsets
/// matching Qt `Scale` (around card center) + `Translate` (`LibraryPage.qml:259-270`).
pub fn scaled_card_rect(
    metrics: &FlowMetrics,
    offset_x: f32,
    offset_y: f32,
    scale: f32,
) -> RectF32 {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        0.0
    };
    let center_x = metrics.card_base_x + metrics.card_width * 0.5 + offset_x;
    let center_y = metrics.card_top + metrics.card_height * 0.5 + offset_y;
    let w = metrics.card_width * s;
    let h = metrics.card_height * s;
    RectF32::new(center_x - w * 0.5, center_y - h * 0.5, w, h)
}

/// Computes reflection rectangle in flow-local coordinates (`LibraryPage.qml:382, 396-426`).
/// Note: QML `reflectionImage` applies horizontal `Translate` and vertical `Scale(-1)` around
/// its center without the card's `distance * 16 * layoutScale` drop.
pub fn reflection_rect(metrics: &FlowMetrics, offset_x: f32, scale: f32) -> RectF32 {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        0.0
    };
    let center_x = metrics.reflection_base_x + metrics.reflection_size * 0.5 + offset_x;
    let center_y = metrics.reflection_clip_y + metrics.reflection_size * 0.5;
    let size = metrics.reflection_size * s;
    RectF32::new(center_x - size * 0.5, center_y - size * 0.5, size, size)
}

// ---------------------------------------------------------------------------
// True 3D Y-axis pinhole perspective projection (no fake 2D skew/shear)
// ---------------------------------------------------------------------------

/// Projects a local point `(lx, ly, 0)` on a plane centered at `plane_center`
/// rotated around the `+Y` axis by `angle_deg` (right-handed screen coordinates:
/// `+X` right, `+Y` down, `+Z` toward viewer).
///
/// With camera at `(0, 0, +d)` looking toward `-Z`:
/// - `x_r = lx * cos(θ)`
/// - `y_r = ly`
/// - `z_r = -lx * sin(θ)`
/// - `p   = d / max(1.0, d - z_r)`
///
/// Verification for Cover Flow's V shape:
/// - Left card (`θ = +28°`): right edge (`lx > 0`) has `z_r < 0` (recedes, smaller height);
///   left edge (`lx < 0`) has `z_r > 0` (closer, larger height).
/// - Right card (`θ = -28°`): mirror symmetric.
/// - Center card (`θ = 0°`): `z_r = 0`, `p = 1.0`, exact axis-aligned rectangle.
fn project_plane_point(
    plane_center: PointF32,
    lx: f32,
    ly: f32,
    angle_deg: f32,
    perspective_distance_px: f32,
) -> PointF32 {
    let d = sanitize_perspective_distance(perspective_distance_px);
    let theta = if angle_deg.is_finite() {
        angle_deg.to_radians()
    } else {
        0.0
    };
    let (sin_t, cos_t) = theta.sin_cos();
    let x_r = lx * cos_t;
    let z_r = -lx * sin_t;
    let denom = (d - z_r).max(1.0);
    let p = d / denom;
    PointF32::new(plane_center.x + x_r * p, plane_center.y + ly * p)
}

/// Computes the true perspective-projected 4 corners of a card centered at `center`.
pub fn project_y_axis_quad(
    center: PointF32,
    size: SizeF32,
    angle_deg: f32,
    perspective_distance_px: f32,
) -> FlowQuad {
    let hw = finite_non_negative(size.width) * 0.5;
    let hh = finite_non_negative(size.height) * 0.5;
    FlowQuad {
        top_left: project_plane_point(center, -hw, -hh, angle_deg, perspective_distance_px),
        top_right: project_plane_point(center, hw, -hh, angle_deg, perspective_distance_px),
        bottom_right: project_plane_point(center, hw, hh, angle_deg, perspective_distance_px),
        bottom_left: project_plane_point(center, -hw, hh, angle_deg, perspective_distance_px),
    }
}

/// Projects any coplanar child rectangle (such as `CoverArt`) onto the exact same
/// Y-axis-rotated plane centered at `plane_center`.
pub fn project_subrect_on_y_axis_plane(
    plane_center: PointF32,
    subrect: RectF32,
    angle_deg: f32,
    perspective_distance_px: f32,
) -> FlowQuad {
    let l = subrect.x - plane_center.x;
    let r = subrect.x + subrect.width - plane_center.x;
    let t = subrect.y - plane_center.y;
    let b = subrect.y + subrect.height - plane_center.y;
    FlowQuad {
        top_left: project_plane_point(plane_center, l, t, angle_deg, perspective_distance_px),
        top_right: project_plane_point(plane_center, r, t, angle_deg, perspective_distance_px),
        bottom_right: project_plane_point(plane_center, r, b, angle_deg, perspective_distance_px),
        bottom_left: project_plane_point(plane_center, l, b, angle_deg, perspective_distance_px),
    }
}

// ---------------------------------------------------------------------------
// Animation easing & duration (`AppTheme.qml:80-86`, `LibraryPage.qml:267-308`)
// ---------------------------------------------------------------------------

/// Computes effective animation duration in milliseconds.
/// Accessibility override: `reduced_motion` forces `0` for all tracks including
/// Y-axis rotation (note: QML line 267 omits `page.reduceMotion` on `angle`,
/// whereas lines 273/280/288/293 honor it; forcing `0` here honors `reduced_motion`
/// uniformly across the entire card).
pub fn effective_duration_ms(
    base_ms: f32,
    motion_enabled: bool,
    bright_style: bool,
    reduced_motion: bool,
) -> f64 {
    if !motion_enabled || reduced_motion || !base_ms.is_finite() || base_ms <= 0.0 {
        return 0.0;
    }
    let scale = if bright_style {
        BRIGHT_MOTION_SCALE
    } else {
        1.0
    };
    (base_ms * scale).round().max(0.0) as f64
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FlowEasing {
    Linear,
    CubicBezier([f64; 4]),
}

impl FlowEasing {
    pub fn eval(self, t: f64) -> f64 {
        if !t.is_finite() {
            return 1.0;
        }
        let t = t.clamp(0.0, 1.0);
        if t == 0.0 || t == 1.0 {
            return t;
        }
        match self {
            Self::Linear => t,
            Self::CubicBezier([x1, y1, x2, y2]) => cubic_bezier_eval(t, x1, y1, x2, y2),
        }
    }
}

/// Evaluates CSS/Qt `Easing.BezierSpline` cubic Bezier curve `y(u)` for `x(u) = t`.
pub fn cubic_bezier_eval(t: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if t == 0.0 || t == 1.0 {
        return t;
    }
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;

    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;

    let sample_x = |u: f64| ((ax * u + bx) * u + cx) * u;
    let sample_dx = |u: f64| (3.0 * ax * u + 2.0 * bx) * u + cx;
    let sample_y = |u: f64| ((ay * u + by) * u + cy) * u;

    let mut u = t;
    for _ in 0..8 {
        let err = sample_x(u) - t;
        if err.abs() < 1e-7 {
            return sample_y(u);
        }
        let dx = sample_dx(u);
        if dx.abs() < 1e-6 {
            break;
        }
        u = (u - err / dx).clamp(0.0, 1.0);
    }

    let mut lo = 0.0;
    let mut hi = 1.0;
    u = t;
    for _ in 0..16 {
        let x = sample_x(u);
        if (x - t).abs() < 1e-7 {
            break;
        }
        if x < t {
            lo = u;
        } else {
            hi = u;
        }
        u = 0.5 * (lo + hi);
    }
    sample_y(u)
}

// ---------------------------------------------------------------------------
// Input & filtering helpers (`LibraryPage.qml:95-101, 228-234`)
// ---------------------------------------------------------------------------

/// `LibraryPage.qml:231`: `const direction = event.angleDelta.y < 0 ? 1 : -1`.
/// Returns `None` for zero or non-finite deltas.
pub fn wheel_step_direction(delta_y: f64) -> Option<isize> {
    if !delta_y.is_finite() || delta_y == 0.0 {
        None
    } else if delta_y < 0.0 {
        Some(1)
    } else {
        Some(-1)
    }
}

/// `LibraryPage.qml:96`: `filterText.trim().toLocaleLowerCase()`.
pub fn normalize_filter_term(filter_text: &str) -> String {
    filter_text.trim().to_lowercase()
}

/// `LibraryPage.qml:97-98, 101`: case-insensitive substring match against `title`.
pub fn matches_album_title(title: &str, normalized_term: &str) -> bool {
    normalized_term.is_empty() || title.to_lowercase().contains(normalized_term)
}

/// `LibraryPage.qml:492`: empty-search placeholder is shown only when a trimmed
/// filter term exists and zero albums match.
pub fn should_show_empty_search(filter_text: &str, album_count: usize) -> bool {
    !filter_text.trim().is_empty() && album_count == 0
}
