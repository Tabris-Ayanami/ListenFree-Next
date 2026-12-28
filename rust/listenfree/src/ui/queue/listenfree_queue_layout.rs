//! Pure layout, responsive breakpoint, duration-summary, click-gating, and
//! live-index helpers for the ListenFree-style playback queue panel.
//!
//! Kept free of `gpui` and `meliora_*` imports so it can be unit-tested
//! directly with `rustc --edition=2024 --test -D warnings`.

/// Regular drawer width from ListenFree `AppShell.qml` (`width: 390`).
pub(crate) const PANEL_REGULAR_WIDTH: f32 = 390.0;
/// Maximum drawer width in detail / now-playing mode (`Math.min(520, parent.width)`).
#[cfg(test)]
pub(crate) const PANEL_DETAIL_MAX_WIDTH: f32 = 520.0;

/// Header horizontal padding in regular/detail widths (`QueuePanel.qml`: `x: 20`).
pub(crate) const HEADER_PADDING_X_REGULAR: f32 = 20.0;
/// Tighter header horizontal padding for narrow sidebar widths (`< 340px`).
pub(crate) const HEADER_PADDING_X_NARROW: f32 = 16.0;
/// Header vertical padding (`QueuePanel.qml`: `y: 14`).
pub(crate) const HEADER_PADDING_TOP: f32 = 14.0;
/// Header bottom padding before the divider.
pub(crate) const HEADER_PADDING_BOTTOM: f32 = 12.0;
/// Header title size (`QueuePanel.qml`: `font.pixelSize: 20`).
pub(crate) const HEADER_TITLE_FONT_SIZE: f32 = 20.0;
/// Space between title and inline count (`QueuePanel.qml`: `leftMargin: 9`).
pub(crate) const HEADER_COUNT_GAP: f32 = 9.0;
/// Inline count / duration text size (`QueuePanel.qml`: `font.pixelSize: 12`).
pub(crate) const HEADER_COUNT_FONT_SIZE: f32 = 12.0;
/// Header pill button height (`QueuePanel.qml`: `height: 30`).
pub(crate) const HEADER_PILL_HEIGHT: f32 = 30.0;
/// Header pill corner radius (`QueuePanel.qml`: `radius: 15`).
pub(crate) const HEADER_PILL_RADIUS: f32 = 15.0;
/// Header pill label font size (`QueuePanel.qml`: `font.pixelSize: 11`).
pub(crate) const HEADER_PILL_FONT_SIZE: f32 = 11.0;
/// Gap between header pill buttons (`QueuePanel.qml`: `spacing: 7`).
pub(crate) const HEADER_PILL_GAP: f32 = 7.0;

/// Divider inset matching the header margin (`QueuePanel.qml`: `x: 20`).
pub(crate) const DIVIDER_INSET_REGULAR: f32 = 20.0;
/// Tighter divider inset for narrow sidebar widths (`< 340px`).
pub(crate) const DIVIDER_INSET_NARROW: f32 = 16.0;

/// List horizontal padding (`QueuePanel.qml`: `x: 12`).
pub(crate) const LIST_PADDING_X_REGULAR: f32 = 12.0;
/// Tighter list horizontal padding for narrow sidebar widths (`< 340px`).
pub(crate) const LIST_PADDING_X_NARROW: f32 = 8.0;
/// Space between divider and first row (`QueuePanel.qml`: `y: 74` vs divider `66`).
pub(crate) const LIST_PADDING_TOP: f32 = 8.0;
/// Bottom breathing space under the list container.
pub(crate) const LIST_PADDING_BOTTOM: f32 = 10.0;

/// Width below which header/list switch to narrow insets and hide inline hover actions.
pub(crate) const NARROW_PANEL_BREAKPOINT: f32 = 340.0;
/// Width at or above which title/count and pill buttons fit on one row
/// (`QueuePanel.qml` renders a single-row header at `390px`).
pub(crate) const SINGLE_ROW_HEADER_BREAKPOINT: f32 = 350.0;
/// Row width threshold matching ListenFree `SongRow.qml` (`compact: width < 620`).
pub(crate) const COMPACT_ROW_BREAKPOINT: f32 = 620.0;

/// Fixed uniform slot stride matching `SongRow.qml` (`60–62px`) and preserving exact
/// hit-testing for `drag_drop::calculate_drop_target`.
pub(crate) const QUEUE_SLOT_HEIGHT: f32 = 62.0;
/// Vertical inset inside each fixed slot, producing a `3px` visual gap between pills
/// (`QueuePanel.qml`: `spacing: 3`).
pub(crate) const ROW_PILL_GAP_Y: f32 = 1.5;
/// Row pill corner radius (`SongRow.qml`: `radius: 10`).
pub(crate) const ROW_RADIUS: f32 = 10.0;
/// Cover thumbnail corner radius (`SongRow.qml`: `cornerRadius: 7`).
pub(crate) const COVER_RADIUS: f32 = 7.0;
/// Empty-state font size (`QueuePanel.qml`: `font.pixelSize: 13`).
pub(crate) const EMPTY_FONT_SIZE: f32 = 13.0;
/// Minimum scroll delta in logical px before triggering a scroll/notify on locate.
pub(crate) const MIN_LOCATE_DELTA_PX: f32 = 0.1;

/// Responsive presentation mode derived from the laid-out queue panel width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct QueueLayoutMode {
    pub(crate) narrow_panel: bool,
    pub(crate) single_row_header: bool,
    pub(crate) compact_rows: bool,
}

impl QueueLayoutMode {
    /// Derives the layout mode from the panel's laid-out width.
    /// Non-positive or non-finite widths fall back to `PANEL_REGULAR_WIDTH` (`390px`).
    pub(crate) fn from_panel_width(panel_width: f32) -> Self {
        let width = if panel_width.is_finite() && panel_width > 0.0 {
            panel_width
        } else {
            PANEL_REGULAR_WIDTH
        };
        let narrow_panel = width < NARROW_PANEL_BREAKPOINT;
        let single_row_header = width >= SINGLE_ROW_HEADER_BREAKPOINT;
        let list_pad_x = if narrow_panel {
            LIST_PADDING_X_NARROW
        } else {
            LIST_PADDING_X_REGULAR
        };
        let row_width = (width - 2.0 * list_pad_x).max(0.0);
        let compact_rows = row_width < COMPACT_ROW_BREAKPOINT;

        Self {
            narrow_panel,
            single_row_header,
            compact_rows,
        }
    }

    pub(crate) fn header_pad_x(self) -> f32 {
        if self.narrow_panel {
            HEADER_PADDING_X_NARROW
        } else {
            HEADER_PADDING_X_REGULAR
        }
    }

    pub(crate) fn divider_inset(self) -> f32 {
        if self.narrow_panel {
            DIVIDER_INSET_NARROW
        } else {
            DIVIDER_INSET_REGULAR
        }
    }

    pub(crate) fn list_pad_x(self) -> f32 {
        if self.narrow_panel {
            LIST_PADDING_X_NARROW
        } else {
            LIST_PADDING_X_REGULAR
        }
    }
}

/// Geometry values for a queue row derived from [`QueueLayoutMode`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct QueueRowMetrics {
    pub(crate) compact_rows: bool,
    pub(crate) show_inline_actions: bool,
    pub(crate) show_album_column: bool,
    pub(crate) slot_height: f32,
    pub(crate) pill_gap_y: f32,
    pub(crate) row_radius: f32,
    pub(crate) number_width: f32,
    pub(crate) cover_gap_left: f32,
    pub(crate) cover_size: f32,
    pub(crate) cover_radius: f32,
    pub(crate) title_gap_left: f32,
    pub(crate) action_width: f32,
    pub(crate) album_min_width: f32,
    pub(crate) time_width: f32,
    pub(crate) time_gap_left: f32,
    pub(crate) remove_width: f32,
    pub(crate) right_pad: f32,
    pub(crate) title_font_size: f32,
    pub(crate) subtitle_font_size: f32,
    pub(crate) album_font_size: f32,
    pub(crate) time_font_size: f32,
    pub(crate) number_font_size: f32,
}

/// Computes row geometry for narrow (`<340px`), compact (`340..620px` row), and wide (`>=620px` row).
pub(crate) fn compute_row_metrics(mode: QueueLayoutMode) -> QueueRowMetrics {
    if mode.narrow_panel {
        QueueRowMetrics {
            compact_rows: true,
            show_inline_actions: false,
            show_album_column: false,
            slot_height: QUEUE_SLOT_HEIGHT,
            pill_gap_y: ROW_PILL_GAP_Y,
            row_radius: ROW_RADIUS,
            number_width: 24.0,
            cover_gap_left: 4.0,
            cover_size: 32.0,
            cover_radius: COVER_RADIUS,
            title_gap_left: 8.0,
            action_width: 0.0,
            album_min_width: 0.0,
            time_width: 36.0,
            time_gap_left: 4.0,
            remove_width: 26.0,
            right_pad: 4.0,
            title_font_size: 12.0,
            subtitle_font_size: 11.0,
            album_font_size: 12.0,
            time_font_size: 11.0,
            number_font_size: 12.0,
        }
    } else if mode.compact_rows {
        QueueRowMetrics {
            compact_rows: true,
            show_inline_actions: true,
            show_album_column: false,
            slot_height: QUEUE_SLOT_HEIGHT,
            pill_gap_y: ROW_PILL_GAP_Y,
            row_radius: ROW_RADIUS,
            number_width: 28.0,
            cover_gap_left: 6.0,
            cover_size: 34.0,
            cover_radius: COVER_RADIUS,
            title_gap_left: 10.0,
            // Two inline actions (Like + Play next) at 28px each; no fake Download action.
            action_width: 56.0,
            album_min_width: 0.0,
            time_width: 38.0,
            time_gap_left: 6.0,
            remove_width: 30.0,
            right_pad: 6.0,
            title_font_size: 12.0,
            subtitle_font_size: 11.0,
            album_font_size: 12.0,
            time_font_size: 11.0,
            number_font_size: 12.0,
        }
    } else {
        QueueRowMetrics {
            compact_rows: false,
            show_inline_actions: true,
            show_album_column: true,
            slot_height: QUEUE_SLOT_HEIGHT,
            pill_gap_y: ROW_PILL_GAP_Y,
            row_radius: ROW_RADIUS,
            number_width: 38.0,
            cover_gap_left: 6.0,
            cover_size: 40.0,
            cover_radius: COVER_RADIUS,
            title_gap_left: 10.0,
            action_width: 64.0,
            album_min_width: 115.0,
            time_width: 58.0,
            time_gap_left: 8.0,
            remove_width: 30.0,
            right_pad: 8.0,
            title_font_size: 14.0,
            subtitle_font_size: 11.0,
            album_font_size: 12.0,
            time_font_size: 11.0,
            number_font_size: 12.0,
        }
    }
}

/// Formats the second line under the song title (`SongRow.qml` line 108).
/// Compact/narrow rows append ` · <album>` only when an album name is present.
pub(crate) fn format_queue_subtitle(
    artist: &str,
    album: Option<&str>,
    compact_rows: bool,
) -> String {
    if compact_rows && let Some(album_name) = album.map(str::trim).filter(|name| !name.is_empty()) {
        return format!("{artist} · {album_name}");
    }
    artist.to_owned()
}

/// Completeness state of the queue header duration summary so partially loaded
/// sums are never presented as finished total durations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QueueDurationSummary {
    Empty,
    Complete {
        total_secs: i64,
    },
    Partial {
        known_secs: i64,
        resolved: usize,
        total: usize,
    },
    Loading {
        total: usize,
    },
}

/// Classifies the current incremental duration accumulator against pending items.
pub(crate) fn classify_queue_duration(
    queue_len: usize,
    summary_total: i64,
    pending_count: usize,
) -> QueueDurationSummary {
    if queue_len == 0 {
        return QueueDurationSummary::Empty;
    }
    let known_secs = summary_total.max(0);
    let clamped_pending = pending_count.min(queue_len);
    if clamped_pending == 0 {
        QueueDurationSummary::Complete {
            total_secs: known_secs,
        }
    } else if known_secs > 0 {
        QueueDurationSummary::Partial {
            known_secs,
            resolved: queue_len - clamped_pending,
            total: queue_len,
        }
    } else {
        QueueDurationSummary::Loading { total: queue_len }
    }
}

/// Returns the active queue index when playback is not `Stopped` (which leaves
/// `queue.position` at a `0` sentinel) and the index is within bounds.
pub(crate) fn valid_current_index(
    playback_active: bool,
    queue_position: usize,
    queue_len: usize,
) -> Option<usize> {
    if !playback_active || queue_len == 0 || queue_position >= queue_len {
        None
    } else {
        Some(queue_position)
    }
}

/// Computes `(clear_enabled, locate_enabled)` for the header pill buttons.
pub(crate) fn resolve_header_button_states(
    queue_len: usize,
    current_index: Option<usize>,
) -> (bool, bool) {
    (queue_len > 0, current_index.is_some())
}

/// Computes the rounded vertical scroll offset that centers `index` in the viewport
/// (`QueuePanel.qml`: `ListView.Center`), clamped to `[0, max_scroll_top]`.
pub(crate) fn compute_centered_scroll_top(
    index: usize,
    slot_height: f32,
    viewport_height: f32,
    max_scroll_top: f32,
) -> Option<f32> {
    if !slot_height.is_finite()
        || !viewport_height.is_finite()
        || !max_scroll_top.is_finite()
        || slot_height <= 0.0
        || viewport_height <= 0.0
    {
        return None;
    }
    let item_center = index as f32 * slot_height + slot_height * 0.5;
    let clamped_max = max_scroll_top.max(0.0);
    let target = (item_center - viewport_height * 0.5).clamp(0.0, clamped_max);
    Some(target.round())
}

/// Resolves a queue item's current slot by its stable instance UID.
/// Never falls back to `0` so stale rows cannot act on another item.
pub(crate) fn resolve_queue_index_by_uid(queue_uids: &[u64], target_uid: u64) -> Option<usize> {
    queue_uids.iter().position(|&uid| uid == target_uid)
}

/// Action produced by clicking a queue row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QueueClickAction {
    None,
    Jump,
    CtrlToggle,
    ShiftRange,
}

/// Maps a left-click on a queue row to playback or multi-selection.
/// Plain click jumps/plays (matching ListenFree `QueuePanel.qml`), while Ctrl/Cmd
/// and Shift preserve Meliora's multi-selection. Unavailable or actively dragged
/// rows ignore clicks so drags never trigger accidental playback.
pub(crate) fn resolve_queue_click_action(
    click_count: usize,
    ctrl: bool,
    shift: bool,
    is_available: bool,
    is_dragging: bool,
) -> QueueClickAction {
    if !is_available || is_dragging {
        QueueClickAction::None
    } else if click_count >= 2 {
        QueueClickAction::Jump
    } else if ctrl {
        QueueClickAction::CtrlToggle
    } else if shift {
        QueueClickAction::ShiftRange
    } else {
        QueueClickAction::Jump
    }
}

/// Computes the `move_item(from, to)` destination for "Play next" inside an
/// existing queue, matching ListenFree `portable_session.cpp::enqueueTrackInternal`.
/// Returns `None` when the row is already playing, already next, or out of bounds.
pub(crate) fn play_next_move_target(
    from: usize,
    current: Option<usize>,
    len: usize,
) -> Option<usize> {
    if len <= 1 || from >= len {
        return None;
    }
    match current {
        Some(cur) if cur < len => {
            if from == cur {
                None
            } else if from < cur {
                Some(cur)
            } else if from == cur + 1 {
                None
            } else {
                Some(cur + 1)
            }
        }
        _ => (from != 0).then_some(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_fixed_overhead(m: &QueueRowMetrics) -> f32 {
        m.number_width
            + m.cover_gap_left
            + m.cover_size
            + m.title_gap_left
            + m.action_width
            + m.album_min_width
            + m.time_gap_left
            + m.time_width
            + m.remove_width
            + m.right_pad
    }

    #[test]
    fn header_and_panel_constants_match_queue_panel_qml() {
        assert_eq!(HEADER_PADDING_TOP, 14.0);
        assert_eq!(HEADER_PADDING_BOTTOM, 12.0);
        assert_eq!(HEADER_TITLE_FONT_SIZE, 20.0);
        assert_eq!(HEADER_COUNT_GAP, 9.0);
        assert_eq!(HEADER_COUNT_FONT_SIZE, 12.0);
        assert_eq!(HEADER_PILL_HEIGHT, 30.0);
        assert_eq!(HEADER_PILL_RADIUS, 15.0);
        assert_eq!(HEADER_PILL_FONT_SIZE, 11.0);
        assert_eq!(HEADER_PILL_GAP, 7.0);
        assert_eq!(LIST_PADDING_TOP, 8.0);
        assert_eq!(LIST_PADDING_BOTTOM, 10.0);
        assert_eq!(EMPTY_FONT_SIZE, 13.0);
        assert_eq!(MIN_LOCATE_DELTA_PX, 0.1);
    }

    #[test]
    fn layout_modes_cover_min_default_regular_detail_and_wide() {
        let fallback_zero = QueueLayoutMode::from_panel_width(0.0);
        let fallback_nan = QueueLayoutMode::from_panel_width(f32::NAN);
        let regular = QueueLayoutMode::from_panel_width(PANEL_REGULAR_WIDTH);
        assert_eq!(fallback_zero, regular);
        assert_eq!(fallback_nan, regular);

        let min = QueueLayoutMode::from_panel_width(225.0);
        assert!(min.narrow_panel);
        assert!(!min.single_row_header);
        assert!(min.compact_rows);

        let default_w = QueueLayoutMode::from_panel_width(275.0);
        assert!(default_w.narrow_panel);
        assert!(!default_w.single_row_header);
        assert!(default_w.compact_rows);

        assert!(!regular.narrow_panel);
        assert!(regular.single_row_header);
        assert!(regular.compact_rows);
        assert_eq!(regular.header_pad_x(), 20.0);
        assert_eq!(regular.divider_inset(), 20.0);
        assert_eq!(regular.list_pad_x(), 12.0);

        let detail = QueueLayoutMode::from_panel_width(PANEL_DETAIL_MAX_WIDTH);
        assert!(!detail.narrow_panel);
        assert!(detail.single_row_header);
        assert!(detail.compact_rows);

        let wide = QueueLayoutMode::from_panel_width(644.0);
        assert!(!wide.narrow_panel);
        assert!(wide.single_row_header);
        assert!(!wide.compact_rows);
    }

    #[test]
    fn row_metrics_preserve_readable_title_space_across_widths() {
        let min_mode = QueueLayoutMode::from_panel_width(225.0);
        let min_m = compute_row_metrics(min_mode);
        let min_row_w = 225.0 - 2.0 * min_mode.list_pad_x();
        assert!(!min_m.show_inline_actions);
        assert!(!min_m.show_album_column);
        assert!(min_row_w - row_fixed_overhead(&min_m) >= 60.0);

        let reg_mode = QueueLayoutMode::from_panel_width(PANEL_REGULAR_WIDTH);
        let reg_m = compute_row_metrics(reg_mode);
        let reg_row_w = PANEL_REGULAR_WIDTH - 2.0 * reg_mode.list_pad_x();
        assert!(reg_m.show_inline_actions);
        assert!(!reg_m.show_album_column);
        assert_eq!(reg_m.slot_height, 62.0);
        assert_eq!(reg_m.slot_height - 2.0 * reg_m.pill_gap_y, 59.0);
        assert!(reg_row_w - row_fixed_overhead(&reg_m) >= 140.0);

        let detail_mode = QueueLayoutMode::from_panel_width(PANEL_DETAIL_MAX_WIDTH);
        let detail_m = compute_row_metrics(detail_mode);
        let detail_row_w = PANEL_DETAIL_MAX_WIDTH - 2.0 * detail_mode.list_pad_x();
        assert!(detail_row_w - row_fixed_overhead(&detail_m) >= 250.0);

        let wide_mode = QueueLayoutMode::from_panel_width(680.0);
        let wide_m = compute_row_metrics(wide_mode);
        let wide_row_w = 680.0 - 2.0 * wide_mode.list_pad_x();
        assert!(wide_m.show_album_column);
        assert_eq!(wide_m.album_min_width, 115.0);
        assert!(wide_row_w - row_fixed_overhead(&wide_m) >= 250.0);
    }

    #[test]
    fn subtitle_appends_album_only_when_compact_and_non_empty() {
        assert_eq!(
            format_queue_subtitle("合成歌手 01", Some("合成专辑 02"), true),
            "合成歌手 01 · 合成专辑 02"
        );
        assert_eq!(
            format_queue_subtitle("合成歌手 01", Some("   "), true),
            "合成歌手 01"
        );
        assert_eq!(
            format_queue_subtitle("合成歌手 01", None, true),
            "合成歌手 01"
        );
        assert_eq!(
            format_queue_subtitle("合成歌手 01", Some("合成专辑 02"), false),
            "合成歌手 01"
        );
    }

    #[test]
    fn duration_summary_distinguishes_empty_loading_partial_and_complete() {
        assert_eq!(
            classify_queue_duration(0, 0, 0),
            QueueDurationSummary::Empty
        );
        assert_eq!(
            classify_queue_duration(0, 120, 3),
            QueueDurationSummary::Empty
        );
        assert_eq!(
            classify_queue_duration(3, 540, 0),
            QueueDurationSummary::Complete { total_secs: 540 }
        );
        assert_eq!(
            classify_queue_duration(512, 180, 500),
            QueueDurationSummary::Partial {
                known_secs: 180,
                resolved: 12,
                total: 512,
            }
        );
        assert_eq!(
            classify_queue_duration(512, 0, 512),
            QueueDurationSummary::Loading { total: 512 }
        );
        // Defensive clamp against negative sums or oversized pending counts.
        assert_eq!(
            classify_queue_duration(4, -10, 99),
            QueueDurationSummary::Loading { total: 4 }
        );
    }

    #[test]
    fn valid_current_index_and_header_buttons_guard_stopped_and_empty() {
        assert_eq!(valid_current_index(false, 0, 10), None);
        assert_eq!(valid_current_index(true, 0, 0), None);
        assert_eq!(valid_current_index(true, 10, 10), None);
        assert_eq!(valid_current_index(true, 0, 10), Some(0));
        assert_eq!(valid_current_index(true, 9, 10), Some(9));

        assert_eq!(resolve_header_button_states(0, None), (false, false));
        assert_eq!(resolve_header_button_states(5, None), (true, false));
        assert_eq!(resolve_header_button_states(5, Some(2)), (true, true));
    }

    #[test]
    fn centered_scroll_top_clamps_and_rejects_unmeasured_viewport() {
        assert_eq!(compute_centered_scroll_top(50, 62.0, 0.0, 10000.0), None);
        assert_eq!(
            compute_centered_scroll_top(50, 62.0, f32::NAN, 10000.0),
            None
        );
        assert_eq!(compute_centered_scroll_top(50, 0.0, 500.0, 10000.0), None);

        // Head item clamps to 0.
        assert_eq!(
            compute_centered_scroll_top(0, 62.0, 500.0, 10000.0),
            Some(0.0)
        );
        // Middle item centers: 50*62 + 31 - 250 = 2881.
        assert_eq!(
            compute_centered_scroll_top(50, 62.0, 500.0, 31244.0),
            Some(2881.0)
        );
        // Tail item clamps to max_scroll_top.
        assert_eq!(
            compute_centered_scroll_top(511, 62.0, 500.0, 31244.0),
            Some(31244.0)
        );
    }

    #[test]
    fn resolve_uid_tracks_reorder_and_never_falls_back_to_zero() {
        let before = [100u64, 200, 300];
        let after = [300u64, 100];
        assert_eq!(resolve_queue_index_by_uid(&before, 200), Some(1));
        assert_eq!(resolve_queue_index_by_uid(&after, 300), Some(0));
        assert_eq!(resolve_queue_index_by_uid(&after, 100), Some(1));
        assert_eq!(resolve_queue_index_by_uid(&after, 200), None);
        assert_eq!(resolve_queue_index_by_uid(&[], 100), None);
    }

    #[test]
    fn click_action_plays_on_plain_click_and_guards_drag_and_modifiers() {
        assert_eq!(
            resolve_queue_click_action(1, false, false, true, false),
            QueueClickAction::Jump
        );
        assert_eq!(
            resolve_queue_click_action(2, true, false, true, false),
            QueueClickAction::Jump
        );
        assert_eq!(
            resolve_queue_click_action(1, true, false, true, false),
            QueueClickAction::CtrlToggle
        );
        assert_eq!(
            resolve_queue_click_action(1, false, true, true, false),
            QueueClickAction::ShiftRange
        );
        assert_eq!(
            resolve_queue_click_action(1, false, false, false, false),
            QueueClickAction::None
        );
        assert_eq!(
            resolve_queue_click_action(1, false, false, true, true),
            QueueClickAction::None
        );
    }

    #[test]
    fn play_next_move_target_matches_listenfree_semantics() {
        // Playing index 1 in [0, 1, 2, 3].
        assert_eq!(play_next_move_target(3, Some(1), 4), Some(2));
        assert_eq!(play_next_move_target(0, Some(1), 4), Some(1));
        assert_eq!(play_next_move_target(2, Some(1), 4), None);
        assert_eq!(play_next_move_target(1, Some(1), 4), None);
        // Playing last item (index 3) in [0, 1, 2, 3].
        assert_eq!(play_next_move_target(0, Some(3), 4), Some(3));
        // Stopped: moves non-head item to index 0.
        assert_eq!(play_next_move_target(2, None, 4), Some(0));
        assert_eq!(play_next_move_target(0, None, 4), None);
        // Bounds / singleton.
        assert_eq!(play_next_move_target(0, None, 1), None);
        assert_eq!(play_next_move_target(5, Some(1), 4), None);
    }
}
