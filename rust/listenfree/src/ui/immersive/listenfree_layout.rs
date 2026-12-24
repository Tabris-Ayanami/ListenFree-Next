//! Pure geometry, formatting, playback-mode, and lyric-update logic for
//! ListenFree's Classic double-column Now Playing view.
//!
//! Layout formulas follow `ListenFree-desktop/music_player_desktop/pages/NowPlayingPage.qml`
//! (`09e69cfe03520709aa6b131adbda131516214371`), with defensive clamps for
//! ultra-narrow/ultra-short viewports and degenerate float inputs so buttons and
//! columns never overlap or become negative.
//!
//! This module intentionally avoids `gpui` / `meliora_*` imports so its logic
//! tests can also be compiled and run standalone via a host file declaring
//! `#[path = ".../listenfree_layout.rs"] mod listenfree_layout;`.

/// Logical-pixel geometry for the Classic Now Playing dual-column page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ClassicNowPlayingLayout {
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub control_scale: f32,
    pub transport_scale: f32,
    pub horizontal_inset: f32,
    pub content_width: f32,
    pub content_left: f32,
    pub column_gap: f32,
    pub left_column_width: f32,
    pub top_inset: f32,
    pub bottom_inset: f32,
    pub available_height: f32,
    pub controls_height: f32,
    pub cover_size: f32,
    pub cover_corner_radius: f32,
    /// Left panel container X (`musicPanel`).
    pub panel_x: f32,
    /// Left panel container Y (`musicPanel`).
    pub panel_y: f32,
    /// Width of the left panel controls stack (equals `cover_size` in standard
    /// viewports, widens defensively inside `left_column_width` on very narrow
    /// viewports so transport buttons remain readable).
    pub controls_width: f32,
    pub title_top_gap: f32,
    pub title_area_width: f32,
    pub title_area_height: f32,
    pub title_font_size: f32,
    pub subtitle_font_size: f32,
    pub title_action_size: f32,
    pub title_action_gap: f32,
    pub progress_top_gap: f32,
    pub progress_height: f32,
    pub time_top_gap: f32,
    pub time_height: f32,
    pub transport_top_gap: f32,
    pub mode_button_size: f32,
    pub skip_button_size: f32,
    pub play_button_size: f32,
    pub transport_gap: f32,
    pub volume_top_gap: f32,
    pub volume_height: f32,
    pub volume_icon_size: f32,
    pub volume_gap: f32,
    pub volume_label_width: f32,
    /// Right lyrics region bounds (`nowPlayingLyricsRegion`).
    pub lyrics_x: f32,
    pub lyrics_y: f32,
    pub lyrics_width: f32,
    pub lyrics_height: f32,
    /// True when the viewport is narrow enough that compact title sizing/elide
    /// cues should be applied (e.g. `< 960px`).
    pub is_narrow: bool,
}

/// Mirror of `meliora_playback::events::RepeatState` for standalone pure tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClassicRepeatKind {
    Off,
    All,
    One,
}

/// Classic transport playback-mode icon selection, matching ListenFree SVG
/// constants without pulling in GPUI/Meliora types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClassicModeIconKind {
    Sequential,
    Repeat,
    RepeatOne,
    Shuffle,
}

/// QML `RoundIconButton.qml`: `property real glyphSize: diameter * .52`.
pub(super) const CLASSIC_ROUND_GLYPH_RATIO: f32 = 0.52;

fn clean_dim(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

/// Compute ListenFree `RoundIconButton` glyph size (`diameter * 0.52`).
pub(super) fn classic_round_glyph_size(diameter: f32) -> f32 {
    clean_dim(diameter) * CLASSIC_ROUND_GLYPH_RATIO
}

/// Mirror of ListenFree Classic `NowPlayingPage.qml` volume glyph selection:
/// `volumeLevel: Math.round(page.volumeValue * 3)` clamped by `IconGlyph.qml`
/// to `0..=2`. Unlike `FloatingPlayer.qml`, non-zero values below `1/6` round
/// down to level `0`. Non-finite and negative inputs map to `0`; values above
/// `1.0` clamp to `2`.
pub(super) fn classic_volume_icon_level(volume: f64) -> u8 {
    if !volume.is_finite() || volume <= 0.0 {
        return 0;
    }
    let scaled = volume.min(1.0) * 3.0;
    // Matches JS `Math.round(x)` (half toward +infinity) for non-negative `x`.
    let rounded = (scaled + 0.5).floor();
    rounded.clamp(0.0, 2.0) as u8
}

/// Select ListenFree Classic transport mode SVG kind from playback flags.
pub(super) fn classic_mode_icon_kind(
    shuffling: bool,
    repeat: ClassicRepeatKind,
) -> ClassicModeIconKind {
    if shuffling {
        ClassicModeIconKind::Shuffle
    } else {
        match repeat {
            ClassicRepeatKind::Off => ClassicModeIconKind::Sequential,
            ClassicRepeatKind::All => ClassicModeIconKind::Repeat,
            ClassicRepeatKind::One => ClassicModeIconKind::RepeatOne,
        }
    }
}

/// Unscaled width of the 5-button ListenFree Classic transport row:
/// Mode(40) + gap(10) + Prev(48) + gap(10) + Play(64) + gap(10) + Next(48) + gap(10) + EQ(40) = 280.
const UNSCALED_TRANSPORT_WIDTH: f32 = 40.0 + 48.0 + 64.0 + 48.0 + 40.0 + 4.0 * 10.0;
const RIGHT_UTILITY_RESERVE: f32 = 54.0;
const COVER_SIDE_MARGIN: f32 = 12.0;

/// Compute ListenFree Classic double-column geometry for a `(width, height)`
/// logical-pixel viewport.
pub(super) fn compute_classic_layout(width: f32, height: f32) -> ClassicNowPlayingLayout {
    let w = clean_dim(width);
    let h = clean_dim(height);

    let control_scale = (w / 1066.0).min(h / 709.0).clamp(0.75, 1.25);
    let horizontal_inset = (w * 0.0825).clamp(32.0, 144.0);
    let content_width = (w - 2.0 * horizontal_inset).clamp(0.0, 1600.0);
    let content_left = (w - content_width) / 2.0;
    let column_gap = (w * 0.06).clamp(48.0, 112.0);
    let left_column_width = ((content_width - column_gap) * 0.41).max(0.0);

    let top_inset = (h * 0.09).clamp(48.0, 96.0);
    let bottom_inset = (h * 0.09).clamp(62.0, 96.0);
    let available_height = (h - top_inset - bottom_inset).max(0.0);

    let title_font_size = 22.0 * control_scale;
    let subtitle_font_size = (12.0 * control_scale).max(10.5);
    let min_title_h = title_font_size * 1.2 + subtitle_font_size * 1.25 + 2.0;
    let title_area_height = (44.0 * control_scale).max(min_title_h);
    let title_top_gap = 20.0 * control_scale;
    let progress_top_gap = 8.0 * control_scale;
    let progress_height = 16.0 * control_scale;
    let time_top_gap = 2.0 * control_scale;
    let time_height = 16.0 * control_scale;
    let transport_top_gap = 20.0 * control_scale;
    let volume_top_gap = 24.0 * control_scale;
    let volume_height = 30.0 * control_scale;

    // Matches NowPlayingPage.qml `244 * controlScale` (with a small floor when
    // subtitle readability clamp lifts `title_area_height` by ~2px at 0.75 scale).
    let raw_controls_height = 244.0 * control_scale;
    let summed_controls_height = title_top_gap
        + title_area_height
        + progress_top_gap
        + progress_height
        + time_top_gap
        + time_height
        + transport_top_gap
        + 64.0 * control_scale
        + volume_top_gap
        + volume_height;
    let controls_height = raw_controls_height.max(summed_controls_height);

    let cover_size = (left_column_width - COVER_SIDE_MARGIN)
        .min(available_height - controls_height)
        .max(0.0)
        .floor();

    let lyrics_x = (content_left + left_column_width + column_gap * 0.82).min(w);
    let lyrics_y = (top_inset * 0.55).max(42.0).min(h);
    let lyrics_width = (w - lyrics_x - RIGHT_UTILITY_RESERVE).max(0.0);
    let lyrics_height = (h - lyrics_y).max(0.0);

    // Defensive widening & scaling for ultra-narrow windows where `cover_size`
    // dips below the 5-button transport row width. On standard viewports
    // (`>= 720px`), `controls_width == cover_size` and `transport_scale == control_scale`.
    let standard_panel_x =
        content_left + ((left_column_width - cover_size - COVER_SIDE_MARGIN) / 2.0).max(0.0);
    let desired_transport_w = UNSCALED_TRANSPORT_WIDTH * control_scale;
    let max_left_width = (lyrics_x - content_left - 12.0).max(0.0);
    let controls_width = if cover_size >= desired_transport_w {
        cover_size
    } else {
        cover_size
            .max(desired_transport_w)
            .min(max_left_width)
            .max(0.0)
    };
    let panel_x = if controls_width == cover_size {
        standard_panel_x
    } else {
        let centered = content_left + ((left_column_width - controls_width) / 2.0).max(0.0);
        centered.min((lyrics_x - controls_width - 12.0).max(0.0))
    };

    let transport_scale = if controls_width > 0.0 && controls_width < desired_transport_w {
        (controls_width / UNSCALED_TRANSPORT_WIDTH)
            .min(control_scale)
            .clamp(0.42, 1.25)
    } else {
        control_scale
    };

    let mode_button_size = 40.0 * transport_scale;
    let skip_button_size = 48.0 * transport_scale;
    let play_button_size = 64.0 * transport_scale;
    let transport_gap = 10.0 * transport_scale;

    let actual_controls_height = title_top_gap
        + title_area_height
        + progress_top_gap
        + progress_height
        + time_top_gap
        + time_height
        + transport_top_gap
        + play_button_size
        + volume_top_gap
        + volume_height;
    let panel_height = cover_size + actual_controls_height;
    let panel_y = if available_height >= panel_height {
        top_inset + (available_height - panel_height) / 2.0
    } else {
        // Ultra-short viewport fallback: keep controls vertically anchored inside the window.
        ((h - panel_height) / 2.0).max(8.0)
    };

    let title_area_width = if controls_width == cover_size {
        (cover_size + COVER_SIDE_MARGIN).min(max_left_width)
    } else {
        controls_width
    };
    let title_action_size = (32.0 * control_scale).max(24.0);
    let title_action_gap = (8.0 * control_scale).max(4.0);

    let volume_icon_size = (20.0 * control_scale).max(18.0);
    let volume_gap = (14.0 * control_scale).max(6.0);
    let volume_label_width = (30.0 * control_scale).max(28.0);

    ClassicNowPlayingLayout {
        viewport_width: w,
        viewport_height: h,
        control_scale,
        transport_scale,
        horizontal_inset,
        content_width,
        content_left,
        column_gap,
        left_column_width,
        top_inset,
        bottom_inset,
        available_height,
        controls_height,
        cover_size,
        cover_corner_radius: 20.0,
        panel_x,
        panel_y,
        controls_width,
        title_top_gap,
        title_area_width,
        title_area_height,
        title_font_size,
        subtitle_font_size,
        title_action_size,
        title_action_gap,
        progress_top_gap,
        progress_height,
        time_top_gap,
        time_height,
        transport_top_gap,
        mode_button_size,
        skip_button_size,
        play_button_size,
        transport_gap,
        volume_top_gap,
        volume_height,
        volume_icon_size,
        volume_gap,
        volume_label_width,
        lyrics_x,
        lyrics_y,
        lyrics_width,
        lyrics_height,
        is_narrow: w < 960.0,
    }
}

/// Playback-mode left-click cycle matching `src/ui/controls.rs`:
/// Repeat All -> Repeat One -> Shuffle -> Off (or Repeat All when `always_repeat` is set).
pub(super) fn next_playback_mode_flags(
    shuffling: bool,
    repeat: ClassicRepeatKind,
    always_repeat: bool,
) -> (bool, ClassicRepeatKind) {
    if shuffling {
        let next_repeat = if always_repeat {
            ClassicRepeatKind::All
        } else {
            ClassicRepeatKind::Off
        };
        return (false, next_repeat);
    }

    match repeat {
        ClassicRepeatKind::Off => (false, ClassicRepeatKind::All),
        ClassicRepeatKind::All => (false, ClassicRepeatKind::One),
        ClassicRepeatKind::One => (true, ClassicRepeatKind::All),
    }
}

/// Format milliseconds as `MM:SS`, or `H:MM:SS` for tracks >= 1 hour.
pub(super) fn format_mm_ss(ms: u64) -> String {
    let total_secs = ms / 1000;
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// Format `(elapsed, -remaining)` matching ListenFree `NowPlayingPage.qml`.
/// Uses saturating subtraction so positions past `duration_ms` clamp to `-00:00`.
pub(super) fn format_elapsed_and_remaining(position_ms: u64, duration_ms: u64) -> (String, String) {
    let elapsed = format_mm_ss(position_ms);
    let remaining = format!("-{}", format_mm_ss(duration_ms.saturating_sub(position_ms)));
    (elapsed, remaining)
}

/// Format subtitle as `artist / album`, omitting ` / ` when album is absent/blank.
pub(super) fn format_artist_album(
    artist: Option<&str>,
    fallback_artist: &str,
    album: Option<&str>,
) -> String {
    let artist = artist
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_artist);
    match album.map(str::trim).filter(|s| !s.is_empty()) {
        Some(album) => format!("{artist} / {album}"),
        None => artist.to_string(),
    }
}

/// Normalized progress fraction clamped to `[0.0, 1.0]`. Returns `0.0` when `duration_ms == 0`.
pub(super) fn progress_fraction(position_ms: u64, duration_ms: u64) -> f32 {
    if duration_ms == 0 {
        return 0.0;
    }
    (position_ms as f64 / duration_ms as f64).clamp(0.0, 1.0) as f32
}

/// Whether `ClassicProgressView` should repaint for a `position` update.
/// While playing, updates are quantized to `quantum_ms` (250 ms = 4 Hz max);
/// while paused/stopped, seeks trigger an immediate repaint.
pub(super) fn should_notify_classic_progress(
    last_quantum: u64,
    next_pos_ms: u64,
    quantum_ms: u64,
    is_playing: bool,
) -> bool {
    if !is_playing {
        return true;
    }
    let q = quantum_ms.max(1);
    next_pos_ms / q != last_quantum
}

/// Find active lyric line index for sorted items without allocating a timestamp slice.
pub(super) fn active_line_by<T>(
    items: &[T],
    pos_ms: u64,
    time_of: impl Fn(&T) -> u64,
) -> Option<usize> {
    items
        .partition_point(|item| time_of(item) <= pos_ms)
        .checked_sub(1)
}

/// Find active lyric line index for sorted timestamps `times_ms`.
#[cfg(test)]
pub(super) fn active_line_for_times(times_ms: &[u64], pos_ms: u64) -> Option<usize> {
    active_line_by(times_ms, pos_ms, |&time_ms| time_ms)
}

/// True when `pos_ms` sits inside `[start_ms, start_ms + duration_ms)` (saturating).
pub(super) fn is_single_word_active(start_ms: u64, duration_ms: u64, pos_ms: u64) -> bool {
    pos_ms >= start_ms && pos_ms < start_ms.saturating_add(duration_ms)
}

/// True when `pos_ms` sits inside any word's `[start, start + duration)` window.
#[cfg(test)]
pub(super) fn is_word_window_active(words: &[(u64, u64)], pos_ms: u64) -> bool {
    words
        .iter()
        .any(|&(start_ms, duration_ms)| is_single_word_active(start_ms, duration_ms, pos_ms))
}

/// Compute word fill progress in `[0.0, 1.0]`, matching `src/ui/lyrics.rs::word_progress`.
pub(super) fn word_progress_value(start_ms: u64, duration_ms: u64, pos_ms: u64) -> f32 {
    if pos_ms <= start_ms {
        0.0
    } else if pos_ms >= start_ms.saturating_add(duration_ms) {
        1.0
    } else {
        (pos_ms - start_ms) as f32 / duration_ms.max(1) as f32
    }
}

/// True when any real word's fill progress differs between `prev_pos_ms` and `next_pos_ms`.
/// Zero-allocation generic helper so `ClassicLyricsView` can scan `&[LrcWord]` directly.
pub(super) fn any_word_progress_changed_by<T>(
    words: &[T],
    prev_pos_ms: u64,
    next_pos_ms: u64,
    bounds_of: impl Fn(&T) -> (u64, u64),
) -> bool {
    if prev_pos_ms == next_pos_ms {
        return false;
    }
    words.iter().any(|word| {
        let (start_ms, duration_ms) = bounds_of(word);
        word_progress_value(start_ms, duration_ms, prev_pos_ms)
            != word_progress_value(start_ms, duration_ms, next_pos_ms)
    })
}

/// Slice helper matching [`any_word_progress_changed_by`] for standalone tests.
#[cfg(test)]
pub(super) fn any_word_progress_changed(
    words: &[(u64, u64)],
    prev_pos_ms: u64,
    next_pos_ms: u64,
) -> bool {
    any_word_progress_changed_by(words, prev_pos_ms, next_pos_ms, |&bounds| bounds)
}

/// Decide whether `ClassicLyricsView` needs to repaint on a position tick.
/// Plain LRC lines without real word timing only repaint when the active line
/// changes. Real word-timed lines repaint whenever any word's progress differs
/// between the previous and next position (including finishing into an interlude,
/// forward/backward jumps across word boundaries, and paused seeks); idle
/// interlude/word-gap ticks stay completely silent.
pub(super) fn should_notify_classic_lyrics(
    prev_line: Option<usize>,
    next_line: Option<usize>,
    has_real_words: bool,
    word_progress_changed: bool,
) -> bool {
    if prev_line != next_line {
        return true;
    }
    has_real_words && word_progress_changed
}

/// Quantize line emphasis into 4 discrete steps (`0.0, 1/3, 2/3, 1.0`) to keep
/// glyph atlas tiles bounded (see `src/ui/lyrics.rs` 2026-09-27 atlas note).
pub(super) fn snapped_emphasis_step(emphasis: f32) -> f32 {
    if !emphasis.is_finite() {
        return 0.0;
    }
    (emphasis.clamp(0.0, 1.0) * 3.0).round() / 3.0
}

/// Four fixed sizes per user-selected size, including the 97% source target.
/// Do not round that target away at the smallest supported font size.
pub(super) fn discrete_classic_lyric_font_size(base: f32, active: f32, emphasis: f32) -> f32 {
    let step = snapped_emphasis_step(emphasis);
    base + (active - base) * step
}

/// Compute clamped target scroll-top offset to place an active lyric line at
/// `anchor_ratio` within the viewport (0.5 = vertical center). Returns `None`
/// if layout is unavailable or delta is sub-pixel (`<= 0.1px`).
pub(crate) fn compute_lyric_scroll_target(
    item_top: f32,
    item_height: f32,
    viewport_top: f32,
    viewport_height: f32,
    current_scroll_top: f32,
    max_scroll_top: f32,
    anchor_ratio: f32,
) -> Option<f32> {
    if !viewport_height.is_finite() || viewport_height <= 0.0 {
        return None;
    }
    let max_scroll = max_scroll_top.max(0.0);
    let anchor = anchor_ratio.clamp(0.0, 1.0);
    let item_content_y = current_scroll_top + (item_top - viewport_top);
    let target =
        (item_content_y + item_height / 2.0 - viewport_height * anchor).clamp(0.0, max_scroll);
    if (target - current_scroll_top).abs() <= 0.1 {
        None
    } else {
        Some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f32, b: f32) {
        assert!((a - b).abs() < 0.05, "expected {a} ≈ {b}");
    }

    #[test]
    fn matches_listenfree_classic_ratios_at_reference_sizes() {
        // 1066x709 reference where controlScale == 1.0
        let ref_layout = compute_classic_layout(1066.0, 709.0);
        approx_eq(ref_layout.control_scale, 1.0);
        approx_eq(ref_layout.horizontal_inset, 1066.0 * 0.0825);
        approx_eq(ref_layout.column_gap, 1066.0 * 0.06);
        approx_eq(ref_layout.controls_height, 244.0);
        assert_eq!(ref_layout.controls_width, ref_layout.cover_size);
        approx_eq(ref_layout.transport_scale, 1.0);
        assert!(!ref_layout.is_narrow);

        // 2560x1600 target display
        let hi_res = compute_classic_layout(2560.0, 1600.0);
        approx_eq(hi_res.control_scale, 1.25);
        approx_eq(hi_res.horizontal_inset, 144.0);
        approx_eq(hi_res.content_width, 1600.0);
        approx_eq(hi_res.content_left, 480.0);
        approx_eq(hi_res.column_gap, 112.0);
        approx_eq(hi_res.left_column_width, (1600.0 - 112.0) * 0.41);
        approx_eq(hi_res.top_inset, 96.0);
        approx_eq(hi_res.bottom_inset, 96.0);
        approx_eq(hi_res.cover_size, 598.0);
        approx_eq(
            hi_res.lyrics_x,
            480.0 + hi_res.left_column_width + 112.0 * 0.82,
        );
        approx_eq(hi_res.lyrics_width, 2560.0 - hi_res.lyrics_x - 54.0);
        assert_eq!(hi_res.controls_width, hi_res.cover_size);

        // 800x600 minimum Meliora window
        let min_win = compute_classic_layout(800.0, 600.0);
        assert!(min_win.is_narrow);
        approx_eq(min_win.horizontal_inset, 66.0);
        approx_eq(min_win.content_width, 668.0);
        approx_eq(min_win.column_gap, 48.0);
        approx_eq(min_win.left_column_width, (668.0 - 48.0) * 0.41);
        approx_eq(min_win.cover_size, 242.0);
        assert_eq!(min_win.controls_width, min_win.cover_size);
        assert!(min_win.lyrics_width > 350.0);
    }

    #[test]
    fn layout_has_no_overlap_across_viewports_and_degenerate_inputs() {
        let widths = [
            480.0, 560.0, 639.0, 640.0, 720.0, 800.0, 880.0, 959.0, 960.0, 1066.0, 1280.0, 1600.0,
            1920.0, 2560.0,
        ];
        let heights = [360.0, 420.0, 480.0, 600.0, 709.0, 720.0, 1080.0, 1600.0];

        for &w in &widths {
            for &h in &heights {
                let l = compute_classic_layout(w, h);
                assert!(l.cover_size.is_finite() && l.cover_size >= 0.0);
                assert!(l.lyrics_width.is_finite() && l.lyrics_width >= 0.0);
                assert!(l.panel_x.is_finite() && l.panel_x >= 0.0);
                assert!(l.panel_y.is_finite() && l.panel_y >= 0.0);
                assert!(
                    l.panel_x + l.controls_width <= l.lyrics_x + 0.01,
                    "left/right overlap at {w}x{h}: {} > {}",
                    l.panel_x + l.controls_width,
                    l.lyrics_x
                );
                let transport_row_w = l.mode_button_size * 2.0
                    + l.skip_button_size * 2.0
                    + l.play_button_size
                    + l.transport_gap * 4.0;
                assert!(
                    transport_row_w <= l.controls_width + 0.5,
                    "transport overflow at {w}x{h}: {transport_row_w} > {}",
                    l.controls_width
                );
                assert!(l.lyrics_y >= 42.0, "lyrics intrude header at {w}x{h}");
                assert!(
                    l.lyrics_x + l.lyrics_width <= w + 0.01,
                    "lyrics overflow right edge at {w}x{h}"
                );
            }
        }

        for &(w, h) in &[(0.0, 0.0), (-100.0, -50.0), (f32::NAN, f32::INFINITY)] {
            let l = compute_classic_layout(w, h);
            assert!(l.cover_size.is_finite() && l.cover_size >= 0.0);
            assert!(l.controls_width.is_finite() && l.controls_width >= 0.0);
            assert!(l.lyrics_width.is_finite() && l.lyrics_width >= 0.0);
            assert!(l.control_scale.is_finite() && l.control_scale >= 0.75);
        }
    }

    #[test]
    fn title_area_height_fits_both_lines_at_min_scale() {
        let l = compute_classic_layout(800.0, 600.0);
        let needed = l.title_font_size * 1.2 + l.subtitle_font_size * 1.25 + 2.0;
        assert!(l.title_area_height >= needed);
    }

    #[test]
    fn time_formatting_and_progress_handle_boundaries() {
        assert_eq!(
            format_elapsed_and_remaining(0, 0),
            ("00:00".into(), "-00:00".into())
        );
        assert_eq!(
            format_elapsed_and_remaining(999, 10_000),
            ("00:00".into(), "-00:09".into())
        );
        assert_eq!(
            format_elapsed_and_remaining(51_000, 236_000),
            ("00:51".into(), "-03:05".into())
        );
        assert_eq!(
            format_elapsed_and_remaining(250_000, 236_000),
            ("04:10".into(), "-00:00".into())
        );
        assert_eq!(format_mm_ss(3_661_000), "1:01:01");
        assert_eq!(format_mm_ss(u64::MAX), "5124095576030:25:51");

        assert_eq!(progress_fraction(500, 0), 0.0);
        assert_eq!(progress_fraction(0, 10_000), 0.0);
        approx_eq(progress_fraction(2_500, 10_000), 0.25);
        assert_eq!(progress_fraction(15_000, 10_000), 1.0);
    }

    #[test]
    fn artist_album_subtitle_handles_missing_and_cjk_fields() {
        assert_eq!(
            format_artist_album(
                Some("豊崎愛生"),
                "Unknown Artist",
                Some("world Étude / アルタイル")
            ),
            "豊崎愛生 / world Étude / アルタイル"
        );
        assert_eq!(
            format_artist_album(Some("  初音ミク  "), "Unknown Artist", Some("   ")),
            "初音ミク"
        );
        assert_eq!(
            format_artist_album(None, "Unknown Artist", None),
            "Unknown Artist"
        );
        assert_eq!(
            format_artist_album(Some(""), "Unknown Artist", Some("Album")),
            "Unknown Artist / Album"
        );
    }

    #[test]
    fn playback_mode_cycle_matches_controls_contract() {
        // always_repeat == false
        assert_eq!(
            next_playback_mode_flags(false, ClassicRepeatKind::Off, false),
            (false, ClassicRepeatKind::All)
        );
        assert_eq!(
            next_playback_mode_flags(false, ClassicRepeatKind::All, false),
            (false, ClassicRepeatKind::One)
        );
        assert_eq!(
            next_playback_mode_flags(false, ClassicRepeatKind::One, false),
            (true, ClassicRepeatKind::All)
        );
        assert_eq!(
            next_playback_mode_flags(true, ClassicRepeatKind::All, false),
            (false, ClassicRepeatKind::Off)
        );

        // always_repeat == true skips Off
        assert_eq!(
            next_playback_mode_flags(true, ClassicRepeatKind::All, true),
            (false, ClassicRepeatKind::All)
        );
    }

    #[test]
    fn progress_and_lyric_notify_gates_suppress_redundant_ticks() {
        assert!(!should_notify_classic_progress(4, 1_120, 250, true));
        assert!(should_notify_classic_progress(4, 1_250, 250, true));
        assert!(should_notify_classic_progress(4, 1_120, 250, false));

        let times = [1_000, 3_500, 3_500, 8_000];
        assert_eq!(active_line_for_times(&[], 1_000), None);
        assert_eq!(active_line_for_times(&times, 999), None);
        assert_eq!(active_line_for_times(&times, 1_000), Some(0));
        assert_eq!(active_line_for_times(&times, 3_500), Some(2));
        assert_eq!(active_line_for_times(&times, 9_999), Some(3));

        let words = [(1_000, 400), (1_800, 500), (u64::MAX - 5, 100)];
        assert!(!is_word_window_active(&[], 1_200));
        assert!(is_word_window_active(&words, 1_000));
        assert!(is_word_window_active(&words, 1_399));
        assert!(!is_word_window_active(&words, 1_400));
        assert!(!is_word_window_active(&words, 1_799));
        assert!(is_word_window_active(&words, 2_000));
        assert!(is_word_window_active(&words, u64::MAX - 1));

        // Plain LRC line never repaints on mid-line ticks or paused same-line seek.
        assert!(!should_notify_classic_lyrics(
            Some(0),
            Some(0),
            false,
            false
        ));
        assert!(!should_notify_classic_lyrics(Some(0), Some(0), false, true));
        assert!(should_notify_classic_lyrics(Some(0), Some(1), false, false));
        // Real word-timed line repaints on progress delta or line switch, sleeps otherwise.
        assert!(should_notify_classic_lyrics(Some(0), Some(0), true, true));
        assert!(!should_notify_classic_lyrics(Some(0), Some(0), true, false));
        assert!(should_notify_classic_lyrics(Some(0), Some(1), true, false));
    }

    #[test]
    fn word_progress_predicate_covers_interlude_skips_and_paused_seek() {
        // Synthetic fixture 01 line 0: [1000,3000]<0,1000,0>逐<1000,1000,0>字<2000,1000,0>测
        let fixture_line0 = [(1_000, 1_000), (2_000, 1_000), (3_000, 1_000)];
        // Entering interlude at exact end of last word MUST trigger final repaint (0.95 -> 1.0).
        assert!(any_word_progress_changed(&fixture_line0, 3_950, 4_000));
        assert!(should_notify_classic_lyrics(
            Some(0),
            Some(0),
            true,
            any_word_progress_changed(&fixture_line0, 3_950, 4_000),
        ));
        // Staying idle in interlude after completion MUST NOT repaint.
        assert!(!any_word_progress_changed(&fixture_line0, 4_000, 4_250));
        assert!(!should_notify_classic_lyrics(
            Some(0),
            Some(0),
            true,
            any_word_progress_changed(&fixture_line0, 4_000, 4_250),
        ));
        // Forward/backward jumps skipping across word boundaries MUST repaint.
        assert!(any_word_progress_changed(&fixture_line0, 2_500, 4_500));
        assert!(any_word_progress_changed(&fixture_line0, 4_500, 2_500));
        assert!(any_word_progress_changed(&fixture_line0, 4_250, 3_950));
        // Identical timestamps or paused seeks inside interlude stay idle.
        assert!(!any_word_progress_changed(&fixture_line0, 3_200, 3_200));
        assert!(!any_word_progress_changed(&fixture_line0, 4_100, 5_900));
        // Zero-duration word flips 0.0 -> 1.0 when crossing start_ms.
        let zero_dur = [(2_000, 0)];
        assert!(!any_word_progress_changed(&zero_dur, 1_900, 2_000));
        assert!(any_word_progress_changed(&zero_dur, 2_000, 2_001));
        assert!(!any_word_progress_changed(&zero_dur, 2_001, 2_500));

        // Word-gap ticks stay idle when no word progress changes; saturating overflow handled.
        let gapped = [(1_000, 400), (1_800, 500), (u64::MAX - 5, 100)];
        assert!(!any_word_progress_changed(&gapped, 1_400, 1_750));
        assert!(any_word_progress_changed(&gapped, 1_399, 1_400));
        assert!(any_word_progress_changed(&gapped, u64::MAX - 5, u64::MAX));
        assert_eq!(word_progress_value(1_000, 400, 999), 0.0);
        assert_eq!(word_progress_value(1_000, 400, 1_000), 0.0);
        assert_eq!(word_progress_value(1_000, 400, 1_200), 0.5);
        assert_eq!(word_progress_value(1_000, 400, 1_400), 1.0);
        assert_eq!(word_progress_value(1_000, 400, 1_900), 1.0);
    }

    #[test]
    fn emphasis_snapping_bounds_distinct_font_sizes_and_scroll_target_clamps() {
        let mut sizes = std::collections::BTreeSet::new();
        for i in 0..=1000 {
            let e = i as f32 / 1000.0;
            sizes.insert(discrete_classic_lyric_font_size(22.0, 28.0, e) as i32);
        }
        assert!(
            sizes.len() <= 4,
            "expected bounded glyph sizes, got {sizes:?}"
        );
        assert_eq!(snapped_emphasis_step(f32::NAN), 0.0);

        assert_eq!(
            compute_lyric_scroll_target(300.0, 40.0, 100.0, 0.0, 0.0, 500.0, 0.5),
            None
        );
        // Item center is at content y = 200 + (300 - 100) + 20 = 420; centered in 400px viewport -> 220.
        assert_eq!(
            compute_lyric_scroll_target(300.0, 40.0, 100.0, 400.0, 200.0, 500.0, 0.5),
            Some(220.0)
        );
        // Original three anchors (0.30, 0.50, 0.70) on the same real item.
        assert_eq!(compute_lyric_scroll_target(300., 40., 100., 400., 200., 500., 0.30), Some(300.));
        assert_eq!(compute_lyric_scroll_target(300., 40., 100., 400., 200., 500., 0.70), Some(140.));
        assert!((discrete_classic_lyric_font_size(16. * 0.97, 16., 0.) - 15.52).abs() < 1e-5);
        // Sub-pixel delta suppressed.
        assert_eq!(
            compute_lyric_scroll_target(280.0, 40.0, 100.0, 400.0, 200.0, 500.0, 0.5),
            None
        );
        // Clamped to max_scroll_top.
        assert_eq!(
            compute_lyric_scroll_target(900.0, 40.0, 100.0, 400.0, 200.0, 350.0, 0.5),
            Some(350.0)
        );
    }

    #[test]
    fn classic_volume_icon_level_matches_qml_round_and_clamp() {
        // 0% and non-finite / negative -> volume0
        assert_eq!(classic_volume_icon_level(0.0), 0);
        assert_eq!(classic_volume_icon_level(-0.0), 0);
        assert_eq!(classic_volume_icon_level(-0.2), 0);
        assert_eq!(classic_volume_icon_level(-1.5), 0);
        assert_eq!(classic_volume_icon_level(f64::NAN), 0);
        assert_eq!(classic_volume_icon_level(f64::INFINITY), 0);
        assert_eq!(classic_volume_icon_level(f64::NEG_INFINITY), 0);

        // Differs from FloatingPlayer.qml: non-zero values < 1/6 round to 0.
        assert_eq!(classic_volume_icon_level(0.001), 0);
        assert_eq!(classic_volume_icon_level(0.166), 0);
        assert_eq!(classic_volume_icon_level(0.167), 1);
        assert_eq!(classic_volume_icon_level(1.0 / 6.0), 1);

        // Mid-point boundary 49.9% / 50.0%
        assert_eq!(classic_volume_icon_level(0.499), 1);
        assert_eq!(classic_volume_icon_level(0.50), 2);

        // Upper boundary and above-range clamp
        assert_eq!(classic_volume_icon_level(1.0), 2);
        assert_eq!(classic_volume_icon_level(1.2), 2);
        assert_eq!(classic_volume_icon_level(10.0), 2);
    }

    #[test]
    fn classic_mode_icon_kind_matches_listenfree_states() {
        assert_eq!(
            classic_mode_icon_kind(false, ClassicRepeatKind::Off),
            ClassicModeIconKind::Sequential
        );
        assert_eq!(
            classic_mode_icon_kind(false, ClassicRepeatKind::All),
            ClassicModeIconKind::Repeat
        );
        assert_eq!(
            classic_mode_icon_kind(false, ClassicRepeatKind::One),
            ClassicModeIconKind::RepeatOne
        );
        assert_eq!(
            classic_mode_icon_kind(true, ClassicRepeatKind::Off),
            ClassicModeIconKind::Shuffle
        );
        assert_eq!(
            classic_mode_icon_kind(true, ClassicRepeatKind::All),
            ClassicModeIconKind::Shuffle
        );
        assert_eq!(
            classic_mode_icon_kind(true, ClassicRepeatKind::One),
            ClassicModeIconKind::Shuffle
        );
    }

    #[test]
    fn classic_transport_glyph_sizes_match_qml_at_target_viewports() {
        // NowPlayingPage.qml controlScale = clamp(min(w/1066, h/709), 0.75, 1.25)
        // RoundIconButton.qml glyphSize = diameter * 0.52
        // Note: existing compute_classic_layout keeps volume_icon_size.max(18.0) unchanged.
        let cases = [
            // (w, h, expected_scale, expected_vol_icon_in_existing_layout)
            (800.0, 600.0, 800.0 / 1066.0, 18.0),
            (1000.0, 660.0, 660.0 / 709.0, 20.0 * (660.0 / 709.0)),
            (2560.0, 1600.0, 1.25, 25.0),
        ];

        for (w, h, scale, expected_vol_icon) in cases {
            let l = compute_classic_layout(w, h);
            approx_eq(l.control_scale, scale);
            approx_eq(l.transport_scale, scale);

            let mode_d = 40.0 * scale;
            let skip_d = 48.0 * scale;
            let play_d = 64.0 * scale;

            approx_eq(l.mode_button_size, mode_d);
            approx_eq(l.skip_button_size, skip_d);
            approx_eq(l.play_button_size, play_d);
            approx_eq(l.volume_icon_size, expected_vol_icon);

            approx_eq(classic_round_glyph_size(l.mode_button_size), mode_d * 0.52);
            approx_eq(classic_round_glyph_size(l.skip_button_size), skip_d * 0.52);
            approx_eq(classic_round_glyph_size(l.play_button_size), play_d * 0.52);
        }

        // Degenerate diameters map cleanly to 0.0.
        assert_eq!(classic_round_glyph_size(0.0), 0.0);
        assert_eq!(classic_round_glyph_size(-40.0), 0.0);
        assert_eq!(classic_round_glyph_size(f32::NAN), 0.0);
        assert_eq!(classic_round_glyph_size(f32::INFINITY), 0.0);
    }

    #[test]
    fn classic_settings_svg_matches_original_bytes() {
        let svg = include_str!("../../../assets/icons/listenfree-settings.svg");
        assert_eq!(svg.len(), 242);
        assert_eq!(
            svg,
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6h16M4 12h16M4 18h16"/><path d="M8 3v6M16 9v6M10 15v6" stroke-width="3"/></svg>"#
        );
        assert!(!svg.contains("transform="));
    }
}
