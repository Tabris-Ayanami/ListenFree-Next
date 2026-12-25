//! Standalone unit tests for ListenFree's original online `PlaylistPage.qml`
//! geometry, exact 5-column formula, palette tokens, multi-window layouts,
//! rapid-reversal animations, reduced motion, focus-return choreography,
//! explicit state matrix, virtualization, scroll memory, identity isolation,
//! strict event guards, and share-link hygiene.
//!
//! Verified offline via `rustc --edition=2024 --test -D warnings`.

use std::{collections::HashSet, sync::Arc};

use super::layout::{
    ENTRY_FADE_MS, ENTRY_SLIDE_MS, FILTER_BTN_GLYPH_SIZE, FILTER_BTN_SIZE, FILTER_CHIP_FONT_SIZE,
    FILTER_CHIP_HEIGHT, FILTER_CHIP_PAD_X, FILTER_CHIP_RADIUS, FILTER_CHIP_SPACING,
    FILTER_POPOVER_CLOSED_SCALE, FILTER_POPOVER_HEIGHT, FILTER_POPOVER_MAX_WIDTH,
    FILTER_POPOVER_MOTION_MS, FILTER_POPOVER_OPACITY_MS, FILTER_POPOVER_RADIUS,
    FILTER_POPOVER_WIDTH_INSET, FILTER_POPOVER_X, FILTER_POPOVER_Y_CLOSED, FILTER_POPOVER_Y_OPEN,
    GRID_BOTTOM_MARGIN, GRID_CACHE_BUFFER_PX, GRID_COLUMNS, GRID_WIDTH_INSET, GRID_X, GRID_Y,
    MODE_TABS_CELL_HEIGHT, MODE_TABS_CELL_WIDTH, MODE_TABS_HEIGHT, MODE_TABS_OUTER_PADDING,
    MODE_TABS_WIDTH, MODE_TABS_X, NARROW_TOOLBAR_EXTRA_HEIGHT, OnlinePlaylistPalette,
    PAGE_SINGLE_ROW_MIN_WIDTH, PLACEHOLDER_BG_RGB, PLACEHOLDER_GLYPH_MAX_SIZE,
    PLACEHOLDER_GLYPH_RGBA, PLATFORM_TABS_CELL_HEIGHT, PLATFORM_TABS_CELL_WIDTH,
    PLATFORM_TABS_HEIGHT, PLATFORM_TABS_OUTER_PADDING, PLATFORM_TABS_WIDTH,
    ROUND_BTN_HOVER_SCALE, ROUND_BTN_PRESS_SCALE, ROUND_BTN_SCALE_MS, SHARE_BTN_GAP_FROM_PLATFORMS,
    SHARE_BTN_HEIGHT, SHARE_BTN_WIDTH, SHARE_CLOSE_DIAMETER, SHARE_CLOSE_GLYPH_SIZE,
    SHARE_DIALOG_HEIGHT, SHARE_DIALOG_MARGIN_X, SHARE_DIALOG_MAX_WIDTH, SHARE_DIALOG_PADDING,
    SHARE_DIALOG_RADIUS, SHARE_DIALOG_SCRIM_RGBA, SHARE_LINK_HEIGHT, SHARE_LINK_RADIUS,
    SHARE_LINK_Y, SHARE_SOURCES_HEIGHT, SHARE_SOURCES_OUTER_PADDING, SHARE_SOURCES_Y,
    SHARE_SUBMIT_DISABLED_OPACITY, STATUS_FONT_SIZE, STATUS_X, STATUS_Y, TAB_SLIDE_MS,
    TILE_HOVER_SCALE, TILE_PRESS_SCALE, TILE_SCALE_MS, TILE_SOURCE_PIXEL_SIZE,
    TILE_TEXT_ALLOWANCE, TOOLBAR_HEIGHT, TOOLBAR_WIDTH_INSET, TOOLBAR_X, TOOLBAR_Y_ENTERED,
    TOOLBAR_Y_INITIAL, UI_BTN_PRESS_SCALE, cell_rect, compute_chip_flow_layout,
    compute_exact_qml_toolbar, compute_grid_metrics, compute_page_layout,
    compute_share_dialog_layout, compute_visible_window, effective_duration_ms,
    estimate_chip_width, horizontal_wheel_scroll, placeholder_glyph_size,
    resolve_source_pixel_size, row_item_range, tile_rects_in_page, total_scroll_height,
    vertical_wheel_scroll,
};
use super::model::{
    DEFAULT_FILTER_KEY, DEFAULT_FILTER_LABEL_EN, DEFAULT_FILTER_LABEL_ZH, OnlineCollectionKind,
    OnlinePlaylistArtworkToken, OnlinePlaylistCapabilities, OnlinePlaylistEmptyState,
    OnlinePlaylistEvent, OnlinePlaylistFilterGroup, OnlinePlaylistId, OnlinePlaylistItem,
    OnlinePlaylistLocale, OnlinePlaylistModel, OnlinePlaylistMotion, OnlinePlaylistMotionStyle,
    OnlinePlaylistProvider, OnlinePlaylistSnapshot, OnlinePlaylistSort, OnlinePlaylistTag,
    PROVIDERS,
};

fn approx_eq(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

fn make_item(provider: OnlinePlaylistProvider, id: &str, title: &str) -> OnlinePlaylistItem {
    OnlinePlaylistItem::new(OnlinePlaylistId::playlist(provider, id), title)
        .with_subtitle("Demo curator · 12 songs")
        .with_artwork(OnlinePlaylistArtworkToken::new(format!("host-art-{id}")))
}

#[test]
fn qml_exact_geometry_and_toolbar_order() {
    assert_eq!(TOOLBAR_X, 10.0);
    assert_eq!(TOOLBAR_Y_INITIAL, -10.0);
    assert_eq!(TOOLBAR_Y_ENTERED, 14.0);
    assert_eq!(TOOLBAR_WIDTH_INSET, 18.0);
    assert_eq!(TOOLBAR_HEIGHT, 48.0);

    assert_eq!(FILTER_BTN_SIZE, 44.0);
    assert!(approx_eq(FILTER_BTN_GLYPH_SIZE, 22.88, 0.01));

    assert_eq!(MODE_TABS_X, 49.0);
    assert_eq!(MODE_TABS_WIDTH, 115.0);
    assert_eq!(MODE_TABS_HEIGHT, 44.0);
    assert!(approx_eq(
        MODE_TABS_CELL_WIDTH * 2.0 + MODE_TABS_OUTER_PADDING * 2.0,
        MODE_TABS_WIDTH,
        0.001
    ));
    assert_eq!(MODE_TABS_CELL_HEIGHT, 36.0);

    assert_eq!(PLATFORM_TABS_WIDTH, 383.0);
    assert_eq!(PLATFORM_TABS_HEIGHT, 44.0);
    assert!(approx_eq(
        PLATFORM_TABS_CELL_WIDTH * 5.0 + PLATFORM_TABS_OUTER_PADDING * 2.0,
        PLATFORM_TABS_WIDTH,
        0.001
    ));
    assert_eq!(PLATFORM_TABS_CELL_HEIGHT, 36.0);

    // Exact five-provider order: 酷我 / 酷狗 / QQ / 网易云 / 咪咕
    let ids: Vec<&str> = PROVIDERS.iter().map(|p| p.id()).collect();
    assert_eq!(ids, vec!["kw", "kg", "tx", "wy", "mg"]);
    let zh: Vec<&str> = PROVIDERS
        .iter()
        .map(|p| p.label(OnlinePlaylistLocale::ZhCn))
        .collect();
    assert_eq!(zh, vec!["酷我", "酷狗", "QQ", "网易云", "咪咕"]);
    let en: Vec<&str> = PROVIDERS
        .iter()
        .map(|p| p.label(OnlinePlaylistLocale::EnUs))
        .collect();
    assert_eq!(en, vec!["Kuwo", "Kugou", "QQ", "NetEase", "Migu"]);

    assert_eq!(SHARE_BTN_WIDTH, 104.0);
    assert_eq!(SHARE_BTN_HEIGHT, 44.0);
    assert_eq!(SHARE_BTN_GAP_FROM_PLATFORMS, 12.0);
    assert_eq!(STATUS_X, 22.0);
    assert_eq!(STATUS_Y, 65.0);
    assert_eq!(STATUS_FONT_SIZE, 12.0);
    assert_eq!(GRID_X, 24.0);
    assert_eq!(GRID_Y, 100.0);
    assert_eq!(GRID_WIDTH_INSET, 48.0);
    assert_eq!(GRID_BOTTOM_MARGIN, 96.0);
    assert_eq!(GRID_COLUMNS, 5);
    assert_eq!(TILE_TEXT_ALLOWANCE, 43.0);
    assert_eq!(TILE_SOURCE_PIXEL_SIZE, 320);

    // Filter popover constants
    assert_eq!(FILTER_POPOVER_X, 10.0);
    assert_eq!(FILTER_POPOVER_Y_OPEN, 66.0);
    assert_eq!(FILTER_POPOVER_Y_CLOSED, 78.0);
    assert_eq!(FILTER_POPOVER_MAX_WIDTH, 820.0);
    assert_eq!(FILTER_POPOVER_WIDTH_INSET, 20.0);
    assert_eq!(FILTER_POPOVER_HEIGHT, 392.0);
    assert_eq!(FILTER_POPOVER_RADIUS, 16.0);
    assert_eq!(FILTER_CHIP_HEIGHT, 32.0);
    assert_eq!(FILTER_CHIP_RADIUS, 10.0);
    assert_eq!(FILTER_CHIP_PAD_X, 14.0);
    assert_eq!(FILTER_CHIP_SPACING, 8.0);
    assert_eq!(FILTER_CHIP_FONT_SIZE, 12.0);

    // Share modal constants
    assert_eq!(SHARE_DIALOG_MAX_WIDTH, 540.0);
    assert_eq!(SHARE_DIALOG_MARGIN_X, 48.0);
    assert_eq!(SHARE_DIALOG_HEIGHT, 290.0);
    assert_eq!(SHARE_DIALOG_PADDING, 24.0);
    assert_eq!(SHARE_DIALOG_RADIUS, 24.0);
    assert_eq!(SHARE_DIALOG_SCRIM_RGBA, 0x0e152058);
    assert_eq!(SHARE_CLOSE_DIAMETER, 30.0);
    assert!(approx_eq(SHARE_CLOSE_GLYPH_SIZE, 15.6, 0.01));
    assert_eq!(SHARE_SOURCES_Y, 72.0);
    assert_eq!(SHARE_SOURCES_HEIGHT, 40.0);
    assert_eq!(SHARE_LINK_Y, 128.0);
    assert_eq!(SHARE_LINK_HEIGHT, 44.0);
    assert_eq!(SHARE_LINK_RADIUS, 14.0);
    assert_eq!(SHARE_SUBMIT_DISABLED_OPACITY, 0.45);

    // Verify toolbar horizontal order at 1400×900: filter -> mode -> share -> platform
    let pl = compute_page_layout(1400.0, 900.0, TOOLBAR_Y_ENTERED, FILTER_POPOVER_Y_OPEN);
    assert!(!pl.toolbar.wrapped);
    assert!(!pl.toolbar.has_overlap);
    assert!(pl.toolbar.filter_button.right() <= pl.toolbar.mode_tabs.x);
    assert!(pl.toolbar.mode_tabs.right() <= pl.toolbar.share_button.x);
    assert!(pl.toolbar.share_button.right() + 12.0 <= pl.toolbar.platform_tabs.x);
    assert!(approx_eq(
        pl.toolbar.platform_tabs.right(),
        pl.toolbar.bounds.width,
        0.001
    ));
}

#[test]
fn exact_five_column_formula_and_multi_window_breakpoints() {
    let cases = [
        (800.0_f32, 600.0_f32),
        (1000.0, 720.0),
        (1280.0, 800.0),
        (1440.0, 900.0),
        (2560.0, 1600.0),
        (PAGE_SINGLE_ROW_MIN_WIDTH, 600.0),
    ];
    for (pw, ph) in cases {
        let pl = compute_page_layout(pw, ph, TOOLBAR_Y_ENTERED, FILTER_POPOVER_Y_OPEN);
        assert!(!pl.toolbar.wrapped, "expected single-row toolbar at {pw}px");
        assert!(!pl.toolbar.has_overlap, "unexpected toolbar overlap at {pw}px");

        let vw = pw - 48.0;
        let vh = ph - 100.0;
        let expected_cw = vw / 5.0;
        let expected_basis = ((vh - 96.0) / 3.5).max(120.0);
        let expected_prev = (expected_cw - 32.0).min(expected_basis - 48.0);
        let expected_tile = expected_cw - (expected_cw - expected_prev) / 3.0;
        let expected_ch =
            expected_tile + 43.0 + (expected_basis - expected_prev - 43.0).max(0.0) / 3.0;

        assert!(approx_eq(pl.metrics.cell_width, expected_cw, 0.001));
        assert!(approx_eq(pl.metrics.previous_tile_size, expected_prev, 0.001));
        assert!(approx_eq(pl.metrics.tile_size, expected_tile, 0.001));
        assert!(approx_eq(pl.metrics.cell_height, expected_ch, 0.001));
        assert!(approx_eq(pl.metrics.cover_radius, expected_tile / 10.0, 0.001));

        // Verify filter popover & share dialog clamping
        assert!(approx_eq(pl.filter_popover.width, (pw - 20.0).min(820.0), 0.001));
        assert!(approx_eq(pl.filter_popover.height, 392.0, 0.001));
        assert!(approx_eq(pl.share_dialog.card.width, (pw - 48.0).min(540.0), 0.001));
        assert!(approx_eq(pl.share_dialog.card.height, 290.0, 0.001));
        assert!(approx_eq(
            pl.share_dialog.source_cell_width,
            (pl.share_dialog.content.width - SHARE_SOURCES_OUTER_PADDING * 2.0) / 5.0,
            0.001
        ));
    }

    // Exact raw QML detects overlap below 693px
    let raw_narrow = compute_exact_qml_toolbar(640.0, TOOLBAR_Y_ENTERED);
    assert!(raw_narrow.has_overlap);

    // Responsive fallback wraps cleanly below 693px without overlap
    for (pw, ph) in [(640.0_f32, 480.0_f32), (420.0, 600.0), (120.0, 200.0)] {
        let pl = compute_page_layout(pw, ph, TOOLBAR_Y_ENTERED, FILTER_POPOVER_Y_OPEN);
        assert!(pl.toolbar.wrapped);
        assert!(approx_eq(pl.status.y, STATUS_Y + NARROW_TOOLBAR_EXTRA_HEIGHT, 0.001));
        assert!(approx_eq(pl.grid.y, GRID_Y + NARROW_TOOLBAR_EXTRA_HEIGHT, 0.001));
        assert!(pl.metrics.tile_size.is_finite() && pl.metrics.tile_size >= 0.0);
        assert!(pl.metrics.cell_height.is_finite() && pl.metrics.cell_height >= TILE_TEXT_ALLOWANCE);
        assert!(pl.share_dialog.card.width >= 0.0 && pl.share_dialog.card.height >= 0.0);
        assert!(pl.filter_popover.width >= 0.0 && pl.filter_popover.height >= 0.0);
    }

    // NaN/negative inputs remain finite
    let deg = compute_grid_metrics(f32::NAN, -10.0);
    assert!(deg.tile_size.is_finite() && deg.tile_size >= 0.0);
    let sd = compute_share_dialog_layout(f32::NAN, -5.0);
    assert!(sd.card.width == 0.0 && sd.card.height == 0.0);
}

#[test]
fn palette_artwork_tier_and_chip_flow() {
    let light = OnlinePlaylistPalette::for_theme(false, false);
    assert_eq!(light.canvas_text_rgb, 0x20262b);
    assert_eq!(light.toolbar_glass_tint_rgba, 0xf2f4f629);
    assert_eq!(light.chip_selected_bg_rgba, 0x339cd433);
    assert_eq!(light.placeholder_bg_rgb, PLACEHOLDER_BG_RGB);
    assert_eq!(light.placeholder_glyph_rgba, PLACEHOLDER_GLYPH_RGBA);

    let mixed = OnlinePlaylistPalette::for_theme(false, true);
    assert!(mixed.canvas_dark);
    assert!(!mixed.dark_mode);
    assert_eq!(mixed.canvas_text_rgb, 0xf9fbff);
    assert_eq!(mixed.toolbar_glass_tint_rgba, 0x20262c1f);
    assert_eq!(mixed.text_primary_rgb, 0x20262b);

    let dark = OnlinePlaylistPalette::for_theme(true, false);
    assert!(!dark.canvas_dark);
    assert_eq!(dark.canvas_text_rgb, 0x20262b);
    assert_eq!(dark.canvas_secondary_rgb, 0x4e5864);
    assert_eq!(dark.round_btn_glyph_rgb, 0x394149);
    assert_eq!(dark.text_primary_rgb, 0xf3f6f8);
    assert_eq!(dark.tab_selected_rgba, 0x434f59d4);
    let dark_canvas = OnlinePlaylistPalette::for_theme(false,true);
    assert_eq!(dark_canvas.round_btn_glyph_rgb, 0xeef2f5);
    assert_eq!(dark.modal_bg_rgba, 0x252d36e0);
    assert_eq!(dark.popover_bg_rgba, 0x2d3740f0);
    assert_eq!(dark.chip_idle_bg_rgba, 0x37424cb9);
    assert_eq!(dark.chip_hover_bg_rgba, 0x495661e0);

    // Artwork DPR scaling capped at 2400
    assert_eq!(resolve_source_pixel_size(320, 1.0), 320);
    assert_eq!(resolve_source_pixel_size(320, 1.5), 480);
    assert_eq!(resolve_source_pixel_size(1600, 2.0), 2400);
    assert_eq!(resolve_source_pixel_size(320, f32::NAN), 320);
    assert_eq!(placeholder_glyph_size(40.0), 20.0);
    assert_eq!(placeholder_glyph_size(200.0), PLACEHOLDER_GLYPH_MAX_SIZE);

    // Filter chip Flow wraps cleanly with 8px spacing and 32px chip height
    let widths = vec![
        estimate_chip_width("流行"),
        estimate_chip_width("电子舞曲"),
        estimate_chip_width("华语经典"),
        estimate_chip_width("ACG"),
        estimate_chip_width("轻音乐"),
    ];
    let (placements, total_h) = compute_chip_flow_layout(200.0, &widths);
    assert_eq!(placements.len(), widths.len());
    assert!(total_h >= FILTER_CHIP_HEIGHT * 2.0 + FILTER_CHIP_SPACING);
    for p in &placements {
        assert_eq!(p.rect.height, FILTER_CHIP_HEIGHT);
        assert!(p.rect.x == 0.0 || p.rect.right() <= 200.0);
    }
}

#[test]
fn animations_rapid_reversal_bright_scale_reduced_motion_and_zero_idle() {
    let mut snap = OnlinePlaylistSnapshot::default();
    snap.motion = OnlinePlaylistMotion {
        enabled: true,
        reduce_motion: false,
        style: OnlinePlaylistMotionStyle::Elegant,
    };
    let mut model = OnlinePlaylistModel::new(Arc::new(snap.clone()));

    // Before mark_entered: idle at initial y=-10, opacity=0
    let f0 = model.advance_motion(0.0);
    assert!(!f0.animating);
    assert_eq!(f0.toolbar_y, TOOLBAR_Y_INITIAL);
    assert_eq!(f0.toolbar_opacity, 0.0);
    assert_eq!(f0.mode_indicator_x, 1.0); // default sort=hot (index 1)

    // Entry slide (280ms) + fade (210ms)
    model.mark_entered(0.0);
    let f_mid = model.advance_motion(140.0);
    assert!(f_mid.animating);
    assert!(f_mid.toolbar_y > TOOLBAR_Y_INITIAL && f_mid.toolbar_y < TOOLBAR_Y_ENTERED);
    assert!(f_mid.toolbar_opacity > 0.0 && f_mid.toolbar_opacity < 1.0);

    let f_fade_done = model.advance_motion(ENTRY_FADE_MS as f64);
    assert!(approx_eq(f_fade_done.toolbar_opacity, 1.0, 0.001));
    assert!(f_fade_done.animating); // slide still running until 280ms

    let f_done = model.advance_motion(ENTRY_SLIDE_MS as f64);
    assert!(approx_eq(f_done.toolbar_y, TOOLBAR_Y_ENTERED, 0.001));
    assert!(!f_done.animating); // zero idle redraws!

    // Popover rapid mid-flight reversal (240ms y/scale, 180ms opacity, closed scale 0.975)
    let mut open_snap = snap.clone();
    open_snap.filter_open = true;
    model.sync_snapshot(Arc::new(open_snap), 300.0);
    let p_mid = model.advance_motion(300.0 + (FILTER_POPOVER_MOTION_MS * 0.5) as f64);
    assert!(p_mid.animating);
    assert!(p_mid.popover_visible);
    assert!(p_mid.popover_y > FILTER_POPOVER_Y_OPEN && p_mid.popover_y < FILTER_POPOVER_Y_CLOSED);
    assert!(p_mid.popover_scale > FILTER_POPOVER_CLOSED_SCALE && p_mid.popover_scale < 1.0);
    assert!(p_mid.popover_opacity > 0.0 && p_mid.popover_opacity < 1.0);

    let mid_y = p_mid.popover_y;
    let mid_scale = p_mid.popover_scale;

    // Reverse to closed mid-flight without jump
    model.sync_snapshot(Arc::new(snap.clone()), 420.0);
    let p_rev = model.advance_motion(420.0);
    assert!(p_rev.animating);
    assert!(approx_eq(p_rev.popover_y, mid_y, 0.001));
    assert!(approx_eq(p_rev.popover_scale, mid_scale, 0.001));

    let p_closed = model.advance_motion(420.0 + FILTER_POPOVER_MOTION_MS as f64);
    assert!(!p_closed.animating);
    assert!(!p_closed.popover_visible);
    assert_eq!(p_closed.popover_y, FILTER_POPOVER_Y_CLOSED);
    assert_eq!(p_closed.popover_scale, FILTER_POPOVER_CLOSED_SCALE);
    assert_eq!(p_closed.popover_opacity, 0.0);

    // Bright scale = 0.72
    assert_eq!(effective_duration_ms(TAB_SLIDE_MS, true, false, true), 158.0);
    assert_eq!(effective_duration_ms(FILTER_POPOVER_OPACITY_MS, true, false, true), 130.0);
    assert_eq!(effective_duration_ms(ROUND_BTN_SCALE_MS, true, false, true), 86.0);
    assert_eq!(effective_duration_ms(TILE_SCALE_MS, true, false, true), 108.0);

    // Reduced motion snaps instantaneously with zero animation frames
    let mut reduced_snap = snap.clone();
    reduced_snap.motion.reduce_motion = true;
    reduced_snap.sort = OnlinePlaylistSort::New;
    reduced_snap.platform = OnlinePlaylistProvider::Wy;
    reduced_snap.filter_open = true;
    model.sync_snapshot(Arc::new(reduced_snap), 1000.0);
    let fr = model.advance_motion(1000.0);
    assert!(!fr.animating);
    assert_eq!(fr.mode_indicator_x, 0.0);
    assert_eq!(fr.platform_indicator_x, 3.0);
    assert_eq!(fr.popover_y, FILTER_POPOVER_Y_OPEN);
    assert_eq!(fr.popover_opacity, 1.0);
    assert_eq!(fr.popover_scale, 1.0);

    // Host OS reduced motion override also snaps button/tile scales immediately
    model.set_host_reduced_motion(true);
    model.set_filter_button_pointer(true, false, 1100.0);
    model.set_share_button_pointer(true, true, 1100.0);
    let fb = model.advance_motion(1100.0);
    assert!(!fb.animating);
    assert_eq!(fb.filter_btn_scale, ROUND_BTN_HOVER_SCALE);
    assert_eq!(fb.share_btn_scale, UI_BTN_PRESS_SCALE);

    model.set_filter_button_pointer(true, true, 1200.0);
    assert_eq!(model.advance_motion(1200.0).filter_btn_scale, ROUND_BTN_PRESS_SCALE);

    // Tile hover/press scales
    let mut tile_snap = OnlinePlaylistSnapshot::default();
    tile_snap.items.push(make_item(OnlinePlaylistProvider::Kw, "1", "One"));
    let key = tile_snap.items[0].id.canonical_key();
    let mut tile_model = OnlinePlaylistModel::new(Arc::new(tile_snap));
    tile_model.set_host_reduced_motion(true);
    tile_model.set_item_hovered(Some(key.clone()), 0.0);
    tile_model.advance_motion(0.0);
    assert_eq!(tile_model.tile_scale(&key), TILE_HOVER_SCALE);
    tile_model.set_item_pressed(Some(key.clone()), 1.0);
    tile_model.advance_motion(1.0);
    assert_eq!(tile_model.tile_scale(&key), TILE_PRESS_SCALE);
}

#[test]
fn state_matrix_empty_copy_favorites_and_focus_return() {
    let mut snap = OnlinePlaylistSnapshot::default();
    assert_eq!(snap.sort, OnlinePlaylistSort::Hot); // selectedMode: 1 default
    assert!(snap.is_default_filter_selected());
    assert_eq!(snap.selected_filter_label, DEFAULT_FILTER_LABEL_ZH);
    assert_eq!(DEFAULT_FILTER_KEY, "default");

    let p1 = make_item(OnlinePlaylistProvider::Kw, "101", "Focus Lo-Fi");
    let p2 = make_item(OnlinePlaylistProvider::Kw, "102", "Evening Jazz").with_favorite(true);
    let p3 = make_item(OnlinePlaylistProvider::Wy, "103", "Focus Other Provider");
    snap.items = vec![p1, p2, p3];

    let mut model = OnlinePlaylistModel::new(Arc::new(snap.clone()));
    assert_eq!(model.filtered_count(), 2); // Only Kw items visible
    assert_eq!(model.empty_state(), &OnlinePlaylistEmptyState::None);

    // Busy overrides error in status line
    let mut busy_snap = snap.clone();
    busy_snap.busy = true;
    busy_snap.error = "Network timeout".to_owned();
    assert_eq!(busy_snap.status_text(), "正在加载…");
    busy_snap.locale = OnlinePlaylistLocale::EnUs;
    assert_eq!(busy_snap.status_text(), "Loading…");
    busy_snap.busy = false;
    assert_eq!(busy_snap.status_text(), "Network timeout");

    // Text filter no-results (zh & en)
    let mut nf_snap = snap.clone();
    nf_snap.filter_text = "  NonExistent\nTitle  ".to_owned();
    model.sync_snapshot(Arc::new(nf_snap.clone()), 10.0);
    assert_eq!(model.filtered_count(), 0);
    assert_eq!(
        model.empty_state(),
        &OnlinePlaylistEmptyState::FilterNoResults("NonExistentTitle".to_owned())
    );

    // Favorites-only filters to favorite items or shows FavoritesEmpty
    let mut fav_snap = snap.clone();
    fav_snap.favorites_only = true;
    model.sync_snapshot(Arc::new(fav_snap.clone()), 20.0);
    assert_eq!(model.filtered_count(), 1);
    assert_eq!(model.filtered_item(0).unwrap().id.stable_id, "102");

    fav_snap.items.retain(|i| !i.is_favorite);
    model.sync_snapshot(Arc::new(fav_snap), 30.0);
    assert_eq!(model.filtered_count(), 0);
    assert_eq!(model.empty_state(), &OnlinePlaylistEmptyState::FavoritesEmpty);

    // Popover & share dialog focus-return choreography + transient link hygiene
    let mut pop_snap = snap.clone();
    pop_snap.filter_open = true;
    model.sync_snapshot(Arc::new(pop_snap.clone()), 40.0);
    assert!(model.take_pending_filter_open_focus());
    assert!(!model.take_pending_filter_return_focus());

    pop_snap.filter_open = false;
    model.sync_snapshot(Arc::new(pop_snap.clone()), 50.0);
    assert!(model.take_pending_filter_return_focus());

    let mut share_snap = snap.clone();
    share_snap.platform = OnlinePlaylistProvider::Tx;
    share_snap.share_open = true;
    model.sync_snapshot(Arc::new(share_snap.clone()), 60.0);
    assert!(model.take_pending_share_open_focus());
    assert_eq!(model.share_source(), OnlinePlaylistProvider::Tx); // tracks active platform on open
    assert!(!model.submit_enabled()); // empty draft disabled

    // Change modal source locally without mutating snapshot.platform
    assert!(model.select_share_source(OnlinePlaylistProvider::Mg, 70.0));
    assert_eq!(model.share_source(), OnlinePlaylistProvider::Mg);
    assert_eq!(model.snapshot().platform, OnlinePlaylistProvider::Tx);

    model.set_share_link_draft("   https://example.invalid/playlist/12345   ");
    assert!(model.submit_enabled());

    // Navigation state NEVER persists pasted share links
    let saved = model.save_navigation_state();
    assert_eq!(saved.share_source, OnlinePlaylistProvider::Mg);
    assert_eq!(saved.platform, OnlinePlaylistProvider::Tx);

    // Closing dialog clears draft and triggers focus-return
    share_snap.share_open = false;
    model.sync_snapshot(Arc::new(share_snap), 80.0);
    assert_eq!(model.share_link_draft(), "");
    assert!(model.take_pending_share_return_focus());

    // English default label helper
    assert_eq!(DEFAULT_FILTER_LABEL_EN, "Default");
    let def_tag = OnlinePlaylistTag::default_tag(OnlinePlaylistLocale::EnUs);
    assert!(def_tag.is_default);
    assert_eq!(def_tag.label, "Default");
}

#[test]
fn virtualization_10k_scroll_memory_wheel_and_morph_rects() {
    let mut snap = OnlinePlaylistSnapshot::default();
    snap.items = (0..10_000)
        .map(|i| make_item(OnlinePlaylistProvider::Kw, &i.to_string(), &format!("PL {i}")))
        .collect();
    let mut model = OnlinePlaylistModel::new(Arc::new(snap.clone()));
    let pl = compute_page_layout(1440.0, 900.0, TOOLBAR_Y_ENTERED, FILTER_POPOVER_Y_OPEN);
    let total_h = total_scroll_height(10_000, GRID_COLUMNS, pl.metrics.cell_height);
    assert!(total_h > pl.grid.height * 10.0);

    // Scroll deep into list — rendered window stays strictly bounded
    let win = compute_visible_window(
        5000.0,
        pl.grid.height,
        pl.metrics.cell_height,
        10_000,
        GRID_COLUMNS,
    );
    let rendered_rows = win.prefetch_rows.len();
    let max_expected_rows =
        ((pl.grid.height + GRID_CACHE_BUFFER_PX * 2.0) / pl.metrics.cell_height).ceil() as usize + 2;
    assert!(rendered_rows <= max_expected_rows);
    assert!(row_item_range(win.prefetch_rows.start, 10_000, 5).len() == 5);

    // Wheel conversion matches QML (`Pixels` pass through, `Lines` scale by 50 * 0.8)
    assert!(approx_eq(vertical_wheel_scroll(0.0, -1.0), 40.0, 0.001));
    assert!(approx_eq(vertical_wheel_scroll(25.0, 0.0), -20.0, 0.001));
    assert!(approx_eq(horizontal_wheel_scroll(0.0, 0.0, -1.0, 0.0), 0.8, 0.001));
    assert!(approx_eq(horizontal_wheel_scroll(0.0, -1.0, 0.0, 0.0), 40.0, 0.001));

    // Scroll save / restore / clamp on shrunken dataset
    let saved_y = model.resolve_scroll_for_layout(&pl, 1200.0);
    assert!(approx_eq(saved_y, 1200.0, 0.001));
    let nav = model.save_navigation_state();
    assert!(approx_eq(nav.scroll_y, 1200.0, 0.001));

    // Morph coordinates reflect scrolled position accurately
    let cell = cell_rect(&pl.metrics, 7, 10_000).unwrap();
    let (frame, art) = tile_rects_in_page(&pl, 120.0, 7, 10_000).unwrap();
    assert!(approx_eq(
        frame.x,
        pl.grid.x + cell.x + (cell.width - pl.metrics.tile_size) * 0.5,
        0.001
    ));
    assert!(approx_eq(frame.y, pl.grid.y + cell.y - 120.0, 0.001));
    assert!(approx_eq(art.x, frame.x, 0.001));
    assert!(approx_eq(art.y, frame.y, 0.001));
    assert!(approx_eq(art.width, pl.metrics.tile_size, 0.001));
    assert!(approx_eq(art.height, pl.metrics.tile_size, 0.001));
    assert!(approx_eq(frame.height, pl.metrics.tile_size + 43.0, 0.001));

    // Shrinking list clamps pending scroll restore safely
    let mut small = snap.clone();
    small.items.truncate(10);
    model.sync_snapshot(Arc::new(small), 100.0);
    model.restore_navigation_state(&nav);
    let clamped = model.resolve_scroll_for_layout(&pl, 0.0);
    let small_total = total_scroll_height(10, GRID_COLUMNS, pl.metrics.cell_height);
    assert!(clamped <= (small_total - pl.grid.height).max(0.0));

    // Disabling remember_scroll always forces 0.0
    let mut no_mem = snap.clone();
    no_mem.remember_scroll = false;
    assert!(model.sync_snapshot(Arc::new(no_mem), 200.0));
    assert_eq!(model.scroll_y(), 0.0);
    model.restore_navigation_state(&nav);
    assert_eq!(model.resolve_scroll_for_layout(&pl, 500.0), 0.0);
}

#[test]
fn identity_isolation_and_strict_event_guards() {
    // Delimited canonical keys prevent collisions
    let a = OnlinePlaylistId::playlist(OnlinePlaylistProvider::Kw, "a:b");
    let b = OnlinePlaylistId::new(OnlinePlaylistProvider::Kw, OnlineCollectionKind::Album, "a:b");
    let c = OnlinePlaylistId::playlist(OnlinePlaylistProvider::Wy, "a:b");
    let d = OnlinePlaylistId::new(OnlinePlaylistProvider::Kw, OnlineCollectionKind::Playlist, "a");
    let keys: HashSet<String> = [a.canonical_key(), b.canonical_key(), c.canonical_key(), d.canonical_key()]
        .into_iter()
        .collect();
    assert_eq!(keys.len(), 4);

    // Same title, distinct IDs remain distinct
    let same_name_1 = make_item(OnlinePlaylistProvider::Kw, "1", "Shared Title");
    let same_name_2 = make_item(OnlinePlaylistProvider::Kw, "2", "Shared Title");
    let empty_id = make_item(OnlinePlaylistProvider::Kw, "   ", "Invalid Empty");
    assert!(!empty_id.id.is_valid());

    // Same tag label in distinct groups remain distinct
    let g1 = OnlinePlaylistFilterGroup::new(
        "场景",
        vec![OnlinePlaylistTag::new("场景", "s1", "舒缓")],
    );
    let g2 = OnlinePlaylistFilterGroup::new(
        "心情",
        vec![OnlinePlaylistTag::new("心情", "m1", "舒缓")],
    );
    assert_ne!(g1.tags[0].canonical_key(), g2.tags[0].canonical_key());

    let mut snap = OnlinePlaylistSnapshot::default();
    snap.generation = 42;
    snap.items = vec![same_name_1.clone(), same_name_2.clone(), empty_id.clone()];
    snap.filter_groups = vec![g1, g2];
    let mut model = OnlinePlaylistModel::new(Arc::new(snap.clone()));
    let pl = compute_page_layout(1280.0, 800.0, TOOLBAR_Y_ENTERED, FILTER_POPOVER_Y_OPEN);

    // Invalid empty ID excluded from filtered list
    assert_eq!(model.filtered_count(), 2);

    // Stale generation blocks every event
    assert_eq!(model.resolve_sort_selected(OnlinePlaylistSort::New, 41), None);
    assert_eq!(
        model.resolve_platform_selected(OnlinePlaylistProvider::Wy, 41),
        None
    );
    assert_eq!(model.resolve_filter_popover_changed(true, 41), None);
    assert_eq!(
        model.resolve_filter_selected(&snap.filter_groups[0].tags[0], 41),
        None
    );
    assert_eq!(model.resolve_filter_changed("jazz", 41), None);
    assert_eq!(
        model.resolve_collection_activated(&same_name_1.id, &pl, 41),
        None
    );
    assert_eq!(model.resolve_share_open(41), None);
    assert_eq!(model.resolve_share_close(41), None);
    assert_eq!(model.resolve_share_link_submit(41), None);

    // Cross-provider activation rejected
    assert_eq!(model.resolve_collection_activated(&c, &pl, 42), None);
    // Distinct same-title ID activates exact target ID
    let act2 = model.resolve_collection_activated(&same_name_2.id, &pl, 42);
    assert!(matches!(
        act2,
        Some(OnlinePlaylistEvent::CollectionActivated { ref id, generation: 42, .. })
            if id.stable_id == "2"
    ));

    // Empty / whitespace share link rejected even when modal open
    let mut open_share = snap.clone();
    open_share.share_open = true;
    model.sync_snapshot(Arc::new(open_share.clone()), 0.0);
    model.set_share_link_draft("    \t\n  ");
    assert_eq!(model.resolve_share_link_submit(42), None);
    // Activation and keyboard grid navigation blocked while share modal is open
    assert_eq!(
        model.resolve_collection_activated(&same_name_1.id, &pl, 42),
        None
    );
    assert_eq!(model.move_selection(1, 0), None);

    // Valid non-empty share link forwarded untampered (trimmed) and clears local draft
    model.select_share_source(OnlinePlaylistProvider::Wy, 1.0);
    model.set_share_link_draft("  https://music.example.invalid/playlist?id=999  ");
    assert_eq!(
        model.resolve_share_link_submit(42),
        Some(OnlinePlaylistEvent::ShareLinkSubmitted {
            source: OnlinePlaylistProvider::Wy,
            link: "https://music.example.invalid/playlist?id=999".to_owned(),
            generation: 42,
        })
    );
    assert_eq!(model.share_link_draft(), "");
    // Second submit with empty cleared draft rejected
    assert_eq!(model.resolve_share_link_submit(42), None);

    // Disabled capabilities block every guarded action
    let mut locked = snap.clone();
    locked.share_open = true;
    locked.capabilities = OnlinePlaylistCapabilities {
        allow_sort: false,
        allow_platform_switch: false,
        allow_filter_tags: false,
        allow_open_collection: false,
        allow_share_link: false,
        allow_text_filter: false,
    };
    let mut locked_model = OnlinePlaylistModel::new(Arc::new(locked));
    locked_model.set_share_link_draft("https://music.example.invalid/p/1");
    assert_eq!(locked_model.resolve_sort_selected(OnlinePlaylistSort::New, 42), None);
    assert_eq!(
        locked_model.resolve_platform_selected(OnlinePlaylistProvider::Kg, 42),
        None
    );
    assert_eq!(locked_model.resolve_filter_popover_changed(true, 42), None);
    assert_eq!(
        locked_model.resolve_filter_selected(&snap.filter_groups[0].tags[0], 42),
        None
    );
    assert_eq!(locked_model.resolve_filter_changed("a", 42), None);
    assert_eq!(locked_model.resolve_share_open(42), None);
    assert_eq!(locked_model.resolve_share_link_submit(42), None);
    // Closing popover/modal remains allowed even when opening capability is off
    assert_eq!(
        locked_model.resolve_filter_popover_changed(false, 42),
        Some(OnlinePlaylistEvent::FilterPopoverChanged {
            open: false,
            generation: 42,
        })
    );
    assert_eq!(
        locked_model.resolve_share_close(42),
        Some(OnlinePlaylistEvent::ShareClose { generation: 42 })
    );
}

#[test]
fn private_share_text_never_formats_in_debug() {
    let event=OnlinePlaylistEvent::ShareLinkSubmitted {source:OnlinePlaylistProvider::Wy,link:"https://example.invalid/token-private".into(),generation:9};
    assert_eq!(format!("{event:?}"),"ShareLinkSubmitted(<redacted>)");
}
