//! Standalone pure-logic unit tests for ListenFree's original
//! `LyricsMatchPopup.qml`.
//!
//! Runs offline with `rustc --edition=2024 --test -D warnings` (zero GPUI deps).
//! Every lyric line, candidate, and URL below is synthetic and meaningless.

use super::{
    layout::{
        CANDIDATE_HEIGHT, CANDIDATE_STRIDE, CANDIDATES_BOTTOM_RESERVE, CANDIDATES_SPACING,
        CANDIDATES_Y, CLOSE_BUTTON_DIAMETER, CLOSE_GLYPH_SIZE, CLOSE_HOVER_SCALE,
        CLOSE_PRESS_SCALE, COLUMN_GAP, FOOTER_COMPACT_BUTTON_HEIGHT, FOOTER_ERROR_GAP,
        FOOTER_ERROR_RIGHT_RESERVE, LyricMatchMotionState, LyricMatchPalette, POPUP_ENTER_MS,
        POPUP_EXIT_MS, POPUP_INITIAL_SCALE, POPUP_MAX_HEIGHT, POPUP_MAX_WIDTH, POPUP_PADDING,
        POPUP_RADIUS, POPUP_VIEWPORT_MARGIN, PREVIEW_DIVIDER_Y, PREVIEW_LIST_BOTTOM_INSET,
        PREVIEW_LIST_RIGHT_INSET, PREVIEW_LIST_X, PREVIEW_LIST_Y, PREVIEW_PANEL_BOTTOM_RESERVE,
        PREVIEW_PANEL_Y, SEARCH_BUTTON_WIDTH, SEARCH_ROW_SPACING, SEARCH_ROW_Y,
        SEARCH_WIDTH_RESERVE_BUSY, SEARCH_WIDTH_RESERVE_IDLE, SOURCE_TABS_HEIGHT, SOURCE_TABS_Y,
        STOP_BUTTON_WIDTH, UI_BUTTON_DISABLED_OPACITY, UI_BUTTON_HEIGHT, UI_BUTTON_MIN_WIDTH,
        UI_BUTTON_RADIUS, candidates_width, compute_layout, ease_out_cubic, ease_round_button,
        effective_duration_ms, estimate_ui_button_width, horizontal_wheel_scroll,
        popup_card_height, popup_card_width,
    },
    model::{
        LyricCandidate, LyricMatchCapabilities, LyricMatchEvent, LyricMatchGeneration,
        LyricMatchLocale, LyricMatchModel, LyricMatchMotionStyle, LyricMatchPreview,
        LyricMatchSeed, LyricMatchSnapshot, LyricMatchTheme, LyricPreviewGeneration,
        LyricPreviewLine, LyricSourceStatus, SourceFilter, format_lyric_time,
        is_safe_community_url, is_word_timing_badge, sanitize_query_input, sanitize_single_line,
    },
};

fn all_enabled() -> LyricMatchCapabilities {
    LyricMatchCapabilities {
        search: true,
        stop: true,
        preview: true,
        apply: true,
        open_community_original: true,
    }
}

fn sample_candidate(key: &str, source: &str, title: &str, score: u8) -> LyricCandidate {
    LyricCandidate {
        key: key.to_string(),
        lyric_source: source.to_string(),
        title: title.to_string(),
        artist: "Synthetic Artist".to_string(),
        album: "Synthetic Album".to_string(),
        duration: "3:21".to_string(),
        creator: "SynthCurator".to_string(),
        score,
        source_label: source.to_string(),
        features: vec!["逐字".to_string(), "译".to_string()],
        community_source_url: None,
    }
}

fn sample_lines(count: usize) -> Vec<LyricPreviewLine> {
    (0..count)
        .map(|i| LyricPreviewLine {
            time_ms: if i % 7 == 0 {
                None
            } else {
                Some((i as u64) * 2_000)
            },
            text: format!("Alpha line {i}"),
            translation: (i % 3 == 0).then(|| format!("Beta {i}")),
            romanization: (i % 5 == 0).then(|| format!("gamma {i}")),
        })
        .collect()
}

fn base_open_snapshot(generation: u64) -> LyricMatchSnapshot {
    LyricMatchSnapshot {
        open: true,
        generation: LyricMatchGeneration(generation),
        seed: LyricMatchSeed {
            title: "Demo Track".to_string(),
            artist: "Demo Singer".to_string(),
            query: String::new(),
            query_from_filename: false,
        },
        into_editor: false,
        busy: false,
        sources: vec![
            LyricSourceStatus {
                id: "wy".to_string(),
                label: "SourceA".to_string(),
                count: 1,
                done: true,
                state: "完成".to_string(),
                detail: "1 条".to_string(),
            },
            LyricSourceStatus {
                id: "amll".to_string(),
                label: "SourceB".to_string(),
                count: 0,
                done: false,
                state: "搜索中".to_string(),
                detail: String::new(),
            },
        ],
        candidates: vec![sample_candidate("wy:1", "wy", "First", 90)],
        preview: LyricMatchPreview::default(),
        error: None,
        capabilities: all_enabled(),
        theme: LyricMatchTheme::Dark,
        locale: LyricMatchLocale::ZhCn,
        motion_enabled: true,
        motion_style: LyricMatchMotionStyle::Elegant,
        overlay_corner_radius: 32.0,
    }
}

fn assert_approx(actual: f32, expected: f32, label: &str) {
    assert!(
        (actual - expected).abs() < 0.01,
        "{label}: actual={actual}, expected={expected}"
    );
}

// ---------------------------------------------------------------------------
// 1. Layout formula verification across required viewports
// ---------------------------------------------------------------------------

#[test]
fn layout_formulas_match_qml_across_640x420_900x600_1400x900() {
    let cases = [
        (640.0, 420.0, 592.0, 372.0, 544.0, 324.0, 212.0),
        (900.0, 600.0, 852.0, 552.0, 804.0, 504.0, 314.0),
        (1400.0, 900.0, 940.0, 680.0, 892.0, 632.0, 348.0),
    ];

    for (vw, vh, exp_w, exp_h, exp_cw, exp_ch, exp_cand_w) in cases {
        let idle = compute_layout(vw, vh, false, false, 0.0);
        assert_approx(idle.card.width, exp_w, "card.width");
        assert_approx(idle.card.height, exp_h, "card.height");
        assert_approx(idle.card.x, (vw - exp_w) * 0.5, "card.x centered");
        assert_approx(idle.card.y, (vh - exp_h) * 0.5, "card.y centered");
        assert_approx(idle.content_width, exp_cw, "content_width");
        assert_approx(idle.content_height, exp_ch, "content_height");
        assert_approx(idle.close_button.width, CLOSE_BUTTON_DIAMETER, "close.w");
        assert_approx(idle.close_button.height, CLOSE_BUTTON_DIAMETER, "close.h");
        assert_approx(idle.close_button.right(), exp_cw, "close.right");
        assert_approx(idle.close_button.y, 0.0, "close.y");
        assert_approx(CLOSE_GLYPH_SIZE, 15.6, "close glyph ratio");
        assert_approx(
            idle.query_width_reserve,
            SEARCH_WIDTH_RESERVE_IDLE,
            "idle reserve",
        );
        assert_approx(idle.search_input.y, SEARCH_ROW_Y, "search.y");
        assert_approx(
            idle.search_input.width,
            exp_cw - 96.0,
            "search input idle w",
        );
        assert_approx(
            idle.search_button.width,
            SEARCH_BUTTON_WIDTH,
            "search btn w",
        );
        assert_approx(
            idle.search_button.x,
            idle.search_input.right() + SEARCH_ROW_SPACING,
            "search btn x",
        );
        assert_approx(idle.search_button.right(), exp_cw, "search btn right");
        assert!(idle.stop_button.is_none());

        assert_approx(idle.source_tabs.y, SOURCE_TABS_Y, "tabs.y");
        assert_approx(idle.source_tabs.height, SOURCE_TABS_HEIGHT, "tabs.h");
        assert_approx(idle.source_tabs.width, exp_cw, "tabs.w");

        assert_approx(idle.candidates.y, CANDIDATES_Y, "candidates.y");
        assert_approx(
            idle.candidates.width,
            exp_cand_w,
            "candidates.w round(0.39)",
        );
        assert_approx(
            idle.candidates.height,
            exp_ch - CANDIDATES_BOTTOM_RESERVE,
            "candidates.h",
        );
        assert_approx(idle.candidates.x, 0.0, "candidates.x");
        assert_approx(
            idle.preview_panel.x,
            exp_cand_w + COLUMN_GAP,
            "preview_panel.x",
        );
        assert_approx(idle.preview_panel.y, PREVIEW_PANEL_Y, "preview_panel.y");
        assert_approx(
            idle.preview_panel.width,
            exp_cw - (exp_cand_w + COLUMN_GAP),
            "preview_panel.w",
        );
        assert_approx(
            idle.preview_panel.height,
            exp_ch - PREVIEW_PANEL_Y - PREVIEW_PANEL_BOTTOM_RESERVE,
            "preview_panel.h",
        );
        assert_approx(idle.preview_divider.y, PREVIEW_DIVIDER_Y, "divider.y");
        assert_approx(idle.preview_list.x, PREVIEW_LIST_X, "preview_list.x");
        assert_approx(idle.preview_list.y, PREVIEW_LIST_Y, "preview_list.y");
        // Asymmetric inset: `18` left + `10` right = `28`.
        assert_approx(
            idle.preview_list.width,
            idle.preview_panel.width - (PREVIEW_LIST_X + PREVIEW_LIST_RIGHT_INSET),
            "preview_list.w",
        );
        assert_approx(
            idle.preview_list.height,
            idle.preview_panel.height - PREVIEW_LIST_Y - PREVIEW_LIST_BOTTOM_INSET,
            "preview_list.h",
        );
        assert_approx(
            idle.preview_text_width,
            idle.preview_list.width - 45.0,
            "preview text width",
        );
        assert!(
            idle.preview_list.height > 0.0,
            "preview list stays positive"
        );
        assert!(
            idle.candidates.right() < idle.preview_panel.x,
            "columns never overlap"
        );
        assert!(idle.candidates.bottom() <= exp_ch - 56.0 + 0.01);
        assert!(idle.preview_panel.bottom() <= exp_ch - 56.0 + 0.01);
        assert!(idle.community_button.is_none());
        assert_approx(idle.error_rect.x, 0.0, "error.x without community btn");
        assert_approx(
            idle.error_rect.width,
            (exp_cw - FOOTER_ERROR_RIGHT_RESERVE).max(0.0),
            "error.w without community btn",
        );

        let comm_w = estimate_ui_button_width("查看社区原稿");
        let busy = compute_layout(vw, vh, true, true, comm_w);
        assert_approx(
            busy.query_width_reserve,
            SEARCH_WIDTH_RESERVE_BUSY,
            "busy reserve",
        );
        assert_approx(
            busy.search_input.width,
            exp_cw - 176.0,
            "search input busy w",
        );
        let stop = busy.stop_button.expect("stop visible when busy");
        assert_approx(stop.width, STOP_BUTTON_WIDTH, "stop.w");
        assert_approx(stop.right(), exp_cw, "stop aligned to right edge");
        assert_approx(
            stop.x,
            busy.search_button.right() + SEARCH_ROW_SPACING,
            "stop gap",
        );
        let comm = busy.community_button.expect("community button visible");
        assert_approx(comm.height, FOOTER_COMPACT_BUTTON_HEIGHT, "community.h");
        assert_approx(comm.x, 0.0, "community.x");
        assert_approx(
            busy.error_rect.x,
            comm.right() + FOOTER_ERROR_GAP,
            "error.x shifted",
        );
        assert_approx(
            busy.error_rect.width,
            (exp_cw - busy.error_rect.x - FOOTER_ERROR_RIGHT_RESERVE).max(0.0),
            "error.w shifted",
        );
    }

    assert_approx(
        CANDIDATE_STRIDE,
        CANDIDATE_HEIGHT + CANDIDATES_SPACING,
        "candidate stride",
    );
    assert_approx(POPUP_MAX_WIDTH, 940.0, "max width");
    assert_approx(POPUP_MAX_HEIGHT, 680.0, "max height");
    assert_approx(POPUP_VIEWPORT_MARGIN, 48.0, "margin");
    assert_approx(POPUP_PADDING, 24.0, "padding");
    assert_approx(POPUP_RADIUS, 24.0, "radius");
    assert_approx(UI_BUTTON_HEIGHT, 38.0, "button height");
    assert_approx(UI_BUTTON_MIN_WIDTH, 76.0, "button min width");
    assert_approx(UI_BUTTON_RADIUS, 10.0, "button radius");
    assert_approx(UI_BUTTON_DISABLED_OPACITY, 0.45, "disabled opacity");
}

#[test]
fn degenerate_viewports_never_panic_or_produce_negative_sizes() {
    for (vw, vh) in [
        (0.0, 0.0),
        (-100.0, -50.0),
        (40.0, 40.0),
        (200.0, 150.0),
        (f32::NAN, f32::INFINITY),
        (f32::NEG_INFINITY, f32::NAN),
    ] {
        let l = compute_layout(vw, vh, true, true, f32::NAN);
        assert!(l.card.width >= 0.0 && l.card.height >= 0.0);
        assert!(l.content_width >= 0.0 && l.content_height >= 0.0);
        assert!(l.search_input.width >= 0.0);
        assert!(l.candidates.width >= 0.0 && l.candidates.height >= 0.0);
        assert!(l.preview_panel.width >= 0.0 && l.preview_panel.height >= 0.0);
        assert!(l.preview_list.width >= 0.0 && l.preview_list.height >= 0.0);
        assert!(l.error_rect.width >= 0.0);
        assert!(candidates_width(vw).is_finite());
        assert!(popup_card_width(vw).is_finite());
        assert!(popup_card_height(vh).is_finite());
    }
}

#[test]
fn palette_matches_original_qml_and_app_theme() {
    let dark = LyricMatchPalette::for_theme(true);
    assert_eq!(dark.scrim_rgba, 0x0e152078);
    assert_eq!(dark.card_bg_rgb, 0x252d36);
    assert_eq!(dark.card_border_rgba, 0xffffff56);
    assert_eq!(dark.field_bg_rgb, 0x353e49);
    assert_eq!(dark.candidate_bg(false), 0x303945);
    assert_eq!(dark.candidate_bg(true), 0x3b444e);
    assert_eq!(dark.candidate_border(false), 0x485361);
    assert_eq!(dark.candidate_border(true), 0xb5bdc5);
    assert_eq!(dark.badge_bg(false), 0x485361);
    assert_eq!(dark.badge_bg(true), 0x675042);
    assert_eq!(dark.preview_bg_rgb, 0x202731);
    assert_eq!(dark.preview_border_rgb, 0x3f4b5a);
    assert_eq!(dark.button_bg_rgba(false, false), 0xffffff24);
    assert_eq!(dark.button_bg_rgba(true, false), 0xffffff38);
    assert_eq!(dark.button_bg_rgba(true, true), 0xffffff50);
    assert_eq!(dark.close_bg_rgba(false, false), 0x00000000);

    let light = LyricMatchPalette::for_theme(false);
    assert_eq!(light.card_bg_rgb, 0xf7f8fb);
    assert_eq!(light.card_border_rgba, 0xffffff8f);
    assert_eq!(light.field_bg_rgb, 0xe9edf3);
    assert_eq!(light.candidate_bg(false), 0xffffff);
    assert_eq!(light.candidate_bg(true), 0xe5e9ee);
    assert_eq!(light.candidate_border(false), 0xdce2ea);
    assert_eq!(light.candidate_border(true), 0x58636d);
    assert_eq!(light.badge_bg(false), 0xeaf0f6);
    assert_eq!(light.badge_bg(true), 0xfff0dc);
    assert_eq!(light.preview_bg_rgb, 0xffffff);
    assert_eq!(light.preview_border_rgb, 0xe0e5ec);
}

#[test]
fn motion_state_supports_reduced_motion_and_smooth_reversal() {
    assert_eq!(effective_duration_ms(POPUP_ENTER_MS, false, 1.0), 0);
    assert_eq!(
        effective_duration_ms(POPUP_ENTER_MS, true, LyricMatchMotionStyle::Bright.scale()),
        130
    );
    assert_eq!(
        effective_duration_ms(POPUP_EXIT_MS, true, LyricMatchMotionStyle::Elegant.scale()),
        160
    );

    let mut motion = LyricMatchMotionState::new(false);
    let f0 = motion.advance(0, true, true, 1.0, false);
    assert!(f0.visible && f0.animating);
    assert_approx(f0.opacity, 0.0, "start opacity");
    assert_approx(f0.scale, POPUP_INITIAL_SCALE, "start scale");

    let f_mid = motion.advance(90, true, true, 1.0, false);
    assert!(f_mid.animating && f_mid.opacity > 0.5 && f_mid.opacity < 1.0);
    let saved_opacity = f_mid.opacity;

    // Reverse mid-flight: continues from current opacity instead of jumping.
    let f_rev = motion.advance(90, false, true, 1.0, false);
    assert!(f_rev.visible && f_rev.animating);
    assert_approx(f_rev.opacity, saved_opacity, "reversal keeps opacity");

    let f_done = motion.advance(500, false, true, 1.0, false);
    assert!(!f_done.visible && !f_done.animating && f_done.just_settled_closed);
    let f_idle = motion.advance(1000, false, true, 1.0, false);
    assert!(!f_idle.animating && !f_idle.just_settled_closed);

    // Reduced motion settles immediately without animation frames.
    let f_rm = motion.advance(1100, true, true, 1.0, true);
    assert!(f_rm.visible && !f_rm.animating && (f_rm.opacity - 1.0).abs() < 0.001);

    motion.set_close_pointer(true, false);
    assert_approx(
        motion.advance(1100, true, true, 1.0, true).close_scale,
        CLOSE_HOVER_SCALE,
        "hover scale",
    );
    motion.set_close_pointer(true, true);
    assert_approx(
        motion.advance(1100, true, true, 1.0, true).close_scale,
        CLOSE_PRESS_SCALE,
        "press scale",
    );
    motion.release_close_press();
    assert_approx(
        motion.advance(1100, true, true, 1.0, true).close_scale,
        CLOSE_HOVER_SCALE,
        "release scale",
    );

    let mut prev = 0.0;
    for step in 0..=20 {
        let t = step as f32 / 20.0;
        let y = ease_round_button(t);
        assert!(y >= prev - 1e-5, "bezier monotonic");
        prev = y;
        let c = ease_out_cubic(t);
        assert!((0.0..=1.0).contains(&c));
    }

    assert!(horizontal_wheel_scroll(0.0, 0.0, 0.0, -1.0) > 0.0);
    assert!(horizontal_wheel_scroll(12.0, 0.0, -50.0, 0.0) < 0.0);
}

// ---------------------------------------------------------------------------
// 2. Fail-closed capabilities & typed events
// ---------------------------------------------------------------------------

#[test]
fn default_capabilities_are_fail_closed() {
    let mut snap = base_open_snapshot(1);
    snap.capabilities = LyricMatchCapabilities::default();
    snap.candidates[0].community_source_url = Some("https://example.invalid/ttml".to_string());
    snap.busy = true;
    snap.preview = LyricMatchPreview {
        generation: LyricPreviewGeneration(1),
        candidate_key: Some("wy:1".to_string()),
        has_applicable_lyrics: true,
        lines: sample_lines(3),
    };

    let mut model = LyricMatchModel::new(snap);
    assert!(!model.can_search());
    assert!(!model.can_stop());
    assert!(!model.can_preview());
    assert!(!model.can_apply());
    assert!(!model.can_open_community_original());
    assert!(model.submit_search(LyricMatchGeneration(1)).is_none());
    assert!(model.request_stop(LyricMatchGeneration(1)).is_none());
    assert!(
        model
            .select_candidate("wy:1", LyricMatchGeneration(1))
            .is_none()
    );
    assert!(
        model
            .request_apply(LyricMatchGeneration(1), LyricPreviewGeneration(1), "wy:1")
            .is_none()
    );
    assert!(
        model
            .request_open_community_original(LyricMatchGeneration(1), "wy:1")
            .is_none()
    );
    // Dismiss stays allowed so a user can always close a modal popup.
    assert_eq!(
        model.request_dismiss(LyricMatchGeneration(1)),
        Some(LyricMatchEvent::Dismiss {
            generation: LyricMatchGeneration(1)
        })
    );
}

// ---------------------------------------------------------------------------
// 3. Selection stability, filtering, stop behavior & stale callbacks
// ---------------------------------------------------------------------------

#[test]
fn preview_selection_survives_ranking_reorder_and_source_filtering() {
    let mut model = LyricMatchModel::new(base_open_snapshot(1));
    assert_eq!(model.query_draft(), "Demo Track Demo Singer");
    assert!(!model.can_apply());

    // Select candidate `wy:1`.
    let ev = model.select_candidate("wy:1", LyricMatchGeneration(1));
    assert_eq!(
        ev,
        Some(LyricMatchEvent::Preview {
            candidate_key: "wy:1".to_string(),
            generation: LyricMatchGeneration(1),
        })
    );
    assert!(!model.can_apply(), "apply disabled until preview arrives");

    // Host commits matching preview.
    let mut snap = base_open_snapshot(1);
    snap.busy = true;
    snap.preview = LyricMatchPreview {
        generation: LyricPreviewGeneration(2),
        candidate_key: Some("wy:1".to_string()),
        has_applicable_lyrics: true,
        lines: sample_lines(5),
    };
    let fx = model.sync_snapshot(snap.clone());
    assert!(fx.accepted && fx.preview_changed && fx.reset_preview_scroll);
    assert!(model.can_apply());
    assert_eq!(model.preview_lines().len(), 5);

    // Higher-ranked candidate arrives from another source and shifts `wy:1` to index 1.
    snap.candidates = vec![
        sample_candidate("amll:2", "amll", "Higher match", 99),
        sample_candidate("wy:1", "wy", "First", 90),
    ];
    let fx2 = model.sync_snapshot(snap.clone());
    assert!(fx2.candidates_changed);
    assert!(
        !fx2.reset_preview_scroll,
        "preview scroll preserved on candidate reorder"
    );
    assert_eq!(model.selected_index(), Some(1));
    assert_eq!(model.selected_candidate().unwrap().title, "First");
    assert!(model.can_apply());

    // Filter to `amll` — selection & verified preview stay attached to `wy:1` (matches QML).
    assert!(model.set_source_filter(SourceFilter::Source("amll".to_string())));
    assert_eq!(model.visible_candidates().len(), 1);
    assert_eq!(model.visible_candidates()[0].key, "amll:2");
    assert_eq!(model.selected_candidate().unwrap().key, "wy:1");
    assert!(model.can_apply());

    // Stop while busy preserves selection and verified preview.
    assert_eq!(
        model.request_stop(LyricMatchGeneration(1)),
        Some(LyricMatchEvent::Stop {
            generation: LyricMatchGeneration(1)
        })
    );
    snap.busy = false;
    let fx3 = model.sync_snapshot(snap);
    assert!(!fx3.reset_preview_scroll);
    assert_eq!(model.preview_lines().len(), 5);
    assert!(model.can_apply());

    // Source tabs synthesize `All` first and format counts / `···`.
    let tabs = model.source_tabs();
    assert_eq!(tabs[0].id, "all");
    assert_eq!(tabs[0].tab_text(), "全部 2");
    assert_eq!(tabs[0].tooltip_text(), None);
    assert_eq!(tabs[1].tab_text(), "SourceA 1");
    assert_eq!(tabs[1].tooltip_text().as_deref(), Some("完成 · 1 条"));
    assert_eq!(tabs[2].tab_text(), "SourceB ···");
    assert_eq!(tabs[2].tooltip_text().as_deref(), Some("搜索中"));
}

#[test]
fn stale_snapshots_stale_previews_and_mismatched_keys_are_blocked() {
    let mut snap = base_open_snapshot(5);
    snap.candidates
        .push(sample_candidate("kw:2", "kw", "Second", 85));
    let mut model = LyricMatchModel::new(snap.clone());

    // Stale host generation rejected outright.
    let stale_host = base_open_snapshot(4);
    assert!(!model.sync_snapshot(stale_host).accepted);
    assert_eq!(model.generation(), LyricMatchGeneration(5));

    // Select `wy:1` and commit preview gen 3.
    model.select_candidate("wy:1", LyricMatchGeneration(5));
    snap.preview = LyricMatchPreview {
        generation: LyricPreviewGeneration(3),
        candidate_key: Some("wy:1".to_string()),
        has_applicable_lyrics: true,
        lines: sample_lines(4),
    };
    model.sync_snapshot(snap.clone());
    assert!(model.can_apply());

    // Stale preview gen 2 must NOT overwrite preview gen 3.
    let mut older_preview = snap.clone();
    older_preview.preview = LyricMatchPreview {
        generation: LyricPreviewGeneration(2),
        candidate_key: Some("wy:1".to_string()),
        has_applicable_lyrics: false,
        lines: sample_lines(1),
    };
    let fx_old = model.sync_snapshot(older_preview);
    assert!(fx_old.stale_preview_ignored);
    assert_eq!(model.preview_lines().len(), 4);
    assert!(model.can_apply());

    // User switches to `kw:2`: old `wy:1` preview is immediately hidden & apply disabled.
    model.select_candidate("kw:2", LyricMatchGeneration(5));
    assert!(!model.can_apply());
    assert!(model.preview_lines().is_empty());

    // Out-of-order reply for `wy:1` arrives with higher preview gen 4: still mismatched!
    let mut wrong_key = snap.clone();
    wrong_key.preview = LyricMatchPreview {
        generation: LyricPreviewGeneration(4),
        candidate_key: Some("wy:1".to_string()),
        has_applicable_lyrics: true,
        lines: sample_lines(6),
    };
    model.sync_snapshot(wrong_key);
    assert!(!model.can_apply());
    assert!(model.preview_lines().is_empty());

    // Even direct Apply with mismatched key or generation fails.
    assert!(
        model
            .request_apply(LyricMatchGeneration(5), LyricPreviewGeneration(4), "wy:1")
            .is_none()
    );
    assert!(
        model
            .request_apply(LyricMatchGeneration(5), LyricPreviewGeneration(3), "kw:2")
            .is_none()
    );

    // Search in the same host generation invalidates pre-search previews until gen bumps.
    model.set_query_draft("New Keyword");
    assert_eq!(
        model.submit_search(LyricMatchGeneration(5)),
        Some(LyricMatchEvent::Search {
            query: "New Keyword".to_string(),
            generation: LyricMatchGeneration(5),
        })
    );
    assert!(model.selected_key().is_none());
    assert!(!model.can_apply());
    model.select_candidate("wy:1", LyricMatchGeneration(5));
    assert!(
        !model.can_apply(),
        "pre-search preview gen 4 rejected after Search"
    );

    // Host responds with fresh preview gen 5 for `wy:1` and `into_editor = true`.
    let mut fresh = snap.clone();
    fresh.into_editor = true;
    fresh.preview = LyricMatchPreview {
        generation: LyricPreviewGeneration(5),
        candidate_key: Some("wy:1".to_string()),
        has_applicable_lyrics: true,
        lines: sample_lines(2),
    };
    model.sync_snapshot(fresh);
    assert!(model.can_apply());
    assert_eq!(
        model.request_apply(LyricMatchGeneration(5), LyricPreviewGeneration(5), "wy:1"),
        Some(LyricMatchEvent::Accept {
            key: "wy:1".to_string(),
            preview_generation: LyricPreviewGeneration(5),
            generation: LyricMatchGeneration(5),
            into_editor: true,
        })
    );
    // Double-click Accept suppressed until snapshot changes.
    assert!(
        model
            .request_apply(LyricMatchGeneration(5), LyricPreviewGeneration(5), "wy:1")
            .is_none()
    );

    // Track switch (host generation bump 5 -> 6) resets selection, filter, query & preview.
    let mut next_song = base_open_snapshot(6);
    next_song.seed = LyricMatchSeed {
        title: "Next Song".to_string(),
        artist: "Another".to_string(),
        query: String::new(),
        query_from_filename: false,
    };
    let fx_switch = model.sync_snapshot(next_song);
    assert!(
        fx_switch.generation_changed
            && fx_switch.reset_candidate_scroll
            && fx_switch.reset_preview_scroll
    );
    assert_eq!(model.query_draft(), "Next Song Another");
    assert_eq!(*model.source_filter(), SourceFilter::All);
    assert!(model.selected_key().is_none());
    assert!(!model.can_apply());
}

#[test]
fn empty_preview_or_removed_candidate_disables_apply() {
    let mut snap = base_open_snapshot(1);
    snap.preview = LyricMatchPreview {
        generation: LyricPreviewGeneration(1),
        candidate_key: Some("wy:1".to_string()),
        has_applicable_lyrics: false,
        lines: Vec::new(),
    };
    let mut model = LyricMatchModel::new(snap.clone());
    model.select_candidate("wy:1", LyricMatchGeneration(1));
    assert!(!model.can_apply());
    assert!(model.preview_lines().is_empty());

    // Non-empty lines without applicable raw lyrics payload still disable Apply.
    snap.preview.lines = sample_lines(3);
    model.sync_snapshot(snap.clone());
    assert!(!model.can_apply());

    // Enabling applicable flag allows Apply, then removing the candidate disables it.
    snap.preview.has_applicable_lyrics = true;
    model.sync_snapshot(snap.clone());
    assert!(model.can_apply());

    snap.candidates.clear();
    model.sync_snapshot(snap);
    assert!(!model.can_apply());
    assert!(model.selected_candidate().is_none());
    assert!(model.preview_lines().is_empty());
}

#[test]
fn community_url_safety_and_capability_gating() {
    assert!(is_safe_community_url("https://example.invalid/song/123"));
    assert!(is_safe_community_url("http://example.invalid:8080/a?b=1"));
    assert!(is_safe_community_url("https://[::1]:8443/doc"));
    assert!(!is_safe_community_url(""));
    assert!(!is_safe_community_url("javascript:alert(1)"));
    assert!(!is_safe_community_url("file:///etc/passwd"));
    assert!(!is_safe_community_url("data:text/plain,abc"));
    assert!(!is_safe_community_url("https://user:pass@example.invalid/"));
    assert!(!is_safe_community_url(
        "https://evil.invalid\\@good.invalid/"
    ));
    assert!(!is_safe_community_url("https://example.invalid/with space"));
    assert!(!is_safe_community_url("https://example.invalid/\n"));
    assert!(!is_safe_community_url("https://:80/empty-host"));
    assert!(!is_safe_community_url("https://example.invalid:abc/"));

    let mut snap = base_open_snapshot(2);
    snap.candidates[0].community_source_url = Some("javascript:alert(1)".to_string());
    let mut c_nl = sample_candidate("kw:7", "kw", "NewlineUrl", 80);
    c_nl.community_source_url = Some("https://example.invalid/doc\n".to_string());
    snap.candidates.push(c_nl);
    let mut c2 = sample_candidate("amll:9", "amll", "Community", 95);
    c2.community_source_url = Some("https://example.invalid/community/9".to_string());
    snap.candidates.push(c2);
    snap.capabilities.open_community_original = false;

    let mut model = LyricMatchModel::new(snap.clone());
    model.select_candidate("wy:1", LyricMatchGeneration(2));
    assert!(
        !model.community_original_visible(),
        "unsafe URL sanitized out"
    );
    model.select_candidate("kw:7", LyricMatchGeneration(2));
    assert!(
        !model.community_original_visible(),
        "trailing newline URL dropped before trim"
    );

    model.select_candidate("amll:9", LyricMatchGeneration(2));
    assert!(model.community_original_visible());
    assert!(!model.can_open_community_original(), "capability disabled");
    assert!(
        model
            .request_open_community_original(LyricMatchGeneration(2), "amll:9")
            .is_none()
    );

    snap.capabilities.open_community_original = true;
    model.sync_snapshot(snap);
    assert!(model.can_open_community_original());
    assert_eq!(
        model.request_open_community_original(LyricMatchGeneration(2), "amll:9"),
        Some(LyricMatchEvent::OpenCommunityOriginal {
            key: "amll:9".to_string(),
            generation: LyricMatchGeneration(2),
        })
    );
}

#[test]
fn close_captures_inert_exit_visual_and_releases_active_state() {
    let mut snap = base_open_snapshot(1);
    snap.preview = LyricMatchPreview {
        generation: LyricPreviewGeneration(2),
        candidate_key: Some("wy:1".to_string()),
        has_applicable_lyrics: true,
        lines: sample_lines(1200),
    };
    let mut model = LyricMatchModel::new(snap.clone());
    model.select_candidate("wy:1", LyricMatchGeneration(1));
    assert_eq!(model.preview_lines().len(), 1200);

    // Host closes popup.
    snap.open = false;
    let fx = model.sync_snapshot(snap.clone());
    assert!(fx.closed && fx.reset_candidate_scroll && fx.reset_preview_scroll);
    assert_eq!(fx.query_sync.as_deref(), Some(""));
    assert!(model.selected_key().is_none());
    assert_eq!(*model.source_filter(), SourceFilter::All);
    assert!(model.query_draft().is_empty());
    assert!(model.preview_lines().is_empty());
    assert!(!model.can_apply());
    assert_eq!(model.exit_visual().unwrap().preview_lines.len(), 1200);

    // Release after fade-out drops retained lines cleanly.
    model.release_exit_visual();
    assert!(model.exit_visual().is_none());

    // Quick reopen clears any retained exit visual immediately.
    let mut reopen = base_open_snapshot(2);
    reopen.seed.query = "Filename Only".to_string();
    let fx_reopen = model.sync_snapshot(reopen);
    assert!(fx_reopen.opened);
    assert_eq!(fx_reopen.query_sync.as_deref(), Some("Filename Only"));
    assert!(model.exit_visual().is_none());
}

#[test]
fn formatting_sanitization_keyboard_nav_and_copy_match_spec() {
    assert_eq!(format_lyric_time(None), "");
    assert_eq!(format_lyric_time(Some(0)), "0:00");
    assert_eq!(format_lyric_time(Some(5_999)), "0:05");
    assert_eq!(format_lyric_time(Some(65_000)), "1:05");
    assert_eq!(format_lyric_time(Some(600_000)), "10:00");

    let blank = LyricPreviewLine::default();
    assert_eq!(blank.formatted_time(), "");
    assert_eq!(blank.display_text(), "♪");

    assert!(is_word_timing_badge("逐字"));
    assert!(is_word_timing_badge("Word timing"));
    assert!(!is_word_timing_badge("译"));

    // Preserve live spaces while typing; strip control chars and turn newlines into spaces.
    assert_eq!(sanitize_query_input("hello world ", 64), "hello world ");
    assert_eq!(sanitize_query_input("a\nb\x07c", 64), "a bc");
    assert_eq!(sanitize_single_line("  a\t\nb  ", 64), "a b");

    let zh = LyricMatchLocale::ZhCn.copy();
    assert_eq!(zh.title, "歌词匹配");
    assert_eq!(zh.use_for_editor_label, "使用此歌词");
    assert_eq!(zh.apply_and_save_label, "应用并保存");
    assert_eq!(zh.community_original_label, "查看社区原稿");
    let en = LyricMatchLocale::EnUs.copy();
    assert_eq!(en.title, "Find lyrics");
    assert_eq!(en.use_for_editor_label, "Use these lyrics");
    assert_eq!(en.apply_and_save_label, "Apply and save");
    assert_eq!(en.community_original_label, "View community source");

    // Keyboard stepping across tabs and visible candidates.
    let mut snap = base_open_snapshot(3);
    snap.candidates
        .push(sample_candidate("amll:2", "amll", "Second", 80));
    let mut model = LyricMatchModel::new(snap);
    assert_eq!(
        model
            .step_candidate_selection(true, LyricMatchGeneration(3))
            .map(|(i, _)| i),
        Some(0)
    );
    assert_eq!(
        model
            .step_candidate_selection(true, LyricMatchGeneration(3))
            .map(|(i, _)| i),
        Some(1)
    );
    assert_eq!(
        model
            .step_candidate_selection(false, LyricMatchGeneration(3))
            .map(|(i, _)| i),
        Some(0)
    );
    assert!(model.step_source_filter(true));
    assert_eq!(model.source_filter().id(), "wy");
    assert_eq!(model.visible_candidates().len(), 1);
    assert!(model.step_source_filter(false));
    assert_eq!(model.source_filter().id(), "all");
    // Host-provided empty/duplicate source filtering & badge order preserved.
    let mut c = sample_candidate("k:1", "wy", "T", 120);
    c.source_label = "WY".to_string();
    c.features = vec!["".to_string(), "逐字".to_string()];
    assert_eq!(c.badges().len(), 2);
    assert!(!c.badges()[0].is_word_timing);
    assert!(c.badges()[1].is_word_timing);
    // Clamped score on snapshot sanitize.
    let mut over = base_open_snapshot(4);
    over.candidates.push(c);
    model.sync_snapshot(over);
    assert_eq!(model.snapshot().candidates[1].score, 100);
}
