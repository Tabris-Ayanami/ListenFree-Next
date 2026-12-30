//! Shared live internet radio detection and smooth animated wave progress bar
//! (matching ListenFree's live-radio presentation: no time numerals, continuous
//! flowing sine waveform instead of a seekable linear slider).
use std::{
    f32::consts::TAU,
    sync::{LazyLock, Mutex},
    time::Instant,
};

use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, PathBuilder, Rgba,
    Styled, Window, canvas, div, point, px,
};
use meliora_playback::thread::PlaybackState;

use crate::ui::models::{Models, PlaybackInfo};

struct WaveClock {
    phase: f32,
    last_tick: Option<Instant>,
}

static WAVE_CLOCK: LazyLock<Mutex<WaveClock>> = LazyLock::new(|| {
    Mutex::new(WaveClock {
        phase: 0.0,
        last_tick: None,
    })
});

/// Returns `true` when the currently active queue item is a live internet radio
/// station (`AuthorizedRadio` with `is_live() == true`) and playback is not stopped.
/// Finite NetEase podcast episodes return `false` so they retain normal seeking & time.
pub(crate) fn current_track_is_live_radio(cx: &App) -> bool {
    #[cfg(feature = "online_sources")]
    {
        use meliora_core::{online_sources::OnlineIdentity, sync::RecoveredRwLock};
        if !cx.has_global::<PlaybackInfo>() || !cx.has_global::<Models>() {
            return false;
        }
        let info = cx.global::<PlaybackInfo>();
        if *info.playback_state.read(cx) == PlaybackState::Stopped {
            return false;
        }
        let current = info.current_track.read(cx);
        let Some(current) = current.as_ref() else {
            return false;
        };
        let queue = cx.global::<Models>().queue.read(cx);
        let data = queue.data.read_recovered();
        let Some(item) = data
            .get(queue.position)
            .filter(|i| i.get_path() == current.get_path())
        else {
            return false;
        };
        matches!(
            item.online_identity(),
            Some(OnlineIdentity::AuthorizedRadio(track)) if track.is_live()
        )
    }
    #[cfg(not(feature = "online_sources"))]
    {
        let _ = cx;
        false
    }
}

/// Samples the continuous radio wave phase (radians) and amplitude envelope
/// (`1.0` while playing, gentle `0.26` rest wave while paused/reduced-motion).
/// Requests the next animation frame only while actively playing & unreduced.
pub(crate) fn sample_wave_phase(
    window: &mut Window,
    playing: bool,
    reduced_motion: bool,
) -> (f32, f32) {
    let now = Instant::now();
    let mut clock = WAVE_CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    if playing && !reduced_motion {
        if let Some(last) = clock.last_tick {
            let dt = now.saturating_duration_since(last).as_secs_f32().min(0.1);
            // Smooth ~0.95 wave cycles/sec horizontal flow
            clock.phase = (clock.phase + dt * TAU * 0.95) % TAU;
        }
        clock.last_tick = Some(now);
        window.request_animation_frame();
        (clock.phase, 1.0)
    } else {
        clock.last_tick = None;
        (clock.phase, 0.26)
    }
}

/// Renders a horizontal live-radio sine wave bar filling its parent container.
/// Uses a single GPU stroked path with cosine-tapered ends and an optional soft glow.
pub(crate) fn live_wave_bar(
    id: impl Into<ElementId>,
    stroke_width: f32,
    max_amplitude: f32,
    color: Rgba,
    glow: Option<Rgba>,
    playing: bool,
    reduced_motion: bool,
    window: &mut Window,
) -> AnyElement {
    let (phase, amp_scale) = sample_wave_phase(window, playing, reduced_motion);
    let wave_canvas = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let w = bounds.size.width.as_f32();
            let h = bounds.size.height.as_f32();
            if !w.is_finite() || !h.is_finite() || w < 8.0 || h < 2.0 {
                return;
            }
            let x0 = bounds.origin.x.as_f32();
            let mid_y = bounds.origin.y.as_f32() + h * 0.5;
            let amp = max_amplitude
                .min((h - stroke_width - 1.5).max(0.5) * 0.48)
                * amp_scale;
            // Wavelength ~20px for crisp radio waveform cadence
            let wavelength = 20.0f32;
            let taper = 14.0f32.min(w * 0.16);
            let samples = ((w / 3.0).ceil() as usize).clamp(32, 160);

            let build_wave = |width: f32| {
                let mut builder = PathBuilder::stroke(px(width));
                for i in 0..=samples {
                    let frac = i as f32 / samples as f32;
                    let lx = frac * w;
                    let edge_l = if taper > 0.5 {
                        (lx / taper).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    let edge_r = if taper > 0.5 {
                        ((w - lx) / taper).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    let edge = edge_l.min(edge_r);
                    let env = edge * edge * (3.0 - 2.0 * edge);
                    let theta = (lx / wavelength) * TAU - phase;
                    // Primary carrier + subtle second harmonic for organic radio warmth
                    let y = mid_y + (theta.sin() * 0.88 + (theta * 0.5 + 0.7).sin() * 0.12) * amp * env;
                    let pt = point(px(x0 + lx), px(y));
                    if i == 0 {
                        builder.move_to(pt);
                    } else {
                        builder.line_to(pt);
                    }
                }
                builder.build().ok()
            };

            if let Some(glow_color) = glow
                && let Some(path) = build_wave(stroke_width * 2.4)
            {
                window.paint_path(path, glow_color);
            }
            if let Some(path) = build_wave(stroke_width) {
                window.paint_path(path, color);
            }
        },
    )
    .size_full();

    div()
        .id(id)
        .w_full()
        .h_full()
        .child(wave_canvas)
        .into_any_element()
}

/// Paints a closed circular undulating radio wave around `(cx, cy)` for Vinyl live radio mode.
pub(crate) fn paint_live_wave_ring(
    window: &mut Window,
    cx: f32,
    cy: f32,
    ring_r: f32,
    phase: f32,
    amp: f32,
    stroke_width: f32,
    color: Rgba,
    glow_color: Rgba,
) {
    if !ring_r.is_finite() || ring_r <= 4.0 {
        return;
    }
    let segments = 128usize;
    let lobes = 16.0f32;
    let build = |w: f32| {
        let mut builder = PathBuilder::stroke(px(w));
        for i in 0..=segments {
            let theta = (i as f32 / segments as f32) * TAU;
            let r = ring_r + (theta * lobes - phase).sin() * amp;
            let pt = point(px(cx + r * theta.cos()), px(cy + r * theta.sin()));
            if i == 0 {
                builder.move_to(pt);
            } else {
                builder.line_to(pt);
            }
        }
        builder.build().ok()
    };
    if let Some(path) = build(stroke_width * 2.4) {
        window.paint_path(path, glow_color);
    }
    if let Some(path) = build(stroke_width) {
        window.paint_path(path, color);
    }
}
