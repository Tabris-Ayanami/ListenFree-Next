//! Original GlobalBackground AutoCover: actual current artwork, configurable
//! Gaussian blur and black mask; no animated whole-screen blur pass per frame.
//! The scene's glass materials sample this one shared background layer.
use super::{
    app::Pool,
    library::ViewSwitchMessage,
    models::{Models, PlaybackInfo},
    theme::Theme,
};
use gpui::{prelude::FluentBuilder, *};
use image::{DynamicImage, Frame, RgbaImage, imageops::FilterType};
use meliora_core::sync::RecoveredRwLock;
use meliora_settings::{
    SettingsGlobal,
    interface::{AlbumLayout, BackgroundMode},
};
use meliora_ui_core::{
    canvas_background,
    components::managed_image::{
        ImageCacheMode, ManagedImageKey, local_artwork_revision, queue_orphan_tile_drop,
    },
};
use smallvec::smallvec;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const DEBOUNCE: Duration = Duration::from_millis(100);
// GlobalBackground.qml:56–64: keep the outgoing image opaque under a 500 ms spline.
const FADE: Duration = Duration::from_millis(500);
pub(crate) static BLUR_GATE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

#[derive(Clone, Debug, PartialEq, Eq)]
enum BackgroundSource {
    Artwork(ManagedImageKey),
    DynamicCover(PathBuf, u64),
    Image(Option<PathBuf>),
}
impl BackgroundSource {
    fn revision(&self) -> u64 {
        match self {
            Self::Artwork(_) => local_artwork_revision(),
            Self::DynamicCover(_, rev) => *rev,
            Self::Image(_) => super::custom_background::image_revision(),
        }
    }
}

struct GlobalBackgroundHandle(WeakEntity<GlobalBackground>);
impl Global for GlobalBackgroundHandle {}

/// Refreshes the active `GlobalBackground` entity (e.g. immediately after an artwork edit).
pub(crate) fn refresh_active(cx: &mut App) {
    let handle = cx
        .try_global::<GlobalBackgroundHandle>()
        .map(|g| g.0.clone());
    if let Some(handle) = handle {
        let _ = handle.update(cx, |bg, cx| bg.force_refresh(cx));
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Request {
    key: BackgroundSource,
    revision: u64,
    width: u32,
    height: u32,
    blur: u32,
    dark_base: bool,
}
struct Layer {
    frame: Arc<RenderImage>,
    rgb: u32,
    palette: Option<meliora_ui_core::util::CoverPalette>,
    stamp: (BackgroundSource, u64),
}
// GPUI RenderImage stores BGRA bytes. Average the actual cover crop; partial
// transparency is composited against the same base palette as GlobalBackground.
fn cover_sample(image: &RenderImage, request: &Request) -> Option<u32> {
    let size = image.size(0);
    let (w, h) = (size.width.0 as usize, size.height.0 as usize);
    let bytes = image.as_bytes(0)?;
    if w == 0 || h == 0 || bytes.len() != w.checked_mul(h)?.checked_mul(4)? {
        return None;
    }
    let scale = (request.width as f64 / w as f64).max(request.height as f64 / h as f64);
    let cw = (request.width as f64 / scale).max(1.0).min(w as f64);
    let ch = (request.height as f64 / scale).max(1.0).min(h as f64);
    let x0 = (w as f64 - cw) * 0.5;
    let y0 = (h as f64 - ch) * 0.5;
    let base: [u8; 3] = if request.dark_base {
        [0x23, 0x1d, 0x17]
    } else {
        [0xf8, 0xf6, 0xf5]
    };
    let mut rgb = [0u64; 3];
    for y in 0..32 {
        for x in 0..32 {
            let xx = (x0 + cw * (x as f64 + 0.5) / 32.0).floor() as usize;
            let yy = (y0 + ch * (y as f64 + 0.5) / 32.0).floor() as usize;
            let p = &bytes[(yy.min(h - 1) * w + xx.min(w - 1)) * 4..][..4];
            let a = u64::from(p[3]);
            for c in 0..3 {
                rgb[c] += (u64::from(p[c]) * a + u64::from(base[c]) * (255 - a) + 127) / 255;
            }
        }
    }
    Some(((rgb[2] / 1024) as u32) << 16 | ((rgb[1] / 1024) as u32) << 8 | (rgb[0] / 1024) as u32)
}

/// The intentionally blurred background contains no useful high-frequency data.
/// Choose a sampling grid from sigma so the reduced image still has >= ~6
/// texels per sigma, rather than reducing the user's chosen blur or rendering
/// a full screen GPU blur every time the song list scrolls. At 0 px, render
/// the original decoded artwork without any prefiltering or downsampling.
fn build_layer(source: Arc<RenderImage>, request: &Request) -> Option<Layer> {
    let rgb = cover_sample(&source, request)?;
    let palette = meliora_ui_core::util::extract_cover_palette(&source);
    if request.blur == 0 {
        return Some(Layer {
            frame: source,
            rgb,
            palette,
            stamp: (request.key.clone(), request.revision),
        });
    }
    let size = source.size(0);
    let (sw, sh) = (size.width.0 as u32, size.height.0 as u32);
    let mut input = RgbaImage::from_raw(sw, sh, source.as_bytes(0)?.to_vec())?;
    let base: [u8; 3] = if request.dark_base {
        [0x23, 0x1d, 0x17]
    } else {
        [0xf8, 0xf6, 0xf5]
    };
    // The source bytes are BGRA; resampling/filtering channels independently
    // is valid. Composite alpha first so transparent edges cannot bleed color.
    for p in input.pixels_mut() {
        let a = u32::from(p[3]);
        if a < 255 {
            for c in 0..3 {
                p[c] = ((u32::from(p[c]) * a + u32::from(base[c]) * (255 - a) + 127) / 255) as u8;
            }
            p[3] = 255;
        }
    }
    let factor = (request.blur / 6).clamp(1, 16);
    let tw = request.width.div_ceil(factor).max(1);
    let th = request.height.div_ceil(factor).max(1);
    let resized = DynamicImage::ImageRgba8(input)
        .resize_to_fill(tw, th, FilterType::Lanczos3)
        .to_rgba8();
    let sigma = (request.blur as f32 / factor as f32).max(0.1);
    let result = image::imageops::blur(&resized, sigma);
    let frame = Arc::new(RenderImage::new(smallvec![Frame::new(result)]));
    Some(Layer {
        frame,
        rgb,
        palette,
        stamp: (request.key.clone(), request.revision),
    })
}

pub(super) struct GlobalBackground {
    #[cfg(windows)]pub(super) video:super::global_video::GlobalVideo,
    #[cfg(windows)]video_sample_key:Option<(Option<PathBuf>,u64,u32,u32,u8,bool,bool)>,
    #[cfg(windows)]video_samples:u8,
    #[cfg(windows)]video_sample_after:Option<Instant>,
    #[cfg(windows)]wallpaper_key:Option<(Option<PathBuf>,u64)>,
    #[cfg(windows)]wallpaper_result:Option<Result<super::background_media::Media,String>>,
    #[cfg(windows)]wallpaper_task:Option<Task<()>>,
    #[cfg(windows)]wallpaper_generation:u64,
    #[cfg(windows)]morph_suspend_task:Option<Task<()>>,
    viewport: Option<(u32, u32, f32)>,
    desired: Option<Request>,
    source: Option<(BackgroundSource, u64, Arc<RenderImage>)>,
    current: Option<Layer>,
    previous: Option<Layer>,
    grain: Option<Arc<RenderImage>>,
    fade: Option<Instant>,
    palette_pending: bool,
    paused_by_artist: bool,
    task: Option<Task<()>>,
    serial: Arc<AtomicU64>,
}
impl GlobalBackground {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        cx.set_global(GlobalBackgroundHandle(cx.weak_entity()));
        let current = cx.global::<PlaybackInfo>().current_track.clone();
        let playback_state = cx.global::<PlaybackInfo>().playback_state.clone();
        let queue = cx.global::<Models>().queue.clone();
        let settings = cx.global::<SettingsGlobal>().model.clone();
        let nav = cx.global::<Models>().switcher_model.clone();
        let immersive = cx.global::<Models>().immersive.clone();
        let settings_open = cx.global::<Models>().settings_open.clone();
        let route_artwork = cx.global::<Models>().route_artwork.clone();
        cx.observe(&current, |this, _, cx| this.refresh(cx))
            .detach();
        cx.observe(&playback_state, |this, _, cx| this.refresh(cx))
            .detach();
        cx.observe(&queue, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&settings, |this, _, cx| {
            this.refresh(cx);
            cx.notify();
        })
        .detach();
        cx.observe(&nav, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&immersive, |this, _, cx| this.refresh(cx))
            .detach();
        cx.observe(&settings_open, |this, _, cx| this.refresh(cx))
            .detach();
        cx.observe(&route_artwork, |this, _, cx| this.refresh(cx))
            .detach();
        cx.observe_global::<Theme>(|this, cx| {
            this.refresh(cx);
            cx.notify();
        })
        .detach();
        if let Some(hub) = super::immersive::dynamic_cover::hub(cx) {
            cx.observe(&hub, |this, _, cx| this.refresh(cx)).detach();
        } else {
            let weak = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    if let Some(hub) = super::immersive::dynamic_cover::hub(cx) {
                        cx.observe(&hub, |this, _, cx| this.refresh(cx)).detach();
                        this.refresh(cx);
                    }
                });
            });
        }
        Self {
            #[cfg(windows)]video:Default::default(),
            #[cfg(windows)]video_sample_key:None,
            #[cfg(windows)]video_samples:0,
            #[cfg(windows)]video_sample_after:None,
            #[cfg(windows)]wallpaper_key:None,
            #[cfg(windows)]wallpaper_result:None,
            #[cfg(windows)]wallpaper_task:None,
            #[cfg(windows)]wallpaper_generation:0,
            #[cfg(windows)]morph_suspend_task:None,
            viewport: None,
            desired: None,
            source: None,
            current: None,
            previous: None,
            grain: None,
            fade: None,
            palette_pending: false,
            paused_by_artist: false,
            task: None,
            serial: Arc::new(AtomicU64::new(0)),
        }
    }

    pub(crate) fn force_refresh(&mut self, cx: &mut Context<Self>) {
        self.desired = None;
        self.source = None;
        self.refresh(cx);
        cx.notify();
    }

    fn current_auto_cover(cx: &App) -> Option<(BackgroundSource, Option<Arc<RenderImage>>)> {
        let models = cx.global::<Models>();
        let route = models.switcher_model.read(cx).current();
        let on_detail_route = matches!(
            route,
            ViewSwitchMessage::Playlist(_)
                | ViewSwitchMessage::Artist(_)
                | ViewSwitchMessage::Release(_, _)
        ) || {
            #[cfg(feature = "online_sources")]
            {
                matches!(route, ViewSwitchMessage::OnlineCollection(_, _))
            }
            #[cfg(not(feature = "online_sources"))]
            {
                false
            }
        };
        if on_detail_route
            && !*models.settings_open.read(cx)
            && let Some(detail_cover) = models.route_artwork.read(cx).clone()
        {
            return Some((BackgroundSource::Artwork(detail_cover), None));
        }

        let playback = cx.global::<PlaybackInfo>();
        if *playback.playback_state.read(cx) == meliora_playback::thread::PlaybackState::Stopped {
            return None;
        }
        let settings = &cx.global::<SettingsGlobal>().model.read(cx).interface;
        if settings.dynamic_artwork_enabled
            && !super::util::reduced_motion_enabled(cx)
            && let Some(ready) = super::immersive::dynamic_cover::ready_for_current(cx)
        {
            return Some((
                BackgroundSource::DynamicCover(ready.mp4_path, ready.revision),
                Some(ready.poster_frame),
            ));
        }

        let track = playback.current_track.read(cx).as_ref()?;
        let path = track.get_path();
        if meliora_core::media::is_http_path(path) {
            #[cfg(feature = "online_sources")]
            {
                let queue = cx.global::<Models>().queue.read(cx);
                let rows = queue.data.read_recovered();
                let item = rows
                    .get(queue.position)
                    .filter(|item| item.get_path() == path)?;
                if let Some(url) = item.catalog_cover() {
                    return Some((
                        BackgroundSource::Artwork(ManagedImageKey::CatalogCover(
                            url.to_owned().into(),
                        )),
                        None,
                    ));
                }
                if let Some((_, _, _, Some(url))) = item
                    .persisted_restore()
                    .filter(|_| item.online_identity().is_some())
                {
                    return Some((
                        BackgroundSource::Artwork(ManagedImageKey::HttpCoverLarge(url.into())),
                        None,
                    ));
                }
            }
            return None;
        }
        Some((
            BackgroundSource::Artwork(ManagedImageKey::track_file(path)),
            None,
        ))
    }
    fn retire(layer: Option<Layer>) {
        if let Some(layer) = layer {
            queue_orphan_tile_drop(layer.frame);
        }
    }
    fn clear(&mut self, cx: &mut Context<Self>) {
        self.task = None;
        self.desired = None;
        self.source = None;
        if let Some(grain) = self.grain.take() {
            queue_orphan_tile_drop(grain);
        }
        self.serial.fetch_add(1, Ordering::AcqRel);
        self.fade = None;
        self.palette_pending = false;
        Self::retire(self.previous.take());
        Self::retire(self.current.take());
        canvas_background::set_artwork_palette(cx, None, None);
        cx.notify();
    }
    #[cfg(windows)]
    fn sync_wallpaper(&mut self,enabled:bool,path:Option<PathBuf>,cx:&mut Context<Self>){
        if !enabled{if self.wallpaper_key.take().is_some(){self.wallpaper_generation=self.wallpaper_generation.wrapping_add(1);self.wallpaper_task=None;self.wallpaper_result=None;}return;}
        let key=(path.clone(),super::global_video::revision());if self.wallpaper_key.as_ref()==Some(&key){return;}
        self.wallpaper_key=Some(key);self.wallpaper_generation=self.wallpaper_generation.wrapping_add(1);let generation=self.wallpaper_generation;self.wallpaper_task=None;self.wallpaper_result=None;
        self.video.clear(cx);self.video_sample_key=None;self.clear(cx);
        let Some(path)=path else{return;};
        self.wallpaper_task=Some(cx.spawn(async move|weak,cx|{let result=meliora_core::RUNTIME.spawn_blocking(move||super::background_media::resolve_wallpaper(&path)).await.unwrap_or_else(|_|Err("无法读取壁纸项目。".into()));
            let _=weak.update(cx,|this,cx|{if this.wallpaper_generation!=generation{return;}this.wallpaper_result=Some(result);this.refresh(cx);cx.notify();});
        }));
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let (mode, album_layout, auto_blur, image_blur, image_path) = {
            let s = &cx.global::<SettingsGlobal>().model.read(cx).interface;
            (
                s.background_mode,
                s.album_layout,
                s.background_auto_blur_px,
                s.background_blur_px,
                s.background_image_path.clone(),
            )
        };
        let artist_covering = crate::ui::library::artist_detail_view::artist_backdrop_active(cx);
        #[cfg(windows)]{
            let project=cx.global::<SettingsGlobal>().model.read(cx).interface.background_wallpaper_path.clone();
            self.sync_wallpaper(mode==BackgroundMode::Wallpaper,project,cx);
            let wallpaper_static=matches!(self.wallpaper_result.as_ref(),Some(Ok(super::background_media::Media::Image(_))));
            if mode==BackgroundMode::Video||(mode==BackgroundMode::Wallpaper&&!wallpaper_static) {
                if self.desired.is_some()||self.current.is_some()||self.source.is_some(){self.clear(cx);}
                let models=cx.global::<Models>();
                let immersive=*models.immersive.read(cx);
                let morphing=canvas_background::detail_morph_active();
                let mosaic_covering=!*models.settings_open.read(cx)&&album_layout==AlbumLayout::Mosaic&&models.switcher_model.read(cx).current()==ViewSwitchMessage::Albums;
                let exposed=(!immersive||morphing)&&!mosaic_covering&&!artist_covering;
                if !exposed{
                    self.morph_suspend_task=None;
                    self.video.suspend(cx);
                    self.video_sample_key=None;
                } else if immersive && morphing {
                    if self.morph_suspend_task.is_none() {
                        self.morph_suspend_task = Some(cx.spawn(async move |owner, cx| {
                            for _ in 0..25 {
                                cx.background_executor()
                                    .timer(Duration::from_millis(100))
                                    .await;
                                let done = owner
                                    .update(cx, |this, cx| {
                                        if !canvas_background::detail_morph_active()
                                            || !*cx.global::<Models>().immersive.read(cx)
                                        {
                                            this.morph_suspend_task = None;
                                            this.refresh(cx);
                                            true
                                        } else {
                                            false
                                        }
                                    })
                                    .unwrap_or(true);
                                if done {
                                    break;
                                }
                            }
                            let _ = owner.update(cx, |this, _| {
                                this.morph_suspend_task = None;
                            });
                        }));
                    }
                } else {
                    self.morph_suspend_task=None;
                }
                cx.notify();return;
            }else if self.video.clear(cx){self.morph_suspend_task=None;self.video_sample_key=None;canvas_background::set_artwork_palette(cx,None,None);}
        }
        let (key, preloaded_source) = match mode {
            BackgroundMode::Image => (BackgroundSource::Image(image_path), None),
            #[cfg(windows)]BackgroundMode::Wallpaper=>match self.wallpaper_result.as_ref(){Some(Ok(super::background_media::Media::Image(path)))=>(BackgroundSource::Image(Some(path.clone())),None),_=>return},
            BackgroundMode::AutoCover => match Self::current_auto_cover(cx) {
                Some((key, preloaded)) => (key, preloaded),
                None => {
                    if self.desired.is_some() || self.current.is_some() {
                        self.clear(cx);
                    }
                    return;
                }
            },
            _ => {
                if self.desired.is_some() || self.current.is_some() {
                    self.clear(cx);
                }
                return;
            }
        };
        let default_image = matches!(&key, BackgroundSource::Image(None));
        if !default_image {
            if let Some(grain) = self.grain.take() {
                queue_orphan_tile_drop(grain);
            }
        }
        let needs_grain = default_image && self.grain.is_none();
        let models = cx.global::<Models>();
        // Keep the already displayed frame during the library/detail transition,
        // but don't decode new background work invisible behind the detail/mosaic/artist backdrop.
        if *models.immersive.read(cx)
            || artist_covering
            || (!*models.settings_open.read(cx)
                && album_layout == AlbumLayout::Mosaic
                && models.switcher_model.read(cx).current() == ViewSwitchMessage::Albums)
        {
            self.task = None;
            self.desired = None;
            self.source = None;
            self.serial.fetch_add(1, Ordering::AcqRel);
            return;
        }
        let Some((width, height, scale)) = self.viewport else {
            return;
        };
        let logical_width = width as f32 / scale;
        let blur = if mode == BackgroundMode::Image {
            image_blur.min(192)
        } else {
            auto_blur
                .map(|v| v.min(192))
                .unwrap_or_else(|| (logical_width * 0.03).round().clamp(0.0, 192.0) as u16)
        };
        let blur = (f32::from(blur) * scale).round().max(0.0) as u32;
        let base = cx.global::<Theme>().background_primary;
        let dark_base = 0.2126 * base.red + 0.7152 * base.green + 0.0722 * base.blue < 0.5;
        let revision = key.revision();
        let request = Request {
            key: key.clone(),
            revision,
            width,
            height,
            blur,
            dark_base,
        };
        if self.desired.as_ref() == Some(&request) {
            return;
        }
        self.desired = Some(request.clone());
        self.task = None;
        self.serial.fetch_add(1, Ordering::AcqRel);
        let generation = self.serial.clone();
        let serial = generation.load(Ordering::Acquire);
        let source = preloaded_source.or_else(|| {
            self.source
                .as_ref()
                .filter(|(k, r, _)| *k == key && *r == revision)
                .map(|(_, _, image)| image.clone())
        });
        // Do not retain a high-resolution source from an unrelated song.
        if source.is_none() {
            self.source = None;
        }
        let pool = cx.global::<Pool>().0.clone();
        self.task = Some(cx.spawn(async move |owner, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let request_for_work = request.clone();
            let worker_generation = generation.clone();
            let work = meliora_core::RUNTIME
                .spawn(async move {
                    let _permit = BLUR_GATE.acquire().await.ok()?;
                    if worker_generation.load(Ordering::Acquire) != serial {
                        return None;
                    }
                    let source = match source {
                        Some(source) => source,
                        None => match &request_for_work.key {
                            BackgroundSource::Artwork(key) => key
                                .retrieve(pool, 0, ImageCacheMode::None)
                                .await
                                .ok()
                                .flatten()?,
                            BackgroundSource::DynamicCover(_, _) => return None,
                            BackgroundSource::Image(path) => {
                                let path = path.clone();
                                meliora_core::RUNTIME
                                    .spawn_blocking(move || {
                                        let image = match path {
                                            Some(path) => {
                                                super::custom_background::decode_selected_image(
                                                    &path,
                                                )
                                            }
                                            None => super::custom_background::original_pastel(),
                                        }
                                        .ok()?;
                                        Some(super::custom_background::into_render_image(image))
                                    })
                                    .await
                                    .ok()
                                    .flatten()?
                            }
                        },
                    };
                    if worker_generation.load(Ordering::Acquire) != serial {
                        return None;
                    }
                    let input = source.clone();
                    let layer = meliora_core::RUNTIME
                        .spawn_blocking(move || build_layer(input, &request_for_work))
                        .await
                        .ok()
                        .flatten()?;
                    let grain = if needs_grain {
                        Some(
                            meliora_core::RUNTIME
                                .spawn_blocking(super::custom_background::original_grain_tile)
                                .await
                                .ok()?
                                .ok()?,
                        )
                    } else {
                        None
                    };
                    Some((source, layer, grain))
                })
                .await
                .ok()
                .flatten();
            let _ = owner.update(cx, |this, cx| {
                if this.serial.load(Ordering::Acquire) != serial
                    || this.desired.as_ref() != Some(&request)
                {
                    return;
                }
                this.task = None;
                let Some((source, layer, grain)) = work else {
                    if matches!(&request.key, BackgroundSource::Image(Some(_))) {
                        super::custom_background::mark_image_failed(request.revision);
                        cx.refresh_windows();
                    }
                    this.source = None;
                    Self::retire(this.previous.take());
                    Self::retire(this.current.take());
                    this.fade = None;
                    this.palette_pending = false;
                    canvas_background::set_artwork_palette(cx, None, None);
                    cx.notify();
                    return;
                };
                if matches!(&request.key, BackgroundSource::Image(_)) {
                    super::custom_background::mark_image_ready();
                }
                if let Some(grain) = grain {
                    if let Some(old) = this.grain.replace(grain) {
                        queue_orphan_tile_drop(old);
                    }
                }
                // Avoid indefinitely retaining a second full-resolution cover while the
                // deliberately blurred layer is showing. Small sources can be reused for slider edits.
                let size = source.size(0);
                let bytes = u64::from(u32::from(size.width)) * u64::from(u32::from(size.height)) * 4;
                this.source = (request.blur == 0 || bytes <= 16 * 1024 * 1024)
                    .then(|| (request.key.clone(), request.revision, source));
                // Keep pixels hot during slider edits and resizes. Once idle
                // retain only the same encoded source, never re-read the file.
                // The next request cancels this task and rebuilds on a worker.
                #[cfg(windows)]
                if request.blur > 0 && bytes >= 1024 * 1024 && this.source.is_some()
                    && matches!(request.key, BackgroundSource::Artwork(ManagedImageKey::TrackFile(_)))
                {
                    this.task = Some(cx.spawn(async move |owner, cx| {
                        cx.background_executor().timer(Duration::from_secs(2)).await;
                        let _ = owner.update(cx, |this, _| {
                            if this.serial.load(Ordering::Acquire) == serial
                                && let Some((_, _, source)) = this.source.as_mut()
                                && let Some(image) = Arc::get_mut(source)
                            {
                                image.discard_recoverable_pixels();
                            }
                        });
                    }));
                }
                let rgb = layer.rgb;
                let palette = layer.palette;
                Self::retire(this.previous.take());
                let reduced = cx
                    .global::<SettingsGlobal>()
                    .model
                    .read(cx)
                    .interface
                    .reduced_motion;
                // Parameter changes within the same source should update as soon as the
                // prefilter completes, not restart the song-cover crossfade on every slider edit.
                let same_source = this
                    .current
                    .as_ref()
                    .is_some_and(|old| old.stamp == layer.stamp);
                let same_frame = this
                    .current
                    .as_ref()
                    .is_some_and(|old| Arc::ptr_eq(&old.frame, &layer.frame));
                if same_frame {
                    this.current = Some(layer);
                    this.fade = None;
                    this.palette_pending = false;
                    canvas_background::set_artwork_palette(cx, Some(rgb), palette);
                } else if reduced || same_source {
                    Self::retire(this.current.replace(layer));
                    this.fade = None;
                    this.palette_pending = false;
                    canvas_background::set_artwork_palette(cx, Some(rgb), palette);
                } else {
                    this.previous = this.current.replace(layer);
                    this.fade = Some(Instant::now());
                    this.palette_pending = true;
                    // Activate the transparent canvas immediately even if its outgoing
                    // surface was the default base. Otherwise the opaque table would
                    // hide the first half of the initial cover arrival.
                    let old_rgb =
                        this.previous
                            .as_ref()
                            .map(|l| l.rgb)
                            .unwrap_or(if request.dark_base {
                                0x171d23
                            } else {
                                0xf5f6f8
                            });
                    let old_palette = this.previous.as_ref().and_then(|l| l.palette).or(palette);
                    canvas_background::set_artwork_palette(cx, Some(old_rgb), old_palette);
                }
                cx.notify();
            });
        }));
    }
}
impl Drop for GlobalBackground {
    fn drop(&mut self) {
        self.serial.fetch_add(1, Ordering::AcqRel);
        Self::retire(self.previous.take());
        Self::retire(self.current.take());
        if let Some(grain) = self.grain.take() {
            queue_orphan_tile_drop(grain);
        }
    }
}
impl Render for GlobalBackground {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        let scale = window.scale_factor();
        let viewport = (
            (f32::from(size.width) * scale).round().clamp(1.0, 4096.0) as u32,
            (f32::from(size.height) * scale).round().clamp(1.0, 4096.0) as u32,
            scale.max(0.1),
        );
        let artist_covering = crate::ui::library::artist_detail_view::artist_backdrop_active(cx);
        let current_rev_stale = self
            .current
            .as_ref()
            .is_some_and(|l| l.stamp.1 != l.stamp.0.revision());
        if self.viewport != Some(viewport)
            || self.paused_by_artist != artist_covering
            || self
                .desired
                .as_ref()
                .is_some_and(|r| r.revision != r.key.revision())
            || (!artist_covering && current_rev_stale)
        {
            self.viewport = Some(viewport);
            self.paused_by_artist = artist_covering;
            self.refresh(cx);
        }
        let s = &cx.global::<SettingsGlobal>().model.read(cx).interface;
        #[cfg(windows)]let wallpaper_static=s.background_mode==BackgroundMode::Wallpaper&&matches!(self.wallpaper_result.as_ref(),Some(Ok(super::background_media::Media::Image(_))));
        #[cfg(not(windows))]let wallpaper_static=false;
        let draw = !artist_covering && (matches!(s.background_mode,BackgroundMode::AutoCover | BackgroundMode::Image)||wallpaper_static);
        let grain =
            if s.background_mode == BackgroundMode::Image && s.background_image_path.is_none() {
                self.grain.clone()
            } else {
                None
            };
        let mask = f32::from(s.background_mask.min(100)) / 100.0;
        let reduced = s.reduced_motion;
        let dark_theme = {
            let bg = cx.global::<Theme>().background_primary;
            0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
        };
        let (theme_veil, veil_animating) =
            canvas_background::animated_media_theme_veil(cx, dark_theme, Instant::now());
        if veil_animating {
            window.request_animation_frame();
        }
        let video_mode=cfg!(windows)&&(s.background_mode==BackgroundMode::Video||(s.background_mode==BackgroundMode::Wallpaper&&!wallpaper_static));
        let video_blur=s.background_blur_px.min(192);
        #[cfg(windows)]let (video_frame,video_error)={
            let wallpaper_mode=s.background_mode==BackgroundMode::Wallpaper;
            let path=if wallpaper_mode{match self.wallpaper_result.as_ref(){Some(Ok(super::background_media::Media::Video(path)))=>Some(path.clone()),_=>None}}else{s.background_video_path.clone()};let mask_byte=s.background_mask.min(100);
            let album_layout=s.album_layout;let theme=cx.global::<Theme>().background_primary;
            let dark=0.2126*theme.red+0.7152*theme.green+0.0722*theme.blue<0.5;
            let models=cx.global::<Models>();let exposed=(!*models.immersive.read(cx)||canvas_background::detail_morph_active())&&!artist_covering&&!(!*models.settings_open.read(cx)&&album_layout==AlbumLayout::Mosaic&&models.switcher_model.read(cx).current()==ViewSwitchMessage::Albums);
            let frame=self.video.render(if video_mode{path.clone()}else{None},exposed,window,cx);
            if video_mode&&exposed{
                let sample_key=(path.clone(),super::global_video::revision(),viewport.0,viewport.1,mask_byte,dark,reduced);
                if self.video_sample_key.as_ref()!=Some(&sample_key){self.video_sample_key=Some(sample_key);self.video_samples=if reduced{1}else{5};self.video_sample_after=None;}
                if let Some(frame)=frame.as_ref().filter(|_|self.video_samples>0&&self.video_sample_after.is_none_or(|next|Instant::now()>=next)){
                    let request=Request{key:BackgroundSource::Image(path),revision:0,width:viewport.0,height:viewport.1,blur:0,dark_base:dark};
                    if let Some(rgb)=cover_sample(frame,&request){let pal=meliora_ui_core::util::extract_cover_palette(frame);canvas_background::set_artwork_palette(cx,Some(rgb),pal);self.video_samples-=1;self.video_sample_after=Some(Instant::now()+Duration::from_millis(if reduced{50}else{120}));}
                }
                if frame.is_none(){self.video_sample_key=None;canvas_background::set_artwork_palette(cx,None,None);}
            }else{self.video_sample_key=None;}
            (frame,if wallpaper_mode{self.wallpaper_result.as_ref().and_then(|r|r.as_ref().err()).cloned().or_else(||self.video.error().map(str::to_owned))}else{self.video.error().map(str::to_owned)})
        };
        #[cfg(not(windows))]let (video_frame,video_error):(Option<Arc<RenderImage>>,Option<String>)=(None,None);
        let error_color=cx.global::<Theme>().text_secondary;
        let linear = if reduced {
            1.0
        } else {
            self.fade
                .map(|t| (t.elapsed().as_secs_f32() / FADE.as_secs_f32()).clamp(0.0, 1.0))
                .unwrap_or(1.0)
        };
        let p = super::now_playing_morph::spline(linear, 0.645, 0.045, 0.355, 1.0);
        // Switch contrast once near the visual midpoint, avoiding a global palette
        // rebuild for every animation frame and a bright/dark flash at t=0.
        if self.palette_pending && p >= 0.5 {
            self.palette_pending = false;
            canvas_background::set_artwork_palette(
                cx,
                self.current.as_ref().map(|l| l.rgb),
                self.current.as_ref().and_then(|l| l.palette),
            );
        }
        if linear < 1.0 && draw {
            window.request_animation_frame();
        } else if self.fade.take().is_some() {
            Self::retire(self.previous.take());
        }
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .when(video_mode, |d|{
                let has_video_frame = video_frame.is_some();
                d.when_some(video_frame,|d,frame|d.child(div().absolute().inset_0().child(img(frame).size_full().object_fit(ObjectFit::Cover))).when(video_blur>0,|d|d.child(div().absolute().inset_0().backdrop_blur(px(video_blur as f32)))))
                    .when(has_video_frame, |d| d.child(div().absolute().inset_0().bg(theme_veil)))
                    .when(mask>0.,|d|d.child(div().absolute().inset_0().bg(Rgba::new(0.,0.,0.,mask))))
                    .when_some(video_error,|d,error|d.child(div().absolute().inset_0().flex().items_center().justify_center().child(div().max_w(px(480.)).px(px(20.)).text_center().text_color(error_color).text_size(px(13.)).child(error))))
            })
            .when(draw, |d| {
                let has_media_layer = self.previous.is_some() || self.current.is_some();
                d.when_some(
                    self.previous.as_ref().map(|l| l.frame.clone()),
                    |d, frame| {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .child(img(frame).size_full().object_fit(ObjectFit::Cover)),
                        )
                    },
                )
                .when_some(
                    self.current.as_ref().map(|l| l.frame.clone()),
                    |d, frame| {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .opacity(p)
                                .child(img(frame).size_full().object_fit(ObjectFit::Cover)),
                        )
                    },
                )
                .when_some(grain, |d, grain| {
                    d.child(
                        div().absolute().inset_0().opacity(0.018).child(
                            canvas(
                                |_, _, _| (),
                                move |bounds, _, window, _| {
                                    let step = super::custom_background::GRAIN_TILE_PX as f32;
                                    let nx = (f32::from(bounds.size.width) / step).ceil() as u32;
                                    let ny = (f32::from(bounds.size.height) / step).ceil() as u32;
                                    for y in 0..ny {
                                        for x in 0..nx {
                                            let tile = Bounds::new(
                                                point(
                                                    bounds.origin.x + px(x as f32 * step),
                                                    bounds.origin.y + px(y as f32 * step),
                                                ),
                                                gpui::size(px(step), px(step)),
                                            );
                                            let _ = window.paint_image(
                                                bounds,
                                                tile,
                                                Corners::default(),
                                                grain.clone(),
                                                0,
                                                false,
                                            );
                                        }
                                    }
                                },
                            )
                            .absolute()
                            .inset_0(),
                        ),
                    )
                })
                .when(has_media_layer, |d| {
                    d.child(div().absolute().inset_0().bg(theme_veil))
                })
                .when(mask > 0.0, |d| {
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .bg(Rgba::new(0.0, 0.0, 0.0, mask)),
                    )
                })
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{BackgroundSource, Request, build_layer};
    use gpui::RenderImage;
    use image::{Frame, RgbaImage, imageops::FilterType};
    use meliora_ui_core::components::managed_image::ManagedImageKey;
    use smallvec::smallvec;
    use std::sync::Arc;
    #[test]
    fn qml_cover_crossfade_is_500ms_and_monotonic() {
        use crate::ui::now_playing_morph::spline;
        assert_eq!(super::FADE.as_millis(), 500);
        let mut last = 0.0;
        for step in 0..=100 {
            let p = spline(step as f32 / 100.0, 0.645, 0.045, 0.355, 1.0);
            assert!(p >= last && p <= 1.0);
            last = p;
        }
        assert_eq!(last, 1.0);
    }
    #[test]
    fn blur_sampling_matches_full_grid_reference() {
        // Deliberate hard color boundaries and gradients. This checks the
        // actual image pipeline, not an arbitrary visual-quality rating.
        let input = RgbaImage::from_fn(320, 240, |x, y| {
            image::Rgba([
                if x < 160 { 20 } else { 230 },
                ((x * 255) / 319) as u8,
                if y < 120 { 220 } else { 25 },
                255,
            ])
        });
        let source = Arc::new(RenderImage::new(smallvec![Frame::new(input.clone())]));
        let request = Request {
            key: BackgroundSource::Artwork(ManagedImageKey::Album(1)),
            revision: 1,
            width: 320,
            height: 240,
            blur: 24,
            dark_base: false,
        };
        let layer = build_layer(source, &request).unwrap();
        let dims = layer.frame.size(0);
        let small = RgbaImage::from_raw(
            dims.width.0 as u32,
            dims.height.0 as u32,
            layer.frame.as_bytes(0).unwrap().to_vec(),
        )
        .unwrap();
        assert!(
            small.pixels().all(|p| p[3] == 255),
            "Gaussian prefilter must keep an opaque backdrop opaque"
        );
        let actual = image::imageops::resize(&small, 320, 240, FilterType::Triangle);
        let reference = image::imageops::blur(&input, 24.0);
        let mut sum = 0u64;
        let mut max = 0u8;
        for (a, b) in actual.pixels().zip(reference.pixels()) {
            for c in 0..3 {
                let diff = a[c].abs_diff(b[c]);
                sum += u64::from(diff);
                max = max.max(diff);
            }
        }
        let mean = sum as f64 / (320.0 * 240.0 * 3.0);
        println!(
            "prefilter vs full-grid intentional blur, mean abs RGB {mean:.3}/255, max {max}/255"
        );
        assert!(mean < 3.0 && max < 20, "mean={mean}, max={max}");
    }
    #[test]
    fn zero_blur_preserves_source_and_real_blur_is_bounded() {
        let input = RgbaImage::from_fn(100, 100, |x, _| {
            if x < 50 {
                image::Rgba([20, 20, 220, 255])
            } else {
                image::Rgba([220, 20, 20, 255])
            }
        });
        let source = Arc::new(RenderImage::new(smallvec![Frame::new(input)]));
        let mut request = Request {
            key: BackgroundSource::Artwork(ManagedImageKey::Album(1)),
            revision: 1,
            width: 100,
            height: 100,
            blur: 0,
            dark_base: false,
        };
        let clear = build_layer(source.clone(), &request).unwrap();
        assert!(Arc::ptr_eq(&clear.frame, &source));
        assert_eq!(clear.rgb, 0x781478);
        request.blur = 24;
        let blurred = build_layer(source, &request).unwrap();
        assert_eq!(blurred.frame.size(0).width.0, 25);
        assert_eq!(blurred.frame.size(0).height.0, 25);
        let center = &blurred.frame.as_bytes(0).unwrap()[(12 * 25 + 12) * 4..][..4];
        assert!(center[0] > 60 && center[2] > 60);
    }
}
