//! Controlled state model, structured identities, localized copy, navigation
//! scroll clamping, podcast return memory, sparse interaction animators, and
//! strict event validation for ListenFree's original `RadioPage.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/RadioPage.qml` (lines 1-198)
//! - `music_player_desktop/AppShell.qml` (lines 894, 1253, 1862-1867, 1920-1937)
//! - `music_player_desktop/components/SegmentedTabBar.qml` (lines 1-93)
//! - `music_player_desktop/components/SongRow.qml` (lines 31-149)
//! - `music_player_desktop/components/ScrollPosition.qml` (lines 11-50)
//! - `src/qmlbridge/radio_service.h` / `radio_service.cpp`
//! - `src/online/radio_catalog.h` / `radio_catalog.cpp`
//! - `music_player_desktop/translations/en_US.json`
//!
//! Zero GPUI or external crate dependencies so this module compiles and tests
//! standalone under `rustc --edition=2024 --test -D warnings`.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use super::layout::{
    self, ColorAnimator, EasingKind, FILTER_MAX_CHARS, MODE_TAB_COLOR_DURATION_MS,
    MODE_TAB_SLIDE_DURATION_MS, MOTION_SCALE_BRIGHT, MOTION_SCALE_ELEGANT, ROUND_BTN_HOVER_SCALE,
    ROUND_BTN_PRESS_SCALE, ROUND_BTN_SCALE_MS, RadioPageLayout, RadioPalette,
    SOURCE_COLOR_DURATION_MS, SOURCE_SLOT_COUNT, SOURCE_SLOT_WEIGHT_IDLE,
    SOURCE_SLOT_WEIGHT_SELECTED, SOURCE_WEIGHT_DURATION_MS, ScalarAnimator, UI_BTN_COLOR_MS,
    UI_BTN_PRESS_SCALE, UI_BTN_SCALE_MS,
};

// ---------------------------------------------------------------------------
// Text sanitization & formatting
// ---------------------------------------------------------------------------

/// Strips control characters and collapses whitespace for single-line labels.
pub fn sanitize_single_line_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut pending_space = false;
    for ch in input.chars() {
        if ch.is_control() || ch.is_whitespace() {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(ch);
    }
    out
}

/// Trims and bounds filter queries to `radio_service.cpp:54` (`trimmed().left(160)`).
pub fn normalize_filter_text(raw: &str) -> String {
    sanitize_single_line_text(raw)
        .chars()
        .take(FILTER_MAX_CHARS)
        .collect()
}

/// `SongRow.qml:135`: `m:ss` duration formatting, preferring explicit host text.
pub fn format_duration(duration_ms: Option<u64>, duration_text: Option<&str>) -> String {
    if let Some(raw) = duration_text {
        let cleaned = sanitize_single_line_text(raw);
        if !cleaned.is_empty() {
            return cleaned;
        }
    }
    let total_secs = duration_ms.unwrap_or(0) / 1000;
    format!("{}:{:02}", total_secs / 60, total_secs % 60)
}

// ---------------------------------------------------------------------------
// Localization (`RadioPage.qml`, `SongRow.qml`, `translations/en_US.json`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RadioLocale {
    #[default]
    Chinese,
    English,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RadioCopy {
    pub provider_names: [&'static str; SOURCE_SLOT_COUNT],
    pub provider_descriptions: [&'static str; SOURCE_SLOT_COUNT],
    pub title_favorites: &'static str,
    pub title_podcasts: &'static str,
    pub title_broadcast: &'static str,
    pub mode_tabs: [&'static str; 2],
    pub favorites_button: &'static str,
    pub refresh_tooltip: &'static str,
    pub back_tooltip: &'static str,
    pub status_loading: &'static str,
    pub status_select_program: &'static str,
    pub status_open_podcast: &'static str,
    pub status_listen_station: &'static str,
    pub default_station_subtitle: &'static str,
    pub default_codec_live: &'static str,
    pub currently_listening_prefix: &'static str,
    pub prev_page: &'static str,
    pub next_page: &'static str,
    pub empty_error: &'static str,
    pub empty_favorites: &'static str,
    pub empty_default: &'static str,
    pub unknown_track: &'static str,
    pub unknown_artist: &'static str,
    pub unknown_album: &'static str,
    pub play_now_tooltip: &'static str,
    pub favorite_tooltip: &'static str,
    pub unfavorite_tooltip: &'static str,
    pub play_next_tooltip: &'static str,
}

pub const COPY_ZH: RadioCopy = RadioCopy {
    provider_names: ["Icecast", "Radio Browser", "网易云"],
    provider_descriptions: [
        "探索全球独立广播",
        "按地区寻找喜欢的声音",
        "实时广播与播客节目",
    ],
    title_favorites: "收藏的电台",
    title_podcasts: "播客精选",
    title_broadcast: "正在广播",
    mode_tabs: ["广播", "播客"],
    favorites_button: "收藏",
    refresh_tooltip: "刷新",
    back_tooltip: "返回",
    status_loading: "正在加载电台…",
    status_select_program: "选择节目开始播放",
    status_open_podcast: "打开播客浏览节目",
    status_listen_station: "点击收听，收藏喜欢的声音",
    default_station_subtitle: "网络广播",
    default_codec_live: "直播",
    currently_listening_prefix: "正在收听 · ",
    prev_page: "上一页",
    next_page: "下一页",
    empty_error: "暂时无法加载，点击右上角重试",
    empty_favorites: "点击电台旁的爱心，将它收藏在这里",
    empty_default: "没有找到电台，换个关键词试试",
    unknown_track: "未知歌曲",
    unknown_artist: "未知艺术家",
    unknown_album: "未知专辑",
    play_now_tooltip: "立即播放",
    favorite_tooltip: "收藏",
    unfavorite_tooltip: "取消收藏",
    play_next_tooltip: "下一首播放",
};

pub const COPY_EN: RadioCopy = RadioCopy {
    provider_names: ["Icecast", "Radio Browser", "NetEase"],
    provider_descriptions: [
        "Explore independent stations worldwide",
        "Find sounds you love by region",
        "Live broadcasts and podcasts",
    ],
    title_favorites: "Favorite Radio",
    title_podcasts: "Featured Podcasts",
    title_broadcast: "On Air",
    mode_tabs: ["Radio", "Podcast"],
    favorites_button: "Favorite",
    refresh_tooltip: "Refresh",
    back_tooltip: "Back",
    status_loading: "Loading radio stations…",
    status_select_program: "Select an episode to play",
    status_open_podcast: "Open a podcast to browse episodes",
    status_listen_station: "Click to listen and save favorites",
    default_station_subtitle: "Internet radio",
    default_codec_live: "Live",
    currently_listening_prefix: "Now playing · ",
    prev_page: "Previous",
    next_page: "Next",
    empty_error: "Unable to load. Click retry at top right.",
    empty_favorites: "Click the heart next to a station to save it here",
    empty_default: "No stations found. Try another keyword.",
    unknown_track: "Unknown track",
    unknown_artist: "Unknown artist",
    unknown_album: "Unknown album",
    play_now_tooltip: "Play now",
    favorite_tooltip: "Favorite",
    unfavorite_tooltip: "Remove favorite",
    play_next_tooltip: "Play next",
};

impl RadioLocale {
    pub const fn copy(self) -> RadioCopy {
        match self {
            Self::Chinese => COPY_ZH,
            Self::English => COPY_EN,
        }
    }

    pub fn format_total_prefix(self, total: i64) -> String {
        match self {
            Self::Chinese => format!("共 {total} 个 · "),
            Self::English => format!("{total} total · "),
        }
    }

    pub fn format_program_count(self, count: u32) -> String {
        match self {
            Self::Chinese => format!("{count} 个节目"),
            Self::English => format!("{count} episodes"),
        }
    }
}

// ---------------------------------------------------------------------------
// Providers, modes, structured identities, opaque artwork keys
// ---------------------------------------------------------------------------

/// Fixed source slot order matching `RadioPage.qml:24`.
pub const PROVIDERS: [RadioProvider; SOURCE_SLOT_COUNT] = [
    RadioProvider::Icecast,
    RadioProvider::RadioBrowser,
    RadioProvider::Netease,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RadioProvider {
    #[default]
    Icecast,
    RadioBrowser,
    Netease,
}

impl RadioProvider {
    pub const fn slot_index(self) -> usize {
        match self {
            Self::Icecast => 0,
            Self::RadioBrowser => 1,
            Self::Netease => 2,
        }
    }

    pub const fn from_slot_index(idx: usize) -> Option<Self> {
        match idx {
            0 => Some(Self::Icecast),
            1 => Some(Self::RadioBrowser),
            2 => Some(Self::Netease),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Icecast => "icecast",
            Self::RadioBrowser => "radiobrowser",
            Self::Netease => "netease",
        }
    }

    /// Matches `radio_service.cpp:82`: `p == provider || (provider == netease && p.starts_with("netease"))`.
    pub fn matches_source_tag(self, source_tag: &str) -> bool {
        if source_tag.is_empty() {
            return true;
        }
        match self {
            Self::Netease => source_tag == "netease" || source_tag.starts_with("netease-"),
            other => source_tag == other.as_str(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RadioMode {
    #[default]
    Broadcast,
    Podcast,
}

impl RadioMode {
    pub const fn tab_index(self) -> usize {
        match self {
            Self::Broadcast => 0,
            Self::Podcast => 1,
        }
    }

    pub const fn from_tab_index(idx: usize) -> Option<Self> {
        match idx {
            0 => Some(Self::Broadcast),
            1 => Some(Self::Podcast),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Broadcast => "broadcast",
            Self::Podcast => "podcast",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RadioItemKind {
    #[default]
    Station,
    Podcast,
    Program,
}

impl RadioItemKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Station => "station",
            Self::Podcast => "podcast",
            Self::Program => "program",
        }
    }
}

/// Structured stable identity preventing cross-provider or cross-kind collisions.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RadioItemId {
    pub provider: RadioProvider,
    pub kind: RadioItemKind,
    pub id: String,
    pub podcast_id: Option<String>,
    pub source_tag: String,
}

impl RadioItemId {
    pub fn station(provider: RadioProvider, id: impl Into<String>) -> Self {
        let source_tag = match provider {
            RadioProvider::Netease => "netease-broadcast",
            other => other.as_str(),
        }
        .to_owned();
        Self {
            provider,
            kind: RadioItemKind::Station,
            id: sanitize_single_line_text(&id.into()),
            podcast_id: None,
            source_tag,
        }
    }

    pub fn podcast(id: impl Into<String>) -> Self {
        Self {
            provider: RadioProvider::Netease,
            kind: RadioItemKind::Podcast,
            id: sanitize_single_line_text(&id.into()),
            podcast_id: None,
            source_tag: "netease-podcast".to_owned(),
        }
    }

    pub fn program(podcast_id: impl Into<String>, program_id: impl Into<String>) -> Self {
        Self {
            provider: RadioProvider::Netease,
            kind: RadioItemKind::Program,
            id: sanitize_single_line_text(&program_id.into()),
            podcast_id: Some(sanitize_single_line_text(&podcast_id.into())),
            source_tag: "netease-program".to_owned(),
        }
    }

    pub fn with_source_tag(mut self, tag: impl Into<String>) -> Self {
        self.source_tag = sanitize_single_line_text(&tag.into());
        self
    }

    pub fn is_valid(&self) -> bool {
        if self.id.is_empty() {
            return false;
        }
        match (self.provider,self.kind) {
            (RadioProvider::Icecast,RadioItemKind::Station) => self.source_tag=="icecast" && self.podcast_id.is_none(),
            (RadioProvider::RadioBrowser,RadioItemKind::Station) => self.source_tag=="radiobrowser" && self.podcast_id.is_none(),
            (RadioProvider::Netease,RadioItemKind::Station) => self.source_tag=="netease-broadcast" && self.podcast_id.is_none(),
            (RadioProvider::Netease,RadioItemKind::Podcast) => self.source_tag=="netease-podcast" && self.podcast_id.is_none(),
            (RadioProvider::Netease,RadioItemKind::Program) => self.source_tag=="netease-program" && self.podcast_id.as_deref().is_some_and(|p|!p.is_empty()),
            _=>false,
        }
    }

    /// Collision-free canonical key combining provider, source tag, kind, parent podcast, and id.
    pub fn canonical_key(&self) -> String {
        let pod = self.podcast_id.as_deref().unwrap_or("");
        format!(
            "{}:{}:{}:{}:{}:{}:{}:{}",
            self.provider.as_str(),
            self.source_tag.len(), self.source_tag,
            self.kind.as_str(),
            pod.len(), pod,
            self.id.len(), self.id
        )
    }

    pub fn element_key(&self, index: usize) -> String {
        format!("lf-radio-item-{index}-{}", self.canonical_key())
    }
}

/// Opaque host artwork token; the view never parses URLs or downloads images.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RadioArtworkToken {
    pub key: String,
    pub source_pixel_size: Option<u32>,
}

impl RadioArtworkToken {
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            source_pixel_size: None,
        }
    }

    pub fn with_source_pixel_size(mut self, size: u32) -> Self {
        self.source_pixel_size = Some(size);
        self
    }

    pub fn active_key(&self) -> Option<&str> {
        let trimmed = self.key.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RadioCategory {
    pub id: String,
    pub name: String,
}

impl RadioCategory {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: sanitize_single_line_text(&id.into()),
            name: sanitize_single_line_text(&name.into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RadioPodcastHeader {
    pub id: RadioItemId,
    pub title: String,
}

impl RadioPodcastHeader {
    pub fn new(id: RadioItemId, title: impl Into<String>) -> Self {
        Self {
            id,
            title: sanitize_single_line_text(&title.into()),
        }
    }

    pub fn is_valid(&self) -> bool {
        self.id.kind == RadioItemKind::Podcast && self.id.is_valid()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RadioRow {
    pub id: RadioItemId,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub tags: String,
    pub codec: String,
    pub bitrate_kbps: u32,
    pub program_count: u32,
    pub duration_ms: Option<u64>,
    pub duration_text: Option<String>,
    pub artwork: Option<RadioArtworkToken>,
    pub is_live: bool,
    pub is_favorite: bool,
    pub available: bool,
}

impl RadioRow {
    pub fn station(id: RadioItemId, title: impl Into<String>) -> Self {
        Self {
            id,
            title: sanitize_single_line_text(&title.into()),
            artist: String::new(),
            album: String::new(),
            tags: String::new(),
            codec: String::new(),
            bitrate_kbps: 0,
            program_count: 0,
            duration_ms: Some(0),
            duration_text: None,
            artwork: None,
            is_live: true,
            is_favorite: false,
            available: true,
        }
    }

    pub fn podcast(id: RadioItemId, title: impl Into<String>, program_count: u32) -> Self {
        Self {
            id,
            title: sanitize_single_line_text(&title.into()),
            artist: String::new(),
            album: String::new(),
            tags: String::new(),
            codec: String::new(),
            bitrate_kbps: 0,
            program_count,
            duration_ms: None,
            duration_text: None,
            artwork: None,
            is_live: false,
            is_favorite: false,
            available: true,
        }
    }

    pub fn program(
        id: RadioItemId,
        title: impl Into<String>,
        duration_ms: Option<u64>,
    ) -> Self {
        Self {
            id,
            title: sanitize_single_line_text(&title.into()),
            artist: String::new(),
            album: String::new(),
            tags: String::new(),
            codec: String::new(),
            bitrate_kbps: 0,
            program_count: 0,
            duration_ms,
            duration_text: None,
            artwork: None,
            is_live: false,
            is_favorite: false,
            available: true,
        }
    }

    pub fn active_artwork_key(&self) -> Option<&str> {
        self.artwork.as_ref().and_then(RadioArtworkToken::active_key)
    }

    /// Exact subtitle rule from `RadioPage.qml:180`:
    /// `artist || tags || qsTr("网络广播")`.
    pub fn station_subtitle(&self, locale: RadioLocale) -> String {
        let artist = sanitize_single_line_text(&self.artist);
        if !artist.is_empty() {
            return artist;
        }
        let tags = sanitize_single_line_text(&self.tags);
        if !tags.is_empty() {
            return tags;
        }
        locale.copy().default_station_subtitle.to_owned()
    }

    /// Exact meta line from `RadioPage.qml:181`.
    pub fn station_meta(&self, is_current: bool, locale: RadioLocale) -> String {
        if self.id.kind == RadioItemKind::Podcast {
            return locale.format_program_count(self.program_count);
        }
        let copy = locale.copy();
        let prefix = if is_current {
            copy.currently_listening_prefix
        } else {
            ""
        };
        let codec_clean = sanitize_single_line_text(&self.codec);
        let codec = if codec_clean.is_empty() {
            copy.default_codec_live
        } else {
            codec_clean.as_str()
        };
        if self.bitrate_kbps > 0 {
            format!("{prefix}{codec} · {} kbps", self.bitrate_kbps)
        } else {
            format!("{prefix}{codec}")
        }
    }

    /// Exact subtitle line from `SongRow.qml:108` for program rows.
    pub fn program_subtitle(&self, compact: bool, locale: RadioLocale) -> String {
        let copy = locale.copy();
        let artist_clean = sanitize_single_line_text(&self.artist);
        let artist = if artist_clean.is_empty() {
            copy.unknown_artist
        } else {
            artist_clean.as_str()
        };
        let album_clean = sanitize_single_line_text(&self.album);
        if compact && !album_clean.is_empty() {
            format!("{artist} · {album_clean}")
        } else {
            artist.to_owned()
        }
    }
}

// ---------------------------------------------------------------------------
// Theme, motion, viewport, capabilities, snapshot
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RadioTheme {
    pub dark_mode: bool,
    pub canvas_dark: bool,
    pub accent_rgb: Option<u32>,
}

impl RadioTheme {
    pub fn palette(self) -> RadioPalette {
        RadioPalette::from_flags(self.dark_mode, self.canvas_dark, self.accent_rgb)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RadioMotionStyle {
    #[default]
    Elegant,
    Bright,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RadioMotion {
    pub enabled: bool,
    pub style: RadioMotionStyle,
    pub reduce_motion: bool,
}

impl Default for RadioMotion {
    fn default() -> Self {
        Self {
            enabled: true,
            style: RadioMotionStyle::Elegant,
            reduce_motion: false,
        }
    }
}

impl RadioMotionStyle {
    pub const fn scale(self) -> f32 {
        match self {
            Self::Elegant => MOTION_SCALE_ELEGANT,
            Self::Bright => MOTION_SCALE_BRIGHT,
        }
    }
}

impl RadioMotion {
    pub const fn scale(self) -> f32 {
        self.style.scale()
    }

    pub fn effective_ms(self, base_ms: f32) -> f32 {
        layout::effective_duration_ms(base_ms, self.enabled, self.reduce_motion, self.scale())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadioViewport {
    pub width: f32,
    pub height: f32,
    pub device_pixel_ratio: f32,
}

impl RadioViewport {
    pub const fn new(width: f32, height: f32, device_pixel_ratio: f32) -> Self {
        Self {
            width,
            height,
            device_pixel_ratio,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RadioCapabilities {
    pub allow_provider_select: bool,
    pub allow_mode_select: bool,
    pub allow_category_select: bool,
    pub allow_favorites_toggle: bool,
    pub allow_refresh: bool,
    pub allow_pagination: bool,
    pub allow_podcast_open: bool,
    pub allow_podcast_close: bool,
    pub allow_station_activate: bool,
    pub allow_program_activate: bool,
    pub allow_favorite: bool,
    pub allow_play_next: bool,
    pub allow_filter_change: bool,
}

impl Default for RadioCapabilities {
    fn default() -> Self {
        Self {
            allow_provider_select: true,
            allow_mode_select: true,
            allow_category_select: true,
            allow_favorites_toggle: true,
            allow_refresh: true,
            allow_pagination: true,
            allow_podcast_open: true,
            allow_podcast_close: true,
            allow_station_activate: true,
            allow_program_activate: true,
            allow_favorite: true,
            allow_play_next: true,
            allow_filter_change: true,
        }
    }
}

/// Immutable host-injected state snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct RadioSnapshot {
    pub generation: u64,
    pub provider: RadioProvider,
    pub mode: RadioMode,
    pub active_podcast: Option<RadioPodcastHeader>,
    pub filter_text: String,
    pub categories: Arc<[RadioCategory]>,
    pub selected_category: String,
    pub favorites_only: bool,
    pub favorites_revision: u64,
    pub favorite_keys: HashSet<String>,
    pub current_item_id: Option<RadioItemId>,
    pub rows: Arc<[RadioRow]>,
    pub page: u32,
    pub has_more: bool,
    pub total: Option<i64>,
    pub busy: bool,
    pub error: Option<String>,
    pub locale: RadioLocale,
    pub theme: RadioTheme,
    pub motion: RadioMotion,
    pub remember_scroll: bool,
    pub viewport: Option<RadioViewport>,
    pub capabilities: RadioCapabilities,
}

impl Default for RadioSnapshot {
    fn default() -> Self {
        Self {
            generation: 0,
            provider: RadioProvider::Icecast,
            mode: RadioMode::Broadcast,
            active_podcast: None,
            filter_text: String::new(),
            categories: Arc::from([]),
            selected_category: String::new(),
            favorites_only: false,
            favorites_revision: 0,
            favorite_keys: HashSet::new(),
            current_item_id: None,
            rows: Arc::from([]),
            page: 1,
            has_more: false,
            total: None,
            busy: false,
            error: None,
            locale: RadioLocale::Chinese,
            theme: RadioTheme::default(),
            motion: RadioMotion::default(),
            remember_scroll: true,
            viewport: None,
            capabilities: RadioCapabilities::default(),
        }
    }
}

// ---------------------------------------------------------------------------
// Events emitted to host (exact 13 variants specified in #107)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RadioEvent {
    ProviderSelected {
        provider: RadioProvider,
        filter_text: String,
        generation: u64,
    },
    ModeSelected {
        mode: RadioMode,
        generation: u64,
    },
    CategorySelected {
        category_id: String,
        generation: u64,
    },
    FavoritesToggled {
        favorites_only: bool,
        generation: u64,
    },
    Refresh {
        generation: u64,
    },
    PageRequested {
        page: u32,
        generation: u64,
    },
    PodcastOpened {
        podcast_id: RadioItemId,
        generation: u64,
    },
    PodcastClosed {
        podcast_id: RadioItemId,
        generation: u64,
    },
    StationActivated {
        station_id: RadioItemId,
        generation: u64,
    },
    ProgramActivated {
        program_id: RadioItemId,
        podcast_id: RadioItemId,
        generation: u64,
    },
    TrackFavorite {
        item_id: RadioItemId,
        next_favorite: bool,
        generation: u64,
    },
    PlayNext {
        item_id: RadioItemId,
        podcast_id: Option<RadioItemId>,
        generation: u64,
    },
    FilterChanged {
        filter_text: String,
        generation: u64,
    },
}

// ---------------------------------------------------------------------------
// Navigation state & scroll memory (`RadioPage.qml:14-18`, `ScrollPosition.qml`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RadioListKey {
    pub provider: RadioProvider,
    pub mode: RadioMode,
    pub podcast_id: Option<String>,
    pub category: String,
    pub favorites_only: bool,
    pub filter_text: String,
    pub page: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RadioNavigationState {
    pub generation: u64,
    pub key: RadioListKey,
    pub scroll_y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RadioControlKey {
    PodcastBack,
    FavoritesToggle,
    RefreshButton,
    PrevPage,
    NextPage,
    CategoryPill(usize),
}

// ---------------------------------------------------------------------------
// Controlled model
// ---------------------------------------------------------------------------

pub struct RadioModel {
    snapshot: Arc<RadioSnapshot>,
    viewport_width: f32,
    viewport_height: f32,
    scroll_y: f32,
    pending_scroll_restore: Option<f32>,
    scroll_revision: u64,
    categories_scroll_x: f32,
    podcast_return_state: Option<RadioNavigationState>,

    selected_item_key: Option<String>,
    hovered_item_key: Option<String>,
    hovered_slot: Option<RadioProvider>,
    pressed_slot: Option<RadioProvider>,
    hovered_mode_tab: Option<RadioMode>,
    hovered_controls: HashSet<RadioControlKey>,
    pressed_controls: HashSet<RadioControlKey>,
    hovered_favorite_btn: Option<String>,
    pressed_favorite_btn: Option<String>,

    // Animations (zero-idle-redraw: only active when animating)
    slot_weights: [ScalarAnimator; SOURCE_SLOT_COUNT],
    slot_colors: [ColorAnimator; SOURCE_SLOT_COUNT],
    mode_tab_x: ScalarAnimator,
    mode_tab_bg: ColorAnimator,
    control_scales: HashMap<RadioControlKey, ScalarAnimator>,
    control_colors: HashMap<RadioControlKey, ColorAnimator>,
    favorite_scales: HashMap<String, ScalarAnimator>,
}

impl RadioModel {
    pub fn new(snapshot: Arc<RadioSnapshot>) -> Self {
        let palette = snapshot.theme.palette();
        let effective_provider = snapshot.provider;
        let effective_mode = if effective_provider == RadioProvider::Netease {
            snapshot.mode
        } else {
            RadioMode::Broadcast
        };
        let slot_weights = std::array::from_fn(|i| {
            let selected = i == effective_provider.slot_index();
            let w = if selected {
                SOURCE_SLOT_WEIGHT_SELECTED
            } else {
                SOURCE_SLOT_WEIGHT_IDLE
            };
            ScalarAnimator::new(w, EasingKind::SourceWeightBezier)
        });
        let slot_colors = std::array::from_fn(|i| {
            let selected = i == effective_provider.slot_index();
            ColorAnimator::new(palette.source_slot_bg(selected, false, false))
        });
        let initial_tab_x = effective_mode.tab_index() as f32 * layout::MODE_TAB_CELL_WIDTH;
        let (vw, vh) = snapshot
            .viewport
            .map(|vp| {
                (
                    layout::finite_non_negative(vp.width),
                    layout::finite_non_negative(vp.height),
                )
            })
            .unwrap_or((1280.0, 720.0));

        Self {
            snapshot,
            viewport_width: vw,
            viewport_height: vh,
            scroll_y: 0.0,
            pending_scroll_restore: None,
            scroll_revision: 0,
            categories_scroll_x: 0.0,
            podcast_return_state: None,
            selected_item_key: None,
            hovered_item_key: None,
            hovered_slot: None,
            pressed_slot: None,
            hovered_mode_tab: None,
            hovered_controls: HashSet::new(),
            pressed_controls: HashSet::new(),
            hovered_favorite_btn: None,
            pressed_favorite_btn: None,
            slot_weights,
            slot_colors,
            mode_tab_x: ScalarAnimator::new(initial_tab_x, EasingKind::ModeTabBezier),
            mode_tab_bg: ColorAnimator::new(palette.tab_selected_rgba),
            control_scales: HashMap::new(),
            control_colors: HashMap::new(),
            favorite_scales: HashMap::new(),
        }
    }

    pub fn snapshot(&self) -> &Arc<RadioSnapshot> {
        &self.snapshot
    }

    pub fn palette(&self) -> RadioPalette {
        self.snapshot.theme.palette()
    }

    pub fn effective_mode(&self) -> RadioMode {
        if self.snapshot.provider == RadioProvider::Netease {
            self.snapshot.mode
        } else {
            RadioMode::Broadcast
        }
    }

    /// Exact match to `RadioPage.qml:22` + `radio_service.cpp:40, 63`.
    pub fn is_programs(&self) -> bool {
        !self.snapshot.favorites_only
            && self.snapshot.provider == RadioProvider::Netease
            && self.snapshot.mode == RadioMode::Podcast
            && self
                .snapshot
                .active_podcast
                .as_ref()
                .is_some_and(RadioPodcastHeader::is_valid)
    }

    /// Exact match to `RadioPage.qml:23`.
    pub fn is_podcasts(&self) -> bool {
        !self.snapshot.favorites_only
            && self.snapshot.provider == RadioProvider::Netease
            && self.snapshot.mode == RadioMode::Podcast
            && !self.is_programs()
    }

    /// Exact match to `RadioPage.qml:88`.
    pub fn mode_tabs_visible(&self) -> bool {
        self.snapshot.provider == RadioProvider::Netease && !self.is_programs()
    }

    /// Exact match to `radio_service.cpp:42-46` + `RadioPage.qml:103`.
    pub fn effective_categories(&self) -> &[RadioCategory] {
        if self.is_programs() {
            return &[];
        }
        match (self.snapshot.provider, self.effective_mode()) {
            (RadioProvider::RadioBrowser, _) => &self.snapshot.categories,
            (RadioProvider::Netease, RadioMode::Broadcast) => &self.snapshot.categories,
            _ => &[],
        }
    }

    pub fn categories_visible(&self) -> bool {
        !self.effective_categories().is_empty()
    }

    /// Exact match to `RadioPage.qml:113`.
    pub fn is_category_selected(&self, category_id: &str) -> bool {
        self.snapshot.selected_category == category_id
            || (self.snapshot.selected_category.is_empty() && category_id == "0")
    }

    /// Exact match to `radio_service.cpp:36`.
    pub fn effective_page(&self) -> u32 {
        if self.snapshot.favorites_only {
            1
        } else {
            self.snapshot.page.max(1)
        }
    }

    /// Exact match to `radio_service.cpp:36`.
    pub fn effective_has_more(&self) -> bool {
        !self.snapshot.favorites_only && self.snapshot.has_more
    }

    /// Exact match to `RadioPage.qml:188`.
    pub fn footer_visible(&self) -> bool {
        self.effective_page() > 1 || self.effective_has_more()
    }

    pub fn list_key(&self) -> RadioListKey {
        RadioListKey {
            provider: self.snapshot.provider,
            mode: self.effective_mode(),
            podcast_id: if self.is_programs() {
                self.snapshot
                    .active_podcast
                    .as_ref()
                    .map(|p| p.id.id.clone())
            } else {
                None
            },
            category: self.snapshot.selected_category.clone(),
            favorites_only: self.snapshot.favorites_only,
            filter_text: normalize_filter_text(&self.snapshot.filter_text),
            page: self.effective_page(),
        }
    }

    /// Exact header title precedence (`RadioPage.qml:85`).
    pub fn header_title(&self) -> String {
        let copy = self.snapshot.locale.copy();
        if self.is_programs() {
            if let Some(pod) = self.snapshot.active_podcast.as_ref() {
                let t = sanitize_single_line_text(&pod.title);
                if !t.is_empty() {
                    return t;
                }
            }
        }
        if self.snapshot.favorites_only {
            copy.title_favorites.to_owned()
        } else if self.is_podcasts() {
            copy.title_podcasts.to_owned()
        } else {
            copy.title_broadcast.to_owned()
        }
    }

    /// Exact status line precedence (`RadioPage.qml:124-126`).
    pub fn status_text(&self) -> String {
        let copy = self.snapshot.locale.copy();
        if self.snapshot.busy {
            return copy.status_loading.to_owned();
        }
        if let Some(err) = self.sanitized_error() {
            return err;
        }
        let prefix = self
            .snapshot
            .total
            .filter(|t| *t >= 0)
            .map(|t| self.snapshot.locale.format_total_prefix(t))
            .unwrap_or_default();
        let tail = if self.is_programs() && self.snapshot.capabilities.allow_program_activate {
            copy.status_select_program
        } else if self.is_podcasts() && self.snapshot.capabilities.allow_podcast_open {
            copy.status_open_podcast
        } else if !self.is_programs() && self.snapshot.capabilities.allow_station_activate {
            copy.status_listen_station
        } else {
            match self.snapshot.locale {
                RadioLocale::Chinese => "浏览目录，音频播放尚未接入",
                RadioLocale::English => "Browse directory; playback is not connected",
            }
        };
        format!("{prefix}{tail}")
    }

    pub fn sanitized_error(&self) -> Option<String> {
        self.snapshot
            .error
            .as_deref()
            .map(sanitize_single_line_text)
            .filter(|s| !s.is_empty())
    }

    /// Exact empty state rule (`RadioPage.qml:196`).
    pub fn empty_state_text(&self) -> Option<&'static str> {
        if self.snapshot.busy || !self.snapshot.rows.is_empty() {
            return None;
        }
        let copy = self.snapshot.locale.copy();
        Some(if self.sanitized_error().is_some() {
            copy.empty_error
        } else if self.snapshot.favorites_only {
            copy.empty_favorites
        } else {
            copy.empty_default
        })
    }

    pub fn is_current_item(&self, item: &RadioRow) -> bool {
        self.snapshot
            .current_item_id
            .as_ref()
            .is_some_and(|cur| cur == &item.id)
    }

    pub fn is_favorite(&self, item: &RadioRow) -> bool {
        item.is_favorite || self.snapshot.favorite_keys.contains(&item.id.canonical_key())
    }

    pub fn page_layout(&self) -> RadioPageLayout {
        layout::compute_page_layout(
            self.viewport_width,
            self.viewport_height,
            self.categories_visible(),
            self.is_programs(),
        )
    }

    pub fn scroll_y(&self) -> f32 {
        self.scroll_y
    }

    pub fn scroll_revision(&self) -> u64 {
        self.scroll_revision
    }

    pub fn has_pending_scroll_restore(&self) -> bool {
        self.pending_scroll_restore.is_some()
    }

    pub fn categories_scroll_x(&self) -> f32 {
        self.categories_scroll_x
    }

    pub fn slot_weights(&self) -> [f32; SOURCE_SLOT_COUNT] {
        [
            self.slot_weights[0].value(),
            self.slot_weights[1].value(),
            self.slot_weights[2].value(),
        ]
    }

    pub fn slot_bg_colors(&self) -> [u32; SOURCE_SLOT_COUNT] {
        [
            self.slot_colors[0].value(),
            self.slot_colors[1].value(),
            self.slot_colors[2].value(),
        ]
    }

    pub fn mode_tab_indicator_x(&self) -> f32 {
        self.mode_tab_x.value()
    }

    pub fn mode_tab_indicator_bg(&self) -> u32 {
        self.mode_tab_bg.value()
    }

    pub fn control_scale(&self, key: RadioControlKey) -> f32 {
        self.control_scales
            .get(&key)
            .map(|a| a.value())
            .unwrap_or(1.0)
    }

    pub fn control_bg(&self, key: RadioControlKey, selected: bool) -> u32 {
        self.control_colors
            .get(&key)
            .map(|a| a.value())
            .unwrap_or_else(|| self.palette().ui_button_bg(false, false, selected))
    }

    pub fn favorite_btn_scale(&self, canonical_key: &str) -> f32 {
        self.favorite_scales
            .get(canonical_key)
            .map(|a| a.value())
            .unwrap_or(1.0)
    }

    pub fn selected_item_key(&self) -> Option<&str> {
        self.selected_item_key.as_deref()
    }

    pub fn hovered_item_key(&self) -> Option<&str> {
        self.hovered_item_key.as_deref()
    }

    pub fn set_viewport_size(&mut self, width: f32, height: f32) -> bool {
        let w = layout::finite_non_negative(width);
        let h = layout::finite_non_negative(height);
        if (self.viewport_width - w).abs() < 0.5 && (self.viewport_height - h).abs() < 0.5 {
            return false;
        }
        self.viewport_width = w;
        self.viewport_height = h;
        let pl = self.page_layout();
        self.scroll_y = self.clamp_scroll_for_layout(&pl, self.scroll_y);
        true
    }

    pub fn clamp_scroll_for_layout(&self, pl: &RadioPageLayout, raw_y: f32) -> f32 {
        let ch = layout::list_content_height(
            self.snapshot.rows.len(),
            pl.columns,
            pl.cell_height,
            self.footer_visible(),
        );
        layout::clamp_scroll_offset(raw_y, ch, pl.list.height)
    }

    pub fn set_scroll_y(&mut self, raw_y: f32) -> f32 {
        let pl = self.page_layout();
        self.scroll_y = self.clamp_scroll_for_layout(&pl, raw_y);
        self.scroll_y
    }

    /// Resolves pending scroll restore or forced revision reset against measured layout bounds.
    pub fn resolve_scroll_for_layout(&mut self, pl: &RadioPageLayout, raw_y: f32) -> f32 {
        let target = self
            .pending_scroll_restore
            .take()
            .unwrap_or(raw_y);
        self.scroll_y = self.clamp_scroll_for_layout(pl, target);
        self.scroll_y
    }

    pub fn apply_categories_wheel(&mut self, px_dx: f32, px_dy: f32, line_dx: f32, line_dy: f32, content_w: f32) -> bool {
        if !self.categories_visible() {
            return false;
        }
        let view_w = self.page_layout().categories.width;
        let max_x = (layout::finite_non_negative(content_w) - view_w).max(0.0);
        if max_x <= 0.0 {
            self.categories_scroll_x = 0.0;
            return false;
        }
        let delta = layout::horizontal_wheel_scroll(px_dx, px_dy, line_dx, line_dy);
        if delta.abs() <= f32::EPSILON {
            return false;
        }
        let next = (self.categories_scroll_x + delta).clamp(0.0, max_x);
        if (next - self.categories_scroll_x).abs() <= f32::EPSILON {
            return false;
        }
        self.categories_scroll_x = next;
        true
    }

    /// Synchronizes an immutable host snapshot, resetting scroll on list-key change,
    /// restoring podcast return scroll when closing back to the matching list,
    /// and retargeting slot/tab animations smoothly.
    pub fn sync_snapshot(&mut self, next: Arc<RadioSnapshot>, now_ms: f64) -> bool {
        let prev_key = self.list_key();
        let prev_was_programs = self.is_programs();
        let prev_remember = self.snapshot.remember_scroll;
        let prev_rows_len = self.snapshot.rows.len();
        let prev_gen = self.snapshot.generation;
        let prev_podcast_id = self.snapshot.active_podcast.as_ref().map(|p| p.id.id.clone());

        self.snapshot = next;
        if let Some(vp) = self.snapshot.viewport {
            self.viewport_width = layout::finite_non_negative(vp.width);
            self.viewport_height = layout::finite_non_negative(vp.height);
        }

        let new_key = self.list_key();
        let new_is_programs = self.is_programs();
        let new_gen = self.snapshot.generation;

        let mut scroll_reset = false;
        if prev_remember && !self.snapshot.remember_scroll {
            self.scroll_y = 0.0;
            self.pending_scroll_restore = None;
            self.podcast_return_state = None;
            self.scroll_revision = self.scroll_revision.wrapping_add(1);
            scroll_reset = true;
        } else if !prev_was_programs && new_is_programs {
            // Entering a podcast: remember originating list scroll position if enabled.
            if self.snapshot.remember_scroll {
                self.podcast_return_state = Some(RadioNavigationState {
                    generation: prev_gen,
                    key: prev_key.clone(),
                    scroll_y: self.scroll_y,
                });
            }
            self.scroll_y = 0.0;
            self.pending_scroll_restore = None;
            self.scroll_revision = self.scroll_revision.wrapping_add(1);
            scroll_reset = true;
        } else if prev_was_programs && !new_is_programs {
            // Leaving podcast episodes: restore remembered scroll if key matches.
            let restored = self.podcast_return_state.take().filter(|saved| {
                self.snapshot.remember_scroll
                    && saved.key.provider == new_key.provider
                    && saved.key.mode == new_key.mode
                    && saved.key.category == new_key.category
                    && saved.key.favorites_only == new_key.favorites_only
                    && saved.key.filter_text == new_key.filter_text
                    && saved.key.page == new_key.page
            });
            if let Some(saved) = restored {
                let pl = self.page_layout();
                self.scroll_y = self.clamp_scroll_for_layout(&pl, saved.scroll_y);
                self.pending_scroll_restore = Some(saved.scroll_y);
            } else {
                self.scroll_y = 0.0;
                self.pending_scroll_restore = None;
            }
            self.scroll_revision = self.scroll_revision.wrapping_add(1);
            scroll_reset = true;
        } else if prev_key != new_key || prev_gen != new_gen {
            self.scroll_y = 0.0;
            self.pending_scroll_restore = None;
            self.categories_scroll_x = 0.0;
            self.scroll_revision = self.scroll_revision.wrapping_add(1);
            scroll_reset = true;
            if prev_podcast_id != self.snapshot.active_podcast.as_ref().map(|p| p.id.id.clone())
                && !new_is_programs
            {
                self.podcast_return_state = None;
            }
        } else if prev_rows_len != self.snapshot.rows.len() {
            let pl = self.page_layout();
            self.scroll_y = self.clamp_scroll_for_layout(&pl, self.scroll_y);
        }

        // Clear stale hovered/selected row keys if no longer present in rows.
        if self.selected_item_key.as_deref().is_some_and(|k| {
            !self
                .snapshot
                .rows
                .iter()
                .any(|r| r.id.canonical_key() == k)
        }) {
            self.selected_item_key = None;
        }
        if self.hovered_item_key.as_deref().is_some_and(|k| {
            !self
                .snapshot
                .rows
                .iter()
                .any(|r| r.id.canonical_key() == k)
        }) {
            self.hovered_item_key = None;
        }

        self.retarget_slot_animations(now_ms);
        self.retarget_mode_tab_animations(now_ms);

        scroll_reset
    }

    pub fn save_navigation_state(&self) -> RadioNavigationState {
        RadioNavigationState {
            generation: self.snapshot.generation,
            key: self.list_key(),
            scroll_y: self.scroll_y,
        }
    }

    /// Restores navigation state (`RadioPage.qml:15-18`). Rejects stale generation or mismatched context.
    pub fn restore_navigation_state(&mut self, saved: &RadioNavigationState) -> bool {
        if saved.generation != self.snapshot.generation {
            return false;
        }
        if saved.key != self.list_key() {
            return false;
        }
        let pl = self.page_layout();
        self.scroll_y = self.clamp_scroll_for_layout(&pl, saved.scroll_y);
        self.pending_scroll_restore = Some(saved.scroll_y);
        self.scroll_revision = self.scroll_revision.wrapping_add(1);
        true
    }

    /// Persisted scroll restore (`ScrollPosition.qml:15-19`), respecting `remember_scroll`.
    pub fn queue_persisted_scroll_restore(&mut self, saved: &RadioNavigationState) -> bool {
        if !self.snapshot.remember_scroll {
            return false;
        }
        self.restore_navigation_state(saved)
    }

    // -----------------------------------------------------------------------
    // Sparse hover/press states and animations
    // -----------------------------------------------------------------------

    fn retarget_slot_animations(&mut self, now_ms: f64) {
        let motion = self.snapshot.motion;
        let palette = self.palette();
        let weight_dur = motion.effective_ms(SOURCE_WEIGHT_DURATION_MS);
        let color_dur = motion.effective_ms(SOURCE_COLOR_DURATION_MS);
        for (i, &provider) in PROVIDERS.iter().enumerate() {
            let selected = self.snapshot.provider == provider;
            let hovered = self.hovered_slot == Some(provider);
            let pressed = self.pressed_slot == Some(provider);
            let target_w = if selected {
                SOURCE_SLOT_WEIGHT_SELECTED
            } else {
                SOURCE_SLOT_WEIGHT_IDLE
            };
            self.slot_weights[i].set_target(target_w, now_ms, weight_dur);
            self.slot_colors[i].set_target(
                palette.source_slot_bg(selected, pressed, hovered),
                now_ms,
                color_dur,
            );
        }
    }

    fn retarget_mode_tab_animations(&mut self, now_ms: f64) {
        let motion = self.snapshot.motion;
        let palette = self.palette();
        let target_x = self.effective_mode().tab_index() as f32 * layout::MODE_TAB_CELL_WIDTH;
        self.mode_tab_x.set_target(
            target_x,
            now_ms,
            motion.effective_ms(MODE_TAB_SLIDE_DURATION_MS),
        );
        self.mode_tab_bg.set_target(
            palette.tab_selected_rgba,
            now_ms,
            motion.effective_ms(MODE_TAB_COLOR_DURATION_MS),
        );
    }

    pub fn set_slot_hovered(&mut self, provider: RadioProvider, hovered: bool, now_ms: f64) -> bool {
        let next = if hovered {
            Some(provider)
        } else if self.hovered_slot == Some(provider) {
            None
        } else {
            return false;
        };
        if self.hovered_slot == next {
            return false;
        }
        self.hovered_slot = next;
        self.retarget_slot_animations(now_ms);
        true
    }

    pub fn set_slot_pressed(&mut self, provider: RadioProvider, pressed: bool, now_ms: f64) -> bool {
        let next = if pressed {
            Some(provider)
        } else if self.pressed_slot == Some(provider) {
            None
        } else {
            return false;
        };
        if self.pressed_slot == next {
            return false;
        }
        self.pressed_slot = next;
        self.retarget_slot_animations(now_ms);
        true
    }

    pub fn set_mode_tab_hovered(&mut self, mode: RadioMode, hovered: bool) -> bool {
        let next = if hovered {
            Some(mode)
        } else if self.hovered_mode_tab == Some(mode) {
            None
        } else {
            return false;
        };
        if self.hovered_mode_tab == next {
            return false;
        }
        self.hovered_mode_tab = next;
        true
    }

    pub fn hovered_mode_tab(&self) -> Option<RadioMode> {
        self.hovered_mode_tab
    }

    pub fn set_control_state(
        &mut self,
        key: RadioControlKey,
        hovered: Option<bool>,
        pressed: Option<bool>,
        selected: bool,
        now_ms: f64,
    ) -> bool {
        let mut changed = false;
        if let Some(h) = hovered {
            changed |= if h {
                self.hovered_controls.insert(key)
            } else {
                self.hovered_controls.remove(&key)
            };
        }
        if let Some(p) = pressed {
            changed |= if p {
                self.pressed_controls.insert(key)
            } else {
                self.pressed_controls.remove(&key)
            };
        }
        if !changed {
            return false;
        }
        let is_h = self.hovered_controls.contains(&key);
        let is_p = self.pressed_controls.contains(&key);
        let target_scale = if is_p { UI_BTN_PRESS_SCALE } else { 1.0 };
        let palette = self.palette();
        let base_color = palette.ui_button_bg(false, false, selected);
        let target_color = palette.ui_button_bg(is_p, is_h, selected);
        let scale_dur = self.snapshot.motion.effective_ms(UI_BTN_SCALE_MS);
        let color_dur = self.snapshot.motion.effective_ms(UI_BTN_COLOR_MS);

        self.control_scales
            .entry(key)
            .or_insert_with(|| ScalarAnimator::new(1.0, EasingKind::OutCubic))
            .set_target(target_scale, now_ms, scale_dur);
        self.control_colors
            .entry(key)
            .or_insert_with(|| ColorAnimator::new(base_color))
            .set_target(target_color, now_ms, color_dur);
        true
    }

    pub fn set_favorite_btn_state(
        &mut self,
        canonical_key: String,
        hovered: Option<bool>,
        pressed: Option<bool>,
        now_ms: f64,
    ) -> bool {
        let mut changed = false;
        if let Some(h) = hovered {
            let next = if h {
                Some(canonical_key.clone())
            } else if self.hovered_favorite_btn.as_deref() == Some(canonical_key.as_str()) {
                None
            } else {
                self.hovered_favorite_btn.clone()
            };
            if next != self.hovered_favorite_btn {
                self.hovered_favorite_btn = next;
                changed = true;
            }
        }
        if let Some(p) = pressed {
            let next = if p {
                Some(canonical_key.clone())
            } else if self.pressed_favorite_btn.as_deref() == Some(canonical_key.as_str()) {
                None
            } else {
                self.pressed_favorite_btn.clone()
            };
            if next != self.pressed_favorite_btn {
                self.pressed_favorite_btn = next;
                changed = true;
            }
        }
        if !changed {
            return false;
        }
        let is_h = self.hovered_favorite_btn.as_deref() == Some(canonical_key.as_str());
        let is_p = self.pressed_favorite_btn.as_deref() == Some(canonical_key.as_str());
        let target_scale = if is_p {
            ROUND_BTN_PRESS_SCALE
        } else if is_h {
            ROUND_BTN_HOVER_SCALE
        } else {
            1.0
        };
        let dur = self.snapshot.motion.effective_ms(ROUND_BTN_SCALE_MS);
        self.favorite_scales
            .entry(canonical_key)
            .or_insert_with(|| ScalarAnimator::new(1.0, EasingKind::RoundBtnBezier))
            .set_target(target_scale, now_ms, dur);
        true
    }

    pub fn set_hovered_item(&mut self, item_key: String, hovered: bool) -> bool {
        let next = if hovered {
            Some(item_key)
        } else if self.hovered_item_key.as_deref() == Some(item_key.as_str()) {
            None
        } else {
            return false;
        };
        if self.hovered_item_key == next {
            return false;
        }
        self.hovered_item_key = next;
        true
    }

    pub fn set_selected_item(&mut self, item_key: String) -> bool {
        if !self
            .snapshot
            .rows
            .iter()
            .any(|r| r.id.canonical_key() == item_key)
        {
            return false;
        }
        if self.selected_item_key.as_deref() == Some(item_key.as_str()) {
            return false;
        }
        self.selected_item_key = Some(item_key);
        true
    }

    /// Advances all active animations; returns `true` ONLY while work remains (zero idle redraws).
    pub fn advance_animations(&mut self, now_ms: f64) -> bool {
        let mut active = false;
        for anim in &mut self.slot_weights {
            active |= anim.advance(now_ms);
        }
        for anim in &mut self.slot_colors {
            active |= anim.advance(now_ms);
        }
        active |= self.mode_tab_x.advance(now_ms);
        active |= self.mode_tab_bg.advance(now_ms);

        for anim in self.control_scales.values_mut() {
            active |= anim.advance(now_ms);
        }
        self.control_scales
            .retain(|k, a| a.is_active() || self.hovered_controls.contains(k) || self.pressed_controls.contains(k));

        for anim in self.control_colors.values_mut() {
            active |= anim.advance(now_ms);
        }
        self.control_colors
            .retain(|k, a| a.is_active() || self.hovered_controls.contains(k) || self.pressed_controls.contains(k));

        for anim in self.favorite_scales.values_mut() {
            active |= anim.advance(now_ms);
        }
        let h_fav = self.hovered_favorite_btn.as_deref();
        let p_fav = self.pressed_favorite_btn.as_deref();
        self.favorite_scales
            .retain(|k, a| a.is_active() || h_fav == Some(k.as_str()) || p_fav == Some(k.as_str()));

        active
    }

    pub fn has_active_animations(&self) -> bool {
        self.slot_weights.iter().any(|a| a.is_active())
            || self.slot_colors.iter().any(|a| a.is_active())
            || self.mode_tab_x.is_active()
            || self.mode_tab_bg.is_active()
            || self.control_scales.values().any(|a| a.is_active())
            || self.control_colors.values().any(|a| a.is_active())
            || self.favorite_scales.values().any(|a| a.is_active())
    }

    // -----------------------------------------------------------------------
    // Strict event validation (generation, capabilities, provider, visibility, busy)
    // -----------------------------------------------------------------------

    fn find_matching_row(&self, item_id: &RadioItemId) -> Option<&RadioRow> {
        if !item_id.is_valid() {
            return None;
        }
        self.snapshot.rows.iter().find(|r| &r.id == item_id)
    }

    pub fn resolve_provider_selected(
        &self,
        provider: RadioProvider,
        expected_generation: u64,
    ) -> Option<RadioEvent> {
        if expected_generation != self.snapshot.generation {
            return None;
        }
        if !self.snapshot.capabilities.allow_provider_select {
            return None;
        }
        if provider == self.snapshot.provider {
            return None;
        }
        Some(RadioEvent::ProviderSelected {
            provider,
            filter_text: normalize_filter_text(&self.snapshot.filter_text),
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_mode_selected(
        &self,
        mode: RadioMode,
        expected_generation: u64,
    ) -> Option<RadioEvent> {
        if expected_generation != self.snapshot.generation {
            return None;
        }
        if !self.snapshot.capabilities.allow_mode_select || !self.mode_tabs_visible() {
            return None;
        }
        if mode == self.effective_mode() {
            return None;
        }
        Some(RadioEvent::ModeSelected {
            mode,
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_category_selected(
        &self,
        category_id: &str,
        expected_generation: u64,
    ) -> Option<RadioEvent> {
        if expected_generation != self.snapshot.generation {
            return None;
        }
        if !self.snapshot.capabilities.allow_category_select || !self.categories_visible() {
            return None;
        }
        let target = self
            .effective_categories()
            .iter()
            .find(|c| c.id == category_id)?;
        if self.is_category_selected(&target.id) {
            return None;
        }
        Some(RadioEvent::CategorySelected {
            category_id: target.id.clone(),
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_favorites_toggled(&self, expected_generation: u64) -> Option<RadioEvent> {
        if expected_generation != self.snapshot.generation {
            return None;
        }
        if !self.snapshot.capabilities.allow_favorites_toggle {
            return None;
        }
        Some(RadioEvent::FavoritesToggled {
            favorites_only: !self.snapshot.favorites_only,
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_refresh(&self, expected_generation: u64) -> Option<RadioEvent> {
        if expected_generation != self.snapshot.generation {
            return None;
        }
        if !self.snapshot.capabilities.allow_refresh {
            return None;
        }
        Some(RadioEvent::Refresh {
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_page_requested(
        &self,
        requested_page: u32,
        expected_generation: u64,
    ) -> Option<RadioEvent> {
        if expected_generation != self.snapshot.generation {
            return None;
        }
        if !self.snapshot.capabilities.allow_pagination {
            return None;
        }
        if self.snapshot.favorites_only || self.snapshot.busy || !self.footer_visible() {
            return None;
        }
        let current = self.effective_page();
        if requested_page < 1 || requested_page == current {
            return None;
        }
        if requested_page > current && !self.effective_has_more() {
            return None;
        }
        Some(RadioEvent::PageRequested {
            page: requested_page,
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_podcast_opened(
        &self,
        podcast_id: &RadioItemId,
        expected_generation: u64,
    ) -> Option<RadioEvent> {
        if expected_generation != self.snapshot.generation {
            return None;
        }
        if !self.snapshot.capabilities.allow_podcast_open || self.is_programs() {
            return None;
        }
        if podcast_id.provider != RadioProvider::Netease
            || podcast_id.kind != RadioItemKind::Podcast
        {
            return None;
        }
        let row = self.find_matching_row(podcast_id)?;
        if !row.available || self.snapshot.provider != RadioProvider::Netease {
            return None;
        }
        Some(RadioEvent::PodcastOpened {
            podcast_id: row.id.clone(),
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_podcast_closed(&self, expected_generation: u64) -> Option<RadioEvent> {
        if expected_generation != self.snapshot.generation {
            return None;
        }
        if !self.snapshot.capabilities.allow_podcast_close || !self.is_programs() {
            return None;
        }
        let pod = self.snapshot.active_podcast.as_ref()?;
        if !pod.is_valid() {
            return None;
        }
        Some(RadioEvent::PodcastClosed {
            podcast_id: pod.id.clone(),
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_station_activated(
        &self,
        station_id: &RadioItemId,
        expected_generation: u64,
    ) -> Option<RadioEvent> {
        if expected_generation != self.snapshot.generation {
            return None;
        }
        if !self.snapshot.capabilities.allow_station_activate || self.is_programs() {
            return None;
        }
        if station_id.kind != RadioItemKind::Station
            || station_id.provider != self.snapshot.provider
        {
            return None;
        }
        let row = self.find_matching_row(station_id)?;
        if !row.available {
            return None;
        }
        Some(RadioEvent::StationActivated {
            station_id: row.id.clone(),
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_program_activated(
        &self,
        program_id: &RadioItemId,
        expected_generation: u64,
    ) -> Option<RadioEvent> {
        if expected_generation != self.snapshot.generation {
            return None;
        }
        if !self.snapshot.capabilities.allow_program_activate || !self.is_programs() {
            return None;
        }
        let pod = self.snapshot.active_podcast.as_ref()?;
        if program_id.kind != RadioItemKind::Program
            || program_id.podcast_id.as_deref() != Some(pod.id.id.as_str())
        {
            return None;
        }
        let row = self.find_matching_row(program_id)?;
        if !row.available {
            return None;
        }
        Some(RadioEvent::ProgramActivated {
            program_id: row.id.clone(),
            podcast_id: pod.id.clone(),
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_track_favorite(
        &self,
        item_id: &RadioItemId,
        expected_generation: u64,
    ) -> Option<RadioEvent> {
        if expected_generation != self.snapshot.generation {
            return None;
        }
        if !self.snapshot.capabilities.allow_favorite {
            return None;
        }
        if item_id.provider != self.snapshot.provider {
            return None;
        }
        let row = self.find_matching_row(item_id)?;
        if self.is_programs() {
            let pod = self.snapshot.active_podcast.as_ref()?;
            if row.id.kind != RadioItemKind::Program
                || row.id.podcast_id.as_deref() != Some(pod.id.id.as_str())
            {
                return None;
            }
        } else if row.id.kind == RadioItemKind::Program && !self.snapshot.favorites_only {
            return None;
        }
        Some(RadioEvent::TrackFavorite {
            item_id: row.id.clone(),
            next_favorite: !self.is_favorite(row),
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_play_next(
        &self,
        item_id: &RadioItemId,
        expected_generation: u64,
    ) -> Option<RadioEvent> {
        if expected_generation != self.snapshot.generation {
            return None;
        }
        if !self.snapshot.capabilities.allow_play_next || !self.is_programs() {
            return None;
        }
        let pod = self.snapshot.active_podcast.as_ref()?;
        if item_id.kind != RadioItemKind::Program
            || item_id.podcast_id.as_deref() != Some(pod.id.id.as_str())
        {
            return None;
        }
        let row = self.find_matching_row(item_id)?;
        if !row.available {
            return None;
        }
        Some(RadioEvent::PlayNext {
            item_id: row.id.clone(),
            podcast_id: Some(pod.id.clone()),
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_filter_changed(
        &self,
        raw_filter: &str,
        expected_generation: u64,
    ) -> Option<RadioEvent> {
        if expected_generation != self.snapshot.generation {
            return None;
        }
        if !self.snapshot.capabilities.allow_filter_change {
            return None;
        }
        let next = normalize_filter_text(raw_filter);
        let current = normalize_filter_text(&self.snapshot.filter_text);
        if next == current {
            return None;
        }
        Some(RadioEvent::FilterChanged {
            filter_text: next,
            generation: self.snapshot.generation,
        })
    }

    /// Keyboard navigation helper for source tabs / podcast back / row selection.
    pub fn resolve_row_move(&mut self, delta: isize) -> Option<usize> {
        let len = self.snapshot.rows.len();
        if len == 0 {
            return None;
        }
        let current_idx = self.selected_item_key.as_deref().and_then(|k| {
            self.snapshot
                .rows
                .iter()
                .position(|r| r.id.canonical_key() == k)
        });
        let next_idx = match current_idx {
            Some(i) => (i as isize + delta).clamp(0, len as isize - 1) as usize,
            None => 0,
        };
        let key = self.snapshot.rows[next_idx].id.canonical_key();
        self.selected_item_key = Some(key);
        Some(next_idx)
    }

    pub fn resolve_selected_activation(&self, expected_generation: u64) -> Option<RadioEvent> {
        let sel_key = self.selected_item_key.as_deref()?;
        let row = self
            .snapshot
            .rows
            .iter()
            .find(|r| r.id.canonical_key() == sel_key)?;
        match row.id.kind {
            RadioItemKind::Station => self.resolve_station_activated(&row.id, expected_generation),
            RadioItemKind::Podcast => self.resolve_podcast_opened(&row.id, expected_generation),
            RadioItemKind::Program => self.resolve_program_activated(&row.id, expected_generation),
        }
    }
}
