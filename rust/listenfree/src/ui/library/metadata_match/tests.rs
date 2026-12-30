//! Standalone pure-logic unit tests for ListenFree's original
//! `MetadataMatchPopup.qml`.
//!
//! Runs offline with `rustc --edition=2024 --test -D warnings` (zero GPUI deps)
//! via a temporary `#[path]` harness that is never committed.
//! All targets, candidates, tokens, and strings below are synthetic.

use super::{
    layout::{
        ARTWORK_CARD_HEIGHT, ARTWORK_COMPACT_CARD_HEIGHT, ARTWORK_COMPACT_THRESHOLD,
        CANDIDATE_HEIGHT, CANDIDATE_STRIDE, CANDIDATES_BOTTOM_RESERVE, CANDIDATES_SPACING,
        CANDIDATES_Y, CLOSE_BUTTON_DIAMETER, CLOSE_GLYPH_SIZE, CLOSE_HOVER_SCALE,
        CLOSE_PRESS_SCALE, COLUMN_GAP, FOOTER_BUTTON_SPACING, MetadataMatchMotionState,
        MetadataMatchPalette, POPUP_ENTER_MS, POPUP_EXIT_MS, POPUP_INITIAL_SCALE, POPUP_MAX_HEIGHT,
        POPUP_MAX_WIDTH, POPUP_PADDING, POPUP_RADIUS, POPUP_VIEWPORT_MARGIN, RIGHT_COLUMN_Y,
        SEARCH_BUTTON_WIDTH, SEARCH_QUERY_RESERVE, SEARCH_ROW_HEIGHT, SEARCH_ROW_Y,
        SOURCE_COMBO_WIDTH, UI_BUTTON_FOOTER_HEIGHT, UI_BUTTON_SEARCH_HEIGHT, candidates_width,
        compute_layout, ease_out_cubic, ease_round_button, effective_duration_ms,
        popup_card_height, popup_card_width, source_menu_height,
    },
    model::{
        ArtworkToken, MetadataArtworkGeneration, MetadataArtworkState, MetadataCandidate,
        MetadataField, MetadataFieldFlags, MetadataFillValues, MetadataMatchCapabilities,
        MetadataMatchEvent, MetadataMatchGeneration, MetadataMatchLocale, MetadataMatchModel,
        MetadataMatchMotionStyle, MetadataMatchSeed, MetadataMatchSnapshot, MetadataMatchTheme,
        MetadataSource, MetadataTarget, extract_filename_stem, format_artwork_status,
        sanitize_opaque_target_key,
    },
};

fn all_enabled() -> MetadataMatchCapabilities {
    MetadataMatchCapabilities {
        search: true,
        preview_artwork: true,
        fill: true,
    }
}

fn target(id: i64, key: &str) -> MetadataTarget {
    MetadataTarget::new(id, key).expect("valid synthetic target")
}

fn tok(raw: &str) -> ArtworkToken {
    ArtworkToken::parse(raw).expect("valid synthetic artwork token")
}

fn cand(key: &str, title: &str, artist: &str, album: &str, score: u8) -> MetadataCandidate {
    MetadataCandidate {
        key: key.to_string(),
        source: Some(MetadataSource::NetEase),
        title: title.to_string(),
        artist: artist.to_string(),
        album: album.to_string(),
        duration: "03:45".to_string(),
        score,
        ..Default::default()
    }
}

fn open_snapshot(
    generation: u64,
    tgt: MetadataTarget,
    caps: MetadataMatchCapabilities,
) -> MetadataMatchSnapshot {
    MetadataMatchSnapshot {
        open: true,
        generation: MetadataMatchGeneration(generation),
        target: Some(tgt),
        source: MetadataSource::NetEase,
        seed: MetadataMatchSeed {
            filename_stem: "01 - Synth Demo".to_string(),
            title: "Original Title".to_string(),
            artist: "Original Artist".to_string(),
            album: "Original Album".to_string(),
            current_artwork: Some(tok("curr_art_1")),
            ..Default::default()
        },
        busy: false,
        candidates: vec![
            cand("wy:1", "Candidate A", "Artist A", "Album A", 96),
            cand("wy:2", "Candidate B", "Artist B", "", 78),
        ],
        artwork: MetadataArtworkState::default(),
        error: None,
        capabilities: caps,
        theme: MetadataMatchTheme::Light,
        locale: MetadataMatchLocale::ZhCn,
        motion_enabled: true,
        motion_style: MetadataMatchMotionStyle::Elegant,
        overlay_corner_radius: 32.0,
    }
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn layout_exact_qml_formulas_and_responsive_viewports() {
    let copy = MetadataMatchLocale::ZhCn.copy();

    // Standard desktop >= 988x738 caps at 940x690.
    let full = compute_layout(1280.0, 800.0, copy.cancel_label, copy.fill_label);
    assert!(approx(full.card.width, POPUP_MAX_WIDTH));
    assert!(approx(full.card.height, POPUP_MAX_HEIGHT));
    assert!(approx(full.card.x, (1280.0 - 940.0) * 0.5));
    assert!(approx(full.card.y, (800.0 - 690.0) * 0.5));
    assert!(approx(full.content_width, 940.0 - POPUP_PADDING * 2.0)); // 892
    assert!(approx(full.content_height, 690.0 - POPUP_PADDING * 2.0)); // 642
    assert!(approx(POPUP_RADIUS, 24.0));
    assert!(approx(POPUP_VIEWPORT_MARGIN, 48.0));
    assert!(approx(full.close_button.width, CLOSE_BUTTON_DIAMETER));
    assert!(approx(CLOSE_GLYPH_SIZE, 15.6));
    assert!(approx(full.close_button.x, 892.0 - 30.0));
    assert!(approx(full.source_combo.y, SEARCH_ROW_Y));
    assert!(approx(full.source_combo.width, SOURCE_COMBO_WIDTH));
    assert!(approx(full.source_combo.height, SEARCH_ROW_HEIGHT));
    assert!(approx(
        full.search_input.width,
        892.0 - SEARCH_QUERY_RESERVE
    )); // 666
    assert!(approx(full.search_button.width, SEARCH_BUTTON_WIDTH));
    assert!(approx(full.search_button.height, UI_BUTTON_SEARCH_HEIGHT));
    assert!(approx(full.candidates.y, CANDIDATES_Y));
    assert!(approx(full.candidates.width, candidates_width(892.0))); // 384
    assert!(approx(
        full.candidates.height,
        642.0 - CANDIDATES_BOTTOM_RESERVE
    )); // 439
    assert!(approx(
        CANDIDATE_STRIDE,
        CANDIDATE_HEIGHT + CANDIDATES_SPACING
    ));
    assert!(approx(
        full.right_column.x,
        full.candidates.width + COLUMN_GAP
    )); // 400
    assert!(approx(full.right_column.y, RIGHT_COLUMN_Y));
    assert!(approx(full.right_column.width, 892.0 - 400.0)); // 492
    assert!(!full.compact_artwork_status);
    assert!(approx(full.artwork_card_height, ARTWORK_CARD_HEIGHT));
    assert!(approx(full.artwork_status.width, 492.0 - 240.0 - 14.0));
    assert!(!full.right_scroll_needed);
    assert!(approx(full.fill_button.height, UI_BUTTON_FOOTER_HEIGHT));
    assert!(approx(full.cancel_button.height, UI_BUTTON_FOOTER_HEIGHT));
    assert!(approx(
        full.fill_button.x - full.cancel_button.right(),
        FOOTER_BUTTON_SPACING
    ));
    assert!(approx(source_menu_height(2), 78.0));

    // 800x600: side-by-side artwork still fits, right column scrolls cleanly.
    let mid = compute_layout(800.0, 600.0, copy.cancel_label, copy.fill_label);
    assert!(approx(mid.card.width, 752.0));
    assert!(approx(mid.card.height, 552.0));
    assert!(approx(mid.candidates.width, 303.0)); // round(704 * 0.43) = 303
    assert!(approx(mid.right_column.width, 385.0));
    assert!(!mid.compact_artwork_status);
    assert!(mid.right_scroll_needed);

    // Narrow 600x500: right_w < 322 triggers stacked compact artwork status.
    let narrow = compute_layout(600.0, 500.0, copy.cancel_label, copy.fill_label);
    assert!(narrow.right_column.width < ARTWORK_COMPACT_THRESHOLD);
    assert!(narrow.compact_artwork_status);
    assert!(approx(
        narrow.artwork_card_height,
        ARTWORK_COMPACT_CARD_HEIGHT
    ));
    assert!(narrow.artwork_status.width > 100.0);
    assert!(narrow.right_scroll_needed);

    // Tiny 260x220 & degenerate NaN/-10/Inf never panic or produce negative sizes.
    let tiny = compute_layout(260.0, 220.0, copy.cancel_label, copy.fill_label);
    assert!(tiny.source_combo.width >= 0.0);
    assert!(tiny.search_input.width >= 0.0);
    assert!(tiny.search_button.width >= 0.0);
    assert!(tiny.candidates.width >= 0.0);
    assert!(tiny.candidates.height >= 0.0);
    assert!(tiny.right_column.width >= 0.0);
    assert!(tiny.right_column.height >= 0.0);

    assert_eq!(popup_card_width(f32::NAN), 0.0);
    assert_eq!(popup_card_height(-50.0), 0.0);
    assert_eq!(popup_card_width(f32::INFINITY), 0.0);
    let bad = compute_layout(f32::NAN, -10.0, copy.cancel_label, copy.fill_label);
    assert_eq!(bad.card.width, 0.0);
    assert_eq!(bad.card.height, 0.0);
    assert_eq!(bad.content_width, 0.0);
    assert_eq!(bad.content_height, 0.0);
}

#[test]
fn palettes_and_localized_copy_match_qml_and_en_us() {
    let dark = MetadataMatchPalette::for_theme(true);
    assert_eq!(dark.scrim_rgba, 0x0e15_2078);
    assert_eq!(dark.card_bg_rgba, 0x252d_36ff);
    assert_eq!(dark.border_rgba, 0xffff_ff56);
    assert_eq!(dark.input_bg_rgb, 0x353e_49);
    assert_eq!(dark.candidate_bg(false), 0x3039_45);
    assert_eq!(dark.candidate_bg(true), 0x3b44_4e);
    assert_eq!(dark.candidate_border(false), 0x4853_61);
    assert_eq!(dark.candidate_border(true), dark.accent_rgb);
    assert_eq!(dark.accent_rgb, 0xb5bd_c5);
    assert_eq!(dark.close_bg_rgba(false, false), 0);

    let light = MetadataMatchPalette::for_theme(false);
    assert_eq!(light.scrim_rgba, 0x0e15_2078);
    assert_eq!(light.card_bg_rgba, 0xf7f8_fbff);
    assert_eq!(light.border_rgba, 0xffff_ff8f);
    assert_eq!(light.input_bg_rgb, 0xe9ed_f3);
    assert_eq!(light.candidate_bg(false), 0xffff_ff);
    assert_eq!(light.candidate_bg(true), 0xe6f2_fc);
    assert_eq!(light.candidate_border(false), 0xdce2_ea);
    assert_eq!(light.candidate_border(true), light.accent_rgb);
    assert_eq!(light.accent_rgb, 0x5863_6d);
    assert_eq!(light.checkbox_border_rgb(true), light.accent_rgb);
    assert_eq!(light.checkbox_border_rgb(false), light.text_muted_rgb);

    let zh = MetadataMatchLocale::ZhCn.copy();
    let en = MetadataMatchLocale::EnUs.copy();
    assert_eq!(zh.title, "搜索基本信息");
    assert_eq!(en.title, "Find metadata");
    assert_eq!(zh.matched_artwork, "匹配封面");
    assert_eq!(en.matched_artwork, "Find artwork");
    assert_eq!(zh.fill_label, "填入所选字段");
    assert_eq!(en.fill_label, "Fill selected fields");

    let c = cand("k1", "Song", "", "", 88);
    assert_eq!(c.artist_display(&zh), "未提供艺术家");
    assert_eq!(c.album_display(&zh), "未提供专辑");
    assert_eq!(c.meta_line(&zh), "03:45    相关度 88%");
    assert_eq!(c.meta_line(&en), "03:45    Relevance 88%");
}

#[test]
fn filename_stem_and_opaque_token_target_validation() {
    assert_eq!(
        extract_filename_stem("/music/dir/01 - Demo.flac"),
        "01 - Demo"
    );
    assert_eq!(extract_filename_stem(r"C:\Audio\a.b.c.mp3"), "a.b.c");
    assert_eq!(extract_filename_stem("/music/noext"), "noext");
    assert_eq!(extract_filename_stem("/music/.hidden"), "");

    let hidden_seed = MetadataMatchSeed {
        filename_stem: "/secret/dir/.hidden".to_string(),
        title: "Fallback Title".to_string(),
        artist: "Fallback Artist".to_string(),
        album: String::new(),
        current_artwork: None,
        ..Default::default()
    };
    assert_eq!(
        hidden_seed.default_query(),
        "Fallback Title Fallback Artist"
    );

    // MusicTag priority: clean tags take priority over noisy filenames,
    // while empty/placeholder tags fall back to cleaned filename stem.
    let clean_tag_seed = MetadataMatchSeed {
        filename_stem: r"C:\Users\private\track_07.wav".to_string(),
        title: "Clean Song".to_string(),
        artist: "Clean Artist".to_string(),
        album: String::new(),
        current_artwork: None,
        ..Default::default()
    };
    assert_eq!(clean_tag_seed.default_query(), "Clean Song Clean Artist");

    let untagged_seed = MetadataMatchSeed {
        filename_stem: r"C:\Users\private\01 - Jay_Chou.flac".to_string(),
        title: "未知歌曲".to_string(),
        artist: "Unknown Artist".to_string(),
        album: String::new(),
        current_artwork: None,
        ..Default::default()
    };
    assert_eq!(untagged_seed.default_query(), "Jay Chou");

    // Reject URLs, schemes, paths, traversal, whitespace, control chars, and oversized tokens.
    let bad_tokens = [
        "",
        ".",
        "..",
        "a..b",
        "http://example.com/a.jpg",
        "https://example.com/a.jpg",
        "file:///etc/passwd",
        "data:image/png;base64,AAAA",
        "javascript:alert(1)",
        "/var/lib/cover.png",
        r"C:\Music\cover.jpg",
        r"\\server\share\cover.jpg",
        "../secret.png",
        "tok?param=1",
        "tok#frag",
        "tok%20encoded",
        "tok@host",
        "tok with space",
        "tok\nnewline",
        "tok:colon",
    ];
    for raw in bad_tokens {
        assert_eq!(ArtworkToken::parse(raw), None, "should reject {raw:?}");
    }
    assert_eq!(ArtworkToken::parse(&"a".repeat(129)), None);
    assert!(ArtworkToken::parse("art_tok-01.v2").is_some());
    assert!(ArtworkToken::parse(&"a".repeat(128)).is_some());

    // Target key rejects paths, schemes, whitespace, control chars.
    assert_eq!(sanitize_opaque_target_key(""), None);
    assert_eq!(sanitize_opaque_target_key("https://example.com"), None);
    assert_eq!(sanitize_opaque_target_key("/abs/path.flac"), None);
    assert_eq!(sanitize_opaque_target_key(r"C:\track.mp3"), None);
    assert_eq!(sanitize_opaque_target_key("key with space"), None);
    assert_eq!(sanitize_opaque_target_key("key\n1"), None);
    assert_eq!(sanitize_opaque_target_key(".."), None);
    assert!(sanitize_opaque_target_key("track-42:local").is_some());
    assert!(sanitize_opaque_target_key("uuid-abc-123").is_some());

    // Opening without a valid target fails closed.
    let mut bad_open = open_snapshot(1, target(1, "t1"), all_enabled());
    bad_open.target = None;
    let m = MetadataMatchModel::new(bad_open);
    assert!(!m.is_open());
    assert!(!m.can_search());
    assert!(!m.can_fill());
}

#[test]
fn fail_closed_defaults_and_field_selection_fill_never_saves() {
    let default_caps = MetadataMatchCapabilities::all_disabled();
    assert!(!default_caps.search);
    assert!(!default_caps.preview_artwork);
    assert!(!default_caps.fill);

    let mut m = MetadataMatchModel::new(open_snapshot(1, target(10, "t10"), default_caps));
    assert!(!m.can_search());
    assert!(!m.can_select_source());
    assert!(!m.can_preview_artwork());
    assert!(!m.can_fill());
    assert_eq!(m.submit_search(MetadataMatchGeneration(1)), None);
    let (changed, ev) = m.select_candidate_ticketed("wy:1", MetadataMatchGeneration(1));
    assert!(changed);
    assert!(ev.is_none()); // preview_artwork disabled
    assert!(!m.can_fill()); // fill disabled

    // Enable fill only (no preview_artwork): can fill text fields without cover request.
    let mut fill_only = open_snapshot(
        2,
        target(10, "t10"),
        MetadataMatchCapabilities {
            search: false,
            preview_artwork: false,
            fill: true,
        },
    );
    fill_only.candidates = vec![cand("wy:2", "Candidate B", "Artist B", "   ", 80)];
    assert!(m.sync_snapshot(fill_only).accepted);
    let (selected, preview_ev) = m.select_candidate_ticketed("wy:2", MetadataMatchGeneration(2));
    assert!(selected);
    assert!(preview_ev.is_none());
    // Default flags reset to all 4, but empty album & absent artwork are unavailable.
    assert_eq!(m.selected_fields(), MetadataFieldFlags::all());
    assert!(m.is_field_checked(MetadataField::Title));
    assert!(m.is_field_checked(MetadataField::Artist));
    assert!(!m.is_field_available(MetadataField::Album));
    assert!(!m.is_field_checked(MetadataField::Album));
    assert!(!m.is_field_available(MetadataField::Artwork));
    assert!(!m.is_field_checked(MetadataField::Artwork));
    assert!(!m.toggle_field(MetadataField::Album, true));
    assert!(!m.toggle_field(MetadataField::Artwork, true));

    // Unchecking Title leaves Artist only; unchecking Artist disables Fill.
    assert!(m.toggle_field(MetadataField::Title, false));
    let (t1, e1) = m
        .request_fill_ticketed(MetadataMatchGeneration(2), &target(10, "t10"), "wy:2", None)
        .expect("artist fill should emit");
    assert_eq!(
        e1,
        MetadataMatchEvent::FillSelected {
            target: target(10, "t10"),
            generation: MetadataMatchGeneration(2),
            candidate_key: "wy:2".to_string(),
            fields: MetadataFieldFlags {
                artist: true,
                ..MetadataFieldFlags::none()
            },
            values: MetadataFillValues {
                artist: Some("Artist B".to_string()),
                ..Default::default()
            },
            artwork_token: None,
            artwork_generation: None,
        }
    );
    // Duplicate fill request in same state is deduplicated.
    assert!(
        m.request_fill_ticketed(MetadataMatchGeneration(2), &target(10, "t10"), "wy:2", None)
            .is_none()
    );
    assert!(m.authorize_deferred_event(&e1, t1));
    // Popup stays open & seed unchanged (fill never saves or closes automatically).
    assert!(m.is_open());
    assert_eq!(m.snapshot().seed.title, "Original Title");

    assert!(m.toggle_field(MetadataField::Artist, false));
    assert!(!m.can_fill());
}

#[test]
fn closed_generation_cannot_resurrect_and_same_gen_target_swap_rejected() {
    let mut m = MetadataMatchModel::new(MetadataMatchSnapshot {
        generation: MetadataMatchGeneration(5),
        ..MetadataMatchSnapshot::default()
    });
    // Initial closed gen 5 cannot open at same gen 5.
    assert!(
        !m.sync_snapshot(open_snapshot(5, target(1, "t1"), all_enabled()))
            .accepted
    );

    // Open A at gen 10.
    assert!(
        m.sync_snapshot(open_snapshot(10, target(1, "t1"), all_enabled()))
            .opened
    );
    assert!(m.is_open());

    // Same-gen target swap (different track_id or target_key) is strictly rejected.
    assert!(
        !m.sync_snapshot(open_snapshot(10, target(2, "t1"), all_enabled()))
            .accepted
    );
    assert!(
        !m.sync_snapshot(open_snapshot(10, target(1, "t2"), all_enabled()))
            .accepted
    );
    assert_eq!(m.target(), Some(&target(1, "t1")));

    // Close at gen 10, then replay open A at gen 10 -> rejected!
    let mut close10 = open_snapshot(10, target(1, "t1"), all_enabled());
    close10.open = false;
    assert!(m.sync_snapshot(close10).closed);
    assert!(!m.is_open());
    assert!(
        !m.sync_snapshot(open_snapshot(10, target(1, "t1"), all_enabled()))
            .accepted
    );
    assert!(!m.is_open());

    // Reopening requires strictly higher gen 11.
    let reopen = m.sync_snapshot(open_snapshot(11, target(2, "t2"), all_enabled()));
    assert!(reopen.accepted && reopen.opened && reopen.generation_changed);
    assert_eq!(m.target(), Some(&target(2, "t2")));

    // Older gen 9 is rejected.
    assert!(
        !m.sync_snapshot(open_snapshot(9, target(1, "t1"), all_enabled()))
            .accepted
    );
    assert_eq!(m.generation(), MetadataMatchGeneration(11));
}

#[test]
fn fast_candidate_switching_late_artwork_and_source_change_isolation() {
    let copy = MetadataMatchLocale::ZhCn.copy();
    let mut m = MetadataMatchModel::new(open_snapshot(1, target(7, "t7"), all_enabled()));

    // Select A -> artwork floor becomes 1.
    let (_, ev_a) = m.select_candidate_ticketed("wy:1", MetadataMatchGeneration(1));
    assert!(matches!(
        ev_a,
        Some((_, MetadataMatchEvent::PreviewArtwork { ref candidate_key, .. })) if candidate_key == "wy:1"
    ));

    // Artwork for A is loading (gen 1): blocks FillSelected while artwork flag is checked.
    let mut snap_busy = open_snapshot(1, target(7, "t7"), all_enabled());
    snap_busy.artwork = MetadataArtworkState {
        generation: MetadataArtworkGeneration(1),
        candidate_key: Some("wy:1".to_string()),
        busy: true,
        token: None,
        width: 0,
        height: 0,
        error: None,
    };
    assert!(m.sync_snapshot(snap_busy.clone()).accepted);
    assert!(m.is_active_artwork_busy());
    assert_eq!(
        format_artwork_status(&copy, m.active_artwork()),
        "正在加载…"
    );
    assert!(!m.can_fill());

    // Artwork for A finishes (gen 1): enables FillSelected with token.
    let mut snap_ready_a = snap_busy;
    snap_ready_a.artwork.busy = false;
    snap_ready_a.artwork.token = Some(tok("tok_a_1"));
    snap_ready_a.artwork.width = 800;
    snap_ready_a.artwork.height = 800;
    assert!(m.sync_snapshot(snap_ready_a).accepted);
    assert_eq!(
        format_artwork_status(&copy, m.active_artwork()),
        "800 × 800\n保存后嵌入音频"
    );
    assert!(m.can_fill());

    // Rapid switch to B -> artwork floor becomes 2; A's gen 1 artwork disappears immediately.
    m.select_candidate_ticketed("wy:2", MetadataMatchGeneration(1));
    assert!(m.active_artwork().is_none());

    // Late artwork response for A (gen 2, higher than 1!) must NOT display or fill under B.
    let mut late_a = open_snapshot(1, target(7, "t7"), all_enabled());
    late_a.artwork = MetadataArtworkState {
        generation: MetadataArtworkGeneration(2),
        candidate_key: Some("wy:1".to_string()),
        busy: false,
        token: Some(tok("tok_a_late")),
        width: 1000,
        height: 1000,
        error: None,
    };
    assert!(m.sync_snapshot(late_a.clone()).accepted);
    assert!(m.active_artwork().is_none());
    assert!(m.active_artwork_ready().is_none());
    // Text-only fill for B does not leak A's artwork token.
    let payload = m.effective_fill_payload().expect("B text fill available");
    assert_eq!(payload.1, "wy:2");
    assert!(!payload.2.artwork);
    assert_eq!(payload.4, None);

    // Switch back to A -> floor becomes 3, so A's old gen 2 artwork is NOT resurrected!
    m.select_candidate_ticketed("wy:1", MetadataMatchGeneration(1));
    assert!(m.active_artwork().is_none());

    // New gen 3 artwork error clears busy so text fields can fill immediately.
    let mut err_a = late_a;
    err_a.artwork = MetadataArtworkState {
        generation: MetadataArtworkGeneration(3),
        candidate_key: Some("wy:1".to_string()),
        busy: false,
        token: None,
        width: 0,
        height: 0,
        error: Some("封面加载失败，重新选择可重试".to_string()),
    };
    assert!(m.sync_snapshot(err_a.clone()).accepted);
    assert_eq!(
        format_artwork_status(&copy, m.active_artwork()),
        "封面加载失败，重新选择可重试"
    );
    assert!(m.can_fill());
    assert!(!m.is_field_available(MetadataField::Artwork));

    // Switching source clears selection and emits Search with QQ Music ("tx").
    let (s_ticket, s_ev) = m
        .select_source_ticketed(MetadataSource::QqMusic, MetadataMatchGeneration(1))
        .expect("source switch should emit Search");
    assert!(m.selected_key().is_none());
    assert_eq!(m.source_draft(), MetadataSource::QqMusic);
    assert!(matches!(
        s_ev,
        MetadataMatchEvent::Search {
            source: MetadataSource::QqMusic,
            ..
        }
    ));
    assert!(m.authorize_deferred_event(&s_ev, s_ticket));

    // Host switching source back to NetEase clears selection even if candidate key overlaps.
    m.select_candidate_ticketed("wy:1", MetadataMatchGeneration(1));
    let mut host_tx = err_a;
    host_tx.source = MetadataSource::QqMusic;
    let fx = m.sync_snapshot(host_tx);
    assert!(fx.accepted && fx.close_source_menu && fx.reset_candidate_scroll);
    assert!(m.selected_key().is_none());
}

#[test]
fn stale_input_session_binding_and_deferred_ticket_revalidation() {
    let mut m = MetadataMatchModel::new(open_snapshot(1, target(1, "t1"), all_enabled()));
    let bind_a = m.query_input_binding().expect("open binding");

    // Reopen session B (gen 2).
    let mut close1 = open_snapshot(1, target(1, "t1"), all_enabled());
    close1.open = false;
    m.sync_snapshot(close1);
    assert!(!m.can_focus_for_binding(bind_a));
    assert!(m.can_return_focus_for_generation(MetadataMatchGeneration(1)));
    assert_eq!(m.set_query_draft_for_binding(bind_a, "stale"), None);
    assert_eq!(m.submit_search_for_binding(bind_a), None);

    m.sync_snapshot(open_snapshot(2, target(1, "t1"), all_enabled()));
    let bind_b = m.query_input_binding().expect("new binding");
    assert_ne!(bind_a.session_id, bind_b.session_id);
    assert!(!m.can_focus_for_binding(bind_a));
    assert!(m.can_focus_for_binding(bind_b));
    assert!(!m.can_return_focus_for_generation(MetadataMatchGeneration(1)));
    assert_eq!(m.set_query_draft_for_binding(bind_a, "hijack"), None);
    assert_eq!(m.query_draft(), "Original Title Original Artist");

    // Deferred ticket revalidation across benign reorder, stale artwork, and invalidation.
    m.select_candidate_ticketed("wy:1", MetadataMatchGeneration(2));
    let mut with_art = open_snapshot(2, target(1, "t1"), all_enabled());
    with_art.artwork = MetadataArtworkState {
        generation: MetadataArtworkGeneration(2),
        candidate_key: Some("wy:1".to_string()),
        busy: false,
        token: Some(tok("art_v2")),
        width: 500,
        height: 500,
        error: None,
    };
    m.sync_snapshot(with_art.clone());

    let (fill_t1, fill_ev1) = m
        .request_fill_ticketed(
            MetadataMatchGeneration(2),
            &target(1, "t1"),
            "wy:1",
            Some(MetadataArtworkGeneration(2)),
        )
        .expect("fill ticket 1");

    // Benign candidate reorder + stale artwork gen 1 keeps ticket 1 alive.
    let mut benign = with_art.clone();
    benign.candidates.reverse();
    benign.artwork.generation = MetadataArtworkGeneration(1);
    benign.artwork.token = Some(tok("old_art"));
    let bfx = m.sync_snapshot(benign);
    assert!(bfx.stale_artwork_ignored);
    assert!(m.authorize_deferred_event(&fill_ev1, fill_t1));

    // Arm a new ticket after a second selection to test Search revoking it.
    m.select_candidate_ticketed("wy:1", MetadataMatchGeneration(2));
    let mut art3_pre = with_art.clone();
    art3_pre.artwork.generation = MetadataArtworkGeneration(3);
    art3_pre.artwork.token = Some(tok("art_v3_pre"));
    m.sync_snapshot(art3_pre);
    let (fill_pre_search, fill_ev_pre_search) = m
        .request_fill_ticketed(
            MetadataMatchGeneration(2),
            &target(1, "t1"),
            "wy:1",
            Some(MetadataArtworkGeneration(3)),
        )
        .unwrap();

    // Search revokes preview & fill tickets; consecutive searches keep only newest ticket.
    // Floor bumps: 3->4 (s1), 4->5 (s2), 5->6 (re-select).
    let (s1, s_ev1) = m.submit_search_for_binding(bind_b).unwrap();
    let (s2, s_ev2) = m.submit_search_for_binding(bind_b).unwrap();
    assert!(!m.authorize_deferred_event(&fill_ev_pre_search, fill_pre_search));
    assert!(!m.authorize_deferred_event(&s_ev1, s1));
    // Revoking old search ticket s1 must NOT cancel newer s2.
    assert!(!m.revoke_pending_ticket(s1));
    assert!(m.authorize_deferred_event(&s_ev2, s2));

    // Re-select advances artwork floor to 6: gen 5 must still be rejected as stale.
    m.select_candidate_ticketed("wy:1", MetadataMatchGeneration(2));
    let mut art5 = with_art.clone();
    art5.artwork.generation = MetadataArtworkGeneration(5);
    art5.artwork.token = Some(tok("art_v5_stale"));
    m.sync_snapshot(art5);
    assert!(m.active_artwork().is_none());

    // Fresh gen 6 enables fill; same-gen artwork token swap invalidates undispatched ticket.
    let mut art6 = with_art.clone();
    art6.artwork.generation = MetadataArtworkGeneration(6);
    art6.artwork.token = Some(tok("art_v6"));
    m.sync_snapshot(art6.clone());
    let (fill_t2, fill_ev2) = m
        .request_fill_ticketed(
            MetadataMatchGeneration(2),
            &target(1, "t1"),
            "wy:1",
            Some(MetadataArtworkGeneration(6)),
        )
        .unwrap();
    art6.artwork.token = Some(tok("art_v6_swapped"));
    m.sync_snapshot(art6.clone());
    assert!(!m.authorize_deferred_event(&fill_ev2, fill_t2));

    // Arm fresh fill ticket, verify one-shot dispatch & replay rejection.
    let (fill_t3, fill_ev3) = m
        .request_fill_ticketed(
            MetadataMatchGeneration(2),
            &target(1, "t1"),
            "wy:1",
            Some(MetadataArtworkGeneration(6)),
        )
        .unwrap();
    assert!(m.authorize_deferred_event(&fill_ev3, fill_t3));
    assert!(!m.authorize_deferred_event(&fill_ev3, fill_t3));

    // Dismiss ticket is one-shot and revoked on close.
    let (d1, d_ev1) = m
        .request_dismiss_ticketed(MetadataMatchGeneration(2))
        .unwrap();
    assert!(
        m.request_dismiss_ticketed(MetadataMatchGeneration(2))
            .is_none()
    );
    assert!(m.authorize_deferred_event(&d_ev1, d1));
    assert!(!m.authorize_deferred_event(&d_ev1, d1));

    // Capability revocation drops undispatched preview ticket.
    let (_, p_pair) = m.select_candidate_ticketed("wy:1", MetadataMatchGeneration(2));
    let (pt, p_ev) = p_pair.unwrap();
    let mut no_prev = art6;
    no_prev.capabilities.preview_artwork = false;
    m.sync_snapshot(no_prev);
    assert!(!m.authorize_deferred_event(&p_ev, pt));
}

#[test]
fn motion_curves_bright_scale_reduced_motion_and_idle_settlement() {
    assert_eq!(effective_duration_ms(POPUP_ENTER_MS, true, 1.0, false), 180);
    assert_eq!(
        effective_duration_ms(
            POPUP_ENTER_MS,
            true,
            MetadataMatchMotionStyle::Bright.scale(),
            false
        ),
        130
    );
    assert_eq!(
        effective_duration_ms(
            POPUP_EXIT_MS,
            true,
            MetadataMatchMotionStyle::Bright.scale(),
            false
        ),
        115
    );
    assert_eq!(effective_duration_ms(POPUP_ENTER_MS, false, 1.0, false), 0);
    assert_eq!(effective_duration_ms(POPUP_ENTER_MS, true, 1.0, true), 0);
    assert!(ease_out_cubic(0.5) > 0.8 && ease_out_cubic(0.5) < 1.0);
    assert!(ease_round_button(0.5) > 0.8 && ease_round_button(0.5) < 1.0);

    let mut motion = MetadataMatchMotionState::new(false);
    let f0 = motion.advance(0, false, true, 1.0, false);
    assert!(!f0.visible && !f0.animating && !f0.just_settled_closed);

    let f_open0 = motion.advance(10, true, true, 1.0, false);
    assert!(f_open0.visible && f_open0.animating);
    assert!(approx(f_open0.scale, POPUP_INITIAL_SCALE));

    let f_open_done = motion.advance(10 + POPUP_ENTER_MS, true, true, 1.0, false);
    assert!(f_open_done.visible && !f_open_done.animating);
    assert!(approx(f_open_done.opacity, 1.0));
    assert!(approx(f_open_done.scale, 1.0));

    // Close button hover & press scale animation.
    motion.set_close_pointer(true, false);
    let _ = motion.advance(300, true, true, 1.0, false);
    let f_hover = motion.advance(500, true, true, 1.0, false);
    assert!(approx(f_hover.close_scale, CLOSE_HOVER_SCALE));
    assert!(!f_hover.animating);
    motion.set_close_pointer(true, true);
    let _ = motion.advance(600, true, true, 1.0, false);
    let f_press = motion.advance(800, true, true, 1.0, false);
    assert!(approx(f_press.close_scale, CLOSE_PRESS_SCALE));
    assert!(!f_press.animating);

    // Close exit fires `just_settled_closed` exactly once.
    let f_exit_mid = motion.advance(900, false, true, 1.0, false);
    assert!(f_exit_mid.visible && f_exit_mid.animating && !f_exit_mid.just_settled_closed);
    let f_exit_end = motion.advance(900 + POPUP_EXIT_MS, false, true, 1.0, false);
    assert!(!f_exit_end.visible && !f_exit_end.animating && f_exit_end.just_settled_closed);
    let f_idle = motion.advance(1500, false, true, 1.0, false);
    assert!(!f_idle.visible && !f_idle.animating && !f_idle.just_settled_closed);

    // Reduced motion snaps instantaneously in 0ms.
    let f_red = motion.advance(1600, true, true, 1.0, true);
    assert!(f_red.visible && !f_red.animating && approx(f_red.opacity, 1.0));
}

#[test]
fn next_host_artwork_generation_prevents_source_switch_desync_and_empty_only_works() {
    let mut snap = open_snapshot(1, target(9, "t9"), all_enabled());
    snap.seed.title = "Existing Title".to_string();
    snap.seed.artist = "未知艺术家".to_string();
    snap.seed.album = String::new();
    snap.seed.year = String::new();
    snap.candidates[0].year = "2004".to_string();
    let mut m = MetadataMatchModel::new(snap.clone());

    // Simulate switching source -> model bumps artwork floor multiple times.
    let _ = m.select_source_ticketed(MetadataSource::QqMusic, MetadataMatchGeneration(1));
    snap.source = MetadataSource::QqMusic;
    m.sync_snapshot(snap.clone());
    m.select_candidate_ticketed("wy:1", MetadataMatchGeneration(1));

    // Host queries next_host_artwork_generation() -> guaranteed >= floor!
    let next_gen = m.next_host_artwork_generation();
    snap.artwork = MetadataArtworkState {
        generation: next_gen,
        candidate_key: Some("wy:1".to_string()),
        busy: false,
        token: Some(tok("after_switch_ok")),
        width: 500,
        height: 500,
        error: None,
    };
    m.sync_snapshot(snap);
    assert!(m.active_artwork_ready().is_some());

    // Fill-empty-only leaves already-filled Title unchecked, checks empty/placeholder Artist/Album/Year!
    assert!(m.select_empty_fields_only());
    assert!(!m.is_field_checked(MetadataField::Title));
    assert!(m.is_field_checked(MetadataField::Artist));
    assert!(m.is_field_checked(MetadataField::Album));
    assert!(m.is_field_checked(MetadataField::Year));
    assert!(!m.is_field_checked(MetadataField::Artwork));
}
