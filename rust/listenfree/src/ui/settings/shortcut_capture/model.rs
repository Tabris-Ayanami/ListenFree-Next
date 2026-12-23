//! Device-independent model, key normalization, validation, scope-local conflict
//! detection, and capture session state machine for the ListenFree Settings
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
//! Zero GPUI or external crate dependencies so this module compiles and runs
//! standalone under `rustc --edition=2024 --test -D warnings`.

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

/// Exact 5 application + 5 global shortcut actions from
/// `SettingsPage.qml:1114-1118, 1139-1143` and `shortcut_service.cpp:16-22`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShortcutAction {
    AppPlayPause = 0,
    AppPrevious = 1,
    AppNext = 2,
    AppFocusSearch = 3,
    AppBack = 4,
    GlobalPlayPause = 5,
    GlobalPrevious = 6,
    GlobalNext = 7,
    GlobalVolumeUp = 8,
    GlobalVolumeDown = 9,
}

impl ShortcutAction {
    pub const ALL: [Self; 10] = [
        Self::AppPlayPause,
        Self::AppPrevious,
        Self::AppNext,
        Self::AppFocusSearch,
        Self::AppBack,
        Self::GlobalPlayPause,
        Self::GlobalPrevious,
        Self::GlobalNext,
        Self::GlobalVolumeUp,
        Self::GlobalVolumeDown,
    ];

    pub const APP_ACTIONS: [Self; 5] = [
        Self::AppPlayPause,
        Self::AppPrevious,
        Self::AppNext,
        Self::AppFocusSearch,
        Self::AppBack,
    ];

    pub const GLOBAL_ACTIONS: [Self; 5] = [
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
            | Self::AppBack => ShortcutGroup::Application,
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
            Self::GlobalVolumeUp => "volumeUp",
            Self::GlobalVolumeDown => "volumeDown",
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
            (Self::GlobalVolumeUp, true) => "提高音量",
            (Self::GlobalVolumeUp, false) => "Volume up",
            (Self::GlobalVolumeDown, true) => "降低音量",
            (Self::GlobalVolumeDown, false) => "Volume down",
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

    /// Exact defaults from `shortcut_service.cpp:16-22` and `settings_schema.h:392-439`.
    pub const fn default_binding(self) -> &'static str {
        match self {
            Self::AppPlayPause => "Ctrl+F5",
            Self::AppPrevious => "Ctrl+Left",
            Self::AppNext => "Ctrl+Right",
            Self::AppFocusSearch => "F1",
            Self::AppBack => "Esc",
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
    bindings: &[String; 10],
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
    pub bindings: [String; 10],
    pub row_status: [ShortcutBindingStatus; 10],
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
        assert_eq!(ShortcutAction::ALL.len(), 10);
        assert_eq!(ShortcutGroup::Application.actions().len(), 5);
        assert_eq!(ShortcutGroup::Global.actions().len(), 5);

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
