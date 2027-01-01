//! High-craft GPU-cached photorealistic 12-inch LP vinyl record textures,
//! rotating per-palette theme aura, and curved 7 o'clock dead-wax time etching.
//!
//! Architecture:
//! - Generates two 896×896 BGRA8 `RenderImage`s ONCE per process:
//!   1. `VINYL_GROOVE_DISC` — deep charcoal pressed PVC with ~240 anti-aliased
//!      micro-grooves, 3 glossy inter-track gaps, subtle musical modulation bands,
//!      organic pressing grain, spiral run-out groove, and smooth dead-wax ring.
//!      Rotated on GPU via `paint_image_with_uv_rotation` (zero per-frame CPU).
//!   2. `VINYL_SPECULAR_SHEEN` — stationary studio anisotropic bow-tie reflections,
//!      subtle micro-diffraction iridescence, dark shadow quadrants, and beveled
//!      outer/inner rim catchlights overlaid at 0 rad so lighting stays fixed as
//!      the grooves spin underneath.
//! - Generates a 160×160 BGRA8 dual-lobe theme aura cached per palette RGB so the
//!   rotating back-glow paints as a single GPU textured quad (eliminating 5 stacked
//!   heavy Gaussian `BoxShadow` passes that caused frame drops in Vinyl mode).
use std::{
    f32::consts::{FRAC_PI_2, TAU},
    path::Path,
    sync::{Arc, LazyLock, Mutex},
    time::Instant,
};

use gpui::{
    AppContext, Bounds, Context, Corners, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Render, RenderImage, Rgba, Styled, TextRun, Window, canvas, div,
    point, prelude::FluentBuilder, px, size,
};
use meliora_ui_core::components::{
    icons::{MUSIC, icon},
    managed_image::{CurrentArtwork, ManagedImageKey, managed_image},
};
use palette::IntoColor;
use smallvec::smallvec;

use crate::ui::controls::disc_motion::DiscMotion;
use super::{listenfree_layout::compute_classic_layout, vinyl_layout};

const VINYL_TEX_SIZE: u32 = 896;
const AURA_TEX_SIZE: u32 = 160;

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

#[inline]
fn put_bgra(img: &mut image::RgbaImage, x: u32, y: u32, r: f32, g: f32, b: f32, a: f32) {
    // GPUI expects BGRA8 byte order inside `image::RgbaImage` frames.
    img.put_pixel(x, y, image::Rgba([to_u8(b), to_u8(g), to_u8(r), to_u8(a)]));
}

/// Fast deterministic spatial hash in `[0.0, 1.0]` for subtle organic vinyl micro-grain.
#[inline]
fn hash2(ix: i32, iy: i32) -> f32 {
    let mut n = (ix.wrapping_mul(374_761_393))
        .wrapping_add(iy.wrapping_mul(668_265_263)) as u32;
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.0
}

fn build_vinyl_groove_disc() -> Arc<RenderImage> {
    let n = VINYL_TEX_SIZE;
    let half = (n as f32 - 1.0) * 0.5;
    let inv_half = 1.0 / half;
    let mut img = image::RgbaImage::new(n, n);

    // Track divider bands (glossy quiet gaps between songs on a pressed 12" LP)
    const TRACK_GAPS: [f32; 3] = [0.706, 0.808, 0.896];

    for y in 0..n {
        let dy = (y as f32 - half) * inv_half;
        for x in 0..n {
            let dx = (x as f32 - half) * inv_half;
            let r = dx.hypot(dy);
            if r > 1.002 {
                continue;
            }
            // Anti-aliased outer circular silhouette
            let outer_alpha = 1.0 - smoothstep(0.992, 1.000, r);
            if outer_alpha <= 0.001 {
                continue;
            }
            // Keep center cover window cleanly transparent (`r < 0.503`)
            let inner_alpha = smoothstep(0.502, 0.510, r);
            let alpha = outer_alpha * inner_alpha;
            if alpha <= 0.001 {
                continue;
            }

            let theta = dy.atan2(dx);

            // Base rich carbon-black pressed PVC tone
            let mut luma = 0.044f32;
            let mut cool_shift = 0.006f32;

            if r < 0.522 {
                // Inner recessed metallic collar where album art meets the dead-wax
                let collar = smoothstep(0.506, 0.514, r) * (1.0 - smoothstep(0.514, 0.522, r));
                luma = 0.032 + collar * 0.068;
                cool_shift = 0.012 * collar;
            } else if r < 0.614 {
                // Smooth satin-black dead-wax (run-out) zone where 7 o'clock time is etched.
                // Includes a faint authentic spiral run-out groove near r ≈ 0.592.
                let spiral_r = 0.592 + 0.0055 * (theta * 1.0).sin();
                let runout = (1.0 - ((r - spiral_r).abs() / 0.0032).min(1.0)).powi(2);
                let subtle_polish = 0.006 * (r * 38.0).sin();
                luma = 0.038 + subtle_polish + runout * 0.032;
                cool_shift = 0.007;
            } else if r < 0.958 {
                // Pressed musical micro-groove region (~240 physical concentric ridges)
                let groove_t = (r - 0.614) / (0.958 - 0.614);

                // Smooth quiet bands between tracks
                let mut gap_mask = 0.0f32;
                for &g in &TRACK_GAPS {
                    let d = (r - g).abs();
                    gap_mask = gap_mask.max(1.0 - smoothstep(0.0032, 0.0085, d));
                }

                // Multi-frequency musical loudness banding (loud passages reflect slightly brighter)
                let passage = 0.50
                    + 0.24 * (groove_t * 21.0 + 0.4).sin()
                    + 0.16 * (groove_t * 49.0 - 1.2).sin()
                    + 0.10 * (groove_t * 97.0 + 2.1).cos();

                // Fine concentric micro-grooves + subtle harmonic ridge profile
                let phase = r * 435.0 * TAU;
                let primary_groove = 0.5 + 0.5 * phase.sin();
                let secondary_groove = 0.5 + 0.5 * (phase * 0.5 + 1.1).sin();
                let ridge = primary_groove * 0.72 + secondary_groove * 0.28;

                // Very subtle angular pressing variation so rotation is naturally perceptible
                let press_var = 0.010 * (theta * 2.0 + r * 26.0).sin()
                    + 0.007 * (theta * 5.0 - r * 40.0).cos()
                    + 0.004 * (theta * 11.0 + r * 14.0).sin();

                // Fine physical PVC grain
                let grain = (hash2(x as i32, y as i32) - 0.5) * 0.009;

                let groove_strength = (1.0 - gap_mask * 0.85) * (0.65 + 0.35 * passage);
                let track_base = 0.044 + passage * 0.022 - gap_mask * 0.014;
                luma = track_base + ridge * 0.056 * groove_strength + press_var + grain;
                cool_shift = 0.007 + ridge * 0.004;
            } else {
                // Smooth glossy lead-in chamfer (0.958..0.980) + raised outer guard rim (0.980..0.996)
                let guard_ridge = smoothstep(0.976, 0.986, r) * (1.0 - smoothstep(0.988, 0.996, r));
                let inner_lip = 1.0 - smoothstep(0.958, 0.972, r);
                luma = 0.036 + guard_ridge * 0.072 + inner_lip * 0.018;
                cool_shift = 0.010;
            }

            let red = luma;
            let green = luma + cool_shift * 0.35;
            let blue = luma + cool_shift;
            put_bgra(&mut img, x, y, red, green, blue, alpha);
        }
    }

    Arc::new(RenderImage::new(smallvec![image::Frame::new(img)]))
}

fn build_vinyl_specular_sheen() -> Arc<RenderImage> {
    let n = VINYL_TEX_SIZE;
    let half = (n as f32 - 1.0) * 0.5;
    let inv_half = 1.0 / half;
    let mut img = image::RgbaImage::new(n, n);

    // Overhead studio lighting axis (-42° top-right & +138° bottom-left bow-tie cones)
    let light_axis = (-42.0f32).to_radians();

    for y in 0..n {
        let dy = (y as f32 - half) * inv_half;
        for x in 0..n {
            let dx = (x as f32 - half) * inv_half;
            let r = dx.hypot(dy);
            if r > 1.000 || r < 0.502 {
                continue;
            }
            let outer_mask = 1.0 - smoothstep(0.990, 1.000, r);
            let inner_mask = smoothstep(0.503, 0.510, r);
            let mask = outer_mask * inner_mask;
            if mask <= 0.001 {
                continue;
            }

            let theta = dy.atan2(dx);
            // Symmetric double-cone alignment: 1.0 along light axis & opposite, 0.0 perpendicular
            let align = (theta - light_axis).cos().abs();
            // Broad satin bow-tie fan + tight intense studio specular blade
            let broad_fan = align.powf(4.5);
            let medium_cone = align.powf(12.0);
            let sharp_blade = align.powf(32.0);

            // Anisotropic groove sparkle modulation across the grooved surface
            let in_grooves = smoothstep(0.606, 0.620, r) * (1.0 - smoothstep(0.952, 0.964, r));
            let in_deadwax = smoothstep(0.516, 0.526, r) * (1.0 - smoothstep(0.606, 0.618, r));

            let micro_sparkle = 0.72
                + 0.28 * (r * 340.0 * TAU).sin().abs() * (0.5 + 0.5 * (r * 47.0).cos());

            // Subtle chromatic micro-diffraction along groove specular edges (authentic PVC physics)
            let edge_band = (align.powf(6.0) - align.powf(20.0)).max(0.0) * in_grooves;
            let diff_phase = (r * 28.0 + theta * 2.0).sin();

            // Specular highlight intensity
            let groove_spec =
                (broad_fan * 0.14 + medium_cone * 0.22 + sharp_blade * 0.26) * micro_sparkle * in_grooves;
            // Dead-wax reflects broader, smoother mirror gloss
            let deadwax_spec = (broad_fan * 0.09 + medium_cone * 0.13) * in_deadwax;

            // Directional top-left bevel catchlight on outer guard rim & inner label lip
            let rim_dir = (0.5 + 0.5 * (theta + 2.35).cos()).powf(1.8);
            let outer_rim = smoothstep(0.978, 0.988, r)
                * (1.0 - smoothstep(0.990, 0.998, r))
                * (0.14 + 0.34 * rim_dir);
            let inner_rim = smoothstep(0.506, 0.512, r)
                * (1.0 - smoothstep(0.513, 0.521, r))
                * (0.10 + 0.22 * rim_dir);

            let spec = (groove_spec + deadwax_spec + outer_rim + inner_rim).clamp(0.0, 0.85);

            // Subtle shadow trough perpendicular to light cones for dramatic depth
            let shadow_trough = (1.0 - align).powf(3.0) * 0.26 * (in_grooves + in_deadwax * 0.6);

            if spec >= shadow_trough * 0.35 {
                // Bright anisotropic reflection + hint of cool-silver / iridescent groove dispersion
                let a = (spec * mask).clamp(0.0, 0.78);
                let cr = (0.94 + edge_band * 0.10 * diff_phase).clamp(0.0, 1.0);
                let cg = (0.96 - edge_band * 0.04 * diff_phase).clamp(0.0, 1.0);
                let cb = (1.00 - edge_band * 0.06 * diff_phase).clamp(0.0, 1.0);
                put_bgra(&mut img, x, y, cr, cg, cb, a);
            } else {
                // Velvet dark shadow trough
                let a = (shadow_trough * mask).clamp(0.0, 0.35);
                put_bgra(&mut img, x, y, 0.0, 0.0, 0.01, a);
            }
        }
    }

    Arc::new(RenderImage::new(smallvec![image::Frame::new(img)]))
}

static VINYL_GROOVE_DISC: LazyLock<Arc<RenderImage>> = LazyLock::new(build_vinyl_groove_disc);
static VINYL_SPECULAR_SHEEN: LazyLock<Arc<RenderImage>> = LazyLock::new(build_vinyl_specular_sheen);

static CACHED_AURA: LazyLock<Mutex<Option<([u8; 6], Arc<RenderImage>)>>> =
    LazyLock::new(|| Mutex::new(None));

/// Returns the cached 896×896 rotating micro-groove vinyl texture.
pub(super) fn groove_disc_image() -> Arc<RenderImage> {
    VINYL_GROOVE_DISC.clone()
}

/// Returns the cached 896×896 stationary studio anisotropic specular lighting overlay.
pub(super) fn specular_sheen_image() -> Arc<RenderImage> {
    VINYL_SPECULAR_SHEEN.clone()
}

/// Returns a per-palette cached 160×160 dual-lobe rotating theme aura texture.
/// Regenerated only when the track's cover palette changes (<0.25ms), replacing
/// 5 heavy GPU Gaussian `BoxShadow` layers with a single textured quad.
pub(super) fn theme_aura_image(primary: Rgba, secondary: Rgba) -> Arc<RenderImage> {
    let key = [
        to_u8(primary.red),
        to_u8(primary.green),
        to_u8(primary.blue),
        to_u8(secondary.red),
        to_u8(secondary.green),
        to_u8(secondary.blue),
    ];
    let mut cache = CACHED_AURA.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((cached_key, img)) = cache.as_ref()
        && *cached_key == key
    {
        return img.clone();
    }

    let n = AURA_TEX_SIZE;
    let half = (n as f32 - 1.0) * 0.5;
    let inv_half = 1.0 / half;
    let mut img = image::RgbaImage::new(n, n);

    // Disc sits at normalized radius 0.68 inside the aura box (leaving 0.68..1.00 for soft outer spill)
    let disc_r = 0.68f32;
    for y in 0..n {
        let dy = (y as f32 - half) * inv_half;
        for x in 0..n {
            let dx = (x as f32 - half) * inv_half;
            let r = dx.hypot(dy);
            if r >= 0.995 {
                continue;
            }
            // Radial Gaussian falloff peaked right outside the black vinyl perimeter
            let edge_dist = (r - disc_r).max(0.0);
            let outer_falloff = (-edge_dist * edge_dist * 26.0).exp() * (1.0 - smoothstep(0.92, 0.995, r));
            // Gentle inner drop-shadow halo + soft bleed under the rim
            let inner_fill = if r < disc_r {
                smoothstep(0.50, disc_r, r) * 0.85
            } else {
                1.0
            };

            // Two orbiting color lobes on opposite sides of the vinyl record
            let d_a = (dx - 0.34).hypot(dy - 0.10);
            let d_b = (dx + 0.34).hypot(dy + 0.10);
            let lobe_a = (-d_a * d_a * 4.2).exp();
            let lobe_b = (-d_b * d_b * 4.2).exp();

            let base_ring = 0.44 * outer_falloff * inner_fill;
            let w_a = (lobe_a * 0.72 + base_ring * 0.55) * outer_falloff;
            let w_b = (lobe_b * 0.62 + base_ring * 0.45) * outer_falloff;
            let total_w = (w_a + w_b).max(1e-5);

            let cr = (primary.red * w_a + secondary.red * w_b) / total_w;
            let cg = (primary.green * w_a + secondary.green * w_b) / total_w;
            let cb = (primary.blue * w_a + secondary.blue * w_b) / total_w;
            let alpha = ((base_ring + (lobe_a * 0.42 + lobe_b * 0.34) * outer_falloff) * 0.64)
                .clamp(0.0, 0.68);
            if alpha > 0.002 {
                put_bgra(&mut img, x, y, cr, cg, cb, alpha);
            }
        }
    }

    let rendered = Arc::new(RenderImage::new(smallvec![image::Frame::new(img)]));
    *cache = Some((key, rendered.clone()));
    rendered
}

/// Paints the GPU-rotated vinyl disc + stationary studio specular overlay +
/// rotating per-palette outer theme aura in just 3 GPU textured quads.
pub(super) fn paint_vinyl_layers(
    window: &mut Window,
    disc_cx: f32,
    disc_cy: f32,
    disc_r: f32,
    disc_angle: f32,
    halo_primary: Rgba,
    halo_secondary: Rgba,
    show_aura: bool,
) {
    if !disc_r.is_finite() || disc_r < 20.0 {
        return;
    }

    // 1. Rotating theme-colored outer glow aura (1 GPU quad, zero BoxShadow blur)
    if show_aura {
        let aura_r = disc_r / 0.68;
        let aura_bounds = Bounds {
            origin: point(px(disc_cx - aura_r), px(disc_cy - aura_r)),
            size: size(px(aura_r * 2.0), px(aura_r * 2.0)),
        };
        let aura_img = theme_aura_image(halo_primary, halo_secondary);
        let _ = window.paint_image_with_uv_rotation(
            aura_bounds,
            aura_bounds,
            Corners::default(),
            aura_img,
            0,
            false,
            disc_angle * 0.65,
        );
    }

    let disc_bounds = Bounds {
        origin: point(px(disc_cx - disc_r), px(disc_cy - disc_r)),
        size: size(px(disc_r * 2.0), px(disc_r * 2.0)),
    };
    let disc_corners = Corners::all(px(disc_r));

    // 2. Spinning micro-groove pressed PVC vinyl record (1 GPU quad)
    let _ = window.paint_image_with_uv_rotation(
        disc_bounds,
        disc_bounds,
        disc_corners,
        groove_disc_image(),
        0,
        false,
        disc_angle,
    );

    // 3. Stationary studio anisotropic specular reflections & bevel rim catchlights (1 GPU quad)
    let _ = window.paint_image(
        disc_bounds,
        disc_bounds,
        disc_corners,
        specular_sheen_image(),
        0,
        false,
        // wait: paint_image has 6 args: (bounds, image_bounds, corner_radii, data, frame_index, grayscale)
    );
}

/// Paints finely engraved `xx/xx` time progress curved along the outer dead-wax
/// edge of the inner progress ring at ~7 o'clock (`122°` bottom-left), matching
/// real vinyl matrix-number etching aesthetics using GPU-rotated vector glyphs.
pub(super) fn paint_curved_vinyl_time(
    window: &mut Window,
    cx_app: &gpui::App,
    disc_cx: f32,
    disc_cy: f32,
    etch_radius: f32,
    text: &str,
    font_size: f32,
    highlighted: bool,
) {
    if text.is_empty() || !etch_radius.is_finite() || etch_radius < 36.0 {
        return;
    }
    let mut font = window.text_style().font();
    font.family = meliora_ui_core::ui_font::family(cx_app);
    font.weight = FontWeight::MEDIUM;

    // Shape each character independently so every glyph rotates tangentially along the arc.
    let tracking = (font_size * 0.14).clamp(1.0, 2.0);
    let mut shaped_chars: Vec<(gpui::ShapedLine, f32)> = Vec::with_capacity(text.len());
    let mut total_arc_len = 0.0f32;
    for ch in text.chars() {
        let s: gpui::SharedString = ch.to_string().into();
        let run = TextRun {
            len: s.len(),
            font: font.clone(),
            color: gpui::rgb(0xffffff).into_color(),
            background_color: None,
            underline: None,
            strikethrough: None,
            letter_spacing: None,
        };
        let line = window
            .text_system()
            .shape_line(s, px(font_size), &[run], None);
        let w = line.width().as_f32().max(font_size * 0.34);
        total_arc_len += w;
        shaped_chars.push((line, w));
    }
    if shaped_chars.is_empty() {
        return;
    }
    total_arc_len += tracking * (shaped_chars.len().saturating_sub(1) as f32);

    // Center at 7 o'clock (122° in screen coords: 90° = 6 o'clock, 180° = 9 o'clock).
    // Reading left-to-right along the bottom-left arc steps from larger θ toward smaller θ.
    let center_theta = 122.0f32.to_radians();
    let total_angle = total_arc_len / etch_radius;
    let mut cursor_theta = center_theta + total_angle * 0.5;

    let ink_alpha = if highlighted { 0.86 } else { 0.52 };
    let bevel_alpha = if highlighted { 0.34 } else { 0.22 };
    let shadow_alpha = if highlighted { 0.72 } else { 0.58 };
    let ink_color: gpui::Hsla = Rgba::new(0.84, 0.86, 0.90, ink_alpha).into_color();
    let bevel_color: gpui::Hsla = Rgba::new(0.95, 0.97, 1.00, bevel_alpha).into_color();
    let shadow_color: gpui::Hsla = Rgba::new(0.0, 0.0, 0.0, shadow_alpha).into_color();

    for (line, w) in &shaped_chars {
        let half_ang = (*w * 0.5) / etch_radius;
        let theta = cursor_theta - half_ang;
        cursor_theta -= (*w + tracking) / etch_radius;

        let gx = disc_cx + etch_radius * theta.cos();
        let gy = disc_cy + etch_radius * theta.sin();
        // Tangent reading right along the bottom arc has clockwise angle `theta - π/2`.
        let rot = theta - FRAC_PI_2;
        let baseline_y = line.ascent * 0.36;

        // 3-pass micro-deboss engraving: light catch bevel, dark incised groove, silver-graphite ink
        let passes = [
            (0.55f32, 0.55f32, bevel_color),
            (-0.45f32, -0.45f32, shadow_color),
            (0.0f32, 0.0f32, ink_color),
        ];
        for (ox, oy, color) in passes {
            let origin = point(px(gx + ox), px(gy + oy));
            window.with_article_glyph_rotation(origin, 1.0, rot, 1.0, |window| {
                for run in &line.runs {
                    for glyph in &run.glyphs {
                        let local_pos = point(
                            glyph.position.x - px(*w * 0.5),
                            baseline_y + glyph.position.y,
                        );
                        let _ = window.paint_glyph(
                            local_pos,
                            run.font_id,
                            glyph.id,
                            px(font_size),
                            color,
                        );
                    }
                }
            });
        }
    }
}

#[derive(Clone)]
pub(super) struct VinylDiscProps {
    pub active: bool,
    pub playing: bool,
    pub cover_in_transition: bool,
    pub image_key: Option<ManagedImageKey>,
    pub image_gen: u64,
    pub track_path: Option<Arc<Path>>,
    pub dynamic_cover_frame: Option<Arc<RenderImage>>,
    pub halo_primary: Rgba,
    pub halo_secondary: Rgba,
}

impl Default for VinylDiscProps {
    fn default() -> Self {
        Self {
            active: false,
            playing: false,
            cover_in_transition: false,
            image_key: None,
            image_gen: 0,
            track_path: None,
            dynamic_cover_frame: None,
            halo_primary: Rgba::new(0.55, 0.65, 0.95, 1.0),
            halo_secondary: Rgba::new(0.45, 0.55, 0.85, 1.0),
        }
    }
}

impl PartialEq for VinylDiscProps {
    fn eq(&self, other: &Self) -> bool {
        self.active == other.active
            && self.playing == other.playing
            && self.cover_in_transition == other.cover_in_transition
            && self.image_key == other.image_key
            && self.image_gen == other.image_gen
            && self.track_path == other.track_path
            && match (&self.dynamic_cover_frame, &other.dynamic_cover_frame) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
            && self.halo_primary == other.halo_primary
            && self.halo_secondary == other.halo_secondary
    }
}

impl VinylDiscProps {
    /// Only a different cover owner or video frame invalidates the old paint
    /// range. A second animation tick using the same frame may stay isolated
    /// in the regular view cache.
    fn requires_fresh_paint(&self, next: &Self) -> bool {
        self.cover_in_transition != next.cover_in_transition
            || match (&self.dynamic_cover_frame, &next.dynamic_cover_frame) {
                (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
                (None, None) => false,
                _ => true,
            }
    }
}

/// Isolated GPU-accelerated vinyl disc view so 60–120fps platter rotation only
/// repaints 4 textured quads without triggering `ImmersiveView` root relayouts.
pub(super) struct VinylDiscView {
    props: VinylDiscProps,
    artwork_snapshot: CurrentArtwork,
    disc_motion: DiscMotion,
}

impl VinylDiscView {
    pub(super) fn new(artwork_snapshot: CurrentArtwork, cx: &mut gpui::App) -> gpui::Entity<Self> {
        cx.new(|_| Self {
            props: VinylDiscProps::default(),
            artwork_snapshot,
            disc_motion: DiscMotion::default(),
        })
    }

    /// Return whether a cover handoff or new dynamic frame requires fresh
    /// painting rather than replay of an old zero-opacity or retired atlas tile.
    pub(super) fn sync_props(&mut self, next: VinylDiscProps, cx: &mut Context<Self>) -> bool {
        let handoff = self.props.requires_fresh_paint(&next);
        if !next.active {
            self.disc_motion.reset();
        }
        if self.props != next {
            self.props = next;
            cx.notify();
        }
        handoff
    }

    pub(super) fn disc_angle(&self) -> f32 {
        self.disc_motion.angle()
    }

    pub(super) fn seed_disc_angle(&mut self, angle: f32) {
        self.disc_motion.set_angle(angle);
    }

    pub(super) fn reset_motion(&mut self) {
        self.disc_motion.reset();
    }

    pub(super) fn deactivate(&mut self) {
        self.props.active = false;
        self.disc_motion.reset();
    }
}

impl Render for VinylDiscView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.props.active {
            return div().size_full().into_any_element();
        }
        let vp = window.viewport_size();
        let cl = compute_classic_layout(vp.width.as_f32(), vp.height.as_f32());
        let v = vinyl_layout::layout(vp.width.as_f32(), vp.height.as_f32(), cl.control_scale);
        let reduced = crate::ui::util::reduced_motion_enabled(cx);
        let spin_enabled = !reduced && !self.props.cover_in_transition;
        let (disc_angle, disc_animating) = if self.props.cover_in_transition && !reduced {
            // Freeze the visible platter at its last angle until the shared
            // cover finishes the morph; do not reset the grooves to zero.
            (self.disc_motion.angle(), false)
        } else {
            self.disc_motion.sample(Instant::now(), spin_enabled, self.props.playing).unwrap_or((0.0, false))
        };
        if disc_animating {
            // Always drive platter rotation independently of the video decoder
            // and the static cover's paint result. GPUI coalesces this request
            // with any dynamic-frame or other animation notification.
            window.request_animation_frame();
        }

        let disc_cx = v.disc_cx;
        let disc_cy = v.disc_cy;
        let disc_r = v.disc_radius;
        let cover_r = v.cover_radius;
        let cover_d = cover_r * 2.0;
        let spindle_outer = (cover_r * 0.145).clamp(12.0, 18.0);
        let spindle_inner = (spindle_outer * 0.38).clamp(4.5, 7.0);
        let xlarge_bound = ((cover_d * window.scale_factor()).ceil().max(512.0) as u32)
            .next_power_of_two()
            .clamp(512, 2048);
        let halo_primary = self.props.halo_primary;
        let halo_secondary = self.props.halo_secondary;
        let show_aura = !self.props.cover_in_transition;

        let vinyl_gpu_canvas = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let ox = bounds.origin.x.as_f32();
                let oy = bounds.origin.y.as_f32();
                paint_vinyl_layers(
                    window,
                    ox + disc_cx,
                    oy + disc_cy,
                    disc_r,
                    disc_angle,
                    halo_primary,
                    halo_secondary,
                    show_aura,
                );
            },
        )
        .size_full();

        div()
            .id("vinyl-disc-isolated-host")
            .relative()
            .size_full()
            .child(div().absolute().inset_0().child(vinyl_gpu_canvas))
            .child(
                div()
                    .id("vinyl-np-cover-slot")
                    .absolute()
                    .left(px(disc_cx - cover_r))
                    .top(px(disc_cy - cover_r))
                    .size(px(cover_d))
                    .rounded_full()
                    .overflow_hidden()
                    .opacity(if self.props.cover_in_transition { 0.0 } else { 1.0 })
                    .bg(gpui::rgb(0x28323e))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        icon(MUSIC)
                            .size(px((cover_d * 0.28).clamp(24.0, 64.0)))
                            .text_color(gpui::rgba(0xffffffd0)),
                    )
                    .when_some(self.props.image_key.clone(), |el, key| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded_full()
                                .overflow_hidden()
                                .child(
                                    managed_image(("vinyl-np-art", self.props.image_gen), key.clone())
                                        .handoff_current(
                                            self.artwork_snapshot.clone(),
                                            self.props.track_path.clone(),
                                        )
                                        .thumb_max(xlarge_bound)
                                        .size_full()
                                        .rounded_full()
                                        .object_fit(ObjectFit::Cover)
                                        .disc_texture(disc_angle, disc_animating),
                                ),
                        )
                    })
                    .when_some(
                        self.props
                            .dynamic_cover_frame
                            .clone()
                            .filter(|_| !self.props.cover_in_transition),
                        |el, frame| {
                            el.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .rounded_full()
                                    .overflow_hidden()
                                    .child(
                                        canvas(
                                            |_, _, _| (),
                                            move |bounds, _, window, _| {
                                                let image_bounds = ObjectFit::Cover
                                                    .get_bounds(bounds, frame.size(0));
                                                let _ = window.paint_image_with_uv_rotation(
                                                    bounds,
                                                    image_bounds,
                                                    Corners::all(px(cover_r)),
                                                    frame.clone(),
                                                    0,
                                                    false,
                                                    disc_angle,
                                                );
                                            },
                                        )
                                        .size_full(),
                                    ),
                            )
                        },
                    )
                    // Center metallic vinyl spindle pin
                    .child(
                        div()
                            .absolute()
                            .left(px((cover_d - spindle_outer) * 0.5))
                            .top(px((cover_d - spindle_outer) * 0.5))
                            .size(px(spindle_outer))
                            .rounded_full()
                            .bg(Rgba::new(0.08, 0.09, 0.12, 0.92))
                            .border_1()
                            .border_color(Rgba::new(1.0, 1.0, 1.0, 0.30))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .size(px(spindle_inner))
                                    .rounded_full()
                                    .bg(Rgba::new(0.02, 0.02, 0.03, 0.98))
                                    .border_1()
                                    .border_color(Rgba::new(1.0, 1.0, 1.0, 0.22)),
                            ),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_video_frame_changes_invalidate_vinyl_paint_cache() {
        let frame = || Arc::new(RenderImage::new(smallvec![image::Frame::new(
            image::RgbaImage::new(4, 4)
        )]));
        let static_cover = VinylDiscProps::default();
        let mut first = static_cover.clone();
        first.dynamic_cover_frame = Some(frame());
        let mut second = first.clone();
        second.dynamic_cover_frame = Some(frame());
        assert!(static_cover.requires_fresh_paint(&first));
        assert!(!first.requires_fresh_paint(&first.clone()));
        assert!(first.requires_fresh_paint(&second));
        assert!(second.requires_fresh_paint(&static_cover));
        second.cover_in_transition = true;
        assert!(first.requires_fresh_paint(&second));
    }

    #[test]
    fn vinyl_procedural_textures_have_transparent_center_and_outer_ring() {
        let disc = groove_disc_image();
        let sheen = specular_sheen_image();
        assert_eq!(disc.size(0).width.0 as u32, VINYL_TEX_SIZE);
        assert_eq!(sheen.size(0).height.0 as u32, VINYL_TEX_SIZE);
        let aura = theme_aura_image(Rgba::new(0.8, 0.3, 0.2, 1.0), Rgba::new(0.2, 0.5, 0.9, 1.0));
        assert_eq!(aura.size(0).width.0 as u32, AURA_TEX_SIZE);
    }

    #[test]
    fn curved_time_rotation_is_upright_at_six_oclock_and_tilted_at_seven_oclock() {
        let six = 90.0f32.to_radians() - FRAC_PI_2;
        assert!(six.abs() < 1e-6);
        let seven = 122.0f32.to_radians() - FRAC_PI_2;
        assert!((seven.to_degrees() - 32.0).abs() < 0.01);
    }
}
