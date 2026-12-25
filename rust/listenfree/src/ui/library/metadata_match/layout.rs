//! Pure `std` layout geometry, palette, typography, and motion math for
//! ListenFree's original `MetadataMatchPopup.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/components/MetadataMatchPopup.qml`: lines 1-191
//! - `music_player_desktop/components/UiButton.qml`: lines 1-55
//! - `music_player_desktop/components/RoundIconButton.qml`: lines 1-146
//! - `music_player_desktop/components/SettingsSelect.qml`: lines 79-227 (dropdown styling)
//! - `music_player_desktop/components/CoverArt.qml`: lines 60-76
//! - `music_player_desktop/components/AppTheme.qml`: lines 36-114
//!
//! Zero GPUI dependencies so layout formulas compile and test standalone with
//! `rustc --edition=2024 --test -D warnings`.

#![allow(dead_code)]

// ---------------------------------------------------------------------------
// Geometry constants (1:1 from MetadataMatchPopup.qml & dependencies)
// ---------------------------------------------------------------------------

/// `MetadataMatchPopup.qml:44`: `Math.min(940, parent ? parent.width - 48 : 940)`
pub const POPUP_MAX_WIDTH: f32 = 940.0;
/// `MetadataMatchPopup.qml:45`: `Math.min(690, parent ? parent.height - 48 : 690)`
pub const POPUP_MAX_HEIGHT: f32 = 690.0;
/// Viewport margin reserved around the centered popup (`48`).
pub const POPUP_VIEWPORT_MARGIN: f32 = 48.0;
/// `MetadataMatchPopup.qml:46`: `padding: 24`
pub const POPUP_PADDING: f32 = 24.0;
/// `MetadataMatchPopup.qml:55`: `background: Rectangle { radius: 24 }`
pub const POPUP_RADIUS: f32 = 24.0;
/// Default border width for QML `Rectangle` borders (`1`).
pub const POPUP_BORDER_WIDTH: f32 = 1.0;
/// `AppTheme.qml:36-40`: `expandedPlayerCornerRadius (18) + playerEdgeMargin (14)`
pub const DEFAULT_OVERLAY_CORNER_RADIUS: f32 = 32.0;

// Header (`MetadataMatchPopup.qml:59-61`)
pub const TITLE_Y: f32 = 0.0;
pub const TITLE_FONT_SIZE: f32 = 23.0;
pub const SUBTITLE_Y: f32 = 34.0;
pub const SUBTITLE_FONT_SIZE: f32 = 11.0;

/// `MetadataMatchPopup.qml:61`: `RoundIconButton { diameter: 30; kind: "close"; transparentSurface: true }`
pub const CLOSE_BUTTON_DIAMETER: f32 = 30.0;
/// `RoundIconButton.qml:16`: `glyphSize: diameter * .52`
pub const CLOSE_GLYPH_SIZE: f32 = CLOSE_BUTTON_DIAMETER * 0.52;
pub const CLOSE_HOVER_SCALE: f32 = 1.025;
pub const CLOSE_PRESS_SCALE: f32 = 0.96;
pub const CLOSE_SCALE_MS: u64 = 120;

// Search row (`MetadataMatchPopup.qml:62-87`)
pub const SEARCH_ROW_Y: f32 = 64.0;
pub const SEARCH_ROW_HEIGHT: f32 = 38.0;
pub const SEARCH_ROW_SPACING: f32 = 10.0;
pub const SOURCE_COMBO_WIDTH: f32 = 120.0;
pub const SEARCH_BUTTON_WIDTH: f32 = 86.0;
/// `MetadataMatchPopup.qml:77`: `width: parent.width - 226` (`120 + 10 + 86 + 10`).
pub const SEARCH_QUERY_RESERVE: f32 =
    SOURCE_COMBO_WIDTH + SEARCH_ROW_SPACING + SEARCH_BUTTON_WIDTH + SEARCH_ROW_SPACING; // 226.0
pub const SEARCH_CONTROL_RADIUS: f32 = 12.0;
pub const SEARCH_COMBO_FONT_SIZE: f32 = 12.0;
pub const SEARCH_COMBO_PAD_LEFT: f32 = 12.0;
pub const SEARCH_COMBO_PAD_RIGHT: f32 = 24.0;
pub const SEARCH_COMBO_CHEVRON_RIGHT: f32 = 9.0;
pub const SEARCH_COMBO_CHEVRON_SIZE: f32 = 10.0;
pub const SEARCH_QUERY_PAD_LEFT: f32 = 36.0;
pub const SEARCH_QUERY_PAD_RIGHT: f32 = 12.0;
pub const SEARCH_QUERY_FONT_SIZE: f32 = 13.0;
pub const SEARCH_QUERY_FOCUS_BORDER_WIDTH: f32 = 1.0;
pub const SEARCH_ICON_X: f32 = 12.0;
pub const SEARCH_ICON_SIZE: f32 = 16.0;

// Dropdown menu styling (`SettingsSelect.qml:131-197`)
pub const SELECT_MENU_TOP_GAP: f32 = 3.0;
pub const SELECT_MENU_PAD: f32 = 5.0;
pub const SELECT_MENU_RADIUS: f32 = 11.0;
pub const SELECT_OPTION_HEIGHT: f32 = 34.0;
pub const SELECT_OPTION_RADIUS: f32 = 8.0;
pub const SELECT_OPTION_PAD_X: f32 = 11.0;
pub const SELECT_OPTION_FONT_SIZE: f32 = 12.0;

// UiButton (`UiButton.qml:13-22`)
pub const UI_BUTTON_MIN_WIDTH: f32 = 76.0;
pub const UI_BUTTON_SEARCH_HEIGHT: f32 = 38.0;
pub const UI_BUTTON_FOOTER_HEIGHT: f32 = 36.0;
pub const UI_BUTTON_RADIUS: f32 = 10.0;
pub const UI_BUTTON_FONT_SIZE: f32 = 14.0;
pub const UI_BUTTON_PAD_SUM: f32 = 28.0;
pub const UI_BUTTON_DISABLED_OPACITY: f32 = 0.45;
pub const UI_BUTTON_PRESS_SCALE: f32 = 0.97;
pub const UI_BUTTON_COLOR_MS: u64 = 110;
pub const UI_BUTTON_SCALE_MS: u64 = 100;

// Left column: candidate list (`MetadataMatchPopup.qml:88-122`)
pub const RESULTS_HEADER_Y: f32 = 120.0;
pub const RESULTS_HEADER_FONT_SIZE: f32 = 11.0;
pub const CANDIDATES_Y: f32 = 144.0;
/// `MetadataMatchPopup.qml:92`: `width: Math.round(parent.width * .43)`
pub const CANDIDATES_WIDTH_RATIO: f32 = 0.43;
/// `MetadataMatchPopup.qml:92`: `height: parent.height - 203`
pub const CANDIDATES_BOTTOM_RESERVE: f32 = 203.0;
pub const CANDIDATES_SPACING: f32 = 8.0;
pub const CANDIDATE_HEIGHT: f32 = 99.0;
pub const CANDIDATE_STRIDE: f32 = CANDIDATE_HEIGHT + CANDIDATES_SPACING; // 107.0
pub const CANDIDATE_RADIUS: f32 = 12.0;
pub const CANDIDATE_PAD_X: f32 = 13.0;
pub const CANDIDATE_PAD_Y: f32 = 12.0;
pub const CANDIDATE_INNER_SPACING: f32 = 6.0;
pub const CANDIDATE_TITLE_FONT_SIZE: f32 = 14.0;
pub const CANDIDATE_ARTIST_FONT_SIZE: f32 = 12.0;
pub const CANDIDATE_ALBUM_FONT_SIZE: f32 = 11.0;
pub const CANDIDATE_META_FONT_SIZE: f32 = 10.0;
pub const CANDIDATE_EMPTY_MARGIN_SUM: f32 = 28.0;
pub const CANDIDATE_EMPTY_FONT_SIZE: f32 = 13.0;

// Right column: field cards & artwork comparison (`MetadataMatchPopup.qml:123-178`)
pub const COLUMN_GAP: f32 = 16.0;
pub const RIGHT_COLUMN_Y: f32 = 120.0;
pub const RIGHT_COLUMN_SPACING: f32 = 8.0;
pub const RIGHT_HEADER_FONT_SIZE: f32 = 11.0;
pub const RIGHT_HEADER_HEIGHT_EST: f32 = 15.0;

pub const FIELD_CARD_HEIGHT: f32 = 72.0;
pub const FIELD_CARD_RADIUS: f32 = 12.0;
pub const CHECKBOX_X: f32 = 10.0;
pub const FIELD_CHECKBOX_Y: f32 = 1.0;
pub const ARTWORK_CHECKBOX_Y: f32 = 2.0;
pub const CHECKBOX_HEIGHT: f32 = 28.0;
pub const CHECKBOX_MARGIN_SUM: f32 = 20.0;
pub const CHECKBOX_INDICATOR_X: f32 = 3.0;
pub const CHECKBOX_INDICATOR_Y: f32 = 6.0;
pub const CHECKBOX_INDICATOR_SIZE: f32 = 16.0;
pub const CHECKBOX_INDICATOR_RADIUS: f32 = 5.0;
pub const CHECKBOX_CHECK_GLYPH: &str = "✓";
pub const CHECKBOX_CHECK_FONT_SIZE: f32 = 12.0;
pub const CHECKBOX_LABEL_LEFT_PAD: f32 = 28.0;
pub const CHECKBOX_LABEL_FONT_SIZE: f32 = 12.0;

pub const FIELD_TEXT_X: f32 = 15.0;
pub const FIELD_TEXT_MARGIN_SUM: f32 = 30.0;
pub const FIELD_CURRENT_Y: f32 = 31.0;
pub const FIELD_NEW_Y: f32 = 50.0;
pub const FIELD_VALUE_FONT_SIZE: f32 = 11.0;

// Artwork comparison card (`MetadataMatchPopup.qml:151-176`)
pub const ARTWORK_CARD_HEIGHT: f32 = 146.0;
pub const ARTWORK_CARD_RADIUS: f32 = 12.0;
pub const ARTWORK_COVER_Y: f32 = 36.0;
pub const ARTWORK_COVER_SIZE: f32 = 80.0;
pub const ARTWORK_COVER_RADIUS: f32 = 8.0;
pub const ARTWORK_CURRENT_X: f32 = 15.0;
pub const ARTWORK_ARROW_X: f32 = 110.0;
pub const ARTWORK_ARROW_Y: f32 = 65.0;
pub const ARTWORK_ARROW_SIZE: f32 = 18.0;
pub const ARTWORK_PREVIEW_X: f32 = 144.0;
pub const ARTWORK_CAPTION_Y: f32 = 122.0;
pub const ARTWORK_CAPTION_FONT_SIZE: f32 = 10.0;
pub const ARTWORK_STATUS_X: f32 = 240.0;
pub const ARTWORK_STATUS_Y: f32 = 42.0;
pub const ARTWORK_STATUS_RIGHT_PAD: f32 = 14.0;
pub const ARTWORK_STATUS_FONT_SIZE: f32 = 11.0;
pub const ARTWORK_STATUS_LINE_HEIGHT: f32 = 11.0 * 1.4;
/// Minimum readable side-by-side status text width before stacking below captions.
pub const ARTWORK_COMPACT_MIN_STATUS_WIDTH: f32 = 68.0;
pub const ARTWORK_COMPACT_THRESHOLD: f32 =
    ARTWORK_STATUS_X + ARTWORK_STATUS_RIGHT_PAD + ARTWORK_COMPACT_MIN_STATUS_WIDTH; // 322.0
pub const ARTWORK_COMPACT_STATUS_Y: f32 = 142.0;
pub const ARTWORK_COMPACT_STATUS_HEIGHT: f32 = 36.0;
pub const ARTWORK_COMPACT_CARD_HEIGHT: f32 = 188.0;

/// `CoverArt.qml:74-75`: bare rounded `#8597a5` placeholder with `LISTENFREE_MUSIC` glyph.
pub const COVER_PLACEHOLDER_RGB: u32 = 0x8597_a5;
pub const COVER_PLACEHOLDER_GLYPH_RGBA: u32 = 0xffff_ffe0;
pub const COVER_PLACEHOLDER_ICON_SIZE: f32 = 30.0;

pub const FOOTER_NOTE_FONT_SIZE: f32 = 11.0;
pub const FOOTER_NOTE_LINE_HEIGHT: f32 = 11.0 * 1.3;
pub const FOOTER_NOTE_EST_HEIGHT: f32 = 32.0;

// Footer (`MetadataMatchPopup.qml:179-189`)
pub const FOOTER_BUTTON_SPACING: f32 = 9.0;
/// Gap between the right-column scroll region bottom and the footer buttons top.
pub const RIGHT_COLUMN_FOOTER_GAP: f32 = 12.0;

// Popup transition envelope (project modal polish; 0ms under reduced motion or motion disabled).
pub const POPUP_ENTER_MS: u64 = 180;
pub const POPUP_EXIT_MS: u64 = 160;
pub const POPUP_INITIAL_SCALE: f32 = 0.96;

// ---------------------------------------------------------------------------
// Geometry primitives & solver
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

/// Complete layout metrics for `MetadataMatchPopup.qml`.
/// Coordinates for children inside `contentItem` are relative to the padded
/// content box (`(card.x + 24, card.y + 24)`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct MetadataMatchLayout {
    pub card: Rect,
    pub content_width: f32,
    pub content_height: f32,
    pub close_button: Rect,
    pub source_combo: Rect,
    pub search_input: Rect,
    pub search_button: Rect,
    pub results_header_y: f32,
    pub candidates: Rect,
    pub candidate_inner_width: f32,
    pub right_column: Rect,
    pub right_content_min_height: f32,
    pub right_scroll_needed: bool,
    pub compact_artwork_status: bool,
    pub artwork_card_height: f32,
    pub artwork_status: Rect,
    pub cancel_button: Rect,
    pub fill_button: Rect,
    pub footer_top_y: f32,
}

#[inline]
fn sanitize_dim(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

/// Exact QML formula (`MetadataMatchPopup.qml:44`): `Math.min(940, parent.width - 48)`.
pub fn popup_card_width(viewport_width: f32) -> f32 {
    (sanitize_dim(viewport_width) - POPUP_VIEWPORT_MARGIN)
        .max(0.0)
        .min(POPUP_MAX_WIDTH)
}

/// Exact QML formula (`MetadataMatchPopup.qml:45`): `Math.min(690, parent.height - 48)`.
pub fn popup_card_height(viewport_height: f32) -> f32 {
    (sanitize_dim(viewport_height) - POPUP_VIEWPORT_MARGIN)
        .max(0.0)
        .min(POPUP_MAX_HEIGHT)
}

/// Exact QML formula (`MetadataMatchPopup.qml:92`): `Math.round(contentWidth * 0.43)`.
pub fn candidates_width(content_width: f32) -> f32 {
    (sanitize_dim(content_width) * CANDIDATES_WIDTH_RATIO)
        .round()
        .max(0.0)
}

/// Estimates `UiButton.qml:13` implicit width (`Math.max(76, textWidth + 28)`).
pub fn estimate_ui_button_width(label: &str) -> f32 {
    let mut text_w = 0.0_f32;
    for ch in label.chars() {
        if ch.is_ascii() {
            text_w += if ch.is_whitespace() {
                UI_BUTTON_FONT_SIZE * 0.30
            } else {
                UI_BUTTON_FONT_SIZE * 0.56
            };
        } else {
            text_w += UI_BUTTON_FONT_SIZE * 1.02;
        }
    }
    (text_w + UI_BUTTON_PAD_SUM).ceil().max(UI_BUTTON_MIN_WIDTH)
}

/// Computes exact `MetadataMatchPopup.qml` layout geometry for `(viewport_width, viewport_height)`.
///
/// Narrow-window refinements (without dropping any control):
/// - When `content_width < 226` (degenerate tiny viewport), `source_combo` and
///   `search_button` scale down proportionally so no rect overflows or goes negative.
/// - When `right_column.width < ARTWORK_COMPACT_THRESHOLD (322)`, artwork status
///   stacks below the two `80×80` cover captions instead of squeezing to a few pixels.
/// - When `right_content_min_height > right_column.height`, the caller enables
///   vertical scrolling in the right column so footer buttons never overlap fields.
pub fn compute_layout(
    viewport_width: f32,
    viewport_height: f32,
    cancel_label: &str,
    fill_label: &str,
) -> MetadataMatchLayout {
    let vw = sanitize_dim(viewport_width);
    let vh = sanitize_dim(viewport_height);
    let card_w = popup_card_width(vw);
    let card_h = popup_card_height(vh);
    let card_x = (vw - card_w) * 0.5;
    let card_y = (vh - card_h) * 0.5;

    let content_w = (card_w - POPUP_PADDING * 2.0).max(0.0);
    let content_h = (card_h - POPUP_PADDING * 2.0).max(0.0);

    let close_button = Rect::new(
        (content_w - CLOSE_BUTTON_DIAMETER).max(0.0),
        0.0,
        CLOSE_BUTTON_DIAMETER.min(content_w),
        CLOSE_BUTTON_DIAMETER.min(content_h),
    );

    // Search row (`MetadataMatchPopup.qml:62-87`)
    let (source_w, query_w, search_w) = if content_w >= SEARCH_QUERY_RESERVE {
        (
            SOURCE_COMBO_WIDTH,
            (content_w - SEARCH_QUERY_RESERVE).max(0.0),
            SEARCH_BUTTON_WIDTH,
        )
    } else {
        let usable = (content_w - SEARCH_ROW_SPACING).max(0.0);
        let ratio = SOURCE_COMBO_WIDTH / (SOURCE_COMBO_WIDTH + SEARCH_BUTTON_WIDTH);
        let sw = (usable * ratio).round().clamp(0.0, usable);
        let bw = (usable - sw).max(0.0);
        (sw, 0.0, bw)
    };
    let source_combo = Rect::new(0.0, SEARCH_ROW_Y, source_w, SEARCH_ROW_HEIGHT);
    let search_input = Rect::new(
        source_combo.right()
            + if query_w > 0.0 {
                SEARCH_ROW_SPACING
            } else {
                0.0
            },
        SEARCH_ROW_Y,
        query_w,
        SEARCH_ROW_HEIGHT,
    );
    let search_button = Rect::new(
        (content_w - search_w).max(0.0),
        SEARCH_ROW_Y,
        search_w,
        SEARCH_ROW_HEIGHT,
    );

    // Left column (`MetadataMatchPopup.qml:88-92`)
    let cand_w = candidates_width(content_w);
    let cand_h = (content_h - CANDIDATES_BOTTOM_RESERVE).max(0.0);
    let candidates = Rect::new(0.0, CANDIDATES_Y, cand_w, cand_h);
    let candidate_inner_width = (cand_w - CANDIDATE_PAD_X * 2.0).max(0.0);

    // Footer buttons (`MetadataMatchPopup.qml:179-189`)
    let fill_w = estimate_ui_button_width(fill_label).min(content_w);
    let cancel_w = estimate_ui_button_width(cancel_label)
        .min((content_w - fill_w - FOOTER_BUTTON_SPACING).max(0.0));
    let footer_top_y = (content_h - UI_BUTTON_FOOTER_HEIGHT).max(0.0);
    let fill_button = Rect::new(
        (content_w - fill_w).max(0.0),
        footer_top_y,
        fill_w,
        UI_BUTTON_FOOTER_HEIGHT,
    );
    let cancel_button = Rect::new(
        (fill_button.x - FOOTER_BUTTON_SPACING - cancel_w).max(0.0),
        footer_top_y,
        cancel_w,
        UI_BUTTON_FOOTER_HEIGHT,
    );

    // Right column (`MetadataMatchPopup.qml:123-178`)
    let right_x = (cand_w + COLUMN_GAP).min(content_w);
    let right_w = (content_w - right_x).max(0.0);
    let right_h = (footer_top_y - RIGHT_COLUMN_FOOTER_GAP - RIGHT_COLUMN_Y).max(0.0);
    let right_column = Rect::new(right_x, RIGHT_COLUMN_Y, right_w, right_h);

    let compact_artwork_status = right_w < ARTWORK_COMPACT_THRESHOLD;
    let artwork_card_height = if compact_artwork_status {
        ARTWORK_COMPACT_CARD_HEIGHT
    } else {
        ARTWORK_CARD_HEIGHT
    };
    let artwork_status = if compact_artwork_status {
        Rect::new(
            ARTWORK_CURRENT_X,
            ARTWORK_COMPACT_STATUS_Y,
            (right_w - ARTWORK_CURRENT_X - ARTWORK_STATUS_RIGHT_PAD).max(0.0),
            ARTWORK_COMPACT_STATUS_HEIGHT,
        )
    } else {
        Rect::new(
            ARTWORK_STATUS_X,
            ARTWORK_STATUS_Y,
            (right_w - ARTWORK_STATUS_X - ARTWORK_STATUS_RIGHT_PAD).max(0.0),
            (ARTWORK_CARD_HEIGHT - ARTWORK_STATUS_Y - 12.0).max(0.0),
        )
    };

    // Heading + 3 field cards + artwork card + footer note with 8px spacing between all 6 items.
    let right_content_min_height = RIGHT_HEADER_HEIGHT_EST
        + RIGHT_COLUMN_SPACING
        + 3.0 * FIELD_CARD_HEIGHT
        + 2.0 * RIGHT_COLUMN_SPACING
        + RIGHT_COLUMN_SPACING
        + artwork_card_height
        + RIGHT_COLUMN_SPACING
        + FOOTER_NOTE_EST_HEIGHT;
    let right_scroll_needed = right_content_min_height > right_h;

    MetadataMatchLayout {
        card: Rect::new(card_x, card_y, card_w, card_h),
        content_width: content_w,
        content_height: content_h,
        close_button,
        source_combo,
        search_input,
        search_button,
        results_header_y: RESULTS_HEADER_Y,
        candidates,
        candidate_inner_width,
        right_column,
        right_content_min_height,
        right_scroll_needed,
        compact_artwork_status,
        artwork_card_height,
        artwork_status,
        cancel_button,
        fill_button,
        footer_top_y,
    }
}

/// Height of the `SettingsSelect.qml`-styled dropdown menu (`options * 34 + 10`).
pub fn source_menu_height(option_count: usize) -> f32 {
    option_count as f32 * SELECT_OPTION_HEIGHT + SELECT_MENU_PAD * 2.0
}

// ---------------------------------------------------------------------------
// Palette (exact QML #AARRGGBB -> GPUI 0xRRGGBBAA / 0xRRGGBB conversion)
// ---------------------------------------------------------------------------

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MetadataMatchPalette {
    pub is_dark: bool,
    pub scrim_rgba: u32,
    pub card_bg_rgba: u32,
    pub border_rgba: u32,
    pub input_bg_rgb: u32,
    pub candidate_bg_rgb: u32,
    pub candidate_selected_bg_rgb: u32,
    pub candidate_border_rgb: u32,
    pub field_card_bg_rgb: u32,
    pub accent_rgb: u32,
    pub text_primary_rgb: u32,
    pub text_secondary_rgb: u32,
    pub text_muted_rgb: u32,
    pub action_surface_rgba: u32,
    pub action_hover_rgba: u32,
    pub action_pressed_rgba: u32,
    pub action_border_rgba: u32,
    pub checkbox_check_rgb: u32,
    pub menu_bg_rgba: u32,
    pub menu_border_rgb: u32,
    pub menu_highlight_rgba: u32,
    pub menu_text_rgb: u32,
    pub menu_inner_edge_rgba: u32,
    pub cover_placeholder_rgb: u32,
    pub cover_placeholder_glyph_rgba: u32,
}

impl MetadataMatchPalette {
    pub const fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                is_dark: true,
                // MetadataMatchPopup.qml:56 `#780e1520`
                scrim_rgba: 0x0e15_2078,
                // MetadataMatchPopup.qml:55 `#252d36`
                card_bg_rgba: 0x252d_36ff,
                // AppTheme.qml:108 `#56ffffff`
                border_rgba: 0xffff_ff56,
                // MetadataMatchPopup.qml:71, 82 `#353e49`
                input_bg_rgb: 0x353e_49,
                // MetadataMatchPopup.qml:101 `#303945` / `#3b444e`
                candidate_bg_rgb: 0x3039_45,
                candidate_selected_bg_rgb: 0x3b44_4e,
                // MetadataMatchPopup.qml:102 `#485361`
                candidate_border_rgb: 0x4853_61,
                // MetadataMatchPopup.qml:134, 153 `#303945`
                field_card_bg_rgb: 0x3039_45,
                // AppTheme.qml:88 `#b5bdc5`
                accent_rgb: 0xb5bd_c5,
                // AppTheme.qml:99-101
                text_primary_rgb: 0xf3f6_f8,
                text_secondary_rgb: 0xbdc6_cd,
                text_muted_rgb: 0x8995_9f,
                // AppTheme.qml:89-92 (canvasDark = true)
                action_surface_rgba: 0xffff_ff24,
                action_hover_rgba: 0xffff_ff38,
                action_pressed_rgba: 0xffff_ff50,
                action_border_rgba: 0xffff_ff24,
                checkbox_check_rgb: 0xffff_ff,
                // SettingsSelect.qml:152-194 (dark)
                menu_bg_rgba: 0x3842_4cf2,
                menu_border_rgb: 0x6672_7c,
                menu_highlight_rgba: 0x4f64_7534,
                menu_text_rgb: 0xf0f4_f7,
                menu_inner_edge_rgba: 0xffff_ff12,
                cover_placeholder_rgb: COVER_PLACEHOLDER_RGB,
                cover_placeholder_glyph_rgba: COVER_PLACEHOLDER_GLYPH_RGBA,
            }
        } else {
            Self {
                is_dark: false,
                // MetadataMatchPopup.qml:56 `#780e1520`
                scrim_rgba: 0x0e15_2078,
                // MetadataMatchPopup.qml:55 `#f7f8fb`
                card_bg_rgba: 0xf7f8_fbff,
                // AppTheme.qml:108 `#8fffffff`
                border_rgba: 0xffff_ff8f,
                // MetadataMatchPopup.qml:71, 82 `#e9edf3`
                input_bg_rgb: 0xe9ed_f3,
                // MetadataMatchPopup.qml:101 `#ffffff` / `#e6f2fc`
                candidate_bg_rgb: 0xffff_ff,
                candidate_selected_bg_rgb: 0xe6f2_fc,
                // MetadataMatchPopup.qml:102 `#dce2ea`
                candidate_border_rgb: 0xdce2_ea,
                // MetadataMatchPopup.qml:134, 153 `#ffffff`
                field_card_bg_rgb: 0xffff_ff,
                // AppTheme.qml:88 `#58636d`
                accent_rgb: 0x5863_6d,
                // AppTheme.qml:99-101
                text_primary_rgb: 0x2026_2b,
                text_secondary_rgb: 0x6874_7c,
                text_muted_rgb: 0x858d_93,
                // AppTheme.qml:89-92 (canvasDark = false)
                action_surface_rgba: 0x606a_7418,
                action_hover_rgba: 0x606a_7429,
                action_pressed_rgba: 0x606a_7440,
                action_border_rgba: 0x606a_7416,
                checkbox_check_rgb: 0xffff_ff,
                // SettingsSelect.qml:152-194 (light)
                menu_bg_rgba: 0xffff_fff7,
                menu_border_rgb: 0xd7da_dd,
                menu_highlight_rgba: 0xdbee_f9ff,
                menu_text_rgb: 0x2528_2b,
                menu_inner_edge_rgba: 0xffff_ff8a,
                cover_placeholder_rgb: COVER_PLACEHOLDER_RGB,
                cover_placeholder_glyph_rgba: COVER_PLACEHOLDER_GLYPH_RGBA,
            }
        }
    }

    pub const fn candidate_bg(self, selected: bool) -> u32 {
        if selected {
            self.candidate_selected_bg_rgb
        } else {
            self.candidate_bg_rgb
        }
    }

    pub const fn candidate_border(self, selected: bool) -> u32 {
        if selected {
            self.accent_rgb
        } else {
            self.candidate_border_rgb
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

    pub const fn close_bg_rgba(self, hovered: bool, pressed: bool) -> u32 {
        if pressed {
            self.action_pressed_rgba
        } else if hovered {
            self.action_hover_rgba
        } else {
            0x0000_0000
        }
    }

    /// Checkbox indicator uses `accent_rgb` when checked, transparent otherwise.
    /// Unchecked border uses `text_muted_rgb` (`MetadataMatchPopup.qml:142, 161`).
    pub const fn checkbox_border_rgb(self, checked: bool) -> u32 {
        if checked {
            self.accent_rgb
        } else {
            self.text_muted_rgb
        }
    }
}

// ---------------------------------------------------------------------------
// Motion curves & zero-idle-redraw transition state
// ---------------------------------------------------------------------------

#[inline]
pub fn ease_out_cubic(t: f32) -> f32 {
    if !t.is_finite() {
        return 1.0;
    }
    let x = t.clamp(0.0, 1.0);
    let inv = 1.0 - x;
    1.0 - inv * inv * inv
}

#[inline]
fn cubic_bezier_sample(p1: f32, p2: f32, u: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

/// Evaluates QML `Easing.BezierSpline` curve `[0.23, 1.0, 0.32, 1.0]` used by `RoundIconButton.qml:51`.
pub fn ease_round_button(t: f32) -> f32 {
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
        if cubic_bezier_sample(0.23, 0.32, mid) < target_x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    cubic_bezier_sample(1.0, 1.0, 0.5 * (lo + hi)).clamp(0.0, 1.0)
}

pub fn effective_duration_ms(
    base_ms: u64,
    motion_enabled: bool,
    motion_scale: f32,
    reduced_motion: bool,
) -> u64 {
    if !motion_enabled || reduced_motion || !motion_scale.is_finite() || motion_scale <= 0.0 {
        return 0;
    }
    ((base_ms as f32) * motion_scale.clamp(0.0, 2.0)).round() as u64
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct MetadataMatchMotionFrame {
    pub visible: bool,
    pub opacity: f32,
    pub scale: f32,
    pub close_scale: f32,
    pub close_hovered: bool,
    pub close_pressed: bool,
    pub animating: bool,
    pub just_settled_closed: bool,
}

#[derive(Clone, Debug)]
struct ScalarTrack {
    from: f32,
    to: f32,
    current: f32,
    start_ms: u64,
    duration_ms: u64,
    active: bool,
}

impl ScalarTrack {
    fn settled(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            current: value,
            start_ms: 0,
            duration_ms: 0,
            active: false,
        }
    }

    fn retarget(&mut self, target: f32, now_ms: u64, duration_ms: u64) {
        if (self.to - target).abs() <= f32::EPSILON {
            if duration_ms == 0 {
                self.current = target;
                self.from = target;
                self.active = false;
            }
            return;
        }
        self.to = target;
        if duration_ms == 0 {
            self.from = target;
            self.current = target;
            self.duration_ms = 0;
            self.active = false;
        } else {
            self.from = self.current;
            self.start_ms = now_ms;
            self.duration_ms = duration_ms;
            self.active = true;
        }
    }

    fn advance(&mut self, now_ms: u64, ease: fn(f32) -> f32) -> bool {
        if !self.active {
            return false;
        }
        let elapsed = now_ms.saturating_sub(self.start_ms);
        if self.duration_ms == 0 || elapsed >= self.duration_ms {
            self.current = self.to;
            self.from = self.to;
            self.active = false;
            return false;
        }
        let t = (elapsed as f32) / (self.duration_ms as f32);
        self.current = self.from + (self.to - self.from) * ease(t);
        true
    }
}

/// Pure-std animation state ensuring zero `request_animation_frame()` calls when idle.
#[derive(Clone, Debug)]
pub struct MetadataMatchMotionState {
    last_open: bool,
    opacity: ScalarTrack,
    scale: ScalarTrack,
    close_hovered: bool,
    close_pressed: bool,
    close_scale: ScalarTrack,
    was_visible: bool,
}

impl MetadataMatchMotionState {
    pub fn new(initially_open: bool) -> Self {
        let opacity = if initially_open { 1.0 } else { 0.0 };
        let scale = if initially_open {
            1.0
        } else {
            POPUP_INITIAL_SCALE
        };
        Self {
            last_open: initially_open,
            opacity: ScalarTrack::settled(opacity),
            scale: ScalarTrack::settled(scale),
            close_hovered: false,
            close_pressed: false,
            close_scale: ScalarTrack::settled(1.0),
            was_visible: initially_open,
        }
    }

    pub fn is_visible(&self) -> bool {
        self.last_open || self.opacity.current > 0.01
    }

    pub fn set_close_pointer(&mut self, hovered: bool, pressed: bool) {
        self.close_hovered = hovered;
        self.close_pressed = hovered && pressed;
    }

    pub fn release_close_press(&mut self) {
        self.close_pressed = false;
    }

    pub fn advance(
        &mut self,
        now_ms: u64,
        open: bool,
        motion_enabled: bool,
        motion_scale: f32,
        reduced_motion: bool,
    ) -> MetadataMatchMotionFrame {
        let popup_dur = effective_duration_ms(
            if open { POPUP_ENTER_MS } else { POPUP_EXIT_MS },
            motion_enabled,
            motion_scale,
            reduced_motion,
        );
        if open != self.last_open {
            self.last_open = open;
            if open {
                self.opacity.retarget(1.0, now_ms, popup_dur);
                self.scale.retarget(1.0, now_ms, popup_dur);
            } else {
                self.close_hovered = false;
                self.close_pressed = false;
                self.opacity.retarget(0.0, now_ms, popup_dur);
                self.scale.retarget(POPUP_INITIAL_SCALE, now_ms, popup_dur);
            }
        } else if popup_dur == 0 && (self.opacity.active || self.scale.active) {
            self.opacity.retarget(self.opacity.to, now_ms, 0);
            self.scale.retarget(self.scale.to, now_ms, 0);
        }

        let close_target = if self.close_pressed {
            CLOSE_PRESS_SCALE
        } else if self.close_hovered {
            CLOSE_HOVER_SCALE
        } else {
            1.0
        };
        let close_dur =
            effective_duration_ms(CLOSE_SCALE_MS, motion_enabled, motion_scale, reduced_motion);
        self.close_scale.retarget(close_target, now_ms, close_dur);

        let a1 = self.opacity.advance(now_ms, ease_out_cubic);
        let a2 = self.scale.advance(now_ms, ease_out_cubic);
        let a3 = self.close_scale.advance(now_ms, ease_round_button);

        let visible = open || self.opacity.current > 0.01;
        let just_settled_closed = !open && self.was_visible && !visible;
        self.was_visible = visible;

        MetadataMatchMotionFrame {
            visible,
            opacity: self.opacity.current.clamp(0.0, 1.0),
            scale: self.scale.current.clamp(0.5, 1.5),
            close_scale: self.close_scale.current.clamp(0.5, 1.5),
            close_hovered: self.close_hovered,
            close_pressed: self.close_pressed,
            animating: a1 || a2 || a3,
            just_settled_closed,
        }
    }
}
