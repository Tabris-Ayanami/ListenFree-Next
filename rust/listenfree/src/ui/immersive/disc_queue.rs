//! Faithful GPUI implementation of ListenFree's original `ImmersiveDiscQueue.qml`
//! + `QueueDiscSector.qml`: a radial vinyl disc on the left whose outer ring fans
//! out queue cover wedges (cropped pixel-perfectly to each curved annular sector)
//! with smooth Bezier entrance, rotation, and radial selection expansion, paired
//! with editorial track info and controls on the right.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Instant,
};

use cntp_i18n::tr;
use gpui::{
    App, AppContext, BorderStyle, Bounds, Context, Corners, Edges, Entity, FocusHandle, Focusable,
    FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement, PathBuilder, Pixels, Point, Render, RenderImage, Rgba,
    ScrollDelta, ScrollWheelEvent, SharedString, StatefulInteractiveElement, Styled, Window, canvas,
    div, point, prelude::FluentBuilder, px, quad, relative, rgb, rgba, size,
};
use image::{Frame, RgbaImage};
use meliora_core::sync::RecoveredRwLock;
use meliora_library::Pool;
use meliora_playback::{interface::PlaybackInterface, thread::PlaybackState};
use meliora_settings::SettingsGlobal;
use meliora_ui_core::components::managed_image::{ImageCacheMode, ManagedImageKey};
use smallvec::smallvec;

use crate::ui::{
    components::{
        icons::{CROSS, LISTENFREE_PAUSE, LISTENFREE_PLAY, icon},
        tooltip::build_tooltip,
    },
    models::{Models, PlaybackInfo},
    now_playing_morph::spline,
    queue_metadata,
    util::{format_duration_compact, motion_duration_ms, reduced_motion_enabled},
};

const ANGULAR_STEP_DEG: f32 = 11.0;
const SPREAD_MAX_DEG: f32 = 1.35;
const WINDOW_HALF_SPAN: isize = 5;
const MAX_COVER_CACHE: usize = 36;
const WEDGE_TEX_SIZE: u32 = 320;
const DISC_PIXEL_STEP_PX: f32 = 56.0;

/// Maps wheel/touchpad scroll events to track steps: discrete mouse wheel
/// notches (`ScrollDelta::Lines`, typically ±3.0 on Windows) advance strictly
/// one track per notch; continuous touchpad pixels accumulate smoothly.
fn disc_scroll_steps(delta: ScrollDelta, wheel_debt: &mut f32) -> isize {
    match delta {
        ScrollDelta::Lines(lines) => {
            *wheel_debt = 0.0;
            if !lines.y.is_finite() || lines.y.abs() <= 0.001 {
                0
            } else if lines.y > 0.0 {
                -1
            } else {
                1
            }
        }
        ScrollDelta::Pixels(pixels) => {
            let py = pixels.y.as_f32();
            if !py.is_finite() || py.abs() < 0.01 {
                return 0;
            }
            *wheel_debt -= py / DISC_PIXEL_STEP_PX;
            let steps = wheel_debt.trunc() as isize;
            if steps != 0 {
                *wheel_debt -= steps as f32;
            }
            steps
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Closed,
    Enter,
    Rotate,
    Expand,
    Idle,
    Retract,
    Exit,
}

#[derive(Clone, Copy, Debug)]
struct Tween {
    from: f32,
    to: f32,
    started: Instant,
    duration_ms: f32,
    bezier: (f32, f32, f32, f32),
}

impl Tween {
    fn sample(self, now: Instant) -> (f32, bool) {
        if self.duration_ms <= 0.0 {
            return (self.to, false);
        }
        let elapsed_ms = now.saturating_duration_since(self.started).as_secs_f32() * 1000.0;
        let t = (elapsed_ms / self.duration_ms).clamp(0.0, 1.0);
        let (x1, y1, x2, y2) = self.bezier;
        let p = spline(t, x1, y1, x2, y2);
        (self.from + (self.to - self.from) * p, t < 1.0)
    }
}

#[derive(Clone, Copy, Debug)]
struct DiscGeometry {
    radius: f32,
    inner_radius: f32,
    disc_edge: f32,
    expand_px: f32,
    center_x: f32,
    center_y: f32,
    disc_tilt_deg: f32,
    disc_scale: f32,
}

impl DiscGeometry {
    fn compute(w: f32, h: f32, travel: f32) -> Self {
        let radius = (h * 0.96).max(w * 0.64).max(260.0);
        let inner_radius = (radius - (w * 0.20).min(h * 0.33)).max(radius * 0.55);
        let disc_edge = w * 0.37;
        let expand_px = (w * 0.055).min(78.0);
        let center_x = disc_edge - radius - (1.0 - travel) * (disc_edge + 140.0);
        let center_y = h * 0.5 - (travel * std::f32::consts::PI).sin() * 24.0;
        let disc_tilt_deg = (1.0 - travel) * -7.0;
        let disc_scale = 0.95 + 0.05 * travel;
        Self {
            radius,
            inner_radius,
            disc_edge,
            expand_px,
            center_x,
            center_y,
            disc_tilt_deg,
            disc_scale,
        }
    }

    /// Coarse geometry signature (32px buckets) so cached pre-cropped wedges
    /// rebuild automatically if the window aspect ratio changes markedly.
    fn wedge_sig(self) -> (u32, u32, u32) {
        (
            (self.inner_radius / 32.0).round() as u32,
            (self.radius / 32.0).round() as u32,
            (self.expand_px / 16.0).round() as u32,
        )
    }
}

/// Pre-cropped curved annular wedge textures (BGRA straight alpha, padded inside
/// the inscribed circle of a square texture so GPU `uv_rotation` rotates the
/// exact curved sector at 120fps with zero corner bleed or per-frame CPU work).
#[derive(Clone)]
struct WedgeCoverSet {
    sig: (u32, u32, u32),
    normal: Arc<RenderImage>,
    normal_cx_local: f32,
    normal_diam: f32,
    selected: Arc<RenderImage>,
    selected_cx_local: f32,
    selected_diam: f32,
}

#[derive(Clone)]
struct SectorSnapshot {
    row: usize,
    uid: u64,
    selected: bool,
    hovered: bool,
    emphasis: f32,
    left_edge_deg: f32,
    right_edge_deg: f32,
    angle_deg: f32,
    inner_radius: f32,
    outer_radius: f32,
    opacity: f32,
    wedge_cover: Option<WedgeCoverSet>,
}

/// Compute exact local center and circumscribed square diameter of an annular
/// sector aligned along `+X` (angle = 0), keeping the entire curved wedge inside
/// the inscribed circle (`r <= 0.47 * diam`) for arbitrary GPU UV rotation.
fn wedge_local_box(inner_r: f32, outer_r: f32, half_angle_deg: f32) -> (f32, f32, f32, f32, f32) {
    let half_rad = half_angle_deg.to_radians();
    let x_min = inner_r * half_rad.cos();
    let x_max = outer_r;
    let cx_local = (x_min + x_max) * 0.5;
    let y_half = outer_r * half_rad.sin();
    let w_box = (x_max - x_min).max(1.0);
    let h_box = (2.0 * y_half).max(1.0);
    // Circumscribed diagonal + 6% transparent margin ensures every border texel
    // of the square sprite is alpha == 0 under any rotation angle.
    let diam = w_box.hypot(h_box) * 1.06;
    (x_min, cx_local, w_box, h_box, diam)
}

/// Rasterize an annular-sector-cropped square texture (`tex_size × tex_size`)
/// from a BGRA straight-alpha source image using exact polar SDF anti-aliasing
/// and `object-fit: cover` bilinear sampling.
fn rasterize_annular_wedge(
    src_bytes: &[u8],
    src_w: u32,
    src_h: u32,
    inner_r: f32,
    outer_r: f32,
    half_angle_deg: f32,
    tex_size: u32,
) -> (RgbaImage, f32, f32) {
    let (x_min, cx_local, w_box, h_box, diam) = wedge_local_box(inner_r, outer_r, half_angle_deg);
    let half_rad = half_angle_deg.to_radians();
    let y_half = h_box * 0.5;
    let world_per_px = diam / tex_size as f32;
    let half_tex = tex_size as f32 * 0.5;

    // Object-fit: cover mapping from normalized sector box [0..1]x[0..1] into source pixels.
    let src_wf = src_w.max(1) as f32;
    let src_hf = src_h.max(1) as f32;
    let box_aspect = w_box / h_box;
    let src_aspect = src_wf / src_hf;
    let (u_scale, v_scale, u_off, v_off) = if src_aspect > box_aspect {
        let s = box_aspect / src_aspect;
        (s, 1.0, (1.0 - s) * 0.5, 0.0)
    } else {
        let s = src_aspect / box_aspect;
        (1.0, s, 0.0, (1.0 - s) * 0.5)
    };

    let sample_bilinear = |u: f32, v: f32| -> [u8; 3] {
        let fx = (u * (src_wf - 1.0)).clamp(0.0, src_wf - 1.0);
        let fy = (v * (src_hf - 1.0)).clamp(0.0, src_hf - 1.0);
        let x0 = fx.floor() as usize;
        let y0 = fy.floor() as usize;
        let x1 = (x0 + 1).min(src_w as usize - 1);
        let y1 = (y0 + 1).min(src_h as usize - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let stride = src_w as usize * 4;
        let p00 = &src_bytes[y0 * stride + x0 * 4..][..4];
        let p10 = &src_bytes[y0 * stride + x1 * 4..][..4];
        let p01 = &src_bytes[y1 * stride + x0 * 4..][..4];
        let p11 = &src_bytes[y1 * stride + x1 * 4..][..4];
        let mut out = [0u8; 3];
        for c in 0..3 {
            let top = p00[c] as f32 + (p10[c] as f32 - p00[c] as f32) * tx;
            let bot = p01[c] as f32 + (p11[c] as f32 - p01[c] as f32) * tx;
            out[c] = (top + (bot - top) * ty).round().clamp(0.0, 255.0) as u8;
        }
        out
    };

    let mut out = RgbaImage::new(tex_size, tex_size);
    let max_idx = src_w as usize * src_h as usize * 4;
    if src_w == 0 || src_h == 0 || src_bytes.len() < max_idx {
        return (out, cx_local, diam);
    }

    for py in 0..tex_size {
        let ly = (py as f32 + 0.5 - half_tex) * world_per_px;
        for px in 0..tex_size {
            let lx = (px as f32 + 0.5 - half_tex) * world_per_px;
            let dx = cx_local + lx;
            let dy = ly;
            let r = dx.hypot(dy);
            let theta = dy.atan2(dx).abs();

            // Signed distance in texels (negative inside the curved annular wedge).
            let d_in = (inner_r - r) / world_per_px;
            let d_out = (r - outer_r) / world_per_px;
            let d_ang = (r * (theta - half_rad).sin()) / world_per_px;
            let sdf = d_in.max(d_out).max(d_ang);
            let cov = (0.5 - sdf).clamp(0.0, 1.0);
            if cov <= 0.002 {
                continue;
            }

            let u_box = ((dx - x_min) / w_box).clamp(0.0, 1.0);
            let v_box = ((dy + y_half) / h_box).clamp(0.0, 1.0);
            let u_src = u_off + u_box * u_scale;
            let v_src = v_off + v_box * v_scale;
            let bgr = sample_bilinear(u_src, v_src);
            let alpha = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
            out.put_pixel(px, py, image::Rgba([bgr[0], bgr[1], bgr[2], alpha]));
        }
    }

    (out, cx_local, diam)
}

fn build_wedge_cover_set(
    source: &RenderImage,
    geom: DiscGeometry,
) -> Option<WedgeCoverSet> {
    let bytes = source.as_bytes(0)?;
    let dims = source.size(0);
    let src_w = u32::from(dims.width);
    let src_h = u32::from(dims.height);
    if src_w == 0 || src_h == 0 {
        return None;
    }

    let normal_half_deg = ANGULAR_STEP_DEG * 0.5;
    let selected_half_deg = ANGULAR_STEP_DEG * 0.5 + SPREAD_MAX_DEG;
    let (normal_img, normal_cx_local, normal_diam) = rasterize_annular_wedge(
        bytes,
        src_w,
        src_h,
        geom.inner_radius,
        geom.radius,
        normal_half_deg,
        WEDGE_TEX_SIZE,
    );
    let (selected_img, selected_cx_local, selected_diam) = rasterize_annular_wedge(
        bytes,
        src_w,
        src_h,
        geom.inner_radius,
        geom.radius + geom.expand_px,
        selected_half_deg,
        WEDGE_TEX_SIZE,
    );

    Some(WedgeCoverSet {
        sig: geom.wedge_sig(),
        normal: Arc::new(RenderImage::new(smallvec![Frame::new(normal_img)])),
        normal_cx_local,
        normal_diam,
        selected: Arc::new(RenderImage::new(smallvec![Frame::new(selected_img)])),
        selected_cx_local,
        selected_diam,
    })
}

pub(crate) struct ImmersiveDiscQueue {
    open: bool,
    phase: Phase,
    travel: f32,
    expansion: f32,
    wheel_position: f32,
    selected_index: Option<usize>,
    requested_index: Option<usize>,
    wheel_debt: f32,
    hovered_row: Option<usize>,

    slide_tween: Option<Tween>,
    radial_tween: Option<Tween>,
    spin_tween: Option<Tween>,

    focus_handle: FocusHandle,
    covers: HashMap<u64, WedgeCoverSet>,
    cover_order: Vec<u64>,
    in_flight: HashSet<(u64, (u32, u32, u32))>,
    missing_covers: HashSet<u64>,
}

impl Focusable for ImmersiveDiscQueue {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ImmersiveDiscQueue {
    pub(crate) fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let queue = cx.global::<Models>().queue.clone();
            let detail_show_queue = cx.global::<Models>().detail_show_queue.clone();
            let playback_state = cx.global::<PlaybackInfo>().playback_state.clone();
            cx.observe(&queue, |this: &mut Self, _, cx| {
                this.on_queue_changed(cx);
            })
            .detach();
            cx.observe(&playback_state, |_: &mut Self, _, cx| {
                cx.notify();
            })
            .detach();
            cx.observe(&detail_show_queue, |_: &mut Self, _, cx| {
                cx.notify();
            })
            .detach();

            Self {
                open: false,
                phase: Phase::Closed,
                travel: 0.0,
                expansion: 0.0,
                wheel_position: 0.0,
                selected_index: None,
                requested_index: None,
                wheel_debt: 0.0,
                hovered_row: None,
                slide_tween: None,
                radial_tween: None,
                spin_tween: None,
                focus_handle: cx.focus_handle(),
                covers: HashMap::new(),
                cover_order: Vec::new(),
                in_flight: HashSet::new(),
                missing_covers: HashSet::new(),
            }
        })
    }

    pub(crate) fn is_presented(&self) -> bool {
        self.phase != Phase::Closed
    }

    pub(crate) fn sync_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.open == open {
            return;
        }
        self.open = open;
        if open && self.phase == Phase::Closed {
            let (count, current) = self.queue_counts(cx);
            let initial = if count == 0 {
                None
            } else {
                Some(current.unwrap_or(0).min(count - 1))
            };
            self.selected_index = initial;
            self.requested_index = initial;
            self.wheel_position = initial.unwrap_or(0) as f32;
            self.wheel_debt = 0.0;
            self.hovered_row = None;
        }
        self.advance(Instant::now(), cx);
        cx.notify();
    }

    fn queue_counts(&self, cx: &App) -> (usize, Option<usize>) {
        let queue = cx.global::<Models>().queue.read(cx);
        let len = queue.data.read_recovered().len();
        let active = *cx.global::<PlaybackInfo>().playback_state.read(cx) != PlaybackState::Stopped;
        let current = if active && queue.position < len {
            Some(queue.position)
        } else {
            None
        };
        (len, current)
    }

    fn on_queue_changed(&mut self, cx: &mut Context<Self>) {
        let (count, current) = self.queue_counts(cx);
        if count == 0 {
            self.selected_index = None;
            self.requested_index = None;
            self.wheel_position = 0.0;
        } else {
            if let Some(cur) = current
                && self.open
            {
                self.requested_index = Some(cur.min(count - 1));
            } else {
                self.requested_index = self
                    .requested_index
                    .or(current)
                    .map(|i| i.min(count - 1));
            }
            self.selected_index = self.selected_index.map(|i| i.min(count - 1));
            if self.wheel_position > (count - 1) as f32 {
                self.wheel_position = (count - 1) as f32;
            }
        }
        if self.is_presented() {
            self.advance(Instant::now(), cx);
        }
        cx.notify();
    }

    fn step_animations(&mut self, now: Instant, cx: &mut Context<Self>) -> bool {
        let reduced = reduced_motion_enabled(cx);
        if reduced {
            self.advance(now, cx);
            return false;
        }
        let mut animating = false;
        let mut finished = false;

        if let Some(tween) = self.slide_tween {
            let (val, running) = tween.sample(now);
            self.travel = val.clamp(0.0, 1.0);
            if running {
                animating = true;
            } else {
                self.slide_tween = None;
                finished = true;
            }
        }
        if let Some(tween) = self.radial_tween {
            let (val, running) = tween.sample(now);
            self.expansion = val.clamp(0.0, 1.0);
            if running {
                animating = true;
            } else {
                self.radial_tween = None;
                finished = true;
            }
        }
        if let Some(tween) = self.spin_tween {
            let (val, running) = tween.sample(now);
            self.wheel_position = val.max(0.0);
            if running {
                animating = true;
            } else {
                self.spin_tween = None;
                let (count, _) = self.queue_counts(cx);
                if count > 0 {
                    self.selected_index = Some(
                        (self.wheel_position.round() as isize).clamp(0, count as isize - 1) as usize,
                    );
                }
                finished = true;
            }
        }
        if finished {
            self.advance(now, cx);
            if self.slide_tween.is_some()
                || self.radial_tween.is_some()
                || self.spin_tween.is_some()
            {
                animating = true;
            }
        }
        animating
    }

    fn animate_slide(&mut self, target: f32, stage: Phase, now: Instant, cx: &App) {
        if self
            .slide_tween
            .is_some_and(|t| (t.to - target).abs() < 0.001)
        {
            return;
        }
        self.phase = stage;
        let bright = crate::ui::util::bright_motion_style(cx);
        let dur_base = if bright {
            if target >= 0.5 { 360.0 } else { 275.0 }
        } else if target >= 0.5 {
            640.0
        } else {
            480.0
        };
        let dur = (dur_base * (target - self.travel).abs()).max(80.0);
        self.slide_tween = Some(Tween {
            from: self.travel,
            to: target,
            started: now,
            duration_ms: dur,
            bezier: if bright { (0.32, 0.72, 0.0, 1.0) } else { (0.34, 0.78, 0.16, 1.0) },
        });
    }

    fn animate_expansion(&mut self, target: f32, stage: Phase, now: Instant, cx: &App) {
        if self
            .radial_tween
            .is_some_and(|t| (t.to - target).abs() < 0.001)
        {
            return;
        }
        self.phase = stage;
        let bright = crate::ui::util::bright_motion_style(cx);
        let dur_base = if bright {
            if target >= 0.5 { 160.0 } else { 100.0 }
        } else if target >= 0.5 {
            300.0
        } else {
            190.0
        };
        let dur = (dur_base * (target - self.expansion).abs()).max(50.0);
        self.radial_tween = Some(Tween {
            from: self.expansion,
            to: target,
            started: now,
            duration_ms: dur,
            bezier: if bright { (0.22, 1.0, 0.36, 1.0) } else { (0.28, 0.88, 0.24, 1.0) },
        });
    }

    fn advance(&mut self, now: Instant, cx: &App) {
        let (count, _) = self.queue_counts(cx);
        let reduced = reduced_motion_enabled(cx);
        if reduced {
            self.slide_tween = None;
            self.radial_tween = None;
            self.spin_tween = None;
            self.travel = if self.open { 1.0 } else { 0.0 };
            self.selected_index = if count == 0 {
                None
            } else {
                Some(self.requested_index.unwrap_or(0).min(count - 1))
            };
            self.wheel_position = self.selected_index.unwrap_or(0) as f32;
            self.expansion = if self.open && count > 0 { 1.0 } else { 0.0 };
            self.phase = if self.open {
                Phase::Idle
            } else {
                Phase::Closed
            };
            return;
        }

        if !self.open {
            self.spin_tween = None;
            self.slide_tween = None;
            if self.expansion > 0.001 {
                self.animate_expansion(0.0, Phase::Retract, now, cx);
                return;
            }
            if self.travel > 0.001 {
                self.animate_slide(0.0, Phase::Exit, now, cx);
                return;
            }
            self.phase = Phase::Closed;
            return;
        }

        if self.travel < 0.999 {
            self.radial_tween = None;
            self.spin_tween = None;
            if self.expansion > 0.001 {
                self.animate_expansion(0.0, Phase::Retract, now, cx);
                return;
            }
            self.animate_slide(1.0, Phase::Enter, now, cx);
            return;
        }

        let target_idx = if count == 0 {
            None
        } else {
            Some(self.requested_index.unwrap_or(0).min(count - 1))
        };
        let target_pos = target_idx.unwrap_or(0) as f32;
        if target_idx != self.selected_index || (self.wheel_position - target_pos).abs() > 0.001 {
            // Start spinning immediately on frame 0 while smoothly retracting
            // any expanded sector in parallel (zero pre-spin retract freeze).
            if self.expansion > 0.001 {
                self.animate_expansion(0.0, Phase::Rotate, now, cx);
            }
            if self
                .spin_tween
                .is_some_and(|t| (t.to - target_pos).abs() < 0.001)
            {
                self.phase = Phase::Rotate;
                return;
            }
            self.spin_tween = None;
            self.phase = Phase::Rotate;
            if (target_pos - self.wheel_position).abs() > 6.0 {
                self.wheel_position =
                    target_pos + if self.wheel_position > target_pos { 4.0 } else { -4.0 };
            }
            let dist = (target_pos - self.wheel_position).abs();
            let base_ms = (200.0 + dist * 32.0).min(360.0);
            let dur = motion_duration_ms(cx, base_ms as u64).max(70) as f32;
            self.spin_tween = Some(Tween {
                from: self.wheel_position,
                to: target_pos,
                started: now,
                duration_ms: dur,
                bezier: (0.22, 1.0, 0.36, 1.0),
            });
            return;
        }

        if self.expansion < 0.999 && count > 0 {
            self.animate_expansion(1.0, Phase::Expand, now, cx);
            return;
        }
        self.phase = Phase::Idle;
    }

    fn select_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let (count, _) = self.queue_counts(cx);
        if !self.open || count == 0 {
            return;
        }
        self.requested_index = Some(index.min(count - 1));
        self.advance(Instant::now(), cx);
        cx.notify();
    }

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        let (count, _) = self.queue_counts(cx);
        if !self.open || count == 0 {
            return;
        }
        let base = self.requested_index.unwrap_or(0) as isize;
        let next = (base + delta).clamp(0, count as isize - 1) as usize;
        self.select_index(next, cx);
    }

    fn handle_scroll_delta(&mut self, delta: ScrollDelta, cx: &mut Context<Self>) {
        let steps = disc_scroll_steps(delta, &mut self.wheel_debt);
        if steps != 0 {
            self.step(steps, cx);
        }
    }

    fn play_selection(&mut self, cx: &mut Context<Self>) {
        let Some(selected) = self.selected_index else {
            return;
        };
        if !self.open || !matches!(self.phase, Phase::Idle | Phase::Expand) {
            return;
        }
        let (_, current) = self.queue_counts(cx);
        if current == Some(selected) {
            cx.global::<PlaybackInterface>().toggle_play_pause();
        } else {
            cx.global::<PlaybackInterface>().jump(selected);
        }
        cx.notify();
    }

    fn close_requested(&self, cx: &mut Context<Self>) {
        let model = cx.global::<Models>().detail_show_queue.clone();
        model.write(cx, false);
    }

    fn ensure_covers_loaded(
        &mut self,
        rows: &[(usize, u64, ManagedImageKey)],
        geom: DiscGeometry,
        cx: &mut Context<Self>,
    ) {
        let sig = geom.wedge_sig();
        let pool = cx.global::<Pool>().0.clone();
        for (_, uid, key) in rows {
            if self.covers.get(uid).is_some_and(|c| c.sig == sig)
                || self.in_flight.contains(&(*uid, sig))
                || self.missing_covers.contains(uid)
            {
                continue;
            }
            let uid = *uid;
            let key = key.clone();
            let pool = pool.clone();
            self.in_flight.insert((uid, sig));
            cx.spawn(async move |weak, cx| {
                let wedge_set = meliora_core::RUNTIME
                    .spawn(async move {
                        let source = key
                            .retrieve(pool, 320, ImageCacheMode::None)
                            .await
                            .ok()
                            .flatten()?;
                        tokio::task::spawn_blocking(move || build_wedge_cover_set(&source, geom))
                            .await
                            .ok()
                            .flatten()
                    })
                    .await
                    .ok()
                    .flatten();
                let _ = weak.update(cx, |this, cx| {
                    this.in_flight.remove(&(uid, sig));
                    if let Some(set) = wedge_set {
                        this.covers.insert(uid, set);
                        this.cover_order.retain(|id| *id != uid);
                        this.cover_order.push(uid);
                        while this.cover_order.len() > MAX_COVER_CACHE {
                            let oldest = this.cover_order.remove(0);
                            this.covers.remove(&oldest);
                        }
                        cx.notify();
                    } else {
                        this.missing_covers.insert(uid);
                    }
                });
            })
            .detach();
        }
    }

    fn build_sectors(
        &self,
        geom: DiscGeometry,
        count: usize,
        visible_uids: &[(usize, u64)],
    ) -> Vec<SectorSnapshot> {
        if count == 0 {
            return Vec::new();
        }
        let selected_idx = self.selected_index.unwrap_or(0) as f32;
        let spread = self.expansion * SPREAD_MAX_DEG;
        let mut sectors = Vec::with_capacity(visible_uids.len());
        for &(row, uid) in visible_uids {
            let row_f = row as f32;
            let diff = row_f - selected_idx;
            let left_edge = (row_f - self.wheel_position - 0.5) * ANGULAR_STEP_DEG
                + if diff <= 0.0 { -spread } else { spread };
            let right_edge = (row_f - self.wheel_position + 0.5) * ANGULAR_STEP_DEG
                + if diff < 0.0 { -spread } else { spread };
            let selected = self.selected_index == Some(row);
            let emphasis = if selected { self.expansion } else { 0.0 };
            let outer_radius = geom.radius + if selected { self.expansion * geom.expand_px } else { 0.0 };
            let opacity = (1.0 - (row_f - self.wheel_position).abs() * 0.13).clamp(0.30, 1.0);
            sectors.push(SectorSnapshot {
                row,
                uid,
                selected,
                hovered: self.hovered_row == Some(row),
                emphasis,
                left_edge_deg: left_edge + geom.disc_tilt_deg,
                right_edge_deg: right_edge + geom.disc_tilt_deg,
                angle_deg: (left_edge + right_edge) * 0.5 + geom.disc_tilt_deg,
                inner_radius: geom.inner_radius * geom.disc_scale,
                outer_radius: outer_radius * geom.disc_scale,
                opacity,
                wedge_cover: self.covers.get(&uid).cloned(),
            });
        }
        sectors.sort_by_key(|s| u8::from(s.selected));
        sectors
    }

    fn hit_test_sector(
        geom: DiscGeometry,
        sectors: &[SectorSnapshot],
        pos: Point<Pixels>,
    ) -> Option<usize> {
        let dx = pos.x.as_f32() - geom.center_x;
        let dy = pos.y.as_f32() - geom.center_y;
        let dist = dx.hypot(dy);
        let angle_deg = dy.atan2(dx).to_degrees();
        for sector in sectors.iter().rev() {
            if dist >= sector.inner_radius
                && dist <= sector.outer_radius
                && angle_deg >= sector.left_edge_deg
                && angle_deg <= sector.right_edge_deg
            {
                return Some(sector.row);
            }
        }
        None
    }
}

fn annular_sector_path(
    cx: f32,
    cy: f32,
    inner_r: f32,
    outer_r: f32,
    start_deg: f32,
    end_deg: f32,
    segments: usize,
) -> Option<gpui::Path<Pixels>> {
    let mut builder = PathBuilder::fill();
    let steps = segments.max(4);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let rad = (start_deg + (end_deg - start_deg) * t).to_radians();
        let pt = point(px(cx + outer_r * rad.cos()), px(cy + outer_r * rad.sin()));
        if i == 0 {
            builder.move_to(pt);
        } else {
            builder.line_to(pt);
        }
    }
    for i in (0..=steps).rev() {
        let t = i as f32 / steps as f32;
        let rad = (start_deg + (end_deg - start_deg) * t).to_radians();
        let pt = point(px(cx + inner_r * rad.cos()), px(cy + inner_r * rad.sin()));
        builder.line_to(pt);
    }
    builder.close();
    builder.build().ok()
}

fn arc_ribbon_path(
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
    start_deg: f32,
    end_deg: f32,
    segments: usize,
) -> Option<gpui::Path<Pixels>> {
    let half = thickness * 0.5;
    annular_sector_path(
        cx,
        cy,
        (radius - half).max(1.0),
        radius + half,
        start_deg,
        end_deg,
        segments,
    )
}

fn radial_spoke_path(
    cx: f32,
    cy: f32,
    inner_r: f32,
    outer_r: f32,
    angle_deg: f32,
    half_width: f32,
) -> Option<gpui::Path<Pixels>> {
    let rad = angle_deg.to_radians();
    let (sn, cs) = rad.sin_cos();
    let nx = -sn * half_width;
    let ny = cs * half_width;
    let mut builder = PathBuilder::fill();
    builder.move_to(point(px(cx + inner_r * cs + nx), px(cy + inner_r * sn + ny)));
    builder.line_to(point(px(cx + outer_r * cs + nx), px(cy + outer_r * sn + ny)));
    builder.line_to(point(px(cx + outer_r * cs - nx), px(cy + outer_r * sn - ny)));
    builder.line_to(point(px(cx + inner_r * cs - nx), px(cy + inner_r * sn - ny)));
    builder.close();
    builder.build().ok()
}

impl Render for ImmersiveDiscQueue {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let animating = self.step_animations(now, cx);
        if animating {
            window.request_animation_frame();
        }
        if !self.is_presented() {
            return div().into_any_element();
        }

        if self.open && !self.focus_handle.is_focused(window) {
            self.focus_handle.focus(window, cx);
        }

        let vp = window.viewport_size();
        let w = vp.width.as_f32().max(1.0);
        let h = vp.height.as_f32().max(1.0);
        let geom = DiscGeometry::compute(w, h, self.travel);

        let zh = {
            let lang = &cx.global::<SettingsGlobal>().model.read(cx).interface.language;
            lang.is_empty() || lang.starts_with("zh")
        };
        let playback_state = *cx.global::<PlaybackInfo>().playback_state.read(cx);
        let playing = playback_state == PlaybackState::Playing;
        let (track_count, current_index) = self.queue_counts(cx);

        let middle = self.wheel_position.round() as isize;
        let first = (middle - WINDOW_HALF_SPAN).max(0) as usize;
        let last = if track_count == 0 {
            0
        } else {
            (middle + WINDOW_HALF_SPAN)
                .min(track_count as isize - 1)
                .max(0) as usize
        };

        let mut visible_rows: Vec<(usize, u64, ManagedImageKey)> = Vec::new();
        let mut visible_uids: Vec<(usize, u64)> = Vec::new();
        let mut selected_meta: Option<(SharedString, SharedString, SharedString, Option<i64>)> =
            None;

        let (visible_items, selected_item) = {
            let queue = cx.global::<Models>().queue.read(cx);
            let rows = queue.data.read_recovered();
            let mut items = Vec::new();
            if track_count > 0 && first <= last && last < rows.len() {
                for row in first..=last {
                    items.push((row, rows[row].clone()));
                }
            }
            let sel = self
                .selected_index
                .filter(|&i| i < rows.len())
                .map(|i| rows[i].clone());
            (items, sel)
        };

        for (row, item) in &visible_items {
            let uid = item.uid();
            visible_uids.push((*row, uid));
            let ui_entity = queue_metadata::queue_ui_data(cx, item);
            let ui_guard = ui_entity.read(cx);
            let img_key = item
                .get_db_id()
                .map(ManagedImageKey::Track)
                .or_else(|| {
                    #[cfg(feature = "online_sources")]
                    if let Some(ui) = ui_guard.as_ref()
                        && let Some(cover) = ManagedImageKey::queue_cover(ui, false)
                    {
                        return Some(cover);
                    }
                    None
                })
                .unwrap_or_else(|| ManagedImageKey::track_file(item.get_path()));
            visible_rows.push((*row, uid, img_key));
        }

        if let Some(item) = selected_item.as_ref() {
            let ui_entity = queue_metadata::queue_ui_data(cx, item);
            let ui_guard = ui_entity.read(cx);
            let (title, artist, duration) = if let Some(ui) = ui_guard.as_ref() {
                (
                    ui.name
                        .clone()
                        .unwrap_or_else(|| tr!("UNKNOWN_TRACK").into()),
                    ui.artist_name
                        .clone()
                        .unwrap_or_else(|| tr!("UNKNOWN_ARTIST").into()),
                    ui.duration.or_else(|| item.known_duration()),
                )
            } else {
                (
                    item.get_path()
                        .file_stem()
                        .map(|s| SharedString::from(s.to_string_lossy().into_owned()))
                        .unwrap_or_else(|| tr!("UNKNOWN_TRACK").into()),
                    tr!("UNKNOWN_ARTIST").into(),
                    item.known_duration(),
                )
            };
            let album: SharedString = item
                .get_db_album_id()
                .and_then(|aid| {
                    cx.global::<Models>()
                        .album_cache
                        .read(cx)
                        .get(&aid)
                        .map(|a| a.title.0.clone())
                })
                .unwrap_or_default();
            selected_meta = Some((title, artist, album, duration));
        }

        self.ensure_covers_loaded(&visible_rows, geom, cx);
        let sectors = self.build_sectors(geom, track_count, &visible_uids);
        let sectors_for_paint = sectors.clone();
        let sectors_for_hover = sectors.clone();
        let sectors_for_click = sectors;
        let travel = self.travel;
        let expansion = self.expansion;
        let disc_alpha = travel;

        let disc_canvas = canvas(
            |_, _, _| (),
            move |_bounds, _, window, _| {
                if disc_alpha <= 0.001 {
                    return;
                }
                let cx_f = geom.center_x;
                let cy_f = geom.center_y;
                let outer_disc_r = geom.radius * geom.disc_scale;
                let inner_disc_r = geom.inner_radius * geom.disc_scale;

                // 1. Giant vinyl disc base (`#ea151b21` + `#28ffffff` rim).
                let disc_bounds = Bounds::new(
                    point(px(cx_f - outer_disc_r), px(cy_f - outer_disc_r)),
                    size(px(outer_disc_r * 2.0), px(outer_disc_r * 2.0)),
                );
                window.paint_quad(quad(
                    disc_bounds,
                    Corners::all(px(outer_disc_r)),
                    Rgba::new(
                        0x15 as f32 / 255.0,
                        0x1b as f32 / 255.0,
                        0x21 as f32 / 255.0,
                        0.92 * disc_alpha,
                    ),
                    Edges::all(px(1.0)),
                    Rgba::new(1.0, 1.0, 1.0, 0.16 * disc_alpha),
                    BorderStyle::Solid,
                ));

                // 2. Annular cover wedges cropped pixel-perfectly to each curved sector.
                for sector in &sectors_for_paint {
                    let s_alpha = sector.opacity * disc_alpha;
                    if s_alpha <= 0.005 {
                        continue;
                    }
                    let wedge_path = annular_sector_path(
                        cx_f,
                        cy_f,
                        sector.inner_radius,
                        sector.outer_radius,
                        sector.left_edge_deg,
                        sector.right_edge_deg,
                        16,
                    );
                    // Fallback muted slate sector fill visible until cover decodes.
                    if let Some(ref wedge) = wedge_path {
                        window.paint_path(
                            wedge.clone(),
                            Rgba::new(
                                0x3b as f32 / 255.0,
                                0x45 as f32 / 255.0,
                                0x4f as f32 / 255.0,
                                0.88 * s_alpha,
                            ),
                        );
                    }

                    // Paint pre-cropped curved annular wedge texture rotated via GPU UV rotation!
                    if let Some(set) = sector.wedge_cover.as_ref() {
                        let angle_rad = sector.angle_deg.to_radians();
                        let use_expanded = sector.selected && sector.emphasis > 0.35;
                        let (tex, base_cx, base_diam) = if use_expanded {
                            (&set.selected, set.selected_cx_local, set.selected_diam)
                        } else {
                            (&set.normal, set.normal_cx_local, set.normal_diam)
                        };
                        let target_half_deg = (sector.right_edge_deg - sector.left_edge_deg) * 0.5;
                        let (_, target_cx_local, _, _, target_diam) = wedge_local_box(
                            sector.inner_radius,
                            sector.outer_radius,
                            target_half_deg,
                        );
                        let radial_cx = if base_cx > 1.0 {
                            target_cx_local
                        } else {
                            (sector.inner_radius + sector.outer_radius) * 0.5
                        };
                        let diam = if base_diam > 1.0 {
                            target_diam
                        } else {
                            (sector.outer_radius - sector.inner_radius).max(64.0)
                        };
                        let mid_x = cx_f + radial_cx * angle_rad.cos();
                        let mid_y = cy_f + radial_cx * angle_rad.sin();
                        let sq_bounds = Bounds::new(
                            point(px(mid_x - diam * 0.5), px(mid_y - diam * 0.5)),
                            size(px(diam), px(diam)),
                        );
                        let _ = window.paint_image_with_uv_rotation(
                            sq_bounds,
                            sq_bounds,
                            Corners::default(),
                            tex.clone(),
                            0,
                            false,
                            angle_rad,
                        );
                    }

                    // Curved annular dim overlay for distant/unselected sectors (zero rectangle bleed).
                    let dim = (1.0 - s_alpha).clamp(0.0, 0.85);
                    if dim > 0.01
                        && let Some(ref wedge) = wedge_path
                    {
                        window.paint_path(
                            wedge.clone(),
                            Rgba::new(0.04, 0.05, 0.08, dim * 0.74),
                        );
                    }

                    // Subtle wedge border (outer arc + two radial spoke edges).
                    let rim_alpha =
                        (0.10 + sector.emphasis * 0.25 + if sector.hovered { 0.18 } else { 0.0 })
                            * disc_alpha;
                    let rim_color = Rgba::new(1.0, 1.0, 1.0, rim_alpha);
                    if let Some(outer_rim) = arc_ribbon_path(
                        cx_f,
                        cy_f,
                        sector.outer_radius,
                        if sector.selected { 1.4 } else { 1.0 },
                        sector.left_edge_deg,
                        sector.right_edge_deg,
                        16,
                    ) {
                        window.paint_path(outer_rim, rim_color);
                    }
                    if let Some(left_spoke) = radial_spoke_path(
                        cx_f,
                        cy_f,
                        sector.inner_radius,
                        sector.outer_radius,
                        sector.left_edge_deg,
                        0.6,
                    ) {
                        window.paint_path(left_spoke, rim_color);
                    }
                    if let Some(right_spoke) = radial_spoke_path(
                        cx_f,
                        cy_f,
                        sector.inner_radius,
                        sector.outer_radius,
                        sector.right_edge_deg,
                        0.6,
                    ) {
                        window.paint_path(right_spoke, rim_color);
                    }

                    // Bright `#e4ffffff` 2px outer arc along the active expanded sector.
                    if sector.emphasis > 0.01
                        && let Some(glow_arc) = arc_ribbon_path(
                            cx_f,
                            cy_f,
                            sector.outer_radius + 0.8,
                            2.2,
                            sector.left_edge_deg,
                            sector.right_edge_deg,
                            18,
                        )
                    {
                        window.paint_path(
                            glow_arc,
                            Rgba::new(1.0, 1.0, 1.0, 0.90 * sector.emphasis * disc_alpha),
                        );
                    }
                }

                // 3. Inner vinyl center disc + 7 concentric vinyl grooves.
                let inner_bounds = Bounds::new(
                    point(px(cx_f - inner_disc_r), px(cy_f - inner_disc_r)),
                    size(px(inner_disc_r * 2.0), px(inner_disc_r * 2.0)),
                );
                window.paint_quad(quad(
                    inner_bounds,
                    Corners::all(px(inner_disc_r)),
                    Rgba::new(
                        0x15 as f32 / 255.0,
                        0x1b as f32 / 255.0,
                        0x21 as f32 / 255.0,
                        0.98 * disc_alpha,
                    ),
                    Edges::all(px(1.0)),
                    Rgba::new(1.0, 1.0, 1.0, 0.16 * disc_alpha),
                    BorderStyle::Solid,
                ));

                for i in 0..7 {
                    let ring_r =
                        (inner_disc_r - (20.0 + i as f32 * 19.0) * geom.disc_scale).max(8.0);
                    let ring_bounds = Bounds::new(
                        point(px(cx_f - ring_r), px(cy_f - ring_r)),
                        size(px(ring_r * 2.0), px(ring_r * 2.0)),
                    );
                    let ring_alpha = if i == 0 { 0.15 } else { 0.04 } * disc_alpha;
                    window.paint_quad(quad(
                        ring_bounds,
                        Corners::all(px(ring_r)),
                        Rgba::new(0.0, 0.0, 0.0, 0.0),
                        Edges::all(px(1.0)),
                        Rgba::new(1.0, 1.0, 1.0, ring_alpha),
                        BorderStyle::Solid,
                    ));
                }
            },
        )
        .absolute()
        .inset_0();

        let status_label: SharedString = if track_count == 0 {
            if zh { "播放列表为空" } else { "Queue is empty" }.into()
        } else if self.selected_index == current_index {
            if playing {
                if zh { "正在播放" } else { "NOW PLAYING" }
            } else if zh {
                "已暂停"
            } else {
                "PAUSED"
            }
            .into()
        } else {
            if zh { "队列选曲" } else { "QUEUE SELECTION" }.into()
        };

        let (title_text, artist_text, album_text, duration_text) = match selected_meta {
            Some((title, artist, album, dur)) => (
                title,
                artist,
                album,
                SharedString::from(format_duration_compact(dur.unwrap_or(0).max(0))),
            ),
            None => (
                SharedString::default(),
                SharedString::default(),
                SharedString::default(),
                SharedString::from("0:00"),
            ),
        };
        let is_selected_playing = self.selected_index == current_index && playing;
        let show_locate = current_index.is_some() && self.selected_index != current_index;
        let title_px = (w * 0.034).clamp(28.0, 52.0);
        let info_opacity = if track_count > 0 {
            expansion * travel
        } else {
            travel
        };
        let info_x = w * 0.51 + (1.0 - expansion) * 18.0;
        let info_w = (w * 0.42).max(200.0);
        let selected_display_idx = self.selected_index.map_or(0, |i| i + 1);

        div()
            .id("immersive-disc-queue")
            .track_focus(&self.focus_handle)
            .absolute()
            .inset_0()
            .overflow_hidden()
            .occlude()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                match ev.keystroke.key.as_str() {
                    "escape" => {
                        this.close_requested(cx);
                        cx.stop_propagation();
                    }
                    "down" | "right" => {
                        this.step(1, cx);
                        cx.stop_propagation();
                    }
                    "up" | "left" => {
                        this.step(-1, cx);
                        cx.stop_propagation();
                    }
                    "enter" | "space" => {
                        this.play_selection(cx);
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, _, cx| {
                this.handle_scroll_delta(ev.delta, cx);
                cx.stop_propagation();
            }))
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                let hit = Self::hit_test_sector(geom, &sectors_for_hover, ev.position);
                if this.hovered_row != hit {
                    this.hovered_row = hit;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if let Some(hit_row) =
                        Self::hit_test_sector(geom, &sectors_for_click, ev.position)
                    {
                        if this.selected_index == Some(hit_row)
                            && matches!(this.phase, Phase::Idle | Phase::Expand)
                        {
                            this.play_selection(cx);
                        } else {
                            this.select_index(hit_row, cx);
                        }
                    } else {
                        let dx = ev.position.x.as_f32() - geom.center_x;
                        let dy = ev.position.y.as_f32() - geom.center_y;
                        let inside_disc = dx.hypot(dy) <= geom.radius * geom.disc_scale;
                        if !inside_disc {
                            this.close_requested(cx);
                        }
                    }
                }),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(rgb(0x080a10))
                    .opacity(travel * 0.90),
            )
            .child(disc_canvas)
            .child(
                div()
                    .absolute()
                    .left(px(32.0))
                    .top(px(36.0))
                    .opacity(travel)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(19.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xe9edf0))
                            .child(if zh { "播放列表" } else { "Queue" }),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgba(0xffffff88))
                            .child(if zh {
                                format!("{track_count} 首歌曲")
                            } else {
                                format!("{track_count} tracks")
                            }),
                    ),
            )
            .child(
                div()
                    .id("disc-queue-information")
                    .absolute()
                    .left(px(info_x))
                    .top_0()
                    .bottom_0()
                    .w(px(info_w))
                    .opacity(info_opacity)
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(20.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(0xa7b3be))
                            .child(status_label),
                    )
                    .when(!title_text.is_empty(), |d| {
                        d.child(
                            div()
                                .w_full()
                                .text_size(px(title_px))
                                .line_height(relative(1.18))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf5f6f8))
                                .overflow_hidden()
                                .child(title_text),
                        )
                    })
                    .when(!artist_text.is_empty() || !album_text.is_empty(), |d| {
                        d.child(
                            div()
                                .w_full()
                                .flex()
                                .flex_col()
                                .gap(px(9.0))
                                .when(!artist_text.is_empty(), |col| {
                                    col.child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .text_size(px(19.0))
                                            .text_color(rgb(0xd6dce3))
                                            .child(artist_text),
                                    )
                                })
                                .when(!album_text.is_empty(), |col| {
                                    col.child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .text_size(px(14.0))
                                            .text_color(rgb(0x85929f))
                                            .child(album_text),
                                    )
                                }),
                        )
                    })
                    .when(track_count > 0, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(18.0))
                                .child(
                                    div()
                                        .id("disc-queue-play")
                                        .size(px(60.0))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(rgba(0x00_00_00_00))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| meliora_ui_core::glass::droplet_hover(s, true))
                                        .active(|s| meliora_ui_core::glass::droplet_active(s, true))
                                        .tooltip(build_tooltip(if zh {
                                            "播放／暂停"
                                        } else {
                                            "Play / Pause"
                                        }))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.play_selection(cx);
                                        }))
                                        .child(
                                            icon(if is_selected_playing {
                                                LISTENFREE_PAUSE
                                            } else {
                                                LISTENFREE_PLAY
                                            })
                                            .size(px(30.0))
                                            .text_color(rgb(0xffffff)),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .text_color(rgb(0xd1d7de))
                                                .child(format!(
                                                    "{selected_display_idx} / {track_count}"
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(rgb(0x75838f))
                                                .child(duration_text),
                                        ),
                                ),
                        )
                    })
                    .when(show_locate, |d| {
                        let target_current = current_index.unwrap_or(0);
                        d.child(
                            div()
                                .id("disc-queue-locate-current")
                                .cursor_pointer()
                                .text_size(px(13.0))
                                .text_color(rgb(0xa2b2c2))
                                .hover(|s| s.text_color(rgb(0xffffff)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.select_index(target_current, cx);
                                }))
                                .child(if zh {
                                    "回到正在播放"
                                } else {
                                    "Back to now playing"
                                }),
                        )
                    }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(w * 0.51))
                    .bottom(px(30.0))
                    .opacity(travel * 0.65)
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        icon("!bundled:icons/listenfree-queue.svg")
                            .size(px(16.0))
                            .text_color(rgb(0xc4d0db)),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgb(0xc4d0db))
                            .child(if zh {
                                "滚轮浏览 · 点击封面选曲"
                            } else {
                                "Scroll to browse · Click cover to select"
                            }),
                    ),
            )
            .child(
                div()
                    .id("disc-queue-close")
                    .absolute()
                    .right(px(28.0))
                    .top(px(28.0))
                    .size(px(38.0))
                    .rounded_full()
                    .border_1()
                    .border_color(rgba(0x00_00_00_00))
                    .opacity(travel)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| meliora_ui_core::glass::droplet_hover(s, true))
                    .active(|s| meliora_ui_core::glass::droplet_active(s, true))
                    .tooltip(build_tooltip(if zh {
                        "返回沉浸"
                    } else {
                        "Back to Immersive"
                    }))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.close_requested(cx);
                    }))
                    .child(icon(CROSS).size(px(18.0)).text_color(rgb(0xeef2f6))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disc_geometry_scales_cleanly_across_viewports() {
        for (w, h) in [(900.0, 600.0), (1280.0, 800.0), (1920.0, 1080.0)] {
            let g = DiscGeometry::compute(w, h, 1.0);
            assert!(g.radius > g.inner_radius);
            assert!(g.inner_radius > 100.0);
            assert!((g.center_x + g.radius - g.disc_edge).abs() < 0.01);
        }
    }

    #[test]
    fn annular_wedge_crop_masks_outside_transparent_and_keeps_center_opaque() {
        let src = vec![200u8; 64 * 64 * 4];
        let (out, _cx, _diam) = rasterize_annular_wedge(&src, 64, 64, 560.0, 800.0, 5.5, 128);
        // Texture corners lie outside the curved sector and must stay transparent.
        assert_eq!(out.get_pixel(0, 0).0[3], 0);
        assert_eq!(out.get_pixel(127, 0).0[3], 0);
        assert_eq!(out.get_pixel(0, 127).0[3], 0);
        assert_eq!(out.get_pixel(127, 127).0[3], 0);
        // Sector center must be fully opaque and sample the source color.
        let center = out.get_pixel(64, 64).0;
        assert_eq!(center[3], 255);
        assert_eq!(center[0], 200);
    }

    #[test]
    fn discrete_wheel_notch_steps_strictly_one_track() {
        let mut debt = 0.0;
        // Standard Windows mouse wheel sends +/-3.0 lines per detent; each detent must step strictly 1 track.
        assert_eq!(disc_scroll_steps(ScrollDelta::Lines(point(0.0, -3.0)), &mut debt), 1);
        assert_eq!(debt, 0.0);
        assert_eq!(disc_scroll_steps(ScrollDelta::Lines(point(0.0, -3.0)), &mut debt), 1);
        assert_eq!(disc_scroll_steps(ScrollDelta::Lines(point(0.0, 3.0)), &mut debt), -1);
        // Continuous touchpad pixels accumulate smoothly using DISC_PIXEL_STEP_PX.
        assert_eq!(disc_scroll_steps(ScrollDelta::Pixels(point(px(0.0), px(-30.0))), &mut debt), 0);
        assert_eq!(disc_scroll_steps(ScrollDelta::Pixels(point(px(0.0), px(-30.0))), &mut debt), 1);
        // Discrete line event clears leftover touchpad debt cleanly.
        assert_eq!(disc_scroll_steps(ScrollDelta::Lines(point(0.0, 1.0)), &mut debt), -1);
        assert_eq!(debt, 0.0);
    }
}
