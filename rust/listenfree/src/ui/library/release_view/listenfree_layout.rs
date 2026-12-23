//! Pure layout, responsive boundary protection, color-role, artwork-tier,
//! action-state, metadata formatting, and interaction-motion helpers for the
//! ListenFree-style `ReleaseView` album detail window.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/CollectionPage.qml` (lines 41-54, 129-173)
//! - `music_player_desktop/AppShell.qml` (lines 130-159, 1420-1436, 1960-2003)
//! - `music_player_desktop/components/CoverArt.qml`
//! - `music_player_desktop/components/GlassSurface.qml`
//! - `music_player_desktop/components/UiButton.qml`
//! - `music_player_desktop/components/RoundIconButton.qml`
//! - `music_player_desktop/components/SongTable.qml`
//! - `music_player_desktop/components/SongRow.qml`
//! - `music_player_desktop/components/AppTheme.qml`
//!
//! Reuses shared constants and pure helpers directly from:
//! - [`crate::ui::library::artist_view::listenfree_grid_geometry`]
//! - [`crate::ui::library::playlist_view::layout`]
//! - [`crate::ui::library_table::listenfree_song_layout`]
//!
//! Kept free of `gpui`, `meliora_*`, and `cntp_i18n` imports so it can be
//! compiled and tested standalone via `rustc --edition=2024 --test -D warnings`.

use crate::ui::library::artist_view::listenfree_grid_geometry as grid_geo;
use crate::ui::library::playlist_view::layout as header_layout;
use crate::ui::library_table::listenfree_song_layout as song_geo;

// ---------------------------------------------------------------------------
// QML layout constants (CollectionPage.qml:50-53, 129-173)
// ---------------------------------------------------------------------------

/// `albumWindowWidth = Math.min(1080, width - 160)` (`CollectionPage.qml:50`).
pub(crate) const WINDOW_MAX_WIDTH: f32 = 1080.0;
pub(crate) const WINDOW_HORIZONTAL_MARGIN_TOTAL: f32 = 160.0;

/// `albumWindowHeight = Math.min(600, height - 176)` (`CollectionPage.qml:52`).
pub(crate) const WINDOW_MAX_HEIGHT: f32 = 600.0;
pub(crate) const WINDOW_VERTICAL_MARGIN_TOTAL: f32 = 176.0;

/// `transitionTargetFrame.y = 48` (`CollectionPage.qml:53`).
pub(crate) const WINDOW_TOP_Y: f32 = 48.0;

/// `GlassSurface.cornerRadius = 24` (`CollectionPage.qml:136`).
pub(crate) const WINDOW_CORNER_RADIUS: f32 = 24.0;

/// `albumArtworkSize = Math.min(224, albumWindowHeight * 0.42)` (`CollectionPage.qml:51`).
pub(crate) const COVER_MAX_SIZE: f32 = 224.0;
pub(crate) const COVER_HEIGHT_RATIO: f32 = 0.42;

/// `CoverArt.cornerRadius = 18` (`CollectionPage.qml:142`).
pub(crate) const COVER_CORNER_RADIUS: f32 = 18.0;

/// Left metadata column placement & spacing (`CollectionPage.qml:141`).
pub(crate) const LEFT_COLUMN_X: f32 = 24.0;
pub(crate) const LEFT_COLUMN_Y: f32 = 24.0;
pub(crate) const LEFT_COLUMN_SPACING: f32 = 10.0;
pub(crate) const LEFT_COLUMN_BOTTOM_PADDING: f32 = 24.0;

/// Typography inside the left metadata column (`CollectionPage.qml:143-145`).
pub(crate) const TITLE_FONT_SIZE: f32 = 24.0;
pub(crate) const TITLE_LINE_HEIGHT: f32 = 30.0;
pub(crate) const TITLE_MAX_LINES: usize = 2;
pub(crate) const TITLE_MAX_HEIGHT: f32 = TITLE_LINE_HEIGHT * TITLE_MAX_LINES as f32;
pub(crate) const ARTIST_FONT_SIZE: f32 = 13.0;
pub(crate) const ARTIST_LINE_HEIGHT: f32 = 18.0;
pub(crate) const META_FONT_SIZE: f32 = 12.0;
pub(crate) const META_LINE_HEIGHT: f32 = 16.0;

/// Action row spacing (`CollectionPage.qml:146`: `Row { spacing: 10 }`).
pub(crate) const ACTION_ROW_GAP: f32 = 10.0;

/// Right `SongTable` placement (`CollectionPage.qml:161`).
pub(crate) const LIST_OFFSET_AFTER_COVER: f32 = 48.0;
pub(crate) const LIST_Y: f32 = 54.0;
pub(crate) const LIST_WIDTH_DEDUCTION: f32 = 72.0;
pub(crate) const LIST_HEIGHT_DEDUCTION: f32 = 74.0;

/// Top-right close `RoundIconButton` (`CollectionPage.qml:168`).
pub(crate) const CLOSE_BUTTON_DIAMETER: f32 = 32.0;
pub(crate) const CLOSE_BUTTON_RIGHT_MARGIN: f32 = 14.0;
pub(crate) const CLOSE_BUTTON_Y: f32 = 12.0;
/// `close.x = width - 46` (`14 + 32 = 46`).
pub(crate) const CLOSE_BUTTON_RIGHT_OFFSET: f32 = CLOSE_BUTTON_RIGHT_MARGIN + CLOSE_BUTTON_DIAMETER;

/// Preserved Meliora `AlbumContextMenu` trigger (`...`) placed next to `close`
/// inside the reserved `y: 0..54` top strip so the left `[Play] [Heart]` row
/// keeps exact QML structure at every viewport size (including `800×600`).
pub(crate) const MENU_BUTTON_GAP_FROM_CLOSE: f32 = 6.0;

/// Safe protection thresholds before transitioning off literal QML margins.
pub(crate) const MIN_STANDARD_WINDOW_WIDTH: f32 = 560.0;
pub(crate) const MIN_STANDARD_WINDOW_HEIGHT: f32 = 280.0;
pub(crate) const MIN_SPLIT_LIST_WIDTH: f32 = 260.0;
pub(crate) const MIN_COMPACT_SPLIT_PAGE_WIDTH: f32 = 540.0;
pub(crate) const MIN_COMPACT_SPLIT_PAGE_HEIGHT: f32 = 300.0;
pub(crate) const COMPACT_SPLIT_MARGIN_X: f32 = 16.0;
pub(crate) const COMPACT_SPLIT_MARGIN_Y: f32 = 16.0;
pub(crate) const COMPACT_SPLIT_MIN_COVER: f32 = 96.0;

/// Narrow stacked fallback constants (`StackedNarrow` mode).
pub(crate) const NARROW_MAX_MARGIN_X: f32 = 12.0;
pub(crate) const NARROW_MAX_MARGIN_Y: f32 = 12.0;
pub(crate) const NARROW_MARGIN_RATIO: f32 = 0.04;
pub(crate) const NARROW_TOP_BAR_HEIGHT: f32 = 50.0;
pub(crate) const NARROW_MAX_PADDING: f32 = 16.0;
pub(crate) const NARROW_SIDE_BY_SIDE_HEADER_MIN_WIDTH: f32 = 340.0;
pub(crate) const NARROW_COVER_MAX_SIDE: f32 = 140.0;
pub(crate) const NARROW_COVER_MIN_SIDE: f32 = 96.0;
pub(crate) const NARROW_COVER_WIDTH_RATIO: f32 = 0.32;

/// SongTable / SongRow literal constants not already exposed by `song_geo`.
pub(crate) const HEADER_NUM_X: f32 = 10.0;
pub(crate) const HEADER_NUM_WIDTH_NORMAL: f32 = 26.0;
pub(crate) const HEADER_NUM_WIDTH_TIGHT: f32 = 18.0;
pub(crate) const HEADER_NUM_FONT_SIZE: f32 = 12.0;
pub(crate) const HEADER_LABEL_FONT_SIZE: f32 = 11.0;
pub(crate) const ROW_NUM_X: f32 = 2.0;
pub(crate) const PLAY_ICON_SIZE: f32 = 16.0;
pub(crate) const TITLE_SUBTITLE_GAP: f32 = 4.0;
pub(crate) const TITLE_MIN_WIDTH: f32 = 36.0;
pub(crate) const ALBUM_WIDTH_RATIO: f32 = 0.23;
pub(crate) const ALBUM_ROW_INSET_X: f32 = 8.0;
pub(crate) const ACTIONS_HEIGHT: f32 = 34.0;
pub(crate) const ACTION_BUTTON_SIZE: f32 = 28.0;
pub(crate) const ACTION_BUTTON_RADIUS: f32 = 8.0;
pub(crate) const ACTION_ICON_SIZE: f32 = 18.0;
pub(crate) const ACTION_DISABLED_OPACITY: f32 = 0.3;
pub(crate) const ROW_UNAVAILABLE_OPACITY: f32 = 0.5;
pub(crate) const PLAY_DISABLED_OPACITY: f32 = 0.35;
/// `GlassSurface.qml:331`: `shadowOffset: frosted ? 5 : 7`.
pub(crate) const GLASS_SHADOW_OFFSET_Y: f32 = 7.0;
/// `CollectionPage.qml:136`: `shadowOpacity: .55`.
pub(crate) const GLASS_SHADOW_OPACITY: f32 = 0.55;
/// `CollectionPage.qml:136`: `edgeColor: "#cfffffff"` at `a * .55` (`GlassSurface.qml:411`).
pub(crate) const WINDOW_EDGE_BORDER_RGBA: u32 = 0xFF_FF_FF_72;

/// Initial frame-0 fallback before `canvas` measures the real container
/// (matching `artist_detail_view/hero_layout.rs` and `playlist_view/layout.rs`).
pub(crate) const FALLBACK_PAGE_WIDTH: f32 = 984.0;
pub(crate) const FALLBACK_PAGE_HEIGHT: f32 = 602.0;

// ---------------------------------------------------------------------------
// Literal QML color roles (AppTheme.qml, CollectionPage.qml, SongTable.qml,
// SongRow.qml, GlassSurface.qml). GPUI rgba uses 0xRRGGBBAA.
// ---------------------------------------------------------------------------

/// `AppTheme.albumWindowTint` (`AppTheme.qml:59`): `#bd303b45` (dark) / `#b24e5962` (light).
pub(crate) const WINDOW_TINT_DARK_RGB: u32 = 0x30_3B45;
pub(crate) const WINDOW_TINT_LIGHT_RGB: u32 = 0x4E_5962;

/// `AppTheme.scrim` (`AppTheme.qml:112`): `#86101519` (dark) / `#5c13191d` (light).
pub(crate) const SCRIM_DARK_RGBA: u32 = 0x10_15_19_86;
pub(crate) const SCRIM_LIGHT_RGBA: u32 = 0x13_19_1D_5C;

/// `GlassSurface.qml:344-345`: shadow backing `#52000000` (dark) / `#26000000` (light)
/// multiplied by `shadowOpacity: 0.55` -> `0x2D` / `0x15`.
pub(crate) const SHADOW_DARK_RGBA: u32 = 0x00_00_00_2D;
pub(crate) const SHADOW_LIGHT_RGBA: u32 = 0x00_00_00_15;

/// Left metadata text colors (`CollectionPage.qml:143-145, 168`).
pub(crate) const TITLE_COLOR_RGB: u32 = 0xF5_F7FA;
pub(crate) const ARTIST_COLOR_RGB: u32 = 0xD1_D8DF;
pub(crate) const META_COLOR_RGB: u32 = 0xBE_C8D2;
pub(crate) const CLOSE_GLYPH_RGB: u32 = 0xF0_F4F8;

/// `RoundIconButton.qml:35-38, 63` (`darkMode: true`).
pub(crate) const ROUND_DARK_SURFACE_RGBA: u32 = 0xFF_FF_FF_18;
pub(crate) const ROUND_DARK_PROMINENT_SURFACE_RGBA: u32 = 0xFF_FF_FF_30;
pub(crate) const ROUND_DARK_BORDER_RGBA: u32 = 0xFF_FF_FF_15;
pub(crate) const ROUND_DARK_GLYPH_RGB: u32 = 0xEE_F2F5;

/// `AppTheme.action*` for `canvasDark: true` (`AppTheme.qml:90-93`).
pub(crate) const ACTION_SURFACE_RGBA: u32 = header_layout::ACTION_SURFACE_DARK_RGBA;
pub(crate) const ACTION_HOVER_RGBA: u32 = header_layout::ACTION_HOVER_DARK_RGBA;
pub(crate) const ACTION_PRESSED_RGBA: u32 = header_layout::ACTION_PRESSED_DARK_RGBA;
pub(crate) const ACTION_BORDER_RGBA: u32 = header_layout::ACTION_BORDER_DARK_RGBA;

/// `SongTable.qml:636` (`canvasText: false, lightText: true`).
pub(crate) const TABLE_HEADING_COLOR_RGB: u32 = 0xC8_D1DA;

/// `SongRow.qml:34-36, 62-63` (`canvasText: false, lightText: true`).
pub(crate) const ROW_PRIMARY_TEXT_RGB: u32 = 0xF0_F4F6;
pub(crate) const ROW_SECONDARY_TEXT_RGB: u32 = 0xC2_CBD1;
pub(crate) const ROW_MUTED_TEXT_RGB: u32 = 0xAA_B8C4;
/// `#456b747d` (Qt ARGB) -> `0x6B747D45` (GPUI RGBA).
pub(crate) const ROW_CURRENT_BG_RGBA: u32 = 0x6B_74_7D_45;
/// `#16ffffff` (Qt ARGB) -> `0xFFFFFF16` (GPUI RGBA).
pub(crate) const ROW_HOVER_BG_RGBA: u32 = 0xFF_FF_FF_16;
/// Subtle keyboard-selection ring/fill keeping selected row distinct on dark slate.
pub(crate) const ROW_SELECTED_BG_RGBA: u32 = 0xFF_FF_FF_24;
pub(crate) const ROW_SELECTED_BORDER_RGBA: u32 = 0xFF_FF_FF_38;
/// `AppTheme.accent` in dark mode (`#b5bdc5`) used on current row ordinal.
pub(crate) const ROW_CURRENT_ACCENT_RGB: u32 = 0xB5_BDC5;
/// Subtle disc-group hairline over dark slate surface.
pub(crate) const DISC_DIVIDER_RGBA: u32 = 0xFF_FF_FF_24;

/// Re-exported `CoverArt.qml:74-75` placeholder tokens.
pub(crate) const PLACEHOLDER_SURFACE_RGB: u32 = header_layout::PLACEHOLDER_SURFACE_RGB;
pub(crate) const PLACEHOLDER_GLYPH_RGBA: u32 = header_layout::PLACEHOLDER_GLYPH_RGBA;

/// Re-exported `UiButton.qml` & `RoundIconButton.qml` metrics & motion tokens.
pub(crate) const UI_BUTTON_MIN_WIDTH: f32 = header_layout::UI_BUTTON_MIN_WIDTH;
pub(crate) const UI_BUTTON_HEIGHT: f32 = header_layout::UI_BUTTON_HEIGHT;
pub(crate) const UI_BUTTON_RADIUS: f32 = header_layout::UI_BUTTON_RADIUS;
pub(crate) const UI_BUTTON_PADDING_X: f32 = header_layout::UI_BUTTON_PADDING_X;
pub(crate) const UI_BUTTON_FONT_SIZE: f32 = header_layout::UI_BUTTON_FONT_SIZE;
pub(crate) const UI_BUTTON_PRESSED_SCALE: f32 = header_layout::UI_BUTTON_PRESSED_SCALE;
pub(crate) const UI_BUTTON_SCALE_DURATION_MS: f32 = header_layout::UI_BUTTON_SCALE_DURATION_MS;
pub(crate) const UI_BUTTON_COLOR_DURATION_MS: f32 = header_layout::UI_BUTTON_COLOR_DURATION_MS;

pub(crate) const ROUND_BUTTON_DIAMETER: f32 = header_layout::ROUND_BUTTON_DIAMETER;
pub(crate) const ROUND_BUTTON_DISABLED_OPACITY: f32 = header_layout::ROUND_BUTTON_DISABLED_OPACITY;
pub(crate) const ROUND_BUTTON_HOVER_SCALE: f32 = header_layout::ROUND_BUTTON_HOVER_SCALE;
pub(crate) const ROUND_BUTTON_PRESSED_SCALE: f32 = header_layout::ROUND_BUTTON_PRESSED_SCALE;
pub(crate) const ROUND_BUTTON_SCALE_DURATION_MS: f32 =
    header_layout::ROUND_BUTTON_SCALE_DURATION_MS;

/// Re-exported `song_geo` defaults used by `ReleaseView`.
pub(crate) const SONG_HEADER_HEIGHT: f32 = song_geo::HEADER_HEIGHT;
pub(crate) const NORMAL_ROW_HEIGHT: f32 = song_geo::NORMAL_ROW_HEIGHT;
#[allow(dead_code)]
pub(crate) const COMPACT_ROW_HEIGHT: f32 = song_geo::COMPACT_ROW_HEIGHT;
#[allow(dead_code)]
pub(crate) const COMPACT_BREAKPOINT_WIDTH: f32 = song_geo::COMPACT_BREAKPOINT_WIDTH;

/// Re-exported shell dimension constants for responsive geometry tests.
#[allow(dead_code)]
pub(crate) const SIDEBAR_EXPANDED_WIDTH: f32 = grid_geo::SIDEBAR_EXPANDED_WIDTH;
#[allow(dead_code)]
pub(crate) const SIDEBAR_COLLAPSED_WIDTH: f32 = grid_geo::SIDEBAR_COLLAPSED_WIDTH;
#[allow(dead_code)]
pub(crate) const QUEUE_REGULAR_WIDTH: f32 = grid_geo::QUEUE_REGULAR_WIDTH;
#[allow(dead_code)]
pub(crate) const QUEUE_RUST_DEFAULT_WIDTH: f32 = grid_geo::QUEUE_RUST_DEFAULT_WIDTH;

// ---------------------------------------------------------------------------
// Data models
// ---------------------------------------------------------------------------

/// Responsive layout mode chosen for `albumDetailSurface`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AlbumWindowMode {
    /// Exact literal `CollectionPage.qml:50-53, 141-168` formulas.
    StandardQml,
    /// Side-by-side split preserved when standard QML margins would crush the
    /// list width below [`MIN_SPLIT_LIST_WIDTH`].
    CompactSplit,
    /// Single-column scrollable panel for narrow sidebars+queue or split panes.
    StackedNarrow,
}

/// Complete resolved geometry for the album detail window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AlbumWindowLayout {
    pub(crate) mode: AlbumWindowMode,
    pub(crate) page_width: f32,
    pub(crate) page_height: f32,
    pub(crate) window_x: f32,
    pub(crate) window_y: f32,
    pub(crate) window_width: f32,
    pub(crate) window_height: f32,
    pub(crate) window_radius: f32,
    pub(crate) cover_x: f32,
    pub(crate) cover_y: f32,
    pub(crate) cover_size: f32,
    pub(crate) cover_radius: f32,
    pub(crate) cover_glyph_size: f32,
    pub(crate) list_x: f32,
    pub(crate) list_y: f32,
    pub(crate) list_width: f32,
    pub(crate) list_height: f32,
    pub(crate) close_x: f32,
    pub(crate) close_y: f32,
    pub(crate) close_diameter: f32,
    pub(crate) close_glyph_size: f32,
    pub(crate) menu_x: f32,
    pub(crate) menu_y: f32,
    pub(crate) menu_diameter: f32,
    /// Only meaningful in [`AlbumWindowMode::StackedNarrow`]: `true` when the
    /// header inside item `0` keeps cover left + metadata right.
    pub(crate) narrow_header_side_by_side: bool,
    pub(crate) narrow_padding: f32,
}

/// Resolved `GlassSurface.qml` + `AppTheme.albumWindowTint` surface colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AlbumWindowColors {
    pub(crate) scrim_rgba: u32,
    pub(crate) shadow_rgba: u32,
    pub(crate) base_rgb: u32,
    pub(crate) gradient_top_rgb: u32,
    pub(crate) gradient_bottom_rgb: u32,
    pub(crate) edge_border_rgba: u32,
}

/// Column coordinates for `SongTable.qml` / `SongRow.qml` inside the album list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ReleaseTableLayout {
    pub(crate) table_width: f32,
    pub(crate) tight: bool,
    pub(crate) header_height: f32,
    pub(crate) header_num_x: f32,
    pub(crate) header_num_width: f32,
    pub(crate) row_height: f32,
    pub(crate) row_radius: f32,
    pub(crate) number_width: f32,
    pub(crate) row_num_x: f32,
    pub(crate) row_num_width: f32,
    pub(crate) cover_x: f32,
    pub(crate) cover_size: f32,
    pub(crate) cover_radius: f32,
    pub(crate) title_x: f32,
    pub(crate) title_width: f32,
    pub(crate) actions_x: f32,
    pub(crate) actions_width: f32,
    pub(crate) action_slot_width: f32,
    pub(crate) header_album_x: f32,
    pub(crate) header_album_width: f32,
    pub(crate) row_album_x: f32,
    pub(crate) row_album_width: f32,
    pub(crate) time_x: f32,
    pub(crate) time_width: f32,
    pub(crate) right_pad: f32,
    pub(crate) title_font_size: f32,
    pub(crate) subtitle_font_size: f32,
    pub(crate) album_font_size: f32,
    pub(crate) time_font_size: f32,
    pub(crate) number_font_size: f32,
}

/// Click action for the album Play/Pause `UiButton`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReleasePlayAction {
    ReplaceQueueAndPlay,
    TogglePlayPause,
    Disabled,
}

/// Resolved interactive state for the album window's primary controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReleaseActionState {
    pub(crate) play_action: ReleasePlayAction,
    pub(crate) show_pause: bool,
    pub(crate) can_like_album: bool,
    pub(crate) can_open_menu: bool,
}

// ---------------------------------------------------------------------------
// Core geometry & formatting helpers
// ---------------------------------------------------------------------------

#[inline]
fn finite_non_negative(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

/// Exact Qt `QColor::lighter` / `QColor::darker` HSL lightness transform for
/// `GlassSurface.qml:414-416` (`lighter(1.08)` top, `darker(1.06)` bottom).
fn scale_hsl_lightness(rgb: u32, factor: f32) -> u32 {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;

    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let l = (max + min) * 0.5;

    let (h, s) = if delta <= f32::EPSILON {
        (0.0, 0.0)
    } else {
        let s = if l < 0.5 {
            delta / (max + min)
        } else {
            delta / (2.0 - max - min)
        };
        let h = if (max - r).abs() <= f32::EPSILON {
            ((g - b) / delta).rem_euclid(6.0)
        } else if (max - g).abs() <= f32::EPSILON {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        (h / 6.0, s)
    };

    let new_l = (l * factor).clamp(0.0, 1.0);
    let (nr, ng, nb) = if s <= f32::EPSILON {
        (new_l, new_l, new_l)
    } else {
        let q = if new_l < 0.5 {
            new_l * (1.0 + s)
        } else {
            new_l + s - new_l * s
        };
        let p = 2.0 * new_l - q;
        let hue_to_rgb = |t: f32| {
            let t = t.rem_euclid(1.0);
            if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 0.5 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            }
        };
        (
            hue_to_rgb(h + 1.0 / 3.0),
            hue_to_rgb(h),
            hue_to_rgb(h - 1.0 / 3.0),
        )
    };

    let ri = (nr * 255.0).round().clamp(0.0, 255.0) as u32;
    let gi = (ng * 255.0).round().clamp(0.0, 255.0) as u32;
    let bi = (nb * 255.0).round().clamp(0.0, 255.0) as u32;
    (ri << 16) | (gi << 8) | bi
}

/// Resolves static `GlassSurface.qml` + `AppTheme.albumWindowTint` color roles.
/// Note: static fallback surface until dot exposes live `AppShell` backdrop blur.
pub(crate) fn album_window_colors(is_dark: bool) -> AlbumWindowColors {
    let base_rgb = if is_dark {
        WINDOW_TINT_DARK_RGB
    } else {
        WINDOW_TINT_LIGHT_RGB
    };
    AlbumWindowColors {
        scrim_rgba: if is_dark {
            SCRIM_DARK_RGBA
        } else {
            SCRIM_LIGHT_RGBA
        },
        shadow_rgba: if is_dark {
            SHADOW_DARK_RGBA
        } else {
            SHADOW_LIGHT_RGBA
        },
        base_rgb,
        gradient_top_rgb: scale_hsl_lightness(base_rgb, 1.08),
        gradient_bottom_rgb: scale_hsl_lightness(base_rgb, 1.0 / 1.06),
        edge_border_rgba: WINDOW_EDGE_BORDER_RGBA,
    }
}

/// Computes `CollectionPage.qml` `albumDetailSurface` geometry with safe
/// `CompactSplit` and `StackedNarrow` protections for narrow/split panes.
pub(crate) fn compute_album_window_layout(page_width: f32, page_height: f32) -> AlbumWindowLayout {
    let page_w = finite_non_negative(page_width);
    let page_h = finite_non_negative(page_height);

    let qml_w = WINDOW_MAX_WIDTH.min((page_w - WINDOW_HORIZONTAL_MARGIN_TOTAL).max(0.0));
    let qml_h = WINDOW_MAX_HEIGHT.min((page_h - WINDOW_VERTICAL_MARGIN_TOTAL).max(0.0));
    let qml_cover = COVER_MAX_SIZE.min((qml_h * COVER_HEIGHT_RATIO).max(0.0));
    let qml_list_w = qml_w - qml_cover - LIST_WIDTH_DEDUCTION;

    if qml_w >= MIN_STANDARD_WINDOW_WIDTH
        && qml_h >= MIN_STANDARD_WINDOW_HEIGHT
        && qml_list_w >= MIN_SPLIT_LIST_WIDTH
    {
        let window_x = ((page_w - qml_w) * 0.5).max(0.0);
        let window_y = WINDOW_TOP_Y;
        let window_radius = WINDOW_CORNER_RADIUS.min(qml_w.min(qml_h) * 0.5);
        let close_d = CLOSE_BUTTON_DIAMETER.min(qml_w);
        let close_x = (qml_w - CLOSE_BUTTON_RIGHT_OFFSET).max(0.0);
        let menu_x = (close_x - MENU_BUTTON_GAP_FROM_CLOSE - close_d).max(0.0);
        return AlbumWindowLayout {
            mode: AlbumWindowMode::StandardQml,
            page_width: page_w,
            page_height: page_h,
            window_x,
            window_y,
            window_width: qml_w,
            window_height: qml_h,
            window_radius,
            cover_x: LEFT_COLUMN_X,
            cover_y: LEFT_COLUMN_Y,
            cover_size: qml_cover,
            cover_radius: COVER_CORNER_RADIUS.min(qml_cover * 0.5),
            cover_glyph_size: grid_geo::placeholder_glyph_size(qml_cover),
            list_x: qml_cover + LIST_OFFSET_AFTER_COVER,
            list_y: LIST_Y,
            list_width: qml_list_w.max(0.0),
            list_height: (qml_h - LIST_HEIGHT_DEDUCTION).max(0.0),
            close_x,
            close_y: CLOSE_BUTTON_Y,
            close_diameter: close_d,
            close_glyph_size: header_layout::round_button_glyph_size(close_d),
            menu_x,
            menu_y: CLOSE_BUTTON_Y,
            menu_diameter: close_d,
            narrow_header_side_by_side: false,
            narrow_padding: LEFT_COLUMN_X,
        };
    }

    if page_w >= MIN_COMPACT_SPLIT_PAGE_WIDTH && page_h >= MIN_COMPACT_SPLIT_PAGE_HEIGHT {
        let window_w = WINDOW_MAX_WIDTH.min((page_w - COMPACT_SPLIT_MARGIN_X * 2.0).max(0.0));
        let window_y =
            COMPACT_SPLIT_MARGIN_Y.min((page_h - MIN_STANDARD_WINDOW_HEIGHT).max(0.0) * 0.5);
        let window_h = WINDOW_MAX_HEIGHT.min((page_h - window_y - COMPACT_SPLIT_MARGIN_Y).max(0.0));
        let max_cover_for_list = (window_w - LIST_WIDTH_DEDUCTION - MIN_SPLIT_LIST_WIDTH)
            .max(COMPACT_SPLIT_MIN_COVER)
            .min(COVER_MAX_SIZE);
        let cover_size = COVER_MAX_SIZE
            .min((window_h * COVER_HEIGHT_RATIO).max(0.0))
            .min(max_cover_for_list)
            .max(0.0);
        let window_x = ((page_w - window_w) * 0.5).max(0.0);
        let window_radius = WINDOW_CORNER_RADIUS.min(window_w.min(window_h) * 0.5);
        let close_d = CLOSE_BUTTON_DIAMETER.min(window_w);
        let close_x = (window_w - CLOSE_BUTTON_RIGHT_OFFSET).max(0.0);
        let menu_x = (close_x - MENU_BUTTON_GAP_FROM_CLOSE - close_d).max(0.0);
        return AlbumWindowLayout {
            mode: AlbumWindowMode::CompactSplit,
            page_width: page_w,
            page_height: page_h,
            window_x,
            window_y,
            window_width: window_w,
            window_height: window_h,
            window_radius,
            cover_x: LEFT_COLUMN_X,
            cover_y: LEFT_COLUMN_Y,
            cover_size,
            cover_radius: COVER_CORNER_RADIUS.min(cover_size * 0.5),
            cover_glyph_size: grid_geo::placeholder_glyph_size(cover_size),
            list_x: cover_size + LIST_OFFSET_AFTER_COVER,
            list_y: LIST_Y,
            list_width: (window_w - cover_size - LIST_WIDTH_DEDUCTION).max(0.0),
            list_height: (window_h - LIST_HEIGHT_DEDUCTION).max(0.0),
            close_x,
            close_y: CLOSE_BUTTON_Y,
            close_diameter: close_d,
            close_glyph_size: header_layout::round_button_glyph_size(close_d),
            menu_x,
            menu_y: CLOSE_BUTTON_Y,
            menu_diameter: close_d,
            narrow_header_side_by_side: false,
            narrow_padding: LEFT_COLUMN_X,
        };
    }

    let h_margin = NARROW_MAX_MARGIN_X.min(page_w * NARROW_MARGIN_RATIO);
    let v_margin = NARROW_MAX_MARGIN_Y.min(page_h * NARROW_MARGIN_RATIO);
    let window_w = (page_w - h_margin * 2.0).max(0.0);
    let window_h = (page_h - v_margin * 2.0).max(0.0);
    let window_radius = WINDOW_CORNER_RADIUS.min(window_w.min(window_h) * 0.5);
    let narrow_padding = NARROW_MAX_PADDING.min(window_w * 0.06);
    let inner_w = (window_w - narrow_padding * 2.0).max(0.0);
    let close_d = CLOSE_BUTTON_DIAMETER.min(window_w);
    let close_x = (window_w - CLOSE_BUTTON_RIGHT_MARGIN - close_d).max(0.0);
    let menu_x = (close_x - MENU_BUTTON_GAP_FROM_CLOSE - close_d).max(0.0);
    let cover_size = NARROW_COVER_MAX_SIDE
        .min(inner_w)
        .min((window_w * NARROW_COVER_WIDTH_RATIO).max(NARROW_COVER_MIN_SIDE))
        .max(0.0);
    let list_y = NARROW_TOP_BAR_HEIGHT.min(window_h);

    AlbumWindowLayout {
        mode: AlbumWindowMode::StackedNarrow,
        page_width: page_w,
        page_height: page_h,
        window_x: h_margin,
        window_y: v_margin,
        window_width: window_w,
        window_height: window_h,
        window_radius,
        cover_x: narrow_padding,
        cover_y: 0.0,
        cover_size,
        cover_radius: COVER_CORNER_RADIUS.min(cover_size * 0.5),
        cover_glyph_size: grid_geo::placeholder_glyph_size(cover_size),
        list_x: narrow_padding,
        list_y,
        list_width: inner_w,
        list_height: (window_h - list_y - narrow_padding.min(window_h - list_y)).max(0.0),
        close_x,
        close_y: CLOSE_BUTTON_Y.min((window_h - close_d).max(0.0)),
        close_diameter: close_d,
        close_glyph_size: header_layout::round_button_glyph_size(close_d),
        menu_x,
        menu_y: CLOSE_BUTTON_Y.min((window_h - close_d).max(0.0)),
        menu_diameter: close_d,
        narrow_header_side_by_side: window_w >= NARROW_SIDE_BY_SIDE_HEADER_MIN_WIDTH,
        narrow_padding,
    }
}

/// Computes `SongTable.qml` / `SongRow.qml` column layout from the laid-out
/// album track list width, reusing `listenfree_song_layout` metrics directly.
pub(crate) fn compute_release_table_layout(table_width: f32) -> ReleaseTableLayout {
    let w = finite_non_negative(table_width);
    let tight = song_geo::is_compact_width(w);
    let m = song_geo::compute_song_metrics(tight);
    let album_width = if tight {
        0.0
    } else {
        m.album_min_width.max(w * ALBUM_WIDTH_RATIO)
    };
    let cover_x = m.number_width + m.cover_gap_left;
    let title_x = cover_x + m.cover_size + m.title_gap_left;
    let time_x = (w - m.time_width - m.right_pad).max(0.0);
    let title_width =
        TITLE_MIN_WIDTH.max(w - title_x - m.action_width - album_width - m.time_width - 16.0);
    let actions_x = title_x + title_width;
    let header_album_x = actions_x + m.action_width;
    let row_album_x = header_album_x + ALBUM_ROW_INSET_X;
    let row_album_width = if tight {
        0.0
    } else {
        (album_width - ALBUM_ROW_INSET_X * 2.0).max(0.0)
    };

    ReleaseTableLayout {
        table_width: w,
        tight,
        header_height: m.header_height,
        header_num_x: HEADER_NUM_X,
        header_num_width: if tight {
            HEADER_NUM_WIDTH_TIGHT
        } else {
            HEADER_NUM_WIDTH_NORMAL
        },
        row_height: m.row_height,
        row_radius: m.row_radius,
        number_width: m.number_width,
        row_num_x: ROW_NUM_X,
        row_num_width: (m.number_width - ROW_NUM_X).max(0.0),
        cover_x,
        cover_size: m.cover_size,
        cover_radius: m.cover_radius,
        title_x,
        title_width,
        actions_x,
        actions_width: m.action_width,
        action_slot_width: m.action_width / 3.0,
        header_album_x,
        header_album_width: album_width,
        row_album_x,
        row_album_width,
        time_x,
        time_width: m.time_width,
        right_pad: m.right_pad,
        title_font_size: m.title_font_size,
        subtitle_font_size: m.subtitle_font_size,
        album_font_size: m.album_font_size,
        time_font_size: m.time_font_size,
        number_font_size: m.number_font_size,
    }
}

/// Reuses `playlist_view::layout::large_artwork_pixels` (`artworkTier: "Large"`).
pub(crate) fn large_artwork_pixels(device_pixel_ratio: f32) -> u32 {
    header_layout::large_artwork_pixels(device_pixel_ratio)
}

/// Reuses `grid_geo::artwork_pixels_for_tile` (`artworkTier: "Thumbnail"`).
pub(crate) fn thumbnail_artwork_pixels(cover_size: f32, device_pixel_ratio: f32) -> u32 {
    grid_geo::artwork_pixels_for_tile(cover_size, device_pixel_ratio)
}

/// Reuses `playlist_view::layout::round_button_glyph_size` (`diameter * 0.52`).
pub(crate) fn round_button_glyph_size(diameter: f32) -> f32 {
    header_layout::round_button_glyph_size(diameter)
}

/// Reuses `playlist_view::layout::interpolate_ui_button_scale`.
pub(crate) fn interpolate_ui_button_scale(
    from: f32,
    to: f32,
    elapsed_ms: f32,
    duration_ms: f32,
) -> (f32, bool) {
    header_layout::interpolate_ui_button_scale(from, to, elapsed_ms, duration_ms)
}

/// Reuses `playlist_view::layout::interpolate_round_button_scale`.
pub(crate) fn interpolate_round_button_scale(
    from: f32,
    to: f32,
    elapsed_ms: f32,
    duration_ms: f32,
) -> (f32, bool) {
    header_layout::interpolate_round_button_scale(from, to, elapsed_ms, duration_ms)
}

/// Reuses `listenfree_song_layout::format_song_subtitle`.
pub(crate) fn format_song_subtitle(artist: &str, album: &str, compact: bool) -> String {
    song_geo::format_song_subtitle(artist, album, compact)
}

/// Reuses `listenfree_song_layout::should_play_on_click`.
pub(crate) fn should_play_on_click(click_count: usize, is_available: bool) -> bool {
    song_geo::should_play_on_click(click_count, is_available)
}

/// Safely extracts a 4-digit ASCII year prefix from `album.release_date`.
pub(crate) fn extract_album_year(release_date: Option<&str>) -> Option<&str> {
    let trimmed = release_date?.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 4 && bytes[..4].iter().all(u8::is_ascii_digit) {
        Some(&trimmed[..4])
    } else {
        None
    }
}

// Album detail owns this route-specific positive representation inside the
// existing f32 scroll storage. Older negative pixel offsets remain readable.
// A stable logical row avoids lost position when GPUI remeasures virtual rows.
const SCROLL_ANCHOR_STRIDE: f32 = 1024.0;
pub(crate) fn encode_scroll_anchor(item_index: usize, offset_in_item: f32) -> f32 {
    // f32 precisely preserves fractional row offsets for ordinary album sizes.
    1.0 + item_index.min(1_000_000) as f32 * SCROLL_ANCHOR_STRIDE
        + finite_non_negative(offset_in_item).min(SCROLL_ANCHOR_STRIDE - 2.0)
}
pub(crate) fn decode_scroll_anchor(value: f32, item_count: usize) -> Option<(usize, f32)> {
    if !value.is_finite() || value < 1.0 || item_count == 0 {
        return None;
    }
    let encoded = value - 1.0;
    let index = (encoded / SCROLL_ANCHOR_STRIDE).floor() as usize;
    if index >= item_count {
        return Some((item_count - 1, 0.0));
    }
    Some((index, encoded - index as f32 * SCROLL_ANCHOR_STRIDE))
}

/// Formats `CollectionPage.qml:143`: `(albumYear ? albumYear + " · " : "") + trackLabel`.
pub(crate) fn format_album_year_and_tracks(year: Option<&str>, track_count_label: &str) -> String {
    match year.map(str::trim).filter(|y| !y.is_empty()) {
        Some(y) => format!("{y} · {track_count_label}"),
        None => track_count_label.to_owned(),
    }
}

/// Resolves truthful album action states without inventing fake backend toggles.
pub(crate) fn resolve_release_action_state(
    has_available_tracks: bool,
    current_track_in_album: bool,
    is_playing: bool,
    track_count: usize,
) -> ReleaseActionState {
    let play_action = if !has_available_tracks {
        ReleasePlayAction::Disabled
    } else if current_track_in_album {
        ReleasePlayAction::TogglePlayPause
    } else {
        ReleasePlayAction::ReplaceQueueAndPlay
    };
    ReleaseActionState {
        play_action,
        show_pause: has_available_tracks && current_track_in_album && is_playing,
        can_like_album: track_count > 0,
        can_open_menu: true,
    }
}

/// Resolves the row display ordinal: prefers real `track_number`, falls back
/// to 1-based row position (`SongRow.qml:82`).
pub(crate) fn display_track_ordinal(track_number: Option<i32>, row_index: usize) -> String {
    match track_number.filter(|n| *n > 0) {
        Some(num) => num.to_string(),
        None => (row_index + 1).to_string(),
    }
}

/// Resolves album title text without flashing `"Unknown Album"` while loading.
pub(crate) fn resolve_album_title<'a>(
    loaded: bool,
    raw_title: &'a str,
    fallback: &'a str,
) -> &'a str {
    let trimmed = raw_title.trim();
    if !trimmed.is_empty() {
        raw_title
    } else if loaded {
        fallback
    } else {
        ""
    }
}

/// Returns `true` when the `Play` (`76px`) + gap (`10px`) + `Heart` (`36px`)
/// action pair fits cleanly inside the left column without wrapping.
#[allow(dead_code)]
pub(crate) fn core_actions_fit_width(column_width: f32) -> bool {
    let w = finite_non_negative(column_width);
    w >= UI_BUTTON_MIN_WIDTH + ACTION_ROW_GAP + ROUND_BUTTON_DIAMETER
}

/// Returns whether the panel dimensions changed beyond layout epsilon (`0.5px`).
pub(crate) fn size_changed(prev: Option<(f32, f32)>, width: f32, height: f32) -> bool {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return false;
    }
    match prev {
        Some((pw, ph)) => (width - pw).abs() > 0.5 || (height - ph).abs() > 0.5,
        None => true,
    }
}

// ---------------------------------------------------------------------------
// Unit tests (standalone `rustc --edition=2024 --test -D warnings`)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    #[test]
    fn logical_scroll_anchor_round_trips_and_accepts_legacy_pixel_values() {
        for (index, offset) in [(0, 0.0), (9, 18.5), (250, 32.25)] {
            let (decoded, within) =
                decode_scroll_anchor(encode_scroll_anchor(index, offset), 300).unwrap();
            assert_eq!(decoded, index);
            assert!((within - offset).abs() < 0.1);
        }
        assert_eq!(decode_scroll_anchor(-431.0, 300), None);
        assert_eq!(decode_scroll_anchor(f32::NAN, 300), None);
        assert_eq!(
            decode_scroll_anchor(encode_scroll_anchor(9, 18.5), 4),
            Some((3, 0.0))
        );
    }

    use super::*;

    fn approx(a: f32, b: f32) {
        assert!((a - b).abs() <= 0.01, "expected {b}, got {a}");
    }

    fn assert_invariants(l: &AlbumWindowLayout) {
        assert!(l.window_width >= 0.0 && l.window_height >= 0.0);
        assert!(l.window_x >= 0.0 && l.window_y >= 0.0);
        assert!(l.window_x + l.window_width <= l.page_width + 0.02);
        assert!(l.window_y + l.window_height <= l.page_height + 0.02);
        assert!(l.cover_size >= 0.0);
        assert!(l.cover_radius >= 0.0 && l.cover_radius <= l.cover_size * 0.5 + 0.01);
        assert!(l.window_radius >= 0.0);
        assert!(l.list_width >= 0.0 && l.list_height >= 0.0);
        assert!(l.close_x >= 0.0 && l.close_x + l.close_diameter <= l.window_width + 0.02);
        assert!(l.menu_x >= 0.0 && l.menu_x + l.menu_diameter <= l.window_width + 0.02);
        if l.window_width >= CLOSE_BUTTON_DIAMETER * 2.0 + MENU_BUTTON_GAP_FROM_CLOSE + 14.0 {
            assert!(l.menu_x + l.menu_diameter + MENU_BUTTON_GAP_FROM_CLOSE <= l.close_x + 0.01);
        }
        if l.mode != AlbumWindowMode::StackedNarrow {
            assert!(l.cover_x + l.cover_size < l.list_x);
            assert!(l.list_x + l.list_width <= l.window_width + 0.02);
            assert!(l.list_y + l.list_height <= l.window_height + 0.02);
        }
    }

    #[test]
    fn exact_qml_2560x1600_full_and_deducted() {
        for (pw, ph) in [
            (2560.0, 1542.0),
            (2560.0 - SIDEBAR_EXPANDED_WIDTH, 1542.0),
            (2560.0 - SIDEBAR_COLLAPSED_WIDTH, 1542.0),
            (
                2560.0 - SIDEBAR_EXPANDED_WIDTH - QUEUE_RUST_DEFAULT_WIDTH,
                1542.0,
            ),
            (
                2560.0 - SIDEBAR_EXPANDED_WIDTH - QUEUE_REGULAR_WIDTH,
                1542.0,
            ),
        ] {
            let l = compute_album_window_layout(pw, ph);
            assert_eq!(l.mode, AlbumWindowMode::StandardQml);
            approx(l.window_width, 1080.0);
            approx(l.window_height, 600.0);
            approx(l.window_x, (pw - 1080.0) * 0.5);
            approx(l.window_y, 48.0);
            approx(l.window_radius, 24.0);
            approx(l.cover_x, 24.0);
            approx(l.cover_y, 24.0);
            approx(l.cover_size, 224.0);
            approx(l.cover_radius, 18.0);
            approx(l.list_x, 272.0);
            approx(l.list_y, 54.0);
            approx(l.list_width, 784.0);
            approx(l.list_height, 526.0);
            approx(l.close_x, 1034.0);
            approx(l.close_y, 12.0);
            approx(l.close_diameter, 32.0);
            assert!(core_actions_fit_width(l.cover_size));
            let t = compute_release_table_layout(l.list_width);
            assert!(!t.tight);
            assert_invariants(&l);
        }
    }

    #[test]
    fn exact_qml_1000x660_variants() {
        // Full content area (toolbar 58 deducted: 1000x602)
        let full = compute_album_window_layout(1000.0, 602.0);
        assert_eq!(full.mode, AlbumWindowMode::StandardQml);
        approx(full.window_width, 840.0);
        approx(full.window_height, 426.0);
        approx(full.window_x, 80.0);
        approx(full.window_y, 48.0);
        approx(full.cover_size, 426.0 * 0.42);
        approx(full.list_x, full.cover_size + 48.0);
        approx(full.list_y, 54.0);
        approx(full.list_width, 840.0 - full.cover_size - 72.0);
        approx(full.list_height, 352.0);
        approx(full.close_x, 794.0);
        assert!(core_actions_fit_width(full.cover_size));
        assert!(compute_release_table_layout(full.list_width).tight);
        assert_invariants(&full);

        // Minus collapsed sidebar (76 -> 924x602)
        let col = compute_album_window_layout(1000.0 - SIDEBAR_COLLAPSED_WIDTH, 602.0);
        assert_eq!(col.mode, AlbumWindowMode::StandardQml);
        approx(col.window_width, 764.0);
        assert_invariants(&col);

        // Minus expanded sidebar (216 -> 784x602)
        let exp = compute_album_window_layout(1000.0 - SIDEBAR_EXPANDED_WIDTH, 602.0);
        assert_eq!(exp.mode, AlbumWindowMode::StandardQml);
        approx(exp.window_width, 624.0);
        assert!(exp.list_width >= MIN_SPLIT_LIST_WIDTH);
        assert_invariants(&exp);

        // Minus expanded sidebar + Rust default queue (509x602) -> StackedNarrow
        let rq = compute_album_window_layout(
            1000.0 - SIDEBAR_EXPANDED_WIDTH - QUEUE_RUST_DEFAULT_WIDTH,
            602.0,
        );
        assert_eq!(rq.mode, AlbumWindowMode::StackedNarrow);
        assert!(rq.narrow_header_side_by_side);
        assert_invariants(&rq);

        // Minus expanded sidebar + regular queue (394x602) -> StackedNarrow
        let q = compute_album_window_layout(
            1000.0 - SIDEBAR_EXPANDED_WIDTH - QUEUE_REGULAR_WIDTH,
            602.0,
        );
        assert_eq!(q.mode, AlbumWindowMode::StackedNarrow);
        assert!(q.narrow_header_side_by_side);
        assert_invariants(&q);
    }

    #[test]
    fn exact_qml_and_protection_800x600_variants() {
        // Full 800x542
        let full = compute_album_window_layout(800.0, 542.0);
        assert_eq!(full.mode, AlbumWindowMode::StandardQml);
        approx(full.window_width, 640.0);
        approx(full.window_height, 366.0);
        approx(full.cover_size, 366.0 * 0.42);
        approx(full.list_width, 640.0 - full.cover_size - 72.0);
        assert!(core_actions_fit_width(full.cover_size));
        assert_invariants(&full);

        // Minus collapsed sidebar (724x542) -> still StandardQml
        let col = compute_album_window_layout(800.0 - SIDEBAR_COLLAPSED_WIDTH, 542.0);
        assert_eq!(col.mode, AlbumWindowMode::StandardQml);
        approx(col.window_width, 564.0);
        assert_invariants(&col);

        // Minus expanded sidebar (584x542) -> CompactSplit preserves side-by-side
        let exp = compute_album_window_layout(800.0 - SIDEBAR_EXPANDED_WIDTH, 542.0);
        assert_eq!(exp.mode, AlbumWindowMode::CompactSplit);
        assert!(exp.list_width >= MIN_SPLIT_LIST_WIDTH);
        assert_invariants(&exp);

        // Minus expanded sidebar + Rust default queue (309x542) -> StackedNarrow
        let rq = compute_album_window_layout(
            800.0 - SIDEBAR_EXPANDED_WIDTH - QUEUE_RUST_DEFAULT_WIDTH,
            542.0,
        );
        assert_eq!(rq.mode, AlbumWindowMode::StackedNarrow);
        assert!(!rq.narrow_header_side_by_side);
        assert_invariants(&rq);

        // Minus expanded sidebar + regular queue (194x542) -> StackedNarrow
        let q = compute_album_window_layout(
            800.0 - SIDEBAR_EXPANDED_WIDTH - QUEUE_REGULAR_WIDTH,
            542.0,
        );
        assert_eq!(q.mode, AlbumWindowMode::StackedNarrow);
        assert!(!q.narrow_header_side_by_side);
        assert_invariants(&q);
    }

    #[test]
    fn ultra_narrow_and_invalid_dimensions_never_panic_or_go_negative() {
        for (pw, ph) in [
            (0.0, 0.0),
            (-100.0, 400.0),
            (f32::NAN, 600.0),
            (800.0, f32::INFINITY),
            (20.0, 20.0),
            (120.0, 180.0),
            (539.9, 600.0),
            (540.0, 299.9),
        ] {
            let l = compute_album_window_layout(pw, ph);
            assert!(l.window_width.is_finite() && l.window_height.is_finite());
            assert!(l.cover_size.is_finite() && l.list_width.is_finite());
            if pw.is_finite() && ph.is_finite() && pw >= 0.0 && ph >= 0.0 {
                assert_invariants(&l);
            }
        }
    }

    #[test]
    fn table_layout_breakpoint_and_column_alignment() {
        let tight = compute_release_table_layout(619.9);
        assert!(tight.tight);
        approx(tight.row_height, 60.0);
        approx(tight.cover_size, 34.0);
        approx(tight.header_album_width, 0.0);
        approx(tight.row_album_width, 0.0);

        let wide = compute_release_table_layout(620.0);
        assert!(!wide.tight);
        approx(wide.row_height, 62.0);
        approx(wide.cover_size, 40.0);
        approx(wide.header_album_width, 620.0 * 0.23);
        approx(wide.row_album_x, wide.header_album_x + 8.0);
        approx(wide.row_album_width, wide.header_album_width - 16.0);

        let full = compute_release_table_layout(784.0);
        assert!(!full.tight);
        approx(full.title_x, 38.0 + 40.0 + 16.0);
        assert!(full.actions_x + full.actions_width <= full.header_album_x + 0.01);
        assert!(full.header_album_x + full.header_album_width <= full.time_x + 0.01);
    }

    #[test]
    fn metadata_year_and_cjk_title_fallback() {
        assert_eq!(extract_album_year(Some("2024-05-19")), Some("2024"));
        assert_eq!(extract_album_year(Some(" 1998 ")), Some("1998"));
        assert_eq!(extract_album_year(Some("202")), None);
        assert_eq!(extract_album_year(Some("中文日期")), None);
        assert_eq!(extract_album_year(None), None);

        assert_eq!(
            format_album_year_and_tracks(Some("2024"), "13 首歌曲"),
            "2024 · 13 首歌曲"
        );
        assert_eq!(format_album_year_and_tracks(None, "0 首歌曲"), "0 首歌曲");

        assert_eq!(resolve_album_title(false, "", "未知专辑"), "");
        assert_eq!(resolve_album_title(true, "   ", "未知专辑"), "未知专辑");
        let long_cjk = "这是一张标题非常非常长的中文专辑名称用来验证两行截断与省略号布局";
        assert_eq!(resolve_album_title(true, long_cjk, "未知专辑"), long_cjk);
        assert_eq!(display_track_ordinal(Some(7), 0), "7");
        assert_eq!(display_track_ordinal(None, 0), "1");
        assert_eq!(display_track_ordinal(Some(0), 2), "3");
    }

    #[test]
    fn action_state_matrix_and_empty_album() {
        let empty = resolve_release_action_state(false, false, false, 0);
        assert_eq!(empty.play_action, ReleasePlayAction::Disabled);
        assert!(!empty.show_pause);
        assert!(!empty.can_like_album);
        assert!(empty.can_open_menu);

        let unavailable = resolve_release_action_state(false, false, true, 5);
        assert_eq!(unavailable.play_action, ReleasePlayAction::Disabled);
        assert!(!unavailable.show_pause);
        assert!(unavailable.can_like_album);

        let idle_other = resolve_release_action_state(true, false, true, 5);
        assert_eq!(
            idle_other.play_action,
            ReleasePlayAction::ReplaceQueueAndPlay
        );
        assert!(!idle_other.show_pause);

        let paused_here = resolve_release_action_state(true, true, false, 5);
        assert_eq!(paused_here.play_action, ReleasePlayAction::TogglePlayPause);
        assert!(!paused_here.show_pause);

        let playing_here = resolve_release_action_state(true, true, true, 5);
        assert_eq!(playing_here.play_action, ReleasePlayAction::TogglePlayPause);
        assert!(playing_here.show_pause);
    }

    #[test]
    fn window_color_gradient_matches_qt_hsl_direction() {
        let dark = album_window_colors(true);
        assert_eq!(dark.base_rgb, 0x30_3B45);
        assert!(dark.gradient_top_rgb > dark.base_rgb);
        assert!(dark.gradient_bottom_rgb < dark.base_rgb);
        assert_eq!(dark.edge_border_rgba, 0xFF_FF_FF_72);

        let light = album_window_colors(false);
        assert_eq!(light.base_rgb, 0x4E_5962);
        assert!(light.gradient_top_rgb > light.base_rgb);
        assert!(light.gradient_bottom_rgb < light.base_rgb);
    }

    #[test]
    fn motion_and_artwork_tiers_reuse_shared_helpers() {
        assert_eq!(large_artwork_pixels(1.0), 640);
        assert_eq!(large_artwork_pixels(1.5), 960);
        assert_eq!(large_artwork_pixels(2.0), 1280);
        assert_eq!(thumbnail_artwork_pixels(40.0, 1.0), 64);
        assert_eq!(thumbnail_artwork_pixels(40.0, 2.0), 128);
        let (s_ui, done_ui) = interpolate_ui_button_scale(1.0, 0.97, 100.0, 100.0);
        assert!(done_ui);
        approx(s_ui, 0.97);
        let (s_round, done_round) = interpolate_round_button_scale(1.0, 1.025, 120.0, 120.0);
        assert!(done_round);
        approx(s_round, 1.025);
        assert!(!size_changed(Some((800.0, 600.0)), 800.2, 599.8));
        assert!(size_changed(Some((800.0, 600.0)), 801.0, 600.0));
        assert!(!size_changed(None, f32::NAN, 600.0));
    }
}
