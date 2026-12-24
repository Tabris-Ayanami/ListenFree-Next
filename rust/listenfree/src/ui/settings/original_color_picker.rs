//! Controlled GPUI component for ListenFree's original `ColorPickerPopup.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/components/ColorPickerPopup.qml` (lines 1-173)
//! - `music_player_desktop/pages/SettingsPage.qml` (lines 336-339, 356, 852)
//! - `music_player_desktop/components/AppTheme.qml` (lines 35-39, 76, 80-88,
//!   99-112)
//! - `music_player_desktop/components/RoundIconButton.qml` (lines 14-56)
//! - `music_player_desktop/components/IconGlyph.qml` (lines 1-20)
//! - `music_player_desktop/translations/en_US.json` (lines 36, 274, 408, 411,
//!   433, 437, 522)
//!
//! Integration boundaries & honest differences:
//! - **Controlled widget (no persistence, no AppShell color mutation)**: hosts
//!   inject [`ColorPickerSnapshot`] and subscribe to [`ColorPickerIntent`] via
//!   [`OriginalColorPicker::set_on_intent`]. `selected_color` updates only when
//!   the host confirms via [`Self::sync_snapshot`].
//! - **Background feature NOT wired here**: Dot connects `background.chooseColor`
//!   / `background.color` persistence and real AppShell background rendering.
//! - **Dark-mode close glyph contrast fix**: `ColorPickerPopup.qml:40` omitted
//!   `darkMode: AppTheme.darkMode` on `RoundIconButton`, leaving `#394149` over
//!   `#252b34`. This component applies `RoundIconButton.qml`'s own dark-mode
//!   glyph token (`#eef2f5`) so the close button remains legible in dark mode.
//! - **Close button scale motion**: scales the `28×28` button bounds around its
//!   center (`1.025` hover / `0.96` pressed over `AppTheme.duration(120)`)
//!   while keeping the reused owner SVG crisp (`!bundled:icons/listenfree-close.svg`).
//!   `window.request_animation_frame()` is scheduled ONLY while animating.
//! - **Numeric field alignment & live validators**: reuses `meliora_ui_core`'s
//!   `TextInput`, which lacks internal horizontal text centering (so RGB numeric
//!   fields align left instead of centered) and does not expose pre-keystroke
//!   validators. `HEX` enforces `maximumLength: 7` on change; both `HEX` and
//!   `RGB` strictly validate on Enter or focus loss and revert invalid or
//!   host-rejected text to the confirmed value.
//! - **Static surface (NOT final Liquid Glass)**: renders the exact QML colors,
//!   borders, gradients, and checkerboard without fabricating blur or refraction.
//! - **ModalActive coordination**: `ModalActive::mark` is private to
//!   `meliora-ui-core::components::modal`, so hosts should consult
//!   [`Self::is_open`] when suppressing unrelated global shortcuts.
//! - **Accessibility roles**: uses verified GPUI roles (`Role::Dialog`,
//!   `Role::Button`, `Role::Group`, and `TextInput`'s `Role::TextInput`).
//! - **Narrow viewport scrolling**: below `376×506`, horizontal and vertical
//!   scrollbars expose the full popup without reflowing its original geometry.
//! - **Verification status**: `model.rs` and `layout.rs` are verified
//!   standalone via `rustc --edition=2024 --test -D warnings`. Full GPUI
//!   workspace compilation and Windows visual checks require Dot's build
//!   environment because `static.rust-lang.org` DNS was unreachable here.

pub mod layout;
pub mod model;
#[cfg(test)]
mod tests;

use std::{rc::Rc, time::Instant};

use gpui::{
    AnyElement, App, BorderStyle, Bounds, Context, Corners, CursorStyle, DispatchPhase, Edges,
    Element, ElementId, Entity, FocusHandle, FontWeight, GlobalElementId, Hitbox, HitboxBehavior,
    InspectorElementId, InteractiveElement, IntoElement, KeyDownEvent, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Refineable, Render, Role,
    SharedString, StatefulInteractiveElement, Style, StyleRefinement, Styled, WeakEntity, Window,
    anchored, deferred, div, linear_color_stop, linear_gradient, point, prelude::FluentBuilder, px,
    quad, relative, rgb, rgba, size,
};

use crate::ui::{
    components::{
        icons::icon,
        input::{EnrichedInputAction, TextInput},
        modal::CloseModal,
        tooltip::build_tooltip,
    },
    global_actions::{CloseWindow, PlayPause},
};

use self::{
    layout::ColorPickerPalette,
    model::{
        ColorPickerIntent, ColorPickerSnapshot, ColorPickerState, ColorPickerTab, FAVORITE_COUNT,
        PALETTE_COUNT, RgbChannel, SliderTarget, TEXT_CLOSE_EN, TEXT_CLOSE_ZH, TEXT_HEX_LABEL,
        TEXT_OPACITY_EN, TEXT_OPACITY_ZH, TEXT_TITLE_EN, TEXT_TITLE_ZH, TextCommitOutcome,
        TextFieldSlot, favorite_colors, is_swatch_selected, move_swatch_focus, palette_swatches,
    },
};

pub use self::model::{ColorRgba, DEFAULT_COLOR, DEFAULT_COLOR_HEX};

/// Owner `close.svg` already bundled under `rust/listenfree/assets/icons/`.
const LISTENFREE_CLOSE_ICON: &str = "!bundled:icons/listenfree-close.svg";

/// Host callback invoked via `window.defer` whenever the user emits an intent.
pub type ColorPickerIntentHandler = Rc<dyn Fn(ColorPickerIntent, &mut Window, &mut App) + 'static>;

// Context-specific keyboard activation for buttons/tabs/swatches/favorites.
gpui::actions!(original_color_picker, [Activate]);

/// Animates only the `28×28` close button hover/press scale (`RoundIconButton.qml:46-54`).
#[derive(Clone, Copy, Debug)]
struct CloseScaleAnimator {
    current: f32,
    from: f32,
    target: f32,
    started_ms: Option<f64>,
}

impl CloseScaleAnimator {
    const fn new() -> Self {
        Self {
            current: 1.0,
            from: 1.0,
            target: 1.0,
            started_ms: None,
        }
    }

    fn set_target(&mut self, next: f32, now_ms: f64, duration_ms: f32) {
        if (self.target - next).abs() < 1e-4 {
            return;
        }
        self.target = next;
        if duration_ms <= 0.0 {
            self.current = next;
            self.from = next;
            self.started_ms = None;
        } else {
            self.from = self.current;
            self.started_ms = Some(now_ms);
        }
    }

    fn advance(&mut self, now_ms: f64, duration_ms: f32) -> (f32, bool) {
        let Some(started_ms) = self.started_ms else {
            return (self.current, false);
        };
        if duration_ms <= 0.0 {
            self.current = self.target;
            self.started_ms = None;
            return (self.current, false);
        }
        let t = ((now_ms - started_ms) / f64::from(duration_ms)).clamp(0.0, 1.0) as f32;
        // Exact `RoundIconButton.qml:50-51` curve: cubic-bezier(0.23, 1, 0.32, 1).
        let eased = layout::close_scale_ease(t);
        self.current = self.from + (self.target - self.from) * eased;
        if t >= 1.0 {
            self.current = self.target;
            self.started_ms = None;
            (self.current, false)
        } else {
            (self.current, true)
        }
    }
}

/// Reusable GPUI modal view matching ListenFree's original `ColorPickerPopup.qml`.
pub struct OriginalColorPicker {
    id: ElementId,
    state: ColorPickerState,
    dialog_focus: FocusHandle,
    close_focus: FocusHandle,
    tab_focus: [FocusHandle; 2],
    swatch_focus: [FocusHandle; PALETTE_COUNT],
    hex_focus: FocusHandle,
    rgb_focus: [FocusHandle; 3],
    rgb_slider_focus: [FocusHandle; 3],
    alpha_slider_focus: FocusHandle,
    favorite_focus: [FocusHandle; FAVORITE_COUNT],
    hex_input: Entity<TextInput>,
    rgb_inputs: [Entity<TextInput>; 3],
    input_was_focused: [bool; 4],
    suppress_text_sync: bool,
    pending_open_focus: bool,
    close_scale: CloseScaleAnimator,
    origin_instant: Instant,
    on_intent: Option<ColorPickerIntentHandler>,
}

impl OriginalColorPicker {
    pub fn new(snapshot: ColorPickerSnapshot, cx: &mut Context<Self>) -> Self {
        let initial_open = snapshot.open;
        let initial_color = snapshot.selected_color;
        let dialog_focus = cx.focus_handle();
        let close_focus = cx.focus_handle();
        let tab_focus = [cx.focus_handle(), cx.focus_handle()];
        let swatch_focus = std::array::from_fn(|_| cx.focus_handle());
        let hex_focus = cx.focus_handle();
        let rgb_focus: [FocusHandle; 3] = std::array::from_fn(|_| cx.focus_handle());
        let rgb_slider_focus = std::array::from_fn(|_| cx.focus_handle());
        let alpha_slider_focus = cx.focus_handle();
        let favorite_focus = std::array::from_fn(|_| cx.focus_handle());

        // Focus chain inside the Value tab: HEX -> R -> G -> B -> HEX.
        let field_chain: [FocusHandle; 4] = [
            hex_focus.clone(),
            rgb_focus[0].clone(),
            rgb_focus[1].clone(),
            rgb_focus[2].clone(),
        ];

        let hex_input = {
            let weak = cx.entity().downgrade();
            let next_focus = field_chain[1].clone();
            let prev_focus = field_chain[3].clone();
            let handler = Box::new(
                move |action: EnrichedInputAction, window: &mut Window, cx: &mut App| match action {
                    EnrichedInputAction::Next => next_focus.focus(window, cx),
                    EnrichedInputAction::Previous => prev_focus.focus(window, cx),
                    EnrichedInputAction::Accept => {
                        let weak = weak.clone();
                        window.defer(cx, move |window, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.commit_slot(TextFieldSlot::Hex, window, cx);
                            });
                        });
                    }
                },
            );
            let input = TextInput::new(
                cx,
                hex_focus.clone(),
                Some(SharedString::from(initial_color.to_hex_rgb())),
                None,
                Some(handler),
            );
            cx.subscribe(
                &input,
                |this: &mut Self, input_entity, value: &SharedString, cx| {
                    if this.suppress_text_sync {
                        return;
                    }
                    let clamped = this.state.set_hex_draft(value.as_ref());
                    if clamped != value.as_ref() {
                        this.suppress_text_sync = true;
                        input_entity.update(cx, |input, cx| {
                            input.set_value(cx, SharedString::from(clamped));
                        });
                        this.suppress_text_sync = false;
                    }
                    cx.notify();
                },
            )
            .detach();
            input
        };

        let rgb_inputs: [Entity<TextInput>; 3] = std::array::from_fn(|idx| {
            let channel = RgbChannel::ALL[idx];
            let weak = cx.entity().downgrade();
            let next_focus = field_chain[(idx + 2) % 4].clone();
            let prev_focus = field_chain[idx].clone();
            let handler = Box::new(
                move |action: EnrichedInputAction, window: &mut Window, cx: &mut App| match action {
                    EnrichedInputAction::Next => next_focus.focus(window, cx),
                    EnrichedInputAction::Previous => prev_focus.focus(window, cx),
                    EnrichedInputAction::Accept => {
                        let weak = weak.clone();
                        window.defer(cx, move |window, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.commit_slot(TextFieldSlot::Rgb(channel), window, cx);
                            });
                        });
                    }
                },
            );
            let input = TextInput::new(
                cx,
                rgb_focus[idx].clone(),
                Some(SharedString::from(
                    initial_color.channel(channel).to_string(),
                )),
                None,
                Some(handler),
            );
            cx.subscribe(
                &input,
                move |this: &mut Self, _, value: &SharedString, cx| {
                    if this.suppress_text_sync {
                        return;
                    }
                    this.state.set_rgb_draft(channel, value.as_ref());
                    cx.notify();
                },
            )
            .detach();
            input
        });

        Self {
            id: ElementId::Name(SharedString::from("original-color-picker")),
            state: ColorPickerState::new(snapshot),
            dialog_focus,
            close_focus,
            tab_focus,
            swatch_focus,
            hex_focus,
            rgb_focus,
            rgb_slider_focus,
            alpha_slider_focus,
            favorite_focus,
            hex_input,
            rgb_inputs,
            input_was_focused: [false; 4],
            suppress_text_sync: false,
            pending_open_focus: initial_open,
            close_scale: CloseScaleAnimator::new(),
            origin_instant: Instant::now(),
            on_intent: None,
        }
    }

    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn set_on_intent(&mut self, handler: ColorPickerIntentHandler) {
        self.on_intent = Some(handler);
    }

    pub fn snapshot(&self) -> &ColorPickerSnapshot {
        self.state.snapshot()
    }

    pub fn is_open(&self) -> bool {
        self.state.is_open()
    }

    pub fn current_tab(&self) -> ColorPickerTab {
        self.state.current_tab()
    }

    /// Programmatic tab switch without a `Window`. Leaves any uncommitted text
    /// drafts intact so the next `render` flushes focused dirty edits instead
    /// of silently dropping valid user input.
    pub fn set_tab(&mut self, tab: ColorPickerTab, cx: &mut Context<Self>) {
        if self.state.set_tab(tab) {
            cx.notify();
        }
    }

    /// UI tab switch that flushes dirty HEX/RGB drafts first (`onEditingFinished`).
    pub fn set_tab_with_flush(
        &mut self,
        tab: ColorPickerTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (changed, batch) = self.state.set_tab_with_flush(tab);
        if !changed {
            return;
        }
        self.input_was_focused = [false; 4];
        self.sync_inputs_from_flush(&batch.outcomes, cx);
        self.emit_intents_with_revert(batch.intents, batch.post_commit_reverts, window, cx);
        cx.notify();
    }

    /// Feeds a host-confirmed snapshot into the controlled color picker.
    pub fn sync_snapshot(&mut self, snapshot: ColorPickerSnapshot, cx: &mut Context<Self>) {
        let was_open = self.state.is_open();
        let prev_color = self.state.selected_color();
        let changed = self.state.sync_snapshot(snapshot);
        if !was_open && self.state.is_open() {
            self.pending_open_focus = true;
            self.sync_inputs_from_model(cx);
        } else if prev_color != self.state.selected_color() || !self.state.is_open() {
            self.sync_inputs_from_model(cx);
        }
        if !self.state.is_open() {
            self.close_scale.set_target(1.0, self.now_ms(), 0.0);
        }
        if changed {
            cx.notify();
        }
    }

    fn now_ms(&self) -> f64 {
        self.origin_instant.elapsed().as_secs_f64() * 1000.0
    }

    fn close_duration_ms(&self, cx: &App) -> f32 {
        let snap = self.state.snapshot();
        let motion_enabled = !snap.reduced_motion && !crate::ui::util::reduced_motion_enabled(cx);
        layout::effective_duration_ms(
            layout::CLOSE_SCALE_ANIM_MS,
            motion_enabled,
            snap.motion_style_bright,
        )
    }

    fn sync_inputs_from_model(&mut self, cx: &mut Context<Self>) {
        self.suppress_text_sync = true;
        let hex = SharedString::from(self.state.hex_draft().to_owned());
        self.hex_input.update(cx, |input, cx| {
            input.set_value(cx, hex);
        });
        for ch in RgbChannel::ALL {
            let text = SharedString::from(self.state.rgb_draft(ch).to_owned());
            self.rgb_inputs[ch.index()].update(cx, |input, cx| {
                input.set_value(cx, text);
            });
        }
        self.suppress_text_sync = false;
    }

    fn sync_single_input(&mut self, slot: TextFieldSlot, text: String, cx: &mut Context<Self>) {
        self.suppress_text_sync = true;
        let value = SharedString::from(text);
        match slot {
            TextFieldSlot::Hex => {
                self.hex_input
                    .update(cx, |input, cx| input.set_value(cx, value));
            }
            TextFieldSlot::Rgb(ch) => {
                self.rgb_inputs[ch.index()].update(cx, |input, cx| input.set_value(cx, value));
            }
        }
        self.suppress_text_sync = false;
    }

    fn sync_inputs_from_flush(
        &mut self,
        outcomes: &[(TextFieldSlot, TextCommitOutcome)],
        cx: &mut Context<Self>,
    ) {
        for (slot, outcome) in outcomes {
            let text = outcome.reverted_to.clone().unwrap_or_else(|| match slot {
                TextFieldSlot::Hex => self.state.hex_draft().to_owned(),
                TextFieldSlot::Rgb(ch) => self.state.rgb_draft(*ch).to_owned(),
            });
            self.sync_single_input(*slot, text, cx);
        }
    }

    fn revert_slot_if_revision(
        &mut self,
        slot: TextFieldSlot,
        expected_rev: u64,
        cx: &mut Context<Self>,
    ) {
        if let Some(reverted) = self.state.revert_slot_if_revision(slot, expected_rev) {
            self.sync_single_input(slot, reverted, cx);
            cx.notify();
        }
    }

    fn emit_intent(&self, intent: ColorPickerIntent, window: &mut Window, cx: &mut App) {
        if let Some(handler) = self.on_intent.clone() {
            window.defer(cx, move |window, cx| handler(intent, window, cx));
        }
    }

    fn emit_intents_with_revert(
        &self,
        intents: Vec<ColorPickerIntent>,
        reverts: Vec<(TextFieldSlot, u64)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if intents.is_empty() && reverts.is_empty() {
            return;
        }
        let handler = self.on_intent.clone();
        let weak = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            if let Some(h) = handler {
                for intent in intents {
                    h(intent, window, cx);
                }
            }
            if !reverts.is_empty() {
                let _ = weak.update(cx, |this, cx| {
                    for (slot, expected_rev) in reverts {
                        this.revert_slot_if_revision(slot, expected_rev, cx);
                    }
                });
            }
        });
    }

    fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input_was_focused = [false; 4];
        let batch = self.state.request_close_with_flush();
        self.sync_inputs_from_flush(&batch.outcomes, cx);
        self.emit_intents_with_revert(batch.intents, batch.post_commit_reverts, window, cx);
        if !batch.outcomes.is_empty() {
            cx.notify();
        }
    }

    fn select_swatch_with_flush(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input_was_focused = [false; 4];
        let batch = self.state.select_swatch_with_flush(idx);
        self.sync_inputs_from_flush(&batch.outcomes, cx);
        self.emit_intents_with_revert(batch.intents, batch.post_commit_reverts, window, cx);
        if !batch.outcomes.is_empty() {
            cx.notify();
        }
    }

    fn select_favorite_with_flush(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input_was_focused = [false; 4];
        let batch = self.state.select_favorite_with_flush(idx);
        self.sync_inputs_from_flush(&batch.outcomes, cx);
        self.emit_intents_with_revert(batch.intents, batch.post_commit_reverts, window, cx);
        if !batch.outcomes.is_empty() {
            cx.notify();
        }
    }

    fn commit_slot(&mut self, slot: TextFieldSlot, window: &mut Window, cx: &mut Context<Self>) {
        let outcome = self.state.commit_slot(slot);
        let post_rev = self.state.slot_revision(slot);
        self.finish_slot_commit(slot, outcome, post_rev, window, cx);
    }

    fn commit_slot_if_revision(
        &mut self,
        slot: TextFieldSlot,
        expected_rev: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(outcome) = self.state.commit_slot_if_revision(slot, expected_rev) else {
            return;
        };
        let post_rev = self.state.slot_revision(slot);
        self.finish_slot_commit(slot, outcome, post_rev, window, cx);
    }

    fn commit_slots_if_revisions(
        &mut self,
        expected: Vec<(TextFieldSlot, u64)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let batch = self.state.flush_matching_revisions(&expected);
        if batch.outcomes.is_empty() {
            return;
        }
        self.sync_inputs_from_flush(&batch.outcomes, cx);
        self.emit_intents_with_revert(batch.intents, batch.post_commit_reverts, window, cx);
        cx.notify();
    }

    fn finish_slot_commit(
        &mut self,
        slot: TextFieldSlot,
        outcome: TextCommitOutcome,
        post_rev: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(reverted) = outcome.reverted_to {
            self.sync_single_input(slot, reverted, cx);
        }
        if let Some(intent) = outcome.intent {
            self.emit_intents_with_revert(vec![intent], vec![(slot, post_rev)], window, cx);
        } else {
            // Normalized case / leading zeros on same value.
            let text = match slot {
                TextFieldSlot::Hex => self.state.hex_draft().to_owned(),
                TextFieldSlot::Rgb(ch) => self.state.rgb_draft(ch).to_owned(),
            };
            self.sync_single_input(slot, text, cx);
        }
        cx.notify();
    }

    fn focus_slider(&self, target: SliderTarget, window: &mut Window, cx: &mut App) {
        match target {
            SliderTarget::Channel(ch) => self.rgb_slider_focus[ch.index()].focus(window, cx),
            SliderTarget::Alpha => self.alpha_slider_focus.focus(window, cx),
        }
    }

    fn handle_slider_down(
        &mut self,
        target: SliderTarget,
        normalized: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input_was_focused = [false; 4];
        let batch = self.state.begin_slider_drag_with_flush(target, normalized);
        self.sync_inputs_from_flush(&batch.outcomes, cx);
        self.focus_slider(target, window, cx);
        self.emit_intents_with_revert(batch.intents, batch.post_commit_reverts, window, cx);
        if !batch.outcomes.is_empty() {
            cx.notify();
        }
    }

    fn handle_slider_move(
        &mut self,
        normalized: f64,
        primary_pressed: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.state.active_drag().is_none() {
            return;
        }
        if !primary_pressed {
            self.state.end_slider_drag();
            return;
        }
        if let Some(intent) = self.state.update_slider_drag(normalized) {
            self.emit_intent(intent, window, cx);
        }
    }

    fn handle_slider_up(&mut self) {
        self.state.end_slider_drag();
    }

    fn handle_slider_key(
        &mut self,
        target: SliderTarget,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = ev.keystroke.key.as_str();
        let step: i16 = if ev.keystroke.modifiers.shift { 10 } else { 1 };
        let batch = match key {
            "left" | "down" => self.state.step_slider_with_flush(target, -step),
            "right" | "up" => self.state.step_slider_with_flush(target, step),
            "home" => self.state.set_slider_boundary_with_flush(target, false),
            "end" => self.state.set_slider_boundary_with_flush(target, true),
            _ => return,
        };
        self.input_was_focused = [false; 4];
        self.sync_inputs_from_flush(&batch.outcomes, cx);
        window.prevent_default();
        cx.stop_propagation();
        self.emit_intents_with_revert(batch.intents, batch.post_commit_reverts, window, cx);
        if !batch.outcomes.is_empty() {
            cx.notify();
        }
    }

    fn handle_dialog_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ev.keystroke.key.eq_ignore_ascii_case("escape")
            && !ev.keystroke.modifiers.control
            && !ev.keystroke.modifiers.alt
            && !ev.keystroke.modifiers.shift
            && !ev.keystroke.modifiers.platform
        {
            window.prevent_default();
            cx.stop_propagation();
            self.request_close(window, cx);
        }
    }

    fn render_header(
        &self,
        palette: ColorPickerPalette,
        close_scale: f32,
        chinese: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = if chinese {
            TEXT_TITLE_ZH
        } else {
            TEXT_TITLE_EN
        };
        let close_tip = SharedString::from(if chinese {
            TEXT_CLOSE_ZH
        } else {
            TEXT_CLOSE_EN
        });
        let close_bg = if self.state.close_pressed() {
            palette.close_pressed_rgba
        } else if self.state.close_hovered() {
            palette.close_hover_rgba
        } else {
            0x00_00_00_00
        };
        let scaled_d = layout::CLOSE_DIAMETER * close_scale;
        let close_left = layout::CLOSE_X + (layout::CLOSE_DIAMETER - scaled_d) * 0.5;
        let close_top = layout::CLOSE_Y + (layout::CLOSE_DIAMETER - scaled_d) * 0.5;

        div()
            .absolute()
            .left_0()
            .top_0()
            .w(px(layout::CONTENT_WIDTH))
            .h(px(30.0))
            .child(
                div()
                    .w_full()
                    .pt(px(layout::TITLE_Y))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .text_size(px(layout::TITLE_FONT_SIZE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.text_primary_rgb))
                            .when(cfg!(target_os = "windows"), |d| {
                                d.font_family(layout::FONT_FAMILY_WINDOWS)
                            })
                            .child(title),
                    ),
            )
            .child(
                div()
                    .id("color-picker-close-btn")
                    .absolute()
                    .left(px(close_left))
                    .top(px(close_top))
                    .size(px(scaled_d))
                    .rounded(px(scaled_d * 0.5))
                    .bg(rgba(close_bg))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .track_focus(&self.close_focus)
                    .key_context("OriginalColorPickerControl")
                    .tab_index(0)
                    .role(Role::Button)
                    .tooltip(build_tooltip(close_tip))
                    .on_hover(cx.listener(|this, yes: &bool, _, cx| {
                        if this.state.set_close_hovered(*yes) {
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            if this.state.set_close_pressed(true) {
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            if this.state.set_close_pressed(false) {
                                cx.notify();
                            }
                        }),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.request_close(window, cx);
                    }))
                    .on_action(cx.listener(|this, _: &Activate, window, cx| {
                        this.request_close(window, cx);
                        cx.stop_propagation();
                    }))
                    .on_action(cx.listener(|this, _: &PlayPause, window, cx| {
                        this.request_close(window, cx);
                        cx.stop_propagation();
                    }))
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                        if is_activate_key(ev.keystroke.key.as_str()) {
                            window.prevent_default();
                            cx.stop_propagation();
                            this.request_close(window, cx);
                        }
                    }))
                    .child(
                        icon(LISTENFREE_CLOSE_ICON)
                            .size(px(layout::CLOSE_GLYPH_SIZE))
                            .text_color(rgb(palette.close_glyph_rgb)),
                    ),
            )
            .into_any_element()
    }

    fn render_tabs(
        &self,
        palette: ColorPickerPalette,
        chinese: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = self.state.current_tab();
        let mut row = div()
            .flex()
            .flex_row()
            .size_full()
            .p(px(layout::TABS_MARGIN));

        for tab in ColorPickerTab::ALL {
            let idx = tab.index();
            let active = tab == current;
            let bg_rgb = if active {
                palette.tab_active_bg_rgb
            } else {
                palette.tabs_bg_rgb
            };
            row = row.child(
                div()
                    .id(("color-picker-tab", idx))
                    .w(px(layout::TAB_WIDTH))
                    .h(px(layout::TAB_HEIGHT))
                    .rounded(px(layout::TAB_RADIUS))
                    .when(active, |d| d.bg(rgb(bg_rgb)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .track_focus(&self.tab_focus[idx])
                    .key_context("OriginalColorPickerControl")
                    .tab_index(0)
                    .role(Role::Button)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.tab_focus[idx].focus(window, cx);
                        this.set_tab_with_flush(tab, window, cx);
                    }))
                    .on_action(cx.listener(move |this, _: &Activate, window, cx| {
                        this.set_tab_with_flush(tab, window, cx);
                        cx.stop_propagation();
                    }))
                    .on_action(cx.listener(move |this, _: &PlayPause, window, cx| {
                        this.set_tab_with_flush(tab, window, cx);
                        cx.stop_propagation();
                    }))
                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                        let key = ev.keystroke.key.as_str();
                        if is_activate_key(key) {
                            window.prevent_default();
                            cx.stop_propagation();
                            this.set_tab_with_flush(tab, window, cx);
                        } else if key == "left" || key == "right" {
                            window.prevent_default();
                            cx.stop_propagation();
                            let next_idx = 1 - idx;
                            let next_tab = ColorPickerTab::ALL[next_idx];
                            this.tab_focus[next_idx].focus(window, cx);
                            this.set_tab_with_flush(next_tab, window, cx);
                        }
                    }))
                    .child(
                        div()
                            .text_size(px(layout::TAB_FONT_SIZE))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(palette.text_primary_rgb))
                            .when(cfg!(target_os = "windows"), |d| {
                                d.font_family(layout::FONT_FAMILY_WINDOWS)
                            })
                            .child(tab.label(chinese)),
                    ),
            );
        }

        div()
            .id("color-picker-tabs")
            .absolute()
            .left_0()
            .top(px(layout::TABS_Y))
            .w(px(layout::TABS_WIDTH))
            .h(px(layout::TABS_HEIGHT))
            .rounded(px(layout::TABS_RADIUS))
            .bg(rgb(palette.tabs_bg_rgb))
            .role(Role::Group)
            .child(row)
            .into_any_element()
    }

    fn render_palette_tab(
        &self,
        palette: ColorPickerPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected_color = self.state.selected_color();
        let swatches = palette_swatches();
        let mut grid = div()
            .id("color-picker-palette")
            .absolute()
            .left_0()
            .top(px(layout::PALETTE_Y))
            .w(px(layout::PALETTE_WIDTH))
            .h(px(layout::PALETTE_HEIGHT))
            .rounded(px(layout::PALETTE_RADIUS))
            .overflow_hidden()
            .role(Role::Group);

        for swatch in swatches {
            let idx = swatch.index;
            let rect = layout::swatch_rect(idx).expect("idx < 120");
            let focused = self.swatch_focus[idx].is_focused(window);
            let show_ring = focused || is_swatch_selected(&swatch, selected_color);
            let is_tl = idx == 0;
            let is_tr = idx == 11;
            let is_bl = idx == 108;
            let is_br = idx == 119;

            grid = grid.child(
                div()
                    .id(("color-picker-swatch", idx))
                    .absolute()
                    .left(px(rect.x))
                    .top(px(rect.y - layout::PALETTE_Y))
                    .w(px(rect.width))
                    .h(px(rect.height))
                    .bg(rgb(swatch.color.to_gpui_rgb_u32()))
                    .when(is_tl, |d| d.rounded_tl(px(layout::PALETTE_RADIUS)))
                    .when(is_tr, |d| d.rounded_tr(px(layout::PALETTE_RADIUS)))
                    .when(is_bl, |d| d.rounded_bl(px(layout::PALETTE_RADIUS)))
                    .when(is_br, |d| d.rounded_br(px(layout::PALETTE_RADIUS)))
                    .cursor_pointer()
                    .track_focus(&self.swatch_focus[idx])
                    .key_context("OriginalColorPickerControl")
                    .tab_index(0)
                    .role(Role::Button)
                    .tooltip(build_tooltip(SharedString::from(
                        swatch.color.to_qt_string(),
                    )))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.swatch_focus[idx].focus(window, cx);
                        this.state.set_focused_swatch(Some(idx));
                        this.select_swatch_with_flush(idx, window, cx);
                    }))
                    .on_action(cx.listener(move |this, _: &Activate, window, cx| {
                        this.select_swatch_with_flush(idx, window, cx);
                        cx.stop_propagation();
                    }))
                    .on_action(cx.listener(move |this, _: &PlayPause, window, cx| {
                        this.select_swatch_with_flush(idx, window, cx);
                        cx.stop_propagation();
                    }))
                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                        let key = ev.keystroke.key.as_str();
                        if is_activate_key(key) {
                            window.prevent_default();
                            cx.stop_propagation();
                            this.select_swatch_with_flush(idx, window, cx);
                            return;
                        }
                        let (dc, dr) = match key {
                            "left" => (-1, 0),
                            "right" => (1, 0),
                            "up" => (0, -1),
                            "down" => (0, 1),
                            _ => return,
                        };
                        let next_idx = move_swatch_focus(idx, dc, dr);
                        window.prevent_default();
                        cx.stop_propagation();
                        this.state.set_focused_swatch(Some(next_idx));
                        this.swatch_focus[next_idx].focus(window, cx);
                        cx.notify();
                    }))
                    .when(show_ring, |d| {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .border(px(layout::SWATCH_FOCUS_BORDER_WIDTH))
                                .border_color(rgb(palette.swatch_focus_border_rgb))
                                .when(is_tl, |r| r.rounded_tl(px(layout::PALETTE_RADIUS)))
                                .when(is_tr, |r| r.rounded_tr(px(layout::PALETTE_RADIUS)))
                                .when(is_bl, |r| r.rounded_bl(px(layout::PALETTE_RADIUS)))
                                .when(is_br, |r| r.rounded_br(px(layout::PALETTE_RADIUS))),
                        )
                    }),
            );
        }

        grid.into_any_element()
    }

    fn render_value_tab(
        &self,
        palette: ColorPickerPalette,
        chinese: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.state.selected_color();
        let hex_focused = self.hex_focus.is_focused(window);
        let hex_border = if hex_focused {
            rgb(palette.accent_rgb)
        } else {
            rgba(palette.divider_rgba)
        };

        let mut col = div()
            .id("color-picker-value-tab")
            .absolute()
            .left_0()
            .top(px(layout::VALUE_COL_Y))
            .w(px(layout::CONTENT_WIDTH))
            .flex()
            .flex_col()
            .gap(px(layout::VALUE_ROW_SPACING))
            .child(
                div()
                    .h(px(layout::HEX_ROW_HEIGHT))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(layout::HEX_ROW_SPACING))
                    .child(
                        div()
                            .w(px(layout::HEX_LABEL_WIDTH))
                            .h(px(layout::HEX_ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .text_size(px(layout::HEX_LABEL_FONT_SIZE))
                            .text_color(rgb(palette.text_secondary_rgb))
                            .when(cfg!(target_os = "windows"), |d| {
                                d.font_family(layout::FONT_FAMILY_WINDOWS)
                            })
                            .child(TEXT_HEX_LABEL),
                    )
                    .child(
                        div()
                            .id("color-picker-hex-field")
                            .w(px(layout::HEX_FIELD_WIDTH))
                            .h(px(layout::HEX_FIELD_HEIGHT))
                            .pl(px(
                                layout::HEX_FIELD_LEFT_PADDING - layout::HEX_FIELD_BORDER_WIDTH
                            ))
                            .pr(px(8.0))
                            .rounded(px(layout::HEX_FIELD_RADIUS))
                            .bg(rgba(palette.field_bg_rgba))
                            .border(px(layout::HEX_FIELD_BORDER_WIDTH))
                            .border_color(hex_border)
                            .flex()
                            .items_center()
                            .text_size(px(layout::HEX_FIELD_FONT_SIZE))
                            .text_color(rgb(palette.text_primary_rgb))
                            .when(cfg!(target_os = "windows"), |d| {
                                d.font_family(layout::HEX_FIELD_FONT_FAMILY_WINDOWS)
                            })
                            .child(self.hex_input.clone()),
                    ),
            );

        for channel in RgbChannel::ALL {
            let idx = channel.index();
            let value = selected.channel(channel);
            let norm = f32::from(value) / 255.0;
            let handle_x =
                layout::slider_handle_x(norm, layout::RGB_SLIDER_WIDTH, layout::RGB_HANDLE_SIZE);
            let slider_focused = self.rgb_slider_focus[idx].is_focused(window);
            let num_focused = self.rgb_focus[idx].is_focused(window);
            let num_border = if num_focused {
                rgb(palette.accent_rgb)
            } else {
                rgba(palette.divider_rgba)
            };
            let target = SliderTarget::Channel(channel);
            let end_rgb = palette.rgb_track_end_rgb[idx];

            col = col.child(
                div()
                    .w(px(layout::CONTENT_WIDTH))
                    .h(px(layout::CHANNEL_ROW_HEIGHT))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(layout::CHANNEL_ROW_SPACING))
                    .child(
                        div()
                            .w(px(layout::CHANNEL_LABEL_WIDTH))
                            .h(px(layout::CHANNEL_ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .text_size(px(layout::CHANNEL_LABEL_FONT_SIZE))
                            .text_color(rgb(palette.text_secondary_rgb))
                            .when(cfg!(target_os = "windows"), |d| {
                                d.font_family(layout::FONT_FAMILY_WINDOWS)
                            })
                            .child(channel.label(chinese)),
                    )
                    .child(
                        div()
                            .id(("color-picker-channel-slider", idx))
                            .relative()
                            .w(px(layout::RGB_SLIDER_WIDTH))
                            .h(px(layout::RGB_SLIDER_HEIGHT))
                            .flex_shrink_0()
                            .track_focus(&self.rgb_slider_focus[idx])
                            .key_context("OriginalColorPickerControl")
                            .tab_index(0)
                            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                                this.handle_slider_key(target, ev, window, cx);
                            }))
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top(px((layout::RGB_SLIDER_HEIGHT - layout::RGB_TRACK_HEIGHT)
                                        * 0.5))
                                    .w(px(layout::RGB_SLIDER_WIDTH))
                                    .h(px(layout::RGB_TRACK_HEIGHT))
                                    .rounded(px(layout::RGB_TRACK_RADIUS))
                                    .bg(linear_gradient(
                                        90.0,
                                        linear_color_stop(rgb(palette.slider_track_start_rgb), 0.0),
                                        linear_color_stop(rgb(end_rgb), 1.0),
                                    )),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(handle_x))
                                    .top(px(
                                        (layout::RGB_SLIDER_HEIGHT - layout::RGB_HANDLE_SIZE) * 0.5
                                    ))
                                    .size(px(layout::RGB_HANDLE_SIZE))
                                    .rounded(px(layout::RGB_HANDLE_RADIUS))
                                    .bg(rgb(palette.rgb_handle_rgb))
                                    .border(px(if slider_focused {
                                        2.0
                                    } else {
                                        layout::RGB_HANDLE_BORDER_WIDTH
                                    }))
                                    .border_color(if slider_focused {
                                        rgb(palette.accent_rgb)
                                    } else {
                                        rgba(palette.rgb_handle_border_rgba)
                                    }),
                            )
                            .child(div().absolute().inset_0().child(SliderDragOverlay {
                                id: ElementId::Name(SharedString::from(format!(
                                    "color-picker-rgb-drag-{idx}"
                                ))),
                                entity: cx.entity().downgrade(),
                                target,
                                handle_width: layout::RGB_HANDLE_SIZE,
                                style: StyleRefinement::default(),
                            })),
                    )
                    .child(
                        div()
                            .id(("color-picker-number-field", idx))
                            .w(px(layout::NUMBER_FIELD_WIDTH))
                            .h(px(layout::NUMBER_FIELD_HEIGHT))
                            .px(px(8.0))
                            .rounded(px(layout::NUMBER_FIELD_RADIUS))
                            .bg(rgba(palette.field_bg_rgba))
                            .border(px(layout::NUMBER_FIELD_BORDER_WIDTH))
                            .border_color(num_border)
                            .flex()
                            .items_center()
                            .text_size(px(layout::NUMBER_FIELD_FONT_SIZE))
                            .text_color(rgb(palette.text_primary_rgb))
                            .when(cfg!(target_os = "windows"), |d| {
                                d.font_family(layout::FONT_FAMILY_WINDOWS)
                            })
                            .child(self.rgb_inputs[idx].clone()),
                    ),
            );
        }

        col.into_any_element()
    }

    fn render_opacity_section(
        &self,
        palette: ColorPickerPalette,
        chinese: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.state.selected_color();
        let percent = selected.alpha_percent();
        let norm = f32::from(percent) / 100.0;
        let handle_x =
            layout::slider_handle_x(norm, layout::ALPHA_SLIDER_WIDTH, layout::ALPHA_HANDLE_SIZE);
        let focused = self.alpha_slider_focus.is_focused(window);
        let label = if chinese {
            TEXT_OPACITY_ZH
        } else {
            TEXT_OPACITY_EN
        };
        let grad_start =
            rgba(ColorRgba::new(selected.r, selected.g, selected.b, 0).to_gpui_rgba_u32());
        let grad_end =
            rgba(ColorRgba::new(selected.r, selected.g, selected.b, 255).to_gpui_rgba_u32());

        div()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(layout::OPACITY_LABEL_Y))
                    .text_size(px(layout::OPACITY_LABEL_FONT_SIZE))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(palette.text_secondary_rgb))
                    .when(cfg!(target_os = "windows"), |d| {
                        d.font_family(layout::FONT_FAMILY_WINDOWS)
                    })
                    .child(label),
            )
            .child(
                div()
                    .id("color-picker-opacity")
                    .absolute()
                    .left_0()
                    .top(px(layout::ALPHA_SLIDER_Y))
                    .w(px(layout::ALPHA_SLIDER_WIDTH))
                    .h(px(layout::ALPHA_SLIDER_HEIGHT))
                    .track_focus(&self.alpha_slider_focus)
                    .key_context("OriginalColorPickerControl")
                    .tab_index(0)
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                        this.handle_slider_key(SliderTarget::Alpha, ev, window, cx);
                    }))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px((layout::ALPHA_SLIDER_HEIGHT
                                - layout::ALPHA_TRACK_HEIGHT)
                                * 0.5))
                            .w(px(layout::ALPHA_SLIDER_WIDTH))
                            .h(px(layout::ALPHA_TRACK_HEIGHT))
                            .overflow_hidden()
                            .child(AlphaCheckerboard {
                                palette,
                                style: StyleRefinement::default(),
                            })
                            .child(div().absolute().inset_0().bg(linear_gradient(
                                90.0,
                                linear_color_stop(grad_start, 0.0),
                                linear_color_stop(grad_end, 1.0),
                            ))),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(handle_x))
                            .top(px((layout::ALPHA_SLIDER_HEIGHT
                                - layout::ALPHA_HANDLE_SIZE)
                                * 0.5))
                            .size(px(layout::ALPHA_HANDLE_SIZE))
                            .rounded(px(layout::ALPHA_HANDLE_RADIUS))
                            .bg(rgba(selected.to_gpui_rgba_u32()))
                            .border(px(layout::ALPHA_HANDLE_BORDER_WIDTH))
                            .border_color(if focused {
                                rgb(palette.accent_rgb)
                            } else {
                                rgb(palette.alpha_handle_border_rgb)
                            }),
                    )
                    .child(div().absolute().inset_0().child(SliderDragOverlay {
                        id: ElementId::Name(SharedString::from("color-picker-alpha-drag")),
                        entity: cx.entity().downgrade(),
                        target: SliderTarget::Alpha,
                        handle_width: layout::ALPHA_HANDLE_SIZE,
                        style: StyleRefinement::default(),
                    })),
            )
            .child(
                div()
                    .absolute()
                    .right_0()
                    .top(px(layout::ALPHA_PERCENT_Y))
                    .text_size(px(layout::ALPHA_PERCENT_FONT_SIZE))
                    .text_color(rgb(palette.text_primary_rgb))
                    .when(cfg!(target_os = "windows"), |d| {
                        d.font_family(layout::FONT_FAMILY_WINDOWS)
                    })
                    .child(format!("{percent}%")),
            )
            .into_any_element()
    }

    fn render_footer(
        &self,
        palette: ColorPickerPalette,
        dark_mode: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.state.selected_color();
        let favorites = favorite_colors(dark_mode);
        let mut fav_row = div()
            .id("color-picker-favorites")
            .absolute()
            .left(px(layout::FAVORITES_X))
            .top(px(layout::FAVORITES_Y))
            .flex()
            .flex_row()
            .gap(px(layout::FAVORITES_SPACING))
            .role(Role::Group);

        for (idx, fav) in favorites.into_iter().enumerate() {
            let focused = self.favorite_focus[idx].is_focused(window);
            fav_row = fav_row.child(
                div()
                    .id(("color-picker-favorite", idx))
                    .size(px(layout::FAVORITE_SIZE))
                    .rounded(px(layout::FAVORITE_RADIUS))
                    .bg(rgb(fav.to_gpui_rgb_u32()))
                    .when(focused, |d| {
                        d.border(px(layout::FAVORITE_FOCUS_BORDER_WIDTH))
                            .border_color(rgb(palette.text_primary_rgb))
                    })
                    .cursor_pointer()
                    .track_focus(&self.favorite_focus[idx])
                    .key_context("OriginalColorPickerControl")
                    .tab_index(0)
                    .role(Role::Button)
                    .tooltip(build_tooltip(SharedString::from(fav.to_qt_string())))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.favorite_focus[idx].focus(window, cx);
                        this.state.set_focused_favorite(Some(idx));
                        this.select_favorite_with_flush(idx, window, cx);
                    }))
                    .on_action(cx.listener(move |this, _: &Activate, window, cx| {
                        this.select_favorite_with_flush(idx, window, cx);
                        cx.stop_propagation();
                    }))
                    .on_action(cx.listener(move |this, _: &PlayPause, window, cx| {
                        this.select_favorite_with_flush(idx, window, cx);
                        cx.stop_propagation();
                    }))
                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                        if is_activate_key(ev.keystroke.key.as_str()) {
                            window.prevent_default();
                            cx.stop_propagation();
                            this.select_favorite_with_flush(idx, window, cx);
                        }
                    })),
            );
        }

        div()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(layout::DIVIDER_Y))
                    .w(px(layout::CONTENT_WIDTH))
                    .h(px(layout::DIVIDER_HEIGHT))
                    .bg(rgba(palette.divider_rgba)),
            )
            .child(
                div()
                    .id("color-picker-preview")
                    .absolute()
                    .left_0()
                    .top(px(layout::PREVIEW_Y))
                    .size(px(layout::PREVIEW_SIZE))
                    .rounded(px(layout::PREVIEW_RADIUS))
                    .bg(rgba(selected.to_gpui_rgba_u32()))
                    .border(px(layout::PREVIEW_BORDER_WIDTH))
                    .border_color(rgba(palette.divider_rgba)),
            )
            .child(fav_row)
            .into_any_element()
    }
}

impl Render for OriginalColorPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.state.is_open() {
            self.input_was_focused = [false; 4];
            return div().id(self.id.clone()).into_any_element();
        }

        if self.pending_open_focus {
            self.pending_open_focus = false;
            let focus = self.dialog_focus.clone();
            window.defer(cx, move |window, cx| {
                focus.focus(window, cx);
            });
        }

        // Detect TextInput focus-loss edges to emulate Qt `onEditingFinished`
        // only while the Value tab is mounted.
        if self.state.current_tab() == ColorPickerTab::Value {
            let slots = [
                (TextFieldSlot::Hex, self.hex_focus.is_focused(window)),
                (
                    TextFieldSlot::Rgb(RgbChannel::Red),
                    self.rgb_focus[0].is_focused(window),
                ),
                (
                    TextFieldSlot::Rgb(RgbChannel::Green),
                    self.rgb_focus[1].is_focused(window),
                ),
                (
                    TextFieldSlot::Rgb(RgbChannel::Blue),
                    self.rgb_focus[2].is_focused(window),
                ),
            ];
            for (slot, focused) in slots {
                let idx = slot.index();
                if self.input_was_focused[idx] && !focused && self.state.is_slot_dirty(slot) {
                    let expected_rev = self.state.slot_revision(slot);
                    let weak = cx.entity().downgrade();
                    window.defer(cx, move |window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.commit_slot_if_revision(slot, expected_rev, window, cx);
                        });
                    });
                }
                self.input_was_focused[idx] = focused;
            }
        } else {
            let dirty_pending: Vec<(TextFieldSlot, u64)> = TextFieldSlot::ALL
                .into_iter()
                .filter(|&slot| {
                    self.input_was_focused[slot.index()] && self.state.is_slot_dirty(slot)
                })
                .map(|slot| (slot, self.state.slot_revision(slot)))
                .collect();
            self.input_was_focused = [false; 4];
            if !dirty_pending.is_empty() {
                let weak = cx.entity().downgrade();
                window.defer(cx, move |window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.commit_slots_if_revisions(dirty_pending, window, cx);
                    });
                });
            }
        }

        // Animate close button scale on hover/press; zero frames requested at rest.
        let scale_target = if self.state.close_pressed() {
            layout::CLOSE_PRESSED_SCALE
        } else if self.state.close_hovered() {
            layout::CLOSE_HOVER_SCALE
        } else {
            1.0
        };
        let close_dur = self.close_duration_ms(cx);
        let now_ms = self.now_ms();
        self.close_scale.set_target(scale_target, now_ms, close_dur);
        let (close_scale, animating) = self.close_scale.advance(now_ms, close_dur);
        if animating {
            window.request_animation_frame();
        }

        let snap = *self.state.snapshot();
        let palette = ColorPickerPalette::for_theme(snap.dark_mode);
        let vp = window.viewport_size();
        let vw: f32 = vp.width.into();
        let vh: f32 = vp.height.into();
        let placement = layout::compute_popup_placement(vw, vh);
        let scrollable = placement.scroll_x || placement.scroll_y;

        let active_tab_body = match self.state.current_tab() {
            ColorPickerTab::Palette => self.render_palette_tab(palette, window, cx),
            ColorPickerTab::Value => self.render_value_tab(palette, snap.chinese, window, cx),
        };

        let card = div()
            .id("backgroundColorPicker")
            .occlude()
            .m_auto()
            .flex_shrink_0()
            .w(px(layout::POPUP_WIDTH))
            .h(px(layout::POPUP_HEIGHT))
            .p(px(layout::POPUP_INNER_PADDING))
            .rounded(px(layout::POPUP_RADIUS))
            .bg(rgb(palette.popup_bg_rgb))
            .border(px(layout::POPUP_BORDER_WIDTH))
            .border_color(rgba(palette.popup_border_rgba))
            .role(Role::Dialog)
            .track_focus(&self.dialog_focus)
            .key_context("OriginalColorPicker")
            .on_any_mouse_down(|_, _, cx| {
                cx.stop_propagation();
            })
            .when(!scrollable, |d| {
                d.on_scroll_wheel(|_, _, cx| {
                    cx.stop_propagation();
                })
            })
            .on_action(cx.listener(|this, _: &CloseModal, window, cx| {
                this.request_close(window, cx);
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| {
                this.request_close(window, cx);
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(Self::handle_dialog_key_down))
            .child(
                div()
                    .relative()
                    .w(px(layout::CONTENT_WIDTH))
                    .h(px(layout::CONTENT_HEIGHT))
                    .child(self.render_header(palette, close_scale, snap.chinese, cx))
                    .child(self.render_tabs(palette, snap.chinese, cx))
                    .child(active_tab_body)
                    .child(self.render_opacity_section(palette, snap.chinese, window, cx))
                    .child(self.render_footer(palette, snap.dark_mode, window, cx)),
            );

        anchored()
            .position(point(px(0.0), px(0.0)))
            .child(deferred(
                div()
                    .id(self.id.clone())
                    .occlude()
                    .w(px(vw))
                    .h(px(vh))
                    .rounded(px(snap.overlay_corner_radius))
                    .bg(rgba(palette.overlay_scrim_rgba))
                    .overflow_hidden()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.request_close(window, cx);
                        }),
                    )
                    .child(
                        div()
                            .id("color-picker-scroll-y")
                            .size_full()
                            .overflow_y_scroll()
                            .child(
                                div()
                                    .id("color-picker-scroll-x")
                                    .w_full()
                                    .min_h_full()
                                    .overflow_x_scroll()
                                    .flex()
                                    .child(card),
                            ),
                    ),
            ))
            .into_any_element()
    }
}

fn is_activate_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("enter")
        || key.eq_ignore_ascii_case("return")
        || key == " "
        || key.eq_ignore_ascii_case("space")
}

/// Paints the `274×16` opacity checkerboard using clipped quads instead of 72
/// nested layout nodes (`ColorPickerPopup.qml:142-145`).
struct AlphaCheckerboard {
    palette: ColorPickerPalette,
    style: StyleRefinement,
}

impl Styled for AlphaCheckerboard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl IntoElement for AlphaCheckerboard {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for AlphaCheckerboard {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = px(layout::ALPHA_SLIDER_WIDTH).into();
        style.size.height = px(layout::ALPHA_TRACK_HEIGHT).into();
        style.refine(&self.style);
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Window,
        _: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        _: &mut App,
    ) {
        window.paint_quad(quad(
            bounds,
            Corners::all(px(0.0)),
            rgb(self.palette.checker_light_rgb),
            Edges::all(px(0.0)),
            rgb(0x00_00_00),
            BorderStyle::Solid,
        ));
        let ox = bounds.origin.x;
        let oy = bounds.origin.y;
        for cell in layout::alpha_checker_dark_cells() {
            window.paint_quad(quad(
                Bounds {
                    origin: point(ox + px(cell.x), oy + px(cell.y)),
                    size: size(px(cell.width), px(cell.height)),
                },
                Corners::all(px(0.0)),
                rgb(self.palette.checker_dark_rgb),
                Edges::all(px(0.0)),
                rgb(0x00_00_00),
                BorderStyle::Solid,
            ));
        }
    }
}

/// Transparent hitbox overlay handling click + drag-outside + lost-capture
/// defense for both RGB and opacity sliders (matching `original_slider.rs`).
struct SliderDragOverlay {
    id: ElementId,
    entity: WeakEntity<OriginalColorPicker>,
    target: SliderTarget,
    handle_width: f32,
    style: StyleRefinement,
}

impl Styled for SliderDragOverlay {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl IntoElement for SliderDragOverlay {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for SliderDragOverlay {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        style.refine(&self.style);
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        _: &mut App,
    ) -> Self::PrepaintState {
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        _: &mut App,
    ) {
        window.set_cursor_style(CursorStyle::PointingHand, hitbox);

        let entity_down = self.entity.clone();
        let hitbox_down = hitbox.clone();
        let target = self.target;
        let handle_width = self.handle_width;
        window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble
                || ev.button != MouseButton::Left
                || !hitbox_down.is_hovered(window)
            {
                return;
            }
            window.prevent_default();
            cx.stop_propagation();

            let local_x: f32 = (ev.position - bounds.origin).x.into();
            let width: f32 = bounds.size.width.into();
            let normalized = layout::slider_normalized_from_x(local_x, width, handle_width);
            let _ = entity_down.update(cx, |this, cx| {
                this.handle_slider_down(target, normalized, window, cx);
            });
        });

        let entity_move = self.entity.clone();
        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let local_x: f32 = (ev.position - bounds.origin).x.into();
            let width: f32 = bounds.size.width.into();
            let normalized = layout::slider_normalized_from_x(local_x, width, handle_width);
            let primary_pressed = ev.pressed_button == Some(MouseButton::Left);
            let _ = entity_move.update(cx, |this, cx| {
                if this.state.active_drag() != Some(target) {
                    return;
                }
                this.handle_slider_move(normalized, primary_pressed, window, cx);
            });
        });

        let entity_up = self.entity.clone();
        window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
            if phase != DispatchPhase::Bubble || ev.button != MouseButton::Left {
                return;
            }
            let _ = entity_up.update(cx, |this, _| {
                if this.state.active_drag() == Some(target) {
                    this.handle_slider_up();
                }
            });
        });
    }
}
