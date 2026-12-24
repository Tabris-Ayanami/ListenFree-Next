//! Pure device-independent layout, palette, pagination, and animation model for
//! ListenFree's original `SearchPage` platform/category toolbars and inline
//! pagination footer.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SearchPage.qml` (lines 13-199)
//! - `music_player_desktop/components/SegmentedTabBar.qml` (lines 8-93)
//! - `music_player_desktop/components/GlassSurface.qml` (lines 10-101)
//! - `music_player_desktop/components/AppTheme.qml` (lines 56-86, 99, 106)
//! - `music_player_desktop/AppShell.qml` (lines 269-273, `source.nameStyle`)
//!
//! Zero GPUI or external crate dependencies so this module compiles and tests
//! standalone under `rustc --edition=2024 --test -D warnings`.

use std::ops::Deref;

// ---------------------------------------------------------------------------
// Exact QML layout & motion constants
// ---------------------------------------------------------------------------

/// `SearchPage.qml:62, 75-76`.
pub const TOOLBAR_TOP_Y: f32 = 8.0;
pub const TOOLBAR_SIDE_MARGIN: f32 = 14.0;
pub const TOOLBAR_MIN_GAP: f32 = 14.0;
pub const TOOLBAR_TOTAL_H_PADDING: f32 = 42.0; // left 14 + right 14 + gap 14
pub const TOOLBAR_HEIGHT: f32 = 36.0;
pub const TOOLBAR_RADIUS: f32 = TOOLBAR_HEIGHT * 0.5;
pub const PLATFORM_MAX_WIDTH_DEFAULT: f32 = 383.0;
pub const PLATFORM_MAX_WIDTH_WITH_BILI: f32 = 462.0;
pub const PLATFORM_WIDTH_RATIO_DEFAULT: f32 = 0.56;
pub const PLATFORM_WIDTH_RATIO_WITH_BILI: f32 = 0.64;
pub const CATEGORY_MAX_WIDTH_DEFAULT: f32 = 224.0;
pub const CATEGORY_MAX_WIDTH_BILI: f32 = 152.0;

/// `SearchPage.qml:52-53`, `SegmentedTabBar.qml:12, 71, 79`.
pub const TAB_CELL_HEIGHT: f32 = 28.0;
pub const TAB_OUTER_PADDING: f32 = 4.0;
pub const TAB_CELL_RADIUS: f32 = TAB_CELL_HEIGHT * 0.5;
pub const TAB_LABEL_H_PADDING: f32 = 6.0; // QML: `width: parent.width - 12`
pub const TAB_FONT_SIZE: f32 = 13.0;

/// `SearchPage.qml:89, 102` (content area offsets below the top toolbars).
pub const SONGS_CONTENT_TOP_Y: f32 = 56.0;
pub const COLLECTION_CONTENT_TOP_Y: f32 = 58.0;
pub const SONGS_CONTENT_SIDE_INSET: f32 = 4.0;
pub const COLLECTION_CONTENT_SIDE_INSET: f32 = 8.0;

/// `SearchPage.qml:132-175`.
pub const FOOTER_CONTROLS_HEIGHT: f32 = 56.0;
pub const FOOTER_PLAYER_CLEARANCE: f32 = 110.0;
pub const FOOTER_TOTAL_HEIGHT: f32 = FOOTER_CONTROLS_HEIGHT + FOOTER_PLAYER_CLEARANCE;
pub const FOOTER_RESULT_LEFT_MARGIN: f32 = 10.0;
pub const FOOTER_RESULT_FONT_SIZE: f32 = 11.0;
pub const PAGER_TOP_Y: f32 = 12.0;
pub const PAGER_HEIGHT: f32 = 32.0;
pub const PAGER_RADIUS: f32 = PAGER_HEIGHT * 0.5;
pub const PAGER_H_PADDING: f32 = 4.0;
pub const PAGER_V_PADDING: f32 = 2.0;
pub const PAGER_BUTTON_SIZE: f32 = 28.0;
pub const PAGER_BUTTON_RADIUS: f32 = PAGER_BUTTON_SIZE * 0.5;
pub const PAGER_BUTTON_SPACING: f32 = 2.0;
pub const PAGER_ARROW_FONT_SIZE: f32 = 19.0;
pub const PAGER_NUMBER_FONT_SIZE: f32 = 11.0;
pub const PAGER_DISABLED_OPACITY: f32 = 0.3;
pub const PAGER_PRESSED_SCALE: f32 = 0.91;

/// `SearchPage.qml:46-47`.
pub const GLASS_SHADOW_OFFSET_Y: f32 = 1.0;

/// `SegmentedTabBar.qml:38, 43-45`, `SearchPage.qml:169`, `AppTheme.qml:76, 82`.
pub const TAB_SLIDE_ANIM_BASE_MS: f32 = 220.0;
pub const TAB_COLOR_ANIM_BASE_MS: f32 = 150.0;
pub const PAGER_SCALE_ANIM_BASE_MS: f32 = 100.0;
pub const BRIGHT_MOTION_SCALE: f32 = 0.72;
pub const TAB_SLIDE_BEZIER: [f32; 4] = [0.77, 0.0, 0.175, 1.0];
pub const FONT_FAMILY_WINDOWS: &str = "Microsoft YaHei UI";

/// Maximum slots emitted by [`compute_pagination_items`] for any `page_count <= u32::MAX`:
/// `[Prev, 1, …, p-2, p-1, p, p+1, p+2, …, N, Next]` = 11.
pub const MAX_PAGINATION_ITEMS: usize = 11;

const PLATFORMS_DEFAULT: &[SearchPlatform] = &[
    SearchPlatform::Kw,
    SearchPlatform::Kg,
    SearchPlatform::Tx,
    SearchPlatform::Wy,
    SearchPlatform::Mg,
];
const PLATFORMS_WITH_BILI: &[SearchPlatform] = &[
    SearchPlatform::Kw,
    SearchPlatform::Kg,
    SearchPlatform::Tx,
    SearchPlatform::Wy,
    SearchPlatform::Mg,
    SearchPlatform::Bili,
];

const CATEGORIES_DEFAULT: &[SearchCategory] = &[
    SearchCategory::Songs,
    SearchCategory::Playlists,
    SearchCategory::Albums,
];
const CATEGORIES_BILI: &[SearchCategory] = &[SearchCategory::Songs, SearchCategory::Playlists];

// ---------------------------------------------------------------------------
// Platforms, name style, categories
// ---------------------------------------------------------------------------

/// Display style from `source.nameStyle` (`AppShell.qml:269-273`,
/// `original_rows.rs:1143-1160`).
///
/// Note: `AppShell.qml` defaults `source.nameStyle` to `"Alias"`; standalone
/// `SearchPage.qml:13` falls back to original names if `platformNames` is unset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlatformNameStyle {
    Original,
    #[default]
    Alias,
}

impl PlatformNameStyle {
    pub fn from_setting_str(raw: &str) -> Self {
        if raw.trim() == "Original" {
            Self::Original
        } else {
            Self::Alias
        }
    }
}

/// Original ListenFree language choice, independent of platform name style.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchLocale {
    #[default]
    Chinese,
    English,
}

/// Online search platform order matching `SearchPage.qml:16` strictly:
/// `kw`, `kg`, `tx`, `wy`, `mg`, plus `bili` only when backend enables it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SearchPlatform {
    #[default]
    Kw,
    Kg,
    Tx,
    Wy,
    Mg,
    Bili,
}

impl SearchPlatform {
    pub const fn id_str(self) -> &'static str {
        match self {
            Self::Kw => "kw",
            Self::Kg => "kg",
            Self::Tx => "tx",
            Self::Wy => "wy",
            Self::Mg => "mg",
            Self::Bili => "bili",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim() {
            "kw" => Some(Self::Kw),
            "kg" => Some(Self::Kg),
            "tx" => Some(Self::Tx),
            "wy" => Some(Self::Wy),
            "mg" => Some(Self::Mg),
            "bili" => Some(Self::Bili),
            _ => None,
        }
    }

    /// Label matching `AppShell.qml:271-272` and `SearchPage.qml:13, 17`.
    pub const fn label(self, style: PlatformNameStyle, locale: SearchLocale) -> &'static str {
        // Original translation values: music_player_desktop/translations/en_US.tsv.
        match (self, style, locale) {
            (Self::Kw, PlatformNameStyle::Original, SearchLocale::English) => "Kuwo",
            (Self::Kg, PlatformNameStyle::Original, SearchLocale::English) => "Kugou",
            (Self::Tx, PlatformNameStyle::Original, _) => "QQ",
            (Self::Wy, PlatformNameStyle::Original, SearchLocale::English) => "NetEase",
            (Self::Mg, PlatformNameStyle::Original, SearchLocale::English) => "Migu",
            (Self::Kw, PlatformNameStyle::Alias, SearchLocale::English) => "Wo",
            (Self::Kg, PlatformNameStyle::Alias, SearchLocale::English) => "Gou",
            (Self::Tx, PlatformNameStyle::Alias, SearchLocale::English) => "Qiu",
            (Self::Wy, PlatformNameStyle::Alias, SearchLocale::English) => "Yun",
            (Self::Mg, PlatformNameStyle::Alias, SearchLocale::English) => "Mi",
            (Self::Bili, _, SearchLocale::English) => "Bilibili",
            (Self::Kw, PlatformNameStyle::Original, _) => "酷我",
            (Self::Kg, PlatformNameStyle::Original, _) => "酷狗",
            (Self::Wy, PlatformNameStyle::Original, _) => "网易云",
            (Self::Mg, PlatformNameStyle::Original, _) => "咪咕",
            (Self::Kw, PlatformNameStyle::Alias, _) => "小蜗",
            (Self::Kg, PlatformNameStyle::Alias, _) => "小枸",
            (Self::Tx, PlatformNameStyle::Alias, _) => "小秋",
            (Self::Wy, PlatformNameStyle::Alias, _) => "小芸",
            (Self::Mg, PlatformNameStyle::Alias, _) => "小蜜",
            (Self::Bili, _, _) => "哔哩哔哩",
        }
    }

    pub const fn visible(bilibili_enabled: bool) -> &'static [Self] {
        if bilibili_enabled {
            PLATFORMS_WITH_BILI
        } else {
            PLATFORMS_DEFAULT
        }
    }
}

/// Online search categories matching `SearchPage.qml:18, 80`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SearchCategory {
    #[default]
    Songs,
    Playlists,
    Albums,
}

impl SearchCategory {
    pub const fn id_str(self) -> &'static str {
        match self {
            Self::Songs => "songs",
            Self::Playlists => "playlists",
            Self::Albums => "albums",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim() {
            "songs" => Some(Self::Songs),
            "playlists" => Some(Self::Playlists),
            "albums" => Some(Self::Albums),
            _ => None,
        }
    }

    pub const fn label(self, locale: SearchLocale) -> &'static str {
        match (self, locale) {
            (Self::Songs, SearchLocale::English) => "Tracks",
            (Self::Playlists, SearchLocale::English) => "Playlists",
            (Self::Albums, SearchLocale::English) => "Albums",
            (Self::Songs, _) => "歌曲",
            (Self::Playlists, _) => "歌单",
            (Self::Albums, _) => "专辑",
        }
    }

    pub const fn visible(bilibili_selected: bool) -> &'static [Self] {
        if bilibili_selected {
            CATEGORIES_BILI
        } else {
            CATEGORIES_DEFAULT
        }
    }
}

// ---------------------------------------------------------------------------
// Palette tokens (GPUI byte order: `rgba` is `0xRR_GG_BB_AA`)
// ---------------------------------------------------------------------------

/// Color tokens derived verbatim from `SearchPage.qml`, `SegmentedTabBar.qml`,
/// and `AppTheme.qml`. Keeps `dark_mode` and `canvas_dark` separate because
/// `SearchTabs` leaves `accentColor` on `AppTheme.textPrimary` (`darkMode`)
/// while overriding `textColor` to `AppTheme.canvasText` (`canvasDark`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnlineSearchPalette {
    pub dark_mode: bool,
    pub canvas_dark: bool,
    /// `SearchPage.qml:44`: `canvasDark ? "#20262c" : "#f2f4f6"`.
    pub toolbar_glass_tint_rgb: u32,
    /// `SearchPage.qml:45`: `canvasDark ? 0.12 : 0.16`.
    pub toolbar_glass_tint_strength: f32,
    /// Static fallback tint combining `toolbar_glass_tint_rgb` and strength.
    pub toolbar_glass_tint_rgba: u32,
    /// `SearchPage.qml:46` + `GlassSurface.qml:27`: `#000000` at opacity `0.04`.
    pub toolbar_glass_shadow_rgba: u32,
    /// `AppTheme.qml:106`: QML `#d4434f59` (dark) / `#d9f7f8fa` (light).
    pub tab_selected_bg_rgba: u32,
    /// `SearchPage.qml:57`: QML `#18ffffff`.
    pub tab_hover_bg_rgba: u32,
    /// `SegmentedTabBar.qml:14` + `AppTheme.qml:99`.
    pub tab_selected_text_rgb: u32,
    /// `SearchPage.qml:56` + `AppTheme.qml:61`.
    pub tab_text_rgb: u32,
    /// `SearchPage.qml:136` + `AppTheme.qml:62`.
    pub canvas_secondary_rgb: u32,
    /// `SearchPage.qml:166`: QML `#45ffffff`.
    pub pager_selected_bg_rgba: u32,
    /// `SearchPage.qml:166`: QML `#20ffffff`.
    pub pager_hover_bg_rgba: u32,
    /// `SearchPage.qml:168`: `0.3` for disabled arrow buttons (ellipsis stays `1.0`).
    pub pager_disabled_opacity: f32,
}

impl OnlineSearchPalette {
    pub const fn for_theme(dark_mode: bool, canvas_dark: bool) -> Self {
        let (toolbar_glass_tint_rgb, toolbar_glass_tint_strength, toolbar_glass_tint_rgba) =
            if canvas_dark {
                (0x20_26_2C, 0.12, 0x20_26_2C_1F)
            } else {
                (0xF2_F4_F6, 0.16, 0xF2_F4_F6_29)
            };
        let (tab_selected_bg_rgba, tab_selected_text_rgb) = if dark_mode {
            (0x43_4F_59_D4, 0xF3_F6_F8)
        } else {
            (0xF7_F8_FA_D9, 0x20_26_2B)
        };
        let (tab_text_rgb, canvas_secondary_rgb) = if canvas_dark {
            (0xF9_FB_FF, 0xD4_DC_E5)
        } else {
            (0x20_26_2B, 0x4E_58_64)
        };
        Self {
            dark_mode,
            canvas_dark,
            toolbar_glass_tint_rgb,
            toolbar_glass_tint_strength,
            toolbar_glass_tint_rgba,
            toolbar_glass_shadow_rgba: 0x00_00_00_0A,
            tab_selected_bg_rgba,
            tab_hover_bg_rgba: 0xFF_FF_FF_18,
            tab_selected_text_rgb,
            tab_text_rgb,
            canvas_secondary_rgb,
            pager_selected_bg_rgba: 0xFF_FF_FF_45,
            pager_hover_bg_rgba: 0xFF_FF_FF_20,
            pager_disabled_opacity: PAGER_DISABLED_OPACITY,
        }
    }
}

// ---------------------------------------------------------------------------
// State injected by host (no network, persistence, or routing inside widget)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlineSearchToolbarState {
    pub platform: SearchPlatform,
    /// Controlled by backend authorization/setting (`account.bilibili.sourceEnabled`).
    pub bilibili_enabled: bool,
    pub category: SearchCategory,
    pub name_style: PlatformNameStyle,
    pub locale: SearchLocale,
    /// Matches `SearchPage.qml:19`: `query.trim().length > 0`.
    pub has_query: bool,
    pub current_page: u32,
    pub page_count: u32,
    pub busy: bool,
    /// `Some(n)` mirrors `searchTotal >= 0`; `None` falls back to `result_len`.
    pub total_results: Option<u64>,
    pub result_len: usize,
    /// `false` when backend online controller is absent/unavailable (emits no events).
    pub controls_enabled: bool,
    pub dark_mode: bool,
    pub canvas_dark: bool,
    pub motion_enabled: bool,
    pub bright_motion_style: bool,
    /// The host injects the current application reduced-motion setting.
    pub reduced_motion: bool,
}

impl Default for OnlineSearchToolbarState {
    fn default() -> Self {
        Self::new(SearchPlatform::Kw, SearchCategory::Songs)
    }
}

impl OnlineSearchToolbarState {
    pub fn new(platform: SearchPlatform, category: SearchCategory) -> Self {
        Self {
            platform,
            bilibili_enabled: false,
            category,
            name_style: PlatformNameStyle::default(),
            locale: SearchLocale::default(),
            has_query: false,
            current_page: 1,
            page_count: 1,
            busy: false,
            total_results: None,
            result_len: 0,
            controls_enabled: true,
            dark_mode: false,
            canvas_dark: false,
            motion_enabled: true,
            bright_motion_style: false,
            reduced_motion: false,
        }
    }

    /// Defensive guard: if host clears `bilibili_enabled` while `platform == Bili`,
    /// collapse visual selection back to `Kw` so the hidden Bili tab cannot leave
    /// the category bar stuck in the 2-tab Bilibili layout.
    pub fn effective_platform(&self) -> SearchPlatform {
        if !self.bilibili_enabled && self.platform == SearchPlatform::Bili {
            SearchPlatform::Kw
        } else {
            self.platform
        }
    }

    pub fn bilibili_selected(&self) -> bool {
        self.bilibili_enabled && self.platform == SearchPlatform::Bili
    }

    pub fn visible_platforms(&self) -> &'static [SearchPlatform] {
        SearchPlatform::visible(self.bilibili_enabled)
    }

    /// Mirrors `SearchPage.qml:68`: `Math.max(0, platformIds.indexOf(platform))`.
    pub fn selected_platform_index(&self) -> usize {
        let target = self.effective_platform();
        self.visible_platforms()
            .iter()
            .position(|&p| p == target)
            .unwrap_or(0)
    }

    pub fn visible_categories(&self) -> &'static [SearchCategory] {
        SearchCategory::visible(self.bilibili_selected())
    }

    /// Mirrors `SearchPage.qml:82`: `Math.max(0, categoryIds.indexOf(category))`.
    pub fn selected_category_index(&self) -> usize {
        self.visible_categories()
            .iter()
            .position(|&c| c == self.category)
            .unwrap_or(0)
    }

    pub fn effective_page_count(&self) -> u32 {
        self.page_count.max(1)
    }

    pub fn effective_current_page(&self) -> u32 {
        self.current_page.clamp(1, self.effective_page_count())
    }

    pub fn should_show_footer(&self) -> bool {
        self.has_query
    }

    /// Mirrors `SearchPage.qml:135`.
    pub fn result_count_text(&self) -> String {
        if self.busy {
            return match self.locale {
                SearchLocale::Chinese => "搜索中…",
                SearchLocale::English => "Searching…",
            }.to_string();
        }
        let suffix = match self.locale {
            SearchLocale::Chinese => " 条结果",
            SearchLocale::English => " results",
        };
        match self.total_results {
            Some(total) => format!("{total}{suffix}"),
            None => format!("{}{suffix}", self.result_len),
        }
    }

    pub fn palette(&self) -> OnlineSearchPalette {
        OnlineSearchPalette::for_theme(self.dark_mode, self.canvas_dark)
    }

    pub fn motion_active(&self) -> bool {
        self.motion_enabled && !self.reduced_motion
    }

    pub fn resolve_platform_click(&self, platform: SearchPlatform) -> Option<SearchPlatform> {
        if !self.controls_enabled {
            return None;
        }
        if platform == SearchPlatform::Bili && !self.bilibili_enabled {
            return None;
        }
        Some(platform)
    }

    pub fn resolve_category_click(&self, category: SearchCategory) -> Option<SearchCategory> {
        if !self.controls_enabled {
            return None;
        }
        if category == SearchCategory::Albums && self.bilibili_selected() {
            return None;
        }
        Some(category)
    }

    pub fn resolve_page_click(&self, button: PageButton) -> Option<u32> {
        if !self.controls_enabled || !self.has_query || self.page_count == 0 || !button.enabled {
            return None;
        }
        // A page switch or result refresh can invalidate an already painted button.
        compute_pagination_items(self.current_page, self.page_count)
            .iter()
            .find(|candidate| **candidate == button)
            .and_then(|candidate| candidate.destination)
    }
}

// ---------------------------------------------------------------------------
// Geometry calculation
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabBarGeometry {
    pub bounds: Rect,
    pub indicator: Rect,
    pub cell_width: f32,
    pub cell_count: usize,
    pub selected_index: usize,
}

impl TabBarGeometry {
    /// Local `x` of the sliding selection pill inside the toolbar (`SegmentedTabBar.qml:32, 40`).
    pub fn indicator_x_for(&self, visual_index: f32) -> f32 {
        let idx = if visual_index.is_finite() {
            visual_index
        } else {
            self.selected_index as f32
        };
        TAB_OUTER_PADDING + idx * self.cell_width
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolbarsGeometry {
    pub page_width: f32,
    pub platforms: TabBarGeometry,
    pub categories: TabBarGeometry,
    pub gap_between: f32,
    pub content_top_y: f32,
    pub content_width: f32,
}

pub fn sanitize_page_width(page_width: f32) -> f32 {
    if page_width.is_finite() && page_width > 0.0 {
        page_width
    } else {
        0.0
    }
}

/// Exact toolbar formulas from `SearchPage.qml:59-85`.
pub fn compute_toolbars_geometry(
    page_width: f32,
    state: &OnlineSearchToolbarState,
) -> ToolbarsGeometry {
    let w = sanitize_page_width(page_width);
    let bili_enabled = state.bilibili_enabled;
    let bili_selected = state.bilibili_selected();

    let platforms_max = if bili_enabled {
        PLATFORM_MAX_WIDTH_WITH_BILI
    } else {
        PLATFORM_MAX_WIDTH_DEFAULT
    };
    let platforms_ratio = if bili_enabled {
        PLATFORM_WIDTH_RATIO_WITH_BILI
    } else {
        PLATFORM_WIDTH_RATIO_DEFAULT
    };
    let platforms_width = platforms_max.min(w * platforms_ratio).max(0.0);
    let platform_count = state.visible_platforms().len();
    let platform_idx = state.selected_platform_index();
    let platform_cell_w = if platform_count > 0 {
        ((platforms_width - TAB_OUTER_PADDING * 2.0) / platform_count as f32).max(0.0)
    } else {
        0.0
    };

    let categories_max = if bili_selected {
        CATEGORY_MAX_WIDTH_BILI
    } else {
        CATEGORY_MAX_WIDTH_DEFAULT
    };
    let categories_width = categories_max
        .min(w - platforms_width - TOOLBAR_TOTAL_H_PADDING)
        .max(0.0);
    let categories_x = w - TOOLBAR_SIDE_MARGIN - categories_width;
    let category_count = state.visible_categories().len();
    let category_idx = state.selected_category_index();
    let category_cell_w = if category_count > 0 {
        ((categories_width - TAB_OUTER_PADDING * 2.0) / category_count as f32).max(0.0)
    } else {
        0.0
    };

    let (content_top_y, side_inset) = if state.category == SearchCategory::Songs {
        (SONGS_CONTENT_TOP_Y, SONGS_CONTENT_SIDE_INSET)
    } else {
        (COLLECTION_CONTENT_TOP_Y, COLLECTION_CONTENT_SIDE_INSET)
    };

    let platforms = TabBarGeometry {
        bounds: Rect {
            x: TOOLBAR_SIDE_MARGIN,
            y: TOOLBAR_TOP_Y,
            width: platforms_width,
            height: TOOLBAR_HEIGHT,
        },
        indicator: Rect {
            x: TAB_OUTER_PADDING + platform_idx as f32 * platform_cell_w,
            y: TAB_OUTER_PADDING,
            width: platform_cell_w,
            height: TAB_CELL_HEIGHT,
        },
        cell_width: platform_cell_w,
        cell_count: platform_count,
        selected_index: platform_idx,
    };
    let categories = TabBarGeometry {
        bounds: Rect {
            x: categories_x,
            y: TOOLBAR_TOP_Y,
            width: categories_width,
            height: TOOLBAR_HEIGHT,
        },
        indicator: Rect {
            x: TAB_OUTER_PADDING + category_idx as f32 * category_cell_w,
            y: TAB_OUTER_PADDING,
            width: category_cell_w,
            height: TAB_CELL_HEIGHT,
        },
        cell_width: category_cell_w,
        cell_count: category_count,
        selected_index: category_idx,
    };

    ToolbarsGeometry {
        page_width: w,
        gap_between: categories.bounds.x - (platforms.bounds.x + platforms.bounds.width),
        platforms,
        categories,
        content_top_y,
        content_width: (w - side_inset * 2.0).max(0.0),
    }
}

// ---------------------------------------------------------------------------
// Pagination items & footer geometry (`SearchPage.qml:125-184`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageButtonKind {
    Prev,
    Next,
    Ellipsis,
    Page(u32),
}

impl PageButtonKind {
    /// Mirrors QML `modelData` (`-1`, `-2`, `0`, `n`) used in `objectName`.
    pub const fn model_data_code(self) -> i64 {
        match self {
            Self::Prev => -1,
            Self::Next => -2,
            Self::Ellipsis => 0,
            Self::Page(n) => n as i64,
        }
    }

    pub const fn static_label(self) -> Option<&'static str> {
        match self {
            Self::Prev => Some("‹"),
            Self::Next => Some("›"),
            Self::Ellipsis => Some("…"),
            Self::Page(_) => None,
        }
    }

    pub fn format_label(self) -> String {
        match self.static_label() {
            Some(s) => s.to_string(),
            None => match self {
                Self::Page(n) => n.to_string(),
                _ => String::new(),
            },
        }
    }

    pub const fn is_arrow(self) -> bool {
        matches!(self, Self::Prev | Self::Next)
    }

    pub const fn font_size(self) -> f32 {
        if self.is_arrow() {
            PAGER_ARROW_FONT_SIZE
        } else {
            PAGER_NUMBER_FONT_SIZE
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageButton {
    pub kind: PageButtonKind,
    pub destination: Option<u32>,
    pub selected: bool,
    pub enabled: bool,
    pub opacity: f32,
}

/// Inline stack buffer holding the pagination sequence without heap allocation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaginationItems {
    items: [PageButton; MAX_PAGINATION_ITEMS],
    len: usize,
}

impl PaginationItems {
    fn push(&mut self, item: PageButton) {
        debug_assert!(self.len < MAX_PAGINATION_ITEMS);
        if self.len < MAX_PAGINATION_ITEMS {
            self.items[self.len] = item;
            self.len += 1;
        }
    }

    pub fn as_slice(&self) -> &[PageButton] {
        &self.items[..self.len]
    }
}

impl Deref for PaginationItems {
    type Target = [PageButton];

    fn deref(&self) -> &Self::Target {
        self.as_slice()
    }
}

fn make_button(kind: PageButtonKind, current: u32, page_count: u32) -> PageButton {
    let destination = match kind {
        PageButtonKind::Prev => current.checked_sub(1).filter(|&d| d >= 1),
        PageButtonKind::Next => current.checked_add(1).filter(|&d| d <= page_count),
        PageButtonKind::Ellipsis => None,
        PageButtonKind::Page(n) => (n >= 1 && n <= page_count).then_some(n),
    };
    let selected = matches!(kind, PageButtonKind::Page(n) if n == current);
    let enabled = kind != PageButtonKind::Ellipsis && destination.is_some();
    let opacity = if enabled || kind == PageButtonKind::Ellipsis {
        1.0
    } else {
        PAGER_DISABLED_OPACITY
    };
    PageButton {
        kind,
        destination,
        selected,
        enabled,
        opacity,
    }
}

/// Exact pagination window algorithm from `SearchPage.qml:144-151`, using `u64`
/// intermediates so extreme values up to `u32::MAX` never overflow or loop.
pub fn compute_pagination_items(raw_current_page: u32, raw_page_count: u32) -> PaginationItems {
    let page_count = raw_page_count.max(1);
    let current = raw_current_page.clamp(1, page_count);
    let cur64 = u64::from(current);
    let cnt64 = u64::from(page_count);

    let first = cur64.saturating_sub(2).max(2);
    let last = cnt64.saturating_sub(1).min(cur64.saturating_add(2).max(5));

    let empty = PageButton {
        kind: PageButtonKind::Ellipsis,
        destination: None,
        selected: false,
        enabled: false,
        opacity: 1.0,
    };
    let mut out = PaginationItems {
        items: [empty; MAX_PAGINATION_ITEMS],
        len: 0,
    };

    out.push(make_button(PageButtonKind::Prev, current, raw_page_count));
    out.push(make_button(PageButtonKind::Page(1), current, raw_page_count));
    if first > 2 {
        out.push(make_button(PageButtonKind::Ellipsis, current, page_count));
    }
    if first <= last {
        for n in first..=last {
            out.push(make_button(
                PageButtonKind::Page(n as u32),
                current,
                page_count,
            ));
        }
    }
    if last < cnt64.saturating_sub(1) {
        out.push(make_button(PageButtonKind::Ellipsis, current, page_count));
    }
    if page_count > 1 {
        out.push(make_button(
            PageButtonKind::Page(page_count),
            current,
            page_count,
        ));
    }
    out.push(make_button(PageButtonKind::Next, current, page_count));
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaginationFooterGeometry {
    pub width: f32,
    pub height: f32,
    pub controls_height: f32,
    pub pager: Rect,
    pub result_count_left: f32,
    pub result_count_center_y: f32,
    /// Ellipsis guard so narrow viewports never draw the count over the pager.
    pub result_count_max_width: f32,
    pub buttons: PaginationItems,
}

/// Exact footer geometry from `SearchPage.qml:127-164`.
pub fn compute_footer_geometry(
    page_width: f32,
    state: &OnlineSearchToolbarState,
) -> PaginationFooterGeometry {
    let w = sanitize_page_width(page_width);
    let side_inset = if state.category == SearchCategory::Songs {
        SONGS_CONTENT_SIDE_INSET
    } else {
        COLLECTION_CONTENT_SIDE_INSET
    };
    let footer_width = (w - side_inset * 2.0).max(0.0);
    let buttons = compute_pagination_items(state.current_page, state.page_count);
    let n = buttons.len();
    let buttons_width = if n > 0 {
        n as f32 * PAGER_BUTTON_SIZE + (n - 1) as f32 * PAGER_BUTTON_SPACING
    } else {
        0.0
    };
    let pager_width = buttons_width + PAGER_H_PADDING * 2.0;
    let pager_x = (footer_width - pager_width) * 0.5;
    let result_count_max_width = (pager_x - FOOTER_RESULT_LEFT_MARGIN - 8.0).max(0.0);

    PaginationFooterGeometry {
        width: footer_width,
        height: FOOTER_TOTAL_HEIGHT,
        controls_height: FOOTER_CONTROLS_HEIGHT,
        pager: Rect {
            x: pager_x,
            y: PAGER_TOP_Y,
            width: pager_width,
            height: PAGER_HEIGHT,
        },
        result_count_left: FOOTER_RESULT_LEFT_MARGIN,
        result_count_center_y: PAGER_TOP_Y + PAGER_HEIGHT * 0.5,
        result_count_max_width,
        buttons,
    }
}

// ---------------------------------------------------------------------------
// Motion timing, Bezier curve, and compact value animator
// ---------------------------------------------------------------------------

/// `AppTheme.qml:84-86`, returning `0.0` when motion is disabled or reduced.
pub fn effective_duration_ms(
    base_ms: f32,
    motion_enabled: bool,
    bright_style: bool,
    reduced_motion: bool,
) -> f32 {
    if !motion_enabled || reduced_motion || !base_ms.is_finite() || base_ms <= 0.0 {
        return 0.0;
    }
    let scale = if bright_style {
        BRIGHT_MOTION_SCALE
    } else {
        1.0
    };
    (base_ms * scale + 0.5).floor().max(0.0)
}

#[inline]
fn cubic_coord(u: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

#[inline]
fn cubic_deriv(u: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * p1 + 6.0 * inv * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
}

/// Evaluates `SegmentedTabBar.qml:45` cubic Bezier `[0.77, 0.0, 0.175, 1.0]`.
pub fn tab_slide_curve(t: f32) -> f32 {
    if !t.is_finite() || t >= 1.0 {
        return 1.0;
    }
    if t <= 0.0 {
        return 0.0;
    }
    let [x1, y1, x2, y2] = TAB_SLIDE_BEZIER;
    let mut u = t;
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    for _ in 0..8 {
        let err = cubic_coord(u, x1, x2) - t;
        if err.abs() < 1.0e-5 {
            return cubic_coord(u, y1, y2);
        }
        if err < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        let d = cubic_deriv(u, x1, x2);
        if d.abs() < 1.0e-6 {
            break;
        }
        let next = u - err / d;
        u = if next > lo && next < hi {
            next
        } else {
            0.5 * (lo + hi)
        };
    }
    for _ in 0..16 {
        let mid = 0.5 * (lo + hi);
        if (cubic_coord(mid, x1, x2) - t).abs() < 1.0e-5 {
            return cubic_coord(mid, y1, y2);
        }
        if cubic_coord(mid, x1, x2) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    cubic_coord(0.5 * (lo + hi), y1, y2)
}

/// Reusable single-float animator stopping immediately on convergence
/// (zero idle redraws). Used for both the `220ms` Bezier tab indicator slide
/// and the `100ms` linear pagination button press scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ValueAnimator {
    current: f32,
    from: f32,
    target: f32,
    started_at_ms: Option<f64>,
    duration_ms: f32,
    use_tab_bezier: bool,
}

impl ValueAnimator {
    pub const fn new(initial: f32, use_tab_bezier: bool) -> Self {
        Self {
            current: initial,
            from: initial,
            target: initial,
            started_at_ms: None,
            duration_ms: 0.0,
            use_tab_bezier,
        }
    }

    #[inline]
    pub const fn value(&self) -> f32 {
        self.current
    }

    #[inline]
    pub const fn is_animating(&self) -> bool {
        self.started_at_ms.is_some()
    }

    pub fn snap(&mut self, value: f32) {
        self.current = value;
        self.from = value;
        self.target = value;
        self.started_at_ms = None;
        self.duration_ms = 0.0;
    }

    pub fn set_target(
        &mut self,
        next: f32,
        now_ms: f64,
        base_duration_ms: f32,
        motion_enabled: bool,
        bright_style: bool,
        reduced_motion: bool,
    ) -> bool {
        let _ = self.advance(now_ms);
        if !next.is_finite() {
            return self.is_animating();
        }
        if (next - self.target).abs() < 1.0e-4 && self.started_at_ms.is_some() {
            return true;
        }
        if (next - self.current).abs() < 1.0e-4 {
            self.snap(next);
            return false;
        }
        let dur = effective_duration_ms(
            base_duration_ms,
            motion_enabled,
            bright_style,
            reduced_motion,
        );
        if dur <= 0.0 || !now_ms.is_finite() {
            self.snap(next);
            return false;
        }
        self.from = self.current;
        self.target = next;
        self.started_at_ms = Some(now_ms);
        self.duration_ms = dur;
        true
    }

    /// Advances to `now_ms`, returning `(value, still_animating)`.
    pub fn advance(&mut self, now_ms: f64) -> (f32, bool) {
        let Some(start) = self.started_at_ms else {
            return (self.current, false);
        };
        if self.duration_ms <= 0.0 || !now_ms.is_finite() {
            self.snap(self.target);
            return (self.current, false);
        }
        let elapsed = (now_ms - start).max(0.0) as f32;
        if elapsed >= self.duration_ms {
            self.snap(self.target);
            return (self.current, false);
        }
        let t = (elapsed / self.duration_ms).clamp(0.0, 1.0);
        let eased = if self.use_tab_bezier {
            tab_slide_curve(t)
        } else {
            t
        };
        self.current = self.from + (self.target - self.from) * eased;
        (self.current, true)
    }
}
