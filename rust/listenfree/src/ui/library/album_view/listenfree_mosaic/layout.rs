//! Pure geometry, math, color tokens, localization, and layout metrics for
//! ListenFree's original `AlbumMosaicPage.qml` + `album_mosaic_model.h`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/AlbumMosaicPage.qml` (lines 1-251)
//! - `src/qmlbridge/album_mosaic_model.h` (lines 1-121)
//! - `music_player_desktop/AppShell.qml` (lines 130-149, 807-848)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 41, 76-114)
//! - `music_player_desktop/components/SongRow.qml` (lines 31-149)
//! - `music_player_desktop/components/RoundIconButton.qml` (lines 15-53, 120-130)
//! - `music_player_desktop/components/SongContextMenu.qml` (lines 1-33)
//! - `music_player_desktop/components/ContextMenu.qml` (lines 13, 59-68, 74-150)
//! - `music_player_desktop/pages/SettingsPage.qml` (line 848)
//! - `music_player_desktop/translations/en_US.json`
//!
//! Zero GPUI or external crate dependencies so this module compiles and tests
//! standalone under `rustc --edition=2024 --test -D warnings`.

// ---------------------------------------------------------------------------
// World & chunk geometry (`album_mosaic_model.h:20, 79-80, 96-98`)
// ---------------------------------------------------------------------------

/// Base grid cell size in logical pixels (`AlbumMosaicModel::Unit = 144`).
pub const UNIT: i64 = 144;
pub const UNIT_F64: f64 = 144.0;
/// Number of grid cells along each chunk edge (`4 × 4` partition).
pub const CHUNK_CELLS: i64 = 4;
/// Chunk width/height in logical pixels (`144 × 4 = 576`).
pub const CHUNK_PX: f64 = 576.0;
/// Uniform seam between adjacent tiles (`p.width() * Unit - 3`).
pub const TILE_GAP: f64 = 3.0;
/// Number of tiles inside every chunk.
pub const TILES_PER_CHUNK: usize = 8;

/// Complete 4×4 partition: `[x_cell, y_cell, width_cells, height_cells]`.
/// Mirrors `album_mosaic_model.h:79-80` exactly; total area is 16 cells.
pub const CHUNK_PATTERN: [[i64; 4]; TILES_PER_CHUNK] = [
    [0, 0, 2, 2],
    [2, 0, 2, 1],
    [2, 1, 1, 2],
    [3, 1, 1, 1],
    [0, 2, 1, 2],
    [1, 2, 1, 1],
    [1, 3, 2, 1],
    [3, 2, 1, 2],
];

/// Maximum absolute cell coordinate accepted from floating-point pan values so
/// multiplying by `UNIT` and adding guard bands can never overflow `i64`.
const MAX_SAFE_CELL: f64 = (i64::MAX / (UNIT * 4)) as f64;

// ---------------------------------------------------------------------------
// Timing, camera, interaction & chrome constants (`AlbumMosaicPage.qml`, `AppTheme.qml`)
// ---------------------------------------------------------------------------

/// Base duration for camera pan and tile expansion/collapse (`AlbumMosaicPage.qml:81, 82, 86`).
pub const ANIMATION_BASE_MS: f32 = 420.0;
/// `AppTheme.qml:82` (`motionStyle === "Bright" ? 0.72 : 1.0`).
pub const BRIGHT_MOTION_SCALE: f32 = 0.72;
/// `AppTheme.qml:41` (`toolbarHeight: 58`), used in `AlbumMosaicPage.qml:74`.
pub const TOP_TOOLBAR_INSET: f64 = 58.0;
/// Floating player clearance used in `AlbumMosaicPage.qml:74`.
pub const BOTTOM_PLAYER_INSET: f64 = 104.0;
/// Default drag threshold matching Qt `QStyleHints::startDragDistance` (10 logical px).
pub const DRAG_THRESHOLD_PX: f64 = 10.0;
/// Qt `angleDelta` units per wheel notch (15° × 8 = 120).
pub const QT_ANGLE_DELTA_PER_NOTCH: f64 = 120.0;
/// `AlbumMosaicPage.qml:174` (`event.angleDelta * 0.6`).
pub const WALL_WHEEL_ANGLE_SCALE: f64 = 0.6;
/// `AlbumMosaicPage.qml:230` (`event.angleDelta.y * 0.5`).
pub const TRACKS_WHEEL_ANGLE_SCALE: f64 = 0.5;
/// Approximate pixel step per GPUI `ScrollDelta::Lines` unit (3 lines/notch → 72 px, matching Qt 120×0.6).
pub const WALL_WHEEL_PIXELS_PER_LINE: f64 = 24.0;
/// Approximate pixel step per GPUI `ScrollDelta::Lines` unit for track list (3 lines/notch → 60 px, matching Qt 120×0.5).
pub const TRACKS_WHEEL_PIXELS_PER_LINE: f64 = 20.0;

/// Decode size hint for mosaic cover images (`AlbumMosaicPage.qml:125-126`).
pub const MOSAIC_COVER_DECODE_PX: u32 = 320;
/// `AppTheme.qml:32` Thumbnail tier base size (64 px × DPR, clamped to 2400).
pub const ARTWORK_THUMBNAIL_BASE_PX: f32 = 64.0;
pub const ARTWORK_MAX_DECODE_PX: f32 = 2400.0;

/// `AlbumMosaicPage.qml:141` (`tile.width > 78 && tile.height > 70`).
pub const TILE_TEXT_MIN_WIDTH: f32 = 78.0;
pub const TILE_TEXT_MIN_HEIGHT: f32 = 70.0;
pub const TILE_TEXT_INSET: f32 = 12.0;
pub const TILE_TEXT_SPACING: f32 = 4.0;
pub const TILE_TITLE_FONT_SIZE: f32 = 15.0;
pub const TILE_TITLE_LINE_HEIGHT: f32 = 19.5;
pub const TILE_ARTIST_FONT_SIZE: f32 = 10.0;

/// `AlbumMosaicPage.qml:151` top fade height.
pub const HEADER_FADE_HEIGHT: f32 = 88.0;
/// Relative split position for the 3-stop header fade gradient (`0.65`).
pub const HEADER_FADE_MID_STOP: f32 = 0.65;
/// Relative split position for the 3-stop tile scrim gradient (`0.45`).
pub const TILE_SCRIM_MID_STOP: f32 = 0.45;
/// Relative split position for the 3-stop detail dimming gradient (`0.35`).
pub const DETAIL_SCRIM_MID_STOP: f32 = 0.35;

/// `AlbumMosaicPage.qml:197-208` detail overlay geometry.
pub const DETAIL_CONTENT_REVEAL_START: f64 = 0.35;
pub const DETAIL_TITLE_X: f32 = 20.0;
pub const DETAIL_TITLE_Y: f32 = 20.0;
pub const DETAIL_TITLE_RIGHT_RESERVE: f32 = 106.0;
pub const DETAIL_TITLE_FONT_SIZE: f32 = 23.0;
pub const DETAIL_SUBTITLE_X: f32 = 20.0;
pub const DETAIL_SUBTITLE_Y: f32 = 54.0;
pub const DETAIL_SUBTITLE_HORIZONTAL_RESERVE: f32 = 40.0;
pub const DETAIL_SUBTITLE_FONT_SIZE: f32 = 12.0;
pub const DETAIL_BUTTONS_RIGHT_MARGIN: f32 = 12.0;
pub const DETAIL_BUTTONS_Y: f32 = 17.0;
pub const DETAIL_BUTTONS_SPACING: f32 = 2.0;
pub const DETAIL_BUTTON_DIAMETER: f32 = 32.0;
pub const DETAIL_BUTTON_GLYPH_SIZE: f32 = DETAIL_BUTTON_DIAMETER * 0.52;
pub const DETAIL_TRACKS_X: f32 = 10.0;
pub const DETAIL_TRACKS_Y: f32 = 86.0;
pub const DETAIL_TRACKS_BOTTOM_MARGIN: f32 = 10.0;

/// `RoundIconButton.qml:45, 49-51`.
pub const ROUND_BUTTON_SCALE_REST: f32 = 1.0;
pub const ROUND_BUTTON_SCALE_HOVER: f32 = 1.025;
pub const ROUND_BUTTON_SCALE_PRESSED: f32 = 0.96;
pub const ROUND_BUTTON_SCALE_BASE_MS: f32 = 120.0;
pub const ROUND_BUTTON_BEZIER: [f64; 4] = [0.23, 1.0, 0.32, 1.0];

/// `SongRow.qml:31, 52-59, 65-66, 97-149`.
pub const SONG_ROW_COMPACT_BREAKPOINT: f32 = 620.0;
pub const SONG_ROW_HEIGHT_COMPACT: f32 = 60.0;
pub const SONG_ROW_HEIGHT_NORMAL: f32 = 62.0;
pub const SONG_ROW_RADIUS: f32 = 10.0;
pub const SONG_ROW_COVER_RADIUS: f32 = 7.0;
pub const SONG_ROW_ACTION_HEIGHT: f32 = 34.0;
pub const SONG_ROW_ACTION_PILL_SIZE: f32 = 28.0;
pub const SONG_ROW_ACTION_PILL_RADIUS: f32 = 8.0;
pub const SONG_ROW_ACTION_GLYPH_SIZE: f32 = 18.0;
pub const SONG_ROW_PLAY_GLYPH_SIZE: f32 = 16.0;
pub const SONG_ROW_TITLE_SPACING: f32 = 4.0;
pub const SONG_ROW_DISABLED_OPACITY: f32 = 0.3;

/// `ContextMenu.qml:13, 59-62, 74-77, 101-117, 132`.
pub const MENU_WIDTH: f32 = 218.0;
pub const MENU_VIEWPORT_MARGIN: f32 = 8.0;
pub const MENU_PADDING: f32 = 6.0;
pub const MENU_RADIUS: f32 = 14.0;
pub const MENU_ITEM_HEIGHT: f32 = 34.0;
pub const MENU_ITEM_RADIUS: f32 = 8.0;
pub const MENU_ITEM_HORIZONTAL_PADDING: f32 = 12.0;
pub const MENU_ITEM_FONT_SIZE: f32 = 13.0;
pub const MENU_SEPARATOR_SPACE: f32 = 7.0;
pub const MENU_SEPARATOR_TOP_Y: f32 = 3.0;
pub const MENU_SEPARATOR_INSET: f32 = 8.0;
pub const MENU_SEPARATOR_HEIGHT: f32 = 1.0;

/// `AlbumMosaicPage.qml:245-250` empty state layout.
pub const EMPTY_LEFT_EXTRA: f32 = 32.0;
pub const EMPTY_TOP_Y: f32 = 106.0;
pub const EMPTY_RIGHT_MARGIN: f32 = 32.0;
pub const EMPTY_SPACING: f32 = 10.0;
pub const EMPTY_TITLE_FONT_SIZE: f32 = 26.0;
pub const EMPTY_BODY_FONT_SIZE: f32 = 13.0;

/// `AppTheme.qml:76`.
pub const FONT_FAMILY_WINDOWS: &str = "Microsoft YaHei UI";

// ---------------------------------------------------------------------------
// Palette tokens (GPUI byte order: `rgba` is `0xRR_GG_BB_AA`)
// ---------------------------------------------------------------------------

/// Literal colors extracted from `AlbumMosaicPage.qml`, `AppTheme.qml`,
/// `SongRow.qml`, `CoverArt.qml`, and `ContextMenu.qml`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MosaicPalette {
    pub wall_bg_rgb: u32,
    pub tile_bg_rgb: u32,
    pub placeholder_bg_rgb: u32,
    pub placeholder_glyph_rgba: u32,
    pub tile_scrim_top_rgba: u32,
    pub tile_scrim_mid_rgba: u32,
    pub tile_scrim_bottom_rgba: u32,
    pub tile_title_rgb: u32,
    pub tile_artist_rgb: u32,
    pub tile_hover_bg_rgba: u32,
    pub tile_hover_border_rgba: u32,
    pub header_fade_top_rgba: u32,
    pub header_fade_mid_rgba: u32,
    pub header_fade_bottom_rgba: u32,
    pub detail_scrim_top_rgba: u32,
    pub detail_scrim_mid_rgba: u32,
    pub detail_scrim_bottom_rgba: u32,
    pub detail_border_rgba: u32,
    pub detail_title_rgb: u32,
    pub detail_subtitle_rgb: u32,
    pub detail_button_glyph_rgb: u32,
    /// `AppTheme.actionHover` / `actionPressed` with `canvasDark = true` (`AppShell.qml:149`).
    pub detail_button_hover_rgba: u32,
    pub detail_button_pressed_rgba: u32,
    /// `SongRow.qml` with `lightText: true, canvasText: false`.
    pub row_current_bg_rgba: u32,
    pub row_hover_bg_rgba: u32,
    pub row_primary_text_rgb: u32,
    pub row_secondary_text_rgb: u32,
    pub row_muted_text_rgb: u32,
    pub row_action_hover_rgba: u32,
    pub row_action_pressed_rgba: u32,
    pub accent_rgb: u32,
    /// `ContextMenu.qml` surfaces (follow `AppTheme.darkMode`).
    pub menu_bg_rgba: u32,
    pub menu_border_rgba: u32,
    pub menu_divider_rgba: u32,
    pub menu_text_rgb: u32,
    pub menu_muted_text_rgb: u32,
    pub menu_destructive_text_rgb: u32,
    pub menu_hover_bg_rgba: u32,
    pub menu_destructive_hover_bg_rgba: u32,
    pub menu_shadow_rgba: u32,
    /// `AlbumMosaicPage.qml:248-249`.
    pub empty_title_rgb: u32,
    pub empty_body_rgb: u32,
}

impl MosaicPalette {
    pub const fn for_theme(dark_mode: bool) -> Self {
        let (
            accent_rgb,
            row_action_hover_rgba,
            row_action_pressed_rgba,
            menu_bg_rgba,
            menu_border_rgba,
            menu_divider_rgba,
            menu_text_rgb,
            menu_muted_text_rgb,
        ) = if dark_mode {
            (
                0xB5_BD_C5,    // AppTheme.qml:88
                0x49_56_61_E0, // AppTheme.qml:105 (#e0495661)
                0xFF_FF_FF_30, // AppTheme.qml:107 (#30ffffff)
                0x2D_37_40_F0, // AppTheme.qml:103 (#f02d3740)
                0xFF_FF_FF_56, // AppTheme.qml:108 (#56ffffff)
                0xFF_FF_FF_2E, // AppTheme.qml:109 (#2effffff)
                0xF3_F6_F8,    // AppTheme.qml:99
                0x89_95_9F,    // AppTheme.qml:101
            )
        } else {
            (
                0x58_63_6D,    // AppTheme.qml:88
                0xFF_FF_FF_EF, // AppTheme.qml:105 (#efffffff)
                0x00_00_00_22, // AppTheme.qml:107 (#22000000)
                0xFF_FF_FF_F2, // AppTheme.qml:103 (#f2ffffff)
                0xFF_FF_FF_8F, // AppTheme.qml:108 (#8fffffff)
                0x00_00_00_26, // AppTheme.qml:109 (#26000000)
                0x20_26_2B,    // AppTheme.qml:99
                0x85_8D_93,    // AppTheme.qml:101
            )
        };

        Self {
            wall_bg_rgb: 0x20_23_2B,                   // AlbumMosaicPage.qml:94
            tile_bg_rgb: 0x34_3A_43,                   // AlbumMosaicPage.qml:121
            placeholder_bg_rgb: 0x85_97_A5,            // CoverArt.qml:74
            placeholder_glyph_rgba: 0xFF_FF_FF_E0,     // CoverArt.qml:75 (#e0ffffff)
            tile_scrim_top_rgba: 0x13_1B_27_12,        // AlbumMosaicPage.qml:133 (#12131b27)
            tile_scrim_mid_rgba: 0x13_1B_27_27,        // AlbumMosaicPage.qml:134 (#27131b27)
            tile_scrim_bottom_rgba: 0x10_15_20_D5,     // AlbumMosaicPage.qml:135 (#d5101520)
            tile_title_rgb: 0xF6_F5_FA,                // AlbumMosaicPage.qml:142
            tile_artist_rgb: 0xC4_CA_D2,               // AlbumMosaicPage.qml:143
            tile_hover_bg_rgba: 0xFF_FF_FF_13,         // AlbumMosaicPage.qml:145 (#13ffffff)
            tile_hover_border_rgba: 0xFF_FF_FF_98,     // AlbumMosaicPage.qml:145 (#98ffffff)
            header_fade_top_rgba: 0x10_17_22_B8,       // AlbumMosaicPage.qml:153 (#b8101722)
            header_fade_mid_rgba: 0x10_17_22_82,       // AlbumMosaicPage.qml:154 (#82101722)
            header_fade_bottom_rgba: 0x10_17_22_00,    // AlbumMosaicPage.qml:155 (#00101722)
            detail_scrim_top_rgba: 0x11_17_21_9C,      // AlbumMosaicPage.qml:189 (#9c111721)
            detail_scrim_mid_rgba: 0x11_17_21_D9,      // AlbumMosaicPage.qml:190 (#d9111721)
            detail_scrim_bottom_rgba: 0x11_17_21_EE,   // AlbumMosaicPage.qml:191 (#ee111721)
            detail_border_rgba: 0xC2_CE_DC_AA,         // AlbumMosaicPage.qml:237 (#aac2cedc)
            detail_title_rgb: 0xF7_F8_FB,              // AlbumMosaicPage.qml:198
            detail_subtitle_rgb: 0xC7_CD_D6,           // AlbumMosaicPage.qml:199
            detail_button_glyph_rgb: 0xF4_F6_F9,       // AlbumMosaicPage.qml:202-203
            detail_button_hover_rgba: 0xFF_FF_FF_38,   // AppTheme.qml:90 (canvasDark: true)
            detail_button_pressed_rgba: 0xFF_FF_FF_50, // AppTheme.qml:91 (canvasDark: true)
            row_current_bg_rgba: 0x6B_74_7D_45,        // SongRow.qml:67 (#456b747d)
            row_hover_bg_rgba: 0xFF_FF_FF_16,          // SongRow.qml:68 (#16ffffff)
            row_primary_text_rgb: 0xF0_F4_F6,          // SongRow.qml:34
            row_secondary_text_rgb: 0xC2_CB_D1,        // SongRow.qml:35
            row_muted_text_rgb: 0xAA_B8_C4,            // SongRow.qml:36
            row_action_hover_rgba,
            row_action_pressed_rgba,
            accent_rgb,
            menu_bg_rgba,
            menu_border_rgba,
            menu_divider_rgba,
            menu_text_rgb,
            menu_muted_text_rgb,
            menu_destructive_text_rgb: 0xFF_5F_57, // ContextMenu.qml:130
            menu_hover_bg_rgba: 0x6B_74_7D_14,     // ContextMenu.qml:119 (#146b747d)
            menu_destructive_hover_bg_rgba: 0xD9_30_25_14, // ContextMenu.qml:119 (#14d93025)
            menu_shadow_rgba: 0x00_00_00_29,       // ContextMenu.qml:67 (.16 opacity)
            empty_title_rgb: 0xF1_F3_F7,           // AlbumMosaicPage.qml:248
            empty_body_rgb: 0xBD_C6_D2,            // AlbumMosaicPage.qml:249
        }
    }
}

// ---------------------------------------------------------------------------
// Locale strings (`translations/en_US.json` + exact QML source strings)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MosaicLocale {
    #[default]
    ZhCn,
    EnUs,
}

impl MosaicLocale {
    pub fn from_tag(tag: &str) -> Self {
        let lower = tag.trim().to_ascii_lowercase();
        if lower.starts_with("en") {
            Self::EnUs
        } else {
            Self::ZhCn
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MosaicStrings {
    pub unknown_album: &'static str,
    pub unknown_track: &'static str,
    pub unknown_artist: &'static str,
    pub tracks_suffix: &'static str,
    pub play_all: &'static str,
    pub play_now: &'static str,
    pub play_next: &'static str,
    pub favorite: &'static str,
    pub remove_favorite: &'static str,
    pub favorite_toggle: &'static str,
    pub download: &'static str,
    pub download_track: &'static str,
    pub local_no_download: &'static str,
    pub add_to_queue: &'static str,
    pub add_to_playlist: &'static str,
    pub edit_tags: &'static str,
    pub show_in_explorer: &'static str,
    pub remove_from_library: &'static str,
    pub remove_from_playlist: &'static str,
    pub remove_from_queue: &'static str,
    pub delete_from_disk: &'static str,
    pub empty_title: &'static str,
    pub empty_no_match: &'static str,
    pub empty_library: &'static str,
}

impl MosaicStrings {
    pub const fn for_locale(locale: MosaicLocale) -> Self {
        match locale {
            MosaicLocale::ZhCn => Self {
                unknown_album: "未知专辑",
                unknown_track: "未知歌曲",
                unknown_artist: "未知艺术家",
                tracks_suffix: " 首歌曲",
                play_all: "播放全部",
                play_now: "立即播放",
                play_next: "下一首播放",
                favorite: "收藏",
                remove_favorite: "取消收藏",
                favorite_toggle: "收藏 / 取消收藏",
                download: "下载",
                download_track: "下载歌曲",
                local_no_download: "本地歌曲无需下载",
                add_to_queue: "加入队尾",
                add_to_playlist: "添加到歌单",
                edit_tags: "编辑信息",
                show_in_explorer: "在资源管理器中显示",
                remove_from_library: "从资料库移除",
                remove_from_playlist: "从歌单移除",
                remove_from_queue: "从队列移除",
                delete_from_disk: "从磁盘删除",
                empty_title: "专辑",
                empty_no_match: "没有匹配的专辑",
                empty_library: "将音乐加入资料库后，专辑将在这里铺开",
            },
            MosaicLocale::EnUs => Self {
                // Exact keys from `music_player_desktop/translations/en_US.json`
                // except the two empty-state sentences noted in the PR as absent
                // from the pinned upstream translation table.
                unknown_album: "Unknown album",
                unknown_track: "Unknown track",
                unknown_artist: "Unknown artist",
                tracks_suffix: " tracks",
                play_all: "Play all",
                play_now: "Play now",
                play_next: "Play next",
                favorite: "Favorite",
                remove_favorite: "Remove favorite",
                favorite_toggle: "Add / Remove favorite",
                download: "Downloads",
                download_track: "Download track",
                local_no_download: "Local tracks are already on this device",
                add_to_queue: "Add to queue",
                add_to_playlist: "Add to playlist",
                edit_tags: "Edit information",
                show_in_explorer: "Show in Explorer",
                remove_from_library: "Remove from library",
                remove_from_playlist: "Remove from playlist",
                remove_from_queue: "Remove from queue",
                delete_from_disk: "Delete from disk",
                empty_title: "Albums",
                empty_no_match: "No matching albums",
                empty_library: "Add music to your library to fill the album mosaic",
            },
        }
    }
}

/// Formats `AlbumMosaicPage.qml:199` (`artist + " · " + count + qsTr(" 首歌曲")`).
pub fn format_detail_subtitle(artist: &str, track_count: usize, locale: MosaicLocale) -> String {
    let s = MosaicStrings::for_locale(locale);
    format!("{artist} · {track_count}{}", s.tracks_suffix)
}

/// Formats `SongRow.qml:135` (`Math.floor(s/60) + ":" + String(s%60).padStart(2, "0")`).
pub fn format_duration_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins}:{secs:02}")
}

// ---------------------------------------------------------------------------
// Rectangle & chunk math (`album_mosaic_model.h`, `AlbumMosaicPage.qml:44-60`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RectF64 {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl RectF64 {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
    }

    pub fn is_empty(self) -> bool {
        !self.is_finite() || self.width <= 0.0 || self.height <= 0.0
    }

    pub fn right(self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(self) -> f64 {
        self.y + self.height
    }

    /// Strict positive-area intersection matching `QRectF::intersects`.
    pub fn intersects(self, other: Self) -> bool {
        if self.is_empty() || other.is_empty() {
            return false;
        }
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RectF32 {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Guard-band cell coordinates (`album_mosaic_model.h:70-74`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CellRegion {
    pub left: i64,
    pub top: i64,
    pub right: i64,
    pub bottom: i64,
}

impl CellRegion {
    /// Computes the viewport guard region in 144px cell units using `i64` to avoid
    /// 32-bit overflow at very large negative or positive pan coordinates.
    pub fn from_viewport(viewport: RectF64) -> Option<Self> {
        if viewport.is_empty() {
            return None;
        }
        let l = (viewport.x / UNIT_F64).floor();
        let t = (viewport.y / UNIT_F64).floor();
        let r = (viewport.right() / UNIT_F64).ceil();
        let b = (viewport.bottom() / UNIT_F64).ceil();
        if !l.is_finite() || !t.is_finite() || !r.is_finite() || !b.is_finite() {
            return None;
        }
        if l.abs() > MAX_SAFE_CELL
            || t.abs() > MAX_SAFE_CELL
            || r.abs() > MAX_SAFE_CELL
            || b.abs() > MAX_SAFE_CELL
        {
            return None;
        }
        let left = (l as i64).saturating_sub(1);
        let top = (t as i64).saturating_sub(1);
        let right = (r as i64).saturating_add(1);
        let bottom = (b as i64).saturating_add(1);
        if right <= left || bottom <= top {
            return None;
        }
        Some(Self {
            left,
            top,
            right,
            bottom,
        })
    }

    pub fn guard_rect(self) -> RectF64 {
        RectF64::new(
            (self.left as f64) * UNIT_F64,
            (self.top as f64) * UNIT_F64,
            ((self.right - self.left) as f64) * UNIT_F64,
            ((self.bottom - self.top) as f64) * UNIT_F64,
        )
    }

    pub fn chunk_bounds(self) -> (i64, i64, i64, i64) {
        (
            self.left.div_euclid(CHUNK_CELLS),
            self.top.div_euclid(CHUNK_CELLS),
            self.right.div_euclid(CHUNK_CELLS),
            self.bottom.div_euclid(CHUNK_CELLS),
        )
    }
}

/// Computes the chunk coordinate `(cx, cy)` containing world point `(x, y)`.
pub fn chunk_coords_for_point(x: f64, y: f64) -> Option<(i64, i64)> {
    let cx = (x / CHUNK_PX).floor();
    let cy = (y / CHUNK_PX).floor();
    if !cx.is_finite() || !cy.is_finite() {
        return None;
    }
    let max_chunk = (i64::MAX / (UNIT * CHUNK_CELLS)) as f64;
    if cx.abs() > max_chunk || cy.abs() > max_chunk {
        return None;
    }
    Some((cx as i64, cy as i64))
}

/// Exact row stride from `album_mosaic_model.h:81`:
/// `max(1, ceil(sqrt(albums / 8.0)))`.
pub fn mosaic_stride(album_count: usize) -> i128 {
    if album_count == 0 {
        return 1;
    }
    ((album_count as f64 / TILES_PER_CHUNK as f64).sqrt().ceil() as i128).max(1)
}

/// Exact wrapped album index from `album_mosaic_model.h:101-102` using `i128`
/// and Euclidean remainder so negative and huge chunk coordinates never overflow.
pub fn mosaic_album_index(cx: i64, cy: i64, slot: usize, album_count: usize) -> usize {
    debug_assert!(album_count > 0);
    let stride = mosaic_stride(album_count);
    let ordinal = (cx as i128 + cy as i128 * stride) * (TILES_PER_CHUNK as i128) + (slot as i128);
    ordinal.rem_euclid(album_count as i128) as usize
}

/// Exact tile orientation parity from `album_mosaic_model.h:96`.
pub fn chunk_is_mirrored(cx: i64, cy: i64) -> bool {
    cx.wrapping_add(cy).rem_euclid(2) != 0
}

/// Computes the base world-space rectangle for tile `slot` (`0..8`) in chunk `(cx, cy)`
/// matching `album_mosaic_model.h:94-98` (exact 3px seam subtracted from width & height).
pub fn tile_world_rect(cx: i64, cy: i64, slot: usize) -> RectF64 {
    let [px, py, pw, ph] = CHUNK_PATTERN[slot];
    let mirror = chunk_is_mirrored(cx, cy);
    let x_cell =
        cx.wrapping_mul(CHUNK_CELLS)
            .wrapping_add(if mirror { CHUNK_CELLS - px - pw } else { px });
    let y_cell = cy.wrapping_mul(CHUNK_CELLS).wrapping_add(py);
    RectF64::new(
        (x_cell as f64) * UNIT_F64,
        (y_cell as f64) * UNIT_F64,
        (pw as f64) * UNIT_F64 - TILE_GAP,
        (ph as f64) * UNIT_F64 - TILE_GAP,
    )
}

/// Stable string key matching `album_mosaic_model.h:100` (`"cx:cy:i"`).
pub fn tile_key(cx: i64, cy: i64, slot: usize) -> String {
    format!("{cx}:{cy}:{slot}")
}

/// Separable monotone stretch mapping a chunk boundary in `[0, 4]` so the selected
/// interval `[start, end]` expands to span `3.0` cells (`AlbumMosaicPage.qml:44-49`).
/// Shared split lines move identically for all eight tiles, guaranteeing zero overlap.
pub fn stretch(value: f64, start: f64, end: f64) -> f64 {
    let span = end - start;
    let denom = 4.0 - span;
    if !value.is_finite() || !span.is_finite() || span <= 0.0 || denom <= 0.0 {
        return value;
    }
    let target_start = start / denom;
    if value <= start {
        if start > 0.0 {
            value * target_start / start
        } else {
            0.0
        }
    } else if value >= end {
        if end < 4.0 {
            target_start + 3.0 + (value - end) * (1.0 - target_start) / (4.0 - end)
        } else {
            4.0
        }
    } else {
        target_start + (value - start) * 3.0 / span
    }
}

/// Computes the target world-space rectangle for `rect` given an optional
/// `selected_rect` (`AlbumMosaicPage.qml:50-60`). Tiles in other chunks remain unchanged.
pub fn layout_rect(rect: RectF64, selected_rect: Option<RectF64>) -> RectF64 {
    let Some(sel) = selected_rect else {
        return rect;
    };
    if sel.is_empty() || rect.is_empty() {
        return rect;
    }
    let sel_cx = (sel.x / CHUNK_PX).floor() * CHUNK_PX;
    let sel_cy = (sel.y / CHUNK_PX).floor() * CHUNK_PX;
    let rect_cx = (rect.x / CHUNK_PX).floor() * CHUNK_PX;
    let rect_cy = (rect.y / CHUNK_PX).floor() * CHUNK_PX;
    if rect_cx != sel_cx || rect_cy != sel_cy {
        return rect;
    }
    let sx = (sel.x - sel_cx) / UNIT_F64;
    let ex = (sel.x + sel.width + TILE_GAP - sel_cx) / UNIT_F64;
    let sy = (sel.y - sel_cy) / UNIT_F64;
    let ey = (sel.y + sel.height + TILE_GAP - sel_cy) / UNIT_F64;

    let x = sel_cx + stretch((rect.x - sel_cx) / UNIT_F64, sx, ex) * UNIT_F64;
    let y = sel_cy + stretch((rect.y - sel_cy) / UNIT_F64, sy, ey) * UNIT_F64;
    let right =
        sel_cx + stretch((rect.x + rect.width + TILE_GAP - sel_cx) / UNIT_F64, sx, ex) * UNIT_F64;
    let bottom = sel_cy
        + stretch(
            (rect.y + rect.height + TILE_GAP - sel_cy) / UNIT_F64,
            sy,
            ey,
        ) * UNIT_F64;
    RectF64::new(x, y, right - x - TILE_GAP, bottom - y - TILE_GAP)
}

/// Interpolates between base and stretched world rects in `f64`, then subtracts
/// camera pan in `f64` before narrowing to `f32` so very large pan coordinates
/// never suffer `f32` cancellation jitter (`AlbumMosaicPage.qml:116-119`).
pub fn interpolate_tile_screen_rect(
    base: RectF64,
    target: RectF64,
    expansion: f64,
    pan_x: f64,
    pan_y: f64,
) -> RectF32 {
    let e = expansion.clamp(0.0, 1.0);
    let world_x = base.x + (target.x - base.x) * e;
    let world_y = base.y + (target.y - base.y) * e;
    let width = base.width + (target.width - base.width) * e;
    let height = base.height + (target.height - base.height) * e;
    RectF32 {
        x: (world_x - pan_x) as f32,
        y: (world_y - pan_y) as f32,
        width: width as f32,
        height: height as f32,
    }
}

/// Exact camera centering target from `AlbumMosaicPage.qml:72-74`.
pub fn compute_camera_target(
    selected_rect: RectF64,
    viewport_width: f64,
    viewport_height: f64,
    sidebar_width: f64,
) -> (f64, f64) {
    let target = layout_rect(selected_rect, Some(selected_rect));
    let safe_vw = if viewport_width.is_finite() {
        viewport_width
    } else {
        0.0
    };
    let safe_vh = if viewport_height.is_finite() {
        viewport_height
    } else {
        0.0
    };
    let safe_sw = if sidebar_width.is_finite() {
        sidebar_width
    } else {
        0.0
    };
    let pan_x = target.x + target.width / 2.0 - (safe_sw + (safe_vw - safe_sw) / 2.0);
    let pan_y = target.y + target.height / 2.0
        - (TOP_TOOLBAR_INSET + (safe_vh - TOP_TOOLBAR_INSET - BOTTOM_PLAYER_INSET) / 2.0);
    (pan_x, pan_y)
}

/// `AlbumMosaicPage.qml:141`: labels appear only while the tile exceeds `78 × 70`.
pub fn tile_text_visible(width: f32, height: f32) -> bool {
    width > TILE_TEXT_MIN_WIDTH && height > TILE_TEXT_MIN_HEIGHT
}

/// `AlbumMosaicPage.qml:197`: `Math.max(0, (expansion - 0.35) / 0.65)`.
pub fn detail_content_opacity(expansion: f64) -> f32 {
    if !expansion.is_finite() {
        return 0.0;
    }
    (((expansion - DETAIL_CONTENT_REVEAL_START) / (1.0 - DETAIL_CONTENT_REVEAL_START))
        .clamp(0.0, 1.0)) as f32
}

/// `AlbumMosaicPage.qml:140`: selected tile title/artist fade out with `1 - expansion`.
pub fn tile_label_opacity(is_selected: bool, expansion: f64) -> f32 {
    if is_selected {
        (1.0 - expansion.clamp(0.0, 1.0)) as f32
    } else {
        1.0
    }
}

// ---------------------------------------------------------------------------
// Easing, motion, drag & wheel math
// ---------------------------------------------------------------------------

/// `AppTheme.qml:84-86`, honoring `reduced_motion`.
pub fn effective_duration_ms(
    base_ms: f32,
    motion_enabled: bool,
    bright_motion_style: bool,
    reduced_motion: bool,
) -> f32 {
    if !motion_enabled || reduced_motion || !base_ms.is_finite() || base_ms <= 0.0 {
        return 0.0;
    }
    let scale = if bright_motion_style {
        BRIGHT_MOTION_SCALE
    } else {
        1.0
    };
    (base_ms * scale).round().max(0.0)
}

/// `Easing.OutCubic`: `1 - (1 - t)^3`.
pub fn ease_out_cubic(t: f64) -> f64 {
    let clamped = t.clamp(0.0, 1.0);
    let inv = 1.0 - clamped;
    1.0 - inv * inv * inv
}

/// Evaluates a 1D CSS/Qt cubic-bezier easing curve via bounded Newton/bisection.
pub fn cubic_bezier_ease(x: f64, p1x: f64, p1y: f64, p2x: f64, p2y: f64) -> f64 {
    let target_x = x.clamp(0.0, 1.0);
    if target_x <= 0.0 || target_x >= 1.0 {
        return target_x;
    }
    let sample_x = |u: f64| {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * p1x + 3.0 * inv * u * u * p2x + u * u * u
    };
    let sample_y = |u: f64| {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * p1y + 3.0 * inv * u * u * p2y + u * u * u
    };
    let mut lo = 0.0;
    let mut hi = 1.0;
    let mut mid = target_x;
    for _ in 0..24 {
        mid = 0.5 * (lo + hi);
        if sample_x(mid) < target_x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    sample_y(mid).clamp(0.0, 1.0)
}

/// `RoundIconButton.qml:51` Bezier curve `[0.23, 1, 0.32, 1]`.
pub fn ease_round_button_scale(t: f64) -> f64 {
    cubic_bezier_ease(
        t,
        ROUND_BUTTON_BEZIER[0],
        ROUND_BUTTON_BEZIER[1],
        ROUND_BUTTON_BEZIER[2],
        ROUND_BUTTON_BEZIER[3],
    )
}

/// Drag threshold check (`dx^2 + dy^2 >= 10^2`).
pub fn exceeds_drag_threshold(dx: f64, dy: f64) -> bool {
    if !dx.is_finite() || !dy.is_finite() {
        return false;
    }
    dx * dx + dy * dy >= DRAG_THRESHOLD_PX * DRAG_THRESHOLD_PX
}

/// Exact Qt `WheelHandler` pan delta conversion (`AlbumMosaicPage.qml:173-174`).
/// Returns `(pan_x_delta, pan_y_delta)` to *add* to `(pan_x, pan_y)`.
pub fn convert_wall_wheel_qt(
    pixel_dx: f64,
    pixel_dy: f64,
    angle_dx: f64,
    angle_dy: f64,
) -> (f64, f64) {
    let px_x = if pixel_dx.is_finite() { pixel_dx } else { 0.0 };
    let px_y = if pixel_dy.is_finite() { pixel_dy } else { 0.0 };
    if px_x != 0.0 || px_y != 0.0 {
        (-px_x, -px_y)
    } else {
        let ax = if angle_dx.is_finite() { angle_dx } else { 0.0 };
        let ay = if angle_dy.is_finite() { angle_dy } else { 0.0 };
        (-ax * WALL_WHEEL_ANGLE_SCALE, -ay * WALL_WHEEL_ANGLE_SCALE)
    }
}

/// Converts a GPUI `ScrollWheelEvent` delta into `(pan_x_delta, pan_y_delta)`.
/// For `precise == true`, `(dx, dy)` are pixel deltas directly; otherwise they
/// are line deltas scaled so a typical 3-line notch equals Qt's `120 * 0.6 = 72px`.
pub fn convert_wall_wheel_gpui(precise: bool, dx: f64, dy: f64) -> (f64, f64) {
    let sx = if dx.is_finite() { dx } else { 0.0 };
    let sy = if dy.is_finite() { dy } else { 0.0 };
    if precise {
        (-sx, -sy)
    } else {
        (
            -sx * WALL_WHEEL_PIXELS_PER_LINE,
            -sy * WALL_WHEEL_PIXELS_PER_LINE,
        )
    }
}

/// Exact Qt `ListView` wheel delta (`AlbumMosaicPage.qml:230`: `pixelDelta.y || angleDelta.y * 0.5`).
/// Returns the delta added to GPUI's negative scroll offset `offset.y` (positive = scroll up).
pub fn convert_tracks_wheel_qt(pixel_dy: f64, angle_dy: f64) -> f64 {
    let py = if pixel_dy.is_finite() { pixel_dy } else { 0.0 };
    if py != 0.0 {
        py
    } else {
        let ay = if angle_dy.is_finite() { angle_dy } else { 0.0 };
        ay * TRACKS_WHEEL_ANGLE_SCALE
    }
}

/// Converts a GPUI `ScrollWheelEvent` vertical delta for the expanded album tracks list.
pub fn convert_tracks_wheel_gpui(precise: bool, dy: f64) -> f64 {
    let sy = if dy.is_finite() { dy } else { 0.0 };
    if precise {
        sy
    } else {
        sy * TRACKS_WHEEL_PIXELS_PER_LINE
    }
}

/// Computes maximum scroll distance `max(0, content_height - viewport_height)`.
pub fn compute_tracks_max_scroll(track_count: usize, row_height: f32, list_height: f32) -> f32 {
    if track_count == 0 || !row_height.is_finite() || row_height <= 0.0 {
        return 0.0;
    }
    let vh = if list_height.is_finite() && list_height > 0.0 {
        list_height
    } else {
        0.0
    };
    ((track_count as f32) * row_height - vh).max(0.0)
}

/// Clamps GPUI's negative vertical scroll offset `y` inside `[-max_scroll, 0.0]`.
pub fn clamp_tracks_scroll_offset(current_y: f32, delta_y: f32, max_scroll: f32) -> f32 {
    let max_s = if max_scroll.is_finite() && max_scroll > 0.0 {
        max_scroll
    } else {
        0.0
    };
    let cur = if current_y.is_finite() {
        current_y
    } else {
        0.0
    };
    let d = if delta_y.is_finite() { delta_y } else { 0.0 };
    (cur + d).clamp(-max_s, 0.0)
}

// ---------------------------------------------------------------------------
// SongRow geometry (`SongRow.qml:31, 52-59, 65-66, 97-149`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MosaicTrackRowLayout {
    pub compact: bool,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub number_width: f32,
    pub cover_x: f32,
    pub cover_size: f32,
    pub title_x: f32,
    pub title_width: f32,
    pub title_font_size: f32,
    pub subtitle_font_size: f32,
    pub actions_x: f32,
    pub actions_width: f32,
    pub action_slot_width: f32,
    pub album_x: f32,
    pub album_width: f32,
    pub album_font_size: f32,
    pub time_x: f32,
    pub time_width: f32,
    pub remove_x: f32,
    pub remove_width: f32,
}

/// Computes exact horizontal & vertical geometry matching `SongRow.qml:31-134`.
pub fn compute_song_row_layout(width: f32, show_remove: bool) -> MosaicTrackRowLayout {
    let w = if width.is_finite() && width > 0.0 {
        width
    } else {
        0.0
    };
    let compact = w < SONG_ROW_COMPACT_BREAKPOINT;
    let number_width = if compact { 28.0 } else { 38.0 };
    let cover_size = if compact { 34.0 } else { 40.0 };
    let cover_x = number_width + 6.0;
    let title_x = number_width + cover_size + 16.0;
    let time_width = if compact { 38.0 } else { 58.0 };
    let remove_width = if show_remove { 30.0 } else { 0.0 };
    let album_width = if compact {
        0.0
    } else {
        115.0_f32.max(w * 0.23)
    };
    let actions_width = if compact { 84.0 } else { 102.0 };
    let title_width =
        (w - title_x - actions_width - album_width - time_width - remove_width - 16.0).max(36.0);
    let actions_x = title_x + title_width;
    let album_x = actions_x + actions_width + 8.0;
    let time_x = w - time_width - remove_width - 8.0;
    let remove_x = w - 30.0;

    MosaicTrackRowLayout {
        compact,
        width: w,
        height: if compact {
            SONG_ROW_HEIGHT_COMPACT
        } else {
            SONG_ROW_HEIGHT_NORMAL
        },
        radius: SONG_ROW_RADIUS,
        number_width,
        cover_x,
        cover_size,
        title_x,
        title_width,
        title_font_size: if compact { 12.0 } else { 14.0 },
        subtitle_font_size: 11.0,
        actions_x,
        actions_width,
        action_slot_width: actions_width / 3.0,
        album_x,
        album_width: (album_width - if compact { 0.0 } else { 16.0 }).max(0.0),
        album_font_size: 12.0,
        time_x,
        time_width,
        remove_x,
        remove_width,
    }
}

/// Formats `SongRow.qml:108` subtitle (`artist`, or `artist · album` in compact mode).
pub fn format_song_subtitle(artist: &str, album: &str, compact: bool) -> String {
    if compact && !album.is_empty() {
        format!("{artist} · {album}")
    } else {
        artist.to_owned()
    }
}

/// Mirrors `SongRow.qml:50` and `SongContextMenu.qml:11-16`.
pub fn is_local_track(local_path: Option<&str>, source: &str) -> bool {
    local_path.is_some_and(|p| !p.is_empty()) || source.eq_ignore_ascii_case("local")
}

// ---------------------------------------------------------------------------
// Cover target resolution (strictly local / non-networking)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CoverTarget {
    /// Render backing + music glyph placeholder only (no network/DB request).
    None,
    /// Use `ManagedImageKey::Album(album_id)` from the local library database.
    LibraryAlbum(i64),
    /// Use `ManagedImageKey::track_file(path)` for a `file://` URI or local path.
    LocalFile(String),
    /// Use GPUI `img(uri)` for strictly internal non-network URIs (`!db://`, `!bundled:`).
    AssetUri(String),
}

/// Resolves cover URI without ever issuing network requests from this widget.
/// `http://` and `https://` URIs intentionally yield [`CoverTarget::None`] because
/// this local mosaic module does not touch the network.
pub fn resolve_cover_target(
    album_id: i64,
    cover_uri: Option<&str>,
    request_artwork: bool,
) -> CoverTarget {
    if !request_artwork {
        return CoverTarget::None;
    }
    let Some(raw) = cover_uri.map(str::trim).filter(|s| !s.is_empty()) else {
        return CoverTarget::LibraryAlbum(album_id);
    };
    if raw.starts_with("!db://") || raw.starts_with("!bundled:") {
        return CoverTarget::AssetUri(raw.to_owned());
    }
    if let Some(rest) = raw
        .strip_prefix("file:///")
        .or_else(|| raw.strip_prefix("FILE:///"))
    {
        // On Windows `file:///C:/...` carries the drive letter after the third slash;
        // on Unix preserve the leading `/`.
        let bytes = rest.as_bytes();
        let path = if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            rest.to_owned()
        } else {
            format!("/{rest}")
        };
        return CoverTarget::LocalFile(path);
    }
    if raw.starts_with("http://")
        || raw.starts_with("https://")
        || raw.starts_with("HTTP://")
        || raw.starts_with("HTTPS://")
        || raw.starts_with("image://")
    {
        return CoverTarget::None;
    }
    CoverTarget::LocalFile(raw.to_owned())
}

/// `AppTheme.qml:31-34` Thumbnail tier (`64 * max(1, dpr)`, capped at 2400).
pub fn artwork_pixels_for_thumbnail(dpr: f32) -> u32 {
    let scale = if dpr.is_finite() { dpr.max(1.0) } else { 1.0 };
    (ARTWORK_THUMBNAIL_BASE_PX * scale)
        .ceil()
        .min(ARTWORK_MAX_DECODE_PX) as u32
}

// ---------------------------------------------------------------------------
// SongContextMenu layout (`SongContextMenu.qml:18-32`, `ContextMenu.qml:13-134`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MosaicTrackCommand {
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
    RemoveQueue,
    DeleteFromDisk,
}

impl MosaicTrackCommand {
    pub const fn as_qml_command(self) -> &'static str {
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
            Self::RemoveQueue => "remove_queue",
            Self::DeleteFromDisk => "delete_from_disk",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MosaicMenuItemLayout {
    pub command: MosaicTrackCommand,
    pub label: &'static str,
    pub enabled: bool,
    pub destructive: bool,
    pub separator_before: bool,
    pub item_y: f32,
    pub row_height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MosaicMenuLayout {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub content_height: f32,
    pub items: Vec<MosaicMenuItemLayout>,
}

/// Single source of truth for `SongContextMenu.qml:18-32` command enabling rules.
pub fn is_track_command_enabled(
    command: MosaicTrackCommand,
    is_local: bool,
    is_radio: bool,
    playlist_mode: bool,
) -> bool {
    match command {
        MosaicTrackCommand::PlayNow
        | MosaicTrackCommand::PlayNext
        | MosaicTrackCommand::Favorite
        | MosaicTrackCommand::AddToQueue => true,
        MosaicTrackCommand::AddToPlaylist => !is_radio,
        MosaicTrackCommand::Download => !is_local && !is_radio,
        MosaicTrackCommand::EditTags
        | MosaicTrackCommand::ShowInExplorer
        | MosaicTrackCommand::DeleteFromDisk => is_local,
        MosaicTrackCommand::RemoveFromPlaylist => playlist_mode,
        MosaicTrackCommand::RemoveFromLibrary => !playlist_mode,
        MosaicTrackCommand::RemoveQueue => false,
    }
}

/// Computes the exact 10-item `SongContextMenu.qml` specification and clamps its
/// popup bounds inside `[8, viewport - size - 8]` (`ContextMenu.qml:59-62`).
pub fn compute_menu_layout(
    cursor_x: f32,
    cursor_y: f32,
    viewport_width: f32,
    viewport_height: f32,
    is_local: bool,
    is_radio: bool,
    playlist_mode: bool,
    locale: MosaicLocale,
) -> MosaicMenuLayout {
    let s = MosaicStrings::for_locale(locale);
    let specs: [(MosaicTrackCommand, &'static str, bool, bool); 10] = [
        (MosaicTrackCommand::PlayNow, s.play_now, false, false),
        (MosaicTrackCommand::PlayNext, s.play_next, false, false),
        (
            MosaicTrackCommand::Favorite,
            s.favorite_toggle,
            false,
            false,
        ),
        (MosaicTrackCommand::AddToQueue, s.add_to_queue, false, false),
        (
            MosaicTrackCommand::AddToPlaylist,
            s.add_to_playlist,
            false,
            false,
        ),
        (MosaicTrackCommand::Download, s.download_track, false, false),
        (MosaicTrackCommand::EditTags, s.edit_tags, false, true),
        (
            MosaicTrackCommand::ShowInExplorer,
            s.show_in_explorer,
            false,
            false,
        ),
        if playlist_mode {
            (
                MosaicTrackCommand::RemoveFromPlaylist,
                s.remove_from_playlist,
                false,
                true,
            )
        } else {
            (
                MosaicTrackCommand::RemoveFromLibrary,
                s.remove_from_library,
                false,
                true,
            )
        },
        (
            MosaicTrackCommand::DeleteFromDisk,
            s.delete_from_disk,
            true,
            false,
        ),
    ];

    let mut items = Vec::with_capacity(specs.len());
    let mut y = 0.0_f32;
    for (command, label, destructive, separator_before) in specs {
        let enabled = is_track_command_enabled(command, is_local, is_radio, playlist_mode);
        let row_height = if separator_before {
            MENU_SEPARATOR_SPACE + MENU_ITEM_HEIGHT
        } else {
            MENU_ITEM_HEIGHT
        };
        items.push(MosaicMenuItemLayout {
            command,
            label,
            enabled,
            destructive,
            separator_before,
            item_y: y,
            row_height,
        });
        y += row_height;
    }

    let content_height = y;
    let vw = if viewport_width.is_finite() && viewport_width > 0.0 {
        viewport_width
    } else {
        MENU_WIDTH + MENU_VIEWPORT_MARGIN * 2.0
    };
    let vh = if viewport_height.is_finite() && viewport_height > 0.0 {
        viewport_height
    } else {
        content_height + MENU_PADDING * 2.0 + MENU_VIEWPORT_MARGIN * 2.0
    };
    let height =
        (content_height + MENU_PADDING * 2.0).min((vh - MENU_VIEWPORT_MARGIN * 2.0).max(0.0));
    let cx = if cursor_x.is_finite() { cursor_x } else { 0.0 };
    let cy = if cursor_y.is_finite() { cursor_y } else { 0.0 };
    let max_x = (vw - MENU_WIDTH - MENU_VIEWPORT_MARGIN).max(MENU_VIEWPORT_MARGIN);
    let max_y = (vh - height - MENU_VIEWPORT_MARGIN).max(MENU_VIEWPORT_MARGIN);

    MosaicMenuLayout {
        x: cx.clamp(MENU_VIEWPORT_MARGIN, max_x),
        y: cy.clamp(MENU_VIEWPORT_MARGIN, max_y),
        width: MENU_WIDTH,
        height,
        content_height,
        items,
    }
}
