//! Standalone unit tests for ListenFree's original `DiscoverPage.qml`
//! pure layout, palette, virtualization, wheel, scroll-clamping, animation,
//! and controlled state model (`layout` + `model`).
//!
//! Compiled and executed with `rustc --edition=2024 --test -D warnings`.

use std::sync::Arc;

use super::layout::{
    CHART_ALL_HEADING_FONT_SIZE, CHART_ALL_HEADING_X, CHART_ALL_HINT_FONT_SIZE, CHART_ALL_HINT_Y,
    CHART_BACK_DIAMETER, CHART_GRID_CACHE_BUFFER_PX, CHART_GRID_CELL_WIDTH, CHART_GRID_ROWS,
    CHART_GRID_Y, CHART_PREVIEW_MAX_COUNT, CHART_PREVIEW_RADIUS, CHART_PREVIEW_SPACING,
    CHART_PREVIEW_TRACKS_INSET, CHART_SLIDE_DURATION_MS, CHART_SLIDE_GAP, CHART_STAGE_HEIGHT,
    COLLECTION_CARD_PRESS_SCALE, COLLECTION_CARD_SCALE_MS, COLLECTION_SOURCE_PIXEL_SIZE,
    COVER_CORNER_RADIUS, DAILY_CACHE_BUFFER_PX, DAILY_ITEM_COVER_SIZE, DAILY_ITEM_SPACING,
    DAILY_ITEM_STRIDE, DAILY_ITEM_WIDTH, DAILY_LIST_HEIGHT, DAILY_SOURCE_PIXEL_SIZE,
    DISCOVER_BEZIER, DiscoverPalette, EasingKind, HISTORY_CLEAR_DISABLED_OPACITY,
    HISTORY_CLEAR_HEIGHT, HISTORY_CLEAR_RADIUS, HISTORY_PILL_HEIGHT, HISTORY_PILL_RADIUS,
    HISTORY_PILL_SPACING, MAX_ARTWORK_PIXEL_SIZE, MAX_RECOMMENDATIONS, PLACEHOLDER_BG_RGB,
    PLACEHOLDER_GLYPH_MAX_SIZE, PLACEHOLDER_GLYPH_RGBA, RECOMMENDATION_COL_SPACING,
    RECOMMENDATION_COLUMNS, RECOMMENDATION_FADE_IN_MS, RECOMMENDATION_FADE_OUT_MS,
    RECOMMENDATION_ROW_SPACING, RECOMMENDATIONS_HEADER_HEIGHT, REFRESH_DIAMETER,
    REFRESH_SOURCE_GAP, ROUND_BTN_BEZIER, ROUND_BTN_DISABLED_OPACITY, ROUND_BTN_GLYPH_RATIO,
    ROUND_BTN_HOVER_SCALE, ROUND_BTN_PRESS_SCALE, ROUND_BTN_SCALE_MS, RecommendationTransition,
    RecommendationTransitionPhase, SCROLL_BOTTOM_CLEARANCE, SCROLL_MARGIN_LEFT,
    SCROLL_MARGIN_RIGHT, SCROLL_MARGIN_TOP, SECTION_SPACING, SONG_ROW_COMPACT_BREAKPOINT,
    UI_BTN_PRESS_SCALE, UI_BTN_SCALE_MS, chart_card_rects, chart_preview_width,
    chart_stage_offsets, clamp_scroll_offset, compute_chart_grid_geometry,
    compute_song_row_metrics, compute_vertical_layout, cubic_bezier_ease, daily_content_width,
    daily_item_x, ease_out_cubic, effective_duration_ms, estimate_history_flow_height,
    horizontal_wheel_scroll, placeholder_glyph_size, recommendation_card_rects,
    recommendation_card_width, recommendation_grid_height, resolve_source_pixel_size,
    scroll_content_width, visible_chart_column_range, visible_chart_item_range,
    visible_daily_range,
};
use super::model::{
    DiscoverArtworkToken, DiscoverCapabilities, DiscoverChartPreview, DiscoverCollectionId,
    DiscoverCollectionItem, DiscoverCollectionKind, DiscoverCollectionOrigin, DiscoverControlKey,
    DiscoverEvent, DiscoverLocale, DiscoverModel, DiscoverMotion, DiscoverNavigationState,
    DiscoverProviderId, DiscoverSectionStatus, DiscoverSnapshot, DiscoverTheme,
    DiscoverTrackCommand, DiscoverTrackContext, DiscoverTrackId, DiscoverTrackItem,
    DiscoverViewport, format_duration, format_play_count, format_track_subtitle,
    sanitize_multiline_text, sanitize_single_line_text,
};

fn approx_eq(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

fn col_id(provider: &str, kind: DiscoverCollectionKind, id: &str) -> DiscoverCollectionId {
    DiscoverCollectionId::new(DiscoverProviderId::new(provider), kind, id)
}

fn trk_id(provider: &str, id: &str, sub_id: Option<&str>) -> DiscoverTrackId {
    DiscoverTrackId::new(
        DiscoverProviderId::new(provider),
        id,
        sub_id.map(str::to_owned),
    )
}

fn make_rec(provider: &str, id: &str, title: &str, play_count: Option<u64>) -> DiscoverCollectionItem {
    DiscoverCollectionItem::new(
        col_id(provider, DiscoverCollectionKind::Playlist, id),
        title,
        "",
        play_count,
        Some(DiscoverArtworkToken::new(format!("art:{provider}:{id}"), 320)),
    )
}

fn make_chart(provider: &str, id: &str, title: &str, subtitle: &str) -> DiscoverCollectionItem {
    DiscoverCollectionItem::new(
        col_id(provider, DiscoverCollectionKind::Chart, id),
        title,
        subtitle,
        None,
        Some(DiscoverArtworkToken::new(format!("chart:{provider}:{id}"), 320)),
    )
}

fn make_track(
    provider: &str,
    id: &str,
    sub_id: Option<&str>,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: Option<u64>,
) -> DiscoverTrackItem {
    DiscoverTrackItem::new(
        trk_id(provider, id, sub_id),
        title,
        artist,
        album,
        duration_ms,
        Some(DiscoverArtworkToken::new(format!("trk:{provider}:{id}"), 256)),
    )
}

fn sample_snapshot(generation: u64) -> DiscoverSnapshot {
    let recs: Vec<_> = (0..15)
        .map(|i| make_rec("wy", &format!("pl-{i}"), &format!("歌单 {i}"), Some(12_345 * (i as u64 + 1))))
        .collect();
    let charts: Vec<_> = (0..24)
        .map(|i| make_chart("wy", &format!("ch-{i}"), &format!("榜单 {i}"), "每日更新"))
        .collect();
    let preview_a = DiscoverChartPreview {
        chart_id: col_id("wy", DiscoverCollectionKind::Chart, "ch-0"),
        title: "飙升榜".to_owned(),
        tracks: Arc::from([
            make_track("wy", "t-1", None, "晨光", "林", "初夏", Some(215_000)),
            make_track("wy", "t-2", None, "夜航", "周", "晚风", Some(184_000)),
        ]),
    };
    let preview_b = DiscoverChartPreview {
        chart_id: col_id("wy", DiscoverCollectionKind::Chart, "ch-1"),
        title: "热歌榜".to_owned(),
        tracks: Arc::from([make_track("wy", "t-3", None, "潮汐", "陈", "海边", Some(240_000))]),
    };
    let preview_extra = DiscoverChartPreview {
        chart_id: col_id("wy", DiscoverCollectionKind::Chart, "ch-2"),
        title: "多余预览".to_owned(),
        tracks: Arc::from([]),
    };
    let daily: Vec<_> = (0..20)
        .map(|i| make_track("wy", &format!("d-{i}"), None, &format!("每日 {i}"), "歌手", "专辑", Some(200_000)))
        .collect();
    DiscoverSnapshot {
        generation,
        locale: DiscoverLocale::Chinese,
        theme: DiscoverTheme::default(),
        motion: DiscoverMotion::default(),
        remember_scroll_position: true,
        visible: true,
        home_busy: false,
        home_error: None,
        recommendations_source: None,
        recommendations_status: DiscoverSectionStatus::Available,
        recommendations: Arc::from(recs),
        charts_status: DiscoverSectionStatus::Available,
        charts_title: None,
        chart_previews: Arc::from([preview_a, preview_b, preview_extra]),
        all_charts: Arc::from(charts),
        daily_status: DiscoverSectionStatus::Available,
        daily_source: "网易云音乐 · 今日更新".to_owned(),
        daily_tracks: Arc::from(daily),
        search_history: Arc::from(["周杰伦".to_owned(), "久石让".to_owned(), "Lo-fi Beats".to_owned()]),
        capabilities: DiscoverCapabilities::default(),
        viewport: Some(DiscoverViewport {
            width: 1120.0,
            height: 760.0,
            device_pixel_ratio: 1.5,
        }),
    }
}

// ---------------------------------------------------------------------------
// 1. QML constants & multi-viewport geometry
// ---------------------------------------------------------------------------

#[test]
fn qml_constants_match_discover_page() {
    assert_eq!(SCROLL_MARGIN_LEFT, 26.0);
    assert_eq!(SCROLL_MARGIN_RIGHT, 26.0);
    assert_eq!(SCROLL_MARGIN_TOP, 18.0);
    assert_eq!(SCROLL_BOTTOM_CLEARANCE, 128.0);
    assert_eq!(SECTION_SPACING, 28.0);
    assert_eq!(RECOMMENDATIONS_HEADER_HEIGHT, 34.0);
    assert_eq!(RECOMMENDATION_COLUMNS, 6);
    assert_eq!(RECOMMENDATION_COL_SPACING, 18.0);
    assert_eq!(RECOMMENDATION_ROW_SPACING, 20.0);
    assert_eq!(MAX_RECOMMENDATIONS, 12);
    assert_eq!(REFRESH_DIAMETER, 32.0);
    assert_eq!(REFRESH_SOURCE_GAP, 14.0);
    assert_eq!(COVER_CORNER_RADIUS, 12.0);
    assert_eq!(COLLECTION_SOURCE_PIXEL_SIZE, 320);
    assert_eq!(DAILY_SOURCE_PIXEL_SIZE, 256);

    assert_eq!(CHART_STAGE_HEIGHT, 382.0);
    assert_eq!(CHART_SLIDE_GAP, 24.0);
    assert_eq!(CHART_PREVIEW_SPACING, 20.0);
    assert_eq!(CHART_PREVIEW_RADIUS, 18.0);
    assert_eq!(CHART_PREVIEW_MAX_COUNT, 2);
    assert_eq!(CHART_BACK_DIAMETER, 30.0);
    assert_eq!(CHART_ALL_HEADING_X, 40.0);
    assert_eq!(CHART_ALL_HEADING_FONT_SIZE, 20.0);
    assert_eq!(CHART_ALL_HINT_Y, 6.0);
    assert_eq!(CHART_ALL_HINT_FONT_SIZE, 11.0);
    assert_eq!(CHART_GRID_Y, 40.0);
    assert_eq!(CHART_GRID_ROWS, 2);
    assert_eq!(CHART_GRID_CELL_WIDTH, 146.0);
    assert_eq!(CHART_GRID_CACHE_BUFFER_PX, 146.0);

    assert_eq!(DAILY_LIST_HEIGHT, 208.0);
    assert_eq!(DAILY_ITEM_WIDTH, 156.0);
    assert_eq!(DAILY_ITEM_COVER_SIZE, 156.0);
    assert_eq!(DAILY_ITEM_SPACING, 18.0);
    assert_eq!(DAILY_ITEM_STRIDE, 174.0);
    assert_eq!(DAILY_CACHE_BUFFER_PX, 180.0);

    assert_eq!(HISTORY_CLEAR_HEIGHT, 30.0);
    assert_eq!(HISTORY_CLEAR_RADIUS, 15.0);
    assert_eq!(HISTORY_CLEAR_DISABLED_OPACITY, 0.4);
    assert_eq!(HISTORY_PILL_HEIGHT, 32.0);
    assert_eq!(HISTORY_PILL_RADIUS, 16.0);
    assert_eq!(HISTORY_PILL_SPACING, 8.0);

    assert_eq!(RECOMMENDATION_FADE_OUT_MS, 100.0);
    assert_eq!(RECOMMENDATION_FADE_IN_MS, 220.0);
    assert_eq!(CHART_SLIDE_DURATION_MS, 280.0);
    assert_eq!(COLLECTION_CARD_PRESS_SCALE, 0.98);
    assert_eq!(COLLECTION_CARD_SCALE_MS, 100.0);
    assert_eq!(ROUND_BTN_GLYPH_RATIO, 0.52);
    assert_eq!(ROUND_BTN_HOVER_SCALE, 1.025);
    assert_eq!(ROUND_BTN_PRESS_SCALE, 0.96);
    assert_eq!(ROUND_BTN_SCALE_MS, 120.0);
    assert_eq!(ROUND_BTN_DISABLED_OPACITY, 0.38);
    assert_eq!(UI_BTN_PRESS_SCALE, 0.97);
    assert_eq!(UI_BTN_SCALE_MS, 100.0);
}

#[test]
fn recommendations_six_column_formula_across_widths() {
    for width in [480.0, 640.0, 700.0, 900.0, 1120.0, 1280.0, 1440.0, 2560.0] {
        let cw = scroll_content_width(width);
        assert!(approx_eq(cw, width - 52.0, 1.0e-4));
        let card_w = recommendation_card_width(cw);
        let expected = (cw - 5.0 * 18.0) / 6.0;
        assert!(approx_eq(card_w, expected, 1.0e-4));
        // Second row starts right after first card height + rowSpacing(20).
        let (r0, a0) = recommendation_card_rects(cw, 0, 12).unwrap();
        let (r6, _) = recommendation_card_rects(cw, 6, 12).unwrap();
        assert_eq!(a0.width, a0.height);
        assert!(approx_eq(r6.y, r0.height + 20.0, 1.0e-4));
        assert!(recommendation_card_rects(cw, 12, 15).is_none());
        let grid_h = recommendation_grid_height(cw, 15);
        assert!(approx_eq(grid_h, r0.height * 2.0 + 20.0, 1.0e-4));
    }

    // Degenerate widths never produce NaN or negative sizes.
    for bad in [0.0, -50.0, 20.0, f32::NAN, f32::INFINITY] {
        let cw = scroll_content_width(bad);
        assert!(cw >= 0.0 && cw.is_finite());
        let w = recommendation_card_width(cw);
        assert!(w >= 0.0 && w.is_finite());
    }
}

#[test]
fn chart_stage_offsets_and_two_row_grid_geometry() {
    let stage_w = scroll_content_width(1120.0); // 1068
    assert!(approx_eq(chart_preview_width(stage_w), (1068.0 - 20.0) / 2.0, 1.0e-4));

    assert_eq!(chart_stage_offsets(1000.0, 0.0), (0.0, 1024.0));
    assert_eq!(chart_stage_offsets(1000.0, 0.5), (-512.0, 512.0));
    assert_eq!(chart_stage_offsets(1000.0, 1.0), (-1024.0, 0.0));
    // Clamps out-of-range and NaN progress safely.
    assert_eq!(chart_stage_offsets(1000.0, -1.0), (0.0, 1024.0));
    assert_eq!(chart_stage_offsets(1000.0, 2.0), (-1024.0, 0.0));
    assert_eq!(chart_stage_offsets(1000.0, f32::NAN), (0.0, 1024.0));

    let g = compute_chart_grid_geometry(stage_w, CHART_STAGE_HEIGHT, 100);
    assert!(approx_eq(g.grid_height, 342.0, 1.0e-4));
    assert!(approx_eq(g.cell_width, 146.0, 1.0e-4));
    assert!(approx_eq(g.cell_height, 171.0, 1.0e-4));
    // Math.min(146 - 18 = 128, 171 - 50 = 121) == 121
    assert!(approx_eq(g.card_width, 121.0, 1.0e-4));
    assert_eq!(g.total_columns, 50);
    assert!(approx_eq(g.content_width, 50.0 * 146.0, 1.0e-4));

    // FlowTopToBottom: index 0 and 1 share column 0; index 2 starts column 1.
    let (c0, _) = chart_card_rects(&g, 0).unwrap();
    let (c1, _) = chart_card_rects(&g, 1).unwrap();
    let (c2, _) = chart_card_rects(&g, 2).unwrap();
    assert_eq!(c0.x, 0.0);
    assert_eq!(c0.y, 0.0);
    assert_eq!(c1.x, 0.0);
    assert!(approx_eq(c1.y, 171.0, 1.0e-4));
    assert!(approx_eq(c2.x, 146.0, 1.0e-4));
    assert_eq!(c2.y, 0.0);
}

#[test]
fn horizontal_virtualization_bounds_large_charts_and_daily_lists() {
    let g = compute_chart_grid_geometry(1000.0, CHART_STAGE_HEIGHT, 1000);
    assert_eq!(visible_chart_column_range(0.0, 0.0, 500), 0..0);
    assert_eq!(visible_chart_item_range(0.0, &compute_chart_grid_geometry(1000.0, 382.0, 0)), 0..0);

    let r_start = visible_chart_item_range(0.0, &g);
    // View width 1000 + cacheBuffer 146 = 1146 -> 8 columns -> 16 items (far less than 1000).
    assert_eq!(r_start, 0..16);

    let mid_x = 200.0 * 146.0;
    let r_mid = visible_chart_item_range(mid_x, &g);
    assert!(r_mid.start == 199 * 2);
    assert!(r_mid.len() <= 20);

    // Daily list virtualization (`stride = 174`, `cacheBuffer = 180`).
    assert_eq!(daily_content_width(0), 0.0);
    assert_eq!(daily_content_width(1), 156.0);
    assert_eq!(daily_content_width(3), 156.0 * 3.0 + 18.0 * 2.0);
    assert_eq!(daily_item_x(2), 348.0);
    assert_eq!(visible_daily_range(0.0, 0.0, 1000), 0..0);
    assert_eq!(visible_daily_range(0.0, 1000.0, 0), 0..0);
    let d_start = visible_daily_range(0.0, 1000.0, 1000);
    assert_eq!(d_start, 0..7);
    let d_mid = visible_daily_range(100.0 * 174.0, 1000.0, 1000);
    assert!(d_mid.start == 98);
    assert!(d_mid.len() <= 10);
}

#[test]
fn song_row_metrics_respect_620px_compact_breakpoint() {
    let narrow_preview_w = chart_preview_width(scroll_content_width(1120.0)); // 524
    let narrow_tracks_w = narrow_preview_w - CHART_PREVIEW_TRACKS_INSET; // 504 < 620
    let compact = compute_song_row_metrics(narrow_tracks_w);
    assert!(compact.compact);
    assert_eq!(compact.row_height, 60.0);
    assert_eq!(compact.cover_size, 34.0);
    assert_eq!(compact.number_width, 28.0);
    assert_eq!(compact.actions_width, 84.0);
    assert_eq!(compact.album_width, 0.0);
    assert_eq!(compact.time_width, 38.0);
    assert_eq!(compact.title_font_size, 12.0);

    // At 2560x1600, each preview card track area is well above 620px -> normal mode.
    let wide_tracks_w = chart_preview_width(scroll_content_width(2560.0)) - CHART_PREVIEW_TRACKS_INSET;
    assert!(wide_tracks_w >= SONG_ROW_COMPACT_BREAKPOINT);
    let normal = compute_song_row_metrics(wide_tracks_w);
    assert!(!normal.compact);
    assert_eq!(normal.row_height, 62.0);
    assert_eq!(normal.cover_size, 40.0);
    assert_eq!(normal.number_width, 38.0);
    assert_eq!(normal.actions_width, 102.0);
    assert!(normal.album_width >= 115.0);
    assert_eq!(normal.time_width, 58.0);
    assert_eq!(normal.title_font_size, 14.0);

    // Exact boundary 620.0 is NOT compact.
    assert!(!compute_song_row_metrics(620.0).compact);
    assert!(compute_song_row_metrics(619.9).compact);
}

#[test]
fn history_flow_height_wraps_correctly_and_palette_matches_qml() {
    assert_eq!(estimate_history_flow_height(&[], 300.0), 0.0);
    assert_eq!(estimate_history_flow_height(&[100.0, 100.0], 220.0), 32.0);
    // 100 + 8 + 100 = 208 <= 220 (1 row), + 8 + 100 = 316 > 220 (2 rows)
    assert_eq!(estimate_history_flow_height(&[100.0, 100.0, 100.0], 220.0), 72.0);

    let vl_empty = compute_vertical_layout(1120.0, 760.0, 0, false, &[], true);
    let vl_full = compute_vertical_layout(1120.0, 760.0, 12, true, &[100.0, 100.0, 100.0], false);
    assert!(vl_full.content_height > vl_empty.content_height);
    assert!(vl_full.chart_stage_y > vl_empty.chart_stage_y);
    assert!(approx_eq(vl_full.content_height - vl_full.sections_height, SCROLL_BOTTOM_CLEARANCE, 1.0e-4));

    let light = DiscoverPalette::for_theme(false, false);
    assert_eq!(light.canvas_text_rgb, 0x20_26_2B);
    assert_eq!(light.canvas_secondary_rgb, 0x4E_58_64);
    assert_eq!(light.chart_preview_bg_rgba, 0xFF_FF_FF_26);
    assert_eq!(light.placeholder_bg_rgb, PLACEHOLDER_BG_RGB);
    assert_eq!(light.placeholder_glyph_rgba, PLACEHOLDER_GLYPH_RGBA);

    let dark = DiscoverPalette::for_theme(true, true);
    assert_eq!(dark.canvas_text_rgb, 0xF9_FB_FF);
    assert_eq!(dark.canvas_secondary_rgb, 0xD4_DC_E5);
    assert_eq!(dark.chart_preview_bg_rgba, 0xFF_FF_FF_20);

    assert_eq!(placeholder_glyph_size(40.0), 20.0);
    assert_eq!(placeholder_glyph_size(156.0), PLACEHOLDER_GLYPH_MAX_SIZE);
    assert_eq!(resolve_source_pixel_size(320, 2.0), 640);
    assert_eq!(resolve_source_pixel_size(1600, 2.0), MAX_ARTWORK_PIXEL_SIZE);
}

// ---------------------------------------------------------------------------
// 2. Wheel conversion, formatting & sanitization
// ---------------------------------------------------------------------------

#[test]
fn horizontal_wheel_matches_qml_priority_and_clamping() {
    // pixel_x takes priority over pixel_y and angle deltas.
    let (x, consumed) = horizontal_wheel_scroll(100.0, 1000.0, 400.0, -40.0, -99.0, -120.0, -120.0);
    assert_eq!(x, 140.0);
    assert!(consumed);

    // Falls back to pixel_y, then angle_x * 0.8, then angle_y * 0.8.
    let (x, _) = horizontal_wheel_scroll(100.0, 1000.0, 400.0, 0.0, -50.0, -120.0, -120.0);
    assert_eq!(x, 150.0);
    let (x, _) = horizontal_wheel_scroll(100.0, 1000.0, 400.0, 0.0, 0.0, -100.0, -50.0);
    assert!(approx_eq(x, 180.0, 1.0e-4));
    let (x, _) = horizontal_wheel_scroll(100.0, 1000.0, 400.0, 0.0, 0.0, 0.0, -100.0);
    assert!(approx_eq(x, 180.0, 1.0e-4));

    // Clamps to [0, 600] and never consumes when content fits.
    assert_eq!(horizontal_wheel_scroll(580.0, 1000.0, 400.0, -100.0, 0.0, 0.0, 0.0), (600.0, true));
    assert_eq!(horizontal_wheel_scroll(10.0, 1000.0, 400.0, 100.0, 0.0, 0.0, 0.0), (0.0, true));
    assert_eq!(horizontal_wheel_scroll(0.0, 300.0, 400.0, 0.0, -100.0, 0.0, 0.0), (0.0, false));
}

#[test]
fn bilingual_formatting_and_sanitization() {
    assert_eq!(format_play_count(None, DiscoverLocale::Chinese), "0次播放");
    assert_eq!(format_play_count(Some(9_999), DiscoverLocale::Chinese), "9999次播放");
    assert_eq!(format_play_count(Some(12_345), DiscoverLocale::Chinese), "1.2万播放");
    assert_eq!(format_play_count(Some(250_000_000), DiscoverLocale::Chinese), "2.5亿播放");

    assert_eq!(format_play_count(Some(500), DiscoverLocale::English), "500 plays");
    assert_eq!(format_play_count(Some(12_345), DiscoverLocale::English), "12.3K plays");
    assert_eq!(format_play_count(Some(1_500_000), DiscoverLocale::English), "1.5M plays");
    assert_eq!(format_play_count(Some(1_200_000_000), DiscoverLocale::English), "1.2B plays");

    assert_eq!(format_duration(Some(65_000), None), "1:05");
    assert_eq!(format_duration(Some(65_000), Some("03:20")), "03:20");
    assert_eq!(format_duration(None, Some("   ")), "0:00");

    assert_eq!(format_track_subtitle("林", "初夏", false, DiscoverLocale::Chinese), "林");
    assert_eq!(format_track_subtitle("林", "初夏", true, DiscoverLocale::Chinese), "林 · 初夏");
    assert_eq!(format_track_subtitle("", "", true, DiscoverLocale::English), "Unknown artist");

    assert_eq!(sanitize_single_line_text("  A\t\nB\u{0007}  C  "), "A B C");
    assert_eq!(sanitize_multiline_text("Line 1\u{0007}\nLine 2\n"), "Line 1\nLine 2");
}

// ---------------------------------------------------------------------------
// 3. Animations, rapid reversal, reduced motion & zero idle redraws
// ---------------------------------------------------------------------------

#[test]
fn easing_curves_and_bright_motion_scale() {
    assert_eq!(effective_duration_ms(280.0, true, false, false), 280.0);
    assert_eq!(effective_duration_ms(280.0, true, true, false), 202.0);
    assert_eq!(effective_duration_ms(280.0, false, false, false), 0.0);
    assert_eq!(effective_duration_ms(280.0, true, false, true), 0.0);

    assert_eq!(cubic_bezier_ease(0.0, DISCOVER_BEZIER), 0.0);
    assert_eq!(cubic_bezier_ease(1.0, DISCOVER_BEZIER), 1.0);
    let q1 = cubic_bezier_ease(0.25, DISCOVER_BEZIER);
    let mid = cubic_bezier_ease(0.5, DISCOVER_BEZIER);
    assert!(approx_eq(q1, 0.779_131_2, 1.0e-4));
    assert!(approx_eq(mid, 0.954_809_4, 1.0e-4));
    assert!(approx_eq(cubic_bezier_ease(0.5, ROUND_BTN_BEZIER), 0.965_982_6, 1.0e-4));
    assert!(approx_eq(ease_out_cubic(0.5), 0.875, 1.0e-5));
    assert_eq!(EasingKind::Linear.apply(0.4), 0.4);
}

#[test]
fn recommendation_transition_fades_out_swaps_and_fades_in() {
    let mut tr = RecommendationTransition::new();
    // Non-empty -> fade out 100ms before swap.
    assert!(!tr.begin(true, true, 0.0, true, false, false));
    assert_eq!(tr.phase(), RecommendationTransitionPhase::FadingOut);
    assert!(tr.is_running());

    let (swap, running) = tr.advance(50.0, true, true, false, false);
    assert!(!swap && running);
    assert!(approx_eq(tr.opacity(), 0.5, 0.02));

    let (swap, running) = tr.advance(100.0, true, true, false, false);
    assert!(swap && running);
    assert_eq!(tr.phase(), RecommendationTransitionPhase::FadingIn);

    let (swap, running) = tr.advance(210.0, true, true, false, false);
    assert!(!swap && running);
    assert!(tr.opacity() > 0.6 && tr.opacity() < 1.0);

    let (swap, running) = tr.advance(320.0, true, true, false, false);
    assert!(!swap && !running);
    assert_eq!(tr.opacity(), 1.0);

    // Empty previous list swaps immediately (0ms fade out).
    assert!(tr.begin(false, true, 400.0, true, false, false));
    assert_eq!(tr.phase(), RecommendationTransitionPhase::FadingIn);
    let (_, running) = tr.advance(620.0, true, true, false, false);
    assert!(!running);

    // Hidden or reduced motion completes synchronously with no animation frame.
    assert!(tr.begin(true, false, 700.0, true, false, false));
    assert!(!tr.is_running());
    assert!(tr.begin(true, true, 700.0, true, false, true));
    assert!(!tr.is_running());
}

#[test]
fn charts_rapid_reversal_and_sparse_animator_pruning() {
    let mut model = DiscoverModel::new(Arc::new(sample_snapshot(1)));
    assert_eq!(model.charts_progress(), 0.0);
    assert!(!model.advance_animations(0.0));

    assert!(model.resolve_show_all_charts(1, 0.0).is_some());
    assert!(model.all_charts());
    assert!(model.advance_animations(140.0));
    let mid = model.charts_progress();
    assert!(mid > 0.5 && mid < 1.0);

    // Rapid reversal starts directly from `mid` without snapping to 1.0 or 0.0.
    assert!(model.resolve_back_from_charts(1, 140.0).is_some());
    assert!(!model.all_charts());
    assert!(approx_eq(model.charts_progress(), mid, 1.0e-4));
    assert!(model.advance_animations(200.0));
    assert!(model.charts_progress() < mid && model.charts_progress() > 0.0);
    assert!(!model.advance_animations(500.0));
    assert_eq!(model.charts_progress(), 0.0);

    // CollectionCard press animation + sparse cleanup.
    let rec_id = col_id("wy", DiscoverCollectionKind::Playlist, "pl-0");
    model.set_card_pressed(DiscoverCollectionOrigin::Recommendation, rec_id.clone(), true, 0.0);
    assert!(model.advance_animations(50.0));
    let s = model.card_scale(DiscoverCollectionOrigin::Recommendation, &rec_id);
    assert!(s < 1.0 && s > COLLECTION_CARD_PRESS_SCALE);
    assert!(!model.advance_animations(120.0));
    assert_eq!(model.card_scale(DiscoverCollectionOrigin::Recommendation, &rec_id), COLLECTION_CARD_PRESS_SCALE);
    model.set_card_pressed(DiscoverCollectionOrigin::Recommendation, rec_id.clone(), false, 120.0);
    assert!(!model.advance_animations(250.0));
    assert_eq!(model.card_scale(DiscoverCollectionOrigin::Recommendation, &rec_id), 1.0);

    // RoundIconButton and UiButton settle to rest with zero idle redraw.
    model.set_round_button_pointer(DiscoverControlKey::Refresh, Some(true), Some(true), 0.0);
    assert!(model.advance_animations(60.0));
    model.set_round_button_pointer(DiscoverControlKey::Refresh, Some(false), Some(false), 60.0);
    assert!(!model.advance_animations(300.0));
    assert_eq!(model.round_button_scale(&DiscoverControlKey::Refresh), 1.0);

    model.set_ui_button_pressed(DiscoverControlKey::ClearHistory, true, 0.0);
    assert!(model.advance_animations(50.0));
    model.set_ui_button_pressed(DiscoverControlKey::ClearHistory, false, 50.0);
    assert!(!model.advance_animations(300.0));
    assert_eq!(model.ui_button_scale(&DiscoverControlKey::ClearHistory), 1.0);
}

#[test]
fn reduced_motion_snaps_charts_and_recommendation_swap() {
    let mut snap = sample_snapshot(1);
    snap.motion.reduced_motion = true;
    let mut model = DiscoverModel::new(Arc::new(snap.clone()));

    model.resolve_show_all_charts(1, 0.0);
    assert_eq!(model.charts_progress(), 1.0);
    assert!(!model.advance_animations(0.0));

    snap.recommendations = Arc::from([make_rec("wy", "new-0", "新歌单", Some(99))]);
    model.sync_snapshot(Arc::new(snap), 10.0);
    assert!(!model.is_recommendation_transition_running());
    assert_eq!(model.displayed_recommendations().len(), 1);
    assert_eq!(model.displayed_recommendations()[0].id.id, "new-0");
}

// ---------------------------------------------------------------------------
// 4. Generation-scoped navigation/scroll restore & resize clamping
// ---------------------------------------------------------------------------

#[test]
fn navigation_and_persisted_scroll_restore_clamp_and_reject_stale_generation() {
    let mut model = DiscoverModel::new(Arc::new(sample_snapshot(5)));
    assert_eq!(model.displayed_recommendations().len(), 12);
    assert_eq!(model.visible_chart_previews().len(), CHART_PREVIEW_MAX_COUNT);

    let saved = DiscoverNavigationState {
        generation: 5,
        all_charts: true,
        scroll_y: 99_999.0,
        charts_scroll_x: 99_999.0,
        daily_scroll_x: 99_999.0,
    };
    assert!(model.restore_navigation_state(&saved));
    // Navigation restore snaps charts_progress with zero animation.
    assert!(model.all_charts());
    assert_eq!(model.charts_progress(), 1.0);
    assert!(!model.advance_animations(0.0));

    let vl = model.vertical_layout();
    assert!(approx_eq(model.scroll_y(), vl.max_scroll_y, 1.0e-3));
    let cg = model.chart_grid_geometry();
    assert!(approx_eq(model.charts_scroll_x(), cg.max_scroll_x, 1.0e-3));
    let expected_daily_max = (daily_content_width(20) - scroll_content_width(1120.0)).max(0.0);
    assert!(approx_eq(model.daily_scroll_x(), expected_daily_max, 1.0e-3));

    // Stale generation is rejected outright.
    let stale = DiscoverNavigationState { generation: 4, ..saved };
    assert!(!model.restore_navigation_state(&stale));
    assert!(!model.queue_persisted_scroll_restore(&stale));

    // Disabling remember_scroll_position blocks persisted restore while allowing nav restore.
    let mut snap = sample_snapshot(5);
    snap.remember_scroll_position = false;
    model.sync_snapshot(Arc::new(snap), 20.0);
    assert!(!model.queue_persisted_scroll_restore(&saved));
    assert!(model.restore_navigation_state(&saved));

    // Expanding viewport clamps scroll offsets down cleanly.
    assert!(model.set_viewport_size(2560.0, 1600.0));
    assert!(model.charts_scroll_x() <= model.chart_grid_geometry().max_scroll_x);
    assert_eq!(
        clamp_scroll_offset(500.0, 300.0, 400.0),
        0.0
    );

    // Changing generation resets scroll, chart view, and pending restores.
    assert!(model.sync_snapshot(Arc::new(sample_snapshot(6)), 30.0));
    assert!(!model.all_charts());
    assert_eq!(model.scroll_y(), 0.0);
    assert_eq!(model.charts_scroll_x(), 0.0);
    assert_eq!(model.daily_scroll_x(), 0.0);
}

// ---------------------------------------------------------------------------
// 5. Structured identity disambiguation, transition gating & unavailable states
// ---------------------------------------------------------------------------

#[test]
fn same_title_different_id_and_domain_never_collide() {
    let mut snap = sample_snapshot(10);
    snap.recommendations = Arc::from([
        make_rec("wy", "id-a", "同名歌单", Some(10)),
        make_rec("wy", "id-b", "同名歌单", Some(20)),
        DiscoverCollectionItem::new(
            col_id("kw", DiscoverCollectionKind::Playlist, "id-a"),
            "同名歌单",
            "",
            Some(30),
            None,
        ),
    ]);
    snap.daily_tracks = Arc::from([
        make_track("bili", "BV1", Some("1"), "同名曲目", "UP", "分P专辑", Some(60_000)),
        make_track("bili", "BV1", Some("2"), "同名曲目", "UP", "分P专辑", Some(90_000)),
    ]);
    let model = DiscoverModel::new(Arc::new(snap));

    let ev_b = model
        .resolve_collection_activation(
            &col_id("wy", DiscoverCollectionKind::Playlist, "id-b"),
            DiscoverCollectionOrigin::Recommendation,
            10,
        )
        .unwrap();
    let DiscoverEvent::CollectionActivated { item_id, .. } = ev_b else {
        panic!("expected CollectionActivated");
    };
    assert_eq!(item_id.provider.as_str(), "wy");
    assert_eq!(item_id.id, "id-b");

    // Different kind (Album vs Playlist) with identical raw id does not match.
    assert!(
        model
            .resolve_collection_activation(
                &col_id("wy", DiscoverCollectionKind::Album, "id-a"),
                DiscoverCollectionOrigin::Recommendation,
                10,
            )
            .is_none()
    );

    // Multi-part track sub_id disambiguates row index cleanly.
    let ev_p2 = model
        .resolve_track_activation(
            &trk_id("bili", "BV1", Some("2")),
            &DiscoverTrackContext::DailyRecommendations,
            10,
        )
        .unwrap();
    assert_eq!(
        ev_p2,
        DiscoverEvent::TrackActivated {
            track_id: trk_id("bili", "BV1", Some("2")),
            row_index: 1,
            context: DiscoverTrackContext::DailyRecommendations,
            generation: 10,
        }
    );
}

#[test]
fn transition_panel_stale_generation_and_unavailable_guards() {
    let mut snap = sample_snapshot(1);
    let mut model = DiscoverModel::new(Arc::new(snap.clone()));

    // Preview tracks activate only while preview panel is active (!all_charts).
    let preview_ctx = DiscoverTrackContext::ChartPreview {
        chart_id: col_id("wy", DiscoverCollectionKind::Chart, "ch-0"),
    };
    assert!(
        model
            .resolve_track_activation(&trk_id("wy", "t-1", None), &preview_ctx, 1)
            .is_some()
    );
    assert!(
        model
            .resolve_collection_activation(
                &col_id("wy", DiscoverCollectionKind::Chart, "ch-0"),
                DiscoverCollectionOrigin::AllCharts,
                1,
            )
            .is_none()
    );
    assert!(model.resolve_show_all_charts(1, 0.0).is_some());
    assert!(
        model
            .resolve_track_activation(&trk_id("wy", "t-1", None), &preview_ctx, 1)
            .is_none()
    );
    assert!(
        model
            .resolve_collection_activation(
                &col_id("wy", DiscoverCollectionKind::Chart, "ch-0"),
                DiscoverCollectionOrigin::AllCharts,
                1,
            )
            .is_some()
    );
    assert!(model.resolve_back_from_charts(1, 10.0).is_some());
    assert!(!model.advance_animations(400.0));

    // Wheel is ignored on hidden all-charts panel.
    assert!(!model.apply_charts_wheel(0.0, -100.0, 0.0, 0.0));
    assert!(model.apply_daily_wheel(0.0, -100.0, 0.0, 0.0));
    assert_eq!(model.daily_scroll_x(), 100.0);

    // Recommendation swap blocks clicks mid-transition.
    snap.recommendations = Arc::from([make_rec("wy", "swap-1", "新", Some(1))]);
    model.sync_snapshot(Arc::new(snap.clone()), 500.0);
    assert!(model.is_recommendation_transition_running());
    assert!(
        model
            .resolve_collection_activation(
                &col_id("wy", DiscoverCollectionKind::Playlist, "pl-0"),
                DiscoverCollectionOrigin::Recommendation,
                1,
            )
            .is_none()
    );
    // Mid-flight data update swaps directly to the latest payload after fade-out completes.
    snap.recommendations = Arc::from([make_rec("wy", "swap-2", "最新", Some(2))]);
    model.sync_snapshot(Arc::new(snap.clone()), 540.0);
    assert!(!model.advance_animations(900.0));
    assert_eq!(model.displayed_recommendations()[0].id.id, "swap-2");

    // Stale generation is blocked on every event variant.
    assert!(model.resolve_refresh(99).is_none());
    assert!(model.resolve_show_all_charts(99, 900.0).is_none());
    assert!(model.resolve_back_from_charts(99, 900.0).is_none());
    assert!(model.resolve_history_request("周杰伦", 99).is_none());
    assert!(model.resolve_clear_history(99).is_none());
    assert!(
        model
            .resolve_track_command(
                DiscoverTrackCommand::Favorite,
                &trk_id("wy", "t-1", None),
                &preview_ctx,
                99,
            )
            .is_none()
    );
}

#[test]
fn busy_empty_unavailable_and_local_track_rules() {
    let mut empty = DiscoverSnapshot {
        generation: 2,
        locale: DiscoverLocale::Chinese,
        home_busy: true,
        recommendations_status: DiscoverSectionStatus::Unavailable {
            reason: Some("未接入推荐服务".to_owned()),
        },
        charts_status: DiscoverSectionStatus::Unavailable {
            reason: Some("未接入榜单服务".to_owned()),
        },
        daily_status: DiscoverSectionStatus::Unavailable {
            reason: Some("未接入每日推荐".to_owned()),
        },
        ..DiscoverSnapshot::default()
    };
    let mut model = DiscoverModel::new(Arc::new(empty.clone()));
    assert_eq!(model.recommendations_empty_text().as_deref(), Some("正在加载推荐歌单…"));
    assert_eq!(model.charts_empty_text(), "正在加载榜单…");
    assert_eq!(model.daily_empty_text().as_deref(), Some("正在加载每日推荐…"));
    assert!(model.resolve_refresh(2).is_none());
    assert!(model.resolve_clear_history(2).is_none());

    // Once idle, host unavailable reasons show verbatim instead of fake data.
    empty.home_busy = false;
    empty.home_error = Some("服务暂不可用\u{0000}".to_owned());
    let mut local_track = make_track("local", "loc-1", None, "本地测试", "歌手", "专辑", Some(120_000));
    local_track.is_local = true;
    local_track.artwork = Some(DiscoverArtworkToken::new("   ", 256));
    empty.daily_tracks = Arc::from([local_track.clone()]);
    model.sync_snapshot(Arc::new(empty), 10.0);

    assert_eq!(model.recommendations_empty_text().as_deref(), Some("未接入推荐服务"));
    assert_eq!(model.charts_empty_text(), "未接入榜单服务");
    assert_eq!(model.home_error_text().as_deref(), Some("服务暂不可用"));
    assert!(local_track.active_artwork_key().is_none());
    assert!(
        model
            .resolve_track_command(
                DiscoverTrackCommand::Download,
                &trk_id("local", "loc-1", None),
                &DiscoverTrackContext::DailyRecommendations,
                2,
            )
            .is_none()
    );
    assert!(
        model
            .resolve_track_command(
                DiscoverTrackCommand::Favorite,
                &trk_id("local", "loc-1", None),
                &DiscoverTrackContext::DailyRecommendations,
                2,
            )
            .is_some()
    );
}
