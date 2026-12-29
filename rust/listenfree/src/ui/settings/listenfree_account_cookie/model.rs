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
//!   traits, and overwrite their owned heap bytes with volatile zeroes on
//!   clear/`Drop`. GPUI/OS clipboard storage, IME composition buffers, and
//!   external caller copies are outside this component's ownership; this module
//!   does not claim whole-process zero-residual memory.
//! - [`MaskedCookieBuffer`] stores UTF-8 bytes internally, renders only `•`
//!   (`\u{2022}`), redacts `Debug`, forbids copy/cut export, returns only mask
//!   bullets from masked query helpers, checks raw UTF-8 length against
//!   `MAX_COOKIE_BYTES` before normalization, precomputes exact output length
//!   so secret-bearing `Vec` buffers never reallocate, and rejects
//!   invalid/over-limit edits atomically without silent truncation or turning
//!   other headers into Cookie fields.
//! - [`ControlledInputState`] binds the buffer immutably to a single
//!   `bound_session_id` with a monotonic `locked` flag so a captured handler
//!   from an earlier session can never be rebound to, read from, or write into
//!   a newer session after close/save/revocation/switch.
//! - [`AccountCookieCapabilities::default`] fails closed (all `false`).
//! - Stale snapshots (`next.generation < current.generation`) are ignored;
//!   same-generation snapshots cannot reopen a closed dialog, switch an open
//!   provider, or restore revoked capabilities. Re-opening, closing,
//!   cancel/Esc, provider switches, generation bumps, busy transitions,
//!   capability removal, and confirmed submission wipe this component's owned
//!   buffer and invalidate any pending [`AccountCookieSubmissionTicket`].
//!   Ticket consumption/revocation only touches a matching ticket so stale
//!   callbacks cannot cancel a newer session's armed submission.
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

/// Exact Chinese strings from `SettingsPage.qml:1289-1361` and `en_US.json:565`,
/// updated to clarify automatic extraction from full browser cookies / DevTools / JSON.
pub const COPY_ZH: AccountCookieCopy = AccountCookieCopy {
    title: "请输入 Cookie",
    netease_prefix: "登录网易云音乐。",
    bilibili_prefix: "登录哔哩哔哩。",
    message_body: "可直接粘贴浏览器完整 Cookie、开发者工具复制内容、JSON 或单独登录字段，会自动提取并安全保存。",
    placeholder: "粘贴 Cookie",
    paste: "粘贴",
    paste_unavailable: "当前不可粘贴",
    save: "保存",
    save_unavailable: "安全凭据服务暂不可用",
    cancel: "取消",
    notice_enter_cookie: "请输入 Cookie",
    notice_invalid_or_too_long: "未识别到有效 Cookie，请完整复制后重新粘贴。",
    notice_unavailable: "安全凭据服务暂不可用",
    notice_busy: "正在验证账号，请稍候。",
};

/// English copy using upstream `en_US.json` / `en_US.tsv` strings where present.
pub const COPY_EN: AccountCookieCopy = AccountCookieCopy {
    title: "Enter Cookie",
    netease_prefix: "Log in to NetEase Cloud Music.",
    bilibili_prefix: "Log in to Bilibili.",
    message_body: " Paste full browser Cookie headers, DevTools rows, JSON, cURL, or individual login fields — required fields are extracted and saved securely.",
    placeholder: "Paste Cookie",
    paste: "Paste",
    paste_unavailable: "Paste is unavailable",
    save: "Save",
    save_unavailable: "Secure credential service unavailable",
    cancel: "Cancel",
    notice_enter_cookie: "Enter Cookie",
    notice_invalid_or_too_long: "No valid Cookie detected. Copy the full Cookie and paste again.",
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

/// Non-secret single-use authorization ticket bound to one confirmed save.
/// Re-verified and consumed right before handing [`AccountCookieSubmission`] to
/// the deferred host callback.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AccountCookieSubmissionTicket {
    id: u64,
    provider: AccountCookieProvider,
    generation: AccountCookieGeneration,
}

impl AccountCookieSubmissionTicket {
    pub const fn id(self) -> u64 {
        self.id
    }

    pub const fn provider(self) -> AccountCookieProvider {
        self.provider
    }

    pub const fn generation(self) -> AccountCookieGeneration {
        self.generation
    }
}

/// One-shot save submission delivered only on explicit confirmation when host
/// capability, generation, and single-use ticket checks pass. Intentionally
/// omits `Debug`/`Display`.
pub struct AccountCookieSubmission {
    ticket: AccountCookieSubmissionTicket,
    secret: AccountCookieSecret,
}

impl AccountCookieSubmission {
    pub fn ticket(&self) -> AccountCookieSubmissionTicket {
        self.ticket
    }

    pub fn provider(&self) -> AccountCookieProvider {
        self.ticket.provider
    }

    pub fn generation(&self) -> AccountCookieGeneration {
        self.ticket.generation
    }

    pub fn byte_len(&self) -> usize {
        self.secret.byte_len()
    }

    pub fn had_cookie_prefix(&self) -> bool {
        self.secret.had_cookie_prefix()
    }

    pub fn into_parts(self) -> (AccountCookieProvider, AccountCookieGeneration, AccountCookieSecret) {
        (self.ticket.provider, self.ticket.generation, self.secret)
    }

    pub fn consume<R>(
        self,
        f: impl FnOnce(AccountCookieProvider, AccountCookieGeneration, &str, bool) -> R,
    ) -> R {
        let provider = self.ticket.provider;
        let generation = self.ticket.generation;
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
// Masked UTF-8 Cookie input buffer (owned-buffer wiping, redacted Debug)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CookieEditError {
    InvalidControlChar,
    InvalidFormat,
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
        let mut in_word = false;
        let mut word_start = 0usize;
        for (idx, ch) in self.as_utf8_str().chars().take(char_offset).enumerate() {
            if is_cookie_delimiter(ch) {
                in_word = false;
            } else if !in_word {
                in_word = true;
                word_start = idx;
            }
        }
        word_start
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
    /// Rejects empty, whitespace-only, and prefix-only (`"Cookie:   "`) input,
    /// and validates raw length and Cookie field syntax per `account_service.cpp`.
    fn take_validated_secret(&mut self) -> Result<AccountCookieSecret, AccountCookieNotice> {
        let raw_len = self.bytes.len();
        if raw_len > MAX_COOKIE_BYTES {
            return Err(AccountCookieNotice::InvalidOrTooLong);
        }
        let raw = self.as_utf8_str();
        let trimmed = raw.trim();
        let (without_prefix, had_prefix) = strip_leading_cookie_prefix(trimmed);
        if without_prefix.is_empty() {
            // Do not keep stray whitespace or bare "Cookie:" lingering in memory.
            self.clear_and_zeroize();
            return Err(AccountCookieNotice::EnterCookie);
        }
        if !has_valid_cookie_fields(trimmed) {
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

const COOKIE_ATTRIBUTES: [&str; 10] = [
    "path",
    "domain",
    "expires",
    "max-age",
    "samesite",
    "secure",
    "httponly",
    "priority",
    "partitioned",
    "sameparty",
];

const NETEASE_PASTE_KEYS: [&str; 7] = [
    "MUSIC_U", "__csrf", "NMTID", "MUSIC_A", "os", "appver", "channel",
];
const BILIBILI_PASTE_KEYS: [&str; 9] = [
    "SESSDATA",
    "bili_jct",
    "DedeUserID",
    "DedeUserID__ckMd5",
    "buvid3",
    "buvid4",
    "b_nut",
    "sid",
    "LIVE_BUVID",
];

/// Pre-extracts clean, deduplicated provider cookies from raw clipboard pastes
/// (full browser `Cookie:` headers with duplicates/attributes, Chrome/Edge
/// DevTools tab-separated tables, Netscape `cookies.txt`, Cookie-Editor JSON,
/// `Set-Cookie:` lines, or `Copy as cURL`), so users never have to hunt for
/// `MUSIC_U=` manually. Returns `None` if no recognized provider cookie is
/// present (caller falls back to normal sanitization).
pub fn extract_paste_cookie_for_provider(
    provider: Option<AccountCookieProvider>,
    raw: &str,
) -> Option<String> {
    let provider = provider?;
    if raw.len() > 128 * 1024 {
        return None;
    }
    let known: &[&str] = match provider {
        AccountCookieProvider::Netease => &NETEASE_PASTE_KEYS,
        AccountCookieProvider::Bilibili => &BILIBILI_PASTE_KEYS,
    };
    let mut pairs: Vec<(&'static str, String)> = Vec::new();
    let mut record = |raw_name: &str, raw_val: &str| {
        let name = raw_name.trim().trim_matches(|c| c == '"' || c == '\'');
        let mut val = raw_val
            .trim()
            .trim_end_matches([',', ';', '\\'])
            .trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .trim();
        if let Some(semi) = val.find(';') {
            val = val[..semi].trim();
        }
        if val.is_empty() || val.bytes().any(|b| b < 0x20 || b == 0x7f) {
            return;
        }
        let Some(&canonical) = known
            .iter()
            .find(|&&k| k == name || k.eq_ignore_ascii_case(name))
        else {
            return;
        };
        if let Some(slot) = pairs.iter_mut().find(|(k, _)| *k == canonical) {
            zeroize_string(&mut slot.1);
            slot.1 = val.to_owned();
        } else {
            pairs.push((canonical, val.to_owned()));
        }
    };

    // Lightweight JSON key/value extraction without external crate dependency
    // (keeps model.rs standalone-testable). Handles Cookie-Editor JSON arrays
    // (`"name":"MUSIC_U",...,"value":"..."`) and flat objects (`"MUSIC_U":"..."`).
    let trimmed = raw.trim();
    if (trimmed.starts_with('[') && trimmed.ends_with(']'))
        || (trimmed.starts_with('{') && trimmed.ends_with('}'))
    {
        for block in trimmed.split('}') {
            // Check `"name": "..."` + `"value": "..."` inside each object.
            let mut obj_name: Option<&str> = None;
            let mut obj_val: Option<&str> = None;
            for part in block.split(',') {
                let part = part.trim().trim_start_matches(['[', '{', ' ']);
                if let Some((k, v)) = part.split_once(':') {
                    let k = k.trim().trim_matches('"');
                    let v = v.trim().trim_matches(|c| c == '"' || c == ']' || c == ' ');
                    if k == "name" {
                        obj_name = Some(v);
                    } else if k == "value" {
                        obj_val = Some(v);
                    } else {
                        record(k, v);
                    }
                }
            }
            if let (Some(n), Some(v)) = (obj_name, obj_val) {
                record(n, v);
            }
        }
    }

    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line.contains('\t') {
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() >= 7 {
                record(cols[5], cols[6]);
            }
            if cols.len() >= 2 {
                record(cols[0], cols[1]);
            }
            continue;
        }
        let mut work = line;
        for prefix in ["set-cookie:", "cookie:"] {
            if work
                .as_bytes()
                .get(..prefix.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(prefix.as_bytes()))
            {
                work = work[prefix.len()..].trim();
                break;
            }
        }
        let work = work.trim_matches(|c| c == '"' || c == '\'' || c == '\\');
        for segment in work.split(';') {
            let mut seg = segment.trim().trim_matches(|c| c == '"' || c == '\'');
            if let Some(idx) = seg.to_ascii_lowercase().rfind("cookie:") {
                seg = seg[idx + 7..].trim();
            } else if let Some(idx) = seg.rfind("-b ") {
                seg = seg[idx + 3..].trim().trim_matches(|c| c == '"' || c == '\'');
            }
            if let Some((name, val)) = seg.split_once('=') {
                record(name, val);
            }
        }
    }

    let required = known[0];
    if !pairs.iter().any(|(k, _)| *k == required) {
        for (_, mut v) in pairs {
            zeroize_string(&mut v);
        }
        return None;
    }

    let mut out = String::new();
    for (name, mut val) in pairs {
        if !out.is_empty() {
            out.push_str("; ");
        }
        out.push_str(name);
        out.push('=');
        out.push_str(&val);
        zeroize_string(&mut val);
    }
    if out.len() > MAX_COOKIE_BYTES {
        zeroize_string(&mut out);
        return None;
    }
    Some(out)
}

fn is_cookie_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

fn is_valid_cookie_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(is_cookie_name_char)
}

fn is_cookie_attribute(segment: &str) -> bool {
    COOKIE_ATTRIBUTES
        .iter()
        .any(|attr| segment.eq_ignore_ascii_case(attr))
}

fn strip_optional_cookie_prefix(segment: &str) -> &str {
    let trimmed = segment.trim();
    if trimmed.len() >= COOKIE_PREFIX.len()
        && trimmed
            .as_bytes()
            .get(..COOKIE_PREFIX.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(COOKIE_PREFIX.as_bytes()))
    {
        trimmed[COOKIE_PREFIX.len()..].trim()
    } else {
        trimmed
    }
}

fn has_non_cookie_header_prefix(segment: &str) -> bool {
    let stripped = strip_optional_cookie_prefix(segment);
    let Some(colon) = stripped.find(':') else {
        return false;
    };
    if let Some(eq) = stripped.find('=')
        && eq < colon
    {
        return false;
    }
    let header_name = stripped[..colon].trim();
    !header_name.is_empty()
        && !header_name.eq_ignore_ascii_case("cookie")
        && is_valid_cookie_name(header_name)
}

fn is_valid_cookie_segment_stripped(item: &str, allow_tab: bool) -> bool {
    if item.is_empty() {
        return true;
    }
    let Some(eq) = item.find('=') else {
        return is_cookie_attribute(item);
    };
    if eq == 0 {
        return false;
    }
    let name = item[..eq].trim();
    if !is_valid_cookie_name(name) {
        return false;
    }
    let value = item[eq + 1..].trim();
    !value.chars().any(|ch| {
        let code = ch as u32;
        (code < 0x20 && !(allow_tab && ch == '\t')) || code == 0x7F
    })
}

fn is_valid_cookie_segment(raw_segment: &str, allow_tab: bool) -> bool {
    is_valid_cookie_segment_stripped(strip_optional_cookie_prefix(raw_segment), allow_tab)
}

/// Validates a full submitted Cookie string using the pinned
/// `src/qmlbridge/account_service.cpp:23-44` rules: raw UTF-8 length must not
/// exceed `MAX_COOKIE_BYTES`, every non-empty segment (split on `;`, `\r`, `\n`)
/// must be either a known Cookie attribute or a valid `name=value` pair, and at
/// least one `name=value` pair must be present.
pub fn has_valid_cookie_fields(input: &str) -> bool {
    if input.len() > MAX_COOKIE_BYTES {
        return false;
    }
    let mut found_pair = false;
    for raw_seg in input.split(|ch| matches!(ch, ';' | '\r' | '\n')) {
        let item = strip_optional_cookie_prefix(raw_seg);
        if item.is_empty() {
            continue;
        }
        if !is_valid_cookie_segment_stripped(item, false) {
            return false;
        }
        if item.contains('=') {
            found_pair = true;
        }
    }
    found_pair
}

struct SanitizeTracker {
    out_len: usize,
    last_two: [u8; 2],
    prefix_count: usize,
    prefix_still_matches: bool,
    only_ws_after_prefix: bool,
}

impl SanitizeTracker {
    const fn new() -> Self {
        Self {
            out_len: 0,
            last_two: [0u8; 2],
            prefix_count: 0,
            prefix_still_matches: true,
            only_ws_after_prefix: true,
        }
    }

    fn push_bytes(
        &mut self,
        bytes: &[u8],
        emit: &mut impl FnMut(&[u8]),
    ) -> Result<(), CookieEditError> {
        let next_len = self
            .out_len
            .checked_add(bytes.len())
            .ok_or(CookieEditError::TooLong)?;
        if next_len > MAX_COOKIE_BYTES {
            return Err(CookieEditError::TooLong);
        }
        for &b in bytes {
            self.last_two = [self.last_two[1], b];
            if self.prefix_still_matches {
                if self.prefix_count < COOKIE_PREFIX.len() {
                    if b.eq_ignore_ascii_case(&COOKIE_PREFIX.as_bytes()[self.prefix_count]) {
                        self.prefix_count += 1;
                    } else {
                        self.prefix_still_matches = false;
                    }
                } else if !b.is_ascii_whitespace() {
                    self.only_ws_after_prefix = false;
                }
            }
        }
        self.out_len = next_len;
        emit(bytes);
        Ok(())
    }

    const fn ends_semi(&self) -> bool {
        self.out_len >= 1 && self.last_two[1] == b';'
    }

    const fn ends_semi_space(&self) -> bool {
        self.out_len >= 2 && self.last_two[0] == b';' && self.last_two[1] == b' '
    }

    const fn ends_space(&self) -> bool {
        self.out_len >= 1 && self.last_two[1] == b' '
    }

    const fn is_bare_prefix(&self) -> bool {
        self.prefix_still_matches
            && self.prefix_count == COOKIE_PREFIX.len()
            && self.only_ws_after_prefix
    }
}

fn drive_sanitize_output(
    raw: &str,
    mut emit: impl FnMut(&[u8]),
) -> Result<usize, CookieEditError> {
    let mut tracker = SanitizeTracker::new();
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
            // Avoid double separators if the next segment already begins with `;`,
            // or a stray `;` immediately after a bare `Cookie:` prefix line.
            if normalized != ';' && !tracker.ends_semi() && !tracker.ends_semi_space() {
                if tracker.is_bare_prefix() {
                    if !tracker.ends_space() && normalized != ' ' {
                        tracker.push_bytes(b" ", &mut emit)?;
                    }
                } else {
                    tracker.push_bytes(b"; ", &mut emit)?;
                }
            }
            pending_break = false;
        }
        let mut buf = [0u8; 4];
        let enc = normalized.encode_utf8(&mut buf);
        tracker.push_bytes(enc.as_bytes(), &mut emit)?;
        wrote_any = true;
    }
    Ok(tracker.out_len)
}

/// Rejects raw UTF-8 inputs exceeding `MAX_COOKIE_BYTES` BEFORE iterating or
/// normalizing (matching `src/qmlbridge/account_service.cpp:172`), rejects
/// ASCII control characters (except `\r`, `\n`, `\t`), rejects non-`Cookie:`
/// request headers and invalid multiline Cookie segments instead of silently
/// turning them into Cookie fields, collapses inner line breaks between valid
/// segments into `"; "`, trims outer line breaks, and converts tabs to `' '`.
///
/// Precomputes the exact normalized byte length and verifies `<= MAX_COOKIE_BYTES`
/// before allocating so the returned owned `Vec<u8>` is allocated once and never
/// reallocates while holding secret bytes. Callers are responsible for wiping
/// the returned `Vec<u8>`; GPUI/OS buffers outside this component are not covered.
pub fn sanitize_cookie_input(raw: &str) -> Result<Vec<u8>, CookieEditError> {
    if raw.len() > MAX_COOKIE_BYTES {
        return Err(CookieEditError::TooLong);
    }
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    let mut has_newline = false;
    for ch in raw.chars() {
        let code = ch as u32;
        if ch == '\r' || ch == '\n' {
            has_newline = true;
        } else if (code < 0x20 && ch != '\t') || code == 0x7F {
            return Err(CookieEditError::InvalidControlChar);
        }
    }

    if has_newline {
        for raw_line in raw.split(['\r', '\n']) {
            let trimmed_line = raw_line.trim();
            if trimmed_line.is_empty() {
                continue;
            }
            for seg in trimmed_line.split(';') {
                if !is_valid_cookie_segment(seg, true) {
                    return Err(CookieEditError::InvalidFormat);
                }
            }
        }
    } else {
        for seg in raw.split(';') {
            if has_non_cookie_header_prefix(seg) {
                return Err(CookieEditError::InvalidFormat);
            }
        }
    }

    // Pass 1: compute exact output length and enforce MAX_COOKIE_BYTES with zero allocation.
    let exact_len = drive_sanitize_output(raw, |_| {})?;
    if exact_len == 0 {
        return Ok(Vec::new());
    }

    // Pass 2: single exact-capacity allocation so no old secret-bearing Vec buffer is ever freed unzeroed.
    let mut out = Vec::with_capacity(exact_len);
    let initial_cap = out.capacity();
    let res = drive_sanitize_output(raw, |bytes| {
        debug_assert!(out.len() + bytes.len() <= initial_cap);
        out.extend_from_slice(bytes);
    });
    match res {
        Ok(written) => {
            debug_assert_eq!(written, exact_len);
            debug_assert_eq!(out.capacity(), initial_cap);
            Ok(out)
        }
        Err(err) => {
            zeroize_vec(&mut out);
            Err(err)
        }
    }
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

fn escalates_capability(
    prev: AccountCookieCapabilities,
    next: AccountCookieCapabilities,
) -> bool {
    (next.netease_save && !prev.netease_save)
        || (next.bilibili_save && !prev.bilibili_save)
        || (next.explicit_paste && !prev.explicit_paste)
}

/// Couples [`MaskedCookieBuffer`] with an immutable `bound_session_id` and a
/// monotonic `locked` flag so a session's input handler can never be rebound to,
/// read from, or write into a later session. Once locked (on close, save,
/// switch, revocation, or generation bump), it stays locked and empty forever.
pub struct ControlledInputState {
    pub buffer: MaskedCookieBuffer,
    bound_session_id: u64,
    locked: bool,
    explicit_paste_allowed: bool,
}

impl Default for ControlledInputState {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for ControlledInputState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ControlledInputState")
            .field("buffer", &self.buffer)
            .field("bound_session_id", &self.bound_session_id)
            .field("locked", &self.locked)
            .field("explicit_paste_allowed", &self.explicit_paste_allowed)
            .finish()
    }
}

impl ControlledInputState {
    /// Constructs a fail-closed, permanently locked input state with no session.
    pub const fn new() -> Self {
        Self {
            buffer: MaskedCookieBuffer::new(),
            bound_session_id: 0,
            locked: true,
            explicit_paste_allowed: false,
        }
    }

    /// Constructs a single-session input state bound immutably to `session_id`.
    /// Passing `0` yields a permanently locked fail-closed state.
    pub const fn for_session(session_id: u64, explicit_paste_allowed: bool) -> Self {
        if session_id == 0 {
            return Self::new();
        }
        Self {
            buffer: MaskedCookieBuffer::new(),
            bound_session_id: session_id,
            locked: false,
            explicit_paste_allowed,
        }
    }

    /// Constructs a single-session input state bound to `model`'s current active
    /// edit session, or a permanently locked state if `model` is not editable.
    pub fn for_model(model: &AccountCookieModel) -> Self {
        if model.can_edit() {
            Self::for_session(model.input_session_id(), model.can_paste())
        } else {
            Self::new()
        }
    }

    pub const fn bound_session_id(&self) -> u64 {
        self.bound_session_id
    }

    pub const fn is_permanently_locked(&self) -> bool {
        self.locked
    }

    pub const fn is_editable(&self) -> bool {
        self.is_active()
    }

    pub const fn is_explicit_paste_allowed(&self) -> bool {
        self.is_active() && self.explicit_paste_allowed
    }

    pub const fn session_id(&self) -> u64 {
        if self.is_active() {
            self.bound_session_id
        } else {
            0
        }
    }

    pub const fn is_active(&self) -> bool {
        !self.locked && self.bound_session_id != 0
    }

    /// Permanently disables editing/paste and wipes this component's owned
    /// buffer. `bound_session_id` remains unchanged for diagnostics while
    /// `is_active()` and `session_id()` stay `false`/`0` forever.
    pub fn lock_and_clear(&mut self) -> bool {
        let buf_changed = self.buffer.clear_and_zeroize();
        let flags_changed = !self.locked || self.explicit_paste_allowed;
        self.locked = true;
        self.explicit_paste_allowed = false;
        buf_changed || flags_changed
    }

    /// Monotonically synchronizes gates with `model`. Never rebinds to a new
    /// session and never unlocks a locked state; if `model` is no longer on
    /// this state's exact `bound_session_id`, locks and wipes permanently.
    pub fn sync_from_model(&mut self, model: &AccountCookieModel) -> bool {
        if self.locked || !model.matches_input_session(self.bound_session_id) {
            return self.lock_and_clear();
        }
        let next_paste = self.explicit_paste_allowed && model.can_paste();
        let changed = self.explicit_paste_allowed != next_paste;
        self.explicit_paste_allowed = next_paste;
        changed
    }

    pub fn masked_text_for_char_range_if_active(
        &self,
        range_chars: Range<usize>,
    ) -> Option<(Range<usize>, String)> {
        if !self.is_active() {
            return None;
        }
        Some(self.buffer.masked_text_for_char_range(range_chars))
    }

    pub fn selected_char_range_if_active(&self) -> Option<(Range<usize>, bool)> {
        if !self.is_active() {
            return None;
        }
        Some((
            self.buffer.selected_char_range(),
            self.buffer.selection_reversed(),
        ))
    }

    pub fn marked_char_range_if_active(&self) -> Option<Range<usize>> {
        if !self.is_active() {
            return None;
        }
        self.buffer.marked_char_range()
    }

    pub fn try_unmark(&mut self) -> Option<bool> {
        if !self.is_active() {
            return None;
        }
        Some(self.buffer.unmark())
    }

    pub fn try_move_to(&mut self, char_offset: usize) -> Option<bool> {
        if !self.is_active() {
            return None;
        }
        Some(self.buffer.move_to(char_offset))
    }

    pub fn try_select_to(&mut self, char_offset: usize) -> Option<bool> {
        if !self.is_active() {
            return None;
        }
        Some(self.buffer.select_to(char_offset))
    }

    pub fn try_select_all(&mut self) -> Option<bool> {
        if !self.is_active() {
            return None;
        }
        Some(self.buffer.select_all())
    }

    /// Accepts text edits only while actively editable on its bound session.
    /// Returns `None` when locked so late input after close/save is ignored.
    pub fn try_replace_char_range(
        &mut self,
        range_chars: Option<Range<usize>>,
        new_text: &str,
    ) -> Option<Result<bool, CookieEditError>> {
        if !self.is_active() {
            return None;
        }
        Some(self.buffer.replace_char_range(range_chars, new_text))
    }

    /// Accepts IME composition updates only while actively editable on its bound
    /// session. Returns `None` when locked so late IME updates are ignored.
    pub fn try_replace_and_mark_char_range(
        &mut self,
        range_chars: Option<Range<usize>>,
        new_text: &str,
        new_selected_utf16_in_new_text: Option<Range<usize>>,
    ) -> Option<Result<bool, CookieEditError>> {
        if !self.is_active() {
            return None;
        }
        Some(self.buffer.replace_and_mark_char_range(
            range_chars,
            new_text,
            new_selected_utf16_in_new_text,
        ))
    }

    /// Accepts explicit pastes only while editable and paste capability is allowed.
    /// Returns `None` when locked or paste-disallowed.
    pub fn try_replace_from_paste(
        &mut self,
        raw: &str,
        replace_all: bool,
    ) -> Option<Result<bool, CookieEditError>> {
        if !self.is_active() || !self.explicit_paste_allowed {
            return None;
        }
        let res = if replace_all {
            self.buffer.replace_all_from_paste(raw)
        } else {
            self.buffer.replace_char_range(None, raw)
        };
        Some(res)
    }
}

pub struct AccountCookieModel {
    snapshot: AccountCookieSnapshot,
    active_notice: Option<AccountCookieNotice>,
    pending_focus_input: bool,
    pending_return_focus: bool,
    next_nonce: u64,
    input_session_id: u64,
    pending_ticket: Option<AccountCookieSubmissionTicket>,
}

impl fmt::Debug for AccountCookieModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountCookieModel")
            .field("snapshot", &self.snapshot)
            .field("active_notice", &self.active_notice)
            .field("pending_focus_input", &self.pending_focus_input)
            .field("pending_return_focus", &self.pending_return_focus)
            .field("input_session_id", &self.input_session_id)
            .field("pending_ticket", &self.pending_ticket)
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
        let can_edit = open
            && !snapshot.busy
            && snapshot
                .provider
                .is_some_and(|p| snapshot.capabilities.can_save(p));
        let (next_nonce, input_session_id) = if can_edit { (1, 1) } else { (0, 0) };
        Self {
            snapshot,
            active_notice: None,
            pending_focus_input: open,
            pending_return_focus: false,
            next_nonce,
            input_session_id,
            pending_ticket: None,
        }
    }

    fn alloc_nonce(&mut self) -> u64 {
        self.next_nonce = self.next_nonce.wrapping_add(1);
        if self.next_nonce == 0 {
            self.next_nonce = 1;
        }
        self.next_nonce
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

    pub fn input_session_id(&self) -> u64 {
        if self.can_edit() {
            self.input_session_id
        } else {
            0
        }
    }

    pub fn matches_input_session(&self, session_id: u64) -> bool {
        session_id != 0 && self.can_edit() && self.input_session_id == session_id
    }

    pub fn pending_ticket(&self) -> Option<AccountCookieSubmissionTicket> {
        self.pending_ticket
    }

    pub fn revoke_pending_ticket(&mut self) {
        self.pending_ticket = None;
    }

    /// Revokes `pending_ticket` only if it matches `ticket`, preventing a stale
    /// callback from cancelling a newer session's armed submission.
    pub fn revoke_ticket(&mut self, ticket: AccountCookieSubmissionTicket) -> bool {
        if self.pending_ticket == Some(ticket) {
            self.pending_ticket = None;
            true
        } else {
            false
        }
    }

    /// Independently re-verifies and consumes the single-use ticket before
    /// delivering an [`AccountCookieSubmission`] to a deferred callback.
    /// Clears `pending_ticket` only when it matches `ticket`; mismatched or
    /// stale tickets return `false` without disturbing a newer armed ticket.
    pub fn authorize_and_consume_ticket(&mut self, ticket: AccountCookieSubmissionTicket) -> bool {
        if self.pending_ticket != Some(ticket) {
            return false;
        }
        self.pending_ticket = None;
        !self.snapshot.open
            && !self.snapshot.busy
            && self.snapshot.provider == Some(ticket.provider)
            && self.snapshot.generation == ticket.generation
            && self.snapshot.capabilities.can_save(ticket.provider)
    }

    /// Redeems a submission once if its ticket matches the current snapshot
    /// authorization and generation; otherwise drops and wipes it immediately.
    pub fn redeem_submission(
        &mut self,
        submission: AccountCookieSubmission,
    ) -> Option<AccountCookieSubmission> {
        if self.authorize_and_consume_ticket(submission.ticket()) {
            Some(submission)
        } else {
            drop(submission);
            None
        }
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
    /// - Stale snapshots (`next.generation < current.generation`) are ignored.
    /// - Same-generation snapshots cannot reopen a closed dialog, switch an
    ///   open provider, or escalate/restore revoked capability bits.
    /// - Clears owned input and invalidates any pending submission ticket on
    ///   close, reopen, provider change, generation bump, capability removal,
    ///   or entering `busy`.
    pub fn sync_snapshot(&mut self, mut next: AccountCookieSnapshot) -> SnapshotEffects {
        if next.generation < self.snapshot.generation {
            return SnapshotEffects::ignored();
        }
        if next.open && next.provider.is_none() {
            next.open = false;
        }

        let prev_open = self.is_open();
        let next_open = next.effective_open();
        if next.generation == self.snapshot.generation
            && ((!prev_open && next_open)
                || (prev_open && next_open && next.provider != self.snapshot.provider)
                || escalates_capability(self.snapshot.capabilities, next.capabilities))
        {
            return SnapshotEffects::ignored();
        }

        let prev_provider = self.snapshot.provider;
        let next_provider = next.provider;
        let prev_gen = self.snapshot.generation;
        let next_gen = next.generation;
        let prev_can_save = prev_provider.is_some_and(|p| self.snapshot.capabilities.can_save(p));
        let next_can_save = next_provider.is_some_and(|p| next.capabilities.can_save(p));
        let prev_can_edit = self.can_edit();
        let busy_edge = !self.snapshot.busy && next.busy;

        let open_edge = !prev_open && next_open;
        let close_edge = prev_open && !next_open;
        let provider_changed = prev_provider != next_provider;
        let gen_changed = next_gen > prev_gen;
        let capability_revoked = prev_can_save && !next_can_save;

        let clear_input = open_edge
            || close_edge
            || provider_changed
            || gen_changed
            || capability_revoked
            || busy_edge;
        if clear_input || next.busy || next_open != prev_open {
            self.pending_ticket = None;
        }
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
        let next_can_edit = self.can_edit();
        if !next_can_edit {
            self.input_session_id = 0;
        } else if clear_input || !prev_can_edit || self.input_session_id == 0 {
            self.input_session_id = self.alloc_nonce();
        }

        SnapshotEffects {
            accepted: true,
            clear_input,
            focus_input: self.pending_focus_input,
            return_focus: self.pending_return_focus,
        }
    }

    /// Cancels/dismisses the dialog (Cancel button, Escape key, or backdrop tap).
    /// Wipes the owned buffer, invalidates the active session and any pending
    /// ticket, and reports `Dismissed`.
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
        self.input_session_id = 0;
        self.pending_ticket = None;
        Some(AccountCookieUiEvent::Dismissed {
            provider,
            generation,
        })
    }

    /// Dismisses the dialog and synchronously locks/clears `input` in the same step.
    pub fn dismiss_input(
        &mut self,
        input: &mut ControlledInputState,
    ) -> Option<AccountCookieUiEvent> {
        if !input.is_active() || !self.matches_input_session(input.bound_session_id()) {
            input.lock_and_clear();
            return None;
        }
        let evt = self.dismiss(&mut input.buffer);
        if evt.is_some() {
            input.lock_and_clear();
        }
        evt
    }

    /// Dismisses the dialog when no active password input entity is mounted.
    pub fn dismiss_without_input(&mut self) -> Option<AccountCookieUiEvent> {
        let mut empty = MaskedCookieBuffer::new();
        self.dismiss(&mut empty)
    }

    /// Handles an explicit Save button click or Enter inside the password input.
    ///
    /// Returns `(Some(submission), outcome)` ONLY when:
    /// 1. the dialog is open for a valid provider,
    /// 2. host capability allows saving for that provider and `!busy`,
    /// 3. the Cookie passes empty/prefix/length/header-field validation.
    ///
    /// On success, `buffer` is wiped immediately, the dialog closes, the active
    /// input session is invalidated, and a single-use ticket is armed in
    /// `pending_ticket` for verification before deferred callback consumption.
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
            self.input_session_id = 0;
            self.pending_ticket = None;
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
            self.input_session_id = 0;
            self.pending_ticket = None;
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
                let ticket = AccountCookieSubmissionTicket {
                    id: self.alloc_nonce(),
                    provider,
                    generation,
                };
                self.snapshot.open = false;
                self.active_notice = None;
                self.pending_focus_input = false;
                self.pending_return_focus = true;
                self.input_session_id = 0;
                self.pending_ticket = Some(ticket);
                (
                    Some(AccountCookieSubmission { ticket, secret }),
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

    /// Submits and synchronously locks/clears `input` whenever the dialog closes
    /// or editing is no longer permitted.
    pub fn submit_input(
        &mut self,
        input: &mut ControlledInputState,
    ) -> (Option<AccountCookieSubmission>, SubmitOutcome) {
        if !input.is_active() || !self.matches_input_session(input.bound_session_id()) {
            input.lock_and_clear();
            return (None, SubmitOutcome { ui_event: None, close_and_return_focus: false });
        }
        let result = self.submit(&mut input.buffer);
        if result.0.is_some() || result.1.close_and_return_focus || !self.can_edit() {
            input.lock_and_clear();
        }
        result
    }

    /// Handles a Save trigger when no active password input entity is mounted.
    pub fn submit_without_input(&mut self) -> (Option<AccountCookieSubmission>, SubmitOutcome) {
        let mut empty = MaskedCookieBuffer::new();
        self.submit(&mut empty)
    }

    /// Validates an incoming paste only when the dialog is open, triggered
    /// explicitly by the user, and allowed by host capability. Wipes owned
    /// temporary buffers on exit.
    pub fn apply_explicit_paste(
        &mut self,
        buffer: &mut MaskedCookieBuffer,
        raw_text: &str,
        replace_all: bool,
    ) -> Option<AccountCookieUiEvent> {
        if !self.is_open() {
            return None;
        }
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
            Err(
                CookieEditError::InvalidControlChar
                | CookieEditError::InvalidFormat
                | CookieEditError::TooLong,
            ) => {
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
