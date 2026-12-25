//! Controlled state machine, structured identity types, strict event guards,
//! scroll memory, and animation choreography for ListenFree's original online
//! `PlaylistPage.qml`.
//!
//! Zero network, file I/O, logging, URL parsing, audio playback, or global
//! settings writes. Share links are held transiently only while the modal is
//! open, never logged or persisted, and cleared on close or successful submit.
//!
//! Pinned semantic reference:
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`
//! - `music_player_desktop/pages/PlaylistPage.qml`
//! - `music_player_desktop/components/ScrollPosition.qml`
//! - `music_player_desktop/translations/en_US.tsv`
//! - `src/qmlbridge/collection_service.{h,cpp}`

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use super::layout::{
    ColorTrack, EasingKind, ENTRY_FADE_MS, ENTRY_SLIDE_MS, FILTER_CHIP_COLOR_MS,
    FILTER_POPOVER_CLOSED_SCALE, FILTER_POPOVER_MIN_VISIBLE_OPACITY, FILTER_POPOVER_MOTION_MS,
    FILTER_POPOVER_OPACITY_MS, FILTER_POPOVER_Y_CLOSED, FILTER_POPOVER_Y_OPEN, GRID_COLUMNS,
    OnlinePlaylistPageLayout, OnlinePlaylistPalette, OnlinePlaylistRect,
    ROUND_BTN_HOVER_SCALE, ROUND_BTN_PRESS_SCALE, ROUND_BTN_SCALE_BEZIER, ROUND_BTN_SCALE_MS,
    ScalarTrack, TAB_SLIDE_BEZIER, TAB_SLIDE_MS, TILE_HOVER_SCALE, TILE_PRESS_SCALE,
    TILE_SCALE_MS, TOOLBAR_Y_ENTERED, TOOLBAR_Y_INITIAL, UI_BTN_COLOR_MS, UI_BTN_PRESS_SCALE,
    UI_BTN_SCALE_MS, clamp_scroll_offset, effective_duration_ms, tile_rects_in_page,
    total_scroll_height,
};

pub const MAX_TEXT_CHARS: usize = 200;
pub const MAX_FILTER_CHARS: usize = 160;
pub const MAX_SHARE_LINK_CHARS: usize = 2048;

pub const DEFAULT_FILTER_LABEL_ZH: &str = "默认";
pub const DEFAULT_FILTER_LABEL_EN: &str = "Default";
pub const DEFAULT_FILTER_KEY: &str = "default";

/// Exact five-provider order from `PlaylistPage.qml:41-42`.
pub const PROVIDERS: [OnlinePlaylistProvider; 5] = [
    OnlinePlaylistProvider::Kw,
    OnlinePlaylistProvider::Kg,
    OnlinePlaylistProvider::Tx,
    OnlinePlaylistProvider::Wy,
    OnlinePlaylistProvider::Mg,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum OnlinePlaylistProvider {
    #[default]
    Kw,
    Kg,
    Tx,
    Wy,
    Mg,
}

impl OnlinePlaylistProvider {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Kw => "kw",
            Self::Kg => "kg",
            Self::Tx => "tx",
            Self::Wy => "wy",
            Self::Mg => "mg",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::Kw => 0,
            Self::Kg => 1,
            Self::Tx => 2,
            Self::Wy => 3,
            Self::Mg => 4,
        }
    }

    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Kw),
            1 => Some(Self::Kg),
            2 => Some(Self::Tx),
            3 => Some(Self::Wy),
            4 => Some(Self::Mg),
            _ => None,
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "kw" => Some(Self::Kw),
            "kg" => Some(Self::Kg),
            "tx" => Some(Self::Tx),
            "wy" => Some(Self::Wy),
            "mg" => Some(Self::Mg),
            _ => None,
        }
    }

    pub const fn label(self, locale: OnlinePlaylistLocale) -> &'static str {
        match (self, locale) {
            (Self::Kw, OnlinePlaylistLocale::ZhCn) => "酷我",
            (Self::Kg, OnlinePlaylistLocale::ZhCn) => "酷狗",
            (Self::Tx, OnlinePlaylistLocale::ZhCn) => "QQ",
            (Self::Wy, OnlinePlaylistLocale::ZhCn) => "网易云",
            (Self::Mg, OnlinePlaylistLocale::ZhCn) => "咪咕",
            (Self::Kw, OnlinePlaylistLocale::EnUs) => "Kuwo",
            (Self::Kg, OnlinePlaylistLocale::EnUs) => "Kugou",
            (Self::Tx, OnlinePlaylistLocale::EnUs) => "QQ",
            (Self::Wy, OnlinePlaylistLocale::EnUs) => "NetEase",
            (Self::Mg, OnlinePlaylistLocale::EnUs) => "Migu",
        }
    }
}

/// Exact sort order from `PlaylistPage.qml:100, 114`: `[最新 ("new"), 最热 ("hot")]`, default `"hot"` (`selectedMode: 1`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OnlinePlaylistSort {
    New,
    #[default]
    Hot,
}

impl OnlinePlaylistSort {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Hot => "hot",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::New => 0,
            Self::Hot => 1,
        }
    }

    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::New),
            1 => Some(Self::Hot),
            _ => None,
        }
    }

    pub fn from_str_value(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "new" | "latest" => Some(Self::New),
            "hot" | "popular" => Some(Self::Hot),
            _ => None,
        }
    }

    pub const fn label(self, locale: OnlinePlaylistLocale) -> &'static str {
        match (self, locale) {
            (Self::New, OnlinePlaylistLocale::ZhCn) => "最新",
            (Self::Hot, OnlinePlaylistLocale::ZhCn) => "最热",
            (Self::New, OnlinePlaylistLocale::EnUs) => "Latest",
            (Self::Hot, OnlinePlaylistLocale::EnUs) => "Popular",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OnlinePlaylistLocale {
    #[default]
    ZhCn,
    EnUs,
}

impl OnlinePlaylistLocale {
    pub const fn copy(self) -> OnlinePlaylistCopy {
        match self {
            Self::ZhCn => OnlinePlaylistCopy {
                latest: "最新",
                popular: "最热",
                open_playlist: "打开歌单",
                loading: "正在加载…",
                default_filter: DEFAULT_FILTER_LABEL_ZH,
                no_results_prefix: "当前平台的歌单中没有找到“",
                no_results_suffix: "”",
                favorites_empty: "暂无收藏的歌单",
                catalog_empty: "暂无可显示的歌单",
                share_title: "打开歌单",
                share_desc: "选择来源，粘贴歌单分享链接",
                share_placeholder: "https://…",
                cancel: "取消",
                filter_tooltip: "筛选歌单",
                close_tooltip: "关闭",
                share_disabled_hint: "当前未启用分享链接打开",
            },
            Self::EnUs => OnlinePlaylistCopy {
                latest: "Latest",
                popular: "Popular",
                open_playlist: "Open playlist",
                loading: "Loading…",
                default_filter: DEFAULT_FILTER_LABEL_EN,
                no_results_prefix: "No playlists on this platform match “",
                no_results_suffix: "”",
                favorites_empty: "No favorite playlists",
                catalog_empty: "No playlists available",
                share_title: "Open playlist",
                share_desc: "Choose a provider and paste a playlist share link",
                share_placeholder: "https://…",
                cancel: "Cancel",
                filter_tooltip: "Filter playlists",
                close_tooltip: "Close",
                share_disabled_hint: "Opening share links is currently unavailable",
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnlinePlaylistCopy {
    pub latest: &'static str,
    pub popular: &'static str,
    pub open_playlist: &'static str,
    pub loading: &'static str,
    pub default_filter: &'static str,
    pub no_results_prefix: &'static str,
    pub no_results_suffix: &'static str,
    pub favorites_empty: &'static str,
    pub catalog_empty: &'static str,
    pub share_title: &'static str,
    pub share_desc: &'static str,
    pub share_placeholder: &'static str,
    pub cancel: &'static str,
    pub filter_tooltip: &'static str,
    pub close_tooltip: &'static str,
    pub share_disabled_hint: &'static str,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OnlinePlaylistTheme {
    pub dark_mode: bool,
    pub dark_artwork_canvas: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnlinePlaylistMotionStyle {
    #[default]
    Elegant,
    Bright,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnlinePlaylistMotion {
    pub enabled: bool,
    pub reduce_motion: bool,
    pub style: OnlinePlaylistMotionStyle,
}

impl Default for OnlinePlaylistMotion {
    fn default() -> Self {
        Self {
            enabled: true,
            reduce_motion: false,
            style: OnlinePlaylistMotionStyle::Elegant,
        }
    }
}

impl OnlinePlaylistMotion {
    pub fn duration_ms(self, base_ms: f32) -> f32 {
        effective_duration_ms(
            base_ms,
            self.enabled,
            self.reduce_motion,
            self.style == OnlinePlaylistMotionStyle::Bright,
        )
    }
}

/// Host capability gates — disabled capabilities block both visual affordance
/// and event emission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnlinePlaylistCapabilities {
    pub allow_sort: bool,
    pub allow_platform_switch: bool,
    pub allow_filter_tags: bool,
    pub allow_open_collection: bool,
    pub allow_share_link: bool,
    pub allow_text_filter: bool,
}

impl Default for OnlinePlaylistCapabilities {
    fn default() -> Self {
        Self {
            allow_sort: true,
            allow_platform_switch: true,
            allow_filter_tags: true,
            allow_open_collection: true,
            allow_share_link: true,
            allow_text_filter: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum OnlineCollectionKind {
    #[default]
    Playlist,
    Album,
    Chart,
}

impl OnlineCollectionKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Playlist => "Playlist",
            Self::Album => "Album",
            Self::Chart => "Chart",
        }
    }
}

/// Length-delimited canonical identity so `("a:b", "c")` never collides with
/// `("a", "b:c")`, and same-name playlists across providers/kinds stay isolated.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OnlinePlaylistId {
    pub provider: OnlinePlaylistProvider,
    pub kind: OnlineCollectionKind,
    pub stable_id: String,
}

impl OnlinePlaylistId {
    pub fn playlist(provider: OnlinePlaylistProvider, stable_id: impl Into<String>) -> Self {
        Self {
            provider,
            kind: OnlineCollectionKind::Playlist,
            stable_id: sanitize_id(stable_id.into()),
        }
    }

    pub fn new(
        provider: OnlinePlaylistProvider,
        kind: OnlineCollectionKind,
        stable_id: impl Into<String>,
    ) -> Self {
        Self {
            provider,
            kind,
            stable_id: sanitize_id(stable_id.into()),
        }
    }

    pub fn is_valid(&self) -> bool {
        !self.stable_id.is_empty()
    }

    pub fn canonical_key(&self) -> String {
        let p = self.provider.id();
        let k = self.kind.as_str();
        format!(
            "{}:{}:{}:{}:{}:{}",
            p.len(),
            p,
            k.len(),
            k,
            self.stable_id.len(),
            self.stable_id
        )
    }
}

/// Opaque artwork token supplied by the host. This view never parses or fetches URLs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlinePlaylistArtworkToken(String);

impl OnlinePlaylistArtworkToken {
    pub fn new(key: impl Into<String>) -> Option<Self> {
        let cleaned = sanitize_single_line(&key.into(), MAX_SHARE_LINK_CHARS);
        if cleaned.is_empty() {
            None
        } else {
            Some(Self(cleaned))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlinePlaylistItem {
    pub id: OnlinePlaylistId,
    pub title: String,
    pub subtitle: String,
    pub artwork: Option<OnlinePlaylistArtworkToken>,
    pub is_favorite: bool,
}

impl OnlinePlaylistItem {
    pub fn new(id: OnlinePlaylistId, title: impl Into<String>) -> Self {
        Self {
            id,
            title: sanitize_single_line(&title.into(), MAX_TEXT_CHARS),
            subtitle: String::new(),
            artwork: None,
            is_favorite: false,
        }
    }

    pub fn with_subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = sanitize_single_line(&subtitle.into(), MAX_TEXT_CHARS);
        self
    }

    pub fn with_artwork(mut self, artwork: Option<OnlinePlaylistArtworkToken>) -> Self {
        self.artwork = artwork;
        self
    }

    pub fn with_favorite(mut self, favorite: bool) -> Self {
        self.is_favorite = favorite;
        self
    }

    pub fn artwork_key(&self) -> Option<&str> {
        self.artwork.as_ref().map(OnlinePlaylistArtworkToken::as_str)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlinePlaylistTag {
    pub id: String,
    pub label: String,
    pub group_title: String,
    pub is_default: bool,
}

impl OnlinePlaylistTag {
    pub fn default_tag(locale: OnlinePlaylistLocale) -> Self {
        Self {
            id: DEFAULT_FILTER_KEY.to_owned(),
            label: locale.copy().default_filter.to_owned(),
            group_title: String::new(),
            is_default: true,
        }
    }

    pub fn new(
        group_title: impl Into<String>,
        id: impl Into<String>,
        label: impl Into<String>,
    ) -> Self {
        Self {
            id: sanitize_id(id.into()),
            label: sanitize_single_line(&label.into(), MAX_TEXT_CHARS),
            group_title: sanitize_single_line(&group_title.into(), MAX_TEXT_CHARS),
            is_default: false,
        }
    }

    pub fn canonical_key(&self) -> String {
        if self.is_default {
            return format!("default:{}", DEFAULT_FILTER_KEY);
        }
        format!(
            "{}:{}:{}:{}:{}:{}",
            self.group_title.len(),
            self.group_title,
            self.id.len(),
            self.id,
            self.label.len(),
            self.label
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlinePlaylistFilterGroup {
    pub title: String,
    pub tags: Vec<OnlinePlaylistTag>,
}

impl OnlinePlaylistFilterGroup {
    pub fn new(title: impl Into<String>, tags: Vec<OnlinePlaylistTag>) -> Self {
        let title = sanitize_single_line(&title.into(), MAX_TEXT_CHARS);
        let tags = tags
            .into_iter()
            .filter(|t| !t.label.is_empty())
            .collect();
        Self { title, tags }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnlinePlaylistEmptyState {
    None,
    FilterNoResults(String),
    FavoritesEmpty,
    CatalogEmpty,
}

/// Immutable host-injected snapshot describing the entire `PlaylistPage`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlinePlaylistSnapshot {
    pub generation: u64,
    pub platform: OnlinePlaylistProvider,
    pub sort: OnlinePlaylistSort,
    pub selected_filter_key: String,
    pub selected_filter_label: String,
    pub filter_groups: Vec<OnlinePlaylistFilterGroup>,
    pub filter_open: bool,
    pub share_open: bool,
    pub filter_text: String,
    pub favorites_only: bool,
    pub favorite_ids: Vec<OnlinePlaylistId>,
    pub items: Vec<OnlinePlaylistItem>,
    pub busy: bool,
    pub catalog_loaded: bool,
    pub error: String,
    pub theme: OnlinePlaylistTheme,
    pub motion: OnlinePlaylistMotion,
    pub locale: OnlinePlaylistLocale,
    pub remember_scroll: bool,
    pub capabilities: OnlinePlaylistCapabilities,
    /// Optional provider display overrides (still kept in exact QML order).
    pub platform_labels: Option<[String; 5]>,
}

impl Default for OnlinePlaylistSnapshot {
    fn default() -> Self {
        Self {
            generation: 1,
            platform: OnlinePlaylistProvider::Kw,
            sort: OnlinePlaylistSort::Hot,
            selected_filter_key: format!("default:{}", DEFAULT_FILTER_KEY),
            selected_filter_label: DEFAULT_FILTER_LABEL_ZH.to_owned(),
            filter_groups: Vec::new(),
            filter_open: false,
            share_open: false,
            filter_text: String::new(),
            favorites_only: false,
            favorite_ids: Vec::new(),
            items: Vec::new(),
            busy: false,
            catalog_loaded: false,
            error: String::new(),
            theme: OnlinePlaylistTheme::default(),
            motion: OnlinePlaylistMotion::default(),
            locale: OnlinePlaylistLocale::ZhCn,
            remember_scroll: true,
            capabilities: OnlinePlaylistCapabilities::default(),
            platform_labels: None,
        }
    }
}

impl OnlinePlaylistSnapshot {
    pub fn provider_label(&self, provider: OnlinePlaylistProvider) -> &str {
        if let Some(ref overrides) = self.platform_labels {
            let s = overrides[provider.index()].trim();
            if !s.is_empty() {
                return s;
            }
        }
        provider.label(self.locale)
    }

    pub fn status_text(&self) -> String {
        if self.busy {
            self.locale.copy().loading.to_owned()
        } else {
            sanitize_single_line(&self.error, MAX_TEXT_CHARS)
        }
    }

    pub fn is_default_filter_selected(&self) -> bool {
        self.selected_filter_key.is_empty()
            || self.selected_filter_key == format!("default:{}", DEFAULT_FILTER_KEY)
            || self.selected_filter_label == DEFAULT_FILTER_LABEL_ZH
            || self.selected_filter_label == DEFAULT_FILTER_LABEL_EN
    }
}

/// Strictly gated controlled events emitted to Dot's host controller.
/// `ShareLinkSubmitted` carries the raw user-pasted trimmed string WITHOUT
/// network access, URL parsing, logging, or persistence.
#[derive(Clone, PartialEq)]
pub enum OnlinePlaylistEvent {
    SortSelected {
        sort: OnlinePlaylistSort,
        generation: u64,
    },
    PlatformSelected {
        platform: OnlinePlaylistProvider,
        generation: u64,
    },
    FilterPopoverChanged {
        open: bool,
        generation: u64,
    },
    FilterSelected {
        group_title: String,
        tag_id: String,
        label: String,
        is_default: bool,
        generation: u64,
    },
    FilterChanged {
        text: String,
        generation: u64,
    },
    CollectionActivated {
        id: OnlinePlaylistId,
        title: String,
        subtitle: String,
        frame_rect: OnlinePlaylistRect,
        artwork_rect: OnlinePlaylistRect,
        artwork_key: Option<String>,
        generation: u64,
    },
    ShareOpen {
        source: OnlinePlaylistProvider,
        generation: u64,
    },
    ShareClose {
        generation: u64,
    },
    ShareLinkSubmitted {
        source: OnlinePlaylistProvider,
        link: String,
        generation: u64,
    },
}

// Never format an arbitrary pasted link (which might contain private tokens).
impl std::fmt::Debug for OnlinePlaylistEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name=match self {
            Self::SortSelected{..}=>"SortSelected",Self::PlatformSelected{..}=>"PlatformSelected",
            Self::FilterPopoverChanged{..}=>"FilterPopoverChanged",Self::FilterSelected{..}=>"FilterSelected",
            Self::FilterChanged{..}=>"FilterChanged",Self::CollectionActivated{..}=>"CollectionActivated",
            Self::ShareOpen{..}=>"ShareOpen",Self::ShareClose{..}=>"ShareClose",
            Self::ShareLinkSubmitted{..}=>"ShareLinkSubmitted(<redacted>)",
        };
        f.write_str(name)
    }
}

/// Saved navigation state matching `PlaylistPage.qml:24-33`.
#[derive(Clone, Debug, PartialEq)]
pub struct OnlinePlaylistNavigationState {
    pub platform: OnlinePlaylistProvider,
    pub sort: OnlinePlaylistSort,
    pub selected_filter_key: String,
    pub selected_filter_label: String,
    pub share_source: OnlinePlaylistProvider,
    pub scroll_y: f32,
}

/// Frame-by-frame animation outputs for rendering (settled tracks keep `animating = false`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnlinePlaylistMotionFrame {
    pub toolbar_y: f32,
    pub toolbar_opacity: f32,
    pub mode_indicator_x: f32,
    pub platform_indicator_x: f32,
    pub share_source_indicator_x: f32,
    pub popover_y: f32,
    pub popover_opacity: f32,
    pub popover_scale: f32,
    pub popover_visible: bool,
    pub filter_btn_scale: f32,
    pub close_btn_scale: f32,
    pub share_btn_bg: u32,
    pub share_btn_scale: f32,
    pub cancel_btn_bg: u32,
    pub cancel_btn_scale: f32,
    pub submit_btn_bg: u32,
    pub submit_btn_scale: f32,
    pub animating: bool,
}

/// Pure UI state machine wrapping `Arc<OnlinePlaylistSnapshot>`.
pub struct OnlinePlaylistModel {
    snapshot: Arc<OnlinePlaylistSnapshot>,
    favorite_set: HashSet<String>,
    filtered_indices: Vec<usize>,
    empty_state: OnlinePlaylistEmptyState,
    scroll_y: f32,
    pending_scroll_restore: Option<f32>,
    scroll_revision: u64,
    platform_scroll_x: f32,
    hovered_item_key: Option<String>,
    pressed_item_key: Option<String>,
    selected_item_key: Option<String>,
    tile_scales: HashMap<String, ScalarTrack>,
    hovered_chip_key: Option<String>,
    chip_colors: HashMap<String, ColorTrack>,
    filter_btn_hovered: bool,
    filter_btn_pressed: bool,
    close_btn_hovered: bool,
    close_btn_pressed: bool,
    share_btn_hovered: bool,
    share_btn_pressed: bool,
    cancel_btn_hovered: bool,
    cancel_btn_pressed: bool,
    submit_btn_hovered: bool,
    submit_btn_pressed: bool,
    /// Local source selected inside the share modal (`PlaylistPage.qml:326`).
    share_source: OnlinePlaylistProvider,
    /// Transient user-pasted link draft (never logged, never persisted, cleared on close/submit).
    share_link_draft: String,
    entered: bool,
    host_reduced_motion: bool,
    last_layout: Option<OnlinePlaylistPageLayout>,
    pending_share_open_focus: bool,
    pending_share_return_focus: bool,
    pending_filter_open_focus: bool,
    pending_filter_return_focus: bool,
    // Animation tracks
    toolbar_y_track: ScalarTrack,
    toolbar_opacity_track: ScalarTrack,
    mode_tab_track: ScalarTrack,
    platform_tab_track: ScalarTrack,
    share_source_tab_track: ScalarTrack,
    popover_y_track: ScalarTrack,
    popover_opacity_track: ScalarTrack,
    popover_scale_track: ScalarTrack,
    filter_btn_scale_track: ScalarTrack,
    close_btn_scale_track: ScalarTrack,
    share_btn_bg_track: ColorTrack,
    share_btn_scale_track: ScalarTrack,
    cancel_btn_bg_track: ColorTrack,
    cancel_btn_scale_track: ScalarTrack,
    submit_btn_bg_track: ColorTrack,
    submit_btn_scale_track: ScalarTrack,
}

impl OnlinePlaylistModel {
    pub fn new(snapshot: Arc<OnlinePlaylistSnapshot>) -> Self {
        let palette = OnlinePlaylistPalette::for_theme(
            snapshot.theme.dark_mode,
            snapshot.theme.dark_artwork_canvas,
        );
        let initial_platform = snapshot.platform;
        let initial_sort = snapshot.sort;
        let initial_filter_open = snapshot.filter_open;
        let mut model = Self {
            favorite_set: build_favorite_set(&snapshot),
            filtered_indices: Vec::new(),
            empty_state: OnlinePlaylistEmptyState::None,
            scroll_y: 0.0,
            pending_scroll_restore: None,
            scroll_revision: 0,
            platform_scroll_x: 0.0,
            hovered_item_key: None,
            pressed_item_key: None,
            selected_item_key: None,
            tile_scales: HashMap::new(),
            hovered_chip_key: None,
            chip_colors: HashMap::new(),
            filter_btn_hovered: false,
            filter_btn_pressed: false,
            close_btn_hovered: false,
            close_btn_pressed: false,
            share_btn_hovered: false,
            share_btn_pressed: false,
            cancel_btn_hovered: false,
            cancel_btn_pressed: false,
            submit_btn_hovered: false,
            submit_btn_pressed: false,
            share_source: initial_platform,
            share_link_draft: String::new(),
            entered: false,
            host_reduced_motion: false,
            last_layout: None,
            pending_share_open_focus: snapshot.share_open,
            pending_share_return_focus: false,
            pending_filter_open_focus: initial_filter_open,
            pending_filter_return_focus: false,
            toolbar_y_track: ScalarTrack::settled(TOOLBAR_Y_INITIAL, EasingKind::OutCubic),
            toolbar_opacity_track: ScalarTrack::settled(0.0, EasingKind::OutCubic),
            mode_tab_track: ScalarTrack::settled(
                initial_sort.index() as f32,
                EasingKind::CubicBezier(TAB_SLIDE_BEZIER),
            ),
            platform_tab_track: ScalarTrack::settled(
                initial_platform.index() as f32,
                EasingKind::CubicBezier(TAB_SLIDE_BEZIER),
            ),
            share_source_tab_track: ScalarTrack::settled(
                initial_platform.index() as f32,
                EasingKind::CubicBezier(TAB_SLIDE_BEZIER),
            ),
            popover_y_track: ScalarTrack::settled(
                if initial_filter_open {
                    FILTER_POPOVER_Y_OPEN
                } else {
                    FILTER_POPOVER_Y_CLOSED
                },
                EasingKind::OutCubic,
            ),
            popover_opacity_track: ScalarTrack::settled(
                if initial_filter_open { 1.0 } else { 0.0 },
                EasingKind::OutCubic,
            ),
            popover_scale_track: ScalarTrack::settled(
                if initial_filter_open {
                    1.0
                } else {
                    FILTER_POPOVER_CLOSED_SCALE
                },
                EasingKind::OutCubic,
            ),
            filter_btn_scale_track: ScalarTrack::settled(1.0, EasingKind::CubicBezier(ROUND_BTN_SCALE_BEZIER)),
            close_btn_scale_track: ScalarTrack::settled(1.0, EasingKind::CubicBezier(ROUND_BTN_SCALE_BEZIER)),
            share_btn_bg_track: ColorTrack::settled(
                palette.share_trigger_bg_rgba(snapshot.share_open, false),
            ),
            share_btn_scale_track: ScalarTrack::settled(1.0, EasingKind::OutCubic),
            cancel_btn_bg_track: ColorTrack::settled(palette.ui_button_bg_rgba(false, false)),
            cancel_btn_scale_track: ScalarTrack::settled(1.0, EasingKind::OutCubic),
            submit_btn_bg_track: ColorTrack::settled(palette.ui_button_bg_rgba(false, false)),
            submit_btn_scale_track: ScalarTrack::settled(1.0, EasingKind::OutCubic),
            snapshot,
        };
        model.recompute_filtered();
        model
    }

    pub fn set_host_reduced_motion(&mut self, reduced: bool) {
        self.host_reduced_motion = reduced;
    }

    #[inline]
    fn effective_dur(&self, base_ms: f32) -> f32 {
        if self.host_reduced_motion {
            0.0
        } else {
            self.snapshot.motion.duration_ms(base_ms)
        }
    }

    #[inline]
    fn effective_dur_for(motion: OnlinePlaylistMotion, host_reduced: bool, base_ms: f32) -> f32 {
        if host_reduced {
            0.0
        } else {
            motion.duration_ms(base_ms)
        }
    }

    /// Triggers QML `Component.onCompleted { entered = true }` entry slide & fade.
    pub fn mark_entered(&mut self, now_ms: f64) {
        if self.entered {
            return;
        }
        self.entered = true;
        let slide_ms = self.effective_dur(ENTRY_SLIDE_MS);
        let fade_ms = self.effective_dur(ENTRY_FADE_MS);
        self.toolbar_y_track
            .retarget(TOOLBAR_Y_ENTERED, now_ms, slide_ms);
        self.toolbar_opacity_track.retarget(1.0, now_ms, fade_ms);
    }

    pub fn snapshot(&self) -> &Arc<OnlinePlaylistSnapshot> {
        &self.snapshot
    }

    pub fn filtered_indices(&self) -> &[usize] {
        &self.filtered_indices
    }

    pub fn filtered_count(&self) -> usize {
        self.filtered_indices.len()
    }

    pub fn filtered_item(&self, visible_index: usize) -> Option<&OnlinePlaylistItem> {
        let raw_idx = *self.filtered_indices.get(visible_index)?;
        self.snapshot.items.get(raw_idx)
    }

    pub fn is_favorite(&self, item: &OnlinePlaylistItem) -> bool {
        item.is_favorite || self.favorite_set.contains(&item.id.canonical_key())
    }

    pub fn empty_state(&self) -> &OnlinePlaylistEmptyState {
        &self.empty_state
    }

    pub fn share_source(&self) -> OnlinePlaylistProvider {
        self.share_source
    }

    pub fn share_link_draft(&self) -> &str {
        &self.share_link_draft
    }

    pub fn submit_enabled(&self) -> bool {
        !self.share_link_draft.trim().is_empty()
            && !self.snapshot.busy
            && self.snapshot.capabilities.allow_share_link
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

    pub fn platform_scroll_x(&self) -> f32 {
        self.platform_scroll_x
    }

    pub fn set_platform_scroll_x(&mut self, next_x: f32, max_x: f32) {
        let clamped_max = if max_x.is_finite() { max_x.max(0.0) } else { 0.0 };
        self.platform_scroll_x = if next_x.is_finite() {
            next_x.clamp(0.0, clamped_max)
        } else {
            0.0
        };
    }

    pub fn hovered_item_key(&self) -> Option<&str> {
        self.hovered_item_key.as_deref()
    }

    pub fn selected_item_key(&self) -> Option<&str> {
        self.selected_item_key.as_deref()
    }

    pub fn take_pending_share_open_focus(&mut self) -> bool {
        std::mem::take(&mut self.pending_share_open_focus)
    }

    pub fn take_pending_share_return_focus(&mut self) -> bool {
        std::mem::take(&mut self.pending_share_return_focus)
    }

    pub fn take_pending_filter_open_focus(&mut self) -> bool {
        std::mem::take(&mut self.pending_filter_open_focus)
    }

    pub fn take_pending_filter_return_focus(&mut self) -> bool {
        std::mem::take(&mut self.pending_filter_return_focus)
    }

    pub fn set_scroll_y(&mut self, raw_y: f32) {
        self.scroll_y = if raw_y.is_finite() {
            raw_y.max(0.0)
        } else {
            0.0
        };
    }

    pub fn set_last_layout(&mut self, layout: OnlinePlaylistPageLayout) {
        self.last_layout = Some(layout);
    }

    pub fn last_layout(&self) -> Option<&OnlinePlaylistPageLayout> {
        self.last_layout.as_ref()
    }

    /// Synchronizes an immutable host snapshot, returning `true` if the view
    /// should immediately reset/update its scroll handle offset.
    pub fn sync_snapshot(&mut self, next: Arc<OnlinePlaylistSnapshot>, now_ms: f64) -> bool {
        let prev = self.snapshot.clone();
        let palette = OnlinePlaylistPalette::for_theme(
            next.theme.dark_mode,
            next.theme.dark_artwork_canvas,
        );
        let scope_changed = prev.platform != next.platform
            || prev.sort != next.sort
            || prev.selected_filter_key != next.selected_filter_key
            || prev.favorites_only != next.favorites_only;
        let filter_text_changed = prev.filter_text != next.filter_text;

        let tab_ms = Self::effective_dur_for(next.motion, self.host_reduced_motion, TAB_SLIDE_MS);
        self.mode_tab_track
            .retarget(next.sort.index() as f32, now_ms, tab_ms);
        self.platform_tab_track
            .retarget(next.platform.index() as f32, now_ms, tab_ms);

        // Popover transition + focus choreography
        if prev.filter_open != next.filter_open {
            if next.filter_open {
                self.pending_filter_open_focus = true;
                self.pending_filter_return_focus = false;
            } else {
                self.pending_filter_open_focus = false;
                self.pending_filter_return_focus = true;
                self.hovered_chip_key = None;
            }
            let pos_ms = Self::effective_dur_for(
                next.motion,
                self.host_reduced_motion,
                FILTER_POPOVER_MOTION_MS,
            );
            let op_ms = Self::effective_dur_for(
                next.motion,
                self.host_reduced_motion,
                FILTER_POPOVER_OPACITY_MS,
            );
            self.popover_y_track.retarget(
                if next.filter_open {
                    FILTER_POPOVER_Y_OPEN
                } else {
                    FILTER_POPOVER_Y_CLOSED
                },
                now_ms,
                pos_ms,
            );
            self.popover_opacity_track
                .retarget(if next.filter_open { 1.0 } else { 0.0 }, now_ms, op_ms);
            self.popover_scale_track.retarget(
                if next.filter_open {
                    1.0
                } else {
                    FILTER_POPOVER_CLOSED_SCALE
                },
                now_ms,
                pos_ms,
            );
        }

        // Share dialog transition + focus-return + transient link hygiene
        if !prev.share_open && next.share_open {
            // `PlaylistPage.qml:171`: default share source tracks active platform on open.
            self.share_source = next.platform;
            self.share_source_tab_track.snap(next.platform.index() as f32);
            self.share_link_draft.clear();
            self.pending_share_open_focus = true;
            self.pending_share_return_focus = false;
            self.close_btn_hovered = false;
            self.close_btn_pressed = false;
            self.cancel_btn_hovered = false;
            self.cancel_btn_pressed = false;
            self.submit_btn_hovered = false;
            self.submit_btn_pressed = false;
        } else if prev.share_open && !next.share_open {
            // Clear pasted link immediately on close so stale URLs never linger.
            self.share_link_draft.clear();
            self.pending_share_open_focus = false;
            self.pending_share_return_focus = true;
            self.close_btn_hovered = false;
            self.close_btn_pressed = false;
            self.cancel_btn_hovered = false;
            self.cancel_btn_pressed = false;
            self.submit_btn_hovered = false;
            self.submit_btn_pressed = false;
        }

        let btn_color_ms =
            Self::effective_dur_for(next.motion, self.host_reduced_motion, UI_BTN_COLOR_MS);
        self.share_btn_bg_track.retarget(
            palette.share_trigger_bg_rgba(next.share_open, self.share_btn_hovered),
            now_ms,
            btn_color_ms,
        );

        self.favorite_set = build_favorite_set(&next);
        self.snapshot = next;
        self.recompute_filtered();
        self.prune_transient_item_state();

        let mut reset_scroll = false;
        if !self.snapshot.remember_scroll {
            self.scroll_y = 0.0;
            self.pending_scroll_restore = None;
            self.scroll_revision = self.scroll_revision.wrapping_add(1);
            reset_scroll = true;
        } else if scope_changed || filter_text_changed {
            self.scroll_y = 0.0;
            self.pending_scroll_restore = None;
            self.scroll_revision = self.scroll_revision.wrapping_add(1);
            reset_scroll = true;
        }
        reset_scroll
    }

    /// Saves navigation state (`PlaylistPage.qml:24-27`). Share link draft is NEVER saved.
    pub fn save_navigation_state(&self) -> OnlinePlaylistNavigationState {
        OnlinePlaylistNavigationState {
            platform: self.snapshot.platform,
            sort: self.snapshot.sort,
            selected_filter_key: self.snapshot.selected_filter_key.clone(),
            selected_filter_label: self.snapshot.selected_filter_label.clone(),
            share_source: self.share_source,
            scroll_y: if self.snapshot.remember_scroll {
                self.scroll_y.max(0.0)
            } else {
                0.0
            },
        }
    }

    /// Restores navigation state (`PlaylistPage.qml:28-33`), completing entry animations immediately.
    pub fn restore_navigation_state(&mut self, saved: &OnlinePlaylistNavigationState) -> bool {
        self.entered = true;
        self.toolbar_y_track.snap(TOOLBAR_Y_ENTERED);
        self.toolbar_opacity_track.snap(1.0);
        self.share_source = saved.share_source;
        self.share_source_tab_track
            .snap(saved.share_source.index() as f32);
        let target_y = if self.snapshot.remember_scroll && saved.scroll_y.is_finite() {
            saved.scroll_y.max(0.0)
        } else {
            0.0
        };
        self.scroll_y = target_y;
        self.pending_scroll_restore = Some(target_y);
        self.scroll_revision = self.scroll_revision.wrapping_add(1);
        true
    }

    pub fn resolve_scroll_for_layout(&mut self, layout: &OnlinePlaylistPageLayout, raw_y: f32) -> f32 {
        let content_h = total_scroll_height(
            self.filtered_indices.len(),
            GRID_COLUMNS,
            layout.metrics.cell_height,
        );
        let requested = if let Some(pending) = self.pending_scroll_restore.take() {
            if self.snapshot.remember_scroll {
                pending
            } else {
                0.0
            }
        } else if !self.snapshot.remember_scroll {
            0.0
        } else {
            raw_y
        };
        let clamped = clamp_scroll_offset(requested, layout.grid.height, content_h);
        self.scroll_y = clamped;
        clamped
    }

    // -----------------------------------------------------------------------
    // Pointer / hover / press state setters
    // -----------------------------------------------------------------------

    pub fn set_item_hovered(&mut self, key: Option<String>, now_ms: f64) {
        if self.hovered_item_key == key {
            return;
        }
        let prev = self.hovered_item_key.take();
        self.hovered_item_key = key.clone();
        if let Some(p) = prev {
            self.retarget_tile_scale(&p, now_ms);
        }
        if let Some(ref k) = key {
            self.retarget_tile_scale(k, now_ms);
        }
    }

    pub fn set_item_pressed(&mut self, key: Option<String>, now_ms: f64) {
        if self.pressed_item_key == key {
            return;
        }
        let prev = self.pressed_item_key.take();
        self.pressed_item_key = key.clone();
        if let Some(p) = prev {
            self.retarget_tile_scale(&p, now_ms);
        }
        if let Some(ref k) = key {
            self.retarget_tile_scale(k, now_ms);
        }
    }

    pub fn tile_scale(&self, canonical_key: &str) -> f32 {
        self.tile_scales
            .get(canonical_key)
            .map_or(1.0, ScalarTrack::value)
    }

    pub fn set_chip_hovered(&mut self, chip_key: Option<String>, selected_key: &str, now_ms: f64) {
        if self.hovered_chip_key == chip_key {
            return;
        }
        let palette = OnlinePlaylistPalette::for_theme(
            self.snapshot.theme.dark_mode,
            self.snapshot.theme.dark_artwork_canvas,
        );
        let dur = self.effective_dur(FILTER_CHIP_COLOR_MS);
        let prev = self.hovered_chip_key.take();
        self.hovered_chip_key = chip_key.clone();
        if let Some(p) = prev {
            let sel = p == selected_key;
            let track = self
                .chip_colors
                .entry(p)
                .or_insert_with(|| ColorTrack::settled(palette.chip_bg_rgba(sel, true)));
            track.retarget(palette.chip_bg_rgba(sel, false), now_ms, dur);
        }
        if let Some(k) = chip_key {
            let sel = k == selected_key;
            let track = self
                .chip_colors
                .entry(k)
                .or_insert_with(|| ColorTrack::settled(palette.chip_bg_rgba(sel, false)));
            track.retarget(palette.chip_bg_rgba(sel, true), now_ms, dur);
        }
    }

    pub fn chip_bg_rgba(&self, chip_key: &str, selected: bool) -> u32 {
        if let Some(track) = self.chip_colors.get(chip_key) {
            track.value()
        } else {
            let palette = OnlinePlaylistPalette::for_theme(
                self.snapshot.theme.dark_mode,
                self.snapshot.theme.dark_artwork_canvas,
            );
            palette.chip_bg_rgba(selected, self.hovered_chip_key.as_deref() == Some(chip_key))
        }
    }

    pub fn set_filter_button_pointer(&mut self, hovered: bool, pressed: bool, now_ms: f64) {
        self.filter_btn_hovered = hovered;
        self.filter_btn_pressed = pressed && hovered;
        let target = round_btn_target_scale(self.filter_btn_hovered, self.filter_btn_pressed);
        let dur = self.effective_dur(ROUND_BTN_SCALE_MS);
        self.filter_btn_scale_track.retarget(target, now_ms, dur);
    }

    pub fn set_close_button_pointer(&mut self, hovered: bool, pressed: bool, now_ms: f64) {
        self.close_btn_hovered = hovered;
        self.close_btn_pressed = pressed && hovered;
        let target = round_btn_target_scale(self.close_btn_hovered, self.close_btn_pressed);
        let dur = self.effective_dur(ROUND_BTN_SCALE_MS);
        self.close_btn_scale_track.retarget(target, now_ms, dur);
    }

    pub fn set_share_button_pointer(&mut self, hovered: bool, pressed: bool, now_ms: f64) {
        let enabled = self.snapshot.capabilities.allow_share_link;
        self.share_btn_hovered = hovered && enabled;
        self.share_btn_pressed = pressed && hovered && enabled;
        let palette = OnlinePlaylistPalette::for_theme(
            self.snapshot.theme.dark_mode,
            self.snapshot.theme.dark_artwork_canvas,
        );
        self.share_btn_bg_track.retarget(
            palette.share_trigger_bg_rgba(self.snapshot.share_open, self.share_btn_hovered),
            now_ms,
            self.effective_dur(UI_BTN_COLOR_MS),
        );
        self.share_btn_scale_track.retarget(
            if self.share_btn_pressed {
                UI_BTN_PRESS_SCALE
            } else {
                1.0
            },
            now_ms,
            self.effective_dur(UI_BTN_SCALE_MS),
        );
    }

    pub fn set_cancel_button_pointer(&mut self, hovered: bool, pressed: bool, now_ms: f64) {
        self.cancel_btn_hovered = hovered;
        self.cancel_btn_pressed = pressed && hovered;
        let palette = OnlinePlaylistPalette::for_theme(
            self.snapshot.theme.dark_mode,
            self.snapshot.theme.dark_artwork_canvas,
        );
        self.cancel_btn_bg_track.retarget(
            palette.ui_button_bg_rgba(self.cancel_btn_hovered, self.cancel_btn_pressed),
            now_ms,
            self.effective_dur(UI_BTN_COLOR_MS),
        );
        self.cancel_btn_scale_track.retarget(
            if self.cancel_btn_pressed {
                UI_BTN_PRESS_SCALE
            } else {
                1.0
            },
            now_ms,
            self.effective_dur(UI_BTN_SCALE_MS),
        );
    }

    pub fn set_submit_button_pointer(&mut self, hovered: bool, pressed: bool, now_ms: f64) {
        let enabled = self.submit_enabled();
        self.submit_btn_hovered = hovered && enabled;
        self.submit_btn_pressed = pressed && hovered && enabled;
        let palette = OnlinePlaylistPalette::for_theme(
            self.snapshot.theme.dark_mode,
            self.snapshot.theme.dark_artwork_canvas,
        );
        self.submit_btn_bg_track.retarget(
            palette.ui_button_bg_rgba(self.submit_btn_hovered, self.submit_btn_pressed),
            now_ms,
            self.effective_dur(UI_BTN_COLOR_MS),
        );
        self.submit_btn_scale_track.retarget(
            if self.submit_btn_pressed {
                UI_BTN_PRESS_SCALE
            } else {
                1.0
            },
            now_ms,
            self.effective_dur(UI_BTN_SCALE_MS),
        );
    }

    /// Updates local share-modal source (`PlaylistPage.qml:326`) without mutating
    /// `snapshot.platform` or issuing any network call.
    pub fn select_share_source(
        &mut self,
        source: OnlinePlaylistProvider,
        now_ms: f64,
    ) -> bool {
        if !self.snapshot.share_open || !self.snapshot.capabilities.allow_share_link {
            return false;
        }
        self.share_source = source;
        let dur = self.effective_dur(TAB_SLIDE_MS);
        self.share_source_tab_track
            .retarget(source.index() as f32, now_ms, dur);
        true
    }

    /// Sets the transient pasted share-link draft (clamped, control-char stripped).
    /// Never logged or persisted.
    pub fn set_share_link_draft(&mut self, raw: &str) -> String {
        let cleaned = sanitize_single_line(raw, MAX_SHARE_LINK_CHARS);
        self.share_link_draft = cleaned.clone();
        cleaned
    }

    /// Moves grid selection by `(delta_col, delta_row)` for keyboard navigation.
    pub fn move_selection(&mut self, delta_col: i32, delta_row: i32) -> Option<usize> {
        if self.snapshot.share_open || self.snapshot.filter_open {
            return None;
        }
        let count = self.filtered_indices.len();
        if count == 0 {
            self.selected_item_key = None;
            return None;
        }
        let current_idx = self.selected_item_key.as_deref().and_then(|key| {
            self.filtered_indices.iter().position(|&raw_idx| {
                self.snapshot
                    .items
                    .get(raw_idx)
                    .is_some_and(|item| item.id.canonical_key() == key)
            })
        });
        let next_idx = match current_idx {
            None => 0,
            Some(idx) => {
                let delta = delta_row.saturating_mul(GRID_COLUMNS as i32).saturating_add(delta_col);
                let target = (idx as isize + delta as isize).clamp(0, (count - 1) as isize);
                target as usize
            }
        };
        if let Some(item) = self.filtered_item(next_idx) {
            self.selected_item_key = Some(item.id.canonical_key());
            Some(next_idx)
        } else {
            None
        }
    }

    // -----------------------------------------------------------------------
    // Strictly gated event resolvers (generation, capability, identity, empty)
    // -----------------------------------------------------------------------

    pub fn resolve_sort_selected(
        &self,
        sort: OnlinePlaylistSort,
        generation: u64,
    ) -> Option<OnlinePlaylistEvent> {
        if generation != self.snapshot.generation || !self.snapshot.capabilities.allow_sort {
            return None;
        }
        Some(OnlinePlaylistEvent::SortSelected { sort, generation })
    }

    pub fn resolve_platform_selected(
        &self,
        platform: OnlinePlaylistProvider,
        generation: u64,
    ) -> Option<OnlinePlaylistEvent> {
        if generation != self.snapshot.generation
            || !self.snapshot.capabilities.allow_platform_switch
        {
            return None;
        }
        Some(OnlinePlaylistEvent::PlatformSelected {
            platform,
            generation,
        })
    }

    pub fn resolve_filter_popover_changed(
        &self,
        open: bool,
        generation: u64,
    ) -> Option<OnlinePlaylistEvent> {
        if generation != self.snapshot.generation {
            return None;
        }
        if open && !self.snapshot.capabilities.allow_filter_tags {
            return None;
        }
        Some(OnlinePlaylistEvent::FilterPopoverChanged { open, generation })
    }

    pub fn resolve_filter_selected(
        &self,
        tag: &OnlinePlaylistTag,
        generation: u64,
    ) -> Option<OnlinePlaylistEvent> {
        if generation != self.snapshot.generation || !self.snapshot.capabilities.allow_filter_tags {
            return None;
        }
        let label = sanitize_single_line(&tag.label, MAX_TEXT_CHARS);
        if label.is_empty() {
            return None;
        }
        Some(OnlinePlaylistEvent::FilterSelected {
            group_title: sanitize_single_line(&tag.group_title, MAX_TEXT_CHARS),
            tag_id: sanitize_id(tag.id.clone()),
            label,
            is_default: tag.is_default,
            generation,
        })
    }

    pub fn resolve_filter_changed(
        &self,
        raw_filter: &str,
        generation: u64,
    ) -> Option<OnlinePlaylistEvent> {
        if generation != self.snapshot.generation || !self.snapshot.capabilities.allow_text_filter {
            return None;
        }
        Some(OnlinePlaylistEvent::FilterChanged {
            text: normalize_filter_text(raw_filter),
            generation,
        })
    }

    pub fn resolve_collection_activated(
        &self,
        id: &OnlinePlaylistId,
        layout: &OnlinePlaylistPageLayout,
        generation: u64,
    ) -> Option<OnlinePlaylistEvent> {
        if generation != self.snapshot.generation
            || !self.snapshot.capabilities.allow_open_collection
            || self.snapshot.share_open
            || self.snapshot.filter_open
            || !id.is_valid()
            || id.provider != self.snapshot.platform
        {
            return None;
        }
        let key = id.canonical_key();
        let visible_pos = self.filtered_indices.iter().position(|&raw_idx| {
            self.snapshot
                .items
                .get(raw_idx)
                .is_some_and(|item| item.id.canonical_key() == key)
        })?;
        let item = self.filtered_item(visible_pos)?;
        let (frame_rect, artwork_rect) =
            tile_rects_in_page(layout, self.scroll_y, visible_pos, self.filtered_indices.len())?;
        Some(OnlinePlaylistEvent::CollectionActivated {
            id: item.id.clone(),
            title: item.title.clone(),
            subtitle: item.subtitle.clone(),
            frame_rect,
            artwork_rect,
            artwork_key: item.artwork_key().map(str::to_owned),
            generation,
        })
    }

    pub fn resolve_selected_activation(
        &self,
        layout: &OnlinePlaylistPageLayout,
        generation: u64,
    ) -> Option<OnlinePlaylistEvent> {
        let key = self.selected_item_key.as_deref()?;
        let item = self
            .filtered_indices
            .iter()
            .filter_map(|&raw_idx| self.snapshot.items.get(raw_idx))
            .find(|item| item.id.canonical_key() == key)?;
        self.resolve_collection_activated(&item.id, layout, generation)
    }

    pub fn resolve_share_open(&self, generation: u64) -> Option<OnlinePlaylistEvent> {
        if generation != self.snapshot.generation || !self.snapshot.capabilities.allow_share_link {
            return None;
        }
        Some(OnlinePlaylistEvent::ShareOpen {
            source: self.snapshot.platform,
            generation,
        })
    }

    pub fn resolve_share_close(&self, generation: u64) -> Option<OnlinePlaylistEvent> {
        if generation != self.snapshot.generation {
            return None;
        }
        Some(OnlinePlaylistEvent::ShareClose { generation })
    }

    /// Validates share submission gates (generation, modal open, capability,
    /// non-busy, non-empty trimmed link) and returns the exact raw string for
    /// Dot's host to safely validate/parse/fetch. Clears local draft on success.
    pub fn resolve_share_link_submit(
        &mut self,
        generation: u64,
    ) -> Option<OnlinePlaylistEvent> {
        if generation != self.snapshot.generation
            || !self.snapshot.share_open
            || self.snapshot.busy
            || !self.snapshot.capabilities.allow_share_link
        {
            return None;
        }
        let trimmed = self.share_link_draft.trim().to_owned();
        if trimmed.is_empty() {
            return None;
        }
        self.share_link_draft.clear();
        Some(OnlinePlaylistEvent::ShareLinkSubmitted {
            source: self.share_source,
            link: trimmed,
            generation,
        })
    }

    // -----------------------------------------------------------------------
    // Animation advancement (zero idle redraws when all tracks are settled)
    // -----------------------------------------------------------------------

    pub fn advance_motion(&mut self, now_ms: f64) -> OnlinePlaylistMotionFrame {
        let mut animating = false;

        let (toolbar_y, a) = self.toolbar_y_track.advance(now_ms);
        animating |= a;
        let (toolbar_opacity, a) = self.toolbar_opacity_track.advance(now_ms);
        animating |= a;
        let (mode_indicator_x, a) = self.mode_tab_track.advance(now_ms);
        animating |= a;
        let (platform_indicator_x, a) = self.platform_tab_track.advance(now_ms);
        animating |= a;
        let (share_source_indicator_x, a) = self.share_source_tab_track.advance(now_ms);
        animating |= a;
        let (popover_y, a) = self.popover_y_track.advance(now_ms);
        animating |= a;
        let (popover_opacity, a) = self.popover_opacity_track.advance(now_ms);
        animating |= a;
        let (popover_scale, a) = self.popover_scale_track.advance(now_ms);
        animating |= a;
        let (filter_btn_scale, a) = self.filter_btn_scale_track.advance(now_ms);
        animating |= a;
        let (close_btn_scale, a) = self.close_btn_scale_track.advance(now_ms);
        animating |= a;
        let (share_btn_bg, a) = self.share_btn_bg_track.advance(now_ms);
        animating |= a;
        let (share_btn_scale, a) = self.share_btn_scale_track.advance(now_ms);
        animating |= a;
        let (cancel_btn_bg, a) = self.cancel_btn_bg_track.advance(now_ms);
        animating |= a;
        let (cancel_btn_scale, a) = self.cancel_btn_scale_track.advance(now_ms);
        animating |= a;
        let (submit_btn_bg, a) = self.submit_btn_bg_track.advance(now_ms);
        animating |= a;
        let (submit_btn_scale, a) = self.submit_btn_scale_track.advance(now_ms);
        animating |= a;

        // Advance active tile scales and evict settled 1.0 tracks to stay O(active).
        let mut tile_done = Vec::new();
        for (key, track) in self.tile_scales.iter_mut() {
            let (val, active) = track.advance(now_ms);
            animating |= active;
            if !active && (val - 1.0).abs() <= 1e-4 {
                tile_done.push(key.clone());
            }
        }
        for key in tile_done {
            self.tile_scales.remove(&key);
        }

        // Advance active chip color transitions.
        let mut chip_done = Vec::new();
        for (key, track) in self.chip_colors.iter_mut() {
            let (_, active) = track.advance(now_ms);
            animating |= active;
            if !active {
                chip_done.push(key.clone());
            }
        }
        for key in chip_done {
            self.chip_colors.remove(&key);
        }

        OnlinePlaylistMotionFrame {
            toolbar_y,
            toolbar_opacity,
            mode_indicator_x,
            platform_indicator_x,
            share_source_indicator_x,
            popover_y,
            popover_opacity,
            popover_scale,
            popover_visible: popover_opacity > FILTER_POPOVER_MIN_VISIBLE_OPACITY,
            filter_btn_scale,
            close_btn_scale,
            share_btn_bg,
            share_btn_scale,
            cancel_btn_bg,
            cancel_btn_scale,
            submit_btn_bg,
            submit_btn_scale,
            animating,
        }
    }

    // -----------------------------------------------------------------------
    // Internals
    // -----------------------------------------------------------------------

    fn retarget_tile_scale(&mut self, key: &str, now_ms: f64) {
        let target = if self.pressed_item_key.as_deref() == Some(key) {
            TILE_PRESS_SCALE
        } else if self.hovered_item_key.as_deref() == Some(key) {
            TILE_HOVER_SCALE
        } else {
            1.0
        };
        let dur = self.effective_dur(TILE_SCALE_MS);
        let track = self
            .tile_scales
            .entry(key.to_owned())
            .or_insert_with(|| ScalarTrack::settled(1.0, EasingKind::OutCubic));
        track.retarget(target, now_ms, dur);
    }

    fn recompute_filtered(&mut self) {
        let term = normalize_filter_text(&self.snapshot.filter_text).to_lowercase();
        let has_term = !term.is_empty();
        let favorites_only = self.snapshot.favorites_only;
        self.filtered_indices.clear();

        for (idx, item) in self.snapshot.items.iter().enumerate() {
            if !item.id.is_valid() || item.id.provider != self.snapshot.platform {
                continue;
            }
            if favorites_only
                && !item.is_favorite
                && !self.favorite_set.contains(&item.id.canonical_key())
            {
                continue;
            }
            if has_term && !item.title.to_lowercase().contains(&term) {
                continue;
            }
            self.filtered_indices.push(idx);
        }

        self.empty_state = if !self.filtered_indices.is_empty() {
            OnlinePlaylistEmptyState::None
        } else if has_term {
            // Match `PlaylistPage.qml:185-186` exact semantics: display sanitized query when no match.
            OnlinePlaylistEmptyState::FilterNoResults(normalize_filter_text(
                &self.snapshot.filter_text,
            ))
        } else if self.snapshot.busy || !self.snapshot.error.trim().is_empty() {
            OnlinePlaylistEmptyState::None
        } else if favorites_only {
            OnlinePlaylistEmptyState::FavoritesEmpty
        } else if self.snapshot.catalog_loaded {
            OnlinePlaylistEmptyState::CatalogEmpty
        } else {
            OnlinePlaylistEmptyState::None
        };
    }

    fn prune_transient_item_state(&mut self) {
        let valid: HashSet<String> = self
            .filtered_indices
            .iter()
            .filter_map(|&idx| self.snapshot.items.get(idx))
            .map(|item| item.id.canonical_key())
            .collect();
        if self
            .hovered_item_key
            .as_deref()
            .is_some_and(|k| !valid.contains(k))
        {
            self.hovered_item_key = None;
        }
        if self
            .pressed_item_key
            .as_deref()
            .is_some_and(|k| !valid.contains(k))
        {
            self.pressed_item_key = None;
        }
        if self
            .selected_item_key
            .as_deref()
            .is_some_and(|k| !valid.contains(k))
        {
            self.selected_item_key = None;
        }
        self.tile_scales.retain(|k, _| valid.contains(k));
    }
}

fn build_favorite_set(snapshot: &OnlinePlaylistSnapshot) -> HashSet<String> {
    snapshot
        .favorite_ids
        .iter()
        .filter(|id| id.is_valid())
        .map(OnlinePlaylistId::canonical_key)
        .collect()
}

const fn round_btn_target_scale(hovered: bool, pressed: bool) -> f32 {
    if pressed {
        ROUND_BTN_PRESS_SCALE
    } else if hovered {
        ROUND_BTN_HOVER_SCALE
    } else {
        1.0
    }
}

pub fn sanitize_single_line(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .filter(|ch| !ch.is_control())
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_owned()
}

pub fn sanitize_id(raw: String) -> String {
    raw.chars()
        .filter(|ch| !ch.is_control() && !ch.is_whitespace())
        .take(MAX_TEXT_CHARS)
        .collect()
}

pub fn normalize_filter_text(raw: &str) -> String {
    sanitize_single_line(raw, MAX_FILTER_CHARS)
}
