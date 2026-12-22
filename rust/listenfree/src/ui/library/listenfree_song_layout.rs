//! Pure layout, responsive breakpoint, keyboard navigation, and row-key
//! helpers for the ListenFree-style local Songs page.
//!
//! Kept free of `gpui` and `meliora_*` imports so it can be unit-tested
//! directly with `rustc --edition=2024 --test -D warnings`.

/// Horizontal padding around the songs header and table (`LibraryPage.qml`: `x: 28`, `width: page.width - 56`).
pub(crate) const PAGE_HORIZONTAL_PADDING: f32 = 28.0;
/// Extra left/right inset for the page title so title aligns at `28 + 10 = 38px`.
pub(crate) const PAGE_TITLE_LEFT_PAD_EXTRA: f32 = 10.0;
/// Top padding for the page title (`LibraryPage.qml`: `y: 18`).
pub(crate) const PAGE_HEADER_TOP_PADDING: f32 = 18.0;
/// Bottom padding between page title row and song table column headers.
pub(crate) const PAGE_HEADER_BOTTOM_PADDING: f32 = 16.0;
/// Title font size (`LibraryPage.qml`: `font.pixelSize: 24`).
pub(crate) const PAGE_TITLE_FONT_SIZE: f32 = 24.0;
/// Gap between title and inline track count (`LibraryPage.qml`: `titleLabel.width + 10`).
pub(crate) const PAGE_COUNT_GAP: f32 = 10.0;
/// Track count font size (`LibraryPage.qml`: `font.pixelSize: 12`).
pub(crate) const PAGE_COUNT_FONT_SIZE: f32 = 12.0;

/// Width threshold below which the song table switches to compact layout (`SongTable.qml`: `width < 620`).
pub(crate) const COMPACT_BREAKPOINT_WIDTH: f32 = 620.0;
/// Song table column header height (`SongTable.qml`: `height: 34`).
pub(crate) const HEADER_HEIGHT: f32 = 34.0;
/// Standard row height (`SongRow.qml`: `62`).
pub(crate) const NORMAL_ROW_HEIGHT: f32 = 62.0;
/// Compact row height (`SongRow.qml`: `60`).
pub(crate) const COMPACT_ROW_HEIGHT: f32 = 60.0;
/// Row pill corner radius (`SongRow.qml`: `radius: 10`).
pub(crate) const ROW_RADIUS: f32 = 10.0;
/// Cover thumbnail corner radius (`SongRow.qml`: `cornerRadius: 7`).
pub(crate) const COVER_RADIUS: f32 = 7.0;
/// Standard cover square size (`SongRow.qml`: `40`).
pub(crate) const NORMAL_COVER_SIZE: f32 = 40.0;
/// Compact cover square size (`SongRow.qml`: `34`).
pub(crate) const COMPACT_COVER_SIZE: f32 = 34.0;
/// Standard `#` / play button slot width (`SongRow.qml`: `38`).
pub(crate) const NORMAL_NUMBER_WIDTH: f32 = 38.0;
/// Compact `#` / play button slot width (`SongRow.qml`: `28`).
pub(crate) const COMPACT_NUMBER_WIDTH: f32 = 28.0;
/// Space between `#` column and cover (`SongRow.qml`: `x: numberWidth + 6`).
pub(crate) const COVER_GAP_LEFT: f32 = 6.0;
/// Space between cover and title column (`SongRow.qml`: `titleX: numberWidth + coverSize + 16`).
pub(crate) const TITLE_GAP_LEFT: f32 = 10.0;
/// Standard reserved hover action slot width (`SongRow.qml`: `102`).
pub(crate) const NORMAL_ACTION_WIDTH: f32 = 102.0;
/// Compact reserved hover action slot width (`SongRow.qml`: `84`).
pub(crate) const COMPACT_ACTION_WIDTH: f32 = 84.0;
/// Standard duration column width (`SongRow.qml`: `58`).
pub(crate) const NORMAL_TIME_WIDTH: f32 = 58.0;
/// Compact duration column width (`SongRow.qml`: `38`).
pub(crate) const COMPACT_TIME_WIDTH: f32 = 38.0;
/// Left padding inside the duration column matching header/row cell spacing.
pub(crate) const TIME_PADDING_LEFT: f32 = 8.0;
/// Trailing horizontal inset (`SongRow.qml`: `width - timeWidth - 8`).
pub(crate) const RIGHT_PAD: f32 = 8.0;
/// Default border-box width for the duration column in normal mode (`58 + 8 + 8 = 74`).
pub(crate) const NORMAL_DURATION_COLUMN_WIDTH: f32 =
    NORMAL_TIME_WIDTH + TIME_PADDING_LEFT + RIGHT_PAD;
/// Minimum border-box width for the duration column in compact mode (`38 + 8 + 8 = 54`).
pub(crate) const COMPACT_DURATION_MIN_WIDTH: f32 =
    COMPACT_TIME_WIDTH + TIME_PADDING_LEFT + RIGHT_PAD;
/// Minimum album column width in standard mode (`SongTable.qml`: `Math.max(115, width * 0.23)`).
pub(crate) const ALBUM_MIN_WIDTH: f32 = 115.0;
/// Fallback PageUp/PageDown row count before the list viewport has measured height.
pub(crate) const DEFAULT_PAGE_STEP: usize = 10;

/// Exact geometry values derived for either normal or compact song-row mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SongMetrics {
    pub(crate) compact: bool,
    pub(crate) header_height: f32,
    pub(crate) row_height: f32,
    pub(crate) row_radius: f32,
    pub(crate) number_width: f32,
    pub(crate) cover_gap_left: f32,
    pub(crate) cover_size: f32,
    pub(crate) cover_radius: f32,
    pub(crate) title_gap_left: f32,
    pub(crate) action_width: f32,
    pub(crate) time_width: f32,
    pub(crate) time_pad_left: f32,
    pub(crate) right_pad: f32,
    pub(crate) album_min_width: f32,
    pub(crate) title_font_size: f32,
    pub(crate) subtitle_font_size: f32,
    pub(crate) album_font_size: f32,
    pub(crate) time_font_size: f32,
    pub(crate) number_font_size: f32,
}

/// Logical navigation action produced by a song-table key press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SongNavAction {
    MoveTo(usize),
    ActivateSelected,
}

/// Returns `true` when the laid-out song table width falls below the `620px` compact breakpoint.
/// Non-positive or NaN widths stay non-compact until layout measures a real width.
pub(crate) fn is_compact_width(table_width: f32) -> bool {
    table_width.is_finite() && table_width > 0.0 && table_width < COMPACT_BREAKPOINT_WIDTH
}

/// Computes all song-row metrics matching ListenFree's `SongTable.qml` and `SongRow.qml`.
pub(crate) fn compute_song_metrics(compact: bool) -> SongMetrics {
    if compact {
        SongMetrics {
            compact: true,
            header_height: HEADER_HEIGHT,
            row_height: COMPACT_ROW_HEIGHT,
            row_radius: ROW_RADIUS,
            number_width: COMPACT_NUMBER_WIDTH,
            cover_gap_left: COVER_GAP_LEFT,
            cover_size: COMPACT_COVER_SIZE,
            cover_radius: COVER_RADIUS,
            title_gap_left: TITLE_GAP_LEFT,
            action_width: COMPACT_ACTION_WIDTH,
            time_width: COMPACT_TIME_WIDTH,
            time_pad_left: TIME_PADDING_LEFT,
            right_pad: RIGHT_PAD,
            album_min_width: 0.0,
            title_font_size: 12.0,
            subtitle_font_size: 11.0,
            album_font_size: 12.0,
            time_font_size: 11.0,
            number_font_size: 12.0,
        }
    } else {
        SongMetrics {
            compact: false,
            header_height: HEADER_HEIGHT,
            row_height: NORMAL_ROW_HEIGHT,
            row_radius: ROW_RADIUS,
            number_width: NORMAL_NUMBER_WIDTH,
            cover_gap_left: COVER_GAP_LEFT,
            cover_size: NORMAL_COVER_SIZE,
            cover_radius: COVER_RADIUS,
            title_gap_left: TITLE_GAP_LEFT,
            action_width: NORMAL_ACTION_WIDTH,
            time_width: NORMAL_TIME_WIDTH,
            time_pad_left: TIME_PADDING_LEFT,
            right_pad: RIGHT_PAD,
            album_min_width: ALBUM_MIN_WIDTH,
            title_font_size: 14.0,
            subtitle_font_size: 11.0,
            album_font_size: 12.0,
            time_font_size: 11.0,
            number_font_size: 12.0,
        }
    }
}

/// Computes the rendered border-box width of the duration column so header, rows, and
/// persisted resize widths stay aligned while preserving the minimum content floor.
pub(crate) fn duration_column_width(
    saved_width: f32,
    time_width: f32,
    time_pad_left: f32,
    right_pad: f32,
) -> f32 {
    let base_time = if time_width.is_finite() && time_width > 0.0 {
        time_width
    } else {
        NORMAL_TIME_WIDTH
    };
    let pad_left = if time_pad_left.is_finite() && time_pad_left >= 0.0 {
        time_pad_left
    } else {
        TIME_PADDING_LEFT
    };
    let pad_right = if right_pad.is_finite() && right_pad >= 0.0 {
        right_pad
    } else {
        RIGHT_PAD
    };
    let min_box_width = base_time + pad_left + pad_right;
    if saved_width.is_finite() && saved_width > 0.0 {
        saved_width.max(min_box_width)
    } else {
        min_box_width
    }
}

/// Formats the second line under the song title (`SongRow.qml` line 108).
/// Compact mode appends ` · <album>` only when an album name is present.
pub(crate) fn format_song_subtitle(artist: &str, album: &str, compact: bool) -> String {
    if compact && !album.trim().is_empty() {
        format!("{artist} · {album}")
    } else {
        artist.to_owned()
    }
}

/// Resolves a track's index in the current sorted snapshot by stable track ID.
/// Never falls back to `0` so stale/deleted IDs cannot play a different track.
pub(crate) fn find_track_index_by_id(
    items: &[(i64, Option<i64>, String)],
    target_id: i64,
) -> Option<usize> {
    items.iter().position(|(row_id, _, _)| *row_id == target_id)
}

/// Computes the number of rows moved by `PageUp` / `PageDown`.
pub(crate) fn page_step_for_viewport(viewport_height: f32, row_height: f32) -> usize {
    if !viewport_height.is_finite()
        || !row_height.is_finite()
        || viewport_height <= 0.0
        || row_height <= 0.0
    {
        return DEFAULT_PAGE_STEP;
    }
    ((viewport_height / row_height).floor() as usize).max(1)
}

/// Maps a key press inside the song table to a navigation or activation action.
/// Modified keystrokes (Ctrl/Alt/Shift/Platform/Fn) are left to global shortcuts.
pub(crate) fn resolve_song_nav_action(
    key: &str,
    has_shortcut_modifier: bool,
    current: Option<usize>,
    len: usize,
    viewport_height: f32,
    row_height: f32,
) -> Option<SongNavAction> {
    if has_shortcut_modifier || len == 0 {
        return None;
    }

    let last = len - 1;
    let step = page_step_for_viewport(viewport_height, row_height);

    match key {
        "up" => Some(SongNavAction::MoveTo(
            current.map_or(last, |idx| idx.min(last).saturating_sub(1)),
        )),
        "down" => Some(SongNavAction::MoveTo(
            current.map_or(0, |idx| idx.min(last).saturating_add(1).min(last)),
        )),
        "home" => Some(SongNavAction::MoveTo(0)),
        "end" => Some(SongNavAction::MoveTo(last)),
        "pageup" => Some(SongNavAction::MoveTo(
            current.map_or(0, |idx| idx.min(last).saturating_sub(step)),
        )),
        "pagedown" => {
            Some(SongNavAction::MoveTo(current.map_or(0, |idx| {
                idx.min(last).saturating_add(step).min(last)
            })))
        }
        "enter" => current
            .filter(|idx| *idx < len)
            .map(|_| SongNavAction::ActivateSelected),
        _ => None,
    }
}

/// Single click only selects; double click (or higher) plays when the row is available.
pub(crate) fn should_play_on_click(click_count: usize, is_available: bool) -> bool {
    click_count >= 2 && is_available
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title_start(m: &SongMetrics) -> f32 {
        m.number_width + m.cover_gap_left + m.cover_size + m.title_gap_left
    }

    #[test]
    fn page_header_constants_match_library_page_qml() {
        assert_eq!(PAGE_HORIZONTAL_PADDING, 28.0);
        assert_eq!(PAGE_HORIZONTAL_PADDING + PAGE_TITLE_LEFT_PAD_EXTRA, 38.0);
        assert_eq!(PAGE_HEADER_TOP_PADDING, 18.0);
        assert_eq!(PAGE_HEADER_BOTTOM_PADDING, 16.0);
        assert_eq!(PAGE_TITLE_FONT_SIZE, 24.0);
        assert_eq!(PAGE_COUNT_GAP, 10.0);
        assert_eq!(PAGE_COUNT_FONT_SIZE, 12.0);
    }

    #[test]
    fn normal_and_compact_metrics_match_listenfree_qml() {
        let normal = compute_song_metrics(false);
        assert_eq!(normal.header_height, 34.0);
        assert_eq!(normal.row_height, 62.0);
        assert_eq!(normal.row_radius, 10.0);
        assert_eq!(normal.cover_size, 40.0);
        assert_eq!(normal.cover_radius, 7.0);
        assert_eq!(normal.number_width, 38.0);
        assert_eq!(normal.action_width, 102.0);
        assert_eq!(normal.time_width, 58.0);
        assert_eq!(normal.time_pad_left, 8.0);
        assert_eq!(normal.album_min_width, 115.0);
        assert_eq!(normal.title_font_size, 14.0);
        assert_eq!(title_start(&normal), 94.0);

        let compact = compute_song_metrics(true);
        assert_eq!(compact.header_height, 34.0);
        assert_eq!(compact.row_height, 60.0);
        assert_eq!(compact.row_radius, 10.0);
        assert_eq!(compact.cover_size, 34.0);
        assert_eq!(compact.cover_radius, 7.0);
        assert_eq!(compact.number_width, 28.0);
        assert_eq!(compact.action_width, 84.0);
        assert_eq!(compact.time_width, 38.0);
        assert_eq!(compact.time_pad_left, 8.0);
        assert_eq!(compact.album_min_width, 0.0);
        assert_eq!(compact.title_font_size, 12.0);
        assert_eq!(title_start(&compact), 78.0);
    }

    #[test]
    fn duration_column_width_tracks_persisted_width_and_enforces_floor() {
        let normal = compute_song_metrics(false);
        let compact = compute_song_metrics(true);

        // Default border-box widths match time_width + left/right padding.
        assert_eq!(NORMAL_DURATION_COLUMN_WIDTH, 74.0);
        assert_eq!(COMPACT_DURATION_MIN_WIDTH, 54.0);
        assert_eq!(
            duration_column_width(
                NORMAL_DURATION_COLUMN_WIDTH,
                normal.time_width,
                normal.time_pad_left,
                normal.right_pad,
            ),
            74.0
        );

        // Reordered & widened duration persists consistently across restart and compact mode.
        assert_eq!(
            duration_column_width(
                180.0,
                normal.time_width,
                normal.time_pad_left,
                normal.right_pad
            ),
            180.0
        );
        assert_eq!(
            duration_column_width(
                180.0,
                compact.time_width,
                compact.time_pad_left,
                compact.right_pad,
            ),
            180.0
        );

        // Shrinking below the floor (e.g. COLUMN_MIN_WIDTH=50) or invalid saved values clamp safely.
        for low in [50.0, 0.0, -10.0, f32::NAN, f32::INFINITY] {
            assert_eq!(
                duration_column_width(
                    low,
                    normal.time_width,
                    normal.time_pad_left,
                    normal.right_pad,
                ),
                74.0
            );
            assert_eq!(
                duration_column_width(
                    low,
                    compact.time_width,
                    compact.time_pad_left,
                    compact.right_pad,
                ),
                54.0
            );
        }

        // Invalid layout padding/time inputs fall back cleanly to positive defaults.
        assert_eq!(
            duration_column_width(0.0, f32::NAN, -1.0, f32::INFINITY),
            74.0
        );
    }

    #[test]
    fn compact_breakpoint_handles_edges_and_unmeasured_widths() {
        assert!(!is_compact_width(0.0));
        assert!(!is_compact_width(-100.0));
        assert!(!is_compact_width(f32::NAN));
        assert!(!is_compact_width(f32::INFINITY));
        assert!(is_compact_width(1.0));
        assert!(is_compact_width(619.9));
        assert!(!is_compact_width(620.0));
        assert!(!is_compact_width(1200.0));
    }

    #[test]
    fn subtitle_merges_album_only_in_compact_mode_when_present() {
        assert_eq!(
            format_song_subtitle("测试歌手", "测试专辑名称很长", false),
            "测试歌手"
        );
        assert_eq!(
            format_song_subtitle("测试歌手", "测试专辑名称很长", true),
            "测试歌手 · 测试专辑名称很长"
        );
        assert_eq!(format_song_subtitle("测试歌手", "", true), "测试歌手");
        assert_eq!(format_song_subtitle("测试歌手", "   ", true), "测试歌手");
    }

    #[test]
    fn find_track_index_by_id_tracks_resorts_and_rejects_stale_ids() {
        let sorted_a = vec![
            (10, Some(1), "/a.flac".to_owned()),
            (20, Some(1), "/b.flac".to_owned()),
            (30, Some(2), "/c.flac".to_owned()),
        ];
        let sorted_b = vec![
            (30, Some(2), "/c.flac".to_owned()),
            (10, Some(1), "/a.flac".to_owned()),
        ];

        assert_eq!(find_track_index_by_id(&sorted_a, 20), Some(1));
        assert_eq!(find_track_index_by_id(&sorted_a, 30), Some(2));
        // After re-sorting, same ID resolves to its new row index.
        assert_eq!(find_track_index_by_id(&sorted_b, 30), Some(0));
        assert_eq!(find_track_index_by_id(&sorted_b, 10), Some(1));
        // Deleted track never falls back to index 0.
        assert_eq!(find_track_index_by_id(&sorted_b, 20), None);
        assert_eq!(find_track_index_by_id(&[], 10), None);
    }

    #[test]
    fn keyboard_navigation_clamps_and_respects_modifiers() {
        assert_eq!(
            resolve_song_nav_action("down", false, None, 5, 310.0, 62.0),
            Some(SongNavAction::MoveTo(0))
        );
        assert_eq!(
            resolve_song_nav_action("up", false, None, 5, 310.0, 62.0),
            Some(SongNavAction::MoveTo(4))
        );
        assert_eq!(
            resolve_song_nav_action("up", false, Some(0), 5, 310.0, 62.0),
            Some(SongNavAction::MoveTo(0))
        );
        assert_eq!(
            resolve_song_nav_action("down", false, Some(4), 5, 310.0, 62.0),
            Some(SongNavAction::MoveTo(4))
        );
        assert_eq!(
            resolve_song_nav_action("home", false, Some(3), 5, 310.0, 62.0),
            Some(SongNavAction::MoveTo(0))
        );
        assert_eq!(
            resolve_song_nav_action("end", false, Some(1), 5, 310.0, 62.0),
            Some(SongNavAction::MoveTo(4))
        );
        // 310 / 62 = 5 rows per page.
        assert_eq!(
            resolve_song_nav_action("pagedown", false, Some(1), 20, 310.0, 62.0),
            Some(SongNavAction::MoveTo(6))
        );
        assert_eq!(
            resolve_song_nav_action("pageup", false, Some(2), 20, 310.0, 62.0),
            Some(SongNavAction::MoveTo(0))
        );
        // Enter requires a valid in-bounds selection.
        assert_eq!(
            resolve_song_nav_action("enter", false, None, 5, 310.0, 62.0),
            None
        );
        assert_eq!(
            resolve_song_nav_action("enter", false, Some(5), 5, 310.0, 62.0),
            None
        );
        assert_eq!(
            resolve_song_nav_action("enter", false, Some(2), 5, 310.0, 62.0),
            Some(SongNavAction::ActivateSelected)
        );
        // Empty list and modified shortcuts produce no action.
        assert_eq!(
            resolve_song_nav_action("down", false, None, 0, 310.0, 62.0),
            None
        );
        assert_eq!(
            resolve_song_nav_action("down", true, Some(0), 5, 310.0, 62.0),
            None
        );
        assert_eq!(
            resolve_song_nav_action("space", false, Some(0), 5, 310.0, 62.0),
            None
        );
        assert_eq!(
            resolve_song_nav_action("down", false, Some(99), 5, 310.0, 62.0),
            Some(SongNavAction::MoveTo(4))
        );
        assert_eq!(
            resolve_song_nav_action("up", false, Some(99), 5, 310.0, 62.0),
            Some(SongNavAction::MoveTo(3))
        );
    }

    #[test]
    fn page_step_falls_back_cleanly_on_invalid_dimensions() {
        assert_eq!(page_step_for_viewport(0.0, 62.0), DEFAULT_PAGE_STEP);
        assert_eq!(page_step_for_viewport(-20.0, 62.0), DEFAULT_PAGE_STEP);
        assert_eq!(page_step_for_viewport(300.0, 0.0), DEFAULT_PAGE_STEP);
        assert_eq!(page_step_for_viewport(f32::NAN, 62.0), DEFAULT_PAGE_STEP);
        assert_eq!(page_step_for_viewport(20.0, 62.0), 1);
        assert_eq!(page_step_for_viewport(600.0, 60.0), 10);
    }

    #[test]
    fn click_play_gating_requires_double_click_and_availability() {
        assert!(!should_play_on_click(0, true));
        assert!(!should_play_on_click(1, true));
        assert!(!should_play_on_click(1, false));
        assert!(!should_play_on_click(2, false));
        assert!(should_play_on_click(2, true));
        assert!(should_play_on_click(3, true));
    }
}
