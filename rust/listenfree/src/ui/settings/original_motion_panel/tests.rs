//! Standalone unit tests for ListenFree's original General / Display settings
//! cards (`layout` + `model`).
//! Compiled and executed under `rustc --edition=2024 --test -D warnings`.

use super::layout::{
    ANIM_DETAIL_FONT_SIZE, ANIM_DETAIL_LEFT, ANIM_DETAIL_TO_SWITCH_GAP, ANIM_DETAIL_TOP,
    ANIM_SWITCH_RIGHT, ANIM_SWITCH_TOP, ANIM_TITLE_FONT_SIZE, ANIM_TITLE_LEFT, ANIM_TITLE_TOP,
    ANIMATION_CARD_FULL_HEIGHT, ANIMATION_CARD_HEIGHT_ANIM_MS, ANIMATION_ROW_HEIGHT,
    BRIGHT_MOTION_SCALE, CARD_BORDER_WIDTH, CARD_PAD_X, CARD_RADIUS, EasingKind,
    FONT_FAMILY_WINDOWS, MotionPanelPalette, REFRESH_BUTTON_BORDER_WIDTH, REFRESH_BUTTON_FONT_SIZE,
    REFRESH_BUTTON_HEIGHT, REFRESH_BUTTON_RADIUS, REFRESH_BUTTON_SPACING, REFRESH_BUTTON_WIDTH,
    REFRESH_CARD_HEIGHT, REFRESH_CARD_MARGIN, REFRESH_COLUMN_SPACING, REFRESH_DETAIL_FONT_SIZE,
    REFRESH_TITLE_FONT_SIZE, SECTION_BODY_SPACING, SECTION_TITLE_FONT_SIZE, STYLE_ROW_HEIGHT,
    STYLE_TAB_BOTTOM, STYLE_TAB_LEFT, SWITCH_COLOR_ANIM_MS, SWITCH_DISABLED_OPACITY,
    SWITCH_FOCUS_BORDER_WIDTH, SWITCH_HEIGHT, SWITCH_HOVER_OPACITY, SWITCH_IDLE_OPACITY,
    SWITCH_RADIUS, SWITCH_THUMB_ANIM_MS, SWITCH_THUMB_BORDER_WIDTH, SWITCH_THUMB_INSET,
    SWITCH_THUMB_OFF_X, SWITCH_THUMB_ON_X, SWITCH_THUMB_RADIUS, SWITCH_THUMB_SIZE, SWITCH_WIDTH,
    ScalarAnimator, TAB_BORDER_WIDTH, TAB_CELL_HEIGHT, TAB_CELL_RADIUS, TAB_CELL_WIDTH,
    TAB_COLOR_ANIM_MS, TAB_FONT_SIZE, TAB_OUTER_PADDING, TAB_OUTER_RADIUS, TAB_SLIDE_ANIM_MS,
    TAB_SLIDE_BEZIER, TAB_TOTAL_HEIGHT, TAB_TOTAL_WIDTH, UNAVAILABLE_CONTROL_OPACITY,
    compute_panel_layout, cubic_bezier_ease, ease_out_cubic, effective_duration_ms, lerp_rgba,
    switch_thumb_x, tab_indicator_x, tab_slide_ease,
};
use super::model::{
    DEFAULT_UNAVAILABLE_MOTION_ENABLED_EN, DEFAULT_UNAVAILABLE_MOTION_ENABLED_ZH,
    DEFAULT_UNAVAILABLE_MOTION_STYLE_EN, DEFAULT_UNAVAILABLE_MOTION_STYLE_ZH,
    DEFAULT_UNAVAILABLE_REFRESH_RATE_EN, DEFAULT_UNAVAILABLE_REFRESH_RATE_ZH,
    GENERAL_CATEGORY_INDEX, KEY_MOTION_ENABLED, KEY_MOTION_STYLE, KEY_REFRESH_RATE_LIMIT,
    MotionPanelCapabilities, MotionPanelIntent, MotionPanelSnapshot, MotionPanelState,
    MotionStyle, RefreshRateLimit, TEXT_ANIMATION_DETAIL_EN, TEXT_ANIMATION_DETAIL_ZH,
    TEXT_ANIMATION_TITLE_EN, TEXT_ANIMATION_TITLE_ZH, TEXT_REFRESH_DETAIL_EN,
    TEXT_REFRESH_DETAIL_ZH, TEXT_REFRESH_TITLE_EN, TEXT_REFRESH_TITLE_ZH,
    TEXT_SECTION_DISPLAY_EN, TEXT_SECTION_DISPLAY_ZH, compute_visibility, has_matches_for_filter,
};

fn approx_eq(a: f32, b: f32, tol: f32) {
    assert!(
        (a - b).abs() <= tol,
        "expected {a} ≈ {b} (diff {}, tol {tol})",
        (a - b).abs()
    );
}

#[test]
fn pinned_qml_geometry_and_keys_match_exactly() {
    assert_eq!(KEY_MOTION_ENABLED, "ui.motionEnabled");
    assert_eq!(KEY_MOTION_STYLE, "ui.motionStyle");
    assert_eq!(KEY_REFRESH_RATE_LIMIT, "ui.refreshRateLimit");
    assert_eq!(FONT_FAMILY_WINDOWS, "Microsoft YaHei UI");
    assert_eq!(SECTION_BODY_SPACING, 13.0);
    assert_eq!(SECTION_TITLE_FONT_SIZE, 10.0);

    assert_eq!(CARD_RADIUS, 14.0);
    assert_eq!(CARD_BORDER_WIDTH, 1.0);
    assert_eq!(CARD_PAD_X, 16.0);
    assert_eq!(ANIMATION_ROW_HEIGHT, 86.0);
    assert_eq!(STYLE_ROW_HEIGHT, 50.0);
    assert_eq!(ANIMATION_CARD_FULL_HEIGHT, 136.0);
    assert_eq!(ANIMATION_CARD_HEIGHT_ANIM_MS, 180.0);
    assert_eq!(ANIM_TITLE_LEFT, 16.0);
    assert_eq!(ANIM_TITLE_TOP, 15.0);
    assert_eq!(ANIM_TITLE_FONT_SIZE, 14.0);
    assert_eq!(ANIM_DETAIL_LEFT, 16.0);
    assert_eq!(ANIM_DETAIL_TOP, 39.0);
    assert_eq!(ANIM_DETAIL_TO_SWITCH_GAP, 18.0);
    assert_eq!(ANIM_DETAIL_FONT_SIZE, 11.0);
    assert_eq!(ANIM_SWITCH_RIGHT, 16.0);
    assert_eq!(ANIM_SWITCH_TOP, 15.0);
    assert_eq!(STYLE_TAB_LEFT, 16.0);
    assert_eq!(STYLE_TAB_BOTTOM, 12.0);

    assert_eq!(SWITCH_WIDTH, 48.0);
    assert_eq!(SWITCH_HEIGHT, 26.0);
    assert_eq!(SWITCH_RADIUS, 13.0);
    assert_eq!(SWITCH_THUMB_SIZE, 22.0);
    assert_eq!(SWITCH_THUMB_RADIUS, 11.0);
    assert_eq!(SWITCH_THUMB_INSET, 2.0);
    assert_eq!(SWITCH_THUMB_OFF_X, 2.0);
    assert_eq!(SWITCH_THUMB_ON_X, 24.0);
    assert_eq!(SWITCH_FOCUS_BORDER_WIDTH, 2.0);
    assert_eq!(SWITCH_THUMB_BORDER_WIDTH, 1.0);
    assert_eq!(SWITCH_COLOR_ANIM_MS, 100.0);
    assert_eq!(SWITCH_THUMB_ANIM_MS, 150.0);
    assert_eq!(SWITCH_IDLE_OPACITY, 0.96);
    assert_eq!(SWITCH_HOVER_OPACITY, 1.0);
    assert_eq!(SWITCH_DISABLED_OPACITY, 0.48);

    assert_eq!(TAB_CELL_WIDTH, 88.0);
    assert_eq!(TAB_CELL_HEIGHT, 30.0);
    assert_eq!(TAB_CELL_RADIUS, 15.0);
    assert_eq!(TAB_OUTER_PADDING, 1.0);
    assert_eq!(TAB_BORDER_WIDTH, 1.0);
    assert_eq!(TAB_TOTAL_WIDTH, 178.0);
    assert_eq!(TAB_TOTAL_HEIGHT, 32.0);
    assert_eq!(TAB_OUTER_RADIUS, 16.0);
    assert_eq!(TAB_FONT_SIZE, 13.0);
    assert_eq!(TAB_COLOR_ANIM_MS, 150.0);
    assert_eq!(TAB_SLIDE_ANIM_MS, 220.0);
    assert_eq!(TAB_SLIDE_BEZIER, [0.77, 0.0, 0.175, 1.0]);
    assert_eq!(UNAVAILABLE_CONTROL_OPACITY, 0.5);

    assert_eq!(REFRESH_CARD_HEIGHT, 108.0);
    assert_eq!(REFRESH_CARD_MARGIN, 16.0);
    assert_eq!(REFRESH_COLUMN_SPACING, 7.0);
    assert_eq!(REFRESH_BUTTON_SPACING, 9.0);
    assert_eq!(REFRESH_TITLE_FONT_SIZE, 14.0);
    assert_eq!(REFRESH_DETAIL_FONT_SIZE, 11.0);
    assert_eq!(REFRESH_BUTTON_WIDTH, 88.0);
    assert_eq!(REFRESH_BUTTON_HEIGHT, 30.0);
    assert_eq!(REFRESH_BUTTON_RADIUS, 15.0);
    assert_eq!(REFRESH_BUTTON_BORDER_WIDTH, 1.0);
    assert_eq!(REFRESH_BUTTON_FONT_SIZE, 12.0);

    assert_eq!(BRIGHT_MOTION_SCALE, 0.72);
    assert_eq!(TEXT_SECTION_DISPLAY_ZH, "显示设置");
    assert_eq!(TEXT_SECTION_DISPLAY_EN, "Display settings");
    assert_eq!(TEXT_ANIMATION_TITLE_ZH, "应用动画");
    assert_eq!(TEXT_ANIMATION_TITLE_EN, "Interface animations");
    assert_eq!(
        TEXT_ANIMATION_DETAIL_ZH,
        "关闭后组件立即切换；开启后可选择动效节奏。"
    );
    assert_eq!(
        TEXT_ANIMATION_DETAIL_EN,
        "Turn off for instant transitions; turn on to choose a motion style."
    );
    assert_eq!(TEXT_REFRESH_TITLE_ZH, "界面刷新率上限");
    assert_eq!(TEXT_REFRESH_TITLE_EN, "Frame rate limit");
    assert_eq!(
        TEXT_REFRESH_DETAIL_ZH,
        "限制界面动画和歌词滚动的最高刷新率，不修改显示器设置。"
    );
    assert_eq!(
        TEXT_REFRESH_DETAIL_EN,
        "Limit interface animation and lyric scrolling frame rates without changing display settings."
    );
}

#[test]
fn pinned_qml_palette_tokens_convert_argb_to_rgba_correctly() {
    let dark = MotionPanelPalette::for_theme(true);
    assert_eq!(dark.panel_rgba, 0x24_2C_35_98);
    assert_eq!(dark.card_border_rgb, 0x46_51_5B);
    assert_eq!(dark.primary_text_rgb, 0xF2_F5_F7);
    assert_eq!(dark.secondary_text_rgb, 0xD0_D8_E2);
    assert_eq!(dark.tab_accent_text_rgb, 0xF3_F6_F8);
    assert_eq!(dark.accent_rgb, 0xB5_BD_C5);
    assert_eq!(dark.switch_track_rgba(true, true), 0x34_C7_59_FF);
    assert_eq!(dark.switch_track_rgba(true, false), 0x59_63_6C_FF);
    assert_eq!(dark.switch_track_rgba(false, true), 0x45_50_5A_FF);
    assert_eq!(dark.tab_container_bg_rgba, 0x30_3A_43_66);
    assert_eq!(dark.tab_container_border_rgba, 0xFF_FF_FF_38);
    assert_eq!(dark.tab_selected_bg_rgba, 0x43_4F_59_D4);
    assert_eq!(dark.tab_hover_bg_rgba, 0xFF_FF_FF_22);
    assert_eq!(dark.refresh_button_bg_rgba(true, false, true), 0xFF_FF_FF_30);
    assert_eq!(dark.refresh_button_bg_rgba(false, true, true), 0x45_51_5B_FF);
    assert_eq!(dark.refresh_button_bg_rgba(false, true, false), 0x36_42_4C_FF);
    assert_eq!(dark.refresh_button_bg_rgba(false, false, true), 0x36_42_4C_FF);
    assert_eq!(dark.refresh_button_border_rgb(true), 0xB5_BD_C5);
    assert_eq!(dark.refresh_button_border_rgb(false), 0x55_61_6B);

    let light = MotionPanelPalette::for_theme(false);
    assert_eq!(light.panel_rgba, 0xFF_FF_FF_AD);
    assert_eq!(light.card_border_rgb, 0xE1_E1_E3);
    assert_eq!(light.primary_text_rgb, 0x25_27_2A);
    assert_eq!(light.secondary_text_rgb, 0x46_54_63);
    assert_eq!(light.tab_accent_text_rgb, 0x20_26_2B);
    assert_eq!(light.accent_rgb, 0x58_63_6D);
    assert_eq!(light.switch_track_rgba(true, true), 0x34_C7_59_FF);
    assert_eq!(light.switch_track_rgba(true, false), 0xC7_C9_CC_FF);
    assert_eq!(light.switch_track_rgba(false, false), 0xD8_DA_DD_FF);
    assert_eq!(light.tab_container_bg_rgba, 0xFF_FF_FF_38);
    assert_eq!(light.tab_container_border_rgba, 0x00_00_00_2C);
    assert_eq!(light.tab_selected_bg_rgba, 0xF7_F8_FA_D9);
    assert_eq!(light.tab_hover_bg_rgba, 0x00_00_00_0A);
    assert_eq!(light.refresh_button_bg_rgba(true, false, true), 0x00_00_00_22);
    assert_eq!(light.refresh_button_bg_rgba(false, true, true), 0xFF_FF_FF_FF);
    assert_eq!(light.refresh_button_bg_rgba(false, true, false), 0xED_F1_F3_FF);
    assert_eq!(light.refresh_button_bg_rgba(false, false, true), 0xED_F1_F3_FF);
    assert_eq!(light.refresh_button_border_rgb(true), 0x58_63_6D);
    assert_eq!(light.refresh_button_border_rgb(false), 0xD5_DD_E2);

    // Transparent-to-opaque interpolation keeps target RGB instead of dirty gray.
    assert_eq!(lerp_rgba(0x00_00_00_00, 0xFF_FF_FF_80, 0.5), 0xFF_FF_FF_40);
}

#[test]
fn multi_width_layout_and_non_finite_guards() {
    // Window widths 640/800/1000/1400/2560 map to body widths minus 223 + 58 = 281.
    for body_w in [359.0_f32, 519.0, 719.0, 1119.0, 2279.0] {
        let l = compute_panel_layout(body_w);
        approx_eq(l.tab_cell_width, 88.0, 1e-4);
        approx_eq(l.tab_total_width, 178.0, 1e-4);
        assert_eq!(l.refresh_columns,4);
        let expected=((l.inner_width-27.0)/4.0).min(88.0);
        approx_eq(l.refresh_button_width, expected, 1e-4);
        approx_eq(l.refresh_row_width, expected*4.0+27.0, 1e-4);
        approx_eq(l.animation_detail_max_width, body_w - 98.0, 1e-4);
        assert_eq!(l.refresh_allow_wrap, body_w < 420.0);
    }

    // Narrow container shrinks pills cleanly without overflow.
    let narrow = compute_panel_layout(260.0);
    assert!(narrow.tab_total_width <= narrow.inner_width + 1e-4);
    assert!(narrow.refresh_row_width <= narrow.inner_width + 1e-4);
    assert_eq!(narrow.refresh_columns,2);
    assert!(narrow.refresh_button_width >= 56.0);
    assert!(narrow.refresh_allow_wrap);

    // Ultra-narrow shrinks both segmented tabs and refresh pills safely.
    let tiny = compute_panel_layout(160.0);
    assert!(tiny.tab_cell_width < 88.0);
    assert!(tiny.tab_total_width <= tiny.inner_width + 1e-4);
    assert!(tiny.refresh_row_width <= tiny.inner_width + 1e-4);
    assert_eq!(tiny.refresh_columns,2);

    // Non-finite / negative guards never produce NaN.
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -42.0] {
        let l = compute_panel_layout(bad);
        assert_eq!(l.container_width, 0.0);
        assert_eq!(l.inner_width, 0.0);
        assert_eq!(l.animation_detail_max_width, 0.0);
        assert_eq!(l.refresh_button_width, 0.0);
    }

    assert_eq!(switch_thumb_x(0.0), 2.0);
    assert_eq!(switch_thumb_x(1.0), 24.0);
    assert_eq!(switch_thumb_x(f32::NAN), 2.0);
    assert_eq!(tab_indicator_x(0.0, 88.0, 1.0), 1.0);
    assert_eq!(tab_indicator_x(1.0, 88.0, 1.0), 89.0);
    assert_eq!(tab_indicator_x(0.5, 88.0, 1.0), 45.0);
    assert_eq!(tab_indicator_x(1.5, 88.0, 1.0), 89.0);
    assert_eq!(tab_indicator_x(f32::INFINITY, 88.0, 1.0), 1.0);
}

#[test]
fn search_matching_height_formula_and_disabled_style_retention() {
    let mut s = MotionPanelSnapshot::original_default();
    assert!(s.motion_enabled);
    assert_eq!(s.motion_style, MotionStyle::Elegant);
    assert_eq!(s.refresh_rate_limit, RefreshRateLimit::Hz60);

    // Default (empty filter, animations on): 86 + 50 = 136, style visible.
    let v = compute_visibility(&s);
    assert!(v.section_visible);
    assert!(v.animation_card_visible);
    assert!(v.animation_row_visible);
    assert!(v.animation_switch_enabled);
    assert!(v.style_row_visible);
    assert!(!v.style_row_enabled); // style backend unavailable by default
    assert!(v.refresh_card_visible);
    assert!(!v.refresh_buttons_enabled); // refresh backend unavailable by default
    assert_eq!(v.animation_card_target_height, 136.0);

    // Whitespace-only filter behaves as empty filter.
    s.filter_text = "   \t  ".to_string();
    s.motion_enabled = false;
    s.capabilities = MotionPanelCapabilities::all_available();
    let v = compute_visibility(&s);
    assert!(!v.filter_active);
    assert!(v.animation_row_visible);
    assert!(!v.style_row_visible);
    assert!(!v.style_row_enabled);
    assert_eq!(v.animation_card_target_height, 86.0);

    // Disabled animations + non-empty filter matching style ("明快"):
    // retains style row in disabled state with height = 0 + 50 = 50.
    s.filter_text = "明快".to_string();
    let v = compute_visibility(&s);
    assert!(v.filter_active);
    assert!(v.section_visible);
    assert!(v.animation_card_visible);
    assert!(!v.animation_row_visible);
    assert!(!v.animation_switch_enabled);
    assert!(v.style_row_visible);
    assert!(!v.style_row_enabled);
    assert!(!v.refresh_card_visible);
    assert_eq!(v.animation_card_target_height, 50.0);

    // Disabled animations + filter matching both ("显示设置"):
    // retains both rows with height 136, style disabled.
    s.filter_text = "基本 显示设置".to_string();
    let v = compute_visibility(&s);
    assert!(v.animation_row_visible);
    assert!(v.style_row_visible);
    assert!(!v.style_row_enabled);
    assert!(v.refresh_card_visible);
    assert_eq!(v.animation_card_target_height, 136.0);

    // Only animation row matches ("开启动效"): 86 + 0 = 86 even when enabled.
    s.motion_enabled = true;
    s.filter_text = "开启动效".to_string();
    let v = compute_visibility(&s);
    assert!(v.animation_row_visible);
    assert!(!v.style_row_visible);
    assert!(!v.refresh_card_visible);
    assert_eq!(v.animation_card_target_height, 86.0);

    // Only refresh card matches ("120 hz" case-insensitive multi-word).
    s.filter_text = "120 hz".to_string();
    let v = compute_visibility(&s);
    assert!(v.section_visible);
    assert!(!v.animation_card_visible);
    assert!(v.refresh_card_visible);
    assert!(v.refresh_buttons_enabled);
    assert_eq!(v.animation_card_target_height, 0.0);

    // English locale matches exact en_US.json strings.
    s.chinese = false;
    s.motion_enabled = false;
    s.filter_text = "general bright".to_string();
    let v = compute_visibility(&s);
    assert!(v.animation_card_visible);
    assert!(!v.animation_row_visible);
    assert!(v.style_row_visible);
    assert!(!v.style_row_enabled);
    assert_eq!(v.animation_card_target_height, 50.0);

    s.filter_text = "lyric scrolling".to_string();
    let v = compute_visibility(&s);
    assert!(!v.animation_card_visible);
    assert!(v.refresh_card_visible);

    // 144 / 165 Hz are intentionally NOT part of the original setting search.
    assert!(!has_matches_for_filter("165 Hz", true));
    assert!(!has_matches_for_filter("165 Hz", false));
    assert!(!has_matches_for_filter("144", true));

    // Non-General category hides everything.
    s.selected_category = GENERAL_CATEGORY_INDEX + 1;
    s.filter_text.clear();
    let v = compute_visibility(&s);
    assert!(!v.section_visible);
    assert!(!v.animation_card_visible);
    assert!(!v.refresh_card_visible);
}

#[test]
fn app_theme_duration_rounding_and_easing_curves() {
    // Elegant (scale = 1.0).
    assert_eq!(effective_duration_ms(180.0, true, false, false), 180.0);
    assert_eq!(effective_duration_ms(220.0, true, false, false), 220.0);
    assert_eq!(effective_duration_ms(150.0, true, false, false), 150.0);
    assert_eq!(effective_duration_ms(100.0, true, false, false), 100.0);

    // Bright (scale = 0.72, JS Math.round).
    assert_eq!(effective_duration_ms(180.0, true, true, false), 130.0); // 129.6 -> 130
    assert_eq!(effective_duration_ms(220.0, true, true, false), 158.0); // 158.4 -> 158
    assert_eq!(effective_duration_ms(150.0, true, true, false), 108.0); // 108.0 -> 108
    assert_eq!(effective_duration_ms(100.0, true, true, false), 72.0); // 72.0 -> 72

    // Disabled or OS reduced motion always produces 0ms.
    assert_eq!(effective_duration_ms(220.0, false, false, false), 0.0);
    assert_eq!(effective_duration_ms(220.0, false, true, false), 0.0);
    assert_eq!(effective_duration_ms(220.0, true, false, true), 0.0);
    assert_eq!(effective_duration_ms(220.0, true, true, true), 0.0);
    assert_eq!(effective_duration_ms(f32::NAN, true, false, false), 0.0);

    // Easing boundaries & symmetry of [0.77, 0.0, 0.175, 1.0].
    assert_eq!(ease_out_cubic(0.0), 0.0);
    assert_eq!(ease_out_cubic(1.0), 1.0);
    approx_eq(ease_out_cubic(0.5), 0.875, 1e-5);
    assert_eq!(tab_slide_ease(0.0), 0.0);
    assert_eq!(tab_slide_ease(1.0), 1.0);
    assert!(tab_slide_ease(0.2) < 0.2); // slow start
    assert!(tab_slide_ease(0.8) > 0.8); // slow end
    approx_eq(cubic_bezier_ease(0.5, 0.77, 0.0, 0.175, 1.0), 0.595_970_7, 1.0e-3);
}

#[test]
fn mid_flight_style_reversal_rhythm_switch_and_reduced_motion_snap() {
    let mut snap = MotionPanelSnapshot::original_default();
    snap.capabilities = MotionPanelCapabilities::all_available();
    let mut state = MotionPanelState::new(snap.clone());
    assert!(!state.is_animating());

    // Confirm Elegant -> Bright: slide duration uses Bright's 158ms.
    let mut bright = snap.clone();
    bright.motion_style = MotionStyle::Bright;
    assert!(state.sync_snapshot(bright.clone(), 0.0));
    let f40 = state.advance(40.0);
    assert!(f40.animating);
    assert!(f40.tab_progress > 0.0 && f40.tab_progress < 1.0);

    // Mid-flight reverse Bright -> Elegant at 40ms: no jump, uses Elegant 220ms.
    let mut elegant = bright.clone();
    elegant.motion_style = MotionStyle::Elegant;
    assert!(state.sync_snapshot(elegant.clone(), 40.0));
    let f40_after = state.advance(40.0);
    approx_eq(f40_after.tab_progress, f40.tab_progress, 1e-5);
    // At 150ms elapsed (40 + 150 = 190ms), still moving under 220ms Elegant curve.
    let f190 = state.advance(190.0);
    assert!(f190.animating);
    assert!(f190.tab_progress < f40.tab_progress && f190.tab_progress > 0.0);
    // Settled at 40 + 220 = 260ms -> stops requesting frames.
    let f260 = state.advance(260.0);
    assert!(!f260.animating);
    approx_eq(f260.tab_progress, 0.0, 1e-5);

    // Turn animations off -> card height snaps immediately to 86px (0ms).
    let mut off = elegant.clone();
    off.motion_enabled = false;
    assert!(!state.sync_snapshot(off.clone(), 300.0));
    let f_off = state.advance(300.0);
    assert!(!f_off.animating);
    assert_eq!(f_off.card_height, 86.0);
    assert_eq!(f_off.switch_thumb_progress, 0.0);

    // Turn animations back on under Elegant -> height animates 86 -> 136 in 180ms.
    let mut back_on = off.clone();
    back_on.motion_enabled = true;
    assert!(state.sync_snapshot(back_on.clone(), 400.0));
    let f_mid = state.advance(490.0);
    assert!(f_mid.animating);
    assert!(f_mid.card_height > 86.0 && f_mid.card_height < 136.0);
    approx_eq(f_mid.card_height, 86.0 + 50.0 * ease_out_cubic(0.5), 1e-3);
    // System reduced motion mid-flight snaps immediately to 136px.
    let mut reduced = back_on;
    reduced.reduced_motion = true;
    assert!(!state.sync_snapshot(reduced, 500.0));
    let f_red = state.advance(500.0);
    assert!(!f_red.animating);
    assert_eq!(f_red.card_height, 136.0);
    assert_eq!(f_red.switch_thumb_progress, 1.0);

    // Bright card height animation finishes at 130ms.
    let mut anim = ScalarAnimator::new(86.0, EasingKind::OutCubic);
    assert!(anim.set_target(136.0, 0.0, effective_duration_ms(180.0, true, true, false)));
    assert!(anim.advance(129.0).1);
    let (h_done, still) = anim.advance(130.0);
    assert!(!still);
    assert_eq!(h_done, 136.0);
}

#[test]
fn refresh_rate_preserves_numeric_options_and_accepts_unlimited() {
    assert_eq!(
        RefreshRateLimit::ALL.map(RefreshRateLimit::limit_hz),
        [Some(60), Some(90), Some(120), None]
    );
    assert_eq!(RefreshRateLimit::default(), RefreshRateLimit::Hz60);
    assert_eq!(RefreshRateLimit::try_from_hz(60), Some(RefreshRateLimit::Hz60));
    assert_eq!(RefreshRateLimit::try_from_hz(90), Some(RefreshRateLimit::Hz90));
    assert_eq!(RefreshRateLimit::try_from_hz(120), Some(RefreshRateLimit::Hz120));

    for bad in [0, 30, 59, 61, 75, 144, 165, 240, u32::MAX] {
        assert_eq!(RefreshRateLimit::try_from_hz(bad), None);
        assert_eq!(RefreshRateLimit::from_hz_or_default(bad), RefreshRateLimit::Hz60);
    }
    assert_eq!(RefreshRateLimit::from_setting_str_or_default("165"), RefreshRateLimit::Hz60);
    assert_eq!(RefreshRateLimit::from_setting_str_or_default("90"), RefreshRateLimit::Hz90);
    assert_eq!(RefreshRateLimit::try_from_setting_str("Unlimited"),Some(RefreshRateLimit::Unlimited));
    assert_eq!(RefreshRateLimit::Unlimited.label(true),"无上限");
    assert_eq!(RefreshRateLimit::Unlimited.label(false),"Unlimited");
    assert_eq!(RefreshRateLimit::from_setting_str_or_default("oops"), RefreshRateLimit::Hz60);
    assert_eq!(MotionStyle::from_str_or_default("Unknown"), MotionStyle::Elegant);
    assert_eq!(MotionStyle::try_from_str("Fast"), None);
    assert_eq!(MotionStyle::try_from_str("Bright"), Some(MotionStyle::Bright));
}

#[test]
fn controlled_intents_capability_gating_and_host_reject_or_confirm() {
    // Default capabilities: motion toggle available, style & refresh disabled.
    let snap = MotionPanelSnapshot::original_default();
    assert!(snap.capabilities.motion_enabled_available);
    assert!(!snap.capabilities.motion_style_available);
    assert!(!snap.capabilities.refresh_rate_available);
    assert_eq!(
        snap.capabilities.motion_style_reason(true),
        Some(DEFAULT_UNAVAILABLE_MOTION_STYLE_ZH)
    );
    assert_eq!(
        snap.capabilities.motion_style_reason(false),
        Some(DEFAULT_UNAVAILABLE_MOTION_STYLE_EN)
    );
    assert_eq!(
        snap.capabilities.refresh_rate_reason(true),
        Some(DEFAULT_UNAVAILABLE_REFRESH_RATE_ZH)
    );
    assert_eq!(
        snap.capabilities.refresh_rate_reason(false),
        Some(DEFAULT_UNAVAILABLE_REFRESH_RATE_EN)
    );

    let mut state = MotionPanelState::new(snap.clone());
    assert_eq!(
        state.request_toggle_motion(),
        Some(MotionPanelIntent::SetMotionEnabled(false))
    );
    // Controlled: snapshot does NOT change until host confirms!
    assert!(state.snapshot().motion_enabled);
    assert_eq!(state.request_set_motion_style(MotionStyle::Bright), None);
    assert_eq!(state.request_set_refresh_limit(RefreshRateLimit::Hz90), None);
    assert!(!state.set_style_hovered(Some(MotionStyle::Bright)));
    assert!(!state.set_refresh_hovered(Some(RefreshRateLimit::Hz120)));

    // Enable all capabilities and verify host rejection vs async confirmation.
    let mut all = snap;
    all.capabilities = MotionPanelCapabilities::all_available();
    state.sync_snapshot(all.clone(), 0.0);

    // Same-value clicks are suppressed.
    assert_eq!(state.request_set_motion_enabled(true), None);
    assert_eq!(state.request_set_motion_style(MotionStyle::Elegant), None);
    assert_eq!(state.request_set_refresh_limit(RefreshRateLimit::Hz60), None);
    // Out-of-range numeric refresh requests rejected.
    assert_eq!(state.request_set_refresh_hz(144), None);
    assert_eq!(state.request_set_refresh_hz(165), None);

    // Emit intents; simulate host rejection by NOT syncing new value.
    assert_eq!(
        state.request_set_motion_style(MotionStyle::Bright),
        Some(MotionPanelIntent::SetMotionStyle(MotionStyle::Bright))
    );
    assert_eq!(
        state.request_set_refresh_hz(120),
        Some(MotionPanelIntent::SetRefreshLimit(RefreshRateLimit::Hz120))
    );
    assert_eq!(state.snapshot().motion_style, MotionStyle::Elegant);
    assert_eq!(state.snapshot().refresh_rate_limit, RefreshRateLimit::Hz60);
    assert!(!state.is_animating());

    // Async host confirmation updates state and starts sliding tab animation.
    let mut confirmed = all.clone();
    confirmed.motion_style = MotionStyle::Bright;
    confirmed.refresh_rate_limit = RefreshRateLimit::Hz120;
    assert!(state.sync_snapshot(confirmed, 100.0));
    assert_eq!(state.snapshot().motion_style, MotionStyle::Bright);
    assert_eq!(state.snapshot().refresh_rate_limit, RefreshRateLimit::Hz120);

    // Disabling motion_enabled capability exposes honest reason and clears hover.
    let mut no_toggle = state.snapshot().clone();
    no_toggle.capabilities.motion_enabled_available = false;
    assert_eq!(
        no_toggle.capabilities.motion_enabled_reason(true),
        Some(DEFAULT_UNAVAILABLE_MOTION_ENABLED_ZH)
    );
    assert_eq!(
        no_toggle.capabilities.motion_enabled_reason(false),
        Some(DEFAULT_UNAVAILABLE_MOTION_ENABLED_EN)
    );
    assert!(state.set_switch_hovered(true));
    state.sync_snapshot(no_toggle, 120.0);
    assert!(!state.switch_hovered());
    assert_eq!(state.request_toggle_motion(), None);

    // Non-finite timestamps settle cleanly instead of spinning forever.
    let mut non_finite = ScalarAnimator::new(0.0, EasingKind::TabSlideBezier);
    assert!(!non_finite.set_target(1.0, f64::NAN, 220.0));
    assert_eq!(non_finite.current(), 1.0);
}
