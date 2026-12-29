//! Original ArtistBackdrop.qml editorial portrait + local cover fallback and
//! artist-list-mask.frag.
//!
//! Prepares one unified full-page texture off the UI thread so both the page
//! background and scrolling top list mask share the exact same atlas texture
//! with zero seam:
//! - When an Apple Music / NetEase editorial artist portrait is available:
//!   renders a sharp, upper-third focal-framed full-bleed artist hero that
//!   dissolves smoothly into a color-matched ambient blurred field across the
//!   rest of the page.
//! - Otherwise: falls back to the neutral, deliberately blurred local track/album
//!   cover field (exact QML fallback).
use super::hero_layout::ArtistHeroArtworkSource;
use gpui::*;
use image::{DynamicImage, Frame, RgbaImage, imageops::FilterType};
use meliora_ui_core::components::managed_image::{
    ImageCacheMode, ManagedImageKey, local_artwork_revision, queue_orphan_tile_drop,
};
use smallvec::smallvec;
use std::{
    cell::Cell,
    sync::{Arc, atomic::{AtomicU64, Ordering}},
    time::Duration,
};

pub(crate) struct ArtistWindowBackdrop {
    artist_id: Option<i64>,
    frame: Option<Arc<RenderImage>>,
    window_size: (f32, f32),
}

impl ArtistWindowBackdrop {
    fn new() -> Self {
        Self {
            artist_id: None,
            frame: None,
            window_size: (0.0, 0.0),
        }
    }
}

impl Drop for ArtistWindowBackdrop {
    fn drop(&mut self) {
        if let Some(old) = self.frame.take() {
            queue_orphan_tile_drop(old);
        }
    }
}

pub(crate) struct ArtistWindowBackdropGlobal(pub(crate) Entity<ArtistWindowBackdrop>);
impl Global for ArtistWindowBackdropGlobal {}

thread_local! {
    /// Exact full-window background bounds painted earlier in the current frame
    /// by `render_full_window_background`, so `render_mask` strips inside
    /// `ArtistDetailView` align with zero seam across windowed chrome insets,
    /// sidebar collapse animations, and split layouts.
    static LAST_PAINTED_BACKDROP_BOUNDS: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
}

pub(crate) fn init_global(cx: &mut App) {
    if !cx.has_global::<ArtistWindowBackdropGlobal>() {
        let entity = cx.new(|_| ArtistWindowBackdrop::new());
        cx.set_global(ArtistWindowBackdropGlobal(entity));
    }
}

pub(crate) fn is_active(cx: &App) -> bool {
    let Some(models) = cx.try_global::<crate::ui::models::Models>() else {
        return false;
    };
    if *models.settings_open.read(cx) {
        return false;
    }
    if crate::ui::library::album_view::mosaic_host::mosaic_active(cx) {
        return false;
    }
    matches!(
        models.switcher_model.read(cx).current(),
        crate::ui::library::ViewSwitchMessage::Artist(_)
    )
}

pub(super) fn matches_artist(artist_id: i64, cx: &App) -> bool {
    cx.try_global::<ArtistWindowBackdropGlobal>()
        .is_some_and(|global| global.0.read(cx).artist_id == Some(artist_id))
}

pub(crate) fn publish(
    artist_id: i64,
    frame: Option<Arc<RenderImage>>,
    win_w: f32,
    win_h: f32,
    cx: &mut App,
) {
    init_global(cx);
    let entity = cx.global::<ArtistWindowBackdropGlobal>().0.clone();
    let clean_w = if win_w.is_finite() && win_w > 0.0 {
        win_w
    } else {
        0.0
    };
    let clean_h = if win_h.is_finite() && win_h > 0.0 {
        win_h
    } else {
        0.0
    };
    let next_w = clean_w.round() as u32;
    let next_h = clean_h.round() as u32;
    let next_frame_id = frame.as_ref().map(|f| f.id);

    entity.update(cx, |state, cx| {
        let prev_w = state.window_size.0.round() as u32;
        let prev_h = state.window_size.1.round() as u32;
        let prev_frame_id = state.frame.as_ref().map(|f| f.id);
        if state.artist_id == Some(artist_id)
            && prev_frame_id == next_frame_id
            && prev_w == next_w
            && prev_h == next_h
        {
            return;
        }
        state.artist_id = Some(artist_id);
        let replaced = std::mem::replace(&mut state.frame, frame);
        if let Some(old) = replaced {
            let still_same = state
                .frame
                .as_ref()
                .is_some_and(|new| Arc::ptr_eq(&old, new));
            if !still_same {
                queue_orphan_tile_drop(old);
            }
        }
        state.window_size = (clean_w, clean_h);
        cx.notify();
    });
}

pub(crate) fn clear(cx: &mut App) {
    let Some(entity) = cx
        .try_global::<ArtistWindowBackdropGlobal>()
        .map(|g| g.0.clone())
    else {
        return;
    };
    entity.update(cx, |state, cx| {
        let had_anything = state.artist_id.is_some() || state.frame.is_some();
        state.artist_id = None;
        if let Some(old) = state.frame.take() {
            queue_orphan_tile_drop(old);
        }
        state.window_size = (0.0, 0.0);
        if had_anything {
            cx.notify();
        }
    });
}

pub(crate) fn observe<V: 'static>(
    cx: &mut Context<V>,
    on_change: impl Fn(&mut V, &mut Context<V>) + 'static,
) -> Option<Subscription> {
    let entity = cx.try_global::<ArtistWindowBackdropGlobal>()?.0.clone();
    Some(cx.observe(&entity, move |this, _, cx| on_change(this, cx)))
}

fn compute_cover_rect(iw: f32, ih: f32, win_w: f32, win_h: f32) -> Option<(f32, f32, f32, f32)> {
    if !iw.is_finite()
        || !ih.is_finite()
        || !win_w.is_finite()
        || !win_h.is_finite()
        || iw <= 0.0
        || ih <= 0.0
        || win_w <= 0.0
        || win_h <= 0.0
    {
        return None;
    }
    let scale = (win_w / iw).max(win_h / ih);
    let w = iw * scale;
    let h = ih * scale;
    Some(((win_w - w) * 0.5, (win_h - h) * 0.5, w, h))
}

fn compute_offset_cover_bounds(
    strip_origin_x: f32,
    strip_origin_y: f32,
    top: f32,
    offset_x: f32,
    offset_y: f32,
    win_w: f32,
    win_h: f32,
    iw: f32,
    ih: f32,
) -> Option<(f32, f32, f32, f32)> {
    let (cx_off, cy_off, w, h) = compute_cover_rect(iw, ih, win_w, win_h)?;
    Some((
        strip_origin_x - offset_x + cx_off,
        strip_origin_y - (offset_y + top) + cy_off,
        w,
        h,
    ))
}

pub(crate) fn render_full_window_background(cx: &App) -> AnyElement {
    let current_artist_id = cx
        .try_global::<crate::ui::models::Models>()
        .and_then(|models| match models.switcher_model.read(cx).current() {
            crate::ui::library::ViewSwitchMessage::Artist(id) => Some(id),
            _ => None,
        });
    let frame = cx
        .try_global::<ArtistWindowBackdropGlobal>()
        .and_then(|global| {
            let state = global.0.read(cx);
            if current_artist_id.is_some() && state.artist_id == current_artist_id {
                state.frame.clone()
            } else {
                None
            }
        });

    div()
        .absolute()
        .inset_0()
        .bg(rgb(BASE_RGB))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    LAST_PAINTED_BACKDROP_BOUNDS.with(|cell| cell.set(Some(bounds)));
                    let Some(frame) = frame.as_ref() else {
                        return;
                    };
                    let win_w = f32::from(bounds.size.width);
                    let win_h = f32::from(bounds.size.height);
                    let dims = frame.size(0);
                    let (iw, ih) = (dims.width.0 as f32, dims.height.0 as f32);
                    let Some((cx_off, cy_off, w, h)) = compute_cover_rect(iw, ih, win_w, win_h)
                    else {
                        return;
                    };
                    let full = Bounds::new(
                        point(bounds.origin.x + px(cx_off), bounds.origin.y + px(cy_off)),
                        size(px(w), px(h)),
                    );
                    let _ = window.paint_image(
                        bounds,
                        full,
                        Corners::default(),
                        frame.clone(),
                        0,
                        false,
                    );
                },
            )
            .size_full(),
        )
        .into_any_element()
}

pub(crate) const BASE_RGB:u32=super::hero_layout::HERO_BACKDROP_BASE_RGB;
const FIELD_WIDTH:u32=512;
const EDITORIAL_FIELD_WIDTH:u32=1024;
const BLUR_FRACTION:f32=0.085;
const EDITORIAL_BLUR_FRACTION:f32=0.070;
const PALETTE_ALPHA:u32=180;
const MASK_ALPHA:u32=96;
const FADE_WIDTH:f32=super::hero_layout::LIST_MASK_FADE_WIDTH_PX;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum SourceKind {
    Editorial { portrait_id: u64, hero_permille: u16 },
    Local { source: ArtistHeroArtworkSource, revision: u64 },
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct Request{
    kind: SourceKind,
    width: u32,
    height: u32,
}

pub(super) struct ArtistBackdrop{
    desired:Option<Request>,
    image:Option<Arc<RenderImage>>,
    task:Option<Task<()>>,
    serial:Arc<AtomicU64>,
}
impl ArtistBackdrop{
    pub(super) fn new()->Self{
        Self{desired:None,image:None,task:None,serial:Arc::new(AtomicU64::new(0))}
    }
    fn retire(&mut self){
        if let Some(frame)=self.image.take(){queue_orphan_tile_drop(frame)}
    }
    pub(super) fn image(&self)->Option<Arc<RenderImage>>{self.image.clone()}
    pub(super) fn refresh(
        &mut self,
        editorial: Option<(u64, Arc<RenderImage>)>,
        local_source: Option<ArtistHeroArtworkSource>,
        hero_fraction: f32,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) {
        if !width.is_finite() || !height.is_finite() || width < 1. || height < 1. {
            return;
        }
        let hero_frac = if hero_fraction.is_finite() {
            hero_fraction.clamp(0.22, 0.78)
        } else {
            0.46
        };
        let hero_permille = (hero_frac * 1000.0).round() as u16;

        let (request, editorial_img) = if let Some((portrait_id, portrait)) = editorial {
            let field_w = EDITORIAL_FIELD_WIDTH;
            let field_h = ((field_w as f32 * height / width).round().clamp(1., 2048.)) as u32;
            (
                Request {
                    kind: SourceKind::Editorial {
                        portrait_id,
                        hero_permille,
                    },
                    width: field_w,
                    height: field_h,
                },
                Some(portrait),
            )
        } else if let Some(source) = local_source {
            let field_w = FIELD_WIDTH;
            let field_h = ((field_w as f32 * height / width).round().clamp(1., 2048.)) as u32;
            (
                Request {
                    kind: SourceKind::Local {
                        source,
                        revision: local_artwork_revision(),
                    },
                    width: field_w,
                    height: field_h,
                },
                None,
            )
        } else {
            if self.desired.take().is_some() || self.image.is_some() {
                self.task = None;
                self.serial.fetch_add(1, Ordering::AcqRel);
                self.retire();
                cx.notify();
            }
            return;
        };

        if self.desired == Some(request) {
            return;
        }
        let same_visual_source = match (self.desired.map(|r| r.kind), request.kind) {
            (
                Some(SourceKind::Editorial { portrait_id: a, .. }),
                SourceKind::Editorial { portrait_id: b, .. },
            ) => a == b,
            (
                Some(SourceKind::Local { source: a, revision: ra }),
                SourceKind::Local { source: b, revision: rb },
            ) => a == b && ra == rb,
            _ => false,
        };
        // Keep the existing local fallback backdrop on screen while upgrading to
        // an editorial portrait so there is never an empty flash frame!
        let upgrading_to_editorial = matches!(
            (self.desired.map(|r| r.kind), request.kind),
            (Some(SourceKind::Local { .. }), SourceKind::Editorial { .. })
        );
        if !same_visual_source && !upgrading_to_editorial {
            self.retire();
        }
        self.desired = Some(request);
        self.task = None;
        let serial = self.serial.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        let generation = self.serial.clone();
        let pool = cx.global::<crate::ui::app::Pool>().0.clone();
        self.task = Some(cx.spawn(async move |owner, cx| {
            if same_visual_source {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
            }
            let worker_generation = generation.clone();
            let work = meliora_core::RUNTIME.spawn(async move {
                let _permit = crate::ui::global_background::BLUR_GATE.acquire().await.ok()?;
                if worker_generation.load(Ordering::Acquire) != serial {
                    return None;
                }
                if let Some(portrait) = editorial_img {
                    return meliora_core::RUNTIME
                        .spawn_blocking(move || {
                            prepare_editorial_frame(
                                &portrait,
                                request.width,
                                request.height,
                                hero_frac,
                            )
                        })
                        .await
                        .ok()
                        .flatten();
                }
                let SourceKind::Local { source, .. } = request.kind else {
                    return None;
                };
                let mut decoded = None;
                for key in [
                    source.track_id.filter(|id| *id > 0).map(ManagedImageKey::Track),
                    source.album_id.filter(|id| *id > 0).map(ManagedImageKey::Album),
                ]
                .into_iter()
                .flatten()
                {
                    if worker_generation.load(Ordering::Acquire) != serial {
                        return None;
                    }
                    if let Ok(Some(image)) = key.retrieve(pool.clone(), 1024, ImageCacheMode::None).await {
                        if usable_artwork(&image) {
                            decoded = Some(image);
                            break;
                        }
                    }
                }
                let image = decoded?;
                if worker_generation.load(Ordering::Acquire) != serial {
                    return None;
                }
                meliora_core::RUNTIME
                    .spawn_blocking(move || prepare_frame(&image, request.width, request.height))
                    .await
                    .ok()
                    .flatten()
            });
            let frame = work.await.ok().flatten();
            let _ = owner.update(cx, |this, cx| {
                if this.desired != Some(request) || this.serial.load(Ordering::Acquire) != serial {
                    return;
                }
                this.task = None;
                if let Some(frame) = frame {
                    this.retire();
                    this.image = Some(frame);
                    cx.notify();
                } else if !upgrading_to_editorial {
                    this.retire();
                    cx.notify();
                }
            });
        }));
    }
}
impl Drop for ArtistBackdrop{
    fn drop(&mut self){
        self.serial.fetch_add(1,Ordering::AcqRel);self.retire();
    }
}
fn usable_artwork(image:&RenderImage)->bool{
    let dims=image.size(0);
    (dims.width.0>1||dims.height.0>1)&&image.as_bytes(0).is_some_and(|bytes|bytes.chunks_exact(4).any(|p|p[3]!=0))
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Scales `src` to cover `(dst_w, dst_h)` with an upper-third vertical focal
/// anchor (`focus_y` in `0..=1`, e.g. `0.26`) so artist portraits keep heads
/// and faces framed cleanly inside the hero header.
fn resize_cover_focal(src: &RgbaImage, dst_w: u32, dst_h: u32, focus_y: f32) -> RgbaImage {
    let (sw, sh) = (src.width().max(1), src.height().max(1));
    let scale = (dst_w as f32 / sw as f32).max(dst_h as f32 / sh as f32);
    let scaled_w = ((sw as f32 * scale).ceil() as u32).max(dst_w);
    let scaled_h = ((sh as f32 * scale).ceil() as u32).max(dst_h);
    let resized = image::imageops::resize(src, scaled_w, scaled_h, FilterType::Lanczos3);
    let crop_x = (scaled_w - dst_w) / 2;
    let crop_y = (((scaled_h - dst_h) as f32) * focus_y.clamp(0.0, 1.0)).round() as u32;
    let crop_y = crop_y.min(scaled_h - dst_h);
    image::imageops::crop_imm(&resized, crop_x, crop_y, dst_w, dst_h).to_image()
}

/// Builds the full-page Apple Music / ListenFree editorial artist backdrop in
/// BGRA order: sharp upper-third framed artist portrait across the hero zone,
/// dissolving smoothly into a richly blurred atmospheric extension of the same
/// portrait below, with subtle readability scrims behind the top bar and action
/// controls.
pub(super) fn prepare_editorial_frame(
    image: &RenderImage,
    width: u32,
    height: u32,
    hero_fraction: f32,
) -> Option<Arc<RenderImage>> {
    if !usable_artwork(image) || width == 0 || height == 0 {
        return None;
    }
    let dims = image.size(0);
    let mut input = RgbaImage::from_raw(
        dims.width.0 as u32,
        dims.height.0 as u32,
        image.as_bytes(0)?.to_vec(),
    )?;
    for p in input.pixels_mut() {
        let a = u32::from(p[3]);
        if a < 255 {
            for c in 0..3 {
                p[c] = ((u32::from(p[c]) * a + 0x25 * (255 - a) + 127) / 255) as u8;
            }
            p[3] = 255;
        }
    }

    // 1. Color-matched ambient field across the entire page height.
    let sampled = image::imageops::resize(&input, 20, 20, FilterType::Triangle);
    let mut totals = [0u32; 3];
    for p in sampled.pixels() {
        for c in 0..3 {
            totals[c] += u32::from(p[c]);
        }
    }
    let mean = totals.map(|total| (total + 200) / 400);

    // Compute ambient blur at half resolution for fast off-thread turnaround,
    // then upscale cleanly to `(width, height)`.
    let amb_w = (width / 2).max(128).min(width);
    let amb_h = (height / 2).max(128).min(height);
    let amb_crop = resize_cover_focal(&input, amb_w, amb_h, 0.35);
    let amb_blur = image::imageops::blur(&amb_crop, amb_w as f32 * EDITORIAL_BLUR_FRACTION);
    let mut ambient = image::imageops::resize(&amb_blur, width, height, FilterType::Triangle);
    for p in ambient.pixels_mut() {
        for c in 0..3 {
            let tinted = (u32::from(p[c]) * 145 + mean[c] * 110 + 127) / 255;
            p[c] = ((tinted * 138 + 127) / 255) as u8;
        }
        p[3] = 255;
    }

    // 2. Crisp editorial portrait spanning the hero zone + soft dissolve skirt.
    let hero_px = (height as f32 * hero_fraction.clamp(0.22, 0.78)).clamp(1.0, height as f32);
    let sharp_h = ((hero_px * 1.18).ceil() as u32).clamp(1, height);
    let sharp = resize_cover_focal(&input, width, sharp_h, 0.26);

    let fade_start = hero_px * 0.64;
    let fade_end = (hero_px * 1.16).min(height as f32);
    let top_scrim_h = (hero_px * 0.20).max(24.0);
    let action_veil_start = hero_px * 0.50;
    let action_veil_peak = hero_px * 0.96;

    for y in 0..sharp_h {
        let yf = y as f32;
        let sharp_weight = 1.0 - smoothstep(fade_start, fade_end, yf);
        if sharp_weight <= 0.001 {
            break;
        }
        // Subtle readability scrims: light top vignette under window bar +
        // smooth lower-hero vignette behind Play / Signature / Favorite.
        let top_scrim = 0.20 * (1.0 - smoothstep(0.0, top_scrim_h, yf));
        let lower_scrim = 0.34 * smoothstep(action_veil_start, action_veil_peak, yf);
        let darken = (1.0 - top_scrim.max(lower_scrim)).clamp(0.55, 1.0);
        let amb_weight = 1.0 - sharp_weight;

        for x in 0..width {
            let sp = sharp.get_pixel(x, y);
            let ap = ambient.get_pixel_mut(x, y);
            for c in 0..3 {
                let s_val = sp[c] as f32 * darken;
                let a_val = ap[c] as f32;
                ap[c] = (s_val * sharp_weight + a_val * amb_weight)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
            ap[3] = 255;
        }
    }

    Some(Arc::new(RenderImage::new(smallvec![Frame::new(ambient)])))
}

/// BGRA is the RenderImage channel order. Neutral 20x20 whole-source mean
/// follows artwork-palette.frag (dark < 0), not a palette fabricated from names.
fn prepare_frame(image:&RenderImage,width:u32,height:u32)->Option<Arc<RenderImage>>{
    if !usable_artwork(image)||width==0||height==0{return None;}
    let dims=image.size(0);
    let mut input=RgbaImage::from_raw(dims.width.0 as u32,dims.height.0 as u32,image.as_bytes(0)?.to_vec())?;
    let sampled=image::imageops::resize(&input,20,20,FilterType::Triangle);
    let mut totals=[0u32;3];
    for p in sampled.pixels(){for c in 0..3{totals[c]+=if p[3]==0{128}else{u32::from(p[c])};}}
    let mean=totals.map(|total|(total+200)/400);
    // Composite source transparency onto the original neutral backing, then
    // keep the blur field opaque so the mask can reconstruct it exactly.
    for p in input.pixels_mut(){
        let a=u32::from(p[3]);
        for c in 0..3{p[c]=((u32::from(p[c])*a+0x33*(255-a)+127)/255) as u8;}
        p[3]=255;
    }
    let crop=DynamicImage::ImageRgba8(input).resize_to_fill(width,height,FilterType::Lanczos3).to_rgba8();
    let mut field=image::imageops::blur(&crop,width as f32*BLUR_FRACTION);
    for p in field.pixels_mut(){
        for c in 0..3{
            let neutral=(u32::from(p[c])*(255-PALETTE_ALPHA)+mean[c]*PALETTE_ALPHA+127)/255;
            p[c]=((neutral*(255-MASK_ALPHA)+127)/255) as u8;
        }
        p[3]=255;
    }
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(field)])))
}
/// One common texture, same full-window cover geometry for the window backdrop
/// and every mask strip. Drawing a strip with opacity is algebraically equal to
/// reducing the list layer's alpha above an opaque background; no second color
/// approximation and zero seam across Header/Sidebar/Content.
#[allow(clippy::too_many_arguments)]
fn band(
    frame: Option<Arc<RenderImage>>,
    win_w: f32,
    win_h: f32,
    offset_x: f32,
    offset_y: f32,
    top: f32,
    height: f32,
    alpha: f32,
) -> AnyElement {
    let d = div()
        .absolute()
        .left_0()
        .right_0()
        .top(px(top))
        .h(px(height))
        .opacity(alpha);
    if let Some(frame) = frame {
        d.child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let dims = frame.size(0);
                    let (iw, ih) = (dims.width.0 as f32, dims.height.0 as f32);
                    let painted_bg = LAST_PAINTED_BACKDROP_BOUNDS.with(|cell| cell.get());
                    let full = if let Some(bg) = painted_bg.filter(|bg| {
                        bg.size.width > px(0.0)
                            && bg.size.height > px(0.0)
                            && bounds.origin.x >= bg.origin.x - px(1.0)
                            && bounds.origin.y >= bg.origin.y - px(1.0)
                    }) {
                        let bg_w = f32::from(bg.size.width);
                        let bg_h = f32::from(bg.size.height);
                        let Some((cx_off, cy_off, w, h)) =
                            compute_cover_rect(iw, ih, bg_w, bg_h)
                        else {
                            return;
                        };
                        Bounds::new(
                            point(bg.origin.x + px(cx_off), bg.origin.y + px(cy_off)),
                            size(px(w), px(h)),
                        )
                    } else {
                        let Some((x, y, w, h)) = compute_offset_cover_bounds(
                            f32::from(bounds.origin.x),
                            f32::from(bounds.origin.y),
                            top,
                            offset_x,
                            offset_y,
                            win_w,
                            win_h,
                            iw,
                            ih,
                        ) else {
                            return;
                        };
                        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
                    };
                    let _ = window.paint_image(
                        bounds,
                        full,
                        Corners::default(),
                        frame.clone(),
                        0,
                        false,
                    );
                },
            )
            .size_full(),
        )
        .into_any_element()
    } else {
        d.bg(rgb(BASE_RGB)).into_any_element()
    }
}
fn fade_alpha(y:f32,hero_height:f32)->f32{
    // artist-list-mask.frag: smoothstep(hero-28, hero+7, y).
    let t=((y-(hero_height-FADE_WIDTH))/(FADE_WIDTH*1.25)).clamp(0.,1.);
    1.-t*t*(3.-2.*t)
}
#[derive(Debug)]
struct MaskBand{top:f32,height:f32,alpha:f32}
fn mask_bands(hero:f32,page:f32,scale:f32)->Vec<MaskBand>{
    if !hero.is_finite()||!page.is_finite()||page<=0.||hero<=0.{return Vec::new();}
    let mask=super::hero_layout::compute_hero_list_mask(hero,page);
    let scale_to_page=page.max(1.0);
    let start=((mask.fade_top-mask.fade_width)*scale_to_page).clamp(0.,page);
    let end=((mask.fade_top+mask.fade_width*0.25)*scale_to_page).clamp(0.,page);
    let mut bands=Vec::new();
    if start>0.{bands.push(MaskBand{top:0.,height:start,alpha:1.});}
    let step=1.0/if scale.is_finite(){scale.clamp(0.5,8.)}else{1.};
    // A sample per physical pixel in this narrow 35 logical-pixel band;
    // the remainder is one opaque sprite, sharing the existing atlas texture.
    let n=((end-start)/step).ceil().max(0.) as usize;
    for index in 0..n{
        let top=start+index as f32*step;
        let height=step.min(end-top);
        if height>0.{bands.push(MaskBand{top,height,alpha:fade_alpha(top+0.5*height,hero)});}
    }
    bands
}
#[allow(clippy::too_many_arguments)]
pub(super) fn render_mask(
    frame: Option<Arc<RenderImage>>,
    hero: f32,
    page: f32,
    win_w: f32,
    win_h: f32,
    offset_x: f32,
    offset_y: f32,
    scale: f32,
) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .children(
            mask_bands(hero, page, scale)
                .into_iter()
                .map(|b| band(frame.clone(), win_w, win_h, offset_x, offset_y, b.top, b.height, b.alpha)),
        )
        .into_any_element()
}
#[cfg(test)]
mod tests{
    use super::{prepare_frame,fade_alpha,mask_bands};
    use gpui::RenderImage;
    use image::{Frame,RgbaImage};
    use smallvec::smallvec;
    #[test]
    fn actual_uniform_artwork_keeps_neutral_mean_and_exact_black_mask(){
        let source=RenderImage::new(smallvec![Frame::new(RgbaImage::from_pixel(40,30,image::Rgba([20,80,200,255])))]);
        let field=prepare_frame(&source,64,40).unwrap();
        assert_eq!(field.size(0).width.0,64);
        for p in field.as_bytes(0).unwrap().chunks_exact(4){
            assert!(p[0].abs_diff(12)<=1&&p[1].abs_diff(50)<=1&&p[2].abs_diff(125)<=1);
            assert_eq!(p[3],255);
        }
        let empty=RenderImage::new(smallvec![Frame::new(RgbaImage::from_pixel(2,2,image::Rgba([0,0,0,0])))]);
        assert!(prepare_frame(&empty,64,40).is_none());
    }
    #[test]
    fn original_fade_is_monotonic_and_geometrically_contiguous(){
        let hero=122.;assert_eq!(fade_alpha(hero-28.,hero),1.);
        assert_eq!(fade_alpha(hero+7.,hero),0.);
        assert!((fade_alpha(hero,hero)-0.104).abs()<0.002);
        for scale in [1.,1.25,1.5,2.]{
            let bands=mask_bands(hero,720.,scale);
            assert!((bands[0].height-94.).abs()<1e-4);
            assert_eq!(bands[0].alpha,1.);
            assert!((bands.last().unwrap().top+bands.last().unwrap().height-129.).abs()<1e-4);
            for pair in bands.windows(2){assert!((pair[0].top+pair[0].height-pair[1].top).abs()<1e-3);
                assert!(pair[0].alpha>=pair[1].alpha);}
        }
        assert!(mask_bands(hero,0.,1.).is_empty());
    }
    #[test]
    fn actual_cover_field_retains_spatial_color_after_neutral_blur(){
        let source=RenderImage::new(smallvec![Frame::new(RgbaImage::from_fn(128,64,|x,_|
            if x<64{image::Rgba([240,20,20,255])}else{image::Rgba([20,20,240,255])}))]);
        let field=prepare_frame(&source,64,32).unwrap();
        let bytes=field.as_bytes(0).unwrap();
        let color=|x:usize| &bytes[(16*64+x)*4..][..4];
        let (left,middle,right)=(color(3),color(32),color(60));
        assert!(left[0]>left[2]+25&&right[2]>right[0]+25);
        assert!(middle[0]<left[0]&&middle[0]>right[0]);
        assert!(middle[2]<right[2]&&middle[2]>left[2]);
    }
    #[test]
    fn editorial_backdrop_preserves_sharp_hero_and_dissolves_into_ambient_field() {
        let source = RenderImage::new(smallvec![Frame::new(RgbaImage::from_fn(200, 120, |x, _| {
            if x < 100 {
                image::Rgba([230, 60, 40, 255])
            } else {
                image::Rgba([40, 140, 235, 255])
            }
        }))]);
        let field = super::prepare_editorial_frame(&source, 256, 200, 0.48).unwrap();
        assert_eq!(field.size(0).width.0, 256);
        assert_eq!(field.size(0).height.0, 200);
        let bytes = field.as_bytes(0).unwrap();
        let px_at = |x: usize, y: usize| &bytes[(y * 256 + x) * 4..][..4];
        // Upper hero stays crisp with strong left-vs-right color separation.
        let hero_left = px_at(40, 40);
        let hero_right = px_at(216, 40);
        assert!(hero_left[0] > hero_left[2] + 60);
        assert!(hero_right[2] > hero_right[0] + 60);
        assert_eq!(hero_left[3], 255);
        // Lower field is darker ambient extension for readable album cards.
        let lower_left = px_at(40, 180);
        assert!(lower_left[0] < hero_left[0]);
        assert_eq!(lower_left[3], 255);
    }

    #[test]
    fn offset_mask_cover_bounds_align_with_full_window_backdrop() {
        let win_origin_x = 11.0_f32;
        let win_origin_y = 11.0_f32;
        let (win_w, win_h) = (1280.0_f32, 760.0_f32);
        let (offset_x, offset_y) = (216.0_f32, 58.0_f32);

        for (iw, ih) in [(1024.0_f32, 608.0_f32), (800.0_f32, 1200.0_f32), (1600.0_f32, 500.0_f32)] {
            let (base_x, base_y, base_w, base_h) =
                super::compute_cover_rect(iw, ih, win_w, win_h).unwrap();
            let expected = (win_origin_x + base_x, win_origin_y + base_y, base_w, base_h);

            for top in [0.0_f32, 94.0_f32, 112.5_f32, 128.0_f32] {
                let actual = super::compute_offset_cover_bounds(
                    win_origin_x + offset_x,
                    win_origin_y + offset_y + top,
                    top,
                    offset_x,
                    offset_y,
                    win_w,
                    win_h,
                    iw,
                    ih,
                )
                .unwrap();
                assert!((actual.0 - expected.0).abs() < 1e-4);
                assert!((actual.1 - expected.1).abs() < 1e-4);
                assert!((actual.2 - expected.2).abs() < 1e-4);
                assert!((actual.3 - expected.3).abs() < 1e-4);
            }
        }
        assert!(super::compute_cover_rect(0.0, 100.0, win_w, win_h).is_none());
        assert!(super::compute_cover_rect(100.0, 100.0, 0.0, win_h).is_none());
    }
}
