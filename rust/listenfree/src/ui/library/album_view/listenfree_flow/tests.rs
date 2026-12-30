//! Standalone unit tests for ListenFree's Cover Flow album view (`layout` + `model`).
//! Compiled and executed directly under `rustc --edition=2024 --test -D warnings`.

use std::sync::Arc;

use super::layout::{
    self, ANGLE_DURATION_MS, ARTWORK_LARGE_BASE_PX, ARTWORK_MAX_DECODE_PX, CARD_BASE_HEIGHT,
    CARD_BASE_WIDTH, CARD_CORNER_RADIUS, CARD_ROTATION_DEG, COVER_CORNER_RADIUS, CoverTarget,
    DEFAULT_COLLECTION_TINT_RGB, DEFAULT_PERSPECTIVE_DISTANCE_PX, DEFAULT_SELECTED_INDEX,
    DELEGATE_WINDOW_RADIUS, FLOW_TOP_Y, FlowEasing, FlowLocale, FlowPalette, FlowStrings,
    HOVER_BEZIER, HOVER_DURATION_MS, HOVER_SCALE, INTERACTIVE_RADIUS, LAYOUT_SCALE_MIN,
    LOADER_ACTIVE_RADIUS, MOTION_BEZIER, MOTION_DURATION_MS, OFFSET_STEP_1, OFFSET_STEP_2,
    OFFSET_STEP_3, OFFSET_STEP_EXTRA, OPACITY_DURATION_MS, PointF32, REFLECTION_BASE_SIZE,
    REFLECTION_GRADIENT_MID_STOP, REFLECTION_LAYER_OPACITY, REFLECTION_SOURCE_RADIUS,
    REFLECTION_TOP_OFFSET, RectF32, SizeF32, VERTICAL_STEP_Y, Z_BASE,
};
use super::model::{
    self, FlowAlbumItem, FlowCardBinding, FlowConfig, FlowEvent, FlowGeometryMode,
    FlowNavigationState, FlowSnapshot, FlowState,
};

fn approx_eq(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

fn approx_eq_f64(a: f64, b: f64, eps: f64) -> bool {
    (a - b).abs() <= eps
}

fn make_album(id: i64, title: &str, artist: &str) -> FlowAlbumItem {
    FlowAlbumItem {
        album_id: id,
        title: title.to_string(),
        artist: artist.to_string(),
        color_rgb: None,
        cover_uri: None,
        request_artwork: true,
    }
}

fn make_snapshot(generation: u64, filter_text: &str, albums: Vec<FlowAlbumItem>) -> FlowSnapshot {
    FlowSnapshot {
        generation,
        filter_text: filter_text.to_string(),
        albums: Arc::from(albums),
    }
}

#[test]
fn qml_constants_and_palette_tokens_match_pinned_source() {
    assert_eq!(DEFAULT_SELECTED_INDEX, 1);
    assert_eq!(DELEGATE_WINDOW_RADIUS, 4);
    assert_eq!(LOADER_ACTIVE_RADIUS, 3);
    assert_eq!(REFLECTION_SOURCE_RADIUS, 3);
    assert_eq!(INTERACTIVE_RADIUS, 2);
    assert_eq!(FLOW_TOP_Y, 82.0);
    assert_eq!(CARD_BASE_WIDTH, 290.0);
    assert_eq!(CARD_BASE_HEIGHT, 365.0);
    assert_eq!(CARD_CORNER_RADIUS, 24.0);
    assert_eq!(COVER_CORNER_RADIUS, 18.0);
    assert_eq!(OFFSET_STEP_1, 182.0);
    assert_eq!(OFFSET_STEP_2, 328.0);
    assert_eq!(OFFSET_STEP_3, 450.0);
    assert_eq!(OFFSET_STEP_EXTRA, 110.0);
    assert_eq!(VERTICAL_STEP_Y, 16.0);
    assert_eq!(Z_BASE, 30);
    assert_eq!(CARD_ROTATION_DEG, 28.0);
    assert_eq!(MOTION_DURATION_MS, 240.0);
    assert_eq!(MOTION_BEZIER, [0.77, 0.0, 0.175, 1.0]);
    assert_eq!(OPACITY_DURATION_MS, 150.0);
    assert_eq!(ANGLE_DURATION_MS, 240.0);
    assert_eq!(HOVER_SCALE, 1.016);
    assert_eq!(HOVER_DURATION_MS, 120.0);
    assert_eq!(HOVER_BEZIER, [0.23, 1.0, 0.32, 1.0]);
    assert_eq!(REFLECTION_TOP_OFFSET, 362.0);
    assert_eq!(REFLECTION_LAYER_OPACITY, 0.18);
    assert_eq!(REFLECTION_BASE_SIZE, 274.0);
    assert_eq!(REFLECTION_GRADIENT_MID_STOP, 0.48);
    assert_eq!(ARTWORK_LARGE_BASE_PX, 640.0);
    assert_eq!(ARTWORK_MAX_DECODE_PX, 2400.0);
    assert_eq!(DEFAULT_COLLECTION_TINT_RGB, 0xEF_B5_2C);

    let light = FlowPalette::for_theme(false, false);
    assert_eq!(light.header_title_rgb, 0x20_26_2B);
    assert_eq!(light.header_count_rgb, 0x4E_58_64);
    assert_eq!(light.card_active_tint_rgba, 0x77_7F_84_8A);
    assert_eq!(light.card_inactive_tint_rgba, 0x7F_87_8C_64);
    assert_eq!(light.card_active_edge_rgba, 0xFF_FF_FF_D9);
    assert_eq!(light.card_inactive_edge_rgba, 0xFF_FF_FF_AA);
    assert_eq!(light.card_edge_rgba(true) & 0xFF, 119); // round(217 * 0.55)
    assert_eq!(light.card_edge_rgba(false) & 0xFF, 94); // round(170 * 0.55)
    assert_eq!(light.reflection_stop_0_rgba, 0xD7_D9_DB_16);
    assert_eq!(light.reflection_stop_mid_rgba, 0xD7_D9_DB_B8);
    assert_eq!(light.reflection_stop_1_rgba, 0xD8_DA_DC_FF);

    let dark = FlowPalette::for_theme(true, true);
    assert_eq!(dark.header_title_rgb, 0xF9_FB_FF);
    assert_eq!(dark.header_count_rgb, 0xD4_DC_E5);
    assert_eq!(dark.card_active_tint_rgba, 0x47_53_5D_B1);
    assert_eq!(dark.card_inactive_tint_rgba, 0x31_3A_42_8C);
    assert_eq!(dark.reflection_stop_0_rgba, 0x15_1B_21_16);
    assert_eq!(dark.reflection_stop_mid_rgba, 0x15_1B_21_B8);
    assert_eq!(dark.reflection_stop_1_rgba, 0x15_1B_21_FF);

    let zh = FlowStrings::for_locale(FlowLocale::ZhCn);
    assert_eq!(zh.albums_title, "专辑");
    assert_eq!(zh.format_album_count(12), "12 张专辑");
    assert_eq!(zh.format_empty_search("abc"), "没有找到“abc”");

    let en = FlowStrings::for_locale(FlowLocale::EnUs);
    assert_eq!(en.albums_title, "Albums");
    assert_eq!(en.format_album_count(12), "12 albums");
    assert_eq!(en.format_empty_search("abc"), "No results for “abc”");
    assert_eq!(FlowLocale::from_tag("en-US"), FlowLocale::EnUs);
    assert_eq!(FlowLocale::from_tag("zh-CN"), FlowLocale::ZhCn);
}

#[test]
fn empty_single_and_default_selection_bounds_are_finite_and_clamped() {
    let mut state = FlowState::new(FlowConfig::default());
    assert_eq!(state.selected_album_index(), 1);
    assert!(!state.position_restored());
    assert_eq!(state.loaded_album_count(), 0);

    // Empty library snapshot keeps position_restored = false (LibraryPage.qml:29).
    let (accepted, events) = state.sync_snapshot(make_snapshot(1, "", vec![]), 0.0);
    assert!(accepted);
    assert!(events.is_empty());
    assert!(!state.position_restored());
    assert_eq!(state.loaded_album_count(), 0);
    assert!(state.selected_album().is_none());
    let empty_frame = state.build_render_frame();
    assert!(empty_frame.empty_search_text.is_none());
    assert!(empty_frame.cards.is_empty());
    assert!(empty_frame.reflections.is_empty());

    // Wheel & click on empty state produce nothing.
    assert!(state.step_wheel(-120.0, 10.0).is_empty());
    assert!(state.select_index(5, 10.0).is_empty());
    assert!(state.activate_selected().is_none());

    // Single album clamps default index 1 -> 0 and marks position_restored.
    let (accepted, events) = state.sync_snapshot(
        make_snapshot(2, "", vec![make_album(10, "Solo", "Artist A")]),
        20.0,
    );
    assert!(accepted);
    assert_eq!(state.selected_album_index(), 0);
    assert_eq!(state.selected_album_id(), Some(10));
    assert!(state.position_restored());
    assert_eq!(state.loaded_album_count(), 1);
    assert!(events.iter().any(|e| matches!(
        e,
        FlowEvent::PersistAlbumIndex {
            album_index: 0,
            album_id: 10,
            is_filtered: false,
            ..
        }
    )));

    // Wheel does NOT wrap around at either boundary.
    assert!(state.step_wheel(-120.0, 30.0).is_empty());
    assert!(state.step_wheel(120.0, 40.0).is_empty());
    assert_eq!(state.selected_album_index(), 0);

    // Fresh state with >= 2 albums selects index 1 by default (LibraryPage.qml:26).
    let mut state2 = FlowState::new(FlowConfig::default());
    let albums: Vec<_> = (0..5)
        .map(|i| make_album(100 + i, &format!("Album {i}"), "Artist"))
        .collect();
    let (accepted, _) = state2.sync_snapshot(make_snapshot(1, "", albums), 0.0);
    assert!(accepted);
    assert_eq!(state2.selected_album_index(), 1);
    assert_eq!(state2.selected_album_id(), Some(101));

    // Stepping past ends clamps cleanly without modulo wrap.
    state2.step_wheel(120.0, 10.0);
    assert_eq!(state2.selected_album_index(), 0);
    assert!(state2.step_wheel(120.0, 20.0).is_empty());
    assert_eq!(state2.selected_album_index(), 0);

    for i in 0..10 {
        state2.step_wheel(-120.0, 30.0 + i as f64 * 10.0);
    }
    assert_eq!(state2.selected_album_index(), 4);
    assert_eq!(state2.selected_album_id(), Some(104));
}

#[test]
fn adjacent_click_selects_first_and_center_click_opens_with_page_coords() {
    let mut state = FlowState::new(FlowConfig {
        viewport_width: 1000.0,
        viewport_height: 700.0,
        dpr: 1.5,
        ..FlowConfig::default()
    });
    let mut albums: Vec<_> = (0..7)
        .map(|i| make_album(10 + i, &format!("Album {i}"), &format!("Artist {i}")))
        .collect();
    albums[2].color_rgb = Some(0x12_34_56);
    state.sync_snapshot(make_snapshot(1, "", albums), 0.0);
    assert_eq!(state.selected_album_index(), 1);

    let frame = state.build_render_frame();
    // Distance 3 card is loaded for animation pre-warm but NOT interactive.
    let card_dist_3 = frame
        .cards
        .iter()
        .find(|c| c.binding.album_index == 4)
        .unwrap();
    assert!(card_dist_3.visual_loaded);
    assert!(!card_dist_3.interactive);
    assert!(state.click_card_bound(card_dist_3.binding, 10.0).is_empty());
    assert_eq!(state.selected_album_index(), 1);

    // Distance 4 card is in window but neither visual_loaded nor interactive.
    let card_dist_4 = frame
        .cards
        .iter()
        .find(|c| c.binding.album_index == 5)
        .unwrap();
    assert!(!card_dist_4.visual_loaded);
    assert!(!card_dist_4.interactive);
    assert!(state.click_card_bound(card_dist_4.binding, 10.0).is_empty());

    // Adjacent card (index 2, distance 1) selects first and does NOT emit OpenAlbumRequested.
    let card_adj = frame
        .cards
        .iter()
        .find(|c| c.binding.album_index == 2)
        .unwrap();
    assert!(card_adj.interactive);
    let evs = state.click_card_bound(card_adj.binding, 10.0);
    assert!(evs.iter().any(|e| matches!(
        e,
        FlowEvent::SelectionChanged { binding, previous_album_id: Some(11) } if binding.album_id == 12
    )));
    assert!(
        !evs.iter()
            .any(|e| matches!(e, FlowEvent::OpenAlbumRequested { .. }))
    );
    assert_eq!(state.selected_album_index(), 2);

    // Advance animation to completion, then click the now-active center card to open.
    assert!(state.tick(100.0));
    assert!(!state.tick(300.0));
    let frame2 = state.build_render_frame();
    let center = frame2.cards.iter().find(|c| c.is_active).unwrap();
    assert_eq!(center.binding.album_id, 12);
    let open_evs = state.click_card_bound(center.binding, 310.0);
    assert_eq!(open_evs.len(), 1);
    match &open_evs[0] {
        FlowEvent::OpenAlbumRequested {
            binding,
            title,
            artist,
            tint_rgb,
            cover_target,
            cover_pixel_size,
            geometry_mode,
            angle_deg,
            source_frame,
            source_artwork,
            flat_source_frame,
            flat_source_artwork,
            projected_source_frame,
            projected_source_artwork,
            projected_frame_corners,
            projected_artwork_corners,
        } => {
            assert_eq!(binding.album_id, 12);
            assert_eq!(title, "Album 2");
            assert_eq!(artist, "Artist 2");
            assert_eq!(*tint_rgb, 0x12_34_56);
            assert_eq!(*cover_target, CoverTarget::LibraryAlbum(12));
            assert_eq!(*cover_pixel_size, 960); // ceil(640 * 1.5)
            assert_eq!(*geometry_mode, FlowGeometryMode::FlatFallback);
            assert!(approx_eq(*angle_deg, 0.0, 1e-4));
            // Page coordinates add FLOW_TOP_Y = 82.0 to flow-local y.
            assert!(approx_eq(
                source_frame.y,
                center.unprojected_bounds.y + FLOW_TOP_Y,
                1e-3
            ));
            assert!(approx_eq(
                source_artwork.y,
                center.artwork_unprojected_rect.y + FLOW_TOP_Y,
                1e-3
            ));
            assert_eq!(source_frame, flat_source_frame);
            assert_eq!(source_artwork, flat_source_artwork);
            // At settled 0° angle, flat and projected rects agree exactly.
            assert!(approx_eq(projected_source_frame.x, flat_source_frame.x, 1e-3));
            assert!(approx_eq(projected_source_frame.y, flat_source_frame.y, 1e-3));
            assert!(approx_eq(
                projected_source_frame.width,
                flat_source_frame.width,
                1e-3
            ));
            assert!(approx_eq(
                projected_source_frame.height,
                flat_source_frame.height,
                1e-3
            ));
            assert!(approx_eq(
                projected_source_artwork.x,
                flat_source_artwork.x,
                1e-3
            ));
            assert_eq!(
                *projected_frame_corners,
                center.corners.offset_y(FLOW_TOP_Y)
            );
            assert_eq!(
                *projected_artwork_corners,
                center.artwork_corners.offset_y(FLOW_TOP_Y)
            );
        }
        other => panic!("expected OpenAlbumRequested, got {other:?}"),
    }

    // Default tint fallback `#efb52c` when album color_rgb is None.
    state.select_index(0, 400.0);
    assert_eq!(
        state.activate_selected().and_then(|e| match e {
            FlowEvent::OpenAlbumRequested { tint_rgb, .. } => Some(tint_rgb),
            _ => None,
        }),
        Some(DEFAULT_COLLECTION_TINT_RGB)
    );
}

#[test]
fn filtering_same_title_ids_reorder_and_stale_events_are_handled() {
    let mut state = FlowState::new(FlowConfig::default());
    // Two distinct albums share the exact same title.
    let initial = vec![
        make_album(1, "Greatest Hits", "Artist A"),
        make_album(2, "Greatest Hits", "Artist B"),
        make_album(3, "Blue Horizon", "Artist C"),
    ];
    let (ok, _) = state.sync_snapshot(make_snapshot(10, "", initial), 0.0);
    assert!(ok);
    assert_eq!(state.selected_album_index(), 1);
    assert_eq!(state.selected_album_id(), Some(2));
    let old_token = state.snapshot_token();
    let stale_binding = FlowCardBinding {
        album_id: 2,
        album_index: 1,
        generation: 10,
        snapshot_token: old_token,
    };

    // Late lower generation and duplicate generation are rejected.
    let (ok_old, ev_old) = state.sync_snapshot(make_snapshot(9, "", vec![]), 5.0);
    assert!(!ok_old);
    assert!(ev_old.is_empty());
    let (ok_dup, ev_dup) = state.sync_snapshot(make_snapshot(10, "", vec![]), 6.0);
    assert!(!ok_dup);
    assert!(ev_dup.is_empty());

    // Reorder snapshot (same title, album_id 2 moves from index 1 -> 2).
    let reordered = vec![
        make_album(3, "Blue Horizon", "Artist C"),
        make_album(1, "Greatest Hits", "Artist A"),
        make_album(2, "Greatest Hits", "Artist B"),
    ];
    let (ok, _) = state.sync_snapshot(make_snapshot(11, "", reordered), 10.0);
    assert!(ok);
    assert_eq!(state.selected_album_index(), 2);
    assert_eq!(state.selected_album_id(), Some(2));
    assert_ne!(state.snapshot_token(), old_token);

    // Clicking stale binding from gen 10 / old_token is rejected even though id 2 exists.
    assert!(state.click_card_bound(stale_binding, 15.0).is_empty());
    assert!(!state.set_card_hovered(stale_binding, true, 15.0));

    // A -> B -> A forged generation test: even if a binding claims matching generation
    // but an older snapshot_token, it is strictly rejected.
    let forged = FlowCardBinding {
        album_id: 2,
        album_index: 2,
        generation: 11,
        snapshot_token: old_token,
    };
    assert!(state.click_card_bound(forged, 16.0).is_empty());

    // Non-matching filter shows empty-search string (LibraryPage.qml:492-493).
    assert_eq!(layout::normalize_filter_term("  Greatest  "), "greatest");
    assert!(layout::matches_album_title("Greatest Hits", "greatest"));
    assert!(!layout::matches_album_title("Blue Horizon", "greatest"));

    let (ok, _) = state.sync_snapshot(make_snapshot(12, "no-such-album", vec![]), 20.0);
    assert!(ok);
    let empty_frame = state.build_render_frame();
    assert_eq!(
        empty_frame.empty_search_text.as_deref(),
        Some("没有找到“no-such-album”")
    );
    assert!(empty_frame.cards.is_empty());
    assert!(empty_frame.reflections.is_empty());

    // Filtering narrows back to 1 matching album (distinct from previous id 2).
    let (ok, _) = state.sync_snapshot(
        make_snapshot(13, "blue", vec![make_album(3, "Blue Horizon", "Artist C")]),
        30.0,
    );
    assert!(ok);
    assert_eq!(state.selected_album_index(), 0);
    assert_eq!(state.selected_album_id(), Some(3));
    let filtered_frame = state.build_render_frame();
    assert!(filtered_frame.empty_search_text.is_none());
    assert_eq!(filtered_frame.cards.len(), 1);
}

#[test]
fn bounded_window_and_o1_selected_lookup_on_100k_albums() {
    const TOTAL: usize = 100_000;
    let albums: Arc<[FlowAlbumItem]> = (0..TOTAL)
        .map(|i| make_album(i as i64 + 1, &format!("A{i}"), "Artist"))
        .collect::<Vec<_>>()
        .into();
    let mut state = FlowState::new(FlowConfig {
        remembered_album_index: TOTAL - 1,
        ..FlowConfig::default()
    });
    let (ok, _) = state.sync_snapshot(
        FlowSnapshot {
            generation: 1,
            filter_text: String::new(),
            albums,
        },
        0.0,
    );
    assert!(ok);
    assert_eq!(state.selected_album_index(), TOTAL - 1);
    assert_eq!(state.selected_album().unwrap().album_id, TOTAL as i64);

    // At the end boundary, only [99_995..=99_999] = 5 delegates exist.
    assert_eq!(state.loaded_album_count(), 5);
    let end_frame = state.build_render_frame();
    assert_eq!(end_frame.cards.len(), 5);
    assert_eq!(end_frame.reflections.len(), 4); // distance <= 3

    // In the middle of 100k albums, exactly 9 delegates (±4) and 7 reflections (±3).
    state.select_index(50_000, 10.0);
    assert_eq!(state.loaded_album_count(), 9);
    let mid_frame = state.build_render_frame();
    assert_eq!(mid_frame.cards.len(), 9);
    assert_eq!(
        mid_frame.cards.iter().filter(|c| c.visual_loaded).count(),
        7
    );
    assert_eq!(mid_frame.cards.iter().filter(|c| c.interactive).count(), 5);
    assert_eq!(mid_frame.reflections.len(), 7);
    // Back-to-front sort guarantees active center card (z=30) paints last on top.
    assert_eq!(mid_frame.cards.last().unwrap().z_index, 30);
    assert!(mid_frame.cards.last().unwrap().is_active);
    assert_eq!(mid_frame.cards.first().unwrap().z_index, 26);

    // Verify O(1) slot+ID check: if slot 50_000 changes ID, selected_album() returns None
    // without scanning the other 99,999 entries.
    let mut moved: Vec<FlowAlbumItem> = (0..TOTAL)
        .map(|i| make_album(i as i64 + 1, &format!("A{i}"), "Artist"))
        .collect();
    moved.swap(0, 50_000);
    // Replace snapshot directly without touching selected_album_index? We test via normal
    // sync_snapshot locating the moved ID on snapshot replacement (not during render).
    let (ok, _) = state.sync_snapshot(
        FlowSnapshot {
            generation: 2,
            filter_text: String::new(),
            albums: moved.into(),
        },
        20.0,
    );
    assert!(ok);
    assert_eq!(state.selected_album_index(), 0);
    assert_eq!(state.selected_album().unwrap().album_id, 50_001);
    assert_eq!(state.loaded_album_count(), 5); // [0..=4]
}

#[test]
fn multi_viewport_layout_matrix_640_800_1000_1400_2560() {
    let cases = [
        (640.0_f32, 480.0_f32, 0.85_f32),
        (800.0, 600.0, 800.0 / 833.0),
        (1000.0, 700.0, 1.0),
        (1400.0, 900.0, 1.0),
        (2560.0, 1600.0, 1.0),
    ];

    for (w, h, expected_scale) in cases {
        let m = layout::compute_flow_metrics(w, h);
        assert!(
            approx_eq(m.layout_scale, expected_scale, 1e-4),
            "w={w} h={h}"
        );
        assert!(m.layout_scale >= LAYOUT_SCALE_MIN && m.layout_scale <= 1.0);
        assert!(approx_eq(m.flow_height, h - FLOW_TOP_Y, 1e-4));
        assert!(approx_eq(m.card_width, 290.0 * m.layout_scale, 1e-3));
        assert!(approx_eq(m.card_height, 365.0 * m.layout_scale, 1e-3));
        let expected_top = ((m.flow_height - 96.0 - 365.0 * m.layout_scale) * 0.5 + 16.0).max(24.0);
        assert!(approx_eq(m.card_top, expected_top, 1e-3));
        assert!(approx_eq(
            m.reflection_clip_y,
            m.card_top + 362.0 * m.layout_scale,
            1e-3
        ));
        assert!(approx_eq(m.reflection_size, 274.0 * m.layout_scale, 1e-3));

        // Verify horizontal offsets (182 / 328 / 450 / +110) and vertical 16px steps.
        assert!(approx_eq(
            layout::album_offset_x(0, m.layout_scale),
            0.0,
            1e-4
        ));
        assert!(approx_eq(
            layout::album_offset_x(1, m.layout_scale),
            182.0 * m.layout_scale,
            1e-3
        ));
        assert!(approx_eq(
            layout::album_offset_x(-2, m.layout_scale),
            -328.0 * m.layout_scale,
            1e-3
        ));
        assert!(approx_eq(
            layout::album_offset_x(3, m.layout_scale),
            450.0 * m.layout_scale,
            1e-3
        ));
        assert!(approx_eq(
            layout::album_offset_x(4, m.layout_scale),
            560.0 * m.layout_scale,
            1e-3
        ));
        assert!(approx_eq(
            layout::vertical_offset_y(2, m.layout_scale),
            32.0 * m.layout_scale,
            1e-3
        ));
    }

    // Extremely short height clamps layoutScale to 0.85 and cardTop to 24.0.
    let short = layout::compute_flow_metrics(1200.0, 200.0);
    assert!(approx_eq(short.layout_scale, 0.85, 1e-4));
    assert!(approx_eq(short.card_top, 24.0, 1e-4));
}

#[test]
fn animations_bezier_midflight_retarget_idle_stop_and_reduced_motion() {
    // Bezier [0.77, 0, 0.175, 1] is easeInOutQuart (slightly asymmetric since 1 - 0.77 != 0.175).
    let ease = FlowEasing::CubicBezier(MOTION_BEZIER);
    assert_eq!(ease.eval(0.0), 0.0);
    assert_eq!(ease.eval(1.0), 1.0);
    assert!(approx_eq_f64(ease.eval(0.25), 0.052889, 1e-4));
    assert!(approx_eq_f64(ease.eval(0.5), 0.595971, 1e-4));
    assert!(approx_eq_f64(ease.eval(0.75), 0.956282, 1e-4));
    assert!(ease.eval(0.2) < 0.2);
    assert!(ease.eval(0.8) > 0.8);

    // Bright style scales durations by 0.72.
    assert_eq!(
        layout::effective_duration_ms(240.0, true, false, false),
        240.0
    );
    assert_eq!(
        layout::effective_duration_ms(240.0, true, true, false),
        173.0
    );
    assert_eq!(
        layout::effective_duration_ms(240.0, false, false, false),
        0.0
    );
    assert_eq!(layout::effective_duration_ms(240.0, true, false, true), 0.0);

    let mut state = FlowState::new(FlowConfig::default());
    let albums: Vec<_> = (0..6)
        .map(|i| make_album(i + 1, &format!("A{i}"), "Ar"))
        .collect();
    state.sync_snapshot(make_snapshot(1, "", albums), 0.0);
    assert!(!state.tick(0.0)); // zero idle frames on initial load

    // Wheel step starts 240ms offset/scale/angle and 150ms opacity animations.
    state.step_wheel(-120.0, 100.0); // 1 -> 2
    assert!(state.is_animating());
    assert!(state.tick(180.0));
    let mid = state.build_render_frame();
    let card_1_mid = mid
        .cards
        .iter()
        .find(|c| c.binding.album_index == 1)
        .unwrap();
    // Card 1 moving from center (0°, 1.0) to left (+28°, 0.88).
    assert!(card_1_mid.angle_deg > 0.0 && card_1_mid.angle_deg < 28.0);
    assert!(card_1_mid.scale < 1.0 && card_1_mid.scale > 0.88);
    assert!(card_1_mid.opacity < 1.0 && card_1_mid.opacity > 0.86);

    // Mid-flight retarget back to index 1 keeps current interpolated value (no pop).
    let prev_angle = card_1_mid.angle_deg;
    state.step_wheel(120.0, 180.0); // 2 -> 1
    let retarget_frame = state.build_render_frame();
    let card_1_rt = retarget_frame
        .cards
        .iter()
        .find(|c| c.binding.album_index == 1)
        .unwrap();
    assert!(approx_eq(card_1_rt.angle_deg, prev_angle, 1e-4));

    // After 240ms, all animations settle and tick() returns false (zero idle redraws).
    assert!(!state.tick(450.0));
    assert!(!state.is_animating());
    let settled = state.build_render_frame();
    let card_1_done = settled
        .cards
        .iter()
        .find(|c| c.binding.album_index == 1)
        .unwrap();
    assert!(approx_eq(card_1_done.angle_deg, 0.0, 1e-4));
    assert!(approx_eq(card_1_done.scale, 1.0, 1e-4));
    assert!(approx_eq(card_1_done.opacity, 1.0, 1e-4));

    // Hover scale animates to 1.016 over 120ms.
    assert!(state.set_card_hovered(card_1_done.binding, true, 500.0));
    assert!(state.tick(560.0));
    assert!(!state.tick(650.0));
    let hovered_frame = state.build_render_frame();
    let hovered_card = hovered_frame.cards.iter().find(|c| c.is_active).unwrap();
    assert!(approx_eq(hovered_card.hover_scale, 1.016, 1e-4));
    assert!(approx_eq(hovered_card.effective_scale, 1.016, 1e-4));

    // Reduced motion snaps ALL properties including Y-axis angle immediately.
    let mut rm_cfg = state.config();
    rm_cfg.reduced_motion = true;
    state.sync_config(rm_cfg, 700.0);
    state.step_wheel(-120.0, 700.0);
    assert!(!state.is_animating());
    assert!(!state.tick(700.0));
    let rm_frame = state.build_render_frame();
    let left_card = rm_frame
        .cards
        .iter()
        .find(|c| c.relative_index == -1)
        .unwrap();
    assert!(approx_eq(left_card.angle_deg, 28.0, 1e-4));
    assert!(approx_eq(left_card.opacity, 0.86, 1e-4));
}

#[test]
fn dpr_scaling_and_reflection_shared_decode_contract() {
    assert_eq!(layout::artwork_large_pixels(1.0), 640);
    assert_eq!(layout::artwork_large_pixels(1.25), 800);
    assert_eq!(layout::artwork_large_pixels(1.5), 960);
    assert_eq!(layout::artwork_large_pixels(2.0), 1280);
    assert_eq!(layout::artwork_large_pixels(4.0), 2400);
    assert_eq!(layout::artwork_large_pixels(0.5), 640);
    assert_eq!(layout::artwork_large_pixels(f32::NAN), 640);
    assert!(approx_eq(layout::physical_border_width(2.0), 0.5, 1e-4));
    assert!(approx_eq(
        layout::physical_border_width(f32::INFINITY),
        1.0,
        1e-4
    ));

    let mut state = FlowState::new(FlowConfig {
        viewport_width: 1400.0,
        viewport_height: 900.0,
        dpr: 2.0,
        dark_mode: true,
        ..FlowConfig::default()
    });
    let albums: Vec<_> = (0..7)
        .map(|i| make_album(i + 1, &format!("Album {i}"), "Artist"))
        .collect();
    state.sync_snapshot(make_snapshot(1, "", albums), 0.0);
    state.select_index(3, 0.0);
    state.tick(500.0);

    let frame = state.build_render_frame();
    assert_eq!(frame.reflections.len(), 7); // distance <= 3

    for refl in &frame.reflections {
        let card = frame
            .cards
            .iter()
            .find(|c| c.binding == refl.binding)
            .unwrap();
        // Reflection shares exact decoded cover key & pixel size with primary CoverArt.
        assert_eq!(refl.cover_target, card.cover_target);
        assert_eq!(refl.cover_pixel_size, card.cover_pixel_size);
        assert_eq!(refl.cover_pixel_size, 1280);
        assert!(refl.flip_y);
        assert!(approx_eq(refl.layer_opacity, 0.18, 1e-5));
        assert_eq!(refl.gradient_stops[0], (0.0, 0x15_1B_21_16));
        assert_eq!(refl.gradient_stops[1], (0.48, 0x15_1B_21_B8));
        assert_eq!(refl.gradient_stops[2], (1.0, 0x15_1B_21_FF));

        let expected_item_op = match refl.distance {
            0 => 1.0,
            1 => 0.82,
            2 => 0.42,
            _ => 0.0,
        };
        assert!(approx_eq(refl.item_opacity, expected_item_op, 1e-5));
        assert!(approx_eq(
            refl.effective_opacity,
            0.18 * expected_item_op,
            1e-5
        ));
        // QML reflection omits vertical distance * 16 drop.
        assert!(approx_eq(
            refl.center.y,
            frame.metrics.reflection_clip_y + 274.0 * 0.5,
            1e-3
        ));
        assert!(approx_eq(
            refl.rect.width,
            274.0 * layout::spatial_scale(refl.distance),
            1e-3
        ));
    }
}

#[test]
fn true_y_axis_perspective_quad_geometry_has_no_fake_skew() {
    let center = PointF32::new(500.0, 300.0);
    let size = SizeF32::new(290.0, 365.0);
    let d = DEFAULT_PERSPECTIVE_DISTANCE_PX;

    let center_q = layout::project_y_axis_quad(center, size, 0.0, d);
    assert!(center_q.is_finite());
    assert!(approx_eq(center_q.left_edge_height(), 365.0, 1e-3));
    assert!(approx_eq(center_q.right_edge_height(), 365.0, 1e-3));
    assert!(approx_eq(center_q.top_left.y, center_q.top_right.y, 1e-3));

    // Left card (+28°): left edge approaches camera (taller), right edge recedes (shorter).
    let left_q = layout::project_y_axis_quad(center, size, 28.0, d);
    assert!(left_q.is_finite());
    assert!(left_q.left_edge_height() > 365.0);
    assert!(left_q.right_edge_height() < 365.0);
    assert!(left_q.left_edge_height() > left_q.right_edge_height());
    // Horizontal foreshortening (not a shear): top & bottom y are vertically symmetric around center.
    assert!(approx_eq(
        (left_q.top_left.y + left_q.bottom_left.y) * 0.5,
        center.y,
        1e-3
    ));
    assert!(approx_eq(
        (left_q.top_right.y + left_q.bottom_right.y) * 0.5,
        center.y,
        1e-3
    ));

    // Right card (-28°): mirror symmetric to left card.
    let right_q = layout::project_y_axis_quad(center, size, -28.0, d);
    assert!(approx_eq(
        right_q.left_edge_height(),
        left_q.right_edge_height(),
        1e-3
    ));
    assert!(approx_eq(
        right_q.right_edge_height(),
        left_q.left_edge_height(),
        1e-3
    ));

    // Coplanar artwork corners project strictly inside the card quad.
    let card_rect = RectF32::new(center.x - 145.0, center.y - 182.5, 290.0, 365.0);
    let art_rect = layout::cover_rect_for_card(card_rect, 1.0);
    let art_q = layout::project_subrect_on_y_axis_plane(center, art_rect, 28.0, d);
    assert!(art_q.is_finite());
    assert!(art_q.top_left.x > left_q.top_left.x);
    assert!(art_q.top_right.x < left_q.top_right.x);
    assert!(art_q.top_left.y > left_q.top_left.y);
    assert!(art_q.bottom_right.y < left_q.bottom_right.y);
}

#[test]
fn non_finite_inputs_network_urls_and_memory_toggle_are_safe() {
    let m = layout::compute_flow_metrics(f32::NAN, f32::NEG_INFINITY);
    assert_eq!(m.flow_width, 0.0);
    assert_eq!(m.flow_height, 0.0);
    assert!(m.layout_scale.is_finite());
    assert_eq!(m.layout_scale, LAYOUT_SCALE_MIN);
    assert_eq!(layout::wheel_step_direction(0.0), None);
    assert_eq!(layout::wheel_step_direction(f64::NAN), None);
    assert_eq!(layout::wheel_step_direction(f64::INFINITY), None);
    assert_eq!(layout::wheel_step_direction(-1.0), Some(1));
    assert_eq!(layout::wheel_step_direction(1.0), Some(-1));

    // No network cover fetches permitted.
    assert_eq!(
        layout::resolve_cover_target(1, Some("https://example.com/a.jpg"), true),
        CoverTarget::None
    );
    assert_eq!(
        layout::resolve_cover_target(1, Some("http://example.com/a.jpg"), true),
        CoverTarget::None
    );
    assert_eq!(
        layout::resolve_cover_target(1, Some("image://artwork/foo"), true),
        CoverTarget::None
    );
    assert_eq!(
        layout::resolve_cover_target(1, None, false),
        CoverTarget::None
    );
    assert_eq!(
        layout::resolve_cover_target(1, Some("!bundled:cover.png"), true),
        CoverTarget::AssetUri("!bundled:cover.png".into())
    );
    assert_eq!(
        layout::resolve_cover_target(1, Some("file:///C:/Music/c.jpg"), true),
        CoverTarget::LocalFile("C:/Music/c.jpg".into())
    );

    // Non-finite perspective distance falls back safely.
    let safe_q = layout::project_y_axis_quad(
        PointF32::new(100.0, 100.0),
        SizeF32::new(290.0, 365.0),
        28.0,
        f32::NAN,
    );
    assert!(safe_q.is_finite());

    // Remember scroll position true -> false resets selectedAlbumIndex to 0 (LibraryPage.qml:64).
    let mut state = FlowState::new(FlowConfig {
        remember_scroll_position: true,
        remembered_album_index: 3,
        ..FlowConfig::default()
    });
    let albums: Vec<_> = (0..6)
        .map(|i| make_album(i + 1, &format!("A{i}"), "Ar"))
        .collect();
    state.sync_snapshot(make_snapshot(1, "", albums), 0.0);
    assert_eq!(state.selected_album_index(), 3);

    let saved = state.save_navigation_state();
    assert_eq!(saved.album_index, 3);
    assert_eq!(saved.album_id, Some(4));

    let mut cfg = state.config();
    cfg.remember_scroll_position = false;
    state.sync_config(cfg, 10.0);
    assert_eq!(state.selected_album_index(), 0);
    assert_eq!(state.selected_album_id(), Some(1));

    // Restoring saved navigation state recovers exact album ID.
    state.restore_navigation_state(
        FlowNavigationState {
            album_index: 3,
            album_id: Some(4),
        },
        20.0,
    );
    assert_eq!(state.selected_album_index(), 3);

    // Disabling flow clears the bounded delegate window immediately.
    cfg.flow_enabled = false;
    state.sync_config(cfg, 30.0);
    assert_eq!(state.loaded_album_count(), 0);
    assert!(state.build_render_frame().cards.is_empty());

    // Backwards / non-finite now_ms snaps animator cleanly without panicking.
    cfg.flow_enabled = true;
    state.sync_config(cfg, 40.0);
    state.step_wheel(-120.0, 50.0);
    assert!(!state.tick(f64::NAN));
    assert!(!state.is_animating());
}

#[test]
fn duplicate_ids_and_glass_lightness_scaling_stay_sound() {
    let mut state = FlowState::new(FlowConfig::default());
    // Defensive check against malformed duplicate IDs in snapshot.
    let albums = vec![
        make_album(42, "Dup A", "Artist"),
        make_album(42, "Dup B", "Artist"),
    ];
    let (ok, _) = state.sync_snapshot(make_snapshot(1, "", albums), 0.0);
    assert!(ok);
    let frame = state.build_render_frame();
    assert_eq!(frame.cards.len(), 2);
    assert_ne!(
        frame.cards[0].binding.album_index,
        frame.cards[1].binding.album_index
    );

    let tint = 0x47_53_5D_B1;
    let lighter = layout::scale_rgba_lightness(tint, layout::GLASS_LIGHTER_FACTOR);
    let darker = layout::scale_rgba_lightness(tint, 1.0 / layout::GLASS_DARKER_FACTOR);
    assert_eq!(lighter & 0xFF, 0xB1);
    assert_eq!(darker & 0xFF, 0xB1);
    assert!((lighter >> 24) > (tint >> 24));
    assert!((darker >> 24) < (tint >> 24));
}

#[test]
fn open_event_uses_live_delegate_geometry_mid_transition() {
    // Reproduces Dot's PR #87 mid-transition case:
    // 5 albums, initial index=1, select index=2 at 100ms, tick to 180ms, open immediately.
    let mut state = FlowState::new(FlowConfig::default());
    let albums: Vec<_> = (0..5)
        .map(|i| make_album(i + 1, &format!("A{i}"), "Ar"))
        .collect();
    state.sync_snapshot(make_snapshot(1, "", albums), 0.0);
    state.select_index(2, 100.0);
    assert!(state.tick(180.0));

    let frame = state.build_render_frame();
    let active = frame.cards.iter().find(|c| c.is_active).unwrap();
    assert!(approx_eq(active.angle_deg, -18.666666, 1e-4));
    assert!(active.unprojected_bounds.x > frame.metrics.card_base_x);
    let expected_proj_frame = active.corners.mapped_diagonal_rect().offset_y(FLOW_TOP_Y);
    let expected_proj_diag = active.corners.mapped_diagonal_rect().offset_y(FLOW_TOP_Y);
    let expected_proj_art = active.artwork_corners.mapped_diagonal_rect().offset_y(FLOW_TOP_Y);
    assert!(expected_proj_frame.x > active.unprojected_bounds.x);
    assert_eq!(expected_proj_frame, expected_proj_diag);
    // Original diagonal rectangle is deliberately not the quad AABB.
    assert!(active.corners.bounding_rect().height > expected_proj_diag.height);

    // FlatFallback mode resolves `source_frame` to flat unprojected bounds while
    // also supplying the exact projected bounds/quads.
    match state.activate_selected().unwrap() {
        FlowEvent::OpenAlbumRequested {
            geometry_mode,
            angle_deg,
            source_frame,
            source_artwork,
            flat_source_frame,
            flat_source_artwork,
            projected_source_frame,
            projected_source_artwork,
            projected_frame_corners,
            projected_artwork_corners,
            ..
        } => {
            assert_eq!(geometry_mode, FlowGeometryMode::FlatFallback);
            assert!(approx_eq(angle_deg, -18.666666, 1e-4));
            assert!(approx_eq(source_frame.x, active.unprojected_bounds.x, 1e-3));
            assert!(approx_eq(
                source_frame.y,
                active.unprojected_bounds.y + FLOW_TOP_Y,
                1e-3
            ));
            assert_eq!(source_frame, flat_source_frame);
            assert_eq!(source_artwork, flat_source_artwork);
            assert_eq!(projected_source_frame, expected_proj_frame);
            assert_eq!(projected_source_artwork, expected_proj_art);
            assert_eq!(projected_frame_corners, active.corners.offset_y(FLOW_TOP_Y));
            assert_eq!(
                projected_artwork_corners,
                active.artwork_corners.offset_y(FLOW_TOP_Y)
            );
        }
        other => panic!("expected OpenAlbumRequested, got {other:?}"),
    }

    // Projected3D mode resolves `source_frame` / `source_artwork` to the live
    // projected mappedRect diagonal (starting at the receding left edge x ≈ 542.6785,
    // matching `mapped_diagonal_rect().x` without jumping back to 531.07666).
    state.set_geometry_mode(FlowGeometryMode::Projected3D);
    match state.activate_selected().unwrap() {
        FlowEvent::OpenAlbumRequested {
            geometry_mode,
            angle_deg,
            source_frame,
            source_artwork,
            flat_source_frame,
            projected_source_frame,
            projected_source_artwork,
            ..
        } => {
            assert_eq!(geometry_mode, FlowGeometryMode::Projected3D);
            assert!(approx_eq(angle_deg, -18.666666, 1e-4));
            assert_eq!(source_frame, projected_source_frame);
            assert_eq!(source_artwork, projected_source_artwork);
            assert_eq!(source_frame, expected_proj_diag);
            assert_eq!(source_artwork, expected_proj_art);
            assert!(approx_eq(source_frame.x, expected_proj_diag.x, 1e-4));
            assert!(approx_eq(source_frame.x, 542.6785, 1e-3));
            assert!(approx_eq(flat_source_frame.x, 531.07666, 1e-3));
            assert!(source_frame.x > flat_source_frame.x);
        }
        other => panic!("expected OpenAlbumRequested, got {other:?}"),
    }
}

#[test]
fn nonzero_angle_quad_bounds_and_diagonal_vs_aabb_symmetry() {
    let center = PointF32::new(500.0, 300.0);
    let size = SizeF32::new(290.0, 365.0);
    let d = DEFAULT_PERSPECTIVE_DISTANCE_PX;

    let flat = RectF32::new(center.x - 145.0, center.y - 182.5, size.width, size.height);
    let center_q = layout::project_y_axis_quad(center, size, 0.0, d);
    assert_eq!(center_q.bounding_rect(), center_q.mapped_diagonal_rect());
    assert!(approx_eq(center_q.bounding_rect().x, flat.x, 1e-3));
    assert!(approx_eq(center_q.bounding_rect().y, flat.y, 1e-3));

    // Left card (+28°): left edge is closer (taller), right edge recedes (shorter).
    let left_q = layout::project_y_axis_quad(center, size, 28.0, d);
    let left_aabb = left_q.bounding_rect();
    let left_diag = left_q.mapped_diagonal_rect();
    assert!(approx_eq(left_aabb.x, left_diag.x, 1e-4));
    assert!(approx_eq(left_aabb.width, left_diag.width, 1e-4));
    // Literal QML diagonal (tl, br) omits the taller closer `bottom_left` corner.
    assert!(left_q.bottom_left.y > left_diag.y + left_diag.height);
    assert!(left_aabb.contains_point(left_q.bottom_left));
    assert!(left_aabb.contains_point(left_q.top_right));

    // Right card (-28°): right edge is closer (taller), left edge recedes (shorter).
    let right_q = layout::project_y_axis_quad(center, size, -28.0, d);
    let right_aabb = right_q.bounding_rect();
    let right_diag = right_q.mapped_diagonal_rect();
    assert!(approx_eq(right_aabb.x, right_diag.x, 1e-4));
    assert!(approx_eq(right_aabb.width, right_diag.width, 1e-4));
    // Literal QML diagonal (tl, br) omits the taller closer `top_right` corner.
    assert!(right_q.top_right.y < right_diag.y);
    assert!(right_aabb.contains_point(right_q.top_right));
    assert!(right_aabb.contains_point(right_q.bottom_left));

    // AABB heights are mirror-symmetric across +28° and -28°.
    assert!(approx_eq(left_aabb.height, right_aabb.height, 1e-3));
}

#[test]
fn nonzero_angle_edge_clip_and_degenerate_quad_hit_testing() {
    let mut state = FlowState::new(FlowConfig {
        viewport_width: 1000.0,
        viewport_height: 700.0,
        ..FlowConfig::default()
    });
    let albums: Vec<_> = (0..5)
        .map(|i| make_album(i + 1, &format!("A{i}"), "Ar"))
        .collect();
    state.sync_snapshot(make_snapshot(1, "", albums), 0.0);
    let frame = state.build_render_frame();
    let right_card = frame
        .cards
        .iter()
        .find(|c| c.relative_index == 1)
        .unwrap();
    assert!(approx_eq(right_card.angle_deg, -28.0, 1e-4));

    let q = right_card.corners;
    // Dead corner inside BOTH `unprojected_bounds` and `bounding_rect()`, strictly
    // above the receding top-left edge (`unprojected_bounds.y < q.top_left.y`).
    let dead_corner = PointF32::new(q.top_left.x + 2.0, right_card.unprojected_bounds.y + 1.0);
    assert!(right_card.unprojected_bounds.y < q.top_left.y);
    assert!(right_card.unprojected_bounds.contains_point(dead_corner));
    assert!(q.bounding_rect().contains_point(dead_corner));
    assert!(right_card.hit_test_point(dead_corner, FlowGeometryMode::FlatFallback));
    assert!(!right_card.hit_test_point(dead_corner, FlowGeometryMode::Projected3D));

    // Horizontal foreshortening dead zone: inside `unprojected_bounds` to the left
    // of the receding left edge (`cos(28°) ≈ 0.883`).
    let foreshortened_dead = PointF32::new(right_card.unprojected_bounds.x + 2.0, right_card.center.y);
    assert!(foreshortened_dead.x < q.top_left.x);
    assert!(right_card.unprojected_bounds.contains_point(foreshortened_dead));
    assert!(right_card.hit_test_point(foreshortened_dead, FlowGeometryMode::FlatFallback));
    assert!(!right_card.hit_test_point(foreshortened_dead, FlowGeometryMode::Projected3D));

    // Midpoints on slanted top/bottom edges and vertical left/right edges count as hits,
    // while points 0.05px outside are rejected.
    let top_mid = PointF32::new(
        (q.top_left.x + q.top_right.x) * 0.5,
        (q.top_left.y + q.top_right.y) * 0.5,
    );
    let bot_mid = PointF32::new(
        (q.bottom_left.x + q.bottom_right.x) * 0.5,
        (q.bottom_left.y + q.bottom_right.y) * 0.5,
    );
    let left_mid = PointF32::new(q.top_left.x, (q.top_left.y + q.bottom_left.y) * 0.5);
    assert!(q.contains_point(top_mid));
    assert!(q.contains_point(bot_mid));
    assert!(q.contains_point(left_mid));
    assert!(q.contains_point(q.top_left));
    assert!(q.contains_point(q.bottom_right));
    assert!(!q.contains_point(PointF32::new(top_mid.x, top_mid.y - 0.05)));
    assert!(!q.contains_point(PointF32::new(bot_mid.x, bot_mid.y + 0.05)));
    assert!(!q.contains_point(PointF32::new(left_mid.x - 0.05, left_mid.y)));

    // Dead corner on `right_card` above its receding top-left edge lies behind `center`
    // (`z=30`), so in `Projected3D` it falls through to `center` rather than hitting `right_card`.
    let center_card = frame.cards.iter().find(|c| c.is_active).unwrap();
    assert_eq!(
        state
            .hit_test_point_with_mode(dead_corner, FlowGeometryMode::Projected3D)
            .unwrap()
            .binding
            .album_id,
        center_card.binding.album_id
    );

    // Unobstructed dead corner (strictly right of `center` yet still left of `right_card.center.x`,
    // inside `unprojected_bounds` above the receding top edge): misses completely in Projected3D
    // and hits `right_card` in FlatFallback.
    let unobstructed_dead = PointF32::new(
        center_card.unprojected_bounds.x + center_card.unprojected_bounds.width + 2.0,
        right_card.unprojected_bounds.y + 0.5,
    );
    assert!(unobstructed_dead.x < right_card.center.x);
    assert!(right_card.unprojected_bounds.contains_point(unobstructed_dead));
    assert!(!right_card.corners.contains_point(unobstructed_dead));
    assert!(!center_card.corners.contains_point(unobstructed_dead));
    assert!(!state.hover_point_with_mode(
        Some(unobstructed_dead),
        FlowGeometryMode::Projected3D,
        10.0
    ));
    assert!(
        state
            .click_point_with_mode(unobstructed_dead, FlowGeometryMode::Projected3D, 10.0)
            .is_empty()
    );
    assert!(state.hover_point_with_mode(
        Some(unobstructed_dead),
        FlowGeometryMode::FlatFallback,
        20.0
    ));
    assert!(state.hover_point_with_mode(None, FlowGeometryMode::FlatFallback, 30.0));

    // Clipping rejects points outside `#albumFlow` even if inside the card geometry.
    let mut clipped = right_card.hit_target(FlowGeometryMode::Projected3D);
    clipped.clip_rect = RectF32::new(0.0, 0.0, q.top_left.x + 1.0, 618.0);
    assert!(!clipped.contains_point(top_mid));

    // Non-finite points and degenerate 90° edge-on quads always miss.
    assert!(!q.contains_point(PointF32::new(f32::NAN, 300.0)));
    assert!(!q.contains_point(PointF32::new(500.0, f32::INFINITY)));
    let degenerate = layout::project_y_axis_quad(
        PointF32::new(500.0, 300.0),
        SizeF32::new(290.0, 365.0),
        90.0,
        DEFAULT_PERSPECTIVE_DISTANCE_PX,
    );
    assert!(!degenerate.contains_point(PointF32::new(500.0, 300.0)));
}

#[test]
fn overlapping_cards_z_order_fallthrough_and_mixed_mode_hit_testing() {
    let mut state = FlowState::new(FlowConfig {
        viewport_width: 800.0,
        viewport_height: 600.0,
        ..FlowConfig::default()
    });
    let albums: Vec<_> = (0..7)
        .map(|i| make_album(i + 1, &format!("A{i}"), "Ar"))
        .collect();
    state.sync_snapshot(make_snapshot(1, "", albums), 0.0);
    state.select_index(3, 0.0);
    state.tick(500.0);

    let frame = state.build_render_frame();
    let center = frame.cards.iter().find(|c| c.relative_index == 0).unwrap();
    let left_1 = frame.cards.iter().find(|c| c.relative_index == -1).unwrap();
    let right_1 = frame.cards.iter().find(|c| c.relative_index == 1).unwrap();
    let right_3 = frame.cards.iter().find(|c| c.relative_index == 3).unwrap();
    assert!(!right_3.interactive);

    // Interior overlap between center (z=30) and right_1 (z=29) always hits center.
    let overlap_pt = PointF32::new(center.corners.top_right.x - 4.0, center.center.y);
    assert!(center.hit_test_point(overlap_pt, FlowGeometryMode::Projected3D));
    assert!(right_1.hit_test_point(overlap_pt, FlowGeometryMode::Projected3D));
    assert_eq!(
        frame
            .hit_test_point(overlap_pt, FlowGeometryMode::Projected3D)
            .unwrap()
            .album_id,
        center.binding.album_id
    );
    assert_eq!(
        state
            .hit_test_point_with_mode(overlap_pt, FlowGeometryMode::Projected3D)
            .unwrap()
            .binding
            .album_id,
        center.binding.album_id
    );

    // Distance 3 card is never hit directly even at its own center.
    assert_ne!(
        frame
            .hit_test_point(right_3.center, FlowGeometryMode::Projected3D)
            .map(|b| b.album_id),
        Some(right_3.binding.album_id)
    );

    // Dead corner fallthrough: synthesize an overlapping front angled card (`z=30`,
    // right-tilted `-28°`) over a flat fallback neighbor (`z=29`). A point inside the
    // front card's unprojected rect above its receding top-left edge is swallowed by
    // the front card in FlatFallback, but falls through to the neighbor in Projected3D.
    let front_target = center.hit_target(FlowGeometryMode::Projected3D);
    let mut front_proj = right_1.hit_target(FlowGeometryMode::Projected3D);
    front_proj.z_index = 30;
    let dead_pt = PointF32::new(
        front_proj.projected_corners.top_left.x + 2.0,
        front_proj.unprojected_bounds.y + 1.0,
    );
    assert!(front_proj.unprojected_bounds.contains_point(dead_pt));
    assert!(front_proj.projected_corners.bounding_rect().contains_point(dead_pt));
    assert!(!front_proj.projected_corners.contains_point(dead_pt));

    let mut back_flat = front_target;
    back_flat.binding.album_id = 99;
    back_flat.binding.album_index = 0;
    back_flat.z_index = 29;
    back_flat.geometry_mode = FlowGeometryMode::FlatFallback;
    back_flat.unprojected_bounds = RectF32::new(dead_pt.x - 10.0, dead_pt.y - 10.0, 40.0, 40.0);

    // Mixed mode (front Projected3D, back FlatFallback) falls through cleanly,
    // regardless of slice order.
    let mixed = [front_proj, back_flat];
    assert_eq!(
        model::hit_test_targets(&mixed, dead_pt)
            .unwrap()
            .binding
            .album_id,
        99
    );

    // Same point blocked if front card uses FlatFallback.
    let mut front_flat = front_proj;
    front_flat.geometry_mode = FlowGeometryMode::FlatFallback;
    let blocked = [back_flat, front_flat];
    assert_eq!(
        model::hit_test_targets(&blocked, dead_pt)
            .unwrap()
            .binding
            .album_id,
        right_1.binding.album_id
    );

    // Equal z_index tie-break (z=29): higher `album_index` wins, matching the
    // exact reverse of back-to-front `(z_index, album_index)` paint order.
    let mut tie_low = left_1.hit_target(FlowGeometryMode::FlatFallback);
    tie_low.unprojected_bounds = RectF32::new(100.0, 100.0, 80.0, 80.0);
    let mut tie_high = right_1.hit_target(FlowGeometryMode::FlatFallback);
    tie_high.unprojected_bounds = RectF32::new(100.0, 100.0, 80.0, 80.0);
    assert_eq!(tie_low.z_index, tie_high.z_index);
    assert!(tie_high.binding.album_index > tie_low.binding.album_index);
    assert_eq!(
        model::hit_test_targets(&[tie_high, tie_low], PointF32::new(140.0, 140.0))
            .unwrap()
            .binding
            .album_id,
        tie_high.binding.album_id
    );
}

#[test]
fn coplanar_reflection_matches_center_and_tilted_side_cards() {
    let mut state = FlowState::new(FlowConfig {
        viewport_width: 1000.0,
        viewport_height: 700.0,
        ..FlowConfig::default()
    });
    let albums: Vec<_> = (0..7)
        .map(|i| make_album(i + 1, &format!("Album {i}"), "Artist"))
        .collect();
    state.sync_snapshot(make_snapshot(1, "", albums), 0.0);
    state.select_index(3, 0.0);
    state.tick(500.0);

    let frame = state.build_render_frame();
    let metrics = frame.metrics;
    let find_pair = |rel: i64| {
        let refl = frame
            .reflections
            .iter()
            .find(|r| r.relative_index == rel)
            .unwrap();
        let card = frame
            .cards
            .iter()
            .find(|c| {
                c.binding.album_id == refl.binding.album_id
                    && c.binding.album_index == refl.binding.album_index
            })
            .unwrap();
        (refl, card)
    };

    // 1. Center card (0°): top edge aligns with reflection_clip_y and cover width exactly.
    let (center_refl, center_card) = find_pair(0);
    let center_proj =
        model::compute_coplanar_reflection_projection(center_refl, Some(center_card), &metrics)
            .unwrap();
    assert!(approx_eq(center_proj.angle_deg, 0.0, 1e-4));
    assert!(approx_eq(
        center_proj.corner_radius,
        center_card.artwork_corner_radius,
        1e-4
    ));
    assert!(approx_eq(
        center_proj.projected_corners.top_left.y,
        metrics.reflection_clip_y,
        1e-3
    ));
    assert!(approx_eq(
        center_proj.projected_corners.top_right.y,
        metrics.reflection_clip_y,
        1e-3
    ));
    assert!(approx_eq(
        center_proj.projected_corners.top_left.x,
        center_card.artwork_corners.bottom_left.x,
        1e-3
    ));
    assert!(approx_eq(
        center_proj.projected_corners.top_right.x,
        center_card.artwork_corners.bottom_right.x,
        1e-3
    ));
    assert!(approx_eq(
        center_proj.projected_corners.top_right.x - center_proj.projected_corners.top_left.x,
        center_card.artwork_unprojected_rect.width,
        1e-3
    ));
    assert!(approx_eq(center_proj.clip.y, metrics.reflection_clip_y, 1e-3));
    assert!(approx_eq(
        center_proj.clip.height,
        metrics.reflection_clip_height,
        1e-3
    ));

    // 2. Left card (+28°) and right card (-28°): coplanar 3D perspective reflection.
    let (left_refl, left_card) = find_pair(-1);
    let left_proj =
        model::compute_coplanar_reflection_projection(left_refl, Some(left_card), &metrics).unwrap();
    assert!(approx_eq(left_proj.angle_deg, 28.0, 1e-4));
    // Left/right edge X coordinates align pixel-for-pixel with card's projected cover art.
    assert!(approx_eq(
        left_proj.projected_corners.top_left.x,
        left_card.artwork_corners.bottom_left.x,
        0.01
    ));
    assert!(approx_eq(
        left_proj.projected_corners.top_right.x,
        left_card.artwork_corners.bottom_right.x,
        0.01
    ));
    assert!(approx_eq(
        left_proj.projected_corners.bottom_left.x,
        left_card.artwork_corners.top_left.x,
        0.01
    ));
    assert!(approx_eq(
        left_proj.projected_corners.bottom_right.x,
        left_card.artwork_corners.top_right.x,
        0.01
    ));
    // Left card (+28°): closer left edge sits lower (larger Y) than farther right edge.
    assert!(left_proj.projected_corners.top_left.y > left_proj.projected_corners.top_right.y);
    assert!(left_proj.projected_corners.bottom_left.y > left_proj.projected_corners.bottom_right.y);
    // Reflection top edge tucks cleanly behind card bottom edge with zero gap or cover overlap.
    assert!(left_proj.projected_corners.top_left.y < left_card.corners.bottom_left.y);
    assert!(left_proj.projected_corners.top_right.y < left_card.corners.bottom_right.y);
    assert!(left_proj.projected_corners.top_left.y > left_card.artwork_corners.bottom_left.y);
    assert!(left_proj.projected_corners.top_right.y > left_card.artwork_corners.bottom_right.y);
    // Farther higher corner extends above flat reflection_clip_y and is NOT clipped off!
    assert!(left_proj.projected_corners.top_right.y < metrics.reflection_clip_y);
    assert!(left_proj.clip.y <= left_proj.projected_corners.top_right.y + 1e-4);

    let (right_refl, right_card) = find_pair(1);
    let right_proj =
        model::compute_coplanar_reflection_projection(right_refl, Some(right_card), &metrics)
            .unwrap();
    assert!(approx_eq(right_proj.angle_deg, -28.0, 1e-4));
    assert!(approx_eq(
        right_proj.projected_corners.top_left.x,
        right_card.artwork_corners.bottom_left.x,
        0.01
    ));
    assert!(approx_eq(
        right_proj.projected_corners.top_right.x,
        right_card.artwork_corners.bottom_right.x,
        0.01
    ));
    assert!(approx_eq(
        right_proj.projected_corners.bottom_left.x,
        right_card.artwork_corners.top_left.x,
        0.01
    ));
    assert!(approx_eq(
        right_proj.projected_corners.bottom_right.x,
        right_card.artwork_corners.top_right.x,
        0.01
    ));
    // Right card (-28°): closer right edge sits lower (larger Y) than farther left edge.
    assert!(right_proj.projected_corners.top_right.y > right_proj.projected_corners.top_left.y);
    assert!(
        right_proj.projected_corners.bottom_right.y > right_proj.projected_corners.bottom_left.y
    );
    assert!(right_proj.projected_corners.top_left.y < right_card.corners.bottom_left.y);
    assert!(right_proj.projected_corners.top_right.y < right_card.corners.bottom_right.y);
    assert!(right_proj.projected_corners.top_left.y > right_card.artwork_corners.bottom_left.y);
    assert!(right_proj.projected_corners.top_right.y > right_card.artwork_corners.bottom_right.y);
    assert!(right_proj.projected_corners.top_left.y < metrics.reflection_clip_y);
    assert!(right_proj.clip.y <= right_proj.projected_corners.top_left.y + 1e-4);

    // Mirror symmetry between +28° (rel = -1) and -28° (rel = +1).
    assert!(approx_eq(
        left_proj.projected_corners.top_left.y,
        right_proj.projected_corners.top_right.y,
        1e-3
    ));
    assert!(approx_eq(
        left_proj.projected_corners.top_right.y,
        right_proj.projected_corners.top_left.y,
        1e-3
    ));
    assert!(approx_eq(left_proj.clip.y, right_proj.clip.y, 1e-3));

    // Distance-3 reflection has item_opacity = 0.0 -> culled (None).
    let (far_refl, far_card) = find_pair(3);
    assert!(
        model::compute_coplanar_reflection_projection(far_refl, Some(far_card), &metrics).is_none()
    );
}
