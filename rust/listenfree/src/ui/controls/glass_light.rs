//! Small event-driven optical-light motion. The pointer steers only the
//! existing GPU bevel reflection, not the UI geometry or backdrop radius.
use gpui::Filter;
use std::time::Instant;

const DEFAULT: f32 = Filter::DEFAULT_GLASS_LIGHT_X;
const EPSILON: f32 = 0.004;

pub(super) struct GlassLight {
    current: f32,
    target: f32,
    last: Option<Instant>,
}
impl GlassLight {
    pub const fn new() -> Self {
        Self {
            current: DEFAULT,
            target: DEFAULT,
            last: None,
        }
    }
    pub const fn value(&self) -> f32 {
        self.current
    }
    pub fn reset(&mut self) {
        *self = Self::new();
    }
    fn aim(&mut self, target: f32, now: Instant) -> bool {
        if (self.target - target).abs() < 0.018 {
            return false;
        }
        if self.last.is_none() {
            self.last = Some(now);
        }
        self.target = target;
        true
    }
    pub fn point(&mut self, horizontal: f32, now: Instant) -> bool {
        if !horizontal.is_finite() {
            return false;
        }
        // Keep light on the upper hemisphere. The motion is intentionally
        // restrained rather than a spotlight following the cursor on text.
        let x = (horizontal.clamp(0., 1.) * 2.0 - 1.0).clamp(-1.0, 1.0);
        self.aim(0.78 * x, now)
    }
    pub fn leave(&mut self, now: Instant) -> bool {
        // Always restore the exact original direction, even within quantization.
        if self.target == DEFAULT {
            return false;
        }
        if self.last.is_none() {
            self.last = Some(now);
        }
        self.target = DEFAULT;
        true
    }
    /// Returns whether another frame is necessary. Reduced motion snaps to the
    /// fixed optical light; no background timer or animation remains.
    pub fn sample(&mut self, now: Instant, reduced: bool) -> bool {
        if reduced {
            self.reset();
            return false;
        }
        let Some(last) = self.last else {
            return false;
        };
        let dt = now.saturating_duration_since(last).as_secs_f32();
        let blend = 1.0 - (-dt / 0.052).exp();
        self.current += (self.target - self.current) * blend;
        if (self.current - self.target).abs() <= EPSILON {
            self.current = self.target;
            self.last = None;
            false
        } else {
            self.last = Some(now);
            true
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn light_is_continuous_reversible_and_stops_when_settled() {
        let mut motion = GlassLight::new();
        let start = Instant::now();
        assert!(!motion.sample(start, false));
        assert!(motion.point(1.0, start));
        assert!(motion.sample(start, false));
        assert_eq!(motion.value(), DEFAULT);
        let mid = start + Duration::from_millis(40);
        assert!(motion.sample(mid, false));
        let first = motion.value();
        assert!(first > DEFAULT && first < 0.78);
        assert!(motion.point(0.0, mid));
        motion.sample(mid, false);
        assert_eq!(motion.value(), first);
        assert!(!motion.sample(mid + Duration::from_secs(1), false));
        assert_eq!(motion.value(), -0.78);
        assert!(motion.leave(mid + Duration::from_secs(1)));
        assert!(!motion.sample(mid + Duration::from_secs(2), false));
        assert_eq!(motion.value(), DEFAULT);
        assert!(!motion.point(f32::NAN, mid));
        assert!(motion.point(1.0, mid));
        assert!(!motion.sample(mid, true));
        assert_eq!(motion.value(), DEFAULT);
    }
}
