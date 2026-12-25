//! Standalone unit tests for ListenFree's original `SongContextMenu`
//! (`layout` + `model`).
//!
//! Compiled and executed offline via `rustc --edition=2024 --test -D warnings`.

use std::sync::Arc;

use super::layout::{
    BRIGHT_MOTION_SCALE, CARD_STRONG_DARK_RGBA, CARD_STRONG_LIGHT_RGBA, DEFAULT_CONTENT_HEIGHT,
    DEFAULT_POPUP_HEIGHT, DEFAULT_SEPARATORS, DESTRUCTIVE_TEXT_RGB, DIVIDER_DARK_RGBA,
    DIVIDER_LIGHT_RGBA, ENTER_DURATION_BASE_MS, EXIT_DURATION_BASE_MS, FONT_PIXEL_SIZE,
    HOVER_DESTRUCTIVE_RGBA, HOVER_NORMAL_RGBA, INNER_PADDING, ITEM_RADIUS, ITEM_TEXT_MARGIN_X,
    MENU_ITEM_COUNT, MENU_WIDTH, MenuMotionConfig, POPUP_RADIUS, ROW_HEIGHT, SEPARATOR_HEIGHT,
    SEPARATOR_INSET_X, SEPARATOR_OFFSET_Y, SEPARATOR_THICKNESS, SHADOW_OPACITY, SongContextPalette,
    TEXT_MUTED_DARK_RGB, TEXT_MUTED_LIGHT_RGB, TEXT_PRIMARY_DARK_RGB, TEXT_PRIMARY_LIGHT_RGB,
    VIEWPORT_MARGIN, compute_menu_layout, effective_duration_ms, ensure_item_visible,
};
use super::model::{
    ActionCapability, DismissReason, MenuPoint, MenuViewport, OpenRejectedReason, ProviderId,
    REASON_LOCAL_NO_DOWNLOAD_ZH, REASON_METADATA_ONLY_ZH, REASON_ONLY_LOCAL_DELETE_ZH,
    REASON_ONLY_LOCAL_EDIT_ZH, REASON_ONLY_LOCAL_EXPLORER_ZH, REASON_RADIO_NO_DOWNLOAD_ZH,
    REASON_RADIO_NO_PLAYLIST_ZH, SongContextCapabilities, SongContextCommand, SongContextEvent,
    SongContextLocale, SongContextModel, SongContextSnapshot, SongContextTarget, SongContextTheme,
    SongTrackFlags, TrackStableId, resolve_commands, resolve_menu_items,
};

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.0e-4
}

fn synthetic_target(
    provider: &str,
    track_id: &str,
    row_index: usize,
    generation: u64,
    flags: SongTrackFlags,
) -> SongContextTarget {
    SongContextTarget::new(
        ProviderId::new(provider),
        TrackStableId::new(track_id),
        row_index,
        generation,
        flags,
    )
}

fn open_snapshot(
    generation: u64,
    request_id: u64,
    anchor: MenuPoint,
    viewport: MenuViewport,
    target: SongContextTarget,
    playlist_mode: bool,
    capabilities: SongContextCapabilities,
) -> Arc<SongContextSnapshot> {
    Arc::new(SongContextSnapshot {
        generation,
        request_id,
        opened: true,
        anchor: Some(anchor),
        viewport: Some(viewport),
        target: Some(target),
        playlist_mode,
        capabilities,
        locale: SongContextLocale::Chinese,
        theme: SongContextTheme::default(),
        motion: MenuMotionConfig::default(),
        return_focus_on_outside_click: true,
    })
}

#[test]
fn exact_qml_geometry_and_palette_tokens() {
    assert_eq!(MENU_ITEM_COUNT, 10);
    assert_eq!(MENU_WIDTH, 218.0);
    assert_eq!(VIEWPORT_MARGIN, 8.0);
    assert_eq!(INNER_PADDING, 6.0);
    assert_eq!(ROW_HEIGHT, 34.0);
    assert_eq!(SEPARATOR_HEIGHT, 7.0);
    assert_eq!(SEPARATOR_INSET_X, 8.0);
    assert_eq!(SEPARATOR_OFFSET_Y, 3.0);
    assert_eq!(SEPARATOR_THICKNESS, 1.0);
    assert_eq!(POPUP_RADIUS, 14.0);
    assert_eq!(ITEM_RADIUS, 8.0);
    assert_eq!(ITEM_TEXT_MARGIN_X, 12.0);
    assert_eq!(FONT_PIXEL_SIZE, 13.0);
    assert!(approx_eq(DEFAULT_CONTENT_HEIGHT, 354.0));
    assert!(approx_eq(DEFAULT_POPUP_HEIGHT, 366.0));
    assert_eq!(ENTER_DURATION_BASE_MS, 120.0);
    assert_eq!(EXIT_DURATION_BASE_MS, 100.0);
    assert!(approx_eq(BRIGHT_MOTION_SCALE, 0.72));
    assert!(approx_eq(SHADOW_OPACITY, 0.16));

    let light = SongContextPalette::resolve(false);
    assert_eq!(light.surface_tint_rgba, CARD_STRONG_LIGHT_RGBA);
    assert_eq!(light.surface_fallback_rgba, 0xFF_FF_FF_FF);
    assert_eq!(light.divider_rgba, DIVIDER_LIGHT_RGBA);
    assert_eq!(light.text_primary_rgb, TEXT_PRIMARY_LIGHT_RGB);
    assert_eq!(light.text_muted_rgb, TEXT_MUTED_LIGHT_RGB);
    assert_eq!(light.destructive_text_rgb, DESTRUCTIVE_TEXT_RGB);
    assert_eq!(light.hover_normal_rgba, HOVER_NORMAL_RGBA);
    assert_eq!(light.hover_destructive_rgba, HOVER_DESTRUCTIVE_RGBA);
    // Disabled always overrides destructive color (`ContextMenu.qml:165-166`).
    assert_eq!(light.item_text_rgb(false, true), TEXT_MUTED_LIGHT_RGB);
    assert_eq!(light.item_text_rgb(true, true), DESTRUCTIVE_TEXT_RGB);
    assert_eq!(light.item_bg_rgba(false, true, true), 0);
    assert_eq!(light.item_bg_rgba(true, false, true), HOVER_NORMAL_RGBA);
    assert_eq!(light.item_bg_rgba(true, true, true), HOVER_DESTRUCTIVE_RGBA);

    let dark = SongContextPalette::resolve(true);
    assert_eq!(dark.surface_tint_rgba, CARD_STRONG_DARK_RGBA);
    assert_eq!(dark.surface_fallback_rgba, 0x2D_37_40_FF);
    assert_eq!(dark.divider_rgba, DIVIDER_DARK_RGBA);
    assert_eq!(dark.text_primary_rgb, TEXT_PRIMARY_DARK_RGB);
    assert_eq!(dark.text_muted_rgb, TEXT_MUTED_DARK_RGB);
    assert_eq!(dark.item_text_rgb(false, true), TEXT_MUTED_DARK_RGB);
}

#[test]
fn ten_actions_exact_order_labels_and_separators() {
    let cmds_lib = resolve_commands(false);
    let expected_lib = [
        ("play_now", "立即播放", "Play now", false, false),
        ("play_next", "下一首播放", "Play next", false, false),
        (
            "favorite",
            "收藏 / 取消收藏",
            "Add / Remove favorite",
            false,
            false,
        ),
        ("add_to_queue", "加入队尾", "Add to queue", false, false),
        (
            "add_to_playlist",
            "添加到歌单",
            "Add to playlist",
            false,
            false,
        ),
        ("download", "下载歌曲", "Download track", false, false),
        ("edit_tags", "编辑信息", "Edit information", true, false),
        (
            "show_in_explorer",
            "在资源管理器中显示",
            "Show in Explorer",
            false,
            false,
        ),
        (
            "remove_from_library",
            "从资料库移除",
            "Remove from library",
            true,
            false,
        ),
        (
            "delete_from_disk",
            "从磁盘删除",
            "Delete from disk",
            false,
            true,
        ),
    ];
    for (i, (cmd_str, zh, en, sep, destructive)) in expected_lib.iter().enumerate() {
        let c = cmds_lib[i];
        assert_eq!(c.command_str(), *cmd_str);
        assert_eq!(SongContextCommand::from_command_str(cmd_str), Some(c));
        assert_eq!(c.label(SongContextLocale::Chinese), *zh);
        assert_eq!(c.label(SongContextLocale::English), *en);
        assert_eq!(c.separator_before(), *sep);
        assert_eq!(DEFAULT_SEPARATORS[i], *sep);
        assert_eq!(c.is_destructive(), *destructive);
    }

    let cmds_pl = resolve_commands(true);
    assert_eq!(cmds_pl[8], SongContextCommand::RemoveFromPlaylist);
    assert_eq!(cmds_pl[8].command_str(), "remove_from_playlist");
    assert_eq!(cmds_pl[8].label(SongContextLocale::Chinese), "从歌单移除");
    assert_eq!(
        cmds_pl[8].label(SongContextLocale::English),
        "Remove from playlist"
    );
    assert!(cmds_pl[8].separator_before());
}

#[test]
fn qml_enable_conditions_for_local_online_and_radio_tracks() {
    let caps = SongContextCapabilities::all_enabled();

    // Online track: can download & add_to_playlist; local-only actions stay disabled.
    let online = synthetic_target("kw", "syn-online-1", 0, 1, SongTrackFlags::online());
    let online_items = resolve_menu_items(Some(&online), false, &caps, SongContextLocale::Chinese);
    for (idx, item) in online_items.iter().enumerate() {
        let expect_enabled = !matches!(idx, 6 | 7 | 9);
        assert_eq!(item.enabled, expect_enabled, "online idx {idx}");
        assert_eq!(item.disabled_reason.is_none(), expect_enabled);
    }
    assert_eq!(
        online_items[6].disabled_reason.as_deref(),
        Some(REASON_ONLY_LOCAL_EDIT_ZH)
    );
    assert_eq!(
        online_items[7].disabled_reason.as_deref(),
        Some(REASON_ONLY_LOCAL_EXPLORER_ZH)
    );
    assert_eq!(
        online_items[9].disabled_reason.as_deref(),
        Some(REASON_ONLY_LOCAL_DELETE_ZH)
    );

    // Local track (both source=local and has_local_path flag variants): cannot download.
    for flags in [
        SongTrackFlags::local(),
        SongTrackFlags::local_by_source_only(),
        SongTrackFlags::local_by_path_flag(),
    ] {
        let local = synthetic_target("local", "syn-local-7", 2, 1, flags);
        let local_items = resolve_menu_items(Some(&local), true, &caps, SongContextLocale::Chinese);
        for (idx, item) in local_items.iter().enumerate() {
            let expect_enabled = idx != 5;
            assert_eq!(
                item.enabled, expect_enabled,
                "local flags {flags:?} idx {idx}"
            );
        }
        assert_eq!(
            local_items[5].disabled_reason.as_deref(),
            Some(REASON_LOCAL_NO_DOWNLOAD_ZH)
        );
        assert_eq!(
            local_items[8].command,
            SongContextCommand::RemoveFromPlaylist
        );
    }

    // Radio program: cannot add_to_playlist, download, edit_tags, show_in_explorer, delete_from_disk.
    let radio = synthetic_target("wy", "syn-radio-9", 4, 1, SongTrackFlags::radio());
    let radio_items = resolve_menu_items(Some(&radio), false, &caps, SongContextLocale::Chinese);
    for (idx, item) in radio_items.iter().enumerate() {
        let expect_enabled = matches!(idx, 0 | 1 | 2 | 3 | 8);
        assert_eq!(item.enabled, expect_enabled, "radio idx {idx}");
    }
    assert_eq!(
        radio_items[4].disabled_reason.as_deref(),
        Some(REASON_RADIO_NO_PLAYLIST_ZH)
    );
    assert_eq!(
        radio_items[5].disabled_reason.as_deref(),
        Some(REASON_RADIO_NO_DOWNLOAD_ZH)
    );
}

#[test]
fn edge_clamping_small_windows_and_short_window_scrolling() {
    // Normal viewport: exact 218x366 popup clamped with 8px margin on all edges.
    let right_bottom = compute_menu_layout(1270.0, 790.0, 1280.0, 800.0, DEFAULT_SEPARATORS);
    assert!(!right_bottom.width_clamped_for_narrow_viewport);
    assert!(approx_eq(right_bottom.popup.width, 218.0));
    assert!(approx_eq(right_bottom.popup.height, 366.0));
    assert!(approx_eq(right_bottom.popup.x, 1280.0 - 218.0 - 8.0));
    assert!(approx_eq(right_bottom.popup.y, 800.0 - 366.0 - 8.0));
    assert!(!right_bottom.needs_scroll);
    assert!(approx_eq(right_bottom.max_scroll_y, 0.0));

    // Negative / NaN coordinates clamp cleanly to 8px top-left margin.
    let clamped_tl = compute_menu_layout(-50.0, f32::NAN, 1280.0, 800.0, DEFAULT_SEPARATORS);
    assert!(approx_eq(clamped_tl.popup.x, 8.0));
    assert!(approx_eq(clamped_tl.popup.y, 8.0));

    // Short window (height 200px): popup shrinks to 184px, inner viewport 172px, scrolls 182px.
    let short = compute_menu_layout(20.0, 50.0, 800.0, 200.0, DEFAULT_SEPARATORS);
    assert!(approx_eq(short.popup.height, 184.0));
    assert!(approx_eq(short.popup.y, 8.0));
    assert!(approx_eq(short.inner_viewport.height, 172.0));
    assert!(approx_eq(short.content_height, 354.0));
    assert!(short.needs_scroll);
    assert!(approx_eq(short.max_scroll_y, 182.0));

    // Verify last item scrolls into view cleanly and moving back up keeps a clipped separator visible.
    let s_bottom = ensure_item_visible(
        0.0,
        &short.items[9],
        short.inner_viewport.height,
        short.max_scroll_y,
    );
    assert!(approx_eq(s_bottom, 182.0));
    let shorter = compute_menu_layout(20.0, 50.0, 800.0, 140.0, DEFAULT_SEPARATORS);
    assert!(approx_eq(shorter.inner_viewport.height, 112.0));
    assert!(approx_eq(shorter.max_scroll_y, 242.0));
    let s_sep = ensure_item_visible(
        shorter.max_scroll_y,
        &shorter.items[6],
        shorter.inner_viewport.height,
        shorter.max_scroll_y,
    );
    assert!(approx_eq(s_sep, shorter.items[6].slot_rect.y));

    // Ultra-narrow window (width 180px < 234px) shrinks width to avoid right overflow.
    let narrow = compute_menu_layout(100.0, 10.0, 180.0, 500.0, DEFAULT_SEPARATORS);
    assert!(narrow.width_clamped_for_narrow_viewport);
    assert!(approx_eq(narrow.popup.width, 164.0));
    assert!(approx_eq(narrow.popup.x, 8.0));
    assert!(narrow.popup.right() <= 172.0 + 1.0e-4);

    // Tiny window (< 16px) collapses cleanly without NaN or negative size.
    let tiny = compute_menu_layout(0.0, 0.0, 10.0, 12.0, DEFAULT_SEPARATORS);
    assert_eq!(tiny.popup.width, 0.0);
    assert_eq!(tiny.popup.height, 0.0);
    assert_eq!(tiny.inner_viewport.width, 0.0);
    assert_eq!(tiny.inner_viewport.height, 0.0);
    assert!(!tiny.needs_scroll);
}

#[test]
fn motion_durations_reduced_motion_and_reversal() {
    let elegant = MenuMotionConfig {
        motion_enabled: true,
        bright_style: false,
        reduced_motion: false,
    };
    assert_eq!(
        effective_duration_ms(ENTER_DURATION_BASE_MS, elegant),
        120.0
    );
    assert_eq!(effective_duration_ms(EXIT_DURATION_BASE_MS, elegant), 100.0);

    let bright = MenuMotionConfig {
        motion_enabled: true,
        bright_style: true,
        reduced_motion: false,
    };
    assert_eq!(effective_duration_ms(ENTER_DURATION_BASE_MS, bright), 86.0);
    assert_eq!(effective_duration_ms(EXIT_DURATION_BASE_MS, bright), 72.0);

    let reduced = MenuMotionConfig {
        motion_enabled: true,
        bright_style: false,
        reduced_motion: true,
    };
    assert_eq!(effective_duration_ms(ENTER_DURATION_BASE_MS, reduced), 0.0);
    assert_eq!(effective_duration_ms(EXIT_DURATION_BASE_MS, reduced), 0.0);

    let disabled = MenuMotionConfig {
        motion_enabled: false,
        bright_style: false,
        reduced_motion: false,
    };
    assert_eq!(effective_duration_ms(ENTER_DURATION_BASE_MS, disabled), 0.0);

    // Open -> mid-fade -> dismiss reverses continuously from current opacity.
    let target = synthetic_target("kw", "syn-motion", 0, 1, SongTrackFlags::online());
    let mut model = SongContextModel::new_at(
        open_snapshot(
            1,
            1,
            MenuPoint::new(10.0, 10.0),
            MenuViewport::new(800.0, 600.0),
            target,
            false,
            SongContextCapabilities::online_metadata_only(SongContextLocale::Chinese),
        ),
        0.0,
    );
    let (op_mid, anim_mid) = model.tick(60.0);
    assert!(anim_mid);
    assert!(approx_eq(op_mid, 0.5));

    let ev = model.dismiss(DismissReason::Escape, 60.0);
    assert!(matches!(
        ev,
        Some(SongContextEvent::Dismissed {
            reason: DismissReason::Escape,
            return_focus: true,
            ..
        })
    ));
    // Halfway remaining (0.5 -> 0.0) scales 100ms exit to 50ms.
    let (op_rev, anim_rev) = model.tick(85.0);
    assert!(anim_rev);
    assert!(approx_eq(op_rev, 0.25));
    let (op_end, anim_end) = model.tick(110.0);
    assert!(!anim_end);
    assert!(approx_eq(op_end, 0.0));
    assert!(!model.is_visible());

    // Host reduced-motion override snaps immediately.
    let mut model2 = SongContextModel::new_at(
        open_snapshot(
            1,
            1,
            MenuPoint::new(10.0, 10.0),
            MenuViewport::new(800.0, 600.0),
            synthetic_target("kw", "syn-motion-2", 0, 1, SongTrackFlags::online()),
            false,
            SongContextCapabilities::all_disabled(),
        ),
        0.0,
    );
    let (op_snap, anim_snap) = model2.tick_with_reduced_motion(10.0, true);
    assert!(!anim_snap);
    assert!(approx_eq(op_snap, 1.0));
}

#[test]
fn stale_generation_reopen_suppression_and_focus_return() {
    let t1 = synthetic_target("kw", "syn-a", 0, 1, SongTrackFlags::online());
    let t2 = synthetic_target("wy", "syn-b", 3, 1, SongTrackFlags::online());
    let mut caps = SongContextCapabilities::all_disabled();
    caps.play_now = ActionCapability::enabled();
    caps.favorite = ActionCapability::enabled();

    let mut model = SongContextModel::new_at(
        open_snapshot(
            1,
            1,
            MenuPoint::new(20.0, 30.0),
            MenuViewport::new(800.0, 600.0),
            t1.clone(),
            false,
            caps.clone(),
        ),
        0.0,
    );
    assert!(model.is_open());
    assert!(model.take_pending_focus_menu());
    assert!(!model.take_pending_focus_menu());
    let tok1 = model.open_token();

    // Reject stale generation open_at without stealing focus or mutating token.
    let stale_target = synthetic_target("kw", "syn-old", 1, 0, SongTrackFlags::online());
    assert_eq!(
        model.open_at(MenuPoint::new(5.0, 5.0), stale_target, 10.0),
        Err(OpenRejectedReason::StaleGeneration)
    );
    assert_eq!(model.open_token(), tok1);
    assert!(!model.take_pending_focus_menu());

    // Reject empty structured identity.
    let invalid_target = synthetic_target("  ", "syn-x", 0, 1, SongTrackFlags::online());
    assert_eq!(
        model.open_at(MenuPoint::new(5.0, 5.0), invalid_target, 10.0),
        Err(OpenRejectedReason::InvalidTarget)
    );

    // Reopen on t2 increments token, resets scroll/highlight, requests focus again.
    let layout = compute_menu_layout(20.0, 30.0, 800.0, 200.0, DEFAULT_SEPARATORS);
    model.set_scroll_y(120.0, layout.max_scroll_y);
    let _ = model.move_highlight(1, &layout);
    let tok2 = model
        .open_at(MenuPoint::new(40.0, 50.0), t2.clone(), 20.0)
        .unwrap();
    assert!(tok2 > tok1);
    assert_eq!(model.scroll_y(), 0.0);
    assert_eq!(model.take_pending_scroll_sync(), Some(0.0));
    assert_eq!(model.highlighted_index(), None);
    assert!(model.take_pending_focus_menu());

    // Old open_token or old target cannot emit commands.
    assert!(
        model
            .activate_command(0, SongContextCommand::PlayNow, &t2, tok1, 30.0)
            .is_none()
    );
    assert!(
        model
            .activate_command(0, SongContextCommand::PlayNow, &t1, tok2, 30.0)
            .is_none()
    );
    // Wrong slot variant (playlist mode false vs RemoveFromPlaylist) cannot emit.
    assert!(
        model
            .activate_command(8, SongContextCommand::RemoveFromPlaylist, &t2, tok2, 30.0)
            .is_none()
    );

    // Valid command emits exactly one CommandRequested (no Dismissed) and returns focus.
    let ev = model.activate_command(0, SongContextCommand::PlayNow, &t2, tok2, 30.0);
    assert_eq!(
        ev,
        Some(SongContextEvent::CommandRequested {
            command: SongContextCommand::PlayNow,
            context: t2.clone(),
            destructive: false,
            requires_host_confirmation: false,
            open_token: tok2,
        })
    );
    assert!(!model.is_open());
    assert!(model.take_pending_return_focus());

    // A stale unacknowledged snapshot push with same (gen=1, req=1, target=t1) must not reopen.
    let stale_push = model.sync_snapshot(
        open_snapshot(
            1,
            1,
            MenuPoint::new(20.0, 30.0),
            MenuViewport::new(800.0, 600.0),
            t1.clone(),
            false,
            caps.clone(),
        ),
        40.0,
    );
    assert!(!stale_push.opened);
    assert!(!model.is_open());

    // Incrementing request_id explicitly reopens the menu cleanly.
    let reopen = model.sync_snapshot(
        open_snapshot(
            1,
            2,
            MenuPoint::new(20.0, 30.0),
            MenuViewport::new(800.0, 600.0),
            t1.clone(),
            false,
            caps.clone(),
        ),
        50.0,
    );
    assert!(reopen.opened);
    assert!(model.is_open());

    // Advancing dataset generation with mismatched target fails closed and invalidates.
    let invalidated = model.sync_snapshot(
        open_snapshot(
            2,
            3,
            MenuPoint::new(20.0, 30.0),
            MenuViewport::new(800.0, 600.0),
            t1,
            false,
            caps,
        ),
        60.0,
    );
    assert!(invalidated.rejected_stale_target);
    assert_eq!(
        invalidated.closed_reason,
        Some(DismissReason::ContextInvalidated)
    );
    assert!(!model.is_open());
    assert!(model.take_pending_return_focus());
}

#[test]
fn no_enabled_commands_and_destructive_gate() {
    // 1. Metadata-only fail-closed menu: zero enabled commands, keyboard nav stays None.
    let online = synthetic_target("kw", "syn-meta", 0, 1, SongTrackFlags::online());
    let mut meta_model = SongContextModel::new_at(
        open_snapshot(
            1,
            1,
            MenuPoint::new(10.0, 10.0),
            MenuViewport::new(800.0, 600.0),
            online.clone(),
            false,
            SongContextCapabilities::online_metadata_only(SongContextLocale::Chinese),
        ),
        0.0,
    );
    assert!(!meta_model.has_any_enabled());
    assert_eq!(meta_model.enabled_count(), 0);
    for item in meta_model.items() {
        assert!(!item.enabled);
        let reason = item.disabled_reason.as_deref().unwrap_or("");
        assert!(!reason.is_empty());
        if item.qml_enabled {
            assert_eq!(reason, REASON_METADATA_ONLY_ZH);
        }
    }
    let layout = compute_menu_layout(10.0, 10.0, 800.0, 600.0, DEFAULT_SEPARATORS);
    assert_eq!(meta_model.move_highlight(1, &layout), None);
    assert_eq!(meta_model.select_edge_highlight(true, &layout), None);
    assert!(meta_model.activate_highlighted(10.0).is_none());
    meta_model.set_hovered(Some(0));
    assert_eq!(meta_model.hovered_index(), None);
    assert!(
        meta_model
            .activate_command(
                0,
                SongContextCommand::PlayNow,
                &online,
                meta_model.open_token(),
                10.0
            )
            .is_none()
    );

    // 2. Destructive command blocked on online track even if host erroneously enables it.
    let mut bad_caps = SongContextCapabilities::all_disabled();
    bad_caps.delete_from_disk = ActionCapability::enabled();
    let mut online_destructive_guard = SongContextModel::new_at(
        open_snapshot(
            1,
            1,
            MenuPoint::new(10.0, 10.0),
            MenuViewport::new(800.0, 600.0),
            online.clone(),
            false,
            bad_caps.clone(),
        ),
        0.0,
    );
    assert!(!online_destructive_guard.items()[9].enabled);
    assert!(
        online_destructive_guard
            .activate_command(
                9,
                SongContextCommand::DeleteFromDisk,
                &online,
                online_destructive_guard.open_token(),
                10.0
            )
            .is_none()
    );

    // 3. Destructive command on local track with explicit capability emits intent ONLY
    //    with `destructive: true` and `requires_host_confirmation: true`.
    let local = synthetic_target("local", "syn-local-99", 5, 2, SongTrackFlags::local());
    let mut local_model = SongContextModel::new_at(
        open_snapshot(
            2,
            1,
            MenuPoint::new(10.0, 10.0),
            MenuViewport::new(800.0, 600.0),
            local.clone(),
            false,
            bad_caps,
        ),
        0.0,
    );
    let tok = local_model.open_token();
    let ev = local_model.activate_command(9, SongContextCommand::DeleteFromDisk, &local, tok, 15.0);
    assert_eq!(
        ev,
        Some(SongContextEvent::CommandRequested {
            command: SongContextCommand::DeleteFromDisk,
            context: local,
            destructive: true,
            requires_host_confirmation: true,
            open_token: tok,
        })
    );
}

#[test]
fn keyboard_navigation_inplace_updates_and_outside_click_focus() {
    let target = synthetic_target("wy", "syn-kbd", 1, 3, SongTrackFlags::online());
    let mut caps = SongContextCapabilities::all_disabled();
    caps.play_now = ActionCapability::enabled();
    caps.add_to_queue = ActionCapability::enabled();
    caps.remove_from_library = ActionCapability::enabled();

    let mut model = SongContextModel::new_at(
        open_snapshot(
            3,
            1,
            MenuPoint::new(12.0, 12.0),
            MenuViewport::new(800.0, 600.0),
            target.clone(),
            false,
            caps.clone(),
        ),
        0.0,
    );
    let layout = compute_menu_layout(12.0, 12.0, 800.0, 600.0, DEFAULT_SEPARATORS);
    assert_eq!(model.move_highlight(1, &layout), Some(0));
    assert_eq!(model.move_highlight(1, &layout), Some(3));
    assert_eq!(model.move_highlight(1, &layout), Some(8));
    assert_eq!(model.move_highlight(1, &layout), Some(0));
    assert_eq!(model.move_highlight(-1, &layout), Some(8));
    assert_eq!(model.select_edge_highlight(true, &layout), Some(0));
    assert_eq!(model.select_edge_highlight(false, &layout), Some(8));

    // In-place capability refresh disables the highlighted row and clears highlight/hover.
    model.set_hovered(Some(8));
    assert_eq!(model.hovered_index(), Some(8));
    caps.remove_from_library = ActionCapability::disabled_with_reason("只读列表");
    let upd = model.sync_snapshot(
        open_snapshot(
            3,
            1,
            MenuPoint::new(12.0, 12.0),
            MenuViewport::new(800.0, 600.0),
            target.clone(),
            false,
            caps.clone(),
        ),
        20.0,
    );
    assert!(upd.updated_in_place);
    assert_eq!(model.highlighted_index(), None);
    assert_eq!(model.hovered_index(), None);
    assert_eq!(
        model.items()[8].disabled_reason.as_deref(),
        Some("只读列表")
    );

    // Keyboard Enter after moving to PlayNow emits exactly one command.
    assert_eq!(model.move_highlight(1, &layout), Some(0));
    let ev = model.activate_highlighted(30.0);
    assert!(matches!(
        ev,
        Some(SongContextEvent::CommandRequested {
            command: SongContextCommand::PlayNow,
            ..
        })
    ));

    // OutsideClick respects `return_focus_on_outside_click = false`.
    let mut no_ret_snap = (*open_snapshot(
        3,
        2,
        MenuPoint::new(12.0, 12.0),
        MenuViewport::new(800.0, 600.0),
        target,
        false,
        caps,
    ))
    .clone();
    no_ret_snap.return_focus_on_outside_click = false;
    let mut model2 = SongContextModel::new_at(Arc::new(no_ret_snap), 0.0);
    let dismissed = model2.dismiss(DismissReason::OutsideClick, 10.0);
    assert!(matches!(
        dismissed,
        Some(SongContextEvent::Dismissed {
            reason: DismissReason::OutsideClick,
            return_focus: false,
            ..
        })
    ));
    assert!(!model2.take_pending_return_focus());
    // Dismiss is idempotent.
    assert!(model2.dismiss(DismissReason::Escape, 15.0).is_none());

    // Initial snapshot with stale target generation fails closed.
    let stale_init = SongContextModel::new_at(
        open_snapshot(
            5,
            1,
            MenuPoint::new(10.0, 10.0),
            MenuViewport::new(800.0, 600.0),
            synthetic_target("kw", "syn-stale-init", 0, 4, SongTrackFlags::online()),
            false,
            SongContextCapabilities::all_enabled(),
        ),
        0.0,
    );
    assert!(!stale_init.is_open());
    assert_eq!(stale_init.enabled_count(), 0);

    // English disabled reasons are always populated for all non-enabled entries.
    let en_items = resolve_menu_items(
        Some(&synthetic_target(
            "wy",
            "syn-en",
            0,
            1,
            SongTrackFlags::radio(),
        )),
        false,
        &SongContextCapabilities::online_metadata_only(SongContextLocale::English),
        SongContextLocale::English,
    );
    for item in en_items {
        assert!(!item.enabled);
        assert!(
            item.disabled_reason
                .as_deref()
                .is_some_and(|s| !s.is_empty())
        );
    }
}
