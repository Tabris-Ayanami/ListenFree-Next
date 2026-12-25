//! Independent Now Playing GPU optical colour field. The UI follows confirmed
//! audio positions, while a bounded monotonic estimate fills the gaps between
//! those samples. It never changes the playback clock or lyric timestamps.
//! No timer, extra texture or extra render pass. GPUI still invalidates
//! ancestors; the stationary lyric and progress child subtrees are cached.
use std::time::{Duration, Instant};

use gpui::{Context, InteractiveElement, IntoElement, ParentElement, Render, Rgba, Styled, Window, div};
use meliora_playback::thread::PlaybackState;
use meliora_settings::SettingsGlobal;

use crate::ui::{models::PlaybackInfo, scroll_follow::ease_out_cubic, util::reduced_motion_enabled};

use super::BACKDROP_FADE;

// The background audio position broadcaster uses a 250ms quiet cadence.
// Allow modest delivery jitter, but stop extrapolating on a stalled IPC/audio
// stream. The next real sample wakes an exhausted field, not a timer.
const MAX_PREDICTION: Duration = Duration::from_millis(350);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Surface {
    pub palettes: [Option<[Rgba; 3]>; 2],
    pub active_slot: usize,
    pub fade_started: Option<Instant>,
}

struct VisualClock {
    position_ms: u64,
    received: Instant,
    playing: bool,
}

impl VisualClock {
    fn new(position_ms: u64, playing: bool, now: Instant) -> Self {
        Self { position_ms, received: now, playing }
    }

    fn sample(&self, now: Instant) -> f64 {
        let elapsed = if self.playing {
            now.saturating_duration_since(self.received).min(MAX_PREDICTION)
        } else {
            Duration::ZERO
        };
        self.position_ms as f64 + elapsed.as_secs_f64() * 1_000.0
    }

    fn advancing(&self, now: Instant) -> bool {
        self.playing && now.saturating_duration_since(self.received) < MAX_PREDICTION
    }

    /// Return whether a new sample needs to wake the view. If it is already
    /// asking for animation frames, just replace the anchor; don't notify twice.
    fn reanchor(&mut self, position_ms: u64, playing: bool, now: Instant) -> bool {
        let was_advancing = self.advancing(now);
        if position_ms == self.position_ms && playing == self.playing {
            return false;
        }
        let state_changed = self.playing != playing;
        *self = Self::new(position_ms, playing, now);
        state_changed || !was_advancing || !playing
    }

    fn phase(&self, now: Instant, reduced: bool) -> f32 {
        if reduced { 0.0 } else { (self.sample(now) * 0.000085).rem_euclid(std::f64::consts::TAU) as f32 }
    }
}

pub(super) struct AmbientField {
    pub surface: Option<Surface>,
    clock: VisualClock,
    reduced: bool,
}

impl AmbientField {
    pub fn new(info: &PlaybackInfo, cx: &mut Context<Self>) -> Self {
        let pos = *info.position.read(cx);
        let playing = *info.playback_state.read(cx) == PlaybackState::Playing;
        let settings = cx.global::<SettingsGlobal>().model.clone();
        cx.observe(&info.position, |this, position, cx| {
            if this.surface.is_some() {
                let playing = this.clock.playing;
                let wake = this.clock.reanchor(*position.read(cx), playing, Instant::now());
                if wake && !this.reduced { cx.notify(); }
            }
        }).detach();
        let position = info.position.clone();
        cx.observe(&info.playback_state, move |this, state, cx| {
            if this.surface.is_some() {
                let wake = this.clock.reanchor(
                    *position.read(cx),
                    *state.read(cx) == PlaybackState::Playing,
                    Instant::now(),
                );
                if wake && !this.reduced { cx.notify(); }
            }
        }).detach();
        cx.observe(&settings, |this, _, cx| {
            let reduced = reduced_motion_enabled(cx);
            if this.reduced != reduced {
                this.reduced = reduced;
                if this.surface.is_some() { cx.notify(); }
            }
        }).detach();
        Self {
            surface: None,
            clock: VisualClock::new(pos, playing, Instant::now()),
            reduced: reduced_motion_enabled(cx),
        }
    }

    pub fn sync_surface(&mut self, surface: Option<Surface>, position_ms: u64, playing: bool, cx: &mut Context<Self>) {
        if self.surface == surface { return; }
        if self.surface.is_none() && surface.is_some() {
            self.clock = VisualClock::new(position_ms, playing, Instant::now());
        }
        self.surface = surface;
        cx.notify();
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        if self.surface.take().is_some() { cx.notify(); }
    }
}

fn layer(index: usize, palette: Option<[Rgba; 3]>, phase: f32, opacity: f32) -> impl IntoElement {
    let [base, a, b] = palette.unwrap_or([gpui::rgb(0x151820), gpui::rgb(0x2b3647), gpui::rgb(0x34303d)]);
    div().id(("ambient-layer", index as u64)).absolute().inset_0().opacity(opacity)
        .bg(gpui::ambient_flow(phase, base, a, b))
}

impl Render for AmbientField {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::AmbientField);
        let mut field = div().absolute().inset_0().overflow_hidden();
        if let Some(surface) = self.surface {
            let now = Instant::now();
            let phase = self.clock.phase(now, self.reduced);
            let progress = if self.reduced { 1.0 } else {
                surface.fade_started.map_or(1.0, |start| {
                    ease_out_cubic((now.saturating_duration_since(start).as_secs_f32() / BACKDROP_FADE.as_secs_f32()).min(1.0))
                })
            };
            if !self.reduced && (self.clock.advancing(now) || progress < 1.0) {
                // The GPUI animation-only 60/90/120 policy paces this entity;
                // static text, layout and song list remain independent.
                window.request_animation_frame();
            }
            if progress < 1.0 {
                let previous = 1 - surface.active_slot;
                // Current A should remain opaque under B's fade. Fading both
                // simultaneously creates an unintended dark dip at the middle.
                field = field.child(layer(previous, surface.palettes[previous], phase, 1.0));
            }
            field = field.child(layer(surface.active_slot, surface.palettes[surface.active_slot], phase, progress));
        }
        field
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interpolates_confirmed_positions_and_freezes_after_stall() {
        let t = Instant::now();
        let clock = VisualClock::new(1_000, true, t);
        assert_eq!(clock.sample(t + Duration::from_millis(17)), 1_017.0);
        assert!(clock.advancing(t + Duration::from_millis(250)));
        assert_eq!(clock.sample(t + Duration::from_secs(2)), 1_350.0);
        assert!(!clock.advancing(t + Duration::from_secs(2)));
    }
    #[test]
    fn real_position_wakes_after_stall_pause_seek_or_resume() {
        let t = Instant::now();
        let mut clock = VisualClock::new(500, true, t);
        assert!(!clock.reanchor(525, true, t + Duration::from_millis(25)));
        assert!(clock.reanchor(725, true, t + Duration::from_secs(1)));
        assert!(clock.reanchor(750, false, t + Duration::from_secs(1)));
        assert_eq!(clock.sample(t + Duration::from_secs(10)), 750.0);
        assert!(clock.reanchor(20_000, false, t + Duration::from_secs(2)));
        assert!(clock.reanchor(20_000, true, t + Duration::from_secs(2)));
        assert_eq!(clock.phase(t + Duration::from_secs(2), true), 0.0);
    }
}
