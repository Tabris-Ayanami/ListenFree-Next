//! Standalone pure-logic & security-redaction unit tests for ListenFree's
//! original `accountCookieDialog`.
//!
//! Runs offline with `rustc --edition=2024 --test -D warnings` (zero GPUI deps).
//! Every Cookie payload below is a meaningless synthetic placeholder.

use super::{
    layout::{
        BUTTON_ROW_GAP_FROM_CONTENT, BUTTON_ROW_SPACING, CONTENT_SPACING, DIALOG_CARD_MIN_HEIGHT,
        DIALOG_CARD_PAD, DIALOG_CARD_RADIUS, DIALOG_CARD_WIDTH, DIALOG_INITIAL_SCALE,
        DIALOG_OPACITY_ANIM_MS, DIALOG_SCALE_ANIM_MS, INPUT_FOCUS_BORDER_WIDTH, INPUT_HEIGHT,
        INPUT_PAD_X, INPUT_RADIUS, INPUT_SELECTED_TEXT_DARK_RGB, INPUT_SELECTED_TEXT_LIGHT_RGB,
        INPUT_SELECTION_RGBA, NOTICE_PILL_HEIGHT, NOTICE_PILL_RADIUS, PASSWORD_MASK_CHAR,
        UI_BUTTON_DISABLED_OPACITY, UI_BUTTON_HEIGHT, UI_BUTTON_PRESSED_SCALE, UI_BUTTON_RADIUS,
        AccountCookieMotionState, AccountCookiePalette, compute_dialog_layout,
        effective_duration_ms,
    },
    model::{
        AccountCookieCapabilities, AccountCookieFocusTarget, AccountCookieGeneration,
        AccountCookieLocale, AccountCookieModel, AccountCookieMotionStyle, AccountCookieNotice,
        AccountCookieProvider, AccountCookieSecret, AccountCookieSnapshot,
        AccountCookieSubmission, AccountCookieSubmissionTicket, AccountCookieTheme,
        AccountCookieUiEvent, ControlledInputState, CookieEditError, MAX_COOKIE_BYTES,
        MAX_SHAPED_MASK_CHARS, MaskedCookieBuffer, char_offset_from_utf16, has_valid_cookie_fields,
        mask_byte_offset, sanitize_cookie_input, step_focus, strip_leading_cookie_prefix,
        zeroize_string, zeroize_vec,
    },
};

fn caps_netease_only() -> AccountCookieCapabilities {
    AccountCookieCapabilities {
        netease_save: true,
        bilibili_save: false,
        explicit_paste: true,
    }
}

fn caps_all() -> AccountCookieCapabilities {
    AccountCookieCapabilities {
        netease_save: true,
        bilibili_save: true,
        explicit_paste: true,
    }
}

fn open_snapshot(
    provider: AccountCookieProvider,
    generation: u64,
    caps: AccountCookieCapabilities,
) -> AccountCookieSnapshot {
    AccountCookieSnapshot {
        open: true,
        provider: Some(provider),
        generation: AccountCookieGeneration(generation),
        busy: false,
        cancelable: true,
        capabilities: caps,
        locale: AccountCookieLocale::ZhCn,
        theme: AccountCookieTheme::Light,
        reduced_motion: false,
        motion_style: AccountCookieMotionStyle::Elegant,
        overlay_corner_radius: 0.0,
    }
}

#[test]
fn secret_wrappers_do_not_implement_debug() {
    struct Probe<T>(std::marker::PhantomData<T>);

    trait DebugYes: Sized {
        fn implements_debug(self) -> bool {
            true
        }
    }
    impl<T: std::fmt::Debug> DebugYes for &&Probe<T> {}

    trait DebugNo: Sized {
        fn implements_debug(self) -> bool {
            false
        }
    }
    impl<T> DebugNo for &Probe<T> {}

    let u32_probe = Probe::<u32>(std::marker::PhantomData);
    assert!((&&u32_probe).implements_debug());

    let buf_probe = Probe::<MaskedCookieBuffer>(std::marker::PhantomData);
    assert!((&&buf_probe).implements_debug());

    let state_probe = Probe::<ControlledInputState>(std::marker::PhantomData);
    assert!((&&state_probe).implements_debug());

    let ticket_probe = Probe::<AccountCookieSubmissionTicket>(std::marker::PhantomData);
    assert!((&&ticket_probe).implements_debug());

    let secret_probe = Probe::<AccountCookieSecret>(std::marker::PhantomData);
    assert!(!(&&secret_probe).implements_debug());

    let submission_probe = Probe::<AccountCookieSubmission>(std::marker::PhantomData);
    assert!(!(&&submission_probe).implements_debug());
}

#[test]
fn exact_qml_geometry_and_responsive_clamping() {
    let copy = AccountCookieLocale::ZhCn.copy();
    let msg = copy.message_for(AccountCookieProvider::Netease);

    for (vw, vh) in [(2560.0_f32, 1600.0_f32), (1280.0, 800.0), (1000.0, 660.0)] {
        let lay = compute_dialog_layout(
            vw,
            vh,
            &msg,
            copy.paste,
            copy.cancel,
            copy.save,
            true,
            false,
        );
        assert_eq!(lay.card.width, DIALOG_CARD_WIDTH); // 460
        assert!(lay.card.height >= DIALOG_CARD_MIN_HEIGHT); // >= 218
        assert_eq!(lay.content_width, 460.0 - 2.0 * DIALOG_CARD_PAD); // 412
        assert_eq!(lay.input_rect.height, INPUT_HEIGHT); // 48
        assert_eq!(lay.input_text_rect.x, lay.input_rect.x + INPUT_PAD_X); // +14
        assert_eq!(
            lay.input_text_rect.width,
            lay.input_rect.width - 2.0 * INPUT_PAD_X
        );
        assert_eq!(lay.paste_button.y, lay.input_rect.bottom() + CONTENT_SPACING);
        assert_eq!(lay.paste_button.height, UI_BUTTON_HEIGHT);
        assert_eq!(lay.notice_rect, None);

        let cancel = lay.cancel_button.expect("cancel button visible");
        assert_eq!(cancel.y, lay.paste_button.bottom() + BUTTON_ROW_GAP_FROM_CONTENT);
        assert_eq!(lay.save_button.y, cancel.y);
        assert_eq!(lay.save_button.x, cancel.right() + BUTTON_ROW_SPACING);
        assert!(!lay.requires_card_scroll);
    }

    // Notice pill expands height cleanly without overlapping buttons.
    let with_notice = compute_dialog_layout(
        1000.0,
        660.0,
        &msg,
        copy.paste,
        copy.cancel,
        copy.save,
        true,
        true,
    );
    let notice = with_notice.notice_rect.expect("notice pill rect");
    assert_eq!(notice.height, NOTICE_PILL_HEIGHT);
    assert_eq!(
        with_notice.save_button.y,
        notice.bottom() + BUTTON_ROW_GAP_FROM_CONTENT
    );

    // Narrow & short viewports clamp horizontally and enable vertical card scroll.
    let narrow = compute_dialog_layout(340.0, 220.0, &msg, copy.paste, copy.cancel, copy.save, true, false);
    assert_eq!(narrow.card.width, 308.0);
    assert!(narrow.input_rect.width <= narrow.content_width);
    assert!(narrow.requires_card_scroll);
    assert!(narrow.card.height <= 220.0 - 32.0);
}

#[test]
fn exact_qml_palette_tokens_and_motion_durations() {
    let light = AccountCookiePalette::for_theme(false);
    let dark = AccountCookiePalette::for_theme(true);

    assert_eq!(light.accent_rgb, 0x58_636D);
    assert_eq!(dark.accent_rgb, 0xB5_BDC5);
    assert_eq!(light.input_bg_rgb, 0xF7_F9FA);
    assert_eq!(dark.input_bg_rgb, 0x35_414B);
    assert_eq!(light.input_border_rgb, 0xD5_D9DD);
    assert_eq!(dark.input_border_rgb, 0x59_656E);
    assert_eq!(light.input_border_color_rgb(true), light.accent_rgb);
    assert_eq!(dark.input_border_color_rgb(true), dark.accent_rgb);
    assert_eq!(AccountCookiePalette::input_border_width(true), INPUT_FOCUS_BORDER_WIDTH);
    assert_eq!(AccountCookiePalette::input_border_width(false), 1.0);
    assert_eq!(light.input_selection_rgba, INPUT_SELECTION_RGBA);
    assert_eq!(light.input_selected_text_rgb, INPUT_SELECTED_TEXT_LIGHT_RGB);
    assert_eq!(dark.input_selected_text_rgb, INPUT_SELECTED_TEXT_DARK_RGB);
    assert_eq!(DIALOG_CARD_RADIUS, 22.0);
    assert_eq!(INPUT_RADIUS, 12.0);
    assert_eq!(UI_BUTTON_RADIUS, 10.0);
    assert_eq!(NOTICE_PILL_RADIUS, 14.0);
    assert_eq!(UI_BUTTON_DISABLED_OPACITY, 0.45);
    assert_eq!(light.card_opaque_rgba() & 0xFF, 0xFF);
    assert_eq!(dark.card_opaque_rgba() & 0xFF, 0xFF);

    assert_eq!(
        effective_duration_ms(DIALOG_OPACITY_ANIM_MS, AccountCookieMotionStyle::Elegant, false),
        160
    );
    assert_eq!(
        effective_duration_ms(DIALOG_SCALE_ANIM_MS, AccountCookieMotionStyle::Elegant, false),
        210
    );
    assert_eq!(
        effective_duration_ms(DIALOG_SCALE_ANIM_MS, AccountCookieMotionStyle::Bright, false),
        151
    );
    assert_eq!(
        effective_duration_ms(DIALOG_SCALE_ANIM_MS, AccountCookieMotionStyle::Elegant, true),
        0
    );

    // Motion settles cleanly and reports animating=false for zero idle redraws.
    let mut motion = AccountCookieMotionState::new(false, false);
    let closed = motion.advance(false, false, false, false, false, 0, AccountCookieMotionStyle::Elegant, false);
    assert!(!closed.visible);
    assert!(!closed.animating);
    assert_eq!(closed.scale, DIALOG_INITIAL_SCALE);

    let start = motion.advance(true, false, true, true, true, 80, AccountCookieMotionStyle::Elegant, false);
    assert!(start.visible);
    assert!(start.animating);

    let mid = motion.advance(true, false, true, true, true, 160, AccountCookieMotionStyle::Elegant, false);
    assert!(mid.visible);
    assert!(mid.animating);
    assert!(mid.opacity > 0.0 && mid.opacity < 1.0);
    assert!(mid.scale > DIALOG_INITIAL_SCALE && mid.scale < 1.0);

    motion.set_save_pointer(true, true);
    let pressed = motion.advance(true, false, true, true, true, 300, AccountCookieMotionStyle::Elegant, false);
    assert!(pressed.animating);
    let settled = motion.advance(true, false, true, true, true, 500, AccountCookieMotionStyle::Elegant, false);
    assert!(!settled.animating);
    assert_eq!(settled.opacity, 1.0);
    assert_eq!(settled.scale, 1.0);
    assert_eq!(settled.save.scale, UI_BUTTON_PRESSED_SCALE);
}

#[test]
fn provider_copy_and_keys_match_original_qml() {
    assert_eq!(
        AccountCookieProvider::from_setting_key("account.netease.inputCookie"),
        Some(AccountCookieProvider::Netease)
    );
    assert_eq!(
        AccountCookieProvider::from_setting_key("account.bilibili.inputCookie"),
        Some(AccountCookieProvider::Bilibili)
    );
    assert_eq!(AccountCookieProvider::from_setting_key("other"), None);
    assert_eq!(AccountCookieProvider::Netease.provider_id(), "netease");
    assert_eq!(AccountCookieProvider::Bilibili.provider_id(), "bilibili");

    let zh = AccountCookieLocale::ZhCn.copy();
    assert_eq!(zh.title, "请输入 Cookie");
    assert!(zh.message_for(AccountCookieProvider::Netease).starts_with("登录网易云音乐。"));
    assert!(zh.message_for(AccountCookieProvider::Bilibili).starts_with("登录哔哩哔哩。"));
    assert_eq!(zh.placeholder, "粘贴 Cookie");
    assert_eq!(zh.paste, "粘贴");
    assert_eq!(zh.save, "保存");
    assert_eq!(zh.cancel, "取消");

    let en = AccountCookieLocale::EnUs.copy();
    assert_eq!(en.title, "Enter Cookie");
    assert!(en.message_for(AccountCookieProvider::Netease).starts_with("Log in to NetEase Cloud Music."));
    assert!(en.message_for(AccountCookieProvider::Bilibili).starts_with("Log in to Bilibili."));

    let messy = "Cookie: _iuqxldmzr_=32; NMTID=a; Priority=High; MUSIC_U=tok123; __csrf=cs456; NMTID=b";
    let extracted = super::model::extract_paste_cookie_for_provider(
        Some(AccountCookieProvider::Netease),
        messy,
    )
    .unwrap();
    assert!(extracted.contains("MUSIC_U=tok123"));
    assert!(extracted.contains("__csrf=cs456"));
    assert!(extracted.contains("NMTID=b"));
    assert!(!extracted.contains("Priority"));
}

#[test]
fn focus_ring_and_escape_behavior() {
    let mut model = AccountCookieModel::new(open_snapshot(
        AccountCookieProvider::Netease,
        1,
        caps_all(),
    ));
    let mut buf = MaskedCookieBuffer::new();

    let ring = model.focus_ring();
    assert_eq!(
        ring,
        vec![
            AccountCookieFocusTarget::PasswordInput,
            AccountCookieFocusTarget::PasteButton,
            AccountCookieFocusTarget::CancelButton,
            AccountCookieFocusTarget::SaveButton,
        ]
    );
    assert_eq!(step_focus(&ring, None, true), Some(AccountCookieFocusTarget::PasswordInput));
    assert_eq!(
        step_focus(&ring, Some(AccountCookieFocusTarget::SaveButton), true),
        Some(AccountCookieFocusTarget::PasswordInput)
    );
    assert_eq!(
        step_focus(&ring, Some(AccountCookieFocusTarget::PasswordInput), false),
        Some(AccountCookieFocusTarget::SaveButton)
    );

    // Capabilities disabled: fail closed, input/paste/save removed from focus ring.
    let mut disabled = AccountCookieModel::new(open_snapshot(
        AccountCookieProvider::Netease,
        1,
        AccountCookieCapabilities::all_disabled(),
    ));
    assert!(!disabled.can_edit());
    assert!(!disabled.can_paste());
    assert!(!disabled.can_save());
    assert_eq!(disabled.focus_ring(), vec![AccountCookieFocusTarget::CancelButton]);

    // Dismiss (Cancel / Esc / backdrop) clears secret and emits Dismissed.
    buf.replace_all_from_paste("synthetic_k=synthetic_v").unwrap();
    assert!(!buf.is_empty());
    let evt = model.dismiss(&mut buf);
    assert_eq!(
        evt,
        Some(AccountCookieUiEvent::Dismissed {
            provider: Some(AccountCookieProvider::Netease),
            generation: AccountCookieGeneration(1),
        })
    );
    assert!(buf.is_empty());
    assert_eq!(buf.byte_len(), 0);
    assert!(!model.is_open());
    assert!(model.take_pending_return_focus());

    // Non-cancelable dialog ignores dismiss.
    let mut non_cancel = open_snapshot(AccountCookieProvider::Bilibili, 2, caps_all());
    non_cancel.cancelable = false;
    disabled.sync_snapshot(non_cancel);
    buf.replace_all_from_paste("synthetic_keep=1").unwrap();
    assert_eq!(disabled.dismiss(&mut buf), None);
    assert!(disabled.is_open());
    assert!(!buf.is_empty());
}

#[test]
fn empty_whitespace_and_prefix_only_inputs_keep_dialog_open() {
    let mut model = AccountCookieModel::new(open_snapshot(
        AccountCookieProvider::Netease,
        1,
        caps_all(),
    ));
    let mut buf = MaskedCookieBuffer::new();

    for empty_case in ["", "   ", "\t\r\n", "Cookie:", "  cookie:   ", "COOKIE:\t"] {
        buf.replace_all_from_paste(empty_case).unwrap();
        let (sub, outcome) = model.submit(&mut buf);
        assert!(sub.is_none(), "case {empty_case:?} must not submit");
        assert!(!outcome.close_and_return_focus);
        assert_eq!(
            outcome.ui_event,
            Some(AccountCookieUiEvent::Notice {
                provider: Some(AccountCookieProvider::Netease),
                generation: AccountCookieGeneration(1),
                notice: AccountCookieNotice::EnterCookie,
            })
        );
        assert!(model.is_open());
        assert!(buf.is_empty());
        assert_eq!(model.active_notice(), Some(AccountCookieNotice::EnterCookie));
    }
}

#[test]
fn prefix_semantics_and_one_shot_consumption() {
    assert_eq!(strip_leading_cookie_prefix("Cookie: k=v"), ("k=v", true));
    assert_eq!(strip_leading_cookie_prefix("  cookie:k=v  "), ("k=v", true));
    assert_eq!(strip_leading_cookie_prefix("k=foo:bar"), ("k=foo:bar", false));
    assert_eq!(strip_leading_cookie_prefix("Cookie:   "), ("", true));

    let mut model = AccountCookieModel::new(open_snapshot(
        AccountCookieProvider::Bilibili,
        7,
        caps_all(),
    ));
    let mut buf = MaskedCookieBuffer::new();
    buf.replace_all_from_paste("  Cookie: synth_a=1:2; synth_b=3  ")
        .unwrap();

    let (sub, outcome) = model.submit(&mut buf);
    assert!(outcome.close_and_return_focus);
    assert!(!model.is_open());
    // Buffer cleared immediately on confirmation.
    assert!(buf.is_empty());
    assert_eq!(buf.char_count(), 0);

    let sub = sub.expect("valid synthetic submission");
    assert_eq!(sub.provider(), AccountCookieProvider::Bilibili);
    assert_eq!(sub.generation(), AccountCookieGeneration(7));
    assert!(sub.had_cookie_prefix());
    sub.consume(|provider, generation, trimmed, had_prefix| {
        assert_eq!(provider, AccountCookieProvider::Bilibili);
        assert_eq!(generation, AccountCookieGeneration(7));
        assert!(had_prefix);
        assert_eq!(trimmed, "Cookie: synth_a=1:2; synth_b=3");
    });

    // Also verify expose_without_leading_prefix preserves internal colons.
    model.sync_snapshot(open_snapshot(AccountCookieProvider::Netease, 8, caps_all()));
    buf.replace_all_from_paste("COOKIE: synth_x=a:b").unwrap();
    let (sub2, _) = model.submit(&mut buf);
    let (_, _, secret) = sub2.unwrap().into_parts();
    assert_eq!(secret.expose_trimmed(), "COOKIE: synth_x=a:b");
    assert_eq!(secret.expose_without_leading_prefix(), "synth_x=a:b");
    assert!(secret.had_cookie_prefix());
}

#[test]
fn length_limit_and_control_char_rejection_are_atomic() {
    let mut buf = MaskedCookieBuffer::new();
    let seed = "synth_seed=ok";
    buf.replace_all_from_paste(seed).unwrap();
    let seed_len = buf.byte_len();

    // Exactly MAX_COOKIE_BYTES succeeds.
    let exact = "a".repeat(MAX_COOKIE_BYTES);
    assert_eq!(buf.replace_all_from_paste(&exact), Ok(true));
    assert_eq!(buf.byte_len(), MAX_COOKIE_BYTES);

    // Inserting 1 extra byte fails atomically without truncating existing data.
    assert_eq!(buf.replace_char_range(None, "x"), Err(CookieEditError::TooLong));
    assert_eq!(buf.byte_len(), MAX_COOKIE_BYTES);

    // Reset back to seed and reject oversized paste atomically.
    buf.replace_all_from_paste(seed).unwrap();
    let over = "b".repeat(MAX_COOKIE_BYTES + 1);
    assert_eq!(buf.replace_all_from_paste(&over), Err(CookieEditError::TooLong));
    assert_eq!(buf.byte_len(), seed_len);

    // Reject ASCII control chars (NUL, BEL, DEL) without corrupting buffer.
    for bad in ["synth\0bad", "synth\x07bad", "synth\x7fbad"] {
        assert_eq!(
            buf.replace_all_from_paste(bad),
            Err(CookieEditError::InvalidControlChar)
        );
        assert_eq!(buf.byte_len(), seed_len);
    }

    // Multiline headers normalize cleanly to `; ` without trailing separator.
    let norm = sanitize_cookie_input("synth_a=1\r\nsynth_b=2\n").unwrap();
    assert_eq!(norm, b"synth_a=1; synth_b=2");
    let norm_semi = sanitize_cookie_input("synth_a=1;\nsynth_b=2").unwrap();
    assert_eq!(norm_semi, b"synth_a=1;synth_b=2");
}

#[test]
fn stale_generation_provider_switch_reopen_and_capability_revocation() {
    let mut model = AccountCookieModel::new(open_snapshot(
        AccountCookieProvider::Netease,
        10,
        caps_netease_only(),
    ));
    let mut buf = MaskedCookieBuffer::new();
    buf.replace_all_from_paste("synth_tok=123").unwrap();

    // Stale snapshot (< 10) is ignored; buffer stays intact.
    let stale_fx = model.sync_snapshot(open_snapshot(
        AccountCookieProvider::Bilibili,
        9,
        caps_all(),
    ));
    assert!(!stale_fx.accepted);
    assert!(!stale_fx.clear_input);
    assert_eq!(model.provider(), Some(AccountCookieProvider::Netease));
    assert!(!buf.is_empty());

    // Generation bump clears input immediately and queues focus.
    let bump_fx = model.sync_snapshot(open_snapshot(
        AccountCookieProvider::Netease,
        11,
        caps_netease_only(),
    ));
    assert!(bump_fx.accepted);
    assert!(bump_fx.clear_input);
    assert!(bump_fx.focus_input);
    buf.clear_and_zeroize();

    // Provider switch Netease -> Bilibili (where Bilibili save is disabled) clears and disables.
    buf.replace_all_from_paste("synth_tok=456").unwrap();
    let switch_fx = model.sync_snapshot(open_snapshot(
        AccountCookieProvider::Bilibili,
        12,
        caps_netease_only(),
    ));
    assert!(switch_fx.clear_input);
    assert!(!model.can_save());
    assert!(!model.can_paste());
    assert!(!model.can_edit());
    let (sub, out) = model.submit(&mut buf);
    assert!(sub.is_none());
    assert!(buf.is_empty());
    assert_eq!(
        out.ui_event,
        Some(AccountCookieUiEvent::Notice {
            provider: Some(AccountCookieProvider::Bilibili),
            generation: AccountCookieGeneration(12),
            notice: AccountCookieNotice::Unavailable,
        })
    );

    // Re-enabling then revoking capability clears input immediately.
    let mut snap = open_snapshot(AccountCookieProvider::Bilibili, 13, caps_all());
    model.sync_snapshot(snap.clone());
    buf.replace_all_from_paste("synth_tok=789").unwrap();
    snap.capabilities.bilibili_save = false;
    let revoke_fx = model.sync_snapshot(snap);
    assert!(revoke_fx.clear_input);
    buf.clear_and_zeroize();

    // Closing and reopening both request input clear.
    let mut closed = open_snapshot(AccountCookieProvider::Netease, 14, caps_all());
    closed.open = false;
    let close_fx = model.sync_snapshot(closed);
    assert!(close_fx.clear_input);
    assert!(close_fx.return_focus);

    let reopen_fx = model.sync_snapshot(open_snapshot(
        AccountCookieProvider::Netease,
        15,
        caps_all(),
    ));
    assert!(reopen_fx.clear_input);
    assert!(reopen_fx.focus_input);

    // Opening with `provider: None` fails closed.
    let mut invalid = open_snapshot(AccountCookieProvider::Netease, 16, caps_all());
    invalid.provider = None;
    model.sync_snapshot(invalid);
    assert!(!model.is_open());
}

#[test]
fn masking_window_and_debug_redaction_never_leak_plaintext() {
    let sentinel = "SYNTHETIC_SENTINEL_VALUE_987654";
    let mut buf = MaskedCookieBuffer::new();
    buf.replace_all_from_paste(sentinel).unwrap();

    // Masked text query returns bullets only, matching char length.
    let (actual, masked) = buf.masked_text_for_char_range(0..999);
    assert_eq!(actual, 0..sentinel.chars().count());
    assert_eq!(masked.chars().count(), sentinel.chars().count());
    assert!(masked.chars().all(|c| c == PASSWORD_MASK_CHAR));
    assert!(!masked.contains("SYNTHETIC"));
    assert_eq!(mask_byte_offset(3), 3 * PASSWORD_MASK_CHAR.len_utf8());

    // Debug output on buffer and model must NEVER contain the synthetic sentinel.
    let dbg_buf = format!("{buf:?}");
    assert!(dbg_buf.contains("[REDACTED]"));
    assert!(!dbg_buf.contains(sentinel));
    assert!(!dbg_buf.contains("SYNTHETIC"));

    let model = AccountCookieModel::new(open_snapshot(
        AccountCookieProvider::Netease,
        1,
        caps_all(),
    ));
    let dbg_model = format!("{model:?}");
    assert!(!dbg_model.contains(sentinel));

    // Visual shaping slice caps at MAX_SHAPED_MASK_CHARS even for a 16 KiB Cookie.
    let max_payload = "x".repeat(MAX_COOKIE_BYTES);
    buf.replace_all_from_paste(&max_payload).unwrap();
    let slice = buf.compute_masked_slice(0, 60);
    assert!(slice.visible_chars <= MAX_SHAPED_MASK_CHARS);
    assert!(slice.cursor_local <= slice.visible_chars);
    assert!(slice.scroll_char + slice.visible_chars <= MAX_COOKIE_BYTES);

    // UTF-16 IME rebasing handles supplementary plane chars (surrogate pair = 2 units).
    assert_eq!(char_offset_from_utf16("a😀b", 0), 0);
    assert_eq!(char_offset_from_utf16("a😀b", 1), 1);
    assert_eq!(char_offset_from_utf16("a😀b", 3), 2);
    assert_eq!(char_offset_from_utf16("a😀b", 4), 3);

    // Explicit paste is blocked when capability is disabled.
    let mut disabled = AccountCookieModel::new(open_snapshot(
        AccountCookieProvider::Netease,
        2,
        AccountCookieCapabilities {
            netease_save: true,
            bilibili_save: false,
            explicit_paste: false,
        },
    ));
    let mut buf2 = MaskedCookieBuffer::new();
    let evt = disabled.apply_explicit_paste(&mut buf2, "synth_paste=1", true);
    assert_eq!(
        evt,
        Some(AccountCookieUiEvent::Notice {
            provider: Some(AccountCookieProvider::Netease),
            generation: AccountCookieGeneration(2),
            notice: AccountCookieNotice::Unavailable,
        })
    );
    assert!(buf2.is_empty());

    // Zeroize helpers clear buffers completely.
    let mut tmp_str = String::from("synth_tmp=1");
    zeroize_string(&mut tmp_str);
    assert!(tmp_str.is_empty());

    let mut tmp_vec = b"synth_tmp=2".to_vec();
    zeroize_vec(&mut tmp_vec);
    assert!(tmp_vec.is_empty());
}

#[test]
fn masked_editing_ime_marking_and_busy_gating() {
    let mut buf = MaskedCookieBuffer::new();
    buf.replace_all_from_paste("synth_k1=v1; synth_k2=v2").unwrap();
    let initial_chars = buf.char_count();

    // Move/select/delete operations track exact char counts without exposing text.
    assert!(buf.delete_backward().unwrap());
    assert_eq!(buf.char_count(), initial_chars - 1);
    assert!(buf.move_to(0));
    assert!(buf.delete_forward().unwrap());
    assert_eq!(buf.char_count(), initial_chars - 2);
    assert!(buf.delete_word_forward().unwrap());
    assert_eq!(buf.char_count(), initial_chars - 2 - "ynth_k1".len());
    // Replace a middle slice without truncating the suffix.
    buf.replace_char_range(Some(0..4), "=x").unwrap();
    assert_eq!(buf.char_count(), initial_chars - 2 - "ynth_k1".len() - 2);
    // Word-delete backward from end.
    let before_word_del = buf.char_count();
    buf.move_to(before_word_del);
    assert!(buf.delete_word_backward().unwrap());
    assert_eq!(buf.char_count(), before_word_del - "v".len());

    // Move to end, mark IME composition with surrogate pair, then unmark.
    let end = buf.char_count();
    buf.move_to(end);
    assert!(buf.replace_and_mark_char_range(None, "a😀", Some(1..3)).unwrap());
    assert_eq!(buf.marked_char_range(), Some(end..end + 2));
    assert_eq!(buf.selected_char_range(), (end + 1)..(end + 2));
    let (_, masked_ime) = buf.masked_text_for_char_range(end..end + 2);
    assert_eq!(masked_ime, "\u{2022}\u{2022}");
    assert!(buf.unmark());
    assert_eq!(buf.marked_char_range(), None);

    // Scroll window tracks cursor at the end of a 16 KiB Cookie in O(1) glyphs.
    let big = "z".repeat(MAX_COOKIE_BYTES);
    buf.replace_all_from_paste(&big).unwrap();
    let tail = buf.compute_masked_slice(0, 40);
    assert!(tail.scroll_char > MAX_COOKIE_BYTES - 50);
    assert!(tail.visible_chars <= MAX_SHAPED_MASK_CHARS);
    assert_eq!(tail.scroll_char + tail.cursor_local, MAX_COOKIE_BYTES);

    // Busy state blocks edit, paste, and save while keeping Cancel available.
    let mut busy_snap = open_snapshot(AccountCookieProvider::Netease, 3, caps_all());
    busy_snap.busy = true;
    let mut model = AccountCookieModel::new(busy_snap);
    assert!(!model.can_edit());
    assert!(!model.can_paste());
    assert!(!model.can_save());
    assert!(model.can_cancel());
    let (sub, out) = model.submit(&mut buf);
    assert!(sub.is_none());
    assert_eq!(
        out.ui_event,
        Some(AccountCookieUiEvent::Notice {
            provider: Some(AccountCookieProvider::Netease),
            generation: AccountCookieGeneration(3),
            notice: AccountCookieNotice::Busy,
        })
    );
}

#[test]
fn late_input_ime_and_paste_rejected_after_dismiss_and_save() {
    // 1. Dismiss synchronously locks editable/paste permanently, invalidates session, and wipes buffer.
    let mut model = AccountCookieModel::new(open_snapshot(
        AccountCookieProvider::Netease,
        1,
        caps_all(),
    ));
    let mut input = ControlledInputState::for_model(&model);
    let session_1 = input.session_id();
    assert!(input.is_active());
    assert!(input.is_editable());
    assert!(input.is_explicit_paste_allowed());
    assert!(model.matches_input_session(session_1));

    assert_eq!(
        input.try_replace_char_range(None, "synth_a=1"),
        Some(Ok(true))
    );
    let evt = model.dismiss_input(&mut input);
    assert!(evt.is_some());
    assert!(!model.is_open());
    assert!(!input.is_active());
    assert!(input.is_permanently_locked());
    assert!(!input.is_editable());
    assert!(!input.is_explicit_paste_allowed());
    assert_eq!(input.session_id(), 0);
    assert_eq!(input.bound_session_id(), session_1);
    assert!(input.buffer.is_empty());
    assert!(!model.matches_input_session(session_1));

    // Late typing, IME composition, and paste after dismiss are ignored completely.
    assert_eq!(input.try_replace_char_range(None, "late_x=1"), None);
    assert_eq!(
        input.try_replace_and_mark_char_range(None, "late_ime", Some(0..2)),
        None
    );
    assert_eq!(input.try_replace_from_paste("late_p=1", true), None);
    assert_eq!(model.apply_explicit_paste(&mut input.buffer, "late_p=2", true), None);
    assert!(input.buffer.is_empty());
    assert_eq!(model.active_notice(), None);

    // 2. Save synchronously locks editable/paste, invalidates session, and wipes buffer.
    model.sync_snapshot(open_snapshot(AccountCookieProvider::Bilibili, 2, caps_all()));
    let mut input_2 = ControlledInputState::for_model(&model);
    let session_2 = input_2.session_id();
    assert_ne!(session_2, session_1);
    assert!(input_2.is_active());
    assert_eq!(
        input_2.try_replace_from_paste("synth_b=2", true),
        Some(Ok(true))
    );
    let (sub, outcome) = model.submit_input(&mut input_2);
    assert!(outcome.close_and_return_focus);
    let sub = sub.expect("synthetic submission");
    assert!(!input_2.is_active());
    assert!(input_2.is_permanently_locked());
    assert!(!input_2.is_editable());
    assert!(!input_2.is_explicit_paste_allowed());
    assert_eq!(input_2.session_id(), 0);
    assert!(input_2.buffer.is_empty());
    assert!(!model.matches_input_session(session_2));

    // Late input during exit animation cannot enter buffer.
    assert_eq!(input_2.try_replace_char_range(None, "exit_k=1"), None);
    assert_eq!(
        input_2.try_replace_and_mark_char_range(None, "exit_ime", None),
        None
    );
    assert_eq!(input_2.try_replace_from_paste("exit_p=1", true), None);
    assert!(input_2.buffer.is_empty());
    drop(sub);

    // 3. Entering busy locks/clears immediately and rejects late input.
    let mut snap = open_snapshot(AccountCookieProvider::Netease, 3, caps_all());
    model.sync_snapshot(snap.clone());
    let mut input_3 = ControlledInputState::for_model(&model);
    assert_eq!(input_3.try_replace_char_range(None, "synth_c=3"), Some(Ok(true)));
    snap.busy = true;
    let fx = model.sync_snapshot(snap);
    assert!(fx.clear_input);
    input_3.sync_from_model(&model);
    assert!(!input_3.is_active());
    assert!(input_3.is_permanently_locked());
    assert!(input_3.buffer.is_empty());
    assert_eq!(input_3.try_replace_char_range(None, "busy_k=1"), None);
}

#[test]
fn captured_stale_input_handler_cannot_affect_reopened_session() {
    use std::{cell::RefCell, rc::Rc};

    // Session A: capture a cloned handle just like GPUI's `ElementInputHandler`.
    let mut model = AccountCookieModel::new(open_snapshot(
        AccountCookieProvider::Netease,
        1,
        caps_all(),
    ));
    let entity_a = Rc::new(RefCell::new(ControlledInputState::for_model(&model)));
    let captured_handler_a = Rc::clone(&entity_a);
    let session_a = entity_a.borrow().bound_session_id();
    assert!(entity_a.borrow().is_active());
    assert_eq!(
        entity_a
            .borrow_mut()
            .try_replace_char_range(None, "synth_a=1"),
        Some(Ok(true))
    );
    assert_eq!(
        entity_a
            .borrow_mut()
            .try_replace_and_mark_char_range(None, "ab", Some(0..1)),
        Some(Ok(true))
    );

    // Close A (dismiss) -> permanently locks and wipes entity_a.
    assert!(model.dismiss_input(&mut entity_a.borrow_mut()).is_some());
    assert!(!entity_a.borrow().is_active());
    assert!(entity_a.borrow().is_permanently_locked());
    assert!(entity_a.borrow().buffer.is_empty());

    // Open B (different provider, newer generation) with a fresh entity_b.
    model.sync_snapshot(open_snapshot(
        AccountCookieProvider::Bilibili,
        2,
        caps_all(),
    ));
    let entity_b = Rc::new(RefCell::new(ControlledInputState::for_model(&model)));
    let session_b = entity_b.borrow().bound_session_id();
    assert_ne!(session_a, session_b);
    assert!(entity_b.borrow().is_active());
    assert_eq!(
        entity_b
            .borrow_mut()
            .try_replace_char_range(None, "synth_b=2"),
        Some(Ok(true))
    );
    assert_eq!(entity_b.borrow_mut().try_select_to(4), Some(true));
    assert_eq!(
        entity_b
            .borrow_mut()
            .try_replace_and_mark_char_range(None, "ime", Some(1..2)),
        Some(Ok(true))
    );

    let b_version = entity_b.borrow().buffer.version();
    let b_len = entity_b.borrow().buffer.byte_len();
    let b_masked = entity_b
        .borrow()
        .masked_text_for_char_range_if_active(0..999);
    let b_selected = entity_b.borrow().selected_char_range_if_active();
    let b_marked = entity_b.borrow().marked_char_range_if_active();

    // Invoke every stale input/IME/paste/selection/sync operation through captured_handler_a.
    {
        let mut stale = captured_handler_a.borrow_mut();
        assert_eq!(stale.try_replace_char_range(None, "stale_from_a=9"), None);
        assert_eq!(
            stale.try_replace_and_mark_char_range(None, "stale_ime", Some(0..3)),
            None
        );
        assert_eq!(stale.try_replace_from_paste("stale_paste=9", true), None);
        assert_eq!(stale.try_move_to(0), None);
        assert_eq!(stale.try_select_to(2), None);
        assert_eq!(stale.try_select_all(), None);
        assert_eq!(stale.try_unmark(), None);
        assert_eq!(stale.masked_text_for_char_range_if_active(0..999), None);
        assert_eq!(stale.selected_char_range_if_active(), None);
        assert_eq!(stale.marked_char_range_if_active(), None);
        // Even attempting to re-sync A's old entity with live model B leaves A locked and empty.
        assert!(!stale.sync_from_model(&model));
        assert!(!stale.is_active());
        assert!(stale.is_permanently_locked());
        assert_eq!(stale.session_id(), 0);
        assert_eq!(stale.bound_session_id(), session_a);
        assert!(stale.buffer.is_empty());
        assert!(!model.matches_input_session(stale.bound_session_id()));
    }

    // Session B must remain completely untouched.
    assert!(entity_b.borrow().is_active());
    assert_eq!(entity_b.borrow().bound_session_id(), session_b);
    assert_eq!(entity_b.borrow().buffer.version(), b_version);
    assert_eq!(entity_b.borrow().buffer.byte_len(), b_len);
    assert_eq!(
        entity_b
            .borrow()
            .masked_text_for_char_range_if_active(0..999),
        b_masked
    );
    assert_eq!(entity_b.borrow().selected_char_range_if_active(), b_selected);
    assert_eq!(entity_b.borrow().marked_char_range_if_active(), b_marked);

    // Same-session explicit_paste revocation applies monotonically without rebinding.
    let mut snap_no_paste = open_snapshot(AccountCookieProvider::Bilibili, 2, caps_all());
    snap_no_paste.capabilities.explicit_paste = false;
    assert!(model.sync_snapshot(snap_no_paste).accepted);
    assert!(entity_b.borrow_mut().sync_from_model(&model));
    assert!(entity_b.borrow().is_active());
    assert!(!entity_b.borrow().is_explicit_paste_allowed());
    assert_eq!(
        entity_b
            .borrow_mut()
            .try_replace_from_paste("blocked_paste=1", true),
        None
    );

    // Direct provider switch without close locks entity_b permanently and isolates entity_c.
    model.sync_snapshot(open_snapshot(
        AccountCookieProvider::Netease,
        3,
        caps_all(),
    ));
    let entity_c = ControlledInputState::for_model(&model);
    assert_ne!(entity_c.bound_session_id(), session_b);
    assert!(entity_b.borrow_mut().sync_from_model(&model));
    assert!(!entity_b.borrow().is_active());
    assert!(entity_b.borrow().is_permanently_locked());
    assert!(entity_b.borrow().buffer.is_empty());
    assert!(entity_c.is_active());
}

#[test]
fn same_generation_replay_and_single_use_ticket_verification() {
    let mut model = AccountCookieModel::new(open_snapshot(
        AccountCookieProvider::Netease,
        10,
        caps_netease_only(),
    ));
    let mut input = ControlledInputState::for_model(&model);

    // Same-generation provider switch while open is rejected.
    let same_gen_switch = model.sync_snapshot(open_snapshot(
        AccountCookieProvider::Bilibili,
        10,
        caps_netease_only(),
    ));
    assert!(!same_gen_switch.accepted);
    assert_eq!(model.provider(), Some(AccountCookieProvider::Netease));

    // Same-generation replay after dismiss cannot reopen the dialog.
    assert!(model.dismiss_input(&mut input).is_some());
    assert!(!model.is_open());
    let reopen_replay = model.sync_snapshot(open_snapshot(
        AccountCookieProvider::Netease,
        10,
        caps_netease_only(),
    ));
    assert!(!reopen_replay.accepted);
    assert!(!model.is_open());

    // Revoking capability at same generation works, and replay cannot restore it.
    let mut open_11 = open_snapshot(AccountCookieProvider::Netease, 11, caps_netease_only());
    assert!(model.sync_snapshot(open_11.clone()).accepted);
    open_11.capabilities.netease_save = false;
    assert!(model.sync_snapshot(open_11).accepted);
    assert!(!model.can_save());
    let restore_replay = model.sync_snapshot(open_snapshot(
        AccountCookieProvider::Netease,
        11,
        caps_netease_only(),
    ));
    assert!(!restore_replay.accepted);
    assert!(!model.can_save());

    // Happy-path single-use ticket succeeds once; replay fails.
    model.sync_snapshot(open_snapshot(
        AccountCookieProvider::Netease,
        12,
        caps_netease_only(),
    ));
    let mut input_12 = ControlledInputState::for_model(&model);
    assert_eq!(
        input_12.try_replace_from_paste("synth_ok=12", true),
        Some(Ok(true))
    );
    let (sub, _) = model.submit_input(&mut input_12);
    let sub = sub.expect("ticketed submission");
    let ticket = sub.ticket();
    assert_eq!(model.pending_ticket(), Some(ticket));

    // Same-gen replay after submit cannot reopen dialog or disturb closed state.
    let post_submit_replay = model.sync_snapshot(open_snapshot(
        AccountCookieProvider::Netease,
        12,
        caps_netease_only(),
    ));
    assert!(!post_submit_replay.accepted);
    assert!(!model.is_open());

    let dbg_ticket = format!("{ticket:?}");
    let dbg_state = format!("{input_12:?}");
    assert!(!dbg_ticket.contains("synth_ok"));
    assert!(dbg_state.contains("[REDACTED]"));
    assert!(!dbg_state.contains("synth_ok"));

    let redeemed = model
        .redeem_submission(sub)
        .expect("matching single-use ticket should redeem once");
    assert_eq!(redeemed.ticket(), ticket);
    assert!(!model.authorize_and_consume_ticket(ticket));
    assert_eq!(model.pending_ticket(), None);
    redeemed.consume(|provider, generation, trimmed, _| {
        assert_eq!(provider, AccountCookieProvider::Netease);
        assert_eq!(generation, AccountCookieGeneration(12));
        assert_eq!(trimmed, "synth_ok=12");
    });

    // Capability revocation after submit and before deferred consumption drops submission.
    let mut snap_13 = open_snapshot(AccountCookieProvider::Netease, 13, caps_netease_only());
    model.sync_snapshot(snap_13.clone());
    let mut input_13 = ControlledInputState::for_model(&model);
    input_13.try_replace_from_paste("synth_revoked=13", true);
    let sub_revoked = model.submit_input(&mut input_13).0.expect("submission 13");
    snap_13.open = false;
    snap_13.capabilities.netease_save = false;
    assert!(model.sync_snapshot(snap_13).accepted);
    assert_eq!(model.pending_ticket(), None);
    assert!(model.redeem_submission(sub_revoked).is_none());

    // Provider switch / generation bump after submit invalidates ticket.
    model.sync_snapshot(open_snapshot(
        AccountCookieProvider::Netease,
        14,
        caps_all(),
    ));
    let mut input_14 = ControlledInputState::for_model(&model);
    input_14.try_replace_from_paste("synth_switched=14", true);
    let sub_switched = model.submit_input(&mut input_14).0.expect("submission 14");
    let old_ticket = sub_switched.ticket();
    assert!(
        model
            .sync_snapshot(open_snapshot(
                AccountCookieProvider::Bilibili,
                15,
                caps_all()
            ))
            .accepted
    );
    assert_eq!(model.pending_ticket(), None);
    assert!(model.redeem_submission(sub_switched).is_none());

    // Setting busy=true after submit invalidates ticket as well.
    let mut snap_16 = open_snapshot(AccountCookieProvider::Bilibili, 16, caps_all());
    model.sync_snapshot(snap_16.clone());
    let mut input_16 = ControlledInputState::for_model(&model);
    input_16.try_replace_from_paste("synth_busy=16", true);
    let sub_busy = model.submit_input(&mut input_16).0.expect("submission 16");
    snap_16.open = false;
    snap_16.busy = true;
    assert!(model.sync_snapshot(snap_16).accepted);
    assert!(model.redeem_submission(sub_busy).is_none());

    // After reopening same provider on a newer generation, a stale ticket fails
    // WITHOUT consuming or clearing the newer session's legitimate armed ticket.
    model.sync_snapshot(open_snapshot(
        AccountCookieProvider::Netease,
        17,
        caps_all(),
    ));
    let mut input_17 = ControlledInputState::for_model(&model);
    input_17.try_replace_from_paste("synth_new=17", true);
    let sub_new = model.submit_input(&mut input_17).0.expect("submission 17");
    let new_ticket = sub_new.ticket();
    assert_ne!(new_ticket.id(), old_ticket.id());
    assert!(!model.authorize_and_consume_ticket(old_ticket));
    assert_eq!(model.pending_ticket(), Some(new_ticket));
    let redeemed_new = model
        .redeem_submission(sub_new)
        .expect("stale old ticket must not clear newer legitimate ticket");
    assert_eq!(model.pending_ticket(), None);
    redeemed_new.consume(|provider, generation, trimmed, _| {
        assert_eq!(provider, AccountCookieProvider::Netease);
        assert_eq!(generation, AccountCookieGeneration(17));
        assert_eq!(trimmed, "synth_new=17");
    });
    assert!(!model.authorize_and_consume_ticket(new_ticket));
}

#[test]
fn stale_ticket_callback_cannot_consume_or_revoke_newer_ticket() {
    let mut model = AccountCookieModel::new(open_snapshot(
        AccountCookieProvider::Netease,
        20,
        caps_all(),
    ));
    let mut input_a = ControlledInputState::for_model(&model);
    input_a.try_replace_from_paste("synth_a=20", true);
    let sub_a = model.submit_input(&mut input_a).0.expect("submission A");
    let ticket_a = sub_a.ticket();

    model.sync_snapshot(open_snapshot(
        AccountCookieProvider::Netease,
        21,
        caps_all(),
    ));
    let mut input_b = ControlledInputState::for_model(&model);
    input_b.try_replace_from_paste("synth_b=21", true);
    let sub_b = model.submit_input(&mut input_b).0.expect("submission B");
    let ticket_b = sub_b.ticket();
    assert_ne!(ticket_a.id(), ticket_b.id());
    assert_eq!(model.pending_ticket(), Some(ticket_b));

    // Stale callback A arriving first (auth check, failure-branch revoke, or redeem)
    // must never consume or revoke armed ticket B.
    assert!(!model.authorize_and_consume_ticket(ticket_a));
    assert_eq!(model.pending_ticket(), Some(ticket_b));
    assert!(!model.revoke_ticket(ticket_a));
    assert_eq!(model.pending_ticket(), Some(ticket_b));
    assert!(model.redeem_submission(sub_a).is_none());
    assert_eq!(model.pending_ticket(), Some(ticket_b));

    // Legitimate callback B still redeems exactly once.
    let redeemed_b = model
        .redeem_submission(sub_b)
        .expect("ticket B must remain armed after stale A");
    assert_eq!(model.pending_ticket(), None);
    redeemed_b.consume(|provider, generation, trimmed, _| {
        assert_eq!(provider, AccountCookieProvider::Netease);
        assert_eq!(generation, AccountCookieGeneration(21));
        assert_eq!(trimmed, "synth_b=21");
    });

    // Matching revoke_ticket still clears an armed ticket when the current session fails closed.
    model.sync_snapshot(open_snapshot(
        AccountCookieProvider::Bilibili,
        22,
        caps_all(),
    ));
    let mut input_c = ControlledInputState::for_model(&model);
    input_c.try_replace_from_paste("synth_c=22", true);
    let sub_c = model.submit_input(&mut input_c).0.expect("submission C");
    let ticket_c = sub_c.ticket();
    assert!(model.revoke_ticket(ticket_c));
    assert_eq!(model.pending_ticket(), None);
    assert!(model.redeem_submission(sub_c).is_none());
}

#[test]
fn raw_length_limit_and_header_rejection_match_account_service() {
    // Dot's exact regression: raw UTF-8 length checked BEFORE stripping/normalizing newlines.
    let oversized_nl = format!("{}a=b", "\n".repeat(MAX_COOKIE_BYTES + 1));
    assert_eq!(
        sanitize_cookie_input(&oversized_nl),
        Err(CookieEditError::TooLong)
    );

    let mut buf = MaskedCookieBuffer::new();
    buf.replace_all_from_paste("synth_keep=1").unwrap();
    let keep_len = buf.byte_len();
    assert_eq!(
        buf.replace_all_from_paste(&oversized_nl),
        Err(CookieEditError::TooLong)
    );
    assert_eq!(buf.byte_len(), keep_len);

    // Oversized raw string with leading `Cookie: ` fails before prefix stripping.
    let oversized_prefixed = format!("Cookie: {}", "a".repeat(MAX_COOKIE_BYTES));
    assert_eq!(
        sanitize_cookie_input(&oversized_prefixed),
        Err(CookieEditError::TooLong)
    );

    // Expanding newlines (`\n` -> `; `) allocate exact capacity once with zero Vec growth.
    let expanding = "a=1\nb=2\nc=3\nd=4"; // raw 15 bytes -> normalized 18 bytes
    let expanded_out = sanitize_cookie_input(expanding).unwrap();
    assert_eq!(expanded_out, b"a=1; b=2; c=3; d=4");
    assert_eq!(expanded_out.capacity(), expanded_out.len());

    let tab_and_nl = "a=1\t\nb=2"; // raw 8 bytes -> normalized 9 bytes
    let tab_out = sanitize_cookie_input(tab_and_nl).unwrap();
    assert_eq!(tab_out, b"a=1 ; b=2");
    assert_eq!(tab_out.capacity(), tab_out.len());

    // Exact MAX_COOKIE_BYTES after `\n` -> `; ` expansion succeeds in a single allocation.
    let prefix_pairs = "a=1\n".repeat(100); // raw 400 -> normalized 500 bytes including trailing "; "
    let filler_len = MAX_COOKIE_BYTES - 500 - 2; // "k=" + filler
    let exact_expanded = format!("{prefix_pairs}k={}", "x".repeat(filler_len));
    assert!(exact_expanded.len() < MAX_COOKIE_BYTES);
    let exact_out = sanitize_cookie_input(&exact_expanded).unwrap();
    assert_eq!(exact_out.len(), MAX_COOKIE_BYTES);
    assert_eq!(exact_out.capacity(), MAX_COOKIE_BYTES);

    // MAX_COOKIE_BYTES + 1 after expansion fails even when raw.len() < MAX_COOKIE_BYTES.
    let over_expanded = format!("{prefix_pairs}k={}", "x".repeat(filler_len + 1));
    assert!(over_expanded.len() < MAX_COOKIE_BYTES);
    assert_eq!(
        sanitize_cookie_input(&over_expanded),
        Err(CookieEditError::TooLong)
    );

    // All-newline expansion overflow (`raw.len() == 16383 <= 16384`, expanded > 16384).
    let many_pairs = format!("{}b=1", "a=1\n".repeat(4095));
    assert!(many_pairs.len() <= MAX_COOKIE_BYTES);
    assert_eq!(
        sanitize_cookie_input(&many_pairs),
        Err(CookieEditError::TooLong)
    );

    // Non-Cookie headers (multiline or single-line) are rejected instead of joined into Cookie.
    for bad_header in [
        "Host: example.com\r\nsynth_a=1",
        "Referer: https://example.com/?x=1\nCookie: synth_a=1",
        "Cookie: synth_a=1\r\nAuthorization: Bearer synth_tok",
        "synth_a=1\r\nnot_a_pair",
        "Authorization: Bearer synth_tok",
        "Host: example.com",
        "synth_a=1; X-Custom: foo=bar",
        "Cookie: Host: example.com",
    ] {
        assert_eq!(
            sanitize_cookie_input(bad_header),
            Err(CookieEditError::InvalidFormat),
            "expected InvalidFormat for {bad_header:?}"
        );
        assert_eq!(
            buf.replace_all_from_paste(bad_header),
            Err(CookieEditError::InvalidFormat)
        );
        assert_eq!(buf.byte_len(), keep_len);
    }

    // Valid multiline Cookie pairs and bare `Cookie:` header lines normalize cleanly.
    assert_eq!(
        sanitize_cookie_input("synth_a=1\r\nsynth_b=2\n"),
        Ok(b"synth_a=1; synth_b=2".to_vec())
    );
    assert_eq!(
        sanitize_cookie_input("synth_a=1;\nsynth_b=2"),
        Ok(b"synth_a=1;synth_b=2".to_vec())
    );
    assert_eq!(
        sanitize_cookie_input("Cookie:\r\nsynth_a=1"),
        Ok(b"Cookie: synth_a=1".to_vec())
    );
    assert_eq!(
        sanitize_cookie_input("Cookie:   \r\nsynth_a=1"),
        Ok(b"Cookie:   synth_a=1".to_vec())
    );

    // Zero-allocation prev_token_boundary edge cases.
    let mut tok_buf = MaskedCookieBuffer::new();
    assert_eq!(tok_buf.prev_token_boundary(0), 0);
    tok_buf.replace_all_from_paste("   ").unwrap();
    assert_eq!(tok_buf.prev_token_boundary(3), 0);
    tok_buf.replace_all_from_paste("a=1; ").unwrap();
    assert_eq!(tok_buf.prev_token_boundary(5), 2);
    tok_buf.replace_all_from_paste("  abc").unwrap();
    assert_eq!(tok_buf.prev_token_boundary(5), 2);
    tok_buf.replace_all_from_paste("a=b; c").unwrap();
    assert_eq!(tok_buf.prev_token_boundary(4), 2);

    // Direct field validator and submit-time validation match account_service.cpp:23-44.
    assert!(has_valid_cookie_fields("synth_a=1:2; synth_b=3"));
    assert!(has_valid_cookie_fields("Cookie: synth_a=1; Path=/; HttpOnly"));
    assert!(!has_valid_cookie_fields("synth_garbage"));
    assert!(!has_valid_cookie_fields("Authorization: Bearer synth_tok"));
    assert!(!has_valid_cookie_fields("Host: a=1"));
    assert!(!has_valid_cookie_fields("Cookie:   "));

    let mut model = AccountCookieModel::new(open_snapshot(
        AccountCookieProvider::Netease,
        1,
        caps_all(),
    ));
    let mut input = ControlledInputState::for_model(&model);
    assert_eq!(input.try_replace_char_range(None, "synth_garbage"), Some(Ok(true)));
    let (sub, out) = model.submit_input(&mut input);
    assert!(sub.is_none());
    assert!(!out.close_and_return_focus);
    assert_eq!(
        out.ui_event,
        Some(AccountCookieUiEvent::Notice {
            provider: Some(AccountCookieProvider::Netease),
            generation: AccountCookieGeneration(1),
            notice: AccountCookieNotice::InvalidOrTooLong,
        })
    );
}


#[test]
fn stale_input_cannot_submit_or_dismiss_new_provider() {
    let mut model = AccountCookieModel::new(open_snapshot(
        AccountCookieProvider::Netease, 1, caps_all(),
    ));
    let mut stale = ControlledInputState::for_model(&model);
    stale.try_replace_char_range(None, "synthetic_only=1").unwrap().unwrap();
    model.sync_snapshot(open_snapshot(AccountCookieProvider::Bilibili, 2, caps_all()));
    let mut fresh = ControlledInputState::for_model(&model);
    fresh.try_replace_char_range(None, "synthetic_only=2").unwrap().unwrap();
    assert!(model.submit_input(&mut stale).0.is_none());
    assert!(stale.buffer.is_empty());
    assert!(model.dismiss_input(&mut stale).is_none());
    assert!(model.is_open());
    let (submission, _) = model.submit_input(&mut fresh);
    assert!(submission.is_some());
}
