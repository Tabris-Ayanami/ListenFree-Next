//! Device-independent data model, identity-guarded session state, QML property
//! formatting formulas, and UTF-16-safe text buffer for the ListenFree local
//! track metadata editor.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/MusicEditorDialog.qml`
//! - `music_player_desktop/AppShell.qml` (lines 656-659, 1600-1617)
//!
//! Zero GPUI or external crate dependencies so this module compiles and runs
//! standalone under `rustc --edition 2024 --test`.

use std::ops::Range;

/// Exact tab order from `MusicEditorDialog.qml:259`:
/// `["基本信息", "歌词", "文件信息"]`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EditorTab {
    #[default]
    Basic = 0,
    Lyrics = 1,
    Properties = 2,
}

impl EditorTab {
    pub const ALL: [EditorTab; 3] = [EditorTab::Basic, EditorTab::Lyrics, EditorTab::Properties];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(EditorTab::Basic),
            1 => Some(EditorTab::Lyrics),
            2 => Some(EditorTab::Properties),
            _ => None,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            EditorTab::Basic => EditorTab::Lyrics,
            EditorTab::Lyrics => EditorTab::Properties,
            EditorTab::Properties => EditorTab::Basic,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            EditorTab::Basic => EditorTab::Properties,
            EditorTab::Lyrics => EditorTab::Basic,
            EditorTab::Properties => EditorTab::Lyrics,
        }
    }
}

/// All 11 editable text fields in exact QML order (`MusicEditorDialog.qml:337-394`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EditorField {
    Title,
    Artist,
    Album,
    Genre,
    Year,
    Track,
    Disc,
    AlbumArtist,
    Composer,
    Comment,
    Lyrics,
}

impl EditorField {
    /// The 10 single-line metadata fields on Tab 0, in row-major QML order.
    pub const BASIC_FIELDS: [EditorField; 10] = [
        EditorField::Title,
        EditorField::Artist,
        EditorField::Album,
        EditorField::Genre,
        EditorField::Year,
        EditorField::Track,
        EditorField::Disc,
        EditorField::AlbumArtist,
        EditorField::Composer,
        EditorField::Comment,
    ];
}

/// Local-only artwork reference passed into or staged by the editor.
///
/// The editor does not perform HTTP fetches; remote URLs are explicitly rejected
/// by [`EditorArtworkRef::is_local_only`] so callers cannot accidentally route
/// network requests through this component.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorArtworkRef {
    /// Local audio file path whose embedded artwork is read via `ManagedImageKey::track_file`.
    EmbeddedTrack(String),
    /// Local image file path (for example, a staged replacement cover).
    ImagePath(String),
    /// Internal Meliora asset URI (`!db://...` or `!bundled:...`).
    InternalUri(String),
}

/// Strips a Windows verbatim extended-length prefix (`\\?\`) ONLY when it
/// immediately precedes a local drive root (`X:\...` or `X:/...`).
/// UNC paths (`\\?\UNC\...`), Win32 device namespaces (`\\.\...`), and non-drive
/// verbatim paths are returned unchanged.
pub fn strip_windows_verbatim_drive(path: &str) -> &str {
    if let Some(rest) = path.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\')
        {
            return rest;
        }
    }
    path
}

impl EditorArtworkRef {
    pub fn is_local_only(&self) -> bool {
        let value = match self {
            EditorArtworkRef::EmbeddedTrack(p)
            | EditorArtworkRef::ImagePath(p)
            | EditorArtworkRef::InternalUri(p) => p.trim(),
        };
        if value.is_empty() {
            return false;
        }
        let lower = value.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            return false;
        }
        match self {
            EditorArtworkRef::InternalUri(_) => {
                value.starts_with("!db://") || value.starts_with("!bundled:")
            }
            EditorArtworkRef::EmbeddedTrack(_) | EditorArtworkRef::ImagePath(_) => {
                // Reject URI schemes, relative paths, UNC/mapped device names and
                // Win32 device namespaces, while permitting canonical Windows
                // verbatim local-drive paths (`\\?\X:\...`) stored by the scanner.
                // Filesystem canonicalization and actual local-file authorization
                // remain the host's responsibility.
                if value.contains('\0') {
                    return false;
                }
                let candidate = strip_windows_verbatim_drive(value);
                let bytes = candidate.as_bytes();
                let posix = candidate.starts_with('/') && !candidate.starts_with("//");
                let drive = bytes.len() >= 3
                    && bytes[0].is_ascii_alphabetic()
                    && bytes[1] == b':'
                    && matches!(bytes[2], b'/' | b'\\');
                posix || drive
            }
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            EditorArtworkRef::EmbeddedTrack(s)
            | EditorArtworkRef::ImagePath(s)
            | EditorArtworkRef::InternalUri(s) => s.as_str(),
        }
    }
}

/// Stable identity of a local track. Two tracks with identical title/artist/album
/// remain distinct whenever `id` or `path` differs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TrackIdentity {
    pub id: i64,
    pub path: String,
}

impl TrackIdentity {
    pub fn matches(&self, id: i64, path: &str) -> bool {
        self.id == id && self.path == path
    }
}

/// Raw editable tag text. Values are preserved verbatim (no trimming or numeric
/// coercion) so dirty detection and save payloads remain lossless.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrackEditorFields {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub year: String,
    pub track: String,
    pub disc: String,
    pub album_artist: String,
    pub composer: String,
    pub comment: String,
    pub lyrics: String,
}

impl TrackEditorFields {
    pub fn get(&self, field: EditorField) -> &str {
        match field {
            EditorField::Title => &self.title,
            EditorField::Artist => &self.artist,
            EditorField::Album => &self.album,
            EditorField::Genre => &self.genre,
            EditorField::Year => &self.year,
            EditorField::Track => &self.track,
            EditorField::Disc => &self.disc,
            EditorField::AlbumArtist => &self.album_artist,
            EditorField::Composer => &self.composer,
            EditorField::Comment => &self.comment,
            EditorField::Lyrics => &self.lyrics,
        }
    }

    pub fn get_mut(&mut self, field: EditorField) -> &mut String {
        match field {
            EditorField::Title => &mut self.title,
            EditorField::Artist => &mut self.artist,
            EditorField::Album => &mut self.album,
            EditorField::Genre => &mut self.genre,
            EditorField::Year => &mut self.year,
            EditorField::Track => &mut self.track,
            EditorField::Disc => &mut self.disc,
            EditorField::AlbumArtist => &mut self.album_artist,
            EditorField::Composer => &mut self.composer,
            EditorField::Comment => &mut self.comment,
            EditorField::Lyrics => &mut self.lyrics,
        }
    }

    pub fn set(&mut self, field: EditorField, value: String) {
        *self.get_mut(field) = value;
    }
}

/// Read-only real file properties displayed on Tab 2 (`MusicEditorDialog.qml:38-59, 406-428`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrackFileProperties {
    pub format: Option<String>,
    pub codec: Option<String>,
    /// Raw bitrate matching QML `track.bitRate || track.bitrate`:
    /// values `> 10_000` are treated as bps and divided by 1000.
    pub bitrate: Option<u64>,
    /// Sample rate in Hz.
    pub sample_rate: Option<u32>,
    /// Bit depth in bits (e.g. 16, 24).
    pub bit_depth: Option<u16>,
    /// Audio channel count (e.g. 1, 2).
    pub channels: Option<u16>,
    /// File size in bytes.
    pub file_size: Option<u64>,
    /// Preformatted duration string matching QML `track.duration`.
    pub duration: Option<String>,
    /// Preformatted last-modified string matching QML `track.modified`.
    pub modified: Option<String>,
}

/// Preformatted display strings for Tab 2 in exact QML order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormattedFileProperties {
    pub format: String,
    pub bitrate: String,
    pub sample_rate: String,
    pub bit_depth: String,
    pub channels: String,
    pub file_size: String,
    pub duration: String,
    pub modified: String,
}

impl FormattedFileProperties {
    pub fn from_properties(
        props: &TrackFileProperties,
        unknown_label: &str,
        channel_suffix: &str,
    ) -> Self {
        Self {
            format: format_file_type(
                props.format.as_deref(),
                props.codec.as_deref(),
                unknown_label,
            ),
            bitrate: format_bitrate(props.bitrate, unknown_label),
            sample_rate: format_sample_rate(props.sample_rate, unknown_label),
            bit_depth: format_bit_depth(props.bit_depth, unknown_label),
            channels: format_channels(props.channels, channel_suffix, unknown_label),
            file_size: format_file_size(props.file_size, unknown_label),
            duration: format_optional_text(props.duration.as_deref(), unknown_label),
            modified: format_optional_text(props.modified.as_deref(), unknown_label),
        }
    }
}

/// Default Chinese unit strings matching `MusicEditorDialog.qml`.
pub const DEFAULT_UNKNOWN_TEXT: &str = "未知";
pub const DEFAULT_CHANNEL_SUFFIX: &str = " 声道";

/// QML: `String(track.format || track.codec || qsTr("未知")).toUpperCase()`
pub fn format_file_type(format: Option<&str>, codec: Option<&str>, unknown: &str) -> String {
    let picked = format
        .filter(|s| !s.trim().is_empty())
        .or_else(|| codec.filter(|s| !s.trim().is_empty()));
    match picked {
        Some(value) => value.to_uppercase(),
        None => unknown.to_owned(),
    }
}

/// QML `bitrateText()`:
/// `value > 10000 ? Math.round(value / 1000) : Math.round(value)` + `" kbps"`.
pub fn format_bitrate(value: Option<u64>, unknown: &str) -> String {
    match value {
        None | Some(0) => unknown.to_owned(),
        Some(v) if v > 10_000 => {
            let kbps = (v as f64 / 1000.0).round() as u64;
            format!("{kbps} kbps")
        }
        Some(v) => format!("{v} kbps"),
    }
}

/// QML `sampleRateText()`:
/// `value >= 1000 ? (value / 1000).toFixed(value % 1000 === 0 ? 0 : 1) + " kHz" : value + " Hz"`.
pub fn format_sample_rate(value: Option<u32>, unknown: &str) -> String {
    match value {
        None | Some(0) => unknown.to_owned(),
        Some(v) if v >= 1000 && v.is_multiple_of(1000) => format!("{} kHz", v / 1000),
        Some(v) if v >= 1000 => format!("{:.1} kHz", v as f64 / 1000.0),
        Some(v) => format!("{v} Hz"),
    }
}

/// QML: `track.bitDepth ? track.bitDepth + " bit" : qsTr("未知")`
pub fn format_bit_depth(value: Option<u16>, unknown: &str) -> String {
    match value {
        None | Some(0) => unknown.to_owned(),
        Some(v) => format!("{v} bit"),
    }
}

/// QML: `track.channels ? track.channels + qsTr(" 声道") : qsTr("未知")`
pub fn format_channels(value: Option<u16>, channel_suffix: &str, unknown: &str) -> String {
    match value {
        None | Some(0) => unknown.to_owned(),
        Some(v) => format!("{v}{channel_suffix}"),
    }
}

/// QML `fileSizeText()`:
/// `value >= 1024 * 1024 ? (value / (1024 * 1024)).toFixed(1) + " MB" : (value / 1024).toFixed(1) + " KB"`.
pub fn format_file_size(value: Option<u64>, unknown: &str) -> String {
    const MIB: u64 = 1024 * 1024;
    match value {
        None | Some(0) => unknown.to_owned(),
        Some(v) if v >= MIB => format!("{:.1} MB", v as f64 / MIB as f64),
        Some(v) => format!("{:.1} KB", v as f64 / 1024.0),
    }
}

/// QML: `String(value || qsTr("未知"))`
pub fn format_optional_text(value: Option<&str>, unknown: &str) -> String {
    match value {
        Some(s) if !s.trim().is_empty() => s.to_owned(),
        _ => unknown.to_owned(),
    }
}

/// Convenience helper for callers that hold duration in milliseconds.
pub fn format_duration_ms(duration_ms: u64) -> String {
    let total_secs = duration_ms / 1000;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins}:{secs:02}")
    }
}

/// Input snapshot supplied by the caller when opening the editor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrackEditorData {
    pub id: i64,
    pub path: String,
    pub fields: TrackEditorFields,
    pub artwork: Option<EditorArtworkRef>,
    pub properties: TrackFileProperties,
}

impl TrackEditorData {
    pub fn identity(&self) -> TrackIdentity {
        TrackIdentity {
            id: self.id,
            path: self.path.clone(),
        }
    }
}

/// Host capabilities wired to real backend actions.
///
/// Defaults to all `false` (fail-closed) so un-wired Save / Search Metadata /
/// Match Lyrics controls never report fake success.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditorCapabilities {
    pub save: bool,
    pub search_metadata: bool,
    pub match_lyrics: bool,
}

/// Preview metadata result returned by an external metadata search flow.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MetadataFill {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<String>,
    pub track: Option<String>,
    pub genre: Option<String>,
    pub album_artist: Option<String>,
    pub artwork: Option<EditorArtworkRef>,
}

/// Editable draft decoupled from the source `TrackEditorData`.
///
/// Preserves initial fields/artwork for dirty checking and cancel/reset without
/// mutating the caller's source snapshot, and records optional artwork
/// replacement as an explicit intent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorDraft {
    pub track_id: i64,
    pub track_path: String,
    pub initial_fields: TrackEditorFields,
    pub initial_artwork: Option<EditorArtworkRef>,
    pub fields: TrackEditorFields,
    pub artwork_replacement: Option<EditorArtworkRef>,
}

impl EditorDraft {
    pub fn from_data(data: &TrackEditorData) -> Self {
        Self {
            track_id: data.id,
            track_path: data.path.clone(),
            initial_fields: data.fields.clone(),
            initial_artwork: data.artwork.clone(),
            fields: data.fields.clone(),
            artwork_replacement: None,
        }
    }

    pub fn identity(&self) -> TrackIdentity {
        TrackIdentity {
            id: self.track_id,
            path: self.track_path.clone(),
        }
    }

    pub fn matches_identity(&self, id: i64, path: &str) -> bool {
        self.track_id == id && self.track_path == path
    }

    pub fn field(&self, field: EditorField) -> &str {
        self.fields.get(field)
    }

    pub fn set_field(&mut self, field: EditorField, value: String) {
        self.fields.set(field, value);
    }

    pub fn replace_artwork(&mut self, artwork: Option<EditorArtworkRef>) {
        self.artwork_replacement = artwork.filter(EditorArtworkRef::is_local_only);
    }

    pub fn is_field_dirty(&self, field: EditorField) -> bool {
        self.fields.get(field) != self.initial_fields.get(field)
    }

    pub fn is_artwork_dirty(&self) -> bool {
        self.artwork_replacement.is_some() && self.artwork_replacement != self.initial_artwork
    }

    pub fn is_dirty(&self) -> bool {
        self.fields != self.initial_fields || self.is_artwork_dirty()
    }

    pub fn effective_artwork(&self) -> Option<&EditorArtworkRef> {
        self.artwork_replacement
            .as_ref()
            .or(self.initial_artwork.as_ref())
    }

    /// QML: `titleField.text || qsTr("未知歌曲")`
    pub fn header_title<'a>(&'a self, fallback: &'a str) -> &'a str {
        if self.fields.title.is_empty() {
            fallback
        } else {
            &self.fields.title
        }
    }

    /// QML: `artistField.text || qsTr("未知艺术家")`
    pub fn header_artist<'a>(&'a self, fallback: &'a str) -> &'a str {
        if self.fields.artist.is_empty() {
            fallback
        } else {
            &self.fields.artist
        }
    }

    /// Discards pending edits without modifying the original `TrackEditorData`.
    pub fn reset_to_initial(&mut self) {
        self.fields = self.initial_fields.clone();
        self.artwork_replacement = None;
    }

    /// Mirrors `MusicEditorDialog.qml:110-116` plus extended MusicTag fields:
    /// non-empty trimmed metadata values overwrite current draft values;
    /// artwork sets an explicit replacement intent.
    pub fn apply_metadata_fill(&mut self, fill: MetadataFill) {
        if let Some(title) = fill.title.filter(|s| !s.trim().is_empty()) {
            self.fields.title = title;
        }
        if let Some(artist) = fill.artist.filter(|s| !s.trim().is_empty()) {
            self.fields.artist = artist;
        }
        if let Some(album) = fill.album.filter(|s| !s.trim().is_empty()) {
            self.fields.album = album;
        }
        if let Some(year) = fill.year.filter(|s| !s.trim().is_empty()) {
            self.fields.year = year;
        }
        if let Some(track) = fill.track.filter(|s| !s.trim().is_empty()) {
            self.fields.track = track;
        }
        if let Some(genre) = fill.genre.filter(|s| !s.trim().is_empty()) {
            self.fields.genre = genre;
        }
        if let Some(album_artist) = fill.album_artist.filter(|s| !s.trim().is_empty()) {
            self.fields.album_artist = album_artist;
        }
        if let Some(artwork) = fill.artwork.filter(EditorArtworkRef::is_local_only) {
            self.artwork_replacement = Some(artwork);
        }
    }
}

/// Explicit command emitted by the editor entity to the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorCommand {
    Save(EditorDraft),
    Close,
    SearchMetadata(EditorDraft),
    MatchLyrics,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum EditorSaveState {
    #[default]
    Idle,
    Saving {
        generation: u64,
    },
    Failed {
        message: String,
    },
}

/// Session state machine enforcing:
/// - draft preservation across tab switches
/// - fail-closed capabilities
/// - retryable save failures without losing edits
/// - strict `(track_id, track_path, generation)` isolation across close/reopen/track switches
#[derive(Clone, Debug, Default)]
pub struct EditorSession {
    open: bool,
    session_generation: u64,
    save_generation: u64,
    selected_tab: EditorTab,
    source: Option<TrackEditorData>,
    draft: Option<EditorDraft>,
    /// Read-only snapshot retained solely during the 200ms exit fade so text
    /// does not vanish mid-animation. No edits or commands can target it.
    closing_snapshot: Option<(EditorDraft, TrackFileProperties)>,
    capabilities: EditorCapabilities,
    save_state: EditorSaveState,
}

impl EditorSession {
    pub fn new(capabilities: EditorCapabilities) -> Self {
        Self {
            capabilities,
            ..Self::default()
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn has_closing_snapshot(&self) -> bool {
        !self.open && self.closing_snapshot.is_some()
    }

    pub fn session_generation(&self) -> u64 {
        self.session_generation
    }

    pub fn save_generation(&self) -> u64 {
        self.save_generation
    }

    pub fn selected_tab(&self) -> EditorTab {
        self.selected_tab
    }

    pub fn capabilities(&self) -> EditorCapabilities {
        self.capabilities
    }

    pub fn set_capabilities(&mut self, capabilities: EditorCapabilities) {
        self.capabilities = capabilities;
    }

    pub fn save_state(&self) -> &EditorSaveState {
        &self.save_state
    }

    pub fn is_saving(&self) -> bool {
        matches!(self.save_state, EditorSaveState::Saving { .. })
    }

    pub fn source(&self) -> Option<&TrackEditorData> {
        self.source.as_ref()
    }

    pub fn draft(&self) -> Option<&EditorDraft> {
        self.draft.as_ref()
    }

    /// Returns the active draft while open, or the read-only closing snapshot
    /// during exit animation.
    pub fn display_draft_and_props(&self) -> Option<(&EditorDraft, &TrackFileProperties)> {
        if self.open {
            match (self.draft.as_ref(), self.source.as_ref()) {
                (Some(draft), Some(src)) => Some((draft, &src.properties)),
                _ => None,
            }
        } else {
            self.closing_snapshot
                .as_ref()
                .map(|(draft, props)| (draft, props))
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.draft.as_ref().is_some_and(EditorDraft::is_dirty)
    }

    pub fn open_track(&mut self, data: TrackEditorData, initial_tab: EditorTab) {
        self.session_generation = self.session_generation.wrapping_add(1);
        self.save_generation = self.save_generation.wrapping_add(1);
        self.draft = Some(EditorDraft::from_data(&data));
        self.source = Some(data);
        self.closing_snapshot = None;
        self.selected_tab = initial_tab;
        self.save_state = EditorSaveState::Idle;
        self.open = true;
    }

    pub fn select_tab(&mut self, tab: EditorTab) {
        if self.open {
            self.selected_tab = tab;
        }
    }

    /// Updates a single field in the active draft. Ignored if closed.
    pub fn set_field(&mut self, field: EditorField, value: String) -> bool {
        if !self.open || self.is_saving() {
            return false;
        }
        let Some(draft) = self.draft.as_mut() else {
            return false;
        };
        if draft.field(field) == value {
            return false;
        }
        draft.set_field(field, value);
        true
    }

    pub fn replace_artwork(&mut self, artwork: Option<EditorArtworkRef>) -> bool {
        if !self.open || self.is_saving() {
            return false;
        }
        let Some(draft) = self.draft.as_mut() else {
            return false;
        };
        draft.replace_artwork(artwork);
        true
    }

    /// Emits `EditorCommand::Save(draft)` only when open, `capabilities.save`
    /// is enabled, and no save is already in flight.
    pub fn request_save(&mut self) -> Option<(u64, EditorCommand)> {
        if !self.open || !self.capabilities.save || self.is_saving() {
            return None;
        }
        let draft = self.draft.clone()?;
        self.save_generation = self.save_generation.wrapping_add(1);
        let generation = self.save_generation;
        self.save_state = EditorSaveState::Saving { generation };
        Some((generation, EditorCommand::Save(draft)))
    }

    /// Completes a save successfully and closes the dialog if and only if the
    /// session is still open on the same `(track_id, track_path, save_generation)`.
    pub fn finish_save_ok(&mut self, track_id: i64, track_path: &str, generation: u64) -> bool {
        if !self.open {
            return false;
        }
        if !matches!(self.save_state, EditorSaveState::Saving { generation: g } if g == generation)
        {
            return false;
        }
        let Some(draft) = self.draft.as_ref() else {
            return false;
        };
        if !draft.matches_identity(track_id, track_path) {
            return false;
        }

        // Update internal source snapshot to reflect persisted save.
        let saved_draft = self.draft.take();
        let props = if let (Some(src), Some(d)) = (self.source.as_mut(), saved_draft.as_ref()) {
            src.fields = d.fields.clone();
            if let Some(artwork) = d.artwork_replacement.clone() {
                src.artwork = Some(artwork);
            }
            src.properties.clone()
        } else {
            TrackFileProperties::default()
        };

        self.closing_snapshot = saved_draft.map(|d| (d, props));
        self.session_generation = self.session_generation.wrapping_add(1);
        self.save_generation = self.save_generation.wrapping_add(1);
        self.save_state = EditorSaveState::Idle;
        self.open = false;
        true
    }

    /// Records a save error while keeping the draft completely intact for retry.
    /// Rejects stale errors from closed sessions, switched tracks, or earlier saves.
    pub fn finish_save_err(
        &mut self,
        track_id: i64,
        track_path: &str,
        generation: u64,
        message: String,
    ) -> bool {
        if !self.open {
            return false;
        }
        if !matches!(self.save_state, EditorSaveState::Saving { generation: g } if g == generation)
        {
            return false;
        }
        let Some(draft) = self.draft.as_ref() else {
            return false;
        };
        if !draft.matches_identity(track_id, track_path) {
            return false;
        }
        self.save_state = EditorSaveState::Failed { message };
        true
    }

    pub fn request_search_metadata(&self) -> Option<EditorCommand> {
        if !self.open || !self.capabilities.search_metadata {
            return None;
        }
        self.draft.clone().map(EditorCommand::SearchMetadata)
    }

    pub fn request_match_lyrics(&self) -> Option<EditorCommand> {
        if !self.open || !self.capabilities.match_lyrics {
            return None;
        }
        Some(EditorCommand::MatchLyrics)
    }

    /// Closes the editor without mutating `source` and invalidates any pending
    /// async callbacks by bumping both generation counters.
    pub fn request_close(&mut self) -> Option<EditorCommand> {
        if !self.open || self.is_saving() {
            return None;
        }
        self.close_internal();
        Some(EditorCommand::Close)
    }

    /// Programmatic close without emitting a duplicate `EditorCommand::Close`.
    pub fn close_silently(&mut self) {
        if self.open {
            self.close_internal();
        }
    }

    fn close_internal(&mut self) {
        let draft = self.draft.take();
        let props = self
            .source
            .as_ref()
            .map(|s| s.properties.clone())
            .unwrap_or_default();
        self.closing_snapshot = draft.map(|d| (d, props));
        self.session_generation = self.session_generation.wrapping_add(1);
        self.save_generation = self.save_generation.wrapping_add(1);
        self.save_state = EditorSaveState::Idle;
        self.open = false;
    }

    /// Clears the exit-animation display snapshot once opacity settles at 0.
    pub fn finish_exit_animation(&mut self) {
        if !self.open {
            self.closing_snapshot = None;
        }
    }

    /// Applies preview metadata only if the session is still open on the same
    /// track identity and `session_generation`. Switches to Tab 0 per QML.
    pub fn apply_metadata_fill(
        &mut self,
        track_id: i64,
        track_path: &str,
        expected_session_generation: u64,
        fill: MetadataFill,
    ) -> bool {
        if !self.open || self.session_generation != expected_session_generation {
            return false;
        }
        let Some(draft) = self.draft.as_mut() else {
            return false;
        };
        if !draft.matches_identity(track_id, track_path) {
            return false;
        }
        draft.apply_metadata_fill(fill);
        self.selected_tab = EditorTab::Basic;
        true
    }

    /// Applies matched lyrics only if the session is still open on the same
    /// track identity and `session_generation`. Switches to Tab 1 per QML.
    pub fn apply_lyrics_match(
        &mut self,
        track_id: i64,
        track_path: &str,
        expected_session_generation: u64,
        lyrics: String,
    ) -> bool {
        if !self.open || self.session_generation != expected_session_generation {
            return false;
        }
        let Some(draft) = self.draft.as_mut() else {
            return false;
        };
        if !draft.matches_identity(track_id, track_path) {
            return false;
        }
        draft.fields.lyrics = lyrics;
        self.selected_tab = EditorTab::Lyrics;
        true
    }
}

/// Pure Rust UTF-8 / UTF-16-safe text buffer shared by the multiline lyrics
/// editor and the read-only selectable file-path display.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextBuffer {
    pub text: String,
    pub selected_range: Range<usize>,
    pub selection_reversed: bool,
    pub marked_range: Option<Range<usize>>,
    pub read_only: bool,
    pub single_line: bool,
}

impl TextBuffer {
    pub fn new(text: String, read_only: bool, single_line: bool) -> Self {
        let end = text.len();
        Self {
            text,
            selected_range: end..end,
            selection_reversed: false,
            marked_range: None,
            read_only,
            single_line,
        }
    }

    pub fn set_value(&mut self, value: String) {
        let normalized = if self.single_line {
            normalize_single_line(&value)
        } else {
            value
        };
        let end = normalized.len();
        self.text = normalized;
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.marked_range = None;
    }

    pub fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    pub fn selected_text(&self) -> &str {
        let start = self.clamp_to_char_boundary(self.selected_range.start);
        let end = self.clamp_to_char_boundary(self.selected_range.end);
        if start <= end {
            &self.text[start..end]
        } else {
            ""
        }
    }

    pub fn clamp_to_char_boundary(&self, offset: usize) -> usize {
        let mut clamped = offset.min(self.text.len());
        while clamped > 0 && !self.text.is_char_boundary(clamped) {
            clamped -= 1;
        }
        clamped
    }

    pub fn prev_char_boundary(&self, offset: usize) -> usize {
        let offset = self.clamp_to_char_boundary(offset);
        self.text[..offset]
            .char_indices()
            .next_back()
            .map_or(0, |(idx, _)| idx)
    }

    pub fn next_char_boundary(&self, offset: usize) -> usize {
        let offset = self.clamp_to_char_boundary(offset);
        if offset >= self.text.len() {
            return self.text.len();
        }
        let ch = self.text[offset..].chars().next();
        ch.map_or(self.text.len(), |c| offset + c.len_utf8())
    }

    pub fn prev_word_boundary(&self, offset: usize) -> usize {
        let offset = self.clamp_to_char_boundary(offset);
        let mut iter = self.text[..offset].char_indices().rev().peekable();
        while let Some(&(_, ch)) = iter.peek() {
            if !ch.is_whitespace() {
                break;
            }
            iter.next();
        }
        let mut result = 0;
        for (idx, ch) in iter {
            if ch.is_whitespace() {
                break;
            }
            result = idx;
        }
        result
    }

    pub fn next_word_boundary(&self, offset: usize) -> usize {
        let offset = self.clamp_to_char_boundary(offset);
        let mut iter = self.text[offset..].char_indices().peekable();
        while let Some(&(_, ch)) = iter.peek() {
            if !ch.is_whitespace() {
                break;
            }
            iter.next();
        }
        for (rel, ch) in iter {
            if ch.is_whitespace() {
                return offset + rel;
            }
        }
        self.text.len()
    }

    pub fn move_to(&mut self, offset: usize) -> bool {
        let offset = self.clamp_to_char_boundary(offset);
        let target = offset..offset;
        if self.selected_range == target && !self.selection_reversed {
            return false;
        }
        self.selected_range = target;
        self.selection_reversed = false;
        true
    }

    pub fn select_to(&mut self, offset: usize) -> bool {
        let offset = self.clamp_to_char_boundary(offset);
        let before = (self.selected_range.clone(), self.selection_reversed);
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        (self.selected_range.clone(), self.selection_reversed) != before
    }

    pub fn select_all(&mut self) -> bool {
        let target = 0..self.text.len();
        if self.selected_range == target && !self.selection_reversed {
            return false;
        }
        self.selected_range = target;
        self.selection_reversed = false;
        true
    }

    pub fn offset_from_utf16(&self, offset: usize) -> usize {
        byte_offset_from_utf16(&self.text, offset)
    }

    pub fn offset_to_utf16(&self, offset: usize) -> usize {
        let target = self.clamp_to_char_boundary(offset);
        self.text[..target].chars().map(char::len_utf16).sum()
    }

    pub fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        let start = self.offset_from_utf16(range_utf16.start);
        let end = self.offset_from_utf16(range_utf16.end);
        if start <= end { start..end } else { end..start }
    }

    pub fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    pub fn resolve_edit_range(&self, range_utf16: Option<&Range<usize>>) -> Range<usize> {
        let raw = range_utf16
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let start = self.clamp_to_char_boundary(raw.start);
        let end = self.clamp_to_char_boundary(raw.end).max(start);
        start..end
    }

    /// Replaces text in `range_utf16` (or marked/selected range). No-op when `read_only`.
    pub fn replace_range(&mut self, range_utf16: Option<&Range<usize>>, new_text: &str) -> bool {
        if self.read_only {
            return false;
        }
        let replacement = if self.single_line {
            normalize_single_line(new_text)
        } else {
            new_text.replace("\r\n", "\n").replace('\r', "\n")
        };
        let range = self.resolve_edit_range(range_utf16);
        let mut updated = String::with_capacity(
            self.text.len().saturating_sub(range.end - range.start) + replacement.len(),
        );
        updated.push_str(&self.text[..range.start]);
        updated.push_str(&replacement);
        updated.push_str(&self.text[range.end..]);
        let cursor = range.start + replacement.len();
        self.text = updated;
        self.selected_range = cursor..cursor;
        self.selection_reversed = false;
        self.marked_range = None;
        true
    }

    /// IME composition update. No-op when `read_only`.
    pub fn replace_and_mark(
        &mut self,
        range_utf16: Option<&Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<&Range<usize>>,
    ) -> bool {
        if self.read_only {
            return false;
        }
        let replacement = if self.single_line {
            normalize_single_line(new_text)
        } else {
            new_text.replace("\r\n", "\n").replace('\r', "\n")
        };
        let range = self.resolve_edit_range(range_utf16);
        let mut updated = String::with_capacity(
            self.text.len().saturating_sub(range.end - range.start) + replacement.len(),
        );
        updated.push_str(&self.text[..range.start]);
        updated.push_str(&replacement);
        updated.push_str(&self.text[range.end..]);
        self.marked_range = if replacement.is_empty() {
            None
        } else {
            Some(range.start..range.start + replacement.len())
        };
        self.selected_range = match new_selected_range_utf16 {
            Some(sel) => {
                let s = byte_offset_from_utf16(&replacement, sel.start);
                let e = byte_offset_from_utf16(&replacement, sel.end);
                let (s, e) = if s <= e { (s, e) } else { (e, s) };
                (range.start + s)..(range.start + e)
            }
            None => {
                let end = range.start + replacement.len();
                end..end
            }
        };
        self.selection_reversed = false;
        self.text = updated;
        true
    }

    pub fn unmark(&mut self) -> bool {
        self.marked_range.take().is_some()
    }

    pub fn delete_to(&mut self, target: usize) -> bool {
        if self.read_only {
            return false;
        }
        if self.selected_range.is_empty() {
            self.select_to(target);
        }
        if self.selected_range.is_empty() && self.marked_range.is_none() {
            return false;
        }
        self.replace_range(None, "")
    }

    pub fn delete_backward(&mut self) -> bool {
        self.delete_to(self.prev_char_boundary(self.cursor_offset()))
    }

    pub fn delete_forward(&mut self) -> bool {
        self.delete_to(self.next_char_boundary(self.cursor_offset()))
    }

    pub fn delete_word_backward(&mut self) -> bool {
        self.delete_to(self.prev_word_boundary(self.cursor_offset()))
    }

    pub fn delete_word_forward(&mut self) -> bool {
        self.delete_to(self.next_word_boundary(self.cursor_offset()))
    }

    /// Byte ranges `(start, end)` for every logical line split on `\n`.
    /// Trailing `\r` before `\n` is excluded from display `end` without
    /// altering raw byte offsets inside `self.text`.
    pub fn logical_line_ranges(&self) -> Vec<Range<usize>> {
        let bytes = self.text.as_bytes();
        let mut ranges = Vec::new();
        let mut line_start = 0;
        for (idx, &b) in bytes.iter().enumerate() {
            if b == b'\n' {
                let line_end = if idx > line_start && bytes[idx - 1] == b'\r' {
                    idx - 1
                } else {
                    idx
                };
                ranges.push(line_start..line_end);
                line_start = idx + 1;
            }
        }
        let mut last_end = self.text.len();
        if last_end > line_start && bytes[last_end - 1] == b'\r' {
            last_end -= 1;
        }
        ranges.push(line_start..last_end);
        ranges
    }

    /// Start/end byte range of the logical line containing `offset`.
    pub fn current_line_range(&self, offset: usize) -> Range<usize> {
        let offset = self.clamp_to_char_boundary(offset);
        let ranges = self.logical_line_ranges();
        for (i, range) in ranges.iter().enumerate() {
            let next_start = ranges.get(i + 1).map_or(self.text.len() + 1, |r| r.start);
            if offset >= range.start && offset < next_start {
                return range.clone();
            }
        }
        ranges.last().cloned().unwrap_or(0..0)
    }
}

fn normalize_single_line(input: &str) -> String {
    input.replace("\r\n", " ").replace(['\r', '\n'], " ")
}

/// UTF-16 code-unit offset to UTF-8 byte offset, clamped to `text.len()`.
pub fn byte_offset_from_utf16(text: &str, offset_utf16: usize) -> usize {
    let mut utf8 = 0;
    let mut utf16 = 0;
    for ch in text.chars() {
        if utf16 >= offset_utf16 {
            break;
        }
        let next_utf16 = utf16 + ch.len_utf16();
        if next_utf16 > offset_utf16 {
            // Do not split a surrogate pair in half.
            break;
        }
        utf16 = next_utf16;
        utf8 += ch.len_utf8();
    }
    utf8
}

/// Chooses a non-empty soft-wrap prefix end within `text`, preferring a
/// whitespace boundary after `start` when `fit_end < text.len()`, while always
/// advancing by at least one Unicode scalar value to prevent infinite loops.
pub fn pick_wrap_break(text: &str, fit_end: usize) -> usize {
    if text.is_empty() {
        return 0;
    }
    let first_end = text.chars().next().map_or(text.len(), char::len_utf8);
    if fit_end >= text.len() {
        return text.len();
    }
    let mut clamped = fit_end.max(first_end).min(text.len());
    while clamped > first_end && !text.is_char_boundary(clamped) {
        clamped -= 1;
    }
    if clamped == text.len() {
        return clamped;
    }
    if let Some((ws_idx, ws_ch)) = text[..clamped]
        .char_indices()
        .rev()
        .find(|(_, ch)| ch.is_whitespace())
    {
        let after_ws = ws_idx + ws_ch.len_utf8();
        if after_ws > first_end {
            return after_ws;
        }
    }
    clamped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_track(id: i64, path: &str, title: &str) -> TrackEditorData {
        TrackEditorData {
            id,
            path: path.to_owned(),
            fields: TrackEditorFields {
                title: title.to_owned(),
                artist: "Artist A".to_owned(),
                album: "Album A".to_owned(),
                genre: "Rock".to_owned(),
                year: "2026".to_owned(),
                track: "1".to_owned(),
                disc: "1".to_owned(),
                album_artist: "Album Artist".to_owned(),
                composer: "Composer".to_owned(),
                comment: "Note".to_owned(),
                lyrics: "[00:01.00]Line 1\n[00:02.00]Line 2".to_owned(),
            },
            artwork: Some(EditorArtworkRef::EmbeddedTrack(path.to_owned())),
            properties: TrackFileProperties {
                format: Some("flac".to_owned()),
                codec: Some("flac".to_owned()),
                bitrate: Some(920_400),
                sample_rate: Some(44_100),
                bit_depth: Some(16),
                channels: Some(2),
                file_size: Some(28 * 1024 * 1024),
                duration: Some("3:45".to_owned()),
                modified: Some("2026-12-23 12:00".to_owned()),
            },
        }
    }

    #[test]
    fn tab_order_and_cycling_match_qml() {
        assert_eq!(
            EditorTab::ALL,
            [EditorTab::Basic, EditorTab::Lyrics, EditorTab::Properties]
        );
        assert_eq!(EditorTab::from_index(0), Some(EditorTab::Basic));
        assert_eq!(EditorTab::from_index(1), Some(EditorTab::Lyrics));
        assert_eq!(EditorTab::from_index(2), Some(EditorTab::Properties));
        assert_eq!(EditorTab::from_index(3), None);
        assert_eq!(EditorTab::Basic.next(), EditorTab::Lyrics);
        assert_eq!(EditorTab::Lyrics.next(), EditorTab::Properties);
        assert_eq!(EditorTab::Properties.next(), EditorTab::Basic);
        assert_eq!(EditorTab::Basic.prev(), EditorTab::Properties);
    }

    #[test]
    fn file_property_formatting_matches_qml_formulas() {
        assert_eq!(format_file_type(Some("flac"), Some("mp3"), "未知"), "FLAC");
        assert_eq!(format_file_type(Some("  "), Some("aac"), "未知"), "AAC");
        assert_eq!(format_file_type(None, None, "未知"), "未知");

        assert_eq!(format_bitrate(None, "未知"), "未知");
        assert_eq!(format_bitrate(Some(0), "未知"), "未知");
        assert_eq!(format_bitrate(Some(320), "未知"), "320 kbps");
        assert_eq!(format_bitrate(Some(10_000), "未知"), "10000 kbps");
        assert_eq!(format_bitrate(Some(10_001), "未知"), "10 kbps");
        assert_eq!(format_bitrate(Some(320_000), "未知"), "320 kbps");
        assert_eq!(format_bitrate(Some(1_411_200), "未知"), "1411 kbps");

        assert_eq!(format_sample_rate(None, "未知"), "未知");
        assert_eq!(format_sample_rate(Some(0), "未知"), "未知");
        assert_eq!(format_sample_rate(Some(800), "未知"), "800 Hz");
        assert_eq!(format_sample_rate(Some(44_100), "未知"), "44.1 kHz");
        assert_eq!(format_sample_rate(Some(48_000), "未知"), "48 kHz");
        assert_eq!(format_sample_rate(Some(96_000), "未知"), "96 kHz");
        assert_eq!(format_sample_rate(Some(192_000), "未知"), "192 kHz");

        assert_eq!(format_bit_depth(None, "未知"), "未知");
        assert_eq!(format_bit_depth(Some(0), "未知"), "未知");
        assert_eq!(format_bit_depth(Some(24), "未知"), "24 bit");

        assert_eq!(format_channels(None, " 声道", "未知"), "未知");
        assert_eq!(format_channels(Some(0), " 声道", "未知"), "未知");
        assert_eq!(format_channels(Some(2), " 声道", "未知"), "2 声道");

        assert_eq!(format_file_size(None, "未知"), "未知");
        assert_eq!(format_file_size(Some(0), "未知"), "未知");
        assert_eq!(format_file_size(Some(512), "未知"), "0.5 KB");
        assert_eq!(format_file_size(Some(1024), "未知"), "1.0 KB");
        assert_eq!(format_file_size(Some(1024 * 1024), "未知"), "1.0 MB");
        assert_eq!(format_file_size(Some(5 * 1024 * 1024), "未知"), "5.0 MB");

        assert_eq!(format_optional_text(Some("   "), "未知"), "未知");
        assert_eq!(format_optional_text(Some("3:45"), "未知"), "3:45");
        assert_eq!(format_duration_ms(185_000), "3:05");
        assert_eq!(format_duration_ms(3_661_000), "1:01:01");
    }

    #[test]
    fn artwork_ref_rejects_remote_urls() {
        assert!(EditorArtworkRef::EmbeddedTrack("/music/a.flac".into()).is_local_only());
        assert!(EditorArtworkRef::ImagePath("/tmp/cover.png".into()).is_local_only());
        assert!(EditorArtworkRef::InternalUri("!db://cover/1".into()).is_local_only());
        assert!(EditorArtworkRef::InternalUri("!bundled:images/logo.png".into()).is_local_only());
        assert!(!EditorArtworkRef::ImagePath("https://example.com/a.jpg".into()).is_local_only());
        assert!(!EditorArtworkRef::InternalUri("http://example.com/a.jpg".into()).is_local_only());
        assert!(!EditorArtworkRef::InternalUri("/music/a.png".into()).is_local_only());
        assert!(EditorArtworkRef::ImagePath(r"C:\Music\cover.jpg".into()).is_local_only());
        assert!(EditorArtworkRef::EmbeddedTrack(r"\\?\F:\Music\song.flac".into()).is_local_only());
        assert!(EditorArtworkRef::ImagePath(r"\\?\C:\Users\me\cover.png".into()).is_local_only());
        assert!(EditorArtworkRef::EmbeddedTrack(r"\\?\d:/Music/song.mp3".into()).is_local_only());
        assert!(!EditorArtworkRef::InternalUri(r"\\?\F:\Music\song.flac".into()).is_local_only());
        assert_eq!(
            strip_windows_verbatim_drive(r"\\?\F:\Music\song.flac"),
            r"F:\Music\song.flac"
        );
        assert_eq!(
            strip_windows_verbatim_drive(r"\\?\UNC\server\share\a.flac"),
            r"\\?\UNC\server\share\a.flac"
        );
        for remote in [
            "ftp://example.com/a",
            "file:///etc/a",
            "//server/share/a",
            r"\\server\share\a",
            r"\\server\share\a.flac",
            r"\\?\UNC\server\share\a",
            r"\\?\UNC\server\share\a.flac",
            r"\\?\unc\server\share\a.flac",
            r"\\.\PhysicalDrive0",
            r"\\.\C:\a.flac",
            r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\a.flac",
            r"\\?\F:relative.flac",
            r"\\?\/etc/passwd",
            "\\\\?\\F:\\Music\\bad\0.flac",
            "cover.jpg",
            "relative/song.flac",
            "C:relative",
        ] {
            assert!(!EditorArtworkRef::ImagePath(remote.into()).is_local_only(), "{remote}");
            assert!(!EditorArtworkRef::EmbeddedTrack(remote.into()).is_local_only(), "{remote}");
        }
    }

    #[test]
    fn draft_dirty_state_cancel_and_raw_preservation() {
        let source = sample_track(1, "/music/a.flac", "Same Title");
        let source_before = source.clone();
        let mut draft = EditorDraft::from_data(&source);
        assert!(!draft.is_dirty());

        draft.set_field(EditorField::Title, " Same Title ".to_owned());
        assert!(draft.is_dirty());
        assert!(draft.is_field_dirty(EditorField::Title));
        assert_eq!(draft.field(EditorField::Title), " Same Title ");

        draft.set_field(EditorField::Title, "Same Title".to_owned());
        assert!(!draft.is_dirty());

        // Same embedded artwork does not mark dirty; replacement does.
        draft.replace_artwork(Some(EditorArtworkRef::EmbeddedTrack(
            "/music/a.flac".into(),
        )));
        assert!(!draft.is_artwork_dirty());
        draft.replace_artwork(Some(EditorArtworkRef::ImagePath("/music/new.jpg".into())));
        assert!(draft.is_artwork_dirty());
        assert!(draft.is_dirty());
        assert_eq!(
            draft.effective_artwork(),
            Some(&EditorArtworkRef::ImagePath("/music/new.jpg".into()))
        );

        // Remote URL replacement is ignored.
        draft.replace_artwork(Some(EditorArtworkRef::ImagePath(
            "https://example.com/cover.jpg".into(),
        )));
        assert!(!draft.is_dirty());

        draft.set_field(EditorField::Lyrics, "edited".to_owned());
        draft.reset_to_initial();
        assert!(!draft.is_dirty());
        assert_eq!(source, source_before);
    }

    #[test]
    fn capabilities_fail_closed_by_default() {
        let mut session = EditorSession::new(EditorCapabilities::default());
        session.open_track(sample_track(1, "/music/a.flac", "Song"), EditorTab::Basic);
        assert_eq!(session.request_save(), None);
        assert_eq!(session.request_search_metadata(), None);
        assert_eq!(session.request_match_lyrics(), None);
        assert_eq!(session.save_state(), &EditorSaveState::Idle);
        assert!(session.is_open());
    }

    #[test]
    fn draft_survives_tab_switch_and_failed_save_retry() {
        let caps = EditorCapabilities {
            save: true,
            search_metadata: true,
            match_lyrics: true,
        };
        let mut session = EditorSession::new(caps);
        session.open_track(
            sample_track(10, "/music/10.flac", "Initial"),
            EditorTab::Basic,
        );

        assert!(session.set_field(EditorField::Title, "Edited".to_owned()));
        session.select_tab(EditorTab::Lyrics);
        assert!(session.set_field(EditorField::Lyrics, "New Lyrics".to_owned()));
        session.select_tab(EditorTab::Properties);
        session.select_tab(EditorTab::Basic);
        assert_eq!(session.draft().unwrap().field(EditorField::Title), "Edited");
        assert_eq!(
            session.draft().unwrap().field(EditorField::Lyrics),
            "New Lyrics"
        );

        let (gen1, cmd1) = session.request_save().expect("save command");
        assert!(matches!(cmd1, EditorCommand::Save(_)));
        // Duplicate click during in-flight save is ignored.
        assert_eq!(session.request_save(), None);

        // Failure keeps the draft completely intact for retry.
        assert!(session.finish_save_err(10, "/music/10.flac", gen1, "disk full".into()));
        assert!(session.is_open());
        assert_eq!(
            session.save_state(),
            &EditorSaveState::Failed {
                message: "disk full".into()
            }
        );
        assert_eq!(session.draft().unwrap().field(EditorField::Title), "Edited");
        assert_eq!(
            session.draft().unwrap().field(EditorField::Lyrics),
            "New Lyrics"
        );

        // Retry emits a new generation and succeeds.
        let (gen2, _) = session.request_save().expect("retry save");
        assert_ne!(gen1, gen2);
        assert!(!session.finish_save_ok(10, "/music/10.flac", gen1));
        assert!(session.finish_save_ok(10, "/music/10.flac", gen2));
        assert!(!session.is_open());
        assert_eq!(session.source().unwrap().fields.title, "Edited");
    }

    #[test]
    fn duplicate_titles_with_different_ids_cannot_cross_contaminate() {
        let caps = EditorCapabilities {
            save: true,
            search_metadata: true,
            match_lyrics: true,
        };
        let mut session = EditorSession::new(caps);
        let track_a = sample_track(1, "/music/dup-a.flac", "Duplicate");
        let track_b = sample_track(2, "/music/dup-b.flac", "Duplicate");

        session.open_track(track_a, EditorTab::Basic);
        let gen_a_session = session.session_generation();
        let (gen_a_save, _) = session.request_save().unwrap();

        // Switch to another track with identical title/artist/album.
        session.open_track(track_b, EditorTab::Basic);
        assert!(!session.finish_save_ok(1, "/music/dup-a.flac", gen_a_save));
        assert!(!session.finish_save_err(2, "/music/dup-b.flac", gen_a_save, "stale".into()));
        assert!(!session.apply_metadata_fill(
            1,
            "/music/dup-a.flac",
            gen_a_session,
            MetadataFill {
                title: Some("Wrong".into()),
                ..Default::default()
            }
        ));
        assert!(!session.apply_lyrics_match(1, "/music/dup-a.flac", gen_a_session, "Wrong".into()));
        assert_eq!(
            session.draft().unwrap().field(EditorField::Title),
            "Duplicate"
        );
        assert_eq!(session.draft().unwrap().track_id, 2);

        // Matching fill on active track applies and switches tabs per QML.
        let gen_b_session = session.session_generation();
        session.select_tab(EditorTab::Properties);
        assert!(session.apply_metadata_fill(
            2,
            "/music/dup-b.flac",
            gen_b_session,
            MetadataFill {
                title: Some("Corrected".into()),
                artist: Some("   ".into()), // blank ignored per QML trim() check
                album: Some("New Album".into()),
                artwork: Some(EditorArtworkRef::ImagePath("/music/b.png".into())),
                ..Default::default()
            }
        ));
        assert_eq!(session.selected_tab(), EditorTab::Basic);
        assert_eq!(
            session.draft().unwrap().field(EditorField::Title),
            "Corrected"
        );
        assert_eq!(
            session.draft().unwrap().field(EditorField::Artist),
            "Artist A"
        );
        assert_eq!(
            session.draft().unwrap().field(EditorField::Album),
            "New Album"
        );
        assert!(session.apply_lyrics_match(
            2,
            "/music/dup-b.flac",
            gen_b_session,
            "[00:00.00]Ok".into()
        ));
        assert_eq!(session.selected_tab(), EditorTab::Lyrics);

        // Closing discards draft without modifying source and retains fade snapshot.
        assert_eq!(session.request_close(), Some(EditorCommand::Close));
        assert!(!session.is_open());
        assert!(session.has_closing_snapshot());
        assert_eq!(session.source().unwrap().fields.title, "Duplicate");
        assert!(!session.set_field(EditorField::Title, "Ghost".into()));
        session.finish_exit_animation();
        assert!(!session.has_closing_snapshot());
    }

    #[test]
    fn text_buffer_handles_cjk_emoji_utf16_readonly_and_wrapping() {
        let mut buf = TextBuffer::new("你🎵a\r\n第二行".into(), false, false);
        // "你" = 3B / 1 UTF-16, "🎵" = 4B / 2 UTF-16, "a" = 1B / 1 UTF-16
        assert_eq!(buf.offset_from_utf16(1), 3);
        assert_eq!(buf.offset_from_utf16(2), 3); // never splits surrogate pair
        assert_eq!(buf.offset_from_utf16(3), 7);
        assert_eq!(buf.offset_to_utf16(7), 3);
        assert_eq!(buf.logical_line_ranges(), vec![0..8, 10..19]);

        assert!(buf.replace_range(Some(&(1..3)), "好"));
        assert_eq!(buf.text, "你好a\r\n第二行");

        assert!(buf.replace_and_mark(Some(&(2..3)), "b", Some(&(1..1))));
        assert_eq!(buf.marked_range, Some(6..7));
        assert!(buf.unmark());
        assert_eq!(buf.marked_range, None);

        // Read-only path buffer permits selection but rejects edits.
        let mut ro = TextBuffer::new("/music/你好.flac".into(), true, true);
        assert!(ro.select_all());
        assert_eq!(ro.selected_text(), "/music/你好.flac");
        assert!(!ro.replace_range(None, "x"));
        assert!(!ro.delete_backward());
        assert!(!ro.replace_and_mark(None, "x", None));
        assert_eq!(ro.text, "/music/你好.flac");

        // Soft-wrap picker always advances at least one char.
        assert_eq!(pick_wrap_break("hello world", 8), 6);
        assert_eq!(pick_wrap_break("你", 0), 3);
        assert_eq!(pick_wrap_break("abcdef", 100), 6);
    }
}
