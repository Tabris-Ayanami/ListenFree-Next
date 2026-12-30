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
    /// Bounding box for the live elapsed / remaining time or mixing indicator row inside the bottom-right info block.
    pub fn info_time_rect(self) -> VinylRect {
        VinylRect {
            x: self.info.x,
            y: self.info.y + (46.0 * self.control_scale).round(),
            w: self.info.w,
            h: (16.0 * self.control_scale).max(14.0),
        }
    }

    /// Top offset (relative to `self.info.y`) for the bottom-right volume row.
    /// Tightened now that time progress is engraved directly onto the vinyl dead-wax.
    pub fn info_volume_top(self) -> f32 {
        (56.0 * self.control_scale).round()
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

    // Lyrics column shifted slightly right to give generous room for the
    // bottom-left 3-button vertical utility rail (immersive / comments / queue).
    let left_margin = (w * 0.088).clamp(76.0, 148.0);
    let lyrics_top = 56.0;
    let lyrics_bottom = 44.0;
    let lyrics_w = (w * 0.42).clamp(290.0, 660.0);
    let lyrics_h = (h - lyrics_top - lyrics_bottom).max(200.0);
    let lyrics = VinylRect {
        x: left_margin,
        y: lyrics_top,
        w: lyrics_w,
        h: lyrics_h,
    };

    // Narrower track info & volume card tucked cleanly into the bottom-right corner.
    let right_margin = (w * 0.034).clamp(24.0, 52.0);
    let info_h = (90.0 * scale).clamp(80.0, 112.0);
    let info_bottom_pad = (h * 0.048).clamp(26.0, 48.0);
    let info_y = (h - info_bottom_pad - info_h).max(h * 0.68);
    let info_w = (w * 0.245).clamp(216.0, 312.0);
    let info_x = (w - right_margin - info_w).max(lyrics.x + lyrics.w + 24.0);
    let info = VinylRect {
        x: info_x,
        y: info_y,
        w: info_w,
        h: info_h,
    };

    // Dramatic wide-groove black vinyl record shifted up-right so ~35-40% of its
    // outer black rim bleeds smoothly off the top and right edges of the window,
    // while the circular album cover and seam progress ring remain 100% visible.
    let mode_d = (34.0 * scale).clamp(28.0, 40.0);
    let skip_d = (40.0 * scale).clamp(34.0, 46.0);
    let play_d = (48.0 * scale).clamp(40.0, 56.0);
    let arc_gap = (28.0 * scale).clamp(22.0, 36.0);

    let cx_ratio = 0.59f32;
    let cy_ratio = 0.65f32;
    let max_r_horiz = ((w - (lyrics.x + lyrics.w + 18.0) - arc_gap - play_d * 0.5)
        / (cx_ratio + 0.985))
        .max(120.0);
    let max_r_vert =
        ((info.y - 16.0 - arc_gap - play_d * 0.5) / (cy_ratio + 1.0)).max(120.0);
    let disc_radius = (w * 0.245)
        .min(h * 0.39)
        .min(max_r_horiz)
        .min(max_r_vert)
        .clamp(135.0, 320.0);
    // Wide black vinyl band (49% of radius), framing the circular cover dramatically.
    let cover_radius = (disc_radius * 0.51).round();
    // Circular progress ring nestled right at the junction between cover & black vinyl.
    let ring_radius = cover_radius + 3.5;
    let arc_radius = disc_radius + arc_gap;

    let disc_cx = w - cx_ratio * disc_radius;
    let disc_cy = cy_ratio * disc_radius;

    // 5 transport buttons arranged cleanly along the visible lower-left outer arc
    // of the black vinyl record (angles in screen coords: 90° = bottom, 180° = left).
    let specs: [(f32, f32); 5] = [
        (168.0, mode_d), // Mode
        (149.0, skip_d), // Prev
        (130.0, play_d), // Play/Pause (hero)
        (111.0, skip_d), // Next
        (92.0, mode_d),  // EQ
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
        title_font_size: (19.0 * scale).clamp(16.0, 24.0),
        subtitle_font_size: (12.5 * scale).clamp(11.0, 15.0),
        action_button_size: (28.0 * scale).clamp(24.0, 34.0),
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
            assert!(l.disc_radius > l.cover_radius * 1.8, "{w}x{h} wide vinyl band");
            // Progress ring sits right at the cover/vinyl junction.
            assert!(l.ring_radius > l.cover_radius && l.ring_radius < l.disc_radius, "{w}x{h}");
            assert!(l.arc_radius > l.disc_radius, "{w}x{h}");
            // Black vinyl partially bleeds off the top & right edges, while the
            // circular cover and seam progress ring remain completely visible.
            assert!(l.disc_cx + l.disc_radius > w, "{w}x{h} vinyl right bleed");
            assert!(l.disc_cy - l.disc_radius < 0.0, "{w}x{h} vinyl top bleed");
            assert!(l.disc_cx + l.ring_radius <= w, "{w}x{h} ring visible right");
            assert!(l.disc_cy - l.ring_radius >= 0.0, "{w}x{h} ring visible top");
            // Lyrics stay clear of the bottom-left 3-button rail and right info card.
            assert!(l.lyrics.x >= 72.0, "{w}x{h}");
            assert!(l.lyrics.x + l.lyrics.w < l.info.x, "{w}x{h}");
            // Arc buttons stay inside the viewport, clear of lyrics, info card, and each other.
            for btn in l.arc_buttons {
                assert!(btn.left() > l.lyrics.x + l.lyrics.w, "{w}x{h} arc clear of lyrics");
                assert!(btn.top() + btn.size < l.info.y, "{w}x{h} arc clear of info");
            }
            for pair in l.arc_buttons.windows(2) {
                let d = (pair[0].cx - pair[1].cx).hypot(pair[0].cy - pair[1].cy);
                assert!(d > (pair[0].size + pair[1].size) * 0.5, "{w}x{h} d={d}");
            }
            // Narrow bottom-right info card stays strictly inside viewport bounds.
            assert!(l.info.w <= 315.0, "{w}x{h} narrow info");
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
