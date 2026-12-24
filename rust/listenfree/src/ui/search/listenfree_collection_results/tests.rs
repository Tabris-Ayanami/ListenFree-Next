//! Standalone unit tests for ListenFree's original `SearchPage` collection
//! results grid (`model` + `layout`).
//!
//! Compiled and executed with `rustc --edition=2024 --test -D warnings`.

use std::sync::Arc;

use super::layout::{
    CELL_EXTRA_HEIGHT, CollectionPalette, DEFAULT_SOURCE_PIXEL_SIZE, EMPTY_SPACING,
    EMPTY_SUBTITLE_FONT_SIZE, EMPTY_TITLE_FONT_SIZE, FOOTER_TOTAL_HEIGHT, GRID_CACHE_BUFFER_PX,
    GRID_HORIZONTAL_INSET, GRID_WIDTH_PADDING, GRID_X, GRID_Y, INTERACTION_DURATION_BASE_MS,
    MAX_COLUMNS, MIN_COLUMNS, PLACEHOLDER_BG_RGB, PLACEHOLDER_GLYPH_MAX_SIZE,
    PLACEHOLDER_GLYPH_RGBA, SCALE_HOVER, SCALE_PRESSED, SCALE_REST, SCROLL_SAVE_DEBOUNCE_MS,
    TILE_HEIGHT_EXTRA, TILE_INSET_X, TILE_INSET_Y, TILE_SUBTITLE_FONT_SIZE, TILE_SUBTITLE_OFFSET_Y,
    TILE_TITLE_FONT_SIZE, TILE_TITLE_OFFSET_Y, TILE_WIDTH_LOSS, artwork_pixels_for_tile,
    artwork_rect, cell_rect, column_count, compute_collection_grid_layout,
    compute_collection_grid_layout_for_grid_size, compute_visible_window, ease_out_cubic,
    effective_duration_ms, items_content_height, resolve_source_pixel_size, row_count,
    row_item_range, scaled_tile_metrics, tile_corner_radius, tile_rect, total_content_height,
};
use super::model::{
    CollectionArtwork, CollectionCategory, CollectionDatasetId, CollectionDatasetKey,
    CollectionItem, CollectionItemId, CollectionKind, CollectionLocale, CollectionMotion,
    CollectionResultsEvent, CollectionResultsModel, CollectionResultsSnapshot,
    CollectionScrollState, CollectionTheme, PROVIDER_BILI, PROVIDER_KG, PROVIDER_KW, PROVIDER_MG,
    PROVIDER_TX, PROVIDER_WY, ProviderId, TEXT_EMPTY_HINT_EN, TEXT_EMPTY_HINT_ZH,
    resolve_empty_state,
};

fn approx_eq(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

fn make_dataset(
    query: &str,
    platform: &str,
    category: CollectionCategory,
    page: u32,
    generation: u64,
) -> CollectionDatasetId {
    CollectionDatasetId::new(
        CollectionDatasetKey::new(query, ProviderId::new(platform), category, page),
        generation,
    )
}

fn make_item(
    provider: &str,
    kind: CollectionKind,
    id: &str,
    title: &str,
    subtitle: &str,
    artwork: Option<&str>,
) -> CollectionItem {
    CollectionItem::new(
        CollectionItemId::new(ProviderId::new(provider), kind, id),
        title,
        subtitle,
        artwork.map(CollectionArtwork::new),
    )
}

fn make_synthetic_items(count: usize, kind: CollectionKind) -> Arc<[CollectionItem]> {
    let items: Vec<CollectionItem> = (0..count)
        .map(|i| {
            make_item(
                PROVIDER_KW,
                kind,
                &format!("synthetic-{i}"),
                &format!("合成标题 {i}"),
                &format!("Synthetic subtitle {i}"),
                (i % 2 == 0).then_some("tok:synthetic"),
            )
        })
        .collect();
    Arc::from(items)
}

fn make_snapshot(
    dataset: CollectionDatasetId,
    results: Arc<[CollectionItem]>,
    busy: bool,
    sanitized_error: Option<&str>,
    locale: CollectionLocale,
) -> Arc<CollectionResultsSnapshot> {
    Arc::new(CollectionResultsSnapshot {
        dataset,
        results,
        viewport: None,
        busy,
        sanitized_error: sanitized_error.map(str::to_string),
        locale,
        theme: CollectionTheme::default(),
        motion: CollectionMotion::default(),
        remember_scroll_position: true,
        footer_height: FOOTER_TOTAL_HEIGHT,
    })
}

#[test]
fn qml_constants_and_palette_tokens_match_pinned_reference() {
    assert_eq!(GRID_X, 8.0);
    assert_eq!(GRID_Y, 58.0);
    assert_eq!(GRID_HORIZONTAL_INSET, 8.0);
    assert_eq!(GRID_WIDTH_PADDING, 16.0);
    assert_eq!(GRID_CACHE_BUFFER_PX, 120.0);
    assert_eq!(MIN_COLUMNS, 3);
    assert_eq!(MAX_COLUMNS, 5);
    assert!(approx_eq(TILE_INSET_X, 14.0 / 3.0, 1.0e-6));
    assert_eq!(TILE_INSET_Y, 2.0);
    assert!(approx_eq(TILE_WIDTH_LOSS, 28.0 / 3.0, 1.0e-6));
    assert_eq!(CELL_EXTRA_HEIGHT, 54.0);
    assert_eq!(TILE_HEIGHT_EXTRA, 43.0);
    assert_eq!(TILE_TITLE_OFFSET_Y, 7.0);
    assert_eq!(TILE_SUBTITLE_OFFSET_Y, 26.0);
    assert_eq!(TILE_TITLE_FONT_SIZE, 13.0);
    assert_eq!(TILE_SUBTITLE_FONT_SIZE, 10.0);
    assert_eq!(DEFAULT_SOURCE_PIXEL_SIZE, 320);
    assert_eq!(PLACEHOLDER_BG_RGB, 0x85_97_A5);
    assert_eq!(PLACEHOLDER_GLYPH_RGBA, 0xFF_FF_FF_E0);
    assert_eq!(PLACEHOLDER_GLYPH_MAX_SIZE, 30.0);
    assert_eq!(EMPTY_SPACING, 8.0);
    assert_eq!(EMPTY_TITLE_FONT_SIZE, 16.0);
    assert_eq!(EMPTY_SUBTITLE_FONT_SIZE, 12.0);
    assert_eq!(FOOTER_TOTAL_HEIGHT, 166.0);
    assert_eq!(SCALE_REST, 1.0);
    assert_eq!(SCALE_HOVER, 1.025);
    assert_eq!(SCALE_PRESSED, 0.96);
    assert_eq!(INTERACTION_DURATION_BASE_MS, 150.0);
    assert_eq!(SCROLL_SAVE_DEBOUNCE_MS, 250);

    let light = CollectionPalette::for_theme(false, false);
    assert_eq!(light.canvas_text_rgb, 0x20_26_2B);
    assert_eq!(light.canvas_secondary_rgb, 0x4E_58_64);
    assert_eq!(light.placeholder_bg_rgb, 0x85_97_A5);
    assert_eq!(light.placeholder_glyph_rgba, 0xFF_FF_FF_E0);

    // Light chrome over dark artwork keeps light canvas text (`canvasDark`).
    let dark_canvas = CollectionPalette::for_theme(false, true);
    assert_eq!(dark_canvas.canvas_text_rgb, 0xF9_FB_FF);
    assert_eq!(dark_canvas.canvas_secondary_rgb, 0xD4_DC_E5);
}

#[test]
fn column_breakpoints_and_400_800_1440_geometry() {
    // Exact 3/4/5 column boundaries on grid_width = width - 16.
    assert_eq!(column_count(0.0), 3);
    assert_eq!(column_count(-100.0), 3);
    assert_eq!(column_count(f32::NAN), 3);
    assert_eq!(column_count(434.99), 3);
    assert_eq!(column_count(435.0), 3);
    assert_eq!(column_count(579.99), 3);
    assert_eq!(column_count(580.0), 4);
    assert_eq!(column_count(724.99), 4);
    assert_eq!(column_count(725.0), 5);
    assert_eq!(column_count(1424.0), 5);
    assert_eq!(column_count(2560.0), 5);

    let l400 = compute_collection_grid_layout(400.0, 600.0);
    assert_eq!(l400.grid_x, 8.0);
    assert_eq!(l400.grid_y, 58.0);
    assert_eq!(l400.grid_width, 384.0);
    assert_eq!(l400.grid_height, 542.0);
    assert_eq!(l400.columns, 3);
    assert!(approx_eq(l400.cell_width, 128.0, 1.0e-4));
    assert!(approx_eq(l400.tile_size, 128.0 - 28.0 / 3.0, 1.0e-4));
    assert!(approx_eq(l400.cell_height, l400.tile_size + 54.0, 1.0e-4));
    assert!(approx_eq(l400.tile_height, l400.tile_size + 43.0, 1.0e-4));
    assert!(approx_eq(
        l400.corner_radius,
        tile_corner_radius(l400.tile_size),
        1.0e-5
    ));
    assert_eq!(l400.placeholder_glyph_size, 30.0);

    // Intermediate 4-column viewport (grid_width = 640 => page_width = 656).
    let l656 = compute_collection_grid_layout(656.0, 700.0);
    assert_eq!(l656.columns, 4);
    assert!(approx_eq(l656.cell_width, 160.0, 1.0e-4));
    assert!(approx_eq(l656.tile_size, 160.0 - 28.0 / 3.0, 1.0e-4));
    assert!(approx_eq(l656.cell_height, l656.tile_size + 54.0, 1.0e-4));

    let l800 = compute_collection_grid_layout(800.0, 600.0);
    assert_eq!(l800.grid_width, 784.0);
    assert_eq!(l800.columns, 5);
    assert!(approx_eq(l800.cell_width, 156.8, 1.0e-4));
    assert!(approx_eq(l800.tile_size, 156.8 - 28.0 / 3.0, 1.0e-4));
    assert!(approx_eq(
        l800.cell_height,
        156.8 - 28.0 / 3.0 + 54.0,
        1.0e-4
    ));

    let l1440 = compute_collection_grid_layout(1440.0, 900.0);
    assert_eq!(l1440.grid_width, 1424.0);
    assert_eq!(l1440.grid_height, 842.0);
    assert_eq!(l1440.columns, 5);
    assert!(approx_eq(l1440.cell_width, 284.8, 1.0e-4));
    assert!(approx_eq(l1440.tile_size, 284.8 - 28.0 / 3.0, 1.0e-4));
    assert!(approx_eq(
        l1440.corner_radius,
        l1440.tile_size / 10.0,
        1.0e-4
    ));
    assert_eq!(
        compute_collection_grid_layout_for_grid_size(l1440.grid_width, l1440.grid_height),
        l1440
    );

    // Degenerate zero-sized layout stays finite and non-negative.
    let l0 = compute_collection_grid_layout(0.0, 0.0);
    assert_eq!(l0.columns, 3);
    assert_eq!(l0.grid_width, 0.0);
    assert_eq!(l0.grid_height, 0.0);
    assert_eq!(l0.tile_size, 0.0);
    assert_eq!(l0.cell_height, 54.0);
    assert_eq!(l0.placeholder_glyph_size, 0.0);

    // Artwork decode hints stay unscaled and capped at 2400.
    assert_eq!(resolve_source_pixel_size(0, 1.0), 320);
    assert_eq!(resolve_source_pixel_size(0, 1.5), 480);
    assert_eq!(resolve_source_pixel_size(0, 2.0), 640);
    assert_eq!(resolve_source_pixel_size(320, 2.0), 320);
    assert_eq!(resolve_source_pixel_size(5000, 1.0), 2400);
    assert_eq!(artwork_pixels_for_tile(132.0, 1.0), 320);
    assert_eq!(artwork_pixels_for_tile(275.0, 1.5), 480);
    assert_eq!(artwork_pixels_for_tile(64.0, 1.0), 64);
}

#[test]
fn virtualization_covers_zero_one_many_and_ten_thousand_rows() {
    let layout = compute_collection_grid_layout(800.0, 600.0); // 5 cols, cell_h ~ 201.47, grid_h = 542
    assert_eq!(layout.columns, 5);

    // 0 items: empty row ranges, footer sits at y=0 and is visible.
    assert_eq!(row_count(0, layout.columns), 0);
    assert_eq!(row_item_range(0, 0, layout.columns), 0..0);
    assert_eq!(items_content_height(0, &layout), 0.0);
    assert_eq!(total_content_height(0, &layout, FOOTER_TOTAL_HEIGHT), 166.0);
    assert_eq!(cell_rect(&layout, 0, 0), None);
    let w0 = compute_visible_window(&layout, 0, 0.0, FOOTER_TOTAL_HEIGHT);
    assert_eq!(w0.paint_range, 0..0);
    assert_eq!(w0.prefetch_range, 0..0);
    assert!(w0.footer_visible);

    // 1 item: exact tile & cover rects in both grid and page coords.
    assert_eq!(row_count(1, layout.columns), 1);
    assert_eq!(row_item_range(0, 1, layout.columns), 0..1);
    let t0 = tile_rect(&layout, 0, 1).unwrap();
    assert!(approx_eq(t0.x, 14.0 / 3.0, 1.0e-5));
    assert_eq!(t0.y, 2.0);
    assert!(approx_eq(t0.width, layout.tile_size, 1.0e-5));
    assert!(approx_eq(t0.height, layout.tile_height, 1.0e-5));
    let a0_page = artwork_rect(&layout, 0, 1).unwrap().to_page_coords(&layout);
    assert!(approx_eq(a0_page.x, 8.0 + 14.0 / 3.0, 1.0e-5));
    assert_eq!(a0_page.y, 60.0);
    assert_eq!(tile_rect(&layout, 1, 1), None);

    // Multiple items (13 items => 3 rows: 0..5, 5..10, 10..13).
    assert_eq!(row_count(13, layout.columns), 3);
    assert_eq!(row_item_range(2, 13, layout.columns), 10..13);
    assert_eq!(row_item_range(3, 13, layout.columns), 13..13);
    let w13 = compute_visible_window(&layout, 13, 0.0, FOOTER_TOTAL_HEIGHT);
    assert_eq!(w13.paint_range, 0..3);
    assert_eq!(w13.prefetch_range, 0..3);
    assert!(w13.footer_visible);

    // 10,000 rows (50,000 items at 5 cols) stays strictly bounded in paint/prefetch.
    let huge_count = 50_000;
    assert_eq!(row_count(huge_count, layout.columns), 10_000);
    let total_h = total_content_height(huge_count, &layout, FOOTER_TOTAL_HEIGHT);
    let mid_scroll = 5_000.0 * layout.cell_height;
    let w_mid = compute_visible_window(&layout, huge_count, mid_scroll, FOOTER_TOTAL_HEIGHT);
    assert!(w_mid.paint_range.len() <= 5);
    assert!(w_mid.prefetch_range.len() <= 7);
    assert!(w_mid.prefetch_range.start <= w_mid.paint_range.start);
    assert!(w_mid.prefetch_range.end >= w_mid.paint_range.end);
    assert!(!w_mid.footer_visible);

    // At the very end, footer becomes visible and row indices never overflow.
    let bottom_scroll = (total_h - layout.grid_height).max(0.0);
    let w_end = compute_visible_window(&layout, huge_count, bottom_scroll, FOOTER_TOTAL_HEIGHT);
    assert_eq!(w_end.paint_range.end, 10_000);
    assert_eq!(w_end.prefetch_range.end, 10_000);
    assert!(w_end.footer_visible);
    assert!(w_end.prefetch_range.len() <= 7);

    // Zero viewport height paints nothing and reports no footer.
    let l_zero = compute_collection_grid_layout(800.0, 58.0);
    let wz = compute_visible_window(&l_zero, huge_count, 0.0, FOOTER_TOTAL_HEIGHT);
    assert_eq!(wz.paint_range, 0..0);
    assert_eq!(wz.prefetch_range, 0..0);
    assert!(!wz.footer_visible);

    // NaN / negative scroll safely clamp to 0.
    let w_nan = compute_visible_window(&layout, huge_count, f32::NAN, FOOTER_TOTAL_HEIGHT);
    let w_neg = compute_visible_window(&layout, huge_count, -500.0, FOOTER_TOTAL_HEIGHT);
    assert_eq!(w_nan, w_neg);
    assert_eq!(w_nan.paint_range.start, 0);
}

#[test]
fn structured_identities_prevent_colon_and_same_title_collisions() {
    // Dataset key never collides on colons.
    let d1 = make_dataset("a:b", "kw", CollectionCategory::Playlists, 1, 1);
    let d2 = make_dataset("a", "b:kw", CollectionCategory::Playlists, 1, 1);
    assert_ne!(d1.key, d2.key);
    assert_ne!(d1, d2);

    // Same title & subtitle across different provider, kind, and ID stay distinct.
    let i_kw_pl = make_item(
        PROVIDER_KW,
        CollectionKind::Playlist,
        "101",
        "同名集合",
        "相同副标题",
        None,
    );
    let i_wy_pl = make_item(
        PROVIDER_WY,
        CollectionKind::Playlist,
        "101",
        "同名集合",
        "相同副标题",
        Some("wy:pl:101"),
    );
    let i_kw_al = make_item(
        PROVIDER_KW,
        CollectionKind::Album,
        "101",
        "同名集合",
        "相同副标题",
        Some("  "),
    );
    let i_kw_pl_2 = make_item(
        PROVIDER_KW,
        CollectionKind::Playlist,
        "102",
        "同名集合",
        "相同副标题",
        Some("kw:pl:102"),
    );
    assert_eq!(i_kw_pl.active_artwork_key(), None);
    assert_eq!(i_wy_pl.active_artwork_key(), Some("wy:pl:101"));
    assert_eq!(i_kw_al.active_artwork_key(), None);

    // Delimiter characters inside provider/id remain collision-free in canonical keys.
    let delim_a = CollectionItemId::new(ProviderId::new("a|b"), CollectionKind::Album, "c");
    let delim_b = CollectionItemId::new(ProviderId::new("a"), CollectionKind::Album, "b|c");
    assert_ne!(delim_a, delim_b);
    assert_ne!(
        delim_a.canonical_element_key(0),
        delim_b.canonical_element_key(0)
    );

    // Duplicate exact IDs from a faulty host get disambiguated element keys.
    let ds = make_dataset("test", PROVIDER_KW, CollectionCategory::Playlists, 1, 7);
    let items: Arc<[CollectionItem]> = Arc::from([
        i_kw_pl.clone(),
        i_wy_pl.clone(),
        i_kw_al.clone(),
        i_kw_pl_2.clone(),
        i_kw_pl.clone(),
    ]);
    let model = CollectionResultsModel::new(make_snapshot(
        ds,
        items,
        false,
        None,
        CollectionLocale::Chinese,
    ));
    let k0 = &model.item_meta(0).unwrap().element_key;
    let k1 = &model.item_meta(1).unwrap().element_key;
    let k2 = &model.item_meta(2).unwrap().element_key;
    let k3 = &model.item_meta(3).unwrap().element_key;
    let k4 = &model.item_meta(4).unwrap().element_key;
    let unique = [k0, k1, k2, k3, k4]
        .into_iter()
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(unique.len(), 5);
    assert_eq!(model.item_meta(4).unwrap().occurrence, 1);
}

#[test]
fn empty_state_busy_error_footer_and_bilingual_copy_rules() {
    let empty: Arc<[CollectionItem]> = Arc::from([]);
    let one = make_synthetic_items(1, CollectionKind::Playlist);

    // 1. Songs category: grid, empty state, and footer all hidden.
    let ds_songs = make_dataset("晴天", PROVIDER_KW, CollectionCategory::Songs, 1, 1);
    let snap_songs = make_snapshot(
        ds_songs,
        empty.clone(),
        false,
        None,
        CollectionLocale::Chinese,
    );
    let model_songs = CollectionResultsModel::new(snap_songs.clone());
    assert!(!model_songs.is_grid_visible());
    assert!(!model_songs.should_show_footer());
    assert_eq!(
        model_songs.effective_footer_height(FOOTER_TOTAL_HEIGHT),
        0.0
    );
    assert_eq!(resolve_empty_state(&snap_songs), None);

    // 2. Blank/whitespace query: footer and empty state both hidden.
    let ds_blank = make_dataset("   ", PROVIDER_KW, CollectionCategory::Playlists, 1, 2);
    let snap_blank = make_snapshot(
        ds_blank,
        empty.clone(),
        false,
        Some("err"),
        CollectionLocale::Chinese,
    );
    let model_blank = CollectionResultsModel::new(snap_blank.clone());
    assert!(model_blank.is_grid_visible());
    assert!(!model_blank.has_online_query());
    assert!(!model_blank.should_show_footer());
    assert_eq!(
        model_blank.effective_footer_height(FOOTER_TOTAL_HEIGHT),
        0.0
    );
    assert_eq!(resolve_empty_state(&snap_blank), None);

    // 3. Active query + busy + empty: footer visible ("Searching…"), empty state hidden.
    let ds_pl = make_dataset("夜曲", PROVIDER_WY, CollectionCategory::Playlists, 1, 3);
    let snap_busy = make_snapshot(
        ds_pl.clone(),
        empty.clone(),
        true,
        None,
        CollectionLocale::Chinese,
    );
    let model_busy = CollectionResultsModel::new(snap_busy.clone());
    assert!(model_busy.should_show_footer());
    assert_eq!(
        model_busy.effective_footer_height(FOOTER_TOTAL_HEIGHT),
        166.0
    );
    assert_eq!(resolve_empty_state(&snap_busy), None);

    // 4. Active query + non-empty + not busy (even with error): empty state hidden, footer visible.
    let snap_nonempty = make_snapshot(
        ds_pl.clone(),
        one,
        false,
        Some("partial warning"),
        CollectionLocale::Chinese,
    );
    assert_eq!(resolve_empty_state(&snap_nonempty), None);

    // 5. Empty + not busy + no error: exact Chinese & English copy (curly quotes!).
    let snap_zh = make_snapshot(
        ds_pl.clone(),
        empty.clone(),
        false,
        Some("   "),
        CollectionLocale::Chinese,
    );
    let empty_zh = resolve_empty_state(&snap_zh).unwrap();
    assert_eq!(empty_zh.primary, "没有找到“夜曲”");
    assert_eq!(empty_zh.secondary, TEXT_EMPTY_HINT_ZH);
    assert!(!empty_zh.uses_error);

    let snap_en = make_snapshot(
        ds_pl.clone(),
        empty.clone(),
        false,
        None,
        CollectionLocale::English,
    );
    let empty_en = resolve_empty_state(&snap_en).unwrap();
    assert_eq!(empty_en.primary, "No results for “夜曲”");
    assert_eq!(empty_en.secondary, TEXT_EMPTY_HINT_EN);
    assert!(!empty_en.uses_error);

    // 6. Empty + not busy + sanitized error: error wins over fallback text, control chars stripped.
    let snap_err = make_snapshot(
        ds_pl,
        empty,
        false,
        Some("网络暂不可用\0\n请重试"),
        CollectionLocale::English,
    );
    let empty_err = resolve_empty_state(&snap_err).unwrap();
    assert_eq!(empty_err.primary, "网络暂不可用 请重试");
    assert_eq!(empty_err.secondary, TEXT_EMPTY_HINT_EN);
    assert!(empty_err.uses_error);

    // Bilibili playlist dataset is valid grid content.
    let ds_bili = make_dataset("合成", PROVIDER_BILI, CollectionCategory::Playlists, 1, 4);
    assert!(ds_bili.is_grid_visible());

    // Cover model convenience getters, provider constants, category parsing, and theme palette.
    assert_eq!(
        [
            PROVIDER_KW,
            PROVIDER_KG,
            PROVIDER_TX,
            PROVIDER_WY,
            PROVIDER_MG,
            PROVIDER_BILI
        ],
        ["kw", "kg", "tx", "wy", "mg", "bili"]
    );
    assert!(ProviderId::new("  ").is_empty());
    assert!(!ProviderId::new(PROVIDER_KW).is_empty());
    assert_eq!(CollectionCategory::Songs.id_str(), "songs");
    assert_eq!(CollectionCategory::Playlists.id_str(), "playlists");
    assert_eq!(CollectionCategory::Albums.id_str(), "albums");
    assert_eq!(
        CollectionCategory::from_id("albums"),
        Some(CollectionCategory::Albums)
    );
    assert_eq!(CollectionCategory::from_id("unknown"), None);
    let art = CollectionArtwork::new("tok:sized").with_source_pixel_size(480);
    assert_eq!(art.source_pixel_size, 480);
    assert_eq!(art.active_resource_key(), Some("tok:sized"));
    assert_eq!(
        CollectionTheme {
            dark_mode: false,
            canvas_dark: true
        }
        .palette(),
        CollectionPalette::for_theme(false, true)
    );
    let model_empty_zh = CollectionResultsModel::new(snap_zh);
    assert!(model_empty_zh.should_show_empty_state());
    assert_eq!(
        model_empty_zh.empty_state().unwrap().primary,
        "没有找到“夜曲”"
    );
    assert_eq!(model_empty_zh.dataset(), &model_empty_zh.snapshot().dataset);
    assert_eq!(
        model_empty_zh.palette(),
        CollectionPalette::for_theme(false, false)
    );
    let missing_id =
        CollectionItemId::new(ProviderId::new(PROVIDER_KW), CollectionKind::Album, "nope");
    assert!(!model_empty_zh.contains_item(&missing_id));
}

#[test]
fn scroll_reset_and_restore_only_apply_to_exact_dataset_identity() {
    let layout = compute_collection_grid_layout(800.0, 600.0); // grid_h = 542
    let ds_a_g1 = make_dataset("cat", PROVIDER_KW, CollectionCategory::Albums, 1, 1);
    let ds_a_g2 = make_dataset("cat", PROVIDER_KW, CollectionCategory::Albums, 1, 2);
    let ds_b = make_dataset("dog", PROVIDER_KW, CollectionCategory::Albums, 1, 1);
    let ds_page2 = make_dataset("cat", PROVIDER_KW, CollectionCategory::Albums, 2, 1);
    let ds_other_plat = make_dataset("cat", PROVIDER_WY, CollectionCategory::Albums, 1, 1);
    let ds_other_cat = make_dataset("cat", PROVIDER_KW, CollectionCategory::Playlists, 1, 1);

    let items_100 = make_synthetic_items(100, CollectionKind::Album); // 20 rows => ~4029px + 166px
    let mut model = CollectionResultsModel::new(make_snapshot(
        ds_a_g1.clone(),
        items_100.clone(),
        false,
        None,
        CollectionLocale::Chinese,
    ));

    // User scrolls to y = 500 within ds_a_g1.
    let applied = model.resolve_scroll_for_viewport(&layout, FOOTER_TOTAL_HEIGHT, 500.0, false);
    assert_eq!(applied, 500.0);
    let saved_a_g1 = model.save_scroll_state();
    assert_eq!(saved_a_g1.dataset, ds_a_g1);
    assert_eq!(saved_a_g1.scroll_y, 500.0);

    // Same dataset update (e.g., busy flips true -> false) preserves scroll.
    let reset = model.sync_snapshot(make_snapshot(
        ds_a_g1.clone(),
        items_100.clone(),
        true,
        None,
        CollectionLocale::Chinese,
    ));
    assert!(!reset);
    assert_eq!(model.scroll_y(), 500.0);

    // Changing query, platform, category, page, OR generation resets scroll to 0.
    for other in [&ds_a_g2, &ds_b, &ds_page2, &ds_other_plat, &ds_other_cat] {
        let mut m = CollectionResultsModel::new(make_snapshot(
            ds_a_g1.clone(),
            items_100.clone(),
            false,
            None,
            CollectionLocale::Chinese,
        ));
        m.resolve_scroll_for_viewport(&layout, FOOTER_TOTAL_HEIGHT, 420.0, false);
        let prev_rev = m.scroll_revision();
        assert!(m.sync_snapshot(make_snapshot(
            other.clone(),
            items_100.clone(),
            false,
            None,
            CollectionLocale::Chinese,
        )));
        assert_eq!(m.scroll_y(), 0.0);
        assert!(m.scroll_revision() > prev_rev);
        // Restoring stale saved state from ds_a_g1 MUST fail.
        assert!(!m.queue_persisted_scroll_restore(&saved_a_g1));
        assert!(!m.queue_navigation_scroll_restore(&saved_a_g1));
        assert!(!m.has_pending_restore());
    }

    // Async load restore: queued while busy & empty, stays pending until results arrive.
    let mut async_model = CollectionResultsModel::new(make_snapshot(
        ds_a_g1.clone(),
        Arc::from([]),
        true,
        None,
        CollectionLocale::Chinese,
    ));
    assert!(async_model.queue_persisted_scroll_restore(&saved_a_g1));
    assert!(async_model.has_pending_restore());
    // While busy & short, offset stays 0 and restore remains queued.
    assert_eq!(
        async_model.resolve_scroll_for_viewport(&layout, FOOTER_TOTAL_HEIGHT, 0.0, true),
        0.0
    );
    assert!(async_model.has_pending_restore());
    // Once results load under the exact same dataset, restore applies cleanly.
    assert!(!async_model.sync_snapshot(make_snapshot(
        ds_a_g1.clone(),
        items_100.clone(),
        false,
        None,
        CollectionLocale::Chinese,
    )));
    assert_eq!(
        async_model.resolve_scroll_for_viewport(&layout, FOOTER_TOTAL_HEIGHT, 0.0, false),
        500.0
    );
    assert!(!async_model.has_pending_restore());

    // Navigation restore clamps safely to max_offset when saved value exceeds content.
    let huge_saved = CollectionScrollState {
        dataset: ds_a_g1.clone(),
        scroll_y: 999_999.0,
    };
    let expected_max = total_content_height(100, &layout, FOOTER_TOTAL_HEIGHT) - layout.grid_height;
    assert!(async_model.queue_navigation_scroll_restore(&huge_saved));
    assert!(approx_eq(
        async_model.resolve_scroll_for_viewport(&layout, FOOTER_TOTAL_HEIGHT, 0.0, true),
        expected_max,
        0.01
    ));

    // User scrolling cancels a pending restore (`ScrollPosition.qml:46`).
    assert!(async_model.queue_navigation_scroll_restore(&saved_a_g1));
    assert!(async_model.has_pending_restore());
    let user_pos =
        async_model.resolve_scroll_for_viewport(&layout, FOOTER_TOTAL_HEIGHT, 120.0, false);
    assert_eq!(user_pos, 120.0);
    assert!(!async_model.has_pending_restore());

    // Disabling `remember_scroll_position` resets to 0 and rejects persisted restore.
    let mut no_remember =
        (*make_snapshot(ds_a_g1, items_100, false, None, CollectionLocale::Chinese)).clone();
    no_remember.remember_scroll_position = false;
    assert!(async_model.sync_snapshot(Arc::new(no_remember)));
    assert_eq!(async_model.scroll_y(), 0.0);
    assert!(!async_model.queue_persisted_scroll_restore(&saved_a_g1));
}

#[test]
fn motion_stops_at_idle_respects_reduced_motion_and_keeps_mid_animation_clicks_stable() {
    let ds = make_dataset("glass", PROVIDER_KW, CollectionCategory::Playlists, 1, 9);
    let items = make_synthetic_items(6, CollectionKind::Playlist);
    let id0 = items[0].id.clone();
    let id1 = items[1].id.clone();

    let mut model = CollectionResultsModel::new(make_snapshot(
        ds.clone(),
        items.clone(),
        false,
        None,
        CollectionLocale::Chinese,
    ));

    // Idle state requests zero animation frames and holds zero animators.
    assert!(!model.is_animating());
    assert_eq!(model.active_animator_count(), 0);
    assert!(!model.advance_animations(1000.0));

    // Hover starts a 150ms OutCubic transition to 1.025.
    assert!(model.set_tile_pointer(&id0, Some(true), None, 0.0));
    assert!(model.is_animating());
    assert!(model.advance_animations(75.0));
    let mid_hover = model.tile_scale(&id0);
    let expected_mid_hover = 1.0 + (SCALE_HOVER - 1.0) * ease_out_cubic(0.5);
    assert!(approx_eq(mid_hover, expected_mid_hover, 1.0e-4));

    // Clicking mid-animation emits CollectionActivated with exact identity & generation.
    assert_eq!(
        model.resolve_activation(&id0, &ds),
        Some(CollectionResultsEvent::CollectionActivated {
            item_id: id0.clone(),
            dataset_generation: 9,
        })
    );

    // Press while hovering targets 0.96 from current scale; scaled visual metrics stay centered.
    assert!(model.set_tile_pointer(&id0, None, Some(true), 75.0));
    let l800 = compute_collection_grid_layout(800.0, 600.0);
    assert!(model.advance_animations(150.0));
    let sm = scaled_tile_metrics(&l800, model.tile_scale(&id0));
    assert!(approx_eq(
        sm.visual_left + sm.visual_width * 0.5,
        l800.tile_size * 0.5,
        1.0e-4
    ));
    assert!(approx_eq(
        sm.visual_top + sm.visual_height * 0.5,
        l800.tile_height * 0.5,
        1.0e-4
    ));
    // Click during press transition still targets the exact same item.
    assert_eq!(
        model.resolve_activation(&id0, &ds),
        Some(CollectionResultsEvent::CollectionActivated {
            item_id: id0.clone(),
            dataset_generation: 9,
        })
    );

    // Finish press transition -> settles cleanly, zero extra frames requested.
    assert!(!model.advance_animations(250.0));
    assert_eq!(model.tile_scale(&id0), SCALE_PRESSED);
    assert!(!model.is_animating());

    // Leave tile -> clears pressed and animates back to rest, then prunes animator map.
    assert!(model.set_tile_pointer(&id0, Some(false), None, 300.0));
    assert!(!model.advance_animations(460.0));
    assert_eq!(model.tile_scale(&id0), SCALE_REST);
    assert!(!model.is_animating());
    assert_eq!(model.active_animator_count(), 0);

    // Reordering items inside the SAME dataset keeps motion bound to CollectionItemId.
    assert!(model.set_tile_pointer(&id0, Some(true), None, 500.0));
    let mut reordered: Vec<CollectionItem> = items.iter().cloned().collect();
    reordered.swap(0, 1);
    model.sync_snapshot(make_snapshot(
        ds.clone(),
        Arc::from(reordered),
        false,
        None,
        CollectionLocale::Chinese,
    ));
    assert_eq!(model.active_animator_count(), 1);
    assert!(!model.advance_animations(660.0));
    assert_eq!(model.tile_scale(&id0), SCALE_HOVER);
    assert_eq!(model.tile_scale(&id1), SCALE_REST);

    // Bright style scales 150ms * 0.72 = 108ms; reduced motion yields 0ms.
    assert_eq!(effective_duration_ms(150.0, true, false, false), 150.0);
    assert_eq!(effective_duration_ms(150.0, true, true, false), 108.0);
    assert_eq!(effective_duration_ms(150.0, true, false, true), 0.0);
    assert_eq!(effective_duration_ms(150.0, false, false, false), 0.0);

    // Reduced motion snaps immediately and never animates.
    let mut reduced_snap = (*make_snapshot(
        ds.clone(),
        items.clone(),
        false,
        None,
        CollectionLocale::Chinese,
    ))
    .clone();
    reduced_snap.motion.reduced_motion = true;
    model.sync_snapshot(Arc::new(reduced_snap));
    assert!(!model.is_animating());
    assert!(model.set_tile_pointer(&id1, Some(true), Some(true), 700.0));
    assert_eq!(model.tile_scale(&id1), SCALE_PRESSED);
    assert!(!model.is_animating());

    // Dataset change clears animators and rejects stale click activations.
    let ds_next = make_dataset("glass", PROVIDER_KW, CollectionCategory::Playlists, 2, 10);
    model.sync_snapshot(make_snapshot(
        ds_next.clone(),
        items,
        false,
        None,
        CollectionLocale::Chinese,
    ));
    assert_eq!(model.active_animator_count(), 0);
    assert_eq!(model.resolve_activation(&id1, &ds), None);
    assert_eq!(
        model.resolve_activation(&id1, &ds_next),
        Some(CollectionResultsEvent::CollectionActivated {
            item_id: id1,
            dataset_generation: 10,
        })
    );
}
