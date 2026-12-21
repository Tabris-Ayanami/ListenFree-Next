//! Isolated CPU reference oracle verifying ListenFree floating-island glass contracts
//! for Issue #8 (`dot/rust-gpui`).
//!
//! IMPORTANT:
//! - This is NOT a GPU/GPUI render screenshot and NOT a Windows runtime measurement.
//! - It uses zero external dependencies and synthetic geometry/color blocks only.
//! - Provenance (full MIT license texts preserved in `spikes/gpui-glass/README.md`):
//!   - Direct Rust ports from `cradiy/gpui-fusion` (`gpui_effects`, MIT):
//!     - `circular_rounded_rect_sdf` <- `glass_distance`
//!       (`d6c84124af8775db003b17c6393c3e38e1097ac5` / `343388927459765a6b91b33f4e01b792150aaf18`)
//!     - `superellipse_rounded_rect_sdf` <- `glass_superellipse_distance`
//!       (`343388927459765a6b91b33f4e01b792150aaf18`; portions copyright (c) 2024 Charles Yin,
//!       MIT `LICENSE-liquid-glass-studio`, plus `Copyright (c) 2026 cradiy`, MIT `LICENSE-MIT`)
//!   - Direct Rust port from this repository's frozen baseline:
//!     - `dark_text_background_limit` <- `src/ui/theme/glass_text.hpp`
//!   - Algorithm/data references only (not ported verbatim):
//!     - `plan_local_capture` references `dilation_px`/`padding` from `gpui-fusion` `d6c84124`
//!       (`paint_glass_shader` and `wgpu_renderer.rs`, Apache-2.0); half-res scissor uses a
//!       corrected independent endpoint mapping (`floor(start/2)`..`ceil(end/2)`).
//!     - `separable_half_res_blur` references bilinear-paired Gaussian taps from `backdrop_blur.wgsl`.
//!     - All other layout, synthetic backdrop, compositor, and test harness code is original.

#![forbid(unsafe_code)]
#![deny(warnings)]

use std::fmt;

// ---------------------------------------------------------------------------
// 1. Minimal math and geometry primitives
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    fn right(self) -> f32 {
        self.x + self.w
    }

    fn bottom(self) -> f32 {
        self.y + self.h
    }

    fn center(self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    fn contains_rect(self, inner: Rect) -> bool {
        inner.x >= self.x - 1e-3
            && inner.y >= self.y - 1e-3
            && inner.right() <= self.right() + 1e-3
            && inner.bottom() <= self.bottom() + 1e-3
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PixelRect {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

impl PixelRect {
    fn right(self) -> u32 {
        self.x + self.w
    }

    fn bottom(self) -> u32 {
        self.y + self.h
    }
}

// ---------------------------------------------------------------------------
// 2. ListenFree floating-island layout contract (`docs/product.md`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ControlGroup {
    LeftMeta,
    CenterTransport,
    RightActions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IslandControl {
    Cover,
    TrackMeta,
    Previous,
    PlayPause,
    Next,
    Favorite,
    PlayMode,
    Queue,
    Volume,
    Collapse,
}

const EXPECTED_CONTROL_ORDER: [(ControlGroup, IslandControl); 10] = [
    (ControlGroup::LeftMeta, IslandControl::Cover),
    (ControlGroup::LeftMeta, IslandControl::TrackMeta),
    (ControlGroup::CenterTransport, IslandControl::Previous),
    (ControlGroup::CenterTransport, IslandControl::PlayPause),
    (ControlGroup::CenterTransport, IslandControl::Next),
    (ControlGroup::RightActions, IslandControl::Favorite),
    (ControlGroup::RightActions, IslandControl::PlayMode),
    (ControlGroup::RightActions, IslandControl::Queue),
    (ControlGroup::RightActions, IslandControl::Volume),
    (ControlGroup::RightActions, IslandControl::Collapse),
];

#[derive(Clone, Copy, Debug)]
struct PlacedControl {
    group: ControlGroup,
    control: IslandControl,
    bounds: Rect,
}

#[derive(Clone, Debug)]
struct IslandLayout {
    viewport_w: f32,
    viewport_h: f32,
    scale: f32,
    island: Rect,
    progress_strip: Rect,
    elapsed_time: Rect,
    remaining_time: Rect,
    controls: [PlacedControl; 10],
}

impl IslandLayout {
    fn build(viewport_w: f32, viewport_h: f32, scale: f32) -> Self {
        let margin_x = (16.0 * scale).min(viewport_w * 0.04);
        let margin_bottom = 14.0 * scale;
        let island_h = 78.0 * scale;
        let island_w = (viewport_w - margin_x * 2.0).max(480.0 * scale).min(viewport_w);
        let island_x = (viewport_w - island_w) * 0.5;
        let island_y = viewport_h - margin_bottom - island_h;
        let island = Rect::new(island_x, island_y, island_w, island_h);

        let pad_x = 14.0 * scale;
        let inner_y = island_y + 18.0 * scale;
        let row_h = 48.0 * scale;

        // Top progress strip with elapsed and remaining time flanking it.
        let time_w = 40.0 * scale;
        let strip_y = island_y + 5.0 * scale;
        let elapsed_time = Rect::new(island_x + pad_x, strip_y, time_w, 12.0 * scale);
        let remaining_time = Rect::new(
            island.right() - pad_x - time_w,
            strip_y,
            time_w,
            12.0 * scale,
        );
        let progress_strip = Rect::new(
            elapsed_time.right() + 8.0 * scale,
            strip_y + 4.0 * scale,
            (remaining_time.x - 8.0 * scale) - (elapsed_time.right() + 8.0 * scale),
            4.0 * scale,
        );

        let gap = 6.0 * scale;
        let icon_btn = 32.0 * scale;
        let play_btn = 38.0 * scale;
        let cover_sz = 46.0 * scale;

        // Right cluster (anchored right, ordered left-to-right: Favorite, PlayMode, Queue, Volume, Collapse).
        let right_total = icon_btn * 5.0 + gap * 4.0;
        let right_start = island.right() - pad_x - right_total;
        let btn_y = inner_y + (row_h - icon_btn) * 0.5;

        // Center cluster (ordered left-to-right: Previous, PlayPause, Next).
        let center_total = icon_btn * 2.0 + play_btn + gap * 2.0;
        let min_center_x = island_x + pad_x + cover_sz + gap + 120.0 * scale;
        let max_center_x = right_start - 12.0 * scale - center_total;
        let center_start = ((island_x + (island_w - center_total) * 0.5).max(min_center_x))
            .min(max_center_x.max(min_center_x));

        // Left cluster (cover + title/artist·album), dynamically bounded before center controls.
        let cover_rect = Rect::new(island_x + pad_x, inner_y + (row_h - cover_sz) * 0.5, cover_sz, cover_sz);
        let meta_x = cover_rect.right() + 10.0 * scale;
        let meta_w = (center_start - 12.0 * scale - meta_x).max(40.0 * scale);
        let meta_rect = Rect::new(meta_x, inner_y + 4.0 * scale, meta_w, row_h - 8.0 * scale);

        let controls = [
            PlacedControl {
                group: ControlGroup::LeftMeta,
                control: IslandControl::Cover,
                bounds: cover_rect,
            },
            PlacedControl {
                group: ControlGroup::LeftMeta,
                control: IslandControl::TrackMeta,
                bounds: meta_rect,
            },
            PlacedControl {
                group: ControlGroup::CenterTransport,
                control: IslandControl::Previous,
                bounds: Rect::new(center_start, btn_y, icon_btn, icon_btn),
            },
            PlacedControl {
                group: ControlGroup::CenterTransport,
                control: IslandControl::PlayPause,
                bounds: Rect::new(
                    center_start + icon_btn + gap,
                    inner_y + (row_h - play_btn) * 0.5,
                    play_btn,
                    play_btn,
                ),
            },
            PlacedControl {
                group: ControlGroup::CenterTransport,
                control: IslandControl::Next,
                bounds: Rect::new(
                    center_start + icon_btn + gap + play_btn + gap,
                    btn_y,
                    icon_btn,
                    icon_btn,
                ),
            },
            PlacedControl {
                group: ControlGroup::RightActions,
                control: IslandControl::Favorite,
                bounds: Rect::new(right_start, btn_y, icon_btn, icon_btn),
            },
            PlacedControl {
                group: ControlGroup::RightActions,
                control: IslandControl::PlayMode,
                bounds: Rect::new(right_start + (icon_btn + gap), btn_y, icon_btn, icon_btn),
            },
            PlacedControl {
                group: ControlGroup::RightActions,
                control: IslandControl::Queue,
                bounds: Rect::new(right_start + (icon_btn + gap) * 2.0, btn_y, icon_btn, icon_btn),
            },
            PlacedControl {
                group: ControlGroup::RightActions,
                control: IslandControl::Volume,
                bounds: Rect::new(right_start + (icon_btn + gap) * 3.0, btn_y, icon_btn, icon_btn),
            },
            PlacedControl {
                group: ControlGroup::RightActions,
                control: IslandControl::Collapse,
                bounds: Rect::new(right_start + (icon_btn + gap) * 4.0, btn_y, icon_btn, icon_btn),
            },
        ];

        Self {
            viewport_w,
            viewport_h,
            scale,
            island,
            progress_strip,
            elapsed_time,
            remaining_time,
            controls,
        }
    }

    fn verify(&self) -> Result<(), String> {
        if self.scale <= 0.0 || !self.scale.is_finite() {
            return Err(format!("invalid scale: {}", self.scale));
        }
        let viewport = Rect::new(0.0, 0.0, self.viewport_w, self.viewport_h);
        if !viewport.contains_rect(self.island) {
            return Err(format!(
                "island {:?} escapes viewport {}x{}",
                self.island, self.viewport_w, self.viewport_h
            ));
        }
        if self.progress_strip.w <= 0.0
            || self.elapsed_time.right() > self.progress_strip.x
            || self.progress_strip.right() > self.remaining_time.x
        {
            return Err("progress strip and time labels overlap or collapse".into());
        }
        for (i, placed) in self.controls.iter().enumerate() {
            let (exp_group, exp_ctrl) = EXPECTED_CONTROL_ORDER[i];
            if placed.group != exp_group || placed.control != exp_ctrl {
                return Err(format!("control order mismatch at index {i}: {placed:?}"));
            }
            if placed.bounds.w <= 0.0 || placed.bounds.h <= 0.0 {
                return Err(format!("non-positive bounds for {:?}", placed.control));
            }
            if !self.island.contains_rect(placed.bounds) {
                return Err(format!("{:?} escapes island bounds", placed.control));
            }
            if i > 0 {
                let prev = self.controls[i - 1].bounds;
                if prev.right() > placed.bounds.x + 1e-3 {
                    return Err(format!(
                        "overlap/order violation between {:?} (right={:.2}) and {:?} (x={:.2})",
                        self.controls[i - 1].control,
                        prev.right(),
                        placed.control,
                        placed.bounds.x
                    ));
                }
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// 3. Rounded-rect SDFs: circular L2 vs continuous superellipse corner
// ---------------------------------------------------------------------------

/// Direct Rust port of `glass_distance` from `cradiy/gpui-fusion`
/// (`crates/gpui_effects/src/surface/shaders/liquid_glass_shape.wgsl`, lines 1-11)
/// @ `d6c84124af8775db003b17c6393c3e38e1097ac5` / `343388927459765a6b91b33f4e01b792150aaf18`
/// (MIT, `Copyright (c) 2026 cradiy`; full license text in `spikes/gpui-glass/README.md`).
/// Equivalent circular L2 SDF is also used in `backdrop.wgsl` (`backdrop_rounded_rect_distance`).
fn circular_rounded_rect_sdf(px: f32, py: f32, w: f32, h: f32, radii: [f32; 4]) -> f32 {
    let mut r = if py < 0.0 { radii[0] } else { radii[3] };
    if px >= 0.0 {
        r = if py < 0.0 { radii[1] } else { radii[2] };
    }
    let hw = w * 0.5;
    let hh = h * 0.5;
    r = r.clamp(0.0, hw.min(hh));
    let cx = px.abs() - hw + r;
    let cy = py.abs() - hh + r;
    let ox = cx.max(0.0);
    let oy = cy.max(0.0);
    (ox * ox + oy * oy).sqrt() + cx.max(cy).min(0.0) - r
}

/// Direct Rust port of `glass_superellipse_distance` from `cradiy/gpui-fusion`
/// @ `343388927459765a6b91b33f4e01b792150aaf18`
/// (`crates/gpui_effects/src/surface/shaders/liquid_glass_shape.wgsl`, lines 43-57).
///
/// Upstream attribution:
/// - Portions copyright (c) 2024 Charles Yin (MIT, `LICENSE-liquid-glass-studio`)
/// - `gpui_effects` package copyright (c) 2026 cradiy (MIT, `LICENSE-MIT`)
/// - Full license texts are preserved in `spikes/gpui-glass/README.md`.
///
/// Clamps exponent `n` to `[2.0, 7.0]` and normalizes by `max(corner.x, corner.y)`
/// to prevent float overflow at large window sizes (e.g., 2560x1600).
fn superellipse_rounded_rect_sdf(
    px: f32,
    py: f32,
    w: f32,
    h: f32,
    radii: [f32; 4],
    exponent: f32,
) -> f32 {
    let mut r = if py < 0.0 { radii[0] } else { radii[3] };
    if px >= 0.0 {
        r = if py < 0.0 { radii[1] } else { radii[2] };
    }
    let hw = w * 0.5;
    let hh = h * 0.5;
    r = r.clamp(0.0, hw.min(hh));
    let qx = px.abs() - hw + r;
    let qy = py.abs() - hh + r;
    let cx = qx.max(0.0);
    let cy = qy.max(0.0);
    let extent = cx.max(cy).max(0.0001);
    let vx = cx / extent;
    let vy = cy / extent;
    let n = exponent.clamp(2.0, 7.0);
    extent * (vx.powf(n) + vy.powf(n)).powf(1.0 / n) + qx.max(qy).min(0.0) - r
}

/// Analytic curvature of the first-quadrant superellipse corner `(x/r)^n + (y/r)^n = 1`
/// parameterized by horizontal distance `dx` from the straight-to-corner join (`dx in [0, r]`).
/// For `n = 2` (circular L2 arc), curvature jumps from `0` to `1/r` immediately at `dx = 0`.
/// For `n > 2` (e.g. `n = 4`), curvature vanishes at `dx = 0` (`G2` smooth transition).
fn corner_curvature_at_fraction(frac: f32, r: f32, n: f32) -> f32 {
    let u = frac.clamp(1e-4, 0.999);
    // Implicit y(x) = r * (1 - u^n)^(1/n), u = x / r
    let a = (1.0 - u.powf(n)).max(1e-6);
    // First and second derivatives wrt x:
    let yp = -u.powf(n - 1.0) * a.powf(1.0 / n - 1.0);
    let ypp = -((n - 1.0) / r) * u.powf(n - 2.0) * a.powf(1.0 / n - 2.0);
    ypp.abs() / (1.0 + yp * yp).powf(1.5)
}

// ---------------------------------------------------------------------------
// 4. Local sampling region and half-res blur scissor calculation
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct LocalCapturePlan {
    copy_rect: PixelRect,
    blur_scissor: PixelRect,
    dilation_px: f32,
}

/// Algorithm reference for `dilation_px` and `padding` from `gpui-fusion` `d6c84124`:
/// - `paint_glass_shader` dilation: `bulge.abs() + ripple.abs() + edge_sample_distance * 1.5 + 1.0 / scale`
/// - `wgpu_renderer.rs::draw_backdrop_blurs` padding: `blur_radius.abs() * 2.0 + 2.0`
///
/// Half-res scissor correction: maps `floor(left * 0.5)` and `ceil(right * 0.5)` independently
/// before subtracting so odd-start/odd-end intervals (e.g. `[3, 13)` -> `[1, 7)`) do not drop
/// the trailing half-res column or row. Upstream `d6c84124` (`wgpu_renderer.rs:4770-4781`) used
/// `ceil((right - left) * 0.5)`, which yields `[1, 6)`.
fn plan_local_capture(
    bounds: Rect,
    viewport_w: u32,
    viewport_h: u32,
    scale: f32,
    blur_radius_px: f32,
    edge_sample_distance_px: f32,
    bulge_px: f32,
    ripple_px: f32,
) -> Option<LocalCapturePlan> {
    let dilation_px = bulge_px.abs()
        + ripple_px.abs()
        + if edge_sample_distance_px > 0.0 {
            edge_sample_distance_px * 1.5
        } else {
            0.0
        }
        + (1.0 / scale.max(0.5));
    let effect_left = bounds.x - dilation_px;
    let effect_top = bounds.y - dilation_px;
    let effect_right = bounds.right() + dilation_px;
    let effect_bottom = bounds.bottom() + dilation_px;

    let padding = blur_radius_px.abs() * 2.0 + 2.0;
    let vp_w = viewport_w as f32;
    let vp_h = viewport_h as f32;

    let left = (effect_left - padding).floor().max(0.0);
    let top = (effect_top - padding).floor().max(0.0);
    let right = (effect_right + padding).ceil().min(vp_w);
    let bottom = (effect_bottom + padding).ceil().min(vp_h);
    if right <= left || bottom <= top {
        return None;
    }

    let copy_rect = PixelRect {
        x: left as u32,
        y: top as u32,
        w: (right - left) as u32,
        h: (bottom - top) as u32,
    };

    let blur_w = viewport_w.div_ceil(2);
    let blur_h = viewport_h.div_ceil(2);
    let scissor_x = ((left * 0.5).floor() as u32).min(blur_w.saturating_sub(1));
    let scissor_y = ((top * 0.5).floor() as u32).min(blur_h.saturating_sub(1));
    let scissor_right = ((right * 0.5).ceil() as u32).min(blur_w);
    let scissor_bottom = ((bottom * 0.5).ceil() as u32).min(blur_h);
    let scissor_w = scissor_right.saturating_sub(scissor_x).max(1);
    let scissor_h = scissor_bottom.saturating_sub(scissor_y).max(1);

    Some(LocalCapturePlan {
        copy_rect,
        blur_scissor: PixelRect {
            x: scissor_x,
            y: scissor_y,
            w: scissor_w,
            h: scissor_h,
        },
        dilation_px,
    })
}

// ---------------------------------------------------------------------------
// 5. Contrast and luminance math matching `src/ui/theme/{palette,glass_text}.hpp`
// ---------------------------------------------------------------------------

fn srgb_to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(l: f32) -> f32 {
    let l = l.clamp(0.0, 1.0);
    if l <= 0.0031308 {
        12.92 * l
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    }
}

fn relative_luminance_u8(rgb: [u8; 3]) -> f32 {
    0.2126 * srgb_to_linear(rgb[0] as f32 / 255.0)
        + 0.7152 * srgb_to_linear(rgb[1] as f32 / 255.0)
        + 0.0722 * srgb_to_linear(rgb[2] as f32 / 255.0)
}

fn contrast_ratio(l1: f32, l2: f32) -> f32 {
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

/// Direct Rust port of `dark_text_background_limit` from this repository's frozen baseline
/// (`src/ui/theme/glass_text.hpp`).
fn dark_text_background_limit(primary_text: [u8; 3], secondary_text: [u8; 3]) -> f32 {
    const MIN_TEXT_CONTRAST: f32 = 4.5;
    let max_bg = |fg: [u8; 3]| (relative_luminance_u8(fg) + 0.05) / MIN_TEXT_CONTRAST - 0.05;
    (max_bg(primary_text).min(max_bg(secondary_text)) - 0.005).max(0.0)
}

// ---------------------------------------------------------------------------
// 6. Synthetic framebuffer & foreground-no-ghosting verification
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Framebuffer {
    w: usize,
    h: usize,
    rgb: Vec<[u8; 3]>,
}

impl Framebuffer {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            rgb: vec![[0, 0, 0]; w * h],
        }
    }

    fn get(&self, x: usize, y: usize) -> [u8; 3] {
        self.rgb[y * self.w + x]
    }

    fn set(&mut self, x: usize, y: usize, color: [u8; 3]) {
        self.rgb[y * self.w + x] = color;
    }

    fn sample_bilinear_norm(&self, u: f32, v: f32) -> [f32; 3] {
        let fx = (u.clamp(0.0, 1.0) * (self.w - 1) as f32).clamp(0.0, (self.w - 1) as f32);
        let fy = (v.clamp(0.0, 1.0) * (self.h - 1) as f32).clamp(0.0, (self.h - 1) as f32);
        let x0 = fx.floor() as usize;
        let y0 = fy.floor() as usize;
        let x1 = (x0 + 1).min(self.w - 1);
        let y1 = (y0 + 1).min(self.h - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;

        let p00 = self.get(x0, y0);
        let p10 = self.get(x1, y0);
        let p01 = self.get(x0, y1);
        let p11 = self.get(x1, y1);

        let mut out = [0.0f32; 3];
        for c in 0..3 {
            let top = p00[c] as f32 * (1.0 - tx) + p10[c] as f32 * tx;
            let bot = p01[c] as f32 * (1.0 - tx) + p11[c] as f32 * tx;
            out[c] = (top * (1.0 - ty) + bot * ty) / 255.0;
        }
        out
    }

    fn draw_solid_rect(&mut self, rect: PixelRect, color: [u8; 3]) {
        let x_end = rect.right().min(self.w as u32) as usize;
        let y_end = rect.bottom().min(self.h as u32) as usize;
        for y in rect.y as usize..y_end {
            for x in rect.x as usize..x_end {
                self.set(x, y, color);
            }
        }
    }
}

/// High-contrast synthetic backdrop simulating scrolling covers, pure white, pure black,
/// and saturated diagonal stripes (no external images/assets).
fn build_synthetic_backdrop(w: usize, h: usize) -> Framebuffer {
    let mut fb = Framebuffer::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let color = if x < w / 4 {
                // Pure white block (stress-tests contrast clamping and haloing).
                [255, 255, 255]
            } else if x < w / 2 {
                // Pure black block.
                [0, 0, 0]
            } else if x < (w * 3) / 4 {
                // Saturated diagonal stripes.
                if ((x + y) / 8) % 2 == 0 {
                    [235, 64, 96]
                } else {
                    [32, 185, 220]
                }
            } else {
                // High-frequency checkerboard (stress-tests blur & refraction).
                if ((x / 6) + (y / 6)) % 2 == 0 {
                    [245, 220, 75]
                } else {
                    [28, 36, 78]
                }
            };
            fb.set(x, y, color);
        }
    }
    fb
}

/// Algorithm reference only (rewritten in scalar CPU Rust): half-res separable Gaussian blur
/// using bilinear-paired taps inspired by `backdrop_blur.wgsl`.
fn separable_half_res_blur(src: &Framebuffer, radius_px: f32) -> Vec<[f32; 3]> {
    let bw = src.w.div_ceil(2);
    let bh = src.h.div_ceil(2);
    let half_r = (radius_px * 0.5).max(0.5);
    let sigma = (half_r * 0.4375).max(0.001);
    let limit = half_r.ceil() as i32;

    let sample_linear = |buf: &[[f32; 3]], u: f32, v: f32, w: usize, h: usize| -> [f32; 3] {
        let fx = (u.clamp(0.0, 1.0) * (w - 1) as f32).clamp(0.0, (w - 1) as f32);
        let fy = (v.clamp(0.0, 1.0) * (h - 1) as f32).clamp(0.0, (h - 1) as f32);
        let x0 = fx.floor() as usize;
        let y0 = fy.floor() as usize;
        let x1 = (x0 + 1).min(w - 1);
        let y1 = (y0 + 1).min(h - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let p00 = buf[y0 * w + x0];
        let p10 = buf[y0 * w + x1];
        let p01 = buf[y1 * w + x0];
        let p11 = buf[y1 * w + x1];
        let mut out = [0.0; 3];
        for c in 0..3 {
            let top = p00[c] * (1.0 - tx) + p10[c] * tx;
            let bot = p01[c] * (1.0 - tx) + p11[c] * tx;
            out[c] = top * (1.0 - ty) + bot * ty;
        }
        out
    };

    // Horizontal pass reading from full-res source.
    let mut horiz = vec![[0.0f32; 3]; bw * bh];
    for y in 0..bh {
        let v = (y as f32 + 0.5) / bh as f32;
        for x in 0..bw {
            let u = (x as f32 + 0.5) / bw as f32;
            let mut acc = [0.0f32; 3];
            let mut w_sum = 0.0f32;
            let mut tap = -limit;
            while tap <= limit {
                let first = tap as f32;
                let second = first + 1.0;
                let w0 = (-0.5 * first * first / (sigma * sigma)).exp();
                let w1 = if tap + 1 <= limit {
                    (-0.5 * second * second / (sigma * sigma)).exp()
                } else {
                    0.0
                };
                let weight = w0 + w1;
                let offset = (first * w0 + second * w1) / weight.max(1e-6);
                let s = src.sample_bilinear_norm(u + offset / bw as f32, v);
                for c in 0..3 {
                    acc[c] += s[c] * weight;
                }
                w_sum += weight;
                tap += 2;
            }
            horiz[y * bw + x] = [acc[0] / w_sum, acc[1] / w_sum, acc[2] / w_sum];
        }
    }

    // Vertical pass reading from horizontal intermediate.
    let mut out = vec![[0.0f32; 3]; bw * bh];
    for y in 0..bh {
        let v = (y as f32 + 0.5) / bh as f32;
        for x in 0..bw {
            let u = (x as f32 + 0.5) / bw as f32;
            let mut acc = [0.0f32; 3];
            let mut w_sum = 0.0f32;
            let mut tap = -limit;
            while tap <= limit {
                let first = tap as f32;
                let second = first + 1.0;
                let w0 = (-0.5 * first * first / (sigma * sigma)).exp();
                let w1 = if tap + 1 <= limit {
                    (-0.5 * second * second / (sigma * sigma)).exp()
                } else {
                    0.0
                };
                let weight = w0 + w1;
                let offset = (first * w0 + second * w1) / weight.max(1e-6);
                let s = sample_linear(&horiz, u, v + offset / bh as f32, bw, bh);
                for c in 0..3 {
                    acc[c] += s[c] * weight;
                }
                w_sum += weight;
                tap += 2;
            }
            out[y * bw + x] = [acc[0] / w_sum, acc[1] / w_sum, acc[2] / w_sum];
        }
    }
    out
}

fn sample_half_res(buf: &[[f32; 3]], bw: usize, bh: usize, u: f32, v: f32) -> [f32; 3] {
    let fx = (u.clamp(0.0, 1.0) * (bw - 1) as f32).clamp(0.0, (bw - 1) as f32);
    let fy = (v.clamp(0.0, 1.0) * (bh - 1) as f32).clamp(0.0, (bh - 1) as f32);
    let x0 = fx.floor() as usize;
    let y0 = fy.floor() as usize;
    let x1 = (x0 + 1).min(bw - 1);
    let y1 = (y0 + 1).min(bh - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let p00 = buf[y0 * bw + x0];
    let p10 = buf[y0 * bw + x1];
    let p01 = buf[y1 * bw + x0];
    let p11 = buf[y1 * bw + x1];
    let mut out = [0.0; 3];
    for c in 0..3 {
        let top = p00[c] * (1.0 - tx) + p10[c] * tx;
        let bot = p01[c] * (1.0 - tx) + p11[c] * tx;
        out[c] = top * (1.0 - ty) + bot * ty;
    }
    out
}

/// Synthetic foreground glyphs representing ListenFree island groups (bright neon markers
/// chosen only to make any unintended blur/refraction bleed trivially detectable).
fn paint_synthetic_foreground(fb: &mut Framebuffer, glyphs: &[PixelRect]) {
    let fg_color = [245, 247, 252]; // ListenFree `primary_text` in `palette.hpp`
    for rect in glyphs {
        fb.draw_solid_rect(*rect, fg_color);
    }
}

fn composite_glass_island(
    dst: &mut Framebuffer,
    backdrop_source: &Framebuffer,
    island: Rect,
    radius: f32,
    blur_radius_px: f32,
    text_limit: f32,
    apply_text_clamp: bool,
) {
    let blurred = separable_half_res_blur(backdrop_source, blur_radius_px);
    let bw = backdrop_source.w.div_ceil(2);
    let bh = backdrop_source.h.div_ceil(2);
    let (cx, cy) = island.center();
    let radii = [radius; 4];

    for y in 0..dst.h {
        for x in 0..dst.w {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let d = superellipse_rounded_rect_sdf(px - cx, py - cy, island.w, island.h, radii, 4.0);
            let coverage = 1.0 - smoothstep(-0.5, 0.5, d);
            if coverage <= 0.0 {
                continue;
            }
            let inside = (-d).max(0.0);
            let gx = superellipse_rounded_rect_sdf(px + 0.5 - cx, py - cy, island.w, island.h, radii, 4.0)
                - superellipse_rounded_rect_sdf(px - 0.5 - cx, py - cy, island.w, island.h, radii, 4.0);
            let gy = superellipse_rounded_rect_sdf(px - cx, py + 0.5 - cy, island.w, island.h, radii, 4.0)
                - superellipse_rounded_rect_sdf(px - cx, py - 0.5 - cy, island.w, island.h, radii, 4.0);
            let glen = (gx * gx + gy * gy).sqrt().max(1e-4);
            let nx = gx / glen;
            let ny = gy / glen;

            let curvature = 1.0 - smoothstep(0.0, 12.0, inside);
            let disp = 6.0 * curvature;
            let u = (px - nx * disp) / dst.w as f32;
            let v = (py - ny * disp) / dst.h as f32;
            let raw_s = backdrop_source.sample_bilinear_norm(u, v);
            let blur_s = sample_half_res(&blurred, bw, bh, u, v);
            let clarity = 0.16 + 0.65 * curvature;

            let mut rgb = [
                blur_s[0] * (1.0 - clarity) + raw_s[0] * clarity,
                blur_s[1] * (1.0 - clarity) + raw_s[1] * clarity,
                blur_s[2] * (1.0 - clarity) + raw_s[2] * clarity,
            ];

            // Dark frosted tint inspired by ListenFree `island_tint` (`#1B202E`).
            let tint = [0x1b as f32 / 255.0, 0x20 as f32 / 255.0, 0x2e as f32 / 255.0];
            for c in 0..3 {
                rgb[c] = rgb[c] * 0.55 + tint[c] * 0.45;
            }

            // Apply ListenFree `dark_text_background_limit` luminance bound inside the interior.
            if apply_text_clamp {
                let mut lin = [srgb_to_linear(rgb[0]), srgb_to_linear(rgb[1]), srgb_to_linear(rgb[2])];
                let lum = 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
                if lum > text_limit {
                    let scale = text_limit / lum;
                    for ch in &mut lin {
                        *ch *= scale;
                    }
                    for c in 0..3 {
                        rgb[c] = linear_to_srgb(lin[c]);
                    }
                }
            }

            let base = dst.get(x, y);
            let mut out = [0u8; 3];
            for c in 0..3 {
                let b = base[c] as f32 / 255.0;
                let mixed = b * (1.0 - coverage) + rgb[c].clamp(0.0, 1.0) * coverage;
                out[c] = (mixed * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            dst.set(x, y, out);
        }
    }
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Debug)]
struct GhostingReport {
    correct_max_halo_delta: u8,
    correct_nonzero_halo_pixels: usize,
    buggy_max_halo_delta: u8,
    buggy_nonzero_halo_pixels: usize,
    min_text_contrast_over_glass: f32,
    min_icon_contrast_over_glass: f32,
}

fn run_ghosting_and_contrast_check() -> GhostingReport {
    const W: usize = 320;
    const H: usize = 120;
    let island = Rect::new(16.0, 24.0, 288.0, 72.0);
    let primary_text = [0xF5, 0xF7, 0xFC];
    let secondary_text = [0xCB, 0xD3, 0xE3];
    let icon_primary = [0xEB, 0xF0, 0xFA];
    let text_limit = dark_text_background_limit(primary_text, secondary_text);

    // Three synthetic foreground glyph blocks placed across pure-white, dark, and striped regions.
    let glyphs = [
        PixelRect { x: 40, y: 48, w: 28, h: 20 },  // over white block
        PixelRect { x: 140, y: 48, w: 36, h: 20 }, // over black/stripe boundary
        PixelRect { x: 244, y: 48, w: 32, h: 20 }, // over checkerboard
    ];

    let backdrop = build_synthetic_backdrop(W, H);

    // Reference: glass island rendered with NO foreground painted anywhere.
    let mut reference = backdrop.clone();
    composite_glass_island(&mut reference, &backdrop, island, 20.0, 16.0, text_limit, true);

    // Case A (correct paint order matching `on_paint_before_children`):
    // Snapshot backdrop BEFORE painting foreground; composite glass; paint sharp foreground last.
    let mut correct = backdrop.clone();
    let correct_snapshot = correct.clone();
    composite_glass_island(&mut correct, &correct_snapshot, island, 20.0, 16.0, text_limit, true);
    paint_synthetic_foreground(&mut correct, &glyphs);

    // Case B (negative control - buggy paint order):
    // Paint foreground BEFORE taking backdrop snapshot -> blur/refraction smears foreground into halo.
    let mut buggy = backdrop.clone();
    paint_synthetic_foreground(&mut buggy, &glyphs);
    let buggy_snapshot = buggy.clone();
    composite_glass_island(&mut buggy, &buggy_snapshot, island, 20.0, 16.0, text_limit, true);
    paint_synthetic_foreground(&mut buggy, &glyphs);

    let in_glyph = |x: usize, y: usize| -> bool {
        glyphs
            .iter()
            .any(|g| x >= g.x as usize && x < g.right() as usize && y >= g.y as usize && y < g.bottom() as usize)
    };
    let in_halo = |x: usize, y: usize| -> bool {
        if in_glyph(x, y) {
            return false;
        }
        glyphs.iter().any(|g| {
            let x0 = g.x.saturating_sub(12) as usize;
            let y0 = g.y.saturating_sub(12) as usize;
            let x1 = (g.right() + 12).min(W as u32) as usize;
            let y1 = (g.bottom() + 12).min(H as u32) as usize;
            x >= x0 && x < x1 && y >= y0 && y < y1
        })
    };

    let mut correct_max_halo_delta = 0u8;
    let mut correct_nonzero_halo_pixels = 0usize;
    let mut buggy_max_halo_delta = 0u8;
    let mut buggy_nonzero_halo_pixels = 0usize;

    for y in 0..H {
        for x in 0..W {
            if !in_halo(x, y) {
                continue;
            }
            let r = reference.get(x, y);
            let a = correct.get(x, y);
            let b = buggy.get(x, y);
            let da = (0..3).map(|c| r[c].abs_diff(a[c])).max().unwrap_or(0);
            let db = (0..3).map(|c| r[c].abs_diff(b[c])).max().unwrap_or(0);
            if da > 0 {
                correct_nonzero_halo_pixels += 1;
                correct_max_halo_delta = correct_max_halo_delta.max(da);
            }
            if db > 0 {
                buggy_nonzero_halo_pixels += 1;
                buggy_max_halo_delta = buggy_max_halo_delta.max(db);
            }
        }
    }

    // Measure contrast of primary/secondary text and primary icon across interior glass pixels.
    let (cx, cy) = island.center();
    let p_lum = relative_luminance_u8(primary_text);
    let s_lum = relative_luminance_u8(secondary_text);
    let i_lum = relative_luminance_u8(icon_primary);
    let mut min_text_cr = 21.0f32;
    let mut min_icon_cr = 21.0f32;
    for y in 0..H {
        for x in 0..W {
            let d = superellipse_rounded_rect_sdf(
                x as f32 + 0.5 - cx,
                y as f32 + 0.5 - cy,
                island.w,
                island.h,
                [20.0; 4],
                4.0,
            );
            if d < -2.0 {
                let bg_lum = relative_luminance_u8(reference.get(x, y));
                min_text_cr = min_text_cr.min(contrast_ratio(p_lum, bg_lum));
                min_text_cr = min_text_cr.min(contrast_ratio(s_lum, bg_lum));
                min_icon_cr = min_icon_cr.min(contrast_ratio(i_lum, bg_lum));
            }
        }
    }

    GhostingReport {
        correct_max_halo_delta,
        correct_nonzero_halo_pixels,
        buggy_max_halo_delta,
        buggy_nonzero_halo_pixels,
        min_text_contrast_over_glass: min_text_cr,
        min_icon_contrast_over_glass: min_icon_cr,
    }
}

// ---------------------------------------------------------------------------
// 7. Analytical VRAM budget (NOT measured GPU VRAM!)
// ---------------------------------------------------------------------------

struct VramEstimate {
    label: &'static str,
    bytes: u64,
    allocation_policy: &'static str,
}

impl fmt::Display for VramEstimate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {} bytes ({:.2} MiB) [{}]",
            self.label,
            self.bytes,
            self.bytes as f64 / (1024.0 * 1024.0),
            self.allocation_policy
        )
    }
}

fn analytical_backdrop_vram_bgra8(width: u64, height: u64) -> [VramEstimate; 2] {
    let full = width * height * 4;
    let half = width.div_ceil(2) * height.div_ceil(2) * 4;
    // `gpui-ce` @ `ae7c4115` `DirectXRenderer` `BlurResources`:
    //   scene_color (full) + ping (half) + pong (half) + MAX_FILTER_DEPTH(=2) * group (full)
    let gpui_ce_d3d11 = full + 2 * half + 2 * full;
    // `gpui-fusion` @ `d6c84124` `WgpuRenderer` / `DirectXRenderer`:
    //   backdrop_source (full) + backdrop_horizontal (half) + backdrop_result (half)
    let gpui_fusion = full + 2 * half;
    [
        VramEstimate {
            label: "gpui-ce D3D11 BlurResources (ae7c4115)",
            bytes: gpui_ce_d3d11,
            allocation_policy: "eager on create/resize",
        },
        VramEstimate {
            label: "gpui-fusion backdrop targets (d6c84124)",
            bytes: gpui_fusion,
            allocation_policy: "lazy; WGPU drops after 120 idle frames",
        },
    ]
}

fn main() {
    println!("=== ListenFree Next Issue #8 · gpui-glass CPU Contract Verification ===");
    println!("NOTE: CPU reference oracle only. GPU rendering, HLSL/DX12, 165Hz and VRAM are UNMEASURED.");

    // 1. Floating-island layout across 100%/125%/150% @ 2560x1600 and narrow window.
    for (w, h, scale) in [
        (2560.0, 1600.0, 1.0),
        (2560.0, 1600.0, 1.25),
        (2560.0, 1600.0, 1.5),
        (960.0, 640.0, 1.0),
    ] {
        let layout = IslandLayout::build(w, h, scale);
        layout.verify().expect("ListenFree island layout invariant failed");
        println!(
            "[PASS] Layout {w:.0}x{h:.0} @ {:.0}%: island=({:.1},{:.1},{:.1}x{:.1}), 10 controls ordered",
            scale * 100.0,
            layout.island.x,
            layout.island.y,
            layout.island.w,
            layout.island.h
        );
    }

    // 2. Continuous corner vs circular L2 curvature comparison.
    let k_l2_join = corner_curvature_at_fraction(0.01, 24.0, 2.0);
    let k_g2_join = corner_curvature_at_fraction(0.01, 24.0, 4.0);
    assert!(k_g2_join < k_l2_join * 0.05);
    println!(
        "[PASS] Continuous corner seam curvature (r=24, x=0.01r): L2(n=2)={k_l2_join:.5} vs superellipse(n=4)={k_g2_join:.5}"
    );

    // Outer circular clip mismatch check (why PaintBackdropEffect::corner_radii must be default).
    let corner_diff = superellipse_rounded_rect_sdf(106.0, 20.0, 240.0, 72.0, [28.0; 4], 4.0)
        - circular_rounded_rect_sdf(106.0, 20.0, 240.0, 72.0, [28.0; 4]);
    println!(
        "[INFO] Superellipse(n=4) - Circular(L2) SDF delta near corner=(106,20): {corner_diff:.3} px"
    );

    // 3. Local capture & half-res blur scissor bounds @ 2560x1600.
    let layout_1x = IslandLayout::build(2560.0, 1600.0, 1.0);
    let plan = plan_local_capture(layout_1x.island, 2560, 1600, 1.0, 22.0, 8.0, 0.0, 0.0)
        .expect("capture plan must exist");
    assert!(plan.copy_rect.right() <= 2560 && plan.copy_rect.bottom() <= 1600);
    assert!(plan.blur_scissor.right() <= 1280 && plan.blur_scissor.bottom() <= 800);
    println!(
        "[PASS] Local capture @ 2560x1600: copy=({},{} {}x{}), half-scissor=({},{} {}x{}), dilation={:.2}px",
        plan.copy_rect.x,
        plan.copy_rect.y,
        plan.copy_rect.w,
        plan.copy_rect.h,
        plan.blur_scissor.x,
        plan.blur_scissor.y,
        plan.blur_scissor.w,
        plan.blur_scissor.h,
        plan.dilation_px
    );
    let odd_plan = plan_local_capture(Rect::new(6.0, 6.0, 4.0, 4.0), 64, 64, 1.0, 0.0, 0.0, 0.0, 0.0)
        .expect("odd-endpoint capture plan must exist");
    assert_eq!(odd_plan.copy_rect, PixelRect { x: 3, y: 3, w: 10, h: 10 });
    assert_eq!(odd_plan.blur_scissor, PixelRect { x: 1, y: 1, w: 6, h: 6 });
    println!(
        "[PASS] Half-res scissor odd endpoints: full=[{},{})x[{},{}), half=[{},{})x[{},{}) (d6c84124 formula would give [1,6))",
        odd_plan.copy_rect.x,
        odd_plan.copy_rect.right(),
        odd_plan.copy_rect.y,
        odd_plan.copy_rect.bottom(),
        odd_plan.blur_scissor.x,
        odd_plan.blur_scissor.right(),
        odd_plan.blur_scissor.y,
        odd_plan.blur_scissor.bottom()
    );

    // 4. Foreground no-ghosting & worst-case contrast proof.
    let ghost = run_ghosting_and_contrast_check();
    assert_eq!(ghost.correct_nonzero_halo_pixels, 0);
    assert!(ghost.buggy_nonzero_halo_pixels > 0);
    assert!(ghost.min_text_contrast_over_glass >= 4.5);
    assert!(ghost.min_icon_contrast_over_glass >= 3.0);
    println!(
        "[PASS] Foreground isolation: correct halo delta={} ({} px), buggy control delta={} ({} px)",
        ghost.correct_max_halo_delta,
        ghost.correct_nonzero_halo_pixels,
        ghost.buggy_max_halo_delta,
        ghost.buggy_nonzero_halo_pixels
    );
    println!(
        "[PASS] Contrast over composed glass: min text={:.2}:1 (>=4.5), min icon={:.2}:1 (>=3.0)",
        ghost.min_text_contrast_over_glass, ghost.min_icon_contrast_over_glass
    );

    // 5. Analytical BGRA8 VRAM footprint (NOT measured).
    println!("--- Analytical VRAM estimate at 2560x1600 BGRA8 (UNMEASURED) ---");
    for est in analytical_backdrop_vram_bgra8(2560, 1600) {
        println!("  {est}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn island_preserves_listenfree_order_and_bounds() {
        for (w, h, scale) in [
            (2560.0, 1600.0, 1.0),
            (2560.0, 1600.0, 1.25),
            (2560.0, 1600.0, 1.5),
            (1280.0, 720.0, 1.0),
            (960.0, 640.0, 1.0),
        ] {
            let layout = IslandLayout::build(w, h, scale);
            layout.verify().unwrap_or_else(|e| panic!("{w}x{h}@{scale}: {e}"));
        }
    }

    #[test]
    fn superellipse_sdf_is_finite_clamped_and_smoother_at_seam() {
        let radii = [32.0, 28.0, 24.0, 20.0];
        let inside = superellipse_rounded_rect_sdf(0.0, 0.0, 2528.0, 78.0, radii, 4.0);
        let outside = superellipse_rounded_rect_sdf(1300.0, 0.0, 2528.0, 78.0, radii, 4.0);
        let huge_radius = superellipse_rounded_rect_sdf(0.0, 0.0, 80.0, 40.0, [999.0; 4], 9.0);
        assert!(inside < 0.0 && inside.is_finite());
        assert!(outside > 0.0 && outside.is_finite());
        assert!(huge_radius < 0.0 && huge_radius.is_finite());

        // Superellipse n=4 matches circular L2 at axis-aligned mid-edges.
        let edge_circ = circular_rounded_rect_sdf(0.0, -39.0, 240.0, 78.0, [24.0; 4]);
        let edge_super = superellipse_rounded_rect_sdf(0.0, -39.0, 240.0, 78.0, [24.0; 4], 4.0);
        assert!(edge_circ.abs() < 1e-4 && edge_super.abs() < 1e-4);

        // Near corner-to-straight seam, L2 jumps to ~1/r while n=4 ramps smoothly from 0.
        let k_l2 = corner_curvature_at_fraction(0.005, 24.0, 2.0);
        let k_super = corner_curvature_at_fraction(0.005, 24.0, 4.0);
        assert!(k_l2 > 1.0 / 24.0 * 0.99);
        assert!(k_super < k_l2 * 0.02);
    }

    #[test]
    fn superellipse_differs_from_circular_outer_clip_in_corner() {
        // Confirms why passing non-zero Corners into PaintBackdropEffect::corner_radii
        // clips away the outer shoulder of a superellipse shader silhouette.
        let w = 240.0;
        let h = 72.0;
        let r = [28.0; 4];
        let mut max_abs_diff = 0.0f32;
        for dy in 0..28 {
            for dx in 0..28 {
                let x = w * 0.5 - 28.0 + dx as f32;
                let y = h * 0.5 - 28.0 + dy as f32;
                let diff = (superellipse_rounded_rect_sdf(x, y, w, h, r, 4.0)
                    - circular_rounded_rect_sdf(x, y, w, h, r))
                .abs();
                max_abs_diff = max_abs_diff.max(diff);
            }
        }
        assert!(max_abs_diff > 1.0, "expected >1px corner divergence, got {max_abs_diff}");
    }

    #[test]
    fn local_capture_clamps_to_viewport_and_stays_in_half_res_bounds() {
        // Edge-touching island at bottom-left corner of 2560x1600.
        let plan = plan_local_capture(
            Rect::new(-10.0, 1540.0, 600.0, 80.0),
            2560,
            1600,
            1.5,
            24.0,
            8.0,
            4.0,
            2.0,
        )
        .expect("visible edge-touching island must produce a capture plan");
        assert_eq!(plan.copy_rect.x, 0);
        assert!(plan.copy_rect.right() <= 2560);
        assert!(plan.copy_rect.bottom() <= 1600);
        assert!(plan.blur_scissor.right() <= 1280);
        assert!(plan.blur_scissor.bottom() <= 800);

        // Off-screen island produces no copy.
        assert!(plan_local_capture(
            Rect::new(3000.0, 3000.0, 200.0, 80.0),
            2560,
            1600,
            1.0,
            22.0,
            0.0,
            0.0,
            0.0
        )
        .is_none());
    }

    #[test]
    fn local_capture_covers_odd_endpoints_and_all_parities() {
        // Exact repro from PR #9 review: full-res [3, 13) x [3, 13) must map to half-res [1, 7) x [1, 7),
        // not [1, 6) x [1, 6).
        let repro = plan_local_capture(Rect::new(6.0, 6.0, 4.0, 4.0), 64, 64, 1.0, 0.0, 0.0, 0.0, 0.0)
            .expect("repro capture plan must exist");
        assert_eq!(repro.copy_rect, PixelRect { x: 3, y: 3, w: 10, h: 10 });
        assert_eq!(repro.blur_scissor, PixelRect { x: 1, y: 1, w: 6, h: 6 });

        // Exhaustively verify all four (start % 2, end % 2) parities across interior and edges.
        let mut seen_parities = [false; 4];
        for vp in [64u32, 65u32] {
            let blur_dim = vp.div_ceil(2);
            for start in -5i32..=(vp as i32 + 2) {
                for size in [1.0f32, 2.0, 3.0, 4.0, 5.0] {
                    let plan = match plan_local_capture(
                        Rect::new(start as f32, start as f32, size, size),
                        vp,
                        vp,
                        1.0,
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                    ) {
                        Some(p) => p,
                        None => continue,
                    };
                    let parity = ((plan.copy_rect.x % 2) * 2 + (plan.copy_rect.right() % 2)) as usize;
                    seen_parities[parity] = true;

                    assert!(plan.copy_rect.right() <= vp && plan.copy_rect.bottom() <= vp);
                    assert!(
                        plan.blur_scissor.right() <= blur_dim
                            && plan.blur_scissor.bottom() <= blur_dim
                    );
                    assert_eq!(plan.blur_scissor.x, plan.copy_rect.x / 2);
                    assert_eq!(plan.blur_scissor.y, plan.copy_rect.y / 2);
                    assert_eq!(plan.blur_scissor.right(), plan.copy_rect.right().div_ceil(2));
                    assert_eq!(plan.blur_scissor.bottom(), plan.copy_rect.bottom().div_ceil(2));

                    // Every covered full-res pixel must map inside the half-res scissor.
                    for p in plan.copy_rect.x..plan.copy_rect.right() {
                        let hp = p / 2;
                        assert!(hp >= plan.blur_scissor.x && hp < plan.blur_scissor.right());
                    }
                    for p in plan.copy_rect.y..plan.copy_rect.bottom() {
                        let hp = p / 2;
                        assert!(hp >= plan.blur_scissor.y && hp < plan.blur_scissor.bottom());
                    }
                }
            }
        }
        assert!(seen_parities.into_iter().all(|seen| seen));
    }

    #[test]
    fn local_capture_handles_odd_viewport_edges() {
        // On a 65x65 viewport (half-res 33x33), a single-pixel edge strip at [64, 65) maps to [32, 33).
        let right_bottom_1px =
            plan_local_capture(Rect::new(67.0, 67.0, 1.0, 1.0), 65, 65, 1.0, 0.0, 0.0, 0.0, 0.0)
                .expect("1px right-bottom edge must be captured");
        assert_eq!(right_bottom_1px.copy_rect, PixelRect { x: 64, y: 64, w: 1, h: 1 });
        assert_eq!(right_bottom_1px.blur_scissor, PixelRect { x: 32, y: 32, w: 1, h: 1 });

        // Odd-start/odd-end edge strip [63, 65) maps to [31, 33) (old formula drops col/row 32).
        let odd_edge =
            plan_local_capture(Rect::new(66.0, 66.0, 1.0, 1.0), 65, 65, 1.0, 0.0, 0.0, 0.0, 0.0)
                .expect("2px odd-start edge must be captured");
        assert_eq!(odd_edge.copy_rect, PixelRect { x: 63, y: 63, w: 2, h: 2 });
        assert_eq!(odd_edge.blur_scissor, PixelRect { x: 31, y: 31, w: 2, h: 2 });

        // Single-pixel top-left edge strip [0, 1) maps to [0, 1).
        let top_left_1px =
            plan_local_capture(Rect::new(-3.0, -3.0, 1.0, 1.0), 65, 65, 1.0, 0.0, 0.0, 0.0, 0.0)
                .expect("1px top-left edge must be captured");
        assert_eq!(top_left_1px.copy_rect, PixelRect { x: 0, y: 0, w: 1, h: 1 });
        assert_eq!(top_left_1px.blur_scissor, PixelRect { x: 0, y: 0, w: 1, h: 1 });

        // Odd-size 1281x721 bottom-right island stays within 641x361 half-res target.
        let large_odd =
            plan_local_capture(Rect::new(1240.0, 680.0, 50.0, 50.0), 1281, 721, 1.0, 22.0, 8.0, 0.0, 0.0)
                .expect("island touching odd viewport edge must be captured");
        assert_eq!(large_odd.copy_rect.right(), 1281);
        assert_eq!(large_odd.copy_rect.bottom(), 721);
        assert_eq!(large_odd.blur_scissor.right(), 641);
        assert_eq!(large_odd.blur_scissor.bottom(), 361);
    }

    #[test]
    fn foreground_after_snapshot_has_zero_ghosting_and_meets_contrast() {
        let report = run_ghosting_and_contrast_check();
        assert_eq!(report.correct_nonzero_halo_pixels, 0);
        assert_eq!(report.correct_max_halo_delta, 0);
        assert!(report.buggy_nonzero_halo_pixels > 0);
        assert!(report.buggy_max_halo_delta > 20);
        assert!(report.min_text_contrast_over_glass >= 4.5);
        assert!(report.min_icon_contrast_over_glass >= 3.0);
    }

    #[test]
    fn analytical_vram_matches_bgra8_formulas() {
        let [ce, fusion] = analytical_backdrop_vram_bgra8(2560, 1600);
        assert_eq!(ce.bytes, 57_344_000);
        assert_eq!(fusion.bytes, 24_576_000);
        assert!(fusion.bytes < ce.bytes);
    }
}
