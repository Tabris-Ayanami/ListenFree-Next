//! Standalone pure-logic unit tests for ListenFree's Source Manager dialog.
//!
//! Runs offline with `rustc --edition=2024 --test -D warnings` (zero GPUI deps).
//! All test sources, digests, and URLs are strictly synthetic.

use super::{
    layout::{
        CHECKBOX_COLOR_ANIM_MS, CHECKBOX_RADIUS, CHECKBOX_SIZE, CLOSE_BUTTON_SIZE,
        DIALOG_CARD_RADIUS, DIALOG_INITIAL_SCALE, DIALOG_MAX_HEIGHT, DIALOG_MAX_WIDTH,
        DIALOG_SCALE_ANIM_MS, IMPORT_BUTTON_HEIGHT, IMPORT_BUTTON_RADIUS, IMPORT_BUTTON_WIDTH,
        IMPORT_CONTROL_GAP, IMPORT_FIELD_RADIUS,
        LIST_INNER_MARGIN, LIST_ITEM_SPACING, LIST_SURFACE_HEIGHT, LIST_SURFACE_RADIUS,
        LIST_SURFACE_TOP, REMOVE_BUTTON_SIZE, ROW_COLOR_ANIM_MS, ROW_HEIGHT, ROW_RADIUS,
        ROW_STRIDE, SUMMARY_BUTTON_HEIGHT, SUMMARY_BUTTON_WIDTH, SUMMARY_CARD_HEIGHT,
        SUMMARY_CARD_RADIUS, TRASH_BODY_RECT, TRASH_HANDLE_RECT, TRASH_ICON_HEIGHT,
        TRASH_ICON_WIDTH, TRASH_LID_RECT, UI_BUTTON_COLOR_ANIM_MS, UI_BUTTON_HEIGHT,
        UI_BUTTON_PRESSED_SCALE, UI_BUTTON_RADIUS, UI_BUTTON_SCALE_ANIM_MS,
        SourceManagerPalette, compute_dialog_layout, compute_row_layout,
        compute_summary_card_layout, dialog_card_height, dialog_card_width, ease_out_cubic,
        effective_duration_ms,
    },
    model::{
        MAX_SOURCE_NAME_CHARS, MAX_SOURCE_STATUS_CHARS, MAX_SOURCE_VERSION_CHARS,
        MAX_URL_DRAFT_CHARS, SourceAuthAction, SourceAuthorizationState, SourceDigestId,
        SourceFocusTarget, SourceManagerCapabilities, SourceManagerEntry, SourceManagerEvent,
        SourceManagerGeneration, SourceManagerLocale, SourceManagerModel, SourceManagerMotionState,
        SourceManagerMotionStyle, SourceManagerSnapshot, SourceManagerTheme, step_focus,
        step_row_focus,
    },
};

const DIGEST_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const DIGEST_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const DIGEST_C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const DIGEST_D: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

fn id(hex: &str) -> SourceDigestId {
    SourceDigestId::parse(hex).expect("valid synthetic digest")
}

fn caps_all() -> SourceManagerCapabilities {
    SourceManagerCapabilities {
        select_source: true,
        toggle_update_prompt: true,
        remove_source: true,
        local_import: true,
        online_import: true,
        host_available: true,
        reconnect_host: true,
        review_authorization: true,
        revoke_authorization: true,
    }
}

fn synthetic_entry(
    hex: &str,
    name: &str,
    authorization: SourceAuthorizationState,
) -> SourceManagerEntry {
    SourceManagerEntry {
        id: id(hex),
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        status: "已导入".to_owned(),
        update_prompt: true,
        removable: true,
        selectable: authorization.is_approved(),
        authorization,
    }
}

fn base_snapshot() -> SourceManagerSnapshot {
    SourceManagerSnapshot {
        open: true,
        generation: SourceManagerGeneration(1),
        selection_generation: Some(1),
        entries: vec![
            synthetic_entry(
                DIGEST_A,
                "Synthetic Alpha",
                SourceAuthorizationState::Approved { origin_count: 1 },
            ),
            synthetic_entry(
                DIGEST_B,
                "Synthetic Beta",
                SourceAuthorizationState::Approved { origin_count: 2 },
            ),
        ],
        active_id: Some(id(DIGEST_A)),
        selection_invalid: false,
        busy: false,
        capabilities: caps_all(),
        status_message: String::new(),
        error_message: String::new(),
        locale: SourceManagerLocale::ZhCn,
        theme: SourceManagerTheme::Light,
        reduced_motion: false,
        motion_style: SourceManagerMotionStyle::Elegant,
        overlay_corner_radius: 0.0,
    }
}

#[test]
fn exact_dialog_geometry_at_desktop_sizes() {
    for (vw, vh) in [(2560.0_f32, 1600.0_f32), (1280.0, 800.0), (900.0, 600.0)] {
        let lay = compute_dialog_layout(vw, vh, true, false);
        assert_eq!(lay.card.width, DIALOG_MAX_WIDTH); // 660
        assert_eq!(lay.card.height, DIALOG_MAX_HEIGHT); // 450
        assert_eq!(lay.card.x, (vw - 660.0) * 0.5);
        assert_eq!(lay.card.y, (vh - 450.0) * 0.5);
        assert!(!lay.import_wrapped);
        assert!(!lay.requires_card_scroll);

        // Close button (`right: 20, top: 18, 34x34`)
        assert_eq!(lay.close_button.x, 660.0 - 20.0 - 34.0);
        assert_eq!(lay.close_button.y, 18.0);
        assert_eq!(lay.close_button.width, CLOSE_BUTTON_SIZE);
        assert_eq!(lay.close_button.height, CLOSE_BUTTON_SIZE);

        // Reconnect button sits left of close with 12px gap, vertically centered with close.
        let rec = lay.reconnect_button.expect("host_available = true");
        assert_eq!(rec.right(), lay.close_button.x - 12.0);
        assert_eq!(rec.y, 16.0); // 18 + (34 - 38) / 2
        assert_eq!(rec.height, UI_BUTTON_HEIGHT);
        assert_eq!(UI_BUTTON_RADIUS, 10.0);

        // List surface (`x: 24, y: 84, w: 612, h: 250, radius: 15`)
        assert_eq!(lay.list_surface.x, 24.0);
        assert_eq!(lay.list_surface.y, LIST_SURFACE_TOP);
        assert_eq!(lay.list_surface.width, 612.0);
        assert_eq!(lay.list_surface.height, LIST_SURFACE_HEIGHT);
        assert_eq!(lay.list_inner.x, 24.0 + LIST_INNER_MARGIN);
        assert_eq!(lay.row_width, 600.0);

        // Import row (`y: 334 + 39 = 373, h: 36`) in exact left-to-right order.
        assert_eq!(lay.import_label_x, 25.0);
        assert_eq!(lay.import_label_y, 352.0);
        assert_eq!(lay.url_field.x, 24.0);
        assert_eq!(lay.url_field.y, 373.0);
        assert_eq!(lay.url_field.width, 422.0);
        assert_eq!(lay.url_field.height, 36.0);
        assert_eq!(lay.online_import_button.x, lay.url_field.right() + IMPORT_CONTROL_GAP);
        assert_eq!(lay.online_import_button.width, IMPORT_BUTTON_WIDTH);
        assert_eq!(lay.online_import_button.height, IMPORT_BUTTON_HEIGHT);
        assert_eq!(
            lay.local_import_button.x,
            lay.online_import_button.right() + IMPORT_CONTROL_GAP
        );
        assert_eq!(lay.local_import_button.right(), 660.0 - 24.0);
        assert_eq!(lay.local_import_button.width, IMPORT_BUTTON_WIDTH);
        assert_eq!(lay.local_import_button.height, IMPORT_BUTTON_HEIGHT);
        assert_eq!(IMPORT_FIELD_RADIUS, 10.0);
        assert_eq!(IMPORT_BUTTON_RADIUS, 18.0);
        assert_eq!(DIALOG_CARD_RADIUS, 22.0);
        assert_eq!(LIST_SURFACE_RADIUS, 15.0);
        assert_eq!(ROW_RADIUS, 12.0);
        assert_eq!(ROW_STRIDE, ROW_HEIGHT + LIST_ITEM_SPACING);
    }

    // Header text widens when reconnect button is hidden.
    let with_rec = compute_dialog_layout(900.0, 600.0, true, false);
    let without_rec = compute_dialog_layout(900.0, 600.0, false, false);
    assert!(without_rec.reconnect_button.is_none());
    assert!(without_rec.header_text_width > with_rec.header_text_width);

    // Optional notice fits cleanly inside the 41px bottom margin below y=409.
    let with_notice = compute_dialog_layout(900.0, 600.0, false, true);
    let notice = with_notice.footer_notice.expect("notice rect");
    assert!(notice.y > with_notice.local_import_button.bottom());
    assert!(notice.bottom() <= with_notice.card.height);
}

#[test]
fn narrow_and_non_finite_viewport_geometry() {
    // Settings window minimum size (640x420): card = 560x360, single row import, list shrinks cleanly.
    let min_win = compute_dialog_layout(640.0, 420.0, true, true);
    assert_eq!(min_win.card.width, 560.0);
    assert_eq!(min_win.card.height, 360.0);
    assert!(!min_win.import_wrapped);
    assert_eq!(min_win.list_surface.height, 160.0); // 360 - 84 - 116
    assert!(!min_win.requires_card_scroll);
    assert_eq!(min_win.local_import_button.right(), 560.0 - 24.0);
    assert!(min_win.footer_notice.unwrap().bottom() <= 360.0);

    // Narrow 420x380: card = 340 (< 358) triggers wrapped import row with zero overlap.
    let narrow = compute_dialog_layout(420.0, 380.0, true, false);
    assert_eq!(narrow.card.width, 340.0);
    assert_eq!(narrow.card.height, 320.0);
    assert!(narrow.import_wrapped);
    assert!(narrow.online_import_button.y > narrow.url_field.bottom());
    assert!(narrow.online_import_button.right() < narrow.local_import_button.x);
    assert!(narrow.local_import_button.right() <= narrow.card.width);

    // Ultra-narrow 320x240 & 240x180: safe min clamps and card scroll enabled.
    let tiny = compute_dialog_layout(320.0, 240.0, false, false);
    assert_eq!(tiny.card.width, 240.0);
    assert_eq!(tiny.card.height, 180.0);
    assert!(tiny.requires_card_scroll);
    assert!(tiny.content_height > tiny.card.height);

    let microscopic = compute_dialog_layout(200.0, 140.0, false, false);
    assert_eq!(microscopic.card.width, 200.0);
    assert_eq!(microscopic.card.height, 140.0);

    // Non-finite inputs fall back to default max dimensions safely.
    assert_eq!(dialog_card_width(f32::NAN), DIALOG_MAX_WIDTH);
    assert_eq!(dialog_card_height(f32::INFINITY), DIALOG_MAX_HEIGHT);
}

#[test]
fn row_and_summary_card_geometry_and_trash_rects() {
    let row = compute_row_layout(600.0, false);
    assert_eq!(row.height, 74.0);
    assert_eq!(row.checkbox.x, 13.0);
    assert_eq!(row.checkbox.width, CHECKBOX_SIZE);
    assert_eq!(row.checkbox.height, CHECKBOX_SIZE);
    assert_eq!(row.checkbox.bottom(), 74.0 - 7.0);
    assert_eq!(CHECKBOX_RADIUS, 5.0);
    assert_eq!(row.checkbox_label_x, 13.0 + 20.0 + 7.0);
    assert_eq!(row.remove_button.size_check_w(), REMOVE_BUTTON_SIZE);
    assert_eq!(row.remove_button.right(), 600.0 - 12.0);
    assert_eq!(row.text_width, row.remove_button.x - 12.0 - 13.0);
    assert!(row.auth_button.is_none());

    let row_auth = compute_row_layout(600.0, true);
    let auth = row_auth.auth_button.expect("auth button present");
    assert!(auth.x > row_auth.checkbox_label_x);
    assert!(auth.right() < row_auth.remove_button.x);

    // Exact QML trash icon rect bounds inside 15x17 container.
    assert!(TRASH_BODY_RECT.right() <= TRASH_ICON_WIDTH);
    assert!(TRASH_BODY_RECT.bottom() <= TRASH_ICON_HEIGHT);
    assert!(TRASH_LID_RECT.right() <= TRASH_ICON_WIDTH);
    assert!(TRASH_HANDLE_RECT.right() <= TRASH_ICON_WIDTH);

    // Summary card geometry (`SettingsPage.qml:975-1031`).
    let sum = compute_summary_card_layout(640.0);
    assert_eq!(sum.card.height, SUMMARY_CARD_HEIGHT);
    assert_eq!(SUMMARY_CARD_RADIUS, 14.0);
    assert_eq!(sum.button.width, SUMMARY_BUTTON_WIDTH);
    assert_eq!(sum.button.height, SUMMARY_BUTTON_HEIGHT);
    assert_eq!(sum.button.right(), 640.0 - 16.0);
    assert_eq!(sum.text_x, 16.0);
    assert_eq!(sum.text_width, sum.button.x - 18.0 - 16.0);
}

trait SizeHelper {
    fn size_check_w(self) -> f32;
}
impl SizeHelper for super::layout::SourceManagerRect {
    fn size_check_w(self) -> f32 {
        self.width
    }
}

#[test]
fn palette_matches_pinned_qml_tokens() {
    let light = SourceManagerPalette::for_theme(false);
    assert_eq!(light.scrim_rgba, 0x0F_1B_24_65);
    assert_eq!(light.card_bg_rgba, 0xFF_FF_FF_F7);
    assert_eq!(light.card_opaque_rgba(), 0xFF_FF_FF_FF);
    assert_eq!(light.card_border_rgb, 0xD8_DD_E1);
    assert_eq!(light.primary_text_rgb, 0x25_27_2A);
    assert_eq!(light.secondary_text_rgb, 0x46_54_63);
    assert_eq!(light.accent_rgb, 0x58_63_6D);
    assert_eq!(light.row_selected_rgba, 0x00_00_00_22);
    assert_eq!(light.row_hover_rgba, 0x00_00_00_0B);
    assert_eq!(light.remove_hover_rgba, 0xFF_5F_57_24);
    assert_eq!(light.remove_glyph_rgb, 0xC7_44_52);

    let dark = SourceManagerPalette::for_theme(true);
    assert_eq!(dark.scrim_rgba, 0x08_0D_12_96);
    assert_eq!(dark.card_bg_rgba, 0x2B_35_3E_F5);
    assert_eq!(dark.card_opaque_rgba(), 0x2B_35_3E_FF);
    assert_eq!(dark.card_border_rgb, 0x63_71_7C);
    assert_eq!(dark.primary_text_rgb, 0xF2_F5_F7);
    assert_eq!(dark.secondary_text_rgb, 0xD0_D8_E2);
    assert_eq!(dark.accent_rgb, 0xB5_BD_C5);
    assert_eq!(dark.row_selected_rgba, 0xFF_FF_FF_30);
    assert_eq!(dark.row_hover_rgba, 0xFF_FF_FF_16);
    assert_eq!(dark.checkbox_unchecked_bg_rgb, 0x46_51_5A);
    assert_eq!(dark.remove_glyph_rgb, 0xFF_9A_96);
}

#[test]
fn empty_state_and_duplicate_digest_handling() {
    let mut snap = base_snapshot();
    snap.entries.clear();
    snap.active_id = Some(id(DIGEST_A));
    let model = SourceManagerModel::new(snap);

    assert!(model.snapshot().entries.is_empty());
    assert!(model.snapshot().active_id.is_none());
    assert!(!model.is_reconnect_enabled());
    assert_eq!(model.snapshot().summary_active_text(), "当前音源  ·  无");

    // Duplicate digests are deduplicated while keeping host order.
    let mut dup = base_snapshot();
    dup.entries.push(synthetic_entry(
        DIGEST_A,
        "Duplicate Ignored",
        SourceAuthorizationState::Approved { origin_count: 1 },
    ));
    let dup_model = SourceManagerModel::new(dup);
    assert_eq!(dup_model.snapshot().entries.len(), 2);
    assert_eq!(dup_model.snapshot().entries[0].name, "Synthetic Alpha");
    assert_eq!(dup_model.snapshot().entries[1].name, "Synthetic Beta");
}

#[test]
fn digest_id_validation_rejects_untrusted_identifiers() {
    assert!(SourceDigestId::parse(&DIGEST_A.to_ascii_uppercase()).is_some());
    assert_eq!(
        SourceDigestId::parse(&DIGEST_A.to_ascii_uppercase())
            .unwrap()
            .as_str(),
        DIGEST_A
    );
    assert!(SourceDigestId::parse("").is_none());
    assert!(SourceDigestId::parse("short").is_none());
    assert!(SourceDigestId::parse("https://example.com/source.js").is_none());
    assert!(SourceDigestId::parse("../source.js").is_none());
    assert!(SourceDigestId::parse(&format!("{}g", &DIGEST_A[..63])).is_none());
    assert!(SourceDigestId::parse(&format!("{DIGEST_A}a")).is_none());
}

#[test]
fn single_active_selection_emits_intent_only_and_enforces_approval() {
    let mut snap = base_snapshot();
    snap.entries.push(SourceManagerEntry {
        id: id(DIGEST_C),
        name: "Unapproved Even If Flagged".to_owned(),
        version: "1.0".to_owned(),
        status: "待授权".to_owned(),
        update_prompt: false,
        removable: true,
        selectable: true, // Defense-in-depth: UI must STILL block selection!
        authorization: SourceAuthorizationState::Unapproved,
    });
    snap.entries.push(SourceManagerEntry {
        id: id(DIGEST_D),
        name: "Needs Reapproval".to_owned(),
        version: "1.0".to_owned(),
        status: "旧授权".to_owned(),
        update_prompt: false,
        removable: true,
        selectable: true,
        authorization: SourceAuthorizationState::NeedsReapproval,
    });
    let mut model = SourceManagerModel::new(snap);
    let g = SourceManagerGeneration(1);

    // Already active source is a no-op (single-active radio semantics).
    assert!(model.is_entry_active(&id(DIGEST_A)));
    assert!(!model.is_row_selectable(0));
    assert_eq!(model.request_select(&id(DIGEST_A), g), None);

    // Approved non-active source emits SelectSource intent WITHOUT mutating active_id.
    assert!(model.is_row_selectable(1));
    assert_eq!(
        model.request_select(&id(DIGEST_B), g),
        Some(SourceManagerEvent::SelectSource {
            id: id(DIGEST_B),
            generation: g,
        })
    );
    assert!(model.is_entry_active(&id(DIGEST_A)));

    // Unapproved and NeedsReapproval entries are strictly disabled even when selectable=true.
    assert!(!model.is_row_selectable(2));
    assert!(!model.is_row_selectable(3));
    assert_eq!(model.request_select(&id(DIGEST_C), g), None);
    assert_eq!(model.request_select(&id(DIGEST_D), g), None);
    assert!(model.local_notice().is_some());

    // Invalid grant also blocks selection, while revoke remains available.
    let mut inv_snap = base_snapshot();
    inv_snap.entries[1].authorization = SourceAuthorizationState::InvalidGrant;
    inv_snap.entries[1].selectable = true;
    let mut inv_model = SourceManagerModel::new(inv_snap);
    assert!(!inv_model.is_row_selectable(1));
    assert_eq!(inv_model.request_select(&id(DIGEST_B), g), None);
    assert_eq!(inv_model.row_auth_action(1), Some(SourceAuthAction::Revoke));
    assert_eq!(
        inv_model.request_auth_action(&id(DIGEST_B), g),
        Some(SourceManagerEvent::RequestRevokeAuthorization {
            id: id(DIGEST_B),
            generation: g,
        })
    );

    // Review button for Unapproved entry.
    assert_eq!(model.row_auth_action(2), Some(SourceAuthAction::Review));
    assert_eq!(
        model.request_auth_action(&id(DIGEST_C), g),
        Some(SourceManagerEvent::RequestReviewAuthorization {
            id: id(DIGEST_C),
            generation: g,
        })
    );
}

#[test]
fn explicit_capabilities_fail_closed_and_selection_invalid_policy() {
    // Default capabilities deny every mutating/host action.
    let mut snap = base_snapshot();
    snap.capabilities = SourceManagerCapabilities::default();
    let mut model = SourceManagerModel::new(snap);
    let g = SourceManagerGeneration(1);

    assert!(!model.is_reconnect_visible());
    assert!(!model.is_reconnect_enabled());
    assert!(!model.is_row_selectable(1));
    assert!(!model.is_row_update_prompt_enabled(0));
    assert!(!model.is_row_remove_enabled(0));
    assert!(!model.is_url_input_enabled());
    assert!(!model.is_online_import_enabled());
    assert!(!model.is_local_import_enabled());
    assert_eq!(model.set_url_draft("https://example.com/a.js"), "");
    assert_eq!(model.request_online_import(g), None);
    assert_eq!(model.request_local_import(g), None);
    assert_eq!(model.request_remove(&id(DIGEST_A), g), None);
    assert_eq!(model.request_toggle_update_prompt(&id(DIGEST_A), g), None);
    assert_eq!(model.request_reconnect(g), None);
    assert_eq!(model.focus_ring(), vec![SourceFocusTarget::CloseButton]);

    // host_available=true with reconnect_host=false keeps button visible and honestly disabled.
    let mut rec_snap = base_snapshot();
    rec_snap.capabilities.host_available = true;
    rec_snap.capabilities.reconnect_host = false;
    let mut rec_model = SourceManagerModel::new(rec_snap);
    assert!(rec_model.is_reconnect_visible());
    assert!(!rec_model.is_reconnect_enabled());
    assert_eq!(rec_model.request_reconnect(g), None);
    assert!(rec_model.local_notice().is_some());

    // Corrupted selection record disables select & reconnect, retains remove/revoke/close.
    let mut bad_snap = base_snapshot();
    bad_snap.selection_invalid = true;
    let bad_model = SourceManagerModel::new(bad_snap);
    assert!(bad_model.snapshot().active_id.is_none());
    assert_eq!(bad_model.snapshot().summary_active_text(), "当前音源  ·  选择记录无效");
    assert!(!bad_model.is_row_selectable(0));
    assert!(!bad_model.is_row_selectable(1));
    assert!(!bad_model.is_reconnect_enabled());
    assert!(bad_model.is_row_remove_enabled(0));
    assert!(bad_model.is_row_auth_button_enabled(0));
    assert_eq!(
        bad_model.effective_footer_notice().map(|(_, err)| err),
        Some(true)
    );
    assert!(bad_model.request_close(g).is_some());
}

#[test]
fn stale_generations_are_rejected_for_snapshots_and_events() {
    let mut model = SourceManagerModel::new(base_snapshot());
    let mut next = base_snapshot();
    next.generation = SourceManagerGeneration(3);
    next.active_id = Some(id(DIGEST_B));
    let out = model.sync_snapshot(next);
    assert!(out.accepted && out.state_changed && !out.ignored_stale);

    // Older generation snapshot is ignored.
    let mut stale = base_snapshot();
    stale.generation = SourceManagerGeneration(2);
    stale.active_id = Some(id(DIGEST_A));
    let stale_out = model.sync_snapshot(stale);
    assert!(!stale_out.accepted && stale_out.ignored_stale && !stale_out.state_changed);
    assert!(model.is_entry_active(&id(DIGEST_B)));

    // Events with stale or future generation are rejected.
    let g_stale = SourceManagerGeneration(2);
    let g_future = SourceManagerGeneration(4);
    assert_eq!(model.request_select(&id(DIGEST_A), g_stale), None);
    assert_eq!(model.request_select(&id(DIGEST_A), g_future), None);
    assert_eq!(model.request_remove(&id(DIGEST_A), g_stale), None);
    assert_eq!(model.request_toggle_update_prompt(&id(DIGEST_A), g_stale), None);
    assert_eq!(model.request_local_import(g_stale), None);
    assert_eq!(model.request_reconnect(g_stale), None);
    assert_eq!(model.request_close(g_stale), None);

    // Exact generation succeeds.
    assert_eq!(
        model.request_reconnect(SourceManagerGeneration(3)),
        Some(SourceManagerEvent::RequestReconnect {
            expected_active: Some(id(DIGEST_B)),
            generation: SourceManagerGeneration(3),
        })
    );
}

#[test]
fn focus_order_close_choreography_and_backdrop_guard() {
    let mut model = SourceManagerModel::new(base_snapshot());
    assert!(model.take_pending_open_focus());
    assert!(!model.take_pending_open_focus());

    // Backdrop click never closes.
    assert_eq!(model.on_backdrop_click(), None);

    // Blank URL keeps online import disabled.
    assert!(!model.is_online_import_enabled());
    let ring = model.focus_ring();
    assert_eq!(
        ring,
        vec![
            SourceFocusTarget::ReconnectButton,
            SourceFocusTarget::CloseButton,
            // Row 0 is active -> not selectable
            SourceFocusTarget::RowUpdatePrompt(0),
            SourceFocusTarget::RowAuthButton(0),
            SourceFocusTarget::RowRemove(0),
            // Row 1 is approved & non-active -> selectable
            SourceFocusTarget::RowSelect(1),
            SourceFocusTarget::RowUpdatePrompt(1),
            SourceFocusTarget::RowAuthButton(1),
            SourceFocusTarget::RowRemove(1),
            SourceFocusTarget::UrlInput,
            SourceFocusTarget::LocalImportButton,
        ]
    );

    assert_eq!(
        step_focus(&ring, None, true),
        Some(SourceFocusTarget::ReconnectButton)
    );
    assert_eq!(
        step_focus(&ring, Some(SourceFocusTarget::ReconnectButton), false),
        Some(SourceFocusTarget::LocalImportButton)
    );
    assert_eq!(
        step_focus(&ring, Some(SourceFocusTarget::LocalImportButton), true),
        Some(SourceFocusTarget::ReconnectButton)
    );
    assert_eq!(step_row_focus(2, Some(0), true), Some(1));
    assert_eq!(step_row_focus(2, Some(1), true), Some(1));
    assert_eq!(step_row_focus(2, Some(1), false), Some(0));
    assert_eq!(step_row_focus(0, None, true), None);

    // Typing synthetic URL enables online import, submitting clears draft and redacts Debug.
    model.set_url_draft("  https://example.com/synthetic-source.js  ");
    assert!(model.is_online_import_enabled());
    let ev = model
        .request_online_import(SourceManagerGeneration(1))
        .expect("online import event");
    let dbg = format!("{ev:?}");
    assert!(!dbg.contains("synthetic-source.js"));
    assert!(dbg.contains("[redacted-url]"));
    assert_eq!(model.url_draft(), "");

    // Closing triggers return focus and clears transient URL draft.
    model.set_url_draft("https://example.com/draft.js");
    let mut closed = base_snapshot();
    closed.generation = SourceManagerGeneration(2);
    closed.open = false;
    let out = model.sync_snapshot(closed);
    assert!(out.closed_now);
    assert!(model.take_pending_return_focus());
    assert_eq!(model.url_draft(), "");
}

#[test]
fn sanitization_bounds_metadata_and_strips_control_and_bidi() {
    let mut snap = base_snapshot();
    snap.entries[0].name = format!("<b>Test\u{202e}\0Name</b>{}", "x".repeat(120));
    snap.entries[0].version = format!("1.0\n\r\t{}", "9".repeat(80));
    snap.entries[0].status = format!("ok\u{200f}{}", "s".repeat(150));
    snap.overlay_corner_radius = f32::NAN;

    let mut model = SourceManagerModel::new(snap);
    let e = &model.snapshot().entries[0];
    assert!(e.name.starts_with("<b>TestName</b>"));
    assert!(!e.name.contains('\u{202e}'));
    assert!(!e.name.contains('\0'));
    assert!(e.name.chars().count() <= MAX_SOURCE_NAME_CHARS);
    assert!(e.version.chars().count() <= MAX_SOURCE_VERSION_CHARS);
    assert!(!e.version.contains('\n'));
    assert!(e.status.chars().count() <= MAX_SOURCE_STATUS_CHARS);
    assert!(!e.status.contains('\u{200f}'));
    assert_eq!(model.snapshot().overlay_corner_radius, 0.0);

    let draft = model.set_url_draft(&format!("https://example.com/\n{}", "a".repeat(3000)));
    assert!(!draft.contains('\n'));
    assert!(draft.chars().count() <= MAX_URL_DRAFT_CHARS);
}

#[test]
fn motion_180ms_reversal_zero_idle_and_reduced_motion() {
    assert_eq!(DIALOG_SCALE_ANIM_MS, 180.0);
    assert_eq!(ROW_COLOR_ANIM_MS, 90.0);
    assert_eq!(CHECKBOX_COLOR_ANIM_MS, 100.0);
    assert_eq!(UI_BUTTON_COLOR_ANIM_MS, 110.0);
    assert_eq!(UI_BUTTON_SCALE_ANIM_MS, 100.0);
    assert_eq!(
        effective_duration_ms(180.0, false, SourceManagerMotionStyle::Bright),
        130.0
    );
    assert_eq!(
        effective_duration_ms(180.0, true, SourceManagerMotionStyle::Elegant),
        0.0
    );
    assert!((ease_out_cubic(0.5) - 0.875).abs() < 1e-5);

    let mut closed = base_snapshot();
    closed.open = false;
    let mut model = SourceManagerModel::new(closed);
    let mut motion = SourceManagerMotionState::new(model.snapshot());
    let settled_closed = motion.advance(0.0, &model, false);
    assert!(!settled_closed.animating);
    assert!(!settled_closed.dialog.visible);
    assert_eq!(settled_closed.dialog.scale, DIALOG_INITIAL_SCALE);

    // Open starts 180ms transition.
    let mut open = base_snapshot();
    open.generation = SourceManagerGeneration(2);
    model.sync_snapshot(open);
    let f0 = motion.advance(10.0, &model, false);
    assert!(f0.animating);
    let f_mid = motion.advance(100.0, &model, false); // t = 0.5 -> OutCubic = 0.875
    assert!(f_mid.animating);
    assert!(f_mid.dialog.scale > 0.99 && f_mid.dialog.scale < 1.0);

    // Reversing mid-flight continues smoothly from current value.
    let mut close_again = base_snapshot();
    close_again.generation = SourceManagerGeneration(3);
    close_again.open = false;
    model.sync_snapshot(close_again);
    let rev0 = motion.advance(100.0, &model, false);
    assert!((rev0.dialog.scale - f_mid.dialog.scale).abs() < 1e-5);
    assert!(rev0.animating);
    let rev_end = motion.advance(280.0, &model, false);
    assert!(!rev_end.animating);
    assert!(!rev_end.dialog.visible);
    assert_eq!(rev_end.dialog.scale, DIALOG_INITIAL_SCALE);

    // Pressed button scales to 0.97; reduced motion snaps immediately with animating = false.
    let mut reopened = base_snapshot();
    reopened.generation = SourceManagerGeneration(4);
    model.sync_snapshot(reopened);
    motion.set_reconnect_pointer(true, true);
    let snap_frame = motion.advance(300.0, &model, true);
    assert!(!snap_frame.animating);
    assert_eq!(snap_frame.dialog.scale, 1.0);
    assert_eq!(snap_frame.dialog.opacity, 1.0);
    assert_eq!(snap_frame.reconnect.scale, UI_BUTTON_PRESSED_SCALE);

    // Releasing press outside keeps hover semantics consistent; online hover requires non-empty URL.
    motion.release_reconnect_press();
    motion.set_online_hovered(true);
    motion.set_local_hovered(true);
    let released = motion.advance(310.0, &model, true);
    assert_eq!(released.reconnect.scale, 1.0);
    assert!(!released.online_hovered);
    assert!(released.local_hovered);

    // Unseeded row hover does not animate checkbox from transparent 0x00000000.
    let mut hover_snap = base_snapshot();
    hover_snap.generation = SourceManagerGeneration(5);
    hover_snap.entries.push(synthetic_entry(
        DIGEST_C,
        "Late Entry",
        SourceAuthorizationState::Approved { origin_count: 1 },
    ));
    model.sync_snapshot(hover_snap);
    motion.set_row_hovered(&id(DIGEST_C), true);
    let late_frame = motion.advance(320.0, &model, false);
    assert_eq!(
        late_frame.rows[2].checkbox_bg_rgba,
        SourceManagerPalette::for_theme(false).checkbox_bg_rgba(true)
    );
}

#[test]
fn standard_option1_sources_are_selectable_reconnectable_and_never_show_unapproved() {
    let mut snap = base_snapshot();
    snap.capabilities.review_authorization = false;
    snap.capabilities.revoke_authorization = false;
    snap.entries = vec![
        SourceManagerEntry {
            id: id(DIGEST_A),
            name: "Standard Alpha".to_owned(),
            version: "2.0.0".to_owned(),
            status: "已启用 · 已连接".to_owned(),
            update_prompt: true,
            removable: true,
            selectable: true,
            authorization: SourceAuthorizationState::Standard,
        },
        SourceManagerEntry {
            id: id(DIGEST_B),
            name: "Standard Beta".to_owned(),
            version: "1.5.0".to_owned(),
            status: "未启用".to_owned(),
            update_prompt: true,
            removable: true,
            selectable: true,
            authorization: SourceAuthorizationState::Standard,
        },
    ];
    snap.active_id = Some(id(DIGEST_A));
    let mut model = SourceManagerModel::new(snap);
    let g = SourceManagerGeneration(1);

    assert!(SourceAuthorizationState::Standard.is_approved());
    assert!(!SourceAuthorizationState::Standard.has_revocable_grant());
    assert_eq!(
        model.snapshot().entries[0].meta_line(SourceManagerLocale::ZhCn),
        "2.0.0  ·  已启用 · 已连接"
    );
    assert_eq!(
        model.snapshot().entries[1].meta_line(SourceManagerLocale::ZhCn),
        "1.5.0  ·  未启用"
    );
    assert!(!model.snapshot().entries[0].meta_line(SourceManagerLocale::ZhCn).contains("未授权"));
    assert!(!model.snapshot().entries[1].meta_line(SourceManagerLocale::ZhCn).contains("未授权"));
    assert!(model.is_row_selectable(1));
    assert!(model.is_reconnect_enabled());
    assert_eq!(model.row_auth_action(0), None);
    assert_eq!(model.row_auth_action(1), None);
    assert_eq!(
        model.request_select(&id(DIGEST_B), g),
        Some(SourceManagerEvent::SelectSource {
            id: id(DIGEST_B),
            generation: g,
        })
    );
    assert_eq!(
        model.request_reconnect(g),
        Some(SourceManagerEvent::RequestReconnect {
            expected_active: Some(id(DIGEST_A)),
            generation: g,
        })
    );
}
