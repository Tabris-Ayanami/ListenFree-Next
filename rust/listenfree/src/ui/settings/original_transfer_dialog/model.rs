//! Controlled state model, validation, plain-text preview sanitization, and
//! focus navigation for ListenFree's original `SettingsTransferDialog.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/components/SettingsTransferDialog.qml` (lines 1-80)
//! - `music_player_desktop/components/AlertDialog.qml` (lines 1-172)
//! - `music_player_desktop/components/SettingsCheckBox.qml` (lines 1-45)
//! - `music_player_desktop/components/AppTheme.qml` (lines 79-86)
//! - `music_player_desktop/pages/SettingsPage.qml` (lines 341-343, 396,
//!   1157-1169)
//! - `src/qmlbridge/settings_transfer.h` & `src/qmlbridge/settings_transfer.cpp`
//! - `music_player_desktop/translations/en_US.json`
//!
//! Security & boundary contract:
//! - Pure controlled UI model: zero filesystem I/O, zero JSON parsing, zero
//!   settings mutation, zero networking, and zero hardcoded category tables.
//! - Category IDs, display labels, and their order come exclusively from the
//!   host snapshot. Unknown, empty, duplicate, or removed IDs are never
//!   selected or submitted.
//! - `preview` is treated strictly as host-sanitized plain text
//!   (`Text.PlainText`); this module strips stray NUL/unsafe control characters
//!   while preserving literal markup characters (e.g. `<b>`, `<script>`),
//!   newlines, and tabs.
//! - Zero GPUI or external crate dependencies so this module compiles and runs
//!   standalone under `rustc --edition=2024 --test -D warnings`.

use std::collections::HashSet;

// ---------------------------------------------------------------------------
// Exact localized copy (`SettingsTransferDialog.qml`, `AlertDialog.qml`, `en_US.json`)
// ---------------------------------------------------------------------------

pub const TEXT_TITLE_EXPORT_ZH: &str = "导出设置";
pub const TEXT_TITLE_EXPORT_EN: &str = "Export settings";
pub const TEXT_TITLE_IMPORT_ZH: &str = "导入设置";
pub const TEXT_TITLE_IMPORT_EN: &str = "Import settings";
pub const TEXT_TITLE_RESET_ZH: &str = "恢复默认设置";
pub const TEXT_TITLE_RESET_EN: &str = "Reset settings";

pub const TEXT_DEFAULT_MESSAGE_ZH: &str =
    "选择设置分类。账号凭据、音乐文件、歌单和播放队列不在此操作范围内。";
pub const TEXT_DEFAULT_MESSAGE_EN: &str = "Choose preference categories. Credentials, music files, playlists and the play queue are excluded.";

pub const TEXT_EMPTY_SELECTION_ERROR_ZH: &str = "请至少选择一个分类。";
pub const TEXT_EMPTY_SELECTION_ERROR_EN: &str = "Select at least one category.";

pub const TEXT_PRIMARY_EXPORT_ZH: &str = "选择保存位置";
pub const TEXT_PRIMARY_EXPORT_EN: &str = "Choose save location";
pub const TEXT_PRIMARY_APPLY_ZH: &str = "确认应用";
pub const TEXT_PRIMARY_APPLY_EN: &str = "Apply changes";

pub const TEXT_SECONDARY_CANCEL_ZH: &str = "取消";
pub const TEXT_SECONDARY_CANCEL_EN: &str = "Cancel";

/// Operation modes defined by `SettingsTransferDialog.qml:8, 19-21, 62-63`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransferOperation {
    #[default]
    Export,
    Import,
    Reset,
}

impl TransferOperation {
    pub const ALL: [Self; 3] = [Self::Export, Self::Import, Self::Reset];

    pub const fn as_qml_str(self) -> &'static str {
        match self {
            Self::Export => "export",
            Self::Import => "import",
            Self::Reset => "reset",
        }
    }

    pub const fn title(self, locale: TransferLocale) -> &'static str {
        match (self, locale) {
            (Self::Export, TransferLocale::ZhCn) => TEXT_TITLE_EXPORT_ZH,
            (Self::Export, TransferLocale::EnUs) => TEXT_TITLE_EXPORT_EN,
            (Self::Import, TransferLocale::ZhCn) => TEXT_TITLE_IMPORT_ZH,
            (Self::Import, TransferLocale::EnUs) => TEXT_TITLE_IMPORT_EN,
            (Self::Reset, TransferLocale::ZhCn) => TEXT_TITLE_RESET_ZH,
            (Self::Reset, TransferLocale::EnUs) => TEXT_TITLE_RESET_EN,
        }
    }

    pub const fn primary_label(self, locale: TransferLocale) -> &'static str {
        match (self, locale) {
            (Self::Export, TransferLocale::ZhCn) => TEXT_PRIMARY_EXPORT_ZH,
            (Self::Export, TransferLocale::EnUs) => TEXT_PRIMARY_EXPORT_EN,
            (Self::Import | Self::Reset, TransferLocale::ZhCn) => TEXT_PRIMARY_APPLY_ZH,
            (Self::Import | Self::Reset, TransferLocale::EnUs) => TEXT_PRIMARY_APPLY_EN,
        }
    }

    /// `SettingsTransferDialog.qml:47`: preview area is shown only for Import.
    pub const fn shows_preview(self) -> bool {
        matches!(self, Self::Import)
    }
}

/// Active dialog locale (`zh-CN` / `en-US`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransferLocale {
    #[default]
    ZhCn,
    EnUs,
}

impl TransferLocale {
    pub const fn from_is_chinese(is_chinese: bool) -> Self {
        if is_chinese { Self::ZhCn } else { Self::EnUs }
    }

    pub const fn is_chinese(self) -> bool {
        matches!(self, Self::ZhCn)
    }

    pub const fn default_message(self) -> &'static str {
        match self {
            Self::ZhCn => TEXT_DEFAULT_MESSAGE_ZH,
            Self::EnUs => TEXT_DEFAULT_MESSAGE_EN,
        }
    }

    pub const fn empty_selection_error(self) -> &'static str {
        match self {
            Self::ZhCn => TEXT_EMPTY_SELECTION_ERROR_ZH,
            Self::EnUs => TEXT_EMPTY_SELECTION_ERROR_EN,
        }
    }

    pub const fn secondary_label(self) -> &'static str {
        match self {
            Self::ZhCn => TEXT_SECONDARY_CANCEL_ZH,
            Self::EnUs => TEXT_SECONDARY_CANCEL_EN,
        }
    }
}

/// Light/dark theme mode (`AppTheme.qml:55`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransferTheme {
    #[default]
    Light,
    Dark,
}

impl TransferTheme {
    pub const fn from_dark_mode(dark_mode: bool) -> Self {
        if dark_mode { Self::Dark } else { Self::Light }
    }

    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

/// Global motion style (`AppTheme.qml:80-82`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransferMotionStyle {
    #[default]
    Elegant,
    Bright,
}

impl TransferMotionStyle {
    pub const fn scale(self) -> f32 {
        match self {
            Self::Elegant => 1.0,
            Self::Bright => 0.72,
        }
    }
}

/// Host-supplied category descriptor (`SettingsTransfer::categories()`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferCategory {
    pub id: String,
    pub name: String,
}

impl TransferCategory {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
        }
    }
}

/// Controlled snapshot injected by the host.
#[derive(Clone, Debug, PartialEq)]
pub struct TransferSnapshot {
    pub open: bool,
    pub operation: TransferOperation,
    /// Ordered category descriptors from host; duplicates and empty IDs are dropped.
    pub categories: Vec<TransferCategory>,
    /// Selected category IDs from host; filtered to valid `categories`, deduplicated,
    /// and ordered to match host category order. Never auto-expanded.
    pub selected_ids: Vec<String>,
    /// Host-sanitized plain-text preview (displayed only in `Import` mode).
    pub preview: String,
    /// Host-supplied error message shown in the dialog subtitle when non-empty.
    pub error: String,
    /// True while the host is performing an export/import/reset operation.
    pub busy: bool,
    /// False when the host transfer service is unavailable (`service == null`).
    pub host_available: bool,
    pub locale: TransferLocale,
    pub theme: TransferTheme,
    pub reduced_motion: bool,
    pub motion_style: TransferMotionStyle,
    /// Window corner radius applied to the modal overlay scrim to stay concentric
    /// with the host window frame (`0.0` when maximized or server-decorated).
    pub overlay_corner_radius: f32,
}

impl Default for TransferSnapshot {
    fn default() -> Self {
        Self {
            open: false,
            operation: TransferOperation::Export,
            categories: Vec::new(),
            selected_ids: Vec::new(),
            preview: String::new(),
            error: String::new(),
            busy: false,
            host_available: false,
            locale: TransferLocale::ZhCn,
            theme: TransferTheme::Light,
            reduced_motion: false,
            motion_style: TransferMotionStyle::Elegant,
            overlay_corner_radius: 0.0,
        }
    }
}

impl TransferSnapshot {
    /// Builds an initial snapshot matching `SettingsTransferDialog.qml:11-18`
    /// (`begin(mode)`): selects every valid unique host category in host order
    /// and clears `error`. If `host_available` is `false`, `open` stays `false`
    /// (matching `if (!service) return`).
    pub fn for_begin(
        operation: TransferOperation,
        categories: Vec<TransferCategory>,
        preview: impl Into<String>,
        host_available: bool,
        locale: TransferLocale,
        theme: TransferTheme,
        reduced_motion: bool,
        motion_style: TransferMotionStyle,
    ) -> Self {
        let sanitized_categories = sanitize_categories(&categories);
        let selected_ids = if host_available {
            sanitized_categories.iter().map(|c| c.id.clone()).collect()
        } else {
            Vec::new()
        };
        Self {
            open: host_available,
            operation,
            categories: sanitized_categories,
            selected_ids,
            preview: preview.into(),
            error: String::new(),
            busy: false,
            host_available,
            locale,
            theme,
            reduced_motion,
            motion_style,
            overlay_corner_radius: 0.0,
        }
    }
}

/// Intents emitted to the host. The component never performs I/O or closes itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransferIntent {
    ToggleCategory(String),
    RequestExport(Vec<String>),
    RequestApplyImport(Vec<String>),
    RequestReset(Vec<String>),
    Cancel,
}

/// Side-effect hints returned by [`TransferDialogState::sync_snapshot`] so the
/// GPUI view only touches focus/scroll/hover state on meaningful transitions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TransferSyncEffects {
    pub state_changed: bool,
    pub opened_now: bool,
    pub closed_now: bool,
    pub categories_changed: bool,
    pub preview_reset: bool,
}

/// Strips ASCII NUL and unsafe C0/C1 control characters from host plain text,
/// normalizing CRLF/CR to LF while preserving printable text (including literal
/// markup such as `<b>` or `<script>`), `\n`, and `\t`.
pub fn sanitize_plain_text_preview(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    let _ = chars.next();
                }
                out.push('\n');
            }
            '\n' | '\t' => out.push(ch),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Strips control characters from single-line labels (category names, errors
/// displayed inline) and collapses CRLF/CR/LF/TAB to single spaces so layout stays intact.
pub fn sanitize_single_line_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    let _ = chars.next();
                }
                out.push(' ');
            }
            '\n' | '\t' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Drops empty/whitespace-only category IDs and deduplicates by first occurrence,
/// preserving exact host ordering.
pub fn sanitize_categories(raw: &[TransferCategory]) -> Vec<TransferCategory> {
    let mut seen = HashSet::with_capacity(raw.len());
    let mut out = Vec::with_capacity(raw.len());
    for cat in raw {
        if cat.id.trim().is_empty() {
            continue;
        }
        if seen.insert(cat.id.as_str()) {
            out.push(TransferCategory {
                id: cat.id.clone(),
                name: sanitize_single_line_text(&cat.name),
            });
        }
    }
    out
}

/// Filters `raw_selected` strictly to IDs present in `categories`, deduplicates,
/// and orders the result to match `categories`. Never adds IDs absent from
/// `raw_selected`.
pub fn sanitize_selected_ids(
    categories: &[TransferCategory],
    raw_selected: &[String],
) -> Vec<String> {
    if categories.is_empty() || raw_selected.is_empty() {
        return Vec::new();
    }
    let requested: HashSet<&str> = raw_selected.iter().map(String::as_str).collect();
    categories
        .iter()
        .filter(|cat| requested.contains(cat.id.as_str()))
        .map(|cat| cat.id.clone())
        .collect()
}

/// Pure controlled state machine for `SettingsTransferDialog.qml`.
#[derive(Clone, Debug)]
pub struct TransferDialogState {
    snapshot: TransferSnapshot,
    sanitized_preview: String,
    sanitized_error: String,
    empty_selection_error: bool,
    submit_in_flight: bool,
}

impl TransferDialogState {
    pub fn new(raw_snapshot: TransferSnapshot) -> Self {
        let mut snapshot = raw_snapshot;
        snapshot.categories = sanitize_categories(&snapshot.categories);
        snapshot.selected_ids = sanitize_selected_ids(&snapshot.categories, &snapshot.selected_ids);
        let sanitized_preview = sanitize_plain_text_preview(&snapshot.preview);
        let sanitized_error = sanitize_plain_text_preview(&snapshot.error);
        if !snapshot.overlay_corner_radius.is_finite() || snapshot.overlay_corner_radius < 0.0 {
            snapshot.overlay_corner_radius = 0.0;
        }
        Self {
            snapshot,
            sanitized_preview,
            sanitized_error,
            empty_selection_error: false,
            submit_in_flight: false,
        }
    }

    pub fn snapshot(&self) -> &TransferSnapshot {
        &self.snapshot
    }

    pub fn is_open(&self) -> bool {
        self.snapshot.open
    }

    pub fn operation(&self) -> TransferOperation {
        self.snapshot.operation
    }

    pub fn categories(&self) -> &[TransferCategory] {
        &self.snapshot.categories
    }

    pub fn selected_ids(&self) -> &[String] {
        &self.snapshot.selected_ids
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.snapshot.selected_ids.iter().any(|item| item == id)
    }

    pub fn preview_text(&self) -> &str {
        if self.snapshot.operation.shows_preview() {
            &self.sanitized_preview
        } else {
            ""
        }
    }

    pub fn title(&self) -> &'static str {
        self.snapshot.operation.title(self.snapshot.locale)
    }

    pub fn primary_label(&self) -> &'static str {
        self.snapshot.operation.primary_label(self.snapshot.locale)
    }

    pub fn secondary_label(&self) -> &'static str {
        self.snapshot.locale.secondary_label()
    }

    pub fn has_empty_selection_error(&self) -> bool {
        self.empty_selection_error
    }

    pub fn is_submit_in_flight(&self) -> bool {
        self.submit_in_flight
    }

    /// True when the subtitle currently displays an error (local or host).
    pub fn is_showing_error(&self) -> bool {
        self.empty_selection_error || !self.sanitized_error.is_empty()
    }

    /// Subtitle matching `SettingsTransferDialog.qml:20, 61`.
    pub fn active_message(&self) -> &str {
        if self.empty_selection_error {
            self.snapshot.locale.empty_selection_error()
        } else if !self.sanitized_error.is_empty() {
            &self.sanitized_error
        } else {
            self.snapshot.locale.default_message()
        }
    }

    /// Checkboxes are interactive only when open, idle, host is available, and
    /// no submission is currently awaiting host acknowledgment.
    pub fn checkboxes_enabled(&self) -> bool {
        self.snapshot.open
            && !self.snapshot.busy
            && self.snapshot.host_available
            && !self.submit_in_flight
    }

    /// Primary button stays clickable even when selection is empty so clicking
    /// it displays the original empty-selection error (`SettingsTransferDialog.qml:61`).
    pub fn confirm_enabled(&self) -> bool {
        self.snapshot.open
            && !self.snapshot.busy
            && self.snapshot.host_available
            && !self.submit_in_flight
    }

    /// Cancel stays available whenever the dialog is open and not busy, even if
    /// `host_available` becomes false or a submission stalls before `busy` flips,
    /// ensuring the user can never be trapped inside the modal.
    pub fn cancel_enabled(&self) -> bool {
        self.snapshot.open && !self.snapshot.busy
    }

    /// Applies a new host snapshot. Keeps `submit_in_flight` armed across
    /// identical snapshots (e.g. a host calling `sync_snapshot` inside `render()`),
    /// and clears it on any substantive host response or `busy: true -> false`.
    pub fn sync_snapshot(&mut self, mut next: TransferSnapshot) -> TransferSyncEffects {
        next.categories = sanitize_categories(&next.categories);
        next.selected_ids = sanitize_selected_ids(&next.categories, &next.selected_ids);
        if !next.overlay_corner_radius.is_finite() || next.overlay_corner_radius < 0.0 {
            next.overlay_corner_radius = 0.0;
        }
        let next_preview = sanitize_plain_text_preview(&next.preview);
        let next_error = sanitize_plain_text_preview(&next.error);

        let opened_now = !self.snapshot.open && next.open;
        let closed_now = self.snapshot.open && !next.open;
        let categories_changed = self.snapshot.categories != next.categories;
        let op_changed = self.snapshot.operation != next.operation;
        let preview_changed = self.sanitized_preview != next_preview;
        let error_changed = self.sanitized_error != next_error;
        let selected_changed = self.snapshot.selected_ids != next.selected_ids;
        let availability_changed = self.snapshot.host_available != next.host_available;
        let busy_finished = self.snapshot.busy && !next.busy;

        let prev_empty_err = self.empty_selection_error;
        let prev_in_flight = self.submit_in_flight;

        if self.submit_in_flight
            && (!next.open
                || busy_finished
                || op_changed
                || error_changed
                || categories_changed
                || selected_changed
                || preview_changed
                || availability_changed)
        {
            self.submit_in_flight = false;
        }

        if self.empty_selection_error
            && (!next.open
                || opened_now
                || op_changed
                || !next.selected_ids.is_empty()
                || error_changed)
        {
            self.empty_selection_error = false;
        }

        let preview_reset = opened_now || op_changed || preview_changed;
        let state_changed = self.snapshot != next
            || self.sanitized_preview != next_preview
            || self.sanitized_error != next_error
            || prev_empty_err != self.empty_selection_error
            || prev_in_flight != self.submit_in_flight;

        self.snapshot = next;
        self.sanitized_preview = next_preview;
        self.sanitized_error = next_error;

        TransferSyncEffects {
            state_changed,
            opened_now,
            closed_now,
            categories_changed,
            preview_reset,
        }
    }

    /// Manually releases the duplicate-confirm guard (e.g. if a host canceled a
    /// save dialog without toggling `busy` or modifying snapshot fields).
    pub fn clear_submit_guard(&mut self) -> bool {
        let was_armed = self.submit_in_flight;
        self.submit_in_flight = false;
        was_armed
    }

    /// Emits `ToggleCategory(id)` only for a valid category ID while enabled.
    /// Does not mutate `selected_ids` locally.
    pub fn request_toggle_category(&self, id: &str) -> Option<TransferIntent> {
        if !self.checkboxes_enabled() {
            return None;
        }
        if self.snapshot.categories.iter().any(|cat| cat.id == id) {
            Some(TransferIntent::ToggleCategory(id.to_owned()))
        } else {
            None
        }
    }

    /// Validates selection and emits the operation-specific request intent.
    /// Returns `(intent, state_changed)` where `state_changed` indicates the
    /// UI should call `cx.notify()`.
    pub fn request_confirm(&mut self) -> (Option<TransferIntent>, bool) {
        if !self.confirm_enabled() {
            return (None, false);
        }
        if self.snapshot.selected_ids.is_empty() {
            let changed = !self.empty_selection_error;
            self.empty_selection_error = true;
            return (None, changed);
        }
        let ids = self.snapshot.selected_ids.clone();
        self.empty_selection_error = false;
        self.submit_in_flight = true;
        let intent = match self.snapshot.operation {
            TransferOperation::Export => TransferIntent::RequestExport(ids),
            TransferOperation::Import => TransferIntent::RequestApplyImport(ids),
            TransferOperation::Reset => TransferIntent::RequestReset(ids),
        };
        (Some(intent), true)
    }

    /// Emits `Cancel` when cancelable (`open && !busy`). Never closes locally.
    pub fn request_cancel(&self) -> Option<TransferIntent> {
        if self.cancel_enabled() {
            Some(TransferIntent::Cancel)
        } else {
            None
        }
    }
}

/// Computes the next focus index inside a modal focus trap.
/// Returns `None` when no focusable controls exist.
pub fn next_focus_index(current: Option<usize>, count: usize, backwards: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match (current, backwards) {
        (None, false) => 0,
        (None, true) => count - 1,
        (Some(idx), false) => (idx + 1) % count,
        (Some(idx), true) => {
            if idx == 0 || idx >= count {
                count - 1
            } else {
                idx - 1
            }
        }
    })
}
