//! Pure layout, responsive geometry, artwork-tier, capability, color-role,
//! and interaction-motion helpers for the ListenFree-style `PlaylistView` header.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/CollectionPage.qml` (lines 70-108)
//! - `music_player_desktop/components/CoverArt.qml` (lines 60-75)
//! - `music_player_desktop/components/UiButton.qml` (lines 13-43)
//! - `music_player_desktop/components/RoundIconButton.qml` (lines 14-15, 44-52, 123)
//! - `music_player_desktop/components/ArtworkTile.qml` (line 26, `showShadow` compatibility)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 58-60, 74-93)
//! - `music_player_desktop/AppShell.qml` (lines 1960-2003)
//!
//! Reuses shared placeholder color/glyph sizing and motion helpers directly from
//! [`crate::ui::library::artist_view::listenfree_grid_geometry`]. Kept free of
//! `gpui`, `meliora_*`, and `cntp_i18n` imports so it can be verified standalone
//! with `rustc --edition=2024 --test -D warnings`.

use crate::ui::library::artist_view::listenfree_grid_geometry as grid_geo;

// ---------------------------------------------------------------------------
// QML layout constants (CollectionPage.qml, CoverArt.qml, UiButton.qml,
// RoundIconButton.qml, AppTheme.qml)
// ---------------------------------------------------------------------------

/// `playlistHeader.x: 32` (`CollectionPage.qml:79`).
pub(crate) const HEADER_X: f32 = 32.0;
/// `playlistHeader.y: 20` (`CollectionPage.qml:79`).
pub(crate) const HEADER_Y: f32 = 20.0;
/// `playlistHeader.width: parent.width - 64` (`CollectionPage.qml:79`).
pub(crate) const HEADER_HORIZONTAL_MARGIN: f32 = 64.0;
/// `playlistHeader.height: cover.height + 40` (`CollectionPage.qml:79`).
pub(crate) const HEADER_VERTICAL_PADDING: f32 = 40.0;

/// `cover.y: 20` inside `playlistHeader` (`CollectionPage.qml:84`).
pub(crate) const COVER_Y: f32 = 20.0;
/// `Math.min(240, Math.max(160, Math.min(page.width * .19, page.height * .26)))`
/// (`CollectionPage.qml:84`).
pub(crate) const COVER_MIN_SIZE: f32 = 160.0;
pub(crate) const COVER_MAX_SIZE: f32 = 240.0;
pub(crate) const COVER_WIDTH_RATIO: f32 = 0.19;
pub(crate) const COVER_HEIGHT_RATIO: f32 = 0.26;
/// `cover.cornerRadius: 16` (`CollectionPage.qml:85`).
pub(crate) const COVER_CORNER_RADIUS: f32 = 16.0;
/// `CollectionPage.qml:83` sets `artworkTier: "Large"`; `AppTheme.qml:32` maps
/// `Large` to `640` logical pixels before DPR scaling and the `2400` cap.
pub(crate) const COVER_LARGE_TIER_PX: f32 = 640.0;
pub(crate) const COVER_MAX_SOURCE_PX: f32 = 2400.0;
/// `CollectionPage.qml:85` passes `showShadow: true`, but `CoverArt.qml:62-63`
/// explicitly treats `showShadow` as a compatibility no-op and renders bare
/// rounded artwork without drop shadow or outline (matching #38/#40/#47).
pub(crate) const COVER_SHOW_SHADOW_EFFECTIVE: bool = false;

/// `CoverArt.qml:74-75` bare placeholder backing & glyph tint (re-exported
/// from `listenfree_grid_geometry` to avoid duplication).
pub(crate) const PLACEHOLDER_COLOR_ARGB: u32 = grid_geo::PLACEHOLDER_COLOR_ARGB;
pub(crate) const PLACEHOLDER_GLYPH_COLOR_ARGB: u32 = grid_geo::PLACEHOLDER_GLYPH_COLOR_ARGB;

/// `Column { x: cover.width + 20; y: 32; spacing: 7 }` (`CollectionPage.qml:89`).
pub(crate) const COVER_TO_CONTENT_GAP: f32 = 20.0;
pub(crate) const TITLE_BLOCK_Y: f32 = 32.0;
pub(crate) const TITLE_BLOCK_GAP: f32 = 7.0;
/// Title typography (`CollectionPage.qml:90`: 24px DemiBold / 600).
pub(crate) const TITLE_FONT_SIZE: f32 = 24.0;
pub(crate) const TITLE_LINE_HEIGHT: f32 = 30.0;
/// Subtitle typography (`CollectionPage.qml:91`: 12px regular).
pub(crate) const SUBTITLE_FONT_SIZE: f32 = 12.0;
pub(crate) const SUBTITLE_LINE_HEIGHT: f32 = 16.0;
/// Play count typography (`CollectionPage.qml:92`: 11px regular).
pub(crate) const PLAY_COUNT_FONT_SIZE: f32 = 11.0;
pub(crate) const PLAY_COUNT_LINE_HEIGHT: f32 = 14.0;

/// Action row placement (`CollectionPage.qml:95`).
pub(crate) const ACTIONS_BOTTOM_MARGIN: f32 = 32.0;
pub(crate) const ACTIONS_GAP: f32 = 14.0;

/// `UiButton.qml` metrics (lines 13-22, 36-41).
pub(crate) const UI_BUTTON_MIN_WIDTH: f32 = 76.0;
pub(crate) const UI_BUTTON_HEIGHT: f32 = 38.0;
pub(crate) const UI_BUTTON_RADIUS: f32 = 10.0;
pub(crate) const UI_BUTTON_PADDING_X: f32 = 14.0;
pub(crate) const UI_BUTTON_FONT_SIZE: f32 = 14.0;
pub(crate) const UI_BUTTON_PRESSED_SCALE: f32 = 0.97;
pub(crate) const UI_BUTTON_SCALE_DURATION_MS: f32 = 100.0;
pub(crate) const UI_BUTTON_COLOR_DURATION_MS: f32 = 110.0;

/// `RoundIconButton.qml` metrics (lines 14-15, 44-52, 123).
pub(crate) const ROUND_BUTTON_DIAMETER: f32 = 36.0;
pub(crate) const ROUND_BUTTON_GLYPH_RATIO: f32 = 0.52;
pub(crate) const ROUND_BUTTON_DISABLED_OPACITY: f32 = 0.38;
pub(crate) const ROUND_BUTTON_HOVER_SCALE: f32 = 1.025;
pub(crate) const ROUND_BUTTON_PRESSED_SCALE: f32 = 0.96;
pub(crate) const ROUND_BUTTON_SCALE_DURATION_MS: f32 = 120.0;
pub(crate) const ROUND_BUTTON_SCALE_BEZIER: [f32; 4] = [0.23, 1.0, 0.32, 1.0];

/// `SongTable.y: playlistHeader.y + playlistHeader.height + 22` (`CollectionPage.qml:104`).
pub(crate) const LIST_TOP_GAP: f32 = 22.0;
/// Gap below the non-overlapping narrow-mode utility strip.
pub(crate) const LIST_TOP_GAP_BELOW_UTILITY: f32 = 8.0;
pub(crate) const UTILITY_ROW_PADDING_BOTTOM: f32 = 10.0;
pub(crate) const UTILITY_ROW_GAP: f32 = 8.0;
pub(crate) const UTILITY_MIN_GAP_FROM_CORE: f32 = 16.0;
pub(crate) const STACKED_SECTION_GAP: f32 = 12.0;

/// Existing Meliora playlist utility controls preserved without deleting features.
pub(crate) const SORT_DROPDOWN_WIDTH: f32 = 220.0;
pub(crate) const UTILITY_ADD_TO_QUEUE_WIDTH: f32 = 38.0;
pub(crate) const UTILITY_SORT_DIR_WIDTH: f32 = 38.0;

/// Conservative horizontal width budget for each text `UiButton` (`"播放全部"` /
/// `"随机播放"` / `"Play All"` / `"Shuffle"`). Used purely to decide whether
/// the trailing Meliora utility cluster fits on the same row without overlap.
pub(crate) const CORE_TEXT_BUTTON_BUDGET_WIDTH: f32 = 96.0;

/// Initial frame-0 fallback before the `canvas` bounds probe measures the real
/// container (1200-216 × 660-58, matching `my_lists/layout.rs`).
pub(crate) const FALLBACK_PAGE_WIDTH: f32 = 984.0;
pub(crate) const FALLBACK_PAGE_HEIGHT: f32 = 602.0;

// ---------------------------------------------------------------------------
// Color roles (AppTheme.qml:58-60, 74-77; GPUI rgba uses 0xRRGGBBAA)
// ---------------------------------------------------------------------------

/// `AppTheme.canvasText`
pub(crate) const CANVAS_TEXT_DARK_RGB: u32 = 0xF9_FBFF;
pub(crate) const CANVAS_TEXT_LIGHT_RGB: u32 = 0x20_262B;
/// `AppTheme.canvasSecondary`
pub(crate) const CANVAS_SECONDARY_DARK_RGB: u32 = 0xD4_DCE5;
pub(crate) const CANVAS_SECONDARY_LIGHT_RGB: u32 = 0x4E_5864;
/// `AppTheme.actionSurface` (`#24ffffff` / `#18606a74`)
pub(crate) const ACTION_SURFACE_DARK_RGBA: u32 = 0xFF_FF_FF_24;
pub(crate) const ACTION_SURFACE_LIGHT_RGBA: u32 = 0x60_6A_74_18;
/// `AppTheme.actionHover` (`#38ffffff` / `#29606a74`)
pub(crate) const ACTION_HOVER_DARK_RGBA: u32 = 0xFF_FF_FF_38;
pub(crate) const ACTION_HOVER_LIGHT_RGBA: u32 = 0x60_6A_74_29;
/// `AppTheme.actionPressed` (`#50ffffff` / `#40606a74`)
pub(crate) const ACTION_PRESSED_DARK_RGBA: u32 = 0xFF_FF_FF_50;
pub(crate) const ACTION_PRESSED_LIGHT_RGBA: u32 = 0x60_6A_74_40;
/// `AppTheme.actionBorder` (`#24ffffff` / `#16606a74`)
pub(crate) const ACTION_BORDER_DARK_RGBA: u32 = 0xFF_FF_FF_24;
pub(crate) const ACTION_BORDER_LIGHT_RGBA: u32 = 0x60_6A_74_16;
/// `CoverArt.qml:74` placeholder surface (`#8597a5`) and glyph (`#e0ffffff`).
pub(crate) const PLACEHOLDER_SURFACE_RGB: u32 = 0x85_97A5;
pub(crate) const PLACEHOLDER_GLYPH_RGBA: u32 = 0xFF_FF_FF_E0;

// ---------------------------------------------------------------------------
// Data models & capability guards
// ---------------------------------------------------------------------------

/// Artwork source resolved from the playlist's canonical first track
/// (`ORDER BY pi.position ASC, pi.id ASC LIMIT 1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaylistCoverSource {
    Album(i64),
    Track(i64),
}

/// Core QML action order (`CollectionPage.qml:96-99`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaylistHeaderAction {
    PlayAll,
    Shuffle,
    Download,
    Save,
}

pub(crate) const CORE_ACTION_ORDER: [PlaylistHeaderAction; 4] = [
    PlaylistHeaderAction::PlayAll,
    PlaylistHeaderAction::Shuffle,
    PlaylistHeaderAction::Download,
    PlaylistHeaderAction::Save,
];

/// Saved state for local SQLite playlists. Local playlists already live inside
/// "我的收藏" (`db::list_all_playlists`), and there is no separate bookmark
/// toggle backend yet, so both system and user playlists stay read-only here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaylistSavedState {
    SavedSystemReadOnly,
    SavedLocalReadOnly,
}

impl PlaylistSavedState {
    pub(crate) fn is_filled_heart(self) -> bool {
        true
    }

    pub(crate) fn can_toggle(self) -> bool {
        false
    }

    pub(crate) fn can_delete(self) -> bool {
        false
    }
}

/// Honest action capabilities for the local `PlaylistView` header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PlaylistHeaderCapabilities {
    pub(crate) is_system_playlist: bool,
    pub(crate) can_play_all: bool,
    pub(crate) can_shuffle: bool,
    pub(crate) can_add_to_queue: bool,
    pub(crate) can_download: bool,
    pub(crate) saved_state: PlaylistSavedState,
}

/// Resolved `AppTheme.qml` color roles in GPUI `rgb`/`rgba` formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PlaylistHeaderColors {
    pub(crate) canvas_text_rgb: u32,
    pub(crate) canvas_secondary_rgb: u32,
    pub(crate) action_surface_rgba: u32,
    pub(crate) action_hover_rgba: u32,
    pub(crate) action_pressed_rgba: u32,
    pub(crate) action_border_rgba: u32,
}

/// Complete resolved geometry for `playlistHeader` and the preserved utility row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlaylistHeaderLayout {
    pub(crate) page_width: f32,
    pub(crate) page_height: f32,
    pub(crate) header_x: f32,
    pub(crate) header_y: f32,
    pub(crate) header_width: f32,
    pub(crate) header_height: f32,
    pub(crate) cover_x: f32,
    pub(crate) cover_y: f32,
    pub(crate) cover_size: f32,
    pub(crate) cover_radius: f32,
    pub(crate) meta_x: f32,
    pub(crate) meta_width: f32,
    pub(crate) core_actions_min_width: f32,
    pub(crate) utility_cluster_width: f32,
    pub(crate) sort_dropdown_width: f32,
    /// `true` when the container is too narrow for cover + gap + 4 core QML
    /// buttons side by side, switching to a non-clipping vertical stack.
    pub(crate) stacked: bool,
    /// `true` when preserved Meliora utility controls (add-to-queue + sort
    /// direction + sort dropdown) fit right-aligned on the bottom action row
    /// with at least [`UTILITY_MIN_GAP_FROM_CORE`] clearance.
    pub(crate) utility_inline: bool,
    pub(crate) list_top_gap: f32,
}

// ---------------------------------------------------------------------------
// Core formulas
// ---------------------------------------------------------------------------

#[inline]
fn finite_non_negative(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

/// Selects the canonical first-track artwork source, preferring album artwork
/// and falling back to track-embedded artwork (`ManagedImageKey::Album/Track`).
pub(crate) fn select_first_track_cover(
    cover_album_id: Option<i64>,
    cover_track_id: Option<i64>,
) -> Option<PlaylistCoverSource> {
    cover_album_id
        .filter(|id| *id > 0)
        .map(PlaylistCoverSource::Album)
        .or_else(|| {
            cover_track_id
                .filter(|id| *id > 0)
                .map(PlaylistCoverSource::Track)
        })
}

/// Resolves truthful capabilities for a local SQLite playlist header.
pub(crate) fn resolve_header_capabilities(
    is_system_playlist: bool,
    track_count: usize,
) -> PlaylistHeaderCapabilities {
    let has_tracks = track_count > 0;
    PlaylistHeaderCapabilities {
        is_system_playlist,
        can_play_all: has_tracks,
        can_shuffle: has_tracks,
        can_add_to_queue: has_tracks,
        can_download: false,
        saved_state: if is_system_playlist {
            PlaylistSavedState::SavedSystemReadOnly
        } else {
            PlaylistSavedState::SavedLocalReadOnly
        },
    }
}

/// Maps dark/light mode to the exact `AppTheme.qml` roles used by `CollectionPage`.
pub(crate) fn header_color_roles(is_dark: bool) -> PlaylistHeaderColors {
    if is_dark {
        PlaylistHeaderColors {
            canvas_text_rgb: CANVAS_TEXT_DARK_RGB,
            canvas_secondary_rgb: CANVAS_SECONDARY_DARK_RGB,
            action_surface_rgba: ACTION_SURFACE_DARK_RGBA,
            action_hover_rgba: ACTION_HOVER_DARK_RGBA,
            action_pressed_rgba: ACTION_PRESSED_DARK_RGBA,
            action_border_rgba: ACTION_BORDER_DARK_RGBA,
        }
    } else {
        PlaylistHeaderColors {
            canvas_text_rgb: CANVAS_TEXT_LIGHT_RGB,
            canvas_secondary_rgb: CANVAS_SECONDARY_LIGHT_RGB,
            action_surface_rgba: ACTION_SURFACE_LIGHT_RGBA,
            action_hover_rgba: ACTION_HOVER_LIGHT_RGBA,
            action_pressed_rgba: ACTION_PRESSED_LIGHT_RGBA,
            action_border_rgba: ACTION_BORDER_LIGHT_RGBA,
        }
    }
}

/// `CollectionPage.qml:84`:
/// `Math.min(240, Math.max(160, Math.min(page.width * 0.19, page.height * 0.26)))`.
pub(crate) fn qml_cover_size(page_width: f32, page_height: f32) -> f32 {
    let w = finite_non_negative(page_width);
    let h = finite_non_negative(page_height);
    (w * COVER_WIDTH_RATIO)
        .min(h * COVER_HEIGHT_RATIO)
        .clamp(COVER_MIN_SIZE, COVER_MAX_SIZE)
}

/// Clamps corner radius to half the side length for ultra-narrow covers.
pub(crate) fn cover_corner_radius(cover_size: f32) -> f32 {
    let s = finite_non_negative(cover_size);
    COVER_CORNER_RADIUS.min(s * 0.5)
}

/// Reuses `CoverArt.qml:75` placeholder glyph sizing (`min(30, side * 0.5)`).
pub(crate) fn cover_placeholder_glyph_size(cover_size: f32) -> f32 {
    grid_geo::placeholder_glyph_size(cover_size)
}

/// `CollectionPage.qml:83` (`artworkTier: "Large"`) + `AppTheme.qml:31-34`.
/// Independent of window resize so resizing never churns the `ManagedImage` cache key.
pub(crate) fn large_artwork_pixels(device_pixel_ratio: f32) -> u32 {
    let dpr = if device_pixel_ratio.is_finite() {
        device_pixel_ratio.max(1.0)
    } else {
        1.0
    };
    (COVER_LARGE_TIER_PX * dpr).ceil().min(COVER_MAX_SOURCE_PX) as u32
}

/// `RoundIconButton.qml:15`: `diameter * 0.52`.
pub(crate) fn round_button_glyph_size(diameter: f32) -> f32 {
    finite_non_negative(diameter) * ROUND_BUTTON_GLYPH_RATIO
}

/// `UiButton.qml:13`: `Math.max(76, textWidth + (hasIcon ? 48 : 28))`.
pub(crate) fn ui_button_width_estimate(text_width: f32, has_icon: bool) -> f32 {
    let pad = if has_icon {
        48.0
    } else {
        UI_BUTTON_PADDING_X * 2.0
    };
    UI_BUTTON_MIN_WIDTH.max(finite_non_negative(text_width) + pad)
}

/// Minimum width occupied by the 4 core QML controls (`PlayAll`, `Shuffle`,
/// `Download`, `Save`) with `spacing: 14`.
pub(crate) fn core_actions_min_width() -> f32 {
    2.0 * CORE_TEXT_BUTTON_BUDGET_WIDTH + 2.0 * ROUND_BUTTON_DIAMETER + 3.0 * ACTIONS_GAP
}

/// Worst-case width of preserved Meliora utility controls (`AddToQueue`,
/// `SortDirection`, `SortDropdown`). Using the worst-case width keeps header
/// height stable when toggling between custom and sorted modes.
pub(crate) fn utility_cluster_width() -> f32 {
    UTILITY_ADD_TO_QUEUE_WIDTH
        + UTILITY_ROW_GAP
        + UTILITY_SORT_DIR_WIDTH
        + UTILITY_ROW_GAP
        + SORT_DROPDOWN_WIDTH
}

/// Matches `AppShell.qml:1993` (`String(detail.playCount || "")`): hides the
/// play-count line when data is absent (`None`) or zero (`Some(0)`).
pub(crate) fn format_play_count_value(play_count: Option<u64>) -> Option<String> {
    play_count.filter(|count| *count > 0).map(|n| n.to_string())
}

/// Computes exact `CollectionPage.qml` `playlistHeader` geometry plus safe
/// narrow-window fallback so core buttons and preserved sort/queue controls
/// never overlap or clip at any viewport size.
pub(crate) fn compute_playlist_header_layout(
    page_width: f32,
    page_height: f32,
) -> PlaylistHeaderLayout {
    let page_w = finite_non_negative(page_width);
    let page_h = finite_non_negative(page_height);
    let raw_cover = qml_cover_size(page_w, page_h);
    let header_x = HEADER_X.min(page_w * 0.5);
    let header_width = (page_w - header_x * 2.0).max(0.0);
    let core_min = core_actions_min_width();
    let utility_w = utility_cluster_width();
    let stacked = header_width < raw_cover + COVER_TO_CONTENT_GAP + core_min;

    if stacked {
        let cover_size = raw_cover.min(header_width);
        let sort_dropdown_width = SORT_DROPDOWN_WIDTH.min(header_width);
        PlaylistHeaderLayout {
            page_width: page_w,
            page_height: page_h,
            header_x,
            header_y: HEADER_Y,
            header_width,
            header_height: cover_size + HEADER_VERTICAL_PADDING,
            cover_x: 0.0,
            cover_y: COVER_Y,
            cover_size,
            cover_radius: cover_corner_radius(cover_size),
            meta_x: 0.0,
            meta_width: header_width,
            core_actions_min_width: core_min,
            utility_cluster_width: utility_w,
            sort_dropdown_width,
            stacked: true,
            utility_inline: false,
            list_top_gap: LIST_TOP_GAP_BELOW_UTILITY,
        }
    } else {
        let cover_size = raw_cover;
        let meta_x = cover_size + COVER_TO_CONTENT_GAP;
        let meta_width = (header_width - meta_x).max(0.0);
        let utility_inline = meta_width >= core_min + UTILITY_MIN_GAP_FROM_CORE + utility_w;
        PlaylistHeaderLayout {
            page_width: page_w,
            page_height: page_h,
            header_x,
            header_y: HEADER_Y,
            header_width,
            header_height: cover_size + HEADER_VERTICAL_PADDING,
            cover_x: 0.0,
            cover_y: COVER_Y,
            cover_size,
            cover_radius: cover_corner_radius(cover_size),
            meta_x,
            meta_width,
            core_actions_min_width: core_min,
            utility_cluster_width: utility_w,
            sort_dropdown_width: SORT_DROPDOWN_WIDTH,
            stacked: false,
            utility_inline,
            list_top_gap: if utility_inline {
                LIST_TOP_GAP
            } else {
                LIST_TOP_GAP_BELOW_UTILITY
            },
        }
    }
}

/// Evaluates a unit cubic Bezier curve `B(t)` at parameter `progress` in `[0, 1]`
/// by bisecting `B_x(u) = progress` (`RoundIconButton.qml:48-50`).
pub(crate) fn cubic_bezier_y(progress: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let x = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        1.0
    };
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let bez = |u: f32, p1: f32, p2: f32| -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
    };
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if bez(mid, x1, x2) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bez(0.5 * (lo + hi), y1, y2)
}

/// Advances `RoundIconButton.qml` scale animation (`120ms`, Bezier `[0.23, 1, 0.32, 1]`).
pub(crate) fn interpolate_round_button_scale(
    from: f32,
    to: f32,
    elapsed_ms: f32,
    duration_ms: f32,
) -> (f32, bool) {
    if !from.is_finite()
        || !to.is_finite()
        || !elapsed_ms.is_finite()
        || !duration_ms.is_finite()
        || duration_ms <= 0.0
        || elapsed_ms >= duration_ms
    {
        return (to, true);
    }
    let progress = (elapsed_ms.max(0.0) / duration_ms).clamp(0.0, 1.0);
    let eased = cubic_bezier_y(
        progress,
        ROUND_BUTTON_SCALE_BEZIER[0],
        ROUND_BUTTON_SCALE_BEZIER[1],
        ROUND_BUTTON_SCALE_BEZIER[2],
        ROUND_BUTTON_SCALE_BEZIER[3],
    );
    let next = from + (to - from) * eased;
    if progress >= 1.0 || (next - to).abs() <= 0.0005 {
        (to, true)
    } else {
        (next, false)
    }
}

/// Reuses `AppTheme.duration(baseMs)` from `listenfree_grid_geometry`.
pub(crate) fn effective_duration_ms(base_ms: f32, motion_enabled: bool, bright_style: bool) -> u64 {
    grid_geo::effective_duration_ms(base_ms, motion_enabled, bright_style)
}

/// Evaluates `UiButton.qml:21` press scale curve (`100ms OutCubic`).
pub(crate) fn interpolate_ui_button_scale(
    from: f32,
    to: f32,
    elapsed_ms: f32,
    duration_ms: f32,
) -> (f32, bool) {
    if !from.is_finite()
        || !to.is_finite()
        || !elapsed_ms.is_finite()
        || !duration_ms.is_finite()
        || duration_ms <= 0.0
        || elapsed_ms >= duration_ms
    {
        return (to, true);
    }
    let progress = (elapsed_ms.max(0.0) / duration_ms).clamp(0.0, 1.0);
    let eased = grid_geo::ease_out_cubic(progress);
    let next = from + (to - from) * eased;
    if progress >= 1.0 || (next - to).abs() <= 0.0005 {
        (to, true)
    } else {
        (next, false)
    }
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() <= 0.01
    }

    #[test]
    fn qml_cover_and_header_geometry_match_required_viewports() {
        // 800x600: min(152, 156) -> clamped to 160; header=736x200; meta=556 (< 634 -> utility below)
        let l800 = compute_playlist_header_layout(800.0, 600.0);
        assert!(approx_eq(l800.header_x, 32.0));
        assert!(approx_eq(l800.header_y, 20.0));
        assert!(approx_eq(l800.header_width, 736.0));
        assert!(approx_eq(l800.cover_size, 160.0));
        assert!(approx_eq(l800.cover_radius, 16.0));
        assert!(approx_eq(l800.header_height, 200.0));
        assert!(approx_eq(l800.meta_x, 180.0));
        assert!(approx_eq(l800.meta_width, 556.0));
        assert!(!l800.stacked);
        assert!(!l800.utility_inline);
        assert!(approx_eq(l800.list_top_gap, LIST_TOP_GAP_BELOW_UTILITY));

        // 1000x660: min(190, 171.6) = 171.6; header=936x211.6; meta=744.4 (>= 634 -> inline)
        let l1000 = compute_playlist_header_layout(1000.0, 660.0);
        assert!(approx_eq(l1000.header_width, 936.0));
        assert!(approx_eq(l1000.cover_size, 171.6));
        assert!(approx_eq(l1000.header_height, 211.6));
        assert!(approx_eq(l1000.meta_x, 191.6));
        assert!(approx_eq(l1000.meta_width, 744.4));
        assert!(!l1000.stacked);
        assert!(l1000.utility_inline);
        assert!(approx_eq(l1000.list_top_gap, 22.0));
        // Core buttons and utility cluster never overlap when inline.
        assert!(
            l1000.core_actions_min_width + UTILITY_MIN_GAP_FROM_CORE + l1000.utility_cluster_width
                <= l1000.meta_width
        );

        // 2560x1600: min(486.4, 416) -> clamped to 240; header=2496x280; meta=2236
        let l2560 = compute_playlist_header_layout(2560.0, 1600.0);
        assert!(approx_eq(l2560.header_width, 2496.0));
        assert!(approx_eq(l2560.cover_size, 240.0));
        assert!(approx_eq(l2560.cover_radius, 16.0));
        assert!(approx_eq(l2560.header_height, 280.0));
        assert!(approx_eq(l2560.meta_x, 260.0));
        assert!(approx_eq(l2560.meta_width, 2236.0));
        assert!(!l2560.stacked);
        assert!(l2560.utility_inline);
    }

    #[test]
    fn sidebar_deducted_and_extreme_narrow_viewports_never_overlap_or_panic() {
        // 1000x660 window minus 216px sidebar = 784x602 content page.
        let l784 = compute_playlist_header_layout(784.0, 602.0);
        assert!(!l784.stacked);
        assert!(!l784.utility_inline);
        assert!(l784.meta_width >= l784.core_actions_min_width);

        // 800x600 window minus 216px sidebar = 584x600 content page.
        let l584 = compute_playlist_header_layout(584.0, 600.0);
        assert!(!l584.stacked);
        assert!(!l584.utility_inline);
        assert!(l584.meta_width >= l584.core_actions_min_width);

        // Narrow window triggers vertical stacking without shrinking below cover cap.
        let l360 = compute_playlist_header_layout(360.0, 480.0);
        assert!(l360.stacked);
        assert!(!l360.utility_inline);
        assert!(approx_eq(l360.header_width, 296.0));
        assert!(approx_eq(l360.cover_size, 160.0));
        assert!(approx_eq(l360.sort_dropdown_width, 220.0));

        // Ultra-narrow clamps cover, padding, and dropdown width safely.
        let l100 = compute_playlist_header_layout(100.0, 100.0);
        assert!(l100.stacked);
        assert!(approx_eq(l100.header_x, 32.0));
        assert!(approx_eq(l100.header_width, 36.0));
        assert!(approx_eq(l100.cover_size, 36.0));
        assert!(approx_eq(l100.cover_radius, 16.0));
        assert!(approx_eq(l100.sort_dropdown_width, 36.0));

        let l20 = compute_playlist_header_layout(20.0, 20.0);
        assert!(l20.stacked);
        assert!(approx_eq(l20.header_x, 10.0));
        assert!(approx_eq(l20.header_width, 0.0));
        assert!(approx_eq(l20.cover_size, 0.0));
        assert!(approx_eq(l20.cover_radius, 0.0));
        assert!(approx_eq(l20.sort_dropdown_width, 0.0));

        // Degenerate values never produce NaN, negative sizes, or panics.
        for (w, h) in [
            (0.0, 0.0),
            (-50.0, 600.0),
            (f32::NAN, 600.0),
            (1000.0, f32::INFINITY),
            (f32::NEG_INFINITY, f32::NAN),
        ] {
            let l = compute_playlist_header_layout(w, h);
            assert!(l.header_width >= 0.0 && l.header_width.is_finite());
            assert!(l.cover_size >= 0.0 && l.cover_size.is_finite());
            assert!(l.meta_width >= 0.0 && l.meta_width.is_finite());
            assert!(l.sort_dropdown_width >= 0.0 && l.sort_dropdown_width.is_finite());
            if l.utility_inline {
                assert!(!l.stacked);
                assert!(
                    l.core_actions_min_width + UTILITY_MIN_GAP_FROM_CORE + l.utility_cluster_width
                        <= l.meta_width
                );
            }
        }
    }

    #[test]
    fn title_block_always_clears_bottom_action_row() {
        for (w, h) in [(800.0, 600.0), (1000.0, 660.0), (2560.0, 1600.0)] {
            let l = compute_playlist_header_layout(w, h);
            let title_bottom_with_play_count = TITLE_BLOCK_Y
                + TITLE_LINE_HEIGHT
                + TITLE_BLOCK_GAP
                + SUBTITLE_LINE_HEIGHT
                + TITLE_BLOCK_GAP
                + PLAY_COUNT_LINE_HEIGHT;
            let action_row_top = l.header_height - ACTIONS_BOTTOM_MARGIN - UI_BUTTON_HEIGHT;
            assert!(
                title_bottom_with_play_count < action_row_top,
                "title block ({title_bottom_with_play_count}) overlapped actions ({action_row_top}) at {w}x{h}"
            );
        }
    }

    #[test]
    fn cover_tier_placeholder_and_first_track_fallback_match_qml() {
        assert!(!COVER_SHOW_SHADOW_EFFECTIVE);
        assert_eq!(large_artwork_pixels(1.0), 640);
        assert_eq!(large_artwork_pixels(1.25), 800);
        assert_eq!(large_artwork_pixels(1.5), 960);
        assert_eq!(large_artwork_pixels(2.0), 1280);
        assert_eq!(large_artwork_pixels(4.0), 2400);
        assert_eq!(large_artwork_pixels(f32::NAN), 640);

        assert!(approx_eq(cover_placeholder_glyph_size(240.0), 30.0));
        assert!(approx_eq(cover_placeholder_glyph_size(160.0), 30.0));
        assert!(approx_eq(cover_placeholder_glyph_size(40.0), 20.0));
        assert_eq!(PLACEHOLDER_COLOR_ARGB, 0xFF85_97A5);
        assert_eq!(PLACEHOLDER_GLYPH_COLOR_ARGB, 0xE0FF_FFFF);

        assert_eq!(
            select_first_track_cover(Some(10), Some(20)),
            Some(PlaylistCoverSource::Album(10))
        );
        assert_eq!(
            select_first_track_cover(None, Some(20)),
            Some(PlaylistCoverSource::Track(20))
        );
        assert_eq!(
            select_first_track_cover(Some(0), Some(20)),
            Some(PlaylistCoverSource::Track(20))
        );
        assert_eq!(select_first_track_cover(None, None), None);
        assert_eq!(select_first_track_cover(Some(-1), Some(0)), None);
    }

    #[test]
    fn action_order_capabilities_play_count_and_colors_match_contract() {
        assert_eq!(
            CORE_ACTION_ORDER,
            [
                PlaylistHeaderAction::PlayAll,
                PlaylistHeaderAction::Shuffle,
                PlaylistHeaderAction::Download,
                PlaylistHeaderAction::Save,
            ]
        );

        let empty_sys = resolve_header_capabilities(true, 0);
        assert!(!empty_sys.can_play_all);
        assert!(!empty_sys.can_shuffle);
        assert!(!empty_sys.can_add_to_queue);
        assert!(!empty_sys.can_download);
        assert_eq!(
            empty_sys.saved_state,
            PlaylistSavedState::SavedSystemReadOnly
        );
        assert!(empty_sys.saved_state.is_filled_heart());
        assert!(!empty_sys.saved_state.can_toggle());
        assert!(!empty_sys.saved_state.can_delete());

        let populated_local = resolve_header_capabilities(false, 42);
        assert!(populated_local.can_play_all);
        assert!(populated_local.can_shuffle);
        assert!(populated_local.can_add_to_queue);
        assert!(!populated_local.can_download);
        assert_eq!(
            populated_local.saved_state,
            PlaylistSavedState::SavedLocalReadOnly
        );
        assert!(populated_local.saved_state.is_filled_heart());
        assert!(!populated_local.saved_state.can_toggle());
        assert!(!populated_local.saved_state.can_delete());

        assert_eq!(format_play_count_value(None), None);
        assert_eq!(format_play_count_value(Some(0)), None);
        assert_eq!(format_play_count_value(Some(128)), Some("128".to_string()));

        assert!(approx_eq(round_button_glyph_size(36.0), 18.72));
        assert!(approx_eq(ui_button_width_estimate(20.0, false), 76.0));
        assert!(approx_eq(ui_button_width_estimate(56.0, false), 84.0));
        assert!(approx_eq(ui_button_width_estimate(56.0, true), 104.0));

        let dark = header_color_roles(true);
        assert_eq!(dark.canvas_text_rgb, 0xF9_FBFF);
        assert_eq!(dark.canvas_secondary_rgb, 0xD4_DCE5);
        assert_eq!(dark.action_surface_rgba, 0xFF_FF_FF_24);
        assert_eq!(dark.action_hover_rgba, 0xFF_FF_FF_38);
        assert_eq!(dark.action_pressed_rgba, 0xFF_FF_FF_50);
        assert_eq!(dark.action_border_rgba, 0xFF_FF_FF_24);

        let light = header_color_roles(false);
        assert_eq!(light.canvas_text_rgb, 0x20_262B);
        assert_eq!(light.canvas_secondary_rgb, 0x4E_5864);
        assert_eq!(light.action_surface_rgba, 0x60_6A_74_18);
        assert_eq!(light.action_hover_rgba, 0x60_6A_74_29);
        assert_eq!(light.action_pressed_rgba, 0x60_6A_74_40);
        assert_eq!(light.action_border_rgba, 0x60_6A_74_16);
    }

    #[test]
    fn button_motion_curves_and_duration_scaling_behave_cleanly() {
        assert_eq!(effective_duration_ms(120.0, false, false), 0);
        assert_eq!(effective_duration_ms(120.0, true, false), 120);
        assert_eq!(effective_duration_ms(120.0, true, true), 86);

        let (mid_round, done_round) =
            interpolate_round_button_scale(1.0, ROUND_BUTTON_HOVER_SCALE, 60.0, 120.0);
        assert!(!done_round);
        assert!(mid_round > 1.0 && mid_round < ROUND_BUTTON_HOVER_SCALE);
        // [0.23, 1, 0.32, 1] independently sampled in Python:
        // 0.2 -> 0.681869, 0.5 -> 0.965983, 0.8 -> 0.998753.
        assert!((cubic_bezier_y(0.2, 0.23, 1.0, 0.32, 1.0) - 0.681_869).abs() <= 0.000_05);
        assert!((cubic_bezier_y(0.5, 0.23, 1.0, 0.32, 1.0) - 0.965_983).abs() <= 0.000_05);
        assert!((cubic_bezier_y(0.8, 0.23, 1.0, 0.32, 1.0) - 0.998_753).abs() <= 0.000_05);
        assert!((mid_round - 1.0) / (ROUND_BUTTON_HOVER_SCALE - 1.0) > 0.96);

        let (end_round, finished_round) =
            interpolate_round_button_scale(1.0, ROUND_BUTTON_PRESSED_SCALE, 120.0, 120.0);
        assert!(finished_round);
        assert_eq!(end_round, ROUND_BUTTON_PRESSED_SCALE);

        let (mid_ui, done_ui) =
            interpolate_ui_button_scale(1.0, UI_BUTTON_PRESSED_SCALE, 50.0, 100.0);
        assert!(!done_ui);
        assert!((mid_ui - 0.97375).abs() <= 0.001);
        let (end_ui, finished_ui) =
            interpolate_ui_button_scale(1.0, UI_BUTTON_PRESSED_SCALE, 100.0, 100.0);
        assert!(finished_ui);
        assert_eq!(end_ui, UI_BUTTON_PRESSED_SCALE);
    }
}
