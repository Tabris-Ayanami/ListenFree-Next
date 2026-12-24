//! Controlled state model, structured identities, localized copy, navigation
//! scroll clamping, sparse pointer animators, and strict event validation for
//! ListenFree's original `DiscoverPage.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/DiscoverPage.qml` (lines 1-261)
//! - `music_player_desktop/components/SongRow.qml` (lines 31-149)
//! - `music_player_desktop/components/SongContextMenu.qml` (lines 18-32)
//! - `music_player_desktop/components/ScrollPosition.qml` (lines 11-50)
//! - `music_player_desktop/translations/en_US.json`
//!
//! Zero GPUI or external crate dependencies so this module compiles and tests
//! standalone under `rustc --edition=2024 --test -D warnings`.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use super::layout::{
    self, CHART_PREVIEW_MAX_COUNT, CHART_SLIDE_DURATION_MS, COLLECTION_CARD_PRESS_SCALE,
    COLLECTION_CARD_SCALE_MS, DiscoverPalette, DiscoverRect, EasingKind, MAX_RECOMMENDATIONS,
    ROUND_BTN_HOVER_SCALE, ROUND_BTN_PRESS_SCALE, ROUND_BTN_SCALE_MS, RecommendationTransition,
    ScalarAnimator, UI_BTN_PRESS_SCALE, UI_BTN_SCALE_MS,
};

// ---------------------------------------------------------------------------
// Localized strings (`DiscoverPage.qml`, `SongRow.qml`, `translations/en_US.json`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DiscoverLocale {
    #[default]
    Chinese,
    English,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiscoverCopy {
    pub recommendations_heading: &'static str,
    pub default_recommendations_source: &'static str,
    pub refresh_tooltip: &'static str,
    pub recommendations_loading: &'static str,
    pub recommendations_empty: &'static str,
    pub more_charts: &'static str,
    pub charts_loading: &'static str,
    pub charts_empty: &'static str,
    pub charts_back_tooltip: &'static str,
    pub default_charts_heading: &'static str,
    pub charts_scroll_hint: &'static str,
    pub daily_heading: &'static str,
    pub daily_loading: &'static str,
    pub daily_empty: &'static str,
    pub history_heading: &'static str,
    pub history_clear: &'static str,
    pub history_empty_hint: &'static str,
    pub unknown_track: &'static str,
    pub unknown_artist: &'static str,
    pub unknown_album: &'static str,
    pub play_now_tooltip: &'static str,
    pub download_tooltip: &'static str,
    pub download_local_tooltip: &'static str,
    pub favorite_tooltip: &'static str,
    pub unfavorite_tooltip: &'static str,
    pub play_next_tooltip: &'static str,
}

pub const COPY_ZH: DiscoverCopy = DiscoverCopy {
    recommendations_heading: "推荐歌单",
    default_recommendations_source: "网易云音乐",
    refresh_tooltip: "刷新推荐",
    recommendations_loading: "正在加载推荐歌单…",
    recommendations_empty: "暂时没有推荐歌单",
    more_charts: "查看更多",
    charts_loading: "正在加载榜单…",
    charts_empty: "榜单暂时无法加载",
    charts_back_tooltip: "返回",
    default_charts_heading: "网易云榜单",
    charts_scroll_hint: "横向滚动，发现更多榜单",
    daily_heading: "每日推荐",
    daily_loading: "正在加载每日推荐…",
    daily_empty: "每日推荐暂时无法加载",
    history_heading: "搜索历史",
    history_clear: "清除",
    history_empty_hint: "搜索过的关键词会留在这里",
    unknown_track: "未知歌曲",
    unknown_artist: "未知艺术家",
    unknown_album: "未知专辑",
    play_now_tooltip: "立即播放",
    download_tooltip: "下载",
    download_local_tooltip: "本地歌曲无需下载",
    favorite_tooltip: "收藏",
    unfavorite_tooltip: "取消收藏",
    play_next_tooltip: "下一首播放",
};

pub const COPY_EN: DiscoverCopy = DiscoverCopy {
    recommendations_heading: "Recommended playlists",
    default_recommendations_source: "NetEase Cloud Music",
    refresh_tooltip: "Refresh recommendations",
    recommendations_loading: "Loading recommended playlists…",
    recommendations_empty: "No recommended playlists yet",
    more_charts: "See all",
    charts_loading: "Loading charts…",
    charts_empty: "Charts are temporarily unavailable",
    charts_back_tooltip: "Back",
    default_charts_heading: "NetEase charts",
    charts_scroll_hint: "Scroll horizontally for more charts",
    daily_heading: "Daily recommendations",
    daily_loading: "Loading daily recommendations…",
    daily_empty: "Daily recommendations are temporarily unavailable",
    history_heading: "Search history",
    history_clear: "Clear",
    history_empty_hint: "Search terms appear here",
    unknown_track: "Unknown track",
    unknown_artist: "Unknown artist",
    unknown_album: "Unknown album",
    play_now_tooltip: "Play now",
    download_tooltip: "Download",
    download_local_tooltip: "Local tracks are already on this device",
    favorite_tooltip: "Favorite",
    unfavorite_tooltip: "Remove favorite",
    play_next_tooltip: "Play next",
};

impl DiscoverLocale {
    pub const fn copy(self) -> DiscoverCopy {
        match self {
            Self::Chinese => COPY_ZH,
            Self::English => COPY_EN,
        }
    }
}

/// `DiscoverPage.qml:69-72` play-count formatting.
pub fn format_play_count(play_count: Option<u64>, locale: DiscoverLocale) -> String {
    let n = play_count.unwrap_or(0);
    match locale {
        DiscoverLocale::Chinese => {
            if n >= 100_000_000 {
                format!("{:.1}亿播放", n as f64 / 100_000_000.0)
            } else if n >= 10_000 {
                format!("{:.1}万播放", n as f64 / 10_000.0)
            } else {
                format!("{n}次播放")
            }
        }
        DiscoverLocale::English => {
            if n >= 1_000_000_000 {
                format!("{:.1}B plays", n as f64 / 1_000_000_000.0)
            } else if n >= 1_000_000 {
                format!("{:.1}M plays", n as f64 / 1_000_000.0)
            } else if n >= 10_000 {
                format!("{:.1}K plays", n as f64 / 1_000.0)
            } else {
                format!("{n} plays")
            }
        }
    }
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

/// `SongRow.qml:108`: appends ` · <album>` in compact mode when album is present.
pub fn format_track_subtitle(
    artist: &str,
    album: &str,
    compact: bool,
    locale: DiscoverLocale,
) -> String {
    let copy = locale.copy();
    let clean_artist = sanitize_single_line_text(artist);
    let artist_label = if clean_artist.is_empty() {
        copy.unknown_artist
    } else {
        clean_artist.as_str()
    };
    let clean_album = sanitize_single_line_text(album);
    if compact && !clean_album.is_empty() {
        format!("{artist_label} · {clean_album}")
    } else {
        artist_label.to_owned()
    }
}

/// Strips control characters and collapses whitespace for single-line labels.
pub fn sanitize_single_line_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut pending_space = false;
    for ch in input.chars() {
        if ch.is_control() || ch.is_whitespace() {
            if !out.is_empty() {
                pending_space = true;
            }
        } else {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(ch);
        }
    }
    out
}

/// Preserves newlines while stripping other control characters for error text.
pub fn sanitize_multiline_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if ch == '\n' || !ch.is_control() {
            out.push(ch);
        }
    }
    out.trim().to_owned()
}

// ---------------------------------------------------------------------------
// Structured identities (collision-free; collections separated from tracks)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct DiscoverProviderId(String);

impl DiscoverProviderId {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into().trim().to_owned())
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiscoverCollectionKind {
    Playlist,
    Chart,
    Album,
}

impl DiscoverCollectionKind {
    pub const fn id_str(self) -> &'static str {
        match self {
            Self::Playlist => "playlist",
            Self::Chart => "chart",
            Self::Album => "album",
        }
    }
}

/// Structured identity for playlists, charts, and albums.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DiscoverCollectionId {
    pub provider: DiscoverProviderId,
    pub kind: DiscoverCollectionKind,
    pub id: String,
}

impl DiscoverCollectionId {
    pub fn new(
        provider: DiscoverProviderId,
        kind: DiscoverCollectionKind,
        id: impl Into<String>,
    ) -> Self {
        Self {
            provider,
            kind,
            id: id.into(),
        }
    }
}

/// Structured identity for tracks (separate domain from collections).
/// `sub_id` distinguishes multi-part entries (e.g. CID) without string concatenation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DiscoverTrackId {
    pub provider: DiscoverProviderId,
    pub id: String,
    pub sub_id: Option<String>,
}

impl DiscoverTrackId {
    pub fn new(
        provider: DiscoverProviderId,
        id: impl Into<String>,
        sub_id: Option<String>,
    ) -> Self {
        Self {
            provider,
            id: id.into(),
            sub_id,
        }
    }
}

/// Opaque host-authorized artwork token (never decoded or fetched inside this view).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DiscoverArtworkToken {
    pub resource_key: String,
    pub source_pixel_size: u32,
}

impl DiscoverArtworkToken {
    pub fn new(resource_key: impl Into<String>, source_pixel_size: u32) -> Self {
        Self {
            resource_key: resource_key.into(),
            source_pixel_size,
        }
    }

    pub fn active_key(&self) -> Option<&str> {
        let trimmed = self.resource_key.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiscoverCollectionOrigin {
    Recommendation,
    AllCharts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscoverTrackContext {
    ChartPreview { chart_id: DiscoverCollectionId },
    DailyRecommendations,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DiscoverTrackCommand {
    PlayNow,
    PlayNext,
    Favorite,
    Download,
    OpenContextMenu { page_x: f32, page_y: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum DiscoverEvent {
    Refresh {
        generation: u64,
    },
    ShowAllCharts {
        generation: u64,
    },
    BackFromCharts {
        generation: u64,
    },
    CollectionActivated {
        item_id: DiscoverCollectionId,
        origin: DiscoverCollectionOrigin,
        generation: u64,
        frame_rect: DiscoverRect,
        artwork_rect: DiscoverRect,
        artwork_key: Option<String>,
    },
    TrackActivated {
        track_id: DiscoverTrackId,
        row_index: usize,
        context: DiscoverTrackContext,
        generation: u64,
    },
    TrackCommand {
        command: DiscoverTrackCommand,
        track_id: DiscoverTrackId,
        row_index: usize,
        context: DiscoverTrackContext,
        generation: u64,
    },
    HistoryRequested {
        term: String,
        platform: Option<DiscoverProviderId>,
        generation: u64,
    },
    ClearHistory {
        generation: u64,
    },
}

// ---------------------------------------------------------------------------
// Snapshot & data types
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum DiscoverSectionStatus {
    #[default]
    Available,
    Unavailable { reason: Option<String> },
    Error { message: String },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiscoverTheme {
    pub dark_mode: bool,
    pub canvas_dark: bool,
}

impl DiscoverTheme {
    pub const fn palette(self) -> DiscoverPalette {
        DiscoverPalette::for_theme(self.dark_mode, self.canvas_dark)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiscoverMotion {
    pub motion_enabled: bool,
    pub bright_style: bool,
    pub reduced_motion: bool,
}

impl Default for DiscoverMotion {
    fn default() -> Self {
        Self {
            motion_enabled: true,
            bright_style: false,
            reduced_motion: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiscoverViewport {
    pub width: f32,
    pub height: f32,
    pub device_pixel_ratio: f32,
}

/// Host capability gates so unavailable actions are honestly disabled instead
/// of emitting fake actionable commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiscoverCapabilities {
    pub allow_refresh: bool,
    pub allow_collection_activate: bool,
    pub allow_track_activate: bool,
    pub allow_track_download: bool,
    pub allow_track_favorite: bool,
    pub allow_track_play_next: bool,
    pub allow_track_context_menu: bool,
}

impl Default for DiscoverCapabilities {
    fn default() -> Self {
        Self {
            allow_refresh: true,
            allow_collection_activate: true,
            allow_track_activate: true,
            allow_track_download: true,
            allow_track_favorite: true,
            allow_track_play_next: true,
            allow_track_context_menu: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoverCollectionItem {
    pub id: DiscoverCollectionId,
    pub title: String,
    pub subtitle: String,
    pub play_count: Option<u64>,
    pub artwork: Option<DiscoverArtworkToken>,
    pub accent_color_rgb: Option<u32>,
}

impl DiscoverCollectionItem {
    pub fn new(
        id: DiscoverCollectionId,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        play_count: Option<u64>,
        artwork: Option<DiscoverArtworkToken>,
    ) -> Self {
        Self {
            id,
            title: title.into(),
            subtitle: subtitle.into(),
            play_count,
            artwork,
            accent_color_rgb: None,
        }
    }

    pub fn active_artwork_key(&self) -> Option<&str> {
        self.artwork.as_ref().and_then(DiscoverArtworkToken::active_key)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoverTrackItem {
    pub id: DiscoverTrackId,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: Option<u64>,
    pub duration_text: Option<String>,
    pub artwork: Option<DiscoverArtworkToken>,
    pub liked: bool,
    pub is_local: bool,
    pub is_radio: bool,
    pub available: bool,
}

impl DiscoverTrackItem {
    pub fn new(
        id: DiscoverTrackId,
        title: impl Into<String>,
        artist: impl Into<String>,
        album: impl Into<String>,
        duration_ms: Option<u64>,
        artwork: Option<DiscoverArtworkToken>,
    ) -> Self {
        Self {
            id,
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            duration_ms,
            duration_text: None,
            artwork,
            liked: false,
            is_local: false,
            is_radio: false,
            available: true,
        }
    }

    pub fn active_artwork_key(&self) -> Option<&str> {
        self.artwork.as_ref().and_then(DiscoverArtworkToken::active_key)
    }

    pub fn can_download(&self, caps: &DiscoverCapabilities) -> bool {
        caps.allow_track_download && self.available && !self.is_local && !self.is_radio
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoverChartPreview {
    pub chart_id: DiscoverCollectionId,
    pub title: String,
    pub tracks: Arc<[DiscoverTrackItem]>,
}

/// Complete immutable snapshot injected by the host into `ListenFreeDiscover`.
#[derive(Clone, Debug, PartialEq)]
pub struct DiscoverSnapshot {
    pub generation: u64,
    pub locale: DiscoverLocale,
    pub theme: DiscoverTheme,
    pub motion: DiscoverMotion,
    pub remember_scroll_position: bool,
    pub visible: bool,
    pub home_busy: bool,
    pub home_error: Option<String>,
    pub recommendations_source: Option<String>,
    pub recommendations_status: DiscoverSectionStatus,
    pub recommendations: Arc<[DiscoverCollectionItem]>,
    pub charts_status: DiscoverSectionStatus,
    pub charts_title: Option<String>,
    pub chart_previews: Arc<[DiscoverChartPreview]>,
    pub all_charts: Arc<[DiscoverCollectionItem]>,
    pub daily_status: DiscoverSectionStatus,
    pub daily_source: String,
    pub daily_tracks: Arc<[DiscoverTrackItem]>,
    pub search_history: Arc<[String]>,
    pub capabilities: DiscoverCapabilities,
    pub viewport: Option<DiscoverViewport>,
}

impl Default for DiscoverSnapshot {
    fn default() -> Self {
        Self {
            generation: 0,
            locale: DiscoverLocale::Chinese,
            theme: DiscoverTheme::default(),
            motion: DiscoverMotion::default(),
            remember_scroll_position: true,
            visible: true,
            home_busy: false,
            home_error: None,
            recommendations_source: None,
            recommendations_status: DiscoverSectionStatus::Available,
            recommendations: Arc::from([]),
            charts_status: DiscoverSectionStatus::Available,
            charts_title: None,
            chart_previews: Arc::from([]),
            all_charts: Arc::from([]),
            daily_status: DiscoverSectionStatus::Available,
            daily_source: String::new(),
            daily_tracks: Arc::from([]),
            search_history: Arc::from([]),
            capabilities: DiscoverCapabilities::default(),
            viewport: None,
        }
    }
}

/// Generation-scoped navigation and scroll state (`DiscoverPage.qml:17-33`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiscoverNavigationState {
    pub generation: u64,
    pub all_charts: bool,
    pub scroll_y: f32,
    pub charts_scroll_x: f32,
    pub daily_scroll_x: f32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum DiscoverControlKey {
    Refresh,
    ChartsBack,
    MoreCharts(DiscoverCollectionId),
    ClearHistory,
    HistoryPill(usize, String),
}

// ---------------------------------------------------------------------------
// Stateful controlled model
// ---------------------------------------------------------------------------

pub struct DiscoverModel {
    snapshot: Arc<DiscoverSnapshot>,
    displayed_recommendations: Arc<[DiscoverCollectionItem]>,
    pending_recommendations: Arc<[DiscoverCollectionItem]>,
    rec_transition: RecommendationTransition,
    all_charts: bool,
    charts_animator: ScalarAnimator,
    scroll_y: f32,
    charts_scroll_x: f32,
    daily_scroll_x: f32,
    vertical_scroll_revision: u64,
    page_width: f32,
    page_height: f32,
    pending_vertical_restore: Option<(u64, f32, bool)>,
    selected_track: Option<(DiscoverTrackContext, DiscoverTrackId)>,
    hovered_track: Option<(DiscoverTrackContext, DiscoverTrackId)>,
    card_animators: HashMap<(DiscoverCollectionOrigin, DiscoverCollectionId), ScalarAnimator>,
    card_pressed: HashSet<(DiscoverCollectionOrigin, DiscoverCollectionId)>,
    round_btn_animators: HashMap<DiscoverControlKey, ScalarAnimator>,
    round_btn_states: HashMap<DiscoverControlKey, (bool, bool)>,
    ui_btn_animators: HashMap<DiscoverControlKey, ScalarAnimator>,
    ui_btn_pressed: HashSet<DiscoverControlKey>,
    measured_pill_widths: Vec<f32>,
}

impl DiscoverModel {
    pub fn new(snapshot: Arc<DiscoverSnapshot>) -> Self {
        let initial_recs = cap_recommendations(&snapshot.recommendations);
        let (pw, ph) = snapshot
            .viewport
            .map(|vp| (layout::finite_non_negative(vp.width), layout::finite_non_negative(vp.height)))
            .unwrap_or((1120.0, 760.0));
        let measured_pill_widths = estimate_pill_widths(&snapshot.search_history);
        Self {
            snapshot,
            displayed_recommendations: initial_recs.clone(),
            pending_recommendations: initial_recs,
            rec_transition: RecommendationTransition::new(),
            all_charts: false,
            charts_animator: ScalarAnimator::new(
                0.0,
                CHART_SLIDE_DURATION_MS,
                EasingKind::DiscoverBezier,
                true,
            ),
            scroll_y: 0.0,
            charts_scroll_x: 0.0,
            daily_scroll_x: 0.0,
            vertical_scroll_revision: 0,
            page_width: pw,
            page_height: ph,
            pending_vertical_restore: None,
            selected_track: None,
            hovered_track: None,
            card_animators: HashMap::new(),
            card_pressed: HashSet::new(),
            round_btn_animators: HashMap::new(),
            round_btn_states: HashMap::new(),
            ui_btn_animators: HashMap::new(),
            ui_btn_pressed: HashSet::new(),
            measured_pill_widths,
        }
    }

    #[inline]
    pub fn snapshot(&self) -> &Arc<DiscoverSnapshot> {
        &self.snapshot
    }

    #[inline]
    pub fn generation(&self) -> u64 {
        self.snapshot.generation
    }

    #[inline]
    pub fn palette(&self) -> DiscoverPalette {
        self.snapshot.theme.palette()
    }

    #[inline]
    pub fn displayed_recommendations(&self) -> &[DiscoverCollectionItem] {
        &self.displayed_recommendations
    }

    #[inline]
    pub fn visible_chart_previews(&self) -> &[DiscoverChartPreview] {
        let len = self.snapshot.chart_previews.len().min(CHART_PREVIEW_MAX_COUNT);
        &self.snapshot.chart_previews[..len]
    }

    #[inline]
    pub fn recommendation_opacity(&self) -> f32 {
        self.rec_transition.opacity()
    }

    #[inline]
    pub fn is_recommendation_transition_running(&self) -> bool {
        self.rec_transition.is_running()
    }

    #[inline]
    pub fn all_charts(&self) -> bool {
        self.all_charts
    }

    #[inline]
    pub fn charts_progress(&self) -> f32 {
        self.charts_animator.value()
    }

    #[inline]
    pub fn scroll_y(&self) -> f32 {
        self.scroll_y
    }

    #[inline]
    pub fn charts_scroll_x(&self) -> f32 {
        self.charts_scroll_x
    }

    #[inline]
    pub fn daily_scroll_x(&self) -> f32 {
        self.daily_scroll_x
    }

    #[inline]
    pub fn vertical_scroll_revision(&self) -> u64 {
        self.vertical_scroll_revision
    }

    #[inline]
    pub fn page_width(&self) -> f32 {
        self.page_width
    }

    #[inline]
    pub fn page_height(&self) -> f32 {
        self.page_height
    }

    #[inline]
    pub fn has_pending_vertical_restore(&self) -> bool {
        self.pending_vertical_restore.is_some()
    }

    pub fn vertical_layout(&self) -> layout::DiscoverVerticalLayout {
        layout::compute_vertical_layout(
            self.page_width,
            self.page_height,
            self.displayed_recommendations.len(),
            self.home_error_text().is_some(),
            &self.measured_pill_widths,
            self.snapshot.search_history.is_empty(),
        )
    }

    pub fn chart_grid_geometry(&self) -> layout::ChartGridGeometry {
        let stage_w = layout::scroll_content_width(self.page_width);
        layout::compute_chart_grid_geometry(
            stage_w,
            layout::CHART_STAGE_HEIGHT,
            self.snapshot.all_charts.len(),
        )
    }

    pub fn recommendations_source_text(&self) -> String {
        self.snapshot
            .recommendations_source
            .as_deref()
            .map(sanitize_single_line_text)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.snapshot.locale.copy().default_recommendations_source.to_owned())
    }

    pub fn charts_heading_text(&self) -> String {
        self.snapshot
            .charts_title
            .as_deref()
            .map(sanitize_single_line_text)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.snapshot.locale.copy().default_charts_heading.to_owned())
    }

    pub fn home_error_text(&self) -> Option<String> {
        self.snapshot
            .home_error
            .as_deref()
            .map(sanitize_multiline_text)
            .filter(|s| !s.is_empty())
    }

    pub fn recommendations_empty_text(&self) -> Option<String> {
        if !self.snapshot.recommendations.is_empty() {
            return None;
        }
        Some(self.resolve_section_notice(
            &self.snapshot.recommendations_status,
            self.snapshot.locale.copy().recommendations_loading,
            self.snapshot.locale.copy().recommendations_empty,
        ))
    }

    pub fn charts_empty_text(&self) -> String {
        self.resolve_section_notice(
            &self.snapshot.charts_status,
            self.snapshot.locale.copy().charts_loading,
            self.snapshot.locale.copy().charts_empty,
        )
    }

    pub fn daily_empty_text(&self) -> Option<String> {
        if !self.snapshot.daily_tracks.is_empty() {
            return None;
        }
        Some(self.resolve_section_notice(
            &self.snapshot.daily_status,
            self.snapshot.locale.copy().daily_loading,
            self.snapshot.locale.copy().daily_empty,
        ))
    }

    fn resolve_section_notice(
        &self,
        status: &DiscoverSectionStatus,
        loading_default: &'static str,
        empty_default: &'static str,
    ) -> String {
        if self.snapshot.home_busy {
            return loading_default.to_owned();
        }
        match status {
            DiscoverSectionStatus::Available => empty_default.to_owned(),
            DiscoverSectionStatus::Unavailable { reason } => reason
                .as_deref()
                .map(sanitize_multiline_text)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| empty_default.to_owned()),
            DiscoverSectionStatus::Error { message } => {
                let cleaned = sanitize_multiline_text(message);
                if cleaned.is_empty() {
                    empty_default.to_owned()
                } else {
                    cleaned
                }
            }
        }
    }

    pub fn is_selected_track(&self, ctx: &DiscoverTrackContext, track_id: &DiscoverTrackId) -> bool {
        self.selected_track
            .as_ref()
            .is_some_and(|(c, id)| c == ctx && id == track_id)
    }

    pub fn is_hovered_track(&self, ctx: &DiscoverTrackContext, track_id: &DiscoverTrackId) -> bool {
        self.hovered_track
            .as_ref()
            .is_some_and(|(c, id)| c == ctx && id == track_id)
    }

    pub fn set_selected_track(&mut self, ctx: DiscoverTrackContext, track_id: DiscoverTrackId) {
        self.selected_track = Some((ctx, track_id));
    }

    pub fn set_hovered_track(
        &mut self,
        ctx: DiscoverTrackContext,
        track_id: DiscoverTrackId,
        hovered: bool,
    ) -> bool {
        if hovered {
            let next = Some((ctx, track_id));
            if self.hovered_track != next {
                self.hovered_track = next;
                return true;
            }
            false
        } else if self
            .hovered_track
            .as_ref()
            .is_some_and(|(c, id)| c == &ctx && id == &track_id)
        {
            self.hovered_track = None;
            true
        } else {
            false
        }
    }

    /// Replaces the host snapshot. Returns `true` when `generation` changed and
    /// vertical scroll must be reset to `0.0`.
    pub fn sync_snapshot(&mut self, next: Arc<DiscoverSnapshot>, now_ms: f64) -> bool {
        let gen_changed = next.generation != self.snapshot.generation;
        if let Some(vp) = next.viewport {
            self.page_width = layout::finite_non_negative(vp.width);
            self.page_height = layout::finite_non_negative(vp.height);
        }
        let history_changed = next.search_history != self.snapshot.search_history;
        let next_recs = cap_recommendations(&next.recommendations);
        let recs_changed = next_recs != self.pending_recommendations;
        let motion = next.motion;
        let visible = next.visible;
        self.snapshot = next;

        if history_changed {
            self.measured_pill_widths = estimate_pill_widths(&self.snapshot.search_history);
        }

        if gen_changed {
            self.all_charts = false;
            self.charts_animator.snap(0.0);
            self.scroll_y = 0.0;
            self.charts_scroll_x = 0.0;
            self.daily_scroll_x = 0.0;
            self.vertical_scroll_revision = self.vertical_scroll_revision.wrapping_add(1);
            self.pending_vertical_restore = None;
            self.selected_track = None;
            self.hovered_track = None;
            self.card_animators.clear();
            self.card_pressed.clear();
            self.round_btn_animators.clear();
            self.round_btn_states.clear();
            self.ui_btn_animators.clear();
            self.ui_btn_pressed.clear();
            self.pending_recommendations = next_recs.clone();
            self.displayed_recommendations = next_recs;
            self.rec_transition.finish_immediately();
            return true;
        }

        if recs_changed {
            let had_rows = !self.displayed_recommendations.is_empty();
            self.pending_recommendations = next_recs;
            let swap_now = self.rec_transition.begin(
                had_rows,
                visible,
                now_ms,
                motion.motion_enabled,
                motion.bright_style,
                motion.reduced_motion,
            );
            if swap_now {
                self.displayed_recommendations = self.pending_recommendations.clone();
            }
        } else if !visible || !motion.motion_enabled || motion.reduced_motion {
            if self.rec_transition.is_running() {
                self.displayed_recommendations = self.pending_recommendations.clone();
                self.rec_transition.finish_immediately();
            }
        }

        if !motion.motion_enabled || motion.reduced_motion {
            self.charts_animator
                .snap(if self.all_charts { 1.0 } else { 0.0 });
        }

        self.clamp_all_scrolls();
        false
    }

    pub fn set_viewport_size(&mut self, width: f32, height: f32) -> bool {
        let w = layout::finite_non_negative(width);
        let h = layout::finite_non_negative(height);
        if (w - self.page_width).abs() < 0.5 && (h - self.page_height).abs() < 0.5 {
            return false;
        }
        self.page_width = w;
        self.page_height = h;
        self.clamp_all_scrolls();
        true
    }

    pub fn set_vertical_scroll(&mut self, raw_y: f32) {
        let vl = self.vertical_layout();
        self.scroll_y = layout::clamp_scroll_offset(raw_y, vl.content_height, vl.viewport_height);
    }

    pub fn apply_charts_wheel(
        &mut self,
        pixel_x: f32,
        pixel_y: f32,
        angle_x: f32,
        angle_y: f32,
    ) -> bool {
        if !self.all_charts {
            return false;
        }
        let geom = self.chart_grid_geometry();
        let (next_x, consumed) = layout::horizontal_wheel_scroll(
            self.charts_scroll_x,
            geom.content_width,
            geom.grid_width,
            pixel_x,
            pixel_y,
            angle_x,
            angle_y,
        );
        self.charts_scroll_x = next_x;
        consumed
    }

    pub fn apply_daily_wheel(
        &mut self,
        pixel_x: f32,
        pixel_y: f32,
        angle_x: f32,
        angle_y: f32,
    ) -> bool {
        let stage_w = layout::scroll_content_width(self.page_width);
        let content_w = layout::daily_content_width(self.snapshot.daily_tracks.len());
        let (next_x, consumed) = layout::horizontal_wheel_scroll(
            self.daily_scroll_x,
            content_w,
            stage_w,
            pixel_x,
            pixel_y,
            angle_x,
            angle_y,
        );
        self.daily_scroll_x = next_x;
        consumed
    }

    pub fn clamp_all_scrolls(&mut self) {
        let vl = self.vertical_layout();
        self.scroll_y =
            layout::clamp_scroll_offset(self.scroll_y, vl.content_height, vl.viewport_height);
        let cg = self.chart_grid_geometry();
        self.charts_scroll_x =
            layout::clamp_scroll_offset(self.charts_scroll_x, cg.content_width, cg.grid_width);
        let stage_w = layout::scroll_content_width(self.page_width);
        let daily_w = layout::daily_content_width(self.snapshot.daily_tracks.len());
        self.daily_scroll_x = layout::clamp_scroll_offset(self.daily_scroll_x, daily_w, stage_w);
    }

    pub fn clamp_charts_scroll_to(&mut self, content_width: f32, viewport_width: f32) -> f32 {
        self.charts_scroll_x =
            layout::clamp_scroll_offset(self.charts_scroll_x, content_width, viewport_width);
        self.charts_scroll_x
    }

    pub fn clamp_daily_scroll_to(&mut self, content_width: f32, viewport_width: f32) -> f32 {
        self.daily_scroll_x =
            layout::clamp_scroll_offset(self.daily_scroll_x, content_width, viewport_width);
        self.daily_scroll_x
    }

    pub fn is_round_button_pressed(&self, key: &DiscoverControlKey) -> bool {
        self.round_btn_states.get(key).is_some_and(|(_, p)| *p)
    }

    pub fn is_ui_button_pressed(&self, key: &DiscoverControlKey) -> bool {
        self.ui_btn_pressed.contains(key)
    }

    pub fn set_all_charts(&mut self, all_charts: bool, now_ms: f64, animate: bool) -> bool {
        let changed = self.all_charts != all_charts;
        self.all_charts = all_charts;
        let target = if all_charts { 1.0 } else { 0.0 };
        if !animate || !self.snapshot.visible {
            self.charts_animator.snap(target);
            false
        } else {
            let m = self.snapshot.motion;
            let animating = self.charts_animator.set_target(
                target,
                now_ms,
                m.motion_enabled,
                m.bright_style,
                m.reduced_motion,
            );
            changed || animating
        }
    }

    pub fn save_navigation_state(&self) -> DiscoverNavigationState {
        DiscoverNavigationState {
            generation: self.snapshot.generation,
            all_charts: self.all_charts,
            scroll_y: self.scroll_y,
            charts_scroll_x: self.charts_scroll_x,
            daily_scroll_x: self.daily_scroll_x,
        }
    }

    /// `DiscoverPage.qml:20-33`: rejects stale generations; snaps `chartsProgress`
    /// without animation and clamps horizontal/vertical scroll offsets immediately.
    pub fn restore_navigation_state(&mut self, saved: &DiscoverNavigationState) -> bool {
        if saved.generation != self.snapshot.generation {
            return false;
        }
        self.all_charts = saved.all_charts;
        self.charts_animator
            .snap(if saved.all_charts { 1.0 } else { 0.0 });
        let cg = self.chart_grid_geometry();
        self.charts_scroll_x =
            layout::clamp_scroll_offset(saved.charts_scroll_x, cg.content_width, cg.grid_width);
        let stage_w = layout::scroll_content_width(self.page_width);
        let daily_w = layout::daily_content_width(self.snapshot.daily_tracks.len());
        self.daily_scroll_x =
            layout::clamp_scroll_offset(saved.daily_scroll_x, daily_w, stage_w);

        let vl = self.vertical_layout();
        self.scroll_y =
            layout::clamp_scroll_offset(saved.scroll_y, vl.content_height, vl.viewport_height);
        self.pending_vertical_restore = Some((saved.generation, self.scroll_y, true));
        self.vertical_scroll_revision = self.vertical_scroll_revision.wrapping_add(1);
        true
    }

    /// `ScrollPosition.qml:15-19`: checks both `remember_scroll_position` and generation.
    pub fn queue_persisted_scroll_restore(&mut self, saved: &DiscoverNavigationState) -> bool {
        if !self.snapshot.remember_scroll_position || saved.generation != self.snapshot.generation {
            return false;
        }
        let vl = self.vertical_layout();
        self.scroll_y =
            layout::clamp_scroll_offset(saved.scroll_y, vl.content_height, vl.viewport_height);
        self.pending_vertical_restore = Some((saved.generation, self.scroll_y, false));
        self.vertical_scroll_revision = self.vertical_scroll_revision.wrapping_add(1);
        true
    }

    /// Consumes a queued vertical scroll restore against measured viewport dimensions.
    pub fn take_vertical_restore(
        &mut self,
        measured_content_h: f32,
        measured_viewport_h: f32,
    ) -> Option<f32> {
        let (expected_gen, raw_y, _is_nav) = self.pending_vertical_restore.take()?;
        if expected_gen != self.snapshot.generation {
            return None;
        }
        let clamped = layout::clamp_scroll_offset(raw_y, measured_content_h, measured_viewport_h);
        self.scroll_y = clamped;
        Some(clamped)
    }

    // -----------------------------------------------------------------------
    // Pointer animation helpers (sparse maps pruned to zero at rest)
    // -----------------------------------------------------------------------

    pub fn card_scale(&self, origin: DiscoverCollectionOrigin, id: &DiscoverCollectionId) -> f32 {
        self.card_animators
            .get(&(origin, id.clone()))
            .map(ScalarAnimator::value)
            .unwrap_or(1.0)
    }

    pub fn set_card_pressed(
        &mut self,
        origin: DiscoverCollectionOrigin,
        id: DiscoverCollectionId,
        pressed: bool,
        now_ms: f64,
    ) -> bool {
        let key = (origin, id);
        if pressed {
            self.card_pressed.insert(key.clone());
        } else {
            self.card_pressed.remove(&key);
        }
        let target = if pressed {
            COLLECTION_CARD_PRESS_SCALE
        } else {
            1.0
        };
        let m = self.snapshot.motion;
        let anim = self.card_animators.entry(key.clone()).or_insert_with(|| {
            ScalarAnimator::new(1.0, COLLECTION_CARD_SCALE_MS, EasingKind::Linear, false)
        });
        let running = anim.set_target(
            target,
            now_ms,
            m.motion_enabled,
            m.bright_style,
            m.reduced_motion,
        );
        if !running && !pressed && (anim.value() - 1.0).abs() < 1.0e-4 {
            self.card_animators.remove(&key);
        }
        true
    }

    pub fn round_button_scale(&self, key: &DiscoverControlKey) -> f32 {
        self.round_btn_animators
            .get(key)
            .map(ScalarAnimator::value)
            .unwrap_or(1.0)
    }

    pub fn set_round_button_pointer(
        &mut self,
        key: DiscoverControlKey,
        hovered: Option<bool>,
        pressed: Option<bool>,
        now_ms: f64,
    ) -> bool {
        let state = self.round_btn_states.entry(key.clone()).or_insert((false, false));
        let prev = *state;
        if let Some(h) = hovered {
            state.0 = h;
        }
        if let Some(p) = pressed {
            state.1 = p;
        }
        if *state == prev {
            return false;
        }
        let (is_hovered, is_pressed) = *state;
        let target = if is_pressed {
            ROUND_BTN_PRESS_SCALE
        } else if is_hovered {
            ROUND_BTN_HOVER_SCALE
        } else {
            1.0
        };
        let m = self.snapshot.motion;
        let anim = self.round_btn_animators.entry(key.clone()).or_insert_with(|| {
            ScalarAnimator::new(
                1.0,
                ROUND_BTN_SCALE_MS,
                EasingKind::RoundButtonBezier,
                false,
            )
        });
        let running = anim.set_target(
            target,
            now_ms,
            m.motion_enabled,
            m.bright_style,
            m.reduced_motion,
        );
        if !is_hovered && !is_pressed {
            self.round_btn_states.remove(&key);
            if !running && (anim.value() - 1.0).abs() < 1.0e-4 {
                self.round_btn_animators.remove(&key);
            }
        }
        true
    }

    pub fn ui_button_scale(&self, key: &DiscoverControlKey) -> f32 {
        self.ui_btn_animators
            .get(key)
            .map(ScalarAnimator::value)
            .unwrap_or(1.0)
    }

    pub fn set_ui_button_pressed(
        &mut self,
        key: DiscoverControlKey,
        pressed: bool,
        now_ms: f64,
    ) -> bool {
        let was = self.ui_btn_pressed.contains(&key);
        if was == pressed {
            return false;
        }
        if pressed {
            self.ui_btn_pressed.insert(key.clone());
        } else {
            self.ui_btn_pressed.remove(&key);
        }
        let target = if pressed { UI_BTN_PRESS_SCALE } else { 1.0 };
        let m = self.snapshot.motion;
        let anim = self.ui_btn_animators.entry(key.clone()).or_insert_with(|| {
            ScalarAnimator::new(1.0, UI_BTN_SCALE_MS, EasingKind::OutCubic, false)
        });
        let running = anim.set_target(
            target,
            now_ms,
            m.motion_enabled,
            m.bright_style,
            m.reduced_motion,
        );
        if !running && !pressed && (anim.value() - 1.0).abs() < 1.0e-4 {
            self.ui_btn_animators.remove(&key);
        }
        true
    }

    /// Advances all active animations and prunes settled entries.
    /// Returns `true` ONLY while at least one animation still needs another frame.
    pub fn advance_animations(&mut self, now_ms: f64) -> bool {
        let m = self.snapshot.motion;
        let visible = self.snapshot.visible;
        let mut animating = false;

        let (swap_now, rec_running) = self.rec_transition.advance(
            now_ms,
            visible,
            m.motion_enabled,
            m.bright_style,
            m.reduced_motion,
        );
        if swap_now {
            self.displayed_recommendations = self.pending_recommendations.clone();
        }
        animating |= rec_running;

        let (_, charts_running) =
            self.charts_animator
                .advance(now_ms, m.motion_enabled, m.reduced_motion);
        animating |= charts_running;

        let card_pressed = &self.card_pressed;
        self.card_animators.retain(|key, anim| {
            let (val, running) = anim.advance(now_ms, m.motion_enabled, m.reduced_motion);
            animating |= running;
            running || card_pressed.contains(key) || (val - 1.0).abs() >= 1.0e-4
        });

        let round_states = &self.round_btn_states;
        self.round_btn_animators.retain(|key, anim| {
            let (val, running) = anim.advance(now_ms, m.motion_enabled, m.reduced_motion);
            animating |= running;
            running || round_states.contains_key(key) || (val - 1.0).abs() >= 1.0e-4
        });

        let ui_pressed = &self.ui_btn_pressed;
        self.ui_btn_animators.retain(|key, anim| {
            let (val, running) = anim.advance(now_ms, m.motion_enabled, m.reduced_motion);
            animating |= running;
            running || ui_pressed.contains(key) || (val - 1.0).abs() >= 1.0e-4
        });

        animating
    }

    // -----------------------------------------------------------------------
    // Strict generation- & state-checked event resolvers
    // -----------------------------------------------------------------------

    pub fn resolve_refresh(&self, expected_generation: u64) -> Option<DiscoverEvent> {
        if expected_generation != self.snapshot.generation
            || self.snapshot.home_busy
            || !self.snapshot.capabilities.allow_refresh
        {
            return None;
        }
        Some(DiscoverEvent::Refresh {
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_show_all_charts(
        &mut self,
        expected_generation: u64,
        now_ms: f64,
    ) -> Option<DiscoverEvent> {
        if expected_generation != self.snapshot.generation || self.all_charts {
            return None;
        }
        let _ = self.set_all_charts(true, now_ms, true);
        Some(DiscoverEvent::ShowAllCharts {
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_back_from_charts(
        &mut self,
        expected_generation: u64,
        now_ms: f64,
    ) -> Option<DiscoverEvent> {
        if expected_generation != self.snapshot.generation || !self.all_charts {
            return None;
        }
        let _ = self.set_all_charts(false, now_ms, true);
        Some(DiscoverEvent::BackFromCharts {
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_collection_activation(
        &self,
        item_id: &DiscoverCollectionId,
        origin: DiscoverCollectionOrigin,
        expected_generation: u64,
    ) -> Option<DiscoverEvent> {
        if expected_generation != self.snapshot.generation
            || !self.snapshot.capabilities.allow_collection_activate
        {
            return None;
        }
        match origin {
            DiscoverCollectionOrigin::Recommendation => {
                // `DiscoverPage.qml:130`: `recommendationGrid.enabled: !recommendationTransition.running`.
                if self.rec_transition.is_running() {
                    return None;
                }
                let idx = self
                    .displayed_recommendations
                    .iter()
                    .position(|item| &item.id == item_id)?;
                let item = &self.displayed_recommendations[idx];
                let vl = self.vertical_layout();
                let (mut frame_rect, mut artwork_rect) = layout::recommendation_card_rects(
                    vl.content_width,
                    idx,
                    self.displayed_recommendations.len(),
                )?;
                let offset_x = layout::SCROLL_MARGIN_LEFT;
                let offset_y = layout::SCROLL_MARGIN_TOP + vl.recommendations_grid_y - self.scroll_y;
                frame_rect.x += offset_x;
                frame_rect.y += offset_y;
                artwork_rect.x += offset_x;
                artwork_rect.y += offset_y;
                Some(DiscoverEvent::CollectionActivated {
                    item_id: item.id.clone(),
                    origin,
                    generation: self.snapshot.generation,
                    frame_rect,
                    artwork_rect,
                    artwork_key: item.active_artwork_key().map(str::to_owned),
                })
            }
            DiscoverCollectionOrigin::AllCharts => {
                // `DiscoverPage.qml:183`: `discoverAllCharts.enabled: page.allCharts`.
                if !self.all_charts {
                    return None;
                }
                let idx = self
                    .snapshot
                    .all_charts
                    .iter()
                    .position(|item| &item.id == item_id)?;
                let item = &self.snapshot.all_charts[idx];
                let vl = self.vertical_layout();
                let geom = self.chart_grid_geometry();
                let (_, all_charts_x) =
                    layout::chart_stage_offsets(vl.content_width, self.charts_animator.value());
                let (mut frame_rect, mut artwork_rect) = layout::chart_card_rects(&geom, idx)?;
                let offset_x = layout::SCROLL_MARGIN_LEFT + all_charts_x - self.charts_scroll_x;
                let offset_y = layout::SCROLL_MARGIN_TOP
                    + vl.chart_stage_y
                    + layout::CHART_GRID_Y
                    - self.scroll_y;
                frame_rect.x += offset_x;
                frame_rect.y += offset_y;
                artwork_rect.x += offset_x;
                artwork_rect.y += offset_y;
                Some(DiscoverEvent::CollectionActivated {
                    item_id: item.id.clone(),
                    origin,
                    generation: self.snapshot.generation,
                    frame_rect,
                    artwork_rect,
                    artwork_key: item.active_artwork_key().map(str::to_owned),
                })
            }
        }
    }

    fn find_track<'a>(
        &'a self,
        context: &DiscoverTrackContext,
        track_id: &DiscoverTrackId,
    ) -> Option<(usize, &'a DiscoverTrackItem)> {
        match context {
            DiscoverTrackContext::ChartPreview { chart_id } => {
                // `DiscoverPage.qml:151`: `discoverChartPreviews.enabled: !page.allCharts`.
                if self.all_charts {
                    return None;
                }
                let preview = self
                    .visible_chart_previews()
                    .iter()
                    .find(|p| &p.chart_id == chart_id)?;
                let idx = preview.tracks.iter().position(|t| &t.id == track_id)?;
                Some((idx, &preview.tracks[idx]))
            }
            DiscoverTrackContext::DailyRecommendations => {
                let idx = self
                    .snapshot
                    .daily_tracks
                    .iter()
                    .position(|t| &t.id == track_id)?;
                Some((idx, &self.snapshot.daily_tracks[idx]))
            }
        }
    }

    pub fn resolve_track_activation(
        &self,
        track_id: &DiscoverTrackId,
        context: &DiscoverTrackContext,
        expected_generation: u64,
    ) -> Option<DiscoverEvent> {
        if expected_generation != self.snapshot.generation
            || !self.snapshot.capabilities.allow_track_activate
        {
            return None;
        }
        let (row_index, track) = self.find_track(context, track_id)?;
        if !track.available {
            return None;
        }
        Some(DiscoverEvent::TrackActivated {
            track_id: track.id.clone(),
            row_index,
            context: context.clone(),
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_track_command(
        &self,
        command: DiscoverTrackCommand,
        track_id: &DiscoverTrackId,
        context: &DiscoverTrackContext,
        expected_generation: u64,
    ) -> Option<DiscoverEvent> {
        if expected_generation != self.snapshot.generation {
            return None;
        }
        let (row_index, track) = self.find_track(context, track_id)?;
        let caps = &self.snapshot.capabilities;
        let allowed = match command {
            DiscoverTrackCommand::PlayNow => caps.allow_track_activate && track.available,
            DiscoverTrackCommand::PlayNext => caps.allow_track_play_next && track.available,
            DiscoverTrackCommand::Favorite => caps.allow_track_favorite,
            DiscoverTrackCommand::Download => track.can_download(caps),
            DiscoverTrackCommand::OpenContextMenu { .. } => caps.allow_track_context_menu,
        };
        if !allowed {
            return None;
        }
        Some(DiscoverEvent::TrackCommand {
            command,
            track_id: track.id.clone(),
            row_index,
            context: context.clone(),
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_history_request(
        &self,
        term: &str,
        expected_generation: u64,
    ) -> Option<DiscoverEvent> {
        if expected_generation != self.snapshot.generation {
            return None;
        }
        if !self.snapshot.search_history.iter().any(|item| item == term) {
            return None;
        }
        Some(DiscoverEvent::HistoryRequested {
            term: term.to_owned(),
            platform: None,
            generation: self.snapshot.generation,
        })
    }

    pub fn resolve_clear_history(&self, expected_generation: u64) -> Option<DiscoverEvent> {
        if expected_generation != self.snapshot.generation
            || self.snapshot.search_history.is_empty()
        {
            return None;
        }
        Some(DiscoverEvent::ClearHistory {
            generation: self.snapshot.generation,
        })
    }
}

fn cap_recommendations(items: &[DiscoverCollectionItem]) -> Arc<[DiscoverCollectionItem]> {
    let len = items.len().min(MAX_RECOMMENDATIONS);
    Arc::from(&items[..len])
}

fn estimate_pill_widths(history: &[String]) -> Vec<f32> {
    history
        .iter()
        .map(|s| layout::estimate_history_pill_width(&sanitize_single_line_text(s)))
        .collect()
}
