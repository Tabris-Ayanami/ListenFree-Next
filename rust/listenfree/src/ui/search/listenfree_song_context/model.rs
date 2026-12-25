//! Controlled state model, structured track identity, QML item conditions,
//! per-action capability gating, generation/reopen guards, and focus tracking
//! for ListenFree's original `SongContextMenu`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/components/SongContextMenu.qml` (lines 1-34)
//! - `music_player_desktop/components/ContextMenu.qml` (lines 42-192)
//! - `music_player_desktop/components/SongRow.qml` (line 577)
//! - `music_player_desktop/AppShell.qml` (lines 667-690)
//! - `music_player_desktop/translations/en_US.json` & `en_US.tsv`
//!
//! Zero GPUI or external crate dependencies so this module compiles and tests
//! standalone under `rustc --edition=2024 --test -D warnings`.

use std::sync::Arc;

use super::layout::{
    self, DEFAULT_SEPARATORS, ENTER_DURATION_BASE_MS, EXIT_DURATION_BASE_MS, MENU_ITEM_COUNT,
    MenuMotionConfig, OpacityTransition, SongContextMenuLayout,
};

// ---------------------------------------------------------------------------
// Exact localized labels (`SongContextMenu.qml:20-32`, `en_US.json`/`en_US.tsv`)
// ---------------------------------------------------------------------------

pub const LABEL_PLAY_NOW_ZH: &str = "立即播放";
pub const LABEL_PLAY_NOW_EN: &str = "Play now";
pub const LABEL_PLAY_NEXT_ZH: &str = "下一首播放";
pub const LABEL_PLAY_NEXT_EN: &str = "Play next";
pub const LABEL_FAVORITE_ZH: &str = "收藏 / 取消收藏";
pub const LABEL_FAVORITE_EN: &str = "Add / Remove favorite";
pub const LABEL_ADD_TO_QUEUE_ZH: &str = "加入队尾";
pub const LABEL_ADD_TO_QUEUE_EN: &str = "Add to queue";
pub const LABEL_ADD_TO_PLAYLIST_ZH: &str = "添加到歌单";
pub const LABEL_ADD_TO_PLAYLIST_EN: &str = "Add to playlist";
pub const LABEL_DOWNLOAD_ZH: &str = "下载歌曲";
pub const LABEL_DOWNLOAD_EN: &str = "Download track";
pub const LABEL_EDIT_TAGS_ZH: &str = "编辑信息";
pub const LABEL_EDIT_TAGS_EN: &str = "Edit information";
pub const LABEL_SHOW_IN_EXPLORER_ZH: &str = "在资源管理器中显示";
pub const LABEL_SHOW_IN_EXPLORER_EN: &str = "Show in Explorer";
pub const LABEL_REMOVE_FROM_LIBRARY_ZH: &str = "从资料库移除";
pub const LABEL_REMOVE_FROM_LIBRARY_EN: &str = "Remove from library";
pub const LABEL_REMOVE_FROM_PLAYLIST_ZH: &str = "从歌单移除";
pub const LABEL_REMOVE_FROM_PLAYLIST_EN: &str = "Remove from playlist";
pub const LABEL_DELETE_FROM_DISK_ZH: &str = "从磁盘删除";
pub const LABEL_DELETE_FROM_DISK_EN: &str = "Delete from disk";

// Concise disabled reasons (honest, never leak raw paths/URLs/credentials)
pub const REASON_NO_TRACK_ZH: &str = "未选择曲目";
pub const REASON_NO_TRACK_EN: &str = "No track selected";
pub const REASON_INVALID_IDENTITY_ZH: &str = "曲目标识无效";
pub const REASON_INVALID_IDENTITY_EN: &str = "Invalid track identity";
pub const REASON_RADIO_NO_PLAYLIST_ZH: &str = "电台节目暂不支持添加到歌单";
pub const REASON_RADIO_NO_PLAYLIST_EN: &str = "Radio programs cannot be added to a playlist";
pub const REASON_LOCAL_NO_DOWNLOAD_ZH: &str = "本地歌曲无需下载";
pub const REASON_LOCAL_NO_DOWNLOAD_EN: &str = "Local tracks do not need to be downloaded";
pub const REASON_RADIO_NO_DOWNLOAD_ZH: &str = "电台节目不支持下载";
pub const REASON_RADIO_NO_DOWNLOAD_EN: &str = "Radio programs cannot be downloaded";
pub const REASON_ONLY_LOCAL_EDIT_ZH: &str = "仅本地歌曲支持编辑信息";
pub const REASON_ONLY_LOCAL_EDIT_EN: &str = "Only local tracks can be edited";
pub const REASON_ONLY_LOCAL_EXPLORER_ZH: &str = "仅本地歌曲可在资源管理器中显示";
pub const REASON_ONLY_LOCAL_EXPLORER_EN: &str = "Only local tracks can be shown in Explorer";
pub const REASON_ONLY_LOCAL_DELETE_ZH: &str = "仅本地歌曲支持从磁盘删除";
pub const REASON_ONLY_LOCAL_DELETE_EN: &str = "Only local tracks can be deleted from disk";
pub const REASON_METADATA_ONLY_ZH: &str = "仅元数据预览，尚未接入授权操作";
pub const REASON_METADATA_ONLY_EN: &str = "Metadata only; authorized action is not connected";

// ---------------------------------------------------------------------------
// Structured collision-free target identity
// ---------------------------------------------------------------------------

/// Provider identifier (e.g. `"local"`, `"kw"`, `"kg"`, `"tx"`, `"wy"`, `"mg"`, `"bili"`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ProviderId(String);

impl ProviderId {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into().trim().to_string())
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Stable track identifier scoped by [`ProviderId`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TrackStableId(String);

impl TrackStableId {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into().trim().to_string())
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Origin category for track context rules (`SongContextMenu.qml:12-32`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SongTrackOrigin {
    Local,
    #[default]
    Online,
    Radio,
}

/// Metadata flags mirroring QML `isLocalTrack(track)` and `Boolean(track.radioId)`
/// without storing raw filesystem paths or media URLs inside the UI menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SongTrackFlags {
    pub origin: SongTrackOrigin,
    /// Mirrors `String(track.localPath || "").length > 0` as a pure boolean.
    pub has_local_path: bool,
    /// Mirrors `Boolean(track.radioId)` independently of `origin`.
    pub is_radio: bool,
}

impl SongTrackFlags {
    pub const fn online() -> Self {
        Self {
            origin: SongTrackOrigin::Online,
            has_local_path: false,
            is_radio: false,
        }
    }

    pub const fn local() -> Self {
        Self {
            origin: SongTrackOrigin::Local,
            has_local_path: true,
            is_radio: false,
        }
    }

    pub const fn local_by_source_only() -> Self {
        Self {
            origin: SongTrackOrigin::Local,
            has_local_path: false,
            is_radio: false,
        }
    }

    pub const fn local_by_path_flag() -> Self {
        Self {
            origin: SongTrackOrigin::Online,
            has_local_path: true,
            is_radio: false,
        }
    }

    pub const fn radio() -> Self {
        Self {
            origin: SongTrackOrigin::Radio,
            has_local_path: false,
            is_radio: true,
        }
    }

    /// Mirrors `SongContextMenu.qml:12-17`.
    #[inline]
    pub const fn is_local(self) -> bool {
        self.has_local_path || matches!(self.origin, SongTrackOrigin::Local)
    }

    /// Mirrors `Boolean(menu.contextTrack.radioId)` in `SongContextMenu.qml:24-25`.
    #[inline]
    pub const fn is_radio_item(self) -> bool {
        self.is_radio || matches!(self.origin, SongTrackOrigin::Radio)
    }
}

/// Complete structured context attached to an opened song menu.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SongContextTarget {
    pub provider: ProviderId,
    pub track_id: TrackStableId,
    pub row_index: usize,
    pub generation: u64,
    pub flags: SongTrackFlags,
}

impl SongContextTarget {
    pub fn new(
        provider: ProviderId,
        track_id: TrackStableId,
        row_index: usize,
        generation: u64,
        flags: SongTrackFlags,
    ) -> Self {
        Self {
            provider,
            track_id,
            row_index,
            generation,
            flags,
        }
    }

    #[inline]
    pub fn is_valid(&self) -> bool {
        !self.provider.is_empty() && !self.track_id.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Menu locale, theme, and anchor coordinates
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SongContextLocale {
    #[default]
    Chinese,
    English,
}

impl SongContextLocale {
    #[inline]
    const fn pick(self, zh: &'static str, en: &'static str) -> &'static str {
        match self {
            Self::Chinese => zh,
            Self::English => en,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SongContextTheme {
    pub dark_mode: bool,
}

/// Anchor coordinates in host/overlay logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MenuPoint {
    pub x: f32,
    pub y: f32,
}

impl MenuPoint {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub fn sanitized(self) -> Self {
        Self {
            x: layout::finite_or(self.x, layout::VIEWPORT_MARGIN),
            y: layout::finite_or(self.y, layout::VIEWPORT_MARGIN),
        }
    }
}

/// Optional explicit viewport dimensions supplied by the host or tests.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuViewport {
    pub width: f32,
    pub height: f32,
}

impl MenuViewport {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

// ---------------------------------------------------------------------------
// Original 10 commands in exact QML order (`SongContextMenu.qml:19-33`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SongContextCommand {
    PlayNow,
    PlayNext,
    Favorite,
    AddToQueue,
    AddToPlaylist,
    Download,
    EditTags,
    ShowInExplorer,
    RemoveFromLibrary,
    RemoveFromPlaylist,
    DeleteFromDisk,
}

impl SongContextCommand {
    /// Exact command string emitted by `SongContextMenu.qml:20-32`.
    pub const fn command_str(self) -> &'static str {
        match self {
            Self::PlayNow => "play_now",
            Self::PlayNext => "play_next",
            Self::Favorite => "favorite",
            Self::AddToQueue => "add_to_queue",
            Self::AddToPlaylist => "add_to_playlist",
            Self::Download => "download",
            Self::EditTags => "edit_tags",
            Self::ShowInExplorer => "show_in_explorer",
            Self::RemoveFromLibrary => "remove_from_library",
            Self::RemoveFromPlaylist => "remove_from_playlist",
            Self::DeleteFromDisk => "delete_from_disk",
        }
    }

    pub fn from_command_str(raw: &str) -> Option<Self> {
        match raw.trim() {
            "play_now" => Some(Self::PlayNow),
            "play_next" => Some(Self::PlayNext),
            "favorite" => Some(Self::Favorite),
            "add_to_queue" => Some(Self::AddToQueue),
            "add_to_playlist" => Some(Self::AddToPlaylist),
            "download" => Some(Self::Download),
            "edit_tags" => Some(Self::EditTags),
            "show_in_explorer" => Some(Self::ShowInExplorer),
            "remove_from_library" => Some(Self::RemoveFromLibrary),
            "remove_from_playlist" => Some(Self::RemoveFromPlaylist),
            "delete_from_disk" => Some(Self::DeleteFromDisk),
            _ => None,
        }
    }

    /// Exact separator flags (`edit_tags` and `remove_*`).
    pub const fn separator_before(self) -> bool {
        matches!(
            self,
            Self::EditTags | Self::RemoveFromLibrary | Self::RemoveFromPlaylist
        )
    }

    /// Only `delete_from_disk` is destructive (`SongContextMenu.qml:31`).
    pub const fn is_destructive(self) -> bool {
        matches!(self, Self::DeleteFromDisk)
    }

    /// Destructive commands only emit an intent; confirmation and execution stay in host (`AppShell.qml:686-690`).
    pub const fn requires_host_confirmation(self) -> bool {
        self.is_destructive()
    }

    /// Exact localized label from `SongContextMenu.qml` / `en_US.json`.
    pub const fn label(self, locale: SongContextLocale) -> &'static str {
        match self {
            Self::PlayNow => locale.pick(LABEL_PLAY_NOW_ZH, LABEL_PLAY_NOW_EN),
            Self::PlayNext => locale.pick(LABEL_PLAY_NEXT_ZH, LABEL_PLAY_NEXT_EN),
            Self::Favorite => locale.pick(LABEL_FAVORITE_ZH, LABEL_FAVORITE_EN),
            Self::AddToQueue => locale.pick(LABEL_ADD_TO_QUEUE_ZH, LABEL_ADD_TO_QUEUE_EN),
            Self::AddToPlaylist => locale.pick(LABEL_ADD_TO_PLAYLIST_ZH, LABEL_ADD_TO_PLAYLIST_EN),
            Self::Download => locale.pick(LABEL_DOWNLOAD_ZH, LABEL_DOWNLOAD_EN),
            Self::EditTags => locale.pick(LABEL_EDIT_TAGS_ZH, LABEL_EDIT_TAGS_EN),
            Self::ShowInExplorer => {
                locale.pick(LABEL_SHOW_IN_EXPLORER_ZH, LABEL_SHOW_IN_EXPLORER_EN)
            }
            Self::RemoveFromLibrary => {
                locale.pick(LABEL_REMOVE_FROM_LIBRARY_ZH, LABEL_REMOVE_FROM_LIBRARY_EN)
            }
            Self::RemoveFromPlaylist => {
                locale.pick(LABEL_REMOVE_FROM_PLAYLIST_ZH, LABEL_REMOVE_FROM_PLAYLIST_EN)
            }
            Self::DeleteFromDisk => {
                locale.pick(LABEL_DELETE_FROM_DISK_ZH, LABEL_DELETE_FROM_DISK_EN)
            }
        }
    }

    /// Evaluates the original QML `enabled` predicate (`SongContextMenu.qml:19-33`).
    pub const fn qml_enabled(self, flags: SongTrackFlags) -> bool {
        let is_local = flags.is_local();
        let is_radio = flags.is_radio_item();
        match self {
            Self::PlayNow
            | Self::PlayNext
            | Self::Favorite
            | Self::AddToQueue
            | Self::RemoveFromLibrary
            | Self::RemoveFromPlaylist => true,
            Self::AddToPlaylist => !is_radio,
            Self::Download => !is_local && !is_radio,
            Self::EditTags | Self::ShowInExplorer | Self::DeleteFromDisk => is_local,
        }
    }

    const fn fallback_disabled_reason(self, locale: SongContextLocale) -> &'static str {
        match self {
            Self::PlayNow | Self::PlayNext | Self::AddToQueue => {
                locale.pick("当前未启用播放操作", "Playback action is unavailable")
            }
            Self::Favorite => locale.pick("当前未启用收藏操作", "Favorite action is unavailable"),
            Self::AddToPlaylist => {
                locale.pick("当前未启用添加到歌单", "Add to playlist is unavailable")
            }
            Self::Download => locale.pick("当前未启用下载操作", "Download action is unavailable"),
            Self::EditTags => locale.pick("当前未启用编辑信息", "Edit information is unavailable"),
            Self::ShowInExplorer => locale.pick(
                "当前未启用资源管理器定位",
                "Show in Explorer is unavailable",
            ),
            Self::RemoveFromLibrary => locale.pick(
                "当前未启用从资料库移除",
                "Remove from library is unavailable",
            ),
            Self::RemoveFromPlaylist => locale.pick(
                "当前未启用从歌单移除",
                "Remove from playlist is unavailable",
            ),
            Self::DeleteFromDisk => {
                locale.pick("当前未启用从磁盘删除", "Delete from disk is unavailable")
            }
        }
    }

    const fn qml_disabled_reason(
        self,
        flags: SongTrackFlags,
        locale: SongContextLocale,
    ) -> &'static str {
        match self {
            Self::AddToPlaylist if flags.is_radio_item() => {
                locale.pick(REASON_RADIO_NO_PLAYLIST_ZH, REASON_RADIO_NO_PLAYLIST_EN)
            }
            Self::Download if flags.is_local() => {
                locale.pick(REASON_LOCAL_NO_DOWNLOAD_ZH, REASON_LOCAL_NO_DOWNLOAD_EN)
            }
            Self::Download if flags.is_radio_item() => {
                locale.pick(REASON_RADIO_NO_DOWNLOAD_ZH, REASON_RADIO_NO_DOWNLOAD_EN)
            }
            Self::EditTags => locale.pick(REASON_ONLY_LOCAL_EDIT_ZH, REASON_ONLY_LOCAL_EDIT_EN),
            Self::ShowInExplorer => {
                locale.pick(REASON_ONLY_LOCAL_EXPLORER_ZH, REASON_ONLY_LOCAL_EXPLORER_EN)
            }
            Self::DeleteFromDisk => {
                locale.pick(REASON_ONLY_LOCAL_DELETE_ZH, REASON_ONLY_LOCAL_DELETE_EN)
            }
            _ => self.fallback_disabled_reason(locale),
        }
    }
}

/// Returns the exact 10 menu commands in original ListenFree order.
pub const fn resolve_commands(playlist_mode: bool) -> [SongContextCommand; MENU_ITEM_COUNT] {
    [
        SongContextCommand::PlayNow,
        SongContextCommand::PlayNext,
        SongContextCommand::Favorite,
        SongContextCommand::AddToQueue,
        SongContextCommand::AddToPlaylist,
        SongContextCommand::Download,
        SongContextCommand::EditTags,
        SongContextCommand::ShowInExplorer,
        if playlist_mode {
            SongContextCommand::RemoveFromPlaylist
        } else {
            SongContextCommand::RemoveFromLibrary
        },
        SongContextCommand::DeleteFromDisk,
    ]
}

// ---------------------------------------------------------------------------
// Per-action capability gating (fail-closed by default)
// ---------------------------------------------------------------------------

/// Host-declared execution availability for a single command.
///
/// Defaults to disabled (fail-closed): UI state never grants authorization for
/// playback, download, editing, removal, or disk deletion on its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionCapability {
    /// Host permits emitting a controlled intent (still subject to QML rules,
    /// open state, target validity, and generation match).
    Enabled,
    /// Command stays visible in place but disabled with an explicit reason.
    Disabled { reason: Option<String> },
}

impl Default for ActionCapability {
    fn default() -> Self {
        Self::Disabled { reason: None }
    }
}

impl ActionCapability {
    pub const fn enabled() -> Self {
        Self::Enabled
    }

    pub const fn disabled() -> Self {
        Self::Disabled { reason: None }
    }

    pub fn disabled_with_reason(reason: impl Into<String>) -> Self {
        let trimmed = reason.into().trim().to_string();
        Self::Disabled {
            reason: (!trimmed.is_empty()).then_some(trimmed),
        }
    }

    #[inline]
    pub const fn is_enabled(&self) -> bool {
        matches!(self, Self::Enabled)
    }
}

/// Per-action capabilities injected by the host. All fields default to disabled.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SongContextCapabilities {
    pub play_now: ActionCapability,
    pub play_next: ActionCapability,
    pub favorite: ActionCapability,
    pub add_to_queue: ActionCapability,
    pub add_to_playlist: ActionCapability,
    pub download: ActionCapability,
    pub edit_tags: ActionCapability,
    pub show_in_explorer: ActionCapability,
    pub remove_from_library: ActionCapability,
    pub remove_from_playlist: ActionCapability,
    pub delete_from_disk: ActionCapability,
}

impl SongContextCapabilities {
    pub fn all_disabled() -> Self {
        Self::default()
    }

    /// Preset for public metadata catalog views where no authorized backend
    /// action is wired yet (`online_catalog.rs`).
    pub fn online_metadata_only(locale: SongContextLocale) -> Self {
        let reason = locale.pick(REASON_METADATA_ONLY_ZH, REASON_METADATA_ONLY_EN);
        let cap = || ActionCapability::disabled_with_reason(reason);
        Self {
            play_now: cap(),
            play_next: cap(),
            favorite: cap(),
            add_to_queue: cap(),
            add_to_playlist: cap(),
            download: cap(),
            edit_tags: cap(),
            show_in_explorer: cap(),
            remove_from_library: cap(),
            remove_from_playlist: cap(),
            delete_from_disk: cap(),
        }
    }

    /// Explicit opt-in enabling every intent slot; QML track-type conditions
    /// still apply and `delete_from_disk` still requires host confirmation.
    pub fn all_enabled() -> Self {
        Self {
            play_now: ActionCapability::Enabled,
            play_next: ActionCapability::Enabled,
            favorite: ActionCapability::Enabled,
            add_to_queue: ActionCapability::Enabled,
            add_to_playlist: ActionCapability::Enabled,
            download: ActionCapability::Enabled,
            edit_tags: ActionCapability::Enabled,
            show_in_explorer: ActionCapability::Enabled,
            remove_from_library: ActionCapability::Enabled,
            remove_from_playlist: ActionCapability::Enabled,
            delete_from_disk: ActionCapability::Enabled,
        }
    }

    pub const fn get(&self, command: SongContextCommand) -> &ActionCapability {
        match command {
            SongContextCommand::PlayNow => &self.play_now,
            SongContextCommand::PlayNext => &self.play_next,
            SongContextCommand::Favorite => &self.favorite,
            SongContextCommand::AddToQueue => &self.add_to_queue,
            SongContextCommand::AddToPlaylist => &self.add_to_playlist,
            SongContextCommand::Download => &self.download,
            SongContextCommand::EditTags => &self.edit_tags,
            SongContextCommand::ShowInExplorer => &self.show_in_explorer,
            SongContextCommand::RemoveFromLibrary => &self.remove_from_library,
            SongContextCommand::RemoveFromPlaylist => &self.remove_from_playlist,
            SongContextCommand::DeleteFromDisk => &self.delete_from_disk,
        }
    }
}

// ---------------------------------------------------------------------------
// Immutable snapshot, resolved items, and controlled events
// ---------------------------------------------------------------------------

/// Immutable snapshot supplied to `ListenFreeSongContextMenu`.
#[derive(Clone, Debug, PartialEq)]
pub struct SongContextSnapshot {
    /// Dataset/list generation; must match `target.generation` to open or emit.
    pub generation: u64,
    /// Optional host open-request sequence allowing explicit reopen of the exact
    /// same `(generation, target, anchor)` without toggling `opened: false`.
    pub request_id: u64,
    pub opened: bool,
    pub anchor: Option<MenuPoint>,
    pub viewport: Option<MenuViewport>,
    pub target: Option<SongContextTarget>,
    pub playlist_mode: bool,
    pub capabilities: SongContextCapabilities,
    pub locale: SongContextLocale,
    pub theme: SongContextTheme,
    pub motion: MenuMotionConfig,
    /// Whether pressing outside the popup returns focus to the invoking row/host.
    pub return_focus_on_outside_click: bool,
}

impl Default for SongContextSnapshot {
    fn default() -> Self {
        Self {
            generation: 0,
            request_id: 0,
            opened: false,
            anchor: None,
            viewport: None,
            target: None,
            playlist_mode: false,
            capabilities: SongContextCapabilities::all_disabled(),
            locale: SongContextLocale::default(),
            theme: SongContextTheme::default(),
            motion: MenuMotionConfig::default(),
            return_focus_on_outside_click: true,
        }
    }
}

/// Fully resolved display & gate state for a single row in the 10-item menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedMenuItem {
    pub index: usize,
    pub command: SongContextCommand,
    pub label: &'static str,
    pub separator_before: bool,
    pub destructive: bool,
    pub qml_enabled: bool,
    pub capability_enabled: bool,
    pub enabled: bool,
    /// Guaranteed `Some(...)` whenever `enabled == false`.
    pub disabled_reason: Option<String>,
}

/// Reason an open menu closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DismissReason {
    Escape,
    OutsideClick,
    ExplicitClose,
    ContextInvalidated,
}

/// Rejection reason returned by imperative [`SongContextModel::open_at`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenRejectedReason {
    InvalidTarget,
    StaleGeneration,
}

/// Controlled events emitted upward to the host (never performs side effects).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SongContextEvent {
    CommandRequested {
        command: SongContextCommand,
        context: SongContextTarget,
        destructive: bool,
        requires_host_confirmation: bool,
        open_token: u64,
    },
    Dismissed {
        context: SongContextTarget,
        reason: DismissReason,
        return_focus: bool,
        open_token: u64,
    },
}

/// Outcome returned by [`SongContextModel::sync_snapshot`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnapshotSyncOutcome {
    pub opened: bool,
    pub reopened: bool,
    pub closed_reason: Option<DismissReason>,
    pub updated_in_place: bool,
    pub rejected_stale_target: bool,
}

/// Resolves all 10 original menu entries with QML-first gating and explicit reasons.
pub fn resolve_menu_items(
    target: Option<&SongContextTarget>,
    playlist_mode: bool,
    capabilities: &SongContextCapabilities,
    locale: SongContextLocale,
) -> [ResolvedMenuItem; MENU_ITEM_COUNT] {
    let commands = resolve_commands(playlist_mode);
    std::array::from_fn(|index| {
        let command = commands[index];
        let label = command.label(locale);
        let separator_before = DEFAULT_SEPARATORS[index];
        let destructive = command.is_destructive();
        let cap = capabilities.get(command);
        let capability_enabled = cap.is_enabled();

        let (qml_enabled, enabled, disabled_reason) = match target {
            None => (
                false,
                false,
                Some(
                    locale
                        .pick(REASON_NO_TRACK_ZH, REASON_NO_TRACK_EN)
                        .to_string(),
                ),
            ),
            Some(t) if !t.is_valid() => (
                false,
                false,
                Some(
                    locale
                        .pick(REASON_INVALID_IDENTITY_ZH, REASON_INVALID_IDENTITY_EN)
                        .to_string(),
                ),
            ),
            Some(t) => {
                let qml_ok = command.qml_enabled(t.flags);
                if !qml_ok {
                    (
                        false,
                        false,
                        Some(command.qml_disabled_reason(t.flags, locale).to_string()),
                    )
                } else {
                    match cap {
                        ActionCapability::Enabled => (true, true, None),
                        ActionCapability::Disabled { reason } => {
                            let resolved = reason
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned)
                                .unwrap_or_else(|| {
                                    command.fallback_disabled_reason(locale).to_string()
                                });
                            (true, false, Some(resolved))
                        }
                    }
                }
            }
        };

        ResolvedMenuItem {
            index,
            command,
            label,
            separator_before,
            destructive,
            qml_enabled,
            capability_enabled,
            enabled,
            disabled_reason,
        }
    })
}

/// Identifies an unacknowledged host open snapshot so local dismiss/activate
/// cannot be spuriously reopened by a theme/capability push with the same request.
#[derive(Clone, Debug, PartialEq)]
struct OpenRequestKey {
    generation: u64,
    request_id: u64,
    target: SongContextTarget,
    anchor: MenuPoint,
}

impl OpenRequestKey {
    fn from_snapshot(snap: &SongContextSnapshot) -> Option<Self> {
        if !snap.opened {
            return None;
        }
        let target = snap.target.clone()?;
        let anchor = snap.anchor.unwrap_or_default().sanitized();
        Some(Self {
            generation: snap.generation,
            request_id: snap.request_id,
            target,
            anchor,
        })
    }
}

/// Pure controlled state machine backing `ListenFreeSongContextMenu`.
pub struct SongContextModel {
    snapshot: Arc<SongContextSnapshot>,
    items: [ResolvedMenuItem; MENU_ITEM_COUNT],
    open_token: u64,
    opened: bool,
    active_target: Option<SongContextTarget>,
    active_anchor: Option<MenuPoint>,
    suppressed_open: Option<OpenRequestKey>,
    highlighted_index: Option<usize>,
    hovered_index: Option<usize>,
    scroll_y: f32,
    pending_scroll_sync: Option<f32>,
    pending_focus_menu: bool,
    pending_return_focus: bool,
    opacity: OpacityTransition,
}

impl SongContextModel {
    pub fn new(snapshot: Arc<SongContextSnapshot>) -> Self {
        Self::new_at(snapshot, 0.0)
    }

    pub fn new_at(snapshot: Arc<SongContextSnapshot>, now_ms: f64) -> Self {
        let valid_open = snapshot.opened
            && snapshot
                .target
                .as_ref()
                .is_some_and(|t| t.is_valid() && t.generation == snapshot.generation);

        let active_target = if valid_open {
            snapshot.target.clone()
        } else {
            None
        };
        let active_anchor = valid_open.then(|| snapshot.anchor.unwrap_or_default().sanitized());
        let items = resolve_menu_items(
            active_target.as_ref(),
            snapshot.playlist_mode,
            &snapshot.capabilities,
            snapshot.locale,
        );
        let mut opacity = OpacityTransition::closed();
        if valid_open {
            let dur = layout::effective_duration_ms(ENTER_DURATION_BASE_MS, snapshot.motion);
            opacity.restart_enter(dur, now_ms);
        }

        Self {
            snapshot,
            items,
            open_token: u64::from(valid_open),
            opened: valid_open,
            active_target,
            active_anchor,
            suppressed_open: None,
            highlighted_index: None,
            hovered_index: None,
            scroll_y: 0.0,
            pending_scroll_sync: valid_open.then_some(0.0),
            pending_focus_menu: valid_open,
            pending_return_focus: false,
            opacity,
        }
    }

    #[inline]
    pub fn snapshot(&self) -> &Arc<SongContextSnapshot> {
        &self.snapshot
    }

    #[inline]
    pub fn items(&self) -> &[ResolvedMenuItem; MENU_ITEM_COUNT] {
        &self.items
    }

    #[inline]
    pub const fn is_open(&self) -> bool {
        self.opened
    }

    #[inline]
    pub const fn open_token(&self) -> u64 {
        self.open_token
    }

    #[inline]
    pub fn active_target(&self) -> Option<&SongContextTarget> {
        self.active_target.as_ref()
    }

    #[inline]
    pub const fn active_anchor(&self) -> Option<MenuPoint> {
        self.active_anchor
    }

    #[inline]
    pub const fn highlighted_index(&self) -> Option<usize> {
        self.highlighted_index
    }

    #[inline]
    pub const fn hovered_index(&self) -> Option<usize> {
        self.hovered_index
    }

    #[inline]
    pub const fn scroll_y(&self) -> f32 {
        self.scroll_y
    }

    #[inline]
    pub fn enabled_count(&self) -> usize {
        self.items.iter().filter(|it| it.enabled).count()
    }

    #[inline]
    pub fn has_any_enabled(&self) -> bool {
        self.items.iter().any(|it| it.enabled)
    }

    #[inline]
    pub fn is_visible(&self) -> bool {
        self.opacity.is_visible(self.opened)
    }

    #[inline]
    pub const fn current_opacity(&self) -> f32 {
        self.opacity.current()
    }

    #[inline]
    pub const fn is_animating(&self) -> bool {
        self.opacity.is_active()
    }

    #[inline]
    pub fn take_pending_focus_menu(&mut self) -> bool {
        std::mem::take(&mut self.pending_focus_menu)
    }

    #[inline]
    pub fn take_pending_return_focus(&mut self) -> bool {
        std::mem::take(&mut self.pending_return_focus)
    }

    #[inline]
    pub fn take_pending_scroll_sync(&mut self) -> Option<f32> {
        self.pending_scroll_sync.take()
    }

    /// Synchronizes an updated immutable snapshot with full reopen and generation checks.
    pub fn sync_snapshot(
        &mut self,
        next: Arc<SongContextSnapshot>,
        now_ms: f64,
    ) -> SnapshotSyncOutcome {
        let mut outcome = SnapshotSyncOutcome::default();
        let prev_gen = self.snapshot.generation;
        let prev_playlist_mode = self.snapshot.playlist_mode;
        let prev_request_id = self.snapshot.request_id;
        let prev_opened = self.opened;

        if !next.opened {
            self.suppressed_open = None;
            let closed_reason = if prev_opened {
                self.close_internal(
                    if next.generation != prev_gen {
                        DismissReason::ContextInvalidated
                    } else {
                        DismissReason::ExplicitClose
                    },
                    next.motion,
                    true,
                    now_ms,
                );
                Some(if next.generation != prev_gen {
                    DismissReason::ContextInvalidated
                } else {
                    DismissReason::ExplicitClose
                })
            } else {
                None
            };
            self.snapshot = next;
            if !self.opacity.is_active() && !self.opened {
                self.active_target = None;
                self.active_anchor = None;
                self.items = resolve_menu_items(
                    None,
                    self.snapshot.playlist_mode,
                    &self.snapshot.capabilities,
                    self.snapshot.locale,
                );
            }
            outcome.closed_reason = closed_reason;
            return outcome;
        }

        // `next.opened == true`: verify target identity and generation strictly.
        let incoming_key = OpenRequestKey::from_snapshot(&next);
        if self.suppressed_open.is_some() && self.suppressed_open == incoming_key {
            // Host pushed a theme/locale/capability update before handling our deferred dismiss.
            self.snapshot = next;
            return outcome;
        }
        // Any distinct open request clears the old suppression marker.
        self.suppressed_open = None;

        let valid_target = next
            .target
            .as_ref()
            .filter(|t| t.is_valid() && t.generation == next.generation);
        let Some(target) = valid_target.cloned() else {
            outcome.rejected_stale_target = true;
            if prev_opened {
                self.close_internal(DismissReason::ContextInvalidated, next.motion, true, now_ms);
                outcome.closed_reason = Some(DismissReason::ContextInvalidated);
            }
            self.snapshot = next;
            return outcome;
        };

        let anchor = next.anchor.unwrap_or_default().sanitized();
        let needs_reopen = prev_opened
            && (prev_gen != next.generation
                || prev_playlist_mode != next.playlist_mode
                || prev_request_id != next.request_id
                || self.active_target.as_ref() != Some(&target)
                || self.active_anchor != Some(anchor));

        if !prev_opened || needs_reopen {
            self.open_token = self.open_token.wrapping_add(1).max(1);
            self.opened = true;
            self.active_target = Some(target);
            self.active_anchor = Some(anchor);
            self.highlighted_index = None;
            self.hovered_index = None;
            self.scroll_y = 0.0;
            self.pending_scroll_sync = Some(0.0);
            self.pending_focus_menu = true;
            self.pending_return_focus = false;
            let enter_ms = layout::effective_duration_ms(ENTER_DURATION_BASE_MS, next.motion);
            self.opacity.restart_enter(enter_ms, now_ms);
            self.snapshot = next;
            self.items = resolve_menu_items(
                self.active_target.as_ref(),
                self.snapshot.playlist_mode,
                &self.snapshot.capabilities,
                self.snapshot.locale,
            );
            outcome.opened = !prev_opened;
            outcome.reopened = needs_reopen;
        } else {
            self.snapshot = next;
            self.items = resolve_menu_items(
                self.active_target.as_ref(),
                self.snapshot.playlist_mode,
                &self.snapshot.capabilities,
                self.snapshot.locale,
            );
            if let Some(idx) = self.highlighted_index
                && !self.items[idx].enabled
            {
                self.highlighted_index = None;
            }
            if let Some(idx) = self.hovered_index
                && !self.items[idx].enabled
            {
                self.hovered_index = None;
            }
            outcome.updated_in_place = true;
        }

        outcome
    }

    /// Imperatively opens or reopens the menu against the current snapshot generation.
    pub fn open_at(
        &mut self,
        anchor: MenuPoint,
        target: SongContextTarget,
        now_ms: f64,
    ) -> Result<u64, OpenRejectedReason> {
        if !target.is_valid() {
            return Err(OpenRejectedReason::InvalidTarget);
        }
        if target.generation != self.snapshot.generation {
            return Err(OpenRejectedReason::StaleGeneration);
        }
        self.suppressed_open = None;
        let sanitized_anchor = anchor.sanitized();
        self.open_token = self.open_token.wrapping_add(1).max(1);
        self.opened = true;
        self.active_target = Some(target);
        self.active_anchor = Some(sanitized_anchor);
        self.highlighted_index = None;
        self.hovered_index = None;
        self.scroll_y = 0.0;
        self.pending_scroll_sync = Some(0.0);
        self.pending_focus_menu = true;
        self.pending_return_focus = false;
        let enter_ms = layout::effective_duration_ms(ENTER_DURATION_BASE_MS, self.snapshot.motion);
        self.opacity.restart_enter(enter_ms, now_ms);
        self.items = resolve_menu_items(
            self.active_target.as_ref(),
            self.snapshot.playlist_mode,
            &self.snapshot.capabilities,
            self.snapshot.locale,
        );
        Ok(self.open_token)
    }

    /// Closes an open menu once and returns a [`SongContextEvent::Dismissed`] event.
    pub fn dismiss(&mut self, reason: DismissReason, now_ms: f64) -> Option<SongContextEvent> {
        if !self.opened {
            return None;
        }
        let context = self.active_target.clone()?;
        let open_token = self.open_token;
        let return_focus = match reason {
            DismissReason::OutsideClick => self.snapshot.return_focus_on_outside_click,
            DismissReason::Escape
            | DismissReason::ExplicitClose
            | DismissReason::ContextInvalidated => true,
        };
        self.suppressed_open = OpenRequestKey::from_snapshot(&self.snapshot);
        self.close_internal(reason, self.snapshot.motion, return_focus, now_ms);
        Some(SongContextEvent::Dismissed {
            context,
            reason,
            return_focus,
            open_token,
        })
    }

    fn close_internal(
        &mut self,
        _reason: DismissReason,
        motion: MenuMotionConfig,
        return_focus: bool,
        now_ms: f64,
    ) {
        self.opened = false;
        self.highlighted_index = None;
        self.hovered_index = None;
        self.pending_focus_menu = false;
        self.pending_return_focus = return_focus;
        let exit_ms = layout::effective_duration_ms(EXIT_DURATION_BASE_MS, motion);
        self.opacity.start_to(0.0, exit_ms, now_ms);
    }

    /// Validates all open/token/target/generation/slot/capability gates before
    /// emitting a controlled [`SongContextEvent::CommandRequested`] intent.
    ///
    /// Never emits a separate `Dismissed` event (matches `ContextMenu.qml:178-184`).
    pub fn activate_command(
        &mut self,
        index: usize,
        command: SongContextCommand,
        expected_target: &SongContextTarget,
        expected_open_token: u64,
        now_ms: f64,
    ) -> Option<SongContextEvent> {
        if !self.opened || expected_open_token != self.open_token {
            return None;
        }
        let active = self.active_target.as_ref()?;
        if !active.is_valid()
            || active != expected_target
            || active.generation != self.snapshot.generation
        {
            return None;
        }
        let item = self.items.get(index)?;
        if item.command != command || !item.enabled {
            return None;
        }

        let context = active.clone();
        let token = self.open_token;
        self.suppressed_open = OpenRequestKey::from_snapshot(&self.snapshot);
        self.close_internal(
            DismissReason::ExplicitClose,
            self.snapshot.motion,
            true,
            now_ms,
        );
        Some(SongContextEvent::CommandRequested {
            command,
            context,
            destructive: command.is_destructive(),
            requires_host_confirmation: command.requires_host_confirmation(),
            open_token: token,
        })
    }

    /// Activates the currently highlighted enabled item (for `Enter` / `Space`).
    pub fn activate_highlighted(&mut self, now_ms: f64) -> Option<SongContextEvent> {
        let idx = self.highlighted_index?;
        let command = self.items.get(idx)?.command;
        let target = self.active_target.clone()?;
        self.activate_command(idx, command, &target, self.open_token, now_ms)
    }

    /// Moves keyboard highlight across enabled items, skipping disabled entries.
    /// Returns `None` when the menu is closed or has zero enabled commands.
    pub fn move_highlight(
        &mut self,
        delta: i32,
        menu_layout: &SongContextMenuLayout,
    ) -> Option<usize> {
        if !self.opened {
            return None;
        }
        let enabled_indices: Vec<usize> = self
            .items
            .iter()
            .filter_map(|it| it.enabled.then_some(it.index))
            .collect();
        if enabled_indices.is_empty() {
            self.highlighted_index = None;
            return None;
        }
        let next_idx = match self
            .highlighted_index
            .and_then(|cur| enabled_indices.iter().position(|&idx| idx == cur))
        {
            None if delta < 0 => *enabled_indices.last()?,
            None => *enabled_indices.first()?,
            Some(pos) => {
                let len = enabled_indices.len() as isize;
                let step = if delta < 0 { -1 } else { 1 };
                let wrapped = (pos as isize + step).rem_euclid(len) as usize;
                enabled_indices[wrapped]
            }
        };
        self.apply_highlight(next_idx, menu_layout);
        Some(next_idx)
    }

    /// Jumps keyboard highlight to the first (`Home`) or last (`End`) enabled item.
    pub fn select_edge_highlight(
        &mut self,
        first: bool,
        menu_layout: &SongContextMenuLayout,
    ) -> Option<usize> {
        if !self.opened {
            return None;
        }
        let next_idx = if first {
            self.items.iter().find(|it| it.enabled).map(|it| it.index)
        } else {
            self.items
                .iter()
                .rev()
                .find(|it| it.enabled)
                .map(|it| it.index)
        };
        let Some(idx) = next_idx else {
            self.highlighted_index = None;
            return None;
        };
        self.apply_highlight(idx, menu_layout);
        Some(idx)
    }

    fn apply_highlight(&mut self, index: usize, menu_layout: &SongContextMenuLayout) {
        self.highlighted_index = Some(index);
        if let Some(slot) = menu_layout.items.get(index) {
            let next_scroll = layout::ensure_item_visible(
                self.scroll_y,
                slot,
                menu_layout.inner_viewport.height,
                menu_layout.max_scroll_y,
            );
            if (next_scroll - self.scroll_y).abs() > 0.01 {
                self.scroll_y = next_scroll;
                self.pending_scroll_sync = Some(next_scroll);
            }
        }
    }

    /// Updates pointer hover state (ignored for closed menus or disabled rows).
    pub fn set_hovered(&mut self, index: Option<usize>) {
        match index {
            Some(idx) if self.opened && self.items.get(idx).is_some_and(|it| it.enabled) => {
                self.hovered_index = Some(idx);
                self.highlighted_index = Some(idx);
            }
            Some(_) => {
                // Disabled rows never take hover/highlight state (`ContextMenu.qml:154`).
                self.hovered_index = None;
            }
            None => {
                self.hovered_index = None;
            }
        }
    }

    pub fn set_scroll_y(&mut self, raw_y: f32, max_scroll_y: f32) {
        self.scroll_y = layout::clamp_scroll_y(raw_y, max_scroll_y);
    }

    /// Computes layout for the current anchor and viewport dimensions.
    pub fn compute_layout(&self, fallback_viewport: MenuViewport) -> SongContextMenuLayout {
        let anchor = self.active_anchor.unwrap_or_default();
        let vp = self.snapshot.viewport.unwrap_or(fallback_viewport);
        layout::compute_menu_layout(anchor.x, anchor.y, vp.width, vp.height, DEFAULT_SEPARATORS)
    }

    /// Applies an external reduced-motion override (e.g. OS accessibility flag)
    /// without mutating the caller's immutable snapshot.
    pub fn tick_with_reduced_motion(
        &mut self,
        now_ms: f64,
        host_reduced_motion: bool,
    ) -> (f32, bool) {
        if (self.snapshot.motion.reduced_motion || host_reduced_motion) && self.opacity.is_active()
        {
            self.opacity.snap(self.opacity.target());
            return (self.opacity.current(), false);
        }
        let val = self.opacity.tick(now_ms);
        (val, self.opacity.is_active())
    }

    pub fn tick(&mut self, now_ms: f64) -> (f32, bool) {
        self.tick_with_reduced_motion(now_ms, false)
    }
}
