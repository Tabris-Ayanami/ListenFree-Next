//! Pure controlled state model, capability gates, digest/generation validation,
//! sanitization, focus choreography, and motion state for ListenFree's original
//! Source Manager dialog.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml` (lines 960-1033, 1375-1668)
//! - `music_player_desktop/translations/en_US.json`
//! - `src/qmlbridge/source_controller.{h,cpp}`
//! - `docs/rust-approved-source-selection.md`
//!
//! Security & boundary contract:
//! - Pure controlled UI model: zero networking, zero filesystem I/O, zero script
//!   execution, zero logging, and zero automatic authorization.
//! - Source IDs are validated strictly as lowercase 64-char SHA-256 hex digests
//!   ([`SourceDigestId`]), matching `meliora_core::source_store::SourceRecord`.
//! - Every host snapshot carries a monotonic [`SourceManagerGeneration`]. Stale
//!   snapshots (`next.generation < current.generation`) are ignored; outgoing
//!   events echo the exact snapshot generation and stale event generations are
//!   rejected.
//! - Selection emits intent only and never mutates `active_id` optimistically.
//! - Unapproved, `NeedsReapproval`, or `InvalidGrant` sources cannot emit
//!   [`SourceManagerEvent::SelectSource`] even if `entry.selectable` is `true`.
//! - `SourceManagerCapabilities::default()` fails closed (all `false`).
//! - `SourceManagerEvent`'s `Debug` implementation redacts online import URLs.
//! - Zero GPUI or external crate dependencies so this module compiles and runs
//!   standalone under `rustc --edition=2024 --test -D warnings`.

use std::{
    collections::{HashMap, HashSet},
    fmt,
};

use super::layout::{
    CHECKBOX_COLOR_ANIM_MS, ColorTrack, DialogMotion, DialogMotionFrame, ROW_COLOR_ANIM_MS,
    SUMMARY_BUTTON_COLOR_ANIM_MS, ScalarTrack, SourceManagerPalette, UI_BUTTON_COLOR_ANIM_MS,
    UI_BUTTON_PRESSED_SCALE, UI_BUTTON_SCALE_ANIM_MS, effective_duration_ms,
};

// Bounds matching `meliora_core::source_store.rs` and safe UI display limits.
pub const MAX_SOURCE_NAME_CHARS: usize = 64;
pub const MAX_SOURCE_VERSION_CHARS: usize = 32;
pub const MAX_SOURCE_STATUS_CHARS: usize = 96;
pub const MAX_MESSAGE_CHARS: usize = 160;
pub const MAX_URL_DRAFT_CHARS: usize = 2048;

// ---------------------------------------------------------------------------
// Exact localized copy (`SettingsPage.qml`, `en_US.json`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceManagerCopy {
    pub summary_section: &'static str,
    pub summary_active_prefix: &'static str,
    pub summary_active_none: &'static str,
    pub summary_active_invalid: &'static str,
    pub summary_description: &'static str,
    pub summary_manage_button: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub reconnect: &'static str,
    pub reconnect_unavailable: &'static str,
    pub close_label: &'static str,
    pub empty_sources: &'static str,
    pub unnamed_source: &'static str,
    pub update_prompt_label: &'static str,
    pub remove_label: &'static str,
    pub auth_unapproved: &'static str,
    pub auth_needs_reapproval: &'static str,
    pub auth_invalid: &'static str,
    pub auth_review_button: &'static str,
    pub auth_revoke_button: &'static str,
    pub selection_invalid_notice: &'static str,
    pub import_section: &'static str,
    pub url_placeholder: &'static str,
    pub online_import: &'static str,
    pub online_import_unavailable: &'static str,
    pub local_import: &'static str,
    pub local_import_unavailable: &'static str,
    pub action_unavailable_notice: &'static str,
}

pub const COPY_ZH: SourceManagerCopy = SourceManagerCopy {
    summary_section: "音源选择与管理",
    summary_active_prefix: "当前音源  ·  ",
    summary_active_none: "无",
    summary_active_invalid: "选择记录无效",
    summary_description: "同一时间最多选择一个音源，切换请进入音源管理。",
    summary_manage_button: "音源管理",
    title: "音源管理",
    subtitle: "当前一次只能启用一个音源；导入、移除与更新检测由后端接口完成。",
    reconnect: "重新连接",
    reconnect_unavailable: "当前不可重新连接",
    close_label: "关闭",
    empty_sources: "暂无已导入音源。",
    unnamed_source: "未命名音源",
    update_prompt_label: "允许更新弹窗",
    remove_label: "移除音源",
    auth_unapproved: "未授权",
    auth_needs_reapproval: "需重新授权",
    auth_invalid: "授权无效",
    auth_review_button: "审阅授权",
    auth_revoke_button: "撤销授权",
    selection_invalid_notice: "音源选择记录无效；未启用任何音源，仍可移除或撤销授权。",
    import_section: "导入音源",
    url_placeholder: "https://example.com/source.js",
    online_import: "在线导入",
    online_import_unavailable: "在线导入暂不可用",
    local_import: "本地导入",
    local_import_unavailable: "本地导入暂不可用",
    action_unavailable_notice: "该操作尚未接入或当前不可用。",
};

pub const COPY_EN: SourceManagerCopy = SourceManagerCopy {
    summary_section: "Source selection and management",
    summary_active_prefix: "Active source  ·  ",
    summary_active_none: "None",
    summary_active_invalid: "invalid selection",
    summary_description: "One source can be active at a time. Switch in Source Manager.",
    summary_manage_button: "Source Manager",
    title: "Source Manager",
    subtitle: "One source can be active at a time. Import, removal and update checks are handled by the source service.",
    reconnect: "Reconnect",
    reconnect_unavailable: "Reconnect unavailable",
    close_label: "Close",
    empty_sources: "No imported sources.",
    unnamed_source: "Unnamed source",
    update_prompt_label: "Allow update notifications",
    remove_label: "Remove source",
    auth_unapproved: "Not authorized",
    auth_needs_reapproval: "Re-approval required",
    auth_invalid: "Invalid grant",
    auth_review_button: "Review grant",
    auth_revoke_button: "Revoke grant",
    selection_invalid_notice: "Source selection record invalid; no source is active. Removal and revocation remain available.",
    import_section: "Import source",
    url_placeholder: "https://example.com/source.js",
    online_import: "Import from URL",
    online_import_unavailable: "URL import unavailable",
    local_import: "Import file",
    local_import_unavailable: "File import unavailable",
    action_unavailable_notice: "This action is not connected or currently unavailable.",
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SourceManagerLocale {
    #[default]
    ZhCn,
    EnUs,
}

impl SourceManagerLocale {
    pub const fn from_is_chinese(is_chinese: bool) -> Self {
        if is_chinese { Self::ZhCn } else { Self::EnUs }
    }

    pub const fn is_chinese(self) -> bool {
        matches!(self, Self::ZhCn)
    }

    pub const fn copy(self) -> &'static SourceManagerCopy {
        match self {
            Self::ZhCn => &COPY_ZH,
            Self::EnUs => &COPY_EN,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SourceManagerTheme {
    #[default]
    Light,
    Dark,
}

impl SourceManagerTheme {
    pub const fn from_dark_mode(dark_mode: bool) -> Self {
        if dark_mode { Self::Dark } else { Self::Light }
    }

    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

/// Global motion style (`AppTheme.qml:80-82`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SourceManagerMotionStyle {
    #[default]
    Elegant,
    Bright,
}

impl SourceManagerMotionStyle {
    pub const fn scale(self) -> f32 {
        match self {
            Self::Elegant => 1.0,
            Self::Bright => 0.72,
        }
    }
}

// ---------------------------------------------------------------------------
// Structured SHA-256 digest ID & explicit monotonic generation
// ---------------------------------------------------------------------------

/// Lowercase 64-character SHA-256 hex digest identifying an imported source.
/// Rejects filenames, URLs, arbitrary text, and control characters.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceDigestId(String);

impl SourceDigestId {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.len() != 64 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        Some(Self(trimmed.to_ascii_lowercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn short_hex(&self) -> &str {
        &self.0[..8]
    }
}

impl fmt::Debug for SourceDigestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SourceDigestId({}...)", self.short_hex())
    }
}

impl fmt::Display for SourceDigestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Explicit monotonic snapshot/event generation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceManagerGeneration(pub u64);

impl SourceManagerGeneration {
    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

// ---------------------------------------------------------------------------
// Authorization, capabilities, entries, and snapshot
// ---------------------------------------------------------------------------

/// Host-verified authorization state without embedding raw origin URLs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SourceAuthorizationState {
    #[default]
    Unapproved,
    /// Standard Option 1 LX source: selectable and connectable directly
    /// without a manual per-origin allowlist (LPAC sandbox + SSRF protection
    /// remain enforced transparently).
    Standard,
    Approved { origin_count: usize },
    NeedsReapproval,
    InvalidGrant,
}

impl SourceAuthorizationState {
    pub const fn is_approved(self) -> bool {
        matches!(self, Self::Standard)
            || matches!(self, Self::Approved { origin_count } if origin_count > 0)
    }

    pub const fn has_revocable_grant(self) -> bool {
        matches!(
            self,
            Self::Approved { origin_count } if origin_count > 0
        ) || matches!(self, Self::NeedsReapproval | Self::InvalidGrant)
    }
}

/// Explicit fail-closed host capability declaration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SourceManagerCapabilities {
    pub select_source: bool,
    pub toggle_update_prompt: bool,
    pub remove_source: bool,
    pub local_import: bool,
    pub online_import: bool,
    /// Matches QML `sourceController && sourceController.hostAvailable` (controls visibility).
    pub host_available: bool,
    /// Controls enabled state of the reconnect button when `host_available` is true.
    pub reconnect_host: bool,
    /// Exposes the host-owned authorization review trigger on unapproved/re-approval rows.
    pub review_authorization: bool,
    /// Exposes the host-owned revoke trigger on approved/invalid/re-approval rows.
    pub revoke_authorization: bool,
}

impl SourceManagerCapabilities {
    pub const fn none() -> Self {
        Self {
            select_source: false,
            toggle_update_prompt: false,
            remove_source: false,
            local_import: false,
            online_import: false,
            host_available: false,
            reconnect_host: false,
            review_authorization: false,
            revoke_authorization: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceManagerEntry {
    pub id: SourceDigestId,
    pub name: String,
    pub version: String,
    pub status: String,
    pub update_prompt: bool,
    pub removable: bool,
    /// Host eligibility flag; still ANDed with `authorization.is_approved()` and capabilities.
    pub selectable: bool,
    pub authorization: SourceAuthorizationState,
}

impl SourceManagerEntry {
    pub fn sanitized(mut self) -> Self {
        self.name = sanitize_single_line(&self.name, MAX_SOURCE_NAME_CHARS);
        self.version = sanitize_single_line(&self.version, MAX_SOURCE_VERSION_CHARS);
        self.status = sanitize_single_line(&self.status, MAX_SOURCE_STATUS_CHARS);
        self
    }

    pub fn display_name<'a>(&'a self, locale: SourceManagerLocale) -> &'a str {
        if self.name.is_empty() {
            locale.copy().unnamed_source
        } else {
            &self.name
        }
    }

    /// Formats the QML metadata line `version  ·  status` plus authorization state when blocked.
    pub fn meta_line(&self, locale: SourceManagerLocale) -> String {
        let copy = locale.copy();
        let mut parts: Vec<&str> = Vec::with_capacity(3);
        if !self.version.is_empty() {
            parts.push(&self.version);
        }
        if !self.status.is_empty() {
            parts.push(&self.status);
        }
        match self.authorization {
            SourceAuthorizationState::Unapproved => parts.push(copy.auth_unapproved),
            SourceAuthorizationState::Standard => {}
            SourceAuthorizationState::NeedsReapproval => parts.push(copy.auth_needs_reapproval),
            SourceAuthorizationState::InvalidGrant => parts.push(copy.auth_invalid),
            SourceAuthorizationState::Approved { origin_count } if origin_count == 0 => {
                parts.push(copy.auth_unapproved)
            }
            SourceAuthorizationState::Approved { .. } => {}
        }
        parts.join("  ·  ")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceManagerSnapshot {
    pub open: bool,
    pub generation: SourceManagerGeneration,
    /// Optional host-issued active selection token generation (`source_store`).
    pub selection_generation: Option<u64>,
    pub entries: Vec<SourceManagerEntry>,
    pub active_id: Option<SourceDigestId>,
    /// True when the persisted selection record is invalid/corrupted.
    pub selection_invalid: bool,
    pub busy: bool,
    pub capabilities: SourceManagerCapabilities,
    pub status_message: String,
    pub error_message: String,
    pub locale: SourceManagerLocale,
    pub theme: SourceManagerTheme,
    pub reduced_motion: bool,
    pub motion_style: SourceManagerMotionStyle,
    pub overlay_corner_radius: f32,
}

impl Default for SourceManagerSnapshot {
    fn default() -> Self {
        Self {
            open: false,
            generation: SourceManagerGeneration(0),
            selection_generation: None,
            entries: Vec::new(),
            active_id: None,
            selection_invalid: false,
            busy: false,
            capabilities: SourceManagerCapabilities::none(),
            status_message: String::new(),
            error_message: String::new(),
            locale: SourceManagerLocale::ZhCn,
            theme: SourceManagerTheme::Light,
            reduced_motion: false,
            motion_style: SourceManagerMotionStyle::Elegant,
            overlay_corner_radius: 0.0,
        }
    }
}

impl SourceManagerSnapshot {
    pub fn sanitized(mut self) -> Self {
        let mut seen = HashSet::with_capacity(self.entries.len());
        let mut unique = Vec::with_capacity(self.entries.len());
        for entry in self.entries {
            let entry = entry.sanitized();
            if seen.insert(entry.id.clone()) {
                unique.push(entry);
            }
        }
        self.entries = unique;
        if self.selection_invalid {
            self.active_id = None;
        } else if let Some(active) = &self.active_id {
            if !seen.contains(active) {
                self.active_id = None;
            }
        }
        self.status_message = sanitize_single_line(&self.status_message, MAX_MESSAGE_CHARS);
        self.error_message = sanitize_single_line(&self.error_message, MAX_MESSAGE_CHARS);
        if !self.overlay_corner_radius.is_finite() || self.overlay_corner_radius < 0.0 {
            self.overlay_corner_radius = 0.0;
        }
        self
    }

    pub fn accepts_event_generation(&self, event_generation: SourceManagerGeneration) -> bool {
        event_generation == self.generation
    }

    pub fn active_entry(&self) -> Option<&SourceManagerEntry> {
        if self.selection_invalid {
            return None;
        }
        let id = self.active_id.as_ref()?;
        self.entries.iter().find(|entry| &entry.id == id)
    }

    pub fn summary_active_text(&self) -> String {
        let copy = self.locale.copy();
        let label = if self.selection_invalid {
            copy.summary_active_invalid
        } else if let Some(entry) = self.active_entry() {
            entry.display_name(self.locale)
        } else {
            copy.summary_active_none
        };
        format!("{}{}", copy.summary_active_prefix, label)
    }

    pub fn effective_footer_notice(&self) -> Option<(&str, bool)> {
        if !self.error_message.is_empty() {
            Some((&self.error_message, true))
        } else if self.selection_invalid {
            Some((self.locale.copy().selection_invalid_notice, true))
        } else if !self.status_message.is_empty() {
            Some((&self.status_message, false))
        } else {
            None
        }
    }
}

// ---------------------------------------------------------------------------
// Controlled events (URL redacted in Debug)
// ---------------------------------------------------------------------------

#[derive(Clone, PartialEq, Eq)]
pub enum SourceManagerEvent {
    CloseRequested {
        generation: SourceManagerGeneration,
    },
    SelectSource {
        id: SourceDigestId,
        generation: SourceManagerGeneration,
    },
    ToggleUpdatePrompt {
        id: SourceDigestId,
        enabled: bool,
        generation: SourceManagerGeneration,
    },
    RemoveSource {
        id: SourceDigestId,
        generation: SourceManagerGeneration,
    },
    RequestLocalImport {
        generation: SourceManagerGeneration,
    },
    RequestOnlineImport {
        url: String,
        generation: SourceManagerGeneration,
    },
    RequestReconnect {
        expected_active: Option<SourceDigestId>,
        generation: SourceManagerGeneration,
    },
    RequestReviewAuthorization {
        id: SourceDigestId,
        generation: SourceManagerGeneration,
    },
    RequestRevokeAuthorization {
        id: SourceDigestId,
        generation: SourceManagerGeneration,
    },
}

impl SourceManagerEvent {
    pub const fn generation(&self) -> SourceManagerGeneration {
        match self {
            Self::CloseRequested { generation }
            | Self::SelectSource { generation, .. }
            | Self::ToggleUpdatePrompt { generation, .. }
            | Self::RemoveSource { generation, .. }
            | Self::RequestLocalImport { generation }
            | Self::RequestOnlineImport { generation, .. }
            | Self::RequestReconnect { generation, .. }
            | Self::RequestReviewAuthorization { generation, .. }
            | Self::RequestRevokeAuthorization { generation, .. } => *generation,
        }
    }
}

impl fmt::Debug for SourceManagerEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CloseRequested { generation } => f
                .debug_struct("CloseRequested")
                .field("generation", generation)
                .finish(),
            Self::SelectSource { id, generation } => f
                .debug_struct("SelectSource")
                .field("id", id)
                .field("generation", generation)
                .finish(),
            Self::ToggleUpdatePrompt {
                id,
                enabled,
                generation,
            } => f
                .debug_struct("ToggleUpdatePrompt")
                .field("id", id)
                .field("enabled", enabled)
                .field("generation", generation)
                .finish(),
            Self::RemoveSource { id, generation } => f
                .debug_struct("RemoveSource")
                .field("id", id)
                .field("generation", generation)
                .finish(),
            Self::RequestLocalImport { generation } => f
                .debug_struct("RequestLocalImport")
                .field("generation", generation)
                .finish(),
            Self::RequestOnlineImport { generation, .. } => f
                .debug_struct("RequestOnlineImport")
                .field("url", &"[redacted-url]")
                .field("generation", generation)
                .finish(),
            Self::RequestReconnect {
                expected_active,
                generation,
            } => f
                .debug_struct("RequestReconnect")
                .field("expected_active", expected_active)
                .field("generation", generation)
                .finish(),
            Self::RequestReviewAuthorization { id, generation } => f
                .debug_struct("RequestReviewAuthorization")
                .field("id", id)
                .field("generation", generation)
                .finish(),
            Self::RequestRevokeAuthorization { id, generation } => f
                .debug_struct("RequestRevokeAuthorization")
                .field("id", id)
                .field("generation", generation)
                .finish(),
        }
    }
}

// ---------------------------------------------------------------------------
// Focus navigation
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceAuthAction {
    Review,
    Revoke,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceFocusTarget {
    ReconnectButton,
    CloseButton,
    RowSelect(usize),
    RowUpdatePrompt(usize),
    RowAuthButton(usize),
    RowRemove(usize),
    UrlInput,
    OnlineImportButton,
    LocalImportButton,
}

/// Steps cyclically through the focus ring (Tab forward / Shift+Tab backward).
pub fn step_focus(
    ring: &[SourceFocusTarget],
    current: Option<SourceFocusTarget>,
    forward: bool,
) -> Option<SourceFocusTarget> {
    if ring.is_empty() {
        return None;
    }
    let Some(curr) = current else {
        return if forward {
            ring.first().copied()
        } else {
            ring.last().copied()
        };
    };
    let Some(idx) = ring.iter().position(|t| *t == curr) else {
        return if forward {
            ring.first().copied()
        } else {
            ring.last().copied()
        };
    };
    let next = if forward {
        (idx + 1) % ring.len()
    } else if idx == 0 {
        ring.len() - 1
    } else {
        idx - 1
    };
    Some(ring[next])
}

/// Moves focus across row-selection targets with ArrowUp/ArrowDown.
pub fn step_row_focus(
    row_count: usize,
    current_row: Option<usize>,
    down: bool,
) -> Option<usize> {
    if row_count == 0 {
        return None;
    }
    match current_row {
        None => Some(if down { 0 } else { row_count - 1 }),
        Some(idx) if idx >= row_count => Some(row_count - 1),
        Some(idx) if down => Some((idx + 1).min(row_count - 1)),
        Some(idx) => Some(idx.saturating_sub(1)),
    }
}

// ---------------------------------------------------------------------------
// Sync outcome & core controlled model
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SourceManagerSyncOutcome {
    pub accepted: bool,
    pub ignored_stale: bool,
    pub state_changed: bool,
    pub opened_now: bool,
    pub closed_now: bool,
    pub entries_changed: bool,
    pub theme_changed: bool,
}

#[derive(Clone, Debug)]
pub struct SourceManagerModel {
    snapshot: SourceManagerSnapshot,
    url_draft: String,
    local_notice: Option<String>,
    pending_open_focus: bool,
    pending_return_focus: bool,
}

impl SourceManagerModel {
    pub fn new(snapshot: SourceManagerSnapshot) -> Self {
        let snapshot = snapshot.sanitized();
        let pending_open_focus = snapshot.open;
        Self {
            snapshot,
            url_draft: String::new(),
            local_notice: None,
            pending_open_focus,
            pending_return_focus: false,
        }
    }

    pub fn snapshot(&self) -> &SourceManagerSnapshot {
        &self.snapshot
    }

    pub fn is_open(&self) -> bool {
        self.snapshot.open
    }

    pub fn url_draft(&self) -> &str {
        &self.url_draft
    }

    pub fn local_notice(&self) -> Option<&str> {
        self.local_notice.as_deref()
    }

    pub fn effective_footer_notice(&self) -> Option<(&str, bool)> {
        if let Some((text, is_error)) = self.snapshot.effective_footer_notice() {
            Some((text, is_error))
        } else {
            self.local_notice.as_deref().map(|msg| (msg, false))
        }
    }

    pub fn take_pending_open_focus(&mut self) -> bool {
        std::mem::take(&mut self.pending_open_focus)
    }

    pub fn take_pending_return_focus(&mut self) -> bool {
        std::mem::take(&mut self.pending_return_focus)
    }

    /// Applies a new host snapshot. Strictly rejects stale generations
    /// (`next.generation < self.snapshot.generation`).
    pub fn sync_snapshot(&mut self, next: SourceManagerSnapshot) -> SourceManagerSyncOutcome {
        let next = next.sanitized();
        if next.generation < self.snapshot.generation {
            return SourceManagerSyncOutcome {
                accepted: false,
                ignored_stale: true,
                ..Default::default()
            };
        }
        if next == self.snapshot {
            return SourceManagerSyncOutcome {
                accepted: true,
                ..Default::default()
            };
        }

        let prev_open = self.snapshot.open;
        let entries_changed = self.snapshot.entries != next.entries;
        let theme_changed = self.snapshot.theme != next.theme;
        let opened_now = !prev_open && next.open;
        let closed_now = prev_open && !next.open;

        if opened_now {
            self.pending_open_focus = true;
            self.pending_return_focus = false;
            self.local_notice = None;
        }
        if closed_now {
            self.pending_open_focus = false;
            self.pending_return_focus = true;
            self.url_draft.clear();
            self.local_notice = None;
        }
        if !next.error_message.is_empty() || !next.status_message.is_empty() {
            self.local_notice = None;
        }
        if !next.capabilities.online_import {
            self.url_draft.clear();
        }

        self.snapshot = next;
        SourceManagerSyncOutcome {
            accepted: true,
            ignored_stale: false,
            state_changed: true,
            opened_now,
            closed_now,
            entries_changed,
            theme_changed,
        }
    }

    /// Updates the transient URL draft. Rejected/cleared when online import is unavailable.
    /// Never performs networking or URL persistence.
    pub fn set_url_draft(&mut self, raw: &str) -> String {
        if !self.snapshot.capabilities.online_import || self.snapshot.busy {
            self.url_draft.clear();
            return String::new();
        }
        self.url_draft = sanitize_single_line(raw, MAX_URL_DRAFT_CHARS);
        self.url_draft.clone()
    }

    pub fn is_entry_active(&self, id: &SourceDigestId) -> bool {
        !self.snapshot.selection_invalid && self.snapshot.active_id.as_ref() == Some(id)
    }

    pub fn is_row_selectable(&self, index: usize) -> bool {
        if !self.snapshot.open
            || self.snapshot.busy
            || self.snapshot.selection_invalid
            || !self.snapshot.capabilities.select_source
        {
            return false;
        }
        let Some(entry) = self.snapshot.entries.get(index) else {
            return false;
        };
        entry.selectable
            && entry.authorization.is_approved()
            && !self.is_entry_active(&entry.id)
    }

    pub fn is_row_update_prompt_enabled(&self, index: usize) -> bool {
        self.snapshot.open
            && !self.snapshot.busy
            && self.snapshot.capabilities.toggle_update_prompt
            && index < self.snapshot.entries.len()
    }

    pub fn is_row_remove_enabled(&self, index: usize) -> bool {
        self.snapshot.open
            && !self.snapshot.busy
            && self.snapshot.capabilities.remove_source
            && self
                .snapshot
                .entries
                .get(index)
                .is_some_and(|entry| entry.removable)
    }

    /// Optional host-owned authorization review/revoke button exposed on a row.
    pub fn row_auth_action(&self, index: usize) -> Option<SourceAuthAction> {
        let entry = self.snapshot.entries.get(index)?;
        if entry.authorization.has_revocable_grant() {
            self.snapshot
                .capabilities
                .revoke_authorization
                .then_some(SourceAuthAction::Revoke)
        } else {
            self.snapshot
                .capabilities
                .review_authorization
                .then_some(SourceAuthAction::Review)
        }
    }

    pub fn is_row_auth_button_enabled(&self, index: usize) -> bool {
        self.snapshot.open && !self.snapshot.busy && self.row_auth_action(index).is_some()
    }

    pub fn is_reconnect_visible(&self) -> bool {
        self.snapshot.capabilities.host_available
    }

    pub fn is_reconnect_enabled(&self) -> bool {
        self.snapshot.open
            && !self.snapshot.busy
            && !self.snapshot.selection_invalid
            && self.snapshot.capabilities.host_available
            && self.snapshot.capabilities.reconnect_host
            && self
                .snapshot
                .active_entry()
                .is_some_and(|entry| entry.authorization.is_approved())
    }

    pub fn is_url_input_enabled(&self) -> bool {
        self.snapshot.open && !self.snapshot.busy && self.snapshot.capabilities.online_import
    }

    pub fn is_online_import_enabled(&self) -> bool {
        self.is_url_input_enabled() && !self.url_draft.trim().is_empty()
    }

    pub fn is_local_import_enabled(&self) -> bool {
        self.snapshot.open && !self.snapshot.busy && self.snapshot.capabilities.local_import
    }

    /// Ordered keyboard focus ring matching the QML visual hierarchy.
    pub fn focus_ring(&self) -> Vec<SourceFocusTarget> {
        if !self.snapshot.open {
            return Vec::new();
        }
        let mut ring = Vec::new();
        if self.is_reconnect_visible() && self.is_reconnect_enabled() {
            ring.push(SourceFocusTarget::ReconnectButton);
        }
        ring.push(SourceFocusTarget::CloseButton);
        for index in 0..self.snapshot.entries.len() {
            if self.is_row_selectable(index) {
                ring.push(SourceFocusTarget::RowSelect(index));
            }
            if self.is_row_update_prompt_enabled(index) {
                ring.push(SourceFocusTarget::RowUpdatePrompt(index));
            }
            if self.is_row_auth_button_enabled(index) {
                ring.push(SourceFocusTarget::RowAuthButton(index));
            }
            if self.is_row_remove_enabled(index) {
                ring.push(SourceFocusTarget::RowRemove(index));
            }
        }
        if self.is_url_input_enabled() {
            ring.push(SourceFocusTarget::UrlInput);
        }
        if self.is_online_import_enabled() {
            ring.push(SourceFocusTarget::OnlineImportButton);
        }
        if self.is_local_import_enabled() {
            ring.push(SourceFocusTarget::LocalImportButton);
        }
        ring
    }

    // -----------------------------------------------------------------------
    // Controlled intent constructors (never mutate authoritative host state)
    // -----------------------------------------------------------------------

    /// Backdrop clicks never exit (`SettingsPage.qml:1389-1391`).
    pub const fn on_backdrop_click(&self) -> Option<SourceManagerEvent> {
        None
    }

    pub fn request_close(&self, generation: SourceManagerGeneration) -> Option<SourceManagerEvent> {
        if !self.snapshot.open || !self.snapshot.accepts_event_generation(generation) {
            return None;
        }
        Some(SourceManagerEvent::CloseRequested { generation })
    }

    pub fn request_select(
        &mut self,
        id: &SourceDigestId,
        generation: SourceManagerGeneration,
    ) -> Option<SourceManagerEvent> {
        if !self.snapshot.accepts_event_generation(generation) {
            return None;
        }
        let Some(index) = self.snapshot.entries.iter().position(|e| &e.id == id) else {
            return None;
        };
        if !self.is_row_selectable(index) {
            if !self.snapshot.busy && !self.is_entry_active(id) {
                self.local_notice = Some(self.snapshot.locale.copy().action_unavailable_notice.to_owned());
            }
            return None;
        }
        self.local_notice = None;
        Some(SourceManagerEvent::SelectSource {
            id: id.clone(),
            generation,
        })
    }

    pub fn request_toggle_update_prompt(
        &mut self,
        id: &SourceDigestId,
        generation: SourceManagerGeneration,
    ) -> Option<SourceManagerEvent> {
        if !self.snapshot.accepts_event_generation(generation) {
            return None;
        }
        let Some(index) = self.snapshot.entries.iter().position(|e| &e.id == id) else {
            return None;
        };
        if !self.is_row_update_prompt_enabled(index) {
            if !self.snapshot.busy {
                self.local_notice = Some(self.snapshot.locale.copy().action_unavailable_notice.to_owned());
            }
            return None;
        }
        let next_enabled = !self.snapshot.entries[index].update_prompt;
        self.local_notice = None;
        Some(SourceManagerEvent::ToggleUpdatePrompt {
            id: id.clone(),
            enabled: next_enabled,
            generation,
        })
    }

    pub fn request_remove(
        &mut self,
        id: &SourceDigestId,
        generation: SourceManagerGeneration,
    ) -> Option<SourceManagerEvent> {
        if !self.snapshot.accepts_event_generation(generation) {
            return None;
        }
        let Some(index) = self.snapshot.entries.iter().position(|e| &e.id == id) else {
            return None;
        };
        if !self.is_row_remove_enabled(index) {
            return None;
        }
        self.local_notice = None;
        Some(SourceManagerEvent::RemoveSource {
            id: id.clone(),
            generation,
        })
    }

    pub fn request_auth_action(
        &mut self,
        id: &SourceDigestId,
        generation: SourceManagerGeneration,
    ) -> Option<SourceManagerEvent> {
        if !self.snapshot.accepts_event_generation(generation) {
            return None;
        }
        let Some(index) = self.snapshot.entries.iter().position(|e| &e.id == id) else {
            return None;
        };
        if !self.is_row_auth_button_enabled(index) {
            return None;
        }
        self.local_notice = None;
        match self.row_auth_action(index)? {
            SourceAuthAction::Review => Some(SourceManagerEvent::RequestReviewAuthorization {
                id: id.clone(),
                generation,
            }),
            SourceAuthAction::Revoke => Some(SourceManagerEvent::RequestRevokeAuthorization {
                id: id.clone(),
                generation,
            }),
        }
    }

    pub fn request_reconnect(
        &mut self,
        generation: SourceManagerGeneration,
    ) -> Option<SourceManagerEvent> {
        if !self.snapshot.accepts_event_generation(generation) {
            return None;
        }
        if !self.is_reconnect_enabled() {
            if !self.snapshot.busy && self.snapshot.capabilities.host_available {
                self.local_notice =
                    Some(self.snapshot.locale.copy().reconnect_unavailable.to_owned());
            }
            return None;
        }
        self.local_notice = None;
        Some(SourceManagerEvent::RequestReconnect {
            expected_active: self.snapshot.active_id.clone(),
            generation,
        })
    }

    pub fn request_local_import(
        &mut self,
        generation: SourceManagerGeneration,
    ) -> Option<SourceManagerEvent> {
        if !self.snapshot.accepts_event_generation(generation) {
            return None;
        }
        if !self.is_local_import_enabled() {
            if !self.snapshot.busy {
                self.local_notice = Some(
                    self.snapshot
                        .locale
                        .copy()
                        .local_import_unavailable
                        .to_owned(),
                );
            }
            return None;
        }
        self.local_notice = None;
        Some(SourceManagerEvent::RequestLocalImport { generation })
    }

    /// Emits `RequestOnlineImport` and clears the transient draft immediately
    /// (matching `SettingsPage.qml:1646`). Never performs network I/O.
    pub fn request_online_import(
        &mut self,
        generation: SourceManagerGeneration,
    ) -> Option<SourceManagerEvent> {
        if !self.snapshot.accepts_event_generation(generation) {
            return None;
        }
        if !self.snapshot.capabilities.online_import {
            if !self.snapshot.busy {
                self.local_notice = Some(
                    self.snapshot
                        .locale
                        .copy()
                        .online_import_unavailable
                        .to_owned(),
                );
            }
            return None;
        }
        if !self.is_online_import_enabled() {
            return None;
        }
        let url = self.url_draft.trim().to_owned();
        self.url_draft.clear();
        self.local_notice = None;
        Some(SourceManagerEvent::RequestOnlineImport { url, generation })
    }
}

// ---------------------------------------------------------------------------
// Motion state bundle (zero GPUI deps, testable with synthetic timestamps)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceButtonFrame {
    pub bg_rgba: u32,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceRowFrame {
    pub bg_rgba: u32,
    pub checkbox_bg_rgba: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceManagerMotionFrame {
    pub dialog: DialogMotionFrame,
    pub reconnect: SourceButtonFrame,
    pub online_bg_rgba: u32,
    pub online_hovered: bool,
    pub local_bg_rgba: u32,
    pub local_hovered: bool,
    pub summary_bg_rgba: u32,
    pub close_hovered: bool,
    pub rows: Vec<SourceRowFrame>,
    pub animating: bool,
}

#[derive(Clone, Copy, Debug)]
struct PointerState {
    hovered: bool,
    pressed: bool,
}

impl PointerState {
    const fn idle() -> Self {
        Self {
            hovered: false,
            pressed: false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct RowTrack {
    bg: ColorTrack,
    checkbox_bg: ColorTrack,
}

#[derive(Clone, Debug)]
pub struct SourceManagerMotionState {
    dialog: DialogMotion,
    reconnect_pointer: PointerState,
    reconnect_bg: ColorTrack,
    reconnect_scale: ScalarTrack,
    online_hovered: bool,
    online_bg: ColorTrack,
    local_hovered: bool,
    local_bg: ColorTrack,
    summary_hovered: bool,
    summary_bg: ColorTrack,
    close_hovered: bool,
    hovered_rows: HashSet<SourceDigestId>,
    row_tracks: HashMap<SourceDigestId, RowTrack>,
}

impl SourceManagerMotionState {
    pub fn new(snapshot: &SourceManagerSnapshot) -> Self {
        let palette = SourceManagerPalette::for_theme(snapshot.theme.is_dark());
        let mut dialog = DialogMotion::new_closed();
        dialog.set_open(snapshot.open, 0.0, true, snapshot.motion_style);
        Self {
            dialog,
            reconnect_pointer: PointerState::idle(),
            reconnect_bg: ColorTrack::settled(palette.action_surface_rgba),
            reconnect_scale: ScalarTrack::settled(1.0),
            online_hovered: false,
            online_bg: ColorTrack::settled((palette.pill_btn_bg_rgb << 8) | 0xFF),
            local_hovered: false,
            local_bg: ColorTrack::settled((palette.pill_btn_bg_rgb << 8) | 0xFF),
            summary_hovered: false,
            summary_bg: ColorTrack::settled((palette.pill_btn_bg_rgb << 8) | 0xFF),
            close_hovered: false,
            hovered_rows: HashSet::new(),
            row_tracks: HashMap::new(),
        }
    }

    pub fn clear_pointers(&mut self) {
        self.reconnect_pointer = PointerState::idle();
        self.online_hovered = false;
        self.local_hovered = false;
        self.close_hovered = false;
        self.hovered_rows.clear();
    }

    pub fn set_reconnect_pointer(&mut self, hovered: bool, pressed: bool) {
        self.reconnect_pointer = PointerState { hovered, pressed };
    }

    pub fn release_reconnect_press(&mut self) {
        self.reconnect_pointer.pressed = false;
    }

    pub fn set_online_hovered(&mut self, hovered: bool) {
        self.online_hovered = hovered;
    }

    pub fn set_local_hovered(&mut self, hovered: bool) {
        self.local_hovered = hovered;
    }

    pub fn set_summary_hovered(&mut self, hovered: bool) {
        self.summary_hovered = hovered;
    }

    pub fn set_close_hovered(&mut self, hovered: bool) {
        self.close_hovered = hovered;
    }

    pub fn set_row_hovered(&mut self, id: &SourceDigestId, hovered: bool) {
        if hovered {
            self.hovered_rows.insert(id.clone());
        } else {
            self.hovered_rows.remove(id);
        }
    }

    pub fn is_dialog_visible(&self) -> bool {
        self.dialog.is_visible()
    }

    pub fn advance(
        &mut self,
        now_ms: f64,
        model: &SourceManagerModel,
        host_reduced_motion: bool,
    ) -> SourceManagerMotionFrame {
        let snapshot = model.snapshot();
        let palette = SourceManagerPalette::for_theme(snapshot.theme.is_dark());
        let reduced = snapshot.reduced_motion || host_reduced_motion;
        let style = snapshot.motion_style;

        self.dialog.set_open(snapshot.open, now_ms, reduced, style);
        let dialog = self.dialog.advance(now_ms);

        let btn_color_dur = effective_duration_ms(UI_BUTTON_COLOR_ANIM_MS, reduced, style);
        let btn_scale_dur = effective_duration_ms(UI_BUTTON_SCALE_ANIM_MS, reduced, style);
        let row_dur = effective_duration_ms(ROW_COLOR_ANIM_MS, reduced, style);
        let cb_dur = effective_duration_ms(CHECKBOX_COLOR_ANIM_MS, reduced, style);
        let sum_dur = effective_duration_ms(SUMMARY_BUTTON_COLOR_ANIM_MS, reduced, style);

        if !model.is_reconnect_enabled() {
            self.reconnect_pointer = PointerState::idle();
        }
        self.reconnect_bg.retarget(
            palette.action_button_bg_rgba(
                self.reconnect_pointer.hovered,
                self.reconnect_pointer.pressed,
            ),
            now_ms,
            btn_color_dur,
        );
        self.reconnect_scale.retarget(
            if self.reconnect_pointer.pressed {
                UI_BUTTON_PRESSED_SCALE
            } else {
                1.0
            },
            now_ms,
            btn_scale_dur,
        );
        let (rec_bg, rec_bg_anim) = self.reconnect_bg.advance(now_ms);
        let (rec_scale, rec_sc_anim) = self.reconnect_scale.advance(now_ms);

        let online_enabled = model.is_online_import_enabled();
        self.online_bg.retarget(
            palette.pill_bg_rgba(online_enabled, self.online_hovered),
            now_ms,
            sum_dur,
        );
        let (online_bg_rgba, on_anim) = self.online_bg.advance(now_ms);

        let local_enabled = model.is_local_import_enabled();
        self.local_bg.retarget(
            palette.pill_bg_rgba(local_enabled, self.local_hovered),
            now_ms,
            sum_dur,
        );
        let (local_bg_rgba, loc_anim) = self.local_bg.advance(now_ms);

        self.summary_bg.retarget(
            palette.pill_bg_rgba(true, self.summary_hovered),
            now_ms,
            sum_dur,
        );
        let (summary_bg_rgba, sum_anim) = self.summary_bg.advance(now_ms);

        // Prune removed entries so row tracks and hover flags stay bounded.
        let valid_ids: HashSet<&SourceDigestId> =
            snapshot.entries.iter().map(|e| &e.id).collect();
        self.row_tracks.retain(|id, _| valid_ids.contains(id));
        self.hovered_rows.retain(|id| valid_ids.contains(id));

        let mut rows = Vec::with_capacity(snapshot.entries.len());
        let mut any_row_anim = false;
        for entry in &snapshot.entries {
            let active = model.is_entry_active(&entry.id);
            let hovered = self.hovered_rows.contains(&entry.id);
            let target_cb = palette.checkbox_bg_rgba(entry.update_prompt);
            let entry_track = self.row_tracks.entry(entry.id.clone()).or_insert_with(|| {
                RowTrack {
                    bg: ColorTrack::settled(palette.row_bg_rgba(active, false)),
                    checkbox_bg: ColorTrack::settled(target_cb),
                }
            });
            let target_bg = palette.row_bg_rgba(active, hovered);
            entry_track.bg.retarget(target_bg, now_ms, row_dur);
            entry_track.checkbox_bg.retarget(target_cb, now_ms, cb_dur);
            let (bg_rgba, bg_anim) = entry_track.bg.advance(now_ms);
            let (checkbox_bg_rgba, cb_anim) = entry_track.checkbox_bg.advance(now_ms);
            any_row_anim |= bg_anim || cb_anim;
            rows.push(SourceRowFrame {
                bg_rgba,
                checkbox_bg_rgba,
            });
        }

        let animating = dialog.animating
            || rec_bg_anim
            || rec_sc_anim
            || on_anim
            || loc_anim
            || sum_anim
            || any_row_anim;

        SourceManagerMotionFrame {
            dialog,
            reconnect: SourceButtonFrame {
                bg_rgba: rec_bg,
                scale: rec_scale,
            },
            online_bg_rgba,
            online_hovered: self.online_hovered && online_enabled,
            local_bg_rgba,
            local_hovered: self.local_hovered && local_enabled,
            summary_bg_rgba,
            close_hovered: self.close_hovered && snapshot.open,
            rows,
            animating,
        }
    }
}

// ---------------------------------------------------------------------------
// Text sanitization (control/bidi stripping, length bounding, plain text)
// ---------------------------------------------------------------------------

pub fn sanitize_single_line(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .filter(|c| !is_unsafe_control_or_bidi(*c))
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_owned()
}

const fn is_unsafe_control_or_bidi(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}
