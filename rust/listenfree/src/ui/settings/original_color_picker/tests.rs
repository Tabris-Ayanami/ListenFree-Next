//! Standalone unit tests for ListenFree's original `ColorPickerPopup.qml`
//! (`model` + `layout`).
//!
//! Compiled and executed under `rustc --edition=2024 --test -D warnings`.

use super::layout::{
    ALPHA_CHECKER_SIZE, ALPHA_HANDLE_SIZE, ALPHA_SLIDER_HEIGHT, ALPHA_SLIDER_WIDTH, ALPHA_SLIDER_Y,
    ALPHA_TRACK_HEIGHT, BRIGHT_MOTION_SCALE, CLOSE_DIAMETER, CLOSE_GLYPH_SIZE, CLOSE_SCALE_ANIM_MS,
    CLOSE_SCALE_BEZIER, CLOSE_X, CLOSE_Y, CONTENT_HEIGHT, CONTENT_WIDTH, ColorPickerPalette,
    DIVIDER_Y, FAVORITE_SIZE, FAVORITES_SPACING, FAVORITES_X, FAVORITES_Y, HEX_FIELD_HEIGHT,
    HEX_FIELD_WIDTH, NUMBER_FIELD_HEIGHT, NUMBER_FIELD_WIDTH, OPACITY_LABEL_Y, PALETTE_CELL_HEIGHT,
    PALETTE_HEIGHT, PALETTE_WIDTH, PALETTE_Y, POPUP_BORDER_WIDTH, POPUP_HEIGHT,
    POPUP_INNER_PADDING, POPUP_PADDING, POPUP_RADIUS, POPUP_WIDTH, PREVIEW_SIZE, PREVIEW_Y,
    RGB_HANDLE_SIZE, RGB_SLIDER_HEIGHT, RGB_SLIDER_WIDTH, Rect, TAB_HEIGHT, TAB_WIDTH, TABS_HEIGHT,
    TABS_MARGIN, TABS_WIDTH, TABS_Y, VALUE_COL_Y, alpha_checker_dark_cells, alpha_slider_rect,
    close_button_rect, close_scale_ease, compute_popup_placement, compute_scaled_rect,
    cubic_bezier_ease, effective_duration_ms, favorite_rect, hit_test_close_button,
    hit_test_favorite, hit_test_outside_popup, hit_test_swatch, hit_test_tab, preview_rect,
    rgb_slider_rect, slider_handle_x, slider_normalized_from_x, swatch_rect, tab_rect,
};
use super::model::{
    ACCENT_DARK, ACCENT_LIGHT, ColorPickerIntent, ColorPickerSnapshot, ColorPickerState,
    ColorPickerTab, ColorRgba, DEFAULT_COLOR, DEFAULT_COLOR_HEX, DEFAULT_OVERLAY_CORNER_RADIUS,
    FAVORITE_COUNT, HEX_MAX_LEN, OPACITY_MAX, OPACITY_MIN, PALETTE_COLUMNS, PALETTE_COUNT,
    PALETTE_ROWS, RGB_MAX, RGB_MIN, RgbChannel, SELECTION_DISTANCE_THRESHOLD, SliderTarget,
    TEXT_CHANNELS_EN, TEXT_CHANNELS_ZH, TEXT_HEX_LABEL, TEXT_OPACITY_EN, TEXT_OPACITY_ZH,
    TEXT_TAB_PALETTE_EN, TEXT_TAB_PALETTE_ZH, TEXT_TAB_VALUE_EN, TEXT_TAB_VALUE_ZH, TEXT_TITLE_EN,
    TEXT_TITLE_ZH, TextFieldSlot, favorite_colors, hsla_to_rgb, is_swatch_selected,
    move_swatch_focus, palette_swatch, palette_swatches, parse_rgb_channel, swatch_accessible_name,
};

/// Independent HSL->RGB formula matching Qt's `QColor::fromHslF` specification
/// (textbook 6-sector chroma formula) to cross-check `model::hsla_to_rgb`.
fn reference_hsl_to_rgb(h_deg: f64, s: f64, l: f64) -> (f64, f64, f64) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h_prime = (h_deg.rem_euclid(360.0)) / 60.0;
    let x = c * (1.0 - (h_prime.rem_euclid(2.0) - 1.0).abs());
    let (r1, g1, b1) = if h_prime < 1.0 {
        (c, x, 0.0)
    } else if h_prime < 2.0 {
        (x, c, 0.0)
    } else if h_prime < 3.0 {
        (0.0, c, x)
    } else if h_prime < 4.0 {
        (0.0, x, c)
    } else if h_prime < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    let m = l - c * 0.5;
    (r1 + m, g1 + m, b1 + m)
}

#[test]
fn palette_matches_qml_hsl_formula_for_all_120_swatches() {
    let swatches = palette_swatches();
    assert_eq!(swatches.len(), 120);
    assert!(palette_swatch(120).is_none());

    for index in 0..PALETTE_COUNT {
        let swatch = swatches[index];
        let row = index / PALETTE_COLUMNS;
        let col = index % PALETTE_COLUMNS;
        assert_eq!(swatch.index, index);
        assert_eq!(swatch.row, row);
        assert_eq!(swatch.col, col);
        assert_eq!(swatch.color.a, 255);

        let (er, eg, eb) = if row == 0 {
            let v = 1.0 - (col as f64) / 11.0;
            (v, v, v)
        } else {
            let hue_deg = ((205 + col * 30) % 360) as f64;
            let s = if row < 6 {
                0.82
            } else {
                0.86 - ((row - 6) as f64) * 0.13
            };
            let l = if row < 6 {
                0.12 + (row as f64) * 0.072
            } else {
                0.60 + ((row - 6) as f64) * 0.085
            };
            reference_hsl_to_rgb(hue_deg, s, l)
        };

        assert!(
            (swatch.r - er).abs() < 1e-12
                && (swatch.g - eg).abs() < 1e-12
                && (swatch.b - eb).abs() < 1e-12,
            "mismatch at index={index} (row={row}, col={col}): got ({}, {}, {}), expected ({er}, {eg}, {eb})",
            swatch.r,
            swatch.g,
            swatch.b
        );
    }

    // Spot-check exact QML hex values across grayscale, dark/mid/light HSL, and hue wrap-around.
    let expected = [
        (0, "#FFFFFF"),
        (1, "#E8E8E8"),
        (5, "#8B8B8B"),
        (11, "#000000"),
        (12, "#093859"),  // row 1, col 0 (205 deg, s=0.82, l=0.192)
        (17, "#590910"),  // row 1, col 5 (355 deg)
        (18, "#592A09"),  // row 1, col 6 (25 deg wrap-around)
        (23, "#095952"),  // row 1, col 11 (175 deg)
        (24, "#0C4D7B"),  // row 2, col 0 (l=0.264)
        (60, "#168BDF"),  // row 5, col 0 (s=0.82, l=0.480)
        (71, "#16DFCE"),  // row 5, col 11
        (72, "#41A8F1"),  // row 6, col 0 (branch switch: s=0.86, l=0.600)
        (77, "#F14150"),  // row 6, col 5
        (84, "#74B8E9"),  // row 7, col 0 (s=0.73, l=0.685)
        (96, "#A1CAE8"),  // row 8, col 0 (s=0.60, l=0.770)
        (108, "#C9DDEB"), // row 9, col 0 (s=0.47, l=0.855)
        (113, "#EBC9CC"), // row 9, col 5
        (119, "#C9EBE9"), // row 9, col 11
    ];
    for (idx, hex) in expected {
        let swatch = palette_swatch(idx).unwrap();
        assert_eq!(swatch.color.to_hex_rgb(), hex, "swatch {idx}");
        assert_eq!(
            swatch_accessible_name(idx).unwrap(),
            hex.to_ascii_lowercase()
        );
    }

    // Confirm formula is strictly HSL (not HSV): at row 6 (l=0.60 > 0.5),
    // max channel is l + s*(1-l) = 0.944 and min channel is l - s*(1-l) = 0.256
    // (HSV with v=0.60 would have max=0.60 and min=0.084).
    let r6c0 = palette_swatch(72).unwrap();
    assert!((r6c0.b - 0.944).abs() < 1e-12);
    assert!((r6c0.r - 0.256).abs() < 1e-12);

    // Pure achromatic HSL returns exact lightness; hue wraps cleanly.
    assert_eq!(hsla_to_rgb(0.3, 0.0, 0.4), (0.4, 0.4, 0.4));
    let a = hsla_to_rgb(-0.25, 0.5, 0.5);
    let b = hsla_to_rgb(0.75, 0.5, 0.5);
    assert!((a.0 - b.0).abs() < 1e-12 && (a.1 - b.1).abs() < 1e-12 && (a.2 - b.2).abs() < 1e-12);
}

#[test]
fn swatch_selection_uses_exact_manhattan_threshold_and_ignores_alpha() {
    let swatch = palette_swatch(60).unwrap(); // #168BDF
    assert!(is_swatch_selected(
        &swatch,
        ColorRgba::new(0x16, 0x8B, 0xDF, 0x40)
    ));
    assert_eq!(SELECTION_DISTANCE_THRESHOLD, 0.015);

    // Every swatch uniquely selects itself and no other swatch.
    let all = palette_swatches();
    for s in &all {
        let matches: Vec<usize> = all
            .iter()
            .filter(|other| is_swatch_selected(other, s.color))
            .map(|other| other.index)
            .collect();
        assert_eq!(
            matches,
            vec![s.index],
            "swatch {} selection ambiguity",
            s.index
        );
    }

    // Just outside 0.015 Manhattan distance (e.g. delta r = 4/255 = 0.015686).
    let too_far = ColorRgba::new(0x16 + 4, 0x8B, 0xDF, 0xFF);
    assert!(!is_swatch_selected(&swatch, too_far));
}

#[test]
fn hex_rgb_alpha_validation_and_round_trip() {
    assert_eq!(DEFAULT_COLOR_HEX, "#c8bad9");
    assert_eq!(DEFAULT_COLOR, ColorRgba::rgb(0xC8, 0xBA, 0xD9));
    assert_eq!(DEFAULT_COLOR.to_hex_rgb(), "#C8BAD9");
    assert_eq!(DEFAULT_COLOR.to_qt_string(), "#c8bad9");
    assert_eq!(DEFAULT_COLOR.to_gpui_rgb_u32(), 0x00_C8_BA_D9);
    assert_eq!(DEFAULT_COLOR.to_gpui_rgba_u32(), 0xC8_BA_D9_FF);

    let translucent = ColorRgba::new(0x1A, 0x2B, 0x3C, 0x80);
    assert_eq!(translucent.to_qt_string(), "#801a2b3c");
    assert_eq!(translucent.to_gpui_rgba_u32(), 0x1A_2B_3C_80);
    assert_eq!(ColorRgba::parse_qt_color("#801a2b3c"), Some(translucent));
    assert_eq!(
        ColorRgba::parse_qt_color("#1A2b3C"),
        Some(ColorRgba::rgb(0x1A, 0x2B, 0x3C))
    );

    // Strict HEX field validation (exact #RRGGBB only).
    assert_eq!(
        ColorRgba::parse_hex_rgb("#00ff7F"),
        Some((0x00, 0xFF, 0x7F))
    );
    for bad in [
        "",
        "#",
        "#fff",
        "#FFF",
        "#12345",
        "#1234567",
        "#ff112233",
        "112233",
        "#gggggg",
        " #112233",
        "#112233 ",
        "#11223g",
        "rgb(1,2,3)",
    ] {
        assert_eq!(ColorRgba::parse_hex_rgb(bad), None, "should reject {bad:?}");
    }

    // Strict RGB numeric field validation (0..=255 ASCII digits only).
    assert_eq!(parse_rgb_channel("0"), Some(0));
    assert_eq!(parse_rgb_channel("00"), Some(0));
    assert_eq!(parse_rgb_channel("007"), Some(7));
    assert_eq!(parse_rgb_channel("42"), Some(42));
    assert_eq!(parse_rgb_channel("255"), Some(255));
    for bad in [
        "", "-1", "+5", "256", "999", "1000", "0000", "12.3", " 12", "12 ", "0x10", "abc",
    ] {
        assert_eq!(parse_rgb_channel(bad), None, "should reject {bad:?}");
    }

    // All 101 opacity percentages (0..=100) round-trip cleanly through u8 alpha.
    assert_eq!(OPACITY_MIN, 0);
    assert_eq!(OPACITY_MAX, 100);
    for p in OPACITY_MIN..=OPACITY_MAX {
        let c = DEFAULT_COLOR.with_alpha_percent(p);
        assert_eq!(c.alpha_percent(), p, "opacity round-trip failed for {p}%");
    }
    assert_eq!(DEFAULT_COLOR.with_alpha_percent(250).a, 255);

    // All 256 values round-trip cleanly per RGB channel and HEX string.
    assert_eq!(RGB_MIN, 0);
    assert_eq!(RGB_MAX, 255);
    for v in RGB_MIN..=RGB_MAX {
        let c = ColorRgba::new(v, 255 - v, v.wrapping_mul(3), 173);
        let hex = c.to_hex_rgb();
        let (r, g, b) = ColorRgba::parse_hex_rgb(&hex).unwrap();
        assert_eq!((r, g, b, c.a), (c.r, c.g, c.b, 173));
        assert_eq!(parse_rgb_channel(&c.r.to_string()), Some(v));
    }

    // Non-finite floats convert safely to 0.
    assert_eq!(
        ColorRgba::from_unit_f64(f64::NAN, f64::INFINITY, -2.0, 2.0),
        ColorRgba::new(0, 0, 0, 255)
    );
}

#[test]
fn favorites_and_bilingual_labels_match_qml() {
    assert_eq!(FAVORITE_COUNT, 7);
    let dark_favs = favorite_colors(true);
    let light_favs = favorite_colors(false);
    assert_eq!(dark_favs[0].to_hex_rgb(), "#C8BAD9");
    assert_eq!(dark_favs[1].to_hex_rgb(), "#33C759");
    assert_eq!(dark_favs[2].to_hex_rgb(), "#FFCC00");
    assert_eq!(dark_favs[3].to_hex_rgb(), "#FF8A25");
    assert_eq!(dark_favs[4].to_hex_rgb(), "#FF4050");
    assert_eq!(dark_favs[5], ACCENT_DARK);
    assert_eq!(dark_favs[6].to_hex_rgb(), "#7555ED");
    assert_eq!(light_favs[5], ACCENT_LIGHT);
    assert_eq!(ACCENT_DARK.to_hex_rgb(), "#B5BDC5");
    assert_eq!(ACCENT_LIGHT.to_hex_rgb(), "#58636D");

    assert_eq!((TEXT_TITLE_ZH, TEXT_TITLE_EN), ("颜色", "Color"));
    assert_eq!(
        (TEXT_TAB_PALETTE_ZH, TEXT_TAB_PALETTE_EN),
        ("色板", "Palette")
    );
    assert_eq!((TEXT_TAB_VALUE_ZH, TEXT_TAB_VALUE_EN), ("数值", "Value"));
    assert_eq!(TEXT_HEX_LABEL, "HEX");
    assert_eq!(TEXT_CHANNELS_ZH, ["红", "绿", "蓝"]);
    assert_eq!(TEXT_CHANNELS_EN, ["Red", "Green", "Blue"]);
    assert_eq!((TEXT_OPACITY_ZH, TEXT_OPACITY_EN), ("不透明度", "Opacity"));
    assert_eq!(ColorPickerTab::Palette.label(true), "色板");
    assert_eq!(ColorPickerTab::Value.label(false), "Value");
    assert_eq!(RgbChannel::Green.label(true), "绿");
    assert_eq!(RgbChannel::Blue.label(false), "Blue");
    assert_eq!(DEFAULT_OVERLAY_CORNER_RADIUS, 32.0);
}

#[test]
fn edits_preserve_alpha_dedup_identical_and_respect_controlled_host() {
    // Use an alpha value that is NOT an exact integer percentage (127/255 = 49.80%)
    // to prove RGB/HEX/swatch/favorite edits preserve the exact host alpha byte.
    let initial = ColorRgba::new(0x10, 0x20, 0x30, 127);
    let mut state = ColorPickerState::new(ColorPickerSnapshot {
        open: true,
        selected_color: initial,
        dark_mode: true,
        chinese: true,
        ..ColorPickerSnapshot::default()
    });

    // Swatch preserves exact alpha byte and does NOT mutate controlled state.
    let sw12 = palette_swatch(12).unwrap().color;
    assert_eq!(
        state.select_swatch(12),
        Some(ColorPickerIntent::ColorEdited(ColorRgba::new(
            sw12.r, sw12.g, sw12.b, 127
        )))
    );
    assert_eq!(state.selected_color(), initial); // controlled: unchanged until host confirms

    // Host rejects (does not sync) -> retrying the same swatch still emits.
    assert_eq!(
        state.select_swatch(12),
        Some(ColorPickerIntent::ColorEdited(ColorRgba::new(
            sw12.r, sw12.g, sw12.b, 127
        )))
    );

    // Host confirms swatch 12 -> clicking swatch 12 again emits None (dedup).
    let confirmed = ColorRgba::new(sw12.r, sw12.g, sw12.b, 127);
    assert!(state.sync_snapshot(ColorPickerSnapshot {
        selected_color: confirmed,
        ..*state.snapshot()
    }));
    assert_eq!(state.select_swatch(12), None);
    assert_eq!(state.hex_draft(), confirmed.to_hex_rgb());

    // Favorite slot 5 uses dark-mode AppTheme.accent and preserves alpha 127.
    assert_eq!(
        state.select_favorite(5),
        Some(ColorPickerIntent::ColorEdited(ColorRgba::new(
            0xB5, 0xBD, 0xC5, 127
        )))
    );

    // Switch to light mode -> favorite slot 5 switches to light-mode AppTheme.accent.
    state.sync_snapshot(ColorPickerSnapshot {
        dark_mode: false,
        ..*state.snapshot()
    });
    assert_eq!(
        state.select_favorite(5),
        Some(ColorPickerIntent::ColorEdited(ColorRgba::new(
            0x58, 0x63, 0x6D, 127
        )))
    );

    // HEX max length clamp and strict commit (preserving alpha 127).
    assert_eq!(state.set_hex_draft("#11223344"), "#112233");
    assert_eq!(state.hex_draft().chars().count(), HEX_MAX_LEN);
    assert!(!state.hex_invalid());
    assert_eq!(
        state.commit_hex().intent,
        Some(ColorPickerIntent::ColorEdited(ColorRgba::new(
            0x11, 0x22, 0x33, 127
        )))
    );
    // Host rejects -> revert_text_drafts restores confirmed color text.
    assert_eq!(state.selected_color(), confirmed);
    state.revert_text_drafts();
    assert_eq!(state.hex_draft(), confirmed.to_hex_rgb());

    // Same HEX in lowercase emits None and normalizes display text to uppercase.
    let lower_same = confirmed.to_hex_rgb().to_ascii_lowercase();
    state.set_hex_draft(&lower_same);
    let outcome = state.commit_hex();
    assert_eq!(outcome.intent, None);
    assert_eq!(outcome.reverted_to, None);
    assert_eq!(state.hex_draft(), confirmed.to_hex_rgb());

    // Invalid HEX marks invalid and reverts cleanly on commit with no intent.
    state.set_hex_draft("#ZZZZZZ");
    assert!(state.hex_invalid());
    let bad_hex = state.commit_hex();
    assert_eq!(bad_hex.intent, None);
    assert_eq!(bad_hex.reverted_to, Some(confirmed.to_hex_rgb()));
    assert!(!state.hex_invalid());

    // RGB numeric draft preserves invalid strings (not silently truncated) and reverts.
    state.set_rgb_draft(RgbChannel::Red, "1000");
    assert!(state.rgb_invalid(RgbChannel::Red));
    let bad_rgb = state.commit_rgb(RgbChannel::Red);
    assert_eq!(bad_rgb.intent, None);
    assert_eq!(bad_rgb.reverted_to, Some(confirmed.r.to_string()));
    assert!(!state.rgb_invalid(RgbChannel::Red));

    // Valid RGB commit preserves other channels and exact alpha byte.
    state.set_rgb_draft(RgbChannel::Green, "200");
    assert_eq!(
        state.commit_rgb(RgbChannel::Green).intent,
        Some(ColorPickerIntent::ColorEdited(ColorRgba::new(
            confirmed.r,
            200,
            confirmed.b,
            127
        )))
    );

    // Slider drag dedups repeated rejected pixel inside one drag, then re-arms after release.
    let first = state.begin_slider_drag(SliderTarget::Channel(RgbChannel::Blue), 1.0);
    assert_eq!(
        first,
        Some(ColorPickerIntent::ColorEdited(ColorRgba::new(
            confirmed.r,
            confirmed.g,
            255,
            127
        )))
    );
    assert_eq!(state.update_slider_drag(1.0), None);
    state.end_slider_drag();
    assert_eq!(
        state.begin_slider_drag(SliderTarget::Channel(RgbChannel::Blue), 1.0),
        Some(ColorPickerIntent::ColorEdited(ColorRgba::new(
            confirmed.r,
            confirmed.g,
            255,
            127
        )))
    );
    state.end_slider_drag();

    // Alpha slider edits alpha from 0..=100% without changing RGB.
    assert_eq!(
        state.begin_slider_drag(SliderTarget::Alpha, 0.0),
        Some(ColorPickerIntent::ColorEdited(ColorRgba::new(
            confirmed.r,
            confirmed.g,
            confirmed.b,
            0
        )))
    );
    state.end_slider_drag();
    assert_eq!(
        state.step_slider(SliderTarget::Alpha, 10),
        Some(ColorPickerIntent::ColorEdited(
            confirmed.with_alpha_percent(60)
        ))
    );
    assert_eq!(
        state.set_slider_boundary(SliderTarget::Alpha, true),
        Some(ColorPickerIntent::ColorEdited(
            confirmed.with_alpha_percent(100)
        ))
    );

    // Closed popup ignores all edits and close requests.
    assert_eq!(state.request_close(), Some(ColorPickerIntent::Close));
    state.sync_snapshot(ColorPickerSnapshot {
        open: false,
        ..*state.snapshot()
    });
    assert_eq!(state.select_swatch(0), None);
    assert_eq!(state.select_favorite(0), None);
    assert_eq!(state.request_close(), None);
}

#[test]
fn tab_switching_and_keyboard_grid_navigation() {
    let mut state = ColorPickerState::new(ColorPickerSnapshot {
        open: true,
        ..ColorPickerSnapshot::default()
    });
    assert_eq!(state.current_tab(), ColorPickerTab::Palette);
    assert!(!state.set_tab(ColorPickerTab::Palette));
    assert!(state.set_tab(ColorPickerTab::Value));
    assert_eq!(state.current_tab(), ColorPickerTab::Value);
    assert!(state.toggle_tab());
    assert_eq!(state.current_tab(), ColorPickerTab::Palette);

    assert_eq!(move_swatch_focus(0, -1, -1), 0);
    assert_eq!(move_swatch_focus(0, 1, 0), 1);
    assert_eq!(move_swatch_focus(0, 0, 1), 12);
    assert_eq!(move_swatch_focus(119, 1, 1), 119);
    assert_eq!(move_swatch_focus(500, 0, 0), 119);
}

#[test]
fn layout_geometry_hit_testing_scaling_and_narrow_viewport() {
    assert_eq!(POPUP_WIDTH, 376.0);
    assert_eq!(POPUP_HEIGHT, 506.0);
    assert_eq!(POPUP_PADDING, 22.0);
    assert_eq!(POPUP_BORDER_WIDTH, 1.0);
    assert_eq!(POPUP_INNER_PADDING, 21.0);
    assert_eq!(POPUP_RADIUS, 28.0);
    assert_eq!(CONTENT_WIDTH, 332.0);
    assert_eq!(CONTENT_HEIGHT, 462.0);
    assert_eq!(CLOSE_X, 304.0);
    assert_eq!(CLOSE_Y, -3.0);
    assert_eq!(CLOSE_DIAMETER, 28.0);
    assert!((CLOSE_GLYPH_SIZE - 14.56).abs() < 1e-4);
    assert_eq!(TABS_Y, 42.0);
    assert_eq!(TABS_WIDTH, 332.0);
    assert_eq!(TABS_HEIGHT, 32.0);
    assert_eq!(TABS_MARGIN, 2.0);
    assert_eq!(TAB_WIDTH, 164.0);
    assert_eq!(TAB_HEIGHT, 28.0);
    assert_eq!(PALETTE_Y, 90.0);
    assert_eq!(PALETTE_WIDTH, 332.0);
    assert_eq!(PALETTE_HEIGHT, 240.0);
    assert_eq!(PALETTE_CELL_HEIGHT, 24.0);
    assert_eq!(VALUE_COL_Y, 92.0);
    assert_eq!(HEX_FIELD_WIDTH, 152.0);
    assert_eq!(HEX_FIELD_HEIGHT, 34.0);
    assert_eq!(RGB_SLIDER_WIDTH, 208.0);
    assert_eq!(RGB_SLIDER_HEIGHT, 38.0);
    assert_eq!(NUMBER_FIELD_WIDTH, 64.0);
    assert_eq!(NUMBER_FIELD_HEIGHT, 36.0);
    assert_eq!(OPACITY_LABEL_Y, 347.0);
    assert_eq!(ALPHA_SLIDER_Y, 365.0);
    assert_eq!(ALPHA_SLIDER_WIDTH, 274.0);
    assert_eq!(ALPHA_SLIDER_HEIGHT, 30.0);
    assert_eq!(DIVIDER_Y, 407.0);
    assert_eq!(PREVIEW_Y, 425.0);
    assert_eq!(PREVIEW_SIZE, 38.0);
    assert_eq!(FAVORITES_X, 56.0);
    assert_eq!(FAVORITES_Y, 430.0);
    assert_eq!(FAVORITE_SIZE, 28.0);
    assert_eq!(FAVORITES_SPACING, 12.0);

    // Palette grid partitions 332x240 seamlessly with zero gaps or overlaps.
    for row in 0..PALETTE_ROWS {
        let mut prev_right = 0.0;
        for col in 0..PALETTE_COLUMNS {
            let idx = row * PALETTE_COLUMNS + col;
            let r = swatch_rect(idx).unwrap();
            assert!((r.x - prev_right).abs() < 1e-4, "gap before ({row},{col})");
            assert!((r.y - (PALETTE_Y + row as f32 * PALETTE_CELL_HEIGHT)).abs() < 1e-4);
            assert_eq!(
                hit_test_swatch(r.x + r.width * 0.5, r.y + r.height * 0.5),
                Some(idx)
            );
            prev_right = r.right();
        }
        assert!((prev_right - PALETTE_WIDTH).abs() < 1e-4);
    }
    assert_eq!(hit_test_swatch(-0.1, PALETTE_Y + 5.0), None);
    assert_eq!(hit_test_swatch(PALETTE_WIDTH, PALETTE_Y + 5.0), None);
    assert_eq!(hit_test_swatch(10.0, PALETTE_Y + PALETTE_HEIGHT), None);

    // Tabs, close button, preview, and 7 favorites stay inside content width.
    assert!(hit_test_close_button(
        close_button_rect().x + 1.0,
        close_button_rect().y + 1.0
    ));
    assert!(!hit_test_close_button(0.0, 0.0));
    assert_eq!(
        hit_test_tab(tab_rect(0).unwrap().x + 5.0, TABS_Y + 10.0),
        Some(0)
    );
    assert_eq!(
        hit_test_tab(tab_rect(1).unwrap().x + 5.0, TABS_Y + 10.0),
        Some(1)
    );
    assert!(tab_rect(2).is_none());
    assert!(preview_rect().right() < FAVORITES_X);
    for i in 0..FAVORITE_COUNT {
        let r = favorite_rect(i).unwrap();
        assert!(r.right() <= CONTENT_WIDTH);
        assert_eq!(hit_test_favorite(r.x + 5.0, r.y + 5.0), Some(i));
    }
    assert!(favorite_rect(7).is_none());

    // RGB and Alpha slider rects and pointer-to-handle round-trip.
    for ch in 0..3 {
        let r = rgb_slider_rect(ch).unwrap();
        assert_eq!(r.width, RGB_SLIDER_WIDTH);
        assert_eq!(r.height, RGB_SLIDER_HEIGHT);
        assert!(r.bottom() < OPACITY_LABEL_Y);
    }
    assert!(rgb_slider_rect(3).is_none());
    assert_eq!(alpha_slider_rect().bottom(), 395.0);
    assert!(alpha_slider_rect().bottom() < DIVIDER_Y);

    for norm in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
        let hx = slider_handle_x(norm, RGB_SLIDER_WIDTH, RGB_HANDLE_SIZE);
        let back = slider_normalized_from_x(
            hx + RGB_HANDLE_SIZE * 0.5,
            RGB_SLIDER_WIDTH,
            RGB_HANDLE_SIZE,
        );
        assert!((back - f64::from(norm)).abs() < 1e-5);

        let ahx = slider_handle_x(norm, ALPHA_SLIDER_WIDTH, ALPHA_HANDLE_SIZE);
        let aback = slider_normalized_from_x(
            ahx + ALPHA_HANDLE_SIZE * 0.5,
            ALPHA_SLIDER_WIDTH,
            ALPHA_HANDLE_SIZE,
        );
        assert!((aback - f64::from(norm)).abs() < 1e-5);
    }

    // Checkerboard dark squares are clipped strictly inside 274x16.
    let checker = alpha_checker_dark_cells();
    assert!(!checker.is_empty());
    for cell in &checker {
        assert!(cell.x >= 0.0 && cell.right() <= ALPHA_SLIDER_WIDTH);
        assert!(cell.y >= 0.0 && cell.bottom() <= ALPHA_TRACK_HEIGHT);
        assert!(cell.width <= ALPHA_CHECKER_SIZE && cell.height <= ALPHA_CHECKER_SIZE);
    }

    // Centered placement on desktop, scrollable without reflow on narrow/short windows.
    let desktop = compute_popup_placement(1280.0, 800.0);
    assert!(!desktop.scroll_x && !desktop.scroll_y);
    assert_eq!(
        desktop.card_rect,
        Rect::new(452.0, 147.0, POPUP_WIDTH, POPUP_HEIGHT)
    );
    assert!(hit_test_outside_popup(10.0, 10.0, desktop));
    assert!(!hit_test_outside_popup(500.0, 300.0, desktop));

    let narrow = compute_popup_placement(320.0, 420.0);
    assert!(narrow.scroll_x && narrow.scroll_y);
    assert_eq!(
        narrow.card_rect,
        Rect::new(0.0, 0.0, POPUP_WIDTH, POPUP_HEIGHT)
    );
    assert_eq!(narrow.scroll_content_width, POPUP_WIDTH);
    assert_eq!(narrow.scroll_content_height, POPUP_HEIGHT);

    // HiDPI scaling at 100%, 125%, 150%.
    for scale in [1.0_f32, 1.25, 1.5] {
        let scaled = compute_scaled_rect(desktop.card_rect, scale);
        assert!((scaled.width - POPUP_WIDTH * scale).abs() < 1e-4);
        assert!((scaled.height - POPUP_HEIGHT * scale).abs() < 1e-4);
    }

    // Motion durations mirror AppTheme.duration(baseMs).
    assert_eq!(
        effective_duration_ms(CLOSE_SCALE_ANIM_MS, false, false),
        0.0
    );
    assert_eq!(
        effective_duration_ms(CLOSE_SCALE_ANIM_MS, true, false),
        120.0
    );
    assert_eq!(
        effective_duration_ms(CLOSE_SCALE_ANIM_MS, true, true),
        (CLOSE_SCALE_ANIM_MS * BRIGHT_MOTION_SCALE).round()
    );

    // Palette token parity check.
    let dark = ColorPickerPalette::for_theme(true);
    let light = ColorPickerPalette::for_theme(false);
    assert_eq!(dark.popup_bg_rgb, 0x25_2B_34);
    assert_eq!(light.popup_bg_rgb, 0xFC_FC_FE);
    assert_eq!(dark.popup_border_rgba, 0xFF_FF_FF_56);
    assert_eq!(light.popup_border_rgba, 0xFF_FF_FF_8F);
    assert_eq!(dark.tabs_bg_rgb, 0x36_3C_45);
    assert_eq!(light.tabs_bg_rgb, 0xED_ED_F0);
    assert_eq!(dark.tab_active_bg_rgb, 0x53_5C_69);
    assert_eq!(light.tab_active_bg_rgb, 0xFF_FF_FF);
    assert_eq!(dark.close_glyph_rgb, 0xEE_F2_F5);
    assert_eq!(light.close_glyph_rgb, 0x39_41_49);
    assert_eq!(dark.rgb_track_end_rgb, [0xFF_67_67, 0x50_C8_79, 0x4A_97_EF]);
}

#[test]
fn slider_drag_dedup_persists_across_unchanged_sync_and_rearms_on_release() {
    let initial = ColorRgba::new(0x10, 0x20, 0x30, 127);
    let mut state = ColorPickerState::new(ColorPickerSnapshot {
        open: true,
        selected_color: initial,
        ..ColorPickerSnapshot::default()
    });

    // Exact Dot repro: rejected drag + unchanged sync_snapshot must NOT re-emit.
    let blue_255 = ColorRgba::new(0x10, 0x20, 255, 127);
    assert_eq!(
        state.begin_slider_drag(SliderTarget::Channel(RgbChannel::Blue), 1.0),
        Some(ColorPickerIntent::ColorEdited(blue_255))
    );
    assert!(!state.sync_snapshot(*state.snapshot()));
    assert_eq!(state.update_slider_drag(1.0), None);

    // Non-color snapshot updates (theme/language/motion) must also preserve dedup.
    assert!(state.sync_snapshot(ColorPickerSnapshot {
        dark_mode: true,
        chinese: false,
        reduced_motion: true,
        ..*state.snapshot()
    }));
    assert_eq!(state.update_slider_drag(1.0), None);

    // Host clamping/rejecting to a different color must not trigger spamming Blue=255.
    let clamped = ColorRgba::new(0x10, 0x20, 200, 127);
    assert!(state.sync_snapshot(ColorPickerSnapshot {
        selected_color: clamped,
        ..*state.snapshot()
    }));
    assert_eq!(state.update_slider_drag(1.0), None);

    // Releasing and re-pressing re-arms the intent for Blue=255.
    state.end_slider_drag();
    let clamped_blue_255 = ColorRgba::new(0x10, 0x20, 255, 127);
    assert_eq!(
        state.begin_slider_drag(SliderTarget::Channel(RgbChannel::Blue), 1.0),
        Some(ColorPickerIntent::ColorEdited(clamped_blue_255))
    );

    // Host confirms Blue=255 -> same position emits None; moving away and back emits normally.
    assert!(state.sync_snapshot(ColorPickerSnapshot {
        selected_color: clamped_blue_255,
        ..*state.snapshot()
    }));
    assert_eq!(state.update_slider_drag(1.0), None);
    let mid = ColorRgba::new(0x10, 0x20, 128, 127);
    assert_eq!(
        state.update_slider_drag(128.0 / 255.0),
        Some(ColorPickerIntent::ColorEdited(mid))
    );
    assert!(state.sync_snapshot(ColorPickerSnapshot {
        selected_color: mid,
        ..*state.snapshot()
    }));
    assert_eq!(
        state.update_slider_drag(1.0),
        Some(ColorPickerIntent::ColorEdited(clamped_blue_255))
    );

    // Closing resets drag state completely.
    assert!(state.sync_snapshot(ColorPickerSnapshot {
        open: false,
        ..*state.snapshot()
    }));
    assert_eq!(state.active_drag(), None);
    assert_eq!(state.update_slider_drag(0.0), None);
}

#[test]
fn alpha_slider_preserves_underlying_byte_when_integer_step_is_unchanged() {
    let base_rgb = ColorRgba::new(0x10, 0x20, 0x30, 127);
    assert_eq!(base_rgb.alpha_percent(), 50);

    let mut state = ColorPickerState::new(ColorPickerSnapshot {
        open: true,
        selected_color: base_rgb,
        ..ColorPickerSnapshot::default()
    });

    // Exact Dot repro: clicking/dragging 0.5 at alpha=127 (displayed 50%) must emit None.
    assert_eq!(state.begin_slider_drag(SliderTarget::Alpha, 0.5), None);
    assert_eq!(state.update_slider_drag(0.504), None);
    assert_eq!(state.step_slider(SliderTarget::Alpha, 0), None);

    // Crossing from 50% to 51% commits once with QML value/100 (130), then returning commits 128.
    let p51 = base_rgb.with_alpha_percent(51);
    assert_eq!(p51.a, 130);
    assert_eq!(
        state.update_slider_drag(0.51),
        Some(ColorPickerIntent::ColorEdited(p51))
    );
    assert!(state.sync_snapshot(ColorPickerSnapshot {
        selected_color: p51,
        ..*state.snapshot()
    }));
    let p50 = base_rgb.with_alpha_percent(50);
    assert_eq!(p50.a, 128);
    assert_eq!(
        state.update_slider_drag(0.5),
        Some(ColorPickerIntent::ColorEdited(p50))
    );
    state.end_slider_drag();

    // Keyboard steps and boundaries from alpha=127 (50%).
    state.sync_snapshot(ColorPickerSnapshot {
        selected_color: base_rgb,
        ..*state.snapshot()
    });
    assert_eq!(
        state.step_slider(SliderTarget::Alpha, 1),
        Some(ColorPickerIntent::ColorEdited(
            base_rgb.with_alpha_percent(51)
        ))
    );
    assert_eq!(
        state.step_slider(SliderTarget::Alpha, -1),
        Some(ColorPickerIntent::ColorEdited(
            base_rgb.with_alpha_percent(49)
        ))
    );
    assert_eq!(
        state.set_slider_boundary(SliderTarget::Alpha, false),
        Some(ColorPickerIntent::ColorEdited(ColorRgba::new(
            0x10, 0x20, 0x30, 0
        )))
    );
    assert_eq!(
        state.set_slider_boundary(SliderTarget::Alpha, true),
        Some(ColorPickerIntent::ColorEdited(ColorRgba::new(
            0x10, 0x20, 0x30, 255
        )))
    );

    // Sweep every alpha byte 0..=255 (including 127/128 and 1/254 endpoint half-steps).
    for a in 0u8..=255 {
        let color = ColorRgba::new(0x22, 0x44, 0x66, a);
        let pct = color.alpha_percent();
        let mut s = ColorPickerState::new(ColorPickerSnapshot {
            open: true,
            selected_color: color,
            ..ColorPickerSnapshot::default()
        });
        assert_eq!(
            s.begin_slider_drag(SliderTarget::Alpha, f64::from(pct) / 100.0),
            None,
            "same-step drag should not edit alpha={a} ({pct}%)"
        );
        s.end_slider_drag();
        assert_eq!(
            s.step_slider(SliderTarget::Alpha, 0),
            None,
            "zero step should not edit alpha={a} ({pct}%)"
        );
        if pct == 0 {
            assert_eq!(s.set_slider_boundary(SliderTarget::Alpha, false), None);
            assert_eq!(s.step_slider(SliderTarget::Alpha, -1), None);
        }
        if pct == 100 {
            assert_eq!(s.set_slider_boundary(SliderTarget::Alpha, true), None);
            assert_eq!(s.step_slider(SliderTarget::Alpha, 1), None);
        }
    }
}

#[test]
fn ordered_draft_flush_preserves_valid_edits_across_tab_drag_favorite_and_close() {
    let initial = ColorRgba::new(0x10, 0x20, 0x30, 127);
    let mut state = ColorPickerState::new(ColorPickerSnapshot {
        open: true,
        selected_color: initial,
        ..ColorPickerSnapshot::default()
    });
    assert!(state.set_tab(ColorPickerTab::Value));

    // Same-tab flush is a no-op and preserves the in-progress draft.
    state.set_hex_draft("#112233");
    assert!(state.is_slot_dirty(TextFieldSlot::Hex));
    let (changed, same_tab) = state.set_tab_with_flush(ColorPickerTab::Value);
    assert!(!changed);
    assert!(same_tab.intents.is_empty());
    assert!(state.is_slot_dirty(TextFieldSlot::Hex));

    // Programmatic set_tab keeps dirty draft intact so render can flush it later.
    let hex_rev_before = state.slot_revision(TextFieldSlot::Hex);
    assert!(state.set_tab(ColorPickerTab::Palette));
    assert_eq!(state.hex_draft(), "#112233");
    assert!(state.is_slot_dirty(TextFieldSlot::Hex));
    let deferred_flush = state.flush_matching_revisions(&[(TextFieldSlot::Hex, hex_rev_before)]);
    assert_eq!(
        deferred_flush.intents,
        vec![ColorPickerIntent::ColorEdited(ColorRgba::new(
            0x11, 0x22, 0x33, 127
        ))]
    );
    assert!(!state.has_dirty_draft());
    // Stale revision commit after flush is a no-op.
    assert_eq!(
        state.commit_slot_if_revision(TextFieldSlot::Hex, hex_rev_before),
        None
    );

    // Tab switch with dirty valid HEX commits BEFORE switching tabs.
    assert!(state.set_tab(ColorPickerTab::Value));
    state.set_hex_draft("#445566");
    let (tab_changed, tab_batch) = state.set_tab_with_flush(ColorPickerTab::Palette);
    assert!(tab_changed);
    assert_eq!(state.current_tab(), ColorPickerTab::Palette);
    assert_eq!(
        tab_batch.intents,
        vec![ColorPickerIntent::ColorEdited(ColorRgba::new(
            0x44, 0x55, 0x66, 127
        ))]
    );
    assert!(!state.has_dirty_draft());

    // Valid HEX edit + Alpha drag at 80%: commits HEX first, then layers Alpha onto HEX.
    assert!(state.set_tab(ColorPickerTab::Value));
    state.set_hex_draft("#112233");
    let drag_batch = state.begin_slider_drag_with_flush(SliderTarget::Alpha, 0.8);
    assert_eq!(
        drag_batch.intents,
        vec![
            ColorPickerIntent::ColorEdited(ColorRgba::new(0x11, 0x22, 0x33, 127)),
            ColorPickerIntent::ColorEdited(ColorRgba::new(0x11, 0x22, 0x33, 204)),
        ]
    );
    // Subsequent drag move before host sync keeps #112233 instead of snapping back to #102030.
    assert_eq!(
        state.update_slider_drag(0.9),
        Some(ColorPickerIntent::ColorEdited(ColorRgba::new(
            0x11, 0x22, 0x33, 230
        )))
    );
    state.end_slider_drag();

    // Valid HEX edit + clicking Alpha at current 50% (alpha=127): only HEX commits, alpha=127 stays.
    state.set_hex_draft("#112233");
    let same_alpha = state.begin_slider_drag_with_flush(SliderTarget::Alpha, 0.5);
    assert_eq!(
        same_alpha.intents,
        vec![ColorPickerIntent::ColorEdited(ColorRgba::new(
            0x11, 0x22, 0x33, 127
        ))]
    );
    state.end_slider_drag();

    // Red field edit + Red slider drag back to confirmed Red=16: slider wins cleanly.
    state.set_rgb_draft(RgbChannel::Red, "200");
    let red_override =
        state.begin_slider_drag_with_flush(SliderTarget::Channel(RgbChannel::Red), 16.0 / 255.0);
    assert_eq!(
        red_override.intents,
        vec![
            ColorPickerIntent::ColorEdited(ColorRgba::new(200, 0x20, 0x30, 127)),
            ColorPickerIntent::ColorEdited(ColorRgba::new(16, 0x20, 0x30, 127)),
        ]
    );
    state.end_slider_drag();

    // Red field edit + Red slider press on same value 200: single emit, no duplicate.
    state.set_rgb_draft(RgbChannel::Red, "200");
    let red_same =
        state.begin_slider_drag_with_flush(SliderTarget::Channel(RgbChannel::Red), 200.0 / 255.0);
    assert_eq!(
        red_same.intents,
        vec![ColorPickerIntent::ColorEdited(ColorRgba::new(
            200, 0x20, 0x30, 127
        ))]
    );
    state.end_slider_drag();

    // Multiple dirty fields flush in exact edit order (HEX then Red overrides R).
    state.set_hex_draft("#112233");
    state.set_rgb_draft(RgbChannel::Red, "99");
    let multi = state.flush_pending_drafts();
    assert_eq!(
        multi.intents,
        vec![
            ColorPickerIntent::ColorEdited(ColorRgba::new(0x11, 0x22, 0x33, 127)),
            ColorPickerIntent::ColorEdited(ColorRgba::new(99, 0x22, 0x33, 127)),
        ]
    );

    // Dirty HEX + Favorite matching confirmed color: favorite still wins and is never clobbered.
    let fav0 = ColorRgba::new(0xC8, 0xBA, 0xD9, 127);
    state.sync_snapshot(ColorPickerSnapshot {
        selected_color: fav0,
        ..*state.snapshot()
    });
    state.set_hex_draft("#112233");
    let fav_batch = state.select_favorite_with_flush(0);
    assert_eq!(
        fav_batch.intents,
        vec![
            ColorPickerIntent::ColorEdited(ColorRgba::new(0x11, 0x22, 0x33, 127)),
            ColorPickerIntent::ColorEdited(fav0),
        ]
    );

    // Dirty HEX + swatch click commits HEX first, then swatch wins.
    let sw12 = palette_swatch(12).unwrap().color;
    state.set_hex_draft("#112233");
    let sw_batch = state.select_swatch_with_flush(12);
    assert_eq!(
        sw_batch.intents,
        vec![
            ColorPickerIntent::ColorEdited(ColorRgba::new(0x11, 0x22, 0x33, 127)),
            ColorPickerIntent::ColorEdited(ColorRgba::new(sw12.r, sw12.g, sw12.b, 127)),
        ]
    );

    // Dirty HEX + keyboard slider step commits HEX first, then steps channel.
    state.set_hex_draft("#112233");
    let step_batch = state.step_slider_with_flush(SliderTarget::Channel(RgbChannel::Blue), 1);
    assert_eq!(
        step_batch.intents,
        vec![
            ColorPickerIntent::ColorEdited(ColorRgba::new(0x11, 0x22, 0x33, 127)),
            ColorPickerIntent::ColorEdited(ColorRgba::new(0x11, 0x22, 0x34, 127)),
        ]
    );

    // Dirty HEX + Close commits valid HEX before Close and leaves no dirty draft behind.
    state.set_hex_draft("#223344");
    let close_batch = state.request_close_with_flush();
    assert_eq!(
        close_batch.intents,
        vec![
            ColorPickerIntent::ColorEdited(ColorRgba::new(0x22, 0x33, 0x44, 127)),
            ColorPickerIntent::Close,
        ]
    );
    assert!(!state.has_dirty_draft());

    // Post-commit revert only touches the matching unmodified slot, never a newer edit.
    let &(slot, post_rev) = &close_batch.post_commit_reverts[0];
    assert_eq!(slot, TextFieldSlot::Hex);
    state.set_rgb_draft(RgbChannel::Green, "77");
    assert_eq!(
        state.revert_slot_if_revision(TextFieldSlot::Hex, post_rev),
        Some(fav0.to_hex_rgb())
    );
    assert_eq!(state.rgb_draft(RgbChannel::Green), "77");
    assert!(state.is_slot_dirty(TextFieldSlot::Rgb(RgbChannel::Green)));

    let green_rev = state.slot_revision(TextFieldSlot::Rgb(RgbChannel::Green));
    state.set_rgb_draft(RgbChannel::Green, "88");
    assert_eq!(
        state.revert_slot_if_revision(TextFieldSlot::Rgb(RgbChannel::Green), green_rev),
        None
    );
    assert_eq!(state.rgb_draft(RgbChannel::Green), "88");

    // Invalid HEX draft reverts cleanly without emitting a bogus ColorEdited before Close.
    state.revert_text_drafts();
    state.set_hex_draft("#ZZZZZZ");
    let bad_close = state.request_close_with_flush();
    assert_eq!(bad_close.intents, vec![ColorPickerIntent::Close]);
    assert_eq!(bad_close.outcomes[0].1.reverted_to, Some(fav0.to_hex_rgb()));
    assert!(!state.hex_invalid());
}

#[test]
fn close_scale_curve_matches_exact_round_icon_button_bezier() {
    assert_eq!(CLOSE_SCALE_BEZIER, [0.23, 1.0, 0.32, 1.0]);
    assert_eq!(close_scale_ease(0.0), 0.0);
    assert_eq!(close_scale_ease(1.0), 1.0);
    assert_eq!(close_scale_ease(-0.5), 0.0);
    assert_eq!(close_scale_ease(1.5), 1.0);
    assert_eq!(close_scale_ease(f32::NAN), 0.0);
    assert_eq!(cubic_bezier_ease(f64::NAN, 0.23, 1.0, 0.32, 1.0), 0.0);

    // Exact samples for cubic-bezier(0.23, 1.0, 0.32, 1.0), matching repo playlist_view tests.
    let samples = [
        (0.2_f32, 0.681_869_f32),
        (0.5_f32, 0.965_983_f32),
        (0.8_f32, 0.998_753_f32),
    ];
    for (t, expected) in samples {
        let got = close_scale_ease(t);
        assert!(
            (got - expected).abs() <= 0.000_05,
            "close_scale_ease({t}) = {got}, expected {expected}"
        );
    }

    // Confirm curve is distinctly steeper than the previous 1 - (1 - t)^3 approximation.
    let approx_02 = 1.0 - (1.0 - 0.2_f32).powi(3);
    assert!((close_scale_ease(0.2) - approx_02).abs() > 0.15);

    // Strictly monotonic across [0, 1].
    let mut prev = -1.0_f32;
    for i in 0..=100 {
        let t = i as f32 / 100.0;
        let y = close_scale_ease(t);
        assert!(y >= prev, "non-monotonic at t={t}: {y} < {prev}");
        prev = y;
    }
}
