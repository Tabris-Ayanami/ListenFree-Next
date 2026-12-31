//! LyricsPanel.qml:336–352, 396–403, 533–537 and 654.
//! The word accents follow focusAmount, while the whole row independently
//! crossfades with focusOpacity. Neither animation owns the media playhead.

use crate::ui::now_playing_morph::spline;
use std::time::{Duration, Instant};

const ENTER: Duration = Duration::from_millis(300);
const LEAVE: Duration = Duration::from_millis(450);
const OPACITY: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sample {
    pub amount: f32,
    // Normalized interpolation between inactive and active row opacity.
    opacity_mix: f32,
}

impl Sample {
    fn settled(current: bool) -> Self {
        let value = if current { 1.0 } else { 0.0 };
        Self {
            amount: value,
            opacity_mix: value,
        }
    }

    pub fn row_opacity(self, karaoke: bool) -> f32 {
        if karaoke {
            1.0 - 0.15 * self.opacity_mix
        } else {
            0.2 + 0.8 * self.opacity_mix
        }
    }

    pub fn secondary_opacity(self, karaoke: bool) -> f32 {
        if karaoke {
            0.22 + 0.58 * self.amount
        } else {
            1.0
        }
    }
}

struct Transition {
    row: usize,
    started: Instant,
    from: Sample,
    entering: bool,
}

impl Transition {
    fn duration(&self) -> Duration {
        if self.entering { ENTER } else { LEAVE }
    }

    fn sample(&self, now: Instant) -> Sample {
        let elapsed = now.saturating_duration_since(self.started);
        let progress = |span: Duration| (elapsed.as_secs_f32() / span.as_secs_f32()).min(1.0);
        let amount = spline(progress(self.duration()), 0.25, 0.1, 0.25, 1.0);
        let end = Sample::settled(self.entering);
        Sample {
            amount: self.from.amount + (end.amount - self.from.amount) * amount,
            opacity_mix: self.from.opacity_mix
                + (end.opacity_mix - self.from.opacity_mix) * progress(OPACITY),
        }
    }
}

#[derive(Default)]
pub(crate) struct LyricFocus {
    current: Option<usize>,
    // Usually just the entering and leaving rows. Rapid line changes can
    // overlap a few releases without allocating arrays for the entire song.
    transitions: Vec<Transition>,
}

impl LyricFocus {
    pub fn reset(&mut self, current: Option<usize>) {
        self.current = current;
        self.transitions.clear();
    }

    pub fn sample(&self, row: usize, now: Instant) -> Sample {
        self.transitions.iter().find(|t| t.row == row).map_or_else(
            || Sample::settled(self.current == Some(row)),
            |t| t.sample(now),
        )
    }

    pub fn retarget(&mut self, next: Option<usize>, immediate: bool, now: Instant) {
        if immediate {
            self.reset(next);
            return;
        }
        if self.current == next {
            return;
        }
        for row in [self.current, next].into_iter().flatten() {
            let from = self.sample(row, now);
            let entering = next == Some(row);
            self.transitions.retain(|t| t.row != row);
            if from != Sample::settled(entering) {
                self.transitions.push(Transition {
                    row,
                    started: now,
                    from,
                    entering,
                });
            }
        }
        self.current = next;
    }

    pub fn active(&self) -> bool {
        !self.transitions.is_empty()
    }

    pub fn tick(&mut self, now: Instant, immediate: bool) -> bool {
        let repaint = self.active();
        if immediate {
            self.transitions.clear();
        } else {
            self.transitions
                .retain(|t| now.saturating_duration_since(t.started) < t.duration().max(OPACITY));
        }
        // Include the final settled frame, then stop requesting updates.
        repaint
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) {
        assert!((a - b).abs() < 0.00002, "got {a}, expected {b}");
    }

    #[test]
    fn lyric_focus_uses_qml_bezier_and_independent_linear_opacity() {
        let t = Instant::now();
        let mut focus = LyricFocus::default();
        focus.reset(Some(4));
        focus.retarget(Some(5), false, t);
        // At Bezier parameter 1/2 the curve has x=.3125, y=.5375.
        close(
            focus.sample(5, t + Duration::from_micros(93750)).amount,
            0.5375,
        );
        close(
            focus.sample(4, t + Duration::from_micros(140625)).amount,
            0.4625,
        );
        let middle = focus.sample(5, t + Duration::from_millis(200));
        close(middle.row_opacity(false), 0.6);
        close(middle.row_opacity(true), 0.925);
        let arrived = focus.sample(5, t + ENTER);
        close(arrived.amount, 1.0);
        close(arrived.secondary_opacity(true), 0.8);
        close(arrived.row_opacity(false), 0.8);
        let leaving = focus.sample(4, t + OPACITY);
        close(leaving.row_opacity(false), 0.2);
        close(leaving.row_opacity(true), 1.0);
        assert!(leaving.amount > 0.0);
        assert!(focus.tick(t + LEAVE, false));
        assert!(!focus.active());
        assert!(!focus.tick(t + LEAVE, false));
        close(focus.sample(4, t + LEAVE).secondary_opacity(true), 0.22);
    }

    #[test]
    fn lyric_focus_reverse_samples_both_channels_and_keeps_older_releases() {
        let t = Instant::now();
        let mut focus = LyricFocus::default();
        focus.reset(Some(0));
        focus.retarget(Some(1), false, t);
        let turn = t + Duration::from_millis(100);
        let a = focus.sample(0, turn);
        let b = focus.sample(1, turn);
        focus.retarget(Some(0), false, turn);
        assert_eq!(focus.sample(0, turn), a);
        assert_eq!(focus.sample(1, turn), b);
        let next = turn + Duration::from_millis(50);
        assert!(focus.sample(0, next).amount > a.amount);
        assert!(focus.sample(1, next).amount < b.amount);
        focus.retarget(Some(2), false, next);
        let released = turn + LEAVE;
        focus.tick(released, false);
        assert_eq!(focus.sample(1, released), Sample::settled(false));
        assert!(focus.sample(0, released).amount > 0.0);
    }

    #[test]
    fn lyric_focus_seek_reduced_motion_and_song_reset_have_no_stale_rows() {
        let t = Instant::now();
        let mut focus = LyricFocus::default();
        focus.reset(Some(8));
        focus.retarget(Some(8000), false, t);
        focus.retarget(Some(8000), false, t + Duration::from_millis(100));
        assert_eq!(focus.sample(8000, t + ENTER).amount, 1.0);
        assert_eq!(focus.transitions.len(), 2);
        focus.retarget(Some(8000), true, t + ENTER);
        assert!(!focus.active());
        assert_eq!(focus.sample(8000, t + ENTER), Sample::settled(true));
        focus.retarget(None, false, t + OPACITY);
        assert!(focus.tick(t + LEAVE, true));
        assert!(!focus.active());
        assert_eq!(focus.sample(8000, t + LEAVE), Sample::settled(false));
        focus.reset(Some(0));
        assert_eq!(focus.sample(0, t + LEAVE), Sample::settled(true));
        assert_eq!(focus.sample(8, t + LEAVE), Sample::settled(false));
    }
}
