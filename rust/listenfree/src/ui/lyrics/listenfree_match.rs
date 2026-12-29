//! Controlled GPUI modal popup for ListenFree's original `LyricsMatchPopup.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/components/LyricsMatchPopup.qml`: lines 1-227
//! - `music_player_desktop/components/UiButton.qml`: lines 1-55
//! - `music_player_desktop/components/RoundIconButton.qml`: lines 1-146
//! - `music_player_desktop/components/AppTheme.qml`: lines 36-114
//! - `music_player_desktop/components/IconGlyph.qml`: lines 1-20
//! - `music_player_desktop/AppShell.qml`: lines 87-94, 756, 1602, 2086
//! - `src/qmlbridge/lyric_matching.cpp`: lines 146-201
//!
//! Integration contract for Dot:
//! - Declare `pub(crate) mod listenfree_match;` inside `rust/listenfree/src/ui/lyrics.rs`
//!   (not edited here per Issue #120 file whitelist).
//! - Mount [`ListenFreeLyricsMatchDialog`] above the main shell surface when
//!   opening lyrics matching from `MusicEditorDialog` (`into_editor = true`) or
//!   Now Playing (`into_editor = false`).
//! - Keep [`LyricMatchCapabilities::all_disabled`] (the default) until real
//!   lyric source search/preview/save authorization is wired.
//! - Register [`ListenFreeLyricsMatchDialog::set_on_event`] to handle typed
//!   events (`Search`, `Stop`, `Preview`, `Accept`, `OpenCommunityOriginal`,
//!   `Dismiss`). Raw unparsed lyrics text is never persisted inside this UI;
//!   Dot's backend verifies `(generation, preview_generation, key)` before
//!   saving or opening any community source URL.
//! - **Safety refinement vs QML**: preview lines are displayed ONLY when
//!   `preview.candidate_key == selected_key` and `preview.generation` satisfies
//!   the active session floor, preventing candidate A's lyrics from appearing
//!   under candidate B's title during fast switching or out-of-order replies.
//! - **No visible scrollbars**: both candidate and preview lists intentionally
//!   omit scrollbars to match `StableScrollBar { policy: AlwaysOff; visible: false; width: 0 }`.
//! - **Surface material**: uses a GPU backdrop filter and palette tint; dimensions remain QML-derived.
//! - **Zero idle redraws**: `window.request_animation_frame()` is called only
//!   while open/close opacity/scale transitions are actively animating.
//! - **Offline verification status**: `layout.rs`, `model.rs`, and `tests.rs`
//!   are verified offline via `rustc --edition=2024 --test -D warnings`. Full
//!   GPUI crate compilation, Windows x64 MSVC build, and 165Hz/GPU metrics
//!   require crates.io / locked dependencies and target hardware.

pub mod layout;
pub mod model;
#[cfg(test)]
mod tests;

use std::{rc::Rc, sync::Arc, time::Instant};

use gpui::{
    AnyElement, App, AppContext, ColorExt, Context, ElementId, Entity, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, ListAlignment, ListState, MouseButton,
    ParentElement, Render, Role, ScrollDelta, ScrollHandle, ScrollStrategy, ScrollWheelEvent,
    SharedString, StatefulInteractiveElement, Styled, Subscription, UniformListScrollHandle, Window,
    anchored, deferred, div, list, point, prelude::FluentBuilder, px, rgb, rgba, uniform_list,
};

use crate::ui::{
    components::{
        icons::{SEARCH, icon},
        input::{EnrichedInputAction, TextInput},
        modal::{CloseModal, ModalActive},
        tooltip::build_tooltip,
    },
    global_actions::{CloseWindow, PlayPause},
    util::reduced_motion_enabled,
};

use self::{
    layout::{
        LyricMatchLayout, LyricMatchMotionFrame, LyricMatchMotionState, LyricMatchPalette,
        compute_layout, estimate_ui_button_width, horizontal_wheel_scroll,
    },
    model::{
        LyricCandidate, LyricMatchEvent, LyricMatchEventTicket, LyricMatchGeneration,
        LyricMatchModel, LyricMatchSnapshot, LyricPreviewGeneration, LyricPreviewLine,
        LyricSourceStatus, QueryInputBinding, SourceFilter,
    },
};

pub use self::model::{
    LyricMatchCapabilities, LyricMatchLocale, LyricMatchMotionStyle, LyricMatchPreview,
    LyricMatchSeed, LyricMatchTheme,
};

/// Owner byte-exact close icon already bundled under `rust/listenfree/assets/icons/`.
const LISTENFREE_CLOSE_ICON: &str = "!bundled:icons/listenfree-close.svg";

/// Context-specific activation action so Space/Enter inside focused buttons
/// or rows do not leak to global `PlayPause`.
gpui::actions!(listenfree_lyrics_match, [Activate]);

/// Host callback invoked via `window.defer` so Dot may safely call
/// [`ListenFreeLyricsMatchDialog::sync_snapshot`] without re-entrant borrow panics.
pub type LyricMatchEventHandler = Rc<dyn Fn(LyricMatchEvent, &mut Window, &mut App) + 'static>;

/// Per-session input entity, focus handle, and subscription bound immutably to
/// a single `(generation, session_id)`. Retired immediately when closed or switched.
struct QueryInputSession {
    binding: QueryInputBinding,
    entity: Entity<TextInput>,
    focus: FocusHandle,
    subscription: Subscription,
}

/// Converts an existing [`super::lrc::LrcLine`] into a [`LyricPreviewLine`]
/// without fabricating word-by-word timing data.
#[allow(dead_code)]
pub(crate) fn preview_line_from_lrc(line: &super::lrc::LrcLine) -> LyricPreviewLine {
    LyricPreviewLine {
        time_ms: Some(line.time_ms),
        text: line.text.to_string(),
        translation: line.translation.as_deref().map(str::to_string),
        romanization: line.romanization.as_deref().map(str::to_string),
    }
}

/// Converts a slice of [`super::lrc::LrcLine`] values preserving exact timestamps,
/// translations, and romanizations without inventing word timing.
#[allow(dead_code)]
pub(crate) fn preview_lines_from_lrc(lines: &[super::lrc::LrcLine]) -> Vec<LyricPreviewLine> {
    lines.iter().map(preview_line_from_lrc).collect()
}

/// Controlled GPUI view implementing `LyricsMatchPopup.qml`.
pub struct ListenFreeLyricsMatchDialog {
    id: ElementId,
    model: LyricMatchModel,
    motion: LyricMatchMotionState,
    dialog_focus: FocusHandle,
    stale_focus_handles: Vec<FocusHandle>,
    search_focus: FocusHandle,
    stop_focus: FocusHandle,
    close_focus: FocusHandle,
    community_focus: FocusHandle,
    cancel_focus: FocusHandle,
    apply_focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    query_input: Option<QueryInputSession>,
    suppress_query_sync: bool,
    last_placeholder: SharedString,
    source_tabs_scroll: ScrollHandle,
    candidates_scroll: UniformListScrollHandle,
    preview_list_state: ListState,
    last_preview_len: usize,
    origin_instant: Instant,
    hovered_button: Option<&'static str>,
    pressed_button: Option<&'static str>,
    on_event: Option<LyricMatchEventHandler>,
}

impl ListenFreeLyricsMatchDialog {
    pub fn new(snapshot: Arc<LyricMatchSnapshot>, cx: &mut Context<Self>) -> Self {
        let initial = (*snapshot).clone();
        let model = LyricMatchModel::new(initial);
        let motion = LyricMatchMotionState::new(model.is_open());
        let initial_placeholder =
            SharedString::from(model.snapshot().locale.copy().query_placeholder);

        let preview_len = model.preview_lines().len();
        let mut preview_list_state = ListState::new(
            preview_len,
            ListAlignment::Top,
            px(layout::PREVIEW_LIST_OVERDRAW),
        );
        if preview_len > 0 {
            preview_list_state
                .reset_with_uniform_height(preview_len, px(layout::PREVIEW_LINE_HEIGHT_HINT));
        }

        let mut this = Self {
            id: ElementId::Name(SharedString::from("lyricsMatchPopup")),
            model,
            motion,
            dialog_focus: cx.focus_handle(),
            stale_focus_handles: Vec::new(),
            search_focus: cx.focus_handle(),
            stop_focus: cx.focus_handle(),
            close_focus: cx.focus_handle(),
            community_focus: cx.focus_handle(),
            cancel_focus: cx.focus_handle(),
            apply_focus: cx.focus_handle(),
            return_focus: None,
            query_input: None,
            suppress_query_sync: false,
            last_placeholder: initial_placeholder,
            source_tabs_scroll: ScrollHandle::new(),
            candidates_scroll: UniformListScrollHandle::new(),
            preview_list_state,
            last_preview_len: preview_len,
            origin_instant: Instant::now(),
            hovered_button: None,
            pressed_button: None,
            on_event: None,
        };
        if this.model.is_open() {
            this.query_input = this.spawn_query_input(cx);
        }
        this
    }

    fn matches_query_binding(&self, binding: QueryInputBinding) -> bool {
        binding.is_valid_for(&self.model)
            && self
                .query_input
                .as_ref()
                .is_some_and(|session| session.binding == binding)
    }

    fn spawn_query_input(&mut self, cx: &mut Context<Self>) -> Option<QueryInputSession> {
        let binding = self.model.query_input_binding()?;
        let query_input_focus = cx.focus_handle();
        let initial_placeholder =
            SharedString::from(self.model.snapshot().locale.copy().query_placeholder);
        let initial_query = SharedString::from(self.model.query_draft().to_string());
        let pal = LyricMatchPalette::for_theme(self.model.snapshot().theme.is_dark());
        let muted = palette::IntoColor::into_color(rgb(pal.text_muted_rgb));

        let weak = cx.entity().downgrade();
        let handler = Box::new(
            move |action: EnrichedInputAction, window: &mut Window, cx: &mut App| {
                if !matches!(action, EnrichedInputAction::Accept) {
                    return;
                }
                let weak = weak.clone();
                window.defer(cx, move |window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        if !this.matches_query_binding(binding) {
                            return;
                        }
                        this.handle_search_for_binding(binding, window, cx);
                    });
                });
            },
        );

        let entity = TextInput::new(
            cx,
            query_input_focus.clone(),
            (!initial_query.is_empty()).then_some(initial_query),
            Some(initial_placeholder.clone()),
            Some(handler),
        );
        entity.update(cx, |input, cx| {
            input.set_placeholder_contrast(muted, muted, cx);
        });
        let subscription = cx.subscribe(
            &entity,
            move |this: &mut Self, _input_entity, value: &SharedString, cx| {
                if this.suppress_query_sync || !this.matches_query_binding(binding) {
                    return;
                }
                let Some(cleaned) = this
                    .model
                    .set_query_draft_for_binding(binding, value.as_ref())
                else {
                    return;
                };
                if cleaned != value.as_ref() {
                    if let Some(active_entity) = this.query_input.as_ref().map(|s| s.entity.clone())
                    {
                        this.suppress_query_sync = true;
                        active_entity.update(cx, |input, cx| {
                            input.set_value(cx, SharedString::from(cleaned));
                        });
                        this.suppress_query_sync = false;
                    }
                }
                cx.notify();
            },
        );

        self.last_placeholder = initial_placeholder;
        Some(QueryInputSession {
            binding,
            entity,
            focus: query_input_focus,
            subscription,
        })
    }

    /// Drops the old input subscription immediately and rotates both input and
    /// dialog focus handles so stale entities or deferred focus calls from a
    /// previous session can never touch or steal focus from a newer session.
    fn retire_session_handles(&mut self, queue_blur: bool, cx: &mut Context<Self>) {
        if let Some(QueryInputSession {
            focus,
            subscription,
            ..
        }) = self.query_input.take()
        {
            drop(subscription);
            if queue_blur {
                self.stale_focus_handles.push(focus);
            }
        }
        let old_dialog_focus = std::mem::replace(&mut self.dialog_focus, cx.focus_handle());
        if queue_blur {
            self.stale_focus_handles.push(old_dialog_focus);
        }
    }

    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn set_return_focus(&mut self, handle: Option<FocusHandle>) {
        self.return_focus = handle;
    }

    pub fn set_on_event(&mut self, handler: LyricMatchEventHandler) {
        self.on_event = Some(handler);
    }

    pub(crate) fn next_host_preview_generation(&self) -> LyricPreviewGeneration {
        self.model.next_host_preview_generation()
    }

    pub fn is_open(&self) -> bool {
        self.model.is_open()
    }

    pub fn is_visible(&self) -> bool {
        self.model.is_open() || self.motion.is_visible()
    }

    pub fn snapshot(&self) -> &LyricMatchSnapshot {
        self.model.snapshot()
    }

    /// Synchronizes an authoritative host snapshot. Closed-generation replays,
    /// same-generation track/target switches, stale generations, and stale
    /// previews are rejected inside [`LyricMatchModel::sync_snapshot`].
    pub fn sync_snapshot(&mut self, snapshot: Arc<LyricMatchSnapshot>, cx: &mut Context<Self>) {
        let was_open = self.model.is_open();
        let prev_dark = self.model.snapshot().theme.is_dark();
        let fx = self.model.sync_snapshot((*snapshot).clone());
        if !fx.accepted {
            return;
        }
        if fx.opened || fx.closed || fx.generation_changed {
            self.hovered_button = None;
            self.pressed_button = None;
            self.motion.release_close_press();
            self.source_tabs_scroll.set_offset(point(px(0.0), px(0.0)));
            self.retire_session_handles(was_open, cx);
            if self.model.is_open() {
                self.query_input = self.spawn_query_input(cx);
            }
        } else if self.model.is_open() {
            let expected_binding = self.model.query_input_binding();
            let needs_respawn = self
                .query_input
                .as_ref()
                .map(|s| Some(s.binding) != expected_binding)
                .unwrap_or(true);
            if needs_respawn {
                self.retire_session_handles(was_open, cx);
                self.query_input = self.spawn_query_input(cx);
            } else {
                let next_dark = self.model.snapshot().theme.is_dark();
                if next_dark != prev_dark {
                    let pal = LyricMatchPalette::for_theme(next_dark);
                    let muted = palette::IntoColor::into_color(rgb(pal.text_muted_rgb));
                    if let Some(session) = self.query_input.as_ref() {
                        session.entity.update(cx, |input, cx| {
                            input.set_placeholder_contrast(muted, muted, cx);
                        });
                    }
                }
                let next_placeholder =
                    SharedString::from(self.model.snapshot().locale.copy().query_placeholder);
                if next_placeholder != self.last_placeholder {
                    self.last_placeholder = next_placeholder.clone();
                    if let Some(session) = self.query_input.as_ref() {
                        session.entity.update(cx, |input, cx| {
                            input.set_placeholder(cx, next_placeholder);
                        });
                    }
                }
                if let Some(q) = fx.query_sync {
                    if let Some(entity) = self.query_input.as_ref().map(|s| s.entity.clone()) {
                        self.suppress_query_sync = true;
                        entity.update(cx, |input, cx| {
                            input.set_value(cx, SharedString::from(q));
                        });
                        self.suppress_query_sync = false;
                    }
                }
            }
        }
        if fx.reset_candidate_scroll {
            self.candidates_scroll
                .scroll_to_item(0, ScrollStrategy::Nearest);
        }
        let active_len = self.model.preview_lines().len();
        if fx.reset_preview_scroll || active_len != self.last_preview_len {
            self.reset_preview_list(active_len);
        }
        cx.notify();
    }

    fn reset_preview_list(&mut self, line_count: usize) {
        self.last_preview_len = line_count;
        self.preview_list_state
            .reset_with_uniform_height(line_count, px(layout::PREVIEW_LINE_HEIGHT_HINT));
    }

    fn now_ms(&self) -> u64 {
        self.origin_instant.elapsed().as_millis() as u64
    }

    /// Defers delivery to the host handler and re-validates open state, session,
    /// generation, capabilities, active preview key/generation, and one-shot
    /// pending tickets right before invoking the live handler.
    fn emit_authorized(
        &mut self,
        ticket: LyricMatchEventTicket,
        event: LyricMatchEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.on_event.is_none() {
            self.model.revoke_pending_ticket(ticket);
            return;
        }
        let weak = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            let live_handler = weak
                .update(cx, |this, _| {
                    let Some(handler) = this.on_event.clone() else {
                        this.model.revoke_pending_ticket(ticket);
                        return None;
                    };
                    if this.model.authorize_deferred_event(&event, ticket) {
                        Some((handler, event))
                    } else {
                        None
                    }
                })
                .ok()
                .flatten();
            if let Some((handler, ev)) = live_handler {
                handler(ev, window, cx);
            }
        });
    }

    fn handle_search_for_binding(
        &mut self,
        binding: QueryInputBinding,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((ticket, ev)) = self.model.submit_search_for_binding(binding) {
            self.candidates_scroll
                .scroll_to_item(0, ScrollStrategy::Nearest);
            self.reset_preview_list(0);
            self.emit_authorized(ticket, ev, window, cx);
            cx.notify();
        }
    }

    fn handle_stop(
        &mut self,
        binding: QueryInputBinding,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !binding.is_valid_for(&self.model) {
            return;
        }
        if let Some((ticket, ev)) = self.model.request_stop_ticketed(binding.generation) {
            self.emit_authorized(ticket, ev, window, cx);
            cx.notify();
        }
    }

    fn handle_select_candidate(
        &mut self,
        key: &str,
        binding: QueryInputBinding,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !binding.is_valid_for(&self.model) {
            return;
        }
        if let Some((ticket, ev)) = self
            .model
            .select_candidate_ticketed(key, binding.generation)
        {
            let active_len = self.model.preview_lines().len();
            if active_len != self.last_preview_len {
                self.reset_preview_list(active_len);
            }
            self.emit_authorized(ticket, ev, window, cx);
            cx.notify();
        }
    }

    fn handle_apply(
        &mut self,
        binding: QueryInputBinding,
        expected_preview_gen: LyricPreviewGeneration,
        expected_key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !binding.is_valid_for(&self.model) {
            return;
        }
        if let Some((ticket, ev)) = self.model.request_apply_ticketed(
            binding.generation,
            expected_preview_gen,
            expected_key,
        ) {
            self.emit_authorized(ticket, ev, window, cx);
            cx.notify();
        }
    }

    fn handle_open_community(
        &mut self,
        binding: QueryInputBinding,
        expected_key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !binding.is_valid_for(&self.model) {
            return;
        }
        if let Some((ticket, ev)) = self
            .model
            .request_open_community_original_ticketed(binding.generation, expected_key)
        {
            self.emit_authorized(ticket, ev, window, cx);
            cx.notify();
        }
    }

    fn handle_dismiss(
        &mut self,
        binding: QueryInputBinding,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !binding.is_valid_for(&self.model) {
            return;
        }
        if let Some((ticket, ev)) = self.model.request_dismiss_ticketed(binding.generation) {
            self.emit_authorized(ticket, ev, window, cx);
            cx.notify();
        }
    }

    fn handle_key_down(
        &mut self,
        binding: QueryInputBinding,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !binding.is_valid_for(&self.model) {
            return;
        }
        let key = ev.keystroke.key.as_str();
        if key.eq_ignore_ascii_case("escape") {
            cx.stop_propagation();
            self.handle_dismiss(binding, window, cx);
            return;
        }
        if self
            .query_input
            .as_ref()
            .is_some_and(|session| session.focus.is_focused(window))
        {
            return;
        }
        if key.eq_ignore_ascii_case("down") || key.eq_ignore_ascii_case("up") {
            let down = key.eq_ignore_ascii_case("down");
            if let Some((idx, ticket, preview_ev)) = self
                .model
                .step_candidate_selection_ticketed(down, binding.generation)
            {
                cx.stop_propagation();
                self.candidates_scroll
                    .scroll_to_item(idx, ScrollStrategy::Nearest);
                let active_len = self.model.preview_lines().len();
                if active_len != self.last_preview_len {
                    self.reset_preview_list(active_len);
                }
                self.emit_authorized(ticket, preview_ev, window, cx);
                cx.notify();
            }
            return;
        }
        if key.eq_ignore_ascii_case("right") || key.eq_ignore_ascii_case("left") {
            if self
                .model
                .step_source_filter(key.eq_ignore_ascii_case("right"))
            {
                cx.stop_propagation();
                self.candidates_scroll
                    .scroll_to_item(0, ScrollStrategy::Nearest);
                cx.notify();
            }
            return;
        }
        if is_enter_key(key) || is_space_key(key) {
            self.activate_focused(binding, window, cx);
        }
    }

    fn activate_focused(
        &mut self,
        binding: QueryInputBinding,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !binding.is_valid_for(&self.model) {
            return;
        }
        if self.close_focus.is_focused(window) || self.cancel_focus.is_focused(window) {
            self.handle_dismiss(binding, window, cx);
        } else if self.search_focus.is_focused(window) {
            self.handle_search_for_binding(binding, window, cx);
        } else if self.stop_focus.is_focused(window) {
            self.handle_stop(binding, window, cx);
        } else if self.community_focus.is_focused(window) {
            if let Some(key) = self.model.selected_key().map(str::to_string) {
                self.handle_open_community(binding, &key, window, cx);
            }
        } else if self.apply_focus.is_focused(window) {
            if let Some(preview) = self.model.active_preview() {
                let pgen = preview.generation;
                if let Some(key) = preview.candidate_key.clone() {
                    self.handle_apply(binding, pgen, &key, window, cx);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_ui_button(
        &self,
        btn_key: &'static str,
        id: SharedString,
        label: &'static str,
        rect: layout::Rect,
        emphasized: bool,
        enabled: bool,
        disabled_tooltip: Option<&'static str>,
        focus: Option<&FocusHandle>,
        palette: LyricMatchPalette,
        interactive: bool,
        binding: Option<QueryInputBinding>,
        on_press: Option<Box<dyn Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hovered = interactive && enabled && self.hovered_button == Some(btn_key);
        let pressed = interactive && enabled && self.pressed_button == Some(btn_key);
        let scale = if pressed {
            layout::UI_BUTTON_PRESS_SCALE
        } else {
            1.0
        };
        let w = rect.width * scale;
        let h = rect.height * scale;
        let dx = (rect.width - w) * 0.5;
        let dy = (rect.height - h) * 0.5;

        let dark = self.model.snapshot().theme.is_dark();
        let accent = cx.global::<crate::ui::theme::Theme>().button_primary;
        let accent_text = cx.global::<crate::ui::theme::Theme>().button_primary_text;
        let bg_fill = if emphasized {
            if pressed {
                accent.opacity(0.96)
            } else if hovered {
                accent.opacity(0.90)
            } else {
                accent.opacity(if dark { 0.80 } else { 0.88 })
            }
        } else if pressed {
            meliora_ui_core::glass::pill_tint(dark, true)
        } else if hovered {
            meliora_ui_core::glass::pill_hover_tint(dark, false)
        } else {
            meliora_ui_core::glass::pill_tint(dark, false)
        };
        let mut btn = div()
            .id(id)
            .role(Role::Button)
            .absolute()
            .left(px(rect.x + dx))
            .top(px(rect.y + dy))
            .w(px(w))
            .h(px(h))
            .rounded_full()
            .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
            .shadow(vec![meliora_ui_core::glass::pill_shadow(dark)])
            .bg(bg_fill)
            .border_1()
            .border_color(if emphasized {
                rgba(0xffffff_48)
            } else {
                meliora_ui_core::glass::rim_border(dark)
            })
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(layout::UI_BUTTON_FONT_SIZE))
            .font_weight(if emphasized {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(if emphasized {
                accent_text
            } else {
                rgb(palette.text_primary_rgb).into()
            })
            .when(!enabled, |d| {
                d.opacity(layout::UI_BUTTON_DISABLED_OPACITY)
                    .cursor_default()
                    .when_some(disabled_tooltip, |d, tip| d.tooltip(build_tooltip(tip)))
            })
            .child(label);

        if interactive && enabled {
            if let Some(binding) = binding {
                if let Some(fh) = focus {
                    btn = btn.track_focus(fh).tab_index(0);
                }
                btn = btn
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, yes: &bool, _, cx| {
                        if !binding.is_valid_for(&this.model) {
                            return;
                        }
                        if *yes {
                            this.hovered_button = Some(btn_key);
                        } else if this.hovered_button == Some(btn_key) {
                            this.hovered_button = None;
                            if this.pressed_button == Some(btn_key) {
                                this.pressed_button = None;
                            }
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if binding.is_valid_for(&this.model) {
                                this.pressed_button = Some(btn_key);
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if binding.is_valid_for(&this.model)
                                && this.pressed_button == Some(btn_key)
                            {
                                this.pressed_button = None;
                                cx.notify();
                            }
                        }),
                    );
                if let Some(action) = on_press {
                    btn = btn.on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        if binding.is_valid_for(&this.model) {
                            action(this, window, cx);
                        }
                    }));
                }
            }
        }

        btn.into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_candidate_card(
        row: &LyricCandidate,
        selected: bool,
        can_preview: bool,
        palette: LyricMatchPalette,
        interactive: bool,
        generation: LyricMatchGeneration,
        binding: Option<QueryInputBinding>,
        has_bottom_gap: bool,
        weak: gpui::WeakEntity<Self>,
    ) -> AnyElement {
        let meta = row.meta_line();
        let submeta = row.submeta_line();
        let badges = row.badges();
        let key_owned = row.key.clone();
        let elem_id =
            SharedString::from(format!("lf-lyrics-match-cand-{}-{}", generation.0, row.key));

        let dark = palette.text_primary_rgb > 0x80_80_80;
        let card_bg = if selected {
            if dark {
                rgba(0xffffff_22)
            } else {
                rgba(0xffffff_cc)
            }
        } else if dark {
            rgba(0xffffff_0c)
        } else {
            rgba(0xffffff_66)
        };
        let card_border = if selected {
            rgba((palette.accent_rgb << 8) | 0xCC)
        } else if dark {
            rgba(0xffffff_1a)
        } else {
            rgba(0x1c2630_14)
        };
        let mut card = div()
            .id(elem_id)
            .role(Role::Button)
            .w_full()
            .h(px(layout::CANDIDATE_HEIGHT))
            .rounded(px(14.0))
            .bg(card_bg)
            .border_1()
            .border_color(card_border)
            .when(interactive && can_preview && !selected, |d| {
                d.hover(move |s| {
                    s.bg(if dark {
                        rgba(0xffffff_18)
                    } else {
                        rgba(0xffffff_96)
                    })
                })
            })
            .px(px(layout::CANDIDATE_PAD_X))
            .py(px(layout::CANDIDATE_PAD_Y))
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap(px(layout::CANDIDATE_INNER_SPACING))
            .when(interactive && can_preview, |d| d.cursor_pointer())
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(px(layout::CANDIDATE_TITLE_FONT_SIZE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.text_primary_rgb))
                            .child(row.title.clone()),
                    )
                    .child(
                        div()
                            .w(px(layout::CANDIDATE_SCORE_WIDTH))
                            .flex_shrink_0()
                            .text_right()
                            .text_size(px(layout::CANDIDATE_SCORE_FONT_SIZE))
                            .text_color(rgb(if selected {
                                palette.accent_rgb
                            } else {
                                palette.text_secondary_rgb
                            }))
                            .child(format!("{}%", row.score)),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(px(layout::CANDIDATE_META_FONT_SIZE))
                    .text_color(rgb(palette.text_secondary_rgb))
                    .child(meta),
            )
            .child(
                div()
                    .w_full()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(px(layout::CANDIDATE_SUBMETA_FONT_SIZE))
                    .text_color(rgb(palette.text_muted_rgb))
                    .child(submeta),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(layout::BADGE_SPACING))
                    .overflow_hidden()
                    .children(badges.into_iter().map(|b| {
                        div()
                            .flex_shrink_0()
                            .h(px(layout::BADGE_HEIGHT))
                            .px(px(layout::BADGE_PAD_X))
                            .rounded(px(layout::BADGE_RADIUS))
                            .bg(rgb(palette.badge_bg(b.is_word_timing)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(layout::BADGE_FONT_SIZE))
                            .text_color(rgb(palette.text_secondary_rgb))
                            .child(b.label)
                    })),
            );

        if interactive && can_preview {
            if let Some(binding) = binding {
                card = card.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    let _ = weak.update(cx, |this, cx| {
                        this.handle_select_candidate(&key_owned, binding, window, cx);
                    });
                });
            }
        }

        div()
            .w_full()
            .h(px(if has_bottom_gap {
                layout::CANDIDATE_STRIDE
            } else {
                layout::CANDIDATE_HEIGHT
            }))
            .when(has_bottom_gap, |d| d.pb(px(layout::CANDIDATES_SPACING)))
            .child(card)
            .into_any_element()
    }

    fn render_preview_line(
        idx: usize,
        line: &LyricPreviewLine,
        has_bottom_gap: bool,
        palette: LyricMatchPalette,
        generation: LyricMatchGeneration,
    ) -> AnyElement {
        div()
            .id(SharedString::from(format!(
                "lf-lyrics-match-preview-line-{}-{}",
                generation.0, idx
            )))
            .w_full()
            .when(has_bottom_gap, |d| d.pb(px(layout::PREVIEW_LIST_SPACING)))
            .flex()
            .flex_row()
            .items_start()
            .gap(px(layout::PREVIEW_LINE_GAP))
            .child(
                div()
                    .w(px(layout::PREVIEW_TIME_WIDTH))
                    .flex_shrink_0()
                    .pt(px(layout::PREVIEW_TIME_TOP_OFFSET))
                    .font_family(layout::PREVIEW_TIME_FONT_FAMILY_WINDOWS)
                    .text_size(px(layout::PREVIEW_TIME_FONT_SIZE))
                    .text_color(rgb(palette.text_muted_rgb))
                    .child(line.formatted_time()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(layout::PREVIEW_TEXT_SPACING))
                    .child(
                        div()
                            .w_full()
                            .text_size(px(layout::PREVIEW_TEXT_FONT_SIZE))
                            .line_height(px(layout::PREVIEW_TEXT_LINE_HEIGHT))
                            .text_color(rgb(palette.text_primary_rgb))
                            .child(line.display_text().to_string()),
                    )
                    .when_some(line.translation.clone(), |d, tr_text| {
                        d.child(
                            div()
                                .w_full()
                                .text_size(px(layout::PREVIEW_TRANSLATION_FONT_SIZE))
                                .line_height(px(layout::PREVIEW_TRANSLATION_LINE_HEIGHT))
                                .text_color(rgb(palette.text_secondary_rgb))
                                .child(tr_text),
                        )
                    })
                    .when_some(line.romanization.clone(), |d, rom_text| {
                        d.child(
                            div()
                                .w_full()
                                .text_size(px(layout::PREVIEW_ROMAN_FONT_SIZE))
                                .line_height(px(layout::PREVIEW_ROMAN_LINE_HEIGHT))
                                .text_color(rgb(palette.text_muted_rgb))
                                .child(rom_text),
                        )
                    }),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn build_source_tabs(
        &self,
        tabs: Vec<LyricSourceStatus>,
        active_filter_id: &str,
        layout_m: &LyricMatchLayout,
        palette: LyricMatchPalette,
        interactive: bool,
        generation: LyricMatchGeneration,
        binding: Option<QueryInputBinding>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(layout::SOURCE_TABS_SPACING));

        let dark = palette.text_primary_rgb > 0x80_80_80;
        let accent = cx.global::<crate::ui::theme::Theme>().button_primary;
        let accent_text = cx.global::<crate::ui::theme::Theme>().button_primary_text;
        for (idx, tab) in tabs.into_iter().enumerate() {
            let selected = tab.id == active_filter_id;
            let tab_id = tab.id.clone();
            let tooltip = tab.tooltip_text();
            let label = tab.tab_text();

            let mut pill = div()
                .id(SharedString::from(format!(
                    "lf-lyrics-match-tab-{}-{}-{}",
                    generation.0, idx, tab.id
                )))
                .role(Role::Button)
                .flex_shrink_0()
                .h(px(layout::SOURCE_TAB_HEIGHT))
                .px(px(layout::SOURCE_TAB_PAD_X + 2.0))
                .rounded_full()
                .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
                .shadow(vec![meliora_ui_core::glass::pill_shadow(dark)])
                .bg(if selected {
                    accent.opacity(if dark { 0.82 } else { 0.90 })
                } else {
                    meliora_ui_core::glass::pill_tint(dark, false)
                })
                .border_1()
                .border_color(if selected {
                    rgba(0xffffff_48)
                } else {
                    meliora_ui_core::glass::rim_border(dark)
                })
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(layout::SOURCE_TAB_FONT_SIZE))
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if selected {
                    accent_text
                } else {
                    rgb(palette.text_secondary_rgb).into()
                })
                .when(interactive && !selected, |d| {
                    d.hover(move |s| {
                        s.bg(meliora_ui_core::glass::pill_hover_tint(dark, false))
                            .text_color(rgb(palette.text_primary_rgb))
                    })
                })
                .when(interactive, |d| {
                    d.cursor_pointer()
                        .when_some(tooltip, |d, tip| d.tooltip(build_tooltip(tip)))
                        .when_some(binding, |d, binding| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if !binding.is_valid_for(&this.model) {
                                    return;
                                }
                                if this.model.set_source_filter(SourceFilter::from_id(&tab_id)) {
                                    this.candidates_scroll
                                        .scroll_to_item(0, ScrollStrategy::Nearest);
                                }
                                cx.notify();
                            }))
                        })
                })
                .child(label);
            if !interactive {
                pill = pill.cursor_default();
            }
            row = row.child(pill);
        }

        div()
            .id(SharedString::from(format!(
                "lf-lyrics-match-tabs-{}",
                generation.0
            )))
            .absolute()
            .left(px(layout_m.source_tabs.x))
            .top(px(layout_m.source_tabs.y))
            .w(px(layout_m.source_tabs.width))
            .h(px(layout_m.source_tabs.height))
            .flex()
            .items_center()
            .overflow_x_scroll()
            .track_scroll(&self.source_tabs_scroll)
            .when(interactive, |d| {
                d.when_some(binding, |d, binding| {
                    d.on_scroll_wheel(cx.listener(move |this, ev: &ScrollWheelEvent, _, cx| {
                        if !binding.is_valid_for(&this.model) {
                            return;
                        }
                        let max_x: f32 = this.source_tabs_scroll.max_offset().x.max(px(0.0)).into();
                        if max_x <= 0.0 {
                            return;
                        }
                        let (px_x, px_y, ln_x, ln_y) = wheel_deltas(ev);
                        let delta = horizontal_wheel_scroll(px_x, ln_x, px_y, ln_y);
                        if delta.abs() > 0.0 {
                            let current_x: f32 = (-this.source_tabs_scroll.offset().x).into();
                            let clamped = (current_x + delta).clamp(0.0, max_x);
                            this.source_tabs_scroll
                                .set_offset(point(px(-clamped), px(0.0)));
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                })
            })
            .child(row)
            .into_any_element()
    }

    fn build_card_inner(
        &self,
        snap: &LyricMatchSnapshot,
        query_display: &str,
        source_filter_id: &str,
        selected_candidate: Option<&LyricCandidate>,
        visible_count: usize,
        preview_count: usize,
        inert_preview_lines: Option<&[LyricPreviewLine]>,
        layout_m: LyricMatchLayout,
        palette: LyricMatchPalette,
        frame: &LyricMatchMotionFrame,
        interactive: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let copy = snap.locale.copy();
        let generation = snap.generation;
        let binding = interactive
            .then(|| self.model.query_input_binding())
            .flatten();
        let query_focused = interactive
            && self
                .query_input
                .as_ref()
                .is_some_and(|session| session.focus.is_focused(window));

        // Close button (`RoundIconButton`, 30×30 transparent surface).
        let close_w = layout_m.close_button.width * frame.close_scale;
        let close_h = layout_m.close_button.height * frame.close_scale;
        let close_dx = (layout_m.close_button.width - close_w) * 0.5;
        let close_dy = (layout_m.close_button.height - close_h) * 0.5;
        let dark = snap.theme.is_dark();
        let close_btn = div()
            .id(SharedString::from(format!(
                "lf-lyrics-match-close-{}",
                generation.0
            )))
            .role(Role::Button)
            .absolute()
            .left(px(layout_m.close_button.x + close_dx))
            .top(px(layout_m.close_button.y + close_dy))
            .w(px(close_w))
            .h(px(close_h))
            .rounded_full()
            .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
            .shadow(vec![meliora_ui_core::glass::pill_shadow(dark)])
            .border_1()
            .border_color(meliora_ui_core::glass::rim_border(dark))
            .bg(if frame.close_pressed {
                meliora_ui_core::glass::pill_tint(dark, true)
            } else if frame.close_hovered {
                meliora_ui_core::glass::pill_hover_tint(dark, false)
            } else {
                meliora_ui_core::glass::pill_tint(dark, false)
            })
            .flex()
            .items_center()
            .justify_center()
            .when(interactive, |d| {
                d.when_some(binding, |d, binding| {
                    d.track_focus(&self.close_focus)
                        .tab_index(0)
                        .cursor_pointer()
                        .tooltip(build_tooltip(copy.close_tooltip))
                        .on_hover(cx.listener(move |this, yes: &bool, _, cx| {
                            if binding.is_valid_for(&this.model) {
                                this.motion.set_close_pointer(*yes, false);
                                cx.notify();
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if binding.is_valid_for(&this.model) {
                                    this.motion.set_close_pointer(true, true);
                                    cx.notify();
                                }
                            }),
                        )
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if binding.is_valid_for(&this.model) {
                                    this.motion.release_close_press();
                                    cx.notify();
                                }
                            }),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            if binding.is_valid_for(&this.model) {
                                this.handle_dismiss(binding, window, cx);
                            }
                        }))
                })
            })
            .child(
                icon(LISTENFREE_CLOSE_ICON)
                    .size(px(layout::CLOSE_GLYPH_SIZE))
                    .text_color(rgb(palette.text_primary_rgb)),
            );

        // Search input box (`y: 64, h: 38, r: 12, leftPadding: 38, rightPadding: 12`).
        let search_input_box = div()
            .absolute()
            .left(px(layout_m.search_input.x))
            .top(px(layout_m.search_input.y))
            .w(px(layout_m.search_input.width))
            .h(px(layout_m.search_input.height))
            .rounded_full()
            .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
            .bg(if dark {
                rgba(0xffffff_14)
            } else {
                rgba(0xffffff_82)
            })
            .border(px(if query_focused {
                layout::SEARCH_INPUT_FOCUS_BORDER_WIDTH
            } else {
                1.0
            }))
            .border_color(if query_focused {
                rgb(palette.accent_rgb).into()
            } else {
                meliora_ui_core::glass::rim_border(dark)
            })
            .pl(px(layout::SEARCH_INPUT_PAD_LEFT))
            .pr(px(layout::SEARCH_INPUT_PAD_RIGHT))
            .flex()
            .items_center()
            .text_size(px(layout::SEARCH_INPUT_FONT_SIZE))
            .text_color(rgb(palette.text_primary_rgb))
            .child(
                div()
                    .absolute()
                    .left(px(layout::SEARCH_ICON_X))
                    .top(px(
                        (layout::SEARCH_ROW_HEIGHT - layout::SEARCH_ICON_SIZE) * 0.5
                    ))
                    .size(px(layout::SEARCH_ICON_SIZE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        icon(SEARCH)
                            .size(px(layout::SEARCH_ICON_SIZE))
                            .text_color(rgb(palette.text_secondary_rgb)),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .overflow_hidden()
                    .when_some(
                        interactive
                            .then(|| self.query_input.as_ref().map(|s| s.entity.clone()))
                            .flatten(),
                        |d, input| d.child(input),
                    )
                    .when(!interactive, |d| {
                        d.whitespace_nowrap()
                            .text_ellipsis()
                            .text_color(rgb(if query_display.is_empty() {
                                palette.text_muted_rgb
                            } else {
                                palette.text_primary_rgb
                            }))
                            .child(if query_display.is_empty() {
                                copy.query_placeholder.to_string()
                            } else {
                                query_display.to_string()
                            })
                    }),
            );

        let search_enabled = interactive && self.model.can_search();
        let search_btn = self.render_ui_button(
            "search",
            SharedString::from(format!("lf-lyrics-match-search-{}", generation.0)),
            copy.search_label,
            layout_m.search_button,
            false,
            search_enabled,
            (!snap.capabilities.search).then_some(copy.capability_disabled_tooltip),
            Some(&self.search_focus),
            palette,
            interactive,
            binding,
            binding.map(|binding| {
                Box::new(
                    move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                        this.handle_search_for_binding(binding, window, cx);
                    },
                )
                    as Box<dyn Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static>
            }),
            cx,
        );

        let stop_btn = layout_m.stop_button.map(|rect| {
            let stop_enabled = interactive && self.model.can_stop();
            self.render_ui_button(
                "stop",
                SharedString::from(format!("lf-lyrics-match-stop-{}", generation.0)),
                copy.stop_label,
                rect,
                false,
                stop_enabled,
                (!snap.capabilities.stop).then_some(copy.capability_disabled_tooltip),
                Some(&self.stop_focus),
                palette,
                interactive,
                binding,
                binding.map(|binding| {
                    Box::new(
                        move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                            this.handle_stop(binding, window, cx);
                        },
                    )
                        as Box<dyn Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static>
                }),
                cx,
            )
        });

        let tabs = if interactive {
            self.model.source_tabs()
        } else {
            let mut inert_tabs = Vec::with_capacity(snap.sources.len() + 1);
            inert_tabs.push(LyricSourceStatus {
                id: "all".to_string(),
                label: copy.all_sources_label.to_string(),
                count: snap.candidates.len(),
                done: true,
                state: String::new(),
                detail: String::new(),
            });
            for src in &snap.sources {
                if src.id != "all" && !src.id.is_empty() {
                    inert_tabs.push(src.clone());
                }
            }
            inert_tabs
        };
        let source_tabs = self.build_source_tabs(
            tabs,
            source_filter_id,
            &layout_m,
            palette,
            interactive,
            generation,
            binding,
            cx,
        );

        let results_header_text = if visible_count > 0 {
            format!("{}  ·  {}", copy.results_header, visible_count)
        } else {
            copy.results_header.to_string()
        };

        // Candidate list (`uniform_list`, NO scrollbar).
        let candidates_content: AnyElement = if visible_count == 0 {
            div()
                .w_full()
                .h_full()
                .px(px(layout::CANDIDATE_EMPTY_PAD_X))
                .flex()
                .items_center()
                .justify_center()
                .text_center()
                .text_size(px(layout::CANDIDATE_EMPTY_FONT_SIZE))
                .text_color(rgb(palette.text_muted_rgb))
                .child(if snap.busy {
                    copy.searching_empty
                } else {
                    copy.source_empty
                })
                .into_any_element()
        } else if interactive {
            let entity = cx.entity();
            let weak = entity.downgrade();
            uniform_list(
                SharedString::from(format!("lf-lyrics-match-candidates-{}", generation.0)),
                visible_count,
                move |range, _window, cx| {
                    let this = entity.read(cx);
                    if binding.is_some_and(|b| !b.is_valid_for(&this.model)) {
                        return Vec::new();
                    }
                    let can_preview = this.model.can_preview();
                    let sel_key = this.model.selected_key();
                    let visible = this.model.visible_candidates();
                    let total = visible.len();
                    range
                        .map(|idx| {
                            let Some(row) = visible.get(idx) else {
                                return div().into_any_element();
                            };
                            let selected = sel_key == Some(row.key.as_str());
                            Self::render_candidate_card(
                                row,
                                selected,
                                can_preview,
                                palette,
                                true,
                                generation,
                                binding,
                                idx + 1 < total,
                                weak.clone(),
                            )
                        })
                        .collect::<Vec<AnyElement>>()
                },
            )
            .w_full()
            .h_full()
            .track_scroll(&self.candidates_scroll)
            .into_any_element()
        } else {
            // Inert fade-out: paint only first few rows without scroll/click handlers.
            let sel_key = selected_candidate.map(|c| c.key.as_str());
            let mut col = div().w_full().flex().flex_col();
            let weak = cx.entity().downgrade();
            let filtered: Vec<&LyricCandidate> = if source_filter_id == "all" {
                snap.candidates.iter().take(8).collect()
            } else {
                snap.candidates
                    .iter()
                    .filter(|c| c.lyric_source == source_filter_id)
                    .take(8)
                    .collect()
            };
            let total = filtered.len();
            for (idx, row) in filtered.into_iter().enumerate() {
                col = col.child(Self::render_candidate_card(
                    row,
                    sel_key == Some(row.key.as_str()),
                    false,
                    palette,
                    false,
                    generation,
                    None,
                    idx + 1 < total,
                    weak.clone(),
                ));
            }
            col.into_any_element()
        };

        // Preview panel list (`list` for variable-height lines, NO scrollbar).
        let preview_list_body: AnyElement = if preview_count == 0 {
            div()
                .w_full()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_center()
                .text_size(px(layout::PREVIEW_EMPTY_FONT_SIZE))
                .text_color(rgb(palette.text_muted_rgb))
                .child(copy.preview_empty)
                .into_any_element()
        } else if interactive {
            let entity = cx.entity();
            list(self.preview_list_state.clone(), move |idx, _window, cx| {
                let this = entity.read(cx);
                if binding.is_some_and(|b| !b.is_valid_for(&this.model)) {
                    return div().into_any_element();
                }
                let lines = this.model.preview_lines();
                let Some(line) = lines.get(idx) else {
                    return div().into_any_element();
                };
                Self::render_preview_line(idx, line, idx + 1 < lines.len(), palette, generation)
            })
            .w_full()
            .h_full()
            .into_any_element()
        } else {
            let lines = inert_preview_lines.unwrap_or(&[]);
            let shown: Vec<&LyricPreviewLine> = lines.iter().take(24).collect();
            let total = shown.len();
            let mut col = div().w_full().flex().flex_col();
            for (idx, line) in shown.into_iter().enumerate() {
                col = col.child(Self::render_preview_line(
                    idx,
                    line,
                    idx + 1 < total,
                    palette,
                    generation,
                ));
            }
            col.into_any_element()
        };

        let preview_title = selected_candidate
            .filter(|c| !c.title.is_empty())
            .map(|c| c.title.clone())
            .unwrap_or_else(|| copy.preview_title_fallback.to_string());
        let preview_subtitle = selected_candidate
            .filter(|c| !c.artist.is_empty())
            .map(|c| c.artist.clone())
            .unwrap_or_else(|| copy.preview_subtitle_fallback.to_string());

        let preview_panel = div()
            .id(SharedString::from(format!(
                "lf-lyrics-match-preview-panel-{}",
                generation.0
            )))
            .absolute()
            .left(px(layout_m.preview_panel.x))
            .top(px(layout_m.preview_panel.y))
            .w(px(layout_m.preview_panel.width))
            .h(px(layout_m.preview_panel.height))
            .rounded(px(16.0))
            .bg(if dark {
                rgba(0x10161e_56)
            } else {
                rgba(0xffffff_68)
            })
            .border_1()
            .border_color(if dark {
                rgba(0xffffff_1e)
            } else {
                rgba(0x1c2630_14)
            })
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left(px(layout_m.preview_title.x))
                    .top(px(layout_m.preview_title.y))
                    .w(px(layout_m.preview_title.width))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(px(layout::PREVIEW_TITLE_FONT_SIZE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(palette.text_primary_rgb))
                    .child(preview_title),
            )
            .child(
                div()
                    .absolute()
                    .left(px(layout_m.preview_subtitle.x))
                    .top(px(layout_m.preview_subtitle.y))
                    .w(px(layout_m.preview_subtitle.width))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(px(layout::PREVIEW_SUBTITLE_FONT_SIZE))
                    .text_color(rgb(palette.text_secondary_rgb))
                    .child(preview_subtitle),
            )
            .child(
                div()
                    .absolute()
                    .left(px(layout_m.preview_divider.x))
                    .top(px(layout_m.preview_divider.y))
                    .w(px(layout_m.preview_divider.width))
                    .h(px(layout::PREVIEW_DIVIDER_HEIGHT))
                    .bg(rgba(palette.divider_half_rgba)),
            )
            .child(
                div()
                    .id(SharedString::from(format!(
                        "lf-lyrics-match-preview-{}",
                        generation.0
                    )))
                    .absolute()
                    .left(px(layout_m.preview_list.x))
                    .top(px(layout_m.preview_list.y))
                    .w(px(layout_m.preview_list.width))
                    .h(px(layout_m.preview_list.height))
                    .overflow_hidden()
                    .child(preview_list_body),
            );

        // Footer: optional community button, sanitized error text, Cancel, Apply.
        let community_btn = layout_m.community_button.map(|rect| {
            let comm_enabled = interactive && self.model.can_open_community_original();
            let key_for_comm = selected_candidate
                .map(|c| c.key.clone())
                .unwrap_or_default();
            self.render_ui_button(
                "community",
                SharedString::from(format!("lf-lyrics-match-community-{}", generation.0)),
                copy.community_original_label,
                rect,
                false,
                comm_enabled,
                (!snap.capabilities.open_community_original)
                    .then_some(copy.capability_disabled_tooltip),
                Some(&self.community_focus),
                palette,
                interactive,
                binding,
                binding.map(|binding| {
                    Box::new(
                        move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                            this.handle_open_community(binding, &key_for_comm, window, cx);
                        },
                    )
                        as Box<dyn Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static>
                }),
                cx,
            )
        });

        let error_text = snap.error.clone().unwrap_or_default();
        let cancel_w = estimate_ui_button_width(copy.cancel_label);
        let apply_label = if snap.into_editor {
            copy.use_for_editor_label
        } else {
            copy.apply_and_save_label
        };
        let apply_w = estimate_ui_button_width(apply_label);
        let apply_rect = layout::Rect::new(
            (layout_m.footer_buttons_right - apply_w).max(0.0),
            (layout_m.footer_buttons_bottom - layout::UI_BUTTON_HEIGHT).max(0.0),
            apply_w,
            layout::UI_BUTTON_HEIGHT,
        );
        let cancel_rect = layout::Rect::new(
            (apply_rect.x - layout::FOOTER_BUTTON_SPACING - cancel_w).max(0.0),
            apply_rect.y,
            cancel_w,
            layout::UI_BUTTON_HEIGHT,
        );

        let cancel_btn = self.render_ui_button(
            "cancel",
            SharedString::from(format!("lf-lyrics-match-cancel-{}", generation.0)),
            copy.cancel_label,
            cancel_rect,
            false,
            interactive,
            None,
            Some(&self.cancel_focus),
            palette,
            interactive,
            binding,
            binding.map(|binding| {
                Box::new(
                    move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                        this.handle_dismiss(binding, window, cx);
                    },
                )
                    as Box<dyn Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static>
            }),
            cx,
        );

        let active_apply_token = if interactive && self.model.can_apply() {
            binding.and_then(|binding| {
                self.model
                    .active_preview()
                    .and_then(|p| p.candidate_key.clone().map(|k| (binding, p.generation, k)))
            })
        } else {
            None
        };
        let apply_enabled = active_apply_token.is_some();
        let apply_btn = self.render_ui_button(
            "apply",
            SharedString::from(format!("lf-lyrics-match-apply-{}", generation.0)),
            apply_label,
            apply_rect,
            true,
            apply_enabled,
            (!snap.capabilities.apply).then_some(copy.capability_disabled_tooltip),
            Some(&self.apply_focus),
            palette,
            interactive,
            binding,
            active_apply_token.map(|(binding, pgen, key)| {
                Box::new(
                    move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                        this.handle_apply(binding, pgen, &key, window, cx);
                    },
                )
                    as Box<dyn Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static>
            }),
            cx,
        );

        div()
            .relative()
            .w(px(layout_m.content_width))
            .h(px(layout_m.content_height))
            // Title & subtitle
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px(layout::TITLE_Y))
                    .text_size(px(layout::TITLE_FONT_SIZE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(palette.text_primary_rgb))
                    .child(copy.title),
            )
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px(layout::SUBTITLE_Y))
                    .text_size(px(layout::SUBTITLE_FONT_SIZE))
                    .text_color(rgb(palette.text_secondary_rgb))
                    .child(copy.subtitle),
            )
            .child(close_btn)
            // Search row (`y: 64`, absolute children match layout_m 1:1)
            .child(search_input_box)
            .child(search_btn)
            .when_some(stop_btn, |d, b| d.child(b))
            // Horizontal source tabs
            .child(source_tabs)
            // Left results heading + list
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px(layout_m.results_header_y))
                    .text_size(px(layout::RESULTS_HEADER_FONT_SIZE))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(palette.text_secondary_rgb))
                    .child(results_header_text),
            )
            .child(
                div()
                    .absolute()
                    .left(px(layout_m.candidates.x))
                    .top(px(layout_m.candidates.y))
                    .w(px(layout_m.candidates.width))
                    .h(px(layout_m.candidates.height))
                    .overflow_hidden()
                    .child(candidates_content),
            )
            // Right preview panel
            .child(preview_panel)
            // Footer
            .when_some(community_btn, |d, b| d.child(b))
            .child(
                div()
                    .absolute()
                    .left(px(layout_m.error_rect.x))
                    .top(px(layout_m.error_rect.y))
                    .w(px(layout_m.error_rect.width))
                    .h(px(layout_m.error_rect.height))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .text_size(px(layout::FOOTER_ERROR_FONT_SIZE))
                    .text_color(rgb(palette.text_secondary_rgb))
                    .child(error_text),
            )
            .child(cancel_btn)
            .child(apply_btn)
            .into_any_element()
    }
}

impl Render for ListenFreeLyricsMatchDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now_ms = self.now_ms();
        let host_reduced = reduced_motion_enabled(cx);
        let motion_enabled = self.model.snapshot().motion_enabled;
        let motion_scale = self.model.snapshot().motion_style.scale();
        let is_open = self.model.is_open();

        let frame =
            self.motion
                .advance(now_ms, is_open, motion_enabled, motion_scale, host_reduced);

        if frame.animating {
            window.request_animation_frame();
        }
        if frame.just_settled_closed {
            self.model.release_exit_visual();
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
            if self.model.take_pending_open_focus() {
                if let Some(binding) = self.model.query_input_binding() {
                    let focus = self.dialog_focus.clone();
                    let weak = cx.entity().downgrade();
                    window.defer(cx, move |window, cx| {
                        let still_valid = weak
                            .update(cx, |this, _| this.model.can_focus_for_binding(binding))
                            .unwrap_or(false);
                        if still_valid {
                            focus.focus(window, cx);
                        }
                    });
                }
            }
        } else if self.model.take_pending_return_focus() {
            if let Some(ret) = self.return_focus.clone() {
                let closed_gen = self.model.generation();
                let weak = cx.entity().downgrade();
                window.defer(cx, move |window, cx| {
                    let still_closed = weak
                        .update(cx, |this, _| {
                            this.model.can_return_focus_for_generation(closed_gen)
                        })
                        .unwrap_or(false);
                    if still_closed {
                        ret.focus(window, cx);
                    }
                });
            }
        }

        if !frame.visible {
            return div().into_any_element();
        }

        let vw = f32::from(window.viewport_size().width);
        let vh = f32::from(window.viewport_size().height);

        // When fading out, render ONLY inert visuals captured at close time —
        // zero TextInput, FocusHandle, or action/button handlers remain mounted.
        let (
            render_snap,
            query_display,
            filter_id,
            selected_cand,
            visible_count,
            preview_count,
            inert_lines,
        ) = if is_open {
            let snap = self.model.snapshot().clone();
            let q = self.model.query_draft().to_string();
            let fid = self.model.source_filter().id().to_string();
            let sel = self.model.selected_candidate().cloned();
            let vcount = self.model.visible_candidates().len();
            let pcount = self.model.preview_lines().len();
            (snap, q, fid, sel, vcount, pcount, None)
        } else if let Some(ev) = self.model.exit_visual().cloned() {
            let fid = ev.source_filter.id().to_string();
            let sel = ev
                .selected_key
                .as_deref()
                .and_then(|k| ev.snapshot.candidates.iter().find(|c| c.key == k).cloned());
            let vcount = if fid == "all" {
                ev.snapshot.candidates.len()
            } else {
                ev.snapshot
                    .candidates
                    .iter()
                    .filter(|c| c.lyric_source == fid)
                    .count()
            };
            let pcount = ev.preview_lines.len();
            (
                ev.snapshot,
                ev.query_display,
                fid,
                sel,
                vcount,
                pcount,
                Some(ev.preview_lines),
            )
        } else {
            return div().into_any_element();
        };

        let generation = render_snap.generation;
        let active_binding = is_open.then(|| self.model.query_input_binding()).flatten();
        let palette = LyricMatchPalette::for_theme(render_snap.theme.is_dark());
        let comm_visible = selected_cand
            .as_ref()
            .is_some_and(LyricCandidate::has_safe_community_url);
        let comm_w = estimate_ui_button_width(render_snap.locale.copy().community_original_label);
        let layout_m = compute_layout(vw, vh, render_snap.busy, comm_visible, comm_w);
        let scaled_w = (layout_m.card.width * frame.scale).max(0.0);
        let scaled_h = (layout_m.card.height * frame.scale).max(0.0);

        let inner = self.build_card_inner(
            &render_snap,
            &query_display,
            &filter_id,
            selected_cand.as_ref(),
            visible_count,
            preview_count,
            inert_lines.as_deref(),
            layout_m,
            palette,
            &frame,
            is_open,
            window,
            cx,
        );

        let card = div()
            .id(SharedString::from(format!(
                "lf-lyrics-match-card-{}",
                generation.0
            )))
            .role(Role::Dialog)
            .occlude()
            .flex_shrink_0()
            .w(px(scaled_w))
            .h(px(scaled_h))
            .rounded(px(24.0))
            .overflow_hidden()
            // Shared GPU glass; foreground stays sharp and separate from the sampled backdrop.
            .backdrop_filter(meliora_ui_core::glass::Material::Sheet.filters())
            .bg(meliora_ui_core::glass::Material::Sheet.tint(palette.card_opaque_rgba()))
            .border_1()
            .border_color(meliora_ui_core::glass::rim_border(render_snap.theme.is_dark()))
            .shadow_lg()
            .flex()
            .items_center()
            .justify_center()
            .when(is_open, |d| {
                d.when_some(active_binding, |d, binding| {
                    d.track_focus(&self.dialog_focus)
                        .key_context("ListenFreeLyricsMatchDialog")
                        .on_action(cx.listener(move |this, _: &CloseModal, window, cx| {
                            if binding.is_valid_for(&this.model) {
                                this.handle_dismiss(binding, window, cx);
                            }
                            cx.stop_propagation();
                        }))
                        .on_action(cx.listener(move |this, _: &CloseWindow, window, cx| {
                            if binding.is_valid_for(&this.model) {
                                this.handle_dismiss(binding, window, cx);
                            }
                            cx.stop_propagation();
                        }))
                        .on_action(cx.listener(|_, _: &PlayPause, _, cx| {
                            cx.stop_propagation();
                        }))
                        .on_action(cx.listener(move |this, _: &Activate, window, cx| {
                            if binding.is_valid_for(&this.model) {
                                this.activate_focused(binding, window, cx);
                            }
                            cx.stop_propagation();
                        }))
                        .on_key_down(cx.listener(move |this, ev, window, cx| {
                            if binding.is_valid_for(&this.model) {
                                this.handle_key_down(binding, ev, window, cx);
                            }
                        }))
                })
            })
            // Consume clicks & wheels inside the card so they never leak to scrim/shell.
            .on_any_mouse_down(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    if active_binding.is_some_and(|b| b.is_valid_for(&this.model)) {
                        this.pressed_button = None;
                        this.motion.release_close_press();
                        cx.notify();
                    }
                }),
            )
            .on_scroll_wheel(|_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .w(px(layout_m.card.width))
                    .h(px(layout_m.card.height))
                    .flex_shrink_0()
                    .p(px(layout::POPUP_PADDING))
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
                    .rounded(px(render_snap.overlay_corner_radius))
                    .bg(rgba(palette.scrim_rgba))
                    .opacity(frame.opacity)
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(is_open, |d| {
                        // `LyricsMatchPopup.qml:41`: CloseOnPressOutside.
                        d.when_some(active_binding, |d, binding| {
                            d.on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    if binding.is_valid_for(&this.model) {
                                        this.handle_dismiss(binding, window, cx);
                                    }
                                }),
                            )
                        })
                    })
                    .on_scroll_wheel(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(card),
            ))
            .into_any_element()
    }
}

fn wheel_deltas(ev: &ScrollWheelEvent) -> (f32, f32, f32, f32) {
    match ev.delta {
        ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y), 0.0, 0.0),
        ScrollDelta::Lines(l) => (0.0, 0.0, l.x, l.y),
    }
}

fn is_enter_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return")
}

fn is_space_key(key: &str) -> bool {
    key == " " || key.eq_ignore_ascii_case("space")
}
