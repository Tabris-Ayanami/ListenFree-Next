//! ListenFree-style Settings shortcut capture groups and independent reset
//! confirmation dialog (`SettingsPage.qml` category 7) implemented as a
//! reusable GPUI component with explicit host-injected state and intent outputs.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml` (lines 39-41, 128-139,
//!   275-279, 346-352, 401-429, 1099-1148, 1268-1281, 1690)
//! - `music_player_desktop/components/SettingsGroup.qml`
//! - `music_player_desktop/components/SettingsRow.qml`
//! - `music_player_desktop/components/SettingsSwitch.qml`
//! - `music_player_desktop/components/UiButton.qml`
//! - `music_player_desktop/components/AlertDialog.qml`
//! - `music_player_desktop/components/AppTheme.qml`
//! - `src/app/shortcut_service.h` / `src/app/shortcut_service.cpp`
//!
//! Explicit boundaries & honest differences:
//! - **No direct persistence, keymap mutation, Windows registration, or playback
//!   dispatch**: hosts inject [`ShortcutHostSnapshot`] and handle
//!   [`ShortcutIntent`]. Unwired hosts should pass
//!   [`ShortcutHostSnapshot::unwired_defaults`]. No setting or hotkey save is
//!   ever faked locally.
//! - **Capture isolation**: while recording, [`ShortcutSettingsSection`]
//!   consumes every key event via `window.prevent_default()` and
//!   `cx.stop_propagation()`, and exposes [`Self::is_capturing`] plus
//!   [`Self::handle_external_key_down`] so the host shell does not dispatch
//!   player shortcuts during capture.
//! - **Static surface (NOT final Liquid Glass)**: renders the exact QML panel,
//!   border, pill, switch, notice, and AlertDialog surface tokens without
//!   fabricating blur or refraction.
//! - **Dark-mode active pill contrast**: `SettingsRow.qml:201` paints `"white"`
//!   text over `AppTheme.accent` (`#b5bdc5` dark, ~1.88:1 contrast; `#58636d`
//!   light, ~6.1:1). Preserved verbatim from QML and flagged for owner review.
//! - **Typography delta**: GPUI CE `Div` lacks `.letter_spacing(...)`, so QML's
//!   `0.3` letter spacing on uppercase section labels is omitted.
//! - **Original close glyph**: reuses the owner asset
//!   `!bundled:icons/listenfree-close.svg` (`12×12`) already present in
//!   `rust/listenfree/assets/icons/` (without modifying `icons.rs`).
//! - **Responsive overflow**: at window widths `< 760px` (matching
//!   `original_settings.rs:560`), rows stack vertically instead of clipping.
//! - **Dialog scale motion**: scales the centered card bounds (`0.96 -> 1.0`)
//!   over `210ms` `OutCubic` while keeping text crisp at native resolution.
//! - **Zero idle redraws**: `window.request_animation_frame()` is requested
//!   only while a switch or dialog transition is actively animating; the
//!   `2400ms` notice uses a single one-shot executor timer.
//! - **Verification status**: `model.rs` and `layout.rs` are verified
//!   standalone via `rustc --edition=2024 --test -D warnings`. This GPUI view
//!   file requires Dot's crates cache / workspace build for full compile and
//!   Windows `RegisterHotKey` verification.

pub mod layout;
pub mod model;

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Render, ScrollAnchor, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Window, anchored, deferred, div, point,
    prelude::FluentBuilder, px, rgb, rgba,
};

use crate::ui::{
    components::{icons::icon, tooltip::build_tooltip},
    util::reduced_motion_enabled,
};

pub use self::layout::{ShortcutPalette, ShortcutRowMetrics};
pub use self::model::{
    CanonicalShortcut, CaptureKeyOutcome, OemKey, PhysicalKey, ShortcutAction,
    ShortcutBindingStatus, ShortcutCaptureSession, ShortcutGroup, ShortcutHostSnapshot,
    ShortcutIdentity, ShortcutIntent, ShortcutKeyEvent, ShortcutModifiers, ShortcutRowDisplay,
    ShortcutValidationError,
};

/// Owner `close.svg` asset already bundled under `rust/listenfree/assets/icons/`.
const LISTENFREE_CLOSE_ICON: &str = "!bundled:icons/listenfree-close.svg";

/// Callback invoked when the user emits an explicit shortcut intent to Dot.
pub type ShortcutIntentHandler = Box<dyn Fn(ShortcutIntent, &mut Window, &mut App) + 'static>;

/// Converts a GPUI `KeyDownEvent` into the device-independent model event.
/// NOTE: `ev.keystroke.modifiers.platform` maps to Windows/Meta (`MOD_WIN`) on
/// Windows. On macOS hosts Dot may normalize Command separately if needed.
fn to_model_key_event(ev: &KeyDownEvent) -> ShortcutKeyEvent {
    let mods = &ev.keystroke.modifiers;
    ShortcutKeyEvent::new(
        ev.keystroke.key.as_str(),
        ShortcutModifiers {
            ctrl: mods.control,
            alt: mods.alt,
            shift: mods.shift,
            meta: mods.platform,
        },
        ev.is_held,
        false,
    )
}

#[derive(Clone, Copy)]
struct SwitchMotionState {
    hovered: bool,
    target_on: bool,
    thumb_progress: f32,
    thumb_from: f32,
    thumb_started: Option<Instant>,
    color_progress: f32,
    color_from: f32,
    color_started: Option<Instant>,
}

impl SwitchMotionState {
    fn new(initial_on: bool) -> Self {
        let p = if initial_on { 1.0 } else { 0.0 };
        Self {
            hovered: false,
            target_on: initial_on,
            thumb_progress: p,
            thumb_from: p,
            thumb_started: None,
            color_progress: p,
            color_from: p,
            color_started: None,
        }
    }

    fn retarget(&mut self, next_on: bool, now: Instant, animate: bool) {
        if self.target_on == next_on {
            return;
        }
        self.target_on = next_on;
        let end = if next_on { 1.0 } else { 0.0 };
        if !animate {
            self.thumb_progress = end;
            self.thumb_from = end;
            self.thumb_started = None;
            self.color_progress = end;
            self.color_from = end;
            self.color_started = None;
        } else {
            self.thumb_from = self.thumb_progress;
            self.thumb_started = Some(now);
            self.color_from = self.color_progress;
            self.color_started = Some(now);
        }
    }

    fn advance(&mut self, now: Instant, motion_enabled: bool, bright_style: bool) -> bool {
        let target = if self.target_on { 1.0 } else { 0.0 };
        let mut active = false;

        let thumb_dur =
            layout::scaled_duration_ms(layout::SWITCH_THUMB_ANIM_MS, motion_enabled, bright_style);
        if let Some(start) = self.thumb_started {
            if thumb_dur <= 0.0 {
                self.thumb_progress = target;
                self.thumb_started = None;
            } else {
                let elapsed = now.saturating_duration_since(start).as_secs_f32() * 1000.0;
                let t = (elapsed / thumb_dur).clamp(0.0, 1.0);
                self.thumb_progress =
                    layout::lerp_f32(self.thumb_from, target, layout::ease_out_cubic(t));
                if t >= 1.0 {
                    self.thumb_progress = target;
                    self.thumb_started = None;
                } else {
                    active = true;
                }
            }
        } else {
            self.thumb_progress = target;
        }

        let color_dur =
            layout::scaled_duration_ms(layout::SWITCH_COLOR_ANIM_MS, motion_enabled, bright_style);
        if let Some(start) = self.color_started {
            if color_dur <= 0.0 {
                self.color_progress = target;
                self.color_started = None;
            } else {
                let elapsed = now.saturating_duration_since(start).as_secs_f32() * 1000.0;
                let t = (elapsed / color_dur).clamp(0.0, 1.0);
                self.color_progress = layout::lerp_f32(self.color_from, target, t);
                if t >= 1.0 {
                    self.color_progress = target;
                    self.color_started = None;
                } else {
                    active = true;
                }
            }
        } else {
            self.color_progress = target;
        }

        active
    }
}

#[derive(Clone, Copy)]
struct DialogMotionState {
    open: bool,
    opacity: f32,
    opacity_from: f32,
    opacity_started: Option<Instant>,
    scale: f32,
    scale_from: f32,
    scale_started: Option<Instant>,
    last_group: ShortcutGroup,
}

impl DialogMotionState {
    fn new() -> Self {
        Self {
            open: false,
            opacity: 0.0,
            opacity_from: 0.0,
            opacity_started: None,
            scale: layout::DIALOG_INITIAL_SCALE,
            scale_from: layout::DIALOG_INITIAL_SCALE,
            scale_started: None,
            last_group: ShortcutGroup::Application,
        }
    }

    fn sync_open(&mut self, group: Option<ShortcutGroup>, now: Instant, motion_enabled: bool) {
        let should_open = group.is_some();
        if let Some(g) = group {
            self.last_group = g;
        }
        if self.open == should_open {
            return;
        }
        self.open = should_open;
        let to_opacity = if should_open { 1.0 } else { 0.0 };
        let to_scale = if should_open {
            1.0
        } else {
            layout::DIALOG_INITIAL_SCALE
        };
        if !motion_enabled {
            self.opacity = to_opacity;
            self.opacity_from = to_opacity;
            self.opacity_started = None;
            self.scale = to_scale;
            self.scale_from = to_scale;
            self.scale_started = None;
        } else {
            self.opacity_from = self.opacity;
            self.opacity_started = Some(now);
            self.scale_from = self.scale;
            self.scale_started = Some(now);
        }
    }

    fn advance(&mut self, now: Instant, motion_enabled: bool, bright_style: bool) -> bool {
        let to_opacity = if self.open { 1.0 } else { 0.0 };
        let to_scale = if self.open {
            1.0
        } else {
            layout::DIALOG_INITIAL_SCALE
        };
        let mut active = false;

        let op_dur = layout::scaled_duration_ms(
            layout::DIALOG_OPACITY_ANIM_MS,
            motion_enabled,
            bright_style,
        );
        if let Some(start) = self.opacity_started {
            if op_dur <= 0.0 {
                self.opacity = to_opacity;
                self.opacity_started = None;
            } else {
                let elapsed = now.saturating_duration_since(start).as_secs_f32() * 1000.0;
                let t = (elapsed / op_dur).clamp(0.0, 1.0);
                self.opacity =
                    layout::lerp_f32(self.opacity_from, to_opacity, layout::ease_out_cubic(t));
                if t >= 1.0 {
                    self.opacity = to_opacity;
                    self.opacity_started = None;
                } else {
                    active = true;
                }
            }
        } else {
            self.opacity = to_opacity;
        }

        let sc_dur =
            layout::scaled_duration_ms(layout::DIALOG_SCALE_ANIM_MS, motion_enabled, bright_style);
        if let Some(start) = self.scale_started {
            if sc_dur <= 0.0 {
                self.scale = to_scale;
                self.scale_started = None;
            } else {
                let elapsed = now.saturating_duration_since(start).as_secs_f32() * 1000.0;
                let t = (elapsed / sc_dur).clamp(0.0, 1.0);
                self.scale = layout::lerp_f32(self.scale_from, to_scale, layout::ease_out_cubic(t));
                if t >= 1.0 {
                    self.scale = to_scale;
                    self.scale_started = None;
                } else {
                    active = true;
                }
            }
        } else {
            self.scale = to_scale;
        }

        active
    }

    fn is_visible(&self) -> bool {
        self.opacity > 0.001
    }
}

/// Reusable GPUI entity rendering ListenFree's original two shortcut groups
/// (`应用内快捷键` and `全局快捷键`) plus the group-independent reset
/// confirmation modal and error notice toast.
pub struct ShortcutSettingsSection {
    snapshot: ShortcutHostSnapshot,
    session: ShortcutCaptureSession,
    filter_text: String,
    category_label: String,
    motion_enabled: bool,
    bright_style: bool,
    on_intent: Option<ShortcutIntentHandler>,
    capture_focus: FocusHandle,
    dialog_focus: FocusHandle,
    switch_motion: [SwitchMotionState; 2],
    pill_hovered: [bool; ShortcutAction::TOTAL_COUNT],
    clear_hovered: [bool; ShortcutAction::TOTAL_COUNT],
    reset_hovered: [bool; 2],
    dialog_cancel_hovered: bool,
    dialog_cancel_pressed: bool,
    dialog_confirm_hovered: bool,
    dialog_confirm_pressed: bool,
    dialog_motion: DialogMotionState,
    notice_generation: u64,
    anchors: Option<[ScrollAnchor; ShortcutAction::TOTAL_COUNT]>,
    pending_proposal: Option<(ShortcutAction, CanonicalShortcut)>,
}

impl ShortcutSettingsSection {
    pub fn new(snapshot: ShortcutHostSnapshot, chinese: bool, cx: &mut Context<Self>) -> Self {
        meliora_ui_core::canvas_background::observe_palette(cx, |_, cx| cx.notify()).detach();
        let app_on = snapshot.application_enabled;
        let global_on = snapshot.global_enabled;
        Self {
            snapshot,
            session: ShortcutCaptureSession::new(chinese),
            filter_text: String::new(),
            category_label: if chinese {
                "快捷键".to_owned()
            } else {
                "Shortcuts".to_owned()
            },
            motion_enabled: true,
            bright_style: false,
            on_intent: None,
            capture_focus: cx.focus_handle(),
            dialog_focus: cx.focus_handle(),
            switch_motion: [
                SwitchMotionState::new(app_on),
                SwitchMotionState::new(global_on),
            ],
            pill_hovered: [false; ShortcutAction::TOTAL_COUNT],
            clear_hovered: [false; ShortcutAction::TOTAL_COUNT],
            reset_hovered: [false; 2],
            dialog_cancel_hovered: false,
            dialog_cancel_pressed: false,
            dialog_confirm_hovered: false,
            dialog_confirm_pressed: false,
            dialog_motion: DialogMotionState::new(),
            notice_generation: 0,
            anchors: None,
            pending_proposal: None,
        }
    }

    pub(crate) fn set_scroll_handle(&mut self, handle: ScrollHandle) {
        self.anchors = Some(std::array::from_fn(|_| {
            ScrollAnchor::for_handle(handle.clone())
        }));
    }

    pub fn set_on_intent(&mut self, handler: ShortcutIntentHandler) {
        self.on_intent = Some(handler);
    }

    pub fn set_chinese(&mut self, chinese: bool, cx: &mut Context<Self>) {
        self.session.set_chinese(chinese);
        self.category_label = if chinese {
            "快捷键".to_owned()
        } else {
            "Shortcuts".to_owned()
        };
        cx.notify();
    }

    pub fn set_filter_text(&mut self, filter: impl Into<String>, cx: &mut Context<Self>) {
        self.filter_text = filter.into();
        cx.notify();
    }

    pub fn set_motion_prefs(
        &mut self,
        motion_enabled: bool,
        bright_style: bool,
        cx: &mut Context<Self>,
    ) {
        self.motion_enabled = motion_enabled;
        self.bright_style = bright_style;
        cx.notify();
    }

    pub fn is_capturing(&self) -> bool {
        self.session.is_capturing()
    }

    pub fn capture_focus_handle(&self) -> &FocusHandle {
        &self.capture_focus
    }

    pub fn snapshot(&self) -> &ShortcutHostSnapshot {
        &self.snapshot
    }

    pub fn session(&self) -> &ShortcutCaptureSession {
        &self.session
    }

    /// Consumes a one-shot request to scroll the conflicting row into view.
    /// Hosts wrapping this component inside a scrollable Settings body should
    /// check this after updates and scroll to `("lf-shortcut-row", action.index())`.
    pub fn take_scroll_to_conflict(&mut self) -> Option<ShortcutAction> {
        self.session.take_scroll_to_conflict()
    }

    /// Refreshes host-owned bindings, enable flags, availability, and errors.
    pub fn sync_snapshot(&mut self, snapshot: ShortcutHostSnapshot, cx: &mut Context<Self>) {
        let now = Instant::now();
        let animate = self.effective_motion_enabled(cx);
        let prev_notice = self.session.notice().map(str::to_owned);
        self.switch_motion[ShortcutGroup::Application.index()].retarget(
            snapshot.application_enabled,
            now,
            animate,
        );
        self.switch_motion[ShortcutGroup::Global.index()].retarget(
            snapshot.global_enabled,
            now,
            animate,
        );
        if let Some((action, key)) = self.pending_proposal.take()
            && action.group() == ShortcutGroup::Global
            && snapshot.host_error.is_some()
            && snapshot.binding(action) != key.format_portable()
        {
            let _ = self.session.begin_capture(action, &snapshot);
        }
        let _cancelled = self.session.sync_snapshot(&snapshot);
        self.snapshot = snapshot;
        if self.session.notice().map(str::to_owned) != prev_notice
            && self.session.notice().is_some()
        {
            self.schedule_notice_dismiss(cx);
        }
        cx.notify();
    }

    /// Lifecycle hook matching `SettingsPage.qml:39`.
    pub fn on_category_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(intent) = self.session.on_category_changed() {
            self.emit_intent(intent, window, cx);
        }
        self.dialog_motion
            .sync_open(None, Instant::now(), self.effective_motion_enabled(cx));
        cx.notify();
    }

    /// Lifecycle hook matching `SettingsPage.qml:40`.
    pub fn on_visibility_changed(
        &mut self,
        visible: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(intent) = self.session.on_visibility_changed(visible) {
            self.emit_intent(intent, window, cx);
            cx.notify();
        }
    }

    /// Lifecycle hook matching `shortcut_service.cpp:207`.
    pub fn on_window_deactivated(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(intent) = self.session.on_window_deactivated() {
            self.emit_intent(intent, window, cx);
            cx.notify();
        }
    }

    /// Host-level key interception guard. Call before dispatching app shortcuts:
    /// returns `true` whenever recording consumed the event so player controls
    /// can never misfire mid-capture.
    pub fn handle_external_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.session.reset_dialog_group().is_some() {
            if ev.keystroke.key.eq_ignore_ascii_case("escape")
                && !ev.keystroke.modifiers.control
                && !ev.keystroke.modifiers.alt
                && !ev.keystroke.modifiers.shift
                && !ev.keystroke.modifiers.platform
            {
                window.prevent_default();
                cx.stop_propagation();
                self.cancel_reset_dialog(window, cx);
                return true;
            }
            return false;
        }
        if !self.session.is_capturing() {
            return false;
        }
        window.prevent_default();
        cx.stop_propagation();
        self.process_capture_key(ev, window, cx);
        true
    }

    fn effective_motion_enabled(&self, cx: &App) -> bool {
        self.motion_enabled && !reduced_motion_enabled(cx)
    }

    fn emit_intent(&mut self, intent: ShortcutIntent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handler) = self.on_intent.take() {
            handler(intent, window, cx);
            self.on_intent = Some(handler);
        }
    }

    fn emit_intents(
        &mut self,
        intents: Vec<ShortcutIntent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for intent in intents {
            self.emit_intent(intent, window, cx);
        }
    }

    fn schedule_notice_dismiss(&mut self, cx: &mut Context<Self>) {
        self.notice_generation = self.notice_generation.wrapping_add(1);
        let generation = self.notice_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(layout::NOTICE_DURATION_MS))
                .await;
            this.update(cx, |view, cx| {
                if view.notice_generation == generation {
                    view.session.clear_notice();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn begin_capture(
        &mut self,
        action: ShortcutAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(intent) = self.session.begin_capture(action, &self.snapshot) {
            self.capture_focus.focus(window, cx);
            self.emit_intent(intent, window, cx);
            cx.notify();
        }
    }

    fn clear_binding(
        &mut self,
        action: ShortcutAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let intents = self.session.clear_binding(action, &self.snapshot);
        if !intents.is_empty() {
            self.emit_intents(intents, window, cx);
            cx.notify();
        }
    }

    fn toggle_group(&mut self, group: ShortcutGroup, window: &mut Window, cx: &mut Context<Self>) {
        let intents = self.session.toggle_group(group, &self.snapshot);
        if !intents.is_empty() {
            self.emit_intents(intents, window, cx);
            cx.notify();
        }
    }

    fn open_reset_dialog(
        &mut self,
        group: ShortcutGroup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let intents = self.session.request_reset_group(group, &self.snapshot);
        if !intents.is_empty() {
            self.dialog_motion.sync_open(
                self.session.reset_dialog_group(),
                Instant::now(),
                self.effective_motion_enabled(cx),
            );
            self.dialog_focus.focus(window, cx);
            self.emit_intents(intents, window, cx);
            cx.notify();
        }
    }

    fn confirm_reset_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(intent) = self.session.confirm_reset_group() {
            self.dialog_motion
                .sync_open(None, Instant::now(), self.effective_motion_enabled(cx));
            self.emit_intent(intent, window, cx);
            cx.notify();
        }
    }

    fn cancel_reset_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(intent) = self.session.cancel_reset_group() {
            self.dialog_motion
                .sync_open(None, Instant::now(), self.effective_motion_enabled(cx));
            self.emit_intent(intent, window, cx);
            cx.notify();
        }
    }

    fn process_capture_key(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.process_model_key(to_model_key_event(ev), true, window, cx);
    }

    #[cfg(windows)]
    pub(crate) fn handle_registered_key(
        &mut self,
        key: CanonicalShortcut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.session.is_capturing() {
            return false;
        }
        let (name, keypad) = match key.key {
            PhysicalKey::NumpadDigit(n) => (n.to_string(), true),
            other => (other.portable_name(), false),
        };
        self.process_model_key(
            ShortcutKeyEvent::new(name, key.modifiers, false, keypad),
            false,
            window,
            cx,
        );
        true
    }

    fn process_model_key(
        &mut self,
        key_ev: ShortcutKeyEvent,
        latch: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let outcome = self.session.handle_key_event(&key_ev, &self.snapshot);
        match outcome {
            CaptureKeyOutcome::NotCapturing
            | CaptureKeyOutcome::IgnoredRepeat
            | CaptureKeyOutcome::IgnoredModifier => {}
            CaptureKeyOutcome::Cancelled { intent } => {
                self.emit_intent(intent, window, cx);
                cx.notify();
            }
            CaptureKeyOutcome::Rejected { .. } => {
                self.schedule_notice_dismiss(cx);
                cx.notify();
            }
            CaptureKeyOutcome::Proposed {
                intent,
                action,
                binding,
            } => {
                self.pending_proposal = Some((action, binding));
                if latch {
                    super::shortcut_host::suppress_held_key(binding, cx);
                }
                self.emit_intent(intent, window, cx);
                cx.notify();
            }
        }
    }

    fn row_matches_filter(
        &self,
        group: ShortcutGroup,
        title: &str,
        detail: &str,
        value_or_action: &str,
    ) -> bool {
        model::matches_filter(
            &self.filter_text,
            &self.category_label,
            group,
            title,
            detail,
            value_or_action,
            self.session.is_chinese(),
        )
    }

    fn render_row_shell(
        &self,
        id: (&'static str, usize),
        title: SharedString,
        detail: SharedString,
        detail_is_error: bool,
        enabled: bool,
        metrics: ShortcutRowMetrics,
        palette: ShortcutPalette,
        control: AnyElement,
    ) -> AnyElement {
        let detail_color = if detail_is_error {
            palette.error_rgb
        } else {
            palette.secondary_text_rgb
        };
        let detail_tooltip = detail.clone();

        div()
            .id(id)
            .anchor_scroll(if id.0 == "lf-shortcut-row" {
                self.anchors.as_ref().map(|a| a[id.1].clone())
            } else {
                None
            })
            .w_full()
            .min_h(px(metrics.min_row_height))
            .flex()
            .when(metrics.compact, |this| {
                this.flex_col()
                    .py(px(layout::ROW_COMPACT_PAD_Y))
                    .gap(px(layout::ROW_COMPACT_GAP))
            })
            .when(!metrics.compact, |this| {
                this.flex_row()
                    .items_center()
                    .gap(px(layout::ROW_TEXT_EDITOR_GAP))
            })
            .opacity(if enabled {
                1.0
            } else {
                layout::ROW_DISABLED_OPACITY
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(0.0))
                    .when(!metrics.compact, |this| this.flex_1())
                    .when(metrics.compact, |this| this.w_full())
                    .gap(px(layout::ROW_TEXT_LINE_GAP))
                    .child(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(layout::ROW_TITLE_FONT_SIZE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.primary_text_rgb))
                            .child(title),
                    )
                    .child(
                        div()
                            .id((id.0, id.1 + 1000))
                            .w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(layout::ROW_DETAIL_FONT_SIZE))
                            .text_color(rgb(detail_color))
                            .tooltip(build_tooltip(detail_tooltip))
                            .child(detail),
                    ),
            )
            .child(
                div()
                    .when(!metrics.compact, |this| {
                        this.w(px(layout::ROW_EDITOR_WIDTH)).flex_shrink_0()
                    })
                    .when(metrics.compact, |this| this.w_full())
                    .h(px(layout::ROW_EDITOR_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_end()
                    .child(control),
            )
            .into_any_element()
    }

    fn render_switch_control(
        &self,
        group: ShortcutGroup,
        palette: ShortcutPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let g_idx = group.index();
        let enabled = self.snapshot.is_group_interactive(group);
        let state = self.switch_motion[g_idx];
        let track_rgba = if !enabled {
            (palette.switch_disabled_rgb << 8) | 0xFF
        } else {
            layout::lerp_rgb_to_rgba(
                palette.switch_off_rgb,
                palette.switch_on_rgb,
                state.color_progress,
            )
        };
        let thumb_x = layout::switch_thumb_x(state.thumb_progress);
        let opacity = if !enabled {
            layout::SWITCH_DISABLED_OPACITY
        } else if state.hovered {
            layout::SWITCH_HOVER_OPACITY
        } else {
            layout::SWITCH_IDLE_OPACITY
        };

        let label = group.toggle_title(self.session.is_chinese());
        let tooltip = if self.snapshot.group_toggle_pending[g_idx] {
            Some(SharedString::from(model::pending_status_label(
                self.session.is_chinese(),
            )))
        } else if !self.snapshot.group_available[g_idx] {
            self.snapshot.group_unavailable_reason[g_idx]
                .as_ref()
                .map(|r| SharedString::from(r.clone()))
        } else {
            Some(SharedString::from(label))
        };

        div()
            .id(("lf-shortcut-switch", g_idx))
            .relative()
            .w(px(layout::SWITCH_WIDTH))
            .h(px(layout::SWITCH_HEIGHT))
            .rounded(px(layout::SWITCH_RADIUS))
            .bg(rgba(track_rgba))
            .opacity(opacity)
            .flex_shrink_0()
            .when_some(tooltip, |this, tip| this.tooltip(build_tooltip(tip)))
            .when(enabled, |this| {
                this.tab_index(0)
                    .role(gpui::Role::Button)
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, yes: &bool, _, cx| {
                        this.switch_motion[g_idx].hovered = *yes;
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.toggle_group(group, window, cx);
                    }))
            })
            .child(
                div()
                    .absolute()
                    .left(px(thumb_x))
                    .top(px(layout::SWITCH_THUMB_INSET))
                    .size(px(layout::SWITCH_THUMB_SIZE))
                    .rounded(px(layout::SWITCH_THUMB_RADIUS))
                    .bg(rgb(0xFF_FF_FF))
                    .border_1()
                    .border_color(rgba(palette.switch_thumb_border_rgba)),
            )
            .into_any_element()
    }

    fn render_shortcut_row_control(
        &self,
        action: ShortcutAction,
        display: &ShortcutRowDisplay,
        metrics: ShortcutRowMetrics,
        palette: ShortcutPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let idx = action.index();
        let chinese = self.session.is_chinese();
        let hovered = self.pill_hovered[idx];
        let clear_hovered = self.clear_hovered[idx];
        let active_pill = display.is_recording || (hovered && display.enabled);

        let pill_bg = if active_pill {
            palette.accent_rgb
        } else {
            palette.pill_bg_rgb
        };
        let pill_border = if display.is_conflict_border {
            palette.error_rgb
        } else if active_pill {
            palette.accent_rgb
        } else {
            palette.pill_border_rgb
        };
        let pill_text_color = if active_pill {
            0xFF_FF_FF
        } else {
            palette.primary_text_rgb
        };

        let binding_label: SharedString = display.binding_text.clone().into();
        let clear_tooltip: SharedString =
            model::clear_button_label(action.title(chinese), chinese).into();

        let pill = div()
            .id(("lf-shortcut-pill", idx))
            .min_w(px(layout::PILL_MIN_WIDTH))
            .max_w(px(metrics.pill_max_width))
            .h(px(layout::PILL_HEIGHT))
            .px(px(layout::PILL_HORIZONTAL_PADDING_TOTAL * 0.5))
            .rounded(px(layout::PILL_RADIUS))
            .bg(rgb(pill_bg))
            .border_1()
            .border_color(rgb(pill_border))
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .tooltip(build_tooltip(binding_label.clone()))
            .when(display.enabled, |this| {
                this.tab_index(0)
                    .role(gpui::Role::Button)
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, yes: &bool, _, cx| {
                        this.pill_hovered[idx] = *yes;
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.begin_capture(action, window, cx);
                    }))
            })
            .child(
                div()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(layout::PILL_FONT_SIZE))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(pill_text_color))
                    .child(binding_label),
            );

        let clear_btn = div()
            .id(("lf-shortcut-clear", idx))
            .w(px(layout::CLEAR_BUTTON_WIDTH))
            .h(px(layout::CLEAR_BUTTON_HEIGHT))
            .rounded(px(8.0))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .opacity(if display.clear_enabled { 1.0 } else { 0.42 })
            .when(clear_hovered && display.clear_enabled, |this| {
                this.bg(rgba(palette.action_hover_rgba))
            })
            .tooltip(build_tooltip(clear_tooltip))
            .when(display.clear_enabled, |this| {
                this.tab_index(0)
                    .role(gpui::Role::Button)
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, yes: &bool, _, cx| {
                        this.clear_hovered[idx] = *yes;
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.clear_binding(action, window, cx);
                    }))
            })
            .child(
                icon(LISTENFREE_CLOSE_ICON)
                    .size(px(layout::CLEAR_ICON_SIZE))
                    .text_color(rgb(palette.secondary_text_rgb)),
            );

        div()
            .id(("lf-shortcut-editor", idx))
            .w_full()
            .h(px(layout::ROW_EDITOR_HEIGHT))
            .flex()
            .items_center()
            .justify_end()
            .gap(px(layout::PILL_CLEAR_RESERVE - layout::CLEAR_BUTTON_WIDTH))
            .when(display.is_recording, |this| {
                // Cancel recording on click outside this active row's editor
                // so clicking the row's own `×` still clears cleanly.
                this.on_mouse_down_out(cx.listener(|this, _, window, cx| {
                    if let Some(intent) = this.session.on_outside_mouse_down() {
                        this.emit_intent(intent, window, cx);
                        cx.notify();
                    }
                }))
            })
            .child(pill)
            .child(clear_btn)
            .into_any_element()
    }

    fn render_reset_action_control(
        &self,
        group: ShortcutGroup,
        palette: ShortcutPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let g_idx = group.index();
        let chinese = self.session.is_chinese();
        let enabled = self.snapshot.is_reset_interactive(group);
        let hovered = self.reset_hovered[g_idx];
        let active = hovered && enabled;
        let label: SharedString = if self.snapshot.group_reset_pending[g_idx] {
            model::pending_status_label(chinese).into()
        } else {
            group.reset_action_label(chinese).into()
        };

        div()
            .id(("lf-shortcut-reset", g_idx))
            .min_w(px(layout::PILL_MIN_WIDTH))
            .h(px(layout::PILL_HEIGHT))
            .px(px(layout::PILL_HORIZONTAL_PADDING_TOTAL * 0.5))
            .rounded(px(layout::PILL_RADIUS))
            .bg(rgb(if active {
                palette.accent_rgb
            } else {
                palette.pill_bg_rgb
            }))
            .border_1()
            .border_color(rgb(if active {
                palette.accent_rgb
            } else {
                palette.pill_border_rgb
            }))
            .flex()
            .items_center()
            .justify_center()
            .when(enabled, |this| {
                this.tab_index(0)
                    .role(gpui::Role::Button)
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, yes: &bool, _, cx| {
                        this.reset_hovered[g_idx] = *yes;
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_reset_dialog(group, window, cx);
                    }))
            })
            .child(
                div()
                    .text_size(px(layout::PILL_FONT_SIZE))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(if active {
                        0xFF_FF_FF
                    } else {
                        palette.primary_text_rgb
                    }))
                    .child(label),
            )
            .into_any_element()
    }

    fn render_dialog_button(
        &self,
        id: &'static str,
        label: SharedString,
        emphasized: bool,
        hovered: bool,
        pressed: bool,
        palette: ShortcutPalette,
        on_hover: impl Fn(&bool, &mut Window, &mut App) + 'static,
        on_press: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static,
        on_release: impl Fn(&gpui::MouseUpEvent, &mut Window, &mut App) + 'static,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let bg = if pressed {
            palette.action_pressed_rgba
        } else if hovered {
            palette.action_hover_rgba
        } else {
            palette.action_surface_rgba
        };
        let dark = palette.dialog_title_rgb > 0x80_80_80;
        let _ = bg;
        let scale = if pressed {
            layout::UI_BUTTON_PRESSED_SCALE
        } else {
            1.0
        };
        let h = layout::UI_BUTTON_HEIGHT * scale;

        div()
            .id(id)
            .min_w(px(layout::UI_BUTTON_MIN_WIDTH * scale))
            .h(px(h))
            .px(px(layout::UI_BUTTON_PAD_X_TOTAL * 0.5 + 4.0))
            .rounded_full()
            .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
            .shadow(vec![meliora_ui_core::glass::pill_shadow(dark)])
            .bg(if emphasized {
                if pressed {
                    rgba(0xd64848_ee)
                } else if hovered {
                    rgba(0xd64848_d8)
                } else {
                    rgba(0xd64848_c4)
                }
            } else if pressed {
                meliora_ui_core::glass::pill_tint(dark, true)
            } else if hovered {
                meliora_ui_core::glass::pill_hover_tint(dark, false)
            } else {
                meliora_ui_core::glass::pill_tint(dark, false)
            })
            .border_1()
            .border_color(if emphasized {
                rgba(0xffffff_48)
            } else {
                meliora_ui_core::glass::rim_border(dark)
            })
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_hover(on_hover)
            .on_mouse_down(MouseButton::Left, on_press)
            .on_mouse_up(MouseButton::Left, on_release)
            .tab_index(0)
            .role(gpui::Role::Button)
            .on_click(on_click)
            .child(
                div()
                    .text_size(px(layout::UI_BUTTON_FONT_SIZE))
                    .font_weight(if emphasized {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if emphasized {
                        rgb(0xffffff)
                    } else {
                        rgb(palette.dialog_title_rgb)
                    })
                    .child(label),
            )
            .into_any_element()
    }

    fn render_reset_dialog(
        &self,
        viewport_w: f32,
        viewport_h: f32,
        palette: ShortcutPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let group = self
            .session
            .reset_dialog_group()
            .unwrap_or(self.dialog_motion.last_group);
        let chinese = self.session.is_chinese();
        let base_w = layout::reset_dialog_card_width(viewport_w);
        let card_w = base_w * self.dialog_motion.scale;
        let card_min_h = layout::DIALOG_CARD_MIN_HEIGHT * self.dialog_motion.scale;

        let cancel_btn = self.render_dialog_button(
            "lf-shortcut-reset-cancel",
            ShortcutGroup::reset_dialog_cancel_label(chinese).into(),
            false,
            self.dialog_cancel_hovered,
            self.dialog_cancel_pressed,
            palette,
            cx.listener(|this, yes: &bool, _, cx| {
                this.dialog_cancel_hovered = *yes;
                if !*yes {
                    this.dialog_cancel_pressed = false;
                }
                cx.notify();
            }),
            cx.listener(|this, _, _, cx| {
                this.dialog_cancel_pressed = true;
                cx.notify();
            }),
            cx.listener(|this, _, _, cx| {
                this.dialog_cancel_pressed = false;
                cx.notify();
            }),
            cx.listener(|this, _, window, cx| {
                this.cancel_reset_dialog(window, cx);
            }),
        );

        let confirm_btn = self.render_dialog_button(
            "lf-shortcut-reset-confirm",
            ShortcutGroup::reset_dialog_confirm_label(chinese).into(),
            true,
            self.dialog_confirm_hovered,
            self.dialog_confirm_pressed,
            palette,
            cx.listener(|this, yes: &bool, _, cx| {
                this.dialog_confirm_hovered = *yes;
                if !*yes {
                    this.dialog_confirm_pressed = false;
                }
                cx.notify();
            }),
            cx.listener(|this, _, _, cx| {
                this.dialog_confirm_pressed = true;
                cx.notify();
            }),
            cx.listener(|this, _, _, cx| {
                this.dialog_confirm_pressed = false;
                cx.notify();
            }),
            cx.listener(|this, _, window, cx| {
                this.confirm_reset_dialog(window, cx);
            }),
        );

        anchored()
            .position(point(px(0.0), px(0.0)))
            .child(deferred(
                div()
                    .id("lf-shortcut-reset-scrim")
                    .occlude()
                    .w(px(viewport_w))
                    .h(px(viewport_h))
                    .bg(rgba(palette.scrim_rgba))
                    .opacity(self.dialog_motion.opacity)
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.cancel_reset_dialog(window, cx);
                    }))
                    .child(
                        div()
                            .id("lf-shortcut-reset-card")
                            .occlude()
                            .w(px(card_w))
                            .min_h(px(card_min_h))
                            .rounded(px(24.0))
                            .p(px(layout::DIALOG_CARD_PAD))
                            .backdrop_filter(meliora_ui_core::glass::Material::Sheet.filters())
                            .bg(meliora_ui_core::glass::Material::Sheet.tint(palette.dialog_bg_rgba))
                            .border_1()
                            .border_color(meliora_ui_core::glass::rim_border(palette.dialog_title_rgb > 0x80_80_80))
                            .shadow_lg()
                            .role(gpui::Role::Dialog)
                            .track_focus(&self.dialog_focus)
                            .key_context("ListenFreeShortcutCapture")
                            .on_any_mouse_down(|_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_scroll_wheel(|_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                                if ev.keystroke.key.eq_ignore_ascii_case("escape")
                                    && !ev.keystroke.modifiers.control
                                    && !ev.keystroke.modifiers.alt
                                    && !ev.keystroke.modifiers.shift
                                    && !ev.keystroke.modifiers.platform
                                {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                    this.cancel_reset_dialog(window, cx);
                                }
                            }))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(layout::DIALOG_CONTENT_SPACING))
                            .child(
                                div()
                                    .w_full()
                                    .text_center()
                                    .text_size(px(layout::DIALOG_TITLE_FONT_SIZE))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(palette.dialog_title_rgb))
                                    .child(ShortcutGroup::reset_dialog_title(chinese)),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_center()
                                    .text_size(px(layout::DIALOG_MESSAGE_FONT_SIZE))
                                    .line_height(px(layout::DIALOG_MESSAGE_LINE_HEIGHT))
                                    .text_color(rgb(palette.dialog_message_rgb))
                                    .child(group.reset_dialog_message(chinese)),
                            )
                            .child(
                                div()
                                    .pt(px(2.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(layout::DIALOG_BUTTON_GAP))
                                    .child(cancel_btn)
                                    .child(confirm_btn),
                            ),
                    ),
            ))
            .into_any_element()
    }
}

impl Render for ShortcutSettingsSection {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(action) = self.take_scroll_to_conflict()
            && let Some(anchors) = &self.anchors
        {
            anchors[action.index()].scroll_to(window, cx);
        }
        let now = Instant::now();
        let motion_enabled = self.effective_motion_enabled(cx);
        let mut animating = false;
        for sw in &mut self.switch_motion {
            animating |= sw.advance(now, motion_enabled, self.bright_style);
        }
        self.dialog_motion
            .sync_open(self.session.reset_dialog_group(), now, motion_enabled);
        animating |= self
            .dialog_motion
            .advance(now, motion_enabled, self.bright_style);
        if animating {
            window.request_animation_frame();
        }

        let dark_mode = meliora_ui_core::canvas_background::is_dark_theme(cx);
        let dark_canvas = meliora_ui_core::canvas_background::is_dark_canvas(cx);
        let palette = ShortcutPalette::for_theme(dark_mode);
        let chinese = self.session.is_chinese();
        let viewport = window.viewport_size();
        let viewport_w = f32::from(viewport.width);
        let viewport_h = f32::from(viewport.height);
        let card_inner_w = layout::settings_card_inner_width(viewport_w);
        let row_metrics = ShortcutRowMetrics::compute(card_inner_w, viewport_w, 0.0, true);
        let non_shortcut_metrics =
            ShortcutRowMetrics::compute(card_inner_w, viewport_w, 0.0, false);

        let mut root = div()
            .id("lf-shortcut-settings-section")
            .w_full()
            .flex()
            .flex_col()
            .gap(px(layout::SETTINGS_BODY_SPACING))
            .role(gpui::Role::Group)
            .track_focus(&self.capture_focus)
            .when(self.session.is_capturing(), |d| {
                d.key_context("ListenFreeShortcutCapture")
            })
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if this.session.is_capturing() {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.process_capture_key(ev, window, cx);
                }
            }));

        for group in ShortcutGroup::ALL {
            let mut rows_el: Vec<AnyElement> = Vec::new();

            // 1. Controlled group enable toggle row.
            let toggle_title = group.toggle_title(chinese);
            let toggle_detail = if !self.snapshot.group_available[group.index()] {
                self.snapshot.group_unavailable_reason[group.index()]
                    .as_deref()
                    .unwrap_or_else(|| group.toggle_detail(chinese))
                    .to_owned()
            } else {
                group.toggle_detail(chinese).to_owned()
            };
            if self.row_matches_filter(group, toggle_title, &toggle_detail, "") {
                let control = self.render_switch_control(group, palette, cx);
                rows_el.push(self.render_row_shell(
                    ("lf-shortcut-toggle-row", group.index()),
                    toggle_title.into(),
                    toggle_detail.into(),
                    false,
                    self.snapshot.is_group_interactive(group),
                    non_shortcut_metrics,
                    palette,
                    control,
                ));
            }

            // 2. Five exact shortcut rows for this group.
            for action in group.actions().iter().copied() {
                let display = self.session.row_display(action, &self.snapshot);
                let title = action.title(chinese);
                let filter_value =
                    format!("{} {}", self.snapshot.binding(action), display.binding_text);
                if !self.row_matches_filter(group, title, &display.detail_text, &filter_value) {
                    continue;
                }
                let control =
                    self.render_shortcut_row_control(action, &display, row_metrics, palette, cx);
                rows_el.push(self.render_row_shell(
                    ("lf-shortcut-row", action.index()),
                    title.into(),
                    display.detail_text.into(),
                    display.is_error_detail,
                    display.enabled,
                    row_metrics,
                    palette,
                    control,
                ));
            }

            // 3. Independent group reset action row.
            let reset_title = group.reset_title(chinese);
            let reset_detail = group.reset_detail(chinese);
            let reset_label = group.reset_action_label(chinese);
            if self.row_matches_filter(group, reset_title, reset_detail, reset_label) {
                let control = self.render_reset_action_control(group, palette, cx);
                rows_el.push(self.render_row_shell(
                    ("lf-shortcut-reset-row", group.index()),
                    reset_title.into(),
                    reset_detail.into(),
                    false,
                    self.snapshot.is_reset_interactive(group),
                    non_shortcut_metrics,
                    palette,
                    control,
                ));
            }

            if rows_el.is_empty() {
                continue;
            }

            let mut card = div()
                .w_full()
                .px(px(layout::GROUP_CARD_PAD_X))
                .py(px(layout::GROUP_CARD_PAD_Y))
                .rounded(px(18.0))
                .backdrop_filter(meliora_ui_core::glass::Material::GlassCard.filters())
                .bg(meliora_ui_core::glass::Material::GlassCard.tint(if dark_mode {
                    0x1E_25_2F_CC
                } else {
                    0xFF_FF_FF_CC
                }))
                .border_1()
                .border_color(meliora_ui_core::glass::rim_border(dark_mode))
                .shadow(vec![meliora_ui_core::glass::contact_shadow(dark_mode)])
                .flex()
                .flex_col();

            for (i, row) in rows_el.into_iter().enumerate() {
                if i > 0 {
                    card = card.child(
                        div()
                            .w_full()
                            .h(px(layout::ROW_DIVIDER_HEIGHT))
                            .bg(rgba(palette.divider_rgba)),
                    );
                }
                card = card.child(row);
            }

            root = root.child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(layout::GROUP_HEADER_GAP))
                    .child(
                        div()
                            .text_size(px(layout::GROUP_SECTION_FONT_SIZE))
                            .text_color(rgb(if dark_canvas {
                                0xD4_DC_E5
                            } else {
                                0x4E_58_64
                            }))
                            .child(group.section_title(chinese).to_uppercase()),
                    )
                    .child(card),
            );
        }

        // Notice banner matching SettingsPage.qml:1268-1281 (2400ms auto-dismiss).
        if let Some(notice) = self.session.notice() {
            let notice_text: SharedString = notice.to_owned().into();
            let toast_w = layout::notice_width(viewport_w);
            root = root.child(
                anchored()
                    .position(point(
                        px((viewport_w - toast_w) / 2.),
                        px((viewport_h - layout::NOTICE_HEIGHT - 20.).max(0.)),
                    ))
                    .child(deferred(
                        div()
                            .w(px(toast_w))
                            .h(px(layout::NOTICE_HEIGHT))
                            .px(px(14.0))
                            .rounded(px(layout::NOTICE_RADIUS))
                            .bg(rgba(palette.notice_bg_rgba))
                            .border_1()
                            .border_color(rgb(palette.notice_border_rgb))
                            .shadow_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .w_full()
                                    .text_center()
                                    .text_ellipsis()
                                    .text_size(px(layout::NOTICE_FONT_SIZE))
                                    .text_color(rgb(palette.primary_text_rgb))
                                    .child(notice_text),
                            ),
                    )),
            );
        }

        // Reset confirmation modal matching AlertDialog.qml.
        if self.dialog_motion.is_visible() {
            root = root.child(self.render_reset_dialog(viewport_w, viewport_h, palette, cx));
        }

        root
    }
}
