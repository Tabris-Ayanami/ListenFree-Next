use super::*;

fn approx_eq_f32(a: f32, b: f32, tol: f32) {
    assert!(
        (a - b).abs() <= tol,
        "expected {a} ≈ {b} (diff {}, tol {tol})",
        (a - b).abs()
    );
}

fn approx_eq_f64(a: f64, b: f64, tol: f64) {
    assert!(
        (a - b).abs() <= tol,
        "expected {a} ≈ {b} (diff {}, tol {tol})",
        (a - b).abs()
    );
}

#[test]
fn original_keys_defaults_and_parsers_match_schema_and_qml() {
    assert_eq!(KEY_LYRICS_ALIGNMENT, "lyrics.alignment");
    assert_eq!(KEY_LYRICS_CURRENT_LINE_ANCHOR, "lyrics.currentLineAnchor");
    assert_eq!(
        KEY_LYRICS_CURRENT_LINE_SCALE,
        "lyrics.currentLineScaleEnabled"
    );
    assert_eq!(KEY_LYRICS_INACTIVE_BLUR, "lyrics.inactiveBlurEnabled");
    assert_eq!(KEY_LYRICS_SPRING_SCROLLING, "lyrics.springScrollingEnabled");

    let defaults = LyricPresentationSettings::default();
    assert_eq!(defaults.alignment, LyricAlignment::Center);
    assert_eq!(defaults.current_line_anchor, LyricLineAnchor::Center);
    assert_eq!(defaults.anchor_ratio(), 0.50);
    assert!(defaults.current_line_scale_enabled);
    assert!(defaults.inactive_blur_enabled);
    assert!(defaults.spring_scrolling_enabled);

    assert_eq!(
        LyricAlignment::ALL,
        [
            LyricAlignment::Left,
            LyricAlignment::Center,
            LyricAlignment::Right
        ]
    );
    assert_eq!(
        LyricLineAnchor::ALL,
        [
            LyricLineAnchor::Center,
            LyricLineAnchor::Upper,
            LyricLineAnchor::Lower
        ]
    );

    // Strict parser enforces exact settings_schema.h casing.
    assert_eq!(
        LyricAlignment::parse_strict("Left"),
        Some(LyricAlignment::Left)
    );
    assert_eq!(
        LyricAlignment::parse_strict("Center"),
        Some(LyricAlignment::Center)
    );
    assert_eq!(
        LyricAlignment::parse_strict("Right"),
        Some(LyricAlignment::Right)
    );
    assert_eq!(LyricAlignment::parse_strict("left"), None);
    assert_eq!(LyricAlignment::parse_strict("Justify"), None);
    assert_eq!(LyricAlignment::parse_strict(""), None);

    assert_eq!(
        LyricLineAnchor::parse_strict("Center"),
        Some(LyricLineAnchor::Center)
    );
    assert_eq!(
        LyricLineAnchor::parse_strict("Upper"),
        Some(LyricLineAnchor::Upper)
    );
    assert_eq!(
        LyricLineAnchor::parse_strict("Lower"),
        Some(LyricLineAnchor::Lower)
    );
    assert_eq!(LyricLineAnchor::parse_strict("upper"), None);
    assert_eq!(LyricLineAnchor::parse_strict("Top"), None);

    // Lossy parser mirrors LyricsPanel.qml toLowerCase() fallbacks.
    assert_eq!(LyricAlignment::parse_lossy(" left "), LyricAlignment::Left);
    assert_eq!(LyricAlignment::parse_lossy("RIGHT"), LyricAlignment::Right);
    assert_eq!(
        LyricAlignment::parse_lossy("unknown"),
        LyricAlignment::Center
    );
    assert_eq!(LyricAlignment::parse_lossy(""), LyricAlignment::Center);

    assert_eq!(
        LyricLineAnchor::parse_lossy(" UPPER "),
        LyricLineAnchor::Upper
    );
    assert_eq!(
        LyricLineAnchor::parse_lossy("lower"),
        LyricLineAnchor::Lower
    );
    assert_eq!(
        LyricLineAnchor::parse_lossy("middle"),
        LyricLineAnchor::Center
    );
    assert_eq!(LyricLineAnchor::parse_lossy(""), LyricLineAnchor::Center);
}

#[test]
fn three_anchor_ratios_and_alignment_offsets_handle_edges_and_nan() {
    assert_eq!(LyricLineAnchor::Upper.ratio(), 0.30);
    assert_eq!(LyricLineAnchor::Center.ratio(), 0.50);
    assert_eq!(LyricLineAnchor::Lower.ratio(), 0.70);

    assert_eq!(LyricAlignment::Left.transform_origin_x_ratio(), 0.0);
    assert_eq!(LyricAlignment::Center.transform_origin_x_ratio(), 0.5);
    assert_eq!(LyricAlignment::Right.transform_origin_x_ratio(), 1.0);

    assert_eq!(LyricAlignment::Left.offset_in_container(500.0, 200.0), 0.0);
    assert_eq!(
        LyricAlignment::Center.offset_in_container(500.0, 200.0),
        150.0
    );
    assert_eq!(
        LyricAlignment::Right.offset_in_container(500.0, 200.0),
        300.0
    );
    // Content wider than container clamps free space to zero.
    assert_eq!(
        LyricAlignment::Center.offset_in_container(100.0, 240.0),
        0.0
    );
    assert_eq!(LyricAlignment::Right.offset_in_container(100.0, 240.0), 0.0);
    // Non-finite and negative dimensions sanitize cleanly.
    for &(c, w) in &[
        (f32::NAN, 100.0),
        (500.0, f32::NAN),
        (f32::INFINITY, 100.0),
        (-50.0, 20.0),
        (200.0, -30.0),
    ] {
        for align in LyricAlignment::ALL {
            let off = align.offset_in_container(c, w);
            assert!(
                off.is_finite() && off >= 0.0,
                "bad offset {off} for ({c}, {w})"
            );
        }
    }
    assert_eq!(
        LyricAlignment::Right.offset_in_container(200.0, -30.0),
        200.0
    );
    assert_eq!(
        LyricAlignment::Center.offset_in_container(200.0, f32::NAN),
        100.0
    );
}

#[test]
fn current_line_emphasis_covers_playing_paused_disabled_and_motion_gates() {
    let base = LyricEmphasisInput {
        scale_enabled: true,
        playing: true,
        is_current: false,
        alignment: LyricAlignment::Left,
        animation_active: true,
        ui_motion_enabled: true,
        system_reduced_motion: false,
        near_viewport: true,
    };

    // Playing + non-current + emphasis enabled -> 97%, Left origin, spring enabled.
    let inactive = resolve_current_line_emphasis(base);
    approx_eq_f32(inactive.scale_target, 0.97, 1e-6);
    assert_eq!(inactive.scale_target_percent, 97.0);
    assert_eq!(inactive.transform_origin_x_ratio, 0.0);
    assert_eq!(inactive.primary_font_weight, 600);
    assert_eq!(inactive.secondary_font_weight, 400);
    assert!(inactive.scale_spring_enabled);
    assert_eq!(inactive.scale_spring.mass, 2.0);
    assert_eq!(inactive.scale_spring.stiffness, 100.0);
    assert_eq!(inactive.scale_spring.damping, 25.0);

    // Current line -> 100%.
    let current = resolve_current_line_emphasis(LyricEmphasisInput {
        is_current: true,
        alignment: LyricAlignment::Right,
        ..base
    });
    assert_eq!(current.scale_target, 1.0);
    assert_eq!(current.scale_target_percent, 100.0);
    assert_eq!(current.transform_origin_x_ratio, 1.0);

    // Paused -> 100% even for non-current lines.
    let paused = resolve_current_line_emphasis(LyricEmphasisInput {
        playing: false,
        alignment: LyricAlignment::Center,
        ..base
    });
    assert_eq!(paused.scale_target, 1.0);
    assert_eq!(paused.transform_origin_x_ratio, 0.5);

    // Emphasis disabled -> 100%.
    let disabled = resolve_current_line_emphasis(LyricEmphasisInput {
        scale_enabled: false,
        ..base
    });
    assert_eq!(disabled.scale_target, 1.0);
    assert_eq!(disabled.scale_target_percent, 100.0);

    // Motion / visibility gates disable scale spring without changing target.
    for (anim, ui_motion, reduced, near) in [
        (false, true, false, true),
        (true, false, false, true),
        (true, true, true, true),
        (true, true, false, false),
    ] {
        let state = resolve_current_line_emphasis(LyricEmphasisInput {
            animation_active: anim,
            ui_motion_enabled: ui_motion,
            system_reduced_motion: reduced,
            near_viewport: near,
            ..base
        });
        assert!(!state.scale_spring_enabled);
        approx_eq_f32(state.scale_target, 0.97, 1e-6);
    }
}

#[test]
fn inactive_blur_descriptors_match_qml_conditions_without_rendering() {
    let base = LyricInactiveBlurInput {
        inactive_blur_enabled: true,
        row_index: 4,
        focus_line_index: Some(3),
        panel_width: 1200.0,
        touch_browsing: false,
        panel_visible: true,
        animation_active: true,
        ui_motion_enabled: true,
        system_reduced_motion: false,
        near_viewport: true,
    };

    // Row right after focus (index 4 vs 3): (1 + 1) * 1.0 / 8 = 0.25 (2.0 px).
    let next_row = evaluate_inactive_blur(base);
    approx_eq_f32(next_row.normalized_amount, 2.0 / 8.0, 1e-6);
    approx_eq_f32(next_row.radius_px, 2.0, 1e-6);
    assert_eq!(next_row.max_radius_px, 8.0);
    assert!(next_row.layer_enabled);
    assert_eq!(next_row.transition_duration_ms, 400);
    assert_eq!(next_row.transition_easing, LyricBlurEasing::Linear);

    // Row right before focus (index 2 vs 3): (1 + 2) * 1.0 / 8 = 0.375 (3.0 px).
    let prev_row = evaluate_inactive_blur(LyricInactiveBlurInput {
        row_index: 2,
        ..base
    });
    approx_eq_f32(prev_row.normalized_amount, 3.0 / 8.0, 1e-6);
    approx_eq_f32(prev_row.radius_px, 3.0, 1e-6);

    // Far row caps at 5 / 8.
    let far_row = evaluate_inactive_blur(LyricInactiveBlurInput {
        row_index: 20,
        ..base
    });
    approx_eq_f32(far_row.normalized_amount, 5.0 / 8.0, 1e-6);
    approx_eq_f32(far_row.radius_px, 5.0, 1e-6);

    // Compact width <= 1024 scales by 0.8.
    let compact = evaluate_inactive_blur(LyricInactiveBlurInput {
        panel_width: 1024.0,
        ..base
    });
    approx_eq_f32(compact.normalized_amount, (2.0 * 0.8) / 8.0, 1e-6);

    // Non-finite panel width falls back to factor 1.0.
    let nan_width = evaluate_inactive_blur(LyricInactiveBlurInput {
        panel_width: f32::NAN,
        ..base
    });
    approx_eq_f32(nan_width.normalized_amount, 2.0 / 8.0, 1e-6);

    // Negative panel width falls back to factor 1.0.
    let neg_width = evaluate_inactive_blur(LyricInactiveBlurInput {
        panel_width: -10.0,
        ..base
    });
    approx_eq_f32(neg_width.normalized_amount, 2.0 / 8.0, 1e-6);

    // Current line clears blur and uses 180ms OutCubic.
    let current = evaluate_inactive_blur(LyricInactiveBlurInput {
        row_index: 3,
        ..base
    });
    assert_eq!(current.normalized_amount, 0.0);
    assert!(!current.layer_enabled);
    assert_eq!(current.transition_duration_ms, 180);
    assert_eq!(current.transition_easing, LyricBlurEasing::OutCubic);

    // Touch browsing or setting disabled clears blur and disables layer.
    assert_eq!(
        evaluate_inactive_blur(LyricInactiveBlurInput {
            touch_browsing: true,
            ..base
        })
        .normalized_amount,
        0.0
    );
    assert!(
        !evaluate_inactive_blur(LyricInactiveBlurInput {
            inactive_blur_enabled: false,
            ..base
        })
        .layer_enabled
    );

    // Hidden / inactive / off-viewport release the blur layer while preserving target amount.
    for (visible, active, near) in [
        (false, true, true),
        (true, false, true),
        (true, true, false),
    ] {
        let intent = evaluate_inactive_blur(LyricInactiveBlurInput {
            panel_visible: visible,
            animation_active: active,
            near_viewport: near,
            ..base
        });
        assert!(!intent.layer_enabled);
        approx_eq_f32(intent.normalized_amount, 2.0 / 8.0, 1e-6);
    }

    // Reduced motion or UI animations off zero transition duration.
    assert_eq!(
        evaluate_inactive_blur(LyricInactiveBlurInput {
            ui_motion_enabled: false,
            ..base
        })
        .transition_duration_ms,
        0
    );
    assert_eq!(
        evaluate_inactive_blur(LyricInactiveBlurInput {
            system_reduced_motion: true,
            ..base
        })
        .transition_duration_ms,
        0
    );

    // focus_line_index == None matches QML -1 (`index + 2`).
    let no_focus = evaluate_inactive_blur(LyricInactiveBlurInput {
        row_index: 1,
        focus_line_index: None,
        ..base
    });
    approx_eq_f32(no_focus.normalized_amount, 3.0 / 8.0, 1e-6);
}

#[test]
fn scroll_plan_and_coalescing_cover_motion_seek_browsing_and_no_viewport() {
    use LyricLayoutReason::*;

    // Coalescing matches LyricsPanel.qml:136–143 & tst_classic_lyrics.qml:409–411.
    assert_eq!(coalesce_layout_reason(Playback, Geometry), Playback);
    assert_eq!(coalesce_layout_reason(Seek, Geometry), Seek);
    assert_eq!(coalesce_layout_reason(Seek, Playback), Seek);
    assert_eq!(coalesce_layout_reason(Geometry, Playback), Playback);
    assert_eq!(coalesce_layout_reason(Playback, Seek), Seek);
    assert_eq!(coalesce_layout_reason(Geometry, Wheel), Wheel);

    let base = LyricScrollInput {
        current_line_index: Some(3),
        line_count: 20,
        viewport_height: 580.0,
        anchor: LyricLineAnchor::Upper,
        dragging: false,
        flicking: false,
        browsing: false,
        current_line_realized: true,
        requested_reason: Playback,
        spring_scrolling_enabled: true,
        ui_motion_enabled: true,
        system_reduced_motion: false,
        animation_active: true,
    };

    // Normal realized playback move uses anchor ratio 0.30 with spring + stagger.
    assert_eq!(
        plan_lyric_scroll(base),
        LyricScrollPlan::Position {
            anchor_ratio: 0.30,
            resolved_reason: Playback,
            use_instant_range_jump: false,
            spring_enabled: true,
            stagger_enabled: true,
        }
    );

    // No current line / out of bounds.
    assert_eq!(
        plan_lyric_scroll(LyricScrollInput {
            current_line_index: None,
            ..base
        }),
        LyricScrollPlan::Skip(LyricScrollSkipReason::NoCurrentLine)
    );
    assert_eq!(
        plan_lyric_scroll(LyricScrollInput {
            current_line_index: Some(20),
            ..base
        }),
        LyricScrollPlan::Skip(LyricScrollSkipReason::NoCurrentLine)
    );

    // Zero / negative / NaN / infinite viewport.
    for vh in [0.0, -10.0, f32::NAN, f32::INFINITY] {
        assert_eq!(
            plan_lyric_scroll(LyricScrollInput {
                viewport_height: vh,
                ..base
            }),
            LyricScrollPlan::Skip(LyricScrollSkipReason::NoViewport)
        );
    }

    // User browsing / dragging / flicking suspends programmatic reposition.
    for (drag, flick, browse) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        assert_eq!(
            plan_lyric_scroll(LyricScrollInput {
                dragging: drag,
                flicking: flick,
                browsing: browse,
                ..base
            }),
            LyricScrollPlan::Skip(LyricScrollSkipReason::UserInteracting)
        );
    }

    // Distant unrealized target upgrades to Snap and suppresses spring & stagger.
    assert_eq!(
        plan_lyric_scroll(LyricScrollInput {
            current_line_realized: false,
            anchor: LyricLineAnchor::Lower,
            ..base
        }),
        LyricScrollPlan::Position {
            anchor_ratio: 0.70,
            resolved_reason: Snap,
            use_instant_range_jump: true,
            spring_enabled: false,
            stagger_enabled: false,
        }
    );

    // Geometry, Seek, and Wheel keep spring enabled without stagger.
    for reason in [Geometry, Seek, Wheel] {
        assert_eq!(
            plan_lyric_scroll(LyricScrollInput {
                requested_reason: reason,
                anchor: LyricLineAnchor::Center,
                ..base
            }),
            LyricScrollPlan::Position {
                anchor_ratio: 0.50,
                resolved_reason: reason,
                use_instant_range_jump: false,
                spring_enabled: true,
                stagger_enabled: false,
            }
        );
    }

    // Continuous drag/pixel wheel disables spring and stagger.
    assert_eq!(
        plan_lyric_scroll(LyricScrollInput {
            requested_reason: Continuous,
            ..base
        }),
        LyricScrollPlan::Position {
            anchor_ratio: 0.50 - 0.20,
            resolved_reason: Continuous,
            use_instant_range_jump: false,
            spring_enabled: false,
            stagger_enabled: false,
        }
    );

    // Spring setting off, UI animations off, reduced motion, or inactive page disable spring.
    for (spring_on, ui_motion, reduced, active) in [
        (false, true, false, true),
        (true, false, false, true),
        (true, true, true, true),
        (true, true, false, false),
    ] {
        assert_eq!(
            plan_lyric_scroll(LyricScrollInput {
                spring_scrolling_enabled: spring_on,
                ui_motion_enabled: ui_motion,
                system_reduced_motion: reduced,
                animation_active: active,
                ..base
            }),
            LyricScrollPlan::Position {
                anchor_ratio: 0.30,
                resolved_reason: Playback,
                use_instant_range_jump: false,
                spring_enabled: false,
                stagger_enabled: false,
            }
        );
    }
}

#[test]
fn row_motion_stagger_spring_params_and_solver_match_qml_and_high_refresh() {
    // Stagger matches LyricsPanel.qml:205–213.
    assert_eq!(compute_row_stagger_delay_ms(2, Some(4), 2), 0.0);
    assert_eq!(compute_row_stagger_delay_ms(2, Some(4), 1), 0.0);
    assert_eq!(compute_row_stagger_delay_ms(2, Some(4), 3), 50.0);
    assert_eq!(compute_row_stagger_delay_ms(2, Some(4), 4), 100.0);
    approx_eq_f64(
        compute_row_stagger_delay_ms(2, Some(4), 5),
        100.0 + 50.0,
        1e-9,
    );
    approx_eq_f64(
        compute_row_stagger_delay_ms(2, Some(4), 6),
        100.0 + 50.0 + 50.0 / 1.05,
        1e-9,
    );
    // Focus None (-1 in QML) decays every step from first_visible_line.
    approx_eq_f64(
        compute_row_stagger_delay_ms(0, None, 2),
        50.0 + 50.0 / 1.05,
        1e-9,
    );
    // Pathological huge delta stays finite and bounded.
    let huge = compute_row_stagger_delay_ms(0, Some(0), usize::MAX);
    assert!(huge.is_finite() && huge < 1100.0);

    let row_base = LyricRowMotionInput {
        ready: true,
        near_viewport: true,
        list_moving: false,
        animation_active: true,
        spring_scrolling_enabled: true,
        ui_motion_enabled: true,
        system_reduced_motion: false,
        layout_reason: LyricLayoutReason::Playback,
        row_index: 5,
        first_visible_line: 2,
        focus_line_index: Some(4),
    };
    let staggered = resolve_row_motion(row_base);
    assert_eq!(staggered.mode, LyricRowMotionMode::SpringStaggered);
    assert!(staggered.spring_enabled);
    assert_eq!(staggered.stagger_delay_ms, 150.0);

    let wheel = resolve_row_motion(LyricRowMotionInput {
        layout_reason: LyricLayoutReason::Wheel,
        ..row_base
    });
    assert_eq!(wheel.mode, LyricRowMotionMode::SpringImmediate);
    assert!(wheel.spring_enabled);
    assert_eq!(wheel.stagger_delay_ms, 0.0);

    for (ready, near, moving) in [
        (false, true, false),
        (true, false, false),
        (true, true, true),
    ] {
        let plan = resolve_row_motion(LyricRowMotionInput {
            ready,
            near_viewport: near,
            list_moving: moving,
            ..row_base
        });
        assert_eq!(plan.mode, LyricRowMotionMode::SnapImmediate);
        assert!(!plan.spring_enabled);
        assert_eq!(plan.stagger_delay_ms, 0.0);
    }

    // Line spring parameters match tst_classic_lyrics.qml:139–152.
    let p100 = compute_line_spring_params(LyricLineSpringInput {
        seeking: false,
        current_line_time_ms: Some(100.0),
        previous_line_time_ms: Some(0.0),
        is_last_line: false,
        last_word_end_ms: None,
        render_position_ms: 0.0,
    });
    approx_eq_f64(p100.stiffness, 220.0, 1e-9);
    approx_eq_f64(p100.damping, 2.2 * 220.0_f64.sqrt(), 1e-9);
    assert_eq!(p100.mass, 0.9);

    let p400 = compute_line_spring_params(LyricLineSpringInput {
        seeking: false,
        current_line_time_ms: Some(400.0),
        previous_line_time_ms: Some(0.0),
        is_last_line: false,
        last_word_end_ms: None,
        render_position_ms: 0.0,
    });
    assert!(p400.stiffness > 170.0 && p400.stiffness < 220.0);

    let p800 = compute_line_spring_params(LyricLineSpringInput {
        seeking: false,
        current_line_time_ms: Some(800.0),
        previous_line_time_ms: Some(0.0),
        is_last_line: false,
        last_word_end_ms: None,
        render_position_ms: 0.0,
    });
    approx_eq_f64(p800.stiffness, 170.0, 1e-9);
    approx_eq_f64(p800.damping, 2.2 * 170.0_f64.sqrt(), 1e-9);

    // Seek, missing previous line, invalid/NaN/non-positive gap fall back to (90, 15, 0.9).
    for input in [
        LyricLineSpringInput {
            seeking: true,
            current_line_time_ms: Some(400.0),
            previous_line_time_ms: Some(0.0),
            is_last_line: false,
            last_word_end_ms: None,
            render_position_ms: 0.0,
        },
        LyricLineSpringInput {
            seeking: false,
            current_line_time_ms: Some(400.0),
            previous_line_time_ms: None,
            is_last_line: false,
            last_word_end_ms: None,
            render_position_ms: 0.0,
        },
        LyricLineSpringInput {
            seeking: false,
            current_line_time_ms: Some(f64::NAN),
            previous_line_time_ms: Some(0.0),
            is_last_line: false,
            last_word_end_ms: None,
            render_position_ms: 0.0,
        },
        LyricLineSpringInput {
            seeking: false,
            current_line_time_ms: Some(200.0),
            previous_line_time_ms: Some(200.0),
            is_last_line: false,
            last_word_end_ms: None,
            render_position_ms: 0.0,
        },
    ] {
        assert_eq!(
            compute_line_spring_params(input),
            LyricSpringParams::LINE_SEEK
        );
    }

    // Completed tail line uses (140, 22, 0.9).
    assert_eq!(
        compute_line_spring_params(LyricLineSpringInput {
            seeking: false,
            current_line_time_ms: Some(5000.0),
            previous_line_time_ms: Some(4500.0),
            is_last_line: true,
            last_word_end_ms: Some(6000.0),
            render_position_ms: 6000.0,
        }),
        LyricSpringParams::LINE_TAIL
    );

    // Analytic spring solver is refresh-rate independent (60 Hz vs 165 Hz), preserves
    // velocity on retarget, ignores NaN, and settles cleanly with 0 idle ticks.
    fn run_at_step(step_s: f64, total_s: f64) -> f64 {
        let mut s = LyricSpringState::new(LyricSpringParams::LINE_SEEK, true);
        s.retarget(0.0, LyricSpringParams::LINE_SEEK);
        let p = compute_line_spring_params(LyricLineSpringInput {
            seeking: false,
            current_line_time_ms: Some(800.0),
            previous_line_time_ms: Some(0.0),
            is_last_line: false,
            last_word_end_ms: None,
            render_position_ms: 0.0,
        });
        s.retarget(100.0, p);
        let mut t = 0.0;
        while t + step_s < total_s {
            s.advance(step_s);
            t += step_s;
        }
        s.advance(total_s - t);
        s.value()
    }

    let at_60hz = run_at_step(1.0 / 60.0, 0.24);
    let at_165hz = run_at_step(1.0 / 165.0, 0.24);
    approx_eq_f64(at_60hz, at_165hz, 1e-4);

    // Underdamped branch check (LINE_SEEK: k/m = 100, a = 15/1.8 = 8.333, w2 > a^2).
    let mut s = LyricSpringState::new(LyricSpringParams::LINE_SEEK, true);
    s.retarget(0.0, LyricSpringParams::LINE_SEEK);
    assert!(!s.running());
    assert!(!s.advance(0.016));
    s.retarget(100.0, LyricSpringParams::LINE_SEEK);
    assert!(s.running());
    s.retarget(f64::NAN, LyricSpringParams::LINE_SEEK);
    assert_eq!(s.target(), 100.0);
    s.advance(0.12);
    let mid_val = s.value();
    assert!(mid_val > 0.0 && mid_val < 110.0);
    s.retarget(180.0, p100);
    assert_eq!(s.value(), mid_val);
    assert!(s.velocity() > 0.0);
    s.advance(0.006);
    assert!(s.value() > mid_val);
    s.set_enabled(false);
    assert_eq!(s.value(), 180.0);
    assert_eq!(s.velocity(), 0.0);
    assert!(!s.running());
    assert!(!s.advance(0.016));
}

#[test]
fn wrapped_word_flow_aligns_each_line_across_window_widths_without_estimation() {
    // Mirrors tst_classic_lyrics.qml:279–299 using real measured token advances.
    let advances = [60.0_f32, 50.0, 70.0, 40.0, 55.0]; // sum = 275.0
    let mut lines = Vec::new();

    // Wide window: single line (flow_width = 276.0 inside 600.0 block).
    let wide_box =
        wrap_word_flow_lines_into(600.0, 275.0, LyricAlignment::Center, &advances, &mut lines);
    assert_eq!(
        wide_box,
        WordFlowBox {
            width: 276.0,
            offset_x: 162.0
        }
    );
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].token_start, 0);
    assert_eq!(lines[0].token_end, 5);
    assert_eq!(lines[0].used_width, 275.0);
    assert_eq!(lines[0].free_width, 1.0);
    approx_eq_f32(lines[0].line_offset_x, 0.5, 1e-5);
    approx_eq_f32(lines[0].total_offset_x, 162.5, 1e-5);

    // Left / Right single-line placement in wide window.
    let left_box =
        wrap_word_flow_lines_into(600.0, 275.0, LyricAlignment::Left, &advances, &mut lines);
    assert_eq!(left_box.offset_x, 0.0);
    assert_eq!(lines[0].total_offset_x, 0.0);

    let right_box =
        wrap_word_flow_lines_into(600.0, 275.0, LyricAlignment::Right, &advances, &mut lines);
    assert_eq!(right_box.offset_x, 324.0);
    assert_eq!(lines[0].line_offset_x, 1.0);
    assert_eq!(lines[0].total_offset_x, 325.0);

    // Narrow 260px panel -> primaryBlock width = 260 - 36 = 224px; wraps into 2 lines.
    let block_w = primary_block_width(260.0);
    assert_eq!(block_w, 224.0);
    let narrow_center = wrap_word_flow_lines_into(
        block_w,
        275.0,
        LyricAlignment::Center,
        &advances,
        &mut lines,
    );
    assert_eq!(
        narrow_center,
        WordFlowBox {
            width: 224.0,
            offset_x: 0.0
        }
    );
    assert_eq!(lines.len(), 2);
    assert_eq!((lines[0].token_start, lines[0].token_end), (0, 4));
    assert_eq!(lines[0].used_width, 220.0);
    approx_eq_f32(lines[0].line_offset_x, 2.0, 1e-5);
    assert_eq!((lines[1].token_start, lines[1].token_end), (4, 5));
    assert_eq!(lines[1].used_width, 55.0);
    approx_eq_f32(lines[1].line_offset_x, 84.5, 1e-5);

    // Left clears all line offsets to 0.
    wrap_word_flow_lines_into(block_w, 275.0, LyricAlignment::Left, &advances, &mut lines);
    assert!(
        lines
            .iter()
            .all(|l| l.line_offset_x == 0.0 && l.total_offset_x == 0.0)
    );

    // Right aligns each wrapped line independently to flow_width right edge.
    wrap_word_flow_lines_into(block_w, 275.0, LyricAlignment::Right, &advances, &mut lines);
    approx_eq_f32(lines[0].line_offset_x, 4.0, 1e-5);
    approx_eq_f32(lines[1].line_offset_x, 169.0, 1e-5);

    // Oversized single token clamps to flow_width without panicking.
    let oversized = [300.0_f32, 40.0];
    wrap_word_flow_lines_into(200.0, 340.0, LyricAlignment::Center, &oversized, &mut lines);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].used_width, 200.0);
    assert_eq!(lines[0].free_width, 0.0);
    assert_eq!(lines[0].line_offset_x, 0.0);
    assert_eq!(lines[1].used_width, 40.0);
    approx_eq_f32(lines[1].line_offset_x, 80.0, 1e-5);

    // Missing / NaN single-line advance falls back to sum of real token advances.
    let fallback_box = wrap_word_flow_lines_into(
        600.0,
        f32::NAN,
        LyricAlignment::Center,
        &advances,
        &mut lines,
    );
    assert_eq!(fallback_box.width, 276.0);
    assert_eq!(lines.len(), 1);

    // Empty tokens and zero/negative/NaN block width produce finite, empty/zero outputs.
    assert_eq!(
        wrap_word_flow_lines_into(400.0, 0.0, LyricAlignment::Center, &[], &mut lines),
        WordFlowBox {
            width: 0.0,
            offset_x: 0.0
        }
    );
    assert!(lines.is_empty());
    assert_eq!(
        wrap_word_flow_lines_into(
            f32::NAN,
            120.0,
            LyricAlignment::Right,
            &advances,
            &mut lines
        ),
        WordFlowBox {
            width: 0.0,
            offset_x: 0.0
        }
    );
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].used_width, 0.0);
    assert_eq!(lines[0].line_offset_x, 0.0);
}

#[test]
fn positioned_word_lines_post_align_matches_qml_flow_semantics() {
    let tokens = [
        PositionedWordToken {
            x: 0.0,
            y: 0.0,
            width: 60.0,
        },
        PositionedWordToken {
            x: 60.0,
            y: 0.0,
            width: 140.0,
        },
        PositionedWordToken {
            x: 0.0,
            y: 36.0,
            width: 80.0,
        },
        PositionedWordToken {
            x: 0.0,
            y: f32::NAN,
            width: 50.0,
        },
    ];
    let mut offsets = Vec::new();
    let mut scratch = Vec::new();

    align_positioned_word_lines_into(
        240.0,
        LyricAlignment::Center,
        &tokens,
        &mut offsets,
        &mut scratch,
    );
    assert_eq!(offsets.len(), 4);
    approx_eq_f32(offsets[0], 20.0, 1e-5);
    approx_eq_f32(offsets[1], 20.0, 1e-5);
    approx_eq_f32(offsets[2], 80.0, 1e-5);
    assert_eq!(offsets[3], 0.0);

    align_positioned_word_lines_into(
        240.0,
        LyricAlignment::Right,
        &tokens,
        &mut offsets,
        &mut scratch,
    );
    approx_eq_f32(offsets[0], 40.0, 1e-5);
    approx_eq_f32(offsets[1], 40.0, 1e-5);
    approx_eq_f32(offsets[2], 160.0, 1e-5);
    assert_eq!(offsets[3], 0.0);

    align_positioned_word_lines_into(
        240.0,
        LyricAlignment::Left,
        &tokens,
        &mut offsets,
        &mut scratch,
    );
    assert_eq!(offsets, vec![0.0, 0.0, 0.0, 0.0]);

    // Empty input clears reused buffers.
    align_positioned_word_lines_into(
        240.0,
        LyricAlignment::Center,
        &[],
        &mut offsets,
        &mut scratch,
    );
    assert!(offsets.is_empty());
    assert!(scratch.is_empty());
}

#[test]
fn spring_settle_critically_damped_breakpoint_and_zero_alloc_callback_edges() {
    // Critically damped / overdamped branch (w2 = 50, a = 7.5 => a^2 = 56.25 >= 50)
    // settles monotonically and stops emitting updates (0 idle ticks).
    let overdamped = LyricSpringParams {
        stiffness: 100.0,
        damping: 30.0,
        mass: 2.0,
    };
    let mut s = LyricSpringState::new(overdamped, true);
    s.retarget(0.0, overdamped);
    s.retarget(100.0, overdamped);
    let mut last = s.value();
    let mut ticks = 0usize;
    while s.advance(1.0 / 165.0) {
        assert!(
            s.value() >= last - 1e-9,
            "overdamped spring should not reverse"
        );
        last = s.value();
        ticks += 1;
        assert!(ticks < 1000, "spring failed to settle");
    }
    assert!(!s.running());
    assert_eq!(s.value(), 100.0);
    assert_eq!(s.velocity(), 0.0);
    assert!(!s.advance(1.0 / 165.0));

    // Non-positive / non-finite dt leaves active spring untouched.
    s.retarget(97.0, LyricSpringParams::SCALE_DEFAULT);
    assert!(!s.advance(0.0));
    assert!(!s.advance(-0.01));
    assert!(!s.advance(f64::NAN));
    assert!(s.running());

    // Inactive blur compact breakpoint: 1024.0 -> 0.8 factor, 1024.1 -> 1.0 factor.
    let blur_base = LyricInactiveBlurInput {
        inactive_blur_enabled: true,
        row_index: 5,
        focus_line_index: Some(3),
        panel_width: 1024.0,
        touch_browsing: false,
        panel_visible: true,
        animation_active: true,
        ui_motion_enabled: true,
        system_reduced_motion: false,
        near_viewport: true,
    };
    approx_eq_f32(
        evaluate_inactive_blur(blur_base).normalized_amount,
        (3.0 * 0.8) / 8.0,
        1e-6,
    );
    approx_eq_f32(
        evaluate_inactive_blur(LyricInactiveBlurInput {
            panel_width: 1024.1,
            ..blur_base
        })
        .normalized_amount,
        3.0 / 8.0,
        1e-6,
    );

    // Zero-alloc callback wrapper on custom shaped token structs across 3 wrapped lines.
    struct ShapedToken {
        advance: f32,
    }
    let shaped = [
        ShapedToken { advance: 90.0 },
        ShapedToken { advance: 80.0 },
        ShapedToken { advance: 110.0 },
        ShapedToken { advance: 75.0 },
        ShapedToken { advance: 95.0 },
    ];
    let mut line_count = 0usize;
    let mut ranges = [(0usize, 0usize); 3];
    let mut offsets_x = [0.0_f32; 3];
    let box_3 = wrap_word_flow_lines_by(
        200.0,
        450.0,
        LyricAlignment::Center,
        &shaped,
        |tok| tok.advance,
        |line| {
            ranges[line_count] = (line.token_start, line.token_end);
            offsets_x[line_count] = line.line_offset_x;
            line_count += 1;
        },
    );
    assert_eq!(
        box_3,
        WordFlowBox {
            width: 200.0,
            offset_x: 0.0
        }
    );
    assert_eq!(line_count, 3);
    assert_eq!(ranges, [(0, 2), (2, 4), (4, 5)]);
    approx_eq_f32(offsets_x[0], 15.0, 1e-5); // (200 - 170) / 2
    approx_eq_f32(offsets_x[1], 7.5, 1e-5); // (200 - 185) / 2
    approx_eq_f32(offsets_x[2], 52.5, 1e-5); // (200 - 95) / 2

    // Float sum rounding (0.1 + 0.2 > 0.3) must not cause a spurious wrap.
    let mut rounding_lines = 0usize;
    wrap_word_flow_lines_by(
        0.3,
        0.3,
        LyricAlignment::Left,
        &[0.1_f32, 0.2_f32],
        |&w| w,
        |_| rounding_lines += 1,
    );
    assert_eq!(rounding_lines, 1);

    // Reference lyrics region widths (800x600 compact ~364px vs 2560x1600 wide ~1322px).
    let mut buf = Vec::new();
    let sample = [120.0_f32, 110.0, 140.0, 90.0]; // sum 460
    wrap_word_flow_lines_into(
        primary_block_width(364.0),
        460.0,
        LyricAlignment::Center,
        &sample,
        &mut buf,
    );
    assert_eq!(buf.len(), 2);
    wrap_word_flow_lines_into(
        primary_block_width(1322.0),
        460.0,
        LyricAlignment::Center,
        &sample,
        &mut buf,
    );
    assert_eq!(buf.len(), 1);

    // Out-of-order positioned tokens and -0.0 / +0.0 baseline merge cleanly.
    let unordered = [
        PositionedWordToken {
            x: 0.0,
            y: 0.0,
            width: 50.0,
        },
        PositionedWordToken {
            x: 0.0,
            y: 40.0,
            width: 90.0,
        },
        PositionedWordToken {
            x: 50.0,
            y: -0.0,
            width: 100.0,
        },
    ];
    let mut offsets = Vec::new();
    let mut scratch = Vec::new();
    align_positioned_word_lines_into(
        200.0,
        LyricAlignment::Right,
        &unordered,
        &mut offsets,
        &mut scratch,
    );
    approx_eq_f32(offsets[0], 50.0, 1e-5);
    approx_eq_f32(offsets[1], 110.0, 1e-5);
    approx_eq_f32(offsets[2], 50.0, 1e-5);
}
