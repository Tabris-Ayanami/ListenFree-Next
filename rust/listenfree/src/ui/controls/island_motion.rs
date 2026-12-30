//! Original FloatingPlayer.qml's 280 ms geometry spline and 220/170 ms
//! capsule transitions. State is retargeted from its sampled on-screen value.
//! No animation frames are required once the value has settled.
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(super) enum Curve {
    Linear,
    Island,
    /// Unhurried cubic-bezier(0.42, 0.0, 0.18, 1.0) for Elegant expand/collapse.
    IslandElegant,
    CubicInOut,
    CubicOut,
}

fn bezier_axis(t: f32, a: f32, b: f32) -> f32 {
    let inv = 1.0 - t;
    3.0 * inv * inv * t * a + 3.0 * inv * t * t * b + t * t * t
}

fn bezier_spline(x: f32, x1: f32, x2: f32) -> f32 {
    let mut lo = 0.0;
    let mut hi = 1.0;
    for _ in 0..18 {
        let t = (lo + hi) * 0.5;
        if bezier_axis(t, x1, x2) < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    bezier_axis((lo + hi) * 0.5, 0.0, 1.0)
}

fn island_spline(x: f32) -> f32 {
    // QML Easing.BezierSpline [0.77, 0, 0.175, 1, 1, 1].
    bezier_spline(x, 0.77, 0.175)
}

impl Curve {
    fn map(self, t: f32) -> f32 {
        if t <= 0.0 { return 0.0; }
        if t >= 1.0 { return 1.0; }
        match self {
            Self::Linear => t,
            Self::Island => island_spline(t),
            Self::IslandElegant => bezier_spline(t, 0.42, 0.18),
            Self::CubicInOut => if t < 0.5 { 4.0*t*t*t } else { 1.0 - (-2.0*t + 2.0).powi(3)*0.5 },
            Self::CubicOut => 1.0 - (1.0 - t).powi(3),
        }
    }
}

#[derive(Clone, Copy)]
struct Travel {
    from: f32,
    since: Instant,
    duration: Duration,
}

#[derive(Clone, Copy)]
pub(super) struct MotionValue {
    value: f32,
    target: f32,
    travel: Option<Travel>,
}

impl MotionValue {
    pub(super) fn new(initial: bool) -> Self {
        let value = if initial { 1.0 } else { 0.0 };
        Self { value, target: value, travel: None }
    }

    pub(super) fn current(&self) -> f32 { self.value }

    pub(super) fn moving(&self) -> bool { self.travel.is_some() }

    pub(super) fn advance(&mut self, now: Instant, curve: Curve) -> f32 {
        if let Some(t) = self.travel {
            let linear = (now.saturating_duration_since(t.since).as_secs_f32() / t.duration.as_secs_f32()).clamp(0.0, 1.0);
            self.value = t.from + (self.target - t.from) * curve.map(linear);
            if linear >= 1.0 {
                self.value = self.target;
                self.travel = None;
            }
        }
        self.value
    }

    pub(super) fn update(&mut self, now: Instant, open: bool, reduced: bool, duration_ms: u64, curve: Curve) -> (f32, bool) {
        let target = if open { 1.0 } else { 0.0 };
        if reduced || duration_ms == 0 {
            self.value = target;
            self.target = target;
            self.travel = None;
            return (target, false);
        }
        self.advance(now, curve);
        if target != self.target {
            self.target = target;
            // FloatingPlayer.qml uses fixed-duration Behaviors even on reversal.
            // Only AppShell's separate shared-cover clock scales by distance.
            self.travel = if target != self.value {
                Some(Travel {
                    from: self.value,
                    since: now,
                    duration: Duration::from_millis(duration_ms),
                })
            } else {
                self.value = target;
                None
            };
        }
        (self.value.clamp(0.0, 1.0), self.travel.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn island_curve_respects_qml_endpoints_and_monotonicity() {
        assert_eq!(Curve::Island.map(0.0),0.0);
        let mut prev=0.0;
        for n in 1..=1000 {
            let now=Curve::Island.map(n as f32/1000.0);
            assert!(now>=prev && now<=1.0);
            prev=now;
        }
        assert_eq!(prev,1.0);
        assert!((Curve::Island.map(0.5)-0.5).abs()<0.1);
        assert!((Curve::CubicInOut.map(0.5)-0.5).abs()<1e-6);
        assert_eq!(Curve::IslandElegant.map(0.0), 0.0);
        assert_eq!(Curve::IslandElegant.map(1.0), 1.0);
        // Elegant curve has a gentler mid-slope than the aggressive QML quartic whip.
        let elegant_mid_slope = Curve::IslandElegant.map(0.55) - Curve::IslandElegant.map(0.45);
        let qml_mid_slope = Curve::Island.map(0.55) - Curve::Island.map(0.45);
        assert!(elegant_mid_slope < qml_mid_slope);
    }
    #[test]
    fn retarget_is_continuous_with_no_idle_frames() {
        let now=Instant::now();
        let mut m=MotionValue::new(false);
        assert_eq!(m.update(now,true,false,280,Curve::Island),(0.0,true));
        let at=now+Duration::from_millis(130);
        let (before,_)=m.update(at,true,false,280,Curve::Island);
        let (after,active)=m.update(at,false,false,280,Curve::Island);
        assert!(active && (before-after).abs()<1e-6);
        assert_eq!(m.update(now+Duration::from_secs(1),false,false,280,Curve::Island),(0.0,false));
        assert_eq!(m.update(now+Duration::from_secs(2),false,false,280,Curve::Island),(0.0,false));
        assert_eq!(m.update(now+Duration::from_secs(3),true,true,280,Curve::Island),(1.0,false));
    }
    #[test]
    fn interrupted_behaviors_keep_their_qml_durations() {
        for (ms, curve) in [
            (280, Curve::Island),
            (280, Curve::CubicInOut),
            (150, Curve::Linear),
            (220, Curve::CubicOut),
            (170, Curve::CubicOut),
        ] {
            let start = Instant::now();
            let mut motion = MotionValue::new(false);
            motion.update(start, true, false, ms, curve);
            let reverse = start + Duration::from_millis(ms / 2);
            let (at_turn, active) = motion.update(reverse, false, false, ms, curve);
            assert!(active && (at_turn - curve.map(0.5)).abs() < 1e-5);
            let halfway = reverse + Duration::from_millis(ms / 2);
            let (value, active) = motion.update(halfway, false, false, ms, curve);
            assert!(active && (value - at_turn * (1.0 - curve.map(0.5))).abs() < 1e-5);
            let end = reverse + Duration::from_millis(ms);
            assert_eq!(motion.update(end, false, false, ms, curve), (0.0, false));
        }
    }
    #[test]
    fn capsule_220_ms_has_expected_settle() {
        let now=Instant::now();
        let mut motion=MotionValue::new(false);
        motion.update(now,true,false,220,Curve::CubicOut);
        let (p,active)=motion.update(now+Duration::from_millis(110),true,false,220,Curve::CubicOut);
        assert!(active && (p-0.875).abs()<1e-6);
        assert_eq!(motion.update(now+Duration::from_millis(220),true,false,220,Curve::CubicOut),(1.0,false));
    }
}
