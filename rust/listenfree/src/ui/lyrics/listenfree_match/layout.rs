//! Pure `std` layout geometry, palette, typography, and motion math for
//! ListenFree's original `LyricsMatchPopup.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/components/LyricsMatchPopup.qml`: lines 1-227
//! - `music_player_desktop/components/UiButton.qml`: lines 1-55
//! - `music_player_desktop/components/RoundIconButton.qml`: lines 1-146
//! - `music_player_desktop/components/AppTheme.qml`: lines 36-114
//! - `music_player_desktop/components/IconGlyph.qml`: lines 1-20
//!
//! Zero GPUI dependencies so layout formulas compile and test standalone with
//! `rustc --edition=2024 --test -D warnings`.

#![allow(dead_code)]

// ---------------------------------------------------------------------------
// Geometry constants (1:1 from LyricsMatchPopup.qml & dependencies)
// ---------------------------------------------------------------------------

/// `width: Math.min(940, parent.width - 48)`
pub const POPUP_MAX_WIDTH: f32 = 940.0;
/// `height: Math.min(680, parent.height - 48)`
pub const POPUP_MAX_HEIGHT: f32 = 680.0;
/// Horizontal/vertical viewport margin reserved around the popup (`48`).
pub const POPUP_VIEWPORT_MARGIN: f32 = 48.0;
/// `padding: 24`
pub const POPUP_PADDING: f32 = 24.0;
/// `background: Rectangle { radius: 24 }`
pub const POPUP_RADIUS: f32 = 24.0;
/// `AppTheme.expandedPlayerCornerRadius (18) + AppTheme.playerEdgeMargin (14)`
pub const DEFAULT_OVERLAY_CORNER_RADIUS: f32 = 32.0;

// Header
pub const TITLE_Y: f32 = 0.0;
pub const TITLE_FONT_SIZE: f32 = 23.0;
pub const SUBTITLE_Y: f32 = 34.0;
pub const SUBTITLE_FONT_SIZE: f32 = 11.0;

/// `RoundIconButton { diameter: 30; kind: "close"; transparentSurface: true }`
pub const CLOSE_BUTTON_DIAMETER: f32 = 30.0;
/// `RoundIconButton.qml:16`: `glyphSize: diameter * .52`
pub const CLOSE_GLYPH_SIZE: f32 = CLOSE_BUTTON_DIAMETER * 0.52;
pub const CLOSE_HOVER_SCALE: f32 = 1.025;
pub const CLOSE_PRESS_SCALE: f32 = 0.96;
pub const CLOSE_SCALE_MS: u64 = 120;

// Search row (`y: 64, spacing: 10`)
pub const SEARCH_ROW_Y: f32 = 64.0;
pub const SEARCH_ROW_HEIGHT: f32 = 38.0;
pub const SEARCH_ROW_SPACING: f32 = 10.0;
pub const SEARCH_BUTTON_WIDTH: f32 = 86.0;
pub const STOP_BUTTON_WIDTH: f32 = 70.0;
/// `width: parent.width - (stopSearch.visible ? 176 : 96)`
pub const SEARCH_WIDTH_RESERVE_IDLE: f32 = SEARCH_BUTTON_WIDTH + SEARCH_ROW_SPACING; // 96.0
pub const SEARCH_WIDTH_RESERVE_BUSY: f32 =
    SEARCH_BUTTON_WIDTH + SEARCH_ROW_SPACING + STOP_BUTTON_WIDTH + SEARCH_ROW_SPACING; // 176.0
pub const SEARCH_INPUT_RADIUS: f32 = 12.0;
pub const SEARCH_INPUT_PAD_LEFT: f32 = 38.0;
pub const SEARCH_INPUT_PAD_RIGHT: f32 = 12.0;
pub const SEARCH_INPUT_FONT_SIZE: f32 = 13.0;
pub const SEARCH_INPUT_FOCUS_BORDER_WIDTH: f32 = 1.0;
pub const SEARCH_ICON_X: f32 = 12.0;
pub const SEARCH_ICON_SIZE: f32 = 16.0;

// UiButton (`UiButton.qml:13-22`)
pub const UI_BUTTON_MIN_WIDTH: f32 = 76.0;
pub const UI_BUTTON_HEIGHT: f32 = 38.0;
pub const UI_BUTTON_RADIUS: f32 = 10.0;
pub const UI_BUTTON_FONT_SIZE: f32 = 14.0;
pub const UI_BUTTON_PAD_SUM: f32 = 28.0;
pub const UI_BUTTON_DISABLED_OPACITY: f32 = 0.45;
pub const UI_BUTTON_PRESS_SCALE: f32 = 0.97;
pub const UI_BUTTON_COLOR_MS: u64 = 110;
pub const UI_BUTTON_SCALE_MS: u64 = 100;

// Source filter tabs (`y: 113, height: 34, spacing: 6`)
pub const SOURCE_TABS_Y: f32 = 113.0;
pub const SOURCE_TABS_HEIGHT: f32 = 34.0;
pub const SOURCE_TABS_SPACING: f32 = 6.0;
pub const SOURCE_TAB_HEIGHT: f32 = 28.0;
pub const SOURCE_TAB_RADIUS: f32 = 9.0;
pub const SOURCE_TAB_PAD_X: f32 = 10.0;
pub const SOURCE_TAB_FONT_SIZE: f32 = 11.0;
pub const SOURCE_TAB_TOOLTIP_DELAY_MS: u64 = 250;

// Left column: candidate results (`y: 157` header, `y: 180` list)
pub const RESULTS_HEADER_Y: f32 = 157.0;
pub const RESULTS_HEADER_FONT_SIZE: f32 = 11.0;
pub const CANDIDATES_Y: f32 = 180.0;
pub const CANDIDATES_WIDTH_RATIO: f32 = 0.39;
/// `height: parent.height - 236` (`180` top + `56` footer reserve)
pub const CANDIDATES_BOTTOM_RESERVE: f32 = 236.0;
pub const CANDIDATES_SPACING: f32 = 8.0;
pub const CANDIDATE_HEIGHT: f32 = 102.0;
pub const CANDIDATE_STRIDE: f32 = CANDIDATE_HEIGHT + CANDIDATES_SPACING; // 110.0
pub const CANDIDATE_RADIUS: f32 = 12.0;
pub const CANDIDATE_PAD_X: f32 = 13.0;
pub const CANDIDATE_PAD_Y: f32 = 11.0;
pub const CANDIDATE_INNER_SPACING: f32 = 5.0;
pub const CANDIDATE_TITLE_FONT_SIZE: f32 = 14.0;
pub const CANDIDATE_SCORE_WIDTH: f32 = 46.0;
pub const CANDIDATE_SCORE_FONT_SIZE: f32 = 11.0;
pub const CANDIDATE_META_FONT_SIZE: f32 = 11.0;
pub const CANDIDATE_SUBMETA_FONT_SIZE: f32 = 10.0;
pub const BADGE_SPACING: f32 = 5.0;
pub const BADGE_HEIGHT: f32 = 19.0;
pub const BADGE_RADIUS: f32 = 5.0;
pub const BADGE_PAD_X: f32 = 6.0;
pub const BADGE_FONT_SIZE: f32 = 9.0;
pub const CANDIDATE_EMPTY_PAD_X: f32 = 10.0;
pub const CANDIDATE_EMPTY_FONT_SIZE: f32 = 12.0;

// Right column: preview panel (`x: candidates.width + 14, y: 157`)
pub const COLUMN_GAP: f32 = 14.0;
pub const PREVIEW_PANEL_Y: f32 = 157.0;
pub const PREVIEW_PANEL_BOTTOM_RESERVE: f32 = 56.0;
pub const PREVIEW_PANEL_RADIUS: f32 = 14.0;
pub const PREVIEW_HEADER_PAD_X: f32 = 18.0;
pub const PREVIEW_TITLE_Y: f32 = 14.0;
pub const PREVIEW_TITLE_FONT_SIZE: f32 = 14.0;
pub const PREVIEW_SUBTITLE_Y: f32 = 37.0;
pub const PREVIEW_SUBTITLE_FONT_SIZE: f32 = 10.0;
pub const PREVIEW_DIVIDER_Y: f32 = 61.0;
pub const PREVIEW_DIVIDER_HEIGHT: f32 = 1.0;
pub const PREVIEW_DIVIDER_OPACITY: f32 = 0.5;
pub const PREVIEW_LIST_X: f32 = 18.0;
pub const PREVIEW_LIST_Y: f32 = 76.0;
/// `width: parent.width - 28` (`18` left + `10` right)
pub const PREVIEW_LIST_RIGHT_INSET: f32 = 10.0;
/// `height: parent.height - y - 16`
pub const PREVIEW_LIST_BOTTOM_INSET: f32 = 16.0;
pub const PREVIEW_LIST_SPACING: f32 = 18.0;
pub const PREVIEW_EMPTY_FONT_SIZE: f32 = 12.0;
pub const PREVIEW_LINE_GAP: f32 = 12.0;
pub const PREVIEW_TIME_WIDTH: f32 = 33.0;
pub const PREVIEW_TIME_TOP_OFFSET: f32 = 3.0;
pub const PREVIEW_TIME_FONT_SIZE: f32 = 10.0;
pub const PREVIEW_TIME_FONT_FAMILY_WINDOWS: &str = "Consolas";
pub const PREVIEW_TEXT_SPACING: f32 = 5.0;
pub const PREVIEW_TEXT_FONT_SIZE: f32 = 14.0;
pub const PREVIEW_TEXT_LINE_HEIGHT: f32 = 14.0 * 1.25; // 17.5
pub const PREVIEW_TRANSLATION_FONT_SIZE: f32 = 12.0;
pub const PREVIEW_TRANSLATION_LINE_HEIGHT: f32 = 12.0 * 1.15; // 13.8
pub const PREVIEW_ROMAN_FONT_SIZE: f32 = 11.0;
pub const PREVIEW_ROMAN_LINE_HEIGHT: f32 = 11.0 * 1.15; // 12.65
/// Initial uniform height estimate supplied to GPUI `ListState` before measurement.
pub const PREVIEW_LINE_HEIGHT_HINT: f32 = 52.0;
/// Overdraw buffer height passed to GPUI `ListState::new`.
pub const PREVIEW_LIST_OVERDRAW: f32 = 240.0;

// Footer (`LyricsMatchPopup.qml:53,205-221`)
pub const FOOTER_COMPACT_BUTTON_HEIGHT: f32 = 36.0;
pub const FOOTER_ERROR_HEIGHT: f32 = 36.0;
pub const FOOTER_ERROR_GAP: f32 = 12.0;
pub const FOOTER_ERROR_RIGHT_RESERVE: f32 = 250.0;
pub const FOOTER_ERROR_FONT_SIZE: f32 = 11.0;
pub const FOOTER_BUTTON_SPACING: f32 = 8.0;

// Popup transition envelope (modal polish matching project dialogs; reduced-motion => 0ms)
pub const POPUP_ENTER_MS: u64 = 180;
pub const POPUP_EXIT_MS: u64 = 160;
pub const POPUP_INITIAL_SCALE: f32 = 0.96;

// Wheel scroll tuning when converting line deltas to pixels for horizontal source tabs.
pub const WHEEL_LINE_PX: f32 = 64.0;

// ---------------------------------------------------------------------------
// Geometry primitives & layout solver
// ---------------------------------------------------------------------------

#[derive(Copy, Clone, Debug, Default, PartialEq)]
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

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn is_empty(&self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }
}

/// Complete layout metrics for `LyricsMatchPopup.qml`.
/// Coordinates for children inside `contentItem` are relative to the padded
/// content box (`(card.x + 24, card.y + 24)`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LyricMatchLayout {
    pub card: Rect,
    pub content_width: f32,
    pub content_height: f32,
    pub close_button: Rect,
    pub query_width_reserve: f32,
    pub search_input: Rect,
    pub search_button: Rect,
    pub stop_button: Option<Rect>,
    pub source_tabs: Rect,
    pub results_header_y: f32,
    pub candidates: Rect,
    pub candidate_inner_width: f32,
    pub candidate_title_width: f32,
    pub preview_panel: Rect,
    pub preview_title: Rect,
    pub preview_subtitle: Rect,
    pub preview_divider: Rect,
    pub preview_list: Rect,
    pub preview_text_width: f32,
    pub community_button: Option<Rect>,
    pub error_rect: Rect,
    pub footer_buttons_right: f32,
    pub footer_buttons_bottom: f32,
}

/// Sanitizes arbitrary floating-point viewport inputs so layout never produces
/// NaN, Infinity, or negative dimensions.
fn sanitize_dim(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

/// Exact QML formula: `Math.min(940, parent.width - 48)` (clamped non-negative).
pub fn popup_card_width(viewport_width: f32) -> f32 {
    (sanitize_dim(viewport_width) - POPUP_VIEWPORT_MARGIN)
        .max(0.0)
        .min(POPUP_MAX_WIDTH)
}

/// Exact QML formula: `Math.min(680, parent.height - 48)` (clamped non-negative).
pub fn popup_card_height(viewport_height: f32) -> f32 {
    (sanitize_dim(viewport_height) - POPUP_VIEWPORT_MARGIN)
        .max(0.0)
        .min(POPUP_MAX_HEIGHT)
}

/// Exact QML formula: `Math.round(contentWidth * 0.39)` (clamped non-negative).
pub fn candidates_width(content_width: f32) -> f32 {
    (sanitize_dim(content_width) * CANDIDATES_WIDTH_RATIO)
        .round()
        .max(0.0)
}

/// Estimates `UiButton.implicitWidth` (`max(76, label_width + 28)`) for pure-std
/// geometry verification; GPUI measures actual shaped text at render time.
pub fn estimate_ui_button_width(label: &str) -> f32 {
    let mut approx_px = 0.0_f32;
    for ch in label.chars() {
        approx_px += if ch.is_ascii() { 7.5 } else { 14.0 };
    }
    (approx_px + UI_BUTTON_PAD_SUM).max(UI_BUTTON_MIN_WIDTH)
}

/// Computes the complete `LyricsMatchPopup.qml` layout geometry for a viewport.
pub fn compute_layout(
    viewport_width: f32,
    viewport_height: f32,
    busy: bool,
    community_button_visible: bool,
    community_button_width: f32,
) -> LyricMatchLayout {
    let vw = sanitize_dim(viewport_width);
    let vh = sanitize_dim(viewport_height);

    let card_w = popup_card_width(vw);
    let card_h = popup_card_height(vh);
    let card_x = ((vw - card_w) * 0.5).max(0.0);
    let card_y = ((vh - card_h) * 0.5).max(0.0);

    let content_w = (card_w - POPUP_PADDING * 2.0).max(0.0);
    let content_h = (card_h - POPUP_PADDING * 2.0).max(0.0);

    let close_button = Rect::new(
        (content_w - CLOSE_BUTTON_DIAMETER).max(0.0),
        0.0,
        CLOSE_BUTTON_DIAMETER,
        CLOSE_BUTTON_DIAMETER,
    );

    let query_width_reserve = if busy {
        SEARCH_WIDTH_RESERVE_BUSY
    } else {
        SEARCH_WIDTH_RESERVE_IDLE
    };
    let input_w = (content_w - query_width_reserve).max(0.0);
    let search_input = Rect::new(0.0, SEARCH_ROW_Y, input_w, SEARCH_ROW_HEIGHT);
    let search_x = input_w + SEARCH_ROW_SPACING;
    let search_button = Rect::new(
        search_x,
        SEARCH_ROW_Y,
        SEARCH_BUTTON_WIDTH,
        SEARCH_ROW_HEIGHT,
    );
    let stop_button = busy.then(|| {
        Rect::new(
            search_x + SEARCH_BUTTON_WIDTH + SEARCH_ROW_SPACING,
            SEARCH_ROW_Y,
            STOP_BUTTON_WIDTH,
            SEARCH_ROW_HEIGHT,
        )
    });

    let source_tabs = Rect::new(0.0, SOURCE_TABS_Y, content_w, SOURCE_TABS_HEIGHT);

    let cand_w = candidates_width(content_w).min(content_w);
    let cand_h = (content_h - CANDIDATES_BOTTOM_RESERVE).max(0.0);
    let candidates = Rect::new(0.0, CANDIDATES_Y, cand_w, cand_h);
    let candidate_inner_width = (cand_w - CANDIDATE_PAD_X * 2.0).max(0.0);
    let candidate_title_width = (candidate_inner_width - CANDIDATE_SCORE_WIDTH).max(0.0);

    let preview_x = cand_w + COLUMN_GAP;
    let preview_w = (content_w - preview_x).max(0.0);
    let preview_h = (content_h - PREVIEW_PANEL_Y - PREVIEW_PANEL_BOTTOM_RESERVE).max(0.0);
    let preview_panel = Rect::new(preview_x, PREVIEW_PANEL_Y, preview_w, preview_h);

    let preview_header_w = (preview_w - PREVIEW_HEADER_PAD_X * 2.0).max(0.0);
    let preview_title = Rect::new(
        PREVIEW_HEADER_PAD_X,
        PREVIEW_TITLE_Y,
        preview_header_w,
        20.0,
    );
    let preview_subtitle = Rect::new(
        PREVIEW_HEADER_PAD_X,
        PREVIEW_SUBTITLE_Y,
        preview_header_w,
        16.0,
    );
    let preview_divider = Rect::new(
        PREVIEW_HEADER_PAD_X,
        PREVIEW_DIVIDER_Y,
        preview_header_w,
        PREVIEW_DIVIDER_HEIGHT,
    );
    // Exact QML asymmetric inset: `x: 18, width: parent.width - 28`.
    let preview_list_w = (preview_w - (PREVIEW_LIST_X + PREVIEW_LIST_RIGHT_INSET)).max(0.0);
    let preview_list_h = (preview_h - PREVIEW_LIST_Y - PREVIEW_LIST_BOTTOM_INSET).max(0.0);
    let preview_list = Rect::new(
        PREVIEW_LIST_X,
        PREVIEW_LIST_Y,
        preview_list_w,
        preview_list_h,
    );
    let preview_text_width = (preview_list_w - (PREVIEW_TIME_WIDTH + PREVIEW_LINE_GAP)).max(0.0);

    let community_w = sanitize_dim(community_button_width).max(UI_BUTTON_MIN_WIDTH);
    let footer_top = (content_h - FOOTER_COMPACT_BUTTON_HEIGHT).max(0.0);
    let community_button = community_button_visible.then(|| {
        Rect::new(
            0.0,
            footer_top,
            community_w.min(content_w),
            FOOTER_COMPACT_BUTTON_HEIGHT,
        )
    });

    let error_x = if let Some(btn) = community_button {
        btn.right() + FOOTER_ERROR_GAP
    } else {
        0.0
    };
    let error_w = (content_w - error_x - FOOTER_ERROR_RIGHT_RESERVE).max(0.0);
    let error_rect = Rect::new(
        error_x,
        (content_h - FOOTER_ERROR_HEIGHT).max(0.0),
        error_w,
        FOOTER_ERROR_HEIGHT,
    );

    LyricMatchLayout {
        card: Rect::new(card_x, card_y, card_w, card_h),
        content_width: content_w,
        content_height: content_h,
        close_button,
        query_width_reserve,
        search_input,
        search_button,
        stop_button,
        source_tabs,
        results_header_y: RESULTS_HEADER_Y,
        candidates,
        candidate_inner_width,
        candidate_title_width,
        preview_panel,
        preview_title,
        preview_subtitle,
        preview_divider,
        preview_list,
        preview_text_width,
        community_button,
        error_rect,
        footer_buttons_right: content_w,
        footer_buttons_bottom: content_h,
    }
}

// ---------------------------------------------------------------------------
// Exact AppTheme + LyricsMatchPopup palette
// ---------------------------------------------------------------------------

/// Color palette values encoded as `0xRRGGBB` (`rgb()`) or `0xRRGGBBAA` (`rgba()`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LyricMatchPalette {
    /// `Basic.Overlay.modal`: `#780e1520`
    pub scrim_rgba: u32,
    /// `background.color`: dark `#252d36`, light `#f7f8fb`
    pub card_bg_rgb: u32,
    /// `AppTheme.border`: dark `#56ffffff`, light `#8fffffff`
    pub card_border_rgba: u32,
    /// `AppTheme.textPrimary`
    pub text_primary_rgb: u32,
    /// `AppTheme.textSecondary`
    pub text_secondary_rgb: u32,
    /// `AppTheme.textMuted`
    pub text_muted_rgb: u32,
    /// `AppTheme.accent`
    pub accent_rgb: u32,
    /// `AppTheme.divider` (drawn with `opacity: 0.5` for preview divider)
    pub divider_rgba: u32,
    pub divider_half_rgba: u32,
    /// Query input & unselected source tab: dark `#353e49`, light `#e9edf3`
    pub field_bg_rgb: u32,
    /// Candidate unselected bg: dark `#303945`, light `#ffffff`
    pub candidate_bg_rgb: u32,
    /// Candidate selected bg: dark `#3b444e`, light `#e5e9ee`
    pub candidate_selected_bg_rgb: u32,
    /// Candidate unselected border: dark `#485361`, light `#dce2ea`
    pub candidate_border_rgb: u32,
    /// Standard badge bg: dark `#485361`, light `#eaf0f6`
    pub badge_bg_rgb: u32,
    /// Word-timing (`逐字`) badge bg: dark `#675042`, light `#fff0dc`
    pub badge_word_bg_rgb: u32,
    /// Preview panel bg: dark `#202731`, light `#ffffff`
    pub preview_bg_rgb: u32,
    /// Preview panel border: dark `#3f4b5a`, light `#e0e5ec`
    pub preview_border_rgb: u32,
    /// Selected tab foreground (`"white"`)
    pub tab_selected_text_rgb: u32,
    /// `UiButton.qml` surface/hover/pressed/border (`AppTheme.action*`)
    pub action_surface_rgba: u32,
    pub action_hover_rgba: u32,
    pub action_pressed_rgba: u32,
    pub action_border_rgba: u32,
}

impl LyricMatchPalette {
    pub const fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                scrim_rgba: 0x0e152078,
                card_bg_rgb: 0x252d36,
                card_border_rgba: 0xffffff56,
                text_primary_rgb: 0xf3f6f8,
                text_secondary_rgb: 0xbdc6cd,
                text_muted_rgb: 0x89959f,
                accent_rgb: 0xb5bdc5,
                divider_rgba: 0xffffff2e,
                divider_half_rgba: 0xffffff17,
                field_bg_rgb: 0x353e49,
                candidate_bg_rgb: 0x303945,
                candidate_selected_bg_rgb: 0x3b444e,
                candidate_border_rgb: 0x485361,
                badge_bg_rgb: 0x485361,
                badge_word_bg_rgb: 0x675042,
                preview_bg_rgb: 0x202731,
                preview_border_rgb: 0x3f4b5a,
                tab_selected_text_rgb: 0xffffff,
                action_surface_rgba: 0xffffff24,
                action_hover_rgba: 0xffffff38,
                action_pressed_rgba: 0xffffff50,
                action_border_rgba: 0xffffff24,
            }
        } else {
            Self {
                scrim_rgba: 0x0e152078,
                card_bg_rgb: 0xf7f8fb,
                card_border_rgba: 0xffffff8f,
                text_primary_rgb: 0x20262b,
                text_secondary_rgb: 0x68747c,
                text_muted_rgb: 0x858d93,
                accent_rgb: 0x58636d,
                divider_rgba: 0x00000026,
                divider_half_rgba: 0x00000013,
                field_bg_rgb: 0xe9edf3,
                candidate_bg_rgb: 0xffffff,
                candidate_selected_bg_rgb: 0xe5e9ee,
                candidate_border_rgb: 0xdce2ea,
                badge_bg_rgb: 0xeaf0f6,
                badge_word_bg_rgb: 0xfff0dc,
                preview_bg_rgb: 0xffffff,
                preview_border_rgb: 0xe0e5ec,
                tab_selected_text_rgb: 0xffffff,
                action_surface_rgba: 0x606a7418,
                action_hover_rgba: 0x606a7429,
                action_pressed_rgba: 0x606a7440,
                action_border_rgba: 0x606a7416,
            }
        }
    }

    pub const fn card_opaque_rgba(&self) -> u32 {
        (self.card_bg_rgb << 8) | 0xff
    }

    pub const fn button_bg_rgba(&self, hovered: bool, pressed: bool) -> u32 {
        if pressed {
            self.action_pressed_rgba
        } else if hovered {
            self.action_hover_rgba
        } else {
            self.action_surface_rgba
        }
    }

    pub const fn close_bg_rgba(&self, hovered: bool, pressed: bool) -> u32 {
        if pressed {
            self.action_pressed_rgba
        } else if hovered {
            self.action_hover_rgba
        } else {
            0x00000000
        }
    }

    pub const fn candidate_bg(&self, selected: bool) -> u32 {
        if selected {
            self.candidate_selected_bg_rgb
        } else {
            self.candidate_bg_rgb
        }
    }

    pub const fn candidate_border(&self, selected: bool) -> u32 {
        if selected {
            self.accent_rgb
        } else {
            self.candidate_border_rgb
        }
    }

    pub const fn badge_bg(&self, is_word_timing: bool) -> u32 {
        if is_word_timing {
            self.badge_word_bg_rgb
        } else {
            self.badge_bg_rgb
        }
    }
}

// ---------------------------------------------------------------------------
// Motion math & wheel delta helper
// ---------------------------------------------------------------------------

/// `AppTheme.duration(baseMs)`: `motionEnabled ? max(0, round(baseMs * motionScale)) : 0`.
pub fn effective_duration_ms(base_ms: u64, motion_enabled: bool, motion_scale: f32) -> u64 {
    if !motion_enabled {
        return 0;
    }
    let scale = if motion_scale.is_finite() && motion_scale > 0.0 {
        motion_scale
    } else {
        1.0
    };
    ((base_ms as f32) * scale).round().max(0.0) as u64
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0);
    let inv = 1.0 - u;
    1.0 - inv * inv * inv
}

/// Solves a 1D cubic bezier `(0,0)-(x1,y1)-(x2,y2)-(1,1)` for progress `t`.
fn cubic_bezier_coord(p1: f32, p2: f32, u: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

/// `RoundIconButton.qml:51`: `bezierCurve: [0.23, 1, 0.32, 1]`.
pub fn ease_round_button(t: f32) -> f32 {
    let target = t.clamp(0.0, 1.0);
    if target <= 0.0 || target >= 1.0 {
        return target;
    }
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    for _ in 0..18 {
        let mid = (lo + hi) * 0.5;
        if cubic_bezier_coord(0.23, 0.32, mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    cubic_bezier_coord(1.0, 1.0, (lo + hi) * 0.5)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Maps pointer/wheel deltas to horizontal scroll movement (pixels, positive = scroll right).
pub fn horizontal_wheel_scroll(pixel_x: f32, line_x: f32, pixel_y: f32, line_y: f32) -> f32 {
    if pixel_x.abs() > f32::EPSILON {
        -pixel_x
    } else if line_x.abs() > f32::EPSILON {
        -line_x * WHEEL_LINE_PX
    } else if pixel_y.abs() > f32::EPSILON {
        -pixel_y
    } else if line_y.abs() > f32::EPSILON {
        -line_y * WHEEL_LINE_PX
    } else {
        0.0
    }
}

/// Tracks popup open/close fade + scale transitions without idle redraws.
#[derive(Clone, Debug)]
pub struct LyricMatchMotionState {
    target_open: bool,
    opacity: f32,
    scale: f32,
    start_opacity: f32,
    start_scale: f32,
    started_at_ms: Option<u64>,
    duration_ms: u64,
    visible: bool,
    close_hovered: bool,
    close_pressed: bool,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LyricMatchMotionFrame {
    pub visible: bool,
    pub opacity: f32,
    pub scale: f32,
    pub animating: bool,
    pub just_settled_closed: bool,
    pub close_scale: f32,
    pub close_hovered: bool,
    pub close_pressed: bool,
}

impl Default for LyricMatchMotionState {
    fn default() -> Self {
        Self::new(false)
    }
}

impl LyricMatchMotionState {
    pub fn new(initially_open: bool) -> Self {
        Self {
            target_open: initially_open,
            opacity: if initially_open { 1.0 } else { 0.0 },
            scale: if initially_open {
                1.0
            } else {
                POPUP_INITIAL_SCALE
            },
            start_opacity: if initially_open { 1.0 } else { 0.0 },
            start_scale: if initially_open {
                1.0
            } else {
                POPUP_INITIAL_SCALE
            },
            started_at_ms: None,
            duration_ms: 0,
            visible: initially_open,
            close_hovered: false,
            close_pressed: false,
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn set_close_pointer(&mut self, hovered: bool, pressed: bool) {
        self.close_hovered = hovered;
        self.close_pressed = hovered && pressed;
    }

    pub fn release_close_press(&mut self) {
        self.close_pressed = false;
    }

    /// Advances the transition state to `now_ms`. Reverses smoothly from the
    /// current in-flight opacity/scale if `open` flips mid-animation.
    pub fn advance(
        &mut self,
        now_ms: u64,
        open: bool,
        motion_enabled: bool,
        motion_scale: f32,
        host_reduced_motion: bool,
    ) -> LyricMatchMotionFrame {
        let allow_motion = motion_enabled && !host_reduced_motion;
        let mut just_settled_closed = false;

        if open != self.target_open {
            self.target_open = open;
            if open {
                self.visible = true;
            }
            let base_ms = if open { POPUP_ENTER_MS } else { POPUP_EXIT_MS };
            let eff_ms = effective_duration_ms(base_ms, allow_motion, motion_scale);
            let target_opacity = if open { 1.0 } else { 0.0 };
            let target_scale = if open { 1.0 } else { POPUP_INITIAL_SCALE };
            let distance = (target_opacity - self.opacity).abs();

            if eff_ms == 0 || distance <= 0.001 {
                self.opacity = target_opacity;
                self.scale = target_scale;
                self.start_opacity = target_opacity;
                self.start_scale = target_scale;
                self.started_at_ms = None;
                self.duration_ms = 0;
                if !open && self.visible {
                    self.visible = false;
                    just_settled_closed = true;
                }
            } else {
                // Scale remaining duration proportionally to remaining distance
                // so fast reverse feels continuous instead of sluggish.
                let scaled_ms = ((eff_ms as f32) * distance).round().max(16.0) as u64;
                self.start_opacity = self.opacity;
                self.start_scale = self.scale;
                self.started_at_ms = Some(now_ms);
                self.duration_ms = scaled_ms;
            }
        }

        let mut animating = false;
        if let Some(started) = self.started_at_ms {
            if !allow_motion || self.duration_ms == 0 {
                let target_opacity = if self.target_open { 1.0 } else { 0.0 };
                let target_scale = if self.target_open {
                    1.0
                } else {
                    POPUP_INITIAL_SCALE
                };
                self.opacity = target_opacity;
                self.scale = target_scale;
                self.started_at_ms = None;
                self.duration_ms = 0;
                if !self.target_open && self.visible {
                    self.visible = false;
                    just_settled_closed = true;
                }
            } else {
                let elapsed = now_ms.saturating_sub(started);
                let raw_t = (elapsed as f32 / self.duration_ms as f32).clamp(0.0, 1.0);
                let eased = ease_out_cubic(raw_t);
                let target_opacity = if self.target_open { 1.0 } else { 0.0 };
                let target_scale = if self.target_open {
                    1.0
                } else {
                    POPUP_INITIAL_SCALE
                };
                self.opacity = lerp(self.start_opacity, target_opacity, eased);
                self.scale = lerp(self.start_scale, target_scale, eased);
                if raw_t >= 1.0 {
                    self.opacity = target_opacity;
                    self.scale = target_scale;
                    self.started_at_ms = None;
                    self.duration_ms = 0;
                    if !self.target_open && self.visible {
                        self.visible = false;
                        just_settled_closed = true;
                    }
                } else {
                    animating = true;
                }
            }
        }

        let close_scale = if self.close_pressed {
            CLOSE_PRESS_SCALE
        } else if self.close_hovered {
            CLOSE_HOVER_SCALE
        } else {
            1.0
        };

        LyricMatchMotionFrame {
            visible: self.visible,
            opacity: self.opacity,
            scale: self.scale,
            animating,
            just_settled_closed,
            close_scale,
            close_hovered: self.close_hovered,
            close_pressed: self.close_pressed,
        }
    }
}
