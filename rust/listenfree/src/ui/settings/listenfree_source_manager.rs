//! Controlled GPUI dialog for ListenFree's original Source Manager
//! (`SettingsPage.qml` source section & `sourceManagerDialog`).
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml`: lines 960-1033, 1375-1668
//! - `music_player_desktop/components/AppTheme.qml`: lines 79-114
//! - `music_player_desktop/components/SettingsCheckBox.qml`: lines 1-46
//! - `music_player_desktop/components/UiButton.qml`: lines 1-55
//! - `music_player_desktop/translations/en_US.json`
//! - `src/qmlbridge/source_controller.{h,cpp}`
//! - `docs/rust-approved-source-selection.md`
//!
//! Integration boundaries & honest differences:
//! - **Controlled widget (zero networking, zero filesystem I/O, zero script
//!   execution, zero logging, zero automatic authorization)**: hosts inject
//!   `Arc<SourceManagerSnapshot>` via [`ListenFreeSourceManager::sync_snapshot`]
//!   and handle [`SourceManagerEvent`] via [`ListenFreeSourceManager::set_on_event`].
//!   Dot wires real SHA-256 + origin review/revocation, `source_store` single
//!   selection generations, local file picking, remote import, update checks,
//!   and Windows `SourceHost` reconnection.
//! - **Global font inheritance**: no hardcoded font family is applied so every
//!   text node inherits the active application font (#98).
//! - **Shared optical surface**: real GPU backdrop sampling beneath the original
//!   QML palette tint. Text and controls are painted separately at full resolution.
//! - **Dark-mode checkbox contrast note**: `SettingsCheckBox.qml:24, 33` paints
//!   white `"✓"` over dark `AppTheme.accent` (`#b5bdc5`, ~1.88:1). Preserved
//!   verbatim from QML and documented for owner review rather than overridden
//!   silently.
//! - **Scale animation geometry**: GPUI CE `Div` lacks CSS transform scale, so
//!   the card smoothly scales its outer width/height (`0.97 <-> 1.0`, `180ms
//!   OutCubic`) while keeping inner layout size fixed during transitions to
//!   avoid list/text reflow jitter.
//! - **Virtualized list**: uses GPUI `uniform_list` (`76px` stride: `74px` row
//!   + `2px` spacing) backed by `UniformListScrollHandle`.
//! - **Backdrop click guard**: clicking the scrim deliberately consumes mouse
//!   and scroll events and does NOT exit (`SettingsPage.qml:1389-1391`); only
//!   the close button (`×`) or `Escape` requests dismissal.
//! - **Zero idle redraws**: `window.request_animation_frame()` is invoked ONLY
//!   while dialog, button, row, or checkbox transitions are active.
//! - **Offline verification status**: `layout.rs`, `model.rs`, and `tests.rs`
//!   are verified offline via `rustc --edition=2024 --test -D warnings`. Full
//!   GPUI crate compilation, Windows x64 MSVC build, and GPU/165Hz runtime
//!   measurements require crates.io / locked dependencies and target hardware.

pub mod layout;
pub mod model;
#[cfg(test)]
mod tests;

use std::{collections::HashMap, rc::Rc, sync::Arc, time::Instant};

use gpui::{
    AnyElement, App, Context, ElementId, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, ParentElement, Render, Role, ScrollHandle,
    ScrollStrategy, SharedString, StatefulInteractiveElement, Styled, UniformListScrollHandle,
    Window, anchored, deferred, div, point, prelude::FluentBuilder, px, rgb, rgba, uniform_list,
};

use crate::ui::{
    components::{
        input::{EnrichedInputAction, TextInput},
        modal::{CloseModal, ModalActive},
        tooltip::build_tooltip,
    },
    global_actions::{CloseWindow, PlayPause},
    util::reduced_motion_enabled,
};

use self::{
    layout::{SourceManagerDialogLayout, SourceManagerPalette, compute_dialog_layout, compute_row_layout},
    model::{
        SourceAuthAction, SourceDigestId, SourceFocusTarget, SourceManagerEvent,
        SourceManagerGeneration, SourceManagerModel, SourceManagerMotionState,
        SourceManagerSnapshot, step_focus, step_row_focus,
    },
};

pub use self::model::{
    SourceAuthorizationState, SourceManagerCapabilities, SourceManagerEntry, SourceManagerLocale,
    SourceManagerMotionStyle, SourceManagerTheme,
};

/// Host callback invoked via `window.defer` so hosts may safely call
/// [`ListenFreeSourceManager::sync_snapshot`] without re-entrant borrow panics.
pub type SourceManagerEventHandler =
    Rc<dyn Fn(SourceManagerEvent, &mut Window, &mut App) + 'static>;

// Context-specific keyboard activation prevents Space from triggering PlayPause.
gpui::actions!(listenfree_source_manager, [Activate]);

struct RowFocusHandles {
    select: FocusHandle,
    update_prompt: FocusHandle,
    auth: FocusHandle,
    remove: FocusHandle,
}

impl RowFocusHandles {
    fn new(cx: &mut Context<ListenFreeSourceManager>) -> Self {
        Self {
            select: cx.focus_handle(),
            update_prompt: cx.focus_handle(),
            auth: cx.focus_handle(),
            remove: cx.focus_handle(),
        }
    }
}

/// Reusable controlled GPUI dialog implementing `SettingsPage.qml`'s Source Manager.
pub struct ListenFreeSourceManager {
    id: ElementId,
    model: SourceManagerModel,
    motion: SourceManagerMotionState,
    dialog_focus: FocusHandle,
    reconnect_focus: FocusHandle,
    close_focus: FocusHandle,
    url_input_focus: FocusHandle,
    online_import_focus: FocusHandle,
    local_import_focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    row_focuses: HashMap<SourceDigestId, RowFocusHandles>,
    url_input: Entity<TextInput>,
    suppress_url_sync: bool,
    last_placeholder: SharedString,
    list_scroll: UniformListScrollHandle,
    card_scroll: ScrollHandle,
    origin_instant: Instant,
    on_event: Option<SourceManagerEventHandler>,
}

impl ListenFreeSourceManager {
    pub fn new(snapshot: Arc<SourceManagerSnapshot>, cx: &mut Context<Self>) -> Self {
        let initial_snapshot = (*snapshot).clone();
        let model = SourceManagerModel::new(initial_snapshot);
        let motion = SourceManagerMotionState::new(model.snapshot());
        let initial_placeholder = SharedString::from(model.snapshot().locale.copy().url_placeholder);

        let url_input_focus = cx.focus_handle();
        let online_import_focus = cx.focus_handle();
        let local_import_focus = cx.focus_handle();
        let close_focus = cx.focus_handle();

        let weak = cx.entity().downgrade();
        let handler = Box::new(
            move |action: EnrichedInputAction, window: &mut Window, cx: &mut App| {
                let weak = weak.clone();
                window.defer(cx, move |window, cx| {
                    let _ = weak.update(cx, |this, cx| match action {
                        EnrichedInputAction::Next => {
                            this.move_focus(Some(SourceFocusTarget::UrlInput), true, window, cx);
                        }
                        EnrichedInputAction::Previous => {
                            this.move_focus(Some(SourceFocusTarget::UrlInput), false, window, cx);
                        }
                        EnrichedInputAction::Accept => {
                            this.handle_online_import(window, cx);
                        }
                    });
                });
            },
        );

        let url_input = TextInput::new(
            cx,
            url_input_focus.clone(),
            None,
            Some(initial_placeholder.clone()),
            Some(handler),
        );
        cx.subscribe(
            &url_input,
            |this: &mut Self, input_entity, value: &SharedString, cx| {
                if this.suppress_url_sync {
                    return;
                }
                let cleaned = this.model.set_url_draft(value.as_ref());
                if cleaned != value.as_ref() {
                    this.suppress_url_sync = true;
                    input_entity.update(cx, |input, cx| {
                        input.set_value(cx, SharedString::from(cleaned));
                    });
                    this.suppress_url_sync = false;
                }
                cx.notify();
            },
        )
        .detach();

        let mut this = Self {
            id: ElementId::Name(SharedString::from("sourceManagerDialog")),
            model,
            motion,
            dialog_focus: cx.focus_handle(),
            reconnect_focus: cx.focus_handle(),
            close_focus,
            url_input_focus,
            online_import_focus,
            local_import_focus,
            return_focus: None,
            row_focuses: HashMap::new(),
            url_input,
            suppress_url_sync: false,
            last_placeholder: initial_placeholder,
            list_scroll: UniformListScrollHandle::new(),
            card_scroll: ScrollHandle::new(),
            origin_instant: Instant::now(),
            on_event: None,
        };
        this.sync_row_focus_handles(cx);
        this
    }

    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    /// Optional focus handle (e.g. the SettingsPage `"音源管理"` button) focused
    /// when the dialog transitions from open to closed.
    pub fn set_return_focus(&mut self, handle: Option<FocusHandle>) {
        self.return_focus = handle;
    }

    pub fn set_on_event(&mut self, handler: SourceManagerEventHandler) {
        self.on_event = Some(handler);
    }

    pub fn snapshot(&self) -> &SourceManagerSnapshot {
        self.model.snapshot()
    }

    pub fn is_open(&self) -> bool {
        self.model.is_open()
    }

    pub fn is_visible(&self) -> bool {
        self.model.is_open() || self.motion.is_dialog_visible()
    }

    /// Synchronizes an authoritative host snapshot. Stale generations are ignored.
    pub fn sync_snapshot(&mut self, snapshot: Arc<SourceManagerSnapshot>, cx: &mut Context<Self>) {
        let fx = self.model.sync_snapshot((*snapshot).clone());
        if !fx.accepted {
            return;
        }
        if fx.entries_changed {
            self.sync_row_focus_handles(cx);
        }
        if fx.opened_now || fx.closed_now {
            self.motion.clear_pointers();
        }
        if fx.theme_changed {
            let pal = SourceManagerPalette::for_theme(self.model.snapshot().theme.is_dark());
            let muted = palette::IntoColor::into_color(rgb(pal.secondary_text_rgb));
            self.url_input.update(cx, |input, cx| {
                input.set_placeholder_contrast(muted, muted, cx);
            });
        }
        let next_placeholder = SharedString::from(self.model.snapshot().locale.copy().url_placeholder);
        if next_placeholder != self.last_placeholder {
            self.last_placeholder = next_placeholder.clone();
            self.url_input.update(cx, |input, cx| {
                input.set_placeholder(cx, next_placeholder);
            });
        }
        if fx.closed_now || !self.model.snapshot().capabilities.online_import {
            self.clear_url_input_entity(cx);
        }
        if fx.state_changed {
            cx.notify();
        }
    }

    fn sync_row_focus_handles(&mut self, cx: &mut Context<Self>) {
        let valid: std::collections::HashSet<SourceDigestId> = self
            .model
            .snapshot()
            .entries
            .iter()
            .map(|e| e.id.clone())
            .collect();
        self.row_focuses.retain(|id, _| valid.contains(id));
        for id in valid {
            self.row_focuses
                .entry(id)
                .or_insert_with(|| RowFocusHandles::new(cx));
        }
    }

    fn clear_url_input_entity(&mut self, cx: &mut Context<Self>) {
        self.suppress_url_sync = true;
        self.url_input.update(cx, |input, cx| {
            input.set_value(cx, SharedString::from(""));
        });
        self.suppress_url_sync = false;
    }

    fn now_ms(&self) -> f64 {
        self.origin_instant.elapsed().as_secs_f64() * 1000.0
    }

    fn current_generation(&self) -> SourceManagerGeneration {
        self.model.snapshot().generation
    }

    fn emit_event(&self, event: SourceManagerEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(handler) = self.on_event.clone() else {
            return;
        };
        window.defer(cx, move |window, cx| {
            handler(event, window, cx);
        });
    }

    fn handle_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let generation = self.current_generation();
        if let Some(event) = self.model.request_close(generation) {
            self.emit_event(event, window, cx);
        }
    }

    fn handle_select(&mut self, id: &SourceDigestId, window: &mut Window, cx: &mut Context<Self>) {
        let generation = self.current_generation();
        match self.model.request_select(id, generation) {
            Some(event) => self.emit_event(event, window, cx),
            None => cx.notify(),
        }
    }

    fn handle_toggle_update_prompt(
        &mut self,
        id: &SourceDigestId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let generation = self.current_generation();
        match self.model.request_toggle_update_prompt(id, generation) {
            Some(event) => self.emit_event(event, window, cx),
            None => cx.notify(),
        }
    }

    fn handle_remove(&mut self, id: &SourceDigestId, window: &mut Window, cx: &mut Context<Self>) {
        let generation = self.current_generation();
        if let Some(event) = self.model.request_remove(id, generation) {
            self.emit_event(event, window, cx);
        }
    }

    fn handle_auth_action(
        &mut self,
        id: &SourceDigestId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let generation = self.current_generation();
        if let Some(event) = self.model.request_auth_action(id, generation) {
            self.emit_event(event, window, cx);
        }
    }

    fn handle_reconnect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let generation = self.current_generation();
        match self.model.request_reconnect(generation) {
            Some(event) => self.emit_event(event, window, cx),
            None => cx.notify(),
        }
    }

    fn handle_local_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let generation = self.current_generation();
        match self.model.request_local_import(generation) {
            Some(event) => self.emit_event(event, window, cx),
            None => cx.notify(),
        }
    }

    fn handle_online_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let generation = self.current_generation();
        match self.model.request_online_import(generation) {
            Some(event) => {
                self.clear_url_input_entity(cx);
                self.emit_event(event, window, cx);
                cx.notify();
            }
            None => cx.notify(),
        }
    }

    fn current_focus_target(&self, window: &Window) -> Option<SourceFocusTarget> {
        if self.reconnect_focus.is_focused(window) {
            return Some(SourceFocusTarget::ReconnectButton);
        }
        if self.close_focus.is_focused(window) {
            return Some(SourceFocusTarget::CloseButton);
        }
        if self.url_input_focus.is_focused(window) {
            return Some(SourceFocusTarget::UrlInput);
        }
        if self.online_import_focus.is_focused(window) {
            return Some(SourceFocusTarget::OnlineImportButton);
        }
        if self.local_import_focus.is_focused(window) {
            return Some(SourceFocusTarget::LocalImportButton);
        }
        for (index, entry) in self.model.snapshot().entries.iter().enumerate() {
            if let Some(handles) = self.row_focuses.get(&entry.id) {
                if handles.select.is_focused(window) {
                    return Some(SourceFocusTarget::RowSelect(index));
                }
                if handles.update_prompt.is_focused(window) {
                    return Some(SourceFocusTarget::RowUpdatePrompt(index));
                }
                if handles.auth.is_focused(window) {
                    return Some(SourceFocusTarget::RowAuthButton(index));
                }
                if handles.remove.is_focused(window) {
                    return Some(SourceFocusTarget::RowRemove(index));
                }
            }
        }
        None
    }

    fn focus_handle_for(&self, target: SourceFocusTarget) -> Option<FocusHandle> {
        match target {
            SourceFocusTarget::ReconnectButton => Some(self.reconnect_focus.clone()),
            SourceFocusTarget::CloseButton => Some(self.close_focus.clone()),
            SourceFocusTarget::UrlInput => Some(self.url_input_focus.clone()),
            SourceFocusTarget::OnlineImportButton => Some(self.online_import_focus.clone()),
            SourceFocusTarget::LocalImportButton => Some(self.local_import_focus.clone()),
            SourceFocusTarget::RowSelect(i) => self
                .model
                .snapshot()
                .entries
                .get(i)
                .and_then(|e| self.row_focuses.get(&e.id))
                .map(|h| h.select.clone()),
            SourceFocusTarget::RowUpdatePrompt(i) => self
                .model
                .snapshot()
                .entries
                .get(i)
                .and_then(|e| self.row_focuses.get(&e.id))
                .map(|h| h.update_prompt.clone()),
            SourceFocusTarget::RowAuthButton(i) => self
                .model
                .snapshot()
                .entries
                .get(i)
                .and_then(|e| self.row_focuses.get(&e.id))
                .map(|h| h.auth.clone()),
            SourceFocusTarget::RowRemove(i) => self
                .model
                .snapshot()
                .entries
                .get(i)
                .and_then(|e| self.row_focuses.get(&e.id))
                .map(|h| h.remove.clone()),
        }
    }

    fn move_focus(
        &self,
        current: Option<SourceFocusTarget>,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ring = self.model.focus_ring();
        if let Some(next) = step_focus(&ring, current, forward) {
            if let Some(handle) = self.focus_handle_for(next) {
                if let SourceFocusTarget::RowSelect(idx)
                | SourceFocusTarget::RowUpdatePrompt(idx)
                | SourceFocusTarget::RowAuthButton(idx)
                | SourceFocusTarget::RowRemove(idx) = next
                {
                    self.list_scroll.scroll_to_item(idx, ScrollStrategy::Nearest);
                }
                handle.focus(window, cx);
            }
        }
    }

    fn activate_focused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.current_focus_target(window) {
            Some(SourceFocusTarget::CloseButton) => self.handle_close(window, cx),
            Some(SourceFocusTarget::ReconnectButton) => self.handle_reconnect(window, cx),
            Some(SourceFocusTarget::OnlineImportButton) => self.handle_online_import(window, cx),
            Some(SourceFocusTarget::LocalImportButton) => self.handle_local_import(window, cx),
            Some(SourceFocusTarget::RowSelect(i)) => {
                if let Some(id) = self.model.snapshot().entries.get(i).map(|e| e.id.clone()) {
                    self.handle_select(&id, window, cx);
                }
            }
            Some(SourceFocusTarget::RowUpdatePrompt(i)) => {
                if let Some(id) = self.model.snapshot().entries.get(i).map(|e| e.id.clone()) {
                    self.handle_toggle_update_prompt(&id, window, cx);
                }
            }
            Some(SourceFocusTarget::RowAuthButton(i)) => {
                if let Some(id) = self.model.snapshot().entries.get(i).map(|e| e.id.clone()) {
                    self.handle_auth_action(&id, window, cx);
                }
            }
            Some(SourceFocusTarget::RowRemove(i)) => {
                if let Some(id) = self.model.snapshot().entries.get(i).map(|e| e.id.clone()) {
                    self.handle_remove(&id, window, cx);
                }
            }
            _ => {}
        }
    }

    fn handle_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = ev.keystroke.key.as_str();
        if key.eq_ignore_ascii_case("escape") {
            cx.stop_propagation();
            self.handle_close(window, cx);
            return;
        }
        if key.eq_ignore_ascii_case("tab") {
            cx.stop_propagation();
            let curr = self.current_focus_target(window);
            self.move_focus(curr, !ev.keystroke.modifiers.shift, window, cx);
            return;
        }
        if key.eq_ignore_ascii_case("down") || key.eq_ignore_ascii_case("up") {
            let curr = self.current_focus_target(window);
            if matches!(curr, Some(SourceFocusTarget::UrlInput)) {
                return;
            }
            let curr_row = match curr {
                Some(
                    SourceFocusTarget::RowSelect(i)
                    | SourceFocusTarget::RowUpdatePrompt(i)
                    | SourceFocusTarget::RowAuthButton(i)
                    | SourceFocusTarget::RowRemove(i),
                ) => Some(i),
                _ => None,
            };
            let down = key.eq_ignore_ascii_case("down");
            if let Some(next_idx) = step_row_focus(self.model.snapshot().entries.len(), curr_row, down)
            {
                let target = if self.model.is_row_selectable(next_idx) {
                    SourceFocusTarget::RowSelect(next_idx)
                } else if self.model.is_row_update_prompt_enabled(next_idx) {
                    SourceFocusTarget::RowUpdatePrompt(next_idx)
                } else if self.model.is_row_auth_button_enabled(next_idx) {
                    SourceFocusTarget::RowAuthButton(next_idx)
                } else if self.model.is_row_remove_enabled(next_idx) {
                    SourceFocusTarget::RowRemove(next_idx)
                } else {
                    return;
                };
                if let Some(handle) = self.focus_handle_for(target) {
                    cx.stop_propagation();
                    self.list_scroll
                        .scroll_to_item(next_idx, ScrollStrategy::Nearest);
                    handle.focus(window, cx);
                }
            }
            return;
        }
        if is_enter_key(key) || is_space_key(key) {
            if self.url_input_focus.is_focused(window) {
                return;
            }
            cx.stop_propagation();
            self.activate_focused(window, cx);
        }
    }

    fn render_trash_icon(palette: SourceManagerPalette) -> impl IntoElement {
        div()
            .relative()
            .w(px(layout::TRASH_ICON_WIDTH))
            .h(px(layout::TRASH_ICON_HEIGHT))
            .child(
                div()
                    .absolute()
                    .left(px(layout::TRASH_BODY_RECT.x))
                    .top(px(layout::TRASH_BODY_RECT.y))
                    .w(px(layout::TRASH_BODY_RECT.width))
                    .h(px(layout::TRASH_BODY_RECT.height))
                    .rounded(px(layout::TRASH_BODY_RADIUS))
                    .border(px(layout::TRASH_BODY_BORDER_WIDTH))
                    .border_color(rgb(palette.remove_glyph_rgb)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(layout::TRASH_LID_RECT.x))
                    .top(px(layout::TRASH_LID_RECT.y))
                    .w(px(layout::TRASH_LID_RECT.width))
                    .h(px(layout::TRASH_LID_RECT.height))
                    .rounded(px(layout::TRASH_LID_RADIUS))
                    .bg(rgb(palette.remove_glyph_rgb)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(layout::TRASH_HANDLE_RECT.x))
                    .top(px(layout::TRASH_HANDLE_RECT.y))
                    .w(px(layout::TRASH_HANDLE_RECT.width))
                    .h(px(layout::TRASH_HANDLE_RECT.height))
                    .rounded(px(layout::TRASH_HANDLE_RADIUS))
                    .bg(rgb(palette.remove_glyph_rgb)),
            )
    }

    fn render_row(
        index: usize,
        entry: SourceManagerEntry,
        row_bg_rgba: u32,
        checkbox_bg_rgba: u32,
        is_active: bool,
        selectable: bool,
        update_enabled: bool,
        remove_enabled: bool,
        auth_action: Option<SourceAuthAction>,
        auth_enabled: bool,
        row_layout: layout::SourceRowLayout,
        palette: SourceManagerPalette,
        locale: SourceManagerLocale,
        has_bottom_gap: bool,
        handles: Option<(FocusHandle, FocusHandle, FocusHandle, FocusHandle)>,
        window: &Window,
        weak: gpui::WeakEntity<Self>,
    ) -> AnyElement {
        let copy = locale.copy();
        let display_name = SharedString::from(entry.display_name(locale).to_owned());
        let meta = SharedString::from(entry.meta_line(locale));
        let checked = entry.update_prompt;
        let show_auth = auth_action.is_some();

        let Some((select_focus, cb_focus, auth_focus, remove_focus)) = handles else {
            return div().into_any_element();
        };
        let kbd = window.last_input_was_keyboard();
        let cb_focused = update_enabled && cb_focus.is_focused(window) && kbd;
        let select_focused = selectable && select_focus.is_focused(window) && kbd;
        let remove_focused = remove_enabled && remove_focus.is_focused(window) && kbd;
        let auth_focused = show_auth && auth_enabled && auth_focus.is_focused(window) && kbd;

        let cb_border_w = if cb_focused {
            layout::CHECKBOX_FOCUS_BORDER_WIDTH
        } else {
            layout::CHECKBOX_BORDER_WIDTH
        };
        let cb_border_rgb = palette.checkbox_border_rgb(checked, cb_focused);
        let dark = palette.primary_text_rgb > 0x80_80_80;
        let row_border_color = if is_active || select_focused {
            rgba((palette.accent_rgb << 8) | 0xD8)
        } else if dark {
            rgba(0xffffff_18)
        } else {
            rgba(0x1c2630_14)
        };

        let hover_id = entry.id.clone();
        let weak_hover = weak.clone();
        let select_id = entry.id.clone();
        let weak_select = weak.clone();
        let cb_id = entry.id.clone();
        let weak_cb = weak.clone();
        let auth_id = entry.id.clone();
        let weak_auth = weak.clone();
        let remove_id = entry.id.clone();
        let weak_remove = weak.clone();

        let remove_enabled_tooltip = SharedString::from(copy.remove_label);
        let cb_tooltip = SharedString::from(copy.update_prompt_label);

        let row = div()
            .id(("lf-source-row", index as u64))
            .role(Role::Button)
            .track_focus(&select_focus)
            .when(selectable, |d| d.tab_index(0).cursor_pointer())
            .when(!selectable && !is_active, |d| d.cursor_default())
            .relative()
            .w_full()
            .h(px(layout::ROW_HEIGHT))
            .rounded(px(12.0))
            .bg(if is_active {
                if dark {
                    rgba(0xffffff_1e)
                } else {
                    rgba(0xffffff_c6)
                }
            } else {
                rgba(row_bg_rgba)
            })
            .border_1()
            .border_color(row_border_color)
            .on_hover(move |yes: &bool, _, cx| {
                let id = hover_id.clone();
                let _ = weak_hover.update(cx, |this, cx| {
                    this.motion.set_row_hovered(&id, *yes);
                    cx.notify();
                });
            })
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                let id = select_id.clone();
                let _ = weak_select.update(cx, |this, cx| {
                    this.handle_select(&id, window, cx);
                });
            })
            .child(
                // Text column (`left: 13, right: remove.left - 12, top: 7, spacing: 1`)
                div()
                    .absolute()
                    .left(px(row_layout.text_x - 1.0))
                    .top(px(row_layout.text_y - 1.0))
                    .w(px(row_layout.text_width))
                    .flex()
                    .flex_col()
                    .gap(px(layout::ROW_TEXT_SPACING))
                    .child(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(layout::ROW_TITLE_FONT_SIZE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.primary_text_rgb))
                            .child(display_name),
                    )
                    .when(!meta.is_empty(), |d| {
                        d.child(
                            div()
                                .w_full()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(layout::ROW_META_FONT_SIZE))
                                .text_color(rgb(palette.secondary_text_rgb))
                                .child(meta),
                        )
                    }),
            )
            .child(
                // SettingsCheckBox (`left: 13, bottom: 7, 20x20, r: 5`) + label
                div()
                    .id(("lf-source-update-check", index as u64))
                    .role(Role::Button)
                    .track_focus(&cb_focus)
                    .when(update_enabled, |d| {
                        d.tab_index(0)
                            .cursor_pointer()
                            .opacity(layout::CHECKBOX_OPACITY_IDLE)
                            .hover(|h| h.opacity(layout::CHECKBOX_OPACITY_HOVERED))
                            .tooltip(build_tooltip(cb_tooltip.clone()))
                    })
                    .when(!update_enabled, |d| {
                        d.opacity(layout::CHECKBOX_OPACITY_DISABLED).cursor_default()
                    })
                    .absolute()
                    .left(px(row_layout.checkbox.x - 1.0))
                    .top(px(row_layout.checkbox.y - 1.0))
                    .h(px(layout::CHECKBOX_SIZE))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(layout::CHECKBOX_LABEL_GAP))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        let id = cb_id.clone();
                        let _ = weak_cb.update(cx, |this, cx| {
                            this.handle_toggle_update_prompt(&id, window, cx);
                        });
                    })
                    .child(
                        div()
                            .w(px(layout::CHECKBOX_SIZE))
                            .h(px(layout::CHECKBOX_SIZE))
                            .rounded(px(6.0))
                            .bg(rgba(checkbox_bg_rgba))
                            .border(px(cb_border_w))
                            .border_color(rgb(cb_border_rgb))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(checked, |d| {
                                d.child(
                                    meliora_ui_core::components::icons::icon(
                                        meliora_ui_core::components::icons::CHECK,
                                    )
                                    .size(px(12.0))
                                    .text_color(rgb(palette.check_glyph_rgb)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .whitespace_nowrap()
                            .text_size(px(layout::CHECKBOX_LABEL_FONT_SIZE))
                            .text_color(rgb(palette.secondary_text_rgb))
                            .child(copy.update_prompt_label),
                    ),
            )
            .when_some(
                auth_action.zip(row_layout.auth_button),
                |d, (action, auth_rect)| {
                    let auth_label = match action {
                        SourceAuthAction::Review => copy.auth_review_button,
                        SourceAuthAction::Revoke => copy.auth_revoke_button,
                    };
                    d.child(
                        div()
                            .id(("lf-source-auth-btn", index as u64))
                            .role(Role::Button)
                            .track_focus(&auth_focus)
                            .when(auth_enabled, |d| d.tab_index(0).cursor_pointer())
                            .when(!auth_enabled, |d| d.opacity(0.45).cursor_default())
                            .absolute()
                            .left(px(auth_rect.x - 1.0))
                            .top(px(auth_rect.y - 1.0))
                            .h(px(auth_rect.height))
                            .min_w(px(auth_rect.width))
                            .px(px(layout::ROW_AUTH_BUTTON_PAD_X + 2.0))
                            .rounded_full()
                            .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
                            .bg(meliora_ui_core::glass::pill_tint(dark, false))
                            .border(px(if auth_focused { 2.0 } else { 1.0 }))
                            .border_color(if auth_focused {
                                rgb(palette.accent_rgb).into()
                            } else {
                                meliora_ui_core::glass::rim_border(dark)
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                let id = auth_id.clone();
                                let _ = weak_auth.update(cx, |this, cx| {
                                    this.handle_auth_action(&id, window, cx);
                                });
                            })
                            .child(
                                div()
                                    .whitespace_nowrap()
                                    .text_size(px(layout::ROW_AUTH_BADGE_FONT_SIZE))
                                    .text_color(rgb(palette.primary_text_rgb))
                                    .child(auth_label),
                            ),
                    )
                },
            )
            .child(
                // Remove button (`right: 12, verticalCenter, 34x34, r: 17`)
                div()
                    .id(("lf-source-remove-btn", index as u64))
                    .role(Role::Button)
                    .track_focus(&remove_focus)
                    .when(remove_enabled, |d| {
                        d.tab_index(0)
                            .cursor_pointer()
                            .hover(|h| h.bg(rgba(palette.remove_hover_rgba)))
                            .tooltip(build_tooltip(remove_enabled_tooltip))
                    })
                    .when(!remove_enabled, |d| {
                        d.opacity(layout::REMOVE_BUTTON_DISABLED_OPACITY)
                            .cursor_default()
                    })
                    .when(remove_focused, |d| {
                        d.border_1().border_color(rgb(palette.accent_rgb))
                    })
                    .absolute()
                    .left(px(row_layout.remove_button.x - 1.0))
                    .top(px(row_layout.remove_button.y - 1.0))
                    .w(px(layout::REMOVE_BUTTON_SIZE))
                    .h(px(layout::REMOVE_BUTTON_SIZE))
                    .rounded(px(layout::REMOVE_BUTTON_RADIUS))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        let id = remove_id.clone();
                        let _ = weak_remove.update(cx, |this, cx| {
                            this.handle_remove(&id, window, cx);
                        });
                    })
                    .child(Self::render_trash_icon(palette)),
            );

        div()
            .w_full()
            .h(px(if has_bottom_gap {
                layout::ROW_STRIDE
            } else {
                layout::ROW_HEIGHT
            }))
            .when(has_bottom_gap, |d| d.pb(px(layout::LIST_ITEM_SPACING)))
            .child(row)
            .into_any_element()
    }

    fn build_card_inner(
        &self,
        dlg: SourceManagerDialogLayout,
        palette: SourceManagerPalette,
        frame: &model::SourceManagerMotionFrame,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let snap = self.model.snapshot();
        let locale = snap.locale;
        let copy = locale.copy();

        let reconnect_visible = self.model.is_reconnect_visible();
        let reconnect_enabled = self.model.is_reconnect_enabled();
        let kbd = window.last_input_was_keyboard();
        let reconnect_focused = reconnect_enabled && self.reconnect_focus.is_focused(window) && kbd;
        let close_focused = self.close_focus.is_focused(window) && kbd;
        let url_enabled = self.model.is_url_input_enabled();
        let url_focused = url_enabled && self.url_input_focus.is_focused(window);
        let online_enabled = self.model.is_online_import_enabled();
        let online_focused = online_enabled && self.online_import_focus.is_focused(window) && kbd;
        let local_enabled = self.model.is_local_import_enabled();
        let local_focused = local_enabled && self.local_import_focus.is_focused(window) && kbd;

        let online_text_rgb = palette.pill_text_rgb(online_enabled, frame.online_hovered);
        let local_text_rgb = palette.pill_text_rgb(local_enabled, frame.local_hovered);
        let online_border_rgb = palette.pill_border_rgb(online_enabled, frame.online_hovered);
        let local_border_rgb = palette.pill_border_rgb(local_enabled, frame.local_hovered);

        let entry_count = snap.entries.len();
        let row_bg_snapshot: Vec<(u32, u32)> = frame
            .rows
            .iter()
            .map(|r| (r.bg_rgba, r.checkbox_bg_rgba))
            .collect();
        let row_width = dlg.row_width;
        let entity = cx.entity();

        let list_body: AnyElement = if entry_count == 0 {
            div()
                .w_full()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(layout::DIALOG_SUBTITLE_FONT_SIZE))
                .text_color(rgb(palette.secondary_text_rgb))
                .child(copy.empty_sources)
                .into_any_element()
        } else {
            uniform_list("lf-source-manager-list", entry_count, move |range, window, cx| {
                let weak = entity.downgrade();
                let this = entity.read(cx);
                let snap = this.model.snapshot();
                range
                    .map(|index| {
                        let Some(entry) = snap.entries.get(index).cloned() else {
                            return div().into_any_element();
                        };
                        let (bg_rgba, cb_bg_rgba) = row_bg_snapshot
                            .get(index)
                            .copied()
                            .unwrap_or((0, palette.checkbox_bg_rgba(entry.update_prompt)));
                        let is_active = this.model.is_entry_active(&entry.id);
                        let selectable = this.model.is_row_selectable(index);
                        let update_enabled = this.model.is_row_update_prompt_enabled(index);
                        let remove_enabled = this.model.is_row_remove_enabled(index);
                        let auth_action = this.model.row_auth_action(index);
                        let row_layout = compute_row_layout(row_width, auth_action.is_some());
                        let handles = this.row_focuses.get(&entry.id).map(|h| {
                            (
                                h.select.clone(),
                                h.update_prompt.clone(),
                                h.auth.clone(),
                                h.remove.clone(),
                            )
                        });
                        Self::render_row(
                            index,
                            entry,
                            bg_rgba,
                            cb_bg_rgba,
                            is_active,
                            selectable,
                            update_enabled,
                            remove_enabled,
                            auth_action,
                            this.model.is_row_auth_button_enabled(index),
                            row_layout,
                            palette,
                            locale,
                            index + 1 < entry_count,
                            handles,
                            window,
                            weak.clone(),
                        )
                    })
                    .collect::<Vec<AnyElement>>()
            })
            .w_full()
            .h_full()
            .track_scroll(&self.list_scroll)
            .into_any_element()
        };

        let notice_pair = self
            .model
            .effective_footer_notice()
            .map(|(text, is_err)| (SharedString::from(text.to_owned()), is_err));

        let dark = snap.theme.is_dark();
        let inner_h = if dlg.requires_card_scroll {
            dlg.content_height
        } else {
            dlg.card.height
        };

        div()
            .relative()
            .w(px(dlg.card.width))
            .h(px(inner_h))
            .flex_shrink_0()
            // Header title (`left: 24, top: 21, 21px DemiBold`)
            .child(
                div()
                    .absolute()
                    .left(px(layout::DIALOG_TITLE_X))
                    .top(px(layout::DIALOG_TITLE_Y))
                    .max_w(px(dlg.header_text_width))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(layout::DIALOG_TITLE_FONT_SIZE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(palette.primary_text_rgb))
                    .child(copy.title),
            )
            // Header subtitle (`left: 24, top: 53, 11px`)
            .child(
                div()
                    .absolute()
                    .left(px(layout::DIALOG_SUBTITLE_X))
                    .top(px(layout::DIALOG_SUBTITLE_Y))
                    .max_w(px(dlg.header_text_width))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(layout::DIALOG_SUBTITLE_FONT_SIZE))
                    .text_color(rgb(palette.secondary_text_rgb))
                    .child(copy.subtitle),
            )
            // Optional Reconnect UiButton (`SettingsPage.qml:1444-1452`)
            .when_some(
                reconnect_visible.then_some(dlg.reconnect_button).flatten(),
                |d, rec_rect| {
                    let rec_w = (rec_rect.width * frame.reconnect.scale).max(0.0);
                    let rec_h = (rec_rect.height * frame.reconnect.scale).max(0.0);
                    let dx = (rec_rect.width - rec_w) * 0.5;
                    let dy = (rec_rect.height - rec_h) * 0.5;
                    d.child(
                        div()
                            .id("lf-source-reconnect-btn")
                            .role(Role::Button)
                            .track_focus(&self.reconnect_focus)
                            .when(reconnect_enabled, |b| b.tab_index(0).cursor_pointer())
                            .when(!reconnect_enabled, |b| {
                                b.opacity(layout::UI_BUTTON_DISABLED_OPACITY)
                                    .cursor_default()
                                    .tooltip(build_tooltip(copy.reconnect_unavailable))
                            })
                            .absolute()
                            .left(px(rec_rect.x + dx))
                            .top(px(rec_rect.y + dy))
                            .w(px(rec_w))
                            .h(px(rec_h))
                            .px(px(layout::UI_BUTTON_PAD_X + 2.0))
                            .rounded_full()
                            .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
                            .shadow(vec![meliora_ui_core::glass::pill_shadow(dark)])
                            .bg(meliora_ui_core::glass::pill_tint(dark, false))
                            .border(px(if reconnect_focused { 2.0 } else { 1.0 }))
                            .border_color(if reconnect_focused {
                                rgba((palette.accent_rgb << 8) | 0xFF)
                            } else {
                                meliora_ui_core::glass::rim_border(dark)
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_hover(cx.listener(|this, yes: &bool, _, cx| {
                                this.motion.set_reconnect_pointer(*yes, false);
                                cx.notify();
                            }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.motion.set_reconnect_pointer(true, true);
                                    cx.notify();
                                }),
                            )
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.motion.set_reconnect_pointer(true, false);
                                    cx.notify();
                                }),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.handle_reconnect(window, cx);
                            }))
                            .child(
                                div()
                                    .whitespace_nowrap()
                                    .text_size(px(layout::UI_BUTTON_FONT_SIZE))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(palette.primary_text_rgb))
                                    .child(copy.reconnect),
                            ),
                    )
                },
            )
            // Close button (`right: 20, top: 18, 34x34, r: 17`)
            .child(
                div()
                    .id("lf-source-close-btn")
                    .role(Role::Button)
                    .track_focus(&self.close_focus)
                    .tab_index(0)
                    .cursor_pointer()
                    .tooltip(build_tooltip(copy.close_label))
                    .absolute()
                    .left(px(dlg.close_button.x))
                    .top(px(dlg.close_button.y))
                    .w(px(dlg.close_button.width))
                    .h(px(dlg.close_button.height))
                    .rounded_full()
                    .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
                    .shadow(vec![meliora_ui_core::glass::pill_shadow(dark)])
                    .bg(if frame.close_hovered {
                        meliora_ui_core::glass::pill_hover_tint(dark, false)
                    } else {
                        meliora_ui_core::glass::pill_tint(dark, false)
                    })
                    .border_1()
                    .border_color(if close_focused {
                        rgb(palette.accent_rgb).into()
                    } else {
                        meliora_ui_core::glass::rim_border(dark)
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_hover(cx.listener(|this, yes: &bool, _, cx| {
                        this.motion.set_close_hovered(*yes);
                        cx.notify();
                    }))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.handle_close(window, cx);
                    }))
                    .child(
                        meliora_ui_core::components::icons::icon(
                            meliora_ui_core::components::icons::LISTENFREE_CLOSE,
                        )
                        .size(px(14.0))
                        .text_color(rgb(palette.primary_text_rgb)),
                    ),
            )
            // List surface (`left: 24, right: 24, top: 84, h: 250, r: 16`)
            .child(
                div()
                    .id("lf-source-list-surface")
                    .role(Role::Group)
                    .absolute()
                    .left(px(dlg.list_surface.x))
                    .top(px(dlg.list_surface.y))
                    .w(px(dlg.list_surface.width))
                    .h(px(dlg.list_surface.height))
                    .p(px(layout::LIST_INNER_MARGIN - layout::LIST_SURFACE_BORDER_WIDTH))
                    .rounded(px(16.0))
                    .bg(if dark {
                        rgba(0x10161e_58)
                    } else {
                        rgba(0xffffff_68)
                    })
                    .border_1()
                    .border_color(if dark {
                        rgba(0xffffff_1c)
                    } else {
                        rgba(0x1c2630_14)
                    })
                    .overflow_hidden()
                    .child(list_body),
            )
            // Import section label (`left: 25, top: list.bottom + 18`)
            .child(
                div()
                    .absolute()
                    .left(px(dlg.import_label_x))
                    .top(px(dlg.import_label_y))
                    .text_size(px(layout::IMPORT_LABEL_FONT_SIZE))
                    .text_color(rgb(palette.secondary_text_rgb))
                    .child(copy.import_section),
            )
            // 1. URL field (`SettingsPage.qml:1587-1623`)
            .child(
                div()
                    .id("lf-source-url-field")
                    .absolute()
                    .left(px(dlg.url_field.x))
                    .top(px(dlg.url_field.y))
                    .w(px(dlg.url_field.width))
                    .h(px(dlg.url_field.height))
                    .px(px(layout::IMPORT_FIELD_PAD_X + 2.0))
                    .rounded_full()
                    .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
                    .bg(if dark {
                        rgba(0xffffff_14)
                    } else {
                        rgba(0xffffff_82)
                    })
                    .border(px(if url_focused {
                        layout::IMPORT_FIELD_FOCUS_BORDER_WIDTH
                    } else {
                        layout::IMPORT_FIELD_BORDER_WIDTH
                    }))
                    .border_color(if url_focused {
                        rgb(palette.accent_rgb).into()
                    } else {
                        meliora_ui_core::glass::rim_border(dark)
                    })
                    .when(!url_enabled, |d| {
                        d.opacity(layout::IMPORT_BUTTON_DISABLED_OPACITY)
                            .tooltip(build_tooltip(copy.online_import_unavailable))
                    })
                    .flex()
                    .items_center()
                    .text_size(px(layout::IMPORT_FIELD_FONT_SIZE))
                    .text_color(rgb(palette.primary_text_rgb))
                    .child(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .when(url_enabled, |d| d.child(self.url_input.clone()))
                            .when(!url_enabled, |d| {
                                d.whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_color(rgb(palette.secondary_text_rgb))
                                    .child(copy.url_placeholder)
                            }),
                    ),
            )
            // 2. Online import button (`SettingsPage.qml:1625-1649`)
            .child(
                div()
                    .id("lf-source-online-import-btn")
                    .role(Role::Button)
                    .track_focus(&self.online_import_focus)
                    .when(online_enabled, |b| b.tab_index(0).cursor_pointer())
                    .when(!online_enabled, |b| {
                        b.opacity(layout::IMPORT_BUTTON_DISABLED_OPACITY)
                            .cursor_default()
                            .when(!snap.capabilities.online_import, |t| {
                                t.tooltip(build_tooltip(copy.online_import_unavailable))
                            })
                    })
                    .absolute()
                    .left(px(dlg.online_import_button.x))
                    .top(px(dlg.online_import_button.y))
                    .w(px(dlg.online_import_button.width))
                    .h(px(dlg.online_import_button.height))
                    .rounded_full()
                    .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
                    .shadow(vec![meliora_ui_core::glass::pill_shadow(dark)])
                    .bg(if frame.online_hovered && online_enabled {
                        meliora_ui_core::glass::pill_hover_tint(dark, false)
                    } else {
                        meliora_ui_core::glass::pill_tint(dark, false)
                    })
                    .border(px(if online_focused { 2.0 } else { 1.0 }))
                    .border_color(if online_focused {
                        rgb(palette.accent_rgb).into()
                    } else {
                        let _ = online_border_rgb;
                        meliora_ui_core::glass::rim_border(dark)
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_hover(cx.listener(|this, yes: &bool, _, cx| {
                        this.motion.set_online_hovered(*yes);
                        cx.notify();
                    }))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.handle_online_import(window, cx);
                    }))
                    .child(
                        div()
                            .whitespace_nowrap()
                            .text_size(px(layout::IMPORT_BUTTON_FONT_SIZE))
                            .text_color(rgb(online_text_rgb))
                            .child(copy.online_import),
                    ),
            )
            // 3. Local import button (`SettingsPage.qml:1651-1666`)
            .child(
                div()
                    .id("lf-source-local-import-btn")
                    .role(Role::Button)
                    .track_focus(&self.local_import_focus)
                    .when(local_enabled, |b| b.tab_index(0).cursor_pointer())
                    .when(!local_enabled, |b| {
                        b.opacity(layout::IMPORT_BUTTON_DISABLED_OPACITY)
                            .cursor_default()
                            .when(!snap.capabilities.local_import, |t| {
                                t.tooltip(build_tooltip(copy.local_import_unavailable))
                            })
                    })
                    .absolute()
                    .left(px(dlg.local_import_button.x))
                    .top(px(dlg.local_import_button.y))
                    .w(px(dlg.local_import_button.width))
                    .h(px(dlg.local_import_button.height))
                    .rounded_full()
                    .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
                    .shadow(vec![meliora_ui_core::glass::pill_shadow(dark)])
                    .bg(if frame.local_hovered && local_enabled {
                        meliora_ui_core::glass::pill_hover_tint(dark, false)
                    } else {
                        meliora_ui_core::glass::pill_tint(dark, false)
                    })
                    .border(px(if local_focused { 2.0 } else { 1.0 }))
                    .border_color(if local_focused {
                        rgb(palette.accent_rgb).into()
                    } else {
                        let _ = local_border_rgb;
                        meliora_ui_core::glass::rim_border(dark)
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_hover(cx.listener(|this, yes: &bool, _, cx| {
                        this.motion.set_local_hovered(*yes);
                        cx.notify();
                    }))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.handle_local_import(window, cx);
                    }))
                    .child(
                        div()
                            .whitespace_nowrap()
                            .text_size(px(layout::IMPORT_BUTTON_FONT_SIZE))
                            .text_color(rgb(local_text_rgb))
                            .child(copy.local_import),
                    ),
            )
            // Optional single-line notice / error / selection_invalid strip.
            .when_some(
                notice_pair.zip(dlg.footer_notice),
                |d, ((text, is_error), rect)| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(rect.x))
                            .top(px(rect.y))
                            .w(px(rect.width))
                            .h(px(rect.height))
                            .flex()
                            .items_center()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(layout::FOOTER_NOTICE_FONT_SIZE))
                            .text_color(rgb(if is_error {
                                palette.error_text_rgb
                            } else {
                                palette.secondary_text_rgb
                            }))
                            .child(text),
                    )
                },
            )
            .into_any_element()
    }
}

impl Render for ListenFreeSourceManager {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now_ms = self.now_ms();
        let host_reduced = reduced_motion_enabled(cx);
        let frame = self.motion.advance(now_ms, &self.model, host_reduced);

        if frame.animating {
            window.request_animation_frame();
        }

        if self.model.is_open() {
            if let Some(modal_active) = cx.try_global::<ModalActive>() {
                modal_active.mark(window.window_handle().window_id());
            }
            if self.model.take_pending_open_focus() {
                let focus = self.dialog_focus.clone();
                let pal = SourceManagerPalette::for_theme(self.model.snapshot().theme.is_dark());
                let muted = palette::IntoColor::into_color(rgb(pal.secondary_text_rgb));
                self.url_input.update(cx, |input, cx| {
                    input.set_placeholder_contrast(muted, muted, cx);
                });
                window.defer(cx, move |window, cx| {
                    focus.focus(window, cx);
                });
            }
        } else if self.model.take_pending_return_focus() {
            if let Some(ret) = self.return_focus.clone() {
                window.defer(cx, move |window, cx| {
                    ret.focus(window, cx);
                });
            }
        }

        if !frame.dialog.visible {
            return div().into_any_element();
        }

        let vw = f32::from(window.viewport_size().width);
        let vh = f32::from(window.viewport_size().height);
        let is_open = self.model.is_open();
        let palette = SourceManagerPalette::for_theme(self.model.snapshot().theme.is_dark());
        let has_notice = self.model.effective_footer_notice().is_some();
        let dlg = compute_dialog_layout(vw, vh, self.model.is_reconnect_visible(), has_notice);
        let scaled_w = (dlg.card.width * frame.dialog.scale).max(0.0);
        let scaled_h = (dlg.card.height * frame.dialog.scale).max(0.0);
        let overlay_radius = self.model.snapshot().overlay_corner_radius;

        let inner = self.build_card_inner(dlg, palette, &frame, window, cx);

        let card = div()
            .id("lf-source-manager-card")
            .role(Role::Dialog)
            .occlude()
            .flex_shrink_0()
            .w(px(scaled_w))
            .h(px(scaled_h))
            .rounded(px(24.0))
            .overflow_hidden()
            // Shared GPU glass; dense controls retain a protective palette tint.
            .backdrop_filter(meliora_ui_core::glass::Material::Sheet.filters())
            .bg(meliora_ui_core::glass::Material::Sheet.tint(palette.card_opaque_rgba()))
            .border_1()
            .border_color(meliora_ui_core::glass::rim_border(self.model.snapshot().theme.is_dark()))
            .shadow_lg()
            .flex()
            .items_center()
            .justify_center()
            .when(is_open, |d| {
                d.track_focus(&self.dialog_focus)
                    .key_context("ListenFreeSourceManager")
                    .on_action(cx.listener(|this, _: &CloseModal, window, cx| {
                        this.handle_close(window, cx);
                        cx.stop_propagation();
                    }))
                    .on_action(cx.listener(|this, _: &CloseWindow, window, cx| {
                        this.handle_close(window, cx);
                        cx.stop_propagation();
                    }))
                    .on_action(cx.listener(|_, _: &PlayPause, _, cx| {
                        // Keep Space inside the dialog from toggling playback.
                        cx.stop_propagation();
                    }))
                    .on_action(cx.listener(|this, _: &Activate, window, cx| {
                        this.activate_focused(window, cx);
                        cx.stop_propagation();
                    }))
                    .on_key_down(cx.listener(Self::handle_key_down))
            })
            .on_any_mouse_down(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.motion.release_reconnect_press();
                    cx.notify();
                }),
            )
            .on_scroll_wheel(|_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .id("lf-source-manager-card-body")
                    .w(px(dlg.card.width))
                    .h(px(dlg.card.height))
                    .flex_shrink_0()
                    .when(dlg.requires_card_scroll, |d| {
                        d.overflow_y_scroll().track_scroll(&self.card_scroll)
                    })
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
                    .opacity(frame.dialog.opacity)
                    .flex()
                    .items_center()
                    .justify_center()
                    // Deliberately consume backdrop clicks (`SettingsPage.qml:1389-1391`).
                    .on_any_mouse_down(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.motion.release_reconnect_press();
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
