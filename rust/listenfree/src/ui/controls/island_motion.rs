//! Original FloatingPlayer.qml's 280 ms geometry spline and 220/170 ms
//! capsule transitions. State is retargeted from its sampled on-screen value.
//! No animation frames are required once the value has settled.
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(super) enum Curve {
    Island,
    CubicInOut,
    CubicOut,
}

fn bezier_axis(t: f32, a: f32, b: f32) -> f32 {
    let inv = 1.0 - t;
    3.0 * inv * inv * t * a + 3.0 * inv * t * t * b + t * t * t
}

fn island_spline(x: f32) -> f32 {
    // QML Easing.BezierSpline [0.77, 0, 0.175, 1, 1, 1].
    let mut lo = 0.0;
    let mut hi = 1.0;
    for _ in 0..18 {
        let t = (lo + hi) * 0.5;
        if bezier_axis(t, 0.77, 0.175) < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    bezier_axis((lo + hi) * 0.5, 0.0, 1.0)
}

impl Curve {
    fn map(self, t: f32) -> f32 {
        if t <= 0.0 { return 0.0; }
        if t >= 1.0 { return 1.0; }
        match self {
            Self::Island => island_spline(t),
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

    pub(super) fn update(&mut self, now: Instant, open: bool, reduced: bool, duration_ms: u64, curve: Curve) -> (f32, bool) {
        let target = if open { 1.0 } else { 0.0 };
        if reduced || duration_ms == 0 {
            self.value = target;
            self.target = target;
            self.travel = None;
            return (target, false);
        }
        if let Some(t) = self.travel {
            let linear = (now.saturating_duration_since(t.since).as_secs_f32() / t.duration.as_secs_f32()).clamp(0.0, 1.0);
            self.value = t.from + (self.target - t.from) * curve.map(linear);
            if linear >= 1.0 {
                self.value = self.target;
                self.travel = None;
            }
        }
        if target != self.target {
            self.target = target;
            // A full travel preserves the original QML duration. A reversal starts at
            // the current position; its duration is shortened to the remaining distance.
            let distance = (target - self.value).abs();
            self.travel = if distance > 0.0001 {
                Some(Travel {
                    from: self.value,
                    since: now,
                    duration: Duration::from_millis((duration_ms as f32 * distance).round().max(35.0) as u64),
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
    fn capsule_220_ms_has_expected_settle() {
        let now=Instant::now();
        let mut motion=MotionValue::new(false);
        motion.update(now,true,false,220,Curve::CubicOut);
        let (p,active)=motion.update(now+Duration::from_millis(110),true,false,220,Curve::CubicOut);
        assert!(active && (p-0.875).abs()<1e-6);
        assert_eq!(motion.update(now+Duration::from_millis(220),true,false,220,Curve::CubicOut),(1.0,false));
    }
}
