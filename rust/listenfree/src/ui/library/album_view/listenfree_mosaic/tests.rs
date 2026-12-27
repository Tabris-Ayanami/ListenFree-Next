use std::collections::HashSet;
use std::sync::Arc;

use super::layout::*;
use super::model::*;

fn make_albums(count: usize) -> Arc<[MosaicAlbumItem]> {
    (0..count)
        .map(|i| MosaicAlbumItem {
            album_id: (i as i64) + 1000,
            title: format!("Synthetic Album {i}"),
            artist: format!("Synthetic Artist {}", i % 5),
            cover_uri: None,
            request_artwork: true,
        })
        .collect::<Vec<_>>()
        .into()
}

fn make_tracks(album_id: i64, start_id: i64, count: usize, local: bool) -> Arc<[MosaicTrackItem]> {
    (0..count)
        .map(|i| MosaicTrackItem {
            track_id: start_id + i as i64,
            album_id,
            title: format!("Track {i}"),
            artist: format!("Artist {album_id}"),
            album: format!("Album {album_id}"),
            duration_ms: 185_000 + (i as u64) * 1000,
            duration_text: None,
            local_path: if local {
                Some(format!("/synthetic/{album_id}/{i}.flac"))
            } else {
                None
            },
            source: if local {
                "local".to_owned()
            } else {
                "wy".to_owned()
            },
            is_radio: false,
            liked: i == 0,
            is_current: i == 1,
            available: true,
        })
        .collect::<Vec<_>>()
        .into()
}

fn snapshot_with(generation: u64, filter_text: &str, count: usize) -> MosaicSnapshot {
    MosaicSnapshot {
        generation,
        filter_text: filter_text.to_owned(),
        albums: make_albums(count),
    }
}

fn assert_chunk_partition_and_gaps(cx: i64, cy: i64, selected_slot: Option<usize>, expansion: f64) {
    let base_rects: Vec<RectF64> = (0..TILES_PER_CHUNK)
        .map(|slot| tile_world_rect(cx, cy, slot))
        .collect();
    let sel_rect = selected_slot.map(|s| base_rects[s]);

    let rects: Vec<RectF64> = base_rects
        .iter()
        .map(|&base| {
            let target = layout_rect(base, sel_rect);
            let e = expansion.clamp(0.0, 1.0);
            RectF64::new(
                base.x + (target.x - base.x) * e,
                base.y + (target.y - base.y) * e,
                base.width + (target.width - base.width) * e,
                base.height + (target.height - base.height) * e,
            )
        })
        .collect();

    // 1. All tiles stay strictly positive and within chunk bounds.
    let chunk_x0 = (cx as f64) * CHUNK_PX;
    let chunk_y0 = (cy as f64) * CHUNK_PX;
    let mut area_with_seam = 0.0;
    for r in &rects {
        assert!(r.width > 0.0 && r.height > 0.0, "degenerate rect {r:?}");
        assert!(r.x >= chunk_x0 - 1e-6);
        assert!(r.y >= chunk_y0 - 1e-6);
        assert!(r.right() + TILE_GAP <= chunk_x0 + CHUNK_PX + 1e-6);
        assert!(r.bottom() + TILE_GAP <= chunk_y0 + CHUNK_PX + 1e-6);
        area_with_seam += (r.width + TILE_GAP) * (r.height + TILE_GAP);
    }
    assert!(
        (area_with_seam - CHUNK_PX * CHUNK_PX).abs() < 1e-4,
        "chunk area mismatch: {area_with_seam} vs {}",
        CHUNK_PX * CHUNK_PX
    );

    // 2. Zero overlap between every pair; shared boundaries have exact 3px seam.
    for i in 0..rects.len() {
        for j in (i + 1)..rects.len() {
            let a = rects[i];
            let b = rects[j];
            assert!(
                !a.intersects(b),
                "overlap between {i} ({a:?}) and {j} ({b:?})"
            );
            let a_full = RectF64::new(a.x, a.y, a.width + TILE_GAP, a.height + TILE_GAP);
            let b_full = RectF64::new(b.x, b.y, b.width + TILE_GAP, b.height + TILE_GAP);
            assert!(
                !a_full.intersects(b_full),
                "seam breach between {i} ({a:?}) and {j} ({b:?})"
            );

            let y_overlap = a_full.y < b_full.bottom() - 1e-6 && b_full.y < a_full.bottom() - 1e-6;
            if y_overlap && (a_full.right() - b_full.x).abs() < 1e-5 {
                assert!(((b.x - a.right()) - TILE_GAP).abs() < 1e-5);
            }
            if y_overlap && (b_full.right() - a_full.x).abs() < 1e-5 {
                assert!(((a.x - b.right()) - TILE_GAP).abs() < 1e-5);
            }
            let x_overlap = a_full.x < b_full.right() - 1e-6 && b_full.x < a_full.right() - 1e-6;
            if x_overlap && (a_full.bottom() - b_full.y).abs() < 1e-5 {
                assert!(((b.y - a.bottom()) - TILE_GAP).abs() < 1e-5);
            }
            if x_overlap && (b_full.bottom() - a_full.y).abs() < 1e-5 {
                assert!(((a.y - b.bottom()) - TILE_GAP).abs() < 1e-5);
            }
        }
    }
}

#[test]
fn native_chunk_partition_mirroring_and_tile_keys() {
    // Normal chunk (0, 0) matches `album_mosaic_model.h:79-80` literally.
    assert!(!chunk_is_mirrored(0, 0));
    let expected = [
        RectF64::new(0.0, 0.0, 285.0, 285.0),
        RectF64::new(288.0, 0.0, 285.0, 141.0),
        RectF64::new(288.0, 144.0, 141.0, 285.0),
        RectF64::new(432.0, 144.0, 141.0, 141.0),
        RectF64::new(0.0, 288.0, 141.0, 285.0),
        RectF64::new(144.0, 288.0, 141.0, 141.0),
        RectF64::new(144.0, 432.0, 285.0, 141.0),
        RectF64::new(432.0, 288.0, 141.0, 285.0),
    ];
    for (slot, rect) in expected.iter().enumerate() {
        assert_eq!(tile_world_rect(0, 0, slot), *rect);
        assert_eq!(tile_key(0, 0, slot), format!("0:0:{slot}"));
    }

    // Mirrored chunk (1, 0) flips horizontally while preserving Y and size.
    assert!(chunk_is_mirrored(1, 0));
    assert_eq!(
        tile_world_rect(1, 0, 0),
        RectF64::new(576.0 + 288.0, 0.0, 285.0, 285.0)
    );
    assert_eq!(
        tile_world_rect(1, 0, 1),
        RectF64::new(576.0, 0.0, 285.0, 141.0)
    );

    assert_chunk_partition_and_gaps(0, 0, None, 0.0);
    assert_chunk_partition_and_gaps(1, 0, None, 0.0);
    assert_chunk_partition_and_gaps(-1, 0, None, 0.0);
    assert_chunk_partition_and_gaps(-2, -3, None, 0.0);
}

#[test]
fn stretch_preserves_shared_boundaries_across_all_slots_and_orientations() {
    for (cx, cy) in [(0, 0), (1, 0), (-1, 0), (-2, -1)] {
        for slot in 0..TILES_PER_CHUNK {
            let sel = tile_world_rect(cx, cy, slot);
            let expanded = layout_rect(sel, Some(sel));
            assert!(
                (expanded.width - (3.0 * UNIT_F64 - TILE_GAP)).abs() < 1e-6,
                "expanded width for ({cx},{cy}):{slot} was {}",
                expanded.width
            );
            assert!(
                (expanded.height - (3.0 * UNIT_F64 - TILE_GAP)).abs() < 1e-6,
                "expanded height for ({cx},{cy}):{slot} was {}",
                expanded.height
            );
            for expansion in [0.0, 0.25, 0.5, 0.75, 1.0] {
                assert_chunk_partition_and_gaps(cx, cy, Some(slot), expansion);
            }
        }
    }

    // Neighboring chunks are untouched by selection expansion.
    let sel = tile_world_rect(0, 0, 0);
    let neighbor = tile_world_rect(1, 0, 0);
    assert_eq!(layout_rect(neighbor, Some(sel)), neighbor);
}

#[test]
fn negative_and_very_large_pan_coordinates_stay_precise_and_safe() {
    let mut model = MosaicTileModel::new();
    let count = 37;

    // Negative coordinates around (-5000, -12000).
    let neg_vp = RectF64::new(-5000.0, -12000.0, 1000.0, 700.0);
    let diff = model.update(count, 1, neg_vp, None);
    assert!(diff.rebuilt);
    assert!(!model.tiles().is_empty());
    assert!(model.tiles().iter().all(|t| t.album_index < count));
    assert!(model.tiles().iter().any(|t| t.chunk_x < 0 && t.chunk_y < 0));

    // Huge coordinates far beyond i32 pixel limits (1e12 px).
    let huge_x = 1_000_000_000_000.0;
    let huge_y = -1_000_000_000_000.0;
    let huge_vp = RectF64::new(huge_x, huge_y, 1000.0, 700.0);
    let diff_huge = model.update(count, 1, huge_vp, None);
    assert!(diff_huge.rebuilt);
    assert!(!model.tiles().is_empty());
    assert!(model.tiles().iter().all(|t| t.album_index < count));

    // Subtracting pan in f64 keeps screen-space coordinates accurate to sub-pixel.
    let first = &model.tiles()[0];
    let screen =
        interpolate_tile_screen_rect(first.world_rect, first.world_rect, 0.0, huge_x, huge_y);
    assert!(screen.x.is_finite() && screen.y.is_finite());
    assert!(screen.x > -1000.0 && screen.x < 2000.0);
    assert!(screen.y > -1000.0 && screen.y < 2000.0);

    // Non-finite and absurd overflow coordinates fail closed cleanly.
    let nan_diff = model.update(count, 1, RectF64::new(f64::NAN, 0.0, 800.0, 600.0), None);
    assert!(model.tiles().is_empty() || nan_diff.rebuilt);
    let _ = model.update(count, 1, RectF64::new(1e30, 0.0, 800.0, 600.0), None);
    assert!(model.tiles().is_empty());
}

#[test]
fn viewport_culling_scales_with_viewport_not_album_count() {
    let mut prev_count = 0;
    for (vw, vh) in [
        (640.0, 480.0),
        (800.0, 600.0),
        (1000.0, 700.0),
        (2560.0, 1600.0),
    ] {
        let mut small = MosaicTileModel::new();
        let mut huge = MosaicTileModel::new();
        let vp = RectF64::new(0.0, 0.0, vw, vh);
        small.update(10, 1, vp, None);
        huge.update(100_000, 1, vp, None);

        assert_eq!(small.tiles().len(), huge.tiles().len());
        assert!(small.tiles().len() > 0 && small.tiles().len() < 200);
        assert!(
            small.tiles().len() >= prev_count,
            "larger viewport should not cull below smaller viewport"
        );
        prev_count = small.tiles().len();
    }

    // Small pan within the same 144px cell region skips rebuild completely.
    let mut model = MosaicTileModel::new();
    let d1 = model.update(500, 1, RectF64::new(10.0, 10.0, 800.0, 600.0), None);
    assert!(d1.rebuilt);
    let d2 = model.update(500, 1, RectF64::new(40.0, 30.0, 800.0, 600.0), None);
    assert!(!d2.rebuilt);
    assert_eq!(d2.retained, model.tiles().len());

    // Crossing a cell boundary retains overlapping tiles with identical keys.
    let d3 = model.update(500, 1, RectF64::new(200.0, 10.0, 800.0, 600.0), None);
    assert!(d3.rebuilt);
    assert!(d3.retained > 0);
    let unique: HashSet<&str> = model.tiles().iter().map(|t| t.key.as_str()).collect();
    assert_eq!(unique.len(), model.tiles().len());
}

#[test]
fn empty_library_empty_viewport_and_narrow_window() {
    let mut cfg = MosaicConfig {
        viewport_width: 640.0,
        viewport_height: 480.0,
        sidebar_width: 212.0,
        ..MosaicConfig::default()
    };
    let mut state = MosaicState::new(MosaicSnapshot::empty(1), cfg, 0.0, 0.0);
    assert!(state.tile_model().tiles().is_empty());
    assert!(state.projected_tiles().is_empty());

    // Empty viewport clears tiles cleanly.
    cfg.viewport_width = 0.0;
    state.sync_config(cfg);
    assert!(state.tile_model().tiles().is_empty());

    // Extremely narrow viewport where sidebar exceeds width stays finite.
    let target = compute_camera_target(tile_world_rect(0, 0, 0), 180.0, 120.0, 212.0);
    assert!(target.0.is_finite() && target.1.is_finite());
    assert!(!tile_text_visible(78.0, 100.0));
    assert!(!tile_text_visible(100.0, 70.0));
    assert!(tile_text_visible(78.1, 70.1));
}

#[test]
fn expanded_chunk_stays_pinned_when_panned_off_screen() {
    let cfg = MosaicConfig {
        viewport_width: 800.0,
        viewport_height: 600.0,
        sidebar_width: 212.0,
        reduced_motion: true,
        ..MosaicConfig::default()
    };
    let mut state = MosaicState::new(snapshot_with(1, "", 24), cfg, 0.0, 0.0);
    let events = state.open_tile_by_key("0:0:0", 0.0);
    assert!(matches!(events[0], MosaicEvent::AlbumSelected { .. }));

    // Pan far away from chunk (0, 0).
    state.set_camera(10_000.0, 10_000.0);
    assert!(state.tile_model().tile_by_key("0:0:0").is_some());
    assert!(state.tile_model().tile_by_key("0:0:0").unwrap().pinned);

    // Closing unpins chunk (0, 0).
    let close_events = state.close_album(10.0);
    assert!(matches!(
        close_events[0],
        MosaicEvent::SelectionCleared { .. }
    ));
    assert!(state.tile_model().tile_by_key("0:0:0").is_none());
}

#[test]
fn selection_pending_switch_queue_420ms_easing_and_reduced_motion() {
    let cfg = MosaicConfig {
        viewport_width: 1000.0,
        viewport_height: 700.0,
        sidebar_width: 212.0,
        motion_enabled: true,
        bright_motion_style: false,
        reduced_motion: false,
        ..MosaicConfig::default()
    };
    let mut state = MosaicState::new(snapshot_with(1, "", 16), cfg, 0.0, 0.0);

    // Select tile A.
    let ev_a = state.open_tile_by_key("0:0:0", 0.0);
    assert_eq!(ev_a.len(), 1);
    assert!(
        matches!(&ev_a[0], MosaicEvent::AlbumSelected { album_id: 1000, tile_key, .. } if tile_key == "0:0:0")
    );
    assert!(state.is_animating());

    // Mid-way (210ms = 0.5): OutCubic = 1 - 0.5^3 = 0.875.
    let (still, _) = state.tick(210.0);
    assert!(still);
    assert!((state.expansion() - 0.875).abs() < 1e-6);
    let expected_detail_alpha = ((0.875 - 0.35) / 0.65) as f32;
    assert!((detail_content_opacity(state.expansion()) - expected_detail_alpha).abs() < 1e-5);
    assert!((tile_label_opacity(true, state.expansion()) - 0.125).abs() < 1e-5);
    assert_eq!(tile_label_opacity(false, state.expansion()), 1.0);

    // Clicking already-selected tile is ignored.
    assert!(state.open_tile_by_key("0:0:0", 250.0).is_empty());

    // Finish expanding at 420ms → idle (0 further frames requested).
    let (still_after, _) = state.tick(420.0);
    assert!(!still_after);
    assert_eq!(state.expansion(), 1.0);
    let expected_cam = compute_camera_target(tile_world_rect(0, 0, 0), 1000.0, 700.0, 212.0);
    assert!((state.pan().0 - expected_cam.0).abs() < 1e-6);
    assert!((state.pan().1 - expected_cam.1).abs() < 1e-6);

    // Clicking tile B while A is expanded queues B behind collapse.
    let ev_queue = state.open_tile_by_key("0:0:1", 500.0);
    assert!(ev_queue.is_empty());
    assert_eq!(state.selection().unwrap().album_id, 1000);
    assert!(state.is_animating());

    // Collapse finishes at 920ms → emits SelectionCleared(A) and AlbumSelected(B).
    let (still_b, ev_b) = state.tick(920.0);
    assert!(still_b);
    assert_eq!(state.selection().unwrap().tile_key, "0:0:1");
    assert!(ev_b.iter().any(|e| matches!(
        e,
        MosaicEvent::SelectionCleared {
            previous_album_id: 1000
        }
    )));
    assert!(
        ev_b.iter()
            .any(|e| matches!(e, MosaicEvent::AlbumSelected { album_id: 1001, .. }))
    );

    // Advance B partway open (expansion > 0), queue C, then enable reduced_motion mid-collapse.
    let (mid_b, _) = state.tick(1130.0);
    assert!(mid_b && state.expansion() > 0.0);
    assert!(state.open_tile_by_key("0:0:2", 1150.0).is_empty());
    let mut reduced_cfg = cfg;
    reduced_cfg.reduced_motion = true;
    let snap_ev = state.sync_config(reduced_cfg);
    assert!(!state.is_animating());
    assert_eq!(state.expansion(), 1.0);
    assert_eq!(state.selection().unwrap().tile_key, "0:0:2");
    assert!(snap_ev.iter().any(|e| matches!(
        e,
        MosaicEvent::SelectionCleared {
            previous_album_id: 1001
        }
    )));
    assert!(
        snap_ev
            .iter()
            .any(|e| matches!(e, MosaicEvent::AlbumSelected { album_id: 1002, .. }))
    );

    // Bright style duration scale = 0.72 → 302ms.
    assert_eq!(effective_duration_ms(420.0, true, false, false), 420.0);
    assert_eq!(effective_duration_ms(420.0, true, true, false), 302.0);
    assert_eq!(effective_duration_ms(420.0, false, false, false), 0.0);
    assert_eq!(effective_duration_ms(420.0, true, false, true), 0.0);
}

fn extract_album_selected(events: &[MosaicEvent]) -> (i64, u64, u64) {
    events
        .iter()
        .find_map(|e| match e {
            MosaicEvent::AlbumSelected {
                album_id,
                generation,
                request_token,
                ..
            } => Some((*album_id, *generation, *request_token)),
            _ => None,
        })
        .expect("expected AlbumSelected event")
}

#[test]
fn same_name_albums_use_stable_id_and_stale_snapshots_are_rejected() {
    let albums: Arc<[MosaicAlbumItem]> = Arc::from(vec![
        MosaicAlbumItem {
            album_id: 42,
            title: "Greatest Hits".to_owned(),
            artist: "Same Artist".to_owned(),
            cover_uri: None,
            request_artwork: true,
        },
        MosaicAlbumItem {
            album_id: 99,
            title: "Greatest Hits".to_owned(),
            artist: "Same Artist".to_owned(),
            cover_uri: None,
            request_artwork: true,
        },
    ]);
    let snap = MosaicSnapshot {
        generation: 7,
        filter_text: String::new(),
        albums,
    };
    let cfg = MosaicConfig {
        reduced_motion: true,
        ..MosaicConfig::default()
    };
    let mut state = MosaicState::new(snap, cfg, 0.0, 0.0);
    let (sel_id, sel_gen, tok) = extract_album_selected(&state.open_tile_by_key("0:0:0", 0.0));
    assert_eq!((sel_id, sel_gen), (42, 7));
    assert_ne!(tok, 0);

    // Reject tracks from wrong album_id, old generation, or wrong/zero request token.
    assert!(!state.sync_tracks(MosaicTrackSnapshot {
        generation: 7,
        album_id: 99,
        request_token: tok,
        tracks: make_tracks(99, 500, 3, true),
    }));
    assert!(!state.sync_tracks(MosaicTrackSnapshot {
        generation: 6,
        album_id: 42,
        request_token: tok,
        tracks: make_tracks(42, 100, 3, true),
    }));
    assert!(!state.sync_tracks(MosaicTrackSnapshot {
        generation: 7,
        album_id: 42,
        request_token: tok + 1,
        tracks: make_tracks(42, 100, 3, true),
    }));
    assert!(!state.sync_tracks(MosaicTrackSnapshot {
        generation: 7,
        album_id: 42,
        request_token: 0,
        tracks: make_tracks(42, 100, 3, true),
    }));
    assert!(state.selected_tracks().is_empty());
    assert!(!state.has_valid_tracks());

    // Mixed snapshot filters strictly to selected album_id.
    let mut mixed = make_tracks(42, 100, 2, true).to_vec();
    mixed.extend(make_tracks(99, 500, 2, true).to_vec());
    assert!(state.sync_tracks(MosaicTrackSnapshot {
        generation: 7,
        album_id: 42,
        request_token: tok,
        tracks: Arc::from(mixed),
    }));
    assert!(state.has_valid_tracks());
    assert_eq!(state.selected_tracks().len(), 2);
    assert!(state.selected_tracks().iter().all(|t| t.album_id == 42));

    // Filter change resets pan to (0, 0), closes selection, clears tracks and context menu.
    assert!(state.open_context_menu(0, 120.0, 140.0));
    let ev = state.sync_snapshot(snapshot_with(8, "query", 5));
    assert!(ev.iter().any(|e| matches!(
        e,
        MosaicEvent::SelectionCleared {
            previous_album_id: 42
        }
    )));
    assert!(ev.iter().any(|e| matches!(
        e,
        MosaicEvent::CameraChanged {
            pan_x: 0.0,
            pan_y: 0.0
        }
    )));
    assert!(state.selection().is_none());
    assert!(state.selected_tracks().is_empty());
    assert!(!state.has_valid_tracks());
    assert!(state.context_menu().is_none());
    assert_eq!(state.pan(), (0.0, 0.0));
}

#[test]
fn metadata_refresh_with_same_filter_reissues_reload_and_invalidates_old_state() {
    let cfg = MosaicConfig {
        reduced_motion: true,
        ..MosaicConfig::default()
    };
    let mut state = MosaicState::new(snapshot_with(1, "", 16), cfg, 0.0, 0.0);
    let (_, _, tok1) = extract_album_selected(&state.open_tile_by_key("0:0:0", 0.0));
    assert_eq!(state.selection().unwrap().album_id, 1000);
    assert!(state.sync_tracks(MosaicTrackSnapshot {
        generation: 1,
        album_id: 1000,
        request_token: tok1,
        tracks: make_tracks(1000, 7, 1, true),
    }));
    assert!(state.open_context_menu(0, 120.0, 140.0));
    let pan_before = state.pan();

    // Same count & same album_id at slot keeps selection & pan, invalidates old
    // tracks/menu immediately, rotates request_token, and re-emits AlbumSelected.
    let mut updated_albums = make_albums(16).to_vec();
    updated_albums[0].title = "Renamed Album".to_owned();
    let ev_same = state.sync_snapshot(MosaicSnapshot {
        generation: 2,
        filter_text: String::new(),
        albums: Arc::from(updated_albums),
    });
    let (reload_id, reload_gen, tok2) = extract_album_selected(&ev_same);
    assert_eq!((reload_id, reload_gen), (1000, 2));
    assert_ne!(tok2, tok1);
    assert_eq!(state.selected_album().unwrap().title, "Renamed Album");
    assert_eq!(state.pan(), pan_before);
    assert!(state.selected_tracks().is_empty());
    assert!(state.context_menu().is_none());
    assert!(!state.has_valid_tracks());

    // Every track action (including Play All and dangerous delete commands) fails closed
    // until fresh tracks for (album_id=1000, generation=2, token=tok2) arrive.
    assert!(state.activate_track_row(0).is_none());
    assert!(state.request_play_all().is_none());
    assert!(
        state
            .trigger_track_command(MosaicTrackCommand::DeleteFromDisk, 0)
            .is_none()
    );
    assert!(
        state
            .trigger_menu_command(MosaicTrackCommand::DeleteFromDisk)
            .is_none()
    );
    assert!(!state.open_context_menu(0, 120.0, 140.0));
    assert!(!state.select_track_row(0));

    // Late or mixed generation/token payloads are rejected.
    assert!(!state.sync_tracks(MosaicTrackSnapshot {
        generation: 1,
        album_id: 1000,
        request_token: tok1,
        tracks: make_tracks(1000, 7, 1, true),
    }));
    assert!(!state.sync_tracks(MosaicTrackSnapshot {
        generation: 2,
        album_id: 1000,
        request_token: tok1,
        tracks: make_tracks(1000, 7, 1, true),
    }));
    assert!(!state.sync_tracks(MosaicTrackSnapshot {
        generation: 1,
        album_id: 1000,
        request_token: tok2,
        tracks: make_tracks(1000, 7, 1, true),
    }));

    // Accepting the fresh snapshot restores actions stamped with (gen=2, token=tok2).
    assert!(state.sync_tracks(MosaicTrackSnapshot {
        generation: 2,
        album_id: 1000,
        request_token: tok2,
        tracks: make_tracks(1000, 88, 2, true),
    }));
    assert!(state.has_valid_tracks());
    assert_eq!(
        state.activate_track_row(0),
        Some(MosaicEvent::TrackActivated {
            album_id: 1000,
            track_id: 88,
            row_index: 0,
            context_track_ids: vec![88, 89],
            generation: 2,
            request_token: tok2,
        })
    );
    assert_eq!(
        state.request_play_all(),
        Some(MosaicEvent::PlayAllRequested {
            album_id: 1000,
            track_ids: vec![88, 89],
            generation: 2,
            request_token: tok2,
        })
    );

    // Count change shifts tile indices -> selection clears safely.
    let ev_diff = state.sync_snapshot(snapshot_with(3, "", 15));
    assert!(ev_diff.iter().any(|e| matches!(
        e,
        MosaicEvent::SelectionCleared {
            previous_album_id: 1000
        }
    )));
    assert!(state.selection().is_none());
}

#[test]
fn dot_counterexample_generation_bump_never_relabels_stale_tracks() {
    let mut albums = make_albums(8).to_vec();
    albums[0].album_id = 42;
    let cfg = MosaicConfig {
        reduced_motion: true,
        ..MosaicConfig::default()
    };
    let mut state = MosaicState::new(
        MosaicSnapshot {
            generation: 1,
            filter_text: "filter".to_owned(),
            albums: Arc::from(albums.clone()),
        },
        cfg,
        0.0,
        0.0,
    );
    let (_, _, tok1) = extract_album_selected(&state.open_tile_by_key("0:0:0", 0.0));
    assert!(state.sync_tracks(MosaicTrackSnapshot {
        generation: 1,
        album_id: 42,
        request_token: tok1,
        tracks: make_tracks(42, 7, 1, true),
    }));
    assert!(state.open_context_menu(0, 100.0, 100.0));

    let ev = state.sync_snapshot(MosaicSnapshot {
        generation: 2,
        filter_text: "filter".to_owned(),
        albums: Arc::from(albums),
    });
    let (id, generation, tok2) = extract_album_selected(&ev);
    assert_eq!((id, generation), (42, 2));
    assert_ne!(tok2, tok1);
    assert!(state.selected_tracks().is_empty());
    assert!(state.context_menu().is_none());
    assert!(state.activate_track_row(0).is_none());
    assert!(state.request_play_all().is_none());
    assert!(
        state
            .trigger_track_command(MosaicTrackCommand::DeleteFromDisk, 0)
            .is_none()
    );
    assert!(
        state
            .trigger_menu_command(MosaicTrackCommand::DeleteFromDisk)
            .is_none()
    );
}

#[test]
fn a_b_a_switch_reopen_and_generation_reset_reject_late_tokens() {
    let cfg = MosaicConfig {
        reduced_motion: true,
        ..MosaicConfig::default()
    };
    let mut state = MosaicState::new(snapshot_with(1, "", 16), cfg, 0.0, 0.0);

    // Open A (gen=1) -> tok_a1.
    let (id_a1, gen_a1, tok_a1) = extract_album_selected(&state.open_tile_by_key("0:0:0", 0.0));
    assert_eq!((id_a1, gen_a1), (1000, 1));

    // Switch to B (gen=1) -> tok_b; late A response rejected.
    let (id_b, gen_b, tok_b) = extract_album_selected(&state.open_tile_by_key("0:0:1", 10.0));
    assert_eq!((id_b, gen_b), (1001, 1));
    assert_ne!(tok_b, tok_a1);
    assert!(!state.sync_tracks(MosaicTrackSnapshot {
        generation: 1,
        album_id: 1000,
        request_token: tok_a1,
        tracks: make_tracks(1000, 10, 2, true),
    }));

    // Switch back to A (still gen=1) -> tok_a2; stale tok_a1 MUST be rejected!
    let (id_a2, gen_a2, tok_a2) = extract_album_selected(&state.open_tile_by_key("0:0:0", 20.0));
    assert_eq!((id_a2, gen_a2), (1000, 1));
    assert_ne!(tok_a2, tok_a1);
    assert_ne!(tok_a2, tok_b);
    assert!(!state.sync_tracks(MosaicTrackSnapshot {
        generation: 1,
        album_id: 1000,
        request_token: tok_a1,
        tracks: make_tracks(1000, 10, 2, true),
    }));
    assert!(state.sync_tracks(MosaicTrackSnapshot {
        generation: 1,
        album_id: 1000,
        request_token: tok_a2,
        tracks: make_tracks(1000, 20, 2, true),
    }));
    assert_eq!(state.selected_tracks()[0].track_id, 20);

    // Close and reopen A at same generation -> tok_a3 rejects tok_a2.
    state.close_album(30.0);
    let (_, _, tok_a3) = extract_album_selected(&state.open_tile_by_key("0:0:0", 40.0));
    assert_ne!(tok_a3, tok_a2);
    assert!(!state.sync_tracks(MosaicTrackSnapshot {
        generation: 1,
        album_id: 1000,
        request_token: tok_a2,
        tracks: make_tracks(1000, 20, 2, true),
    }));

    // Even if host generation wraps/resets 1 -> 2 -> 1, earlier token stays rejected.
    let ev_g2 = state.sync_snapshot(snapshot_with(2, "", 16));
    let (_, _, tok_g2) = extract_album_selected(&ev_g2);
    let ev_g1_again = state.sync_snapshot(snapshot_with(1, "", 16));
    let (_, _, tok_g1_again) = extract_album_selected(&ev_g1_again);
    assert_ne!(tok_g1_again, tok_a1);
    assert_ne!(tok_g1_again, tok_a3);
    assert_ne!(tok_g1_again, tok_g2);
    assert!(!state.sync_tracks(MosaicTrackSnapshot {
        generation: 1,
        album_id: 1000,
        request_token: tok_a3,
        tracks: make_tracks(1000, 30, 1, true),
    }));
    assert!(state.sync_tracks(MosaicTrackSnapshot {
        generation: 1,
        album_id: 1000,
        request_token: tok_g1_again,
        tracks: make_tracks(1000, 40, 1, true),
    }));
}

#[test]
fn pending_selection_invalidates_on_same_filter_slot_or_id_change() {
    let cfg = MosaicConfig {
        motion_enabled: true,
        reduced_motion: false,
        ..MosaicConfig::default()
    };
    let mut state = MosaicState::new(snapshot_with(1, "rock", 16), cfg, 0.0, 0.0);
    let (_, _, tok_a) = extract_album_selected(&state.open_tile_by_key("0:0:0", 0.0));
    let _ = state.tick(420.0);
    assert!(state.sync_tracks(MosaicTrackSnapshot {
        generation: 1,
        album_id: 1000,
        request_token: tok_a,
        tracks: make_tracks(1000, 1, 2, true),
    }));
    // Queue B (index 1, album_id 1001).
    assert!(state.open_tile_by_key("0:0:1", 500.0).is_empty());

    // Refresh with same filter & same count, keeping A at index 0 but replacing B at index 1 with C (9999).
    let mut replaced = make_albums(16).to_vec();
    replaced[1].album_id = 9999;
    let ev_refresh = state.sync_snapshot(MosaicSnapshot {
        generation: 2,
        filter_text: "rock".to_owned(),
        albums: Arc::from(replaced),
    });
    // A is collapsing, so no spurious reload is emitted and stale tracks are cleared immediately.
    assert!(ev_refresh.is_empty());
    assert!(state.selected_tracks().is_empty());
    assert!(state.request_play_all().is_none());

    // When collapse finishes, pending B MUST have been dropped (neither 1001 nor 9999 activates).
    let (_, ev_done) = state.tick(920.0);
    assert!(ev_done.iter().any(|e| matches!(
        e,
        MosaicEvent::SelectionCleared {
            previous_album_id: 1000
        }
    )));
    assert!(
        !ev_done
            .iter()
            .any(|e| matches!(e, MosaicEvent::AlbumSelected { .. }))
    );
    assert!(state.selection().is_none());

    // Pending B that still matches its slot/ID after a metadata refresh DOES activate with gen=3 & fresh token.
    let mut state2 = MosaicState::new(snapshot_with(1, "rock", 16), cfg, 0.0, 0.0);
    let _ = state2.open_tile_by_key("0:0:0", 0.0);
    let _ = state2.tick(420.0);
    assert!(state2.open_tile_by_key("0:0:1", 500.0).is_empty());
    let mut renamed = make_albums(16).to_vec();
    renamed[1].title = "B Renamed".to_owned();
    let _ = state2.sync_snapshot(MosaicSnapshot {
        generation: 3,
        filter_text: "rock".to_owned(),
        albums: Arc::from(renamed),
    });
    let (_, ev_b) = state2.tick(920.0);
    let (id_b, gen_b, tok_b) = extract_album_selected(&ev_b);
    assert_eq!((id_b, gen_b), (1001, 3));
    assert_ne!(tok_b, 0);
}

#[test]
fn render_time_bindings_reject_reordering_staleness_and_gate_commands() {
    let cfg = MosaicConfig {
        reduced_motion: true,
        playlist_mode: false,
        ..MosaicConfig::default()
    };
    let mut state = MosaicState::new(snapshot_with(1, "", 16), cfg, 0.0, 0.0);

    // Tile binding rejects stale generation or replaced album at same tile_key.
    let tile_bind = state.tile_binding("0:0:0").unwrap();
    let mut swapped = make_albums(16).to_vec();
    swapped[0].album_id = 7777;
    state.sync_snapshot(MosaicSnapshot {
        generation: 2,
        filter_text: String::new(),
        albums: Arc::from(swapped),
    });
    assert!(state.click_tile_bound(&tile_bind, 0.0).is_empty());
    assert!(state.selection().is_none());

    let fresh_tile = state.tile_binding("0:0:0").unwrap();
    let (_, _, tok) = extract_album_selected(&state.click_tile_bound(&fresh_tile, 0.0));
    let mut tracks = make_tracks(7777, 100, 2, true).to_vec();
    tracks[0].available = true; // track 100 (local)
    tracks[1].local_path = None;
    tracks[1].source = "wy".to_owned(); // track 101 (online)
    assert!(state.sync_tracks(MosaicTrackSnapshot {
        generation: 2,
        album_id: 7777,
        request_token: tok,
        tracks: Arc::from(tracks.clone()),
    }));

    // Capture row 0 binding (track 100) and open its menu.
    let bind_t100 = state.track_binding(0).unwrap();
    let bind_t101 = state.track_binding(1).unwrap();
    assert!(state.open_context_menu_bound(bind_t100, 10.0, 10.0));

    // Reorder [100, 101] -> [101, 100] between render and pointer release.
    let reordered = vec![tracks[1].clone(), tracks[0].clone()];
    assert!(state.sync_tracks(MosaicTrackSnapshot {
        generation: 2,
        album_id: 7777,
        request_token: tok,
        tracks: Arc::from(reordered.clone()),
    }));
    // Stale row 0 callback bound to track 100 resolves track 100 at new index 1 (never track 101).
    assert_eq!(
        state.activate_track_bound(bind_t100),
        Some(MosaicEvent::TrackActivated {
            album_id: 7777,
            track_id: 100,
            row_index: 1,
            context_track_ids: vec![101, 100],
            generation: 2,
            request_token: tok,
        })
    );
    // Live command gate allows DeleteFromDisk on local track 100, rejects Download on local track 100.
    assert!(
        state
            .trigger_track_command_bound(MosaicTrackCommand::Download, bind_t100)
            .is_none()
    );
    assert!(
        state
            .trigger_track_command_bound(MosaicTrackCommand::DeleteFromDisk, bind_t101)
            .is_none()
    );
    assert!(state.context_menu().is_some());
    // Menu item bound to track 101 cannot clobber open menu for track 100.
    assert!(
        state
            .trigger_menu_command_bound(MosaicTrackCommand::Favorite, bind_t101)
            .is_none()
    );
    assert!(state.context_menu().is_some());
    // Flipping track 100 from local to online closes its menu and immediately revokes DeleteFromDisk.
    let mut track100_online = tracks[0].clone();
    track100_online.local_path = None;
    track100_online.source = "wy".to_owned();
    assert!(state.sync_tracks(MosaicTrackSnapshot {
        generation: 2,
        album_id: 7777,
        request_token: tok,
        tracks: Arc::from(vec![tracks[1].clone(), track100_online]),
    }));
    assert!(state.context_menu().is_none());
    assert!(
        state
            .trigger_track_command_bound(MosaicTrackCommand::DeleteFromDisk, bind_t100)
            .is_none()
    );
    assert!(state.open_context_menu_bound(bind_t100, 10.0, 10.0));
    // Removing track 100 closes its menu and rejects its stale binding cleanly.
    assert!(state.sync_tracks(MosaicTrackSnapshot {
        generation: 2,
        album_id: 7777,
        request_token: tok,
        tracks: Arc::from(vec![tracks[1].clone()]),
    }));
    assert!(state.context_menu().is_none());
    assert!(state.activate_track_bound(bind_t100).is_none());
    assert!(
        state
            .trigger_track_command_bound(MosaicTrackCommand::Favorite, bind_t100)
            .is_none()
    );

    // Turning online track unavailable blocks PlayNow via command gate too.
    let mut unavail = tracks[1].clone();
    unavail.available = false;
    assert!(state.sync_tracks(MosaicTrackSnapshot {
        generation: 2,
        album_id: 7777,
        request_token: tok,
        tracks: Arc::from(vec![unavail]),
    }));
    assert!(state.open_context_menu_bound(bind_t101, 10.0, 10.0));
    assert!(
        state
            .trigger_menu_command_bound(MosaicTrackCommand::PlayNow, bind_t101)
            .is_none()
    );

    // Toggling playlist_mode closes open menu and flips Remove command gate.
    assert!(state.open_context_menu_bound(bind_t101, 10.0, 10.0));
    let mut playlist_cfg = cfg;
    playlist_cfg.playlist_mode = true;
    state.sync_config(playlist_cfg);
    assert!(state.context_menu().is_none());
    assert!(
        state
            .trigger_track_command_bound(MosaicTrackCommand::RemoveFromLibrary, bind_t101)
            .is_none()
    );
    assert!(matches!(
        state.trigger_track_command_bound(MosaicTrackCommand::RemoveFromPlaylist, bind_t101),
        Some(MosaicEvent::TrackCommandRequested {
            command: MosaicTrackCommand::RemoveFromPlaylist,
            track_id: 101,
            ..
        })
    ));
    // Stale Play All binding rejected if generation/token mismatch.
    assert!(state.request_play_all_bound(7777, 1, tok).is_none());
    assert!(state.request_play_all_bound(7777, 2, tok + 1).is_none());
    assert!(state.request_play_all_bound(7777, 2, tok).is_some());
}

#[test]
fn collapsing_overlay_rejects_track_actions_and_late_sync() {
    let cfg = MosaicConfig {
        motion_enabled: true,
        reduced_motion: false,
        ..MosaicConfig::default()
    };
    let mut state = MosaicState::new(snapshot_with(1, "", 16), cfg, 0.0, 0.0);
    let (_, _, tok) = extract_album_selected(&state.open_tile_by_key("0:0:0", 0.0));
    let _ = state.tick(420.0);
    assert!(state.sync_tracks(MosaicTrackSnapshot {
        generation: 1,
        album_id: 1000,
        request_token: tok,
        tracks: make_tracks(1000, 10, 2, true),
    }));
    let bind = state.track_binding(0).unwrap();

    // Start animated collapse: overlay keeps fading tracks visually, but all actions fail closed.
    let _ = state.close_album(500.0);
    assert!(!state.has_valid_tracks());
    assert!(state.request_play_all().is_none());
    assert!(state.activate_track_bound(bind).is_none());
    assert!(!state.open_context_menu(0, 10.0, 10.0));
    assert!(!state.sync_tracks(MosaicTrackSnapshot {
        generation: 1,
        album_id: 1000,
        request_token: tok,
        tracks: make_tracks(1000, 99, 1, true),
    }));
    let _ = state.tick(920.0);
    assert!(state.selected_tracks().is_empty());
}

#[test]
fn selected_album_100k_uses_o1_index_and_checks_stable_id() {
    let count = 100_000;
    let last_index = count - 1;
    let albums = make_albums(count);
    let last_album_id = albums[last_index].album_id;
    // With count=100_000, stride=ceil(sqrt(12500))=112; ((111*112+67)*8+7)=99_999.
    assert_eq!(mosaic_album_index(67, 111, 7, count), last_index);
    let key = tile_key(67, 111, 7);
    let rect = tile_world_rect(67, 111, 7);
    let cfg = MosaicConfig {
        viewport_width: 2560.0,
        viewport_height: 1600.0,
        reduced_motion: true,
        ..MosaicConfig::default()
    };
    let mut state = MosaicState::new(
        MosaicSnapshot {
            generation: 1,
            filter_text: String::new(),
            albums: albums.clone(),
        },
        cfg,
        rect.x - 100.0,
        rect.y - 100.0,
    );
    assert!(state.projected_tiles().len() < 200);
    let (sel_id, _, _) = extract_album_selected(&state.open_tile_by_key(&key, 0.0));
    assert_eq!(sel_id, last_album_id);
    assert_eq!(state.selection().unwrap().album_index, last_index);
    assert_eq!(state.selected_album().unwrap().album_id, last_album_id);

    // Move last_album_id to index 0 and replace index 99_999: O(1) slot+ID check
    // detects the mismatch immediately instead of scanning all 100k entries.
    let mut moved = albums.to_vec();
    moved[0].album_id = last_album_id;
    moved[last_index].album_id = 9_999_999;
    let ev = state.sync_snapshot(MosaicSnapshot {
        generation: 2,
        filter_text: String::new(),
        albums: Arc::from(moved),
    });
    assert!(ev.iter().any(|e| matches!(
        e,
        MosaicEvent::SelectionCleared {
            previous_album_id
        } if *previous_album_id == last_album_id
    )));
    assert!(state.selected_album().is_none());
}

#[test]
fn drag_threshold_cancels_tile_click_and_details_or_menu_block_wall() {
    let cfg = MosaicConfig {
        reduced_motion: true,
        ..MosaicConfig::default()
    };
    let mut state = MosaicState::new(snapshot_with(1, "", 16), cfg, 0.0, 0.0);

    // Small movement (< 10px) does NOT drag and allows click to open tile.
    assert!(state.begin_wall_press(100.0, 100.0));
    assert!(state.update_wall_drag(105.0, 104.0).is_empty());
    assert!(!state.end_wall_press());
    let click_ev = state.click_tile("0:0:0", 0.0);
    assert!(
        click_ev
            .iter()
            .any(|e| matches!(e, MosaicEvent::AlbumSelected { .. }))
    );

    // Large drag (>= 10px) pans wall and suppresses the following tile click.
    state.close_album(10.0);
    let pan_start = state.pan();
    assert!(state.begin_wall_press(200.0, 200.0));
    let drag_ev = state.update_wall_drag(250.0, 230.0);
    assert!(matches!(drag_ev[0], MosaicEvent::CameraChanged { .. }));
    assert_eq!(state.pan(), (pan_start.0 - 50.0, pan_start.1 - 30.0));
    // GPUI bubble order can deliver click before the ancestor's mouse-up.
    assert!(state.click_tile("0:0:1", 19.0).is_empty());
    assert!(state.selection().is_none());
    assert!(state.end_wall_press());
    assert!(state.click_tile("0:0:1", 20.0).is_empty());
    assert!(state.selection().is_none());

    // Hovering details overlay blocks wall drag & wheel.
    state.set_details_hovered(true);
    assert!(!state.begin_wall_press(200.0, 200.0));
    assert!(state.apply_wall_wheel_delta(40.0, 40.0).is_empty());
    state.set_details_hovered(false);

    // Open context menu blocks wall drag & wheel, and Escape closes menu before album.
    let (_, _, tok) = extract_album_selected(&state.open_tile_by_key("0:0:0", 30.0));
    assert!(state.sync_tracks(MosaicTrackSnapshot {
        generation: 1,
        album_id: 1000,
        request_token: tok,
        tracks: make_tracks(1000, 10, 3, true),
    }));
    assert!(state.open_context_menu(0, 100.0, 100.0));
    assert!(!state.begin_wall_press(50.0, 50.0));
    assert!(state.apply_wall_wheel_delta(20.0, 20.0).is_empty());

    let (handled_menu, ev_menu) = state.handle_escape(40.0);
    assert!(handled_menu);
    assert!(ev_menu.is_empty());
    assert!(state.context_menu().is_none());
    assert!(state.selection().is_some());

    let (handled_album, ev_album) = state.handle_escape(50.0);
    assert!(handled_album);
    assert!(
        ev_album
            .iter()
            .any(|e| matches!(e, MosaicEvent::SelectionCleared { .. }))
    );
    assert!(state.selection().is_none());
}

#[test]
fn wheel_conversion_tracks_scroll_and_round_button_bezier() {
    // Wall wheel: Qt pixel takes precedence over angle; angle * 0.6 otherwise.
    assert_eq!(
        convert_wall_wheel_qt(12.0, -24.0, 120.0, 120.0),
        (-12.0, 24.0)
    );
    assert_eq!(
        convert_wall_wheel_qt(0.0, 0.0, 120.0, -120.0),
        (-72.0, 72.0)
    );
    assert_eq!(convert_wall_wheel_gpui(true, 10.0, -15.0), (-10.0, 15.0));
    assert_eq!(convert_wall_wheel_gpui(false, 0.0, -3.0), (0.0, 72.0));

    // Track list wheel: pixel_dy or angle_dy * 0.5; clamps inside [-max_scroll, 0].
    assert_eq!(convert_tracks_wheel_qt(18.0, 120.0), 18.0);
    assert_eq!(convert_tracks_wheel_qt(0.0, -120.0), -60.0);
    assert_eq!(convert_tracks_wheel_gpui(false, -3.0), -60.0);
    let max_scroll = compute_tracks_max_scroll(10, 60.0, 300.0);
    assert_eq!(max_scroll, 300.0);
    assert_eq!(clamp_tracks_scroll_offset(0.0, 50.0, max_scroll), 0.0);
    assert_eq!(
        clamp_tracks_scroll_offset(-280.0, -50.0, max_scroll),
        -300.0
    );

    // Round button bezier [0.23, 1, 0.32, 1] is monotonic and hits endpoints.
    assert_eq!(ease_round_button_scale(0.0), 0.0);
    assert_eq!(ease_round_button_scale(1.0), 1.0);
    assert!(ease_round_button_scale(0.5) > 0.8);
}

#[test]
fn song_row_context_menu_cover_resolver_and_localization() {
    // SongRow compact (expanded mosaic inner list width = 429 - 20 = 409 < 620).
    let compact = compute_song_row_layout(409.0, false);
    assert!(compact.compact);
    assert_eq!(compact.height, 60.0);
    assert_eq!(compact.title_x, 78.0);
    assert_eq!(compact.album_width, 0.0);
    assert_eq!(
        format_song_subtitle("Artist", "Album", true),
        "Artist · Album"
    );
    assert_eq!(format_duration_ms(185_000), "3:05");

    let normal = compute_song_row_layout(720.0, false);
    assert!(!normal.compact);
    assert_eq!(normal.height, 62.0);
    assert_eq!(normal.title_x, 94.0);
    assert!((normal.album_width - (720.0 * 0.23 - 16.0)).abs() < 1e-4);

    // Context menu exact 10-item order, local/radio gating, and edge clamping.
    let local_menu = compute_menu_layout(
        980.0,
        680.0,
        1000.0,
        700.0,
        true,
        false,
        false,
        MosaicLocale::EnUs,
    );
    assert_eq!(local_menu.items.len(), 10);
    assert_eq!(local_menu.items[0].command.as_qml_command(), "play_now");
    assert_eq!(local_menu.items[5].command.as_qml_command(), "download");
    assert!(!local_menu.items[5].enabled); // local cannot download
    assert!(local_menu.items[6].separator_before && local_menu.items[6].enabled); // edit_tags
    assert!(local_menu.items[7].enabled); // show_in_explorer
    assert!(local_menu.items[8].separator_before);
    assert_eq!(
        local_menu.items[8].command,
        MosaicTrackCommand::RemoveFromLibrary
    );
    assert!(local_menu.items[9].destructive && local_menu.items[9].enabled);
    assert_eq!(local_menu.x, 1000.0 - MENU_WIDTH - MENU_VIEWPORT_MARGIN);
    assert_eq!(
        local_menu.y,
        700.0 - local_menu.height - MENU_VIEWPORT_MARGIN
    );

    let radio_menu = compute_menu_layout(
        50.0,
        50.0,
        800.0,
        600.0,
        false,
        true,
        true,
        MosaicLocale::ZhCn,
    );
    assert!(!radio_menu.items[4].enabled); // add_to_playlist disabled for radio
    assert!(!radio_menu.items[5].enabled); // download disabled for radio
    assert_eq!(
        radio_menu.items[8].command,
        MosaicTrackCommand::RemoveFromPlaylist
    );
    assert!(!radio_menu.items[9].enabled); // non-local cannot delete from disk

    // Narrow-height original Popup clips to the window, but its Flickable
    // retains the full row extent (including the last destructive row).
    for viewport_height in [246.0, 320.0, 700.0] {
        let menu = compute_menu_layout(40.0, viewport_height - 4.0, 800.0,
            viewport_height, true, false, false, MosaicLocale::EnUs);
        let viewport = (menu.height - 2.0 * MENU_PADDING).max(0.0);
        let max_scroll = (menu.content_height - viewport).max(0.0);
        let last = menu.items.last().expect("original menu has ten actions");
        assert_eq!(last.command, MosaicTrackCommand::DeleteFromDisk);
        assert_eq!(last.item_y + last.row_height, menu.content_height);
        assert!(last.item_y + last.row_height - max_scroll <= viewport);
        assert!(menu.y + menu.height <= viewport_height - MENU_VIEWPORT_MARGIN);
    }

    // Cover target resolver never routes network URLs.
    assert_eq!(resolve_cover_target(1, None, false), CoverTarget::None);
    assert_eq!(
        resolve_cover_target(1, None, true),
        CoverTarget::LibraryAlbum(1)
    );
    assert_eq!(
        resolve_cover_target(1, Some("https://example.com/a.jpg"), true),
        CoverTarget::None
    );
    assert_eq!(
        resolve_cover_target(1, Some("image://covers/1"), true),
        CoverTarget::None
    );
    assert_eq!(
        resolve_cover_target(1, Some("!db://artwork/1"), true),
        CoverTarget::AssetUri("!db://artwork/1".to_owned())
    );
    assert_eq!(
        resolve_cover_target(1, Some("file:///C:/Music/cover.jpg"), true),
        CoverTarget::LocalFile("C:/Music/cover.jpg".to_owned())
    );
    assert_eq!(
        resolve_cover_target(1, Some("file:///home/user/cover.png"), true),
        CoverTarget::LocalFile("/home/user/cover.png".to_owned())
    );
    assert_eq!(artwork_pixels_for_thumbnail(1.5), 96);

    // Detail subtitle localization matches `en_US.json`.
    assert_eq!(
        format_detail_subtitle("The Beach Boys", 13, MosaicLocale::ZhCn),
        "The Beach Boys · 13 首歌曲"
    );
    assert_eq!(
        format_detail_subtitle("The Beach Boys", 13, MosaicLocale::EnUs),
        "The Beach Boys · 13 tracks"
    );
}

#[test]
fn resize_keeps_expanded_detail_centered_without_changing_selection_identity() {
    let cfg=MosaicConfig {reduced_motion:true,viewport_width:1024.,viewport_height:700.,sidebar_width:216.,..Default::default()};
    let mut state=MosaicState::new(snapshot_with(1,"",24),cfg,0.,0.);
    let key=tile_key(0,0,0);
    state.open_tile_by_key(&key,0.);
    let sel=state.selection().unwrap().clone();
    let events=state.set_viewport(800.,600.);
    let expected=compute_camera_target(sel.base_rect,800.,600.,216.);
    assert_eq!(state.pan(),expected);
    assert_eq!(events,vec![MosaicEvent::CameraChanged{pan_x:expected.0,pan_y:expected.1}]);
    assert_eq!(state.selection().unwrap().request_token,sel.request_token);
    let active=state.projected_tiles().into_iter().find(|tile|tile.is_selected).unwrap();
    assert!(active.screen_rect.x>=216.);
    assert!(active.screen_rect.x+active.screen_rect.width<=800.);
    let mut config=state.config();
    config.sidebar_width=76.;
    state.sync_config(config);
    assert_eq!(state.pan(),compute_camera_target(sel.base_rect,800.,600.,76.));
    state.close_album(10.);
    let pan=state.pan();
    assert!(state.set_viewport(1400.,900.).is_empty());
    assert_eq!(state.pan(),pan);
}

#[test]
fn mosaic_context_menu_original_fade_and_noninteractive_exit() {
    let menu = MosaicContextMenuState { track_id: 9, album_id: 3, generation: 1,
        request_token: 7, row_index: 0, cursor_x: 20., cursor_y: 30., is_local: true, is_radio: false };
    let mut presentation = MosaicMenuPresentation::default();
    let cfg = MosaicConfig::default();
    let (_, a, live) = presentation.sample(Some(&menu), 0., cfg).unwrap();
    assert!(live && a == 0. && presentation.is_animating());
    let (_, a, live) = presentation.sample(Some(&menu), 60., cfg).unwrap();
    assert!(live && (a - 0.5).abs() < 1e-6);
    let (_, a, live) = presentation.sample(None, 60., cfg).unwrap();
    assert!(!live && (a - 0.5).abs() < 1e-6);
    let (_, a, live) = presentation.sample(None, 110., cfg).unwrap();
    assert!(!live && (a - 0.25).abs() < 1e-6);
    let (_, a, live) = presentation.sample(Some(&menu), 110., cfg).unwrap();
    assert!(live && (a - 0.25).abs() < 1e-6);
    let (_, a, live) = presentation.sample(Some(&menu), 230., cfg).unwrap();
    assert!(live && a == 1. && !presentation.is_animating());
    assert!(!presentation.sample(None, 240., cfg).unwrap().2);
    assert!(presentation.sample(None, 340., cfg).is_none());
    assert!(!presentation.is_animating());

    let bright = MosaicConfig { bright_motion_style: true, ..cfg };
    presentation.sample(Some(&menu), 400., bright);
    assert!((presentation.sample(Some(&menu), 443., bright).unwrap().1 - 0.5).abs() < 1e-6);
    let reduced = MosaicConfig { reduced_motion: true, ..cfg };
    assert_eq!(presentation.sample(Some(&menu), 445., reduced).unwrap().1, 1.);
    assert!(presentation.sample(None, 446., reduced).is_none());
    assert!(!presentation.is_animating());

    presentation.sample(Some(&menu), 500., cfg);
    presentation.sample(Some(&menu), 620., cfg);
    presentation.sample(None, 620., cfg);
    let next = MosaicContextMenuState { track_id: 11, cursor_x: 80., ..menu.clone() };
    let (shown, a, live) = presentation.sample(Some(&next), 650., cfg).unwrap();
    assert_eq!(shown.track_id, 11);
    assert!(live && a == 0.);
}
