//! Pure grouping, deduplication, responsive grid layout, `SongRow.qml` cell
//! metrics, virtualization slicing, cache-pruning, artwork-tier, and keyboard
//! navigation helpers for the ListenFree-style `ArtistDetailView` album
//! sections (`albumSections` & `TrackCell`).
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/CollectionPage.qml` (lines 116-133, 190-247)
//! - `music_player_desktop/components/SongRow.qml` (lines 31-149)
//! - `music_player_desktop/components/CoverArt.qml` (lines 60-76)
//! - `music_player_desktop/components/ArtistBackdrop.qml` (line 72)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 88)
//!
//! Kept free of `gpui`, `meliora_*`, `cntp_i18n`, and external crate imports so
//! it can be compiled and tested standalone via:
//! `rustc +1.100.0 --edition=2024 --test -D warnings album_sections.rs`.

use std::collections::{HashMap, HashSet};

// ---------------------------------------------------------------------------
// QML layout constants (CollectionPage.qml:190-247, ArtistBackdrop.qml:72)
// ---------------------------------------------------------------------------

/// `artistScroll.spacing: 26` (`CollectionPage.qml:204`).
pub(crate) const SECTION_SPACING: f32 = 26.0;
/// `artistScroll.cacheBuffer: 220` (`CollectionPage.qml:205`).
pub(crate) const CACHE_BUFFER_PX: f32 = 220.0;

/// `artistAlbumSurface` (`CollectionPage.qml:222-224`):
/// `x: 28; width: parent.width - 56; radius: 24; color: "#22ffffff"`.
pub(crate) const SECTION_SURFACE_X: f32 = 28.0;
pub(crate) const SECTION_SURFACE_WIDTH_DEDUCTION: f32 = 56.0;
pub(crate) const SECTION_SURFACE_RADIUS: f32 = 24.0;
/// Qt ARGB `#22ffffff` -> GPUI RGBA `0xFFFFFF22`.
pub(crate) const SECTION_SURFACE_BG_RGBA: u32 = 0xFF_FF_FF_22;

/// `sectionBody` (`CollectionPage.qml:228`):
/// `x: 48; y: 20; width: parent.width - 96; spacing: 16`.
pub(crate) const SECTION_BODY_PAD_X: f32 = 48.0;
pub(crate) const SECTION_BODY_PAD_Y: f32 = 20.0;
pub(crate) const SECTION_BODY_WIDTH_DEDUCTION: f32 = 96.0;
pub(crate) const SECTION_BODY_SPACING: f32 = 16.0;

/// Album header row (`CollectionPage.qml:229-235`).
pub(crate) const SECTION_HEADER_GAP: f32 = 13.0;
pub(crate) const SECTION_COVER_SIZE: f32 = 58.0;
pub(crate) const SECTION_COVER_RADIUS: f32 = 10.0;
pub(crate) const SECTION_HEADER_TEXT_WIDTH_DEDUCTION: f32 = 72.0;
pub(crate) const SECTION_HEADER_TEXT_GAP: f32 = 6.0;
pub(crate) const SECTION_TITLE_FONT_SIZE: f32 = 21.0;
pub(crate) const SECTION_TITLE_LINE_HEIGHT: f32 = 26.0;
pub(crate) const SECTION_TITLE_COLOR_RGB: u32 = 0xF5_F8F6;
pub(crate) const SECTION_COUNT_FONT_SIZE: f32 = 12.0;
pub(crate) const SECTION_COUNT_LINE_HEIGHT: f32 = 16.0;
pub(crate) const SECTION_COUNT_COLOR_RGB: u32 = 0xC2_CBD1;
/// Subtle hover tint on clickable album section headers.
pub(crate) const SECTION_HEADER_HOVER_BG_RGBA: u32 = 0xFF_FF_FF_12;
pub(crate) const SECTION_HEADER_HOVER_RADIUS: f32 = 12.0;

/// `songGrid` (`CollectionPage.qml:239`):
/// `columns: width >= 820 ? 3 : width >= 530 ? 2 : 1; spacing: 10`.
pub(crate) const GRID_BREAKPOINT_3_COLS: f32 = 820.0;
pub(crate) const GRID_BREAKPOINT_2_COLS: f32 = 530.0;
pub(crate) const GRID_GAP: f32 = 10.0;

/// `artistScroll.footer: Item { height: 32; width: 1 }` (`CollectionPage.qml:246`).
pub(crate) const SECTION_FOOTER_HEIGHT: f32 = 32.0;

/// `ArtistBackdrop.qml:72` base backdrop color (`#253a35`) so `#22ffffff`
/// surfaces and `lightText: true` rows stay legible in both Meliora themes
/// until Dot's shared blurred backdrop & shader mask land.
pub(crate) const ARTIST_BACKDROP_BASE_RGB: u32 = 0x25_3A35;

/// Preserved Meliora `all_tracks` Add-to-queue / Shuffle utility strip placed
/// cleanly below the hero spacer so `artistStickyHeader` keeps exact QML slots.
pub(crate) const UTILITY_BAR_HEIGHT: f32 = 44.0;
pub(crate) const UTILITY_BAR_BOTTOM_GAP: f32 = 8.0;

// ---------------------------------------------------------------------------
// SongRow.qml constants (`lightText: true`, `canvasText: false`)
// ---------------------------------------------------------------------------

pub(crate) const SONG_COMPACT_BREAKPOINT: f32 = 620.0;
pub(crate) const SONG_ROW_HEIGHT_NORMAL: f32 = 62.0;
pub(crate) const SONG_ROW_HEIGHT_COMPACT: f32 = 60.0;
pub(crate) const SONG_ROW_RADIUS: f32 = 10.0;
pub(crate) const SONG_COVER_RADIUS: f32 = 7.0;
pub(crate) const SONG_NUMBER_WIDTH_NORMAL: f32 = 38.0;
pub(crate) const SONG_NUMBER_WIDTH_COMPACT: f32 = 28.0;
pub(crate) const SONG_ROW_NUM_X: f32 = 2.0;
pub(crate) const SONG_COVER_GAP_LEFT: f32 = 6.0;
pub(crate) const SONG_COVER_SIZE_NORMAL: f32 = 40.0;
pub(crate) const SONG_COVER_SIZE_COMPACT: f32 = 34.0;
pub(crate) const SONG_TITLE_GAP_LEFT: f32 = 10.0;
pub(crate) const SONG_TITLE_SUBTITLE_GAP: f32 = 4.0;
pub(crate) const SONG_TITLE_MIN_WIDTH: f32 = 36.0;
pub(crate) const SONG_ACTIONS_WIDTH_NORMAL: f32 = 102.0;
pub(crate) const SONG_ACTIONS_WIDTH_COMPACT: f32 = 84.0;
pub(crate) const SONG_ACTIONS_HEIGHT: f32 = 34.0;
pub(crate) const SONG_ACTION_BUTTON_SIZE: f32 = 28.0;
pub(crate) const SONG_ACTION_BUTTON_RADIUS: f32 = 8.0;
pub(crate) const SONG_ACTION_ICON_SIZE: f32 = 18.0;
pub(crate) const SONG_ACTION_DISABLED_OPACITY: f32 = 0.3;
pub(crate) const SONG_ALBUM_MIN_WIDTH: f32 = 115.0;
pub(crate) const SONG_ALBUM_WIDTH_RATIO: f32 = 0.23;
pub(crate) const SONG_ALBUM_INSET_X: f32 = 8.0;
pub(crate) const SONG_TIME_WIDTH_NORMAL: f32 = 58.0;
pub(crate) const SONG_TIME_WIDTH_COMPACT: f32 = 38.0;
pub(crate) const SONG_TIME_GAP_LEFT: f32 = 8.0;
pub(crate) const SONG_RIGHT_PAD: f32 = 8.0;
pub(crate) const SONG_PLAY_ICON_SIZE: f32 = 16.0;
pub(crate) const SONG_TITLE_FONT_NORMAL: f32 = 14.0;
pub(crate) const SONG_TITLE_FONT_COMPACT: f32 = 12.0;
pub(crate) const SONG_SUBTITLE_FONT_SIZE: f32 = 11.0;
pub(crate) const SONG_ALBUM_FONT_SIZE: f32 = 12.0;
pub(crate) const SONG_TIME_FONT_SIZE: f32 = 11.0;
pub(crate) const SONG_NUMBER_FONT_SIZE: f32 = 12.0;

/// `SongRow.qml:34-36, 67-68` (`lightText: true, canvasText: false`).
pub(crate) const SONG_ROW_PRIMARY_TEXT_RGB: u32 = 0xF0_F4F6;
pub(crate) const SONG_ROW_SECONDARY_TEXT_RGB: u32 = 0xC2_CBD1;
pub(crate) const SONG_ROW_MUTED_TEXT_RGB: u32 = 0xAA_B8C4;
/// Qt ARGB `#456b747d` -> GPUI RGBA `0x6B747D45`.
pub(crate) const SONG_ROW_CURRENT_BG_RGBA: u32 = 0x6B_74_7D_45;
/// Qt ARGB `#16ffffff` -> GPUI RGBA `0xFFFFFF16`.
pub(crate) const SONG_ROW_HOVER_BG_RGBA: u32 = 0xFF_FF_FF_16;
/// Subtle keyboard-selection surface & ring visible on dark slate/green cards.
pub(crate) const SONG_ROW_SELECTED_BG_RGBA: u32 = 0xFF_FF_FF_24;
pub(crate) const SONG_ROW_SELECTED_BORDER_RGBA: u32 = 0xFF_FF_FF_38;
/// Dark-mode `AppTheme.accent` (`#b5bdc5`) used on current track ordinal.
pub(crate) const SONG_ROW_CURRENT_ACCENT_RGB: u32 = 0xB5_BDC5;
pub(crate) const SONG_ACTION_HOVER_RGBA: u32 = 0x49_56_61_E0;
pub(crate) const SONG_ACTION_PRESSED_RGBA: u32 = 0xFF_FF_FF_30;
pub(crate) const SONG_ROW_UNAVAILABLE_OPACITY: f32 = 0.5;
pub(crate) const SONG_PLAY_DISABLED_OPACITY: f32 = 0.35;

/// `CoverArt.qml:74-75` bare placeholder tokens.
pub(crate) const PLACEHOLDER_SURFACE_RGB: u32 = 0x85_97A5;
pub(crate) const PLACEHOLDER_GLYPH_RGBA: u32 = 0xFF_FF_FF_E0;
pub(crate) const PLACEHOLDER_GLYPH_MAX_SIZE: f32 = 30.0;
pub(crate) const PLACEHOLDER_GLYPH_RATIO: f32 = 0.5;

/// `AppTheme.qml:31-34` artwork decode tiers.
pub(crate) const SMALL_ARTWORK_TIER_PX: f32 = 128.0;
pub(crate) const THUMBNAIL_ARTWORK_TIER_PX: f32 = 64.0;
pub(crate) const MAX_ARTWORK_SOURCE_PX: f32 = 2400.0;

/// Strict upper bound on live cached `ArtistTrackCell` entities.
pub(crate) const MAX_CACHED_TRACK_CELLS: usize = 192;
/// Default PageUp/PageDown row step before viewport height is measured.
pub(crate) const DEFAULT_PAGE_ROW_STEP: usize = 6;

/// Shell pane widths used by multi-size responsive layout tests.
#[allow(dead_code)]
pub(crate) const SIDEBAR_EXPANDED_WIDTH: f32 = 216.0;
#[allow(dead_code)]
pub(crate) const SIDEBAR_COLLAPSED_WIDTH: f32 = 76.0;
#[allow(dead_code)]
pub(crate) const QUEUE_RUST_DEFAULT_WIDTH: f32 = 275.0;
#[allow(dead_code)]
pub(crate) const QUEUE_REGULAR_WIDTH: f32 = 390.0;

// ---------------------------------------------------------------------------
// Data models
// ---------------------------------------------------------------------------

/// Stable section identity preventing distinct albums with identical titles
/// (or empty titles) from merging, while grouping standalone tracks together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SectionKey {
    Album(i64),
    UnknownAlbum,
}

/// Minimal track metadata needed for pure album grouping and #39 dedup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TrackGroupInput {
    pub(crate) track_id: i64,
    pub(crate) album_id: Option<i64>,
    pub(crate) album_title: Option<String>,
}

/// One grouped album section in stable encounter order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AlbumSectionGroup {
    pub(crate) key: SectionKey,
    /// Trimmed non-empty album title when known; `None` renders `UNKNOWN_ALBUM`.
    pub(crate) title: Option<String>,
    /// First track in this section supplying fallback cover art.
    pub(crate) cover_track_id: Option<i64>,
    /// Original indices into the raw input slice.
    #[allow(dead_code)]
    pub(crate) source_indices: Vec<usize>,
    /// Indices into `GroupedArtistTracks::deduped_source_indices`.
    pub(crate) deduped_indices: Vec<usize>,
}

/// Result of grouping an artist's tracks with real-ID (#39) deduplication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GroupedArtistTracks {
    /// Original input indices in encounter order, deduplicated by `track_id`.
    pub(crate) deduped_source_indices: Vec<usize>,
    /// Stable album sections in first-encounter order.
    pub(crate) sections: Vec<AlbumSectionGroup>,
}

/// Exact device-independent metrics for a single `SongRow.qml` grid cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SongCellMetrics {
    pub(crate) cell_width: f32,
    pub(crate) compact: bool,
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
    pub(crate) show_album_column: bool,
    pub(crate) album_x: f32,
    pub(crate) album_width: f32,
    pub(crate) time_x: f32,
    pub(crate) time_width: f32,
    pub(crate) title_font_size: f32,
    pub(crate) subtitle_font_size: f32,
    pub(crate) album_font_size: f32,
    pub(crate) time_font_size: f32,
    pub(crate) number_font_size: f32,
}

/// Deterministic vertical geometry for one album section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SectionBox {
    pub(crate) section_index: usize,
    pub(crate) y: f32,
    pub(crate) height: f32,
    pub(crate) header_y: f32,
    pub(crate) grid_y: f32,
    pub(crate) track_count: usize,
    pub(crate) row_count: usize,
    pub(crate) row_pitch: f32,
    pub(crate) grid_height: f32,
}

/// Complete layout plan for all album sections beneath the sticky hero.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SectionsLayout {
    pub(crate) page_width: f32,
    pub(crate) surface_x: f32,
    pub(crate) surface_width: f32,
    pub(crate) body_x: f32,
    pub(crate) body_width: f32,
    pub(crate) header_text_width: f32,
    pub(crate) columns: usize,
    pub(crate) cell_width: f32,
    pub(crate) cell_metrics: SongCellMetrics,
    pub(crate) utility_bar_y: f32,
    pub(crate) utility_bar_height: f32,
    pub(crate) sections: Vec<SectionBox>,
    pub(crate) footer_y: f32,
    pub(crate) total_height: f32,
}

/// Buffered visible slice of a single album section (`row_start..row_end`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct VisibleSectionSlice {
    pub(crate) section_index: usize,
    pub(crate) header_visible: bool,
    pub(crate) row_start: usize,
    pub(crate) row_end: usize,
}

/// Visual position of a track cell used for 2D grid keyboard navigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GridTrackSlot {
    pub(crate) section_index: usize,
    pub(crate) local_index: usize,
}

/// Action emitted by a keyboard press on the artist track grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GridNavAction {
    MoveTo(usize),
    ActivateSelected,
}

// ---------------------------------------------------------------------------
// Core helpers & formulas
// ---------------------------------------------------------------------------

#[inline]
fn finite_non_negative(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn trimmed_non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Groups artist tracks stably by real `album_id` (falling back to
/// `SectionKey::UnknownAlbum` when `album_id` is `None`), deduplicating
/// overlapping `track_id` entries (#39) without merging distinct albums that
/// share the same title or dropping album-only / artist-only tracks.
pub(crate) fn group_tracks_into_album_sections(inputs: &[TrackGroupInput]) -> GroupedArtistTracks {
    let mut seen_track_ids = HashSet::with_capacity(inputs.len());
    let mut section_lookup: HashMap<SectionKey, usize> = HashMap::new();
    let mut deduped_source_indices = Vec::with_capacity(inputs.len());
    let mut sections: Vec<AlbumSectionGroup> = Vec::new();

    for (source_idx, input) in inputs.iter().enumerate() {
        if !seen_track_ids.insert(input.track_id) {
            continue;
        }
        let deduped_idx = deduped_source_indices.len();
        deduped_source_indices.push(source_idx);

        let key = match input.album_id {
            Some(album_id) => SectionKey::Album(album_id),
            None => SectionKey::UnknownAlbum,
        };
        let title = trimmed_non_empty(input.album_title.as_deref());

        if let Some(&section_idx) = section_lookup.get(&key) {
            let group = &mut sections[section_idx];
            if group.title.is_none() {
                group.title = title;
            }
            group.source_indices.push(source_idx);
            group.deduped_indices.push(deduped_idx);
        } else {
            let section_idx = sections.len();
            section_lookup.insert(key, section_idx);
            sections.push(AlbumSectionGroup {
                key,
                title,
                cover_track_id: Some(input.track_id),
                source_indices: vec![source_idx],
                deduped_indices: vec![deduped_idx],
            });
        }
    }

    GroupedArtistTracks {
        deduped_source_indices,
        sections,
    }
}

/// `CollectionPage.qml:239`: `width >= 820 ? 3 : width >= 530 ? 2 : 1`.
pub(crate) fn compute_grid_columns(body_width: f32) -> usize {
    let w = finite_non_negative(body_width);
    if w >= GRID_BREAKPOINT_3_COLS {
        3
    } else if w >= GRID_BREAKPOINT_2_COLS {
        2
    } else {
        1
    }
}

/// `CollectionPage.qml:241`:
/// `(songGrid.width - (songGrid.columns - 1) * songGrid.spacing) / songGrid.columns`.
pub(crate) fn compute_grid_cell_width(body_width: f32, columns: usize) -> f32 {
    let cols = columns.max(1);
    let w = finite_non_negative(body_width);
    ((w - (cols - 1) as f32 * GRID_GAP) / cols as f32).max(0.0)
}

/// Exact `SongRow.qml` geometry for a cell of width `cell_width`.
/// Preserves exact QML formulas across all standard and compact widths, and
/// clamps safely on extreme narrow panes (`< 252px`) so slots never overlap.
pub(crate) fn compute_song_cell_metrics(cell_width: f32) -> SongCellMetrics {
    let width = finite_non_negative(cell_width);
    let compact = width > 0.0 && width < SONG_COMPACT_BREAKPOINT;

    let number_width = if compact {
        SONG_NUMBER_WIDTH_COMPACT
    } else {
        SONG_NUMBER_WIDTH_NORMAL
    };
    let cover_size = if compact {
        SONG_COVER_SIZE_COMPACT
    } else {
        SONG_COVER_SIZE_NORMAL
    };
    let row_height = if compact {
        SONG_ROW_HEIGHT_COMPACT
    } else {
        SONG_ROW_HEIGHT_NORMAL
    };
    let actions_width = if compact {
        SONG_ACTIONS_WIDTH_COMPACT
    } else {
        SONG_ACTIONS_WIDTH_NORMAL
    };
    let time_width = if compact {
        SONG_TIME_WIDTH_COMPACT
    } else {
        SONG_TIME_WIDTH_NORMAL
    };
    let raw_album_width = if compact {
        0.0
    } else {
        SONG_ALBUM_MIN_WIDTH.max(width * SONG_ALBUM_WIDTH_RATIO)
    };

    let cover_x = number_width + SONG_COVER_GAP_LEFT;
    let title_x = number_width + cover_size + SONG_COVER_GAP_LEFT + SONG_TITLE_GAP_LEFT;
    let time_x = (width - time_width - SONG_RIGHT_PAD).max(0.0);

    let reserved_gap = SONG_TIME_GAP_LEFT + SONG_RIGHT_PAD;
    let natural_title_width =
        width - title_x - actions_width - raw_album_width - time_width - reserved_gap;

    let (title_width, actions_x, album_x, album_width) =
        if natural_title_width >= SONG_TITLE_MIN_WIDTH {
            let actions_x = title_x + natural_title_width;
            let album_x = actions_x + actions_width + SONG_ALBUM_INSET_X;
            let album_width = if compact {
                0.0
            } else {
                (raw_album_width - SONG_ALBUM_INSET_X * 2.0).max(0.0)
            };
            (natural_title_width, actions_x, album_x, album_width)
        } else {
            // Ultra-narrow fallback: keep title, reserved actions, and time strictly
            // inside `[0, width]` without negative widths or overlap.
            let available_title = natural_title_width.max(0.0);
            let actions_x = (time_x - SONG_TIME_GAP_LEFT - actions_width)
                .max(title_x + available_title)
                .min(width);
            let album_x = actions_x + actions_width + SONG_ALBUM_INSET_X;
            let album_width = if compact {
                0.0
            } else {
                (time_x - SONG_TIME_GAP_LEFT - album_x).max(0.0)
            };
            (available_title, actions_x, album_x, album_width)
        };

    SongCellMetrics {
        cell_width: width,
        compact,
        row_height,
        row_radius: SONG_ROW_RADIUS,
        number_width,
        row_num_x: SONG_ROW_NUM_X,
        row_num_width: (number_width - SONG_ROW_NUM_X).max(0.0),
        cover_x,
        cover_size,
        cover_radius: SONG_COVER_RADIUS,
        title_x,
        title_width,
        actions_x,
        actions_width,
        action_slot_width: actions_width / 3.0,
        show_album_column: !compact && album_width > 0.0,
        album_x,
        album_width,
        time_x,
        time_width,
        title_font_size: if compact {
            SONG_TITLE_FONT_COMPACT
        } else {
            SONG_TITLE_FONT_NORMAL
        },
        subtitle_font_size: SONG_SUBTITLE_FONT_SIZE,
        album_font_size: SONG_ALBUM_FONT_SIZE,
        time_font_size: SONG_TIME_FONT_SIZE,
        number_font_size: SONG_NUMBER_FONT_SIZE,
    }
}

/// Computes exact vertical & horizontal geometry for all album sections so both
/// GPUI's single `ScrollHandle` total height and O(log S) row virtualization
/// share one deterministic source of truth.
pub(crate) fn compute_sections_layout(
    page_width: f32,
    hero_expanded_height: f32,
    show_utility_bar: bool,
    section_track_counts: &[usize],
) -> SectionsLayout {
    let pw = finite_non_negative(page_width);
    let hero_h = finite_non_negative(hero_expanded_height);

    let (surface_x, surface_width, body_x, body_width) = if pw > SECTION_BODY_WIDTH_DEDUCTION {
        (
            SECTION_SURFACE_X,
            (pw - SECTION_SURFACE_WIDTH_DEDUCTION).max(0.0),
            SECTION_BODY_PAD_X,
            (pw - SECTION_BODY_WIDTH_DEDUCTION).max(0.0),
        )
    } else if pw > SECTION_SURFACE_WIDTH_DEDUCTION {
        // Extreme narrow viewport: preserve card margins with tighter inner inset.
        let sw = (pw - SECTION_SURFACE_WIDTH_DEDUCTION).max(0.0);
        (
            SECTION_SURFACE_X,
            sw,
            SECTION_SURFACE_X + 8.0,
            (sw - 16.0).max(0.0),
        )
    } else {
        (0.0, pw, 0.0, pw)
    };

    let header_text_width = (body_width - SECTION_HEADER_TEXT_WIDTH_DEDUCTION).max(0.0);
    let columns = compute_grid_columns(body_width);
    let cell_width = compute_grid_cell_width(body_width, columns);
    let cell_metrics = compute_song_cell_metrics(cell_width);
    let row_pitch = cell_metrics.row_height + GRID_GAP;

    let utility_bar_y = hero_h;
    let utility_bar_height = if show_utility_bar {
        UTILITY_BAR_HEIGHT
    } else {
        0.0
    };
    let mut cursor_y = if show_utility_bar {
        hero_h + UTILITY_BAR_HEIGHT + UTILITY_BAR_BOTTOM_GAP
    } else {
        hero_h
    };

    let mut sections = Vec::with_capacity(section_track_counts.len());
    for (section_index, &track_count) in section_track_counts.iter().enumerate() {
        if section_index > 0 {
            cursor_y += SECTION_SPACING;
        }
        let row_count = if track_count == 0 {
            0
        } else {
            track_count.div_ceil(columns)
        };
        let grid_height = if row_count == 0 {
            0.0
        } else {
            row_count as f32 * cell_metrics.row_height + (row_count - 1) as f32 * GRID_GAP
        };
        let body_height = if row_count == 0 {
            SECTION_COVER_SIZE
        } else {
            SECTION_COVER_SIZE + SECTION_BODY_SPACING + grid_height
        };
        let height = body_height + SECTION_BODY_PAD_Y * 2.0;
        let header_y = cursor_y + SECTION_BODY_PAD_Y;
        let grid_y = header_y + SECTION_COVER_SIZE + SECTION_BODY_SPACING;

        sections.push(SectionBox {
            section_index,
            y: cursor_y,
            height,
            header_y,
            grid_y,
            track_count,
            row_count,
            row_pitch,
            grid_height,
        });
        cursor_y += height;
    }

    let footer_y = cursor_y;
    let total_height = footer_y + SECTION_FOOTER_HEIGHT;

    SectionsLayout {
        page_width: pw,
        surface_x,
        surface_width,
        body_x,
        body_width,
        header_text_width,
        columns,
        cell_width,
        cell_metrics,
        utility_bar_y,
        utility_bar_height,
        sections,
        footer_y,
        total_height,
    }
}

/// Computes `(x, y)` coordinates of a track cell inside the scroll canvas.
pub(crate) fn compute_cell_origin(
    layout: &SectionsLayout,
    section: &SectionBox,
    local_index: usize,
) -> (f32, f32) {
    let cols = layout.columns.max(1);
    let row = local_index / cols;
    let col = local_index % cols;
    let x = layout.body_x + col as f32 * (layout.cell_width + GRID_GAP);
    let y = section.grid_y + row as f32 * section.row_pitch;
    (x, y)
}

/// Keep the same logical row at the sticky hero boundary while reflowing the
/// grid. Preserving a raw pixel offset across 1/2/3 columns or 60/62 px rows
/// otherwise jumps to a different song in a long album.
pub(crate) fn reflow_scroll_offset(
    old: &SectionsLayout,
    new: &SectionsLayout,
    old_offset: f32,
    sticky_height: f32,
) -> f32 {
    if old_offset <= 0.0 || old.sections.len() != new.sections.len() {
        return old_offset;
    }
    // The hero is still collapsing: retain its exact collapse state.
    if old_offset < old.utility_bar_y - sticky_height {
        return old_offset;
    }
    let top = old_offset + sticky_height;
    let i = old.sections.partition_point(|s| s.y + s.height < top);
    let Some(prev) = old.sections.get(i) else {
        return (new.total_height - (old.total_height - old_offset)).max(0.0);
    };
    let next = &new.sections[i];
    let new_top = if top <= prev.grid_y || prev.row_count == 0 {
        next.y + (top - prev.y)
    } else {
        let row = (((top - prev.grid_y) / prev.row_pitch).floor() as usize)
            .min(prev.row_count.saturating_sub(1));
        let local_index = (row * old.columns).min(prev.track_count.saturating_sub(1));
        let intra_row = top - (prev.grid_y + row as f32 * prev.row_pitch);
        next.grid_y
            + (local_index / new.columns) as f32 * next.row_pitch
            + intra_row.min(next.row_pitch)
    };
    (new_top - sticky_height).max(0.0)
}

/// Computes the buffered visible sections and row ranges (`row_start..row_end`)
/// overlapping `[scroll_offset - cache_buffer_px, scroll_offset + viewport_height + cache_buffer_px]`.
/// Uses binary search over sections and O(1) row slicing inside huge albums.
pub(crate) fn compute_visible_sections(
    layout: &SectionsLayout,
    scroll_offset: f32,
    viewport_height: f32,
    cache_buffer_px: f32,
) -> Vec<VisibleSectionSlice> {
    if layout.sections.is_empty() {
        return Vec::new();
    }
    let offset = finite_non_negative(scroll_offset);
    let vh = finite_non_negative(viewport_height);
    let buffer = finite_non_negative(cache_buffer_px);
    let vis_top = (offset - buffer).max(0.0);
    let vis_bottom = offset + vh + buffer;

    let start_idx = layout
        .sections
        .partition_point(|s| s.y + s.height < vis_top);

    let mut result = Vec::new();
    for section in &layout.sections[start_idx..] {
        if section.y > vis_bottom {
            break;
        }
        let header_visible =
            section.header_y + SECTION_COVER_SIZE >= vis_top && section.header_y <= vis_bottom;

        let (row_start, row_end) = if section.row_count == 0
            || section.grid_y > vis_bottom
            || section.grid_y + section.grid_height < vis_top
        {
            (0, 0)
        } else {
            let rel_top = (vis_top - section.grid_y).max(0.0);
            let rel_bottom = (vis_bottom - section.grid_y).max(0.0);
            let r_start = (rel_top / section.row_pitch).floor() as usize;
            let r_end = ((rel_bottom / section.row_pitch).floor() as usize)
                .saturating_add(1)
                .min(section.row_count);
            (r_start.min(r_end), r_end)
        };

        result.push(VisibleSectionSlice {
            section_index: section.section_index,
            header_visible,
            row_start,
            row_end,
        });
    }

    result
}

/// Selects cached cell keys to remove so live entities stay bounded at
/// `max_capacity`, never evicting currently visible keys or `focus_key`.
pub(crate) fn select_cell_cache_keys_to_prune(
    cached_keys: &[usize],
    visible_keys: &HashSet<usize>,
    max_capacity: usize,
    focus_key: Option<usize>,
) -> Vec<usize> {
    if cached_keys.len() <= max_capacity {
        return Vec::new();
    }
    let center = if visible_keys.is_empty() {
        focus_key.unwrap_or(0)
    } else {
        let min_v = *visible_keys.iter().min().unwrap_or(&0);
        let max_v = *visible_keys.iter().max().unwrap_or(&0);
        min_v + (max_v - min_v) / 2
    };

    let mut evictable: Vec<(usize, usize)> = cached_keys
        .iter()
        .copied()
        .filter(|key| !visible_keys.contains(key) && focus_key != Some(*key))
        .map(|key| (key.abs_diff(center), key))
        .collect();

    // Evict farthest keys first; tie-break deterministically by key value.
    evictable.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

    let excess = cached_keys.len().saturating_sub(max_capacity);
    evictable
        .into_iter()
        .take(excess)
        .map(|(_, key)| key)
        .collect()
}

/// `SongRow.qml:108` subtitle formatting: appends ` · <album>` only in compact
/// mode when the album name is non-empty.
pub(crate) fn format_song_subtitle(artist: &str, album: Option<&str>, compact: bool) -> String {
    if compact && let Some(album_name) = album.map(str::trim).filter(|s| !s.is_empty()) {
        format!("{artist} · {album_name}")
    } else {
        artist.to_owned()
    }
}

/// `CoverArt.qml:60` + `AppTheme.qml:31-34`: album section header (`58×58`)
/// explicitly requests `artworkTier: "Small"` (`128 * max(1, dpr)`, capped 2400).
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

/// `SongRow.qml:101` + `AppTheme.qml:31-34`: track cell requests
/// `artworkTier: "Thumbnail"` (`64 * max(1, dpr)`, capped 2400).
pub(crate) fn thumbnail_artwork_pixels(device_pixel_ratio: f32) -> u32 {
    let dpr = if device_pixel_ratio.is_finite() {
        device_pixel_ratio.max(1.0)
    } else {
        1.0
    };
    (THUMBNAIL_ARTWORK_TIER_PX * dpr)
        .ceil()
        .min(MAX_ARTWORK_SOURCE_PX) as u32
}

/// `CoverArt.qml:75`: `Math.min(30, parent.width * 0.5)`.
pub(crate) fn placeholder_glyph_size(side: f32) -> f32 {
    (finite_non_negative(side) * PLACEHOLDER_GLYPH_RATIO).min(PLACEHOLDER_GLYPH_MAX_SIZE)
}

/// Builds the visual reading-order slot list corresponding to `layout.sections`.
#[allow(dead_code)]
pub(crate) fn build_nav_slots(section_track_counts: &[usize]) -> Vec<GridTrackSlot> {
    let total: usize = section_track_counts.iter().sum();
    let mut slots = Vec::with_capacity(total);
    for (section_index, &count) in section_track_counts.iter().enumerate() {
        for local_index in 0..count {
            slots.push(GridTrackSlot {
                section_index,
                local_index,
            });
        }
    }
    slots
}

fn find_visual_index(section_offsets: &[usize], section_index: usize, local_index: usize) -> usize {
    section_offsets[section_index] + local_index
}

/// Resolves 2D keyboard navigation across multi-column album section grids.
pub(crate) fn resolve_grid_nav_action(
    key: &str,
    has_shortcut_modifier: bool,
    current: Option<usize>,
    layout: &SectionsLayout,
    viewport_height: f32,
) -> Option<GridNavAction> {
    if has_shortcut_modifier {
        return None;
    }
    let mut section_offsets = Vec::with_capacity(layout.sections.len());
    let mut total = 0usize;
    for s in &layout.sections {
        section_offsets.push(total);
        total += s.track_count;
    }
    if total == 0 {
        return None;
    }
    let last = total - 1;
    let cols = layout.columns.max(1);
    let page_rows = if viewport_height.is_finite()
        && viewport_height > 0.0
        && layout.cell_metrics.row_height > 0.0
    {
        ((viewport_height / (layout.cell_metrics.row_height + GRID_GAP)).floor() as usize).max(1)
    } else {
        DEFAULT_PAGE_ROW_STEP
    };

    let slot_at = |flat_idx: usize| -> GridTrackSlot {
        let clamped = flat_idx.min(last);
        let mut s_idx = 0usize;
        for (i, &off) in section_offsets.iter().enumerate() {
            if off <= clamped && layout.sections[i].track_count > 0 {
                s_idx = i;
            }
        }
        GridTrackSlot {
            section_index: s_idx,
            local_index: clamped - section_offsets[s_idx],
        }
    };

    let move_vertical = |from_idx: usize, step_rows: usize, down: bool| -> usize {
        let mut slot = slot_at(from_idx);
        let mut remaining = step_rows;
        while remaining > 0 {
            let section = &layout.sections[slot.section_index];
            let row = slot.local_index / cols;
            let col = slot.local_index % cols;
            if down {
                if row + 1 < section.row_count {
                    let target_local = ((row + 1) * cols + col).min(section.track_count - 1);
                    slot.local_index = target_local;
                    remaining -= 1;
                } else if let Some(next_sec) = layout.sections[slot.section_index + 1..]
                    .iter()
                    .find(|s| s.track_count > 0)
                {
                    slot.section_index = next_sec.section_index;
                    slot.local_index = col.min(next_sec.track_count - 1);
                    remaining -= 1;
                } else {
                    break;
                }
            } else if row > 0 {
                slot.local_index = (row - 1) * cols + col;
                remaining -= 1;
            } else if let Some(prev_sec) = layout.sections[..slot.section_index]
                .iter()
                .rev()
                .find(|s| s.track_count > 0)
            {
                let last_row = prev_sec.row_count - 1;
                slot.section_index = prev_sec.section_index;
                slot.local_index = (last_row * cols + col).min(prev_sec.track_count - 1);
                remaining -= 1;
            } else {
                break;
            }
        }
        find_visual_index(&section_offsets, slot.section_index, slot.local_index)
    };

    match key {
        "left" => Some(GridNavAction::MoveTo(
            current.map_or(last, |idx| idx.min(last).saturating_sub(1)),
        )),
        "right" => Some(GridNavAction::MoveTo(
            current.map_or(0, |idx| idx.min(last).saturating_add(1).min(last)),
        )),
        "up" => Some(GridNavAction::MoveTo(
            current.map_or(last, |idx| move_vertical(idx, 1, false)),
        )),
        "down" => Some(GridNavAction::MoveTo(
            current.map_or(0, |idx| move_vertical(idx, 1, true)),
        )),
        "pageup" => Some(GridNavAction::MoveTo(
            current.map_or(0, |idx| move_vertical(idx, page_rows, false)),
        )),
        "pagedown" => Some(GridNavAction::MoveTo(
            current.map_or(0, |idx| move_vertical(idx, page_rows, true)),
        )),
        "home" => Some(GridNavAction::MoveTo(0)),
        "end" => Some(GridNavAction::MoveTo(last)),
        "enter" => current
            .filter(|idx| *idx < total)
            .map(|_| GridNavAction::ActivateSelected),
        _ => None,
    }
}

/// Computes a new non-negative `scroll_offset` to reveal `[item_y, item_y + item_height]`
/// cleanly below the sticky hero (`[scroll_offset + hero_height, scroll_offset + viewport_height]`).
/// Returns `None` if the item is already completely visible.
pub(crate) fn scroll_target_for_rect(
    scroll_offset: f32,
    viewport_height: f32,
    hero_height: f32,
    item_y: f32,
    item_height: f32,
    max_scroll: f32,
) -> Option<f32> {
    let offset = finite_non_negative(scroll_offset);
    let vh = finite_non_negative(viewport_height);
    let hh = finite_non_negative(hero_height);
    let max_s = finite_non_negative(max_scroll);
    if vh <= 0.0 {
        return None;
    }
    let vis_top = offset + hh;
    let vis_bottom = offset + vh;
    let item_top = finite_non_negative(item_y);
    let item_bottom = item_top + finite_non_negative(item_height);

    let target = if item_top < vis_top {
        (item_top - hh).clamp(0.0, max_s)
    } else if item_bottom > vis_bottom {
        (item_bottom - vh).clamp(0.0, max_s)
    } else {
        return None;
    };

    if (target - offset).abs() <= 0.5 {
        None
    } else {
        Some(target)
    }
}

/// Single click selects; double click (or higher) plays when available.
pub(crate) fn should_play_on_click(click_count: usize, is_available: bool) -> bool {
    click_count >= 2 && is_available
}

/// Deduplicates cover key requests when album and track share an ID slot.
pub(crate) fn should_stack_track_cover(has_album_cover: bool, thumb_pixels: u32) -> bool {
    !has_album_cover || thumb_pixels <= 70
}

// ---------------------------------------------------------------------------
// Standalone unit tests (`rustc +1.100.0 --edition=2024 --test -D warnings`)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn content_width(window_width: f32, sidebar: f32, queue: f32) -> f32 {
        (window_width - sidebar - queue).max(0.0)
    }

    #[test]
    fn grouping_preserves_same_title_distinct_albums_unknown_and_dedup() {
        let inputs = vec![
            // Album 10: two tracks
            TrackGroupInput {
                track_id: 1,
                album_id: Some(10),
                album_title: Some("精选集".to_owned()),
            },
            // Overlapping #39 duplicate from album/track credit union
            TrackGroupInput {
                track_id: 1,
                album_id: Some(10),
                album_title: Some("精选集".to_owned()),
            },
            TrackGroupInput {
                track_id: 2,
                album_id: Some(10),
                album_title: Some("精选集".to_owned()),
            },
            // Album 20: identical title "精选集", MUST NOT merge with Album 10
            TrackGroupInput {
                track_id: 3,
                album_id: Some(20),
                album_title: Some("精选集".to_owned()),
            },
            // Album 30: empty title, MUST NOT merge with UnknownAlbum (`None`)
            TrackGroupInput {
                track_id: 4,
                album_id: Some(30),
                album_title: Some("   ".to_owned()),
            },
            // Standalone tracks (`album_id: None`)
            TrackGroupInput {
                track_id: 5,
                album_id: None,
                album_title: None,
            },
            TrackGroupInput {
                track_id: 6,
                album_id: None,
                album_title: None,
            },
            // Featured track on another album (artist-only credit)
            TrackGroupInput {
                track_id: 7,
                album_id: Some(99),
                album_title: Some("合作专辑（超长中文标题用于验证截断）".to_owned()),
            },
            // Duplicate of featured track
            TrackGroupInput {
                track_id: 7,
                album_id: Some(99),
                album_title: Some("合作专辑（超长中文标题用于验证截断）".to_owned()),
            },
        ];

        let grouped = group_tracks_into_album_sections(&inputs);
        assert_eq!(grouped.deduped_source_indices, vec![0, 2, 3, 4, 5, 6, 7]);
        assert_eq!(grouped.sections.len(), 5);

        assert_eq!(grouped.sections[0].key, SectionKey::Album(10));
        assert_eq!(grouped.sections[0].title.as_deref(), Some("精选集"));
        assert_eq!(grouped.sections[0].source_indices, vec![0, 2]);
        assert_eq!(grouped.sections[0].deduped_indices, vec![0, 1]);
        assert_eq!(grouped.sections[0].cover_track_id, Some(1));

        assert_eq!(grouped.sections[1].key, SectionKey::Album(20));
        assert_eq!(grouped.sections[1].title.as_deref(), Some("精选集"));
        assert_eq!(grouped.sections[1].source_indices, vec![3]);
        assert_eq!(grouped.sections[1].cover_track_id, Some(3));

        assert_eq!(grouped.sections[2].key, SectionKey::Album(30));
        assert_eq!(grouped.sections[2].title, None);
        assert_eq!(grouped.sections[2].source_indices, vec![4]);

        assert_eq!(grouped.sections[3].key, SectionKey::UnknownAlbum);
        assert_eq!(grouped.sections[3].title, None);
        assert_eq!(grouped.sections[3].source_indices, vec![5, 6]);
        assert_eq!(grouped.sections[3].cover_track_id, Some(5));

        assert_eq!(grouped.sections[4].key, SectionKey::Album(99));
        assert_eq!(
            grouped.sections[4].title.as_deref(),
            Some("合作专辑（超长中文标题用于验证截断）")
        );
        assert_eq!(grouped.sections[4].source_indices, vec![7]);
    }

    #[test]
    fn grouping_backfills_missing_title_on_later_track_and_handles_empty() {
        assert_eq!(
            group_tracks_into_album_sections(&[]),
            GroupedArtistTracks {
                deduped_source_indices: vec![],
                sections: vec![],
            }
        );

        let inputs = vec![
            TrackGroupInput {
                track_id: 10,
                album_id: Some(1),
                album_title: Some("".to_owned()),
            },
            TrackGroupInput {
                track_id: 11,
                album_id: Some(1),
                album_title: Some("  Late Title  ".to_owned()),
            },
        ];
        let grouped = group_tracks_into_album_sections(&inputs);
        assert_eq!(grouped.sections.len(), 1);
        assert_eq!(grouped.sections[0].title.as_deref(), Some("Late Title"));
    }

    #[test]
    fn grid_breakpoints_match_collection_page_qml_exactly() {
        assert_eq!(compute_grid_columns(0.0), 1);
        assert_eq!(compute_grid_columns(-50.0), 1);
        assert_eq!(compute_grid_columns(f32::NAN), 1);
        assert_eq!(compute_grid_columns(529.9), 1);
        assert_eq!(compute_grid_columns(530.0), 2);
        assert_eq!(compute_grid_columns(819.9), 2);
        assert_eq!(compute_grid_columns(820.0), 3);
        assert_eq!(compute_grid_columns(2464.0), 3);

        assert!((compute_grid_cell_width(529.0, 1) - 529.0).abs() < 0.001);
        assert!((compute_grid_cell_width(530.0, 2) - 260.0).abs() < 0.001);
        assert!((compute_grid_cell_width(820.0, 3) - 800.0 / 3.0).abs() < 0.001);
    }

    #[test]
    fn multi_size_viewports_deducting_sidebar_and_queue_produce_exact_metrics() {
        let cases = [
            // (window_w, sidebar, queue, expected_cols, expected_compact)
            (800.0, 0.0, 0.0, 2, true),
            (800.0, SIDEBAR_COLLAPSED_WIDTH, 0.0, 2, true),
            (800.0, SIDEBAR_EXPANDED_WIDTH, 0.0, 1, true),
            (
                800.0,
                SIDEBAR_EXPANDED_WIDTH,
                QUEUE_RUST_DEFAULT_WIDTH,
                1,
                true,
            ),
            (1000.0, 0.0, 0.0, 3, true),
            (1000.0, SIDEBAR_EXPANDED_WIDTH, 0.0, 2, true),
            (
                1000.0,
                SIDEBAR_EXPANDED_WIDTH,
                QUEUE_RUST_DEFAULT_WIDTH,
                1,
                true,
            ),
            (1400.0, 0.0, 0.0, 3, true),
            (1400.0, SIDEBAR_EXPANDED_WIDTH, 0.0, 3, true),
            (
                1400.0,
                SIDEBAR_EXPANDED_WIDTH,
                QUEUE_RUST_DEFAULT_WIDTH,
                2,
                true,
            ),
            (2560.0, 0.0, 0.0, 3, false),
            (2560.0, SIDEBAR_EXPANDED_WIDTH, 0.0, 3, false),
            (
                2560.0,
                SIDEBAR_EXPANDED_WIDTH,
                QUEUE_RUST_DEFAULT_WIDTH,
                3,
                false,
            ),
            (2560.0, SIDEBAR_EXPANDED_WIDTH, QUEUE_REGULAR_WIDTH, 3, true),
        ];

        for (win_w, side_w, queue_w, expected_cols, expected_compact) in cases {
            let page_w = content_width(win_w, side_w, queue_w);
            let layout = compute_sections_layout(page_w, 240.0, true, &[1, 7, 12]);

            assert_eq!(
                layout.columns, expected_cols,
                "win={win_w} side={side_w} queue={queue_w} body={}",
                layout.body_width
            );
            assert_eq!(
                layout.cell_metrics.compact, expected_compact,
                "win={win_w} cell_w={}",
                layout.cell_width
            );
            // Verify non-overlapping horizontal slots in every cell.
            let m = layout.cell_metrics;
            assert!(m.title_x + m.title_width <= m.actions_x + 0.01);
            assert!(m.actions_x + m.actions_width <= m.time_x + 0.01);
            assert!(m.time_x + m.time_width <= m.cell_width + 0.01);
            // Verify section surface & body geometry match QML formulas.
            assert!((layout.surface_width - (page_w - 56.0).max(0.0)).abs() < 0.01);
            assert!((layout.body_width - (page_w - 96.0).max(0.0)).abs() < 0.01);
            assert!((layout.header_text_width - (layout.body_width - 72.0).max(0.0)).abs() < 0.01);
            assert_eq!(
                layout.sections[1].y - (layout.sections[0].y + layout.sections[0].height),
                SECTION_SPACING
            );
            assert_eq!(layout.total_height - layout.footer_y, SECTION_FOOTER_HEIGHT);
        }
    }

    #[test]
    fn measured_pane_breakpoints_and_deep_scroll_reflow() {
        let layout = |width| compute_sections_layout(width, 240.0, true, &[7, 5000, 9]);
        for (width, columns, compact) in [
            (625.0, 1, true),
            (626.0, 2, true),
            (915.0, 2, true),
            (916.0, 3, true),
            (1975.0, 3, true),
            (1976.0, 3, false),
        ] {
            let l = layout(width);
            assert_eq!(l.columns, columns, "{width}");
            assert_eq!(l.cell_metrics.compact, compact, "{width}");
        }
        let old = layout(1975.0);
        let new = layout(1976.0);
        let hero = 122.0;
        let offset = old.sections[1].grid_y + 900.0 * old.sections[1].row_pitch + 5.0 - hero;
        let expected = new.sections[1].grid_y + 900.0 * new.sections[1].row_pitch + 5.0 - hero;
        let reflowed = reflow_scroll_offset(&old, &new, offset, hero);
        assert_eq!(reflowed, expected);
        assert_eq!(reflow_scroll_offset(&new, &old, reflowed, hero), offset);
        let narrow = layout(625.0);
        let expected =
            narrow.sections[1].grid_y + 2700.0 * narrow.sections[1].row_pitch + 5.0 - hero;
        assert_eq!(reflow_scroll_offset(&old, &narrow, offset, hero), expected);
        assert_eq!(reflow_scroll_offset(&old, &narrow, 0.0, hero), 0.0);
    }

    #[test]
    fn song_cell_metrics_match_song_row_qml_literally() {
        let normal = compute_song_cell_metrics(742.67);
        assert!(!normal.compact);
        assert_eq!(normal.row_height, 62.0);
        assert_eq!(normal.number_width, 38.0);
        assert_eq!(normal.cover_size, 40.0);
        assert_eq!(normal.title_x, 94.0);
        assert_eq!(normal.actions_width, 102.0);
        assert_eq!(normal.time_width, 58.0);
        assert!(normal.show_album_column);
        assert!((normal.title_font_size - 14.0).abs() < 0.001);

        let compact = compute_song_cell_metrics(347.0);
        assert!(compact.compact);
        assert_eq!(compact.row_height, 60.0);
        assert_eq!(compact.number_width, 28.0);
        assert_eq!(compact.cover_size, 34.0);
        assert_eq!(compact.title_x, 78.0);
        assert_eq!(compact.actions_width, 84.0);
        assert_eq!(compact.time_width, 38.0);
        assert!(!compact.show_album_column);
        assert_eq!(compact.album_width, 0.0);
        assert!((compact.title_font_size - 12.0).abs() < 0.001);

        // Extreme narrow pane never produces negative widths or NaN.
        let tiny = compute_song_cell_metrics(160.0);
        assert!(tiny.compact);
        assert!(tiny.title_width >= 0.0);
        assert!(tiny.time_x >= 0.0);
        assert!(tiny.cell_width.is_finite());
    }

    #[test]
    fn virtualization_slices_huge_album_and_many_albums_cleanly() {
        // 1 huge 5,000-track album + 200 small albums.
        let mut counts = vec![5_000];
        counts.extend(std::iter::repeat_n(8, 200));

        let layout = compute_sections_layout(1400.0, 240.0, true, &counts);
        assert_eq!(layout.columns, 3);
        assert_eq!(layout.sections.len(), 201);
        // 5000 tracks in 3 cols = 1667 rows.
        assert_eq!(layout.sections[0].row_count, 1667);

        // At top: only section 0 visible, only first ~19 rows mounted (not 1667!).
        let top_slices = compute_visible_sections(&layout, 0.0, 900.0, CACHE_BUFFER_PX);
        assert_eq!(top_slices.len(), 1);
        assert!(top_slices[0].header_visible);
        assert_eq!(top_slices[0].row_start, 0);
        assert!(
            top_slices[0].row_end <= 20,
            "row_end={}",
            top_slices[0].row_end
        );

        // Deep inside mega album: header offscreen, only narrow row window mounted.
        let mid_scroll = 50_000.0;
        let mid_slices = compute_visible_sections(&layout, mid_scroll, 900.0, CACHE_BUFFER_PX);
        assert_eq!(mid_slices.len(), 1);
        assert_eq!(mid_slices[0].section_index, 0);
        assert!(!mid_slices[0].header_visible);
        let row_window = mid_slices[0].row_end - mid_slices[0].row_start;
        assert!(
            row_window > 0 && row_window <= 24,
            "row_window={row_window}"
        );

        // Far down inside the 200 small albums: only ~2-3 albums mounted.
        let tail_scroll = (layout.total_height - 900.0).max(0.0);
        let tail_slices = compute_visible_sections(&layout, tail_scroll, 900.0, CACHE_BUFFER_PX);
        assert!(!tail_slices.is_empty() && tail_slices.len() <= 5);
        assert_eq!(tail_slices.last().unwrap().section_index, 200);
    }

    #[test]
    fn cache_pruning_preserves_visible_and_focused_keys_within_capacity() {
        let cached: Vec<usize> = (0..400).collect();
        let visible: HashSet<usize> = (200..240).collect();
        let prune =
            select_cell_cache_keys_to_prune(&cached, &visible, MAX_CACHED_TRACK_CELLS, Some(5));
        assert_eq!(cached.len() - prune.len(), MAX_CACHED_TRACK_CELLS);
        let prune_set: HashSet<usize> = prune.into_iter().collect();
        for v in &visible {
            assert!(!prune_set.contains(v));
        }
        assert!(!prune_set.contains(&5));
        // Farthest keys (e.g. 0, 399) should be evicted before nearby keys (199).
        assert!(prune_set.contains(&0));
        assert!(prune_set.contains(&399));
        assert!(!prune_set.contains(&199));
    }

    #[test]
    fn artwork_tiers_and_subtitles_match_qml_specs() {
        assert_eq!(small_artwork_pixels(1.0), 128);
        assert_eq!(small_artwork_pixels(1.25), 160);
        assert_eq!(small_artwork_pixels(1.5), 192);
        assert_eq!(small_artwork_pixels(2.0), 256);
        assert_eq!(small_artwork_pixels(30.0), 2400);

        assert_eq!(thumbnail_artwork_pixels(1.0), 64);
        assert_eq!(thumbnail_artwork_pixels(1.5), 96);
        assert_eq!(thumbnail_artwork_pixels(2.0), 128);
        assert_eq!(placeholder_glyph_size(58.0), 29.0);
        assert_eq!(placeholder_glyph_size(80.0), 30.0);

        assert_eq!(
            format_song_subtitle("测试歌手", Some("长中文专辑名"), false),
            "测试歌手"
        );
        assert_eq!(
            format_song_subtitle("测试歌手", Some("长中文专辑名"), true),
            "测试歌手 · 长中文专辑名"
        );
        assert_eq!(
            format_song_subtitle("测试歌手", Some("  "), true),
            "测试歌手"
        );
        assert_eq!(format_song_subtitle("测试歌手", None, true), "测试歌手");
        assert!(should_stack_track_cover(false, 128));
        assert!(should_stack_track_cover(true, 64));
        assert!(!should_stack_track_cover(true, 96));
    }

    #[test]
    fn grid_keyboard_navigation_crosses_sections_and_respects_sticky_hero() {
        // 3 columns: section 0 has 4 tracks (row0: 0,1,2; row1: 3), section 1 has 5 tracks (4,5,6; 7,8)
        let layout = compute_sections_layout(1400.0, 240.0, true, &[4, 5]);
        assert_eq!(layout.columns, 3);
        let slots = build_nav_slots(&[4, 5]);
        assert_eq!(slots.len(), 9);

        assert_eq!(
            resolve_grid_nav_action("down", false, None, &layout, 800.0),
            Some(GridNavAction::MoveTo(0))
        );
        // Row 0 col 1 (idx 1) -> Row 1 has only col 0 (idx 3), clamps cleanly to idx 3.
        assert_eq!(
            resolve_grid_nav_action("down", false, Some(1), &layout, 800.0),
            Some(GridNavAction::MoveTo(3))
        );
        // Row 1 col 0 (idx 3) -> Section 1 row 0 col 0 (idx 4).
        assert_eq!(
            resolve_grid_nav_action("down", false, Some(3), &layout, 800.0),
            Some(GridNavAction::MoveTo(4))
        );
        // Section 1 row 0 col 2 (idx 6) -> Up lands on Section 0 last row clamped to idx 3.
        assert_eq!(
            resolve_grid_nav_action("up", false, Some(6), &layout, 800.0),
            Some(GridNavAction::MoveTo(3))
        );
        // Right/Left/Home/End/Enter/Modifiers.
        assert_eq!(
            resolve_grid_nav_action("right", false, Some(3), &layout, 800.0),
            Some(GridNavAction::MoveTo(4))
        );
        assert_eq!(
            resolve_grid_nav_action("left", false, Some(0), &layout, 800.0),
            Some(GridNavAction::MoveTo(0))
        );
        assert_eq!(
            resolve_grid_nav_action("home", false, Some(7), &layout, 800.0),
            Some(GridNavAction::MoveTo(0))
        );
        assert_eq!(
            resolve_grid_nav_action("end", false, Some(1), &layout, 800.0),
            Some(GridNavAction::MoveTo(8))
        );
        assert_eq!(
            resolve_grid_nav_action("enter", false, Some(5), &layout, 800.0),
            Some(GridNavAction::ActivateSelected)
        );
        assert_eq!(
            resolve_grid_nav_action("enter", true, Some(5), &layout, 800.0),
            None
        );
        assert_eq!(
            resolve_grid_nav_action(
                "down",
                false,
                None,
                &compute_sections_layout(1400.0, 240.0, false, &[]),
                800.0
            ),
            None
        );

        // Reveal logic protects against hiding under the sticky hero (`hero_height = 122`).
        assert_eq!(
            scroll_target_for_rect(300.0, 800.0, 122.0, 350.0, 60.0, 2000.0),
            Some(228.0)
        );
        assert_eq!(
            scroll_target_for_rect(300.0, 800.0, 122.0, 1080.0, 60.0, 2000.0),
            Some(340.0)
        );
        assert_eq!(
            scroll_target_for_rect(300.0, 800.0, 122.0, 500.0, 60.0, 2000.0),
            None
        );
        assert!(!should_play_on_click(1, true));
        assert!(!should_play_on_click(2, false));
        assert!(should_play_on_click(2, true));
    }

    #[test]
    fn cell_origin_qml_constants_and_extreme_narrow_guards() {
        assert_eq!(SECTION_SPACING, 26.0);
        assert_eq!(CACHE_BUFFER_PX, 220.0);
        assert_eq!(SECTION_SURFACE_X, 28.0);
        assert_eq!(SECTION_SURFACE_WIDTH_DEDUCTION, 56.0);
        assert_eq!(SECTION_SURFACE_RADIUS, 24.0);
        assert_eq!(SECTION_SURFACE_BG_RGBA, 0xFF_FF_FF_22);
        assert_eq!(SECTION_BODY_PAD_X, 48.0);
        assert_eq!(SECTION_BODY_PAD_Y, 20.0);
        assert_eq!(SECTION_BODY_WIDTH_DEDUCTION, 96.0);
        assert_eq!(SECTION_BODY_SPACING, 16.0);
        assert_eq!(SECTION_HEADER_GAP, 13.0);
        assert_eq!(SECTION_COVER_SIZE, 58.0);
        assert_eq!(SECTION_COVER_RADIUS, 10.0);
        assert_eq!(SECTION_TITLE_FONT_SIZE, 21.0);
        assert_eq!(SECTION_COUNT_FONT_SIZE, 12.0);
        assert_eq!(SECTION_TITLE_COLOR_RGB, 0xF5_F8F6);
        assert_eq!(SECTION_COUNT_COLOR_RGB, 0xC2_CBD1);
        assert_eq!(ARTIST_BACKDROP_BASE_RGB, 0x25_3A35);
        assert_eq!(SECTION_FOOTER_HEIGHT, 32.0);
        assert_eq!(SONG_ROW_PRIMARY_TEXT_RGB, 0xF0_F4F6);
        assert_eq!(SONG_ROW_SECONDARY_TEXT_RGB, 0xC2_CBD1);
        assert_eq!(SONG_ROW_MUTED_TEXT_RGB, 0xAA_B8C4);
        assert_eq!(SONG_ROW_CURRENT_BG_RGBA, 0x6B_74_7D_45);
        assert_eq!(SONG_ROW_HOVER_BG_RGBA, 0xFF_FF_FF_16);
        assert_eq!(SONG_ROW_CURRENT_ACCENT_RGB, 0xB5_BDC5);
        assert_eq!(PLACEHOLDER_SURFACE_RGB, 0x85_97A5);
        assert_eq!(PLACEHOLDER_GLYPH_RGBA, 0xFF_FF_FF_E0);

        let layout = compute_sections_layout(1400.0, 240.0, true, &[7]);
        let sec = &layout.sections[0];
        let (c0x, c0y) = compute_cell_origin(&layout, sec, 0);
        let (c1x, c1y) = compute_cell_origin(&layout, sec, 1);
        let (c3x, c3y) = compute_cell_origin(&layout, sec, 3);
        assert!((c0x - SECTION_BODY_PAD_X).abs() < 0.001);
        assert!((c1x - (c0x + layout.cell_width + GRID_GAP)).abs() < 0.001);
        assert!((c0y - c1y).abs() < 0.001);
        assert!((c3x - c0x).abs() < 0.001);
        assert!((c3y - (c0y + layout.cell_metrics.row_height + GRID_GAP)).abs() < 0.001);

        // Extreme narrow and invalid dimensions never produce negative or NaN values.
        for pw in [0.0, -10.0, 40.0, 80.0, 200.0, f32::NAN] {
            let l = compute_sections_layout(pw, 240.0, false, &[2]);
            assert!(l.surface_width >= 0.0 && l.surface_width.is_finite());
            assert!(l.body_width >= 0.0 && l.body_width.is_finite());
            assert!(l.cell_width >= 0.0 && l.cell_width.is_finite());
            assert!(l.total_height >= SECTION_FOOTER_HEIGHT && l.total_height.is_finite());
            assert!(l.cell_metrics.title_width >= 0.0);
        }
    }
}
