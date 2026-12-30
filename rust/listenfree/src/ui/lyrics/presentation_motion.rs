//! Production adapters for the legacy LyricsPanel motion descriptors.
//! Blur is isolated content blur (not backdrop blur): the background and active
//! text must remain sharp. GPUI only builds the visible/overscan list elements.
use std::time::{Duration, Instant};

use crate::ui::components::scrollbar::ScrollableHandle;
use gpui::{ListState, Pixels, px};
use super::row_stagger::{StaggeredRows, measured_schedule};

use super::{
    lrc::LrcLine,
    original_presentation::{
        LINE_SPRING_GAP_MAX_MS, LINE_SPRING_GAP_MIN_MS, LyricInactiveBlurInput, LyricSpringParams,
        LyricSpringState, evaluate_inactive_blur,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BlurTarget {
    enabled: bool,
    compact: bool,
    focus: Option<usize>,
    touch: bool,
}

impl BlurTarget {
    fn radius(self, row: usize) -> f32 {
        evaluate_inactive_blur(LyricInactiveBlurInput {
            inactive_blur_enabled: self.enabled,
            row_index: row,
            focus_line_index: self.focus,
            panel_width: if self.compact { 1024.0 } else { 1025.0 },
            touch_browsing: self.touch,
            panel_visible: true,
            animation_active: true,
            ui_motion_enabled: true,
            system_reduced_motion: false,
            near_viewport: true,
        })
        .radius_px
    }
}

/// One retargetable blur transition per panel. Row starts are only updated on
/// a change of focus, width class, browsing mode, or settings, not every frame.
#[derive(Default)]
pub(crate) struct LyricBlurMotion {
    target: Option<BlurTarget>,
    starts: Vec<f32>,
    started: Option<Instant>,
    browsing: bool,
    touch: bool,
}

impl LyricBlurMotion {
    pub(crate) fn reset(&mut self) {
        self.target = None;
        self.starts.clear();
        self.started = None;
        self.clear_browsing();
    }

    /// Manual wheel/drag browsing pauses auto-scroll and clears inactive-line
    /// blur so scrolled lines stay readable, without freezing live lyric focus.
    pub(crate) fn browse(&mut self, _current: Option<usize>, _continuous: bool) {
        self.browsing = true;
        self.touch = true;
    }

    pub(crate) fn clear_browsing(&mut self) {
        self.browsing = false;
        self.touch = false;
    }

    /// Playback focus is decoupled from manual scroll browsing and always tracks
    /// the live active lyric line.
    pub(crate) fn focus(&self, current: Option<usize>) -> Option<usize> {
        current
    }

    pub(crate) fn update(
        &mut self,
        count: usize,
        current: Option<usize>,
        width: f32,
        enabled: bool,
        reduced_motion: bool,
        now: Instant,
    ) {
        let next = BlurTarget {
            enabled,
            compact: width <= 1024.0,
            focus: self.focus(current),
            touch: self.touch,
        };
        if self.target == Some(next) && self.starts.len() == count {
            if reduced_motion || !self.animating(now) {
                self.started = None;
            }
            return;
        }
        if self.target.is_none() || self.starts.len() != count || reduced_motion || !enabled {
            self.starts.resize(count, 0.0);
            self.target = Some(next);
            self.started = None;
            return;
        }
        // Sample each old curve before replacing its start, preserving the
        // visual state even during rapid lyric changes or wheel interaction.
        let mut changed = false;
        for row in 0..count {
            let value = self.radius_at(row, now);
            self.starts[row] = value;
            changed |= (value - next.radius(row)).abs() > 0.008;
        }
        self.target = Some(next);
        self.started = changed.then_some(now);
    }

    pub(crate) fn animating(&self, now: Instant) -> bool {
        self.started
            .is_some_and(|start| now.saturating_duration_since(start) < Duration::from_millis(400))
    }

    pub(crate) fn tick(&mut self, now: Instant) -> bool {
        if self.started.is_none() {
            return false;
        }
        if !self.animating(now) {
            self.started = None;
        }
        true
    }

    /// Apply the live percentage after sampling the original QML curve. No
    /// retarget or per-track pass is needed for a single slider movement.
    pub(crate) fn scaled_radius_at(&self, row: usize, now: Instant, strength: u32) -> f32 {
        if strength == 0 { return 0.0; }
        self.radius_at(row, now) * (strength.min(200) as f32 / 100.0)
    }

    fn radius_at(&self, row: usize, now: Instant) -> f32 {
        let Some(target) = self.target else {
            return 0.0;
        };
        if !target.enabled {
            return 0.0;
        }
        let end = target.radius(row);
        let Some(start) = self.started else {
            return end;
        };
        let begin = self.starts.get(row).copied().unwrap_or(end);
        let incoming = target.focus == Some(row);
        let milliseconds = now.saturating_duration_since(start).as_secs_f32() * 1000.0;
        let progress = (milliseconds / if incoming { 180.0 } else { 400.0 }).clamp(0.0, 1.0);
        let eased = if incoming {
            1.0 - (1.0 - progress).powi(3)
        } else {
            progress
        };
        let result = begin + (end - begin) * eased;
        if result <= 0.008 { 0.0 } else { result }
    }
}

/// Virtualized ListState does not support Qt's content edge margins when
/// total vertical padding equals the viewport height. Two inert virtual rows
/// model exactly the original half-screen margins without affecting lyric IDs.
pub(crate) fn virtual_lyric_count(count: usize) -> usize {
    if count == 0 {
        0
    } else {
        count.saturating_add(2)
    }
}
pub(crate) fn virtual_lyric_index(index: usize) -> usize {
    index.saturating_add(1)
}
pub(crate) fn lyric_index_from_virtual(index: usize, count: usize) -> Option<usize> {
    index.checked_sub(1).filter(|&i| i < count)
}
pub(crate) fn lyric_edge_margin(viewport_height: Pixels) -> Pixels {
    px((viewport_height.as_f32() * 0.5).max(0.0))
}

/// Common virtual-list spring plus independent row springs. The common
/// surface maintains virtualization; each measured row receives a relative
/// correction, equivalent to its own original delayed position spring.
pub(crate) struct LyricSpringFollow {
    spring: LyricSpringState,
    rows: StaggeredRows,
    last: Option<Instant>,
}
impl Default for LyricSpringFollow {
    fn default() -> Self {
        Self {
            spring: LyricSpringState::new(LyricSpringParams::LINE_SEEK, true),
            rows: StaggeredRows::default(),
            last: None,
        }
    }
}
impl LyricSpringFollow {
    pub(crate) fn cancel(&mut self) { *self = Self::default(); }
    pub(crate) fn is_active(&self) -> bool { self.spring.running() || self.rows.active() }
    pub(crate) fn row_offset(&self, index: usize) -> Pixels {
        self.rows.offset(index)
    }
    pub(crate) fn follow_to(
        &mut self, handle: &ScrollableHandle, target: Pixels, snap: bool,
        params: LyricSpringParams, stagger: Option<(&ListState, usize, Option<usize>)>,
    ) -> bool {
        self.follow_to_with_style(handle, target, snap, params, stagger, meliora_settings::interface::UiMotionStyle::Elegant)
    }
    pub(crate) fn follow_to_with_style(
        &mut self, handle: &ScrollableHandle, target: Pixels, snap: bool,
        params: LyricSpringParams, stagger: Option<(&ListState, usize, Option<usize>)>,
        style: meliora_settings::interface::UiMotionStyle,
    ) -> bool {
        let now = Instant::now();
        if self.is_active() {
            let _ = self.advance_at(handle, false, now);
        } else {
            self.spring = LyricSpringState::new(params, true);
            self.spring.retarget((-handle.offset().y).as_f32() as f64, params);
        }
        let from = (-handle.offset().y).as_f32() as f64;
        let target = target.max(px(0.0)).min(handle.max_offset().y.max(px(0.0))).as_f32() as f64;
        if snap {
            self.rows.clear();
        } else {
            let schedule = stagger.map_or_else(Vec::new, |(list, count, focus)|
                measured_schedule(list, count, focus, from, target, style.is_bright()));
            self.rows.retarget(self.spring, from, target, params, &schedule, stagger.is_some(), now);
        }
        self.spring.set_enabled(!snap);
        self.spring.retarget(target, params);
        self.last = Some(now);
        if snap || !self.spring.running() {
            return Self::set_position(handle, self.spring.target()) || self.rows.active();
        }
        true
    }
    pub(crate) fn advance_or_snap(&mut self, handle: &ScrollableHandle, snap: bool) -> bool {
        self.advance_at(handle, snap, Instant::now())
    }
    fn advance_at(&mut self, handle: &ScrollableHandle, snap: bool, now: Instant) -> bool {
        if !self.is_active() { return false; }
        if snap {
            let changed = self.rows.active();
            self.rows.clear();
            self.spring.set_enabled(false);
            self.last = Some(now);
            return Self::set_position(handle, self.spring.target()) || changed;
        }
        let dt = self.last.map_or(0.0, |last| now.saturating_duration_since(last).as_secs_f64());
        if self.spring.running() { self.spring.advance(dt); }
        self.last = Some(now);
        let changed = Self::set_position(handle, self.spring.value());
        let row_changed = self.rows.advance((-handle.offset().y).as_f32() as f64, now);
        let cleared = self.rows.clear_if_settled(self.spring.running());
        changed || row_changed || cleared || self.is_active()
    }
    fn set_position(handle: &ScrollableHandle, value: f64) -> bool {
        let offset = handle.offset();
        // Integer logical-pixel snapping retains stable glyph atlas keys;
        // every individual oscillator remains continuous.
        let top = px(value.round() as f32).max(px(0.0)).min(handle.max_offset().y.max(px(0.0)));
        if offset.y == -top { return false; }
        handle.set_offset(gpui::Point { x: offset.x, y: -top });
        true
    }
}

/// AMLL-calibrated fluid lyric scroll spring parameters (slightly underdamped
/// `ζ ≈ 0.83` in Elegant / `0.86` in Bright, replacing the overdamped `ζ ≈ 1.16`
/// QML playback coefficients so line transitions feel weightless and organic).
pub(crate) fn scroll_params_for_style(
    lines: Option<&[LrcLine]>,
    current: Option<usize>,
    position_ms: u64,
    seeking: bool,
    style: meliora_settings::interface::UiMotionStyle,
) -> LyricSpringParams {
    let bright = style.is_bright();
    let mass = if bright { 0.92 } else { 1.0 };
    let seek_params = if bright {
        LyricSpringParams { stiffness: 115.0, damping: 17.8, mass }
    } else {
        LyricSpringParams { stiffness: 88.0, damping: 15.6, mass }
    };
    let tail_params = if bright {
        LyricSpringParams { stiffness: 155.0, damping: 20.8, mass }
    } else {
        LyricSpringParams { stiffness: 116.0, damping: 18.2, mass }
    };

    let lines = lines.unwrap_or_default();
    let row = current.and_then(|i| lines.get(i));
    let previous = current
        .and_then(|i| i.checked_sub(1))
        .and_then(|i| lines.get(i));

    let is_last_line = current.is_some_and(|i| i + 1 == lines.len());
    let last_word_end_ms = row
        .and_then(|r| r.words.last())
        .map(|w| w.time_ms.saturating_add(w.duration_ms) as f64);
    if is_last_line && last_word_end_ms.is_some_and(|end| (position_ms as f64) >= end) {
        return tail_params;
    }
    if seeking {
        return seek_params;
    }
    let (Some(curr), Some(prev)) = (row, previous) else {
        return seek_params;
    };
    let gap = curr.time_ms as f64 - prev.time_ms as f64;
    if !gap.is_finite() || gap <= 0.0 {
        return seek_params;
    }
    let clamped = gap.clamp(LINE_SPRING_GAP_MIN_MS, LINE_SPRING_GAP_MAX_MS);
    let normalized =
        (clamped - LINE_SPRING_GAP_MIN_MS) / (LINE_SPRING_GAP_MAX_MS - LINE_SPRING_GAP_MIN_MS);
    let (base_k, span_k, zeta) = if bright {
        (150.0, 48.0, 0.86)
    } else {
        (108.0, 36.0, 0.83)
    };
    let stiffness = base_k + span_k * (1.0 - normalized).powf(0.25);
    let damping = 2.0 * zeta * (stiffness * mass).sqrt();
    LyricSpringParams {
        stiffness,
        damping,
        mass,
    }
}

#[allow(dead_code)]
pub(crate) fn scroll_params(
    lines: Option<&[LrcLine]>,
    current: Option<usize>,
    position_ms: u64,
    seeking: bool,
) -> LyricSpringParams {
    scroll_params_for_style(
        lines,
        current,
        position_ms,
        seeking,
        meliora_settings::interface::UiMotionStyle::Elegant,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn virtual_edges_never_change_lyric_identity_or_time() {
        assert_eq!(virtual_lyric_count(0), 0);
        assert_eq!(virtual_lyric_count(1), 3);
        assert_eq!(virtual_lyric_count(10), 12);
        assert_eq!(lyric_index_from_virtual(0, 10), None);
        assert_eq!(lyric_index_from_virtual(11, 10), None);
        for i in 0..10 {
            assert_eq!(
                lyric_index_from_virtual(virtual_lyric_index(i), 10),
                Some(i)
            );
        }
        assert_eq!(lyric_edge_margin(px(1000.0)), px(500.0));
        assert_eq!(lyric_edge_margin(px(551.0)), px(275.5));
        assert_eq!(lyric_edge_margin(px(0.0)), px(0.0));
    }
    #[test]
    fn half_viewport_edges_allow_first_and_last_centers() {
        use crate::ui::immersive::listenfree_layout::compute_lyric_scroll_target;
        for height in [480.0, 720.0, 1600.0] {
            let margin = lyric_edge_margin(px(height)).as_f32();
            let row = 72.0;
            let count = 13.0;
            let content = margin * 2.0 + count * row;
            let max = content - height;
            let first = compute_lyric_scroll_target(margin, row, 0.0, height, 0.0, max, 0.5);
            assert_eq!(first, Some(row / 2.0));
            let last = compute_lyric_scroll_target(
                margin + (count - 1.0) * row,
                row,
                0.0,
                height,
                0.0,
                max,
                0.5,
            );
            assert_eq!(last, Some(max - row / 2.0));
        }
    }
    #[test]
    fn blur_strength_scales_the_live_curve_without_restarting_or_blurring_focus() {
        let mut motion = LyricBlurMotion::default();
        let t = Instant::now();
        motion.update(10, Some(3), 1100.0, true, false, t);
        assert_eq!(motion.scaled_radius_at(3, t, 200), 0.0);
        assert_eq!(motion.scaled_radius_at(2, t, 100), 3.0);
        assert_eq!(motion.scaled_radius_at(9, t, 200), 10.0);
        assert_eq!(motion.scaled_radius_at(9, t, 0), 0.0);
        motion.update(10, Some(4), 1100.0, true, false, t);
        let mid = t + Duration::from_millis(90);
        assert!((motion.scaled_radius_at(4, mid, 50) - 0.125).abs() < 0.001);
        assert!((motion.scaled_radius_at(4, mid, 200) - 0.5).abs() < 0.001);
        motion.update(10, Some(4), 1100.0, false, false, mid);
        assert_eq!(motion.scaled_radius_at(2, mid, 200), 0.0);
        assert!(!motion.animating(mid));
        // Zero strength with switch enabled must not run a 400ms no-op blur animation.
        let mut zero_strength = LyricBlurMotion::default();
        zero_strength.update(10, Some(3), 1100.0, false, false, t);
        zero_strength.update(10, Some(4), 1100.0, false, false, mid);
        assert!(!zero_strength.animating(mid));
        assert_eq!(zero_strength.scaled_radius_at(2, mid, 0), 0.0);
    }
    #[test]
    fn blur_real_radius_incoming_outgoing_and_interrupted() {
        let mut motion = LyricBlurMotion::default();
        let t = Instant::now();
        motion.update(10, Some(3), 1100.0, true, false, t);
        assert_eq!(motion.radius_at(3, t), 0.0);
        assert_eq!(motion.radius_at(2, t), 3.0);
        assert_eq!(motion.radius_at(9, t), 5.0);
        motion.update(10, Some(4), 1100.0, true, false, t);
        assert_eq!(motion.radius_at(4, t), 2.0);
        let mid = t + Duration::from_millis(90);
        assert!((motion.radius_at(4, mid) - 0.25).abs() < 0.001);
        assert!(motion.radius_at(3, mid) > 0.0);
        let before = motion.radius_at(4, mid);
        motion.update(10, Some(5), 1100.0, true, false, mid);
        assert_eq!(motion.radius_at(4, mid), before);
        assert!(!motion.animating(mid + Duration::from_millis(401)));
    }
    #[test]
    fn browsing_decouples_scroll_from_live_focus_and_clears_blur() {
        let mut motion = LyricBlurMotion::default();
        let t = Instant::now();
        motion.update(10, Some(3), 600.0, true, true, t);
        motion.browse(Some(3), false);
        motion.update(10, Some(4), 600.0, true, true, t);
        // Active focus keeps advancing with playback while browsing.
        assert_eq!(motion.focus(Some(4)), Some(4));
        // Inactive blur clears while scrolling so the user can read browsed lines.
        assert_eq!(motion.radius_at(2, t), 0.0);
        motion.browse(Some(4), true);
        motion.update(10, Some(5), 600.0, true, true, t);
        assert_eq!(motion.focus(Some(5)), Some(5));
        assert_eq!(motion.radius_at(2, t), 0.0);
        motion.clear_browsing();
        motion.update(10, Some(5), 600.0, true, true, t);
        assert_eq!(motion.focus(Some(5)), Some(5));
        assert!(motion.radius_at(2, t) > 0.0);
        motion.update(10, Some(5), 600.0, false, false, t);
        assert_eq!(motion.radius_at(2, t), 0.0);
        assert!(!motion.animating(t));
    }
    #[test]
    fn fluid_scroll_springs_are_lightly_underdamped_and_style_aware() {
        use meliora_settings::interface::UiMotionStyle::{Bright, Elegant};
        let lines = vec![
            LrcLine { time_ms: 0, text: "a".into(), translation: None, romanization: None, words: vec![], is_duet: false, is_bg: false },
            LrcLine { time_ms: 600, text: "b".into(), translation: None, romanization: None, words: vec![], is_duet: false, is_bg: false },
        ];
        let e = scroll_params_for_style(Some(&lines), Some(1), 600, false, Elegant);
        let b = scroll_params_for_style(Some(&lines), Some(1), 600, false, Bright);
        let zeta = |p: LyricSpringParams| p.damping / (2.0 * (p.stiffness * p.mass).sqrt());
        assert!(zeta(e) > 0.78 && zeta(e) < 0.88);
        assert!(zeta(b) > 0.80 && zeta(b) < 0.90);
        assert!(e.stiffness < b.stiffness);
    }
}
