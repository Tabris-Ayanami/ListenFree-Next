//! Standalone unit tests for ListenFree's original `SettingsTransferDialog.qml`
//! (`model` + `layout`).
//!
//! Compiled and executed under `rustc --edition=2024 --test -D warnings`.

use super::layout::{
    BUTTON_SPACING, BUTTON_TOP_SPACER, CHECKBOX_OPACITY_DISABLED, CHECKBOX_OPACITY_HOVERED,
    CHECKBOX_OPACITY_IDLE, CHECKBOX_RADIUS, CHECKBOX_SIZE, ColorTrack, DIALOG_CARD_INNER_PADDING,
    DIALOG_CARD_MIN_HEIGHT, DIALOG_CARD_PADDING, DIALOG_CARD_RADIUS, DIALOG_CARD_WIDTH,
    DIALOG_CONTENT_SPACING, DIALOG_CONTENT_WIDTH, DIALOG_INITIAL_SCALE, DIALOG_MIN_CARD_WIDTH,
    DIALOG_OPACITY_ANIM_MS, DIALOG_SCALE_ANIM_MS, DialogMotion, PREVIEW_HEIGHT_IMPORT,
    PREVIEW_HEIGHT_OTHER, ScalarTrack, TransferPalette, UI_BUTTON_HEIGHT, UI_BUTTON_MIN_WIDTH,
    UI_BUTTON_RADIUS, category_columns, category_flow_height, category_item_width,
    checkbox_opacity, compute_dialog_placement, dialog_card_width, dialog_content_width,
    ease_out_cubic, effective_duration_ms, estimate_dialog_card_height, hit_test_outside_card,
    lerp_rgba, preview_height,
};
use super::model::{
    TEXT_DEFAULT_MESSAGE_EN, TEXT_DEFAULT_MESSAGE_ZH, TEXT_EMPTY_SELECTION_ERROR_EN,
    TEXT_EMPTY_SELECTION_ERROR_ZH, TEXT_PRIMARY_APPLY_EN, TEXT_PRIMARY_APPLY_ZH,
    TEXT_PRIMARY_EXPORT_EN, TEXT_PRIMARY_EXPORT_ZH, TEXT_SECONDARY_CANCEL_EN,
    TEXT_SECONDARY_CANCEL_ZH, TEXT_TITLE_EXPORT_EN, TEXT_TITLE_EXPORT_ZH, TEXT_TITLE_IMPORT_EN,
    TEXT_TITLE_IMPORT_ZH, TEXT_TITLE_RESET_EN, TEXT_TITLE_RESET_ZH, TransferCategory,
    TransferDialogState, TransferIntent, TransferLocale, TransferMotionStyle, TransferOperation,
    TransferSnapshot, TransferTheme, next_focus_index, sanitize_categories,
    sanitize_plain_text_preview, sanitize_selected_ids, sanitize_single_line_text,
};

fn synthetic_categories() -> Vec<TransferCategory> {
    vec![
        TransferCategory::new("cat_alpha", "分类甲"),
        TransferCategory::new("cat_beta", "分类乙"),
        TransferCategory::new("cat_gamma", "分类丙"),
        TransferCategory::new("cat_delta", "分类丁"),
        TransferCategory::new("cat_epsilon", "分类戊"),
    ]
}

fn begin_snapshot(op: TransferOperation) -> TransferSnapshot {
    TransferSnapshot::for_begin(
        op,
        synthetic_categories(),
        "synthetic_key = value",
        true,
        TransferLocale::ZhCn,
        TransferTheme::Light,
        false,
        TransferMotionStyle::Elegant,
    )
}

#[test]
fn three_operations_copy_and_preview_visibility_match_qml() {
    let cases = [
        (
            TransferOperation::Export,
            "export",
            TEXT_TITLE_EXPORT_ZH,
            TEXT_TITLE_EXPORT_EN,
            TEXT_PRIMARY_EXPORT_ZH,
            TEXT_PRIMARY_EXPORT_EN,
            false,
            PREVIEW_HEIGHT_OTHER,
        ),
        (
            TransferOperation::Import,
            "import",
            TEXT_TITLE_IMPORT_ZH,
            TEXT_TITLE_IMPORT_EN,
            TEXT_PRIMARY_APPLY_ZH,
            TEXT_PRIMARY_APPLY_EN,
            true,
            PREVIEW_HEIGHT_IMPORT,
        ),
        (
            TransferOperation::Reset,
            "reset",
            TEXT_TITLE_RESET_ZH,
            TEXT_TITLE_RESET_EN,
            TEXT_PRIMARY_APPLY_ZH,
            TEXT_PRIMARY_APPLY_EN,
            false,
            PREVIEW_HEIGHT_OTHER,
        ),
    ];

    for (op, qml_str, t_zh, t_en, p_zh, p_en, shows_prev, prev_h) in cases {
        assert_eq!(op.as_qml_str(), qml_str);
        assert_eq!(op.title(TransferLocale::ZhCn), t_zh);
        assert_eq!(op.title(TransferLocale::EnUs), t_en);
        assert_eq!(op.primary_label(TransferLocale::ZhCn), p_zh);
        assert_eq!(op.primary_label(TransferLocale::EnUs), p_en);
        assert_eq!(op.shows_preview(), shows_prev);
        assert_eq!(preview_height(op.shows_preview()), prev_h);

        let mut snap = begin_snapshot(op);
        snap.locale = TransferLocale::ZhCn;
        let state = TransferDialogState::new(snap.clone());
        assert_eq!(state.secondary_label(), TEXT_SECONDARY_CANCEL_ZH);
        assert_eq!(state.active_message(), TEXT_DEFAULT_MESSAGE_ZH);
        assert_eq!(
            state.preview_text(),
            if shows_prev {
                "synthetic_key = value"
            } else {
                ""
            }
        );

        snap.locale = TransferLocale::EnUs;
        let en_state = TransferDialogState::new(snap);
        assert_eq!(en_state.secondary_label(), TEXT_SECONDARY_CANCEL_EN);
        assert_eq!(en_state.active_message(), TEXT_DEFAULT_MESSAGE_EN);
    }
}

#[test]
fn begin_selects_all_valid_categories_and_respects_host_availability() {
    let cats = vec![
        TransferCategory::new("first", "First"),
        TransferCategory::new("", "EmptyId"),
        TransferCategory::new("   ", "WhitespaceId"),
        TransferCategory::new("second", "Second"),
        TransferCategory::new("first", "DuplicateFirst"),
        TransferCategory::new("third", "Third"),
    ];
    let snap = TransferSnapshot::for_begin(
        TransferOperation::Export,
        cats.clone(),
        "",
        true,
        TransferLocale::EnUs,
        TransferTheme::Dark,
        false,
        TransferMotionStyle::Elegant,
    );
    assert!(snap.open);
    assert_eq!(
        snap.selected_ids,
        vec!["first".to_owned(), "second".to_owned(), "third".to_owned()]
    );
    assert_eq!(snap.categories.len(), 3);
    assert_eq!(snap.categories[0].name, "First");

    // When service is unavailable, begin() must leave the dialog closed.
    let unavailable = TransferSnapshot::for_begin(
        TransferOperation::Import,
        cats,
        "preview",
        false,
        TransferLocale::ZhCn,
        TransferTheme::Light,
        false,
        TransferMotionStyle::Elegant,
    );
    assert!(!unavailable.open);
    assert!(unavailable.selected_ids.is_empty());
}

#[test]
fn ordering_duplicates_unknown_and_removed_ids_are_sanitized_without_auto_select() {
    let cats = vec![
        TransferCategory::new("zeta", "Z"),
        TransferCategory::new("alpha", "A"),
        TransferCategory::new("zeta", "Z-dup"),
        TransferCategory::new("beta", "B"),
        TransferCategory::new("", "blank"),
    ];
    let sanitized = sanitize_categories(&cats);
    assert_eq!(
        sanitized,
        vec![
            TransferCategory::new("zeta", "Z"),
            TransferCategory::new("alpha", "A"),
            TransferCategory::new("beta", "B"),
        ]
    );

    // Host passes out-of-order, duplicate, and unknown IDs; never auto-adds "alpha".
    let selected = vec![
        "beta".to_owned(),
        "unknown".to_owned(),
        "zeta".to_owned(),
        "beta".to_owned(),
    ];
    assert_eq!(
        sanitize_selected_ids(&sanitized, &selected),
        vec!["zeta".to_owned(), "beta".to_owned()]
    );

    let mut snap = TransferSnapshot {
        open: true,
        operation: TransferOperation::Export,
        categories: cats,
        selected_ids: selected,
        host_available: true,
        ..TransferSnapshot::default()
    };
    let mut state = TransferDialogState::new(snap.clone());
    assert!(state.is_selected("zeta"));
    assert!(state.is_selected("beta"));
    assert!(!state.is_selected("alpha"));
    assert!(!state.is_selected("unknown"));
    assert!(state.request_toggle_category("unknown").is_none());
    assert_eq!(
        state.request_toggle_category("alpha"),
        Some(TransferIntent::ToggleCategory("alpha".to_owned()))
    );
    // Toggle must NOT mutate selection locally before host confirms.
    assert!(!state.is_selected("alpha"));

    // Host removes "zeta" and "beta"; removed IDs disappear immediately and submit fails cleanly.
    snap.categories = vec![TransferCategory::new("alpha", "A")];
    let fx = state.sync_snapshot(snap);
    assert!(fx.categories_changed);
    assert!(state.selected_ids().is_empty());
    let (intent, changed) = state.request_confirm();
    assert!(intent.is_none());
    assert!(changed);
    assert!(state.has_empty_selection_error());
    assert_eq!(state.active_message(), TEXT_EMPTY_SELECTION_ERROR_ZH);
}

#[test]
fn empty_selection_error_blocks_intent_and_clears_on_selection_or_host_update() {
    let mut snap = begin_snapshot(TransferOperation::Reset);
    snap.selected_ids.clear();
    let mut state = TransferDialogState::new(snap.clone());

    assert!(state.confirm_enabled());
    let (intent, changed) = state.request_confirm();
    assert!(intent.is_none());
    assert!(changed);
    assert!(state.is_showing_error());
    assert_eq!(state.active_message(), TEXT_EMPTY_SELECTION_ERROR_ZH);

    // Repeating confirm while empty does not emit an intent or flap state.
    let (intent2, changed2) = state.request_confirm();
    assert!(intent2.is_none());
    assert!(!changed2);

    // Host restores English locale while empty; error text follows locale.
    snap.locale = TransferLocale::EnUs;
    state.sync_snapshot(snap.clone());
    assert_eq!(state.active_message(), TEXT_EMPTY_SELECTION_ERROR_EN);

    // Selecting one valid category clears the empty-selection error.
    snap.selected_ids = vec!["cat_beta".to_owned()];
    state.sync_snapshot(snap.clone());
    assert!(!state.has_empty_selection_error());
    assert_eq!(state.active_message(), TEXT_DEFAULT_MESSAGE_EN);

    // Host error replaces default message; empty-selection click overrides until host changes error.
    snap.selected_ids.clear();
    snap.error = "host validation failed".to_owned();
    state.sync_snapshot(snap.clone());
    assert!(state.is_showing_error());
    assert_eq!(state.active_message(), "host validation failed");

    let (intent3, changed3) = state.request_confirm();
    assert!(intent3.is_none());
    assert!(changed3);
    assert_eq!(state.active_message(), TEXT_EMPTY_SELECTION_ERROR_EN);

    snap.error = "updated host error".to_owned();
    state.sync_snapshot(snap);
    assert!(!state.has_empty_selection_error());
    assert_eq!(state.active_message(), "updated host error");
}

#[test]
fn confirm_emits_expected_intent_for_each_operation_and_blocks_duplicates() {
    for (op, expected) in [
        (
            TransferOperation::Export,
            TransferIntent::RequestExport(vec!["cat_alpha".to_owned(), "cat_gamma".to_owned()]),
        ),
        (
            TransferOperation::Import,
            TransferIntent::RequestApplyImport(vec![
                "cat_alpha".to_owned(),
                "cat_gamma".to_owned(),
            ]),
        ),
        (
            TransferOperation::Reset,
            TransferIntent::RequestReset(vec!["cat_alpha".to_owned(), "cat_gamma".to_owned()]),
        ),
    ] {
        let mut snap = begin_snapshot(op);
        snap.selected_ids = vec!["cat_gamma".to_owned(), "cat_alpha".to_owned()];
        let mut state = TransferDialogState::new(snap.clone());

        let (first, changed) = state.request_confirm();
        assert_eq!(first, Some(expected));
        assert!(changed);
        assert!(state.is_submit_in_flight());
        assert!(!state.confirm_enabled());
        assert!(!state.checkboxes_enabled());
        // User can still cancel if host has not flipped busy yet.
        assert!(state.cancel_enabled());

        // Identical snapshot (e.g. parent re-render) must NOT drop the duplicate guard
        // or trigger redundant state_changed notifications.
        let fx_dup = state.sync_snapshot(snap.clone());
        assert!(!fx_dup.state_changed);
        assert!(state.is_submit_in_flight());
        assert_eq!(state.request_confirm(), (None, false));
        assert!(state.request_toggle_category("cat_alpha").is_none());

        // Equivalent raw snapshot with a duplicate category and out-of-order selected_ids
        // also produces state_changed == false.
        let mut equivalent = snap.clone();
        equivalent
            .categories
            .push(TransferCategory::new("cat_alpha", "dup"));
        equivalent.selected_ids.reverse();
        assert!(!state.sync_snapshot(equivalent).state_changed);
        assert!(state.is_submit_in_flight());

        // Busy blocks cancel as well.
        snap.busy = true;
        state.sync_snapshot(snap.clone());
        assert!(!state.cancel_enabled());
        assert!(!state.confirm_enabled());
        assert!(!state.checkboxes_enabled());
        assert_eq!(state.request_cancel(), None);

        // Busy finishing clears the duplicate guard so the user can retry after failure.
        snap.busy = false;
        state.sync_snapshot(snap.clone());
        assert!(!state.is_submit_in_flight());
        assert!(state.confirm_enabled());
        assert!(state.checkboxes_enabled());
        assert!(state.cancel_enabled());

        // Manual clear_submit_guard works when a host cancels without changing snapshot fields.
        let (again, _) = state.request_confirm();
        assert!(again.is_some());
        assert!(state.clear_submit_guard());
        assert!(!state.clear_submit_guard());
        assert!(state.confirm_enabled());
    }
}

#[test]
fn cancel_never_closes_locally_and_stays_available_when_host_unavailable() {
    let mut snap = begin_snapshot(TransferOperation::Export);
    snap.host_available = false;
    let mut state = TransferDialogState::new(snap.clone());

    assert!(state.is_open());
    assert!(!state.checkboxes_enabled());
    assert!(!state.confirm_enabled());
    assert!(state.cancel_enabled());
    assert_eq!(state.request_toggle_category("cat_alpha"), None);
    assert_eq!(state.request_confirm(), (None, false));
    assert_eq!(state.request_cancel(), Some(TransferIntent::Cancel));
    // Must stay open until host confirms via sync_snapshot.
    assert!(state.is_open());

    snap.open = false;
    let fx = state.sync_snapshot(snap);
    assert!(fx.closed_now);
    assert!(!state.is_open());
    assert!(!state.cancel_enabled());
    assert_eq!(state.request_cancel(), None);
}

#[test]
fn plain_text_preview_preserves_markup_literally_and_handles_long_content() {
    let raw = "<b>title</b>\r\n<script>alert(1)</script>\rline\x00with\x07ctrl\tkept\n";
    let clean = sanitize_plain_text_preview(raw);
    assert_eq!(
        clean,
        "<b>title</b>\n<script>alert(1)</script>\nlinewithctrl\tkept\n"
    );
    assert_eq!(sanitize_single_line_text("A\r\nB\tC\x00D"), "A B CD");

    // Long synthetic preview (200 lines) stays intact and resets scroll on change.
    let long_preview: String = (0..200)
        .map(|i| format!("synthetic.option.{i:03} = value_{i}\n"))
        .collect();
    let mut snap = begin_snapshot(TransferOperation::Import);
    snap.preview = long_preview.clone();
    let mut state = TransferDialogState::new(snap.clone());
    assert_eq!(state.preview_text(), long_preview);
    assert_eq!(state.preview_text().lines().count(), 200);

    // Switching to Export hides preview without mutating host buffer.
    snap.operation = TransferOperation::Export;
    let fx = state.sync_snapshot(snap.clone());
    assert!(fx.preview_reset);
    assert_eq!(state.preview_text(), "");

    // Switching back to Import restores plain-text preview.
    snap.operation = TransferOperation::Import;
    let fx2 = state.sync_snapshot(snap);
    assert!(fx2.preview_reset);
    assert_eq!(state.preview_text(), long_preview);
}

#[test]
fn focus_trap_wraps_forward_and_backward() {
    assert_eq!(next_focus_index(None, 0, false), None);
    assert_eq!(next_focus_index(Some(0), 0, true), None);
    assert_eq!(next_focus_index(None, 4, false), Some(0));
    assert_eq!(next_focus_index(None, 4, true), Some(3));
    assert_eq!(next_focus_index(Some(0), 4, false), Some(1));
    assert_eq!(next_focus_index(Some(3), 4, false), Some(0));
    assert_eq!(next_focus_index(Some(0), 4, true), Some(3));
    assert_eq!(next_focus_index(Some(2), 4, true), Some(1));
    assert_eq!(next_focus_index(Some(99), 4, true), Some(3));
}

#[test]
fn geometry_constants_flow_columns_and_narrow_viewport_placement() {
    // Exact pinned QML constants.
    assert_eq!(DIALOG_CARD_WIDTH, 460.0);
    assert_eq!(DIALOG_CARD_MIN_HEIGHT, 218.0);
    assert_eq!(DIALOG_CARD_PADDING, 24.0);
    assert_eq!(DIALOG_CARD_INNER_PADDING, 23.0);
    assert_eq!(DIALOG_CARD_RADIUS, 22.0);
    assert_eq!(DIALOG_CONTENT_WIDTH, 412.0);
    assert_eq!(DIALOG_CONTENT_SPACING, 12.0);
    assert_eq!(BUTTON_TOP_SPACER, 2.0);
    assert_eq!(BUTTON_SPACING, 10.0);
    assert_eq!(CHECKBOX_SIZE, 20.0);
    assert_eq!(CHECKBOX_RADIUS, 5.0);
    assert_eq!(UI_BUTTON_MIN_WIDTH, 76.0);
    assert_eq!(UI_BUTTON_HEIGHT, 38.0);
    assert_eq!(UI_BUTTON_RADIUS, 10.0);

    // 412px inner width holds exactly 3 columns of 128px with 8px spacing.
    assert_eq!(category_columns(412.0), 3);
    assert_eq!(category_item_width(412.0), 128.0);
    assert_eq!(category_flow_height(0, 412.0), 0.0);
    assert_eq!(category_flow_height(3, 412.0), 20.0);
    assert_eq!(category_flow_height(5, 412.0), 48.0); // 2 * 20 + 8
    assert_eq!(category_flow_height(9, 412.0), 76.0); // 3 * 20 + 16

    // Normal desktop viewports preserve exact 460px width and center without scroll.
    let export_h = estimate_dialog_card_height(9, 412.0, false, 2);
    let import_h = estimate_dialog_card_height(9, 412.0, true, 2);
    assert!(import_h > export_h + PREVIEW_HEIGHT_IMPORT - 1.0);
    assert!(export_h >= DIALOG_CARD_MIN_HEIGHT);

    let desktop = compute_dialog_placement(1280.0, 800.0, export_h);
    assert_eq!(desktop.card.width, 460.0);
    assert_eq!(desktop.card.x, (1280.0 - 460.0) * 0.5);
    assert!(!desktop.needs_scroll);
    assert!(hit_test_outside_card(10.0, 10.0, desktop));
    assert!(!hit_test_outside_card(
        desktop.card.x + 1.0,
        desktop.card.y + 1.0,
        desktop
    ));

    // Short 640x420 viewport keeps exact 460px width and enables Y scroll for Import.
    let short = compute_dialog_placement(640.0, 420.0, import_h);
    assert_eq!(short.card.width, 460.0);
    assert_eq!(short.max_scroll_x, 0.0);
    assert!(short.max_scroll_y > 0.0);
    assert!(short.needs_scroll);

    // Narrow 400px viewport wraps to 2 columns; 320px wraps to 1 column.
    let w400 = dialog_card_width(400.0);
    assert_eq!(w400, 384.0);
    assert_eq!(category_columns(dialog_content_width(w400)), 2);

    let w320 = dialog_card_width(320.0);
    assert_eq!(w320, 304.0);
    assert_eq!(category_columns(dialog_content_width(w320)), 1);

    // Ultra-narrow 200px clamps card to 240px and exposes X scroll.
    let tiny = compute_dialog_placement(200.0, 400.0, export_h);
    assert_eq!(tiny.card.width, DIALOG_MIN_CARD_WIDTH);
    assert_eq!(tiny.max_scroll_x, 40.0);
    assert!(tiny.needs_scroll);
    assert_eq!(category_item_width(100.0), 100.0);
    assert_eq!(category_item_width(10.0), CHECKBOX_SIZE);
}

#[test]
fn palette_matches_exact_light_and_dark_qml_tokens() {
    let light = TransferPalette::for_theme(false);
    assert_eq!(light.scrim_rgba, 0x13_19_1D_5C);
    assert_eq!(light.card_bg_rgba, 0xFF_FF_FF_F2);
    assert_eq!(light.card_edge_rgba, 0xFF_FF_FF_4F);
    assert_eq!(light.text_primary_rgb, 0x20_26_2B);
    assert_eq!(light.text_secondary_rgb, 0x68_74_7C);
    assert_eq!(light.accent_rgb, 0x58_63_6D);
    assert_eq!(light.checkbox_unchecked_bg_rgb, 0xF7_F7_F8);
    assert_eq!(light.checkbox_unchecked_border_rgb, 0xB7_BB_C0);
    assert_eq!(light.action_surface_rgba, 0x60_6A_74_18);
    assert_eq!(light.action_hover_rgba, 0x60_6A_74_29);
    assert_eq!(light.action_pressed_rgba, 0x60_6A_74_40);
    assert_eq!(light.action_border_rgba, 0x60_6A_74_16);
    assert_eq!(light.checkbox_bg_rgba(false), 0xF7_F7_F8_FF);
    assert_eq!(light.checkbox_bg_rgba(true), 0x58_63_6D_FF);
    assert_eq!(light.checkbox_border_rgb(false, false), 0xB7_BB_C0);
    assert_eq!(light.checkbox_border_rgb(false, true), 0x58_63_6D);
    assert_eq!(light.checkbox_border_rgb(true, false), 0x58_63_6D);

    let dark = TransferPalette::for_theme(true);
    assert_eq!(dark.scrim_rgba, 0x10_15_19_86);
    assert_eq!(dark.card_bg_rgba, 0x2D_37_40_F0);
    assert_eq!(dark.card_edge_rgba, 0xFF_FF_FF_2F);
    assert_eq!(dark.text_primary_rgb, 0xF3_F6_F8);
    assert_eq!(dark.text_secondary_rgb, 0xBD_C6_CD);
    assert_eq!(dark.accent_rgb, 0xB5_BD_C5);
    assert_eq!(dark.checkbox_unchecked_bg_rgb, 0x46_51_5A);
    assert_eq!(dark.action_surface_rgba, 0xFF_FF_FF_24);
    assert_eq!(dark.action_hover_rgba, 0xFF_FF_FF_38);
    assert_eq!(dark.action_pressed_rgba, 0xFF_FF_FF_50);
    assert_eq!(dark.action_border_rgba, 0xFF_FF_FF_24);
    assert_eq!(dark.checkbox_bg_rgba(false), 0x46_51_5A_FF);
    assert_eq!(dark.checkbox_bg_rgba(true), 0xB5_BD_C5_FF);

    assert_eq!(checkbox_opacity(false, true), CHECKBOX_OPACITY_DISABLED);
    assert_eq!(checkbox_opacity(true, false), CHECKBOX_OPACITY_IDLE);
    assert_eq!(checkbox_opacity(true, true), CHECKBOX_OPACITY_HOVERED);
    assert_eq!(dark.button_bg_rgba(false, false), dark.action_surface_rgba);
    assert_eq!(dark.button_bg_rgba(true, false), dark.action_hover_rgba);
    assert_eq!(dark.button_bg_rgba(true, true), dark.action_pressed_rgba);
}

#[test]
fn motion_durations_out_cubic_reversal_and_reduced_motion() {
    assert_eq!(
        effective_duration_ms(DIALOG_OPACITY_ANIM_MS, false, TransferMotionStyle::Elegant),
        160.0
    );
    assert_eq!(
        effective_duration_ms(DIALOG_SCALE_ANIM_MS, false, TransferMotionStyle::Elegant),
        210.0
    );
    assert_eq!(
        effective_duration_ms(DIALOG_OPACITY_ANIM_MS, false, TransferMotionStyle::Bright),
        115.0
    );
    assert_eq!(
        effective_duration_ms(DIALOG_SCALE_ANIM_MS, false, TransferMotionStyle::Bright),
        151.0
    );
    assert_eq!(
        effective_duration_ms(DIALOG_OPACITY_ANIM_MS, true, TransferMotionStyle::Elegant),
        0.0
    );
    assert_eq!(
        effective_duration_ms(DIALOG_SCALE_ANIM_MS, true, TransferMotionStyle::Bright),
        0.0
    );

    assert_eq!(ease_out_cubic(0.0), 0.0);
    assert!((ease_out_cubic(0.5) - 0.875).abs() < 1e-6);
    assert_eq!(ease_out_cubic(1.0), 1.0);
    assert_eq!(lerp_rgba(0x00_00_00_00, 0xFF_80_40_FF, 0.5), 0x80_40_20_80);

    // Open animation: opacity finishes at 160ms, scale finishes at 210ms.
    let mut motion = DialogMotion::new_closed();
    assert!(!motion.is_visible());
    motion.set_open(true, 0.0, false, TransferMotionStyle::Elegant);
    let mid = motion.advance(80.0, false, TransferMotionStyle::Elegant);
    assert!(mid.visible && mid.animating);
    assert!((mid.opacity - 0.875).abs() < 1e-4);
    assert!(mid.scale > DIALOG_INITIAL_SCALE && mid.scale < 1.0);

    let at_160 = motion.advance(160.0, false, TransferMotionStyle::Elegant);
    assert_eq!(at_160.opacity, 1.0);
    assert!(at_160.scale < 1.0);
    assert!(at_160.animating);

    // Reverse mid-flight before scale completes: continues seamlessly from current values.
    motion.set_open(false, 160.0, false, TransferMotionStyle::Elegant);
    let rev_start = motion.advance(160.0, false, TransferMotionStyle::Elegant);
    assert!((rev_start.opacity - 1.0).abs() < 1e-4);
    assert!((rev_start.scale - at_160.scale).abs() < 1e-4);

    let rev_end = motion.advance(370.0, false, TransferMotionStyle::Elegant);
    assert_eq!(rev_end.opacity, 0.0);
    assert_eq!(rev_end.scale, DIALOG_INITIAL_SCALE);
    assert!(!rev_end.visible && !rev_end.animating);

    // Reduced motion snaps immediately with zero extra frames.
    motion.set_open(true, 400.0, true, TransferMotionStyle::Elegant);
    let snapped_open = motion.advance(400.0, true, TransferMotionStyle::Elegant);
    assert_eq!(snapped_open.opacity, 1.0);
    assert_eq!(snapped_open.scale, 1.0);
    assert!(snapped_open.visible && !snapped_open.animating);

    motion.set_open(false, 401.0, true, TransferMotionStyle::Bright);
    let snapped_closed = motion.advance(401.0, true, TransferMotionStyle::Bright);
    assert_eq!(snapped_closed.opacity, 0.0);
    assert_eq!(snapped_closed.scale, DIALOG_INITIAL_SCALE);
    assert!(!snapped_closed.visible && !snapped_closed.animating);

    // Track smoke check for checkbox color and button scale transitions.
    let mut ct = ColorTrack::settled(0xF7_F7_F8_FF);
    ct.retarget(0x58_63_6D_FF, 0.0, 100.0);
    let (c_mid, c_anim) = ct.advance(50.0, 100.0);
    assert!(c_anim && c_mid != 0xF7_F7_F8_FF && c_mid != 0x58_63_6D_FF);
    let (c_end, c_done) = ct.advance(100.0, 100.0);
    assert_eq!(c_end, 0x58_63_6D_FF);
    assert!(!c_done);

    let mut st = ScalarTrack::settled(1.0);
    st.retarget(0.97, 0.0, 100.0);
    let (s_end, s_done) = st.advance(100.0, 100.0);
    assert_eq!(s_end, 0.97);
    assert!(!s_done);
}
