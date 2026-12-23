//! Device-independent QML geometry, color tokens, responsive rules, and motion
//! curves for the ListenFree Settings shortcut groups and reset confirmation dialog.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml` (lines 196-198, 463, 540-543,
//!   1268-1281, 1690)
//! - `music_player_desktop/components/SettingsGroup.qml` (lines 39, 45, 52-61, 112-113)
//! - `music_player_desktop/components/SettingsRow.qml` (lines 33-34, 40, 52-54,
//!   62-63, 73, 76, 84-85, 178-185, 203-204, 217, 228, 304)
//! - `music_player_desktop/components/SettingsSwitch.qml` (lines 11-51)
//! - `music_player_desktop/components/UiButton.qml` (lines 13-22, 43-44)
//! - `music_player_desktop/components/AlertDialog.qml` (lines 32-34, 51-91, 157)
//! - `music_player_desktop/components/AppTheme.qml` (lines 80-111)
//!
//! Zero GPUI or external crate dependencies so this module compiles and runs
//! standalone under `rustc --edition=2024 --test -D warnings`.

// ---------------------------------------------------------------------------
// Exact QML layout constants
// ---------------------------------------------------------------------------

/// `SettingsPage.qml:463, 540-543` + `original_settings.rs:560` breakpoint.
pub const SETTINGS_CATEGORY_PANE_WIDTH: f32 = 223.0;
pub const SETTINGS_BODY_PAD_X_TOTAL: f32 = 58.0; // 29px left + 29px right
pub const SETTINGS_BODY_SPACING: f32 = 13.0;
pub const COMPACT_WINDOW_WIDTH_BREAKPOINT: f32 = 760.0;

/// `SettingsGroup.qml:39, 45, 52, 59-61, 112`.
pub const GROUP_HEADER_GAP: f32 = 7.0;
pub const GROUP_SECTION_FONT_SIZE: f32 = 10.0;
pub const GROUP_CARD_RADIUS: f32 = 14.0;
pub const GROUP_CARD_PAD_X: f32 = 16.0;
pub const GROUP_CARD_PAD_Y: f32 = 1.0;
pub const GROUP_CARD_BORDER_WIDTH: f32 = 1.0;
pub const ROW_DIVIDER_HEIGHT: f32 = 1.0;

/// `SettingsRow.qml:40, 52, 54, 62, 76, 84-85, 304`.
pub const ROW_HEIGHT: f32 = 50.0;
pub const ROW_COMPACT_PAD_Y: f32 = 4.0;
pub const ROW_COMPACT_GAP: f32 = 3.0;
pub const ROW_TEXT_EDITOR_GAP: f32 = 18.0;
pub const ROW_TEXT_LINE_GAP: f32 = 1.0;
pub const ROW_TITLE_FONT_SIZE: f32 = 13.0;
pub const ROW_DETAIL_FONT_SIZE: f32 = 10.0;
pub const ROW_EDITOR_WIDTH: f32 = 206.0;
pub const ROW_EDITOR_HEIGHT: f32 = 32.0;
pub const ROW_DISABLED_OPACITY: f32 = 0.5;

/// Shortcut pill & clear (`×`) button (`SettingsRow.qml:178-185, 203, 217, 228`).
pub const PILL_MIN_WIDTH: f32 = 68.0;
pub const PILL_HORIZONTAL_PADDING_TOTAL: f32 = 26.0; // actionText.implicitWidth + 26
pub const PILL_HEIGHT: f32 = 30.0;
pub const PILL_RADIUS: f32 = 15.0;
pub const PILL_BORDER_WIDTH: f32 = 1.0;
pub const PILL_FONT_SIZE: f32 = 11.0;
pub const PILL_CLEAR_RESERVE: f32 = 28.0; // rightMargin: 28 for shortcut row
pub const CLEAR_BUTTON_WIDTH: f32 = 24.0;
pub const CLEAR_BUTTON_HEIGHT: f32 = 30.0;
pub const CLEAR_ICON_SIZE: f32 = 12.0;

/// `SettingsSwitch.qml:11-51`.
pub const SWITCH_WIDTH: f32 = 48.0;
pub const SWITCH_HEIGHT: f32 = 26.0;
pub const SWITCH_RADIUS: f32 = 13.0;
pub const SWITCH_THUMB_SIZE: f32 = 22.0;
pub const SWITCH_THUMB_RADIUS: f32 = 11.0;
pub const SWITCH_THUMB_INSET: f32 = 2.0;
pub const SWITCH_DISABLED_OPACITY: f32 = 0.48;
pub const SWITCH_IDLE_OPACITY: f32 = 0.96;
pub const SWITCH_HOVER_OPACITY: f32 = 1.0;
pub const SWITCH_COLOR_ANIM_MS: f32 = 100.0;
pub const SWITCH_THUMB_ANIM_MS: f32 = 150.0;

/// `SettingsPage.qml:1268-1281, 1690` notice toast.
pub const NOTICE_MAX_WIDTH: f32 = 420.0;
pub const NOTICE_MARGIN_X_TOTAL: f32 = 40.0;
pub const NOTICE_BOTTOM_MARGIN: f32 = 20.0;
pub const NOTICE_HEIGHT: f32 = 42.0;
pub const NOTICE_RADIUS: f32 = 14.0;
pub const NOTICE_FONT_SIZE: f32 = 12.0;
pub const NOTICE_DURATION_MS: u64 = 2400;

/// `AlertDialog.qml:33, 51-91, 157` + `UiButton.qml:13-22, 43-44`.
pub const DIALOG_CARD_WIDTH: f32 = 460.0;
pub const DIALOG_CARD_MIN_HEIGHT: f32 = 218.0;
pub const DIALOG_VIEWPORT_MARGIN_TOTAL: f32 = 32.0;
pub const DIALOG_CARD_RADIUS: f32 = 22.0;
pub const DIALOG_CARD_PAD: f32 = 24.0;
pub const DIALOG_CONTENT_SPACING: f32 = 12.0;
pub const DIALOG_TITLE_FONT_SIZE: f32 = 21.0;
pub const DIALOG_MESSAGE_FONT_SIZE: f32 = 12.0;
pub const DIALOG_MESSAGE_LINE_HEIGHT: f32 = 15.0; // 12 * 1.25
pub const DIALOG_BUTTON_GAP: f32 = 10.0;
pub const DIALOG_OPACITY_ANIM_MS: f32 = 160.0;
pub const DIALOG_SCALE_ANIM_MS: f32 = 210.0;
pub const DIALOG_INITIAL_SCALE: f32 = 0.96;

pub const UI_BUTTON_MIN_WIDTH: f32 = 76.0;
pub const UI_BUTTON_HEIGHT: f32 = 38.0;
pub const UI_BUTTON_RADIUS: f32 = 10.0;
pub const UI_BUTTON_PAD_X_TOTAL: f32 = 28.0;
pub const UI_BUTTON_FONT_SIZE: f32 = 14.0;
pub const UI_BUTTON_PRESSED_SCALE: f32 = 0.97;
pub const UI_BUTTON_COLOR_ANIM_MS: f32 = 110.0;
pub const UI_BUTTON_SCALE_ANIM_MS: f32 = 100.0;

/// `AppTheme.qml:82`.
pub const BRIGHT_MOTION_SCALE: f32 = 0.72;

// ---------------------------------------------------------------------------
// Palette (exact QML colors converted from Qt #AARRGGBB to GPUI 0xRRGGBBAA)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShortcutPalette {
    pub is_dark: bool,
    /// `SettingsPage.qml:196` `panelColor`.
    pub panel_rgba: u32,
    /// `SettingsGroup.qml:55`.
    pub card_border_rgba: u32,
    /// `SettingsGroup.qml:113`.
    pub divider_rgba: u32,
    /// `AppTheme.qml:62` `canvasSecondary` passed to `SettingsGroup.sectionColor`.
    pub section_text_rgb: u32,
    /// `SettingsPage.qml:197-198` passed to `SettingsRow`.
    pub primary_text_rgb: u32,
    pub secondary_text_rgb: u32,
    /// `AppTheme.qml:88`.
    /// NOTE: In original QML dark mode, `SettingsRow.qml:201` paints `"white"`
    /// text on `#b5bdc5` (~1.88:1 contrast). Preserved verbatim from QML and
    /// flagged for owner review rather than overridden silently.
    pub accent_rgb: u32,
    /// `SettingsRow.qml:73, 185`.
    pub error_rgb: u32,
    /// `SettingsRow.qml:183, 185`.
    pub pill_bg_rgb: u32,
    pub pill_border_rgb: u32,
    /// `SettingsSwitch.qml:26-28, 41`.
    pub switch_on_rgb: u32,
    pub switch_off_rgb: u32,
    pub switch_disabled_rgb: u32,
    pub switch_thumb_border_rgba: u32,
    /// `SettingsPage.qml:1276, 1278`.
    pub notice_bg_rgba: u32,
    pub notice_border_rgb: u32,
    /// `AppTheme.qml:111, 103, 108, 99, 100`.
    pub scrim_rgba: u32,
    pub dialog_bg_rgba: u32,
    pub dialog_border_rgba: u32,
    pub dialog_title_rgb: u32,
    pub dialog_message_rgb: u32,
    /// `AppTheme.qml:89-92` (`UiButton.qml`).
    pub action_surface_rgba: u32,
    pub action_hover_rgba: u32,
    pub action_pressed_rgba: u32,
    pub action_border_rgba: u32,
}

impl ShortcutPalette {
    pub const fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                is_dark: true,
                panel_rgba: 0x24_2C_35_98,               // #98242c35
                card_border_rgba: 0xFF_FF_FF_24,         // #24ffffff
                divider_rgba: 0xFF_FF_FF_18,             // #18ffffff
                section_text_rgb: 0xD4_DC_E5,            // #d4dce5
                primary_text_rgb: 0xF2_F5_F7,            // #f2f5f7
                secondary_text_rgb: 0xD0_D8_E2,          // #d0d8e2
                accent_rgb: 0xB5_BD_C5,                  // #b5bdc5
                error_rgb: 0xE4_6D_69,                   // #e46d69
                pill_bg_rgb: 0x3B_47_51,                 // #3b4751
                pill_border_rgb: 0x59_65_6E,             // #59656e
                switch_on_rgb: 0x34_C7_59,               // #34c759
                switch_off_rgb: 0x59_63_6C,              // #59636c
                switch_disabled_rgb: 0x45_50_5A,         // #45505a
                switch_thumb_border_rgba: 0x00_00_00_16, // #16000000
                notice_bg_rgba: 0x35_42_4C_EC,           // #ec35424c
                notice_border_rgb: 0x59_65_6F,           // #59656f
                scrim_rgba: 0x10_15_19_86,               // #86101519
                dialog_bg_rgba: 0x2D_37_40_F0,           // #f02d3740
                dialog_border_rgba: 0xFF_FF_FF_56,       // #56ffffff
                dialog_title_rgb: 0xF3_F6_F8,            // #f3f6f8
                dialog_message_rgb: 0xBD_C6_CD,          // #bdc6cd
                action_surface_rgba: 0xFF_FF_FF_24,      // #24ffffff
                action_hover_rgba: 0xFF_FF_FF_38,        // #38ffffff
                action_pressed_rgba: 0xFF_FF_FF_50,      // #50ffffff
                action_border_rgba: 0xFF_FF_FF_24,       // #24ffffff
            }
        } else {
            Self {
                is_dark: false,
                panel_rgba: 0xFF_FF_FF_AD,               // #adffffff
                card_border_rgba: 0xFF_FF_FF_70,         // #70ffffff
                divider_rgba: 0x00_00_00_12,             // #12000000
                section_text_rgb: 0x4E_58_64,            // #4e5864
                primary_text_rgb: 0x25_27_2A,            // #25272a
                secondary_text_rgb: 0x46_54_63,          // #465463
                accent_rgb: 0x58_63_6D,                  // #58636d
                error_rgb: 0xE4_6D_69,                   // #e46d69
                pill_bg_rgb: 0xF8_FA_FB,                 // #f8fafb
                pill_border_rgb: 0xD5_DD_E2,             // #d5dde2
                switch_on_rgb: 0x34_C7_59,               // #34c759
                switch_off_rgb: 0xC7_C9_CC,              // #c7c9cc
                switch_disabled_rgb: 0xD8_DA_DD,         // #d8dadd
                switch_thumb_border_rgba: 0x00_00_00_16, // #16000000
                notice_bg_rgba: 0xFF_FF_FF_F4,           // #f4ffffff
                notice_border_rgb: 0xD6_E0_E5,           // #d6e0e5
                scrim_rgba: 0x13_19_1D_5C,               // #5c13191d
                dialog_bg_rgba: 0xFF_FF_FF_F2,           // #f2ffffff
                dialog_border_rgba: 0xFF_FF_FF_8F,       // #8fffffff
                dialog_title_rgb: 0x20_26_2B,            // #20262b
                dialog_message_rgb: 0x68_74_7C,          // #68747c
                action_surface_rgba: 0x60_6A_74_18,      // #18606a74
                action_hover_rgba: 0x60_6A_74_29,        // #29606a74
                action_pressed_rgba: 0x60_6A_74_40,      // #40606a74
                action_border_rgba: 0x60_6A_74_16,       // #16606a74
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Responsive row & overlay geometry
// ---------------------------------------------------------------------------

pub fn settings_body_width(window_width: f32) -> f32 {
    (window_width - SETTINGS_CATEGORY_PANE_WIDTH - SETTINGS_BODY_PAD_X_TOTAL).max(160.0)
}

pub fn settings_card_inner_width(window_width: f32) -> f32 {
    (settings_body_width(window_width) - GROUP_CARD_PAD_X * 2.0).max(120.0)
}

pub fn is_compact_layout(window_width: f32) -> bool {
    window_width < COMPACT_WINDOW_WIDTH_BREAKPOINT
}

pub fn reset_dialog_card_width(viewport_width: f32) -> f32 {
    let available = (viewport_width - DIALOG_VIEWPORT_MARGIN_TOTAL).max(240.0);
    DIALOG_CARD_WIDTH.min(available)
}

pub fn notice_width(viewport_width: f32) -> f32 {
    let available = (viewport_width - NOTICE_MARGIN_X_TOTAL).max(160.0);
    NOTICE_MAX_WIDTH.min(available)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShortcutRowMetrics {
    pub compact: bool,
    pub text_width: f32,
    pub editor_width: f32,
    pub pill_max_width: f32,
    pub pill_width: f32,
    pub clear_width: f32,
    pub min_row_height: f32,
}

impl ShortcutRowMetrics {
    /// Computes non-overlapping text/editor/pill/clear widths for any viewport.
    /// `pill_text_width` is the measured (or estimated) label width inside the pill.
    pub fn compute(
        card_inner_width: f32,
        window_width: f32,
        pill_text_width: f32,
        is_shortcut_row: bool,
    ) -> Self {
        let card_inner = card_inner_width.max(120.0);
        let compact = is_compact_layout(window_width)
            || card_inner < ROW_EDITOR_WIDTH + ROW_TEXT_EDITOR_GAP + 140.0;
        let (text_width, editor_width) = if compact {
            (card_inner, card_inner)
        } else {
            let editor = ROW_EDITOR_WIDTH;
            let text = (card_inner - editor - ROW_TEXT_EDITOR_GAP).max(0.0);
            (text, editor)
        };
        let clear_reserve = if is_shortcut_row {
            PILL_CLEAR_RESERVE
        } else {
            0.0
        };
        let pill_max_width = (editor_width - clear_reserve).max(PILL_MIN_WIDTH.min(editor_width));
        let desired_pill =
            PILL_MIN_WIDTH.max(pill_text_width.max(0.0) + PILL_HORIZONTAL_PADDING_TOTAL);
        let pill_width = desired_pill.min(pill_max_width);
        let clear_width = if is_shortcut_row {
            CLEAR_BUTTON_WIDTH
        } else {
            0.0
        };
        let min_row_height = if compact {
            // Two lines of text + vertical gap + editor + padding; never clips.
            ROW_HEIGHT.max(ROW_COMPACT_PAD_Y * 2.0 + 30.0 + ROW_COMPACT_GAP + ROW_EDITOR_HEIGHT)
        } else {
            ROW_HEIGHT
        };
        Self {
            compact,
            text_width,
            editor_width,
            pill_max_width,
            pill_width,
            clear_width,
            min_row_height,
        }
    }
}

// ---------------------------------------------------------------------------
// Motion curves (AppTheme.qml:80-86, SettingsSwitch.qml, AlertDialog.qml)
// ---------------------------------------------------------------------------

pub fn scaled_duration_ms(base_ms: f32, motion_enabled: bool, bright_style: bool) -> f32 {
    if !motion_enabled {
        return 0.0;
    }
    let scale = if bright_style {
        BRIGHT_MOTION_SCALE
    } else {
        1.0
    };
    (base_ms * scale).round().max(0.0)
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    1.0 - inv * inv * inv
}

pub fn lerp_f32(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t.clamp(0.0, 1.0)
}

pub fn switch_thumb_x(progress: f32) -> f32 {
    let start = SWITCH_THUMB_INSET;
    let end = SWITCH_WIDTH - SWITCH_THUMB_SIZE - SWITCH_THUMB_INSET;
    lerp_f32(start, end, progress)
}

pub fn lerp_rgb_to_rgba(from_rgb: u32, to_rgb: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let chan = |shift: u32| -> u32 {
        let a = ((from_rgb >> shift) & 0xFF) as f32;
        let b = ((to_rgb >> shift) & 0xFF) as f32;
        (a + (b - a) * t).round().clamp(0.0, 255.0) as u32
    };
    (chan(16) << 24) | (chan(8) << 16) | (chan(0) << 8) | 0xFF
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relative_luminance(rgb: u32) -> f32 {
        let chan = |shift: u32| -> f32 {
            let s = ((rgb >> shift) & 0xFF) as f32 / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * chan(16) + 0.7152 * chan(8) + 0.0722 * chan(0)
    }

    fn contrast_ratio(fg_rgb: u32, bg_rgb: u32) -> f32 {
        let l1 = relative_luminance(fg_rgb);
        let l2 = relative_luminance(bg_rgb);
        (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
    }

    #[test]
    fn responsive_geometry_at_640_900_1400_window_widths() {
        // 640px window -> body 359px, card inner 327px -> compact stacked layout.
        assert_eq!(settings_body_width(640.0), 359.0);
        assert_eq!(settings_card_inner_width(640.0), 327.0);
        let m640 =
            ShortcutRowMetrics::compute(settings_card_inner_width(640.0), 640.0, 140.0, true);
        assert!(m640.compact);
        assert_eq!(m640.text_width, 327.0);
        assert_eq!(m640.editor_width, 327.0);
        assert!(m640.pill_width + PILL_CLEAR_RESERVE <= m640.editor_width + 0.01);
        assert!(m640.min_row_height >= 73.0);

        // 900px window -> body 619px, card inner 587px -> horizontal layout.
        assert_eq!(settings_body_width(900.0), 619.0);
        assert_eq!(settings_card_inner_width(900.0), 587.0);
        let m900 = ShortcutRowMetrics::compute(settings_card_inner_width(900.0), 900.0, 60.0, true);
        assert!(!m900.compact);
        assert_eq!(m900.editor_width, 206.0);
        assert_eq!(m900.text_width, 587.0 - 206.0 - 18.0);
        assert_eq!(m900.pill_width, 86.0);
        assert_eq!(m900.pill_max_width, 178.0);
        assert!(m900.text_width + ROW_TEXT_EDITOR_GAP + m900.editor_width <= 587.01);

        // Long recording prompt clamps cleanly inside editor without covering clear button.
        let m900_long =
            ShortcutRowMetrics::compute(settings_card_inner_width(900.0), 900.0, 220.0, true);
        assert_eq!(m900_long.pill_width, 178.0);
        assert!(m900_long.pill_width + PILL_CLEAR_RESERVE <= m900_long.editor_width + 0.01);

        // 1400px window -> body 1119px, card inner 1087px -> horizontal layout.
        assert_eq!(settings_body_width(1400.0), 1119.0);
        assert_eq!(settings_card_inner_width(1400.0), 1087.0);
        let m1400 =
            ShortcutRowMetrics::compute(settings_card_inner_width(1400.0), 1400.0, 80.0, true);
        assert!(!m1400.compact);
        assert_eq!(m1400.text_width, 1087.0 - 206.0 - 18.0);
        assert_eq!(m1400.min_row_height, ROW_HEIGHT);
    }

    #[test]
    fn standalone_container_widths_640_900_1400() {
        for w in [640.0_f32, 900.0, 1400.0] {
            let m = ShortcutRowMetrics::compute(w - GROUP_CARD_PAD_X * 2.0, w, 100.0, true);
            assert!(m.pill_width >= PILL_MIN_WIDTH);
            assert!(m.pill_width + PILL_CLEAR_RESERVE <= m.editor_width + 0.01);
            assert_eq!(m.clear_width, CLEAR_BUTTON_WIDTH);
            assert!(reset_dialog_card_width(w) <= w);
            assert!(notice_width(w) <= w);
        }
        assert_eq!(reset_dialog_card_width(640.0), 460.0);
        assert_eq!(reset_dialog_card_width(300.0), 268.0);
        assert_eq!(notice_width(1400.0), 420.0);
        assert_eq!(notice_width(300.0), 260.0);
    }

    #[test]
    fn exact_palette_tokens_and_documented_contrast() {
        let dark = ShortcutPalette::for_theme(true);
        let light = ShortcutPalette::for_theme(false);
        assert_eq!(dark.error_rgb, 0xE4_6D_69);
        assert_eq!(light.error_rgb, 0xE4_6D_69);
        assert_eq!(dark.switch_on_rgb, 0x34_C7_59);
        assert_eq!(light.switch_on_rgb, 0x34_C7_59);
        assert_eq!(dark.accent_rgb, 0xB5_BD_C5);
        assert_eq!(light.accent_rgb, 0x58_63_6D);
        assert_eq!(dark.panel_rgba, 0x24_2C_35_98);
        assert_eq!(light.panel_rgba, 0xFF_FF_FF_AD);

        // Light active/hover pill (white on #58636d) comfortably passes WCAG AA.
        let light_pill_contrast = contrast_ratio(0xFF_FF_FF, light.accent_rgb);
        assert!(
            light_pill_contrast >= 4.5,
            "unexpected light pill contrast: {light_pill_contrast}"
        );
        // Dark active/hover pill in upstream QML (white on #b5bdc5) is ~1.88:1.
        // Assert exact observed band so any future owner-approved contrast fix updates deliberately.
        let dark_pill_contrast = contrast_ratio(0xFF_FF_FF, dark.accent_rgb);
        assert!(
            dark_pill_contrast < 2.1,
            "expected documented QML dark accent contrast: {dark_pill_contrast}"
        );
    }

    #[test]
    fn motion_curves_and_switch_thumb_bounds() {
        assert_eq!(scaled_duration_ms(150.0, false, false), 0.0);
        assert_eq!(scaled_duration_ms(150.0, true, false), 150.0);
        assert_eq!(scaled_duration_ms(150.0, true, true), 108.0);
        assert_eq!(switch_thumb_x(0.0), 2.0);
        assert_eq!(switch_thumb_x(1.0), 24.0);
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert!(ease_out_cubic(0.5) > 0.5);
        assert_eq!(lerp_rgb_to_rgba(0x00_00_00, 0xFF_FF_FF, 0.0), 0x00_00_00_FF);
        assert_eq!(lerp_rgb_to_rgba(0x00_00_00, 0xFF_FF_FF, 1.0), 0xFF_FF_FF_FF);
    }
}
