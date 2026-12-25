//! Pure controlled state model, non-`Debug` one-shot secret wrapper, masked
//! password buffer, capability gates, generation validation, prefix semantics,
//! and focus choreography for ListenFree's original `accountCookieDialog`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml`: lines 65-66, 140-141, 191,
//!   248-263, 1065-1096, 1283-1373
//! - `music_player_desktop/components/AlertDialog.qml`: lines 1-174
//! - `music_player_desktop/translations/en_US.json` & `en_US.tsv`
//! - `src/qmlbridge/account_service.{h,cpp}` (`MaxCookieBytes = 16 * 1024`,
//!   leading case-insensitive `Cookie:` prefix)
//!
//! Security & boundary contract:
//! - Pure UI model: zero networking, zero filesystem I/O, zero credential store
//!   writes, zero telemetry, zero background clipboard polling, and zero logging.
//! - [`AccountCookieSecret`] and [`AccountCookieSubmission`] deliberately omit
//!   `Debug`, `Display`, `Clone`, `Copy`, `PartialEq`, `Eq`, and serialization
//!   traits, and overwrite their heap bytes with volatile zeroes on clear/`Drop`.
//! - [`MaskedCookieBuffer`] stores UTF-8 bytes internally, renders only `•`
//!   (`\u{2022}`), redacts `Debug`, forbids copy/cut export, never returns
//!   plaintext from masked query helpers, and rejects over-limit edits
//!   atomically without silent truncation.
//! - [`AccountCookieCapabilities::default`] fails closed (all `false`).
//! - Stale snapshots (`next.generation < current.generation`) are ignored;
//!   re-opening, closing, cancel/Esc, provider switches, generation bumps,
//!   capability removal, and confirmed submission immediately zeroize secrets.
//! - Zero GPUI or external crate dependencies so this module compiles and runs
//!   standalone under `rustc --edition=2024 --test -D warnings`.

use std::{
    fmt,
    ops::Range,
    sync::atomic::{Ordering, compiler_fence},
};

use super::layout::PASSWORD_MASK_CHAR;

/// Upstream `MaxCookieBytes` (`src/qmlbridge/account_service.cpp:16`).
pub const MAX_COOKIE_BYTES: usize = 16 * 1024;

/// Upper bound on masked bullet glyphs shaped at once so a 16 KiB Cookie still
/// shapes in O(1) time per edit at 165 Hz.
pub const MAX_SHAPED_MASK_CHARS: usize = 256;

const COOKIE_PREFIX: &str = "cookie:";

// ---------------------------------------------------------------------------
// Memory wiping helpers (volatile zeroing without external dependencies)
// ---------------------------------------------------------------------------

pub(crate) fn zeroize_bytes(bytes: &mut [u8]) {
    for slot in bytes.iter_mut() {
        // SAFETY: `slot` is an aligned, initialized, uniquely borrowed byte.
        unsafe {
            std::ptr::write_volatile(slot, 0);
        }
    }
    compiler_fence(Ordering::SeqCst);
}

pub(crate) fn zeroize_vec(buf: &mut Vec<u8>) {
    zeroize_bytes(buf.as_mut_slice());
    buf.clear();
}

pub(crate) fn zeroize_string(text: &mut String) {
    // SAFETY: writing ASCII NUL (`0u8`) over every byte preserves UTF-8 validity.
    let bytes = unsafe { text.as_bytes_mut() };
    zeroize_bytes(bytes);
    text.clear();
}

// ---------------------------------------------------------------------------
// Providers, locale, theme, motion style, generation, capabilities
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AccountCookieProvider {
    Netease,
    Bilibili,
}

impl AccountCookieProvider {
    pub const fn provider_id(self) -> &'static str {
        match self {
            Self::Netease => "netease",
            Self::Bilibili => "bilibili",
        }
    }

    pub const fn setting_key(self) -> &'static str {
        match self {
            Self::Netease => "account.netease.inputCookie",
            Self::Bilibili => "account.bilibili.inputCookie",
        }
    }

    pub fn from_provider_id(id: &str) -> Option<Self> {
        match id {
            "netease" => Some(Self::Netease),
            "bilibili" => Some(Self::Bilibili),
            _ => None,
        }
    }

    pub fn from_setting_key(key: &str) -> Option<Self> {
        match key {
            "account.netease.inputCookie" => Some(Self::Netease),
            "account.bilibili.inputCookie" => Some(Self::Bilibili),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccountCookieCopy {
    pub title: &'static str,
    pub netease_prefix: &'static str,
    pub bilibili_prefix: &'static str,
    pub message_body: &'static str,
    pub placeholder: &'static str,
    pub paste: &'static str,
    pub paste_unavailable: &'static str,
    pub save: &'static str,
    pub save_unavailable: &'static str,
    pub cancel: &'static str,
    pub notice_enter_cookie: &'static str,
    pub notice_invalid_or_too_long: &'static str,
    pub notice_unavailable: &'static str,
    pub notice_busy: &'static str,
}

impl AccountCookieCopy {
    pub fn message_for(self, provider: AccountCookieProvider) -> String {
        let prefix = match provider {
            AccountCookieProvider::Netease => self.netease_prefix,
            AccountCookieProvider::Bilibili => self.bilibili_prefix,
        };
        format!("{prefix}{}", self.message_body)
    }
}

/// Exact Chinese strings from `SettingsPage.qml:1289-1361` and `en_US.json:565`.
pub const COPY_ZH: AccountCookieCopy = AccountCookieCopy {
    title: "请输入 Cookie",
    netease_prefix: "登录网易云音乐。",
    bilibili_prefix: "登录哔哩哔哩。",
    message_body: "粘贴已登录网页请求头中的完整 Cookie，也支持带 Cookie: 前缀。验证成功后会安全保存。",
    placeholder: "粘贴 Cookie",
    paste: "粘贴",
    paste_unavailable: "当前不可粘贴",
    save: "保存",
    save_unavailable: "安全凭据服务暂不可用",
    cancel: "取消",
    notice_enter_cookie: "请输入 Cookie",
    notice_invalid_or_too_long: "Cookie 格式无效或过长，请粘贴请求头中的完整 Cookie。",
    notice_unavailable: "安全凭据服务暂不可用",
    notice_busy: "正在验证账号，请稍候。",
};

/// English copy using upstream `en_US.json` / `en_US.tsv` strings where present.
/// Note: upstream omits translations for `message_body` and `paste`; concise
/// direct translations are supplied below.
pub const COPY_EN: AccountCookieCopy = AccountCookieCopy {
    title: "Enter Cookie",
    netease_prefix: "Log in to NetEase Cloud Music.",
    bilibili_prefix: "Log in to Bilibili.",
    message_body: " Paste the complete Cookie header from a signed-in session; a Cookie: prefix is also supported. Saved securely after verification.",
    placeholder: "Paste Cookie",
    paste: "Paste",
    paste_unavailable: "Paste is unavailable",
    save: "Save",
    save_unavailable: "Secure credential service unavailable",
    cancel: "Cancel",
    notice_enter_cookie: "Enter Cookie",
    notice_invalid_or_too_long: "Invalid or oversized Cookie. Paste the complete Cookie request header.",
    notice_unavailable: "Secure credential service unavailable",
    notice_busy: "Account verification is in progress.",
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccountCookieLocale {
    #[default]
    ZhCn,
    EnUs,
}

impl AccountCookieLocale {
    pub const fn from_is_chinese(is_chinese: bool) -> Self {
        if is_chinese { Self::ZhCn } else { Self::EnUs }
    }

    pub const fn copy(self) -> &'static AccountCookieCopy {
        match self {
            Self::ZhCn => &COPY_ZH,
            Self::EnUs => &COPY_EN,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccountCookieTheme {
    #[default]
    Light,
    Dark,
}

impl AccountCookieTheme {
    pub const fn from_dark_mode(dark_mode: bool) -> Self {
        if dark_mode { Self::Dark } else { Self::Light }
    }

    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccountCookieMotionStyle {
    #[default]
    Elegant,
    Bright,
}

/// Monotonic host snapshot generation. Stale snapshots are dropped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AccountCookieGeneration(pub u64);

/// Explicit per-provider capability gate. Defaults to closed (all `false`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AccountCookieCapabilities {
    pub netease_save: bool,
    pub bilibili_save: bool,
    pub explicit_paste: bool,
}

impl AccountCookieCapabilities {
    pub const fn all_disabled() -> Self {
        Self {
            netease_save: false,
            bilibili_save: false,
            explicit_paste: false,
        }
    }

    pub const fn can_save(self, provider: AccountCookieProvider) -> bool {
        match provider {
            AccountCookieProvider::Netease => self.netease_save,
            AccountCookieProvider::Bilibili => self.bilibili_save,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountCookieNotice {
    EnterCookie,
    InvalidOrTooLong,
    Unavailable,
    Busy,
}

impl AccountCookieNotice {
    pub const fn text(self, locale: AccountCookieLocale) -> &'static str {
        let copy = locale.copy();
        match self {
            Self::EnterCookie => copy.notice_enter_cookie,
            Self::InvalidOrTooLong => copy.notice_invalid_or_too_long,
            Self::Unavailable => copy.notice_unavailable,
            Self::Busy => copy.notice_busy,
        }
    }
}

/// Non-secret host snapshot driving the controlled modal view.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountCookieSnapshot {
    pub open: bool,
    pub provider: Option<AccountCookieProvider>,
    pub generation: AccountCookieGeneration,
    pub busy: bool,
    pub cancelable: bool,
    pub capabilities: AccountCookieCapabilities,
    pub locale: AccountCookieLocale,
    pub theme: AccountCookieTheme,
    pub reduced_motion: bool,
    pub motion_style: AccountCookieMotionStyle,
    pub overlay_corner_radius: f32,
}

impl AccountCookieSnapshot {
    pub fn closed_default() -> Self {
        Self {
            open: false,
            provider: None,
            generation: AccountCookieGeneration(0),
            busy: false,
            cancelable: true,
            capabilities: AccountCookieCapabilities::all_disabled(),
            locale: AccountCookieLocale::ZhCn,
            theme: AccountCookieTheme::Light,
            reduced_motion: false,
            motion_style: AccountCookieMotionStyle::Elegant,
            overlay_corner_radius: 0.0,
        }
    }

    pub fn effective_open(&self) -> bool {
        self.open && self.provider.is_some()
    }
}

/// Non-secret UI events safe for `Debug` inspection and host dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountCookieUiEvent {
    Dismissed {
        provider: Option<AccountCookieProvider>,
        generation: AccountCookieGeneration,
    },
    Notice {
        provider: Option<AccountCookieProvider>,
        generation: AccountCookieGeneration,
        notice: AccountCookieNotice,
    },
}

// ---------------------------------------------------------------------------
// One-shot non-Debug secret wrapper & submission capsule
// ---------------------------------------------------------------------------

/// Owned transient Cookie payload. Intentionally omits `Debug`, `Display`,
/// `Clone`, `Copy`, `PartialEq`, `Eq`, and serialization traits, and wipes its
/// buffer with volatile zeroes on drop.
pub struct AccountCookieSecret {
    bytes: Vec<u8>,
    had_cookie_prefix: bool,
}

impl AccountCookieSecret {
    fn from_trimmed_utf8(bytes: Vec<u8>, had_cookie_prefix: bool) -> Self {
        Self {
            bytes,
            had_cookie_prefix,
        }
    }

    pub fn byte_len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn had_cookie_prefix(&self) -> bool {
        self.had_cookie_prefix
    }

    /// Returns the trimmed input text (preserving an optional `Cookie:` prefix,
    /// matching `SettingsPage.qml:1359`).
    pub fn expose_trimmed(&self) -> &str {
        // SAFETY: `AccountCookieSecret` is only ever constructed from valid UTF-8.
        std::str::from_utf8(&self.bytes).unwrap_or("")
    }

    /// Returns the trimmed input with a single leading ASCII case-insensitive
    /// `Cookie:` header prefix and subsequent whitespace removed. Internal
    /// colons or per-line prefixes remain untouched for backend parsing.
    pub fn expose_without_leading_prefix(&self) -> &str {
        strip_leading_cookie_prefix(self.expose_trimmed()).0
    }

    /// Consumes the secret in a single closure call and immediately zeroes it.
    pub fn consume<R>(mut self, f: impl FnOnce(&str, bool) -> R) -> R {
        let out = {
            let trimmed = std::str::from_utf8(&self.bytes).unwrap_or("");
            f(trimmed, self.had_cookie_prefix)
        };
        zeroize_vec(&mut self.bytes);
        out
    }
}

impl Drop for AccountCookieSecret {
    fn drop(&mut self) {
        zeroize_vec(&mut self.bytes);
    }
}

/// One-shot save submission delivered only on explicit confirmation when host
/// capability and generation checks pass. Intentionally omits `Debug`/`Display`.
pub struct AccountCookieSubmission {
    provider: AccountCookieProvider,
    generation: AccountCookieGeneration,
    secret: AccountCookieSecret,
}

impl AccountCookieSubmission {
    pub fn provider(&self) -> AccountCookieProvider {
        self.provider
    }

    pub fn generation(&self) -> AccountCookieGeneration {
        self.generation
    }

    pub fn byte_len(&self) -> usize {
        self.secret.byte_len()
    }

    pub fn had_cookie_prefix(&self) -> bool {
        self.secret.had_cookie_prefix()
    }

    pub fn into_parts(self) -> (AccountCookieProvider, AccountCookieGeneration, AccountCookieSecret) {
        (self.provider, self.generation, self.secret)
    }

    pub fn consume<R>(
        self,
        f: impl FnOnce(AccountCookieProvider, AccountCookieGeneration, &str, bool) -> R,
    ) -> R {
        let provider = self.provider;
        let generation = self.generation;
        self.secret
            .consume(|text, had_prefix| f(provider, generation, text, had_prefix))
    }
}

/// Returns `(remainder, had_prefix)` after stripping at most one leading ASCII
/// case-insensitive `Cookie:` prefix and surrounding whitespace.
pub fn strip_leading_cookie_prefix(input: &str) -> (&str, bool) {
    let trimmed = input.trim();
    if trimmed.len() >= COOKIE_PREFIX.len()
        && trimmed
            .as_bytes()
            .get(..COOKIE_PREFIX.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(COOKIE_PREFIX.as_bytes()))
    {
        (trimmed[COOKIE_PREFIX.len()..].trim(), true)
    } else {
        (trimmed, false)
    }
}

// ---------------------------------------------------------------------------
// Masked UTF-8 Cookie input buffer (zero plaintext exposure)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CookieEditError {
    InvalidControlChar,
    TooLong,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaskedSlice {
    pub scroll_char: usize,
    pub visible_chars: usize,
    pub selected_local: Option<Range<usize>>,
    pub marked_local: Option<Range<usize>>,
    pub cursor_local: usize,
}

/// Stores the transient Cookie bytes in a mutable `Vec<u8>` (never `SharedString`),
/// wipes replaced/cleared memory with volatile zeroes, and only exposes masked
/// bullet indices and metadata. `Debug` is explicitly redacted.
pub struct MaskedCookieBuffer {
    bytes: Vec<u8>,
    char_count: usize,
    selected_chars: Range<usize>,
    selection_reversed: bool,
    marked_chars: Option<Range<usize>>,
    version: u64,
}

impl Default for MaskedCookieBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for MaskedCookieBuffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MaskedCookieBuffer")
            .field("byte_len", &self.bytes.len())
            .field("char_count", &self.char_count)
            .field("selected_chars", &self.selected_chars)
            .field("selection_reversed", &self.selection_reversed)
            .field("has_marked", &self.marked_chars.is_some())
            .field("version", &self.version)
            .field("value", &"[REDACTED]")
            .finish()
    }
}

impl Drop for MaskedCookieBuffer {
    fn drop(&mut self) {
        self.clear_and_zeroize();
    }
}

impl MaskedCookieBuffer {
    pub const fn new() -> Self {
        Self {
            bytes: Vec::new(),
            char_count: 0,
            selected_chars: 0..0,
            selection_reversed: false,
            marked_chars: None,
            version: 0,
        }
    }

    pub fn byte_len(&self) -> usize {
        self.bytes.len()
    }

    pub fn char_count(&self) -> usize {
        self.char_count
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn selected_char_range(&self) -> Range<usize> {
        self.selected_chars.clone()
    }

    pub fn selection_reversed(&self) -> bool {
        self.selection_reversed
    }

    pub fn marked_char_range(&self) -> Option<Range<usize>> {
        self.marked_chars.clone()
    }

    pub fn cursor_char(&self) -> usize {
        if self.selection_reversed {
            self.selected_chars.start
        } else {
            self.selected_chars.end
        }
    }

    /// Returns masked bullets (`•`) for a char range so IME/accessibility
    /// queries (`EntityInputHandler::text_for_range`) never expose plaintext.
    pub fn masked_text_for_char_range(&self, range_chars: Range<usize>) -> (Range<usize>, String) {
        let start = range_chars.start.min(self.char_count);
        let end = range_chars.end.min(self.char_count).max(start);
        let len = end - start;
        let mut out = String::with_capacity(len * PASSWORD_MASK_CHAR.len_utf8());
        for _ in 0..len {
            out.push(PASSWORD_MASK_CHAR);
        }
        (start..end, out)
    }

    /// Builds the bounded visible masked slice around `scroll_char`, clamping
    /// shaping cost to at most `MAX_SHAPED_MASK_CHARS` bullets.
    pub fn compute_masked_slice(&self, scroll_char: usize, fit_chars: usize) -> MaskedSlice {
        let fit = fit_chars.clamp(1, MAX_SHAPED_MASK_CHARS);
        let max_scroll = self.char_count.saturating_sub(1);
        let mut scroll = scroll_char.min(max_scroll);
        let cursor = self.cursor_char();
        let margin = 2.min(fit / 2);

        if self.char_count <= fit {
            scroll = 0;
        } else if cursor < scroll.saturating_add(margin) {
            scroll = cursor.saturating_sub(margin);
        } else if cursor >= scroll.saturating_add(fit.saturating_sub(margin)) {
            let desired_end = cursor.saturating_add(margin).saturating_add(1);
            scroll = desired_end.saturating_sub(fit).min(self.char_count - fit);
        }

        let visible_chars = self
            .char_count
            .saturating_sub(scroll)
            .min(fit.saturating_add(4))
            .min(MAX_SHAPED_MASK_CHARS);
        let slice_end = scroll + visible_chars;

        let map_opt = |r: &Range<usize>| -> Option<Range<usize>> {
            if r.is_empty() || r.end <= scroll || r.start >= slice_end {
                None
            } else {
                Some((r.start.max(scroll) - scroll)..(r.end.min(slice_end) - scroll))
            }
        };

        let selected_local = map_opt(&self.selected_chars);
        let marked_local = self.marked_chars.as_ref().and_then(map_opt);
        let cursor_local = cursor.clamp(scroll, slice_end) - scroll;

        MaskedSlice {
            scroll_char: scroll,
            visible_chars,
            selected_local,
            marked_local,
            cursor_local,
        }
    }

    pub fn clear_and_zeroize(&mut self) -> bool {
        let changed = !self.bytes.is_empty()
            || self.selected_chars != (0..0)
            || self.marked_chars.is_some();
        zeroize_vec(&mut self.bytes);
        self.char_count = 0;
        self.selected_chars = 0..0;
        self.selection_reversed = false;
        self.marked_chars = None;
        if changed {
            self.version = self.version.wrapping_add(1);
        }
        changed
    }

    pub fn move_to(&mut self, char_offset: usize) -> bool {
        let c = char_offset.min(self.char_count);
        if self.selected_chars == (c..c) && !self.selection_reversed {
            return false;
        }
        self.selected_chars = c..c;
        self.selection_reversed = false;
        true
    }

    pub fn select_to(&mut self, char_offset: usize) -> bool {
        let c = char_offset.min(self.char_count);
        let before = (self.selected_chars.clone(), self.selection_reversed);
        if self.selection_reversed {
            self.selected_chars.start = c;
        } else {
            self.selected_chars.end = c;
        }
        if self.selected_chars.end < self.selected_chars.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_chars = self.selected_chars.end..self.selected_chars.start;
        }
        (self.selected_chars.clone(), self.selection_reversed) != before
    }

    pub fn select_all(&mut self) -> bool {
        let before = (self.selected_chars.clone(), self.selection_reversed);
        self.selected_chars = 0..self.char_count;
        self.selection_reversed = false;
        (self.selected_chars.clone(), self.selection_reversed) != before
    }

    pub fn unmark(&mut self) -> bool {
        if self.marked_chars.take().is_some() {
            self.version = self.version.wrapping_add(1);
            true
        } else {
            false
        }
    }

    pub fn delete_backward(&mut self) -> Result<bool, CookieEditError> {
        if self.selected_chars.is_empty() && self.marked_chars.is_none() {
            let cur = self.cursor_char();
            if cur == 0 {
                return Ok(false);
            }
            self.selected_chars = (cur - 1)..cur;
            self.selection_reversed = false;
        }
        self.replace_char_range(None, "")
    }

    pub fn delete_forward(&mut self) -> Result<bool, CookieEditError> {
        if self.selected_chars.is_empty() && self.marked_chars.is_none() {
            let cur = self.cursor_char();
            if cur >= self.char_count {
                return Ok(false);
            }
            self.selected_chars = cur..(cur + 1);
            self.selection_reversed = false;
        }
        self.replace_char_range(None, "")
    }

    pub fn delete_word_backward(&mut self) -> Result<bool, CookieEditError> {
        if self.selected_chars.is_empty() && self.marked_chars.is_none() {
            let cur = self.cursor_char();
            let target = self.prev_token_boundary(cur);
            if target == cur {
                return Ok(false);
            }
            self.selected_chars = target..cur;
            self.selection_reversed = false;
        }
        self.replace_char_range(None, "")
    }

    pub fn delete_word_forward(&mut self) -> Result<bool, CookieEditError> {
        if self.selected_chars.is_empty() && self.marked_chars.is_none() {
            let cur = self.cursor_char();
            let target = self.next_token_boundary(cur);
            if target == cur {
                return Ok(false);
            }
            self.selected_chars = cur..target;
            self.selection_reversed = false;
        }
        self.replace_char_range(None, "")
    }

    pub fn prev_token_boundary(&self, char_offset: usize) -> usize {
        let s = self.as_utf8_str();
        let mut chars: Vec<(usize, char)> = s.chars().enumerate().collect();
        chars.truncate(char_offset.min(chars.len()));
        while let Some((_, ch)) = chars.last() {
            if is_cookie_delimiter(*ch) {
                chars.pop();
            } else {
                break;
            }
        }
        while let Some((_, ch)) = chars.last() {
            if !is_cookie_delimiter(*ch) {
                chars.pop();
            } else {
                break;
            }
        }
        chars.len()
    }

    pub fn next_token_boundary(&self, char_offset: usize) -> usize {
        let s = self.as_utf8_str();
        let mut idx = 0usize;
        let mut seen_non_delim = false;
        for ch in s.chars() {
            if idx < char_offset {
                idx += 1;
                continue;
            }
            if is_cookie_delimiter(ch) {
                if seen_non_delim {
                    return idx;
                }
            } else {
                seen_non_delim = true;
            }
            idx += 1;
        }
        idx
    }

    /// Replaces the entire buffer atomically (matching `SettingsPage.qml:1346-1348`
    /// explicit Paste button: `forceActiveFocus(); selectAll(); paste()`).
    /// Fails atomically without mutating existing contents if invalid or oversized.
    pub fn replace_all_from_paste(&mut self, raw: &str) -> Result<bool, CookieEditError> {
        self.replace_char_range(Some(0..self.char_count), raw)
    }

    /// Inserts or replaces a character range atomically. Returns `Err(TooLong)`
    /// without truncating or corrupting the existing buffer when the result
    /// would exceed `MAX_COOKIE_BYTES`.
    pub fn replace_char_range(
        &mut self,
        range_chars: Option<Range<usize>>,
        new_text: &str,
    ) -> Result<bool, CookieEditError> {
        let mut sanitized = sanitize_cookie_input(new_text)?;
        let edit_chars = self.resolve_edit_range(range_chars);
        let edit_bytes = self.byte_range_for_chars(&edit_chars);
        let res = self.apply_sanitized_bytes(edit_bytes, &sanitized, None, false);
        zeroize_vec(&mut sanitized);
        res
    }

    /// IME composition update: masks composed text on screen and keeps secret
    /// bytes bounded and zeroizable.
    pub fn replace_and_mark_char_range(
        &mut self,
        range_chars: Option<Range<usize>>,
        new_text: &str,
        new_selected_utf16_in_new_text: Option<Range<usize>>,
    ) -> Result<bool, CookieEditError> {
        let mut sanitized = sanitize_cookie_input(new_text)?;
        let edit_chars = self.resolve_edit_range(range_chars);
        let edit_bytes = self.byte_range_for_chars(&edit_chars);
        let res = self.apply_sanitized_bytes(
            edit_bytes,
            &sanitized,
            new_selected_utf16_in_new_text,
            true,
        );
        zeroize_vec(&mut sanitized);
        res
    }

    /// Consumes and zeroizes the buffer after trimming outer whitespace.
    /// Rejects empty, whitespace-only, and prefix-only (`"Cookie:   "`) input.
    fn take_validated_secret(&mut self) -> Result<AccountCookieSecret, AccountCookieNotice> {
        let raw = self.as_utf8_str();
        let trimmed = raw.trim();
        let (without_prefix, had_prefix) = strip_leading_cookie_prefix(trimmed);
        if without_prefix.is_empty() {
            // Do not keep stray whitespace or bare "Cookie:" lingering in memory.
            self.clear_and_zeroize();
            return Err(AccountCookieNotice::EnterCookie);
        }
        if trimmed.len() > MAX_COOKIE_BYTES {
            return Err(AccountCookieNotice::InvalidOrTooLong);
        }
        let secret_bytes = trimmed.as_bytes().to_vec();
        self.clear_and_zeroize();
        Ok(AccountCookieSecret::from_trimmed_utf8(
            secret_bytes,
            had_prefix,
        ))
    }

    fn as_utf8_str(&self) -> &str {
        std::str::from_utf8(&self.bytes).unwrap_or("")
    }

    fn resolve_edit_range(&self, range_chars: Option<Range<usize>>) -> Range<usize> {
        let raw = range_chars
            .or_else(|| self.marked_chars.clone())
            .unwrap_or_else(|| self.selected_chars.clone());
        let start = raw.start.min(self.char_count);
        let end = raw.end.min(self.char_count).max(start);
        start..end
    }

    fn byte_range_for_chars(&self, range_chars: &Range<usize>) -> Range<usize> {
        let s = self.as_utf8_str();
        let mut start_byte = None;
        let mut end_byte = None;
        for (idx, (byte_idx, _)) in s.char_indices().enumerate() {
            if idx == range_chars.start {
                start_byte = Some(byte_idx);
            }
            if idx == range_chars.end {
                end_byte = Some(byte_idx);
                break;
            }
        }
        let start = start_byte.unwrap_or(s.len());
        let end = end_byte.unwrap_or(s.len());
        start..end.max(start)
    }

    fn apply_sanitized_bytes(
        &mut self,
        edit_bytes: Range<usize>,
        sanitized_bytes: &[u8],
        new_selected_utf16_in_new_text: Option<Range<usize>>,
        mark_inserted: bool,
    ) -> Result<bool, CookieEditError> {
        let removed_len = edit_bytes.end.saturating_sub(edit_bytes.start);
        let new_len = self
            .bytes
            .len()
            .saturating_sub(removed_len)
            .checked_add(sanitized_bytes.len())
            .ok_or(CookieEditError::TooLong)?;
        if new_len > MAX_COOKIE_BYTES {
            return Err(CookieEditError::TooLong);
        }

        let sanitized_str =
            std::str::from_utf8(sanitized_bytes).map_err(|_| CookieEditError::InvalidControlChar)?;
        let start_char = self.as_utf8_str()[..edit_bytes.start].chars().count();
        let inserted_chars = sanitized_str.chars().count();

        let mut next = Vec::with_capacity(new_len);
        next.extend_from_slice(&self.bytes[..edit_bytes.start]);
        next.extend_from_slice(sanitized_bytes);
        next.extend_from_slice(&self.bytes[edit_bytes.end..]);

        // Wipe the previous heap buffer before dropping it.
        zeroize_vec(&mut self.bytes);
        self.bytes = next;
        self.char_count = std::str::from_utf8(&self.bytes)
            .map(|s| s.chars().count())
            .unwrap_or(0);

        if mark_inserted {
            if inserted_chars > 0 {
                self.marked_chars = Some(start_char..start_char + inserted_chars);
            } else {
                self.marked_chars = None;
            }
            self.selected_chars = match new_selected_utf16_in_new_text {
                Some(sel) => {
                    let s = char_offset_from_utf16(sanitized_str, sel.start);
                    let e = char_offset_from_utf16(sanitized_str, sel.end).max(s);
                    (start_char + s)..(start_char + e)
                }
                None => {
                    let end = start_char + inserted_chars;
                    end..end
                }
            };
        } else {
            self.marked_chars = None;
            let end = start_char + inserted_chars;
            self.selected_chars = end..end;
        }
        self.selection_reversed = false;
        self.version = self.version.wrapping_add(1);
        Ok(true)
    }
}

fn is_cookie_delimiter(ch: char) -> bool {
    ch.is_whitespace() || ch == ';' || ch == '='
}

/// Converts a UTF-16 code-unit offset inside `text` to a Unicode scalar (`char`)
/// offset, clamped to `text.chars().count()`.
pub fn char_offset_from_utf16(text: &str, utf16_offset: usize) -> usize {
    let mut chars = 0usize;
    let mut units = 0usize;
    for ch in text.chars() {
        if units >= utf16_offset {
            break;
        }
        units += ch.len_utf16();
        chars += 1;
    }
    chars
}

/// Maps `•` pixel/byte offsets back to local char count without touching secrets.
pub const fn mask_byte_offset(local_chars: usize) -> usize {
    local_chars * PASSWORD_MASK_CHAR.len_utf8()
}

/// Rejects ASCII control characters (except `\r`, `\n`, `\t`), collapses inner
/// line breaks between non-empty segments into `"; "` for single-line input,
/// trims outer line breaks, and converts tabs to `' '`.
/// Returns an owned `Vec<u8>` so callers can zeroize it immediately.
pub fn sanitize_cookie_input(raw: &str) -> Result<Vec<u8>, CookieEditError> {
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    for ch in raw.chars() {
        let code = ch as u32;
        if (code < 0x20 && ch != '\r' && ch != '\n' && ch != '\t') || code == 0x7F {
            return Err(CookieEditError::InvalidControlChar);
        }
    }

    let mut out = Vec::with_capacity(raw.len().min(MAX_COOKIE_BYTES + 1));
    let mut pending_break = false;
    let mut wrote_any = false;
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' || ch == '\n' {
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            if wrote_any {
                pending_break = true;
            }
            continue;
        }
        let normalized = if ch == '\t' { ' ' } else { ch };
        if pending_break {
            // Avoid double separators if the next segment already begins with `;`.
            if normalized != ';' && !out.ends_with(b";") && !out.ends_with(b"; ") {
                if out.len() + 2 > MAX_COOKIE_BYTES {
                    zeroize_vec(&mut out);
                    return Err(CookieEditError::TooLong);
                }
                out.extend_from_slice(b"; ");
            }
            pending_break = false;
        }
        let mut buf = [0u8; 4];
        let enc = normalized.encode_utf8(&mut buf);
        if out.len() + enc.len() > MAX_COOKIE_BYTES {
            zeroize_vec(&mut out);
            return Err(CookieEditError::TooLong);
        }
        out.extend_from_slice(enc.as_bytes());
        wrote_any = true;
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Controlled dialog state machine
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotEffects {
    pub accepted: bool,
    pub clear_input: bool,
    pub focus_input: bool,
    pub return_focus: bool,
}

impl SnapshotEffects {
    const fn ignored() -> Self {
        Self {
            accepted: false,
            clear_input: false,
            focus_input: false,
            return_focus: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubmitOutcome {
    pub ui_event: Option<AccountCookieUiEvent>,
    pub close_and_return_focus: bool,
}

pub struct AccountCookieModel {
    snapshot: AccountCookieSnapshot,
    active_notice: Option<AccountCookieNotice>,
    pending_focus_input: bool,
    pending_return_focus: bool,
}

impl fmt::Debug for AccountCookieModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountCookieModel")
            .field("snapshot", &self.snapshot)
            .field("active_notice", &self.active_notice)
            .field("pending_focus_input", &self.pending_focus_input)
            .field("pending_return_focus", &self.pending_return_focus)
            .finish()
    }
}

impl AccountCookieModel {
    pub fn new(initial: AccountCookieSnapshot) -> Self {
        let mut snapshot = initial;
        if snapshot.open && snapshot.provider.is_none() {
            // Fail closed when host asks to open without a recognized provider.
            snapshot.open = false;
        }
        let open = snapshot.effective_open();
        Self {
            snapshot,
            active_notice: None,
            pending_focus_input: open,
            pending_return_focus: false,
        }
    }

    pub fn snapshot(&self) -> &AccountCookieSnapshot {
        &self.snapshot
    }

    pub fn is_open(&self) -> bool {
        self.snapshot.effective_open()
    }

    pub fn provider(&self) -> Option<AccountCookieProvider> {
        self.snapshot.provider
    }

    pub fn generation(&self) -> AccountCookieGeneration {
        self.snapshot.generation
    }

    pub fn active_notice(&self) -> Option<AccountCookieNotice> {
        self.active_notice
    }

    pub fn set_notice(&mut self, notice: Option<AccountCookieNotice>) {
        self.active_notice = notice;
    }

    pub fn can_edit(&self) -> bool {
        self.can_save()
    }

    pub fn can_paste(&self) -> bool {
        self.can_save() && self.snapshot.capabilities.explicit_paste
    }

    pub fn can_save(&self) -> bool {
        let Some(provider) = self.snapshot.provider else {
            return false;
        };
        self.is_open() && self.snapshot.capabilities.can_save(provider) && !self.snapshot.busy
    }

    pub fn can_cancel(&self) -> bool {
        self.is_open() && self.snapshot.cancelable
    }

    pub fn take_pending_focus_input(&mut self) -> bool {
        std::mem::take(&mut self.pending_focus_input)
    }

    pub fn take_pending_return_focus(&mut self) -> bool {
        std::mem::take(&mut self.pending_return_focus)
    }

    /// Synchronizes an authoritative host snapshot.
    ///
    /// Clears the transient password buffer immediately on:
    /// - closing (`true -> false`),
    /// - reopening (`false -> true`),
    /// - provider change (`Netease <-> Bilibili` or `None`),
    /// - generation bump (`next.generation > current.generation`),
    /// - capability removal (`can_save` turns `false` while open).
    ///
    /// Stale snapshots (`next.generation < current.generation`) are ignored.
    pub fn sync_snapshot(&mut self, mut next: AccountCookieSnapshot) -> SnapshotEffects {
        if next.generation < self.snapshot.generation {
            return SnapshotEffects::ignored();
        }
        if next.open && next.provider.is_none() {
            next.open = false;
        }

        let prev_open = self.is_open();
        let next_open = next.effective_open();
        let prev_provider = self.snapshot.provider;
        let next_provider = next.provider;
        let prev_gen = self.snapshot.generation;
        let next_gen = next.generation;
        let prev_can_save = prev_provider.is_some_and(|p| self.snapshot.capabilities.can_save(p));
        let next_can_save = next_provider.is_some_and(|p| next.capabilities.can_save(p));

        let open_edge = !prev_open && next_open;
        let close_edge = prev_open && !next_open;
        let provider_changed = prev_provider != next_provider;
        let gen_changed = next_gen > prev_gen;
        let capability_revoked = prev_can_save && !next_can_save;

        let clear_input =
            open_edge || close_edge || provider_changed || gen_changed || capability_revoked;
        if clear_input {
            self.active_notice = None;
        }
        if open_edge || (next_open && (provider_changed || gen_changed)) {
            self.pending_focus_input = true;
        }
        if close_edge {
            self.pending_return_focus = true;
            self.pending_focus_input = false;
        }

        self.snapshot = next;
        SnapshotEffects {
            accepted: true,
            clear_input,
            focus_input: self.pending_focus_input,
            return_focus: self.pending_return_focus,
        }
    }

    /// Cancels/dismisses the dialog (Cancel button, Escape key, or backdrop tap).
    /// Always clears and zeroizes the buffer before reporting `Dismissed`.
    pub fn dismiss(&mut self, buffer: &mut MaskedCookieBuffer) -> Option<AccountCookieUiEvent> {
        if !self.is_open() || !self.snapshot.cancelable {
            return None;
        }
        buffer.clear_and_zeroize();
        let provider = self.snapshot.provider;
        let generation = self.snapshot.generation;
        self.snapshot.open = false;
        self.active_notice = None;
        self.pending_focus_input = false;
        self.pending_return_focus = true;
        Some(AccountCookieUiEvent::Dismissed {
            provider,
            generation,
        })
    }

    /// Handles an explicit Save button click or Enter inside the password input.
    ///
    /// Returns `(Some(submission), outcome)` ONLY when:
    /// 1. the dialog is open for a valid provider,
    /// 2. host capability allows saving for that provider and `!busy`,
    /// 3. the Cookie passes empty/prefix/length validation.
    ///
    /// On success, `buffer` is immediately zeroized and the dialog closes.
    pub fn submit(
        &mut self,
        buffer: &mut MaskedCookieBuffer,
    ) -> (Option<AccountCookieSubmission>, SubmitOutcome) {
        if !self.is_open() {
            return (
                None,
                SubmitOutcome {
                    ui_event: None,
                    close_and_return_focus: false,
                },
            );
        }
        let Some(provider) = self.snapshot.provider else {
            buffer.clear_and_zeroize();
            self.snapshot.open = false;
            return (
                None,
                SubmitOutcome {
                    ui_event: None,
                    close_and_return_focus: true,
                },
            );
        };
        let generation = self.snapshot.generation;
        if self.snapshot.busy {
            self.active_notice = Some(AccountCookieNotice::Busy);
            return (
                None,
                SubmitOutcome {
                    ui_event: Some(AccountCookieUiEvent::Notice {
                        provider: Some(provider),
                        generation,
                        notice: AccountCookieNotice::Busy,
                    }),
                    close_and_return_focus: false,
                },
            );
        }
        if !self.snapshot.capabilities.can_save(provider) {
            buffer.clear_and_zeroize();
            self.active_notice = Some(AccountCookieNotice::Unavailable);
            return (
                None,
                SubmitOutcome {
                    ui_event: Some(AccountCookieUiEvent::Notice {
                        provider: Some(provider),
                        generation,
                        notice: AccountCookieNotice::Unavailable,
                    }),
                    close_and_return_focus: false,
                },
            );
        }

        match buffer.take_validated_secret() {
            Ok(secret) => {
                self.snapshot.open = false;
                self.active_notice = None;
                self.pending_focus_input = false;
                self.pending_return_focus = true;
                (
                    Some(AccountCookieSubmission {
                        provider,
                        generation,
                        secret,
                    }),
                    SubmitOutcome {
                        ui_event: None,
                        close_and_return_focus: true,
                    },
                )
            }
            Err(notice) => {
                self.active_notice = Some(notice);
                (
                    None,
                    SubmitOutcome {
                        ui_event: Some(AccountCookieUiEvent::Notice {
                            provider: Some(provider),
                            generation,
                            notice,
                        }),
                        close_and_return_focus: false,
                    },
                )
            }
        }
    }

    /// Validates an incoming paste only when triggered explicitly by the user
    /// and allowed by host capability. Zeroizes temporary buffers on exit.
    pub fn apply_explicit_paste(
        &mut self,
        buffer: &mut MaskedCookieBuffer,
        raw_text: &str,
        replace_all: bool,
    ) -> Option<AccountCookieUiEvent> {
        if !self.can_paste() {
            let notice = if self.snapshot.busy {
                AccountCookieNotice::Busy
            } else {
                AccountCookieNotice::Unavailable
            };
            self.active_notice = Some(notice);
            return Some(AccountCookieUiEvent::Notice {
                provider: self.snapshot.provider,
                generation: self.snapshot.generation,
                notice,
            });
        }

        let res = if replace_all {
            buffer.replace_all_from_paste(raw_text)
        } else {
            buffer.replace_char_range(None, raw_text)
        };
        match res {
            Ok(_) => {
                if self.active_notice.is_some() {
                    self.active_notice = None;
                }
                None
            }
            Err(CookieEditError::InvalidControlChar | CookieEditError::TooLong) => {
                self.active_notice = Some(AccountCookieNotice::InvalidOrTooLong);
                Some(AccountCookieUiEvent::Notice {
                    provider: self.snapshot.provider,
                    generation: self.snapshot.generation,
                    notice: AccountCookieNotice::InvalidOrTooLong,
                })
            }
        }
    }

    /// Active keyboard focus ring matching `SettingsPage.qml:1299-1350` and
    /// `AlertDialog.qml:155-170`:
    /// Input (when editable) -> Paste (when enabled) -> Cancel (if cancelable)
    /// -> Save (when enabled).
    pub fn focus_ring(&self) -> Vec<AccountCookieFocusTarget> {
        if !self.is_open() {
            return Vec::new();
        }
        let mut ring = Vec::new();
        if self.can_edit() {
            ring.push(AccountCookieFocusTarget::PasswordInput);
        }
        if self.can_paste() {
            ring.push(AccountCookieFocusTarget::PasteButton);
        }
        if self.can_cancel() {
            ring.push(AccountCookieFocusTarget::CancelButton);
        }
        if self.can_save() {
            ring.push(AccountCookieFocusTarget::SaveButton);
        }
        ring
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AccountCookieFocusTarget {
    PasswordInput,
    PasteButton,
    CancelButton,
    SaveButton,
}

pub fn step_focus(
    ring: &[AccountCookieFocusTarget],
    current: Option<AccountCookieFocusTarget>,
    forward: bool,
) -> Option<AccountCookieFocusTarget> {
    if ring.is_empty() {
        return None;
    }
    let Some(curr) = current else {
        return Some(if forward {
            ring[0]
        } else {
            ring[ring.len() - 1]
        });
    };
    let Some(pos) = ring.iter().position(|&item| item == curr) else {
        return Some(if forward {
            ring[0]
        } else {
            ring[ring.len() - 1]
        });
    };
    let next = if forward {
        (pos + 1) % ring.len()
    } else if pos == 0 {
        ring.len() - 1
    } else {
        pos - 1
    };
    Some(ring[next])
}
