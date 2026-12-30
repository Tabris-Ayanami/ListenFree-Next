//! Controlled GPUI component for ListenFree's original `SettingsTransferDialog.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/components/SettingsTransferDialog.qml` (lines 1-80)
//! - `music_player_desktop/components/AlertDialog.qml` (lines 1-172)
//! - `music_player_desktop/components/SettingsCheckBox.qml` (lines 1-45)
//! - `music_player_desktop/components/UiButton.qml` (lines 13-45)
//! - `music_player_desktop/components/GlassSurface.qml` (lines 10-92)
//! - `music_player_desktop/components/AppTheme.qml` (lines 79-112)
//! - `music_player_desktop/pages/SettingsPage.qml` (lines 341-343, 396,
//!   1157-1169)
//! - `src/qmlbridge/settings_transfer.{h,cpp}`
//! - `music_player_desktop/translations/en_US.json`
//!
//! Integration boundaries & honest differences:
//! - **Controlled widget (no I/O, no parsing, no persistence)**: hosts inject
//!   [`TransferSnapshot`] and subscribe to [`TransferIntent`] via
//!   [`OriginalTransferDialog::set_on_intent`]. File dialogs, backup JSON
//!   parsing, allowlisted setting mutations, and category persistence are wired
//!   separately by Dot. Selection, errors, and open/close state update only via
//!   [`Self::sync_snapshot`] (except the original local empty-selection error
//!   and duplicate-confirm guard).
//! - **Global font inheritance**: no hardcoded font family (e.g. YaHei) is
//!   applied here; every text node inherits the active application font (#98).
//! - **Static surface (NOT final Liquid Glass)**: paints exact QML `cardStrong`
//!   RGB and attenuated `border` colors with `shadow_lg()`. The card is opaque until
//!   real backdrop sampling is available, preventing underlying text ghosts. No
//!   fabricated backdrop blur, refraction, or frosted-glass shaders.
//! - **Dark-mode checkbox contrast note**: `SettingsTransferDialog.qml:32`
//!   omitted `darkMode: AppTheme.darkMode` on `SettingsCheckBox`. This widget
//!   forwards `dark_mode` so unchecked boxes render `#46515a` in dark mode
//!   instead of bright `#f7f7f8`. White `"✓"` over dark `AppTheme.accent`
//!   (`#b5bdc5`, ~1.88:1) is preserved verbatim from QML and flagged for owner
//!   review rather than overridden silently.
//! - **Preview wrapping delta**: GPUI CE `Div` uses `.whitespace_normal()`
//!   plus vertical scrolling inside the fixed `180px` preview frame; exact
//!   QML `Text.WrapAnywhere` mid-token break-all is not exposed on `Div`.
//! - **Scale animation geometry**: GPUI CE `Div` does not expose a CSS-style
//!   transform scale, so the card smoothly scales its outer width/min-height
//!   (`0.96 <-> 1.0`, `210ms OutCubic`) while preserving inner `content_width`
//!   during the transition to avoid category column reflow jitter.
//! - **Accessibility roles**: uses verified GPUI roles (`Role::Dialog`,
//!   `Role::Group`, and `Role::Button` for checkboxes and action buttons).
//! - **Zero idle redraws**: `window.request_animation_frame()` is scheduled
//!   only while an open/close, checkbox color, or button transition is active.
//! - **Narrow viewport scrolling**: keeps exact `460px` card width for
//!   `viewport_width >= 460px`, wraps the `128px` category flow cleanly when
//!   narrower (down to `240px`), and enables overlay X/Y scrolling when the
//!   viewport is smaller than the card.

pub mod layout;
pub mod model;
#[cfg(test)]
mod tests;

use std::{rc::Rc, time::Instant};

use gpui::{
    AnyElement, App, ColorExt, Context, ElementId, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, ParentElement, Render, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Window, anchored, deferred, div, point,
    prelude::FluentBuilder, px, rgb, rgba,
};

use crate::ui::{
    components::modal::{CloseModal, ModalActive},
    global_actions::{CloseWindow, PlayPause},
    util::reduced_motion_enabled,
};

use self::{
    layout::{ColorTrack, DialogMotion, ScalarTrack, TransferPalette},
    model::{TransferDialogState, TransferIntent, TransferSnapshot, next_focus_index},
};

pub use self::model::{
    TransferCategory, TransferLocale, TransferMotionStyle, TransferOperation, TransferTheme,
};

/// Host callback invoked via `window.defer` whenever the user emits an intent.
pub type TransferIntentHandler = Rc<dyn Fn(TransferIntent, &mut Window, &mut App) + 'static>;

// Context-specific keyboard activation prevents Space from triggering PlayPause.
gpui::actions!(original_transfer_dialog, [Activate]);

struct CheckboxVisualState {
    id: String,
    focus: FocusHandle,
    hovered: bool,
    bg_track: ColorTrack,
}

pub(super) struct ButtonVisualState {
    pub(super) focus: FocusHandle,
    pub(super) hovered: bool,
    pub(super) pressed: bool,
    bg_track: ColorTrack,
    scale_track: ScalarTrack,
}

impl ButtonVisualState {
    pub(super) fn new(focus: FocusHandle, palette: TransferPalette) -> Self {
        Self {
            focus,
            hovered: false,
            pressed: false,
            bg_track: ColorTrack::settled(palette.action_surface_rgba),
            scale_track: ScalarTrack::settled(1.0),
        }
    }

    fn clear_pointer(&mut self) {
        self.hovered = false;
        self.pressed = false;
    }

    pub(super) fn advance(
        &mut self,
        enabled: bool,
        palette: TransferPalette,
        now_ms: f64,
        color_dur_ms: f32,
        scale_dur_ms: f32,
    ) -> (u32, f32, bool) {
        if !enabled {
            self.clear_pointer();
        }
        let target_bg = palette.button_bg_rgba(self.hovered, self.pressed);
        let target_scale = if self.pressed {
            layout::UI_BUTTON_PRESSED_SCALE
        } else {
            1.0
        };
        self.bg_track.retarget(target_bg, now_ms, color_dur_ms);
        self.scale_track
            .retarget(target_scale, now_ms, scale_dur_ms);
        let (bg, bg_anim) = self.bg_track.advance(now_ms, color_dur_ms);
        let (scale, sc_anim) = self.scale_track.advance(now_ms, scale_dur_ms);
        (bg, scale, bg_anim || sc_anim)
    }
}

/// Reusable controlled GPUI dialog implementing `SettingsTransferDialog.qml`.
pub struct OriginalTransferDialog {
    id: ElementId,
    state: TransferDialogState,
    dialog_focus: FocusHandle,
    checkboxes: Vec<CheckboxVisualState>,
    cancel_btn: ButtonVisualState,
    confirm_btn: ButtonVisualState,
    overlay_scroll: ScrollHandle,
    preview_scroll: ScrollHandle,
    dialog_motion: DialogMotion,
    origin_instant: Instant,
    pending_open_focus: bool,
    pending_preview_reset: bool,
    on_intent: Option<TransferIntentHandler>,
}

impl OriginalTransferDialog {
    pub fn new(snapshot: TransferSnapshot, cx: &mut Context<Self>) -> Self {
        let state = TransferDialogState::new(snapshot);
        let palette = TransferPalette::for_theme(state.snapshot().theme.is_dark());
        let open = state.is_open();
        let reduced = state.snapshot().reduced_motion;
        let style = state.snapshot().motion_style;

        let checkboxes = Self::build_checkboxes(&state, palette, &[], cx);
        let mut dialog_motion = DialogMotion::new_closed();
        dialog_motion.set_open(open, 0.0, reduced, style);

        Self {
            id: ElementId::Name(SharedString::from("settingsTransferDialog")),
            state,
            dialog_focus: cx.focus_handle(),
            checkboxes,
            cancel_btn: ButtonVisualState::new(cx.focus_handle(), palette),
            confirm_btn: ButtonVisualState::new(cx.focus_handle(), palette),
            overlay_scroll: ScrollHandle::new(),
            preview_scroll: ScrollHandle::new(),
            dialog_motion,
            origin_instant: Instant::now(),
            pending_open_focus: open,
            pending_preview_reset: open,
            on_intent: None,
        }
    }

    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn set_on_intent(&mut self, handler: TransferIntentHandler) {
        self.on_intent = Some(handler);
    }

    pub fn snapshot(&self) -> &TransferSnapshot {
        self.state.snapshot()
    }

    pub fn state(&self) -> &TransferDialogState {
        &self.state
    }

    pub fn is_open(&self) -> bool {
        self.state.is_open()
    }

    pub fn is_visible(&self) -> bool {
        self.state.is_open() || self.dialog_motion.is_visible()
    }

    /// Synchronizes host state; clears duplicate-confirm guard on substantive
    /// host updates or `busy: true -> false`, never on identical re-renders.
    pub fn sync_snapshot(&mut self, snapshot: TransferSnapshot, cx: &mut Context<Self>) {
        let prev_theme = self.state.snapshot().theme;
        let fx = self.state.sync_snapshot(snapshot);
        let palette = TransferPalette::for_theme(self.state.snapshot().theme.is_dark());
        let theme_changed = prev_theme != self.state.snapshot().theme;

        if fx.categories_changed || theme_changed {
            let old = std::mem::take(&mut self.checkboxes);
            self.checkboxes = Self::build_checkboxes(&self.state, palette, &old, cx);
        }
        if fx.opened_now {
            self.pending_open_focus = true;
            self.pending_preview_reset = true;
            self.cancel_btn.clear_pointer();
            self.confirm_btn.clear_pointer();
        }
        if fx.closed_now {
            self.pending_open_focus = false;
            self.cancel_btn.clear_pointer();
            self.confirm_btn.clear_pointer();
            for cb in &mut self.checkboxes {
                cb.hovered = false;
            }
        }
        if fx.preview_reset {
            self.pending_preview_reset = true;
        }
        if fx.state_changed {
            cx.notify();
        }
    }

    /// Releases the duplicate-confirm guard when a host cancels an operation
    /// without changing `busy` or any other snapshot field.
    pub fn clear_submit_guard(&mut self, cx: &mut Context<Self>) {
        if self.state.clear_submit_guard() {
            cx.notify();
        }
    }

    fn build_checkboxes(
        state: &TransferDialogState,
        palette: TransferPalette,
        previous: &[CheckboxVisualState],
        cx: &mut Context<Self>,
    ) -> Vec<CheckboxVisualState> {
        state
            .categories()
            .iter()
            .map(|cat| {
                let checked = state.is_selected(&cat.id);
                let existing = previous.iter().find(|item| item.id == cat.id);
                let focus = existing
                    .map(|item| item.focus.clone())
                    .unwrap_or_else(|| cx.focus_handle());
                let hovered = existing.is_some_and(|item| item.hovered);
                let bg = palette.checkbox_bg_rgba(checked);
                let bg_track = existing
                    .map(|item| item.bg_track)
                    .unwrap_or_else(|| ColorTrack::settled(bg));
                CheckboxVisualState {
                    id: cat.id.clone(),
                    focus,
                    hovered,
                    bg_track,
                }
            })
            .collect()
    }

    fn now_ms(&self) -> f64 {
        self.origin_instant.elapsed().as_secs_f64() * 1000.0
    }

    fn effective_reduced_motion(&self, cx: &App) -> bool {
        self.state.snapshot().reduced_motion || reduced_motion_enabled(cx)
    }

    fn emit_intent(&self, intent: TransferIntent, window: &mut Window, cx: &mut App) {
        if let Some(handler) = self.on_intent.clone() {
            window.defer(cx, move |window, cx| handler(intent, window, cx));
        }
    }

    fn request_toggle(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(intent) = self.state.request_toggle_category(id) {
            self.emit_intent(intent, window, cx);
        }
    }

    fn request_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (intent, changed) = self.state.request_confirm();
        if changed {
            cx.notify();
        }
        if let Some(intent) = intent {
            self.emit_intent(intent, window, cx);
        }
    }

    fn request_cancel(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(intent) = self.state.request_cancel() {
            self.emit_intent(intent, window, cx);
        }
    }

    fn clear_all_button_pressed(&mut self, cx: &mut Context<Self>) {
        let changed = self.cancel_btn.pressed || self.confirm_btn.pressed;
        self.cancel_btn.pressed = false;
        self.confirm_btn.pressed = false;
        if changed {
            cx.notify();
        }
    }

    fn cycle_focus(&self, backwards: bool, window: &mut Window, cx: &mut App) {
        let mut ring: Vec<FocusHandle> = Vec::with_capacity(self.checkboxes.len() + 2);
        if self.state.checkboxes_enabled() {
            for cb in &self.checkboxes {
                ring.push(cb.focus.clone());
            }
        }
        if self.state.cancel_enabled() {
            ring.push(self.cancel_btn.focus.clone());
        }
        if self.state.confirm_enabled() {
            ring.push(self.confirm_btn.focus.clone());
        }
        let current = ring.iter().position(|handle| handle.is_focused(window));
        if let Some(next_idx) = next_focus_index(current, ring.len(), backwards) {
            ring[next_idx].focus(window, cx);
        }
    }

    fn handle_dialog_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.state.is_open() {
            return;
        }
        let key = ev.keystroke.key.as_str();
        let mods = &ev.keystroke.modifiers;
        let plain = !mods.control && !mods.alt && !mods.platform;

        if key.eq_ignore_ascii_case("tab") && plain {
            window.prevent_default();
            cx.stop_propagation();
            self.cycle_focus(mods.shift, window, cx);
        } else if key.eq_ignore_ascii_case("escape") && plain && !mods.shift {
            window.prevent_default();
            cx.stop_propagation();
            self.request_cancel(window, cx);
        } else if is_enter_key(key) && plain && !mods.shift {
            window.prevent_default();
            cx.stop_propagation();
            self.request_confirm(window, cx);
        } else if is_space_key(key) && plain && !mods.shift {
            // Swallow Space on the dialog surface so it never toggles playback.
            window.prevent_default();
            cx.stop_propagation();
        }
    }

    fn render_categories(
        &mut self,
        inner_width: f32,
        palette: TransferPalette,
        now_ms: f64,
        checkbox_color_dur_ms: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, bool) {
        let enabled = self.state.checkboxes_enabled();
        let item_w = layout::category_item_width(inner_width);
        let mut animating = false;
        let mut flow = div()
            .id("settings-transfer-categories")
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(layout::CATEGORY_FLOW_SPACING))
            .role(Role::Group);

        let categories = self.state.categories().to_vec();
        for (idx, cat) in categories.into_iter().enumerate() {
            let checked = self.state.is_selected(&cat.id);
            let target_bg = palette.checkbox_bg_rgba(checked);
            let Some(visual) = self.checkboxes.get_mut(idx) else {
                continue;
            };
            if !enabled {
                visual.hovered = false;
            }
            visual
                .bg_track
                .retarget(target_bg, now_ms, checkbox_color_dur_ms);
            let (bg_rgba, bg_anim) = visual.bg_track.advance(now_ms, checkbox_color_dur_ms);
            animating |= bg_anim;

            let focused = enabled && visual.focus.is_focused(window) && window.last_input_was_keyboard();
            let border_rgb = palette.checkbox_border_rgb(checked, focused);
            let border_w = if focused {
                layout::CHECKBOX_FOCUS_BORDER_WIDTH
            } else {
                layout::CHECKBOX_BORDER_WIDTH
            };
            let box_opacity = layout::checkbox_opacity(enabled, visual.hovered);
            let focus = visual.focus.clone();
            let toggle_id = cat.id.clone();
            let toggle_id_click = toggle_id.clone();
            let toggle_id_act = toggle_id.clone();
            let toggle_id_pp = toggle_id.clone();
            let toggle_id_key = toggle_id.clone();
            let label = SharedString::from(cat.name);

            let row = div()
                .id(("settings-transfer-cat", idx))
                .w(px(item_w))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(layout::CATEGORY_ITEM_SPACING))
                .role(Role::Button)
                .track_focus(&focus)
                .key_context("OriginalTransferDialogControl")
                .when(enabled, |d| d.tab_index(0).cursor_pointer())
                .when(enabled, |d| {
                    d.on_hover(cx.listener(move |this, yes: &bool, _, cx| {
                        if let Some(cb) = this.checkboxes.get_mut(idx)
                            && cb.hovered != *yes
                        {
                            cb.hovered = *yes;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(cb) = this.checkboxes.get(idx) {
                            cb.focus.focus(window, cx);
                        }
                        this.request_toggle(&toggle_id_click, window, cx);
                    }))
                    .on_action(cx.listener(move |this, _: &Activate, window, cx| {
                        this.request_toggle(&toggle_id_act, window, cx);
                        cx.stop_propagation();
                    }))
                    .on_action(cx.listener(move |this, _: &PlayPause, window, cx| {
                        this.request_toggle(&toggle_id_pp, window, cx);
                        cx.stop_propagation();
                    }))
                    .on_key_down(cx.listener(
                        move |this, ev: &KeyDownEvent, window, cx| {
                            let key = ev.keystroke.key.as_str();
                            let mods = &ev.keystroke.modifiers;
                            let plain = !mods.control && !mods.alt && !mods.platform;
                            if key.eq_ignore_ascii_case("tab") && plain {
                                window.prevent_default();
                                cx.stop_propagation();
                                this.cycle_focus(mods.shift, window, cx);
                            } else if (is_space_key(key) || is_enter_key(key))
                                && plain
                                && !mods.shift
                            {
                                window.prevent_default();
                                cx.stop_propagation();
                                this.request_toggle(&toggle_id_key, window, cx);
                            }
                        },
                    ))
                })
                .child(
                    div()
                        .size(px(layout::CHECKBOX_SIZE))
                        .flex_shrink_0()
                        .rounded(px(layout::CHECKBOX_RADIUS))
                        .bg(rgba(bg_rgba))
                        .border(px(border_w))
                        .border_color(rgb(border_rgb))
                        .opacity(box_opacity)
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(checked, |d| {
                            d.child(
                                div()
                                    .text_size(px(layout::CHECKBOX_CHECK_FONT_SIZE))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(palette.check_glyph_rgb))
                                    .child(layout::CHECKBOX_CHECK_TEXT),
                            )
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .text_size(px(layout::CATEGORY_LABEL_FONT_SIZE))
                        .text_color(rgb(palette.text_primary_rgb))
                        .when(!enabled, |d| d.opacity(layout::CHECKBOX_OPACITY_DISABLED))
                        .child(label),
                );

            flow = flow.child(row);
        }

        (flow.into_any_element(), animating)
    }

    fn render_action_button(
        id: &'static str,
        label: SharedString,
        emphasized: bool,
        enabled: bool,
        focus: FocusHandle,
        focused: bool,
        bg_rgba: u32,
        scale: f32,
        palette: TransferPalette,
        is_confirm: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dark = palette.text_primary_rgb > 0x80_80_80;
        let accent = cx.global::<crate::ui::theme::Theme>().button_primary;
        let accent_text = cx.global::<crate::ui::theme::Theme>().button_primary_text;
        let _ = bg_rgba;
        let border_w = if focused {
            layout::CHECKBOX_FOCUS_BORDER_WIDTH
        } else {
            layout::UI_BUTTON_BORDER_WIDTH
        };
        let border_color = if focused {
            rgb(palette.accent_rgb).into()
        } else if emphasized {
            rgba(0xffffff_48)
        } else {
            meliora_ui_core::glass::rim_border(dark)
        };

        div()
            .id(id)
            .min_w(px(layout::UI_BUTTON_MIN_WIDTH * scale))
            .h(px(layout::UI_BUTTON_HEIGHT * scale))
            .px(px(layout::UI_BUTTON_PAD_X + 4.0))
            .rounded_full()
            .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
            .shadow(vec![meliora_ui_core::glass::pill_shadow(dark)])
            .bg(if emphasized {
                accent.opacity(if dark { 0.82 } else { 0.90 })
            } else {
                meliora_ui_core::glass::pill_tint(dark, false)
            })
            .border(px(border_w))
            .border_color(border_color)
            .flex()
            .items_center()
            .justify_center()
            .role(Role::Button)
            .track_focus(&focus)
            .key_context("OriginalTransferDialogControl")
            .when(!enabled, |d| d.opacity(layout::UI_BUTTON_DISABLED_OPACITY))
            .when(enabled, |d| {
                d.tab_index(0)
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, yes: &bool, _, cx| {
                        let btn = if is_confirm {
                            &mut this.confirm_btn
                        } else {
                            &mut this.cancel_btn
                        };
                        if btn.hovered != *yes {
                            btn.hovered = *yes;
                            if !*yes {
                                btn.pressed = false;
                            }
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            let btn = if is_confirm {
                                &mut this.confirm_btn
                            } else {
                                &mut this.cancel_btn
                            };
                            if !btn.pressed {
                                btn.pressed = true;
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            let btn = if is_confirm {
                                &mut this.confirm_btn
                            } else {
                                &mut this.cancel_btn
                            };
                            if btn.pressed {
                                btn.pressed = false;
                                cx.notify();
                            }
                        }),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if is_confirm {
                            this.request_confirm(window, cx);
                        } else {
                            this.request_cancel(window, cx);
                        }
                    }))
                    .on_action(cx.listener(move |this, _: &Activate, window, cx| {
                        if is_confirm {
                            this.request_confirm(window, cx);
                        } else {
                            this.request_cancel(window, cx);
                        }
                        cx.stop_propagation();
                    }))
                    .on_action(cx.listener(move |this, _: &PlayPause, window, cx| {
                        if is_confirm {
                            this.request_confirm(window, cx);
                        } else {
                            this.request_cancel(window, cx);
                        }
                        cx.stop_propagation();
                    }))
                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                        let key = ev.keystroke.key.as_str();
                        let mods = &ev.keystroke.modifiers;
                        let plain = !mods.control && !mods.alt && !mods.platform;
                        if key.eq_ignore_ascii_case("tab") && plain {
                            window.prevent_default();
                            cx.stop_propagation();
                            this.cycle_focus(mods.shift, window, cx);
                        } else if (is_space_key(key) || is_enter_key(key)) && plain && !mods.shift {
                            window.prevent_default();
                            cx.stop_propagation();
                            if is_confirm {
                                this.request_confirm(window, cx);
                            } else {
                                this.request_cancel(window, cx);
                            }
                        }
                    }))
            })
            .child(
                div()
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
                    .child(label),
            )
            .into_any_element()
    }
}

impl Render for OriginalTransferDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reduced = self.effective_reduced_motion(cx);
        let style = self.state.snapshot().motion_style;
        let now_ms = self.now_ms();
        self.dialog_motion
            .set_open(self.state.is_open(), now_ms, reduced, style);
        let frame = self.dialog_motion.advance(now_ms, reduced, style);

        if !frame.visible {
            self.pending_open_focus = false;
            return div().id(self.id.clone()).into_any_element();
        }

        let is_open = self.state.is_open();
        if is_open {
            if let Some(modal_active) = cx.try_global::<ModalActive>() {
                modal_active.mark(window.window_handle().window_id());
            }
            if self.pending_open_focus {
                self.pending_open_focus = false;
                let focus = self.dialog_focus.clone();
                window.defer(cx, move |window, cx| {
                    focus.focus(window, cx);
                });
            }
        }
        if self.pending_preview_reset {
            self.pending_preview_reset = false;
            self.preview_scroll.set_offset(point(px(0.0), px(0.0)));
        }

        let palette = TransferPalette::for_theme(self.state.snapshot().theme.is_dark());
        let cb_color_dur =
            layout::effective_duration_ms(layout::CHECKBOX_COLOR_ANIM_MS, reduced, style);
        let btn_color_dur =
            layout::effective_duration_ms(layout::UI_BUTTON_COLOR_ANIM_MS, reduced, style);
        let btn_scale_dur =
            layout::effective_duration_ms(layout::UI_BUTTON_SCALE_ANIM_MS, reduced, style);

        let vp = window.viewport_size();
        let vw: f32 = vp.width.into();
        let vh: f32 = vp.height.into();
        let base_card_w = layout::dialog_card_width(vw);
        let base_content_w = layout::dialog_content_width(base_card_w);
        let card_w = base_card_w * frame.scale;
        let card_min_h = layout::DIALOG_CARD_MIN_HEIGHT * frame.scale;
        // Adjust padding proportionally while scaling so inner category flow keeps
        // exact 3-column geometry without mid-animation wrap jitter.
        let card_inner_pad =
            ((card_w - base_content_w) * 0.5 - layout::DIALOG_CARD_BORDER_WIDTH).max(0.0);

        let (categories_el, cb_anim) =
            self.render_categories(base_content_w, palette, now_ms, cb_color_dur, window, cx);

        let cancel_enabled = self.state.cancel_enabled();
        let confirm_enabled = self.state.confirm_enabled();
        let (cancel_bg, cancel_scale, cancel_anim) = self.cancel_btn.advance(
            cancel_enabled,
            palette,
            now_ms,
            btn_color_dur,
            btn_scale_dur,
        );
        let (confirm_bg, confirm_scale, confirm_anim) = self.confirm_btn.advance(
            confirm_enabled,
            palette,
            now_ms,
            btn_color_dur,
            btn_scale_dur,
        );
        if frame.animating || cb_anim || cancel_anim || confirm_anim {
            window.request_animation_frame();
        }

        let kbd = window.last_input_was_keyboard();
        let cancel_focused = cancel_enabled && self.cancel_btn.focus.is_focused(window) && kbd;
        let confirm_focused = confirm_enabled && self.confirm_btn.focus.is_focused(window) && kbd;
        let cancel_focus = self.cancel_btn.focus.clone();
        let confirm_focus = self.confirm_btn.focus.clone();
        let cancel_label = SharedString::from(self.state.secondary_label());
        let confirm_label = SharedString::from(self.state.primary_label());
        let title_text = SharedString::from(self.state.title());
        let message_text = SharedString::from(self.state.active_message().to_owned());
        let shows_preview = self.state.operation().shows_preview();
        let preview_text = SharedString::from(self.state.preview_text().to_owned());
        let overlay_radius = self.state.snapshot().overlay_corner_radius;

        let cancel_el = Self::render_action_button(
            "settings-transfer-cancel",
            cancel_label,
            false,
            cancel_enabled,
            cancel_focus,
            cancel_focused,
            cancel_bg,
            cancel_scale,
            palette,
            false,
            cx,
        );
        let confirm_el = Self::render_action_button(
            "settings-transfer-confirm",
            confirm_label,
            true,
            confirm_enabled,
            confirm_focus,
            confirm_focused,
            confirm_bg,
            confirm_scale,
            palette,
            true,
            cx,
        );

        let mut content_col = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(layout::CONTENT_COLUMN_SPACING))
            .child(categories_el);

        if shows_preview {
            let dark = self.state.snapshot().theme.is_dark();
            content_col = content_col.child(
                div()
                    .id("settings-transfer-preview")
                    .w_full()
                    .h(px(layout::PREVIEW_HEIGHT_IMPORT))
                    .rounded(px(14.0))
                    .p(px(10.0))
                    .bg(if dark { rgba(0x10161e_54) } else { rgba(0xffffff_6a) })
                    .border_1()
                    .border_color(if dark { rgba(0xffffff_18) } else { rgba(0x1c2630_12) })
                    .overflow_y_scroll()
                    .overflow_x_hidden()
                    .track_scroll(&self.preview_scroll)
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .whitespace_normal()
                            .text_left()
                            .text_size(px(layout::PREVIEW_FONT_SIZE))
                            .text_color(rgb(palette.text_secondary_rgb))
                            .child(preview_text),
                    ),
            );
        }

        let card = div()
            .id("settings-transfer-dialog-card")
            .occlude()
            .m_auto()
            .flex_shrink_0()
            .w(px(card_w))
            .min_h(px(card_min_h))
            .p(px(card_inner_pad))
            .rounded(px(24.0))
            .overflow_hidden()
            .backdrop_filter(meliora_ui_core::glass::Material::Sheet.filters())
            .bg(meliora_ui_core::glass::Material::Sheet.tint(palette.card_bg_rgba))
            .border_1()
            .border_color(meliora_ui_core::glass::rim_border(self.state.snapshot().theme.is_dark()))
            .shadow_lg()
            .role(Role::Dialog)
            .when(is_open, |d| {
                d.track_focus(&self.dialog_focus)
                    .key_context("OriginalTransferDialog")
                    .on_action(cx.listener(|this, _: &CloseModal, window, cx| {
                        this.request_cancel(window, cx);
                        cx.stop_propagation();
                    }))
                    .on_action(cx.listener(|this, _: &CloseWindow, window, cx| {
                        this.request_cancel(window, cx);
                        cx.stop_propagation();
                    }))
                    .on_key_down(cx.listener(Self::handle_dialog_key_down))
            })
            .on_any_mouse_down(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.clear_all_button_pressed(cx);
                }),
            )
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .w(px(base_content_w))
                    .flex()
                    .flex_col()
                    .gap(px(layout::DIALOG_CONTENT_SPACING))
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .whitespace_normal()
                            .text_size(px(layout::TITLE_FONT_SIZE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.text_primary_rgb))
                            .child(title_text),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .whitespace_normal()
                            .text_size(px(layout::MESSAGE_FONT_SIZE))
                            .line_height(px(layout::MESSAGE_LINE_HEIGHT))
                            .text_color(rgb(palette.text_secondary_rgb))
                            .child(message_text),
                    )
                    .child(content_col)
                    .child(div().h(px(layout::BUTTON_TOP_SPACER)))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .gap(px(layout::BUTTON_SPACING))
                            .child(cancel_el)
                            .child(confirm_el),
                    ),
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
                    .overflow_y_scroll()
                    .overflow_x_scroll()
                    .track_scroll(&self.overlay_scroll)
                    .flex()
                    .flex_col()
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.clear_all_button_pressed(cx);
                        }),
                    )
                    .when(is_open, |d| {
                        d.on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                this.request_cancel(window, cx);
                            }),
                        )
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
