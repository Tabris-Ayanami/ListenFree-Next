use super::layout::*;

#[test]
fn platform_order_bilibili_gating_and_name_styles() {
    let default_ids: Vec<&str> = SearchPlatform::visible(false)
        .iter()
        .map(|p| p.id_str())
        .collect();
    assert_eq!(default_ids, vec!["kw", "kg", "tx", "wy", "mg"]);

    let bili_ids: Vec<&str> = SearchPlatform::visible(true)
        .iter()
        .map(|p| p.id_str())
        .collect();
    assert_eq!(bili_ids, vec!["kw", "kg", "tx", "wy", "mg", "bili"]);

    assert_eq!(SearchPlatform::from_id("kw"), Some(SearchPlatform::Kw));
    assert_eq!(
        SearchPlatform::from_id(" bili "),
        Some(SearchPlatform::Bili)
    );
    assert_eq!(SearchPlatform::from_id("unknown"), None);

    assert_eq!(
        PlatformNameStyle::from_setting_str("Original"),
        PlatformNameStyle::Original
    );
    assert_eq!(
        PlatformNameStyle::from_setting_str("Alias"),
        PlatformNameStyle::Alias
    );
    assert_eq!(
        PlatformNameStyle::from_setting_str("invalid"),
        PlatformNameStyle::Alias
    );

    let orig_labels: Vec<&str> = SearchPlatform::visible(true)
        .iter()
        .map(|p| p.label(PlatformNameStyle::Original, SearchLocale::Chinese))
        .collect();
    assert_eq!(
        orig_labels,
        vec!["酷我", "酷狗", "QQ", "网易云", "咪咕", "哔哩哔哩"]
    );

    let alias_labels: Vec<&str> = SearchPlatform::visible(true)
        .iter()
        .map(|p| p.label(PlatformNameStyle::Alias, SearchLocale::Chinese))
        .collect();
    assert_eq!(
        alias_labels,
        vec!["小蜗", "小枸", "小秋", "小芸", "小蜜", "哔哩哔哩"]
    );

    // Default categories vs Bilibili categories.
    assert_eq!(
        SearchCategory::visible(false),
        &[
            SearchCategory::Songs,
            SearchCategory::Playlists,
            SearchCategory::Albums
        ]
    );
    assert_eq!(
        SearchCategory::visible(true),
        &[SearchCategory::Songs, SearchCategory::Playlists]
    );
    assert_eq!(SearchCategory::Songs.id_str(), "songs");
    assert_eq!(
        SearchCategory::from_id("playlists"),
        Some(SearchCategory::Playlists)
    );
    assert_eq!(
        SearchCategory::from_id("albums"),
        Some(SearchCategory::Albums)
    );
    assert_eq!(SearchCategory::from_id("videos"), None);
    assert_eq!(SearchCategory::Songs.label(SearchLocale::Chinese), "歌曲");
    assert_eq!(SearchCategory::Playlists.label(SearchLocale::Chinese), "歌单");
    assert_eq!(SearchCategory::Albums.label(SearchLocale::Chinese), "专辑");

    // Disabled Bilibili collapses stale selection back to Kw and blocks click.
    let mut stale = OnlineSearchToolbarState::new(SearchPlatform::Bili, SearchCategory::Albums);
    stale.bilibili_enabled = false;
    assert!(!stale.bilibili_selected());
    assert_eq!(stale.effective_platform(), SearchPlatform::Kw);
    assert_eq!(stale.selected_platform_index(), 0);
    assert_eq!(stale.selected_category_index(), 2);
    assert_eq!(stale.resolve_platform_click(SearchPlatform::Bili), None);
    assert_eq!(
        stale.resolve_platform_click(SearchPlatform::Tx),
        Some(SearchPlatform::Tx)
    );

    // Enabled Bilibili with stale Albums category highlights Songs (index 0) and rejects Albums click.
    stale.bilibili_enabled = true;
    assert!(stale.bilibili_selected());
    assert_eq!(stale.selected_platform_index(), 5);
    assert_eq!(stale.selected_category_index(), 0);
    assert_eq!(stale.resolve_category_click(SearchCategory::Albums), None);
    assert_eq!(
        stale.resolve_category_click(SearchCategory::Playlists),
        Some(SearchCategory::Playlists)
    );

    // Disabled controller blocks all intents.
    stale.controls_enabled = false;
    assert_eq!(stale.resolve_platform_click(SearchPlatform::Kw), None);
    assert_eq!(stale.resolve_category_click(SearchCategory::Songs), None);
    let btns = compute_pagination_items(2, 5);
    assert_eq!(stale.resolve_page_click(btns[0]), None);
}

#[test]
fn toolbar_geometry_across_640_800_1000_2560_and_narrow_extremes() {
    let approx = |a: f32, b: f32| (a - b).abs() < 1.0e-3;

    // 5 platforms + 3 categories.
    let mut st = OnlineSearchToolbarState::new(SearchPlatform::Wy, SearchCategory::Songs);
    for (w, exp_pw, exp_cw, exp_cx) in [
        (640.0_f32, 358.4_f32, 224.0_f32, 402.0_f32),
        (800.0, 383.0, 224.0, 562.0),
        (1000.0, 383.0, 224.0, 762.0),
        (2560.0, 383.0, 224.0, 2322.0),
    ] {
        let g = compute_toolbars_geometry(w, &st);
        assert!(approx(g.platforms.bounds.x, 14.0));
        assert!(approx(g.platforms.bounds.y, 8.0));
        assert!(approx(g.platforms.bounds.width, exp_pw));
        assert!(approx(g.platforms.bounds.height, 36.0));
        assert!(approx(g.platforms.cell_width, (exp_pw - 8.0) / 5.0));
        assert_eq!(g.platforms.selected_index, 3);
        assert!(approx(
            g.platforms.indicator.x,
            4.0 + 3.0 * g.platforms.cell_width
        ));
        assert!(approx(g.platforms.indicator.height, 28.0));

        assert!(approx(g.categories.bounds.x, exp_cx));
        assert!(approx(g.categories.bounds.width, exp_cw));
        assert!(approx(g.categories.cell_width, (exp_cw - 8.0) / 3.0));
        assert!(
            g.gap_between >= 14.0 - 1.0e-3,
            "gap={} at w={w}",
            g.gap_between
        );
        assert_eq!(g.content_top_y, 56.0);
        assert!(approx(g.content_width, w - 8.0));
    }

    // 6 platforms (Bilibili enabled) + non-Bili selected (3 categories).
    st.bilibili_enabled = true;
    st.category = SearchCategory::Playlists;
    let g640 = compute_toolbars_geometry(640.0, &st);
    assert!(approx(g640.platforms.bounds.width, 409.6));
    assert!(approx(g640.categories.bounds.width, 188.4));
    assert!(approx(g640.gap_between, 14.0));
    assert_eq!(g640.content_top_y, 58.0);
    assert!(approx(g640.content_width, 624.0));

    let g800 = compute_toolbars_geometry(800.0, &st);
    assert!(approx(g800.platforms.bounds.width, 462.0));
    assert!(approx(g800.categories.bounds.width, 224.0));
    assert!(approx(g800.categories.cell_width, 72.0));

    // Bilibili selected (2 categories, capped at 152px).
    st.platform = SearchPlatform::Bili;
    let gbili = compute_toolbars_geometry(2560.0, &st);
    assert!(approx(gbili.platforms.bounds.width, 462.0));
    assert!(approx(gbili.categories.bounds.width, 152.0));
    assert!(approx(gbili.categories.cell_width, 72.0));
    assert_eq!(gbili.platforms.selected_index, 5);
    assert_eq!(gbili.categories.selected_index, 1);

    // Extreme narrow / NaN / negative widths remain finite and non-negative.
    for bad_w in [0.0_f32, -100.0, f32::NAN, f32::INFINITY, 20.0] {
        let g = compute_toolbars_geometry(bad_w, &st);
        assert!(g.platforms.bounds.width.is_finite() && g.platforms.bounds.width >= 0.0);
        assert!(g.categories.bounds.width.is_finite() && g.categories.bounds.width >= 0.0);
        assert!(g.platforms.cell_width.is_finite() && g.platforms.cell_width >= 0.0);
        assert!(g.categories.cell_width.is_finite() && g.categories.cell_width >= 0.0);
        assert!(g.content_width.is_finite() && g.content_width >= 0.0);
    }
}

#[test]
fn pagination_window_first_middle_last_single_and_extremes() {
    let codes = |items: &PaginationItems| -> Vec<i64> {
        items.iter().map(|b| b.kind.model_data_code()).collect()
    };

    // Single page (or zero page_count clamped to 1).
    let p1 = compute_pagination_items(1, 1);
    assert_eq!(codes(&p1), vec![-1, 1, -2]);
    assert!(!p1[0].enabled && p1[0].opacity == 0.3);
    assert!(p1[1].selected && p1[1].enabled && p1[1].opacity == 1.0);
    assert!(!p1[2].enabled && p1[2].opacity == 0.3);
    let empty = compute_pagination_items(0, 0);
    assert_eq!(codes(&empty), vec![-1, 1, -2]);
    assert!(empty.iter().all(|b| !b.enabled && b.opacity == 0.3));

    // 5 pages, page 1.
    let p5 = compute_pagination_items(1, 5);
    assert_eq!(codes(&p5), vec![-1, 1, 2, 3, 4, 5, -2]);
    assert_eq!(p5[6].destination, Some(2));
    assert!(p5[6].enabled);

    // 6 pages, no ellipsis.
    assert_eq!(
        codes(&compute_pagination_items(1, 6)),
        vec![-1, 1, 2, 3, 4, 5, 6, -2]
    );

    // 7 pages, page 1 -> right ellipsis.
    let p7 = compute_pagination_items(1, 7);
    assert_eq!(codes(&p7), vec![-1, 1, 2, 3, 4, 5, 0, 7, -2]);
    assert!(!p7[6].enabled && p7[6].opacity == 1.0); // ellipsis stays opacity 1.0
    assert_eq!(p7[6].kind.format_label(), "…");
    assert_eq!(p7[0].kind.font_size(), 19.0);
    assert_eq!(p7[1].kind.font_size(), 11.0);

    // 10 pages, middle page 5 -> both ellipses, max 11 items.
    let p10_mid = compute_pagination_items(5, 10);
    assert_eq!(codes(&p10_mid), vec![-1, 1, 0, 3, 4, 5, 6, 7, 0, 10, -2]);
    assert_eq!(p10_mid.len(), MAX_PAGINATION_ITEMS);
    assert_eq!(p10_mid[0].destination, Some(4));
    assert_eq!(p10_mid[5].selected, true);
    assert_eq!(p10_mid[10].destination, Some(6));

    // 10 pages, last page 10 -> Next disabled.
    let p10_last = compute_pagination_items(10, 10);
    assert_eq!(codes(&p10_last), vec![-1, 1, 0, 8, 9, 10, -2]);
    assert!(p10_last[0].enabled && p10_last[0].destination == Some(9));
    assert!(p10_last[5].selected);
    assert!(!p10_last[6].enabled && p10_last[6].opacity == 0.3);

    // Extreme u32::MAX values do not overflow or panic.
    let pmax = compute_pagination_items(u32::MAX, u32::MAX);
    assert_eq!(
        codes(&pmax),
        vec![
            -1,
            1,
            0,
            i64::from(u32::MAX - 2),
            i64::from(u32::MAX - 1),
            i64::from(u32::MAX),
            -2
        ]
    );
    assert!(!pmax[pmax.len() - 1].enabled);
    assert_eq!(pmax[0].destination, Some(u32::MAX - 1));

    // Out-of-range current_page clamps into 1..=page_count.
    let pclamp = compute_pagination_items(999, 3);
    assert_eq!(codes(&pclamp), vec![-1, 1, 2, 3, -2]);
    assert!(pclamp[3].selected);

    // Labels for Prev/Next/Page.
    assert_eq!(p1[0].kind.format_label(), "‹");
    assert_eq!(p1[2].kind.format_label(), "›");
    assert_eq!(p1[1].kind.format_label(), "1");
}

#[test]
fn footer_geometry_empty_busy_and_total_text_rules() {
    let mut st = OnlineSearchToolbarState::new(SearchPlatform::Kw, SearchCategory::Songs);
    assert!(!st.should_show_footer());

    st.has_query = true;
    assert!(st.should_show_footer());
    st.busy = true;
    st.total_results = Some(42);
    assert_eq!(st.result_count_text(), "搜索中…");

    st.busy = false;
    assert_eq!(st.result_count_text(), "42 条结果");

    st.total_results = Some(0);
    assert_eq!(st.result_count_text(), "0 条结果");

    st.total_results = None;
    st.result_len = 17;
    assert_eq!(st.result_count_text(), "17 条结果");

    // 10 pages, page 5 -> 11 buttons => width 11*28 + 10*2 + 8 = 336px.
    st.current_page = 5;
    st.page_count = 10;
    let f640 = compute_footer_geometry(640.0, &st);
    assert_eq!(f640.height, 166.0);
    assert_eq!(f640.controls_height, 56.0);
    assert_eq!(f640.width, 632.0);
    assert_eq!(f640.pager.width, 336.0);
    assert_eq!(f640.pager.height, 32.0);
    assert_eq!(f640.pager.y, 12.0);
    assert!((f640.pager.x - 148.0).abs() < 1.0e-3);
    assert_eq!(f640.result_count_left, 10.0);
    assert_eq!(f640.result_count_center_y, 28.0);
    assert!((f640.result_count_max_width - 130.0).abs() < 1.0e-3);

    // Collection grid uses 8px side inset each side (width - 16).
    st.category = SearchCategory::Albums;
    let f2560 = compute_footer_geometry(2560.0, &st);
    assert_eq!(f2560.width, 2544.0);
    assert!((f2560.pager.x - (2544.0 - 336.0) * 0.5).abs() < 1.0e-3);

    // Very narrow viewport clamps count max width to 0 rather than negative.
    let f_tiny = compute_footer_geometry(200.0, &st);
    assert_eq!(f_tiny.result_count_max_width, 0.0);
    assert!(f_tiny.width >= 0.0);
}

#[test]
fn palette_tokens_separate_dark_mode_and_canvas_dark() {
    let light = OnlineSearchPalette::for_theme(false, false);
    assert_eq!(light.toolbar_glass_tint_rgb, 0xF2_F4_F6);
    assert_eq!(light.toolbar_glass_tint_rgba, 0xF2_F4_F6_29);
    assert_eq!(light.toolbar_glass_shadow_rgba, 0x00_00_00_0A);
    assert_eq!(light.tab_selected_bg_rgba, 0xF7_F8_FA_D9);
    assert_eq!(light.tab_hover_bg_rgba, 0xFF_FF_FF_18);
    assert_eq!(light.tab_selected_text_rgb, 0x20_26_2B);
    assert_eq!(light.tab_text_rgb, 0x20_26_2B);
    assert_eq!(light.canvas_secondary_rgb, 0x4E_58_64);
    assert_eq!(light.pager_selected_bg_rgba, 0xFF_FF_FF_45);
    assert_eq!(light.pager_hover_bg_rgba, 0xFF_FF_FF_20);
    assert_eq!(light.pager_disabled_opacity, 0.3);

    // Light theme over dark artwork canvas preserves exact QML split:
    // accentColor uses dark_mode (false), textColor uses canvas_dark (true).
    let mixed = OnlineSearchPalette::for_theme(false, true);
    assert_eq!(mixed.toolbar_glass_tint_rgb, 0x20_26_2C);
    assert_eq!(mixed.toolbar_glass_tint_rgba, 0x20_26_2C_1F);
    assert_eq!(mixed.tab_selected_bg_rgba, 0xF7_F8_FA_D9);
    assert_eq!(mixed.tab_selected_text_rgb, 0x20_26_2B);
    assert_eq!(mixed.tab_text_rgb, 0xF9_FB_FF);
    assert_eq!(mixed.canvas_secondary_rgb, 0xD4_DC_E5);

    let dark = OnlineSearchPalette::for_theme(true, true);
    assert_eq!(dark.tab_selected_bg_rgba, 0x43_4F_59_D4);
    assert_eq!(dark.tab_selected_text_rgb, 0xF3_F6_F8);
    assert_eq!(dark.tab_text_rgb, 0xF9_FB_FF);
}

#[test]
fn tab_slide_bezier_and_value_animator_converge_without_idle_frames() {
    assert_eq!(effective_duration_ms(220.0, true, false, false), 220.0);
    assert_eq!(effective_duration_ms(220.0, true, true, false), 158.0);
    assert_eq!(effective_duration_ms(100.0, true, true, false), 72.0);
    assert_eq!(effective_duration_ms(220.0, false, false, false), 0.0);
    assert_eq!(effective_duration_ms(220.0, true, false, true), 0.0);

    assert_eq!(tab_slide_curve(0.0), 0.0);
    assert_eq!(tab_slide_curve(1.0), 1.0);
    let p20 = tab_slide_curve(0.2);
    let mid = tab_slide_curve(0.5);
    let p80 = tab_slide_curve(0.8);
    assert!((p20 - 0.0305).abs() < 1.0e-3, "t=0.2 got {p20}");
    assert!((mid - 0.5960).abs() < 1.0e-3, "t=0.5 got {mid}");
    assert!((p80 - 0.9744).abs() < 1.0e-3, "t=0.8 got {p80}");

    // Tab indicator slide + mid-flight reversal keeps continuous position.
    let mut slide = ValueAnimator::new(0.0, true);
    assert!(!slide.is_animating());
    assert!(slide.set_target(4.0, 0.0, TAB_SLIDE_ANIM_BASE_MS, true, false, false));
    let (v_mid, active) = slide.advance(110.0);
    assert!(active && v_mid > 0.0 && v_mid < 4.0);

    assert!(slide.set_target(1.0, 110.0, TAB_SLIDE_ANIM_BASE_MS, true, false, false));
    let (v_rev, active_rev) = slide.advance(110.0);
    assert!(active_rev && (v_rev - v_mid).abs() < 1.0e-3);

    let (v_done, active_done) = slide.advance(330.0);
    assert!(!active_done && v_done == 1.0 && !slide.is_animating());

    // Reduced motion snaps immediately.
    assert!(!slide.set_target(3.0, 400.0, TAB_SLIDE_ANIM_BASE_MS, true, false, true));
    assert_eq!(slide.value(), 3.0);
    assert!(!slide.is_animating());

    // Linear scale animator for pagination button press (1.0 -> 0.91).
    let mut scale = ValueAnimator::new(1.0, false);
    assert!(scale.set_target(
        PAGER_PRESSED_SCALE,
        0.0,
        PAGER_SCALE_ANIM_BASE_MS,
        true,
        false,
        false
    ));
    let (s_half, s_active) = scale.advance(50.0);
    assert!(s_active && (s_half - 0.955).abs() < 1.0e-3);
    let (s_end, s_done) = scale.advance(100.0);
    assert!(!s_done && (s_end - PAGER_PRESSED_SCALE).abs() < 1.0e-5);
}

#[test]
fn tab_bar_indicator_helper_tracks_visual_index() {
    let mut st = OnlineSearchToolbarState::new(SearchPlatform::Kw, SearchCategory::Songs);
    st.platform = SearchPlatform::Tx;
    let g = compute_toolbars_geometry(800.0, &st);
    assert_eq!(g.platforms.indicator_x_for(0.0), 4.0);
    assert!((g.platforms.indicator_x_for(2.0) - (4.0 + 2.0 * 75.0)).abs() < 1.0e-3);
    assert!((g.platforms.indicator_x_for(f32::NAN) - g.platforms.indicator.x).abs() < 1.0e-3);
    assert!(FONT_FAMILY_WINDOWS == "Microsoft YaHei UI");
    assert!((TAB_SLIDE_BEZIER[0] - 0.77).abs() < 1.0e-6);
    assert!((GLASS_SHADOW_OFFSET_Y - 1.0).abs() < 1.0e-6);
    assert!((TAB_CELL_RADIUS - 14.0).abs() < 1.0e-6);
    assert!((TAB_LABEL_H_PADDING - 6.0).abs() < 1.0e-6);
    assert!((TAB_FONT_SIZE - 13.0).abs() < 1.0e-6);
    assert!((TOOLBAR_RADIUS - 18.0).abs() < 1.0e-6);
    assert!((TOOLBAR_MIN_GAP - 14.0).abs() < 1.0e-6);
    assert!((PAGER_RADIUS - 16.0).abs() < 1.0e-6);
    assert!((PAGER_V_PADDING - 2.0).abs() < 1.0e-6);
    assert!((PAGER_BUTTON_RADIUS - 14.0).abs() < 1.0e-6);
    assert!((FOOTER_RESULT_FONT_SIZE - 11.0).abs() < 1.0e-6);
    assert!((FOOTER_PLAYER_CLEARANCE - 110.0).abs() < 1.0e-6);
    assert!((TAB_COLOR_ANIM_BASE_MS - 150.0).abs() < 1.0e-6);
    assert!((BRIGHT_MOTION_SCALE - 0.72).abs() < 1.0e-6);
    assert_eq!(st.palette().dark_mode, false);
    assert_eq!(st.palette().canvas_dark, false);
    assert_eq!(st.effective_page_count(), 1);
    assert_eq!(st.effective_current_page(), 1);
    assert!(st.motion_active());
    assert_eq!(st.name_style, PlatformNameStyle::Alias);
}

#[test]
fn original_locale_is_independent_of_name_style_and_busy_state() {
    let labels = |style| SearchPlatform::visible(true).iter()
        .map(|p| p.label(style, SearchLocale::English)).collect::<Vec<_>>();
    assert_eq!(labels(PlatformNameStyle::Original), ["Kuwo", "Kugou", "QQ", "NetEase", "Migu", "Bilibili"]);
    assert_eq!(labels(PlatformNameStyle::Alias), ["Wo", "Gou", "Qiu", "Yun", "Mi", "Bilibili"]);
    assert_eq!(SearchCategory::visible(false).iter().map(|c| c.label(SearchLocale::English)).collect::<Vec<_>>(),
        ["Tracks", "Playlists", "Albums"]);
    let mut st = OnlineSearchToolbarState::default();
    st.locale = SearchLocale::English;
    st.busy = true;
    assert_eq!(st.result_count_text(), "Searching…");
    st.busy = false;
    assert_eq!(st.result_count_text(), "0 results");
    st.total_results = Some(13);
    assert_eq!(st.result_count_text(), "13 results");
    st.locale = SearchLocale::Chinese;
    assert_eq!(st.result_count_text(), "13 条结果");
}

#[test]
fn stale_page_buttons_and_empty_queries_cannot_dispatch() {
    let mut st = OnlineSearchToolbarState::default();
    st.current_page = 2;
    st.page_count = 10;
    let previous = compute_pagination_items(2, 10)[0];
    assert_eq!(st.resolve_page_click(previous), None);
    st.has_query = true;
    assert_eq!(st.resolve_page_click(previous), Some(1));
    st.current_page = 4;
    assert_eq!(st.resolve_page_click(previous), None);
    st.page_count = 0;
    let button = compute_pagination_items(1, 0)[1];
    assert_eq!(st.resolve_page_click(button), None);
}
