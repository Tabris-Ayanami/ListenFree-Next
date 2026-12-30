//! Original FloatingPlayer.qml:124–149 at 09e69cfe03520709aa6b131adbda131516214371.
//! 30 s per revolution, only collapsed and not in the shared-artwork transition;
//! pause preserves angle, expansion/reduced motion resets. No background timer.
use std::time::{Duration, Instant};

const REVOLUTION: Duration = Duration::from_secs(30);
const NO_FRAME_GAP: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(crate) struct DiscMotion {
    phase: f64,
    last_playing: Option<Instant>,
}

impl DiscMotion {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    /// Advances from the rendered monotonic clock. When the OS stops delivering
    /// frames (hidden/minimized window), re-enter without simulating missed work.
    pub(crate) fn sample(
        &mut self,
        now: Instant,
        enabled: bool,
        playing: bool,
    ) -> Option<(f32, bool)> {
        if !enabled {
            self.reset();
            return None;
        }
        if let Some(last) = self.last_playing.take() {
            let elapsed = now.saturating_duration_since(last);
            if elapsed <= NO_FRAME_GAP {
                self.phase = (self.phase + elapsed.as_secs_f64() / REVOLUTION.as_secs_f64()) % 1.0;
            } else {
                // No frames were requested/delivered during the hidden interval.
                self.phase = 0.0;
            }
        }
        self.last_playing = playing.then_some(now);
        Some(((self.phase * std::f64::consts::TAU) as f32, playing))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_thirty_second_clock_and_pause() {
        let now = Instant::now();
        let mut motion = DiscMotion::default();
        assert_eq!(motion.sample(now, true, true), Some((0.0, true)));
        for n in 1..=300 {
            motion.sample(now + Duration::from_millis(n * 100), true, true);
        }
        let (angle, _) = motion.sample(now + REVOLUTION, true, true).unwrap();
        assert!(angle < 0.0001 || angle > std::f32::consts::TAU - 0.0001);
        let pause = now + REVOLUTION + Duration::from_millis(500);
        let frozen = motion.sample(pause, true, false).unwrap();
        assert!((frozen.0 - std::f32::consts::TAU / 60.0).abs() < 0.0001);
        assert_eq!(motion.sample(pause + REVOLUTION, true, false), Some(frozen));
        assert_eq!(motion.sample(pause + REVOLUTION, true, true), Some((frozen.0,true)));
    }

    #[test]
    fn expansion_reduced_motion_and_unmounted_gap_reset() {
        let now = Instant::now();
        let mut motion = DiscMotion::default();
        motion.sample(now, true, true);
        assert!(motion.sample(now + Duration::from_millis(300), true, true).unwrap().0 > 0.0);
        assert_eq!(motion.sample(now + Duration::from_secs(2), true, true), Some((0.0,true)));
        assert_eq!(motion.sample(now + Duration::from_secs(2), false, true), None);
        assert_eq!(motion.sample(now + Duration::from_secs(5), true, false), Some((0.0,false)));
    }
}
