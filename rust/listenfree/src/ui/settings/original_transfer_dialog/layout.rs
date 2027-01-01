//! Exact QML geometry, palette tokens, flow layout math, and motion tracks for
//! ListenFree's original `SettingsTransferDialog.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/components/SettingsTransferDialog.qml` (lines 1-80)
//! - `music_player_desktop/components/AlertDialog.qml` (lines 20-171)
//! - `music_player_desktop/components/SettingsCheckBox.qml` (lines 1-45)
//! - `music_player_desktop/components/UiButton.qml` (lines 13-45)
//! - `music_player_desktop/components/GlassSurface.qml` (lines 10-92)
//! - `music_player_desktop/components/AppTheme.qml` (lines 79-112)
//!
//! Zero GPUI or external crate dependencies so this module compiles and runs
//! standalone under `rustc --edition=2024 --test -D warnings`.

use super::model::TransferMotionStyle;

// ---------------------------------------------------------------------------
// AlertDialog shell geometry (`AlertDialog.qml:50-71, 155-158`)
// ---------------------------------------------------------------------------
pub const DIALOG_CARD_WIDTH: f32 = 460.0;
pub const DIALOG_CARD_MIN_HEIGHT: f32 = 218.0;
pub const DIALOG_CARD_PADDING: f32 = 24.0;
pub const DIALOG_CARD_BORDER_WIDTH: f32 = 1.0;
/// Inner padding for a `border-box` GPUI card with `border_1()`.
pub const DIALOG_CARD_INNER_PADDING: f32 = DIALOG_CARD_PADDING - DIALOG_CARD_BORDER_WIDTH; // 23.0
pub const DIALOG_CARD_RADIUS: f32 = 22.0;
pub const DIALOG_CONTENT_WIDTH: f32 = DIALOG_CARD_WIDTH - DIALOG_CARD_PADDING * 2.0; // 412.0
pub const DIALOG_CONTENT_SPACING: f32 = 12.0;
pub const DIALOG_SHADOW_OFFSET_Y: f32 = 7.0;
pub const DIALOG_SHADOW_OPACITY: f32 = 0.28;

pub const TITLE_FONT_SIZE: f32 = 21.0;
pub const MESSAGE_FONT_SIZE: f32 = 12.0;
pub const MESSAGE_LINE_HEIGHT: f32 = 15.0; // 12 * 1.25
pub const BUTTON_TOP_SPACER: f32 = 2.0;
pub const BUTTON_SPACING: f32 = 10.0;

// Narrow viewport fallback keeps controls reachable without redesigning >=460px.
pub const NARROW_VIEWPORT_MARGIN_X_TOTAL: f32 = 16.0;
pub const DIALOG_MIN_CARD_WIDTH: f32 = 240.0;

// ---------------------------------------------------------------------------
// Transfer content geometry (`SettingsTransferDialog.qml:23-56`)
// ---------------------------------------------------------------------------
pub const CONTENT_COLUMN_SPACING: f32 = 8.0;
pub const CATEGORY_FLOW_SPACING: f32 = 8.0;
pub const CATEGORY_ITEM_WIDTH: f32 = 128.0;
pub const CATEGORY_ITEM_SPACING: f32 = 6.0;
pub const CATEGORY_LABEL_FONT_SIZE: f32 = 12.0;

pub const PREVIEW_HEIGHT_IMPORT: f32 = 180.0;
pub const PREVIEW_HEIGHT_OTHER: f32 = 0.0;
pub const PREVIEW_FONT_SIZE: f32 = 12.0;

// ---------------------------------------------------------------------------
// SettingsCheckBox (`SettingsCheckBox.qml:10-44`)
// ---------------------------------------------------------------------------
pub const CHECKBOX_SIZE: f32 = 20.0;
pub const CHECKBOX_RADIUS: f32 = 5.0;
pub const CHECKBOX_BORDER_WIDTH: f32 = 1.0;
pub const CHECKBOX_FOCUS_BORDER_WIDTH: f32 = 2.0;
pub const CHECKBOX_CHECK_TEXT: &str = "✓";
pub const CHECKBOX_CHECK_FONT_SIZE: f32 = 14.0;
pub const CHECKBOX_CHECK_COLOR_RGB: u32 = 0xFF_FF_FF;
pub const CHECKBOX_OPACITY_HOVERED: f32 = 1.0;
pub const CHECKBOX_OPACITY_IDLE: f32 = 0.96;
pub const CHECKBOX_OPACITY_DISABLED: f32 = 0.48;

// ---------------------------------------------------------------------------
// UiButton (`UiButton.qml:13-44`)
// ---------------------------------------------------------------------------
pub const UI_BUTTON_MIN_WIDTH: f32 = 76.0;
pub const UI_BUTTON_HEIGHT: f32 = 38.0;
pub const UI_BUTTON_RADIUS: f32 = 10.0;
pub const UI_BUTTON_BORDER_WIDTH: f32 = 1.0;
pub const UI_BUTTON_PAD_X: f32 = 14.0; // 28 / 2
pub const UI_BUTTON_FONT_SIZE: f32 = 14.0;
pub const UI_BUTTON_PRESSED_SCALE: f32 = 0.97;
pub const UI_BUTTON_DISABLED_OPACITY: f32 = 0.48;

// ---------------------------------------------------------------------------
// Motion durations & curves (`AlertDialog.qml:20, 32-34, 60-62`, `AppTheme.qml:80-86`)
// ---------------------------------------------------------------------------
pub const DIALOG_VISIBLE_THRESHOLD: f32 = 0.001;
pub const DIALOG_INITIAL_SCALE: f32 = 0.96;
pub const DIALOG_OPACITY_ANIM_MS: f32 = 160.0;
pub const DIALOG_SCALE_ANIM_MS: f32 = 210.0;
pub const CHECKBOX_COLOR_ANIM_MS: f32 = 100.0;
pub const UI_BUTTON_COLOR_ANIM_MS: f32 = 110.0;
pub const UI_BUTTON_SCALE_ANIM_MS: f32 = 100.0;

// ---------------------------------------------------------------------------
// Exact palette tokens (Qt `#AARRGGBB` -> GPUI `0xRRGGBBAA`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransferPalette {
    pub is_dark: bool,
    /// `AppTheme.qml:111`.
    pub scrim_rgba: u32,
    /// `AppTheme.qml:103` (`AlertDialog.qml:55`).
    pub card_bg_rgba: u32,
    /// `AppTheme.qml:108` attenuated by `0.55` per `GlassSurface.qml:86`.
    pub card_edge_rgba: u32,
    /// `AppTheme.qml:99-100`.
    pub text_primary_rgb: u32,
    pub text_secondary_rgb: u32,
    /// `AppTheme.qml:88`.
    /// NOTE: In original QML dark mode, `SettingsCheckBox.qml:24, 33` paints
    /// white `"✓"` over `#b5bdc5` (~1.88:1). Preserved verbatim from QML and
    /// flagged for owner review rather than overridden silently.
    pub accent_rgb: u32,
    /// `SettingsCheckBox.qml:24-25` (with `darkMode` forwarded properly).
    pub checkbox_unchecked_bg_rgb: u32,
    pub checkbox_unchecked_border_rgb: u32,
    /// `AppTheme.qml:89-92` (`UiButton.qml`).
    pub action_surface_rgba: u32,
    pub action_hover_rgba: u32,
    pub action_pressed_rgba: u32,
    pub action_border_rgba: u32,
    /// `SettingsCheckBox.qml:33` / `UiButton.qml:10`.
    pub check_glyph_rgb: u32,
}

impl TransferPalette {
    pub const fn for_theme(dark_mode: bool) -> Self {
        if dark_mode {
            Self {
                is_dark: true,
                scrim_rgba: 0x10_15_19_86,                 // #86101519
                card_bg_rgba: 0x2D_37_40_F0,               // #f02d3740
                card_edge_rgba: 0xFF_FF_FF_2F,             // #56ffffff * 0.55 -> alpha 0x2f
                text_primary_rgb: 0xF3_F6_F8,              // #f3f6f8
                text_secondary_rgb: 0xBD_C6_CD,            // #bdc6cd
                accent_rgb: 0xB5_BD_C5,                    // #b5bdc5
                checkbox_unchecked_bg_rgb: 0x46_51_5A,     // #46515a
                checkbox_unchecked_border_rgb: 0xB7_BB_C0, // #b7bbc0
                action_surface_rgba: 0xFF_FF_FF_24,        // #24ffffff
                action_hover_rgba: 0xFF_FF_FF_38,          // #38ffffff
                action_pressed_rgba: 0xFF_FF_FF_50,        // #50ffffff
                action_border_rgba: 0xFF_FF_FF_24,         // #24ffffff
                check_glyph_rgb: CHECKBOX_CHECK_COLOR_RGB, // #ffffff
            }
        } else {
            Self {
                is_dark: false,
                scrim_rgba: 0x13_19_1D_5C,                 // #5c13191d
                card_bg_rgba: 0xFF_FF_FF_F2,               // #f2ffffff
                card_edge_rgba: 0xFF_FF_FF_4F,             // #8fffffff * 0.55 -> alpha 0x4f
                text_primary_rgb: 0x20_26_2B,              // #20262b
                text_secondary_rgb: 0x68_74_7C,            // #68747c
                accent_rgb: 0x58_63_6D,                    // #58636d
                checkbox_unchecked_bg_rgb: 0xF7_F7_F8,     // #f7f7f8
                checkbox_unchecked_border_rgb: 0xB7_BB_C0, // #b7bbc0
                action_surface_rgba: 0x60_6A_74_18,        // #18606a74
                action_hover_rgba: 0x60_6A_74_29,          // #29606a74
                action_pressed_rgba: 0x60_6A_74_40,        // #40606a74
                action_border_rgba: 0x60_6A_74_16,         // #16606a74
                check_glyph_rgb: CHECKBOX_CHECK_COLOR_RGB, // #ffffff
            }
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

    pub const fn button_bg_rgba(self, hovered: bool, pressed: bool) -> u32 {
        if pressed {
            self.action_pressed_rgba
        } else if hovered {
            self.action_hover_rgba
        } else {
            self.action_surface_rgba
        }
    }
}

// ---------------------------------------------------------------------------
// Layout geometry & narrow-viewport placement
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.width && py >= self.y && py < self.y + self.height
    }
}

/// Keeps the exact `460px` width whenever `viewport_width >= 460.0`; shrinks
/// gracefully on narrower viewports (down to `240px`) so controls remain reachable.
pub fn dialog_card_width(viewport_width: f32) -> f32 {
    if !viewport_width.is_finite() || viewport_width >= DIALOG_CARD_WIDTH {
        DIALOG_CARD_WIDTH
    } else {
        (viewport_width - NARROW_VIEWPORT_MARGIN_X_TOTAL).max(DIALOG_MIN_CARD_WIDTH)
    }
}

/// Inner content width (`card_width - 48.0`, matching `AlertDialog.qml:67`).
pub fn dialog_content_width(card_width: f32) -> f32 {
    (card_width - DIALOG_CARD_PADDING * 2.0).max(0.0)
}

/// Number of `128px` category columns fitting in `inner_width` with `8px` spacing.
/// At `412px` inner width this yields exactly `3` columns (`3*128 + 2*8 = 400 <= 412`).
pub fn category_columns(inner_width: f32) -> usize {
    if !inner_width.is_finite() || inner_width <= CATEGORY_ITEM_WIDTH {
        return 1;
    }
    let cols = ((inner_width + CATEGORY_FLOW_SPACING)
        / (CATEGORY_ITEM_WIDTH + CATEGORY_FLOW_SPACING))
        .floor();
    (cols as usize).max(1)
}

/// Item width capped to `inner_width` on ultra-narrow cards so checkboxes stay inside.
pub fn category_item_width(inner_width: f32) -> f32 {
    if !inner_width.is_finite() {
        CATEGORY_ITEM_WIDTH
    } else {
        CATEGORY_ITEM_WIDTH.min(inner_width.max(CHECKBOX_SIZE))
    }
}

/// Minimum height of the category `Flow` section given `count` items.
pub fn category_flow_height(count: usize, inner_width: f32) -> f32 {
    if count == 0 {
        return 0.0;
    }
    let cols = category_columns(inner_width);
    let rows = count.div_ceil(cols);
    let row_h = CHECKBOX_SIZE;
    rows as f32 * row_h + (rows.saturating_sub(1)) as f32 * CATEGORY_FLOW_SPACING
}

/// Preview box height (`SettingsTransferDialog.qml:47`).
pub const fn preview_height(shows_preview: bool) -> f32 {
    if shows_preview {
        PREVIEW_HEIGHT_IMPORT
    } else {
        PREVIEW_HEIGHT_OTHER
    }
}

/// Lower-bound estimate of total card height (`AlertDialog.qml:52`), useful for
/// geometry assertions and scroll-range checks in headless tests.
pub fn estimate_dialog_card_height(
    category_count: usize,
    inner_width: f32,
    shows_preview: bool,
    message_lines: usize,
) -> f32 {
    let title_h = TITLE_FONT_SIZE * 1.25;
    let msg_h = message_lines.max(1) as f32 * MESSAGE_LINE_HEIGHT;
    let flow_h = category_flow_height(category_count, inner_width);
    let prev_h = preview_height(shows_preview);
    let content_h = if shows_preview {
        flow_h + CONTENT_COLUMN_SPACING + prev_h
    } else {
        flow_h
    };
    let column_h = title_h
        + DIALOG_CONTENT_SPACING
        + msg_h
        + DIALOG_CONTENT_SPACING
        + content_h
        + DIALOG_CONTENT_SPACING
        + BUTTON_TOP_SPACER
        + DIALOG_CONTENT_SPACING
        + UI_BUTTON_HEIGHT;
    DIALOG_CARD_MIN_HEIGHT.max(column_h + DIALOG_CARD_PADDING * 2.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialogPlacement {
    pub card: Rect,
    pub max_scroll_x: f32,
    pub max_scroll_y: f32,
    pub needs_scroll: bool,
}

/// Places the dialog centered when it fits the viewport, or pinned to `0` on the
/// overflowing axis with exact scroll bounds so every control stays reachable.
pub fn compute_dialog_placement(viewport_w: f32, viewport_h: f32, card_h: f32) -> DialogPlacement {
    let vw = viewport_w.max(0.0);
    let vh = viewport_h.max(0.0);
    let cw = dialog_card_width(vw);
    let ch = card_h.max(DIALOG_CARD_MIN_HEIGHT);
    let max_scroll_x = (cw - vw).max(0.0);
    let max_scroll_y = (ch - vh).max(0.0);
    let x = ((vw - cw) * 0.5).max(0.0);
    let y = ((vh - ch) * 0.5).max(0.0);
    DialogPlacement {
        card: Rect {
            x,
            y,
            width: cw,
            height: ch,
        },
        max_scroll_x,
        max_scroll_y,
        needs_scroll: max_scroll_x > 0.0 || max_scroll_y > 0.0,
    }
}

pub fn hit_test_outside_card(viewport_x: f32, viewport_y: f32, placement: DialogPlacement) -> bool {
    !placement.card.contains(viewport_x, viewport_y)
}

/// Checkbox opacity (`SettingsCheckBox.qml:44`).
pub const fn checkbox_opacity(enabled: bool, hovered: bool) -> f32 {
    if !enabled {
        CHECKBOX_OPACITY_DISABLED
    } else if hovered {
        CHECKBOX_OPACITY_HOVERED
    } else {
        CHECKBOX_OPACITY_IDLE
    }
}

// ---------------------------------------------------------------------------
// Motion timing & easing (`AppTheme.qml:80-86`, `AlertDialog.qml:32-34, 60-62`)
// ---------------------------------------------------------------------------

pub fn effective_duration_ms(
    base_ms: f32,
    reduced_motion: bool,
    motion_style: TransferMotionStyle,
) -> f32 {
    if reduced_motion {
        return 0.0;
    }
    (base_ms * motion_style.scale()).round().max(0.0)
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    1.0 - inv * inv * inv
}

pub fn lerp_f32(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t.clamp(0.0, 1.0)
}

/// Linearly interpolates two packed `0xRRGGBBAA` colors channel by channel.
pub fn lerp_rgba(from_rgba: u32, to_rgba: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let chan = |shift: u32| -> u32 {
        let a = ((from_rgba >> shift) & 0xFF) as f32;
        let b = ((to_rgba >> shift) & 0xFF) as f32;
        (a + (b - a) * t).round().clamp(0.0, 255.0) as u32
    };
    (chan(24) << 24) | (chan(16) << 16) | (chan(8) << 8) | chan(0)
}

/// Evaluates a single `OutCubic` scalar transition with seamless mid-flight reversal.
#[derive(Clone, Copy, Debug)]
pub struct ScalarTrack {
    current: f32,
    from: f32,
    target: f32,
    started_ms: Option<f64>,
}

impl ScalarTrack {
    pub const fn settled(value: f32) -> Self {
        Self {
            current: value,
            from: value,
            target: value,
            started_ms: None,
        }
    }

    pub const fn current(&self) -> f32 {
        self.current
    }

    pub const fn target(&self) -> f32 {
        self.target
    }

    pub fn is_animating(&self) -> bool {
        self.started_ms.is_some()
    }

    pub fn retarget(&mut self, next: f32, now_ms: f64, duration_ms: f32) {
        if (self.target - next).abs() < 1e-4 && (duration_ms > 0.0 || self.started_ms.is_none()) {
            if duration_ms <= 0.0 && (self.current - next).abs() >= 1e-4 {
                self.current = next;
                self.from = next;
                self.started_ms = None;
            }
            return;
        }
        self.target = next;
        if duration_ms <= 0.0 {
            self.current = next;
            self.from = next;
            self.started_ms = None;
        } else {
            self.from = self.current;
            self.started_ms = Some(now_ms);
        }
    }

    /// Advances the track and returns `(current_value, still_animating)`.
    pub fn advance(&mut self, now_ms: f64, duration_ms: f32) -> (f32, bool) {
        let Some(start) = self.started_ms else {
            self.current = self.target;
            return (self.current, false);
        };
        if duration_ms <= 0.0 {
            self.current = self.target;
            self.from = self.target;
            self.started_ms = None;
            return (self.current, false);
        }
        let elapsed = (now_ms - start).max(0.0) as f32;
        let t = (elapsed / duration_ms).clamp(0.0, 1.0);
        self.current = lerp_f32(self.from, self.target, ease_out_cubic(t));
        if t >= 1.0 {
            self.current = self.target;
            self.from = self.target;
            self.started_ms = None;
            (self.current, false)
        } else {
            (self.current, true)
        }
    }
}

/// Evaluates a linear RGBA color transition (`SettingsCheckBox.qml:26`, `UiButton.qml:21`).
#[derive(Clone, Copy, Debug)]
pub struct ColorTrack {
    current: u32,
    from: u32,
    target: u32,
    started_ms: Option<f64>,
}

impl ColorTrack {
    pub const fn settled(rgba: u32) -> Self {
        Self {
            current: rgba,
            from: rgba,
            target: rgba,
            started_ms: None,
        }
    }

    pub const fn current(&self) -> u32 {
        self.current
    }

    pub fn retarget(&mut self, next: u32, now_ms: f64, duration_ms: f32) {
        if self.target == next {
            if duration_ms <= 0.0 {
                self.current = next;
                self.from = next;
                self.started_ms = None;
            }
            return;
        }
        self.target = next;
        if duration_ms <= 0.0 {
            self.current = next;
            self.from = next;
            self.started_ms = None;
        } else {
            self.from = self.current;
            self.started_ms = Some(now_ms);
        }
    }

    pub fn advance(&mut self, now_ms: f64, duration_ms: f32) -> (u32, bool) {
        let Some(start) = self.started_ms else {
            self.current = self.target;
            return (self.current, false);
        };
        if duration_ms <= 0.0 {
            self.current = self.target;
            self.from = self.target;
            self.started_ms = None;
            return (self.current, false);
        }
        let elapsed = (now_ms - start).max(0.0) as f32;
        let t = (elapsed / duration_ms).clamp(0.0, 1.0);
        self.current = lerp_rgba(self.from, self.target, t);
        if t >= 1.0 {
            self.current = self.target;
            self.from = self.target;
            self.started_ms = None;
            (self.current, false)
        } else {
            (self.current, true)
        }
    }
}

/// Output snapshot for a single animation frame of `AlertDialog.qml`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialogFrame {
    pub opacity: f32,
    pub scale: f32,
    pub visible: bool,
    pub animating: bool,
}

/// Dual-track open/close animator matching `AlertDialog.qml:20, 32-34, 60-62`:
/// `opacity` over `160ms OutCubic`, `scale` (`0.96 <-> 1.0`) over `210ms OutCubic`.
#[derive(Clone, Copy, Debug)]
pub struct DialogMotion {
    open: bool,
    opacity: ScalarTrack,
    scale: ScalarTrack,
}

impl DialogMotion {
    pub const fn new_closed() -> Self {
        Self {
            open: false,
            opacity: ScalarTrack::settled(0.0),
            scale: ScalarTrack::settled(DIALOG_INITIAL_SCALE),
        }
    }

    pub fn set_open(
        &mut self,
        open: bool,
        now_ms: f64,
        reduced_motion: bool,
        motion_style: TransferMotionStyle,
    ) {
        if self.open == open && !reduced_motion {
            return;
        }
        self.open = open;
        let to_opacity = if open { 1.0 } else { 0.0 };
        let to_scale = if open { 1.0 } else { DIALOG_INITIAL_SCALE };
        let op_ms = effective_duration_ms(DIALOG_OPACITY_ANIM_MS, reduced_motion, motion_style);
        let sc_ms = effective_duration_ms(DIALOG_SCALE_ANIM_MS, reduced_motion, motion_style);
        self.opacity.retarget(to_opacity, now_ms, op_ms);
        self.scale.retarget(to_scale, now_ms, sc_ms);
    }

    pub fn advance(
        &mut self,
        now_ms: f64,
        reduced_motion: bool,
        motion_style: TransferMotionStyle,
    ) -> DialogFrame {
        let op_ms = effective_duration_ms(DIALOG_OPACITY_ANIM_MS, reduced_motion, motion_style);
        let sc_ms = effective_duration_ms(DIALOG_SCALE_ANIM_MS, reduced_motion, motion_style);
        let (opacity, op_anim) = self.opacity.advance(now_ms, op_ms);
        let (scale, sc_anim) = self.scale.advance(now_ms, sc_ms);
        DialogFrame {
            opacity,
            scale,
            visible: opacity > DIALOG_VISIBLE_THRESHOLD,
            animating: op_anim || sc_anim,
        }
    }

    pub const fn is_visible(&self) -> bool {
        self.opacity.current() > DIALOG_VISIBLE_THRESHOLD
    }
}
