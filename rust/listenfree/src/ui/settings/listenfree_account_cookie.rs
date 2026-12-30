//! Controlled GPUI dialog for ListenFree's original `accountCookieDialog`
//! with a dedicated masked password input entity.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml`: lines 65-66, 140-141, 191,
//!   248-263, 1065-1096, 1268-1281, 1283-1373
//! - `music_player_desktop/components/AlertDialog.qml`: lines 1-174
//! - `music_player_desktop/components/UiButton.qml`: lines 1-56
//! - `music_player_desktop/components/GlassSurface.qml`: lines 1-94
//! - `music_player_desktop/components/AppTheme.qml`: lines 79-114
//! - `music_player_desktop/translations/en_US.json` & `en_US.tsv`
//! - `src/qmlbridge/account_service.{h,cpp}` (`MaxCookieBytes = 16 * 1024`,
//!   leading case-insensitive `Cookie:` prefix)
//!
//! Why NOT `meliora-ui-core::components::input::TextInput`:
//! - Existing `TextInput` stores plaintext in `pub content: SharedString`,
//!   caches plaintext in `ShapedLineCache`, allows `Copy`/`Cut` export, emits
//!   plaintext `SharedString` change events, and returns plaintext from
//!   `EntityInputHandler::text_for_range`.
//! - Therefore this module implements an isolated [`AccountCookiePasswordInput`]
//!   backed by [`ControlledInputState`] / [`MaskedCookieBuffer`] that renders
//!   only `•` (`\u{2022}`), returns only `•` from `text_for_range`, blocks
//!   `Copy`/`Cut`, redacts `Debug`, never logs or emits plaintext, and wipes
//!   buffers owned by this component with volatile zeroes on clear/`Drop`.
//! - **Memory ownership boundary**: GPUI/OS clipboard storage, OS IME
//!   composition buffers, and external caller copies are outside this
//!   component's ownership. This module wipes only buffers it owns and does
//!   not claim whole-process zero-residual memory.
//!
//! Integration contract for Dot:
//! - Dot mounts this dialog when wiring secure account credentials (#66/#16).
//!   Until a secure credential backend exists, pass
//!   [`AccountCookieCapabilities::all_disabled`] (the default) so Save, Paste,
//!   and password editing stay strictly disabled and no secret enters memory.
//! - Register [`ListenFreeAccountCookieDialog::set_on_submit`] for one-shot
//!   consumption of [`AccountCookieSubmission`] (which intentionally omits
//!   `Debug`/`Display`). Before invoking the deferred handler, the dialog
//!   independently re-verifies and consumes the submission's single-use
//!   [`AccountCookieSubmissionTicket`] against current provider, generation,
//!   `!open`, `!busy`, and `capabilities.can_save(provider)`; mismatches drop
//!   (wipe) the stale submission immediately without disturbing a newer armed
//!   ticket.
//! - Register [`ListenFreeAccountCookieDialog::set_on_event`] for non-secret
//!   UI events (`Dismissed`, `Notice`).
//! - **Per-session handler & exit animation isolation**: each active input
//!   session allocates a dedicated `Entity<AccountCookiePasswordInput>` and
//!   `FocusHandle` bound immutably to one `bound_session_id`. On dismiss, save,
//!   close, provider switch, generation bump, busy transition, or capability
//!   revocation, the old entity is permanently locked and cleared, detached,
//!   and blurred. While fading out (`!is_open`), only inert visuals are
//!   rendered — no `AccountCookiePasswordInput`, `MaskedTextElement`,
//!   `EntityInputHandler`, focus handles, or button handlers remain mounted.
//! - **Clipboard privacy trade-off**: `SettingsPage.qml:1343` binds Paste
//!   button `enabled: accountCookieInput.canPaste`. To avoid any background
//!   clipboard polling, this component never reads the clipboard to compute
//!   button state; explicit paste is gated strictly by
//!   `capabilities.explicit_paste && can_save && !busy` and reads the clipboard
//!   only once per explicit button click or `Ctrl/Cmd+V` / `Shift+Insert`.
//! - **Global font inheritance**: no font family is hardcoded so text inherits
//!   the active application font (#98).
//! - **Surface material**: uses a GPU backdrop filter and palette tint; dimensions remain QML-derived.
//! - **Scale transition geometry**: GPUI CE `Div` lacks CSS transform scale,
//!   so card outer bounds interpolate `0.96 <-> 1.0` (`210ms OutCubic`) while
//!   inner body layout stays fixed during transitions.
//! - **Zero idle redraws**: `window.request_animation_frame()` is invoked only
//!   while opacity/scale/button transitions are animating.
//! - **Offline verification status**: `layout.rs`, `model.rs`, and `tests.rs`
//!   are verified offline via `rustc --edition=2024 --test -D warnings`. Full
//!   GPUI crate compilation, Windows x64 MSVC build, IME/screen-reader behavior,
//!   and GPU/165Hz measurements require crates.io dependencies and target hardware.

pub mod layout;
pub mod model;
#[cfg(test)]
mod tests;

use std::{ops::Range, rc::Rc, sync::Arc, time::Instant};

use gpui::{
    App, AppContext, Bounds, ColorExt, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Focusable, Font, FontWeight,
    GlobalElementId, Hsla, InteractiveElement, IntoElement, KeyDownEvent, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, ParentElement, Pixels, Point, Render,
    Role, ShapedLine, SharedString, StatefulInteractiveElement, Style, Styled, TextAlign, TextRun,
    UTF16Selection, UnderlineStyle, Window, anchored, deferred, div, fill, point,
    prelude::FluentBuilder, px, rgb, rgba, size,
};

use crate::ui::{
    components::{
        modal::{CloseModal, ModalActive},
        tooltip::build_tooltip,
    },
    global_actions::{CloseWindow, PlayPause},
    util::reduced_motion_enabled,
};

use self::{
    layout::{
        AccountCookieDialogLayout, AccountCookieMotionFrame, AccountCookieMotionState,
        AccountCookiePalette, PASSWORD_MASK_CHAR, PASSWORD_MASK_STR, compute_dialog_layout,
    },
    model::{
        AccountCookieModel, AccountCookieNotice, ControlledInputState, CookieEditError,
        MaskedSlice, mask_byte_offset, step_focus, zeroize_string,
    },
};

pub use self::model::{
    AccountCookieCapabilities, AccountCookieFocusTarget, AccountCookieGeneration,
    AccountCookieLocale, AccountCookieMotionStyle, AccountCookieProvider, AccountCookieSecret,
    AccountCookieSnapshot, AccountCookieSubmission, AccountCookieSubmissionTicket,
    AccountCookieTheme, AccountCookieUiEvent, MAX_COOKIE_BYTES, has_valid_cookie_fields,
};

/// One-shot callback receiving a validated Cookie wrapped in a non-`Debug`
/// capsule. Invoked via `window.defer` only after explicit Save confirmation
/// and re-verifying the single-use ticket against current capability/generation.
pub type AccountCookieSubmitHandler =
    Rc<dyn Fn(AccountCookieSubmission, &mut Window, &mut App) + 'static>;

/// Non-secret UI event callback (`Dismissed`, `Notice`) invoked via `window.defer`.
pub type AccountCookieUiEventHandler =
    Rc<dyn Fn(AccountCookieUiEvent, &mut Window, &mut App) + 'static>;

// Context-specific keyboard activation prevents Space from toggling PlayPause.
gpui::actions!(listenfree_account_cookie, [Activate]);

type InputVoidCallback = Box<dyn Fn(u64, &mut Window, &mut App) + 'static>;
type InputErrorCallback = Box<dyn Fn(u64, CookieEditError, &mut Window, &mut App) + 'static>;

// ---------------------------------------------------------------------------
// Masked password input entity (strictly isolated from plaintext TextInput)
// ---------------------------------------------------------------------------

struct BulletAdvanceCache {
    font: Font,
    font_size_bits: u32,
    scale_factor_bits: u32,
    advance: Pixels,
}

/// Cached masked glyph run. Never stores any secret text — only `•` (`\u{2022}`)
/// or static placeholder metadata.
struct MaskedLineCache {
    buffer_version: u64,
    is_placeholder: bool,
    scroll_char: usize,
    visible_chars: usize,
    selected_local: Option<Range<usize>>,
    marked_local: Option<Range<usize>>,
    font: Font,
    font_size_bits: u32,
    text_color: Hsla,
    selected_text_color: Hsla,
    scale_factor_bits: u32,
    line: ShapedLine,
}

/// Dedicated masked password input view backed by [`ControlledInputState`].
pub struct AccountCookiePasswordInput {
    focus_handle: FocusHandle,
    provider: Option<AccountCookieProvider>,
    was_focused: bool,
    state: ControlledInputState,
    placeholder: SharedString,
    placeholder_color_rgb: u32,
    text_color_rgb: u32,
    selected_text_color_rgb: u32,
    caret_color_rgb: u32,
    scroll_char: usize,
    is_selecting: bool,
    last_bounds: Option<Bounds<Pixels>>,
    last_slice: Option<MaskedSlice>,
    last_layout: Option<MaskedLineCache>,
    bullet_advance_cache: Option<BulletAdvanceCache>,
    on_accept: InputVoidCallback,
    on_edit_ok: InputVoidCallback,
    on_edit_error: InputErrorCallback,
    on_paste_denied: InputVoidCallback,
}

impl AccountCookiePasswordInput {
    #[allow(clippy::too_many_arguments)]
    fn new(
        cx: &mut App,
        focus_handle: FocusHandle,
        provider: Option<AccountCookieProvider>,
        placeholder: SharedString,
        palette: AccountCookiePalette,
        bound_session_id: u64,
        explicit_paste_allowed: bool,
        on_accept: InputVoidCallback,
        on_edit_ok: InputVoidCallback,
        on_edit_error: InputErrorCallback,
        on_paste_denied: InputVoidCallback,
    ) -> Entity<Self> {
        let state = ControlledInputState::for_session(bound_session_id, explicit_paste_allowed);
        cx.new(|_| Self {
            focus_handle,
            provider,
            was_focused: false,
            state,
            placeholder,
            placeholder_color_rgb: palette.page_secondary_text_rgb,
            text_color_rgb: palette.page_primary_text_rgb,
            selected_text_color_rgb: palette.input_selected_text_rgb,
            caret_color_rgb: palette.page_primary_text_rgb,
            scroll_char: 0,
            is_selecting: false,
            last_bounds: None,
            last_slice: None,
            last_layout: None,
            bullet_advance_cache: None,
            on_accept,
            on_edit_ok,
            on_edit_error,
            on_paste_denied,
        })
    }

    fn bound_session_id(&self) -> u64 {
        self.state.bound_session_id()
    }

    fn is_active(&self) -> bool {
        self.state.is_active()
    }

    fn reset_visual_caches(&mut self) {
        self.scroll_char = 0;
        self.is_selecting = false;
        self.was_focused = false;
        self.last_bounds = None;
        self.last_slice = None;
        self.last_layout = None;
    }

    fn lock_and_clear_inner(&mut self) -> bool {
        let state_changed = self.state.lock_and_clear();
        let ui_changed = self.was_focused
            || self.is_selecting
            || self.last_bounds.is_some()
            || self.last_slice.is_some()
            || self.last_layout.is_some();
        self.reset_visual_caches();
        state_changed || ui_changed
    }

    fn sync_from_model(
        &mut self,
        placeholder: SharedString,
        palette: AccountCookiePalette,
        model: &AccountCookieModel,
        cx: &mut Context<Self>,
    ) {
        let mut dirty = false;
        if self.placeholder != placeholder {
            self.placeholder = placeholder;
            self.last_layout = None;
            dirty = true;
        }
        if self.placeholder_color_rgb != palette.page_secondary_text_rgb
            || self.text_color_rgb != palette.page_primary_text_rgb
            || self.selected_text_color_rgb != palette.input_selected_text_rgb
            || self.caret_color_rgb != palette.page_primary_text_rgb
        {
            self.placeholder_color_rgb = palette.page_secondary_text_rgb;
            self.text_color_rgb = palette.page_primary_text_rgb;
            self.selected_text_color_rgb = palette.input_selected_text_rgb;
            self.caret_color_rgb = palette.page_primary_text_rgb;
            self.last_layout = None;
            dirty = true;
        }
        let state_changed = self.state.sync_from_model(model);
        if !self.state.is_active() {
            self.reset_visual_caches();
        }
        if state_changed || dirty {
            cx.notify();
        }
    }

    fn select_all_and_paste_from_clipboard(
        &mut self,
        replace_all: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.state.is_active() {
            return;
        }
        let session_id = self.state.bound_session_id();
        if !self.state.is_explicit_paste_allowed() {
            (self.on_paste_denied)(session_id, window, cx);
            return;
        }
        if replace_all {
            self.state.buffer.select_all();
        }
        let Some(mut text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            cx.notify();
            return;
        };
        let mut smart_extracted = model::extract_paste_cookie_for_provider(self.provider, &text);
        let paste_slice: &str = smart_extracted.as_deref().unwrap_or(text.as_str());
        let res = self.state.try_replace_from_paste(paste_slice, replace_all);
        // Wipe all temporary secret copies owned by this component.
        if let Some(ref mut extracted) = smart_extracted {
            zeroize_string(extracted);
        }
        zeroize_string(&mut text);
        let Some(res) = res else {
            return;
        };
        match res {
            Ok(_) => {
                self.last_layout = None;
                (self.on_edit_ok)(session_id, window, cx);
                cx.notify();
            }
            Err(err) => {
                (self.on_edit_error)(session_id, err, window, cx);
            }
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.state.buffer.is_empty() {
            return 0;
        }
        let (Some(bounds), Some(cache), Some(slice)) = (
            self.last_bounds.as_ref(),
            self.last_layout.as_ref(),
            self.last_slice.as_ref(),
        ) else {
            return self.state.buffer.cursor_char();
        };
        if cache.is_placeholder || cache.buffer_version != self.state.buffer.version() {
            return self.state.buffer.cursor_char();
        }
        let local_x = (position.x - bounds.left()).max(px(0.0));
        let local_byte = cache.line.closest_index_for_x(local_x);
        let local_char = (local_byte / PASSWORD_MASK_CHAR.len_utf8()).min(slice.visible_chars);
        (slice.scroll_char + local_char).min(self.state.buffer.char_count())
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.state.is_active() {
            return;
        }
        self.focus_handle.focus(window, cx);
        let offset = self.index_for_mouse_position(event.position);
        self.is_selecting = true;
        let changed = match event.click_count {
            2 | 3 => self.state.buffer.select_all(),
            _ if event.modifiers.shift => self.state.buffer.select_to(offset),
            _ => self.state.buffer.move_to(offset),
        };
        if changed {
            cx.notify();
        }
        cx.stop_propagation();
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.is_selecting || !self.state.is_active() {
            return;
        }
        let offset = self.index_for_mouse_position(event.position);
        if self.state.buffer.select_to(offset) {
            cx.notify();
        }
    }

    fn handle_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = ev.keystroke.key.as_str();
        let mods = &ev.keystroke.modifiers;
        let ctrl = mods.control || mods.platform;
        let shift = mods.shift;

        // Escape and Tab/Shift+Tab bubble up to the modal dialog controller.
        if key.eq_ignore_ascii_case("escape") || key.eq_ignore_ascii_case("tab") {
            return;
        }

        if ctrl && matches!(key.to_ascii_lowercase().as_str(), "c" | "x") {
            // Never allow copying or cutting a masked Cookie to the clipboard.
            window.prevent_default();
            cx.stop_propagation();
            return;
        }

        if !self.state.is_active() {
            return;
        }
        let session_id = self.state.bound_session_id();

        if is_enter_key(key) {
            window.prevent_default();
            cx.stop_propagation();
            (self.on_accept)(session_id, window, cx);
            return;
        }

        if ctrl {
            match key.to_ascii_lowercase().as_str() {
                "a" => {
                    if self.state.buffer.select_all() {
                        cx.notify();
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "v" => {
                    self.select_all_and_paste_from_clipboard(false, window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "backspace" => {
                    if let Ok(true) = self.state.buffer.delete_word_backward() {
                        self.last_layout = None;
                        (self.on_edit_ok)(session_id, window, cx);
                        cx.notify();
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "delete" => {
                    if let Ok(true) = self.state.buffer.delete_word_forward() {
                        self.last_layout = None;
                        (self.on_edit_ok)(session_id, window, cx);
                        cx.notify();
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "left" => {
                    let target = self
                        .state
                        .buffer
                        .prev_token_boundary(self.state.buffer.cursor_char());
                    let changed = if shift {
                        self.state.buffer.select_to(target)
                    } else {
                        self.state.buffer.move_to(target)
                    };
                    if changed {
                        cx.notify();
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "right" => {
                    let target = self
                        .state
                        .buffer
                        .next_token_boundary(self.state.buffer.cursor_char());
                    let changed = if shift {
                        self.state.buffer.select_to(target)
                    } else {
                        self.state.buffer.move_to(target)
                    };
                    if changed {
                        cx.notify();
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
                _ => {}
            }
            return;
        }

        if shift && key.eq_ignore_ascii_case("insert") {
            self.select_all_and_paste_from_clipboard(false, window, cx);
            window.prevent_default();
            cx.stop_propagation();
            return;
        }

        match key.to_ascii_lowercase().as_str() {
            "backspace" => {
                if let Ok(true) = self.state.buffer.delete_backward() {
                    self.last_layout = None;
                    (self.on_edit_ok)(session_id, window, cx);
                    cx.notify();
                }
                window.prevent_default();
                cx.stop_propagation();
            }
            "delete" => {
                if let Ok(true) = self.state.buffer.delete_forward() {
                    self.last_layout = None;
                    (self.on_edit_ok)(session_id, window, cx);
                    cx.notify();
                }
                window.prevent_default();
                cx.stop_propagation();
            }
            "left" => {
                let changed = if shift {
                    let target = self.state.buffer.cursor_char().saturating_sub(1);
                    self.state.buffer.select_to(target)
                } else if self.state.buffer.selected_char_range().is_empty() {
                    let target = self.state.buffer.cursor_char().saturating_sub(1);
                    self.state.buffer.move_to(target)
                } else {
                    let start = self.state.buffer.selected_char_range().start;
                    self.state.buffer.move_to(start)
                };
                if changed {
                    cx.notify();
                }
                window.prevent_default();
                cx.stop_propagation();
            }
            "right" => {
                let changed = if shift {
                    let target = self
                        .state
                        .buffer
                        .cursor_char()
                        .saturating_add(1)
                        .min(self.state.buffer.char_count());
                    self.state.buffer.select_to(target)
                } else if self.state.buffer.selected_char_range().is_empty() {
                    let target = self
                        .state
                        .buffer
                        .cursor_char()
                        .saturating_add(1)
                        .min(self.state.buffer.char_count());
                    self.state.buffer.move_to(target)
                } else {
                    let end = self.state.buffer.selected_char_range().end;
                    self.state.buffer.move_to(end)
                };
                if changed {
                    cx.notify();
                }
                window.prevent_default();
                cx.stop_propagation();
            }
            "home" => {
                let changed = if shift {
                    self.state.buffer.select_to(0)
                } else {
                    self.state.buffer.move_to(0)
                };
                if changed {
                    cx.notify();
                }
                window.prevent_default();
                cx.stop_propagation();
            }
            "end" => {
                let end = self.state.buffer.char_count();
                let changed = if shift {
                    self.state.buffer.select_to(end)
                } else {
                    self.state.buffer.move_to(end)
                };
                if changed {
                    cx.notify();
                }
                window.prevent_default();
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn space(&mut self, _: &PlayPause, window: &mut Window, cx: &mut Context<Self>) {
        // Prevent Space inside the Cookie input from toggling playback.
        if !self.state.is_active() {
            cx.stop_propagation();
            return;
        }
        self.replace_text_in_range(None, " ", window, cx);
        cx.stop_propagation();
    }

    fn utf16_range_to_chars(&self, range_utf16: &Range<usize>) -> Range<usize> {
        let max_c = self.state.buffer.char_count();
        let start = range_utf16.start.min(max_c);
        let end = range_utf16.end.min(max_c).max(start);
        start..end
    }
}

impl EntityInputHandler for AccountCookiePasswordInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let req_chars = self.utf16_range_to_chars(&range_utf16);
        let Some((actual_chars, masked)) =
            self.state.masked_text_for_char_range_if_active(req_chars)
        else {
            actual_range.replace(0..0);
            return Some(String::new());
        };
        // Always return mask bullets (`•`) — never plaintext secrets.
        actual_range.replace(actual_chars);
        Some(masked)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let (range, reversed) = self.state.selected_char_range_if_active()?;
        // Every masked bullet (`U+2022`) is exactly one UTF-16 code unit.
        Some(UTF16Selection { range, reversed })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.state.marked_char_range_if_active()
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(true) = self.state.try_unmark() {
            self.last_layout = None;
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.state.is_active() {
            return;
        }
        let session_id = self.state.bound_session_id();
        let range_chars = range_utf16.as_ref().map(|r| self.utf16_range_to_chars(r));
        let Some(res) = self.state.try_replace_char_range(range_chars, new_text) else {
            return;
        };
        match res {
            Ok(changed) => {
                if changed {
                    self.last_layout = None;
                    (self.on_edit_ok)(session_id, window, cx);
                    cx.notify();
                }
            }
            Err(err) => {
                (self.on_edit_error)(session_id, err, window, cx);
            }
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.state.is_active() {
            return;
        }
        let session_id = self.state.bound_session_id();
        let range_chars = range_utf16.as_ref().map(|r| self.utf16_range_to_chars(r));
        let sel_utf16 = new_selected_range_utf16.map(|s| {
            let max_u16 = new_text.encode_utf16().count();
            let a = s.start.min(max_u16);
            let b = s.end.min(max_u16).max(a);
            a..b
        });
        let Some(res) = self
            .state
            .try_replace_and_mark_char_range(range_chars, new_text, sel_utf16)
        else {
            return;
        };
        match res {
            Ok(changed) => {
                if changed {
                    self.last_layout = None;
                    (self.on_edit_ok)(session_id, window, cx);
                    cx.notify();
                }
            }
            Err(err) => {
                (self.on_edit_error)(session_id, err, window, cx);
            }
        }
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if !self.state.is_active() {
            return None;
        }
        let cache = self.last_layout.as_ref()?;
        let slice = self.last_slice.as_ref()?;
        if cache.is_placeholder || cache.buffer_version != self.state.buffer.version() {
            return Some(bounds);
        }
        let chars = self.utf16_range_to_chars(&range_utf16);
        let max_vis = slice.scroll_char + slice.visible_chars;
        let ls = chars.start.clamp(slice.scroll_char, max_vis) - slice.scroll_char;
        let le = chars.end.clamp(slice.scroll_char, max_vis) - slice.scroll_char;
        Some(Bounds::from_corners(
            point(
                bounds.left() + cache.line.x_for_index(mask_byte_offset(ls)),
                bounds.top(),
            ),
            point(
                bounds.left() + cache.line.x_for_index(mask_byte_offset(le)),
                bounds.bottom(),
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        pt: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        if !self.state.is_active() {
            return None;
        }
        let bounds = self.last_bounds?;
        let cache = self.last_layout.as_ref()?;
        let slice = self.last_slice.as_ref()?;
        if cache.is_placeholder || cache.buffer_version != self.state.buffer.version() {
            return None;
        }
        let local = bounds.localize(&pt)?;
        let local_byte = cache.line.closest_index_for_x(local.x);
        let local_char = (local_byte / PASSWORD_MASK_CHAR.len_utf8()).min(slice.visible_chars);
        Some((slice.scroll_char + local_char).min(self.state.buffer.char_count()))
    }
}

impl Focusable for AccountCookiePasswordInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

struct MaskedTextElement {
    input: Entity<AccountCookiePasswordInput>,
}

struct MaskedPrepaintState {
    line: ShapedLine,
    selection: Option<PaintQuad>,
    cursor: Option<PaintQuad>,
}

impl IntoElement for MaskedTextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for MaskedTextElement {
    type RequestLayoutState = ();
    type PrepaintState = MaskedPrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = gpui::relative(1.0).into();
        style.size.height = px(layout::INPUT_LINE_HEIGHT).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let style = window.text_style();
        let font = style.font();
        let font_size = px(layout::INPUT_FONT_SIZE);
        let font_size_bits = f32::from(font_size).to_bits();
        let scale_factor_bits = window.scale_factor().to_bits();

        let (
            focus_handle,
            is_active,
            was_focused,
            is_empty,
            buffer_version,
            placeholder,
            text_color,
            placeholder_color,
            selected_text_color,
            caret_color,
            prev_scroll,
            adv_cache_hit,
        ) = {
            let input = self.input.read(cx);
            let adv_hit = input
                .bullet_advance_cache
                .as_ref()
                .filter(|c| {
                    c.font == font
                        && c.font_size_bits == font_size_bits
                        && c.scale_factor_bits == scale_factor_bits
                })
                .map(|c| c.advance);
            (
                input.focus_handle.clone(),
                input.state.is_active(),
                input.was_focused,
                input.state.buffer.is_empty(),
                input.state.buffer.version(),
                input.placeholder.clone(),
                palette::IntoColor::into_color(rgb(input.text_color_rgb)),
                palette::IntoColor::into_color(rgb(input.placeholder_color_rgb)),
                palette::IntoColor::into_color(rgb(input.selected_text_color_rgb)),
                rgb(input.caret_color_rgb),
                input.scroll_char,
                adv_hit,
            )
        };

        let focused = is_active && focus_handle.is_focused(window) && window.last_input_was_keyboard();
        if was_focused && !focused {
            self.input.update(cx, |input, _| {
                input.state.buffer.unmark();
                input.was_focused = false;
                input.is_selecting = false;
                input.last_layout = None;
            });
        } else if !was_focused && focused {
            self.input.update(cx, |input, _| {
                input.was_focused = true;
            });
        }

        // Exact QML rule (`SettingsPage.qml:1329`): placeholder hides on focus.
        let show_placeholder = !is_active || (is_empty && !focused);
        if show_placeholder {
            let cached = self
                .input
                .read(cx)
                .last_layout
                .as_ref()
                .filter(|c| {
                    c.is_placeholder
                        && c.buffer_version == buffer_version
                        && c.font == font
                        && c.font_size_bits == font_size_bits
                        && c.text_color == placeholder_color
                        && c.scale_factor_bits == scale_factor_bits
                })
                .map(|c| c.line.clone());

            let line = if let Some(line) = cached {
                line
            } else {
                let run = TextRun {
                    len: placeholder.len(),
                    font: font.clone(),
                    color: placeholder_color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                    letter_spacing: None,
                };
                let shaped = window
                    .text_system()
                    .shape_line(placeholder, font_size, &[run], None);
                self.input.update(cx, |input, _| {
                    input.last_slice = None;
                    input.last_layout = Some(MaskedLineCache {
                        buffer_version,
                        is_placeholder: true,
                        scroll_char: 0,
                        visible_chars: 0,
                        selected_local: None,
                        marked_local: None,
                        font,
                        font_size_bits,
                        text_color: placeholder_color,
                        selected_text_color,
                        scale_factor_bits,
                        line: shaped.clone(),
                    });
                });
                shaped
            };

            return MaskedPrepaintState {
                line,
                selection: None,
                cursor: None,
            };
        }

        let bullet_advance = if let Some(adv) = adv_cache_hit {
            adv
        } else {
            let run = TextRun {
                len: PASSWORD_MASK_STR.len(),
                font: font.clone(),
                color: text_color,
                background_color: None,
                underline: None,
                strikethrough: None,
                letter_spacing: None,
            };
            let single = window.text_system().shape_line(
                SharedString::from(PASSWORD_MASK_STR),
                font_size,
                &[run],
                None,
            );
            let adv = single.width().max(px(4.0));
            self.input.update(cx, |input, _| {
                input.bullet_advance_cache = Some(BulletAdvanceCache {
                    font: font.clone(),
                    font_size_bits,
                    scale_factor_bits,
                    advance: adv,
                });
            });
            adv
        };

        let adv_f = f32::from(bullet_advance).max(1.0);
        let fit_chars = ((f32::from(bounds.size.width).max(0.0) / adv_f).ceil() as usize)
            .clamp(1, model::MAX_SHAPED_MASK_CHARS);
        let slice = self
            .input
            .read(cx)
            .state
            .buffer
            .compute_masked_slice(prev_scroll, fit_chars);

        let cached_line = self
            .input
            .read(cx)
            .last_layout
            .as_ref()
            .filter(|c| {
                !c.is_placeholder
                    && c.buffer_version == buffer_version
                    && c.scroll_char == slice.scroll_char
                    && c.visible_chars == slice.visible_chars
                    && c.selected_local == slice.selected_local
                    && c.marked_local == slice.marked_local
                    && c.font == font
                    && c.font_size_bits == font_size_bits
                    && c.text_color == text_color
                    && c.selected_text_color == selected_text_color
                    && c.scale_factor_bits == scale_factor_bits
            })
            .map(|c| c.line.clone());

        let line = if let Some(line) = cached_line {
            line
        } else {
            let masked_str = build_masked_runs_text(slice.visible_chars);
            let runs = build_masked_text_runs(
                masked_str.len(),
                slice.visible_chars,
                slice.selected_local.as_ref(),
                slice.marked_local.as_ref(),
                &font,
                text_color,
                selected_text_color,
            );
            let shaped = window.text_system().shape_line(
                SharedString::from(masked_str),
                font_size,
                &runs,
                None,
            );
            self.input.update(cx, |input, _| {
                input.scroll_char = slice.scroll_char;
                input.last_slice = Some(slice.clone());
                input.last_layout = Some(MaskedLineCache {
                    buffer_version,
                    is_placeholder: false,
                    scroll_char: slice.scroll_char,
                    visible_chars: slice.visible_chars,
                    selected_local: slice.selected_local.clone(),
                    marked_local: slice.marked_local.clone(),
                    font,
                    font_size_bits,
                    text_color,
                    selected_text_color,
                    scale_factor_bits,
                    line: shaped.clone(),
                });
            });
            shaped
        };

        let (selection, cursor) = if let Some(sel) = slice.selected_local.as_ref() {
            let sx = line.x_for_index(mask_byte_offset(sel.start));
            let ex = line.x_for_index(mask_byte_offset(sel.end));
            (
                Some(fill(
                    Bounds::from_corners(
                        point(bounds.left() + sx, bounds.top()),
                        point(bounds.left() + ex, bounds.bottom()),
                    ),
                    rgba(layout::INPUT_SELECTION_RGBA),
                )),
                None,
            )
        } else if focused {
            let cx_pos = line.x_for_index(mask_byte_offset(slice.cursor_local));
            (
                None,
                Some(fill(
                    Bounds::new(
                        point(bounds.left() + cx_pos, bounds.top()),
                        size(px(1.0), bounds.bottom() - bounds.top()),
                    ),
                    caret_color,
                )),
            )
        } else {
            (None, None)
        };

        MaskedPrepaintState {
            line,
            selection,
            cursor,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (focus_handle, is_active) = {
            let input = self.input.read(cx);
            (input.focus_handle.clone(), input.state.is_active())
        };
        if is_active {
            // `self.input` is allocated per input session with an immutable
            // `bound_session_id` and permanently locked on exit/switch/revocation,
            // so a captured handler from session A can never read or write session B.
            window.handle_input(
                &focus_handle,
                ElementInputHandler::new(bounds, self.input.clone()),
                cx,
            );
        }
        if is_active && let Some(selection) = prepaint.selection.take() {
            window.paint_quad(selection);
        }
        let line_h = px(layout::INPUT_LINE_HEIGHT);
        let _ = prepaint.line.paint(
            point(bounds.left(), bounds.top()),
            line_h,
            TextAlign::Left,
            None,
            window,
            cx,
        );
        if is_active
            && focus_handle.is_focused(window)
            && let Some(cursor) = prepaint.cursor.take()
        {
            window.paint_quad(cursor);
        }
        if is_active {
            self.input.update(cx, |input, _| {
                input.last_bounds = Some(bounds);
            });
        }
    }
}

fn build_masked_runs_text(char_count: usize) -> String {
    let mut s = String::with_capacity(char_count * PASSWORD_MASK_CHAR.len_utf8());
    for _ in 0..char_count {
        s.push(PASSWORD_MASK_CHAR);
    }
    s
}

fn build_masked_text_runs(
    total_bytes: usize,
    visible_chars: usize,
    selected_local: Option<&Range<usize>>,
    marked_local: Option<&Range<usize>>,
    font: &Font,
    text_color: Hsla,
    selected_text_color: Hsla,
) -> Vec<TextRun> {
    if visible_chars == 0 || total_bytes == 0 {
        return vec![TextRun {
            len: 0,
            font: font.clone(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
            letter_spacing: None,
        }];
    }
    let mut stops = vec![0usize, visible_chars];
    if let Some(sel) = selected_local {
        stops.push(sel.start.min(visible_chars));
        stops.push(sel.end.min(visible_chars));
    }
    if let Some(m) = marked_local {
        stops.push(m.start.min(visible_chars));
        stops.push(m.end.min(visible_chars));
    }
    stops.sort_unstable();
    stops.dedup();

    let mut runs = Vec::with_capacity(stops.len().saturating_sub(1));
    for pair in stops.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if b <= a {
            continue;
        }
        let is_sel = selected_local.is_some_and(|s| a >= s.start && b <= s.end);
        let is_marked = marked_local.is_some_and(|m| a >= m.start && b <= m.end);
        let color = if is_sel {
            selected_text_color
        } else {
            text_color
        };
        let underline = is_marked.then_some(UnderlineStyle {
            color: Some(color),
            thickness: px(1.0),
            wavy: false,
        });
        runs.push(TextRun {
            len: mask_byte_offset(b - a),
            font: font.clone(),
            color,
            background_color: None,
            underline,
            strikethrough: None,
            letter_spacing: None,
        });
    }
    runs
}

impl Render for AccountCookiePasswordInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.state.is_active() {
            return div()
                .id(("lf-account-cookie-masked-input", cx.entity_id()))
                .w_full()
                .flex()
                .items_center()
                .cursor_default()
                .child(
                    div()
                        .w_full()
                        .overflow_hidden()
                        .text_size(px(layout::INPUT_FONT_SIZE))
                        .line_height(px(layout::INPUT_LINE_HEIGHT))
                        .text_color(rgb(self.placeholder_color_rgb))
                        .child(self.placeholder.clone()),
                )
                .into_any_element();
        }
        div()
            .id(("lf-account-cookie-masked-input", cx.entity_id()))
            .w_full()
            .flex()
            .items_center()
            .key_context("TextInput")
            .track_focus(&self.focus_handle)
            .role(Role::TextInput)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::space))
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(div().w_full().overflow_hidden().child(MaskedTextElement {
                input: cx.entity(),
            }))
            .into_any_element()
    }
}

// ---------------------------------------------------------------------------
// Controlled modal dialog view (`SettingsPage.qml:1283-1373` / `AlertDialog`)
// ---------------------------------------------------------------------------

pub struct ListenFreeAccountCookieDialog {
    id: ElementId,
    model: AccountCookieModel,
    motion: AccountCookieMotionState,
    dialog_focus: FocusHandle,
    input_focus: FocusHandle,
    input_focus_exposed: bool,
    stale_focus_handles: Vec<FocusHandle>,
    paste_focus: FocusHandle,
    cancel_focus: FocusHandle,
    save_focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    password_input: Option<Entity<AccountCookiePasswordInput>>,
    origin_instant: Instant,
    on_submit: Option<AccountCookieSubmitHandler>,
    on_event: Option<AccountCookieUiEventHandler>,
}

impl ListenFreeAccountCookieDialog {
    pub fn new(snapshot: Arc<AccountCookieSnapshot>, cx: &mut Context<Self>) -> Self {
        let model = AccountCookieModel::new((*snapshot).clone());
        let snap = model.snapshot();
        let motion = AccountCookieMotionState::new(model.is_open(), snap.theme.is_dark());

        let dialog_focus = cx.focus_handle();
        let input_focus = cx.focus_handle();
        let paste_focus = cx.focus_handle();
        let cancel_focus = cx.focus_handle();
        let save_focus = cx.focus_handle();

        let mut dialog = Self {
            id: ElementId::Name(SharedString::from("accountCookieDialog")),
            model,
            motion,
            dialog_focus,
            input_focus,
            input_focus_exposed: false,
            stale_focus_handles: Vec::new(),
            paste_focus,
            cancel_focus,
            save_focus,
            return_focus: None,
            password_input: None,
            origin_instant: Instant::now(),
            on_submit: None,
            on_event: None,
        };
        if dialog.model.can_edit() {
            dialog.password_input = Some(dialog.spawn_password_input(cx));
            dialog.input_focus_exposed = true;
        }
        dialog
    }

    fn spawn_password_input(&self, cx: &mut Context<Self>) -> Entity<AccountCookiePasswordInput> {
        let bound_session = self.model.input_session_id();
        let paste_allowed = self.model.can_paste();
        let snap = self.model.snapshot();
        let palette = AccountCookiePalette::for_theme(snap.theme.is_dark());
        let placeholder = SharedString::from(snap.locale.copy().placeholder);
        let focus_handle = self.input_focus.clone();

        let weak_accept = cx.entity().downgrade();
        let on_accept: InputVoidCallback = Box::new(move |session_id, window, cx| {
            if session_id != bound_session {
                return;
            }
            let weak = weak_accept.clone();
            window.defer(cx, move |window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    if !this.model.matches_input_session(bound_session) {
                        return;
                    }
                    this.handle_save(window, cx);
                });
            });
        });

        let weak_ok = cx.entity().downgrade();
        let on_edit_ok: InputVoidCallback = Box::new(move |session_id, window, cx| {
            if session_id != bound_session {
                return;
            }
            let weak = weak_ok.clone();
            window.defer(cx, move |_, cx| {
                let _ = weak.update(cx, |this, cx| {
                    if !this.model.matches_input_session(bound_session) {
                        return;
                    }
                    if this.model.active_notice().is_some() {
                        this.model.set_notice(None);
                        cx.notify();
                    }
                });
            });
        });

        let weak_err = cx.entity().downgrade();
        let on_edit_error: InputErrorCallback = Box::new(move |session_id, _err, window, cx| {
            if session_id != bound_session {
                return;
            }
            let weak = weak_err.clone();
            window.defer(cx, move |window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    if !this.model.matches_input_session(bound_session) {
                        return;
                    }
                    let notice = AccountCookieNotice::InvalidOrTooLong;
                    this.model.set_notice(Some(notice));
                    this.emit_ui_event(
                        AccountCookieUiEvent::Notice {
                            provider: this.model.provider(),
                            generation: this.model.generation(),
                            notice,
                        },
                        window,
                        cx,
                    );
                    cx.notify();
                });
            });
        });

        let weak_paste_denied = cx.entity().downgrade();
        let on_paste_denied: InputVoidCallback = Box::new(move |session_id, window, cx| {
            if session_id != bound_session {
                return;
            }
            let weak = weak_paste_denied.clone();
            window.defer(cx, move |window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    if !this.model.matches_input_session(bound_session) {
                        return;
                    }
                    let notice = if this.model.snapshot().busy {
                        AccountCookieNotice::Busy
                    } else {
                        AccountCookieNotice::Unavailable
                    };
                    this.model.set_notice(Some(notice));
                    this.emit_ui_event(
                        AccountCookieUiEvent::Notice {
                            provider: this.model.provider(),
                            generation: this.model.generation(),
                            notice,
                        },
                        window,
                        cx,
                    );
                    cx.notify();
                });
            });
        });

        AccountCookiePasswordInput::new(
            cx,
            focus_handle,
            self.model.provider(),
            placeholder,
            palette,
            bound_session,
            paste_allowed,
            on_accept,
            on_edit_ok,
            on_edit_error,
            on_paste_denied,
        )
    }

    /// Permanently locks and clears any mounted password entity, detaches it,
    /// and rotates `input_focus` so stale platform handlers or focus handles
    /// from an earlier session can never reach a later session.
    fn retire_password_input(&mut self, queue_blur: bool, cx: &mut Context<Self>) {
        if let Some(old) = self.password_input.take() {
            old.update(cx, |input, cx| {
                input.lock_and_clear_inner();
                cx.notify();
            });
        }
        if self.input_focus_exposed {
            let old_focus = std::mem::replace(&mut self.input_focus, cx.focus_handle());
            if queue_blur {
                self.stale_focus_handles.push(old_focus);
            }
            self.input_focus_exposed = false;
        }
    }

    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    /// Sets the focus handle (e.g., the NetEase or Bilibili Login button) to
    /// focus when the dialog closes.
    pub fn set_return_focus(&mut self, handle: Option<FocusHandle>) {
        self.return_focus = handle;
    }

    /// Registers the one-shot handler receiving validated submissions wrapped
    /// in a non-`Debug` capsule.
    pub fn set_on_submit(&mut self, handler: AccountCookieSubmitHandler) {
        self.on_submit = Some(handler);
    }

    /// Registers the handler for non-secret UI events (`Dismissed`, `Notice`).
    pub fn set_on_event(&mut self, handler: AccountCookieUiEventHandler) {
        self.on_event = Some(handler);
    }

    pub fn snapshot(&self) -> &AccountCookieSnapshot {
        self.model.snapshot()
    }

    pub fn is_open(&self) -> bool {
        self.model.is_open()
    }

    pub fn is_visible(&self) -> bool {
        self.model.is_open() || self.motion.is_visible()
    }

    /// Synchronizes an authoritative host snapshot. Stale generations and
    /// same-generation reopen/switch/capability-escalation replays are ignored.
    /// Re-opening, closing, provider switches, generation bumps, entering busy,
    /// and capability revocation permanently lock/retire the previous password
    /// entity, wipe its owned buffer, rotate its focus handle, and invalidate
    /// any pending submission ticket.
    pub fn sync_snapshot(&mut self, snapshot: Arc<AccountCookieSnapshot>, cx: &mut Context<Self>) {
        let fx = self.model.sync_snapshot((*snapshot).clone());
        if !fx.accepted {
            return;
        }
        let snap = self.model.snapshot();
        let palette = AccountCookiePalette::for_theme(snap.theme.is_dark());
        let placeholder = SharedString::from(snap.locale.copy().placeholder);
        let can_edit = self.model.can_edit();
        let target_session_id = self.model.input_session_id();

        if !can_edit {
            self.motion.clear_pointers();
            self.retire_password_input(true, cx);
        } else {
            let reuse_existing = !fx.clear_input
                && self
                    .password_input
                    .as_ref()
                    .is_some_and(|e| e.read(cx).bound_session_id() == target_session_id);
            if reuse_existing {
                if let Some(existing) = self.password_input.clone() {
                    existing.update(cx, |input, cx| {
                        input.sync_from_model(placeholder, palette, &self.model, cx);
                    });
                }
            } else {
                if fx.clear_input {
                    self.motion.clear_pointers();
                }
                self.retire_password_input(true, cx);
                self.password_input = Some(self.spawn_password_input(cx));
                self.input_focus_exposed = true;
            }
        }
        cx.notify();
    }

    fn now_ms(&self) -> u64 {
        self.origin_instant.elapsed().as_millis() as u64
    }

    fn focus_inside_dialog(&self, window: &Window) -> bool {
        self.dialog_focus.is_focused(window)
            || self.input_focus.is_focused(window)
            || self.paste_focus.is_focused(window)
            || self.cancel_focus.is_focused(window)
            || self.save_focus.is_focused(window)
            || self.stale_focus_handles.iter().any(|h| h.is_focused(window))
    }

    fn blur_if_focused(&self, window: &mut Window) {
        if self.focus_inside_dialog(window) {
            window.blur();
        }
    }

    fn emit_ui_event(&self, event: AccountCookieUiEvent, window: &mut Window, cx: &mut App) {
        if let Some(handler) = self.on_event.clone() {
            window.defer(cx, move |window, cx| {
                handler(event, window, cx);
            });
        }
    }

    fn handle_dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let evt = if let Some(input_entity) = self.password_input.clone() {
            let mut dismissed = None;
            input_entity.update(cx, |input, cx| {
                dismissed = self.model.dismiss_input(&mut input.state);
                if dismissed.is_some() {
                    input.reset_visual_caches();
                    cx.notify();
                }
            });
            dismissed
        } else {
            self.model.dismiss_without_input()
        };
        if let Some(event) = evt {
            self.blur_if_focused(window);
            self.retire_password_input(false, cx);
            self.motion.clear_pointers();
            self.emit_ui_event(event, window, cx);
            cx.notify();
        }
    }

    fn handle_paste_button(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.is_open() {
            return;
        }
        if !self.model.can_paste() {
            let notice = if self.model.snapshot().busy {
                AccountCookieNotice::Busy
            } else {
                AccountCookieNotice::Unavailable
            };
            self.model.set_notice(Some(notice));
            self.emit_ui_event(
                AccountCookieUiEvent::Notice {
                    provider: self.model.provider(),
                    generation: self.model.generation(),
                    notice,
                },
                window,
                cx,
            );
            cx.notify();
            return;
        }
        let Some(input_entity) = self.password_input.clone() else {
            let notice = AccountCookieNotice::Unavailable;
            self.model.set_notice(Some(notice));
            self.emit_ui_event(
                AccountCookieUiEvent::Notice {
                    provider: self.model.provider(),
                    generation: self.model.generation(),
                    notice,
                },
                window,
                cx,
            );
            cx.notify();
            return;
        };
        // Matches `SettingsPage.qml:1346-1348`: focus, selectAll, paste.
        self.input_focus.focus(window, cx);
        input_entity.update(cx, |input, cx| {
            input.select_all_and_paste_from_clipboard(true, window, cx);
        });
        cx.notify();
    }

    fn handle_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (submission, outcome, should_retire) =
            if let Some(input_entity) = self.password_input.clone() {
                input_entity.update(cx, |input, cx| {
                    let (sub, out) = self.model.submit_input(&mut input.state);
                    let retire =
                        sub.is_some() || out.close_and_return_focus || !self.model.can_edit();
                    if retire {
                        input.reset_visual_caches();
                        cx.notify();
                    }
                    (sub, out, retire)
                })
            } else {
                let (sub, out) = self.model.submit_without_input();
                let retire = sub.is_some() || out.close_and_return_focus || !self.model.can_edit();
                (sub, out, retire)
            };

        if outcome.close_and_return_focus {
            self.blur_if_focused(window);
        }
        if should_retire {
            self.retire_password_input(!outcome.close_and_return_focus, cx);
        }
        if let Some(event) = outcome.ui_event {
            self.emit_ui_event(event, window, cx);
        }
        if let Some(sub) = submission {
            self.motion.clear_pointers();
            if self.on_submit.is_some() {
                let ticket = sub.ticket();
                let weak = cx.entity().downgrade();
                window.defer(cx, move |window, cx| {
                    let Some(handler) = weak
                        .update(cx, |this, _| {
                            let handler = this.on_submit.clone();
                            if handler.is_some()
                                && this.model.authorize_and_consume_ticket(ticket)
                            {
                                handler
                            } else {
                                // Only revoke when `ticket` matches the armed ticket so a
                                // stale callback cannot cancel a newer session's submission.
                                this.model.revoke_ticket(ticket);
                                None
                            }
                        })
                        .ok()
                        .flatten()
                    else {
                        // Drop immediately to wipe the owned payload on mismatch/revocation.
                        drop(sub);
                        return;
                    };
                    handler(sub, window, cx);
                });
            } else {
                // Fail closed: revoke matching ticket, drop to wipe owned payload, report unavailable.
                let ticket = sub.ticket();
                self.model.revoke_ticket(ticket);
                let provider = sub.provider();
                let generation = sub.generation();
                drop(sub);
                self.model.set_notice(Some(AccountCookieNotice::Unavailable));
                self.emit_ui_event(
                    AccountCookieUiEvent::Notice {
                        provider: Some(provider),
                        generation,
                        notice: AccountCookieNotice::Unavailable,
                    },
                    window,
                    cx,
                );
            }
        }
        cx.notify();
    }

    fn current_focus_target(&self, window: &Window) -> Option<AccountCookieFocusTarget> {
        if self.input_focus.is_focused(window) {
            Some(AccountCookieFocusTarget::PasswordInput)
        } else if self.paste_focus.is_focused(window) {
            Some(AccountCookieFocusTarget::PasteButton)
        } else if self.cancel_focus.is_focused(window) {
            Some(AccountCookieFocusTarget::CancelButton)
        } else if self.save_focus.is_focused(window) {
            Some(AccountCookieFocusTarget::SaveButton)
        } else {
            None
        }
    }

    fn focus_handle_for(&self, target: AccountCookieFocusTarget) -> FocusHandle {
        match target {
            AccountCookieFocusTarget::PasswordInput => self.input_focus.clone(),
            AccountCookieFocusTarget::PasteButton => self.paste_focus.clone(),
            AccountCookieFocusTarget::CancelButton => self.cancel_focus.clone(),
            AccountCookieFocusTarget::SaveButton => self.save_focus.clone(),
        }
    }

    fn move_focus(&self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let ring = self.model.focus_ring();
        let current = self.current_focus_target(window);
        if let Some(next) = step_focus(&ring, current, forward) {
            self.focus_handle_for(next).focus(window, cx);
        }
    }

    fn activate_focused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.is_open() {
            return;
        }
        match self.current_focus_target(window) {
            Some(AccountCookieFocusTarget::PasswordInput) => self.handle_save(window, cx),
            Some(AccountCookieFocusTarget::PasteButton) => self.handle_paste_button(window, cx),
            Some(AccountCookieFocusTarget::CancelButton) => self.handle_dismiss(window, cx),
            Some(AccountCookieFocusTarget::SaveButton) => self.handle_save(window, cx),
            None => {}
        }
    }

    fn handle_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.model.is_open() {
            return;
        }
        let key = ev.keystroke.key.as_str();
        if key.eq_ignore_ascii_case("escape") {
            cx.stop_propagation();
            self.handle_dismiss(window, cx);
            return;
        }
        if key.eq_ignore_ascii_case("tab") {
            cx.stop_propagation();
            self.move_focus(!ev.keystroke.modifiers.shift, window, cx);
            return;
        }
        if is_enter_key(key) || is_space_key(key) {
            if self.input_focus.is_focused(window) {
                return;
            }
            cx.stop_propagation();
            self.activate_focused(window, cx);
        }
    }

    fn build_card_inner(
        &mut self,
        dlg: AccountCookieDialogLayout,
        palette: AccountCookiePalette,
        frame: &AccountCookieMotionFrame,
        message_text: String,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let snap = self.model.snapshot();
        let locale = snap.locale;
        let generation = snap.generation;
        let provider = snap.provider;
        let copy = locale.copy();
        let is_open = self.model.is_open();
        let paste_enabled = is_open && self.model.can_paste();
        let cancel_enabled = is_open && self.model.can_cancel();
        let save_enabled = is_open && self.model.can_save();
        let active_session_id = self.model.input_session_id();
        let active_input = if is_open && self.model.can_edit() && active_session_id != 0 {
            self.password_input
                .as_ref()
                .filter(|e| {
                    let r = e.read(cx);
                    r.bound_session_id() == active_session_id && r.is_active()
                })
                .cloned()
        } else {
            None
        };
        let input_enabled = active_input.is_some();

        let kbd = window.last_input_was_keyboard();
        let input_focused = input_enabled && self.input_focus.is_focused(window);
        let paste_focused = paste_enabled && self.paste_focus.is_focused(window) && kbd;
        let cancel_focused = cancel_enabled && self.cancel_focus.is_focused(window) && kbd;
        let save_focused = save_enabled && self.save_focus.is_focused(window) && kbd;

        let notice_text = self.model.active_notice().map(|n| n.text(locale));

        div()
            .relative()
            .w(px(dlg.card.width))
            .h(px(dlg.inner_card_height))
            // Title (`AlertDialog.qml:73-81`)
            .child(
                div()
                    .absolute()
                    .left(px(layout::DIALOG_CARD_PAD))
                    .top(px(dlg.title_y))
                    .w(px(dlg.content_width))
                    .flex()
                    .justify_center()
                    .text_size(px(layout::DIALOG_TITLE_FONT_SIZE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(palette.dialog_title_rgb))
                    .child(copy.title),
            )
            // Message (`AlertDialog.qml:82-91`, `SettingsPage.qml:1290-1291`)
            .child(
                div()
                    .absolute()
                    .left(px(layout::DIALOG_CARD_PAD))
                    .top(px(dlg.message_y))
                    .w(px(dlg.content_width))
                    .text_center()
                    .text_size(px(layout::DIALOG_MESSAGE_FONT_SIZE))
                    .line_height(px(layout::DIALOG_MESSAGE_LINE_HEIGHT))
                    .text_color(rgb(palette.dialog_message_rgb))
                    .child(message_text),
            )
            // 48px tall / 12px radius masked password input (`SettingsPage.qml:1301-1338`).
            // During exit animation (`!is_open`) or when disabled, mounts only an
            // inert visual placeholder with zero input/IME/focus handlers.
            .child(
                div()
                    .id(SharedString::from(format!("lf-account-cookie-input-box-{}", generation.0)))
                    .absolute()
                    .left(px(dlg.input_rect.x))
                    .top(px(dlg.input_rect.y))
                    .w(px(dlg.input_rect.width))
                    .h(px(dlg.input_rect.height))
                    .px(px(layout::INPUT_PAD_X))
                    .rounded(px(layout::INPUT_RADIUS))
                    .bg(rgb(palette.input_bg_rgb))
                    .border(px(AccountCookiePalette::input_border_width(input_focused)))
                    .border_color(rgb(palette.input_border_color_rgb(input_focused)))
                    .when(!input_enabled, |d| d.opacity(layout::UI_BUTTON_DISABLED_OPACITY))
                    .when(is_open && !input_enabled, |d| {
                        d.tooltip(build_tooltip(copy.save_unavailable))
                    })
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .when(input_enabled, |d| {
                        d.on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider && this.model.can_edit() {
                                    this.input_focus.focus(window, cx);
                                }
                                cx.stop_propagation();
                            }),
                        )
                    })
                    .child(if let Some(input_entity) = active_input {
                        input_entity.into_any_element()
                    } else {
                        div()
                            .w_full()
                            .overflow_hidden()
                            .text_size(px(layout::INPUT_FONT_SIZE))
                            .line_height(px(layout::INPUT_LINE_HEIGHT))
                            .text_color(rgb(palette.page_secondary_text_rgb))
                            .child(copy.placeholder)
                            .into_any_element()
                    }),
            )
            // Centered Paste UiButton (`SettingsPage.qml:1339-1350`)
            .child({
                let rect = dlg.paste_button;
                let w = (rect.width * frame.paste.scale).max(0.0);
                let h = (rect.height * frame.paste.scale).max(0.0);
                let dx = (rect.width - w) * 0.5;
                let dy = (rect.height - h) * 0.5;
                div()
                    .id(SharedString::from(format!("accountCookiePasteButton-{}", generation.0)))
                    .role(Role::Button)
                    .when(!paste_enabled, |b| {
                        b.opacity(layout::UI_BUTTON_DISABLED_OPACITY).cursor_default()
                    })
                    .when(is_open && !paste_enabled, |b| {
                        b.tooltip(build_tooltip(copy.paste_unavailable))
                    })
                    .when(paste_enabled, |b| {
                        b.track_focus(&self.paste_focus)
                            .tab_index(0)
                            .cursor_pointer()
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider {
                                    this.motion.set_paste_pointer(*hovered, false);
                                    cx.notify();
                                }
                            }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider {
                                        this.motion.set_paste_pointer(true, true);
                                        cx.notify();
                                    }
                                }),
                            )
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider {
                                        this.motion.set_paste_pointer(true, false);
                                        cx.notify();
                                    }
                                }),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider {
                                    this.handle_paste_button(window, cx);
                                }
                            }))
                    })
                    .absolute()
                    .left(px(rect.x + dx))
                    .top(px(rect.y + dy))
                    .w(px(w))
                    .h(px(h))
                    .px(px(layout::UI_BUTTON_PAD_X + 2.0))
                    .rounded_full()
                    .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
                    .shadow(vec![meliora_ui_core::glass::pill_shadow(snap.theme.is_dark())])
                    .bg(meliora_ui_core::glass::pill_tint(snap.theme.is_dark(), false))
                    .border(px(if paste_focused { 2.0 } else { 1.0 }))
                    .border_color(if paste_focused {
                        rgba((palette.accent_rgb << 8) | 0xFF)
                    } else {
                        meliora_ui_core::glass::rim_border(snap.theme.is_dark())
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .whitespace_nowrap()
                            .text_size(px(layout::UI_BUTTON_FONT_SIZE))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(palette.button_text_rgb))
                            .child(copy.paste),
                    )
            })
            // Optional inline notice pill (`SettingsPage.qml:1268-1281` tokens)
            .when_some(notice_text.zip(dlg.notice_rect), |d, (text, rect)| {
                d.child(
                    div()
                        .id("lf-account-cookie-notice")
                        .absolute()
                        .left(px(rect.x))
                        .top(px(rect.y))
                        .w(px(rect.width))
                        .h(px(rect.height))
                        .px(px(layout::NOTICE_PILL_PAD_X))
                        .rounded(px(layout::NOTICE_PILL_RADIUS))
                        .bg(rgba(palette.notice_bg_rgba))
                        .border_1()
                        .border_color(rgb(palette.notice_border_rgb))
                        .flex()
                        .items_center()
                        .justify_center()
                        .overflow_hidden()
                        .child(
                            div()
                                .text_center()
                                .text_size(px(layout::NOTICE_PILL_FONT_SIZE))
                                .text_color(rgb(palette.page_primary_text_rgb))
                                .child(text),
                        ),
                )
            })
            // Secondary button: Cancel (`AlertDialog.qml:158-162`)
            .when_some(dlg.cancel_button, |d, rect| {
                let w = (rect.width * frame.cancel.scale).max(0.0);
                let h = (rect.height * frame.cancel.scale).max(0.0);
                let dx = (rect.width - w) * 0.5;
                let dy = (rect.height - h) * 0.5;
                d.child(
                    div()
                        .id(SharedString::from(format!("lf-account-cookie-cancel-btn-{}", generation.0)))
                        .role(Role::Button)
                        .when(cancel_enabled, |b| {
                            b.track_focus(&self.cancel_focus)
                                .tab_index(0)
                                .cursor_pointer()
                                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                    if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider {
                                        this.motion.set_cancel_pointer(*hovered, false);
                                        cx.notify();
                                    }
                                }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider {
                                            this.motion.set_cancel_pointer(true, true);
                                            cx.notify();
                                        }
                                    }),
                                )
                                .on_mouse_up(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider {
                                            this.motion.set_cancel_pointer(true, false);
                                            cx.notify();
                                        }
                                    }),
                                )
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider {
                                        this.handle_dismiss(window, cx);
                                    }
                                }))
                        })
                        .absolute()
                        .left(px(rect.x + dx))
                        .top(px(rect.y + dy))
                        .w(px(w))
                        .h(px(h))
                        .px(px(layout::UI_BUTTON_PAD_X + 2.0))
                        .rounded_full()
                        .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
                        .shadow(vec![meliora_ui_core::glass::pill_shadow(snap.theme.is_dark())])
                        .bg(meliora_ui_core::glass::pill_tint(snap.theme.is_dark(), false))
                        .border(px(if cancel_focused { 2.0 } else { 1.0 }))
                        .border_color(if cancel_focused {
                            rgba((palette.accent_rgb << 8) | 0xFF)
                        } else {
                            meliora_ui_core::glass::rim_border(snap.theme.is_dark())
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .whitespace_nowrap()
                                .text_size(px(layout::UI_BUTTON_FONT_SIZE))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(palette.button_text_rgb))
                                .child(copy.cancel),
                        ),
                )
            })
            // Primary button: Save (`AlertDialog.qml:163-169`, emphasized DemiBold)
            .child({
                let rect = dlg.save_button;
                let w = (rect.width * frame.save.scale).max(0.0);
                let h = (rect.height * frame.save.scale).max(0.0);
                let dx = (rect.width - w) * 0.5;
                let dy = (rect.height - h) * 0.5;
                div()
                    .id(SharedString::from(format!("lf-account-cookie-save-btn-{}", generation.0)))
                    .role(Role::Button)
                    .when(!save_enabled, |b| {
                        b.opacity(layout::UI_BUTTON_DISABLED_OPACITY).cursor_default()
                    })
                    .when(is_open && !save_enabled, |b| {
                        b.tooltip(build_tooltip(copy.save_unavailable))
                    })
                    .when(save_enabled, |b| {
                        b.track_focus(&self.save_focus)
                            .tab_index(0)
                            .cursor_pointer()
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider {
                                    this.motion.set_save_pointer(*hovered, false);
                                    cx.notify();
                                }
                            }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider {
                                        this.motion.set_save_pointer(true, true);
                                        cx.notify();
                                    }
                                }),
                            )
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider {
                                        this.motion.set_save_pointer(true, false);
                                        cx.notify();
                                    }
                                }),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider {
                                    this.handle_save(window, cx);
                                }
                            }))
                    })
                    .absolute()
                    .left(px(rect.x + dx))
                    .top(px(rect.y + dy))
                    .w(px(w))
                    .h(px(h))
                    .px(px(layout::UI_BUTTON_PAD_X + 4.0))
                    .rounded_full()
                    .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
                    .shadow(vec![meliora_ui_core::glass::pill_shadow(snap.theme.is_dark())])
                    .bg(cx.global::<crate::ui::theme::Theme>().button_primary.opacity(if snap.theme.is_dark() { 0.82 } else { 0.90 }))
                    .border(px(if save_focused { 2.0 } else { 1.0 }))
                    .border_color(if save_focused {
                        rgba((palette.accent_rgb << 8) | 0xFF)
                    } else {
                        rgba(0xffffff_48)
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .whitespace_nowrap()
                            .text_size(px(layout::UI_BUTTON_FONT_SIZE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.global::<crate::ui::theme::Theme>().button_primary_text)
                            .child(copy.save),
                    )
            })
    }
}

impl Render for ListenFreeAccountCookieDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now_ms = self.now_ms();
        let snap = self.model.snapshot();
        let reduced = reduced_motion_enabled(cx) || snap.reduced_motion;
        let is_open = self.model.is_open();
        let dark_mode = snap.theme.is_dark();
        let motion_style = snap.motion_style;
        let overlay_radius = snap.overlay_corner_radius;
        let locale = snap.locale;
        let cancelable = snap.cancelable;
        let provider = snap.provider;
        let generation = snap.generation;

        let frame = self.motion.advance(
            is_open,
            dark_mode,
            is_open && self.model.can_paste(),
            is_open && self.model.can_cancel(),
            is_open && self.model.can_save(),
            now_ms,
            motion_style,
            reduced,
        );

        if frame.animating {
            window.request_animation_frame();
        }

        if !self.stale_focus_handles.is_empty() {
            let stale = std::mem::take(&mut self.stale_focus_handles);
            window.defer(cx, move |window, _| {
                if stale.iter().any(|h| h.is_focused(window)) {
                    window.blur();
                }
            });
        }

        if is_open {
            if let Some(modal_active) = cx.try_global::<ModalActive>() {
                modal_active.mark(window.window_handle().window_id());
            }
            if self.model.take_pending_focus_input() {
                let session_id = self.model.input_session_id();
                let target = if self.model.can_edit() {
                    Some(self.input_focus.clone())
                } else if self.model.can_cancel() {
                    Some(self.cancel_focus.clone())
                } else {
                    Some(self.dialog_focus.clone())
                };
                if let Some(focus) = target {
                    let weak = cx.entity().downgrade();
                    window.defer(cx, move |window, cx| {
                        let still_same_open = weak
                            .update(cx, |this, _| {
                                this.model.is_open()
                                    && this.model.generation() == generation
                                    && this.model.provider() == provider
                                    && this.model.input_session_id() == session_id
                            })
                            .unwrap_or(false);
                        if still_same_open {
                            focus.focus(window, cx);
                        }
                    });
                }
            }
        } else if self.model.take_pending_return_focus() {
            let ret = self.return_focus.clone();
            let weak = cx.entity().downgrade();
            window.defer(cx, move |window, cx| {
                let still_closed = weak
                    .update(cx, |this, _| {
                        !this.model.is_open() && this.model.generation() == generation
                    })
                    .unwrap_or(false);
                if !still_closed {
                    return;
                }
                if let Some(ret) = ret {
                    ret.focus(window, cx);
                } else {
                    let _ = weak.update(cx, |this, _| {
                        this.blur_if_focused(window);
                    });
                }
            });
        }

        if !frame.visible {
            return div().into_any_element();
        }

        let vw = f32::from(window.viewport_size().width);
        let vh = f32::from(window.viewport_size().height);
        let palette = AccountCookiePalette::for_theme(dark_mode);
        let copy = locale.copy();
        let message_text = provider
            .map(|p| copy.message_for(p))
            .unwrap_or_default();
        let has_notice = self.model.active_notice().is_some();

        let dlg = compute_dialog_layout(
            vw,
            vh,
            &message_text,
            copy.paste,
            copy.cancel,
            copy.save,
            cancelable,
            has_notice,
        );
        let scaled_w = (dlg.card.width * frame.scale).max(0.0);
        let scaled_h = (dlg.card.height * frame.scale).max(0.0);

        let inner = self.build_card_inner(dlg, palette, &frame, message_text, window, cx);

        let card = div()
            .id(SharedString::from(format!("lf-account-cookie-card-{}", generation.0)))
            .role(Role::Dialog)
            .occlude()
            .flex_shrink_0()
            .w(px(scaled_w))
            .h(px(scaled_h))
            .rounded(px(24.0))
            .overflow_hidden()
            .backdrop_filter(meliora_ui_core::glass::Material::Sheet.filters())
            .bg(meliora_ui_core::glass::Material::Sheet.tint(palette.card_opaque_rgba()))
            .border_1()
            .border_color(meliora_ui_core::glass::rim_border(dark_mode))
            .shadow_lg()
            .flex()
            .items_center()
            .justify_center()
            .when(is_open, |d| {
                d.track_focus(&self.dialog_focus)
                    .key_context("ListenFreeAccountCookieDialog")
                    .on_action(cx.listener(move |this, _: &CloseModal, window, cx| {
                        if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider { this.handle_dismiss(window, cx); }
                        cx.stop_propagation();
                    }))
                    .on_action(cx.listener(move |this, _: &CloseWindow, window, cx| {
                        if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider { this.handle_dismiss(window, cx); }
                        cx.stop_propagation();
                    }))
                    .on_action(cx.listener(|_, _: &PlayPause, _, cx| {
                        cx.stop_propagation();
                    }))
                    .on_action(cx.listener(move |this, _: &Activate, window, cx| {
                        if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider { this.activate_focused(window, cx); }
                        cx.stop_propagation();
                    }))
                    .on_key_down(cx.listener(move |this, event, window, cx| {
                        if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider {
                            this.handle_key_down(event, window, cx);
                        }
                    }))
            })
            .on_any_mouse_down(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.motion.release_all_presses();
                    cx.notify();
                }),
            )
            .on_scroll_wheel(|_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .id("lf-account-cookie-card-body")
                    .w(px(dlg.card.width))
                    .h(px(dlg.card.height))
                    .flex_shrink_0()
                    .when(dlg.requires_card_scroll, |d| d.overflow_y_scroll())
                    .child(inner),
            );

        anchored()
            .position(point(px(0.0), px(0.0)))
            .child(deferred(
                div()
                    .id(self.id.clone())
                    .occlude()
                    .w(px(vw))
                    .h(px(vh))
                    .rounded(px(overlay_radius))
                    .bg(rgba(palette.scrim_rgba))
                    .opacity(frame.opacity)
                    .flex()
                    .items_center()
                    .justify_center()
                    // `AlertDialog.qml:46`: tapping backdrop rejects when cancelable.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            if this.model.is_open() && this.model.generation() == generation && this.model.provider() == provider && this.model.can_cancel() {
                                this.handle_dismiss(window, cx);
                            }
                        }),
                    )
                    .on_any_mouse_down(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.motion.release_all_presses();
                            cx.notify();
                        }),
                    )
                    .on_scroll_wheel(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(card),
            ))
            .into_any_element()
    }
}

fn is_enter_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return")
}

fn is_space_key(key: &str) -> bool {
    key == " " || key.eq_ignore_ascii_case("space")
}
