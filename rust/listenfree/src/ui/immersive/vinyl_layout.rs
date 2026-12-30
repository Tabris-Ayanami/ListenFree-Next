//! Pure geometry and circular progress-ring hit-testing for the QQ-Music-inspired
//! Vinyl (`唱片`) Now Playing stage:
//! - Left-biased lyrics / comments panel
//! - Top-right rotating black vinyl disc wrapping the circular album cover
//! - Circular theme-colored progress ring hugging the outer vinyl rim
//! - 5 transport buttons arranged in an arc curving around the lower-left of the disc
//! - Bottom-right track info, time, actions and volume bar

use std::f32::consts::{FRAC_PI_2, TAU};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct VinylRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct VinylArcButton {
    /// Center X in viewport logical px.
    pub cx: f32,
    /// Center Y in viewport logical px.
    pub cy: f32,
    /// Outer button diameter in logical px.
    pub size: f32,
}

impl VinylArcButton {
    pub fn left(self) -> f32 {
        self.cx - self.size * 0.5
    }
    pub fn top(self) -> f32 {
        self.cy - self.size * 0.5
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct VinylLayout {
    pub control_scale: f32,
    pub lyrics: VinylRect,
    pub disc_cx: f32,
    pub disc_cy: f32,
    pub disc_radius: f32,
    pub cover_radius: f32,
    pub ring_radius: f32,
    pub arc_radius: f32,
    /// `[Mode, Prev, PlayPause, Next, Eq]` along the lower-left perimeter arc.
    pub arc_buttons: [VinylArcButton; 5],
    pub info: VinylRect,
    pub title_font_size: f32,
    pub subtitle_font_size: f32,
    pub action_button_size: f32,
}

impl VinylLayout {
    /// Bounding box for the live elapsed / remaining time row inside the bottom-right info block.
    pub fn info_time_rect(self) -> VinylRect {
        VinylRect {
            x: self.info.x,
            y: self.info.y + (58.0 * self.control_scale).round(),
            w: self.info.w,
            h: (18.0 * self.control_scale).max(15.0),
        }
    }

    /// Top offset (relative to `self.info.y`) for the bottom-right volume row.
    pub fn info_volume_top(self) -> f32 {
        (84.0 * self.control_scale).round()
    }
}

pub(super) fn layout(vw: f32, vh: f32, control_scale: f32) -> VinylLayout {
    let w = if vw.is_finite() { vw.max(640.0) } else { 1040.0 };
    let h = if vh.is_finite() { vh.max(480.0) } else { 709.0 };
    let scale = if control_scale.is_finite() {
        control_scale.clamp(0.75, 1.25)
    } else {
        1.0
    };

    // Left-biased lyrics / comments column.
    let left_margin = (w * 0.048).clamp(32.0, 76.0);
    let lyrics_top = 60.0;
    let lyrics_bottom = 58.0;
    let lyrics_w = (w * 0.455).clamp(310.0, 760.0);
    let lyrics_h = (h - lyrics_top - lyrics_bottom).max(200.0);
    let lyrics = VinylRect {
        x: left_margin,
        y: lyrics_top,
        w: lyrics_w,
        h: lyrics_h,
    };

    // Right stage region starts after lyrics + generous breathing corridor.
    let right_start = lyrics.x + lyrics.w + (w * 0.032).clamp(24.0, 56.0);
    let right_margin = (w * 0.042).clamp(28.0, 68.0);
    let right_w = (w - right_start - right_margin).max(240.0);

    // Reserve clean bottom-right card height for track info + time + volume bar.
    let info_h = (132.0 * scale).clamp(112.0, 160.0);
    let info_bottom_pad = (h * 0.075).clamp(44.0, 76.0);
    let info_y = (h - info_bottom_pad - info_h).max(h * 0.64);
    let info_w = right_w.clamp(240.0, 460.0);
    let info_x = (w - right_margin - info_w).max(right_start);
    let info = VinylRect {
        x: info_x,
        y: info_y,
        w: info_w,
        h: info_h,
    };

    // Top-right vinyl disc sized to fit comfortably above the info card with room
    // for the hugging circular progress ring and the lower-left arc of transport buttons.
    let top_clear = 68.0;
    let ring_gap = (12.0 * scale).clamp(9.0, 15.0);
    let arc_gap = (34.0 * scale).clamp(26.0, 44.0);
    let max_btn = (52.0 * scale).clamp(42.0, 60.0);
    let avail_h_for_disc = (info.y - top_clear - 20.0).max(180.0);
    let max_r_by_h = ((avail_h_for_disc - ring_gap - arc_gap - max_btn * 0.5) * 0.52).max(74.0);
    let max_r_by_w = ((right_w - ring_gap - arc_gap - max_btn * 0.5) * 0.56).max(74.0);
    let disc_radius = (w * 0.132)
        .min(h * 0.215)
        .min(max_r_by_h)
        .min(max_r_by_w)
        .clamp(82.0, 192.0);
    let cover_radius = (disc_radius * 0.635).round();
    let ring_radius = disc_radius + ring_gap;
    let arc_radius = ring_radius + arc_gap;

    // Anchor disc in the upper-right so the lower-left transport arc stays inside
    // the right stage corridor and never collides with the lyrics panel or right edge.
    let min_cx = right_start + arc_radius + max_btn * 0.5;
    let max_cx = w - right_margin - ring_radius - 6.0;
    let disc_cx = if min_cx <= max_cx {
        (right_start + right_w * 0.57).clamp(min_cx, max_cx)
    } else {
        (min_cx + max_cx) * 0.5
    };
    let min_cy = top_clear + ring_radius + 6.0;
    let max_cy = info.y - arc_radius - max_btn * 0.5 - 12.0;
    let disc_cy = if min_cy <= max_cy {
        (top_clear + avail_h_for_disc * 0.44).clamp(min_cy, max_cy)
    } else {
        min_cy.max((min_cy + max_cy) * 0.5)
    };

    // 5 transport buttons arrayed smoothly around the lower-left arc of the vinyl.
    // Angles in screen coordinates (+x right, +y down; 90° = bottom, 180° = left).
    let mode_d = (36.0 * scale).clamp(30.0, 42.0);
    let skip_d = (42.0 * scale).clamp(36.0, 48.0);
    let play_d = max_btn;
    let specs: [(f32, f32); 5] = [
        (188.0, mode_d), // Mode
        (158.0, skip_d), // Prev
        (128.0, play_d), // Play/Pause (hero)
        (98.0, skip_d),  // Next
        (68.0, mode_d),  // EQ
    ];
    let arc_buttons = specs.map(|(deg, size)| {
        let rad = deg.to_radians();
        VinylArcButton {
            cx: disc_cx + arc_radius * rad.cos(),
            cy: disc_cy + arc_radius * rad.sin(),
            size,
        }
    });

    VinylLayout {
        control_scale: scale,
        lyrics,
        disc_cx,
        disc_cy,
        disc_radius,
        cover_radius,
        ring_radius,
        arc_radius,
        arc_buttons,
        info,
        title_font_size: (21.0 * scale).clamp(17.0, 26.0),
        subtitle_font_size: (13.5 * scale).clamp(11.5, 16.0),
        action_button_size: (32.0 * scale).clamp(28.0, 36.0),
    }
}

/// Converts a pointer position around `(cx, cy)` to clockwise progress fraction `[0.0, 1.0]`
/// starting at 12 o'clock (`-π/2`). Returns `None` if outside the interactive radial band
/// `[ring_r - band, ring_r + band]` (set `band = f32::INFINITY` while actively dragging).
pub(super) fn ring_fraction_from_point(
    cx: f32,
    cy: f32,
    ring_r: f32,
    x: f32,
    y: f32,
    band: f32,
) -> Option<f32> {
    let dx = x - cx;
    let dy = y - cy;
    let dist = dx.hypot(dy);
    if !dist.is_finite() || dist < 1.0 {
        return None;
    }
    if (dist - ring_r).abs() > band {
        return None;
    }
    let angle = (dy.atan2(dx) + FRAC_PI_2).rem_euclid(TAU);
    Some((angle / TAU).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vinyl_layout_stays_non_overlapping_across_viewports() {
        for (w, h, scale) in [
            (800.0, 600.0, 0.85),
            (1040.0, 709.0, 1.0),
            (1280.0, 800.0, 1.0),
            (1920.0, 1080.0, 1.15),
            (2560.0, 1440.0, 1.25),
        ] {
            let l = layout(w, h, scale);
            assert!(l.disc_radius > l.cover_radius);
            assert!(l.ring_radius > l.disc_radius);
            assert!(l.arc_radius > l.ring_radius);
            // Disc + ring stays inside viewport right & top edges.
            assert!(l.disc_cx + l.ring_radius <= w, "{w}x{h}");
            assert!(l.disc_cy - l.ring_radius >= 58.0, "{w}x{h}");
            // Lyrics stay on the left, separated from the right info card.
            assert!(l.lyrics.x + l.lyrics.w < l.info.x, "{w}x{h}");
            // Adjacent arc buttons do not overlap each other.
            for pair in l.arc_buttons.windows(2) {
                let d = (pair[0].cx - pair[1].cx).hypot(pair[0].cy - pair[1].cy);
                assert!(d > (pair[0].size + pair[1].size) * 0.5, "{w}x{h} d={d}");
            }
            // Info card stays inside bottom-right bounds.
            assert!(l.info.y + l.info.h <= h, "{w}x{h}");
        }
    }

    #[test]
    fn ring_fraction_maps_clockwise_from_twelve_oclock() {
        let (cx, cy, r) = (500.0, 300.0, 150.0);
        // 12 o'clock -> ~0.0
        let top = ring_fraction_from_point(cx, cy, r, cx, cy - r, 24.0).unwrap();
        assert!(top < 0.001 || top > 0.999);
        // 3 o'clock -> 0.25
        let right = ring_fraction_from_point(cx, cy, r, cx + r, cy, 24.0).unwrap();
        assert!((right - 0.25).abs() < 0.001);
        // 6 o'clock -> 0.50
        let bottom = ring_fraction_from_point(cx, cy, r, cx, cy + r, 24.0).unwrap();
        assert!((bottom - 0.50).abs() < 0.001);
        // 9 o'clock -> 0.75
        let left = ring_fraction_from_point(cx, cy, r, cx - r, cy, 24.0).unwrap();
        assert!((left - 0.75).abs() < 0.001);
        // Center outside hit band -> None
        assert!(ring_fraction_from_point(cx, cy, r, cx + 10.0, cy, 24.0).is_none());
    }
}
