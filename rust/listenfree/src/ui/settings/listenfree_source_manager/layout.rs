//! Exact QML geometry, palette tokens, narrow-viewport layout math, and motion
//! tracks for ListenFree's original Source Manager dialog and summary card.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml`:
//!   - Summary card & trigger button: lines 960-1033
//!   - Modal backdrop, card, header, list, row delegate, import bar: lines 1375-1668
//! - `music_player_desktop/components/AppTheme.qml`: lines 79-114
//! - `music_player_desktop/components/SettingsCheckBox.qml`: lines 1-46
//! - `music_player_desktop/components/UiButton.qml`: lines 1-55
//!
//! Zero GPUI or external crate dependencies so this module compiles and runs
//! standalone under `rustc --edition=2024 --test -D warnings`.

use super::model::SourceManagerMotionStyle;

// ---------------------------------------------------------------------------
// Summary card geometry (`SettingsPage.qml:965-1032`)
// ---------------------------------------------------------------------------
pub const SUMMARY_SECTION_SPACING: f32 = 7.0;
pub const SUMMARY_SECTION_FONT_SIZE: f32 = 10.0;
pub const SUMMARY_SECTION_LETTER_SPACING: f32 = 0.3;
pub const SUMMARY_CARD_HEIGHT: f32 = 64.0;
pub const SUMMARY_CARD_RADIUS: f32 = 14.0;
pub const SUMMARY_CARD_BORDER_WIDTH: f32 = 1.0;
pub const SUMMARY_TEXT_LEFT_MARGIN: f32 = 16.0;
pub const SUMMARY_TEXT_RIGHT_GAP: f32 = 18.0;
pub const SUMMARY_TEXT_SPACING: f32 = 2.0;
pub const SUMMARY_TITLE_FONT_SIZE: f32 = 13.0;
pub const SUMMARY_DETAIL_FONT_SIZE: f32 = 10.0;
pub const SUMMARY_BUTTON_RIGHT_MARGIN: f32 = 16.0;
pub const SUMMARY_BUTTON_WIDTH: f32 = 94.0;
pub const SUMMARY_BUTTON_HEIGHT: f32 = 32.0;
pub const SUMMARY_BUTTON_RADIUS: f32 = 16.0;
pub const SUMMARY_BUTTON_BORDER_WIDTH: f32 = 1.0;
pub const SUMMARY_BUTTON_FONT_SIZE: f32 = 11.0;

// ---------------------------------------------------------------------------
// Modal card geometry (`SettingsPage.qml:1394-1452`)
// ---------------------------------------------------------------------------
pub const DIALOG_INSET_X_TOTAL: f32 = 80.0;
pub const DIALOG_INSET_Y_TOTAL: f32 = 60.0;
pub const DIALOG_MAX_WIDTH: f32 = 660.0;
pub const DIALOG_MAX_HEIGHT: f32 = 450.0;
pub const DIALOG_MIN_WIDTH: f32 = 240.0;
pub const DIALOG_MIN_HEIGHT: f32 = 180.0;
pub const DIALOG_CARD_RADIUS: f32 = 22.0;
pub const DIALOG_CARD_BORDER_WIDTH: f32 = 1.0;
pub const DIALOG_PAD_X: f32 = 24.0;
pub const DIALOG_TITLE_X: f32 = 24.0;
pub const DIALOG_TITLE_Y: f32 = 21.0;
pub const DIALOG_TITLE_FONT_SIZE: f32 = 21.0;
pub const DIALOG_SUBTITLE_X: f32 = 24.0;
pub const DIALOG_SUBTITLE_Y: f32 = 53.0;
pub const DIALOG_SUBTITLE_FONT_SIZE: f32 = 11.0;
pub const DIALOG_HEADER_TEXT_RIGHT_GAP: f32 = 12.0;

pub const CLOSE_BUTTON_RIGHT_MARGIN: f32 = 20.0;
pub const CLOSE_BUTTON_TOP_MARGIN: f32 = 18.0;
pub const CLOSE_BUTTON_SIZE: f32 = 34.0;
pub const CLOSE_BUTTON_RADIUS: f32 = 17.0;
pub const CLOSE_BUTTON_GLYPH_FONT_SIZE: f32 = 22.0;
pub const CLOSE_BUTTON_GLYPH: &str = "×";

pub const RECONNECT_BUTTON_GAP_TO_CLOSE: f32 = 12.0;
pub const UI_BUTTON_MIN_WIDTH: f32 = 76.0;
pub const UI_BUTTON_HEIGHT: f32 = 38.0;
pub const UI_BUTTON_RADIUS: f32 = 10.0;
pub const UI_BUTTON_BORDER_WIDTH: f32 = 1.0;
pub const UI_BUTTON_PAD_X: f32 = 14.0;
pub const UI_BUTTON_FONT_SIZE: f32 = 14.0;
pub const UI_BUTTON_PRESSED_SCALE: f32 = 0.97;
pub const UI_BUTTON_DISABLED_OPACITY: f32 = 0.48;
/// Estimated width of the `"重新连接"` / `"Reconnect"` `UiButton` for header text clipping math.
pub const RECONNECT_BUTTON_EST_WIDTH: f32 = 96.0;

// ---------------------------------------------------------------------------
// List surface & row delegate (`SettingsPage.qml:1454-1573`)
// ---------------------------------------------------------------------------
pub const LIST_SURFACE_TOP: f32 = 84.0;
pub const LIST_SURFACE_HEIGHT: f32 = 250.0;
pub const LIST_SURFACE_MIN_HEIGHT: f32 = 74.0;
pub const LIST_SURFACE_RADIUS: f32 = 15.0;
pub const LIST_SURFACE_BORDER_WIDTH: f32 = 1.0;
pub const LIST_INNER_MARGIN: f32 = 6.0;
pub const LIST_ITEM_SPACING: f32 = 2.0;

pub const ROW_HEIGHT: f32 = 74.0;
pub const ROW_STRIDE: f32 = ROW_HEIGHT + LIST_ITEM_SPACING; // 76.0
pub const ROW_RADIUS: f32 = 12.0;
pub const ROW_SELECTED_BORDER_WIDTH: f32 = 1.0;
pub const ROW_LEFT_MARGIN: f32 = 13.0;
pub const ROW_TOP_MARGIN: f32 = 7.0;
pub const ROW_BOTTOM_MARGIN: f32 = 7.0;
pub const ROW_TEXT_SPACING: f32 = 1.0;
pub const ROW_TEXT_RIGHT_GAP: f32 = 12.0;
pub const ROW_TITLE_FONT_SIZE: f32 = 13.0;
pub const ROW_META_FONT_SIZE: f32 = 10.0;
pub const ROW_DISABLED_OPACITY: f32 = 0.62;

pub const CHECKBOX_SIZE: f32 = 20.0;
pub const CHECKBOX_RADIUS: f32 = 5.0;
pub const CHECKBOX_BORDER_WIDTH: f32 = 1.0;
pub const CHECKBOX_FOCUS_BORDER_WIDTH: f32 = 2.0;
pub const CHECKBOX_CHECK_GLYPH: &str = "✓";
pub const CHECKBOX_CHECK_FONT_SIZE: f32 = 14.0;
pub const CHECKBOX_LABEL_GAP: f32 = 7.0;
pub const CHECKBOX_LABEL_FONT_SIZE: f32 = 10.0;
pub const CHECKBOX_OPACITY_HOVERED: f32 = 1.0;
pub const CHECKBOX_OPACITY_IDLE: f32 = 0.96;
pub const CHECKBOX_OPACITY_DISABLED: f32 = 0.48;

pub const ROW_AUTH_BADGE_FONT_SIZE: f32 = 10.0;
pub const ROW_AUTH_BUTTON_HEIGHT: f32 = 22.0;
pub const ROW_AUTH_BUTTON_MIN_WIDTH: f32 = 52.0;
pub const ROW_AUTH_BUTTON_PAD_X: f32 = 8.0;
pub const ROW_AUTH_BUTTON_RADIUS: f32 = 11.0;
pub const ROW_AUTH_BUTTON_RIGHT_GAP: f32 = 8.0;

pub const REMOVE_BUTTON_RIGHT_MARGIN: f32 = 12.0;
pub const REMOVE_BUTTON_SIZE: f32 = 34.0;
pub const REMOVE_BUTTON_RADIUS: f32 = 17.0;
pub const REMOVE_BUTTON_DISABLED_OPACITY: f32 = 0.3;

// Trash icon drawn with exact QML rectangles (`SettingsPage.qml:1552-1559`).
pub const TRASH_ICON_WIDTH: f32 = 15.0;
pub const TRASH_ICON_HEIGHT: f32 = 17.0;
pub const TRASH_BODY_RECT: SourceManagerRect = SourceManagerRect {
    x: 3.0,
    y: 4.0,
    width: 9.0,
    height: 11.0,
};
pub const TRASH_BODY_RADIUS: f32 = 2.0;
pub const TRASH_BODY_BORDER_WIDTH: f32 = 1.5;
pub const TRASH_LID_RECT: SourceManagerRect = SourceManagerRect {
    x: 2.0,
    y: 2.0,
    width: 11.0,
    height: 1.5,
};
pub const TRASH_LID_RADIUS: f32 = 1.0;
pub const TRASH_HANDLE_RECT: SourceManagerRect = SourceManagerRect {
    x: 5.0,
    y: 0.0,
    width: 5.0,
    height: 1.5,
};
pub const TRASH_HANDLE_RADIUS: f32 = 1.0;

// ---------------------------------------------------------------------------
// Import section (`SettingsPage.qml:1575-1666`)
// ---------------------------------------------------------------------------
pub const IMPORT_LABEL_X: f32 = 25.0;
pub const IMPORT_LABEL_TOP_GAP: f32 = 18.0;
pub const IMPORT_LABEL_FONT_SIZE: f32 = 10.0;
pub const IMPORT_LABEL_LETTER_SPACING: f32 = 0.3;
pub const IMPORT_ROW_TOP_GAP: f32 = 39.0;
pub const IMPORT_ROW_HEIGHT: f32 = 36.0;
pub const IMPORT_CONTROL_GAP: f32 = 9.0;
pub const IMPORT_FIELD_RADIUS: f32 = 10.0;
pub const IMPORT_FIELD_PAD_X: f32 = 12.0;
pub const IMPORT_FIELD_BORDER_WIDTH: f32 = 1.0;
pub const IMPORT_FIELD_FOCUS_BORDER_WIDTH: f32 = 2.0;
pub const IMPORT_FIELD_FONT_SIZE: f32 = 11.0;
pub const IMPORT_BUTTON_WIDTH: f32 = 86.0;
pub const IMPORT_BUTTON_HEIGHT: f32 = 36.0;
pub const IMPORT_BUTTON_RADIUS: f32 = 18.0;
pub const IMPORT_BUTTON_BORDER_WIDTH: f32 = 1.0;
pub const IMPORT_BUTTON_FONT_SIZE: f32 = 11.0;
pub const IMPORT_BUTTON_DISABLED_OPACITY: f32 = 0.45;
pub const IMPORT_BOTTOM_MARGIN_SINGLE: f32 = 41.0; // 450 - (84 + 250 + 39 + 36)
pub const IMPORT_WRAP_ROW_GAP: f32 = 8.0;
pub const IMPORT_FOOTER_HEIGHT_SINGLE: f32 = 116.0; // 450 - (84 + 250)
pub const IMPORT_FOOTER_HEIGHT_WRAPPED: f32 = 160.0; // extra 44px for second row
/// Minimum card width keeping single-row URL input >= 120px (`120 + 238 = 358`).
pub const IMPORT_SINGLE_ROW_MIN_CARD_WIDTH: f32 = 358.0;

/// Optional single-line status / error / invalid-selection strip inside the 41px bottom margin.
pub const FOOTER_NOTICE_TOP_GAP: f32 = 7.0;
pub const FOOTER_NOTICE_HEIGHT: f32 = 22.0;
pub const FOOTER_NOTICE_FONT_SIZE: f32 = 10.5;

// ---------------------------------------------------------------------------
// Motion durations & curves (`SettingsPage.qml`, `AppTheme.qml`, `UiButton.qml`)
// ---------------------------------------------------------------------------
pub const DIALOG_VISIBLE_THRESHOLD: f32 = 0.001;
pub const DIALOG_INITIAL_SCALE: f32 = 0.97; // SettingsPage.qml:1403
pub const DIALOG_SCALE_ANIM_MS: f32 = 180.0; // SettingsPage.qml:1404
pub const DIALOG_OPACITY_ANIM_MS: f32 = 180.0;
pub const ROW_COLOR_ANIM_MS: f32 = 90.0; // SettingsPage.qml:1491
pub const CHECKBOX_COLOR_ANIM_MS: f32 = 100.0; // SettingsCheckBox.qml:27
pub const SUMMARY_BUTTON_COLOR_ANIM_MS: f32 = 100.0; // SettingsPage.qml:1020
pub const UI_BUTTON_COLOR_ANIM_MS: f32 = 110.0; // UiButton.qml:21
pub const UI_BUTTON_SCALE_ANIM_MS: f32 = 100.0; // UiButton.qml:22

// ---------------------------------------------------------------------------
// Exact palette tokens (Qt `#AARRGGBB` -> GPUI `0xRRGGBBAA`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceManagerPalette {
    pub is_dark: bool,
    /// `SettingsPage.qml:1388`: dark `#96080d12`, light `#650f1b24`.
    pub scrim_rgba: u32,
    /// `SettingsPage.qml:1400`: dark `#f52b353e`, light `#f7ffffff`.
    pub card_bg_rgba: u32,
    /// `SettingsPage.qml:1402`: dark `#63717c`, light `#d8dde1`.
    pub card_border_rgb: u32,
    /// `SettingsPage.qml:197`: dark `#f2f5f7`, light `#25272a`.
    pub primary_text_rgb: u32,
    /// `SettingsPage.qml:198`: dark `#d0d8e2`, light `#465463`.
    pub secondary_text_rgb: u32,
    /// `SettingsPage.qml:199` / `AppTheme.qml:88`: dark `#b5bdc5`, light `#58636d`.
    /// NOTE: Matches QML verbatim; white `"✓"` over dark `#b5bdc5` has ~1.88:1 contrast
    /// and is documented for owner review rather than overridden silently.
    pub accent_rgb: u32,
    /// `SettingsPage.qml:1438`: dark `#22ffffff`, light `#0d000000`.
    pub close_hover_rgba: u32,
    /// `SettingsPage.qml:1464`: dark `#b4212a32`, light `#c8f5f6f7`.
    pub list_bg_rgba: u32,
    /// `SettingsPage.qml:1466`: dark `#47545f`, light `#dde1e4`.
    pub list_border_rgb: u32,
    /// `SettingsPage.qml:1485` / `AppTheme.qml:107`: dark `#30ffffff`, light `#22000000`.
    pub row_selected_rgba: u32,
    /// `SettingsPage.qml:1487`: dark `#16ffffff`, light `#0b000000`.
    pub row_hover_rgba: u32,
    /// `SettingsCheckBox.qml:24, 26`: unchecked box colors.
    pub checkbox_unchecked_bg_rgb: u32,
    pub checkbox_unchecked_border_rgb: u32,
    pub check_glyph_rgb: u32,
    /// `SettingsPage.qml:1550`: `#24ff5f57`.
    pub remove_hover_rgba: u32,
    /// `SettingsPage.qml:1556-1558`: dark `#ff9a96`, light `#c74452`.
    pub remove_glyph_rgb: u32,
    /// `SettingsPage.qml:1597, 1599`.
    pub url_field_bg_rgb: u32,
    pub url_field_border_rgb: u32,
    /// `SettingsPage.qml:1636-1638, 1660-1662, 1017-1019`.
    pub pill_btn_bg_rgb: u32,
    pub pill_btn_border_rgb: u32,
    pub pill_btn_hover_text_rgb: u32,
    /// `SettingsPage.qml:196, 981`: summary card.
    pub summary_panel_rgba: u32,
    pub summary_border_rgb: u32,
    /// `AppTheme.qml:89-92` (`UiButton.qml` reconnect button).
    pub action_surface_rgba: u32,
    pub action_hover_rgba: u32,
    pub action_pressed_rgba: u32,
    pub action_border_rgba: u32,
    /// Semantic error tint reused from `remove_glyph_rgb` / `UnavailableCard`.
    pub error_text_rgb: u32,
}

impl SourceManagerPalette {
    pub const fn for_theme(dark_mode: bool) -> Self {
        if dark_mode {
            Self {
                is_dark: true,
                scrim_rgba: 0x08_0D_12_96,                 // #96080d12
                card_bg_rgba: 0x2B_35_3E_F5,               // #f52b353e
                card_border_rgb: 0x63_71_7C,               // #63717c
                primary_text_rgb: 0xF2_F5_F7,              // #f2f5f7
                secondary_text_rgb: 0xD0_D8_E2,            // #d0d8e2
                accent_rgb: 0xB5_BD_C5,                    // #b5bdc5
                close_hover_rgba: 0xFF_FF_FF_22,           // #22ffffff
                list_bg_rgba: 0x21_2A_32_B4,               // #b4212a32
                list_border_rgb: 0x47_54_5F,               // #47545f
                row_selected_rgba: 0xFF_FF_FF_30,          // #30ffffff
                row_hover_rgba: 0xFF_FF_FF_16,             // #16ffffff
                checkbox_unchecked_bg_rgb: 0x46_51_5A,     // #46515a
                checkbox_unchecked_border_rgb: 0xB7_BB_C0, // #b7bbc0
                check_glyph_rgb: 0xFF_FF_FF,               // white
                remove_hover_rgba: 0xFF_5F_57_24,          // #24ff5f57
                remove_glyph_rgb: 0xFF_9A_96,              // #ff9a96
                url_field_bg_rgb: 0x35_41_4B,              // #35414b
                url_field_border_rgb: 0x59_65_6E,          // #59656e
                pill_btn_bg_rgb: 0x3B_47_51,               // #3b4751
                pill_btn_border_rgb: 0x59_65_6E,           // #59656e
                pill_btn_hover_text_rgb: 0xFF_FF_FF,       // white
                summary_panel_rgba: 0x24_2C_35_98,         // #98242c35
                summary_border_rgb: 0x46_51_5B,            // #46515b
                action_surface_rgba: 0xFF_FF_FF_24,        // #24ffffff
                action_hover_rgba: 0xFF_FF_FF_38,          // #38ffffff
                action_pressed_rgba: 0xFF_FF_FF_50,        // #50ffffff
                action_border_rgba: 0xFF_FF_FF_24,         // #24ffffff
                error_text_rgb: 0xFF_9A_96,                // #ff9a96
            }
        } else {
            Self {
                is_dark: false,
                scrim_rgba: 0x0F_1B_24_65,                 // #650f1b24
                card_bg_rgba: 0xFF_FF_FF_F7,               // #f7ffffff
                card_border_rgb: 0xD8_DD_E1,               // #d8dde1
                primary_text_rgb: 0x25_27_2A,              // #25272a
                secondary_text_rgb: 0x46_54_63,            // #465463
                accent_rgb: 0x58_63_6D,                    // #58636d
                close_hover_rgba: 0x00_00_00_0D,           // #0d000000
                list_bg_rgba: 0xF5_F6_F7_C8,               // #c8f5f6f7
                list_border_rgb: 0xDD_E1_E4,               // #dde1e4
                row_selected_rgba: 0x00_00_00_22,          // #22000000
                row_hover_rgba: 0x00_00_00_0B,             // #0b000000
                checkbox_unchecked_bg_rgb: 0xF7_F7_F8,     // #f7f7f8
                checkbox_unchecked_border_rgb: 0xB7_BB_C0, // #b7bbc0
                check_glyph_rgb: 0xFF_FF_FF,               // white
                remove_hover_rgba: 0xFF_5F_57_24,          // #24ff5f57
                remove_glyph_rgb: 0xC7_44_52,              // #c74452
                url_field_bg_rgb: 0xF8_FA_FB,              // #f8fafb
                url_field_border_rgb: 0xD5_D9_DD,          // #d5d9dd
                pill_btn_bg_rgb: 0xF8_FA_FB,               // #f8fafb
                pill_btn_border_rgb: 0xD5_DD_E2,           // #d5dde2
                pill_btn_hover_text_rgb: 0xFF_FF_FF,       // white
                summary_panel_rgba: 0xFF_FF_FF_AD,         // #adffffff
                summary_border_rgb: 0xE1_E1_E3,            // #e1e1e3
                action_surface_rgba: 0x60_6A_74_18,        // #18606a74
                action_hover_rgba: 0x60_6A_74_29,          // #29606a74
                action_pressed_rgba: 0x60_6A_74_40,        // #40606a74
                action_border_rgba: 0x60_6A_74_16,         // #16606a74
                error_text_rgb: 0xC7_44_52,                // #c74452
            }
        }
    }

    /// Opaque fallback RGB for the modal card until real shared backdrop blur exists.
    pub const fn card_opaque_rgba(self) -> u32 {
        self.card_bg_rgba | 0xFF
    }

    /// Exact list surface color composited over the opaque modal card RGB.
    pub const fn list_surface_opaque_rgba(self) -> u32 {
        (alpha_blend_rgb(self.card_bg_rgba >> 8, self.list_bg_rgba) << 8) | 0xFF
    }

    /// Exact target background RGBA for a source row (`selected > hovered > transparent`).
    pub const fn row_bg_rgba(self, selected: bool, hovered: bool) -> u32 {
        if selected {
            self.row_selected_rgba
        } else if hovered {
            self.row_hover_rgba
        } else {
            0x00_00_00_00
        }
    }

    /// Owner-approved system-blue selection color; the rest of the palette is unchanged.
    const fn checkbox_blue_rgb(self) -> u32 {
        if self.is_dark { 0x0a84ff } else { 0x007aff }
    }

    pub const fn checkbox_bg_rgba(self, checked: bool) -> u32 {
        let rgb = if checked {
            self.checkbox_blue_rgb()
        } else {
            self.checkbox_unchecked_bg_rgb
        };
        (rgb << 8) | 0xFF
    }

    pub const fn checkbox_border_rgb(self, checked: bool, focused: bool) -> u32 {
        if focused || checked {
            self.checkbox_blue_rgb()
        } else {
            self.checkbox_unchecked_border_rgb
        }
    }

    pub const fn pill_bg_rgba(self, enabled: bool, hovered: bool) -> u32 {
        let rgb = if enabled && hovered {
            self.accent_rgb
        } else {
            self.pill_btn_bg_rgb
        };
        (rgb << 8) | 0xFF
    }

    pub const fn pill_border_rgb(self, enabled: bool, hovered: bool) -> u32 {
        if enabled && hovered {
            self.accent_rgb
        } else {
            self.pill_btn_border_rgb
        }
    }

    pub const fn pill_text_rgb(self, enabled: bool, hovered: bool) -> u32 {
        if enabled && hovered {
            self.pill_btn_hover_text_rgb
        } else {
            self.primary_text_rgb
        }
    }

    pub const fn action_button_bg_rgba(self, hovered: bool, pressed: bool) -> u32 {
        if pressed {
            self.action_pressed_rgba
        } else if hovered {
            self.action_hover_rgba
        } else {
            self.action_surface_rgba
        }
    }
}

const fn alpha_blend_rgb(dst_rgb: u32, src_rgba: u32) -> u32 {
    let a = src_rgba & 0xFF;
    let inv = 255 - a;
    let dr = (dst_rgb >> 16) & 0xFF;
    let dg = (dst_rgb >> 8) & 0xFF;
    let db = dst_rgb & 0xFF;
    let sr = (src_rgba >> 24) & 0xFF;
    let sg = (src_rgba >> 16) & 0xFF;
    let sb = (src_rgba >> 8) & 0xFF;
    let r = (sr * a + dr * inv + 127) / 255;
    let g = (sg * a + dg * inv + 127) / 255;
    let b = (sb * a + db * inv + 127) / 255;
    (r << 16) | (g << 8) | b
}

// ---------------------------------------------------------------------------
// Geometry structures & layout calculators
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceManagerRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl SourceManagerRect {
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

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.width && py >= self.y && py < self.y + self.height
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceSummaryCardLayout {
    pub card: SourceManagerRect,
    pub text_x: f32,
    pub text_width: f32,
    pub button: SourceManagerRect,
}

/// Computes the exact SettingsPage summary card geometry (`SettingsPage.qml:975-1031`).
pub fn compute_summary_card_layout(container_width: f32) -> SourceSummaryCardLayout {
    let w = if container_width.is_finite() {
        container_width.max(0.0)
    } else {
        0.0
    };
    let card = SourceManagerRect::new(0.0, 0.0, w, SUMMARY_CARD_HEIGHT);
    let btn_w = SUMMARY_BUTTON_WIDTH.min((w - SUMMARY_BUTTON_RIGHT_MARGIN).max(0.0));
    let btn_x = (w - SUMMARY_BUTTON_RIGHT_MARGIN - btn_w).max(0.0);
    let btn_y = (SUMMARY_CARD_HEIGHT - SUMMARY_BUTTON_HEIGHT) * 0.5;
    let button = SourceManagerRect::new(btn_x, btn_y, btn_w, SUMMARY_BUTTON_HEIGHT);
    let text_x = SUMMARY_TEXT_LEFT_MARGIN;
    let text_width = (btn_x - SUMMARY_TEXT_RIGHT_GAP - text_x).max(0.0);
    SourceSummaryCardLayout {
        card,
        text_x,
        text_width,
        button,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceRowLayout {
    pub width: f32,
    pub height: f32,
    pub text_x: f32,
    pub text_y: f32,
    pub text_width: f32,
    pub checkbox: SourceManagerRect,
    pub checkbox_label_x: f32,
    pub auth_button: Option<SourceManagerRect>,
    pub remove_button: SourceManagerRect,
}

/// Computes element placement inside a single `74px` source row (`SettingsPage.qml:1477-1571`).
pub fn compute_row_layout(row_width: f32, show_auth_button: bool) -> SourceRowLayout {
    let w = if row_width.is_finite() {
        row_width.max(0.0)
    } else {
        0.0
    };
    let remove_x = (w - REMOVE_BUTTON_RIGHT_MARGIN - REMOVE_BUTTON_SIZE).max(0.0);
    let remove_y = (ROW_HEIGHT - REMOVE_BUTTON_SIZE) * 0.5;
    let remove_button = SourceManagerRect::new(remove_x, remove_y, REMOVE_BUTTON_SIZE, REMOVE_BUTTON_SIZE);
    let text_width = (remove_x - ROW_TEXT_RIGHT_GAP - ROW_LEFT_MARGIN).max(0.0);
    let cb_y = ROW_HEIGHT - ROW_BOTTOM_MARGIN - CHECKBOX_SIZE;
    let checkbox = SourceManagerRect::new(ROW_LEFT_MARGIN, cb_y, CHECKBOX_SIZE, CHECKBOX_SIZE);
    let auth_button = if show_auth_button {
        let auth_w = ROW_AUTH_BUTTON_MIN_WIDTH;
        let auth_x = (remove_x - ROW_AUTH_BUTTON_RIGHT_GAP - auth_w).max(checkbox.right() + 12.0);
        let auth_y = cb_y + (CHECKBOX_SIZE - ROW_AUTH_BUTTON_HEIGHT) * 0.5;
        Some(SourceManagerRect::new(
            auth_x,
            auth_y,
            auth_w,
            ROW_AUTH_BUTTON_HEIGHT,
        ))
    } else {
        None
    };

    SourceRowLayout {
        width: w,
        height: ROW_HEIGHT,
        text_x: ROW_LEFT_MARGIN,
        text_y: ROW_TOP_MARGIN,
        text_width,
        checkbox,
        checkbox_label_x: checkbox.right() + CHECKBOX_LABEL_GAP,
        auth_button,
        remove_button,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceManagerDialogLayout {
    pub viewport_width: f32,
    pub viewport_height: f32,
    /// Card bounds centered inside the viewport (relative to overlay origin).
    pub card: SourceManagerRect,
    /// True when card width fell below `IMPORT_SINGLE_ROW_MIN_CARD_WIDTH` (358px).
    pub import_wrapped: bool,
    /// Max width available for header title & subtitle without colliding with buttons.
    pub header_text_width: f32,
    pub close_button: SourceManagerRect,
    /// Present when `capabilities.host_available` is true (`SettingsPage.qml:1450`).
    pub reconnect_button: Option<SourceManagerRect>,
    pub list_surface: SourceManagerRect,
    pub list_inner: SourceManagerRect,
    pub row_width: f32,
    pub import_label_x: f32,
    pub import_label_y: f32,
    pub url_field: SourceManagerRect,
    pub online_import_button: SourceManagerRect,
    pub local_import_button: SourceManagerRect,
    pub footer_notice: Option<SourceManagerRect>,
    /// True when the viewport is too short for header + min list + footer without scrolling.
    pub requires_card_scroll: bool,
    /// Total inner content height used when `requires_card_scroll` is true.
    pub content_height: f32,
}

/// Computes the exact centered dialog dimensions (`min(w-80, 660)`, `min(h-60, 450)`)
/// matching `SettingsPage.qml:1395-1398`, with graceful clamping on ultra-narrow viewports.
pub fn dialog_card_width(viewport_width: f32) -> f32 {
    if !viewport_width.is_finite() || viewport_width <= 0.0 {
        return DIALOG_MAX_WIDTH;
    }
    let min_w = DIALOG_MIN_WIDTH.min(viewport_width);
    (viewport_width - DIALOG_INSET_X_TOTAL)
        .min(DIALOG_MAX_WIDTH)
        .max(min_w)
}

pub fn dialog_card_height(viewport_height: f32) -> f32 {
    if !viewport_height.is_finite() || viewport_height <= 0.0 {
        return DIALOG_MAX_HEIGHT;
    }
    let min_h = DIALOG_MIN_HEIGHT.min(viewport_height);
    (viewport_height - DIALOG_INSET_Y_TOTAL)
        .min(DIALOG_MAX_HEIGHT)
        .max(min_h)
}

/// Computes complete dialog geometry in card-local coordinates (except `card`,
/// which is centered in viewport coordinates).
pub fn compute_dialog_layout(
    viewport_width: f32,
    viewport_height: f32,
    host_available: bool,
    show_footer_notice: bool,
) -> SourceManagerDialogLayout {
    let vw = if viewport_width.is_finite() && viewport_width > 0.0 {
        viewport_width
    } else {
        DIALOG_MAX_WIDTH + DIALOG_INSET_X_TOTAL
    };
    let vh = if viewport_height.is_finite() && viewport_height > 0.0 {
        viewport_height
    } else {
        DIALOG_MAX_HEIGHT + DIALOG_INSET_Y_TOTAL
    };

    let card_w = dialog_card_width(vw);
    let card_h = dialog_card_height(vh);
    let card = SourceManagerRect::new(
        (vw - card_w) * 0.5,
        (vh - card_h) * 0.5,
        card_w,
        card_h,
    );

    let close_x = (card_w - CLOSE_BUTTON_RIGHT_MARGIN - CLOSE_BUTTON_SIZE).max(0.0);
    let close_button = SourceManagerRect::new(
        close_x,
        CLOSE_BUTTON_TOP_MARGIN,
        CLOSE_BUTTON_SIZE,
        CLOSE_BUTTON_SIZE,
    );

    let reconnect_button = if host_available {
        let rec_w = RECONNECT_BUTTON_EST_WIDTH;
        let rec_x = (close_x - RECONNECT_BUTTON_GAP_TO_CLOSE - rec_w).max(DIALOG_TITLE_X);
        let rec_y = CLOSE_BUTTON_TOP_MARGIN + (CLOSE_BUTTON_SIZE - UI_BUTTON_HEIGHT) * 0.5;
        Some(SourceManagerRect::new(rec_x, rec_y, rec_w, UI_BUTTON_HEIGHT))
    } else {
        None
    };

    let right_limit = reconnect_button.map_or(close_x, |r| r.x);
    let header_text_width = (right_limit - DIALOG_HEADER_TEXT_RIGHT_GAP - DIALOG_TITLE_X).max(0.0);

    let import_wrapped = card_w < IMPORT_SINGLE_ROW_MIN_CARD_WIDTH;
    let footer_h = if import_wrapped {
        IMPORT_FOOTER_HEIGHT_WRAPPED
    } else {
        IMPORT_FOOTER_HEIGHT_SINGLE
    };
    let ideal_min_content_h = LIST_SURFACE_TOP + LIST_SURFACE_MIN_HEIGHT + footer_h;
    let requires_card_scroll = card_h < ideal_min_content_h;

    let list_h = if card_h >= LIST_SURFACE_TOP + LIST_SURFACE_HEIGHT + footer_h && !import_wrapped {
        LIST_SURFACE_HEIGHT
    } else if requires_card_scroll {
        LIST_SURFACE_MIN_HEIGHT
    } else {
        (card_h - LIST_SURFACE_TOP - footer_h)
            .clamp(LIST_SURFACE_MIN_HEIGHT, LIST_SURFACE_HEIGHT)
    };

    let content_height = LIST_SURFACE_TOP + list_h + footer_h;
    let list_w = (card_w - DIALOG_PAD_X * 2.0).max(0.0);
    let list_surface = SourceManagerRect::new(DIALOG_PAD_X, LIST_SURFACE_TOP, list_w, list_h);
    let list_inner = SourceManagerRect::new(
        DIALOG_PAD_X + LIST_INNER_MARGIN,
        LIST_SURFACE_TOP + LIST_INNER_MARGIN,
        (list_w - LIST_INNER_MARGIN * 2.0).max(0.0),
        (list_h - LIST_INNER_MARGIN * 2.0).max(0.0),
    );
    let row_width = list_inner.width;

    let import_label_y = list_surface.bottom() + IMPORT_LABEL_TOP_GAP;
    let row1_y = list_surface.bottom() + IMPORT_ROW_TOP_GAP;

    let (url_field, online_import_button, local_import_button) = if import_wrapped {
        let field_w = (card_w - DIALOG_PAD_X * 2.0).max(0.0);
        let url_field =
            SourceManagerRect::new(DIALOG_PAD_X, row1_y, field_w, IMPORT_ROW_HEIGHT);
        let row2_y = row1_y + IMPORT_ROW_HEIGHT + IMPORT_WRAP_ROW_GAP;
        let local_x = (card_w - DIALOG_PAD_X - IMPORT_BUTTON_WIDTH).max(DIALOG_PAD_X);
        let online_x =
            (local_x - IMPORT_CONTROL_GAP - IMPORT_BUTTON_WIDTH).max(DIALOG_PAD_X);
        (
            url_field,
            SourceManagerRect::new(
                online_x,
                row2_y,
                IMPORT_BUTTON_WIDTH,
                IMPORT_BUTTON_HEIGHT,
            ),
            SourceManagerRect::new(
                local_x,
                row2_y,
                IMPORT_BUTTON_WIDTH,
                IMPORT_BUTTON_HEIGHT,
            ),
        )
    } else {
        let local_x = card_w - DIALOG_PAD_X - IMPORT_BUTTON_WIDTH;
        let online_x = local_x - IMPORT_CONTROL_GAP - IMPORT_BUTTON_WIDTH;
        let field_w = (online_x - IMPORT_CONTROL_GAP - DIALOG_PAD_X).max(0.0);
        (
            SourceManagerRect::new(DIALOG_PAD_X, row1_y, field_w, IMPORT_ROW_HEIGHT),
            SourceManagerRect::new(
                online_x,
                row1_y,
                IMPORT_BUTTON_WIDTH,
                IMPORT_BUTTON_HEIGHT,
            ),
            SourceManagerRect::new(
                local_x,
                row1_y,
                IMPORT_BUTTON_WIDTH,
                IMPORT_BUTTON_HEIGHT,
            ),
        )
    };

    let footer_notice = if show_footer_notice {
        let notice_y = local_import_button.bottom() + FOOTER_NOTICE_TOP_GAP;
        let notice_w = (card_w - DIALOG_PAD_X * 2.0).max(0.0);
        Some(SourceManagerRect::new(
            DIALOG_PAD_X,
            notice_y,
            notice_w,
            FOOTER_NOTICE_HEIGHT,
        ))
    } else {
        None
    };

    SourceManagerDialogLayout {
        viewport_width: vw,
        viewport_height: vh,
        card,
        import_wrapped,
        header_text_width,
        close_button,
        reconnect_button,
        list_surface,
        list_inner,
        row_width,
        import_label_x: IMPORT_LABEL_X,
        import_label_y,
        url_field,
        online_import_button,
        local_import_button,
        footer_notice,
        requires_card_scroll,
        content_height,
    }
}

// ---------------------------------------------------------------------------
// Motion curves & interruptible tracks (`AppTheme.qml:80-86`, `SettingsPage.qml:1404`)
// ---------------------------------------------------------------------------

/// `AppTheme.duration(baseMs)`: `0` when reduced motion is enabled.
pub fn effective_duration_ms(
    base_ms: f32,
    reduced_motion: bool,
    style: SourceManagerMotionStyle,
) -> f32 {
    if reduced_motion || base_ms <= 0.0 || !base_ms.is_finite() {
        0.0
    } else {
        (base_ms * style.scale()).round().max(0.0)
    }
}

/// Qt `Easing.OutCubic`.
pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScalarTrack {
    pub value: f32,
    start: f32,
    target: f32,
    start_ms: f64,
    duration_ms: f32,
    animating: bool,
}

impl ScalarTrack {
    pub const fn settled(value: f32) -> Self {
        Self {
            value,
            start: value,
            target: value,
            start_ms: 0.0,
            duration_ms: 0.0,
            animating: false,
        }
    }

    pub fn retarget(&mut self, target: f32, now_ms: f64, duration_ms: f32) {
        if (self.target - target).abs() <= f32::EPSILON && (self.animating || (self.value - target).abs() <= f32::EPSILON) {
            if duration_ms <= 0.0 {
                self.value = target;
                self.start = target;
                self.animating = false;
            }
            return;
        }
        if duration_ms <= 0.0 {
            self.value = target;
            self.start = target;
            self.target = target;
            self.duration_ms = 0.0;
            self.animating = false;
            return;
        }
        // Reverse/interrupt smoothly from the current animated value.
        self.start = self.value;
        self.target = target;
        self.start_ms = now_ms;
        self.duration_ms = duration_ms;
        self.animating = (self.start - self.target).abs() > 0.0005;
        if !self.animating {
            self.value = target;
        }
    }

    pub fn advance(&mut self, now_ms: f64) -> (f32, bool) {
        if !self.animating {
            return (self.value, false);
        }
        if self.duration_ms <= 0.0 {
            self.value = self.target;
            self.animating = false;
            return (self.value, false);
        }
        let elapsed = (now_ms - self.start_ms).max(0.0) as f32;
        let t = (elapsed / self.duration_ms).clamp(0.0, 1.0);
        let eased = ease_out_cubic(t);
        self.value = self.start + (self.target - self.start) * eased;
        if t >= 1.0 {
            self.value = self.target;
            self.animating = false;
        }
        (self.value, self.animating)
    }

    pub const fn is_animating(&self) -> bool {
        self.animating
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorTrack {
    pub current: u32,
    start: u32,
    target: u32,
    start_ms: f64,
    duration_ms: f32,
    animating: bool,
}

impl ColorTrack {
    pub const fn settled(rgba: u32) -> Self {
        Self {
            current: rgba,
            start: rgba,
            target: rgba,
            start_ms: 0.0,
            duration_ms: 0.0,
            animating: false,
        }
    }

    pub fn retarget(&mut self, target: u32, now_ms: f64, duration_ms: f32) {
        if self.target == target && (self.animating || self.current == target) {
            if duration_ms <= 0.0 {
                self.current = target;
                self.start = target;
                self.animating = false;
            }
            return;
        }
        if duration_ms <= 0.0 || self.current == target {
            self.current = target;
            self.start = target;
            self.target = target;
            self.duration_ms = 0.0;
            self.animating = false;
            return;
        }
        self.start = self.current;
        self.target = target;
        self.start_ms = now_ms;
        self.duration_ms = duration_ms;
        self.animating = true;
    }

    pub fn advance(&mut self, now_ms: f64) -> (u32, bool) {
        if !self.animating {
            return (self.current, false);
        }
        if self.duration_ms <= 0.0 {
            self.current = self.target;
            self.animating = false;
            return (self.current, false);
        }
        let elapsed = (now_ms - self.start_ms).max(0.0) as f32;
        let t = (elapsed / self.duration_ms).clamp(0.0, 1.0);
        self.current = lerp_rgba(self.start, self.target, t);
        if t >= 1.0 {
            self.current = self.target;
            self.animating = false;
        }
        (self.current, self.animating)
    }

    pub const fn is_animating(&self) -> bool {
        self.animating
    }
}

fn lerp_rgba(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |shift: u32| -> u32 {
        let av = ((a >> shift) & 0xFF) as f32;
        let bv = ((b >> shift) & 0xFF) as f32;
        (av + (bv - av) * t).round().clamp(0.0, 255.0) as u32
    };
    (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialogMotionFrame {
    pub scale: f32,
    pub opacity: f32,
    pub visible: bool,
    pub animating: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct DialogMotion {
    open: bool,
    scale: ScalarTrack,
    opacity: ScalarTrack,
}

impl DialogMotion {
    pub const fn new_closed() -> Self {
        Self {
            open: false,
            scale: ScalarTrack::settled(DIALOG_INITIAL_SCALE),
            opacity: ScalarTrack::settled(0.0),
        }
    }

    pub fn set_open(
        &mut self,
        open: bool,
        now_ms: f64,
        reduced_motion: bool,
        style: SourceManagerMotionStyle,
    ) {
        let scale_dur = effective_duration_ms(DIALOG_SCALE_ANIM_MS, reduced_motion, style);
        let opacity_dur = effective_duration_ms(DIALOG_OPACITY_ANIM_MS, reduced_motion, style);
        let target_scale = if open { 1.0 } else { DIALOG_INITIAL_SCALE };
        let target_opacity = if open { 1.0 } else { 0.0 };
        self.open = open;
        self.scale.retarget(target_scale, now_ms, scale_dur);
        self.opacity.retarget(target_opacity, now_ms, opacity_dur);
    }

    pub fn advance(&mut self, now_ms: f64) -> DialogMotionFrame {
        let (scale, sc_anim) = self.scale.advance(now_ms);
        let (opacity, op_anim) = self.opacity.advance(now_ms);
        let animating = sc_anim || op_anim;
        let visible = self.open || opacity > DIALOG_VISIBLE_THRESHOLD;
        DialogMotionFrame {
            scale,
            opacity,
            visible,
            animating,
        }
    }

    pub const fn is_visible(&self) -> bool {
        self.open || self.opacity.value > DIALOG_VISIBLE_THRESHOLD
    }

    pub const fn is_animating(&self) -> bool {
        self.scale.is_animating() || self.opacity.is_animating()
    }
}
