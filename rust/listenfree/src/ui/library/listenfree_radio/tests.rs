//! Standalone unit tests for ListenFree's original `RadioPage.qml` pure
//! layout, palette, virtualization, wheel, scroll clamping, animation curves,
//! podcast return memory, identity isolation, and strict event validation.
//!
//! Compiled and executed offline with `rustc --edition=2024 --test -D warnings`.

use std::{collections::HashSet, sync::Arc};

use super::layout::{
    BACK_BUTTON_SIZE, CARD_BASE_BG_ALPHA, CARD_COVER_RADIUS, CARD_COVER_SIZE, CARD_COVER_X,
    CARD_FAVORITE_RIGHT_MARGIN, CARD_FAVORITE_SIZE, CARD_RADIUS, CARD_TEXT_RIGHT_RESERVE,
    CARD_TEXT_X, CATEGORIES_HEIGHT, CATEGORY_PILL_HEIGHT, CATEGORY_PILL_RADIUS,
    CATEGORY_PILL_SPACING, FAVORITES_BUTTON_HEIGHT, FAVORITES_BUTTON_RADIUS, FILTERS_GAP_TOP,
    FILTERS_HEIGHT, FOOTER_BUTTON_HEIGHT, FOOTER_BUTTON_RADIUS, FOOTER_DISABLED_OPACITY,
    FOOTER_HEIGHT, LIST_BOTTOM_MARGIN, MODE_TAB_BEZIER, MODE_TAB_CELL_HEIGHT, MODE_TAB_CELL_WIDTH,
    MODE_TAB_OUTER_PADDING, MODE_TAB_RADIUS, MODE_TAB_SLIDE_DURATION_MS, MODE_TAB_TOTAL_HEIGHT,
    MODE_TAB_TOTAL_WIDTH, PAGE_MARGIN_X, PLACEHOLDER_BG_RGB, PLACEHOLDER_GLYPH_MAX_SIZE,
    PLACEHOLDER_GLYPH_RGBA, PROGRAM_CELL_HEIGHT, PROGRAM_ROW_HEIGHT, REFRESH_BUTTON_SIZE,
    ROUND_BTN_BEZIER, ROUND_BTN_HOVER_SCALE, ROUND_BTN_PRESS_SCALE, ROUND_BTN_SCALE_MS,
    RadioPalette, SOURCE_COLOR_DURATION_MS, SOURCE_SLOT_HEIGHT, SOURCE_SLOT_RADIUS,
    SOURCE_SLOT_WEIGHT_IDLE, SOURCE_SLOT_WEIGHT_SELECTED, SOURCE_WEIGHT_BEZIER,
    SOURCE_WEIGHT_DURATION_MS, SOURCES_HEIGHT, SOURCES_INNER_MARGIN, SOURCES_RADIUS,
    SOURCES_WIDTH_INSET, SOURCES_Y, STATION_CELL_HEIGHT, STATION_COLUMN_BREAKPOINT,
    STATUS_FONT_SIZE, STATUS_GAP_TOP, STATUS_HEIGHT, STATUS_X, THUMBNAIL_SOURCE_PIXEL_SIZE,
    TITLE_FONT_SIZE, UI_BTN_PRESS_SCALE, cell_rect, clamp_filter_title_width, clamp_scroll_offset,
    compute_page_layout, compute_program_row_metrics, compute_source_slot_rects,
    compute_visible_window, cubic_bezier_ease, effective_duration_ms, grid_columns,
    horizontal_wheel_scroll, lerp_rgba, list_content_height, placeholder_glyph_size,
    resolve_source_pixel_size, row_item_range, source_text_width, total_scroll_height,
};
use super::model::{
    PROVIDERS, RadioArtworkToken, RadioCapabilities, RadioCategory, RadioControlKey, RadioEvent,
    RadioItemId, RadioItemKind, RadioLocale, RadioMode, RadioModel, RadioMotion, RadioMotionStyle,
    RadioPodcastHeader, RadioProvider, RadioRow, RadioSnapshot, RadioTheme, RadioViewport,
    format_duration, normalize_filter_text, sanitize_single_line_text,
};

fn approx_eq(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

fn make_station(provider: RadioProvider, id: &str, title: &str) -> RadioRow {
    let mut row = RadioRow::station(RadioItemId::station(provider, id), title);
    row.artist = "Demo Broadcaster".to_owned();
    row.codec = "AAC".to_owned();
    row.bitrate_kbps = 192;
    row.artwork = Some(RadioArtworkToken::new(format!("art:{}:{id}", provider.as_str())));
    row
}

fn make_podcast(id: &str, title: &str, count: u32) -> RadioRow {
    let mut row = RadioRow::podcast(RadioItemId::podcast(id), title, count);
    row.artist = "Demo Host".to_owned();
    row.artwork = Some(RadioArtworkToken::new(format!("art:pod:{id}")));
    row
}

fn make_program(pod_id: &str, prog_id: &str, title: &str, duration_ms: u64) -> RadioRow {
    let mut row = RadioRow::program(
        RadioItemId::program(pod_id, prog_id),
        title,
        Some(duration_ms),
    );
    row.artist = "Demo DJ".to_owned();
    row.album = "Demo Show".to_owned();
    row.artwork = Some(RadioArtworkToken::new(format!("art:prog:{pod_id}:{prog_id}")));
    row
}

fn base_categories_rb() -> Arc<[RadioCategory]> {
    Arc::from([
        RadioCategory::new("", "全部地区"),
        RadioCategory::new("CN", "中国"),
        RadioCategory::new("JP", "日本"),
        RadioCategory::new("US", "美国"),
        RadioCategory::new("GB", "英国"),
    ])
}

fn base_categories_wy() -> Arc<[RadioCategory]> {
    Arc::from([
        RadioCategory::new("0", "全部分类"),
        RadioCategory::new("100", "音乐"),
        RadioCategory::new("200", "资讯"),
    ])
}

fn sample_snapshot(generation: u64, provider: RadioProvider) -> RadioSnapshot {
    let rows: Vec<RadioRow> = (0..30)
        .map(|i| make_station(provider, &format!("st-{i}"), &format!("电台 {i}")))
        .collect();
    RadioSnapshot {
        generation,
        provider,
        mode: RadioMode::Broadcast,
        active_podcast: None,
        filter_text: String::new(),
        categories: match provider {
            RadioProvider::RadioBrowser => base_categories_rb(),
            RadioProvider::Netease => base_categories_wy(),
            RadioProvider::Icecast => Arc::from([]),
        },
        selected_category: String::new(),
        favorites_only: false,
        favorites_revision: 1,
        favorite_keys: HashSet::new(),
        current_item_id: None,
        rows: Arc::from(rows),
        page: 1,
        has_more: true,
        total: Some(120),
        busy: false,
        error: None,
        locale: RadioLocale::Chinese,
        theme: RadioTheme::default(),
        motion: RadioMotion::default(),
        remember_scroll: true,
        viewport: Some(RadioViewport::new(1280.0, 800.0, 1.5)),
        capabilities: RadioCapabilities::default(),
    }
}

#[test]
fn qml_exact_geometry_and_column_breakpoints() {
    assert_eq!(
        PROVIDERS,
        [
            RadioProvider::Icecast,
            RadioProvider::RadioBrowser,
            RadioProvider::Netease
        ]
    );

    // Sources bar: x24 y14 w=parent-48 h72 r22; inner margin 4 => slot h64 r18.
    let pl = compute_page_layout(1280.0, 800.0, true, false);
    assert_eq!(pl.sources.x, PAGE_MARGIN_X);
    assert_eq!(pl.sources.y, SOURCES_Y);
    assert_eq!(pl.sources.width, 1280.0 - SOURCES_WIDTH_INSET);
    assert_eq!(pl.sources.height, SOURCES_HEIGHT);
    assert_eq!(SOURCES_RADIUS, 22.0);
    assert_eq!(SOURCE_SLOT_HEIGHT, 64.0);
    assert_eq!(SOURCE_SLOT_RADIUS, 18.0);
    assert_eq!(SOURCES_INNER_MARGIN, 4.0);
    assert_eq!(SOURCE_SLOT_WEIGHT_IDLE, 1.0);
    assert_eq!(SOURCE_SLOT_WEIGHT_SELECTED, 2.0);
    assert_eq!(RadioItemKind::Station.as_str(), "station");
    assert_eq!(RadioItemKind::Podcast.as_str(), "podcast");
    assert_eq!(RadioItemKind::Program.as_str(), "program");

    // Filters bar: y=14+72+18=104 h36, title 20px capped at min(260, 40%).
    assert_eq!(pl.filters.y, SOURCES_Y + SOURCES_HEIGHT + FILTERS_GAP_TOP);
    assert_eq!(pl.filters.height, FILTERS_HEIGHT);
    assert_eq!(TITLE_FONT_SIZE, 20.0);
    assert_eq!(clamp_filter_title_width(400.0, 1000.0), 260.0);
    assert_eq!(clamp_filter_title_width(400.0, 500.0), 200.0);
    assert_eq!(clamp_filter_title_width(120.0, 1000.0), 120.0);
    assert_eq!(BACK_BUTTON_SIZE, 36.0);
    assert_eq!(FAVORITES_BUTTON_HEIGHT, 36.0);
    assert_eq!(FAVORITES_BUTTON_RADIUS, 18.0);
    assert_eq!(REFRESH_BUTTON_SIZE, 36.0);

    // NetEase SegmentedTabBar: 52x28 cell, outer padding 3, total 110x34, r17.
    assert_eq!(MODE_TAB_CELL_WIDTH, 52.0);
    assert_eq!(MODE_TAB_CELL_HEIGHT, 28.0);
    assert_eq!(MODE_TAB_OUTER_PADDING, 3.0);
    assert_eq!(MODE_TAB_TOTAL_WIDTH, 110.0);
    assert_eq!(MODE_TAB_TOTAL_HEIGHT, 34.0);
    assert_eq!(MODE_TAB_RADIUS, 17.0);

    // Categories strip: 30px height, 15px radius, 6px spacing.
    assert_eq!(pl.categories.height, CATEGORIES_HEIGHT);
    assert_eq!(CATEGORY_PILL_HEIGHT, 30.0);
    assert_eq!(CATEGORY_PILL_RADIUS, 15.0);
    assert_eq!(CATEGORY_PILL_SPACING, 6.0);

    // Status line & list offsets match RadioPage.qml:122, 131.
    assert_eq!(pl.status.x, STATUS_X);
    assert_eq!(pl.status.y, pl.categories.bottom() + STATUS_GAP_TOP);
    assert_eq!(pl.status.height, STATUS_HEIGHT);
    assert_eq!(STATUS_FONT_SIZE, 11.0);
    assert_eq!(pl.list.y, pl.status.bottom() + 8.0);

    // Hidden categories collapse to height 0 (status shifts up by 30px).
    let pl_no_cats = compute_page_layout(1280.0, 800.0, false, false);
    assert_eq!(pl_no_cats.categories.height, 0.0);
    assert_eq!(pl_no_cats.status.y, pl.status.y - CATEGORIES_HEIGHT);

    // Exact column breakpoints: 360 / 720 / 1080 and programs=1 always.
    assert_eq!(STATION_COLUMN_BREAKPOINT, 360.0);
    assert_eq!(grid_columns(0.0, false), 1);
    assert_eq!(grid_columns(359.9, false), 1);
    assert_eq!(grid_columns(360.0, false), 1);
    assert_eq!(grid_columns(719.9, false), 1);
    assert_eq!(grid_columns(720.0, false), 2);
    assert_eq!(grid_columns(1079.9, false), 2);
    assert_eq!(grid_columns(1080.0, false), 3);
    assert_eq!(grid_columns(1440.0, false), 4);
    assert_eq!(grid_columns(1440.0, true), 1);
    assert_eq!(grid_columns(1080.0, true), 1);

    // Multi-column card margins (right 10, bottom 8) vs single-column (right 0, bottom 8).
    let p720 = compute_page_layout(720.0 + 48.0, 800.0, false, false);
    assert_eq!(p720.columns, 2);
    assert_eq!(p720.cell_width, 360.0);
    assert_eq!(p720.cell_height, STATION_CELL_HEIGHT);
    assert_eq!(p720.card_width, 350.0);
    assert_eq!(p720.card_height, 90.0);

    let p1080 = compute_page_layout(1080.0 + 48.0, 900.0, false, false);
    assert_eq!(p1080.columns, 3);
    assert_eq!(p1080.cell_width, 360.0);
    assert_eq!(p1080.card_width, 350.0);

    let p_prog = compute_page_layout(1080.0 + 48.0, 900.0, false, true);
    assert_eq!(p_prog.columns, 1);
    assert_eq!(p_prog.cell_width, 1080.0);
    assert_eq!(p_prog.cell_height, PROGRAM_CELL_HEIGHT);
    assert_eq!(p_prog.card_width, 1080.0);
    assert_eq!(p_prog.card_height, PROGRAM_ROW_HEIGHT);

    // Card metrics & footer & bottom margin.
    assert_eq!(CARD_RADIUS, 14.0);
    assert_eq!(CARD_COVER_X, 10.0);
    assert_eq!(CARD_COVER_SIZE, 64.0);
    assert_eq!(CARD_COVER_RADIUS, 10.0);
    assert_eq!(CARD_TEXT_X, 86.0);
    assert_eq!(CARD_TEXT_RIGHT_RESERVE, 48.0);
    assert_eq!(CARD_FAVORITE_SIZE, 30.0);
    assert_eq!(CARD_FAVORITE_RIGHT_MARGIN, 9.0);
    assert_eq!(FOOTER_HEIGHT, 58.0);
    assert_eq!(FOOTER_BUTTON_HEIGHT, 34.0);
    assert_eq!(FOOTER_BUTTON_RADIUS, 17.0);
    assert_eq!(FOOTER_DISABLED_OPACITY, 0.4);
    assert_eq!(LIST_BOTTOM_MARGIN, 102.0);
    assert_eq!(CARD_BASE_BG_ALPHA, 9);

    // Program SongRow compact breakpoint (< 620).
    let normal_row = compute_program_row_metrics(900.0);
    assert!(!normal_row.compact);
    assert_eq!(normal_row.number_width, 38.0);
    assert_eq!(normal_row.cover_size, 40.0);
    assert!(normal_row.album_width > 0.0);
    assert_eq!(normal_row.time_width, 58.0);
    let compact_row = compute_program_row_metrics(619.0);
    assert!(compact_row.compact);
    assert_eq!(compact_row.number_width, 28.0);
    assert_eq!(compact_row.cover_size, 34.0);
    assert_eq!(compact_row.album_width, 0.0);
    assert_eq!(compact_row.time_width, 38.0);
    assert!(source_text_width(10.0) == 0.0);
}

#[test]
fn palette_and_artwork_tier_scaling() {
    let light = RadioPalette::from_flags(false, false, None);
    assert_eq!(light.placeholder_bg_rgb, PLACEHOLDER_BG_RGB);
    assert_eq!(light.placeholder_glyph_rgba, PLACEHOLDER_GLYPH_RGBA);
    assert_eq!(light.canvas_text_rgb, 0x20_26_2B);
    assert_eq!(light.tab_selected_rgba, 0xF7_F8_FA_D9);
    assert_eq!(light.sources_glass_tint_rgba, 0xF2_F4_F6_29);

    let dark = RadioPalette::from_flags(true, true, Some(0x11_22_33));
    assert_eq!(dark.canvas_text_rgb, 0xF9_FB_FF);
    assert_eq!(dark.tab_selected_rgba, 0x43_4F_59_D4);
    assert_eq!(dark.sources_glass_tint_rgba, 0x20_26_2C_1F);
    assert_eq!(dark.accent_rgb, 0x11_22_33);

    // Light chrome over dark artwork canvas keeps text contrast on canvasDark while tabSelected tracks darkMode.
    let mixed = RadioPalette::from_flags(false, true, None);
    assert_eq!(mixed.canvas_text_rgb, 0xF9_FB_FF);
    assert_eq!(mixed.text_primary_rgb, 0x20_26_2B);
    assert_eq!(mixed.tab_selected_rgba, 0xF7_F8_FA_D9);

    // Card bg precedence: current > hovered > base (alpha 0.035 => 9).
    assert_eq!(light.card_bg(true, true), light.canvas_selected_rgba);
    assert_eq!(light.card_bg(false, true), light.canvas_hover_rgba);
    assert_eq!(light.card_bg(false, false), light.card_base_bg_rgba);
    assert_eq!(light.card_base_bg_rgba & 0xFF, 9);

    // Decode size scales with DPR and caps at 2400.
    assert_eq!(resolve_source_pixel_size(THUMBNAIL_SOURCE_PIXEL_SIZE, 1.0), 64);
    assert_eq!(resolve_source_pixel_size(THUMBNAIL_SOURCE_PIXEL_SIZE, 1.5), 96);
    assert_eq!(resolve_source_pixel_size(THUMBNAIL_SOURCE_PIXEL_SIZE, 2.0), 128);
    assert_eq!(resolve_source_pixel_size(2000, 2.0), 2400);
    assert_eq!(placeholder_glyph_size(64.0), PLACEHOLDER_GLYPH_MAX_SIZE);
    assert_eq!(placeholder_glyph_size(40.0), 20.0);
}

#[test]
fn slot_weight_animation_rapid_reversal_and_reduced_motion() {
    let mut snap = sample_snapshot(1, RadioProvider::Icecast);
    let mut model = RadioModel::new(Arc::new(snap.clone()));

    // Initial weights: [2, 1, 1] -> widths [50%, 25%, 25%].
    assert_eq!(model.slot_weights(), [2.0, 1.0, 1.0]);
    let initial_rects = compute_source_slot_rects(1008.0, model.slot_weights());
    assert!(approx_eq(initial_rects[0].width, 500.0, 0.01));
    assert!(approx_eq(initial_rects[1].width, 250.0, 0.01));
    assert!(approx_eq(initial_rects[2].width, 250.0, 0.01));
    assert!(!model.has_active_animations());

    // Switch Icecast -> NetEase at t=0.
    snap.provider = RadioProvider::Netease;
    snap.generation = 2;
    model.sync_snapshot(Arc::new(snap.clone()), 0.0);
    assert!(model.has_active_animations());

    // Advance halfway (130ms of 260ms): bezier [.32,.72,0,1] accelerates fast early.
    assert!(model.advance_animations(130.0));
    let mid_w = model.slot_weights();
    assert!(mid_w[0] < 1.5 && mid_w[0] > 1.0);
    assert!(mid_w[2] > 1.5 && mid_w[2] < 2.0);
    assert!(approx_eq(mid_w[0] + mid_w[1] + mid_w[2], 4.0, 0.001));
    let expected_ease = cubic_bezier_ease(0.5, SOURCE_WEIGHT_BEZIER);
    assert!(approx_eq(mid_w[2], 1.0 + expected_ease, 0.002));

    // Rapid reversal mid-flight back to RadioBrowser at t=130ms.
    let w2_before_rev = mid_w[2];
    snap.provider = RadioProvider::RadioBrowser;
    snap.generation = 3;
    model.sync_snapshot(Arc::new(snap.clone()), 130.0);
    let w_after_rev = model.slot_weights();
    assert!(approx_eq(w_after_rev[2], w2_before_rev, 0.001));

    // Slot rects always fill exact inner width (zero overflow/gap even on 3-way mid-flight retarget).
    assert!(model.advance_animations(200.0));
    let mid3 = compute_source_slot_rects(1008.0, model.slot_weights());
    let sum_w: f32 = mid3.iter().map(|r| r.width).sum();
    assert!(approx_eq(sum_w, 1000.0, 0.05));

    // After 260ms completes, animations settle cleanly => zero idle redraws.
    assert!(!model.advance_animations(130.0 + SOURCE_WEIGHT_DURATION_MS as f64 + 1.0));
    assert!(!model.has_active_animations());
    assert_eq!(model.slot_weights(), [1.0, 2.0, 1.0]);

    // Check color transition curve and Bright motion scale (0.72).
    assert_eq!(effective_duration_ms(SOURCE_COLOR_DURATION_MS, true, false, 1.0), 150.0);
    assert_eq!(
        effective_duration_ms(
            SOURCE_WEIGHT_DURATION_MS,
            true,
            false,
            RadioMotionStyle::Bright.scale()
        ),
        (260.0_f32 * 0.72).round()
    );
    assert_eq!(effective_duration_ms(260.0, false, false, 1.0), 0.0);
    assert_eq!(effective_duration_ms(260.0, true, true, 1.0), 0.0);
    assert_eq!(lerp_rgba(0x00_00_00_00, 0xFF_FF_FF_FF, 0.5), 0x80_80_80_80);

    // Reduced motion snaps slot weight & mode tab immediately with 0 active animations.
    snap.motion = RadioMotion {
        enabled: true,
        style: RadioMotionStyle::Elegant,
        reduce_motion: true,
    };
    snap.provider = RadioProvider::Netease;
    snap.mode = RadioMode::Podcast;
    snap.generation = 4;
    model.sync_snapshot(Arc::new(snap), 500.0);
    assert!(!model.has_active_animations());
    assert_eq!(model.slot_weights(), [1.0, 1.0, 2.0]);
    assert_eq!(model.mode_tab_indicator_x(), MODE_TAB_CELL_WIDTH);

    // Verify mode tab bezier and round button bezier endpoints and monotonicity.
    assert!(cubic_bezier_ease(0.25, MODE_TAB_BEZIER) < 0.25);
    assert!(cubic_bezier_ease(0.75, MODE_TAB_BEZIER) > 0.75);
    assert!(cubic_bezier_ease(0.2, ROUND_BTN_BEZIER) > 0.5);

    // Button press/hover scales settle cleanly.
    let mut active_snap = sample_snapshot(10, RadioProvider::Icecast);
    let mut m2 = RadioModel::new(Arc::new(active_snap.clone()));
    assert!(m2.set_control_state(
        RadioControlKey::FavoritesToggle,
        Some(true),
        Some(true),
        false,
        0.0
    ));
    assert!(m2.has_active_animations());
    m2.advance_animations(200.0);
    assert!(approx_eq(
        m2.control_scale(RadioControlKey::FavoritesToggle),
        UI_BTN_PRESS_SCALE,
        0.001
    ));
    assert!(m2.set_favorite_btn_state("fav-1".to_owned(), Some(true), None, 200.0));
    m2.advance_animations(200.0 + ROUND_BTN_SCALE_MS as f64 + 1.0);
    assert!(approx_eq(
        m2.favorite_btn_scale("fav-1"),
        ROUND_BTN_HOVER_SCALE,
        0.001
    ));
    assert!(m2.set_favorite_btn_state("fav-1".to_owned(), None, Some(true), 400.0));
    m2.advance_animations(400.0 + ROUND_BTN_SCALE_MS as f64 + 1.0);
    assert!(approx_eq(
        m2.favorite_btn_scale("fav-1"),
        ROUND_BTN_PRESS_SCALE,
        0.001
    ));
    active_snap.mode = RadioMode::Podcast;
    active_snap.provider = RadioProvider::Netease;
    active_snap.generation = 11;
    m2.sync_snapshot(Arc::new(active_snap), 600.0);
    assert!(m2.advance_animations(600.0 + MODE_TAB_SLIDE_DURATION_MS as f64 * 0.5));
    // At 221ms mode tab has settled, while 260ms slot-weight transition is still running.
    assert!(m2.advance_animations(600.0 + MODE_TAB_SLIDE_DURATION_MS as f64 + 1.0));
    assert_eq!(m2.mode_tab_indicator_x(), MODE_TAB_CELL_WIDTH);
    assert!(!m2.advance_animations(600.0 + SOURCE_WEIGHT_DURATION_MS as f64 + 1.0));
    assert!(!m2.has_active_animations());
}

#[test]
fn broadcast_podcast_program_modes_and_copy() {
    let mut snap = sample_snapshot(1, RadioProvider::Netease);
    snap.mode = RadioMode::Broadcast;
    let mut model = RadioModel::new(Arc::new(snap.clone()));

    assert!(!model.is_podcasts());
    assert!(!model.is_programs());
    assert!(model.mode_tabs_visible());
    assert!(model.categories_visible());
    assert_eq!(model.header_title(), "正在广播");
    assert_eq!(model.status_text(), "共 120 个 · 点击收听，收藏喜欢的声音");
    assert!(model.is_category_selected("0"));

    // Switch to Podcast list: categories hidden, title/status update.
    snap.mode = RadioMode::Podcast;
    snap.rows = Arc::from([make_podcast("pod-1", "深夜电台", 42)]);
    snap.total = Some(1);
    snap.generation = 2;
    model.sync_snapshot(Arc::new(snap.clone()), 10.0);
    assert!(model.is_podcasts());
    assert!(!model.is_programs());
    assert!(model.mode_tabs_visible());
    assert!(!model.categories_visible());
    assert_eq!(model.header_title(), "播客精选");
    assert_eq!(model.status_text(), "共 1 个 · 打开播客浏览节目");
    assert_eq!(
        snap.rows[0].station_meta(false, RadioLocale::Chinese),
        "42 个节目"
    );

    // Open podcast programs: mode tabs hidden, categories hidden, single column, podcast title.
    let pod_id = RadioItemId::podcast("pod-1");
    snap.active_podcast = Some(RadioPodcastHeader::new(pod_id.clone(), "深夜电台"));
    snap.rows = Arc::from([make_program("pod-1", "ep-1", "第1期", 185_000)]);
    snap.total = Some(42);
    snap.generation = 3;
    model.sync_snapshot(Arc::new(snap.clone()), 20.0);
    assert!(model.is_programs());
    assert!(!model.is_podcasts());
    assert!(!model.mode_tabs_visible());
    assert!(!model.categories_visible());
    assert_eq!(model.header_title(), "深夜电台");
    assert_eq!(model.status_text(), "共 42 个 · 选择节目开始播放");
    assert_eq!(model.page_layout().columns, 1);
    assert_eq!(format_duration(snap.rows[0].duration_ms, None), "3:05");

    // Favorites-only exits programs view (`radio_service.cpp:40`) and hides footer/pagination.
    snap.favorites_only = true;
    snap.has_more = true;
    snap.page = 3;
    snap.generation = 4;
    model.sync_snapshot(Arc::new(snap.clone()), 30.0);
    assert!(!model.is_programs());
    assert_eq!(model.header_title(), "收藏的电台");
    assert_eq!(model.effective_page(), 1);
    assert!(!model.effective_has_more());
    assert!(!model.footer_visible());

    // Busy, error, and empty states follow RadioPage.qml:124, 196 precedence.
    snap.busy = true;
    snap.error = Some("网络超时".to_owned());
    snap.rows = Arc::from([]);
    snap.generation = 5;
    model.sync_snapshot(Arc::new(snap.clone()), 40.0);
    assert_eq!(model.status_text(), "正在加载电台…");
    assert_eq!(model.empty_state_text(), None);

    snap.busy = false;
    snap.generation = 6;
    model.sync_snapshot(Arc::new(snap.clone()), 50.0);
    assert_eq!(model.status_text(), "网络超时");
    assert_eq!(model.empty_state_text(), Some("暂时无法加载，点击右上角重试"));

    snap.error = None;
    snap.generation = 7;
    model.sync_snapshot(Arc::new(snap.clone()), 60.0);
    assert_eq!(
        model.empty_state_text(),
        Some("点击电台旁的爱心，将它收藏在这里")
    );

    snap.favorites_only = false;
    snap.locale = RadioLocale::English;
    snap.total = None;
    snap.generation = 8;
    model.sync_snapshot(Arc::new(snap.clone()), 70.0);
    assert_eq!(
        model.empty_state_text(),
        Some("No stations found. Try another keyword.")
    );
    assert_eq!(model.status_text(), "Select an episode to play");

    // Current station meta & fallback subtitle.
    let mut st = RadioRow::station(RadioItemId::station(RadioProvider::Icecast, "x"), "Jazz");
    assert_eq!(st.station_subtitle(RadioLocale::Chinese), "网络广播");
    assert_eq!(st.station_meta(true, RadioLocale::Chinese), "正在收听 · 直播");
    st.tags = "ambient".to_owned();
    st.codec = "MP3".to_owned();
    st.bitrate_kbps = 128;
    assert_eq!(st.station_subtitle(RadioLocale::Chinese), "ambient");
    assert_eq!(
        st.station_meta(true, RadioLocale::Chinese),
        "正在收听 · MP3 · 128 kbps"
    );
    assert_eq!(
        normalize_filter_text("  hello\n\tworld  "),
        "hello world"
    );
    assert_eq!(
        normalize_filter_text(&"a".repeat(200)).chars().count(),
        160
    );
    assert_eq!(sanitize_single_line_text("a\x07b\nc"), "a b c");
}

#[test]
fn virtualization_bounds_and_scroll_podcast_return_clamping() {
    // 10,000 station rows at 1080px list width (3 cols, cell_h 98) => 3334 rows.
    let pl = compute_page_layout(1080.0 + 48.0, 900.0, false, false);
    assert_eq!(pl.columns, 3);
    assert!(pl.list.height > 600.0 && pl.list.height < 800.0);

    let win_top = compute_visible_window(0.0, &pl, 10_000, true);
    assert_eq!(win_top.visible_rows.start, 0);
    assert!(win_top.prefetch_rows.len() <= 20);
    assert!(!win_top.footer_visible);

    let mid_y = 1500.0 * STATION_CELL_HEIGHT;
    let win_mid = compute_visible_window(mid_y, &pl, 10_000, true);
    assert!(win_mid.prefetch_rows.start < win_mid.visible_rows.start);
    assert!(win_mid.prefetch_rows.end > win_mid.visible_rows.end);
    assert!(win_mid.prefetch_rows.len() <= 28);
    assert!(!win_mid.footer_visible);

    let ch = list_content_height(10_000, 3, STATION_CELL_HEIGHT, true);
    let max_y = (ch + LIST_BOTTOM_MARGIN - pl.list.height).max(0.0);
    assert!(approx_eq(
        clamp_scroll_offset(999_999.0, ch, pl.list.height),
        max_y,
        0.01
    ));
    assert_eq!(clamp_scroll_offset(-40.0, ch, pl.list.height), 0.0);
    assert_eq!(clamp_scroll_offset(f32::NAN, ch, pl.list.height), 0.0);

    let win_bot = compute_visible_window(max_y, &pl, 10_000, true);
    assert!(win_bot.footer_visible);
    assert_eq!(win_bot.prefetch_rows.end, 3334);
    assert_eq!(total_scroll_height(3, 3, STATION_CELL_HEIGHT, false), 98.0 + 102.0);
    assert_eq!(row_item_range(3333, 10_000, 3), 9999..10_000);
    assert!(cell_rect(&pl, 10_000, 10_000).is_none());

    // Wheel conversion: Pixels direct, Lines * 50 * 0.8 = 40px/line.
    assert_eq!(horizontal_wheel_scroll(-30.0, 0.0, 0.0, 0.0), 30.0);
    assert_eq!(horizontal_wheel_scroll(0.0, -25.0, 0.0, 0.0), 25.0);
    assert_eq!(horizontal_wheel_scroll(0.0, 0.0, 0.0, -2.0), 80.0);

    // Podcast open -> scroll -> close restores originating podcast list scroll offset & clamps.
    let mut snap = sample_snapshot(1, RadioProvider::Netease);
    snap.mode = RadioMode::Podcast;
    snap.categories = Arc::from([]);
    snap.rows = Arc::from(
        (0..60)
            .map(|i| make_podcast(&format!("pod-{i}"), &format!("播客 {i}"), 10))
            .collect::<Vec<_>>(),
    );
    snap.viewport = Some(RadioViewport::new(1080.0 + 48.0, 600.0, 1.0));
    let mut model = RadioModel::new(Arc::new(snap.clone()));
    let saved_origin_y = model.set_scroll_y(420.0);
    assert!(approx_eq(saved_origin_y, 420.0, 0.1));

    // Save navigation state and verify stale rejection.
    let nav_pod = model.save_navigation_state();

    // Open pod-5 -> resets scroll to 0.
    snap.active_podcast = Some(RadioPodcastHeader::new(
        RadioItemId::podcast("pod-5"),
        "播客 5",
    ));
    snap.rows = Arc::from(
        (0..40)
            .map(|i| make_program("pod-5", &format!("ep-{i}"), &format!("Ep {i}"), 120_000))
            .collect::<Vec<_>>(),
    );
    snap.generation = 2;
    assert!(model.sync_snapshot(Arc::new(snap.clone()), 100.0));
    assert_eq!(model.scroll_y(), 0.0);
    assert!(!model.restore_navigation_state(&nav_pod)); // stale generation rejected

    // Close podcast back to shorter list -> restored scroll clamps safely to new max.
    snap.active_podcast = None;
    snap.rows = Arc::from(
        (0..9)
            .map(|i| make_podcast(&format!("pod-{i}"), &format!("播客 {i}"), 10))
            .collect::<Vec<_>>(),
    );
    snap.generation = 3;
    assert!(model.sync_snapshot(Arc::new(snap.clone()), 200.0));
    let pl_after = model.page_layout();
    let expected_max = model.clamp_scroll_for_layout(&pl_after, 420.0);
    assert!(approx_eq(model.scroll_y(), expected_max, 0.1));
    assert!(model.scroll_y() < 420.0);

    // Turning remember_scroll off zeroes scroll and blocks persisted restore.
    snap.remember_scroll = false;
    snap.generation = 4;
    model.sync_snapshot(Arc::new(snap), 300.0);
    assert_eq!(model.scroll_y(), 0.0);
    let nav_now = model.save_navigation_state();
    assert!(!model.queue_persisted_scroll_restore(&nav_now));
}

#[test]
fn identity_isolation_and_strict_event_guards() {
    // Same numeric ID "42" across all providers and kinds must never collide.
    let ic = RadioItemId::station(RadioProvider::Icecast, "42");
    let rb = RadioItemId::station(RadioProvider::RadioBrowser, "42");
    let wy_br = RadioItemId::station(RadioProvider::Netease, "42");
    let wy_pod = RadioItemId::podcast("42");
    let wy_ep = RadioItemId::program("42", "42");

    let keys: HashSet<_> = [ic, rb, wy_br, wy_pod, wy_ep]
        .iter()
        .map(RadioItemId::canonical_key)
        .collect();
    assert_eq!(keys.len(), 5);

    // Mismatched provider/source_tag or missing podcast_id is rejected as invalid.
    assert!(
        !RadioItemId::station(RadioProvider::Icecast, "1")
            .with_source_tag("radiobrowser")
            .is_valid()
    );
    assert!(!RadioItemId::program("", "ep-1").is_valid());
    assert!(!RadioItemId::station(RadioProvider::Icecast, "   ").is_valid());

    // Icecast hides categories and mode tabs; rejects mismatched events & stale generations.
    let mut ic_snap = sample_snapshot(10, RadioProvider::Icecast);
    ic_snap.categories = base_categories_rb(); // even if host supplies stray categories
    let model = RadioModel::new(Arc::new(ic_snap.clone()));
    assert!(!model.categories_visible());
    assert!(!model.mode_tabs_visible());
    assert_eq!(model.resolve_provider_selected(RadioProvider::Icecast, 10), None);
    assert_eq!(model.resolve_provider_selected(RadioProvider::Netease, 9), None); // stale gen
    assert_eq!(
        model.resolve_provider_selected(RadioProvider::Netease, 10),
        Some(RadioEvent::ProviderSelected {
            provider: RadioProvider::Netease,
            filter_text: String::new(),
            generation: 10
        })
    );
    assert_eq!(model.resolve_mode_selected(RadioMode::Podcast, 10), None);
    assert_eq!(model.resolve_category_selected("CN", 10), None);
    assert_eq!(model.resolve_podcast_closed(10), None);

    // Cross-provider activation & PlayNext in station mode rejected.
    let rb_id = RadioItemId::station(RadioProvider::RadioBrowser, "st-0");
    let ic_id = ic_snap.rows[0].id.clone();
    assert_eq!(model.resolve_station_activated(&rb_id, 10), None);
    assert_eq!(model.resolve_play_next(&ic_id, 10), None);
    assert_eq!(
        model.resolve_station_activated(&ic_id, 10),
        Some(RadioEvent::StationActivated {
            station_id: ic_id.clone(),
            generation: 10
        })
    );
    assert_eq!(
        model.resolve_track_favorite(&ic_id, 10),
        Some(RadioEvent::TrackFavorite {
            item_id: ic_id,
            next_favorite: true,
            generation: 10
        })
    );

    // Pagination guards: rejects when busy, page < 1, current page, or !has_more forward.
    ic_snap.busy = true;
    let busy_model = RadioModel::new(Arc::new(ic_snap.clone()));
    assert_eq!(busy_model.resolve_page_requested(2, 10), None);
    ic_snap.busy = false;
    ic_snap.page = 2;
    ic_snap.has_more = false;
    let p2_model = RadioModel::new(Arc::new(ic_snap.clone()));
    assert_eq!(p2_model.resolve_page_requested(0, 10), None);
    assert_eq!(p2_model.resolve_page_requested(2, 10), None);
    assert_eq!(p2_model.resolve_page_requested(3, 10), None);
    assert_eq!(
        p2_model.resolve_page_requested(1, 10),
        Some(RadioEvent::PageRequested {
            page: 1,
            generation: 10
        })
    );

    // Category selection validates existence & non-current.
    let rb_snap = sample_snapshot(20, RadioProvider::RadioBrowser);
    let rb_model = RadioModel::new(Arc::new(rb_snap));
    assert_eq!(rb_model.resolve_category_selected("", 20), None); // already selected
    assert_eq!(rb_model.resolve_category_selected("ZZ", 20), None); // unknown
    assert_eq!(
        rb_model.resolve_category_selected("JP", 20),
        Some(RadioEvent::CategorySelected {
            category_id: "JP".to_owned(),
            generation: 20
        })
    );

    // Program mode strictly validates podcast_id match & allows PlayNext + PodcastClosed.
    let mut prog_snap = sample_snapshot(30, RadioProvider::Netease);
    prog_snap.mode = RadioMode::Podcast;
    let pod_id = RadioItemId::podcast("pod-A");
    prog_snap.active_podcast = Some(RadioPodcastHeader::new(pod_id.clone(), "Podcast A"));
    let ep_ok = make_program("pod-A", "ep-1", "Episode 1", 90_000);
    let ep_wrong_pod = RadioItemId::program("pod-B", "ep-1");
    prog_snap.rows = Arc::from([ep_ok.clone()]);
    let prog_model = RadioModel::new(Arc::new(prog_snap.clone()));
    assert_eq!(prog_model.resolve_station_activated(&ep_ok.id, 30), None);
    assert_eq!(prog_model.resolve_program_activated(&ep_wrong_pod, 30), None);
    assert_eq!(
        prog_model.resolve_program_activated(&ep_ok.id, 30),
        Some(RadioEvent::ProgramActivated {
            program_id: ep_ok.id.clone(),
            podcast_id: pod_id.clone(),
            generation: 30
        })
    );
    assert_eq!(
        prog_model.resolve_play_next(&ep_ok.id, 30),
        Some(RadioEvent::PlayNext {
            item_id: ep_ok.id.clone(),
            podcast_id: Some(pod_id.clone()),
            generation: 30
        })
    );
    assert_eq!(
        prog_model.resolve_podcast_closed(30),
        Some(RadioEvent::PodcastClosed {
            podcast_id: pod_id,
            generation: 30
        })
    );

    // Disabled capabilities suppress every corresponding event.
    prog_snap.capabilities = RadioCapabilities {
        allow_provider_select: false,
        allow_mode_select: false,
        allow_category_select: false,
        allow_favorites_toggle: false,
        allow_refresh: false,
        allow_pagination: false,
        allow_podcast_open: false,
        allow_podcast_close: false,
        allow_station_activate: false,
        allow_program_activate: false,
        allow_favorite: false,
        allow_play_next: false,
        allow_filter_change: false,
    };
    let locked = RadioModel::new(Arc::new(prog_snap));
    assert_eq!(locked.resolve_refresh(30), None);
    assert_eq!(locked.resolve_favorites_toggled(30), None);
    assert_eq!(locked.resolve_podcast_closed(30), None);
    assert_eq!(locked.resolve_program_activated(&ep_ok.id, 30), None);
    assert_eq!(locked.resolve_play_next(&ep_ok.id, 30), None);
    assert_eq!(locked.resolve_track_favorite(&ep_ok.id, 30), None);
    assert_eq!(locked.resolve_filter_changed("jazz", 30), None);
}

#[test]
fn delimited_ids_do_not_collide_and_unavailable_playback_is_honest() {
    let a=RadioItemId::program("a:b","c");
    let b=RadioItemId::program("a","b:c");
    assert_ne!(a.canonical_key(),b.canonical_key());
    assert!(!RadioItemId::podcast("12").with_source_tag("netease-program").is_valid());
    let mut snapshot=sample_snapshot(1,RadioProvider::Icecast);
    snapshot.capabilities.allow_station_activate=false;
    let model=RadioModel::new(Arc::new(snapshot));
    assert!(model.status_text().contains("音频播放尚未接入"));
}
