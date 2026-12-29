//! Host-injected capture state machine. The original key normalization,
//! shortcut actions, validation and conflict rules are shared with the
//! independent playback core in meliora-settings.
pub use meliora_settings::shortcuts::*;

// ---------------------------------------------------------------------------
// Host-injected state snapshot & explicit user intents (zero fake success)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ShortcutBindingStatus {
    #[default]
    Idle,
    /// Candidate change sent to the host; awaiting persistence/registration.
    Pending,
    /// Host backend / OS registration not wired or unavailable on this platform.
    Unavailable { reason: String },
    /// Host reported a conflict with another action.
    Conflict { message: String },
    /// Host reported persistence or OS `RegisterHotKey` failure.
    RegistrationFailed { message: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutHostSnapshot {
    pub application_enabled: bool,
    pub global_enabled: bool,
    pub group_available: [bool; 2],
    pub group_unavailable_reason: [Option<String>; 2],
    pub group_toggle_pending: [bool; 2],
    pub group_reset_pending: [bool; 2],
    /// Committed real bindings indexed by `ShortcutAction::index()`.
    /// Empty string means unbound (`"未设置"` / `"Not set"`).
    pub bindings: [String; ShortcutAction::TOTAL_COUNT],
    pub row_status: [ShortcutBindingStatus; ShortcutAction::TOTAL_COUNT],
    pub host_error: Option<String>,
    pub host_conflict_key: Option<ShortcutAction>,
}

impl ShortcutHostSnapshot {
    /// Original QML/C++ defaults with both groups marked available. Intended
    /// for unit tests and hosts that have wired real application & global
    /// shortcut controllers.
    pub fn original_defaults() -> Self {
        Self {
            application_enabled: ShortcutGroup::Application.default_enabled(),
            global_enabled: ShortcutGroup::Global.default_enabled(),
            group_available: [true, true],
            group_unavailable_reason: [None, None],
            group_toggle_pending: [false, false],
            group_reset_pending: [false, false],
            bindings: std::array::from_fn(|i| ShortcutAction::ALL[i].default_binding().to_owned()),
            row_status: std::array::from_fn(|_| ShortcutBindingStatus::Idle),
            host_error: None,
            host_conflict_key: None,
        }
    }

    /// Honest default before Dot wires persistence and Windows hotkey registration.
    /// Every row shows exact original defaults, stays disabled, and never fakes save.
    pub fn unwired_defaults(reason: impl Into<String>) -> Self {
        let reason = reason.into();
        let mut snap = Self::original_defaults();
        snap.group_available = [false, false];
        snap.group_unavailable_reason = [Some(reason.clone()), Some(reason.clone())];
        for status in &mut snap.row_status {
            *status = ShortcutBindingStatus::Unavailable {
                reason: reason.clone(),
            };
        }
        snap
    }

    pub fn group_enabled(&self, group: ShortcutGroup) -> bool {
        match group {
            ShortcutGroup::Application => self.application_enabled,
            ShortcutGroup::Global => self.global_enabled,
        }
    }

    pub fn binding(&self, action: ShortcutAction) -> &str {
        &self.bindings[action.index()]
    }

    pub fn row_status(&self, action: ShortcutAction) -> &ShortcutBindingStatus {
        &self.row_status[action.index()]
    }

    pub fn is_group_interactive(&self, group: ShortcutGroup) -> bool {
        let idx = group.index();
        self.group_available[idx] && !self.group_toggle_pending[idx]
    }

    pub fn is_reset_interactive(&self, group: ShortcutGroup) -> bool {
        let idx = group.index();
        self.group_available[idx] && !self.group_reset_pending[idx]
    }

    pub fn is_action_interactive(&self, action: ShortcutAction) -> bool {
        let g = action.group().index();
        self.group_available[g]
            && !self.group_reset_pending[g]
            && !matches!(
                self.row_status[action.index()],
                ShortcutBindingStatus::Pending | ShortcutBindingStatus::Unavailable { .. }
            )
    }
}

/// Explicit intents returned to Dot. This module NEVER persists settings,
/// mutates global keymaps, registers OS hotkeys, or dispatches playback actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShortcutIntent {
    SetGroupEnabled {
        group: ShortcutGroup,
        enabled: bool,
    },
    BeginCapture {
        action: ShortcutAction,
    },
    CancelCapture,
    ProposeBinding {
        action: ShortcutAction,
        binding: CanonicalShortcut,
    },
    ClearBinding {
        action: ShortcutAction,
    },
    RequestResetGroup {
        group: ShortcutGroup,
    },
    ConfirmResetGroup {
        group: ShortcutGroup,
    },
    CancelResetGroup,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureKeyOutcome {
    /// Not currently capturing; caller may dispatch normal app shortcuts.
    NotCapturing,
    /// Auto-repeat key consumed while capturing; does not alter binding.
    IgnoredRepeat,
    /// Standalone modifier key consumed while capturing; keeps recording active.
    IgnoredModifier,
    /// Bare Escape cancelled capture cleanly without changing binding.
    Cancelled { intent: ShortcutIntent },
    /// Invalid, reserved, or conflicting key rejected; capture stays active.
    Rejected {
        action: ShortcutAction,
        error: ShortcutValidationError,
        message: String,
        conflict_key: Option<ShortcutAction>,
    },
    /// Valid non-conflicting candidate ready for host persistence & registration.
    /// The committed binding MUST remain unchanged until the host confirms.
    Proposed {
        action: ShortcutAction,
        binding: CanonicalShortcut,
        intent: ShortcutIntent,
    },
}

impl CaptureKeyOutcome {
    pub const fn is_consumed(&self) -> bool {
        !matches!(self, Self::NotCapturing)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutRowDisplay {
    pub binding_text: String,
    pub detail_text: String,
    pub is_error_detail: bool,
    pub is_conflict_border: bool,
    pub is_recording: bool,
    pub is_pending: bool,
    pub is_unavailable: bool,
    pub is_unbound: bool,
    pub enabled: bool,
    pub clear_enabled: bool,
}

/// Pure UI capture & confirmation state machine.
#[derive(Clone, Debug)]
pub struct ShortcutCaptureSession {
    recording: Option<ShortcutAction>,
    error: Option<String>,
    conflict_key: Option<ShortcutAction>,
    notice: Option<String>,
    scroll_to_conflict: Option<ShortcutAction>,
    reset_dialog_group: Option<ShortcutGroup>,
    last_host_error: Option<String>,
    last_host_conflict_key: Option<ShortcutAction>,
    chinese: bool,
}

impl ShortcutCaptureSession {
    pub fn new(chinese: bool) -> Self {
        Self {
            recording: None,
            error: None,
            conflict_key: None,
            notice: None,
            scroll_to_conflict: None,
            reset_dialog_group: None,
            last_host_error: None,
            last_host_conflict_key: None,
            chinese,
        }
    }

    pub const fn is_chinese(&self) -> bool {
        self.chinese
    }

    pub fn set_chinese(&mut self, chinese: bool) {
        self.chinese = chinese;
    }

    pub const fn recording(&self) -> Option<ShortcutAction> {
        self.recording
    }

    pub const fn is_capturing(&self) -> bool {
        self.recording.is_some()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub const fn conflict_key(&self) -> Option<ShortcutAction> {
        self.conflict_key
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub fn clear_notice(&mut self) {
        self.notice = None;
    }

    pub const fn reset_dialog_group(&self) -> Option<ShortcutGroup> {
        self.reset_dialog_group
    }

    pub fn take_scroll_to_conflict(&mut self) -> Option<ShortcutAction> {
        self.scroll_to_conflict.take()
    }

    /// Reconciles local UI capture state with a refreshed host snapshot.
    /// Emits notice + scroll-to-conflict only when the host error/conflict
    /// actually changes so repeated snapshots do not re-scroll or re-toast.
    pub fn sync_snapshot(&mut self, snapshot: &ShortcutHostSnapshot) -> Option<ShortcutIntent> {
        let mut cancelled = None;
        if let Some(action) = self.recording
            && !snapshot.is_action_interactive(action)
        {
            self.recording = None;
            cancelled = Some(ShortcutIntent::CancelCapture);
        }
        let host_changed = snapshot.host_error != self.last_host_error
            || snapshot.host_conflict_key != self.last_host_conflict_key;
        if host_changed {
            self.last_host_error = snapshot.host_error.clone();
            self.last_host_conflict_key = snapshot.host_conflict_key;
            if let Some(err) = &snapshot.host_error {
                self.error = Some(err.clone());
                self.conflict_key = snapshot.host_conflict_key;
                self.notice = Some(err.clone());
                self.scroll_to_conflict = snapshot.host_conflict_key;
            }
        }
        cancelled
    }

    /// Mirrors `shortcut_service.cpp:186-189`.
    pub fn begin_capture(
        &mut self,
        action: ShortcutAction,
        snapshot: &ShortcutHostSnapshot,
    ) -> Option<ShortcutIntent> {
        if self.reset_dialog_group.is_some() || !snapshot.is_action_interactive(action) {
            return None;
        }
        self.recording = Some(action);
        self.error = None;
        self.conflict_key = None;
        self.scroll_to_conflict = None;
        Some(ShortcutIntent::BeginCapture { action })
    }

    /// Mirrors `shortcut_service.cpp:190`.
    pub fn cancel_capture(&mut self) -> Option<ShortcutIntent> {
        if self.recording.take().is_some() {
            return Some(ShortcutIntent::CancelCapture);
        }
        None
    }

    /// Matches `SettingsPage.qml:39-41` and `shortcut_service.cpp:207`.
    pub fn on_category_changed(&mut self) -> Option<ShortcutIntent> {
        self.reset_dialog_group = None;
        self.cancel_capture()
    }

    pub fn on_visibility_changed(&mut self, visible: bool) -> Option<ShortcutIntent> {
        if !visible {
            self.cancel_capture()
        } else {
            None
        }
    }

    pub fn on_window_deactivated(&mut self) -> Option<ShortcutIntent> {
        self.cancel_capture()
    }

    pub fn on_outside_mouse_down(&mut self) -> Option<ShortcutIntent> {
        self.cancel_capture()
    }

    /// Controlled group toggle (`SettingsRow.qml:89,97`, `shortcut_service.cpp:176-179`).
    /// Never flips `snapshot.*_enabled` locally; host must confirm.
    pub fn toggle_group(
        &mut self,
        group: ShortcutGroup,
        snapshot: &ShortcutHostSnapshot,
    ) -> Vec<ShortcutIntent> {
        if !snapshot.is_group_interactive(group) {
            return Vec::new();
        }
        let mut intents = Vec::new();
        if let Some(cancel) = self.cancel_capture() {
            intents.push(cancel);
        }
        intents.push(ShortcutIntent::SetGroupEnabled {
            group,
            enabled: !snapshot.group_enabled(group),
        });
        intents
    }

    /// Clear (`×`) button (`SettingsRow.qml:221-225`). Cancels capture first
    /// if active, then emits `ClearBinding` without mutating host snapshot.
    pub fn clear_binding(
        &mut self,
        action: ShortcutAction,
        snapshot: &ShortcutHostSnapshot,
    ) -> Vec<ShortcutIntent> {
        if !snapshot.is_action_interactive(action) {
            return Vec::new();
        }
        let mut intents = Vec::new();
        if let Some(cancel) = self.cancel_capture() {
            intents.push(cancel);
        }
        self.error = None;
        self.conflict_key = None;
        if !snapshot.binding(action).is_empty() {
            intents.push(ShortcutIntent::ClearBinding { action });
        }
        intents
    }

    /// Opens the group-independent reset confirmation dialog (`SettingsPage.qml:346-352`).
    pub fn request_reset_group(
        &mut self,
        group: ShortcutGroup,
        snapshot: &ShortcutHostSnapshot,
    ) -> Vec<ShortcutIntent> {
        if !snapshot.is_reset_interactive(group) {
            return Vec::new();
        }
        let mut intents = Vec::new();
        if let Some(cancel) = self.cancel_capture() {
            intents.push(cancel);
        }
        self.reset_dialog_group = Some(group);
        intents.push(ShortcutIntent::RequestResetGroup { group });
        intents
    }

    /// Confirms the currently open reset dialog (`SettingsPage.qml:427`).
    /// Does not rewrite bindings locally; host must perform and acknowledge reset.
    pub fn confirm_reset_group(&mut self) -> Option<ShortcutIntent> {
        let group = self.reset_dialog_group.take()?;
        self.error = None;
        self.conflict_key = None;
        Some(ShortcutIntent::ConfirmResetGroup { group })
    }

    /// Cancels the currently open reset dialog (`SettingsPage.qml:428`).
    pub fn cancel_reset_group(&mut self) -> Option<ShortcutIntent> {
        if self.reset_dialog_group.take().is_some() {
            Some(ShortcutIntent::CancelResetGroup)
        } else {
            None
        }
    }

    /// Consumes a key-down event during recording (`shortcut_service.cpp:205-218`).
    /// While capturing, EVERY key event is consumed so player shortcuts cannot misfire.
    pub fn handle_key_event(
        &mut self,
        event: &ShortcutKeyEvent,
        snapshot: &ShortcutHostSnapshot,
    ) -> CaptureKeyOutcome {
        let Some(action) = self.recording else {
            return CaptureKeyOutcome::NotCapturing;
        };

        if event.is_repeat {
            return CaptureKeyOutcome::IgnoredRepeat;
        }
        if event.is_bare_escape() {
            self.recording = None;
            return CaptureKeyOutcome::Cancelled {
                intent: ShortcutIntent::CancelCapture,
            };
        }
        if is_standalone_modifier(&event.key) {
            return CaptureKeyOutcome::IgnoredModifier;
        }

        let candidate = match CanonicalShortcut::from_key_event(event) {
            Ok(shortcut) => shortcut,
            Err(error) => {
                let message = error.message(self.chinese);
                self.error = Some(message.clone());
                self.conflict_key = None;
                self.notice = Some(message.clone());
                return CaptureKeyOutcome::Rejected {
                    action,
                    error,
                    message,
                    conflict_key: None,
                };
            }
        };

        if let Err(error) = validate_binding(candidate, action.group()) {
            let message = error.message(self.chinese);
            self.error = Some(message.clone());
            self.conflict_key = None;
            self.notice = Some(message.clone());
            return CaptureKeyOutcome::Rejected {
                action,
                error,
                message,
                conflict_key: None,
            };
        }

        if let Some(other) = find_conflict(action, candidate, &snapshot.bindings) {
            let error = ShortcutValidationError::Conflict { other };
            let message = error.message(self.chinese);
            self.error = Some(message.clone());
            self.conflict_key = Some(other);
            self.notice = Some(message.clone());
            self.scroll_to_conflict = Some(other);
            return CaptureKeyOutcome::Rejected {
                action,
                error,
                message,
                conflict_key: Some(other),
            };
        }

        // Valid candidate: leave active capture and emit explicit intent.
        // Committed binding stays untouched until Dot confirms via snapshot.
        self.recording = None;
        self.error = None;
        self.conflict_key = None;
        CaptureKeyOutcome::Proposed {
            action,
            binding: candidate,
            intent: ShortcutIntent::ProposeBinding {
                action,
                binding: candidate,
            },
        }
    }

    /// Computes exact display strings & state flags matching `SettingsRow.qml:13-19, 67, 73, 185, 200`.
    pub fn row_display(
        &self,
        action: ShortcutAction,
        snapshot: &ShortcutHostSnapshot,
    ) -> ShortcutRowDisplay {
        let is_recording = self.recording == Some(action);
        let is_conflict_target = self.conflict_key == Some(action);
        let status = snapshot.row_status(action);
        let raw_binding = snapshot.binding(action);
        let is_unbound = raw_binding.is_empty();
        let group_idx = action.group().index();
        let group_available = snapshot.group_available[group_idx];
        let group_reset_pending = snapshot.group_reset_pending[group_idx];
        let is_pending = group_reset_pending || matches!(status, ShortcutBindingStatus::Pending);
        let is_unavailable =
            !group_available || matches!(status, ShortcutBindingStatus::Unavailable { .. });
        let enabled = !is_pending && !is_unavailable;

        let binding_text = if is_recording {
            recording_pill_label(self.chinese).to_owned()
        } else if is_unbound {
            unbound_label(self.chinese).to_owned()
        } else {
            raw_binding.to_owned()
        };

        let (detail_text, is_error_detail, is_conflict_border) = if is_recording {
            if let Some(err) = &self.error {
                (err.clone(), true, false)
            } else {
                (recording_hint_label(self.chinese).to_owned(), false, false)
            }
        } else if is_conflict_target {
            if let ShortcutBindingStatus::Conflict { message } = status {
                (message.clone(), true, true)
            } else {
                (conflict_row_detail(self.chinese).to_owned(), true, true)
            }
        } else {
            match status {
                ShortcutBindingStatus::RegistrationFailed { message } => {
                    (message.clone(), true, true)
                }
                ShortcutBindingStatus::Conflict { message } => (message.clone(), true, true),
                ShortcutBindingStatus::Unavailable { reason } => (reason.clone(), false, false),
                ShortcutBindingStatus::Pending => (
                    format!(
                        "{} · {}",
                        pending_status_label(self.chinese),
                        action.detail(self.chinese)
                    ),
                    false,
                    false,
                ),
                ShortcutBindingStatus::Idle => {
                    if let Some(reason) = &snapshot.group_unavailable_reason[group_idx]
                        && !group_available
                    {
                        (reason.clone(), false, false)
                    } else {
                        (action.detail(self.chinese).to_owned(), false, false)
                    }
                }
            }
        };

        ShortcutRowDisplay {
            binding_text,
            detail_text,
            is_error_detail,
            is_conflict_border,
            is_recording,
            is_pending,
            is_unavailable,
            is_unbound,
            enabled,
            clear_enabled: enabled && !is_unbound,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mods(ctrl: bool, alt: bool, shift: bool, meta: bool) -> ShortcutModifiers {
        ShortcutModifiers {
            ctrl,
            alt,
            shift,
            meta,
        }
    }

    #[test]
    fn exact_original_keys_groups_and_defaults() {
        assert_eq!(ShortcutAction::ALL.len(), ShortcutAction::TOTAL_COUNT);
        assert_eq!(ShortcutGroup::Application.actions().len(), ShortcutAction::APP_COUNT);
        assert_eq!(ShortcutGroup::Global.actions().len(), ShortcutAction::GLOBAL_COUNT);

        assert_eq!(
            ShortcutGroup::Application.enabled_key(),
            "shortcuts.application.enabled"
        );
        assert!(ShortcutGroup::Application.default_enabled());
        assert_eq!(
            ShortcutGroup::Application.reset_key(),
            "shortcuts.resetDefaults"
        );

        assert_eq!(
            ShortcutGroup::Global.enabled_key(),
            "shortcuts.global.enabled"
        );
        assert!(!ShortcutGroup::Global.default_enabled());
        assert_eq!(
            ShortcutGroup::Global.reset_key(),
            "shortcuts.global.resetDefaults"
        );

        let expected = [
            ("shortcuts.application.playPause", "Ctrl+F5"),
            ("shortcuts.application.previous", "Ctrl+Left"),
            ("shortcuts.application.next", "Ctrl+Right"),
            ("shortcuts.application.focusSearch", "F1"),
            ("shortcuts.application.back", "Esc"),
            ("shortcuts.application.volumeUp", "Ctrl+Up"),
            ("shortcuts.application.volumeDown", "Ctrl+Down"),
            ("shortcuts.global.playPause", "Ctrl+Alt+F5"),
            ("shortcuts.global.previous", "Ctrl+Alt+Left"),
            ("shortcuts.global.next", "Ctrl+Alt+Right"),
            ("shortcuts.global.volumeUp", "Ctrl+Alt+Up"),
            ("shortcuts.global.volumeDown", "Ctrl+Alt+Down"),
        ];
        for (action, (key, default_binding)) in ShortcutAction::ALL.into_iter().zip(expected) {
            assert_eq!(action.key(), key);
            assert_eq!(action.default_binding(), default_binding);
            assert_eq!(ShortcutAction::from_key(key), Some(action));
            assert!(validate_text(default_binding, action.group()).is_ok());
        }
    }

    #[test]
    fn rejects_invalid_reserved_and_unmodified_global_bindings() {
        // Mirrors tests/shortcut_tests.cpp:74 verbatim.
        let rejected_global = [
            "Ctrl",
            "Meta+A",
            "Alt+Tab",
            "Alt+F4",
            "Ctrl+Esc",
            "Ctrl+Shift+Esc",
            "Ctrl+Alt+Delete",
            "F12",
            "A",
            "Shift+A",
            "Ctrl+K, Ctrl+C",
            "Alt+Space",
            "Alt+Esc",
            "Ctrl+K,Ctrl+C",
            "   ",
        ];
        for text in rejected_global {
            assert!(
                validate_text(text, ShortcutGroup::Global).is_err(),
                "expected global rejection for {text:?}"
            );
        }

        // Empty string is valid (unbound / cleared).
        assert_eq!(validate_text("", ShortcutGroup::Global), Ok(None));
        assert_eq!(validate_text("", ShortcutGroup::Application), Ok(None));

        // Special global keys (F-keys except F12, media & volume keys) need no Ctrl/Alt.
        assert!(validate_text("F8", ShortcutGroup::Global).is_ok());
        assert!(validate_text("MediaPlayPause", ShortcutGroup::Global).is_ok());
        assert!(validate_text("VolumeUp", ShortcutGroup::Global).is_ok());
        assert!(validate_text("F12", ShortcutGroup::Global).is_err());
        assert!(validate_text("F12", ShortcutGroup::Application).is_ok());
    }

    #[test]
    fn physical_oem_identity_and_alias_equivalence() {
        // Mirrors tests/shortcut_tests.cpp:80-81: Ctrl++ == Ctrl+Shift+=.
        let plus = CanonicalShortcut::parse("Ctrl++").unwrap().unwrap();
        let shift_eq = CanonicalShortcut::parse("Ctrl+Shift+=").unwrap().unwrap();
        assert_eq!(plus.identity(), shift_eq.identity());

        let mut snap = ShortcutHostSnapshot::original_defaults();
        snap.bindings[ShortcutAction::AppNext.index()] = "Ctrl++".to_owned();
        assert_eq!(
            find_conflict(ShortcutAction::AppPlayPause, shift_eq, &snap.bindings),
            Some(ShortcutAction::AppNext)
        );

        // Return == Enter, MediaPlay == MediaTogglePlayPause, Numpad1 != Digit1.
        let ret = CanonicalShortcut::parse("Ctrl+Return").unwrap().unwrap();
        let ent = CanonicalShortcut::parse("Ctrl+Enter").unwrap().unwrap();
        assert_eq!(ret.identity(), ent.identity());

        let mp1 = CanonicalShortcut::parse("MediaPlay").unwrap().unwrap();
        let mp2 = CanonicalShortcut::parse("MediaTogglePlayPause")
            .unwrap()
            .unwrap();
        assert_eq!(mp1.identity(), mp2.identity());

        let d1 = CanonicalShortcut::parse("Ctrl+1").unwrap().unwrap();
        let n1 = CanonicalShortcut::parse("Ctrl+Num+1").unwrap().unwrap();
        assert_ne!(d1.identity(), n1.identity());

        // Cross-scope identical shortcut is allowed (shortcut_tests.cpp:79).
        let app_play = CanonicalShortcut::parse("Ctrl+F5").unwrap().unwrap();
        assert_eq!(
            find_conflict(ShortcutAction::GlobalPlayPause, app_play, &snap.bindings),
            None
        );

        // Re-binding an action to its own current key is not a conflict.
        assert_eq!(
            find_conflict(ShortcutAction::AppPlayPause, app_play, &snap.bindings),
            None
        );

        // Portable formatting round-trips cleanly.
        for action in ShortcutAction::ALL {
            let parsed = CanonicalShortcut::parse(action.default_binding())
                .unwrap()
                .unwrap();
            assert_eq!(parsed.format_portable(), action.default_binding());
        }
        assert_eq!(
            CanonicalShortcut::parse("Ctrl+,")
                .unwrap()
                .unwrap()
                .format_portable(),
            "Ctrl+,"
        );
    }

    #[test]
    fn capture_consumes_modifiers_repeat_conflict_and_escape() {
        let snap = ShortcutHostSnapshot::original_defaults();
        let mut session = ShortcutCaptureSession::new(true);

        // When idle, key events are not consumed.
        let idle = session.handle_key_event(
            &ShortcutKeyEvent::new("f5", mods(true, false, false, false), false, false),
            &snap,
        );
        assert_eq!(idle, CaptureKeyOutcome::NotCapturing);
        assert!(!idle.is_consumed());

        // Begin capture on app.next.
        assert_eq!(
            session.begin_capture(ShortcutAction::AppNext, &snap),
            Some(ShortcutIntent::BeginCapture {
                action: ShortcutAction::AppNext
            })
        );
        let rec_disp = session.row_display(ShortcutAction::AppNext, &snap);
        assert_eq!(rec_disp.binding_text, "请按下你要设置的按键");
        assert_eq!(rec_disp.detail_text, "Esc 取消；点击右侧 × 清空绑定");
        assert!(!rec_disp.is_error_detail);

        // Standalone modifier and auto-repeat are consumed without cancelling capture.
        let mod_out = session.handle_key_event(
            &ShortcutKeyEvent::new("control", mods(true, false, false, false), false, false),
            &snap,
        );
        assert_eq!(mod_out, CaptureKeyOutcome::IgnoredModifier);
        assert!(mod_out.is_consumed());
        assert_eq!(session.recording(), Some(ShortcutAction::AppNext));

        let rep_out = session.handle_key_event(
            &ShortcutKeyEvent::new("f8", mods(true, false, false, false), true, false),
            &snap,
        );
        assert_eq!(rep_out, CaptureKeyOutcome::IgnoredRepeat);
        assert!(rep_out.is_consumed());

        // Ctrl+F5 conflicts with app.playPause: consumed, capture stays active, conflict highlighted.
        let conflict = session.handle_key_event(
            &ShortcutKeyEvent::new("f5", mods(true, false, false, false), false, false),
            &snap,
        );
        assert!(conflict.is_consumed());
        match conflict {
            CaptureKeyOutcome::Rejected {
                action,
                error,
                conflict_key,
                message,
            } => {
                assert_eq!(action, ShortcutAction::AppNext);
                assert_eq!(
                    error,
                    ShortcutValidationError::Conflict {
                        other: ShortcutAction::AppPlayPause
                    }
                );
                assert_eq!(conflict_key, Some(ShortcutAction::AppPlayPause));
                assert_eq!(message, "与“播放/暂停”的快捷键冲突，未保存。");
            }
            other => panic!("expected conflict rejection, got {other:?}"),
        }
        assert_eq!(session.recording(), Some(ShortcutAction::AppNext));
        assert_eq!(session.conflict_key(), Some(ShortcutAction::AppPlayPause));
        assert_eq!(
            session.take_scroll_to_conflict(),
            Some(ShortcutAction::AppPlayPause)
        );
        assert_eq!(session.take_scroll_to_conflict(), None);

        let target_disp = session.row_display(ShortcutAction::AppPlayPause, &snap);
        assert_eq!(target_disp.detail_text, "此项与刚录入的快捷键冲突");
        assert!(target_disp.is_error_detail);
        assert!(target_disp.is_conflict_border);

        // Ctrl+Esc is reserved, NOT cancel; capture stays active.
        let ctrl_esc = session.handle_key_event(
            &ShortcutKeyEvent::new("escape", mods(true, false, false, false), false, false),
            &snap,
        );
        assert!(matches!(
            ctrl_esc,
            CaptureKeyOutcome::Rejected {
                error: ShortcutValidationError::ReservedBySystem,
                ..
            }
        ));
        assert_eq!(session.recording(), Some(ShortcutAction::AppNext));

        // Bare Esc cancels capture without changing binding.
        let esc = session.handle_key_event(
            &ShortcutKeyEvent::new("escape", mods(false, false, false, false), false, false),
            &snap,
        );
        assert_eq!(
            esc,
            CaptureKeyOutcome::Cancelled {
                intent: ShortcutIntent::CancelCapture
            }
        );
        assert!(!session.is_capturing());
        assert_eq!(snap.binding(ShortcutAction::AppNext), "Ctrl+Right");

        // Valid key proposes binding intent without overwriting committed snapshot.
        session.begin_capture(ShortcutAction::AppNext, &snap);
        let proposed = session.handle_key_event(
            &ShortcutKeyEvent::new("f8", mods(true, false, false, false), false, false),
            &snap,
        );
        match proposed {
            CaptureKeyOutcome::Proposed {
                action,
                binding,
                intent,
            } => {
                assert_eq!(action, ShortcutAction::AppNext);
                assert_eq!(binding.format_portable(), "Ctrl+F8");
                assert_eq!(intent, ShortcutIntent::ProposeBinding { action, binding });
            }
            other => panic!("expected Proposed, got {other:?}"),
        }
        assert!(!session.is_capturing());
        assert_eq!(snap.binding(ShortcutAction::AppNext), "Ctrl+Right");
    }

    #[test]
    fn clear_unbound_display_and_category_cancel() {
        let mut snap = ShortcutHostSnapshot::original_defaults();
        let mut session = ShortcutCaptureSession::new(true);

        session.begin_capture(ShortcutAction::AppNext, &snap);
        let intents = session.clear_binding(ShortcutAction::AppNext, &snap);
        assert_eq!(
            intents,
            vec![
                ShortcutIntent::CancelCapture,
                ShortcutIntent::ClearBinding {
                    action: ShortcutAction::AppNext
                }
            ]
        );
        assert!(!session.is_capturing());
        // Host snapshot untouched until Dot confirms.
        assert_eq!(snap.binding(ShortcutAction::AppNext), "Ctrl+Right");

        // Once host commits empty string, display shows "未设置" / "Not set" and clear is disabled.
        snap.bindings[ShortcutAction::AppNext.index()].clear();
        let zh_disp = session.row_display(ShortcutAction::AppNext, &snap);
        assert_eq!(zh_disp.binding_text, "未设置");
        assert!(zh_disp.is_unbound);
        assert!(!zh_disp.clear_enabled);

        session.set_chinese(false);
        let en_disp = session.row_display(ShortcutAction::AppNext, &snap);
        assert_eq!(en_disp.binding_text, "Not set");

        // Category change, hidden visibility, deactivation, and outside click all cancel capture.
        for cancel_case in 0..4 {
            session.begin_capture(ShortcutAction::AppFocusSearch, &snap);
            assert!(session.is_capturing());
            let intent = match cancel_case {
                0 => session.on_category_changed(),
                1 => session.on_visibility_changed(false),
                2 => session.on_window_deactivated(),
                _ => session.on_outside_mouse_down(),
            };
            assert_eq!(intent, Some(ShortcutIntent::CancelCapture));
            assert!(!session.is_capturing());
        }
    }

    #[test]
    fn independent_group_reset_and_controlled_toggle() {
        let snap = ShortcutHostSnapshot::original_defaults();
        let mut session = ShortcutCaptureSession::new(true);

        // Controlled toggle cancels capture and emits intent without mutating snapshot.
        session.begin_capture(ShortcutAction::AppPlayPause, &snap);
        let toggle_intents = session.toggle_group(ShortcutGroup::Global, &snap);
        assert_eq!(
            toggle_intents,
            vec![
                ShortcutIntent::CancelCapture,
                ShortcutIntent::SetGroupEnabled {
                    group: ShortcutGroup::Global,
                    enabled: true
                }
            ]
        );
        assert!(!snap.global_enabled);

        // Application reset confirmation dialog does not affect global group.
        session.begin_capture(ShortcutAction::AppBack, &snap);
        let req_intents = session.request_reset_group(ShortcutGroup::Application, &snap);
        assert_eq!(
            req_intents,
            vec![
                ShortcutIntent::CancelCapture,
                ShortcutIntent::RequestResetGroup {
                    group: ShortcutGroup::Application
                }
            ]
        );
        assert_eq!(
            session.reset_dialog_group(),
            Some(ShortcutGroup::Application)
        );
        assert_eq!(
            ShortcutGroup::Application.reset_dialog_message(true),
            "恢复应用内分组的默认绑定？另一分组不受影响。"
        );
        assert_eq!(
            session.cancel_reset_group(),
            Some(ShortcutIntent::CancelResetGroup)
        );
        assert_eq!(session.reset_dialog_group(), None);

        session.request_reset_group(ShortcutGroup::Global, &snap);
        assert_eq!(
            ShortcutGroup::Global.reset_dialog_message(true),
            "恢复全局分组的默认绑定？另一分组不受影响。"
        );
        assert_eq!(
            session.confirm_reset_group(),
            Some(ShortcutIntent::ConfirmResetGroup {
                group: ShortcutGroup::Global
            })
        );
        assert_eq!(session.reset_dialog_group(), None);
    }

    #[test]
    fn pending_unavailable_and_registration_failure_stay_honest() {
        let mut unwired = ShortcutHostSnapshot::unwired_defaults("待接入");
        let mut session = ShortcutCaptureSession::new(true);
        assert_eq!(
            session.begin_capture(ShortcutAction::AppPlayPause, &unwired),
            None
        );
        assert!(
            session
                .clear_binding(ShortcutAction::AppPlayPause, &unwired)
                .is_empty()
        );
        assert!(
            session
                .toggle_group(ShortcutGroup::Global, &unwired)
                .is_empty()
        );
        assert!(
            session
                .request_reset_group(ShortcutGroup::Application, &unwired)
                .is_empty()
        );
        let disp = session.row_display(ShortcutAction::AppPlayPause, &unwired);
        assert!(disp.is_unavailable);
        assert!(!disp.enabled);
        assert_eq!(disp.detail_text, "待接入");
        assert_eq!(disp.binding_text, "Ctrl+F5");

        // Pending disables row without claiming saved binding.
        unwired.group_available = [true, true];
        unwired.group_unavailable_reason = [None, None];
        unwired.row_status = std::array::from_fn(|_| ShortcutBindingStatus::Idle);
        unwired.row_status[ShortcutAction::GlobalPlayPause.index()] =
            ShortcutBindingStatus::Pending;
        let pend = session.row_display(ShortcutAction::GlobalPlayPause, &unwired);
        assert!(pend.is_pending);
        assert!(!pend.enabled);
        assert!(pend.detail_text.starts_with("待确认"));
        assert_eq!(
            session.begin_capture(ShortcutAction::GlobalPlayPause, &unwired),
            None
        );

        // Registration failure preserves old committed binding and shows error.
        let err_msg = "“播放/暂停”的 Ctrl+Alt+F9 被系统或其他程序占用，未更改原绑定。".to_owned();
        unwired.row_status[ShortcutAction::GlobalPlayPause.index()] =
            ShortcutBindingStatus::RegistrationFailed {
                message: err_msg.clone(),
            };
        let fail = session.row_display(ShortcutAction::GlobalPlayPause, &unwired);
        assert_eq!(fail.binding_text, "Ctrl+Alt+F5");
        assert_eq!(fail.detail_text, err_msg);
        assert!(fail.is_error_detail);
        assert!(fail.is_conflict_border);
    }

    #[test]
    fn filter_matches_same_row_and_semantics() {
        assert!(matches_filter(
            "",
            "快捷键",
            ShortcutGroup::Application,
            "播放/暂停",
            "单击录入组合键，可清空。",
            "Ctrl+F5",
            true
        ));
        assert!(matches_filter(
            "应用内 ctrl+f5",
            "快捷键",
            ShortcutGroup::Application,
            "播放/暂停",
            "单击录入组合键，可清空。",
            "Ctrl+F5",
            true
        ));
        assert!(!matches_filter(
            "应用内 提高音量",
            "快捷键",
            ShortcutGroup::Application,
            "播放/暂停",
            "单击录入组合键，可清空。",
            "Ctrl+F5",
            true
        ));
    }

    #[test]
    fn clear_label_sync_dedup_and_modal_guard() {
        assert_eq!(clear_button_label("播放/暂停", true), "清空播放/暂停快捷键");
        assert_eq!(
            clear_button_label("Play / Pause", false),
            "Clear Play / Pause shortcut"
        );

        let mut snap = ShortcutHostSnapshot::original_defaults();
        let mut session = ShortcutCaptureSession::new(true);

        // Modal blocks starting capture behind the confirmation dialog.
        session.request_reset_group(ShortcutGroup::Application, &snap);
        assert_eq!(session.begin_capture(ShortcutAction::AppNext, &snap), None);
        session.cancel_reset_group();

        // Repeated identical host error only fires notice / scroll once.
        snap.host_error = Some("占用冲突".to_owned());
        snap.host_conflict_key = Some(ShortcutAction::GlobalNext);
        session.sync_snapshot(&snap);
        assert_eq!(session.notice(), Some("占用冲突"));
        assert_eq!(
            session.take_scroll_to_conflict(),
            Some(ShortcutAction::GlobalNext)
        );

        session.clear_notice();
        session.sync_snapshot(&snap);
        assert_eq!(session.notice(), None);
        assert_eq!(session.take_scroll_to_conflict(), None);

        // Already-unbound row emits no redundant ClearBinding intent.
        snap.bindings[ShortcutAction::AppBack.index()].clear();
        session.begin_capture(ShortcutAction::AppBack, &snap);
        assert_eq!(
            session.clear_binding(ShortcutAction::AppBack, &snap),
            vec![ShortcutIntent::CancelCapture]
        );
        assert!(
            session
                .clear_binding(ShortcutAction::AppBack, &snap)
                .is_empty()
        );
    }
}
