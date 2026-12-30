//! Controlled GPUI modal popup for ListenFree's original `MetadataMatchPopup.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/components/MetadataMatchPopup.qml`: lines 1-191
//! - `music_player_desktop/pages/MusicEditorDialog.qml`: lines 25-27, 109-116, 334
//! - `music_player_desktop/AppShell.qml`: lines 82-86, 1603-1604
//! - `src/qmlbridge/lyric_matching.cpp`: lines 21-138
//! - `music_player_desktop/components/UiButton.qml`: lines 1-55
//! - `music_player_desktop/components/RoundIconButton.qml`: lines 1-146
//! - `music_player_desktop/components/SettingsSelect.qml`: lines 79-227 (dropdown styling)
//! - `music_player_desktop/components/CoverArt.qml`: lines 60-76
//! - `music_player_desktop/components/AppTheme.qml`: lines 36-114
//! - `music_player_desktop/translations/en_US.json`
//!
//! Integration contract for Dot:
//! - Declare `#[allow(dead_code, unused_imports)] pub(crate) mod metadata_match;`
//!   inside `rust/listenfree/src/ui/library.rs` (not edited here per Issue #124
//!   4-file whitelist).
//! - Mount [`ListenFreeMetadataMatchDialog`] above `TrackEditorDialog` when the
//!   user triggers `EditorCommand::SearchMetadata`.
//! - Keep [`MetadataMatchCapabilities::all_disabled`] (the default) until real
//!   metadata search, artwork preview verification, and editor-draft fill
//!   authorization are wired.
//! - Register [`ListenFreeMetadataMatchDialog::set_on_event`] to receive typed
//!   events (`Search`, `PreviewArtwork`, `FillSelected`, `Dismiss`). Note that
//!   `MetadataMatchPopup.qml` has NO Stop button (`lines 62-87, 179-189`), so no
//!   synthetic Stop control or event is added.
//! - `FillSelected` expresses **editor draft fill intent only** — it never
//!   writes to audio files or triggers saving. Dot's host must independently
//!   verify `(target, generation, candidate_key, fields, artwork_token, artwork_generation)`
//!   before updating `TrackEditorDialog`'s draft (`EditorSession::apply_metadata_fill`).
//! - Artwork previews accept ONLY host-verified opaque [`ArtworkToken`] values
//!   (no URLs or filesystem paths). Register [`ListenFreeMetadataMatchDialog::set_artwork_renderer`]
//!   so the host controls image decoding, caching, and tile lifetime.
//! - **No visible scrollbars**: the candidate list intentionally omits its
//!   vertical scrollbar to match `MetadataMatchPopup.qml:115` (`AlwaysOff`, `width: 0`).
//! - **Surface material**: uses shared GPU optical sampling and palette tint.
//! - **Zero idle redraws**: `window.request_animation_frame()` is called only
//!   while open/close or close-button scale animations are active.
//! - **Offline verification status**: `layout.rs`, `model.rs`, and `tests.rs`
//!   are verified offline via `rustc --edition=2024 --test -D warnings`. Full
//!   GPUI crate compilation, Windows x64 MSVC build, real artwork rendering,
//!   and 165Hz/GPU metrics require crates.io / locked dependencies and target
//!   hardware.

pub mod layout;
pub mod model;
#[cfg(test)]
mod tests;

use std::{rc::Rc, sync::Arc, time::Instant};

use gpui::{
    AnyElement, App, AppContext, ColorExt, Context, ElementId, Entity, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Render, Role,
    ScrollHandle, ScrollStrategy, SharedString, StatefulInteractiveElement, Styled, Subscription,
    UniformListScrollHandle, Window, anchored, deferred, div, point, prelude::FluentBuilder, px,
    rgb, rgba, uniform_list,
};

use crate::ui::{
    components::{
        icons::{LISTENFREE_CHEVRON_RIGHT, LISTENFREE_MUSIC, SEARCH, icon},
        input::{EnrichedInputAction, TextInput},
        modal::{CloseModal, ModalActive},
        tooltip::build_tooltip,
    },
    global_actions::{CloseWindow, PlayPause},
    util::reduced_motion_enabled,
};

use self::{
    layout::{
        MetadataMatchLayout, MetadataMatchMotionFrame, MetadataMatchMotionState,
        MetadataMatchPalette, compute_layout, source_menu_height,
    },
    model::{
        MetadataArtworkGeneration, MetadataArtworkState, MetadataCandidate, MetadataField,
        MetadataMatchEvent, MetadataMatchEventTicket, MetadataMatchGeneration, MetadataMatchModel,
        MetadataMatchSnapshot, MetadataSource, MetadataTarget, QueryInputBinding,
        format_artwork_status,
    },
};

pub use self::model::{
    ArtworkToken, MetadataFieldFlags, MetadataFillValues, MetadataMatchCapabilities,
    MetadataMatchLocale, MetadataMatchMotionStyle, MetadataMatchSeed, MetadataMatchTheme,
};

/// Owner byte-exact icons already bundled under `rust/listenfree/assets/icons/`.
const LISTENFREE_CLOSE_ICON: &str = "!bundled:icons/listenfree-close.svg";
const LISTENFREE_CHEVRON_DOWN_ICON: &str = "!bundled:icons/listenfree-chevronDown.svg";

/// Context-specific activation action so Space/Enter inside focused buttons,
/// dropdown triggers, or checkboxes do not leak to global `PlayPause`.
gpui::actions!(listenfree_metadata_match, [Activate]);

/// Host callback invoked via `window.defer` so Dot may safely call
/// [`ListenFreeMetadataMatchDialog::sync_snapshot`] without re-entrant borrow panics.
pub type MetadataMatchEventHandler =
    Rc<dyn Fn(MetadataMatchEvent, &mut Window, &mut App) + 'static>;

/// Artwork preview slot rendered by the optional host artwork callback.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum MetadataArtworkSlot {
    CurrentTrack,
    MatchedPreview,
}

/// Optional host-supplied renderer for opaque [`ArtworkToken`] values.
/// Guarantees zero direct filesystem, URL, or network access inside this UI.
pub type MetadataArtworkRenderer = Rc<
    dyn Fn(&ArtworkToken, MetadataArtworkSlot, &mut Window, &mut App) -> Option<AnyElement>
        + 'static,
>;

/// Per-session input entity, focus handle, and subscription bound immutably to
/// a single `(generation, session_id)`. Retired immediately when closed or switched.
struct QueryInputSession {
    binding: QueryInputBinding,
    entity: Entity<TextInput>,
    focus: FocusHandle,
    subscription: Subscription,
}

/// Controlled GPUI modal implementing `MetadataMatchPopup.qml`.
pub struct ListenFreeMetadataMatchDialog {
    id: ElementId,
    model: MetadataMatchModel,
    motion: MetadataMatchMotionState,
    dialog_focus: FocusHandle,
    stale_focus_handles: Vec<FocusHandle>,
    source_focus: FocusHandle,
    search_focus: FocusHandle,
    close_focus: FocusHandle,
    field_focus: [FocusHandle; 8],
    cancel_focus: FocusHandle,
    fill_focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    query_input: Option<QueryInputSession>,
    suppress_query_sync: bool,
    last_placeholder: SharedString,
    candidates_scroll: UniformListScrollHandle,
    right_scroll: ScrollHandle,
    source_menu_open: bool,
    source_menu_highlight: usize,
    hovered_button: Option<&'static str>,
    pressed_button: Option<&'static str>,
    origin_instant: Instant,
    on_event: Option<MetadataMatchEventHandler>,
    artwork_renderer: Option<MetadataArtworkRenderer>,
}

impl ListenFreeMetadataMatchDialog {
    pub fn new(snapshot: Arc<MetadataMatchSnapshot>, cx: &mut Context<Self>) -> Self {
        let initial = (*snapshot).clone();
        let model = MetadataMatchModel::new(initial);
        let motion = MetadataMatchMotionState::new(model.is_open());
        let initial_placeholder =
            SharedString::from(model.snapshot().locale.copy().query_placeholder);
        let initial_source_idx = model.source_draft().index();

        let mut this = Self {
            id: ElementId::Name(SharedString::from("metadataMatchPopup")),
            model,
            motion,
            dialog_focus: cx.focus_handle(),
            stale_focus_handles: Vec::new(),
            source_focus: cx.focus_handle(),
            search_focus: cx.focus_handle(),
            close_focus: cx.focus_handle(),
            field_focus: [
                cx.focus_handle(),
                cx.focus_handle(),
                cx.focus_handle(),
                cx.focus_handle(),
                cx.focus_handle(),
                cx.focus_handle(),
                cx.focus_handle(),
                cx.focus_handle(),
            ],
            cancel_focus: cx.focus_handle(),
            fill_focus: cx.focus_handle(),
            return_focus: None,
            query_input: None,
            suppress_query_sync: false,
            last_placeholder: initial_placeholder,
            candidates_scroll: UniformListScrollHandle::new(),
            right_scroll: ScrollHandle::new(),
            source_menu_open: false,
            source_menu_highlight: initial_source_idx,
            hovered_button: None,
            pressed_button: None,
            origin_instant: Instant::now(),
            on_event: None,
            artwork_renderer: None,
        };
        if this.model.is_open() {
            this.query_input = this.spawn_query_input(cx);
        }
        this
    }

    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn set_return_focus(&mut self, handle: Option<FocusHandle>) {
        self.return_focus = handle;
    }

    pub fn set_on_event(&mut self, handler: MetadataMatchEventHandler) {
        self.on_event = Some(handler);
    }

    pub fn set_artwork_renderer(&mut self, renderer: Option<MetadataArtworkRenderer>) {
        self.artwork_renderer = renderer;
    }

    pub fn is_open(&self) -> bool {
        self.model.is_open()
    }

    pub fn is_visible(&self) -> bool {
        self.model.is_open() || self.motion.is_visible()
    }

    pub fn snapshot(&self) -> &MetadataMatchSnapshot {
        self.model.snapshot()
    }

    pub fn next_host_artwork_generation(&self) -> MetadataArtworkGeneration {
        self.model.next_host_artwork_generation()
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
        let pal = MetadataMatchPalette::for_theme(self.model.snapshot().theme.is_dark());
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
                if cleaned != value.as_ref()
                    && let Some(active_entity) = this.query_input.as_ref().map(|s| s.entity.clone())
                {
                    this.suppress_query_sync = true;
                    active_entity.update(cx, |input, cx| {
                        input.set_value(cx, SharedString::from(cleaned));
                    });
                    this.suppress_query_sync = false;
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
    /// dialog focus handles so retired sessions can never touch or steal focus.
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

    /// Synchronizes an authoritative immutable host snapshot.
    pub fn sync_snapshot(&mut self, snapshot: Arc<MetadataMatchSnapshot>, cx: &mut Context<Self>) {
        let was_open = self.model.is_open();
        let prev_dark = self.model.snapshot().theme.is_dark();
        let fx = self.model.sync_snapshot((*snapshot).clone());
        if !fx.accepted {
            return;
        }
        if fx.close_source_menu {
            self.source_menu_open = false;
            self.source_menu_highlight = self.model.source_draft().index();
        }
        if fx.opened || fx.closed || fx.generation_changed {
            self.hovered_button = None;
            self.pressed_button = None;
            self.motion.release_close_press();
            self.source_menu_open = false;
            self.source_menu_highlight = self.model.source_draft().index();
            self.right_scroll.set_offset(point(px(0.0), px(0.0)));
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
                    let pal = MetadataMatchPalette::for_theme(next_dark);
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
                if let Some(q) = fx.query_sync
                    && let Some(entity) = self.query_input.as_ref().map(|s| s.entity.clone())
                {
                    self.suppress_query_sync = true;
                    entity.update(cx, |input, cx| {
                        input.set_value(cx, SharedString::from(q));
                    });
                    self.suppress_query_sync = false;
                }
            }
        }
        if !self.model.can_select_source() {
            self.source_menu_open = false;
        }
        if fx.reset_candidate_scroll {
            self.candidates_scroll
                .scroll_to_item(0, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    fn now_ms(&self) -> u64 {
        self.origin_instant.elapsed().as_millis() as u64
    }

    /// Defers delivery to the host handler and re-validates open state, session,
    /// generation, target, capabilities, field flags, artwork token/generation,
    /// and one-shot pending ticket immediately before invocation.
    fn emit_authorized(
        &mut self,
        ticket: MetadataMatchEventTicket,
        event: MetadataMatchEvent,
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
        self.source_menu_open = false;
        if let Some((ticket, ev)) = self.model.submit_search_for_binding(binding) {
            self.candidates_scroll
                .scroll_to_item(0, ScrollStrategy::Nearest);
            self.emit_authorized(ticket, ev, window, cx);
            cx.notify();
        }
    }

    fn handle_select_source(
        &mut self,
        source: MetadataSource,
        binding: QueryInputBinding,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !binding.is_valid_for(&self.model) {
            return;
        }
        self.source_menu_open = false;
        self.source_menu_highlight = source.index();
        self.candidates_scroll
            .scroll_to_item(0, ScrollStrategy::Nearest);
        if let Some((ticket, ev)) = self
            .model
            .select_source_ticketed(source, binding.generation)
        {
            self.emit_authorized(ticket, ev, window, cx);
        }
        cx.notify();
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
        self.source_menu_open = false;
        let (changed, maybe_ev) = self
            .model
            .select_candidate_ticketed(key, binding.generation);
        if let Some((ticket, ev)) = maybe_ev {
            self.emit_authorized(ticket, ev, window, cx);
        }
        if changed {
            cx.notify();
        }
    }

    fn handle_toggle_field(
        &mut self,
        field: MetadataField,
        binding: QueryInputBinding,
        cx: &mut Context<Self>,
    ) {
        if !binding.is_valid_for(&self.model) {
            return;
        }
        self.source_menu_open = false;
        let next = !self.model.is_field_checked(field);
        if self.model.toggle_field(field, next) {
            cx.notify();
        }
    }

    fn handle_fill(
        &mut self,
        binding: QueryInputBinding,
        expected_target: &MetadataTarget,
        expected_key: &str,
        expected_artwork_gen: Option<MetadataArtworkGeneration>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !binding.is_valid_for(&self.model) {
            return;
        }
        self.source_menu_open = false;
        if let Some((ticket, ev)) = self.model.request_fill_ticketed(
            binding.generation,
            expected_target,
            expected_key,
            expected_artwork_gen,
        ) {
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
        self.source_menu_open = false;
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
            if self.source_menu_open {
                self.source_menu_open = false;
                cx.notify();
            } else {
                self.handle_dismiss(binding, window, cx);
            }
            return;
        }
        if self
            .query_input
            .as_ref()
            .is_some_and(|session| session.focus.is_focused(window))
        {
            return;
        }
        if self.source_menu_open {
            if key.eq_ignore_ascii_case("down") {
                cx.stop_propagation();
                self.source_menu_highlight =
                    (self.source_menu_highlight + 1) % MetadataSource::ALL.len();
                cx.notify();
                return;
            }
            if key.eq_ignore_ascii_case("up") {
                cx.stop_propagation();
                let len = MetadataSource::ALL.len();
                self.source_menu_highlight = (self.source_menu_highlight + len - 1) % len;
                cx.notify();
                return;
            }
            if is_enter_key(key) || is_space_key(key) {
                cx.stop_propagation();
                if let Some(src) = MetadataSource::from_index(self.source_menu_highlight) {
                    self.handle_select_source(src, binding, window, cx);
                }
                return;
            }
            return;
        }
        if self.source_focus.is_focused(window)
            && key.eq_ignore_ascii_case("down")
            && self.model.can_select_source()
        {
            cx.stop_propagation();
            self.source_menu_open = true;
            self.source_menu_highlight = self.model.source_draft().index();
            cx.notify();
            return;
        }
        if key.eq_ignore_ascii_case("down") || key.eq_ignore_ascii_case("up") {
            let down = key.eq_ignore_ascii_case("down");
            if let Some((idx, maybe_ev)) = self
                .model
                .step_candidate_selection_ticketed(down, binding.generation)
            {
                cx.stop_propagation();
                self.candidates_scroll
                    .scroll_to_item(idx, ScrollStrategy::Nearest);
                if let Some((ticket, preview_ev)) = maybe_ev {
                    self.emit_authorized(ticket, preview_ev, window, cx);
                }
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
        if self.source_menu_open {
            if let Some(src) = MetadataSource::from_index(self.source_menu_highlight) {
                self.handle_select_source(src, binding, window, cx);
            }
            return;
        }
        if self.close_focus.is_focused(window) || self.cancel_focus.is_focused(window) {
            self.handle_dismiss(binding, window, cx);
        } else if self.source_focus.is_focused(window) {
            if self.model.can_select_source() {
                self.source_menu_open = true;
                self.source_menu_highlight = self.model.source_draft().index();
                cx.notify();
            }
        } else if self.search_focus.is_focused(window) {
            self.handle_search_for_binding(binding, window, cx);
        } else if self.fill_focus.is_focused(window) {
            if let Some((target, key, _, _, _, agen)) = self.model.effective_fill_payload() {
                self.handle_fill(binding, &target, &key, agen, window, cx);
            }
        } else {
            for field in MetadataField::ALL_FIELDS {
                if self.field_focus[field.focus_index()].is_focused(window) {
                    self.handle_toggle_field(field, binding, cx);
                    break;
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
        palette: MetadataMatchPalette,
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

        if interactive
            && enabled
            && let Some(binding) = binding
        {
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
                            this.source_menu_open = false;
                            this.pressed_button = Some(btn_key);
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if binding.is_valid_for(&this.model) && this.pressed_button == Some(btn_key)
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

        btn.into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_candidate_card(
        row: &MetadataCandidate,
        selected: bool,
        palette: MetadataMatchPalette,
        copy: &model::MetadataMatchCopy,
        interactive: bool,
        generation: MetadataMatchGeneration,
        binding: Option<QueryInputBinding>,
        has_bottom_gap: bool,
        weak: gpui::WeakEntity<Self>,
    ) -> AnyElement {
        let key_owned = row.key.clone();
        let elem_id = SharedString::from(format!(
            "lf-metadata-match-cand-{}-{}",
            generation.0, row.key
        ));

        let dark = palette.text_primary_rgb > 0x80_80_80;
        let card_bg = if selected {
            if dark { rgba(0xffffff_22) } else { rgba(0xffffff_cc) }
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
            .when(interactive && !selected, |d| {
                d.hover(move |s| {
                    s.bg(if dark { rgba(0xffffff_18) } else { rgba(0xffffff_96) })
                })
            })
            .px(px(layout::CANDIDATE_PAD_X))
            .py(px(layout::CANDIDATE_PAD_Y))
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap(px(layout::CANDIDATE_INNER_SPACING))
            .when(interactive, |d| d.cursor_pointer())
            .child(
                div()
                    .w_full()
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
                    .w_full()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(px(layout::CANDIDATE_ARTIST_FONT_SIZE))
                    .text_color(rgb(palette.text_secondary_rgb))
                    .child(row.artist_display(copy).to_string()),
            )
            .child(
                div()
                    .w_full()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(px(layout::CANDIDATE_ALBUM_FONT_SIZE))
                    .text_color(rgb(palette.text_muted_rgb))
                    .child(row.album_display(copy).to_string()),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .overflow_hidden()
                    .when_some(
                        row.source.filter(|s| *s != MetadataSource::All),
                        |d, src| {
                            d.child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(if dark {
                                        rgba(0xffffff_18)
                                    } else {
                                        rgba(0x1c2630_12)
                                    })
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(palette.text_secondary_rgb))
                                    .child(src.short_label(copy)),
                            )
                        },
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(px(layout::CANDIDATE_META_FONT_SIZE))
                            .text_color(rgb(if selected {
                                palette.accent_rgb
                            } else {
                                palette.text_muted_rgb
                            }))
                            .child(row.meta_line(copy)),
                    ),
            );

        if interactive && let Some(binding) = binding {
            card = card.on_click(move |_, window, cx| {
                cx.stop_propagation();
                let _ = weak.update(cx, |this, cx| {
                    this.handle_select_candidate(&key_owned, binding, window, cx);
                });
            });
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

    #[allow(clippy::too_many_arguments)]
    fn render_checkbox(
        &self,
        id: SharedString,
        label: &'static str,
        top_y: f32,
        width: f32,
        enabled: bool,
        checked: bool,
        focus: &FocusHandle,
        palette: MetadataMatchPalette,
        interactive: bool,
        binding: Option<QueryInputBinding>,
        field: MetadataField,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut indicator = div()
            .absolute()
            .left(px(layout::CHECKBOX_INDICATOR_X))
            .top(px(layout::CHECKBOX_INDICATOR_Y))
            .size(px(layout::CHECKBOX_INDICATOR_SIZE))
            .rounded(px(6.0))
            .border_1()
            .border_color(rgb(palette.checkbox_border_rgb(checked)))
            .when(checked, |d| d.bg(rgb(palette.accent_rgb)))
            .flex()
            .items_center()
            .justify_center();
        if checked {
            indicator = indicator.child(
                icon(meliora_ui_core::components::icons::CHECK)
                    .size(px(12.0))
                    .text_color(rgb(palette.checkbox_check_rgb)),
            );
        }

        let mut row = div()
            .id(id)
            .role(Role::Button)
            .absolute()
            .left(px(layout::CHECKBOX_X))
            .top(px(top_y))
            .w(px((width - layout::CHECKBOX_MARGIN_SUM).max(0.0)))
            .h(px(layout::CHECKBOX_HEIGHT))
            .flex()
            .items_center()
            .pl(px(layout::CHECKBOX_LABEL_LEFT_PAD))
            .text_size(px(layout::CHECKBOX_LABEL_FONT_SIZE))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(palette.text_primary_rgb))
            .when(!enabled, |d| d.opacity(layout::UI_BUTTON_DISABLED_OPACITY))
            .child(indicator)
            .child(label);

        if interactive
            && enabled
            && let Some(binding) = binding
        {
            row = row
                .track_focus(focus)
                .tab_index(0)
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.handle_toggle_field(field, binding, cx);
                }));
        }

        row.into_any_element()
    }

    fn render_cover_box(
        &self,
        left_x: f32,
        token: Option<&ArtworkToken>,
        slot: MetadataArtworkSlot,
        palette: MetadataMatchPalette,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let host_el = token
            .zip(self.artwork_renderer.as_ref())
            .and_then(|(tok, renderer)| renderer(tok, slot, window, cx));

        div()
            .absolute()
            .left(px(left_x))
            .top(px(layout::ARTWORK_COVER_Y))
            .size(px(layout::ARTWORK_COVER_SIZE))
            .rounded(px(layout::ARTWORK_COVER_RADIUS))
            .overflow_hidden()
            .bg(rgb(palette.cover_placeholder_rgb))
            .flex()
            .items_center()
            .justify_center()
            .when(host_el.is_none(), |d| {
                d.child(
                    icon(LISTENFREE_MUSIC)
                        .size(px(layout::COVER_PLACEHOLDER_ICON_SIZE))
                        .text_color(rgba(palette.cover_placeholder_glyph_rgba)),
                )
            })
            .when_some(host_el, |d, el| d.child(el))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn build_source_dropdown(
        &self,
        snap: &MetadataMatchSnapshot,
        source_display: MetadataSource,
        layout_m: &MetadataMatchLayout,
        palette: MetadataMatchPalette,
        interactive: bool,
        binding: Option<QueryInputBinding>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, Option<AnyElement>) {
        let copy = snap.locale.copy();
        let generation = snap.generation;
        let source_enabled = interactive && self.model.can_select_source();
        let source_focused = interactive && self.source_focus.is_focused(window);
        let menu_open = source_enabled && self.source_menu_open;

        let dark = snap.theme.is_dark();
        let mut trigger = div()
            .id(SharedString::from(format!(
                "lf-metadata-match-source-{}",
                generation.0
            )))
            .role(Role::Button)
            .absolute()
            .left(px(layout_m.source_combo.x))
            .top(px(layout_m.source_combo.y))
            .w(px(layout_m.source_combo.width))
            .h(px(layout_m.source_combo.height))
            .rounded_full()
            .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
            .shadow(vec![meliora_ui_core::glass::pill_shadow(dark)])
            .bg(meliora_ui_core::glass::pill_tint(dark, false))
            .border_1()
            .border_color(if source_focused || menu_open {
                rgba((palette.accent_rgb << 8) | 0xff)
            } else {
                meliora_ui_core::glass::rim_border(dark)
            })
            .pl(px(layout::SEARCH_COMBO_PAD_LEFT))
            .pr(px(layout::SEARCH_COMBO_PAD_RIGHT))
            .flex()
            .items_center()
            .text_size(px(layout::SEARCH_COMBO_FONT_SIZE))
            .text_color(rgb(palette.text_primary_rgb))
            .when(!source_enabled, |d| {
                d.opacity(layout::UI_BUTTON_DISABLED_OPACITY)
                    .cursor_default()
                    .when(!snap.capabilities.search, |d| {
                        d.tooltip(build_tooltip(copy.capability_disabled_tooltip))
                    })
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(source_display.label(&copy)),
            )
            .child(
                div()
                    .absolute()
                    .right(px(layout::SEARCH_COMBO_CHEVRON_RIGHT))
                    .top(px((layout::SEARCH_ROW_HEIGHT
                        - layout::SEARCH_COMBO_CHEVRON_SIZE)
                        * 0.5))
                    .size(px(layout::SEARCH_COMBO_CHEVRON_SIZE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        icon(LISTENFREE_CHEVRON_DOWN_ICON)
                            .size(px(layout::SEARCH_COMBO_CHEVRON_SIZE))
                            .text_color(rgb(palette.text_secondary_rgb)),
                    ),
            );

        if source_enabled && let Some(binding) = binding {
            trigger = trigger
                .track_focus(&self.source_focus)
                .tab_index(0)
                .cursor_pointer()
                .on_any_mouse_down(|_, _, cx| {
                    cx.stop_propagation();
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if !binding.is_valid_for(&this.model) || !this.model.can_select_source() {
                        return;
                    }
                    this.source_menu_open = !this.source_menu_open;
                    this.source_menu_highlight = this.model.source_draft().index();
                    cx.notify();
                }));
        }

        let menu = if menu_open {
            binding.map(|binding| {
                let menu_h = source_menu_height(MetadataSource::ALL.len());
                let mut list_col = div().w_full().flex().flex_col();
                for src in MetadataSource::ALL {
                    let idx = src.index();
                    let highlighted = idx == self.source_menu_highlight;
                    let selected = src == source_display;
                    list_col = list_col.child(
                        div()
                            .id(SharedString::from(format!(
                                "lf-metadata-match-source-opt-{}-{}",
                                generation.0,
                                src.id()
                            )))
                            .role(Role::Button)
                            .w_full()
                            .h(px(layout::SELECT_OPTION_HEIGHT))
                            .px(px(layout::SELECT_OPTION_PAD_X))
                            .rounded(px(layout::SELECT_OPTION_RADIUS))
                            .when(highlighted, |d| d.bg(rgba(palette.menu_highlight_rgba)))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .text_size(px(layout::SELECT_OPTION_FONT_SIZE))
                            .font_weight(if selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(rgb(palette.menu_text_rgb))
                            .on_hover(cx.listener(move |this, yes: &bool, _, cx| {
                                if *yes && binding.is_valid_for(&this.model) {
                                    this.source_menu_highlight = idx;
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.handle_select_source(src, binding, window, cx);
                            }))
                            .child(src.label(&copy)),
                    );
                }
                div()
                    .id(SharedString::from(format!(
                        "lf-metadata-match-source-menu-{}",
                        generation.0
                    )))
                    .role(Role::ListBox)
                    .occlude()
                    .absolute()
                    .left(px(layout_m.source_combo.x))
                    .top(px(
                        layout_m.source_combo.bottom() + layout::SELECT_MENU_TOP_GAP
                    ))
                    .w(px(layout_m.source_combo.width))
                    .h(px(menu_h))
                    .p(px(layout::SELECT_MENU_PAD))
                    .rounded(px(14.0))
                    .backdrop_filter(meliora_ui_core::glass::Material::Popover.filters())
                    .bg(meliora_ui_core::glass::Material::Popover.tint(palette.menu_bg_rgba))
                    .border_1()
                    .border_color(meliora_ui_core::glass::rim_border(dark))
                    .shadow_lg()
                    .on_any_mouse_down(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(list_col)
                    .into_any_element()
            })
        } else {
            None
        };

        (trigger.into_any_element(), menu)
    }

    #[allow(clippy::too_many_arguments)]
    fn build_card_inner(
        &self,
        snap: &MetadataMatchSnapshot,
        source_display: MetadataSource,
        query_display: &str,
        selected_candidate: Option<&MetadataCandidate>,
        selected_fields: MetadataFieldFlags,
        active_artwork: Option<&MetadataArtworkState>,
        layout_m: MetadataMatchLayout,
        palette: MetadataMatchPalette,
        frame: &MetadataMatchMotionFrame,
        interactive: bool,
        window: &mut Window,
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
                "lf-metadata-match-close-{}",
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
                                    this.source_menu_open = false;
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

        // Source dropdown (`wy` / `tx`).
        let (source_trigger, source_menu) = self.build_source_dropdown(
            snap,
            source_display,
            &layout_m,
            palette,
            interactive,
            binding,
            window,
            cx,
        );

        // Search input box (`y: 64, h: 38, r: 12, leftPadding: 36, rightPadding: 12`).
        let search_input_box = (layout_m.search_input.width > 0.0).then(|| {
            div()
                .absolute()
                .left(px(layout_m.search_input.x))
                .top(px(layout_m.search_input.y))
                .w(px(layout_m.search_input.width))
                .h(px(layout_m.search_input.height))
                .rounded_full()
                .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
                .bg(if dark { rgba(0xffffff_14) } else { rgba(0xffffff_82) })
                .border(px(if query_focused {
                    layout::SEARCH_QUERY_FOCUS_BORDER_WIDTH
                } else {
                    1.0
                }))
                .border_color(if query_focused {
                    rgb(palette.accent_rgb).into()
                } else {
                    meliora_ui_core::glass::rim_border(dark)
                })
                .pl(px(layout::SEARCH_QUERY_PAD_LEFT))
                .pr(px(layout::SEARCH_QUERY_PAD_RIGHT))
                .flex()
                .items_center()
                .text_size(px(layout::SEARCH_QUERY_FONT_SIZE))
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
                )
        });

        let search_enabled = interactive && self.model.can_search();
        let search_btn = self.render_ui_button(
            "search",
            SharedString::from(format!("lf-metadata-match-search-{}", generation.0)),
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

        let candidate_count = snap.candidates.len();
        let results_header_text = if candidate_count > 0 {
            format!("{}  ·  {}", copy.results_header, candidate_count)
        } else {
            copy.results_header.to_string()
        };

        // Left column: candidate list (`uniform_list`, NO scrollbar).
        let candidates_content: AnyElement = if candidate_count == 0 {
            let empty_text = if snap.busy {
                copy.searching_empty.to_string()
            } else {
                snap.error.clone().unwrap_or_default()
            };
            div()
                .w_full()
                .h_full()
                .px(px(layout::CANDIDATE_EMPTY_MARGIN_SUM * 0.5))
                .flex()
                .items_center()
                .justify_center()
                .text_center()
                .text_size(px(layout::CANDIDATE_EMPTY_FONT_SIZE))
                .text_color(rgb(palette.text_secondary_rgb))
                .child(empty_text)
                .into_any_element()
        } else if interactive {
            let entity = cx.entity();
            let weak = entity.downgrade();
            uniform_list(
                SharedString::from(format!("lf-metadata-match-candidates-{}", generation.0)),
                candidate_count,
                move |range, _window, cx| {
                    let this = entity.read(cx);
                    if binding.is_some_and(|b| !b.is_valid_for(&this.model)) {
                        return Vec::new();
                    }
                    let sel_key = this.model.selected_key();
                    let list = &this.model.snapshot().candidates;
                    let total = list.len();
                    let copy = this.model.snapshot().locale.copy();
                    range
                        .map(|idx| {
                            let Some(row) = list.get(idx) else {
                                return div().into_any_element();
                            };
                            Self::render_candidate_card(
                                row,
                                sel_key == Some(row.key.as_str()),
                                palette,
                                &copy,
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
            let sel_key = selected_candidate.map(|c| c.key.as_str());
            let weak = cx.entity().downgrade();
            let shown: Vec<&MetadataCandidate> = snap.candidates.iter().take(8).collect();
            let total = shown.len();
            let mut col = div().w_full().flex().flex_col();
            for (idx, row) in shown.into_iter().enumerate() {
                col = col.child(Self::render_candidate_card(
                    row,
                    sel_key == Some(row.key.as_str()),
                    palette,
                    &copy,
                    false,
                    generation,
                    None,
                    idx + 1 < total,
                    weak.clone(),
                ));
            }
            col.into_any_element()
        };

        // Right column: heading (+ "仅填空白" quick action) + primary & available extra field cards + artwork card + footer note.
        let right_w = layout_m.right_column.width;
        let can_fill_empty_toggle = interactive && selected_candidate.is_some();
        let mut right_col = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(layout::RIGHT_COLUMN_SPACING))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(layout::RIGHT_HEADER_FONT_SIZE))
                            .text_color(rgb(palette.text_secondary_rgb))
                            .child(copy.fields_header),
                    )
                    .when(can_fill_empty_toggle, |d| {
                        let dark_pill = snap.theme.is_dark();
                        d.when_some(binding, |d, binding| {
                            d.child(
                                div()
                                    .id(SharedString::from(format!(
                                        "lf-metadata-match-empty-only-{}",
                                        generation.0
                                    )))
                                    .px(px(8.0))
                                    .py(px(2.0))
                                    .rounded_full()
                                    .bg(meliora_ui_core::glass::pill_tint(dark_pill, false))
                                    .border_1()
                                    .border_color(meliora_ui_core::glass::rim_border(dark_pill))
                                    .cursor_pointer()
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(palette.text_primary_rgb))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if binding.is_valid_for(&this.model)
                                            && this.model.select_empty_fields_only()
                                        {
                                            cx.notify();
                                        }
                                    }))
                                    .child(copy.fill_empty_only_label),
                            )
                        })
                    }),
            );

        let mut visible_fields: Vec<MetadataField> = MetadataField::TEXT_FIELDS.to_vec();
        if let Some(cand) = selected_candidate {
            for extra in MetadataField::EXTRA_TEXT_FIELDS {
                if cand.field_value(extra).is_some() {
                    visible_fields.push(extra);
                }
            }
        }
        let extra_field_count = visible_fields.len().saturating_sub(MetadataField::TEXT_FIELDS.len());

        for field in visible_fields {
            let label = match field {
                MetadataField::Title => copy.field_title,
                MetadataField::Artist => copy.field_artist,
                MetadataField::Album => copy.field_album,
                MetadataField::Year => copy.field_year,
                MetadataField::Track => copy.field_track,
                MetadataField::Genre => copy.field_genre,
                MetadataField::AlbumArtist => copy.field_album_artist,
                MetadataField::Artwork => copy.field_artwork,
            };
            let new_val = selected_candidate.and_then(|c| c.field_value(field));
            let available = new_val.is_some();
            let checked = available && selected_fields.get(field);
            let current_val = snap.seed.current_field(field);
            let current_text = format!(
                "{}{}",
                copy.current_prefix,
                if current_val.is_empty() {
                    copy.not_entered
                } else {
                    current_val
                }
            );
            let fill_text = format!(
                "{}{}",
                copy.fill_prefix,
                if let Some(v) = new_val {
                    v
                } else if selected_candidate.is_none() {
                    copy.select_left_hint
                } else {
                    copy.source_missing_keep
                }
            );
            let check = self.render_checkbox(
                SharedString::from(format!(
                    "lf-metadata-match-field-{}-{}",
                    generation.0,
                    field.key()
                )),
                label,
                layout::FIELD_CHECKBOX_Y,
                right_w,
                available,
                checked,
                &self.field_focus[field.focus_index()],
                palette,
                interactive,
                binding,
                field,
                cx,
            );
            let text_w = (right_w - layout::FIELD_TEXT_MARGIN_SUM).max(0.0);
            right_col = right_col.child(
                div()
                    .relative()
                    .w_full()
                    .h(px(layout::FIELD_CARD_HEIGHT))
                    .flex_shrink_0()
                    .rounded(px(layout::FIELD_CARD_RADIUS))
                    .bg(rgb(palette.field_card_bg_rgb))
                    .border_1()
                    .border_color(rgba(palette.border_rgba))
                    .overflow_hidden()
                    .child(check)
                    .child(
                        div()
                            .absolute()
                            .left(px(layout::FIELD_TEXT_X))
                            .top(px(layout::FIELD_CURRENT_Y))
                            .w(px(text_w))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(px(layout::FIELD_VALUE_FONT_SIZE))
                            .text_color(rgb(palette.text_muted_rgb))
                            .child(current_text),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(layout::FIELD_TEXT_X))
                            .top(px(layout::FIELD_NEW_Y))
                            .w(px(text_w))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(px(layout::FIELD_VALUE_FONT_SIZE))
                            .text_color(rgb(if available {
                                palette.text_primary_rgb
                            } else {
                                palette.text_muted_rgb
                            }))
                            .child(fill_text),
                    ),
            );
        }

        // Artwork comparison card (`MetadataMatchPopup.qml:151-176`).
        let matched_token = active_artwork
            .filter(|a| !a.busy)
            .and_then(|a| a.token.as_ref());
        let artwork_available = matched_token.is_some();
        let artwork_checked = artwork_available && selected_fields.artwork;
        let artwork_check = self.render_checkbox(
            SharedString::from(format!("lf-metadata-match-field-{}-artwork", generation.0)),
            copy.field_artwork,
            layout::ARTWORK_CHECKBOX_Y,
            right_w,
            artwork_available,
            artwork_checked,
            &self.field_focus[MetadataField::Artwork.focus_index()],
            palette,
            interactive,
            binding,
            MetadataField::Artwork,
            cx,
        );
        let current_cover = self.render_cover_box(
            layout::ARTWORK_CURRENT_X,
            snap.seed.current_artwork.as_ref(),
            MetadataArtworkSlot::CurrentTrack,
            palette,
            window,
            cx,
        );
        let matched_cover = self.render_cover_box(
            layout::ARTWORK_PREVIEW_X,
            matched_token,
            MetadataArtworkSlot::MatchedPreview,
            palette,
            window,
            cx,
        );
        let artwork_status_text = format_artwork_status(&copy, active_artwork);

        let artwork_card = div()
            .relative()
            .w_full()
            .h(px(layout_m.artwork_card_height))
            .flex_shrink_0()
            .rounded(px(layout::ARTWORK_CARD_RADIUS))
            .bg(rgb(palette.field_card_bg_rgb))
            .border_1()
            .border_color(rgba(palette.border_rgba))
            .overflow_hidden()
            .child(artwork_check)
            .child(current_cover)
            .child(
                div()
                    .absolute()
                    .left(px(layout::ARTWORK_CURRENT_X))
                    .top(px(layout::ARTWORK_CAPTION_Y))
                    .text_size(px(layout::ARTWORK_CAPTION_FONT_SIZE))
                    .text_color(rgb(palette.text_muted_rgb))
                    .child(copy.current_artwork),
            )
            .child(
                div()
                    .absolute()
                    .left(px(layout::ARTWORK_ARROW_X))
                    .top(px(layout::ARTWORK_ARROW_Y))
                    .size(px(layout::ARTWORK_ARROW_SIZE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        icon(LISTENFREE_CHEVRON_RIGHT)
                            .size(px(layout::ARTWORK_ARROW_SIZE))
                            .text_color(rgb(palette.text_muted_rgb)),
                    ),
            )
            .child(matched_cover)
            .child(
                div()
                    .absolute()
                    .left(px(layout::ARTWORK_PREVIEW_X))
                    .top(px(layout::ARTWORK_CAPTION_Y))
                    .text_size(px(layout::ARTWORK_CAPTION_FONT_SIZE))
                    .text_color(rgb(palette.text_muted_rgb))
                    .child(copy.matched_artwork),
            )
            .child(
                div()
                    .absolute()
                    .left(px(layout_m.artwork_status.x))
                    .top(px(layout_m.artwork_status.y))
                    .w(px(layout_m.artwork_status.width))
                    .text_size(px(layout::ARTWORK_STATUS_FONT_SIZE))
                    .line_height(px(layout::ARTWORK_STATUS_LINE_HEIGHT))
                    .text_color(rgb(palette.text_secondary_rgb))
                    .child(artwork_status_text),
            );

        right_col = right_col.child(artwork_card).child(
            div()
                .w_full()
                .text_size(px(layout::FOOTER_NOTE_FONT_SIZE))
                .line_height(px(layout::FOOTER_NOTE_LINE_HEIGHT))
                .text_color(rgb(palette.text_muted_rgb))
                .child(copy.footer_note),
        );

        let right_scroll_needed = layout_m.right_scroll_needed || extra_field_count > 0;
        let right_pane = div()
            .id(SharedString::from(format!(
                "lf-metadata-match-right-{}",
                generation.0
            )))
            .absolute()
            .left(px(layout_m.right_column.x))
            .top(px(layout_m.right_column.y))
            .w(px(layout_m.right_column.width))
            .h(px(layout_m.right_column.height))
            .when(right_scroll_needed, |d| {
                d.overflow_y_scroll().track_scroll(&self.right_scroll)
            })
            .when(!right_scroll_needed, |d| d.overflow_hidden())
            .child(right_col);

        // Footer buttons (`MetadataMatchPopup.qml:179-189`).
        let cancel_btn = self.render_ui_button(
            "cancel",
            SharedString::from(format!("lf-metadata-match-cancel-{}", generation.0)),
            copy.cancel_label,
            layout_m.cancel_button,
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

        let active_fill_token = if interactive {
            binding.and_then(|binding| {
                self.model
                    .effective_fill_payload()
                    .map(|(target, key, _, _, _, agen)| (binding, target, key, agen))
            })
        } else {
            None
        };
        let fill_enabled = active_fill_token.is_some();
        let fill_btn = self.render_ui_button(
            "fill",
            SharedString::from(format!("lf-metadata-match-fill-{}", generation.0)),
            copy.fill_label,
            layout_m.fill_button,
            true,
            fill_enabled,
            (!snap.capabilities.fill).then_some(copy.capability_disabled_tooltip),
            Some(&self.fill_focus),
            palette,
            interactive,
            binding,
            active_fill_token.map(|(binding, target, key, agen)| {
                Box::new(
                    move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                        this.handle_fill(binding, &target, &key, agen, window, cx);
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
            // Header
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
            // Search row
            .child(source_trigger)
            .when_some(search_input_box, |d, input_box| d.child(input_box))
            .child(search_btn)
            // Left results heading + list
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px(layout_m.results_header_y))
                    .text_size(px(layout::RESULTS_HEADER_FONT_SIZE))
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
            // Right field selection & artwork comparison
            .child(right_pane)
            // Footer buttons
            .child(cancel_btn)
            .child(fill_btn)
            // Dropdown overlay rendered last so it stays above results header & list.
            .when_some(source_menu, |d, m| d.child(m))
            .into_any_element()
    }
}

impl Render for ListenFreeMetadataMatchDialog {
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
            if self.model.take_pending_open_focus()
                && let Some(binding) = self.model.query_input_binding()
            {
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
        } else if self.model.take_pending_return_focus()
            && let Some(ret) = self.return_focus.clone()
        {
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

        if !frame.visible {
            return div().into_any_element();
        }

        let vw = f32::from(window.viewport_size().width);
        let vh = f32::from(window.viewport_size().height);

        // When fading out, render ONLY inert visuals captured at close time —
        // zero TextInput, FocusHandle, dropdown, or action/button handlers remain mounted.
        let (
            render_snap,
            source_display,
            query_display,
            selected_cand,
            selected_fields,
            active_art,
        ) = if is_open {
            (
                self.model.snapshot().clone(),
                self.model.source_draft(),
                self.model.query_draft().to_string(),
                self.model.selected_candidate().cloned(),
                self.model.selected_fields(),
                self.model.active_artwork().cloned(),
            )
        } else if let Some(ev) = self.model.exit_visual().cloned() {
            let sel = ev
                .selected_key
                .as_deref()
                .and_then(|k| ev.snapshot.candidates.iter().find(|c| c.key == k).cloned());
            (
                ev.snapshot,
                ev.source_display,
                ev.query_display,
                sel,
                ev.selected_fields,
                ev.active_artwork,
            )
        } else {
            return div().into_any_element();
        };

        let copy = render_snap.locale.copy();
        let generation = render_snap.generation;
        let active_binding = is_open.then(|| self.model.query_input_binding()).flatten();
        let palette = MetadataMatchPalette::for_theme(render_snap.theme.is_dark());
        let layout_m = compute_layout(vw, vh, copy.cancel_label, copy.fill_label);
        let scaled_w = (layout_m.card.width * frame.scale).max(0.0);
        let scaled_h = (layout_m.card.height * frame.scale).max(0.0);

        let inner = self.build_card_inner(
            &render_snap,
            source_display,
            &query_display,
            selected_cand.as_ref(),
            selected_fields,
            active_art.as_ref(),
            layout_m,
            palette,
            &frame,
            is_open,
            window,
            cx,
        );

        let card = div()
            .id(SharedString::from(format!(
                "lf-metadata-match-card-{}",
                generation.0
            )))
            .role(Role::Dialog)
            .occlude()
            .flex_shrink_0()
            .w(px(scaled_w))
            .h(px(scaled_h))
            .rounded(px(24.0))
            .overflow_hidden()
            .backdrop_filter(meliora_ui_core::glass::Material::Sheet.filters())
            .bg(meliora_ui_core::glass::Material::Sheet.tint(palette.card_bg_rgba))
            .border_1()
            .border_color(meliora_ui_core::glass::rim_border(render_snap.theme.is_dark()))
            .shadow_lg()
            .flex()
            .items_center()
            .justify_center()
            .when(is_open, |d| {
                d.when_some(active_binding, |d, binding| {
                    d.track_focus(&self.dialog_focus)
                        .key_context("ListenFreeMetadataMatchDialog")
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
            .on_any_mouse_down(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if active_binding.is_some_and(|b| b.is_valid_for(&this.model))
                    && this.source_menu_open
                {
                    this.source_menu_open = false;
                    cx.notify();
                }
            }))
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
                        // `MetadataMatchPopup.qml:48`: CloseOnPressOutside.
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

fn is_enter_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return")
}

fn is_space_key(key: &str) -> bool {
    key == " " || key.eq_ignore_ascii_case("space")
}
