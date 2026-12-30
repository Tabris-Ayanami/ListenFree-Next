//! Geometry and reveal state of the original frameless QML Now Playing
//! Overflow style: full-height feathered artwork on the left, lyrics on the
//! right, clean centered top heading, and borderless hover-revealed controls
//! along the bottom edge (with zero idle polling).
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Rect {
    fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            x,
            y,
            w: w.max(0.),
            h: h.max(0.),
        }
    }
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x <= self.x + self.w && y <= self.y + self.h
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct OverflowLayout {
    pub artwork: Rect,
    pub lyrics: Rect,
    pub heading: Rect,
    pub transport: Rect,
    pub volume: Rect,
    pub volume_slider: Rect,
    pub progress: Rect,
    pub times: Rect,
    pub favorite: Rect,
    pub media: Rect,
    pub utilities: Rect,
    pub hotzone: Rect,
}

pub(super) fn layout(w: f32, h: f32, scale: f32) -> OverflowLayout {
    let (w, h) = (w.max(0.), h.max(0.));
    let scale = scale.clamp(0.75, 1.25);
    let transport_width = 280. * scale;
    let transport_height = 64. * scale;
    let volume_width = (w * 0.2).min(200.);
    let volume = Rect::new(32., h - 76., volume_width, 30. * scale);
    let volume_slider = Rect::new(
        volume.x + (20. + 14.) * scale,
        volume.y,
        volume.w - (20. + 22. + 28.) * scale,
        volume.h,
    );
    let utilities = Rect::new(w - 24. - 118., h - 77., 118., 30.);
    let media = Rect::new(w - 32. - 118. - 48., h - 78., 32., 32.);
    OverflowLayout {
        artwork: Rect::new(0., 0., w * 0.68, h),
        lyrics: Rect::new(w * 0.64, 50., w - w * 0.64 - 62., h - 105.),
        heading: Rect::new((w - (w - 400.).max(0.)) / 2., 8., w - 400., 22.),
        transport: Rect::new(
            (w - transport_width) / 2.,
            h - transport_height - 38.,
            transport_width,
            transport_height,
        ),
        volume,
        volume_slider,
        progress: Rect::new(0., h - 24., w, 24.),
        times: Rect::new(32., h - 34., w - 64., 16. * scale),
        favorite: Rect::new(media.x - 42., media.y, 32., 32.),
        media,
        utilities,
        hotzone: Rect::new(0., (h - 130.).max(0.), w, h.min(130.)),
    }
}

pub(super) const HIDE_DELAY: Duration = Duration::from_millis(650);
const CLOSED_REVEAL_STRIP_PX: f32 = 34.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Change {
    pub repaint: bool,
    pub hide_token: Option<u64>,
}
#[derive(Debug, Clone, Copy)]
struct Fade {
    from: f32,
    to: f32,
    started: Instant,
    duration: Duration,
}
impl Fade {
    fn value(self, now: Instant) -> (f32, bool) {
        let t = (now.saturating_duration_since(self.started).as_secs_f32()
            / self.duration.as_secs_f32())
        .clamp(0., 1.);
        let eased = 1.0 - (1.0 - t).powi(3);
        (self.from + (self.to - self.from) * eased, t < 1.)
    }
}
#[derive(Default)]
pub(super) struct OverflowControls {
    open: bool,
    in_controls: bool,
    held: bool,
    sequence: u64,
    pending_hide: Option<u64>,
    fade: Option<Fade>,
}
impl OverflowControls {
    pub fn open(&self) -> bool {
        self.open
    }
    pub fn has_pending_hide(&self) -> bool {
        self.pending_hide.is_some()
    }
    pub fn alpha(&self, now: Instant, reduced: bool) -> (f32, bool) {
        if reduced {
            return (if self.open { 1. } else { 0. }, false);
        }
        self.fade
            .map_or((if self.open { 1. } else { 0. }, false), |fade| {
                fade.value(now)
            })
    }
    fn set_open(&mut self, open: bool, now: Instant, duration_ms: u64) -> bool {
        if self.open == open {
            return false;
        }
        let from = self.alpha(now, duration_ms == 0).0;
        self.open = open;
        self.fade = if duration_ms == 0 {
            None
        } else {
            Some(Fade {
                from,
                to: if open { 1. } else { 0. },
                started: now,
                duration: Duration::from_millis(duration_ms),
            })
        };
        true
    }
    fn schedule(&mut self) -> Option<u64> {
        if !self.open || self.pending_hide.is_some() {
            return None;
        }
        self.sequence = self.sequence.wrapping_add(1);
        self.pending_hide = Some(self.sequence);
        self.pending_hide
    }
    /// When opened, the entire 130px bottom zone retains the frameless controls.
    /// When closed, moving near the bottom strip reveals them smoothly.
    pub fn pointer(
        &mut self,
        layout: OverflowLayout,
        pos: Option<(f32, f32)>,
        now: Instant,
        duration_ms: u64,
    ) -> Change {
        if self.held {
            return Change::default();
        }
        self.in_controls = pos.is_some_and(|(x, y)| {
            layout.hotzone.contains(x, y)
                && (self.open || y >= layout.hotzone.y + layout.hotzone.h - CLOSED_REVEAL_STRIP_PX)
        });
        if self.in_controls {
            self.pending_hide = None;
            Change {
                repaint: self.set_open(true, now, duration_ms),
                hide_token: None,
            }
        } else {
            Change {
                repaint: false,
                hide_token: self.schedule(),
            }
        }
    }
    pub fn grab(&mut self, layout: OverflowLayout, x: f32, y: f32) {
        if self.open && (layout.progress.contains(x, y) || layout.volume_slider.contains(x, y)) {
            self.held = true;
            self.pending_hide = None;
        }
    }
    pub fn release(
        &mut self,
        layout: OverflowLayout,
        pos: Option<(f32, f32)>,
        now: Instant,
        duration_ms: u64,
    ) -> Change {
        self.held = false;
        self.pointer(layout, pos, now, duration_ms)
    }
    pub fn hide(&mut self, token: u64, now: Instant, duration_ms: u64) -> bool {
        if self.pending_hide != Some(token) || self.in_controls || self.held {
            return false;
        }
        self.pending_hide = None;
        self.set_open(false, now, duration_ms)
    }
    pub fn reset(&mut self) {
        self.pending_hide = None;
        self.open = false;
        self.in_controls = false;
        self.held = false;
        self.fade = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frameless_overflow_geometry_matches_qml_contract() {
        for (w, h) in [(800., 600.), (1066., 709.), (1440., 900.), (2560., 1600.)] {
            let s = (w / 1066.0_f32).min(h / 709.).clamp(0.75, 1.25);
            let g = layout(w, h, s);
            assert_eq!(g.artwork, Rect::new(0., 0., w * 0.68, h));
            assert_eq!(g.progress, Rect::new(0., h - 24., w, 24.));
            assert!(g.hotzone.h <= 130.0);
            assert!(g.favorite.x + g.favorite.w < g.media.x);
            assert!(g.media.x + g.media.w < g.utilities.x);
        }
    }
    #[test]
    fn pointer_grab_release_and_reset_work() {
        let g = layout(1066., 709., 1.0);
        let t0 = Instant::now();
        let mut c = OverflowControls::default();
        assert!(!c.open());
        let ch = c.pointer(g, Some((500., 700.)), t0, 180);
        assert!(ch.repaint && c.open());
        c.grab(g, 500., 700.);
        assert_eq!(c.pointer(g, Some((500., 100.)), t0, 180), Change::default());
        let ch = c.release(g, Some((500., 100.)), t0, 180);
        let token = ch.hide_token.expect("hide token");
        assert!(c.hide(token, t0 + HIDE_DELAY, 180));
        assert!(!c.open());
    }
}
