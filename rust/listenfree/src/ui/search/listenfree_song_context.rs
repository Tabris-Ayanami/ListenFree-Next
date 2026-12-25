//! Controlled GPUI product component for ListenFree's original `SongContextMenu`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/components/SongContextMenu.qml` (lines 1-34)
//! - `music_player_desktop/components/ContextMenu.qml` (lines 42-192)
//! - `music_player_desktop/components/SongTable.qml` (lines 352-357, 447-457)
//! - `music_player_desktop/components/SongRow.qml` (line 577)
//! - `music_player_desktop/components/GlassSurface.qml` (lines 10-29)
//! - `music_player_desktop/components/AppTheme.qml` (lines 56, 80-86, 99, 101, 103, 108-109)
//! - `music_player_desktop/AppShell.qml` (lines 667-690)
//! - `music_player_desktop/translations/en_US.json` & `en_US.tsv`
//!
//! Integration boundaries & honest differences:
//! - **Controlled widget (no playback, download, file I/O, network, scripts, or accounts)**:
//!   Dot feeds an immutable `Arc<SongContextSnapshot>`, handles [`SongContextEvent`]
//!   callbacks, and performs real authorization & destructive confirmation dialogs
//!   (`AppShell.qml:686-690`). UI capabilities default to disabled (fail-closed) and
//!   cannot authorize backend side effects on their own.
//! - **Privacy & logs**: target metadata stores only structured `provider`, `track_id`,
//!   `row_index`, `generation`, and boolean local/radio flags — never raw file paths,
//!   media URLs, credentials, or user data. No track data is logged.
//! - **Material / Glass**: renders exact QML `cardStrong` opaque RGB fallback
//!   (`| 0xff`), `1px` `border` edge, and `shadowOpacity: 0.16` `BoxShadow` until
//!   the shared GPU backdrop sampling / liquid glass layer is wired. Does not fake
//!   refraction shaders.
//! - **Global font inheritance**: no hardcoded font family is applied so every row
//!   inherits the active application font (#98).
//! - **Accessibility roles**: uses verified GPUI roles (`Role::Menu` on the popup
//!   container as in `meliora-ui-core/src/components/context.rs:118`, and
//!   `Role::Button` on each menu entry row since `Role::MenuItem` is not used in
//!   the current workspace snapshot).
//! - **Small-window safety clamp**: width stays strictly `218px` when
//!   `viewport_width >= 234px`; below `234px`, width shrinks to `max(0, width - 16)`
//!   so tiny windows never clip off the right edge. Short windows (`height < 382px`)
//!   clamp height to `max(0, height - 16)` and enable vertical scrolling inside the
//!   `6px`-padded column viewport.
//! - **Zero idle redraws**: `window.request_animation_frame()` is scheduled ONLY
//!   while the `120ms` enter or `100ms` exit opacity transition is active.
//! - **Verification status**: `layout.rs`, `model.rs`, and `tests.rs` are verified
//!   offline via `rustc --edition=2024 --test -D warnings`. Full GPUI crate
//!   compilation, Linux interactive runtime, and Windows x64 MSVC 165Hz checks
//!   must be executed in an environment with crates.io / locked dependencies.

pub mod layout;
pub mod model;
#[cfg(test)]
mod tests;

use std::{rc::Rc, sync::Arc, time::Instant};

use gpui::{
    App, BoxShadow, Context, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Window, anchored, deferred, div, point,
    prelude::FluentBuilder, px, rgb, rgba,
};

use crate::ui::{
    components::{context::CloseContextMenu, modal::{CloseModal, ModalActive}, tooltip::build_tooltip},
    util::reduced_motion_enabled,
};

pub use self::layout::{
    DEFAULT_CONTENT_HEIGHT, DEFAULT_POPUP_HEIGHT, DEFAULT_SEPARATORS, ENTER_DURATION_BASE_MS,
    EXIT_DURATION_BASE_MS, FONT_PIXEL_SIZE, INNER_PADDING, ITEM_RADIUS, ITEM_TEXT_MARGIN_X,
    MENU_ITEM_COUNT, MENU_WIDTH, MenuItemSlotLayout, MenuMotionConfig, MenuRect, OpacityTransition,
    POPUP_RADIUS, ROW_HEIGHT, SEPARATOR_HEIGHT, SEPARATOR_INSET_X, SEPARATOR_OFFSET_Y,
    SEPARATOR_THICKNESS, SongContextMenuLayout, SongContextPalette, VIEWPORT_MARGIN,
};
pub use self::model::{
    ActionCapability, DismissReason, MenuPoint, MenuViewport, OpenRejectedReason, ProviderId,
    ResolvedMenuItem, SnapshotSyncOutcome, SongContextCapabilities, SongContextCommand,
    SongContextEvent, SongContextLocale, SongContextModel, SongContextSnapshot, SongContextTarget,
    SongContextTheme, SongTrackFlags, SongTrackOrigin, TrackStableId, resolve_commands,
    resolve_menu_items,
};

/// Controlled callback cloned before deferred dispatch so hosts can safely
/// call `sync_snapshot` without re-entrant entity borrows.
pub type SongContextEventHandler = Rc<dyn Fn(SongContextEvent, &mut Window, &mut App) + 'static>;

/// Controlled GPUI view rendering ListenFree's original `SongContextMenu`.
pub struct ListenFreeSongContextMenu {
    id: ElementId,
    model: SongContextModel,
    menu_focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    scroll_handle: ScrollHandle,
    on_event: Option<SongContextEventHandler>,
    origin_instant: Instant,
}

impl ListenFreeSongContextMenu {
    pub fn new(snapshot: Arc<SongContextSnapshot>, cx: &mut Context<Self>) -> Self {
        let origin_instant = Instant::now();
        Self {
            id: ElementId::Name(SharedString::from("listenfree-song-context-menu")),
            model: SongContextModel::new_at(snapshot, 0.0),
            menu_focus: cx.focus_handle(),
            return_focus: None,
            scroll_handle: ScrollHandle::new(),
            on_event: None,
            origin_instant,
        }
    }

    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.menu_focus
    }

    /// Sets the invoking row/table focus handle to restore on Escape,
    /// dismissal, or action completion.
    pub fn set_return_focus_handle(&mut self, handle: Option<FocusHandle>) {
        self.return_focus = handle;
    }

    pub fn set_on_event(&mut self, handler: SongContextEventHandler) {
        self.on_event = Some(handler);
    }

    pub fn snapshot(&self) -> Arc<SongContextSnapshot> {
        self.model.snapshot().clone()
    }

    pub fn is_open(&self) -> bool {
        self.model.is_open()
    }

    pub fn resolved_items(&self) -> &[ResolvedMenuItem; MENU_ITEM_COUNT] {
        self.model.items()
    }

    /// Replaces the host snapshot. Generation mismatches fail closed and close
    /// any active menu; identical target/anchor/generation updates capabilities
    /// or theme in place without dropping scroll position.
    pub fn sync_snapshot(
        &mut self,
        next: Arc<SongContextSnapshot>,
        cx: &mut Context<Self>,
    ) -> SnapshotSyncOutcome {
        let now = self.now_ms();
        let outcome = self.model.sync_snapshot(next, now);
        cx.notify();
        outcome
    }

    /// Imperatively opens or reopens the menu against the current snapshot
    /// generation (matching QML `contextMenu.openAt(x, y, data)`).
    pub fn open_at(
        &mut self,
        x: f32,
        y: f32,
        target: SongContextTarget,
        cx: &mut Context<Self>,
    ) -> Result<u64, OpenRejectedReason> {
        let now = self.now_ms();
        let res = self.model.open_at(MenuPoint::new(x, y), target, now);
        if res.is_ok() {
            cx.notify();
        }
        res
    }

    /// Imperatively closes the menu and emits `Dismissed` on the deferred queue.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_with_reason(DismissReason::ExplicitClose, window, cx);
    }

    fn now_ms(&self) -> f64 {
        self.origin_instant.elapsed().as_secs_f64() * 1000.0
    }

    fn emit_event(&self, event: SongContextEvent, window: &mut Window, cx: &mut App) {
        if let Some(handler) = self.on_event.clone() {
            window.defer(cx, move |window, cx| {
                handler(event, window, cx);
            });
        }
    }

    fn schedule_return_focus(&mut self, window: &mut Window, cx: &mut App) {
        if self.model.take_pending_return_focus()
            && let Some(handle) = self.return_focus.clone()
        {
            window.defer(cx, move |window, cx| {
                handle.focus(window, cx);
            });
        }
    }

    fn dismiss_with_reason(
        &mut self,
        reason: DismissReason,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.now_ms();
        let Some(event) = self.model.dismiss(reason, now) else {
            return;
        };
        // Queue focus restoration before the host event so a dialog opened by
        // the host cleanly takes focus afterwards.
        self.schedule_return_focus(window, cx);
        self.emit_event(event, window, cx);
        cx.notify();
    }

    fn activate_item(
        &mut self,
        index: usize,
        command: SongContextCommand,
        expected_target: &SongContextTarget,
        expected_open_token: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.now_ms();
        let Some(event) =
            self.model
                .activate_command(index, command, expected_target, expected_open_token, now)
        else {
            return;
        };
        self.schedule_return_focus(window, cx);
        self.emit_event(event, window, cx);
        cx.notify();
    }

    fn fallback_viewport(window: &Window) -> MenuViewport {
        let vp = window.viewport_size();
        MenuViewport::new(vp.width.into(), vp.height.into())
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.is_open() {
            return;
        }
        let key = ev.keystroke.key.as_str();
        let mods = &ev.keystroke.modifiers;
        let plain = !mods.control && !mods.alt && !mods.platform && !mods.shift;
        if !plain {
            return;
        }
        if key.eq_ignore_ascii_case("escape") {
            cx.stop_propagation();
            self.dismiss_with_reason(DismissReason::Escape, window, cx);
            return;
        }
        let menu_layout = self.model.compute_layout(Self::fallback_viewport(window));
        let current_scroll: f32 = (-self.scroll_handle.offset().y).into();
        self.model
            .set_scroll_y(current_scroll, menu_layout.max_scroll_y);

        match key {
            "down" => {
                cx.stop_propagation();
                if self.model.move_highlight(1, &menu_layout).is_some() {
                    cx.notify();
                }
            }
            "up" => {
                cx.stop_propagation();
                if self.model.move_highlight(-1, &menu_layout).is_some() {
                    cx.notify();
                }
            }
            "home" => {
                cx.stop_propagation();
                if self
                    .model
                    .select_edge_highlight(true, &menu_layout)
                    .is_some()
                {
                    cx.notify();
                }
            }
            "end" => {
                cx.stop_propagation();
                if self
                    .model
                    .select_edge_highlight(false, &menu_layout)
                    .is_some()
                {
                    cx.notify();
                }
            }
            "enter" | "return" | "space" | " " => {
                let now = self.now_ms();
                if let Some(event) = self.model.activate_highlighted(now) {
                    cx.stop_propagation();
                    self.schedule_return_focus(window, cx);
                    self.emit_event(event, window, cx);
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    fn render_popup_card(
        &self,
        menu_layout: &SongContextMenuLayout,
        palette: SongContextPalette,
        opacity: f32,
        is_open: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let active_target = self.model.active_target().cloned();
        let open_token = self.model.open_token();
        let highlighted = self.model.highlighted_index();
        let hovered = self.model.hovered_index();

        let mut column = div().w_full().flex().flex_col();

        for item in self.model.items().iter() {
            let idx = item.index;
            let command = item.command;
            let enabled = item.enabled && is_open;
            let destructive = item.destructive;
            let active_visual = is_open && (hovered == Some(idx) || highlighted == Some(idx));
            let text_rgb = palette.item_text_rgb(item.enabled, destructive);
            let bg_rgba = palette.item_bg_rgba(item.enabled, destructive, active_visual);
            let disabled_reason = item.disabled_reason.clone();
            let target_for_click = active_target.clone();

            let mut row = div()
                .id(ElementId::named_usize("lf-song-ctx-item", idx))
                .role(Role::Button)
                .flex_shrink_0()
                .w_full()
                .h(px(layout::ROW_HEIGHT))
                .px(px(layout::ITEM_TEXT_MARGIN_X))
                .rounded(px(layout::ITEM_RADIUS))
                .bg(rgba(bg_rgba))
                .flex()
                .items_center()
                .when(enabled, |d| {
                    d.cursor_pointer()
                        .on_hover(cx.listener(move |this, yes: &bool, _, cx| {
                            if *yes {
                                this.model.set_hovered(Some(idx));
                            } else if this.model.hovered_index() == Some(idx) {
                                this.model.set_hovered(None);
                            }
                            cx.notify();
                        }))
                        .when_some(target_for_click, |d, expected_target| {
                            d.on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.activate_item(
                                    idx,
                                    command,
                                    &expected_target,
                                    open_token,
                                    window,
                                    cx,
                                );
                            }))
                        })
                })
                .when(!item.enabled, |d| {
                    d.cursor_default().when_some(disabled_reason, |d, reason| {
                        d.tooltip(build_tooltip(SharedString::from(reason)))
                    })
                })
                .child(
                    div()
                        .w_full()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(layout::FONT_PIXEL_SIZE))
                        .text_color(rgb(text_rgb))
                        .child(item.label),
                );

            // Prevent disabled row hover from leaving a stale highlight on a previous row.
            if !item.enabled {
                row = row.on_hover(cx.listener(|this, yes: &bool, _, cx| {
                    if *yes && this.model.hovered_index().is_some() {
                        this.model.set_hovered(None);
                        cx.notify();
                    }
                }));
            }

            let mut slot = div().w_full().flex().flex_col();
            if item.separator_before {
                slot = slot.child(
                    div()
                        .w_full()
                        .h(px(layout::SEPARATOR_HEIGHT))
                        .flex_shrink_0()
                        .relative()
                        .child(
                            div()
                                .absolute()
                                .left(px(layout::SEPARATOR_INSET_X))
                                .right(px(layout::SEPARATOR_INSET_X))
                                .top(px(layout::SEPARATOR_OFFSET_Y))
                                .h(px(layout::SEPARATOR_THICKNESS))
                                .bg(rgba(palette.divider_rgba)),
                        ),
                );
            }
            column = column.child(slot.child(row));
        }

        // Separate the `6px` inset wrapper from the scrollable viewport so the
        // measured inner viewport height equals `popup.height - 12px` (`ContextMenu.qml:108-117`).
        let scroll_content = div().w_full().h_full().p(px(layout::INNER_PADDING)).child(
            div()
                .id("lf-song-ctx-scroll")
                .w_full()
                .h_full()
                .overflow_y_scroll()
                .overflow_x_hidden()
                .track_scroll(&self.scroll_handle)
                .child(column),
        );

        div()
            .id("lf-song-ctx-popup")
            .role(Role::Menu)
            .absolute()
            .left(px(menu_layout.popup.x))
            .top(px(menu_layout.popup.y))
            .w(px(menu_layout.popup.width))
            .h(px(menu_layout.popup.height))
            .opacity(opacity.clamp(0.0, 1.0))
            .rounded(px(layout::POPUP_RADIUS))
            // Opaque fallback prevents ghosted SongTable text until shared GPU glass is wired.
            .bg(rgba(palette.surface_fallback_rgba))
            .border_1()
            .border_color(rgba(palette.edge_rgba))
            .shadow(vec![BoxShadow {
                color: Hsla::new(0.0, 0.0, 0.0, palette.shadow_opacity),
                offset: point(px(0.0), px(palette.shadow_offset_y)),
                blur_radius: px(palette.shadow_blur_radius),
                spread_radius: px(0.0),
                inset: false,
            }])
            .overflow_hidden()
            .when(is_open, |card| {
                card.occlude()
                    .track_focus(&self.menu_focus)
                    .key_context("ListenFreeSongContextMenu")
                    .on_any_mouse_down(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                        this.dismiss_with_reason(DismissReason::OutsideClick, window, cx);
                    }))
                    .on_scroll_wheel(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_key_down(cx.listener(Self::handle_key_down))
                    .on_action(cx.listener(|this, _: &CloseContextMenu, window, cx| {
                        cx.stop_propagation();
                        this.dismiss_with_reason(DismissReason::Escape, window, cx);
                    }))
                    .on_action(cx.listener(|this, _: &CloseModal, window, cx| {
                        cx.stop_propagation();
                        this.dismiss_with_reason(DismissReason::Escape, window, cx);
                    }))
            })
            .child(scroll_content)
    }
}

impl Render for ListenFreeSongContextMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = self.now_ms();
        let host_reduced = reduced_motion_enabled(cx);
        let (opacity, animating) = self.model.tick_with_reduced_motion(now, host_reduced);

        if self.model.take_pending_focus_menu() && self.model.is_open() {
            let focus = self.menu_focus.clone();
            window.defer(cx, move |window, cx| {
                focus.focus(window, cx);
            });
        }
        self.schedule_return_focus(window, cx);

        if let Some(target_scroll_y) = self.model.take_pending_scroll_sync() {
            self.scroll_handle
                .set_offset(point(px(0.0), px(-target_scroll_y)));
        }

        if animating {
            window.request_animation_frame();
        }

        let is_open = self.model.is_open();
        // The application-level remappable Esc/back shortcut must yield to
        // this window's actual modal; other windows remain unaffected.
        if is_open {
            cx.global::<ModalActive>().mark(window.window_handle().window_id());
        }
        if !self.model.is_visible() {
            return div().into_any_element();
        }

        let snap = self.model.snapshot();
        let palette = SongContextPalette::resolve(snap.theme.dark_mode);
        let menu_layout = self.model.compute_layout(Self::fallback_viewport(window));
        let card = self.render_popup_card(&menu_layout, palette, opacity, is_open, cx);

        if is_open {
            // Modal transparent scrim (`dim: false`, `ContextMenu.qml:86-90`) consumes
            // outside clicks and wheel events without darkening the app window.
            anchored()
                .position(point(px(0.0), px(0.0)))
                .child(deferred(
                    div()
                        .id(self.id.clone())
                        .occlude()
                        .w(px(menu_layout.viewport_width))
                        .h(px(menu_layout.viewport_height))
                        .on_any_mouse_down(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.dismiss_with_reason(DismissReason::OutsideClick, window, cx);
                        }))
                        .on_scroll_wheel(|_, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_action(cx.listener(|this, _: &CloseContextMenu, window, cx| {
                            cx.stop_propagation();
                            this.dismiss_with_reason(DismissReason::Escape, window, cx);
                        }))
                        .on_action(cx.listener(|this, _: &CloseModal, window, cx| {
                            cx.stop_propagation();
                            this.dismiss_with_reason(DismissReason::Escape, window, cx);
                        }))
                        .child(div().relative().size_full().child(card)),
                ))
                .into_any_element()
        } else {
            // During exit opacity fade-out, stop capturing input so the list responds immediately.
            anchored()
                .position(point(px(0.0), px(0.0)))
                .child(deferred(
                    div()
                        .w(px(menu_layout.viewport_width))
                        .h(px(menu_layout.viewport_height))
                        .child(div().relative().size_full().child(card)),
                ))
                .into_any_element()
        }
    }
}
