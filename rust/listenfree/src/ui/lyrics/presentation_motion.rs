//! Production adapters for the legacy LyricsPanel motion descriptors.
//! Blur is isolated content blur (not backdrop blur): the background and active
//! text must remain sharp. Only visible groups and previously unmeasured neighbors are laid out.
use std::time::{Duration, Instant};

use super::{
    lrc::LrcLine,
    original_presentation::{
        LyricInactiveBlurInput, LyricLineSpringInput, LyricSpringParams, compute_line_spring_params,
        evaluate_inactive_blur,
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

pub(crate) fn scroll_params_for_style(
    lines: Option<&[LrcLine]>,
    current: Option<usize>,
    position_ms: u64,
    seeking: bool,
    style: meliora_settings::interface::UiMotionStyle,
) -> LyricSpringParams {
    let lines = lines.unwrap_or_default();
    let row = current.and_then(|i| lines.get(i));
    let previous = current.and_then(|i| i.checked_sub(1)).and_then(|i| lines.get(i));
    let mut params = compute_line_spring_params(LyricLineSpringInput {
        seeking,
        current_line_time_ms: row.map(|line| line.time_ms as f64),
        previous_line_time_ms: previous.map(|line| line.time_ms as f64),
        is_last_line: current.is_some_and(|i| i + 1 == lines.len()),
        last_word_end_ms: row.and_then(|line| line.words.last())
            .map(|word| word.time_ms.saturating_add(word.duration_ms) as f64),
        render_position_ms: position_ms as f64,
    });
    // Same QML response, played faster in the Bright motion style.
    if style.is_bright() {
        params.stiffness *= 1.2 * 1.2;
        params.damping *= 1.2;
    }
    params
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn scroll_uses_original_springs_and_preserves_damping_ratio_in_bright_mode() {
        use meliora_settings::interface::UiMotionStyle::{Bright, Elegant};
        let lines = vec![
            LrcLine { time_ms: 0, text: "a".into(), translation: None, romanization: None, words: vec![], is_duet: false, is_bg: false },
            LrcLine { time_ms: 600, text: "b".into(), translation: None, romanization: None, words: vec![], is_duet: false, is_bg: false },
        ];
        let e = scroll_params_for_style(Some(&lines), Some(1), 600, false, Elegant);
        let b = scroll_params_for_style(Some(&lines), Some(1), 600, false, Bright);
        let zeta = |p: LyricSpringParams| p.damping / (2.0 * (p.stiffness * p.mass).sqrt());
        assert_eq!(scroll_params_for_style(Some(&lines), Some(1), 600, true, Elegant),
            LyricSpringParams::LINE_SEEK);
        assert!((zeta(e) - zeta(b)).abs() < 1e-6);
        assert!(e.stiffness < b.stiffness);
    }
}
