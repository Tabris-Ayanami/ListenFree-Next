//! Exact QML geometry, palette tokens, responsive clamping, and motion tracks
//! for ListenFree's original `accountCookieDialog`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml`:
//!   - Dialog & password input: lines 1283-1373
//!   - Notice pill styling: lines 1268-1281
//!   - Page color tokens: lines 194-199
//! - `music_player_desktop/components/AlertDialog.qml`: lines 1-174
//! - `music_player_desktop/components/UiButton.qml`: lines 1-56
//! - `music_player_desktop/components/GlassSurface.qml`: lines 1-94
//! - `music_player_desktop/components/AppTheme.qml`: lines 79-114
//!
//! Zero GPUI or external crate dependencies so this module compiles and runs
//! standalone under `rustc --edition=2024 --test -D warnings`.

use super::model::AccountCookieMotionStyle;

// ---------------------------------------------------------------------------
// AlertDialog & card geometry (`AlertDialog.qml:49-71`, `SettingsPage.qml:1283`)
// ---------------------------------------------------------------------------
pub const DIALOG_CARD_WIDTH: f32 = 460.0;
pub const DIALOG_CARD_MIN_HEIGHT: f32 = 218.0;
pub const DIALOG_CARD_RADIUS: f32 = 22.0;
pub const DIALOG_CARD_BORDER_WIDTH: f32 = 1.0;
pub const DIALOG_CARD_PAD: f32 = 24.0;
pub const DIALOG_COLUMN_SPACING: f32 = 12.0;
pub const DIALOG_SHADOW_OPACITY: f32 = 0.28;
pub const DIALOG_SHADOW_OFFSET_Y: f32 = 7.0;
/// Responsive safety margin used only when the viewport is narrower than
/// `DIALOG_CARD_WIDTH + 2 * DIALOG_VIEWPORT_MARGIN_X` (`492px`).
pub const DIALOG_VIEWPORT_MARGIN_X: f32 = 16.0;
pub const DIALOG_VIEWPORT_MARGIN_Y: f32 = 16.0;
pub const DIALOG_MIN_RESPONSIVE_WIDTH: f32 = 240.0;

// Header text (`AlertDialog.qml:73-91`)
pub const DIALOG_TITLE_FONT_SIZE: f32 = 21.0;
pub const DIALOG_TITLE_LINE_HEIGHT: f32 = 28.0;
pub const DIALOG_MESSAGE_FONT_SIZE: f32 = 12.0;
pub const DIALOG_MESSAGE_LINE_HEIGHT_FACTOR: f32 = 1.25;
pub const DIALOG_MESSAGE_LINE_HEIGHT: f32 =
    DIALOG_MESSAGE_FONT_SIZE * DIALOG_MESSAGE_LINE_HEIGHT_FACTOR; // 15.0

// ---------------------------------------------------------------------------
// Custom content: password field & Paste button (`SettingsPage.qml:1296-1351`)
// ---------------------------------------------------------------------------
pub const CONTENT_SPACING: f32 = 12.0;
pub const INPUT_HEIGHT: f32 = 48.0;
pub const INPUT_RADIUS: f32 = 12.0;
pub const INPUT_PAD_X: f32 = 14.0;
pub const INPUT_BORDER_WIDTH: f32 = 1.0;
pub const INPUT_FOCUS_BORDER_WIDTH: f32 = 2.0;
pub const INPUT_FONT_SIZE: f32 = 12.0;
pub const INPUT_LINE_HEIGHT: f32 = 18.0;
pub const PASSWORD_MASK_CHAR: char = '\u{2022}'; // "•"
pub const PASSWORD_MASK_STR: &str = "\u{2022}";
pub const INPUT_SELECTION_RGBA: u32 = 0x6B74_7D58; // #586b747d (SettingsPage.qml:1318)
pub const INPUT_SELECTED_TEXT_LIGHT_RGB: u32 = 0x16_232D; // SettingsPage.qml:1319
pub const INPUT_SELECTED_TEXT_DARK_RGB: u32 = 0xFF_FFFF;

// Button row (`AlertDialog.qml:154-170`, `UiButton.qml:13-53`)
pub const BUTTON_ROW_EXTRA_SPACER_HEIGHT: f32 = 2.0;
pub const BUTTON_ROW_GAP_FROM_CONTENT: f32 =
    DIALOG_COLUMN_SPACING + BUTTON_ROW_EXTRA_SPACER_HEIGHT + DIALOG_COLUMN_SPACING; // 26.0
pub const BUTTON_ROW_SPACING: f32 = 10.0;
pub const UI_BUTTON_MIN_WIDTH: f32 = 76.0;
pub const UI_BUTTON_HEIGHT: f32 = 38.0;
pub const UI_BUTTON_RADIUS: f32 = 10.0;
pub const UI_BUTTON_BORDER_WIDTH: f32 = 1.0;
pub const UI_BUTTON_PAD_X: f32 = 14.0;
pub const UI_BUTTON_FONT_SIZE: f32 = 14.0;
pub const UI_BUTTON_PRESSED_SCALE: f32 = 0.97;
pub const UI_BUTTON_DISABLED_OPACITY: f32 = 0.45; // SettingsPage.qml:1344

// Inline notice pill (`SettingsPage.qml:1268-1281`)
pub const NOTICE_PILL_HEIGHT: f32 = 42.0;
pub const NOTICE_PILL_RADIUS: f32 = 14.0;
pub const NOTICE_PILL_BORDER_WIDTH: f32 = 1.0;
pub const NOTICE_PILL_FONT_SIZE: f32 = 12.0;
pub const NOTICE_PILL_PAD_X: f32 = 14.0;

// ---------------------------------------------------------------------------
// Motion timing (`AlertDialog.qml:22, 32-34, 60-62`, `UiButton.qml:21-22`)
// ---------------------------------------------------------------------------
pub const DIALOG_OPACITY_ANIM_MS: u64 = 160;
pub const DIALOG_SCALE_ANIM_MS: u64 = 210;
pub const DIALOG_INITIAL_SCALE: f32 = 0.96;
pub const DIALOG_VISIBLE_EPSILON: f32 = 0.001;
pub const UI_BUTTON_COLOR_ANIM_MS: u64 = 110;
pub const UI_BUTTON_SCALE_ANIM_MS: u64 = 100;
pub const BRIGHT_MOTION_SCALE: f32 = 0.72;

// ---------------------------------------------------------------------------
// Palette tokens (`AppTheme.qml:88-114`, `SettingsPage.qml:197-199, 1276-1335`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccountCookiePalette {
    pub dark_mode: bool,
    pub accent_rgb: u32,
    pub scrim_rgba: u32,
    pub content_bg_rgb: u32,
    pub card_strong_rgba: u32,
    pub card_border_rgba: u32,
    pub shadow_rgba: u32,
    pub dialog_title_rgb: u32,
    pub dialog_message_rgb: u32,
    pub page_primary_text_rgb: u32,
    pub page_secondary_text_rgb: u32,
    pub input_bg_rgb: u32,
    pub input_border_rgb: u32,
    pub input_selection_rgba: u32,
    pub input_selected_text_rgb: u32,
    pub action_surface_rgba: u32,
    pub action_hover_rgba: u32,
    pub action_pressed_rgba: u32,
    pub action_border_rgba: u32,
    pub button_text_rgb: u32,
    pub notice_bg_rgba: u32,
    pub notice_border_rgb: u32,
}

impl AccountCookiePalette {
    pub const fn light() -> Self {
        Self {
            dark_mode: false,
            accent_rgb: 0x58_636D,          // AppTheme.accent (light)
            scrim_rgba: 0x1319_1D5C,          // #5c13191d
            content_bg_rgb: 0xEE_F1F3,        // AppTheme.contentBackground (light)
            card_strong_rgba: 0xFFFF_FFF2,    // #f2ffffff
            card_border_rgba: 0xFFFF_FF8F,    // #8fffffff
            shadow_rgba: 0x0000_0026,         // GlassSurface light shadow base
            dialog_title_rgb: 0x20_262B,      // AppTheme.textPrimary (light)
            dialog_message_rgb: 0x68_747C,    // AppTheme.textSecondary (light)
            page_primary_text_rgb: 0x25_272A, // SettingsPage.primaryText (light)
            page_secondary_text_rgb: 0x46_5463, // SettingsPage.secondaryText (light)
            input_bg_rgb: 0xF7_F9FA,          // SettingsPage.qml:1305
            input_border_rgb: 0xD5_D9DD,      // SettingsPage.qml:1309
            input_selection_rgba: INPUT_SELECTION_RGBA,
            input_selected_text_rgb: INPUT_SELECTED_TEXT_LIGHT_RGB,
            action_surface_rgba: 0x606A_7418, // #18606a74
            action_hover_rgba: 0x606A_7429,   // #29606a74
            action_pressed_rgba: 0x606A_7440, // #40606a74
            action_border_rgba: 0x606A_7416,  // #16606a74
            button_text_rgb: 0x20_262B,       // AppTheme.textPrimary (light)
            notice_bg_rgba: 0xFFFF_FFF4,      // #f4ffffff (SettingsPage.qml:1276)
            notice_border_rgb: 0xD6_E0E5,     // SettingsPage.qml:1278
        }
    }

    pub const fn dark() -> Self {
        Self {
            dark_mode: true,
            accent_rgb: 0xB5_BDC5,          // AppTheme.accent (dark)
            scrim_rgba: 0x1015_1986,          // #86101519
            content_bg_rgb: 0x1D_242B,        // AppTheme.contentBackground (dark)
            card_strong_rgba: 0x2D37_40F0,    // #f02d3740
            card_border_rgba: 0xFFFF_FF56,    // #56ffffff
            shadow_rgba: 0x0000_0052,         // GlassSurface dark shadow base
            dialog_title_rgb: 0xF3_F6F8,      // AppTheme.textPrimary (dark)
            dialog_message_rgb: 0xBD_C6CD,    // AppTheme.textSecondary (dark)
            page_primary_text_rgb: 0xF2_F5F7, // SettingsPage.primaryText (dark)
            page_secondary_text_rgb: 0xD0_D8E2, // SettingsPage.secondaryText (dark)
            input_bg_rgb: 0x35_414B,          // SettingsPage.qml:1305
            input_border_rgb: 0x59_656E,      // SettingsPage.qml:1309
            input_selection_rgba: INPUT_SELECTION_RGBA,
            input_selected_text_rgb: INPUT_SELECTED_TEXT_DARK_RGB,
            action_surface_rgba: 0xFFFF_FF24, // #24ffffff
            action_hover_rgba: 0xFFFF_FF38,   // #38ffffff
            action_pressed_rgba: 0xFFFF_FF50, // #50ffffff
            action_border_rgba: 0xFFFF_FF24,  // #24ffffff
            button_text_rgb: 0xF3_F6F8,       // AppTheme.textPrimary (dark)
            notice_bg_rgba: 0x3542_4CEC,      // #ec35424c (SettingsPage.qml:1276)
            notice_border_rgb: 0x59_656F,     // SettingsPage.qml:1278
        }
    }

    pub const fn for_theme(dark_mode: bool) -> Self {
        if dark_mode {
            Self::dark()
        } else {
            Self::light()
        }
    }

    /// Opaque RGB composited fallback for `cardStrong` over `contentBackground`,
    /// preventing sharp text ghosting behind the modal until shared backdrop
    /// sampling / Liquid Glass is wired.
    pub const fn card_opaque_rgba(self) -> u32 {
        (alpha_blend_rgb(self.content_bg_rgb, self.card_strong_rgba) << 8) | 0xFF
    }

    /// Hairline card edge with GlassSurface's `edgeColor.a * 0.55` multiplier
    /// (`GlassSurface.qml:87`).
    pub const fn card_edge_rgba(self) -> u32 {
        let rgb = self.card_border_rgba >> 8;
        let a = self.card_border_rgba & 0xFF;
        let scaled_a = (a * 55 + 50) / 100;
        (rgb << 8) | scaled_a
    }

    pub const fn input_border_color_rgb(self, focused: bool) -> u32 {
        if focused {
            self.accent_rgb
        } else {
            self.input_border_rgb
        }
    }

    pub const fn input_border_width(focused: bool) -> f32 {
        if focused {
            INPUT_FOCUS_BORDER_WIDTH
        } else {
            INPUT_BORDER_WIDTH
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
// Geometry math (`AlertDialog.qml`, `SettingsPage.qml:1283-1351`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccountCookieRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl AccountCookieRect {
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
pub struct AccountCookieDialogLayout {
    pub card: AccountCookieRect,
    pub content_width: f32,
    pub title_y: f32,
    pub message_y: f32,
    pub message_height: f32,
    pub input_rect: AccountCookieRect,
    pub input_text_rect: AccountCookieRect,
    pub paste_button: AccountCookieRect,
    pub notice_rect: Option<AccountCookieRect>,
    pub cancel_button: Option<AccountCookieRect>,
    pub save_button: AccountCookieRect,
    pub requires_card_scroll: bool,
    pub inner_card_height: f32,
}

pub fn dialog_card_width(viewport_width: f32) -> f32 {
    let vw = finite_non_negative(viewport_width);
    let available = (vw - DIALOG_VIEWPORT_MARGIN_X * 2.0).max(0.0);
    if available >= DIALOG_CARD_WIDTH {
        DIALOG_CARD_WIDTH
    } else {
        available.max(DIALOG_MIN_RESPONSIVE_WIDTH.min(vw))
    }
}

/// Estimates wrapped text height conservatively in pure logic for layout tests
/// and `DIALOG_CARD_MIN_HEIGHT` clamping. Runtime GPUI still wraps natively.
pub fn estimate_wrapped_lines(text: &str, max_width: f32, font_size: f32) -> usize {
    if text.is_empty() {
        return 0;
    }
    let w = max_width.max(font_size.max(1.0));
    let mut lines = 1usize;
    let mut line_width = 0.0_f32;
    for ch in text.chars() {
        if ch == '\n' {
            lines += 1;
            line_width = 0.0;
            continue;
        }
        let adv = if ch.is_ascii() {
            font_size * 0.56
        } else {
            font_size
        };
        if line_width > 0.0 && line_width + adv > w {
            lines += 1;
            line_width = adv;
        } else {
            line_width += adv;
        }
    }
    lines
}

/// Computes `UiButton.implicitWidth`: `Math.max(76, textWidth + 28)` (`UiButton.qml:13`).
pub fn ui_button_width(label: &str) -> f32 {
    let mut text_w = 0.0_f32;
    for ch in label.chars() {
        text_w += if ch.is_ascii() {
            UI_BUTTON_FONT_SIZE * 0.56
        } else {
            UI_BUTTON_FONT_SIZE
        };
    }
    (text_w + UI_BUTTON_PAD_X * 2.0).max(UI_BUTTON_MIN_WIDTH)
}

pub fn compute_dialog_layout(
    viewport_width: f32,
    viewport_height: f32,
    message_text: &str,
    paste_label: &str,
    cancel_label: &str,
    save_label: &str,
    cancelable: bool,
    has_notice: bool,
) -> AccountCookieDialogLayout {
    let vw = finite_non_negative(viewport_width);
    let vh = finite_non_negative(viewport_height);
    let card_w = dialog_card_width(vw);
    let content_w = (card_w - DIALOG_CARD_PAD * 2.0).max(0.0);

    let title_y = DIALOG_CARD_PAD;
    let message_y = title_y + DIALOG_TITLE_LINE_HEIGHT + DIALOG_COLUMN_SPACING;
    let msg_lines = estimate_wrapped_lines(message_text, content_w, DIALOG_MESSAGE_FONT_SIZE).max(1);
    let message_height = msg_lines as f32 * DIALOG_MESSAGE_LINE_HEIGHT;

    let input_y = message_y + message_height + DIALOG_COLUMN_SPACING;
    let input_rect = AccountCookieRect::new(DIALOG_CARD_PAD, input_y, content_w, INPUT_HEIGHT);
    let input_text_rect = AccountCookieRect::new(
        input_rect.x + INPUT_PAD_X,
        input_rect.y,
        (input_rect.width - INPUT_PAD_X * 2.0).max(0.0),
        INPUT_HEIGHT,
    );

    let paste_w = ui_button_width(paste_label).min(content_w);
    let paste_x = DIALOG_CARD_PAD + (content_w - paste_w) * 0.5;
    let paste_y = input_rect.bottom() + CONTENT_SPACING;
    let paste_button = AccountCookieRect::new(paste_x, paste_y, paste_w, UI_BUTTON_HEIGHT);

    let (notice_rect, after_content_y) = if has_notice {
        let ny = paste_button.bottom() + DIALOG_COLUMN_SPACING;
        let rect = AccountCookieRect::new(DIALOG_CARD_PAD, ny, content_w, NOTICE_PILL_HEIGHT);
        (Some(rect), rect.bottom())
    } else {
        (None, paste_button.bottom())
    };

    let buttons_y = after_content_y + BUTTON_ROW_GAP_FROM_CONTENT;
    let show_cancel = cancelable && !cancel_label.is_empty();
    let cancel_w = if show_cancel {
        ui_button_width(cancel_label).min(content_w)
    } else {
        0.0
    };
    let save_w = ui_button_width(save_label).min(content_w);
    let row_w = if show_cancel {
        cancel_w + BUTTON_ROW_SPACING + save_w
    } else {
        save_w
    };
    let row_x = DIALOG_CARD_PAD + ((content_w - row_w) * 0.5).max(0.0);

    let (cancel_button, save_x) = if show_cancel {
        let rect = AccountCookieRect::new(row_x, buttons_y, cancel_w, UI_BUTTON_HEIGHT);
        (Some(rect), rect.right() + BUTTON_ROW_SPACING)
    } else {
        (None, row_x)
    };
    let save_button = AccountCookieRect::new(save_x, buttons_y, save_w, UI_BUTTON_HEIGHT);

    let inner_card_height = (save_button.bottom() + DIALOG_CARD_PAD).max(DIALOG_CARD_MIN_HEIGHT);
    let max_card_h = (vh - DIALOG_VIEWPORT_MARGIN_Y * 2.0).max(0.0);
    let (card_h, requires_card_scroll) = if max_card_h > 0.0 && inner_card_height > max_card_h {
        (max_card_h, true)
    } else {
        (inner_card_height, false)
    };

    let card_x = ((vw - card_w) * 0.5).max(0.0);
    let card_y = ((vh - card_h) * 0.5).max(0.0);
    let card = AccountCookieRect::new(card_x, card_y, card_w, card_h);

    AccountCookieDialogLayout {
        card,
        content_width: content_w,
        title_y,
        message_y,
        message_height,
        input_rect,
        input_text_rect,
        paste_button,
        notice_rect,
        cancel_button,
        save_button,
        requires_card_scroll,
        inner_card_height,
    }
}

const fn finite_non_negative(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

// ---------------------------------------------------------------------------
// Motion helpers (`AppTheme.qml:80-86`, `AlertDialog.qml:32-34, 60-62`)
// ---------------------------------------------------------------------------

pub fn effective_duration_ms(
    base_ms: u64,
    motion_style: AccountCookieMotionStyle,
    reduced_motion: bool,
) -> u64 {
    if reduced_motion {
        return 0;
    }
    let scale = match motion_style {
        AccountCookieMotionStyle::Bright => BRIGHT_MOTION_SCALE,
        AccountCookieMotionStyle::Elegant => 1.0,
    };
    ((base_ms as f32) * scale).round().max(0.0) as u64
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

#[derive(Clone, Copy, Debug)]
pub struct ScalarTrack {
    from: f32,
    current: f32,
    target: f32,
    start_ms: u64,
    duration_ms: u64,
    easing_out_cubic: bool,
}

impl ScalarTrack {
    pub const fn settled(value: f32) -> Self {
        Self {
            from: value,
            current: value,
            target: value,
            start_ms: 0,
            duration_ms: 0,
            easing_out_cubic: true,
        }
    }

    pub fn set_target(&mut self, target: f32, now_ms: u64, duration_ms: u64, out_cubic: bool) {
        if (self.target - target).abs() <= f32::EPSILON && duration_ms > 0 {
            return;
        }
        if duration_ms == 0 {
            self.from = target;
            self.current = target;
            self.target = target;
            self.start_ms = now_ms;
            self.duration_ms = 0;
            self.easing_out_cubic = out_cubic;
            return;
        }
        self.from = self.current;
        self.target = target;
        self.start_ms = now_ms;
        self.duration_ms = duration_ms;
        self.easing_out_cubic = out_cubic;
    }

    pub fn advance(&mut self, now_ms: u64) -> (f32, bool) {
        if self.duration_ms == 0 {
            self.current = self.target;
            return (self.current, false);
        }
        let elapsed = now_ms.saturating_sub(self.start_ms);
        if elapsed >= self.duration_ms {
            self.current = self.target;
            self.duration_ms = 0;
            return (self.current, false);
        }
        let raw_t = (elapsed as f32) / (self.duration_ms as f32);
        let t = if self.easing_out_cubic {
            ease_out_cubic(raw_t)
        } else {
            raw_t.clamp(0.0, 1.0)
        };
        self.current = self.from + (self.target - self.from) * t;
        (self.current, true)
    }

    pub const fn value(self) -> f32 {
        self.current
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ColorTrack {
    from_rgba: u32,
    current_rgba: u32,
    target_rgba: u32,
    start_ms: u64,
    duration_ms: u64,
}

impl ColorTrack {
    pub const fn settled(rgba: u32) -> Self {
        Self {
            from_rgba: rgba,
            current_rgba: rgba,
            target_rgba: rgba,
            start_ms: 0,
            duration_ms: 0,
        }
    }

    pub fn set_target(&mut self, target_rgba: u32, now_ms: u64, duration_ms: u64) {
        if self.target_rgba == target_rgba && duration_ms > 0 {
            return;
        }
        if duration_ms == 0 {
            self.from_rgba = target_rgba;
            self.current_rgba = target_rgba;
            self.target_rgba = target_rgba;
            self.start_ms = now_ms;
            self.duration_ms = 0;
            return;
        }
        self.from_rgba = self.current_rgba;
        self.target_rgba = target_rgba;
        self.start_ms = now_ms;
        self.duration_ms = duration_ms;
    }

    pub fn advance(&mut self, now_ms: u64) -> (u32, bool) {
        if self.duration_ms == 0 {
            self.current_rgba = self.target_rgba;
            return (self.current_rgba, false);
        }
        let elapsed = now_ms.saturating_sub(self.start_ms);
        if elapsed >= self.duration_ms {
            self.current_rgba = self.target_rgba;
            self.duration_ms = 0;
            return (self.current_rgba, false);
        }
        let t = (elapsed as f32 / self.duration_ms as f32).clamp(0.0, 1.0);
        self.current_rgba = lerp_rgba(self.from_rgba, self.target_rgba, t);
        (self.current_rgba, true)
    }
}

pub fn lerp_rgba(a: u32, b: u32, t: f32) -> u32 {
    let u = t.clamp(0.0, 1.0);
    let mix = |ca: u32, cb: u32| -> u32 {
        let f = ca as f32 + (cb as f32 - ca as f32) * u;
        f.round().clamp(0.0, 255.0) as u32
    };
    let r = mix((a >> 24) & 0xFF, (b >> 24) & 0xFF);
    let g = mix((a >> 16) & 0xFF, (b >> 16) & 0xFF);
    let bl = mix((a >> 8) & 0xFF, (b >> 8) & 0xFF);
    let al = mix(a & 0xFF, b & 0xFF);
    (r << 24) | (g << 16) | (bl << 8) | al
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonMotionFrame {
    pub bg_rgba: u32,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug)]
struct ButtonMotion {
    hovered: bool,
    pressed: bool,
    bg: ColorTrack,
    scale: ScalarTrack,
}

impl ButtonMotion {
    const fn new(idle_rgba: u32) -> Self {
        Self {
            hovered: false,
            pressed: false,
            bg: ColorTrack::settled(idle_rgba),
            scale: ScalarTrack::settled(1.0),
        }
    }

    fn set_pointer(&mut self, hovered: bool, pressed: bool) {
        self.hovered = hovered;
        self.pressed = pressed && hovered;
    }

    fn release_press(&mut self) {
        self.pressed = false;
    }

    fn advance(
        &mut self,
        enabled: bool,
        palette: AccountCookiePalette,
        now_ms: u64,
        motion_style: AccountCookieMotionStyle,
        reduced_motion: bool,
    ) -> (ButtonMotionFrame, bool) {
        let hovered = enabled && self.hovered;
        let pressed = enabled && self.pressed;
        let target_bg = palette.action_button_bg_rgba(hovered, pressed);
        let target_scale = if pressed {
            UI_BUTTON_PRESSED_SCALE
        } else {
            1.0
        };
        let color_ms = effective_duration_ms(UI_BUTTON_COLOR_ANIM_MS, motion_style, reduced_motion);
        let scale_ms = effective_duration_ms(UI_BUTTON_SCALE_ANIM_MS, motion_style, reduced_motion);
        self.bg.set_target(target_bg, now_ms, color_ms);
        self.scale
            .set_target(target_scale, now_ms, scale_ms, true);
        let (bg_rgba, bg_anim) = self.bg.advance(now_ms);
        let (scale, scale_anim) = self.scale.advance(now_ms);
        (ButtonMotionFrame { bg_rgba, scale }, bg_anim || scale_anim)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccountCookieMotionFrame {
    pub visible: bool,
    pub opacity: f32,
    pub scale: f32,
    pub paste: ButtonMotionFrame,
    pub cancel: ButtonMotionFrame,
    pub save: ButtonMotionFrame,
    pub animating: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct AccountCookieMotionState {
    dark_mode: bool,
    opacity: ScalarTrack,
    scale: ScalarTrack,
    paste: ButtonMotion,
    cancel: ButtonMotion,
    save: ButtonMotion,
}

impl AccountCookieMotionState {
    pub fn new(open: bool, dark_mode: bool) -> Self {
        let palette = AccountCookiePalette::for_theme(dark_mode);
        let opacity = if open { 1.0 } else { 0.0 };
        let scale = if open { 1.0 } else { DIALOG_INITIAL_SCALE };
        Self {
            dark_mode,
            opacity: ScalarTrack::settled(opacity),
            scale: ScalarTrack::settled(scale),
            paste: ButtonMotion::new(palette.action_surface_rgba),
            cancel: ButtonMotion::new(palette.action_surface_rgba),
            save: ButtonMotion::new(palette.action_surface_rgba),
        }
    }

    pub fn set_paste_pointer(&mut self, hovered: bool, pressed: bool) {
        self.paste.set_pointer(hovered, pressed);
    }

    pub fn set_cancel_pointer(&mut self, hovered: bool, pressed: bool) {
        self.cancel.set_pointer(hovered, pressed);
    }

    pub fn set_save_pointer(&mut self, hovered: bool, pressed: bool) {
        self.save.set_pointer(hovered, pressed);
    }

    pub fn release_all_presses(&mut self) {
        self.paste.release_press();
        self.cancel.release_press();
        self.save.release_press();
    }

    pub fn clear_pointers(&mut self) {
        self.paste.set_pointer(false, false);
        self.cancel.set_pointer(false, false);
        self.save.set_pointer(false, false);
    }

    pub fn advance(
        &mut self,
        open: bool,
        dark_mode: bool,
        paste_enabled: bool,
        cancel_enabled: bool,
        save_enabled: bool,
        now_ms: u64,
        motion_style: AccountCookieMotionStyle,
        reduced_motion: bool,
    ) -> AccountCookieMotionFrame {
        let palette = AccountCookiePalette::for_theme(dark_mode);
        let theme_changed = self.dark_mode != dark_mode;
        self.dark_mode = dark_mode;

        let effective_reduced = reduced_motion || theme_changed;
        let opacity_ms =
            effective_duration_ms(DIALOG_OPACITY_ANIM_MS, motion_style, reduced_motion);
        let scale_ms = effective_duration_ms(DIALOG_SCALE_ANIM_MS, motion_style, reduced_motion);
        let target_opacity = if open { 1.0 } else { 0.0 };
        let target_scale = if open { 1.0 } else { DIALOG_INITIAL_SCALE };

        self.opacity
            .set_target(target_opacity, now_ms, opacity_ms, true);
        self.scale
            .set_target(target_scale, now_ms, scale_ms, true);

        let (opacity, op_anim) = self.opacity.advance(now_ms);
        let (scale, sc_anim) = self.scale.advance(now_ms);
        let (paste, paste_anim) = self.paste.advance(
            paste_enabled,
            palette,
            now_ms,
            motion_style,
            effective_reduced,
        );
        let (cancel, cancel_anim) = self.cancel.advance(
            cancel_enabled,
            palette,
            now_ms,
            motion_style,
            effective_reduced,
        );
        let (save, save_anim) = self.save.advance(
            save_enabled,
            palette,
            now_ms,
            motion_style,
            effective_reduced,
        );

        let visible = open || opacity > DIALOG_VISIBLE_EPSILON;
        AccountCookieMotionFrame {
            visible,
            opacity,
            scale,
            paste,
            cancel,
            save,
            animating: op_anim || sc_anim || paste_anim || cancel_anim || save_anim,
        }
    }

    pub fn is_visible(&self) -> bool {
        self.opacity.value() > DIALOG_VISIBLE_EPSILON
    }
}
