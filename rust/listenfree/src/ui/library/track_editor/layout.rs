//! Device-independent QML geometry, palette, overflow metrics, and easing
//! curves for `MusicEditorDialog.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/MusicEditorDialog.qml`
//! - `music_player_desktop/components/AppTheme.qml`
//! - `music_player_desktop/components/UiButton.qml`
//! - `music_player_desktop/components/RoundIconButton.qml`
//! - `music_player_desktop/components/CoverArt.qml`
//!
//! Zero GPUI or external crate dependencies so this module compiles and runs
//! standalone under `rustc --edition 2024 --test`.

// ---------------------------------------------------------------------------
// Dialog shell geometry (MusicEditorDialog.qml:125-136)
// ---------------------------------------------------------------------------

pub const DIALOG_MAX_WIDTH: f32 = 1060.0;
pub const DIALOG_MAX_HEIGHT: f32 = 720.0;
pub const DIALOG_MARGIN_TOTAL: f32 = 48.0;
pub const DIALOG_MIN_PREFERRED_WIDTH: f32 = 850.0;
pub const DIALOG_REF_WIDTH: f32 = 1066.0;
pub const DIALOG_MIN_PREFERRED_HEIGHT: f32 = 548.0;
pub const DIALOG_REF_HEIGHT: f32 = 709.0;
pub const DIALOG_RADIUS: f32 = 24.0;
pub const DIALOG_BORDER_WIDTH: f32 = 1.0;

// ---------------------------------------------------------------------------
// Header geometry (MusicEditorDialog.qml:152-223)
// ---------------------------------------------------------------------------

pub const COVER_X: f32 = 21.0;
pub const COVER_Y: f32 = 11.0;
pub const COVER_SIZE: f32 = 130.0;
pub const COVER_RADIUS: f32 = 16.0;
pub const COVER_PLACEHOLDER_ICON_SIZE: f32 = 30.0;

pub const HEADER_TEXT_X: f32 = 183.0;
pub const HEADER_TEXT_Y: f32 = 24.0;
pub const HEADER_TEXT_SPACING: f32 = 5.0;
pub const HEADER_TEXT_RIGHT_GAP: f32 = 20.0;
pub const TITLE_FONT_SIZE: f32 = 24.0;
pub const ARTIST_FONT_SIZE: f32 = 18.0;

pub const ACTIONS_RIGHT_MARGIN: f32 = 9.0;
pub const ACTIONS_Y: f32 = 8.0;
pub const ACTIONS_SPACING: f32 = 7.0;
pub const SAVE_BUTTON_WIDTH: f32 = 72.0;
pub const SAVE_BUTTON_HEIGHT: f32 = 36.0;
pub const UI_BUTTON_RADIUS: f32 = 10.0;
pub const UI_BUTTON_FONT_SIZE: f32 = 14.0;
pub const CLOSE_BUTTON_DIAMETER: f32 = 36.0;
pub const CLOSE_GLYPH_SIZE: f32 = CLOSE_BUTTON_DIAMETER * 0.52;
pub const ACTIONS_WIDTH: f32 = SAVE_BUTTON_WIDTH + ACTIONS_SPACING + CLOSE_BUTTON_DIAMETER;

// ---------------------------------------------------------------------------
// Left tab rail geometry (MusicEditorDialog.qml:225-296)
// ---------------------------------------------------------------------------

pub const TAB_RAIL_X: f32 = 20.0;
pub const TAB_RAIL_Y: f32 = 168.0;
pub const TAB_RAIL_WIDTH: f32 = 48.0;
pub const TAB_RAIL_HEIGHT: f32 = 240.0;
pub const TAB_RAIL_RADIUS: f32 = 24.0;
pub const TAB_RAIL_BORDER_WIDTH: f32 = 1.0;
pub const TAB_RAIL_BOTTOM_PAD: f32 = 16.0;

pub const TAB_INSET: f32 = 4.0;
pub const TAB_ITEM_WIDTH: f32 = 40.0;
pub const TAB_ITEM_HEIGHT: f32 = 78.0;
pub const TAB_INDICATOR_HEIGHT: f32 = 74.0;
pub const TAB_INDICATOR_RADIUS: f32 = 20.0;
pub const TAB_STEP: f32 = 78.0;
pub const TAB_FONT_SIZE: f32 = 13.0;
pub const TAB_LINE_HEIGHT: f32 = TAB_FONT_SIZE * 0.86;

// ---------------------------------------------------------------------------
// Content frame and pages (MusicEditorDialog.qml:298-502)
// ---------------------------------------------------------------------------

pub const CONTENT_X: f32 = 82.0;
pub const CONTENT_Y: f32 = 159.0;
pub const CONTENT_RIGHT_MARGIN: f32 = 30.0;
pub const CONTENT_BOTTOM_MARGIN: f32 = 32.0;
pub const CONTENT_WIDTH_SUB: f32 = CONTENT_X + CONTENT_RIGHT_MARGIN; // 112.0
pub const CONTENT_HEIGHT_SUB: f32 = CONTENT_Y + CONTENT_BOTTOM_MARGIN; // 191.0
pub const CONTENT_RADIUS: f32 = 18.0;
pub const CONTENT_BORDER_WIDTH: f32 = 1.0;

pub const CONTENT_PADDING: f32 = 16.0;
pub const CONTENT_ROW_SPACING: f32 = 9.0;
pub const CONTENT_COL_GAP: f32 = 12.0;
pub const CONTENT_PAIR_OVERHEAD: f32 = CONTENT_PADDING * 2.0 + CONTENT_COL_GAP; // 44.0
pub const NARROW_SINGLE_COLUMN_FIELD_THRESHOLD: f32 = 120.0;

pub const SEARCH_BUTTON_HEIGHT: f32 = 30.0;
pub const SEARCH_BUTTON_MIN_WIDTH: f32 = 76.0;
pub const SEARCH_HINT_FONT_SIZE: f32 = 11.0;

pub const FIELD_LABEL_FONT_SIZE: f32 = 12.0;
pub const FIELD_LABEL_LINE_HEIGHT: f32 = 16.0;
pub const FIELD_LABEL_GAP: f32 = 3.0;
pub const FIELD_INPUT_HEIGHT: f32 = 30.0;
pub const FIELD_INPUT_RADIUS: f32 = 10.0;
pub const FIELD_INPUT_PAD_X: f32 = 10.0;
pub const FIELD_INPUT_FONT_SIZE: f32 = 13.0;
pub const FIELD_BLOCK_HEIGHT: f32 = FIELD_LABEL_LINE_HEIGHT + FIELD_LABEL_GAP + FIELD_INPUT_HEIGHT; // 49.0

pub const LYRICS_HEADER_X: f32 = 16.0;
pub const LYRICS_HEADER_Y: f32 = 12.0;
pub const LYRICS_HEADER_FONT_SIZE: f32 = 15.0;
pub const LYRICS_MATCH_RIGHT_MARGIN: f32 = 16.0;
pub const LYRICS_MATCH_Y: f32 = 5.0;
pub const LYRICS_MATCH_HEIGHT: f32 = 30.0;
pub const LYRICS_BOX_X: f32 = 16.0;
pub const LYRICS_BOX_Y: f32 = 40.0;
pub const LYRICS_BOX_W_SUB: f32 = 32.0;
pub const LYRICS_BOX_H_SUB: f32 = 56.0;
pub const LYRICS_BOX_RADIUS: f32 = 14.0;
pub const LYRICS_BOX_INNER_MARGIN: f32 = 8.0;
pub const LYRICS_FONT_SIZE: f32 = 13.0;
pub const LYRICS_LINE_HEIGHT: f32 = 19.0;

pub const ERROR_BANNER_HEIGHT: f32 = 24.0;
pub const ERROR_BANNER_TOP_GAP: f32 = 4.0;
pub const DISABLED_OPACITY: f32 = 0.38;

// ---------------------------------------------------------------------------
// Animation tokens (MusicEditorDialog.qml, UiButton.qml, RoundIconButton.qml)
// ---------------------------------------------------------------------------

pub const DIALOG_ANIM_DURATION_MS: f32 = 200.0;
pub const DIALOG_INITIAL_SCALE: f32 = 0.96;
pub const DIALOG_VISIBLE_OPACITY_EPS: f32 = 0.01;
pub const DIALOG_BEZIER: (f32, f32, f32, f32) = (0.23, 1.0, 0.32, 1.0);

pub const TAB_ANIM_DURATION_MS: f32 = 220.0;
pub const TAB_BEZIER: (f32, f32, f32, f32) = (0.77, 0.0, 0.175, 1.0);

pub const UI_BUTTON_COLOR_DURATION_MS: f32 = 110.0;
pub const UI_BUTTON_SCALE_DURATION_MS: f32 = 100.0;
pub const UI_BUTTON_PRESSED_SCALE: f32 = 0.97;

pub const ROUND_BUTTON_SCALE_DURATION_MS: f32 = 120.0;
pub const ROUND_BUTTON_HOVER_SCALE: f32 = 1.025;
pub const ROUND_BUTTON_PRESSED_SCALE: f32 = 0.96;

/// Device-independent pixel rectangle relative to its parent container.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Complete computed geometry for one viewport size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditorLayout {
    pub viewport_w: f32,
    pub viewport_h: f32,
    pub dialog: Rect,
    pub cover: Rect,
    pub header_text: Rect,
    pub actions: Rect,
    pub tab_rail: Rect,
    pub tab_rail_scroll_needed: bool,
    pub content: Rect,
    pub field_w: f32,
    pub full_field_w: f32,
    pub single_column: bool,
    pub basic_min_height: f32,
    pub basic_scroll_needed: bool,
    pub properties_min_height: f32,
    pub properties_scroll_needed: bool,
    pub lyrics_box_w: f32,
    pub lyrics_box_h: f32,
}

impl EditorLayout {
    /// Computes exact `MusicEditorDialog.qml` layout metrics for `(viewport_w, viewport_h)`.
    /// Non-finite or negative viewport inputs are clamped cleanly to `0.0`.
    pub fn compute(viewport_w: f32, viewport_h: f32) -> Self {
        let vw = sanitize_dim(viewport_w);
        let vh = sanitize_dim(viewport_h);

        let preferred_w =
            (vw * DIALOG_MIN_PREFERRED_WIDTH / DIALOG_REF_WIDTH).max(DIALOG_MIN_PREFERRED_WIDTH);
        let dialog_w = DIALOG_MAX_WIDTH
            .min((vw - DIALOG_MARGIN_TOTAL).max(0.0))
            .min(preferred_w)
            .max(0.0);

        let preferred_h =
            (vh * DIALOG_MIN_PREFERRED_HEIGHT / DIALOG_REF_HEIGHT).max(DIALOG_MIN_PREFERRED_HEIGHT);
        let dialog_h = DIALOG_MAX_HEIGHT
            .min((vh - DIALOG_MARGIN_TOTAL).max(0.0))
            .min(preferred_h)
            .max(0.0);

        let dialog_x = (vw - dialog_w) * 0.5;
        let dialog_y = (vh - dialog_h) * 0.5;

        let actions_x = (dialog_w - ACTIONS_RIGHT_MARGIN - ACTIONS_WIDTH).max(0.0);
        let header_text_w = (actions_x - HEADER_TEXT_X - HEADER_TEXT_RIGHT_GAP).max(0.0);

        let available_tab_rail_h = (dialog_h - TAB_RAIL_Y - TAB_RAIL_BOTTOM_PAD).max(0.0);
        let tab_rail_scroll_needed = available_tab_rail_h < TAB_RAIL_HEIGHT;
        let tab_rail_h = if tab_rail_scroll_needed {
            available_tab_rail_h
        } else {
            TAB_RAIL_HEIGHT
        };

        let content_w = (dialog_w - CONTENT_WIDTH_SUB).max(0.0);
        let content_h = (dialog_h - CONTENT_HEIGHT_SUB).max(0.0);

        let full_field_w = (content_w - CONTENT_PADDING * 2.0).max(0.0);
        let two_col_field_w = ((content_w - CONTENT_PAIR_OVERHEAD) * 0.5).max(0.0);
        let single_column = two_col_field_w < NARROW_SINGLE_COLUMN_FIELD_THRESHOLD;
        let field_w = if single_column {
            full_field_w
        } else {
            two_col_field_w
        };

        let basic_rows = if single_column { 10.0 } else { 5.0 };
        let basic_min_height = CONTENT_PADDING * 2.0
            + SEARCH_BUTTON_HEIGHT
            + basic_rows * FIELD_BLOCK_HEIGHT
            + basic_rows * CONTENT_ROW_SPACING;
        let basic_scroll_needed = basic_min_height > content_h;

        let properties_rows = if single_column { 9.0 } else { 5.0 };
        let properties_min_height = CONTENT_PADDING * 2.0
            + properties_rows * FIELD_BLOCK_HEIGHT
            + (properties_rows - 1.0) * CONTENT_ROW_SPACING;
        let properties_scroll_needed = properties_min_height > content_h;

        let lyrics_box_w = (content_w - LYRICS_BOX_W_SUB).max(0.0);
        let lyrics_box_h = (content_h - LYRICS_BOX_H_SUB).max(0.0);

        Self {
            viewport_w: vw,
            viewport_h: vh,
            dialog: Rect {
                x: dialog_x,
                y: dialog_y,
                w: dialog_w,
                h: dialog_h,
            },
            cover: Rect {
                x: COVER_X,
                y: COVER_Y,
                w: COVER_SIZE,
                h: COVER_SIZE,
            },
            header_text: Rect {
                x: HEADER_TEXT_X,
                y: HEADER_TEXT_Y,
                w: header_text_w,
                h: (COVER_SIZE - HEADER_TEXT_Y).max(0.0),
            },
            actions: Rect {
                x: actions_x,
                y: ACTIONS_Y,
                w: ACTIONS_WIDTH,
                h: SAVE_BUTTON_HEIGHT,
            },
            tab_rail: Rect {
                x: TAB_RAIL_X,
                y: TAB_RAIL_Y,
                w: TAB_RAIL_WIDTH,
                h: tab_rail_h,
            },
            tab_rail_scroll_needed,
            content: Rect {
                x: CONTENT_X,
                y: CONTENT_Y,
                w: content_w,
                h: content_h,
            },
            field_w,
            full_field_w,
            single_column,
            basic_min_height,
            basic_scroll_needed,
            properties_min_height,
            properties_scroll_needed,
            lyrics_box_w,
            lyrics_box_h,
        }
    }

    /// Redesigned metadata editor: horizontal segment on normal windows, with
    /// compact original layout only when the cover and labels cannot fit.
    pub fn compute_sheet(viewport_w: f32, viewport_h: f32) -> Self {
        let mut m = Self::compute(viewport_w, viewport_h);
        if m.dialog.w < 540.0 || m.dialog.h < 250.0 { return m; }
        m.tab_rail = Rect { x: HEADER_TEXT_X, y: 100.0,
            w: (m.dialog.w - HEADER_TEXT_X - 24.0).min(360.0), h: 38.0 };
        m.tab_rail_scroll_needed = false;
        m.content.x = 24.0;
        m.content.w = (m.dialog.w - 48.0).max(0.0);
        m.full_field_w = (m.content.w - CONTENT_PADDING * 2.0).max(0.0);
        let two_col = ((m.content.w - CONTENT_PAIR_OVERHEAD)*0.5).max(0.0);
        m.single_column = two_col < NARROW_SINGLE_COLUMN_FIELD_THRESHOLD;
        m.field_w = if m.single_column {m.full_field_w} else {two_col};
        let basic_rows = if m.single_column {10.0} else {5.0};
        let properties_rows = if m.single_column {9.0} else {5.0};
        m.basic_min_height = CONTENT_PADDING*2.0 + SEARCH_BUTTON_HEIGHT + basic_rows*(FIELD_BLOCK_HEIGHT+CONTENT_ROW_SPACING);
        m.properties_min_height = CONTENT_PADDING*2.0 + properties_rows*FIELD_BLOCK_HEIGHT + (properties_rows-1.0)*CONTENT_ROW_SPACING;
        m.basic_scroll_needed = m.basic_min_height > m.content.h;
        m.properties_scroll_needed = m.properties_min_height > m.content.h;
        m.lyrics_box_w = (m.content.w-LYRICS_BOX_W_SUB).max(0.0);
        m
    }

    /// Centered dialog rect scaled by `scale` (for `0.96 -> 1.0` present/exit motion).
    pub fn scaled_dialog_rect(&self, scale: f32) -> Rect {
        let s = if scale.is_finite() {
            scale.clamp(0.0, 2.0)
        } else {
            1.0
        };
        let w = self.dialog.w * s;
        let h = self.dialog.h * s;
        Rect {
            x: (self.viewport_w - w) * 0.5,
            y: (self.viewport_h - h) * 0.5,
            w,
            h,
        }
    }

    /// Y offset of the active indicator pill inside `tab_rail`.
    pub fn tab_indicator_y(animated_tab: f32) -> f32 {
        TAB_INSET + animated_tab.clamp(0.0, 2.0) * TAB_STEP
    }

    /// Horizontal offset of the 3-page sliding strip inside `content`.
    pub fn content_strip_offset_x(&self, animated_tab: f32) -> f32 {
        -animated_tab.clamp(0.0, 2.0) * self.content.w
    }

    /// QML visibility guard: `visible: open || opacity > .01`.
    pub fn is_visible(open: bool, opacity: f32) -> bool {
        open || (opacity.is_finite() && opacity > DIALOG_VISIBLE_OPACITY_EPS)
    }
}

/// Exact static palette converted from QML `#AARRGGBB` to GPUI `rgba(0xRRGGBBAA)`
/// and `rgb(0xRRGGBB)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditorPalette {
    pub scrim_rgba: u32,
    pub primary_text_rgb: u32,
    pub secondary_text_rgb: u32,
    pub dialog_surface_rgb: u32,
    pub dialog_border_rgba: u32,
    pub content_surface_rgb: u32,
    pub content_border_rgba: u32,
    pub field_surface_rgb: u32,
    pub field_readonly_border_rgba: u32,
    pub lyrics_border_rgba: u32,
    pub tab_rail_bg_rgba: u32,
    pub tab_rail_border_rgba: u32,
    pub tab_indicator_rgba: u32,
    pub tab_hover_rgba: u32,
    pub accent_rgb: u32,
    pub close_glyph_rgb: u32,
    pub close_surface_rgba: u32,
    pub close_border_rgba: u32,
    pub action_surface_rgba: u32,
    pub action_hover_rgba: u32,
    pub action_pressed_rgba: u32,
    pub action_border_rgba: u32,
    pub selection_rgba: u32,
    pub cover_placeholder_rgb: u32,
    pub cover_placeholder_glyph_rgba: u32,
    pub error_bg_rgba: u32,
    pub error_border_rgba: u32,
    pub error_text_rgb: u32,
}

impl EditorPalette {
    pub const fn for_dark_mode(dark_mode: bool) -> Self {
        if dark_mode {
            Self {
                // QML #a0080b0e
                scrim_rgba: 0x080b_0ea0,
                // QML #f2f4f6 / #aeb6bd
                primary_text_rgb: 0xf2f4_f6,
                secondary_text_rgb: 0xaeb6_bd,
                // QML #252d36 / #55ffffff
                dialog_surface_rgb: 0x252d_36,
                dialog_border_rgba: 0xffff_ff55,
                // QML #303945 / #35ffffff
                content_surface_rgb: 0x3039_45,
                content_border_rgba: 0xffff_ff35,
                // QML #3a4552 / #32ffffff
                field_surface_rgb: 0x3a45_52,
                field_readonly_border_rgba: 0xffff_ff32,
                lyrics_border_rgba: 0xffff_ff32,
                // QML #80303942 / #45ffffff / #d33c4852 / #18ffffff
                tab_rail_bg_rgba: 0x3039_4280,
                tab_rail_border_rgba: 0xffff_ff45,
                tab_indicator_rgba: 0x3c48_52d3,
                tab_hover_rgba: 0xffff_ff18,
                // AppTheme.accent (dark): #b5bdc5
                accent_rgb: 0xb5bd_c5,
                // RoundIconButton (MusicEditorDialog.qml:220, RoundIconButton.qml:38,63)
                close_glyph_rgb: 0xf2f4_f6,
                close_surface_rgba: 0xffff_ff18,
                close_border_rgba: 0xffff_ff15,
                // AppTheme action* (canvasDark = true)
                action_surface_rgba: 0xffff_ff24,
                action_hover_rgba: 0xffff_ff38,
                action_pressed_rgba: 0xffff_ff50,
                action_border_rgba: 0xffff_ff24,
                // QML #606b747d
                selection_rgba: 0x6b74_7d60,
                // CoverArt.qml:74-75
                cover_placeholder_rgb: 0x8597_a5,
                cover_placeholder_glyph_rgba: 0xffff_ffe0,
                // Inline error indicator (only shown on Save failure)
                error_bg_rgba: 0x4522_22d0,
                error_border_rgba: 0xd96b_6b60,
                error_text_rgb: 0xffb4_b4,
            }
        } else {
            Self {
                // QML #68171b1e
                scrim_rgba: 0x171b_1e68,
                // QML #1d2226 / #626a70
                primary_text_rgb: 0x1d22_26,
                secondary_text_rgb: 0x626a_70,
                // QML #f7f8fb / #86ffffff
                dialog_surface_rgb: 0xf7f8_fb,
                dialog_border_rgba: 0xffff_ff86,
                // QML #ffffff / #48ffffff
                content_surface_rgb: 0xffff_ff,
                content_border_rgba: 0xffff_ff48,
                // QML #edf0f5 / #389da8af / #3a9da8af
                field_surface_rgb: 0xedf0_f5,
                field_readonly_border_rgba: 0x9da8_af38,
                lyrics_border_rgba: 0x9da8_af3a,
                // QML #70eeeeef / #96ffffff / #ececec / #20ffffff
                tab_rail_bg_rgba: 0xeeee_ef70,
                tab_rail_border_rgba: 0xffff_ff96,
                tab_indicator_rgba: 0xecec_ecff,
                tab_hover_rgba: 0xffff_ff20,
                // AppTheme.accent (light): #58636d
                accent_rgb: 0x5863_6d,
                // RoundIconButton (MusicEditorDialog.qml:220, RoundIconButton.qml:38,63)
                close_glyph_rgb: 0x1d1d_1f,
                close_surface_rgba: 0x606a_7422,
                close_border_rgba: 0x2838_470b,
                // AppTheme action* (canvasDark = false)
                action_surface_rgba: 0x606a_7418,
                action_hover_rgba: 0x606a_7429,
                action_pressed_rgba: 0x606a_7440,
                action_border_rgba: 0x606a_7416,
                // QML #606b747d
                selection_rgba: 0x6b74_7d60,
                // CoverArt.qml:74-75
                cover_placeholder_rgb: 0x8597_a5,
                cover_placeholder_glyph_rgba: 0xffff_ffe0,
                // Inline error indicator (only shown on Save failure)
                error_bg_rgba: 0xfde8_e8f0,
                error_border_rgba: 0xc530_3055,
                error_text_rgb: 0x9b1c_1c,
            }
        }
    }
}

#[inline]
fn sanitize_dim(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

#[inline]
fn cubic_bezier_sample(p1: f32, p2: f32, u: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

/// Evaluates CSS/QML `Easing.BezierSpline` curve `(x1, y1, x2, y2)` at `t`.
pub fn ease_cubic_bezier(t: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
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

#[inline]
pub fn ease_out_cubic(t: f32) -> f32 {
    if !t.is_finite() {
        return 1.0;
    }
    let x = t.clamp(0.0, 1.0);
    let inv = 1.0 - x;
    1.0 - inv * inv * inv
}

/// Interpolates dialog opacity or scale using `[0.23, 1.0, 0.32, 1.0]` over 200ms.
/// Returns `(value, finished)`.
pub fn interpolate_dialog_value(
    from: f32,
    to: f32,
    elapsed_ms: f32,
    reduce_motion: bool,
) -> (f32, bool) {
    if reduce_motion || elapsed_ms >= DIALOG_ANIM_DURATION_MS || !elapsed_ms.is_finite() {
        return (to, true);
    }
    let t = (elapsed_ms / DIALOG_ANIM_DURATION_MS).clamp(0.0, 1.0);
    let eased = ease_cubic_bezier(
        t,
        DIALOG_BEZIER.0,
        DIALOG_BEZIER.1,
        DIALOG_BEZIER.2,
        DIALOG_BEZIER.3,
    );
    (from + (to - from) * eased, t >= 1.0)
}

/// Interpolates tab indicator / content strip position using
/// `[0.77, 0.0, 0.175, 1.0]` over 220ms. Returns `(value, finished)`.
pub fn interpolate_tab_position(
    from: f32,
    to: f32,
    elapsed_ms: f32,
    reduce_motion: bool,
) -> (f32, bool) {
    if reduce_motion || elapsed_ms >= TAB_ANIM_DURATION_MS || !elapsed_ms.is_finite() {
        return (to, true);
    }
    let t = (elapsed_ms / TAB_ANIM_DURATION_MS).clamp(0.0, 1.0);
    let eased = ease_cubic_bezier(t, TAB_BEZIER.0, TAB_BEZIER.1, TAB_BEZIER.2, TAB_BEZIER.3);
    (from + (to - from) * eased, t >= 1.0)
}

/// Interpolates `UiButton.qml` press scale using `OutCubic` over 100ms.
pub fn interpolate_ui_button_scale(
    from: f32,
    to: f32,
    elapsed_ms: f32,
    reduce_motion: bool,
) -> (f32, bool) {
    if reduce_motion || elapsed_ms >= UI_BUTTON_SCALE_DURATION_MS || !elapsed_ms.is_finite() {
        return (to, true);
    }
    let t = (elapsed_ms / UI_BUTTON_SCALE_DURATION_MS).clamp(0.0, 1.0);
    let eased = ease_out_cubic(t);
    (from + (to - from) * eased, t >= 1.0)
}

/// Interpolates `RoundIconButton.qml` scale using `[0.23, 1.0, 0.32, 1.0]` over 120ms.
pub fn interpolate_round_button_scale(
    from: f32,
    to: f32,
    elapsed_ms: f32,
    reduce_motion: bool,
) -> (f32, bool) {
    if reduce_motion || elapsed_ms >= ROUND_BUTTON_SCALE_DURATION_MS || !elapsed_ms.is_finite() {
        return (to, true);
    }
    let t = (elapsed_ms / ROUND_BUTTON_SCALE_DURATION_MS).clamp(0.0, 1.0);
    let eased = ease_cubic_bezier(
        t,
        DIALOG_BEZIER.0,
        DIALOG_BEZIER.1,
        DIALOG_BEZIER.2,
        DIALOG_BEZIER.3,
    );
    (from + (to - from) * eased, t >= 1.0)
}

/// Linearly interpolates packed `0xRRGGBBAA` colors (for `UiButton.qml` 110ms ColorAnimation).
pub fn lerp_rgba(from: u32, to: u32, t: f32) -> u32 {
    let x = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let lerp_ch = |shift: u32| -> u32 {
        let a = ((from >> shift) & 0xff) as f32;
        let b = ((to >> shift) & 0xff) as f32;
        (a + (b - a) * x).round().clamp(0.0, 255.0) as u32
    };
    (lerp_ch(24) << 24) | (lerp_ch(16) << 16) | (lerp_ch(8) << 8) | lerp_ch(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.05
    }

    #[test]
    fn layout_800x600_exact_qml_formulas_and_no_overflow() {
        let l = EditorLayout::compute(800.0, 600.0);
        // min(1060, 752, max(850, 637.8987)) = 752
        assert!(approx(l.dialog.w, 752.0));
        // min(720, 552, max(548, 463.7518)) = 548
        assert!(approx(l.dialog.h, 548.0));
        assert!(approx(l.dialog.x, 24.0));
        assert!(approx(l.dialog.y, 26.0));
        assert_eq!(
            l.cover,
            Rect {
                x: 21.0,
                y: 11.0,
                w: 130.0,
                h: 130.0
            }
        );
        // actions_x = 752 - 9 - 115 = 628, header_text_w = 628 - 183 - 20 = 425
        assert!(approx(l.actions.x, 628.0));
        assert!(approx(l.header_text.w, 425.0));
        assert_eq!(
            l.tab_rail,
            Rect {
                x: 20.0,
                y: 168.0,
                w: 48.0,
                h: 240.0
            }
        );
        assert!(!l.tab_rail_scroll_needed);
        // content_w = 752 - 112 = 640, content_h = 548 - 191 = 357
        assert!(approx(l.content.w, 640.0));
        assert!(approx(l.content.h, 357.0));
        // field_w = (640 - 44) / 2 = 298
        assert!(!l.single_column);
        assert!(approx(l.field_w, 298.0));
        assert!(approx(l.full_field_w, 608.0));
        assert!(!l.basic_scroll_needed);
        assert!(!l.properties_scroll_needed);
        assert!(approx(l.lyrics_box_w, 608.0));
        assert!(approx(l.lyrics_box_h, 301.0));
    }

    #[test]
    fn layout_1000x660_exact_qml_formulas() {
        let l = EditorLayout::compute(1000.0, 660.0);
        assert!(approx(l.dialog.w, 850.0));
        assert!(approx(l.dialog.h, 548.0));
        assert!(approx(l.dialog.x, 75.0));
        assert!(approx(l.dialog.y, 56.0));
        assert!(approx(l.content.w, 738.0));
        assert!(approx(l.content.h, 357.0));
        assert!(approx(l.field_w, 347.0));
        assert!(approx(l.header_text.w, 523.0));
        assert!(!l.single_column);
        assert!(!l.tab_rail_scroll_needed);
    }

    #[test]
    fn layout_1400x900_exact_qml_formulas() {
        let l = EditorLayout::compute(1400.0, 900.0);
        assert!(approx(l.dialog.w, 1060.0));
        // max(548, 900 * 548 / 709) = 695.6276
        assert!(approx(l.dialog.h, 695.63));
        assert!(approx(l.content.w, 948.0));
        assert!(approx(l.content.h, 504.63));
        assert!(approx(l.field_w, 452.0));
        assert!(approx(l.header_text.w, 733.0));
        assert!(!l.basic_scroll_needed);
        assert!(!l.properties_scroll_needed);
        assert!(!l.tab_rail_scroll_needed);
    }

    #[test]
    fn layout_short_narrow_and_degenerate_windows_enable_scroll_without_negative_sizes() {
        let short = EditorLayout::compute(640.0, 420.0);
        assert!(approx(short.dialog.w, 592.0));
        assert!(approx(short.dialog.h, 372.0));
        assert!(short.tab_rail_scroll_needed);
        assert!(short.basic_scroll_needed);
        assert!(short.properties_scroll_needed);
        assert!(short.tab_rail.h >= 0.0);
        assert!(short.content.h >= 0.0);

        let tiny = EditorLayout::compute(360.0, 300.0);
        assert!(tiny.single_column);
        assert!(tiny.basic_scroll_needed);
        assert!(tiny.properties_scroll_needed);
        assert!(tiny.field_w >= 0.0);
        assert!(tiny.lyrics_box_w >= 0.0);
        assert!(tiny.lyrics_box_h >= 0.0);

        let bad = EditorLayout::compute(f32::NAN, -10.0);
        assert_eq!(bad.dialog.w, 0.0);
        assert_eq!(bad.dialog.h, 0.0);
        assert_eq!(bad.content.w, 0.0);
        assert_eq!(bad.content.h, 0.0);
    }

    #[test]
    fn tab_offsets_and_scaled_dialog_rect() {
        let l = EditorLayout::compute(1000.0, 660.0);
        assert_eq!(EditorLayout::tab_indicator_y(0.0), 4.0);
        assert_eq!(EditorLayout::tab_indicator_y(1.0), 82.0);
        assert_eq!(EditorLayout::tab_indicator_y(2.0), 160.0);
        assert!(approx(l.content_strip_offset_x(0.0), 0.0));
        assert!(approx(l.content_strip_offset_x(1.0), -738.0));
        assert!(approx(l.content_strip_offset_x(2.0), -1476.0));

        let s = l.scaled_dialog_rect(0.96);
        assert!(approx(s.w, l.dialog.w * 0.96));
        assert!(approx(s.h, l.dialog.h * 0.96));
        assert!(approx(s.x + s.w * 0.5, 500.0));
        assert!(approx(s.y + s.h * 0.5, 330.0));

        assert!(EditorLayout::is_visible(true, 0.0));
        assert!(EditorLayout::is_visible(false, 0.02));
        assert!(!EditorLayout::is_visible(false, 0.01));
    }

    #[test]
    fn palettes_match_qml_argb_to_gpui_rgba_conversion() {
        let dark = EditorPalette::for_dark_mode(true);
        assert_eq!(dark.scrim_rgba, 0x080b_0ea0);
        assert_eq!(dark.dialog_surface_rgb, 0x252d_36);
        assert_eq!(dark.content_surface_rgb, 0x3039_45);
        assert_eq!(dark.field_surface_rgb, 0x3a45_52);
        assert_eq!(dark.tab_rail_bg_rgba, 0x3039_4280);
        assert_eq!(dark.tab_indicator_rgba, 0x3c48_52d3);
        assert_eq!(dark.selection_rgba, 0x6b74_7d60);

        let light = EditorPalette::for_dark_mode(false);
        assert_eq!(light.scrim_rgba, 0x171b_1e68);
        assert_eq!(light.dialog_surface_rgb, 0xf7f8_fb);
        assert_eq!(light.content_surface_rgb, 0xffff_ff);
        assert_eq!(light.field_surface_rgb, 0xedf0_f5);
        assert_eq!(light.tab_rail_bg_rgba, 0xeeee_ef70);
        assert_eq!(light.tab_indicator_rgba, 0xecec_ecff);
        assert_eq!(light.field_readonly_border_rgba, 0x9da8_af38);
        assert_eq!(light.lyrics_border_rgba, 0x9da8_af3a);
    }

    #[test]
    fn bezier_easing_and_reduced_motion() {
        let (scale_start, done0) = interpolate_dialog_value(0.96, 1.0, 0.0, false);
        assert_eq!(scale_start, 0.96);
        assert!(!done0);

        let (scale_mid, _) = interpolate_dialog_value(0.96, 1.0, 100.0, false);
        assert!(scale_mid > 0.99 && scale_mid < 1.0);

        let (scale_end, done1) = interpolate_dialog_value(0.96, 1.0, 200.0, false);
        assert_eq!(scale_end, 1.0);
        assert!(done1);

        let (reduced, rdone) = interpolate_dialog_value(0.96, 1.0, 0.0, true);
        assert_eq!(reduced, 1.0);
        assert!(rdone);

        let (tab_early, _) = interpolate_tab_position(0.0, 1.0, 44.0, false);
        let (tab_mid, _) = interpolate_tab_position(0.0, 1.0, 110.0, false);
        assert!(tab_early > 0.0 && tab_early < 0.15);
        assert!(tab_mid > 0.45 && tab_mid < 0.95);
        let (tab_reduced, tdone) = interpolate_tab_position(0.0, 2.0, 10.0, true);
        assert_eq!(tab_reduced, 2.0);
        assert!(tdone);

        assert_eq!(lerp_rgba(0x0000_0000, 0xffff_ffff, 0.5), 0x8080_8080);
    }
}

#[cfg(test)]
mod sheet_tests {
    use super::*;
    #[test]
    fn horizontal_segment_and_content_fit() {
        for (w,h) in [(800.,600.),(1200.,700.),(2560.,1600.)] {
            let m=EditorLayout::compute_sheet(w,h);
            assert!(m.tab_rail.w >= 300. && m.tab_rail.y+m.tab_rail.h < m.content.y);
            assert!(m.content.x+m.content.w <= m.dialog.w);
            assert!((2.*m.field_w+CONTENT_PAIR_OVERHEAD-m.content.w).abs()<0.1);
        }
        assert_eq!(EditorLayout::compute_sheet(400.,400.),EditorLayout::compute(400.,400.));
    }
}
