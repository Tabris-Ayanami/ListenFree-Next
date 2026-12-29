//! Shared device-independent key normalization, validation and scope-local
//! conflict detection for the ListenFree Settings and independent playback core
//! shortcut groups (`SettingsPage.qml` category 7).
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml` (lines 39-41, 128-139,
//!   275-279, 346-352, 401-429, 1099-1148)
//! - `music_player_desktop/components/SettingsRow.qml` (lines 12-19, 65-100,
//!   174-230, 304)
//! - `music_player_desktop/components/SettingsGroup.qml` (lines 20-28, 86-92)
//! - `src/app/shortcut_service.h` / `src/app/shortcut_service.cpp`
//! - `tests/shortcut_tests.cpp`
//!
//! Keep these device-independent key semantics shared by both native Windows
//! registrars; no GPUI dependency in this module.

/// Exact shortcut groups from `SettingsPage.qml:1099-1148`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShortcutGroup {
    Application = 0,
    Global = 1,
}

impl ShortcutGroup {
    pub const ALL: [Self; 2] = [Self::Application, Self::Global];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Application => "shortcuts.application.",
            Self::Global => "shortcuts.global.",
        }
    }

    pub const fn enabled_key(self) -> &'static str {
        match self {
            Self::Application => "shortcuts.application.enabled",
            Self::Global => "shortcuts.global.enabled",
        }
    }

    /// Exact reset action keys from `SettingsPage.qml:132, 139, 1119, 1144`.
    /// Note that application reset uses `shortcuts.resetDefaults` (not
    /// `shortcuts.application.resetDefaults`).
    pub const fn reset_key(self) -> &'static str {
        match self {
            Self::Application => "shortcuts.resetDefaults",
            Self::Global => "shortcuts.global.resetDefaults",
        }
    }

    /// Exact defaults from `shortcut_service.cpp:87` and `SettingsPage.qml:1113, 1138`.
    pub const fn default_enabled(self) -> bool {
        match self {
            Self::Application => true,
            Self::Global => false,
        }
    }

    pub const fn section_title(self, chinese: bool) -> &'static str {
        match (self, chinese) {
            (Self::Application, true) => "应用内快捷键",
            (Self::Application, false) => "Application shortcuts",
            (Self::Global, true) => "全局快捷键",
            (Self::Global, false) => "Global shortcuts",
        }
    }

    pub const fn toggle_title(self, chinese: bool) -> &'static str {
        match (self, chinese) {
            (Self::Application, true) => "启用应用内快捷键",
            (Self::Application, false) => "Enable application shortcuts",
            (Self::Global, true) => "启用全局快捷键",
            (Self::Global, false) => "Enable global shortcuts",
        }
    }

    pub const fn toggle_detail(self, chinese: bool) -> &'static str {
        match (self, chinese) {
            (Self::Application, true) => "仅 ListenFree 获得焦点时生效。",
            (Self::Application, false) => "Active when ListenFree has focus.",
            (Self::Global, true) => "关闭后不会向 Windows 注册组合键。",
            (Self::Global, false) => "Disable global shortcut registration in Windows.",
        }
    }

    pub const fn reset_title(self, chinese: bool) -> &'static str {
        match chinese {
            true => "恢复默认快捷键",
            false => "Reset shortcuts",
        }
    }

    pub const fn reset_detail(self, chinese: bool) -> &'static str {
        match (self, chinese) {
            (Self::Application, true) => "重置前将使用统一确认弹窗。",
            (Self::Application, false) => "A confirmation is required before resetting.",
            (Self::Global, true) => "只重置全局快捷键分组。",
            (Self::Global, false) => "Reset global shortcuts only.",
        }
    }

    pub const fn reset_action_label(self, chinese: bool) -> &'static str {
        match chinese {
            true => "重置",
            false => "Reset",
        }
    }

    /// Exact reset confirmation dialog copy from `SettingsPage.qml:424-426`.
    pub const fn reset_dialog_title(chinese: bool) -> &'static str {
        match chinese {
            true => "恢复默认快捷键",
            false => "Reset shortcuts",
        }
    }

    pub const fn reset_dialog_message(self, chinese: bool) -> &'static str {
        match (self, chinese) {
            (Self::Application, true) => "恢复应用内分组的默认绑定？另一分组不受影响。",
            (Self::Application, false) => {
                "Restore default bindings for application shortcuts? The other group will not be affected."
            }
            (Self::Global, true) => "恢复全局分组的默认绑定？另一分组不受影响。",
            (Self::Global, false) => {
                "Restore default bindings for global shortcuts? The other group will not be affected."
            }
        }
    }

    pub const fn reset_dialog_confirm_label(chinese: bool) -> &'static str {
        match chinese {
            true => "恢复默认",
            false => "Restore defaults",
        }
    }

    pub const fn reset_dialog_cancel_label(chinese: bool) -> &'static str {
        match chinese {
            true => "取消",
            false => "Cancel",
        }
    }

    pub const fn actions(self) -> &'static [ShortcutAction] {
        match self {
            Self::Application => &ShortcutAction::APP_ACTIONS,
            Self::Global => &ShortcutAction::GLOBAL_ACTIONS,
        }
    }
}

/// 7 application + 5 global shortcut actions (original 5+5 plus in-app volume
/// up/down so keyboard volume control works cleanly inside the app as well).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShortcutAction {
    AppPlayPause = 0,
    AppPrevious = 1,
    AppNext = 2,
    AppFocusSearch = 3,
    AppBack = 4,
    AppVolumeUp = 5,
    AppVolumeDown = 6,
    GlobalPlayPause = 7,
    GlobalPrevious = 8,
    GlobalNext = 9,
    GlobalVolumeUp = 10,
    GlobalVolumeDown = 11,
}

impl ShortcutAction {
    pub const APP_COUNT: usize = 7;
    pub const GLOBAL_COUNT: usize = 5;
    pub const TOTAL_COUNT: usize = Self::APP_COUNT + Self::GLOBAL_COUNT;

    pub const ALL: [Self; Self::TOTAL_COUNT] = [
        Self::AppPlayPause,
        Self::AppPrevious,
        Self::AppNext,
        Self::AppFocusSearch,
        Self::AppBack,
        Self::AppVolumeUp,
        Self::AppVolumeDown,
        Self::GlobalPlayPause,
        Self::GlobalPrevious,
        Self::GlobalNext,
        Self::GlobalVolumeUp,
        Self::GlobalVolumeDown,
    ];

    pub const APP_ACTIONS: [Self; Self::APP_COUNT] = [
        Self::AppPlayPause,
        Self::AppPrevious,
        Self::AppNext,
        Self::AppFocusSearch,
        Self::AppBack,
        Self::AppVolumeUp,
        Self::AppVolumeDown,
    ];

    pub const GLOBAL_ACTIONS: [Self; Self::GLOBAL_COUNT] = [
        Self::GlobalPlayPause,
        Self::GlobalPrevious,
        Self::GlobalNext,
        Self::GlobalVolumeUp,
        Self::GlobalVolumeDown,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == key)
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::AppPlayPause => "shortcuts.application.playPause",
            Self::AppPrevious => "shortcuts.application.previous",
            Self::AppNext => "shortcuts.application.next",
            Self::AppFocusSearch => "shortcuts.application.focusSearch",
            Self::AppBack => "shortcuts.application.back",
            Self::AppVolumeUp => "shortcuts.application.volumeUp",
            Self::AppVolumeDown => "shortcuts.application.volumeDown",
            Self::GlobalPlayPause => "shortcuts.global.playPause",
            Self::GlobalPrevious => "shortcuts.global.previous",
            Self::GlobalNext => "shortcuts.global.next",
            Self::GlobalVolumeUp => "shortcuts.global.volumeUp",
            Self::GlobalVolumeDown => "shortcuts.global.volumeDown",
        }
    }

    pub const fn group(self) -> ShortcutGroup {
        match self {
            Self::AppPlayPause
            | Self::AppPrevious
            | Self::AppNext
            | Self::AppFocusSearch
            | Self::AppBack
            | Self::AppVolumeUp
            | Self::AppVolumeDown => ShortcutGroup::Application,
            Self::GlobalPlayPause
            | Self::GlobalPrevious
            | Self::GlobalNext
            | Self::GlobalVolumeUp
            | Self::GlobalVolumeDown => ShortcutGroup::Global,
        }
    }

    pub const fn action_id(self) -> &'static str {
        match self {
            Self::AppPlayPause | Self::GlobalPlayPause => "playPause",
            Self::AppPrevious | Self::GlobalPrevious => "previous",
            Self::AppNext | Self::GlobalNext => "next",
            Self::AppFocusSearch => "focusSearch",
            Self::AppBack => "back",
            Self::AppVolumeUp | Self::GlobalVolumeUp => "volumeUp",
            Self::AppVolumeDown | Self::GlobalVolumeDown => "volumeDown",
        }
    }

    /// Action label used in conflict and error messages (`shortcut_service.cpp:9-14`).
    pub const fn title(self, chinese: bool) -> &'static str {
        match (self, chinese) {
            (Self::AppPlayPause | Self::GlobalPlayPause, true) => "播放/暂停",
            (Self::AppPlayPause | Self::GlobalPlayPause, false) => "Play / Pause",
            (Self::AppPrevious | Self::GlobalPrevious, true) => "上一首",
            (Self::AppPrevious | Self::GlobalPrevious, false) => "Previous",
            (Self::AppNext | Self::GlobalNext, true) => "下一首",
            (Self::AppNext | Self::GlobalNext, false) => "Next",
            (Self::AppFocusSearch, true) => "聚焦搜索",
            (Self::AppFocusSearch, false) => "Focus search",
            (Self::AppBack, true) => "返回",
            (Self::AppBack, false) => "Back",
            (Self::AppVolumeUp | Self::GlobalVolumeUp, true) => "提高音量",
            (Self::AppVolumeUp | Self::GlobalVolumeUp, false) => "Volume up",
            (Self::AppVolumeDown | Self::GlobalVolumeDown, true) => "降低音量",
            (Self::AppVolumeDown | Self::GlobalVolumeDown, false) => "Volume down",
        }
    }

    pub const fn detail(self, chinese: bool) -> &'static str {
        match (self, chinese) {
            (
                Self::AppPlayPause | Self::AppPrevious | Self::AppNext | Self::AppFocusSearch,
                true,
            ) => "单击录入组合键，可清空。",
            (
                Self::AppPlayPause | Self::AppPrevious | Self::AppNext | Self::AppFocusSearch,
                false,
            ) => "Click to record a shortcut, or clear the binding.",
            (Self::AppBack, true) => "关闭弹窗、退出沉浸式，或将正在播放缩回迷你播放器。",
            (Self::AppBack, false) => "Close dialogs, exit immersive mode or shrink Now Playing.",
            (Self::AppVolumeUp, true) => "默认 Ctrl+Up，可清空。",
            (Self::AppVolumeUp, false) => "Default: Ctrl+Up. Can be cleared.",
            (Self::AppVolumeDown, true) => "默认 Ctrl+Down，可清空。",
            (Self::AppVolumeDown, false) => "Default: Ctrl+Down. Can be cleared.",
            (Self::GlobalPlayPause, true) => "默认 Ctrl+Alt+F5，可清空。",
            (Self::GlobalPlayPause, false) => "Default: Ctrl+Alt+F5. Can be cleared.",
            (Self::GlobalPrevious, true) => "默认 Ctrl+Alt+Left，可清空。",
            (Self::GlobalPrevious, false) => "Default: Ctrl+Alt+Left. Can be cleared.",
            (Self::GlobalNext, true) => "默认 Ctrl+Alt+Right，可清空。",
            (Self::GlobalNext, false) => "Default: Ctrl+Alt+Right. Can be cleared.",
            (Self::GlobalVolumeUp, true) => "默认 Ctrl+Alt+Up，可清空。",
            (Self::GlobalVolumeUp, false) => "Default: Ctrl+Alt+Up. Can be cleared.",
            (Self::GlobalVolumeDown, true) => "默认 Ctrl+Alt+Down，可清空。",
            (Self::GlobalVolumeDown, false) => "Default: Ctrl+Alt+Down. Can be cleared.",
        }
    }

    /// Exact defaults from `shortcut_service.cpp:16-22`, `settings_schema.h:392-439`,
    /// plus `Ctrl+Up` / `Ctrl+Down` for in-app volume adjustment.
    pub const fn default_binding(self) -> &'static str {
        match self {
            Self::AppPlayPause => "Ctrl+F5",
            Self::AppPrevious => "Ctrl+Left",
            Self::AppNext => "Ctrl+Right",
            Self::AppFocusSearch => "F1",
            Self::AppBack => "Esc",
            Self::AppVolumeUp => "Ctrl+Up",
            Self::AppVolumeDown => "Ctrl+Down",
            Self::GlobalPlayPause => "Ctrl+Alt+F5",
            Self::GlobalPrevious => "Ctrl+Alt+Left",
            Self::GlobalNext => "Ctrl+Alt+Right",
            Self::GlobalVolumeUp => "Ctrl+Alt+Up",
            Self::GlobalVolumeDown => "Ctrl+Alt+Down",
        }
    }
}

pub const fn unbound_label(chinese: bool) -> &'static str {
    match chinese {
        true => "未设置",
        false => "Not set",
    }
}

pub const fn recording_pill_label(chinese: bool) -> &'static str {
    match chinese {
        true => "请按下你要设置的按键",
        false => "Press the shortcut keys",
    }
}

pub const fn recording_hint_label(chinese: bool) -> &'static str {
    match chinese {
        true => "Esc 取消；点击右侧 × 清空绑定",
        false => "Esc to cancel; click × on the right to clear",
    }
}

pub const fn conflict_row_detail(chinese: bool) -> &'static str {
    match chinese {
        true => "此项与刚录入的快捷键冲突",
        false => "Conflicts with the shortcut you just recorded",
    }
}

pub const fn pending_status_label(chinese: bool) -> &'static str {
    match chinese {
        true => "待确认",
        false => "Pending",
    }
}

pub const fn unavailable_status_label(chinese: bool) -> &'static str {
    match chinese {
        true => "待接入",
        false => "Unavailable",
    }
}

pub fn clear_button_label(title: &str, chinese: bool) -> String {
    match chinese {
        true => format!("清空{title}快捷键"),
        false => format!("Clear {title} shortcut"),
    }
}

/// Same-row AND filter matching (`SettingsGroup.qml:20-28`).
pub fn matches_filter(
    query: &str,
    category_label: &str,
    group: ShortcutGroup,
    title: &str,
    detail: &str,
    value_or_action: &str,
    chinese: bool,
) -> bool {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return true;
    }
    let haystack = format!(
        "{category_label} {} {title} {detail} {value_or_action}",
        group.section_title(chinese)
    )
    .to_lowercase();
    trimmed
        .to_lowercase()
        .split_whitespace()
        .all(|word| haystack.contains(word))
}

// ---------------------------------------------------------------------------
// Device-independent keys, physical OEM identity, and validation
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ShortcutModifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

impl ShortcutModifiers {
    pub const NONE: Self = Self {
        ctrl: false,
        alt: false,
        shift: false,
        meta: false,
    };

    pub const fn is_empty(self) -> bool {
        !self.ctrl && !self.alt && !self.shift && !self.meta
    }

    pub const fn bits(self) -> u8 {
        (self.ctrl as u8)
            | ((self.alt as u8) << 1)
            | ((self.shift as u8) << 2)
            | ((self.meta as u8) << 3)
    }
}

/// US-ANSI unshifted OEM punctuation keys so shifted symbols (`+`) and their
/// base key with Shift (`Shift+=`) share one physical conflict identity
/// (`shortcut_service.cpp:48-56`, `tests/shortcut_tests.cpp:80-81`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OemKey {
    Equal,
    Minus,
    LeftBracket,
    RightBracket,
    Backslash,
    Semicolon,
    Apostrophe,
    Comma,
    Period,
    Slash,
    Backquote,
}

impl OemKey {
    const fn portable_name(self) -> &'static str {
        match self {
            Self::Equal => "=",
            Self::Minus => "-",
            Self::LeftBracket => "[",
            Self::RightBracket => "]",
            Self::Backslash => "\\",
            Self::Semicolon => ";",
            Self::Apostrophe => "'",
            Self::Comma => ",",
            Self::Period => ".",
            Self::Slash => "/",
            Self::Backquote => "`",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PhysicalKey {
    Letter(char),
    Digit(u8),
    NumpadDigit(u8),
    Function(u8),
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    Space,
    Tab,
    Backspace,
    Enter,
    Esc,
    MediaPlayPause,
    MediaNext,
    MediaPrevious,
    MediaStop,
    VolumeUp,
    VolumeDown,
    VolumeMute,
    Oem(OemKey),
}

impl PhysicalKey {
    /// Matches `shortcut_service.cpp:70`: F1..F24 and volume/media keys do not
    /// require Ctrl/Alt in global scope.
    pub const fn is_special_global_key(self) -> bool {
        matches!(
            self,
            Self::Function(1..=24)
                | Self::VolumeMute
                | Self::VolumeDown
                | Self::VolumeUp
                | Self::MediaNext
                | Self::MediaPrevious
                | Self::MediaStop
                | Self::MediaPlayPause
        )
    }

    pub fn portable_name(self) -> String {
        match self {
            Self::Letter(c) => c.to_ascii_uppercase().to_string(),
            Self::Digit(d) => d.to_string(),
            Self::NumpadDigit(d) => format!("Num+{d}"),
            Self::Function(n) => format!("F{n}"),
            Self::Left => "Left".to_owned(),
            Self::Right => "Right".to_owned(),
            Self::Up => "Up".to_owned(),
            Self::Down => "Down".to_owned(),
            Self::Home => "Home".to_owned(),
            Self::End => "End".to_owned(),
            Self::PageUp => "PgUp".to_owned(),
            Self::PageDown => "PgDown".to_owned(),
            Self::Insert => "Ins".to_owned(),
            Self::Delete => "Del".to_owned(),
            Self::Space => "Space".to_owned(),
            Self::Tab => "Tab".to_owned(),
            Self::Backspace => "Backspace".to_owned(),
            Self::Enter => "Return".to_owned(),
            Self::Esc => "Esc".to_owned(),
            Self::MediaPlayPause => "MediaPlayPause".to_owned(),
            Self::MediaNext => "MediaNext".to_owned(),
            Self::MediaPrevious => "MediaPrevious".to_owned(),
            Self::MediaStop => "MediaStop".to_owned(),
            Self::VolumeUp => "VolumeUp".to_owned(),
            Self::VolumeDown => "VolumeDown".to_owned(),
            Self::VolumeMute => "VolumeMute".to_owned(),
            Self::Oem(oem) => oem.portable_name().to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShortcutIdentity {
    pub modifiers: u8,
    pub key: PhysicalKey,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CanonicalShortcut {
    pub modifiers: ShortcutModifiers,
    pub key: PhysicalKey,
}

impl CanonicalShortcut {
    pub const fn identity(self) -> ShortcutIdentity {
        ShortcutIdentity {
            modifiers: self.modifiers.bits(),
            key: self.key,
        }
    }

    /// Formats in Qt `PortableText`-compatible order (`Ctrl+Alt+Shift+Meta+<Key>`).
    pub fn format_portable(self) -> String {
        let mut out = String::new();
        if self.modifiers.ctrl {
            out.push_str("Ctrl+");
        }
        if self.modifiers.alt {
            out.push_str("Alt+");
        }
        if self.modifiers.shift {
            out.push_str("Shift+");
        }
        if self.modifiers.meta {
            out.push_str("Meta+");
        }
        out.push_str(&self.key.portable_name());
        out
    }

    /// Parses a single key combination string. Empty string returns `Ok(None)`.
    /// Rejects whitespace-only strings, multi-chord sequences (`Ctrl+K, Ctrl+C`),
    /// modifier-only inputs (`Ctrl`), and unknown key tokens.
    pub fn parse(raw: &str) -> Result<Option<Self>, ShortcutValidationError> {
        if raw.is_empty() {
            return Ok(None);
        }
        if raw.trim().is_empty() || raw.contains(", ") {
            return Err(ShortcutValidationError::Unrecognized);
        }
        let s = raw.trim();

        // Special-case trailing literal "+" (e.g. "Ctrl++" or "+") before splitting on '+'.
        let (mod_part, key_token) = if s == "+" {
            ("", "+")
        } else if let Some(prefix) = s.strip_suffix("++") {
            (prefix, "+")
        } else if let Some(idx) = s.rfind('+') {
            (&s[..idx], &s[idx + 1..])
        } else {
            ("", s)
        };

        let mut modifiers = ShortcutModifiers::NONE;
        let mut is_keypad = false;
        if !mod_part.is_empty() {
            for token in mod_part.split('+') {
                match token.trim().to_ascii_lowercase().as_str() {
                    "ctrl" | "control" => modifiers.ctrl = true,
                    "alt" | "option" => modifiers.alt = true,
                    "shift" => modifiers.shift = true,
                    "meta" | "win" | "windows" | "super" | "cmd" | "command" | "platform" => {
                        modifiers.meta = true;
                    }
                    "num" | "numpad" | "keypad" => is_keypad = true,
                    "" => return Err(ShortcutValidationError::Unrecognized),
                    _ => return Err(ShortcutValidationError::Unrecognized),
                }
            }
        }

        // Reject multi-chord strings written without space (e.g. "Ctrl+K,Ctrl+C")
        // while still allowing a literal comma key like "," or "Ctrl+,".
        if key_token.len() > 1 && key_token.contains(',') {
            return Err(ShortcutValidationError::Unrecognized);
        }

        if is_standalone_modifier(key_token) {
            return Err(ShortcutValidationError::Unrecognized);
        }

        let (key, implied_shift) =
            parse_key_token(key_token, is_keypad).ok_or(ShortcutValidationError::Unrecognized)?;
        if implied_shift {
            modifiers.shift = true;
        }
        Ok(Some(Self { modifiers, key }))
    }

    pub fn from_key_event(event: &ShortcutKeyEvent) -> Result<Self, ShortcutValidationError> {
        if event.key.is_empty() || is_standalone_modifier(&event.key) {
            return Err(ShortcutValidationError::Unrecognized);
        }
        let (key, implied_shift) = parse_key_token(&event.key, event.is_keypad)
            .ok_or(ShortcutValidationError::Unrecognized)?;
        let mut modifiers = event.modifiers;
        if implied_shift {
            modifiers.shift = true;
        }
        Ok(Self { modifiers, key })
    }
}

/// Device-independent key-down event injected by GPUI or unit tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutKeyEvent {
    pub key: String,
    pub modifiers: ShortcutModifiers,
    pub is_repeat: bool,
    pub is_keypad: bool,
}

impl ShortcutKeyEvent {
    pub fn new(
        key: impl Into<String>,
        modifiers: ShortcutModifiers,
        is_repeat: bool,
        is_keypad: bool,
    ) -> Self {
        Self {
            key: key.into(),
            modifiers,
            is_repeat,
            is_keypad,
        }
    }

    pub fn is_bare_escape(&self) -> bool {
        self.modifiers.is_empty()
            && matches!(
                self.key.trim().to_ascii_lowercase().as_str(),
                "escape" | "esc"
            )
    }
}

/// Matches `shortcut_service.cpp:214` standalone modifier guard.
pub fn is_standalone_modifier(key: &str) -> bool {
    matches!(
        key.trim().to_ascii_lowercase().as_str(),
        "control"
            | "ctrl"
            | "shift"
            | "alt"
            | "altgr"
            | "alt_gr"
            | "meta"
            | "win"
            | "windows"
            | "super"
            | "cmd"
            | "command"
            | "platform"
            | "controlleft"
            | "controlright"
            | "shiftleft"
            | "shiftright"
            | "altleft"
            | "altright"
            | "metaleft"
            | "metaright"
    )
}

fn parse_key_token(token: &str, is_keypad: bool) -> Option<(PhysicalKey, bool)> {
    let trimmed = if token == " " { " " } else { token.trim() };
    if trimmed.is_empty() {
        return None;
    }

    if trimmed.len() == 1 {
        let ch = trimmed.chars().next()?;
        if ch.is_ascii_alphabetic() {
            return Some((PhysicalKey::Letter(ch.to_ascii_uppercase()), false));
        }
        if ch.is_ascii_digit() {
            let d = (ch as u8) - b'0';
            return Some(if is_keypad {
                (PhysicalKey::NumpadDigit(d), false)
            } else {
                (PhysicalKey::Digit(d), false)
            });
        }
        return match ch {
            ' ' => Some((PhysicalKey::Space, false)),
            '=' => Some((PhysicalKey::Oem(OemKey::Equal), false)),
            '+' => Some((PhysicalKey::Oem(OemKey::Equal), true)),
            '-' => Some((PhysicalKey::Oem(OemKey::Minus), false)),
            '_' => Some((PhysicalKey::Oem(OemKey::Minus), true)),
            '[' => Some((PhysicalKey::Oem(OemKey::LeftBracket), false)),
            '{' => Some((PhysicalKey::Oem(OemKey::LeftBracket), true)),
            ']' => Some((PhysicalKey::Oem(OemKey::RightBracket), false)),
            '}' => Some((PhysicalKey::Oem(OemKey::RightBracket), true)),
            '\\' => Some((PhysicalKey::Oem(OemKey::Backslash), false)),
            '|' => Some((PhysicalKey::Oem(OemKey::Backslash), true)),
            ';' => Some((PhysicalKey::Oem(OemKey::Semicolon), false)),
            ':' => Some((PhysicalKey::Oem(OemKey::Semicolon), true)),
            '\'' => Some((PhysicalKey::Oem(OemKey::Apostrophe), false)),
            '"' => Some((PhysicalKey::Oem(OemKey::Apostrophe), true)),
            ',' => Some((PhysicalKey::Oem(OemKey::Comma), false)),
            '<' => Some((PhysicalKey::Oem(OemKey::Comma), true)),
            '.' => Some((PhysicalKey::Oem(OemKey::Period), false)),
            '>' => Some((PhysicalKey::Oem(OemKey::Period), true)),
            '/' => Some((PhysicalKey::Oem(OemKey::Slash), false)),
            '?' => Some((PhysicalKey::Oem(OemKey::Slash), true)),
            '`' => Some((PhysicalKey::Oem(OemKey::Backquote), false)),
            '~' => Some((PhysicalKey::Oem(OemKey::Backquote), true)),
            '!' => Some((PhysicalKey::Digit(1), true)),
            '@' => Some((PhysicalKey::Digit(2), true)),
            '#' => Some((PhysicalKey::Digit(3), true)),
            '$' => Some((PhysicalKey::Digit(4), true)),
            '%' => Some((PhysicalKey::Digit(5), true)),
            '^' => Some((PhysicalKey::Digit(6), true)),
            '&' => Some((PhysicalKey::Digit(7), true)),
            '*' => Some((PhysicalKey::Digit(8), true)),
            '(' => Some((PhysicalKey::Digit(9), true)),
            ')' => Some((PhysicalKey::Digit(0), true)),
            _ => None,
        };
    }

    let lower = trimmed.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix('f')
        && let Ok(n) = rest.parse::<u8>()
        && (1..=24).contains(&n)
    {
        return Some((PhysicalKey::Function(n), false));
    }
    if let Some(rest) = lower
        .strip_prefix("numpad")
        .or_else(|| lower.strip_prefix("kp"))
        && rest.len() == 1
        && let Some(c) = rest.chars().next()
        && c.is_ascii_digit()
    {
        return Some((PhysicalKey::NumpadDigit((c as u8) - b'0'), false));
    }

    let key = match lower.as_str() {
        "left" | "arrowleft" => PhysicalKey::Left,
        "right" | "arrowright" => PhysicalKey::Right,
        "up" | "arrowup" => PhysicalKey::Up,
        "down" | "arrowdown" => PhysicalKey::Down,
        "home" => PhysicalKey::Home,
        "end" => PhysicalKey::End,
        "pageup" | "page_up" | "pgup" | "prior" => PhysicalKey::PageUp,
        "pagedown" | "page_down" | "pgdown" | "next" => PhysicalKey::PageDown,
        "insert" | "ins" => PhysicalKey::Insert,
        "delete" | "del" => PhysicalKey::Delete,
        "space" | "spacebar" => PhysicalKey::Space,
        "tab" | "backtab" => PhysicalKey::Tab,
        "backspace" | "bksp" => PhysicalKey::Backspace,
        "return" | "enter" => PhysicalKey::Enter,
        "escape" | "esc" => PhysicalKey::Esc,
        "mediaplay" | "mediaplaypause" | "mediatoggleplaypause" | "media_play_pause" => {
            PhysicalKey::MediaPlayPause
        }
        "medianext" | "mediatracknext" | "media_next_track" => PhysicalKey::MediaNext,
        "mediaprevious" | "mediaprev" | "mediatrackprevious" | "media_prev_track" => {
            PhysicalKey::MediaPrevious
        }
        "mediastop" | "media_stop" => PhysicalKey::MediaStop,
        "volumeup" | "volume_up" => PhysicalKey::VolumeUp,
        "volumedown" | "volume_down" => PhysicalKey::VolumeDown,
        "volumemute" | "volume_mute" | "mute" => PhysicalKey::VolumeMute,
        _ => return None,
    };
    Some((key, false))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutValidationError {
    Unrecognized,
    ReservedBySystem,
    GlobalNeedsModifier,
    Conflict { other: ShortcutAction },
}

impl ShortcutValidationError {
    /// Exact error strings from `shortcut_service.cpp:64, 69, 72, 128, 170`.
    pub fn message(self, chinese: bool) -> String {
        match (self, chinese) {
            (Self::Unrecognized, true) => {
                "无法识别该按键，请输入一个完整组合键，不能只使用修饰键。".to_owned()
            }
            (Self::Unrecognized, false) => {
                "Unrecognized shortcut. Enter a complete key combination, not modifiers only."
                    .to_owned()
            }
            (Self::ReservedBySystem, true) => "该组合键由 Windows 保留，请换一个按键。".to_owned(),
            (Self::ReservedBySystem, false) => {
                "This shortcut is reserved by Windows. Please choose another key.".to_owned()
            }
            (Self::GlobalNeedsModifier, true) => {
                "全局快捷键请搭配 Ctrl 或 Alt，避免影响其他应用的输入。".to_owned()
            }
            (Self::GlobalNeedsModifier, false) => {
                "Global shortcuts must include Ctrl or Alt to avoid interfering with typing."
                    .to_owned()
            }
            (Self::Conflict { other }, true) => {
                format!("与“{}”的快捷键冲突，未保存。", other.title(true))
            }
            (Self::Conflict { other }, false) => {
                format!("Conflicts with \"{}\". Not saved.", other.title(false))
            }
        }
    }
}

/// Matches `shortcut_service.cpp:60-74`.
pub fn validate_binding(
    shortcut: CanonicalShortcut,
    group: ShortcutGroup,
) -> Result<(), ShortcutValidationError> {
    let mods = shortcut.modifiers;
    let key = shortcut.key;
    let is_global = group == ShortcutGroup::Global;

    let reserved = mods.meta
        || (mods.alt
            && matches!(
                key,
                PhysicalKey::Tab | PhysicalKey::Esc | PhysicalKey::Function(4) | PhysicalKey::Space
            ))
        || (mods.ctrl && key == PhysicalKey::Esc)
        || (mods.ctrl && mods.alt && key == PhysicalKey::Delete)
        || (is_global && key == PhysicalKey::Function(12));
    if reserved {
        return Err(ShortcutValidationError::ReservedBySystem);
    }

    if is_global && !key.is_special_global_key() && !(mods.ctrl || mods.alt) {
        return Err(ShortcutValidationError::GlobalNeedsModifier);
    }

    Ok(())
}

pub fn validate_text(
    text: &str,
    group: ShortcutGroup,
) -> Result<Option<CanonicalShortcut>, ShortcutValidationError> {
    let Some(shortcut) = CanonicalShortcut::parse(text)? else {
        return Ok(None);
    };
    validate_binding(shortcut, group)?;
    Ok(Some(shortcut))
}

/// Checks conflicts ONLY within the same scope (`shortcut_service.cpp:165-171`).
/// Different scopes may share the same binding (`tests/shortcut_tests.cpp:79`).
pub fn find_conflict(
    action: ShortcutAction,
    candidate: CanonicalShortcut,
    bindings: &[String; ShortcutAction::TOTAL_COUNT],
) -> Option<ShortcutAction> {
    let target_id = candidate.identity();
    let group = action.group();
    for other in ShortcutAction::ALL {
        if other == action || other.group() != group {
            continue;
        }
        let existing = &bindings[other.index()];
        if existing.is_empty() {
            continue;
        }
        if let Ok(Some(parsed)) = CanonicalShortcut::parse(existing)
            && parsed.identity() == target_id
        {
            return Some(other);
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeShortcut {
    pub modifiers: u32,
    pub vk: u32,
}

pub fn native_windows_shortcut(key: CanonicalShortcut) -> NativeShortcut {
    let m = key.modifiers;
    let vk = match key.key {
        PhysicalKey::Letter(c) => c.to_ascii_uppercase() as u32,
        PhysicalKey::Digit(d) => 0x30 + u32::from(d),
        PhysicalKey::NumpadDigit(d) => 0x60 + u32::from(d),
        PhysicalKey::Function(n) => 0x70 + u32::from(n) - 1,
        PhysicalKey::Left => 0x25,
        PhysicalKey::Up => 0x26,
        PhysicalKey::Right => 0x27,
        PhysicalKey::Down => 0x28,
        PhysicalKey::Home => 0x24,
        PhysicalKey::End => 0x23,
        PhysicalKey::PageUp => 0x21,
        PhysicalKey::PageDown => 0x22,
        PhysicalKey::Insert => 0x2d,
        PhysicalKey::Delete => 0x2e,
        PhysicalKey::Space => 0x20,
        PhysicalKey::Tab => 0x09,
        PhysicalKey::Backspace => 0x08,
        PhysicalKey::Enter => 0x0d,
        PhysicalKey::Esc => 0x1b,
        PhysicalKey::MediaPlayPause => 0xb3,
        PhysicalKey::MediaNext => 0xb0,
        PhysicalKey::MediaPrevious => 0xb1,
        PhysicalKey::MediaStop => 0xb2,
        PhysicalKey::VolumeUp => 0xaf,
        PhysicalKey::VolumeDown => 0xae,
        PhysicalKey::VolumeMute => 0xad,
        PhysicalKey::Oem(oem) => match oem {
            OemKey::Equal => 0xbb,
            OemKey::Minus => 0xbd,
            OemKey::LeftBracket => 0xdb,
            OemKey::RightBracket => 0xdd,
            OemKey::Backslash => 0xdc,
            OemKey::Semicolon => 0xba,
            OemKey::Apostrophe => 0xde,
            OemKey::Comma => 0xbc,
            OemKey::Period => 0xbe,
            OemKey::Slash => 0xbf,
            OemKey::Backquote => 0xc0,
        },
    };
    NativeShortcut {
        modifiers: (m.alt as u32)
            | ((m.ctrl as u32) << 1)
            | ((m.shift as u32) << 2)
            | ((m.meta as u32) << 3),
        vk,
    }
}

/// Validate the entire user-enabled global group before registering any key.
/// A conflict or invalid setting cannot quietly become a missing binding.
pub fn validated_global_group(bindings: &[String;5]) -> Result<[Option<CanonicalShortcut>;5], ShortcutValidationError> {
    let mut result = [None;5];
    for (slot, binding) in bindings.iter().enumerate() {
        if let Some(key) = validate_text(binding, ShortcutGroup::Global)? {
            if let Some(prior) = result[..slot].iter().position(|other| other.is_some_and(|other: CanonicalShortcut| other.identity()==key.identity())) {
                return Err(ShortcutValidationError::Conflict { other: ShortcutAction::GLOBAL_ACTIONS[prior] });
            }
            result[slot] = Some(key);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whole_group_validates_native_keys_without_silent_drops() {
        let mut keys = ShortcutAction::GLOBAL_ACTIONS.map(|action|action.default_binding().to_string());
        let validated = validated_global_group(&keys).unwrap();
        assert_eq!(native_windows_shortcut(validated[0].unwrap()), NativeShortcut { modifiers: 3, vk: 0x74 });
        keys[1] = keys[0].clone();
        assert!(matches!(validated_global_group(&keys), Err(ShortcutValidationError::Conflict { .. })));
        keys[1] = "A".into();
        assert_eq!(validated_global_group(&keys), Err(ShortcutValidationError::GlobalNeedsModifier));
        keys[1] = "Alt+Tab".into();
        assert_eq!(validated_global_group(&keys), Err(ShortcutValidationError::ReservedBySystem));
        keys[1].clear();
        assert!(validated_global_group(&keys).unwrap()[1].is_none());
    }
}
