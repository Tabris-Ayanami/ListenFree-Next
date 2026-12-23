//! Pure layout, collapse math, artwork-tier, capability, color-role, wheel,
//! and interaction-motion helpers for the ListenFree-style `ArtistDetailView`
//! sticky hero header (`artistStickyHeader`).
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/CollectionPage.qml` (lines 43-49, 175-300)
//! - `music_player_desktop/AppShell.qml` (lines 150-157, 791-805, 1960-2003)
//! - `music_player_desktop/components/ArtistBackdrop.qml` (line 72)
//! - `music_player_desktop/components/CoverArt.qml` (lines 60-76)
//! - `music_player_desktop/components/RoundIconButton.qml` (lines 14-15, 35-64, 123)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 80-86)
//! - `music_player_desktop/shaders/artist-list-mask.frag` (lines 1-14)
//!
//! Reuses shared placeholder color/glyph sizing, content-width calculation,
//! display-name fallback, and `RoundIconButton` easing/scaling directly from
//! [`crate::ui::library::artist_view::listenfree_grid_geometry`] and
//! [`crate::ui::library::playlist_view::layout`]. Kept free of `gpui`,
//! `meliora_*`, and `cntp_i18n` imports so it can be compiled and tested
//! standalone via `rustc --edition=2024 --test -D warnings`.

use crate::ui::library::artist_view::listenfree_grid_geometry as grid_geo;
use crate::ui::library::playlist_view::layout as header_layout;

// ---------------------------------------------------------------------------
// QML layout constants (CollectionPage.qml, CoverArt.qml, RoundIconButton.qml)
// ---------------------------------------------------------------------------

/// `artistPage.compactHeight: 122` (`CollectionPage.qml:183`).
pub(crate) const COMPACT_HEIGHT: f32 = 122.0;
/// `Math.min(320, Math.max(240, height * .42))` (`CollectionPage.qml:47`).
pub(crate) const EXPANDED_HEIGHT_MIN: f32 = 240.0;
pub(crate) const EXPANDED_HEIGHT_MAX: f32 = 320.0;
pub(crate) const EXPANDED_HEIGHT_RATIO: f32 = 0.42;
/// `property real artistImageAspect: 1.6` (`CollectionPage.qml:44`).
pub(crate) const DEFAULT_ARTIST_IMAGE_ASPECT: f32 = 1.6;
/// `Math.max(.1, artistImageAspect)` (`CollectionPage.qml:46`).
pub(crate) const MIN_ARTIST_IMAGE_ASPECT: f32 = 0.1;

/// `artistDefaultCover` placement & sizing (`CollectionPage.qml:254-257`).
pub(crate) const DEFAULT_COVER_Y: f32 = 70.0;
pub(crate) const DEFAULT_COVER_MAX_SIDE: f32 = 108.0;
pub(crate) const DEFAULT_COVER_HEIGHT_DEDUCTION: f32 = 198.0;
/// Strictly greater than `230` (`artistPage.heroHeight > 230`).
pub(crate) const DEFAULT_COVER_MIN_HERO_HEIGHT: f32 = 230.0;
pub(crate) const DEFAULT_COVER_CORNER_RADIUS: f32 = 16.0;
/// `CoverArt.qml:60`: `width <= 128 ? "Small"` (`AppTheme.qml:32`: `Small: 128`).
pub(crate) const SMALL_ARTWORK_TIER_PX: f32 = 128.0;
pub(crate) const MAX_ARTWORK_SOURCE_PX: f32 = 2400.0;

/// `artistActionLine.height: 64 + 48 * (1 - collapse)` (`CollectionPage.qml:269`).
pub(crate) const ACTION_LINE_COMPACT_HEIGHT: f32 = 64.0;
pub(crate) const ACTION_LINE_HEIGHT_DELTA: f32 = 48.0;

/// `artistPlayButton` (`CollectionPage.qml:272`).
pub(crate) const PLAY_BUTTON_X: f32 = 32.0;
pub(crate) const PLAY_BUTTON_MIN_DIAMETER: f32 = 38.0;
pub(crate) const PLAY_BUTTON_DIAMETER_DELTA: f32 = 16.0;

/// Center title/signature container (`CollectionPage.qml:278`).
pub(crate) const TITLE_MIN_WIDTH: f32 = 140.0;
pub(crate) const TITLE_SIDE_RESERVE: f32 = 220.0;
pub(crate) const TITLE_VERTICAL_PADDING: f32 = 12.0;
/// Ultra-narrow safety clearance so centered title never touches Play/Favorite.
pub(crate) const TITLE_MIN_BUTTON_CLEARANCE: f32 = 12.0;

/// `artistSignature` (`CollectionPage.qml:282`).
pub(crate) const SIGNATURE_MAX_WIDTH: f32 = 360.0;
pub(crate) const SIGNATURE_MIN_HEIGHT: f32 = 38.0;
pub(crate) const SIGNATURE_HEIGHT_DELTA: f32 = 36.0;

/// `artistNameFallback` (`CollectionPage.qml:290`).
pub(crate) const TITLE_MIN_FONT_SIZE: f32 = 21.0;
pub(crate) const TITLE_FONT_SIZE_DELTA: f32 = 15.0;
/// Extra vertical breathing room for CJK glyphs inside the single-line elided box.
pub(crate) const TITLE_LINE_HEIGHT_RATIO: f32 = 1.25;

/// Right action row & `artistFavoriteButton` (`CollectionPage.qml:294-295`).
pub(crate) const FAVORITE_BUTTON_DIAMETER: f32 = 34.0;
pub(crate) const RIGHT_ACTIONS_MARGIN: f32 = 24.0;
#[allow(dead_code)]
pub(crate) const RIGHT_ACTIONS_GAP: f32 = 10.0;

/// `ShaderEffect.fadeWidth: 28 / Math.max(1, artistScroll.height)` (`CollectionPage.qml:199`).
pub(crate) const LIST_MASK_FADE_WIDTH_PX: f32 = 28.0;

/// Initial frame-0 fallback before `canvas` measures the real view container
/// (matching `playlist_view/layout.rs`: `1200 - 216` × `660 - 58`).
pub(crate) const FALLBACK_PAGE_WIDTH: f32 = 984.0;
pub(crate) const FALLBACK_PAGE_HEIGHT: f32 = 602.0;

/// Minimum pixel movement before committing a wheel offset update (`scrollbar.rs:678`).
pub(crate) const WHEEL_EPSILON_PX: f32 = 0.1;

// ---------------------------------------------------------------------------
// Literal QML color roles (ArtistBackdrop.qml:72, CollectionPage.qml:273/290/295,
// RoundIconButton.qml:35/38/63, CoverArt.qml:74-75)
// ---------------------------------------------------------------------------

/// `ArtistBackdrop.qml:72` base backdrop color (`#253a35`).
pub(crate) const HERO_BACKDROP_BASE_RGB: u32 = 0x25_3A35;
/// Subtle darker vertical floor keeping the dark hero readable over scrolled content.
pub(crate) const HERO_BACKDROP_BOTTOM_RGB: u32 = 0x1D_2E2A;
/// Hairline bottom divider shown once the sticky hero begins collapsing (`#1fffffff`).
pub(crate) const HERO_BOTTOM_DIVIDER_RGBA: u32 = 0xFF_FF_FF_1F;

/// `artistPlayButton` surface (`#f1f5f1`) & glyph (`#263e34`).
pub(crate) const PLAY_SURFACE_RGB: u32 = 0xF1_F5F1;
pub(crate) const PLAY_GLYPH_RGB: u32 = 0x26_3E34;
/// `artistNameFallback` color (`"white"`).
pub(crate) const TITLE_COLOR_RGB: u32 = 0xFF_FFFF;

/// `artistFavoriteButton` (`darkMode: true, prominent: false`).
pub(crate) const FAVORITE_SURFACE_RGBA: u32 = 0xFF_FF_FF_18;
pub(crate) const FAVORITE_BORDER_RGBA: u32 = 0xFF_FF_FF_15;
pub(crate) const FAVORITE_GLYPH_RGB: u32 = 0xEE_F2F5;

/// Re-exported `CoverArt.qml:74-75` placeholder tokens.
pub(crate) const PLACEHOLDER_SURFACE_RGB: u32 = header_layout::PLACEHOLDER_SURFACE_RGB;
pub(crate) const PLACEHOLDER_GLYPH_RGBA: u32 = header_layout::PLACEHOLDER_GLYPH_RGBA;

/// Re-exported `RoundIconButton.qml` motion/opacity tokens.
pub(crate) const ROUND_BUTTON_DISABLED_OPACITY: f32 = header_layout::ROUND_BUTTON_DISABLED_OPACITY;
pub(crate) const ROUND_BUTTON_HOVER_SCALE: f32 = header_layout::ROUND_BUTTON_HOVER_SCALE;
pub(crate) const ROUND_BUTTON_PRESSED_SCALE: f32 = header_layout::ROUND_BUTTON_PRESSED_SCALE;
pub(crate) const ROUND_BUTTON_SCALE_DURATION_MS: f32 =
    header_layout::ROUND_BUTTON_SCALE_DURATION_MS;

/// Re-exported shell dimension constants for layout calculations & tests.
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

/// Input snapshot for [`compute_artist_hero_layout`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ArtistHeroInput {
    pub(crate) page_width: f32,
    pub(crate) page_height: f32,
    /// Non-negative downward scroll distance in logical pixels (`0.0` at top).
    pub(crate) scroll_offset: f32,
    /// `true` only when a real artist portrait backdrop has loaded.
    pub(crate) artist_artwork_ready: bool,
    /// Aspect ratio (`width / height`) of the loaded artist portrait; ignored
    /// when `artist_artwork_ready` is `false`.
    pub(crate) artist_image_aspect: f32,
    /// `true` only when a real artist signature image has loaded.
    pub(crate) signature_ready: bool,
}

/// Fallback artwork identifiers resolved from the canonical first artist track
/// (`AppShell.qml:154-157`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ArtistHeroArtworkSource {
    pub(crate) album_id: Option<i64>,
    pub(crate) track_id: Option<i64>,
}

/// Honest feature availability flags for the artist sticky hero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ArtistHeroCapabilities {
    pub(crate) has_available_tracks: bool,
    pub(crate) current_track_in_artist: bool,
    pub(crate) is_playing: bool,
    /// No artist portrait backend exists in Meliora SQLite yet.
    pub(crate) artist_artwork_ready: bool,
    /// No artist signature backend exists in Meliora SQLite yet.
    pub(crate) signature_ready: bool,
    /// No artist favorites table/backend exists in Meliora SQLite yet.
    pub(crate) favorite_supported: bool,
    pub(crate) can_favorite: bool,
}

/// Concrete click behavior for `artistPlayButton`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ArtistPlayButtonAction {
    ReplaceQueueAndPlay,
    TogglePlayPause,
    Disabled,
}

/// Equivalent uniform parameters for `shaders/artist-list-mask.frag`
/// (`CollectionPage.qml:198-199`), preserved for parity checks even while
/// GPUI lacks a custom per-container `ShaderEffect` layer mask.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ArtistHeroMaskParams {
    pub(crate) fade_top: f32,
    pub(crate) fade_width: f32,
}

/// Complete resolved geometry for `artistStickyHeader`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ArtistHeroLayout {
    pub(crate) page_width: f32,
    pub(crate) page_height: f32,
    pub(crate) scroll_offset: f32,
    pub(crate) expanded_height: f32,
    pub(crate) compact_height: f32,
    pub(crate) hero_height: f32,
    /// `0.0` fully expanded, `1.0` fully collapsed.
    pub(crate) collapse: f32,

    pub(crate) cover_visible: bool,
    pub(crate) cover_x: f32,
    pub(crate) cover_y: f32,
    pub(crate) cover_size: f32,
    pub(crate) cover_radius: f32,
    pub(crate) cover_glyph_size: f32,

    pub(crate) action_line_y: f32,
    pub(crate) action_line_height: f32,

    pub(crate) play_x: f32,
    pub(crate) play_y: f32,
    pub(crate) play_diameter: f32,
    pub(crate) play_glyph_size: f32,

    pub(crate) title_x: f32,
    pub(crate) title_y: f32,
    pub(crate) title_width: f32,
    pub(crate) title_height: f32,
    pub(crate) title_font_size: f32,
    pub(crate) title_line_height: f32,

    pub(crate) signature_visible: bool,
    pub(crate) signature_width: f32,
    pub(crate) signature_height: f32,

    pub(crate) favorite_x: f32,
    pub(crate) favorite_y: f32,
    pub(crate) favorite_diameter: f32,
    pub(crate) favorite_glyph_size: f32,

    /// `true` when `page_width` falls below QML's `360px` centered-title threshold
    /// and ultra-narrow collision protection clamps or hides the center slot.
    pub(crate) is_ultra_narrow: bool,
    pub(crate) bottom_divider_opacity: f32,
    pub(crate) mask_params: ArtistHeroMaskParams,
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

/// Reuses `listenfree_grid_geometry::compute_content_page_width` to deduct
/// sidebar and optional right-hand queue widths from window width.
#[allow(dead_code)]
pub(crate) fn compute_hero_content_width(
    window_width: f32,
    sidebar_width: f32,
    right_queue_width: f32,
) -> f32 {
    grid_geo::compute_content_page_width(window_width, sidebar_width, right_queue_width)
}

/// `CollectionPage.qml:46-47`:
/// `artistArtworkReady ? width / Math.max(0.1, artistImageAspect) : Math.min(320, Math.max(240, height * 0.42))`.
pub(crate) fn expanded_hero_height(
    page_width: f32,
    page_height: f32,
    artist_artwork_ready: bool,
    artist_image_aspect: f32,
) -> f32 {
    let w = finite_non_negative(page_width);
    let h = finite_non_negative(page_height);
    if artist_artwork_ready {
        let aspect = if artist_image_aspect.is_finite() && artist_image_aspect > 0.0 {
            artist_image_aspect.max(MIN_ARTIST_IMAGE_ASPECT)
        } else {
            DEFAULT_ARTIST_IMAGE_ASPECT
        };
        w / aspect
    } else {
        (h * EXPANDED_HEIGHT_RATIO).clamp(EXPANDED_HEIGHT_MIN, EXPANDED_HEIGHT_MAX)
    }
}

/// Converts GPUI's `ScrollHandle::offset().y` (`0.0` at top, negative when scrolled
/// down) into QML's non-negative `scrollOffset`.
pub(crate) fn scroll_offset_from_handle_y(raw_offset_y: f32) -> f32 {
    if raw_offset_y.is_finite() {
        (-raw_offset_y).max(0.0)
    } else {
        0.0
    }
}

/// Applies a logical-pixel scroll wheel delta (`delta_y < 0` scrolls down) to
/// GPUI's `ScrollHandle::offset().y`, clamped within `[-max_scroll, 0.0]`.
pub(crate) fn apply_hero_wheel_delta(current_offset_y: f32, delta_y: f32, max_scroll: f32) -> f32 {
    let current = if current_offset_y.is_finite() {
        current_offset_y
    } else {
        0.0
    };
    let delta = if delta_y.is_finite() { delta_y } else { 0.0 };
    let max_down = finite_non_negative(max_scroll);
    (current + delta).clamp(-max_down, 0.0)
}

/// `CoverArt.qml:60` + `AppTheme.qml:31-34`: default hero cover max side is `108px`,
/// mapping to the `"Small"` tier (`128 * dpr`, capped at `2400`).
pub(crate) fn small_artwork_pixels(device_pixel_ratio: f32) -> u32 {
    let dpr = if device_pixel_ratio.is_finite() {
        device_pixel_ratio.max(1.0)
    } else {
        1.0
    };
    (SMALL_ARTWORK_TIER_PX * dpr)
        .ceil()
        .min(MAX_ARTWORK_SOURCE_PX) as u32
}

/// `CollectionPage.qml:198-199` shader uniforms for `shaders/artist-list-mask.frag`.
pub(crate) fn compute_hero_list_mask(
    hero_height: f32,
    viewport_height: f32,
) -> ArtistHeroMaskParams {
    let denom = finite_non_negative(viewport_height).max(1.0);
    let hero = finite_non_negative(hero_height);
    ArtistHeroMaskParams {
        fade_top: hero / denom,
        fade_width: LIST_MASK_FADE_WIDTH_PX / denom,
    }
}

/// Computes the complete `artistStickyHeader` geometry for a given viewport and
/// scroll state, preserving exact QML equations on normal widths while guarding
/// ultra-narrow panes against button/title overlap or negative/NaN coordinates.
pub(crate) fn compute_artist_hero_layout(input: ArtistHeroInput) -> ArtistHeroLayout {
    let page_width = finite_non_negative(input.page_width);
    let page_height = finite_non_negative(input.page_height);
    let scroll_offset = finite_non_negative(input.scroll_offset);

    let expanded_height = expanded_hero_height(
        page_width,
        page_height,
        input.artist_artwork_ready,
        input.artist_image_aspect,
    );
    let hero_height = expanded_height
        .max(COMPACT_HEIGHT)
        .min((expanded_height - scroll_offset).max(COMPACT_HEIGHT));
    // Keep exact QML semantics when `expanded_height < compact_height` (e.g.
    // real artist visual on an extremely narrow pane): hero stays at 122px
    // and collapse clamps cleanly to 1.0 without dividing by zero/negative.
    let collapse_range = expanded_height - COMPACT_HEIGHT;
    let collapse = if collapse_range <= 0.000_1 {
        1.0
    } else {
        (1.0 - (hero_height - COMPACT_HEIGHT) / collapse_range).clamp(0.0, 1.0)
    };
    let expand_factor = 1.0 - collapse;

    // Default fallback cover (`CollectionPage.qml:252-258`).
    let cover_visible = !input.artist_artwork_ready && hero_height > DEFAULT_COVER_MIN_HERO_HEIGHT;
    let raw_cover_size = if cover_visible {
        (hero_height - DEFAULT_COVER_HEIGHT_DEDUCTION).clamp(0.0, DEFAULT_COVER_MAX_SIDE)
    } else {
        0.0
    };
    let cover_size = if cover_visible && page_width > 0.0 {
        raw_cover_size.min(page_width)
    } else {
        raw_cover_size
    };
    let cover_radius = if cover_visible {
        DEFAULT_COVER_CORNER_RADIUS.min(cover_size * 0.5)
    } else {
        0.0
    };
    let cover_x = ((page_width - cover_size) * 0.5).max(0.0);
    let cover_glyph_size = if cover_visible {
        grid_geo::placeholder_glyph_size(cover_size)
    } else {
        0.0
    };

    // Action line (`CollectionPage.qml:266-298`).
    let action_line_height = ACTION_LINE_COMPACT_HEIGHT + ACTION_LINE_HEIGHT_DELTA * expand_factor;
    let action_line_y = (hero_height - action_line_height).max(0.0);

    let play_diameter = PLAY_BUTTON_MIN_DIAMETER + PLAY_BUTTON_DIAMETER_DELTA * expand_factor;
    let play_y = action_line_y + (action_line_height - play_diameter) * 0.5;
    let play_glyph_size = header_layout::round_button_glyph_size(play_diameter);

    let favorite_diameter = FAVORITE_BUTTON_DIAMETER;
    let favorite_y = action_line_y + (action_line_height - favorite_diameter) * 0.5;
    let favorite_glyph_size = header_layout::round_button_glyph_size(favorite_diameter);

    let qml_title_threshold = TITLE_MIN_WIDTH + TITLE_SIDE_RESERVE;
    let min_buttons_with_clearance = PLAY_BUTTON_X
        + play_diameter
        + TITLE_MIN_BUTTON_CLEARANCE * 2.0
        + favorite_diameter
        + RIGHT_ACTIONS_MARGIN;

    let (play_x, favorite_x, title_x, title_width, is_ultra_narrow) =
        if page_width >= qml_title_threshold {
            // Exact QML formula (`CollectionPage.qml:272, 278, 294`).
            let tw = (page_width - TITLE_SIDE_RESERVE).max(TITLE_MIN_WIDTH);
            let tx = (page_width - tw) * 0.5;
            let fx = page_width - RIGHT_ACTIONS_MARGIN - favorite_diameter;
            (PLAY_BUTTON_X, fx, tx, tw, false)
        } else if page_width >= min_buttons_with_clearance {
            // Ultra-narrow protection: preserve centered artist name while keeping
            // at least `TITLE_MIN_BUTTON_CLEARANCE` from both Play and Favorite.
            let play_right = PLAY_BUTTON_X + play_diameter;
            let fx = page_width - RIGHT_ACTIONS_MARGIN - favorite_diameter;
            let half_room = ((page_width * 0.5) - (play_right + TITLE_MIN_BUTTON_CLEARANCE))
                .min((fx - TITLE_MIN_BUTTON_CLEARANCE) - (page_width * 0.5))
                .max(0.0);
            let tw = (half_room * 2.0).min(TITLE_MIN_WIDTH);
            let tx = (page_width - tw) * 0.5;
            (PLAY_BUTTON_X, fx, tx, tw, true)
        } else {
            // Extreme narrow fallback: keep buttons inside viewport without overlap;
            // hide center title slot instead of painting text over icons.
            let min_pair = play_diameter + favorite_diameter;
            let gap = (page_width - min_pair).max(0.0);
            let side_pad = (gap * 0.5).min(PLAY_BUTTON_X.min(RIGHT_ACTIONS_MARGIN));
            let px = side_pad.min((page_width - play_diameter).max(0.0));
            let fx = (page_width - side_pad - favorite_diameter)
                .max(px + play_diameter)
                .min((page_width - favorite_diameter).max(0.0));
            (px, fx, page_width * 0.5, 0.0, true)
        };

    let title_height = (action_line_height - TITLE_VERTICAL_PADDING).max(0.0);
    let title_y = action_line_y + (action_line_height - title_height) * 0.5;
    let title_font_size = TITLE_MIN_FONT_SIZE + TITLE_FONT_SIZE_DELTA * expand_factor;
    let title_line_height = title_font_size * TITLE_LINE_HEIGHT_RATIO;

    let signature_visible = input.signature_ready && title_width > 0.0;
    let signature_width = title_width.min(SIGNATURE_MAX_WIDTH);
    let signature_height = SIGNATURE_MIN_HEIGHT + SIGNATURE_HEIGHT_DELTA * expand_factor;

    // Subtle hairline separator fades in quickly as scrolling starts so the sticky
    // header cleanly separates from scrolled content underneath without shifting height.
    let bottom_divider_opacity = ((collapse - 0.01) / 0.24).clamp(0.0, 1.0);
    let mask_params = compute_hero_list_mask(hero_height, page_height);

    ArtistHeroLayout {
        page_width,
        page_height,
        scroll_offset,
        expanded_height,
        compact_height: COMPACT_HEIGHT,
        hero_height,
        collapse,
        cover_visible,
        cover_x,
        cover_y: DEFAULT_COVER_Y,
        cover_size,
        cover_radius,
        cover_glyph_size,
        action_line_y,
        action_line_height,
        play_x,
        play_y,
        play_diameter,
        play_glyph_size,
        title_x,
        title_y,
        title_width,
        title_height,
        title_font_size,
        title_line_height,
        signature_visible,
        signature_width,
        signature_height,
        favorite_x,
        favorite_y,
        favorite_diameter,
        favorite_glyph_size,
        is_ultra_narrow,
        bottom_divider_opacity,
        mask_params,
    }
}

/// Resolves honest capabilities for the current local `ArtistDetailView`.
pub(crate) fn resolve_artist_hero_capabilities(
    has_available_tracks: bool,
    current_track_in_artist: bool,
    is_playing: bool,
) -> ArtistHeroCapabilities {
    ArtistHeroCapabilities {
        has_available_tracks,
        current_track_in_artist,
        is_playing,
        artist_artwork_ready: false,
        signature_ready: false,
        favorite_supported: false,
        can_favorite: false,
    }
}

/// Determines the exact click behavior and icon state for `artistPlayButton`.
pub(crate) fn resolve_play_button_action(caps: ArtistHeroCapabilities) -> ArtistPlayButtonAction {
    if !caps.has_available_tracks {
        ArtistPlayButtonAction::Disabled
    } else if caps.current_track_in_artist {
        ArtistPlayButtonAction::TogglePlayPause
    } else {
        ArtistPlayButtonAction::ReplaceQueueAndPlay
    }
}

/// Resolves the fallback cover source from the canonical first track in
/// `all_tracks` (`AppShell.qml:154-157`).
pub(crate) fn select_artist_fallback_cover(
    first_track_album_id: Option<i64>,
    first_track_id: Option<i64>,
) -> Option<ArtistHeroArtworkSource> {
    if first_track_album_id.is_none() && first_track_id.is_none() {
        None
    } else {
        Some(ArtistHeroArtworkSource {
            album_id: first_track_album_id,
            track_id: first_track_id,
        })
    }
}

/// Returns empty string before the initial async DB load settles (avoiding a
/// flash of "未知艺术家"); once loaded, reuses `grid_geo::display_artist_name`.
pub(crate) fn resolve_artist_display_name<'a>(loaded: bool, raw_name: Option<&'a str>) -> &'a str {
    if !loaded {
        ""
    } else {
        let trimmed = raw_name.map(str::trim).filter(|name| !name.is_empty());
        grid_geo::display_artist_name(trimmed)
    }
}

/// Reuses `playlist_view::layout::interpolate_round_button_scale` (`120ms`,
/// Bezier `[0.23, 1, 0.32, 1]`).
pub(crate) fn interpolate_round_button_scale(
    from: f32,
    to: f32,
    elapsed_ms: f32,
    duration_ms: f32,
) -> (f32, bool) {
    header_layout::interpolate_round_button_scale(from, to, elapsed_ms, duration_ms)
}

/// Reuses `AppTheme.duration(baseMs)` via `playlist_view::layout`.
#[allow(dead_code)]
pub(crate) fn effective_duration_ms(base_ms: f32, motion_enabled: bool, bright_style: bool) -> u64 {
    header_layout::effective_duration_ms(base_ms, motion_enabled, bright_style)
}

// ---------------------------------------------------------------------------
// Standalone unit tests (rustc --edition=2024 --test -D warnings)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) {
        assert!(
            (a - b).abs() <= 0.01,
            "expected {a} ≈ {b} (diff = {})",
            (a - b).abs()
        );
    }

    fn default_input(width: f32, height: f32, scroll_offset: f32) -> ArtistHeroInput {
        ArtistHeroInput {
            page_width: width,
            page_height: height,
            scroll_offset,
            artist_artwork_ready: false,
            artist_image_aspect: DEFAULT_ARTIST_IMAGE_ASPECT,
            signature_ready: false,
        }
    }

    #[test]
    fn required_viewports_and_shell_deductions_match_qml_formulas() {
        // 800×600 full page -> expanded = 600 * 0.42 = 252
        let m800 = compute_artist_hero_layout(default_input(800.0, 600.0, 0.0));
        approx(m800.expanded_height, 252.0);
        approx(m800.hero_height, 252.0);
        approx(m800.collapse, 0.0);
        assert!(m800.cover_visible);
        approx(m800.cover_y, 70.0);
        approx(m800.cover_size, 54.0);
        approx(m800.cover_radius, 16.0);
        approx(m800.cover_x, (800.0 - 54.0) * 0.5);
        approx(m800.action_line_height, 112.0);
        approx(m800.play_x, 32.0);
        approx(m800.play_diameter, 54.0);
        approx(m800.title_width, 580.0);
        approx(m800.title_x, 110.0);
        approx(m800.title_font_size, 36.0);
        approx(m800.favorite_diameter, 34.0);
        approx(m800.favorite_x, 800.0 - 24.0 - 34.0);
        assert!(!m800.is_ultra_narrow);
        assert!(m800.cover_y + m800.cover_size < m800.action_line_y);

        // 1000×660 full page -> expanded = 660 * 0.42 = 277.2
        let m1000 = compute_artist_hero_layout(default_input(1000.0, 660.0, 0.0));
        approx(m1000.expanded_height, 277.2);
        assert!(m1000.cover_visible);
        approx(m1000.cover_size, 79.2);
        approx(m1000.cover_radius, 16.0);
        assert!(m1000.cover_y + m1000.cover_size < m1000.action_line_y);

        // 2560×1600 full page -> expanded = min(320, 1600 * 0.42) = 320
        let m2560 = compute_artist_hero_layout(default_input(2560.0, 1600.0, 0.0));
        approx(m2560.expanded_height, 320.0);
        approx(m2560.cover_size, 108.0);
        approx(m2560.cover_radius, 16.0);
        assert!(m2560.cover_y + m2560.cover_size + 16.0 < m2560.action_line_y);

        // Sidebar & queue deductions across required viewports
        let cases = [
            (800.0, 600.0, SIDEBAR_EXPANDED_WIDTH, 0.0, false),
            (800.0, 600.0, SIDEBAR_COLLAPSED_WIDTH, 0.0, false),
            (
                800.0,
                600.0,
                SIDEBAR_EXPANDED_WIDTH,
                QUEUE_RUST_DEFAULT_WIDTH,
                true,
            ),
            (
                800.0,
                600.0,
                SIDEBAR_EXPANDED_WIDTH,
                QUEUE_REGULAR_WIDTH,
                true,
            ),
            (
                1000.0,
                660.0,
                SIDEBAR_EXPANDED_WIDTH,
                QUEUE_REGULAR_WIDTH,
                false,
            ),
            (
                2560.0,
                1600.0,
                SIDEBAR_EXPANDED_WIDTH,
                QUEUE_REGULAR_WIDTH,
                false,
            ),
        ];
        for (win_w, win_h, side_w, queue_w, expect_narrow) in cases {
            let content_w = compute_hero_content_width(win_w, side_w, queue_w);
            let m = compute_artist_hero_layout(default_input(content_w, win_h, 0.0));
            assert_eq!(
                m.is_ultra_narrow, expect_narrow,
                "win=({win_w},{win_h}) content_w={content_w}"
            );
            assert!(m.play_x >= 0.0 && m.play_x + m.play_diameter <= content_w + 0.01);
            assert!(m.favorite_x >= m.play_x + m.play_diameter - 0.01);
            assert!(m.favorite_x + m.favorite_diameter <= content_w + 0.01);
            if m.title_width > 0.0 {
                assert!(m.title_x >= m.play_x + m.play_diameter);
                assert!(m.title_x + m.title_width <= m.favorite_x);
            }
        }
    }

    #[test]
    fn hero_expand_collapse_return_round_trip_and_cover_threshold() {
        let h = 1000.0;
        let w = 1200.0;
        let expanded = compute_artist_hero_layout(default_input(w, h, 0.0));
        approx(expanded.expanded_height, 320.0);
        approx(expanded.hero_height, 320.0);
        approx(expanded.collapse, 0.0);
        assert!(expanded.cover_visible);
        approx(expanded.bottom_divider_opacity, 0.0);

        // Cover visibility threshold is strictly > 230.0
        let above = compute_artist_hero_layout(default_input(w, h, 320.0 - 230.1));
        assert!(above.cover_visible);
        approx(above.hero_height, 230.1);
        approx(above.cover_size, 32.1);
        approx(above.cover_radius, 16.0);

        let at = compute_artist_hero_layout(default_input(w, h, 320.0 - 230.0));
        assert!(!at.cover_visible);
        approx(at.cover_size, 0.0);
        assert!(at.bottom_divider_opacity > 0.0);

        let below = compute_artist_hero_layout(default_input(w, h, 320.0 - 229.9));
        assert!(!below.cover_visible);

        // Midpoint collapse = 0.5
        let mid_scroll = (320.0 - 122.0) * 0.5;
        let mid = compute_artist_hero_layout(default_input(w, h, mid_scroll));
        approx(mid.hero_height, 221.0);
        approx(mid.collapse, 0.5);
        approx(mid.action_line_height, 64.0 + 24.0);
        approx(mid.play_diameter, 38.0 + 8.0);
        approx(mid.title_font_size, 21.0 + 7.5);
        approx(mid.favorite_diameter, 34.0);

        // Collapsed & overscrolled past bottom
        let collapsed = compute_artist_hero_layout(default_input(w, h, 500.0));
        approx(collapsed.hero_height, 122.0);
        approx(collapsed.collapse, 1.0);
        assert!(!collapsed.cover_visible);
        approx(collapsed.action_line_height, 64.0);
        approx(collapsed.play_diameter, 38.0);
        approx(collapsed.title_font_size, 21.0);
        approx(collapsed.favorite_diameter, 34.0);
        approx(collapsed.bottom_divider_opacity, 1.0);

        // Return to top (including negative scrollOffset clamped to 0)
        let returned =
            compute_artist_hero_layout(default_input(w, h, scroll_offset_from_handle_y(0.0)));
        assert_eq!(returned, expanded);
        let bounce =
            compute_artist_hero_layout(default_input(w, h, scroll_offset_from_handle_y(25.0)));
        assert_eq!(bounce, expanded);

        // Monotonicity sweep
        let mut prev_hero = f32::INFINITY;
        let mut prev_collapse = -1.0f32;
        for step in 0..=25 {
            let m = compute_artist_hero_layout(default_input(w, h, step as f32 * 10.0));
            assert!(m.hero_height <= prev_hero + 0.001);
            assert!(m.collapse >= prev_collapse - 0.001);
            prev_hero = m.hero_height;
            prev_collapse = m.collapse;
        }
    }

    #[test]
    fn real_artist_visual_aspect_and_ultra_narrow_guards_stay_finite() {
        let ready = compute_artist_hero_layout(ArtistHeroInput {
            page_width: 800.0,
            page_height: 600.0,
            scroll_offset: 0.0,
            artist_artwork_ready: true,
            artist_image_aspect: 2.0,
            signature_ready: true,
        });
        approx(ready.expanded_height, 400.0);
        assert!(!ready.cover_visible);
        assert!(ready.signature_visible);
        approx(ready.signature_width, 360.0);
        approx(ready.signature_height, 74.0);

        // Invalid aspect falls back cleanly to 1.6; tiny positive aspect clamps at 0.1
        approx(expanded_hero_height(800.0, 600.0, true, f32::NAN), 500.0);
        approx(expanded_hero_height(800.0, 600.0, true, -2.0), 500.0);
        approx(expanded_hero_height(100.0, 600.0, true, 0.01), 1000.0);

        // When width / aspect < 122, collapse clamps cleanly to 1.0 without NaN
        let short_visual = compute_artist_hero_layout(ArtistHeroInput {
            page_width: 120.0,
            page_height: 600.0,
            scroll_offset: 0.0,
            artist_artwork_ready: true,
            artist_image_aspect: 1.6,
            signature_ready: true,
        });
        assert!(short_visual.collapse.is_finite());
        approx(short_visual.collapse, 1.0);
        approx(short_visual.hero_height, 122.0);
        assert!(!short_visual.signature_visible);

        // Sweep narrow widths including 360, 359, 309, 240, 194, 120, 40, 0, NaN
        for w in [
            360.0,
            359.0,
            309.0,
            240.0,
            194.0,
            120.0,
            40.0,
            0.0,
            f32::NAN,
        ] {
            let m = compute_artist_hero_layout(default_input(w, f32::NAN, f32::NAN));
            assert!(m.hero_height.is_finite());
            assert!(m.collapse.is_finite());
            assert!(m.cover_size.is_finite());
            assert!(m.play_x.is_finite() && m.favorite_x.is_finite());
            assert!(m.title_width >= 0.0 && m.title_height >= 0.0);
            if w >= 360.0 {
                assert!(!m.is_ultra_narrow);
            } else {
                assert!(m.is_ultra_narrow);
            }
            if w.is_finite() && w > 0.0 && m.title_width > 0.0 {
                assert!(
                    m.title_x >= m.play_x + m.play_diameter + TITLE_MIN_BUTTON_CLEARANCE - 0.01
                );
                assert!(
                    m.title_x + m.title_width <= m.favorite_x - TITLE_MIN_BUTTON_CLEARANCE + 0.01
                );
            }
            if w.is_finite() && w >= m.play_diameter + m.favorite_diameter {
                assert!(m.favorite_x >= m.play_x + m.play_diameter - 0.01);
            }
        }

        // Tall narrow pane clamps default cover width to page width
        let tall_narrow = compute_artist_hero_layout(default_input(80.0, 1200.0, 0.0));
        assert!(tall_narrow.cover_visible);
        approx(tall_narrow.cover_size, 80.0);
        approx(tall_narrow.cover_x, 0.0);
    }

    #[test]
    fn long_cjk_name_missing_cover_capabilities_wheel_and_motion_work() {
        assert_eq!(resolve_artist_display_name(false, None), "");
        assert_eq!(resolve_artist_display_name(true, None), "未知艺术家");
        assert_eq!(resolve_artist_display_name(true, Some("   ")), "未知艺术家");
        let long_cjk = "东京事变 × 椎名林檎 — 特别限定纪念合辑现场版 (2026 Remastered)";
        assert_eq!(resolve_artist_display_name(true, Some(long_cjk)), long_cjk);

        assert_eq!(select_artist_fallback_cover(None, None), None);
        assert_eq!(
            select_artist_fallback_cover(Some(7), Some(99)),
            Some(ArtistHeroArtworkSource {
                album_id: Some(7),
                track_id: Some(99),
            })
        );
        assert_eq!(
            select_artist_fallback_cover(None, Some(99)),
            Some(ArtistHeroArtworkSource {
                album_id: None,
                track_id: Some(99),
            })
        );

        let disabled_caps = resolve_artist_hero_capabilities(false, false, false);
        assert!(!disabled_caps.favorite_supported);
        assert!(!disabled_caps.can_favorite);
        assert!(!disabled_caps.artist_artwork_ready);
        assert!(!disabled_caps.signature_ready);
        assert_eq!(
            resolve_play_button_action(disabled_caps),
            ArtistPlayButtonAction::Disabled
        );

        let play_caps = resolve_artist_hero_capabilities(true, false, false);
        assert_eq!(
            resolve_play_button_action(play_caps),
            ArtistPlayButtonAction::ReplaceQueueAndPlay
        );
        let pause_caps = resolve_artist_hero_capabilities(true, true, true);
        assert_eq!(
            resolve_play_button_action(pause_caps),
            ArtistPlayButtonAction::TogglePlayPause
        );
        let resume_caps = resolve_artist_hero_capabilities(true, true, false);
        assert_eq!(
            resolve_play_button_action(resume_caps),
            ArtistPlayButtonAction::TogglePlayPause
        );

        // Wheel delta clamping
        approx(apply_hero_wheel_delta(0.0, -80.0, 200.0), -80.0);
        approx(apply_hero_wheel_delta(-80.0, -180.0, 200.0), -200.0);
        approx(apply_hero_wheel_delta(-80.0, 120.0, 200.0), 0.0);
        approx(apply_hero_wheel_delta(0.0, -40.0, 0.0), 0.0);
        approx(apply_hero_wheel_delta(f32::NAN, f32::NAN, 100.0), 0.0);

        // DPR artwork tier scaling ("Small" = 128 * dpr, capped at 2400)
        assert_eq!(small_artwork_pixels(1.0), 128);
        assert_eq!(small_artwork_pixels(1.5), 192);
        assert_eq!(small_artwork_pixels(2.0), 256);
        assert_eq!(small_artwork_pixels(20.0), 2400);
        assert_eq!(small_artwork_pixels(f32::NAN), 128);

        // Shader mask uniform parity (`CollectionPage.qml:198-199`)
        let mask = compute_hero_list_mask(277.2, 660.0);
        approx(mask.fade_top, 277.2 / 660.0);
        approx(mask.fade_width, 28.0 / 660.0);

        // Reused RoundIconButton motion helper
        assert_eq!(effective_duration_ms(120.0, false, false), 0);
        assert_eq!(effective_duration_ms(120.0, true, false), 120);
        let (mid, done) =
            interpolate_round_button_scale(1.0, ROUND_BUTTON_HOVER_SCALE, 60.0, 120.0);
        assert!(!done);
        assert!(mid > 1.0 && mid < ROUND_BUTTON_HOVER_SCALE);
        let (end, done_end) =
            interpolate_round_button_scale(1.0, ROUND_BUTTON_PRESSED_SCALE, 120.0, 120.0);
        assert!(done_end);
        approx(end, ROUND_BUTTON_PRESSED_SCALE);
    }
}
