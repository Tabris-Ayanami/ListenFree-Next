//! Flow-album collection handoff, translated from AppShell.qml:579-625,
//! 1240-1268 and 1410-1489. Geometry is sampled from the real source card and
//! actual destination layout; the single moving cover uses the same album ID.
//! The material is our native GPU optical implementation, not the old QML
//! shader. There is no extra per-card capture or animation clock at rest.

use super::album_view::listenfree_flow::layout::CoverTarget;
use super::album_view::listenfree_flow::{FlowEvent, RectF32};
use crate::ui::components::{
    icons::{LISTENFREE_MUSIC, icon},
    managed_image::{CurrentArtwork, ManagedImageKey, managed_image},
};
use gpui::{
    AnyElement, App, Bounds, Filter, Global, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Pixels, Styled, Window, div, px, rgb, rgba,
};
use std::{
    cell::Cell,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

const TRAVEL_MS: u64 = 360;
const BRIGHT_TRAVEL_MS: u64 = 259; // AppTheme.duration(360), round(360 * .72).
const MAX_LAYOUT_WAIT: Duration = Duration::from_millis(240);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Frame {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
}
impl Frame {
    pub fn new(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Self {
        Self { x, y, w, h, radius }
    }
    pub fn from_bounds(b: Bounds<Pixels>, radius: f32) -> Self {
        Self::new(
            b.origin.x.into(),
            b.origin.y.into(),
            b.size.width.into(),
            b.size.height.into(),
            radius,
        )
    }
    fn from_flow(r: RectF32, radius: f32) -> Self {
        Self::new(r.x, r.y, r.width, r.height, radius)
    }
    pub fn relative_to(self, origin: Self) -> Self {
        Self::new(
            self.x - origin.x,
            self.y - origin.y,
            self.w,
            self.h,
            self.radius,
        )
    }
    pub fn valid(self) -> bool {
        [self.x, self.y, self.w, self.h, self.radius]
            .iter()
            .all(|v| v.is_finite())
            && self.w > 1.
            && self.h > 1.
            && self.radius >= 0.
    }
    pub fn within(self, w: f32, h: f32) -> bool {
        self.valid()
            && w > 1.
            && h > 1.
            && self.x >= -0.5
            && self.y >= -0.5
            && self.x + self.w <= w + 0.5
            && self.y + self.h <= h + 0.5
    }
    pub fn mix(self, to: Self, t: f32) -> Self {
        let v = |a, b| a + (b - a) * t;
        Self::new(
            v(self.x, to.x),
            v(self.y, to.y),
            v(self.w, to.w),
            v(self.h, to.h),
            v(self.radius, to.radius),
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Geometry {
    pub surface: Frame,
    pub artwork: Frame,
}
impl Geometry {
    pub fn mix(self, to: Self, p: f32) -> Self {
        Self {
            surface: self.surface.mix(to.surface, p),
            artwork: self.artwork.mix(to.artwork, p),
        }
    }
    pub fn valid_in(self, w: f32, h: f32) -> bool {
        self.surface.within(w, h) && self.artwork.within(w, h)
    }
}
/// Convert the actual prepainted cover to page coordinates. A stale measure
/// after resizing, virtualized/offscreen header, or clipped cover is not a
/// valid transition destination.
pub(super) fn measured_target(
    page: Frame,
    measured: (f32, f32),
    surface: Frame,
    absolute_artwork: Frame,
) -> Option<Geometry> {
    if !page.valid() || (page.w - measured.0).abs() > 0.5 || (page.h - measured.1).abs() > 0.5 {
        return None;
    }
    let artwork = absolute_artwork.relative_to(page);
    let result = Geometry { surface, artwork };
    if !result.valid_in(measured.0, measured.1)
        || artwork.x < surface.x - 0.5
        || artwork.y < surface.y - 0.5
        || artwork.x + artwork.w > surface.x + surface.w + 0.5
        || artwork.y + artwork.h > surface.y + surface.h + 0.5
    {
        return None;
    }
    Some(result)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Source {
    pub album_id: i64,
    pub geometry: Geometry,
    pub viewport: (f32, f32),
    pub cover_pixels: u32,
}
impl Source {
    pub fn from_event(ev: &FlowEvent, viewport: (f32, f32)) -> Option<Self> {
        let FlowEvent::OpenAlbumRequested {
            binding,
            source_frame,
            source_artwork,
            cover_pixel_size,
            cover_target,
            ..
        } = ev
        else {
            return None;
        };
        // Production SQLite Flow uses this exact identity; don't animate a
        // private external path or a different cover across routes.
        if !matches!(cover_target,CoverTarget::LibraryAlbum(id) if *id==binding.album_id) {
            return None;
        }
        let geometry = Geometry {
            surface: Frame::from_flow(*source_frame, 24.),
            artwork: Frame::from_flow(*source_artwork, 18.),
        };
        Some(Self {
            album_id: binding.album_id,
            geometry,
            viewport,
            cover_pixels: *cover_pixel_size,
        })
    }
    pub fn can_animate(self) -> bool {
        self.geometry.valid_in(self.viewport.0, self.viewport.1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Waiting(Instant),
    Opening(Instant),
    Open,
    Closing(Instant),
    Closed,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Sample {
    pub progress: f32,
    pub active: bool,
    pub closed: bool,
}
impl Sample {
    pub fn content_opacity(self) -> f32 {
        ((self.progress - 0.25) / 0.75).clamp(0., 1.)
    }
}
pub(super) struct Motion {
    phase: Phase,
    duration: Duration,
}
impl Motion {
    pub fn new(now: Instant, reduced: bool, bright: bool) -> Self {
        Self {
            phase: if reduced {
                Phase::Open
            } else {
                Phase::Waiting(now)
            },
            duration: Duration::from_millis(if bright { BRIGHT_TRAVEL_MS } else { TRAVEL_MS }),
        }
    }
    pub fn is_open(&self) -> bool {
        matches!(self.phase, Phase::Open)
    }
    pub fn is_closed(&self) -> bool {
        matches!(self.phase, Phase::Closed)
    }
    pub fn closing(&self) -> bool {
        matches!(self.phase, Phase::Closing(_) | Phase::Closed)
    }
    pub fn begin_close(&mut self, now: Instant, bright: bool) -> bool {
        if !self.is_open() {
            return false;
        }
        self.duration = Duration::from_millis(if bright { BRIGHT_TRAVEL_MS } else { TRAVEL_MS });
        self.phase = Phase::Closing(now);
        true
    }
    pub fn sample(&mut self, now: Instant, target_ready: bool, reduced: bool) -> Sample {
        if reduced {
            self.phase = if self.closing() {
                Phase::Closed
            } else {
                Phase::Open
            };
        }
        if let Phase::Waiting(since) = self.phase {
            if target_ready {
                self.phase = Phase::Opening(now);
            } else if now.saturating_duration_since(since) >= MAX_LAYOUT_WAIT {
                self.phase = Phase::Open;
            }
        }
        match self.phase {
            Phase::Waiting(_) => Sample {
                progress: 0.,
                active: true,
                closed: false,
            },
            Phase::Opening(start) | Phase::Closing(start) => {
                let closing = self.closing();
                let t = now.saturating_duration_since(start).as_secs_f32()
                    / self.duration.as_secs_f32();
                if t >= 1. {
                    self.phase = if closing { Phase::Closed } else { Phase::Open };
                    return self.sample(now, true, false);
                }
                // QML Easing.OutCubic applies to the travel fraction in each direction.
                let q = 1. - (1. - t.clamp(0., 1.)).powi(3);
                Sample {
                    progress: if closing { 1. - q } else { q },
                    active: true,
                    closed: false,
                }
            }
            Phase::Open => Sample {
                progress: 1.,
                active: false,
                closed: false,
            },
            Phase::Closed => Sample {
                progress: 0.,
                active: false,
                closed: true,
            },
        }
    }
}

/// Single GPU optical surface for the moving frame and settled detail. QML
/// palette/shape preserved; body is live backdrop (one capture) instead of
/// opaque gradient. Stronger blur/tint at detail protects dense bright text.
pub(super) fn glass(frame: Frame, dark: bool, progress: f32) -> AnyElement {
    let p = progress.clamp(0., 1.);
    let mut tint = rgba(if dark { 0x47535db1 } else { 0x777f848a });
    let target = rgba(if dark { 0x303b45bd } else { 0x4e5962b2 });
    let mix = |a, b| a + (b - a) * p;
    tint.red = mix(tint.red, target.red);
    tint.green = mix(tint.green, target.green);
    tint.blue = mix(tint.blue, target.blue);
    tint.alpha = mix(tint.alpha, target.alpha);
    let radius = frame.radius.min(frame.w.min(frame.h) * 0.5).max(0.);
    div()
        .absolute()
        .left(px(frame.x))
        .top(px(frame.y))
        .w(px(frame.w))
        .h(px(frame.h))
        .child(
            div()
                .absolute()
                .left_0()
                .top(px(7.))
                .w_full()
                .h_full()
                .rounded(px(radius))
                .bg(rgba(if dark { 0x0000002d } else { 0x00000015 }))
                .opacity(0.4 + 0.6 * p),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(radius))
                .backdrop_filter(vec![Filter::LiquidGlass {
                    blur: px(12. + 24. * p),
                    edge: px(9. + 3. * p),
                    thickness: px(11. + 3. * p),
                    reflection: 0.45 + 0.18 * p,
                    light_x: Filter::DEFAULT_GLASS_LIGHT_X,
                }])
                .bg(tint)
                .border_1()
                .border_color(rgba(0xffffff72)),
        )
        .into_any_element()
}

pub(super) fn artwork(frame: Frame, source: Source, captured: &CurrentArtwork) -> AnyElement {
    let radius = frame.radius.min(frame.w.min(frame.h) * 0.5).max(0.);
    let glyph = (frame.w.min(frame.h) * 0.5).min(30.).max(1.);
    let key = ManagedImageKey::Album(source.album_id);
    let fallback = captured.for_key(&key);
    div()
        .id("collection-morph-artwork")
        .absolute()
        .left(px(frame.x))
        .top(px(frame.y))
        .w(px(frame.w))
        .h(px(frame.h))
        .rounded(px(radius))
        .overflow_hidden()
        .bg(rgb(0x8597a5))
        .flex()
        .items_center()
        .justify_center()
        .child(
            icon(LISTENFREE_MUSIC)
                .size(px(glyph))
                .text_color(rgba(0xffffffe0)),
        )
        .child(
            div().absolute().inset_0().child(
                managed_image(("collection-morph-cover", source.album_id as u64), key)
                    .fallback_frame(fallback)
                    .size_full()
                    .rounded(px(radius))
                    .thumb_max(source.cover_pixels)
                    .object_fit(ObjectFit::Cover),
            ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn original_out_cubic_travel_waits_for_actual_geometry_and_closes_to_zero() {
        let t = Instant::now();
        let mut m = Motion::new(t, false, false);
        assert_eq!(m.sample(t, false, false).progress, 0.);
        assert_eq!(
            m.sample(t + Duration::from_millis(30), true, false)
                .progress,
            0.
        );
        let half = m.sample(t + Duration::from_millis(210), true, false);
        assert!((half.progress - 0.875).abs() < 1e-5);
        assert!(half.content_opacity() > 0.8);
        let open = m.sample(t + Duration::from_millis(390), true, false);
        assert_eq!(open.progress, 1.);
        assert!(!open.active);
        assert!(m.begin_close(t + Duration::from_millis(500), false));
        assert!(
            (m.sample(t + Duration::from_millis(680), true, false)
                .progress
                - 0.125)
                .abs()
                < 1e-5
        );
        assert!(m.sample(t + Duration::from_millis(860), true, false).closed);
    }
    #[::core::prelude::v1::test]
    fn bright_clock_uses_original_rounded_duration_and_rejects_early_close() {
        let t = Instant::now();
        let mut m = Motion::new(t, false, true);
        assert!(!m.begin_close(t, true));
        assert!(m.sample(t, true, false).active);
        assert!(m.sample(t + Duration::from_millis(258), true, false).active);
        assert!(!m.is_open());
        assert!(!m.sample(t + Duration::from_millis(259), true, false).active);
        assert!(m.begin_close(t + Duration::from_millis(300), true));
        assert!(m.sample(t + Duration::from_millis(559), true, false).closed);
    }

    #[::core::prelude::v1::test]
    fn actual_target_handles_sidebar_offset_resize_and_scrolled_cover() {
        let page = Frame::new(216., 58., 984., 602., 0.);
        let surface = Frame::new(80., 48., 824., 426., 24.);
        let absolute = Frame::new(320., 130., 178., 178., 18.);
        let target = measured_target(page, (984., 602.), surface, absolute).unwrap();
        assert_eq!(target.artwork, Frame::new(104., 72., 178., 178., 18.));
        assert!(measured_target(page, (900., 602.), surface, absolute).is_none());
        assert!(
            measured_target(
                page,
                (984., 602.),
                surface,
                Frame::new(320., -130., 178., 178., 18.)
            )
            .is_none()
        );
        assert!(
            measured_target(
                page,
                (984., 602.),
                surface,
                Frame::new(220., 62., 178., 178., 18.)
            )
            .is_none()
        );
    }

    #[::core::prelude::v1::test]
    fn missing_layout_and_reduced_motion_do_not_leave_hidden_content() {
        let t = Instant::now();
        let mut m = Motion::new(t, false, true);
        assert!(m.sample(t, false, false).active);
        assert!(!m.sample(t + MAX_LAYOUT_WAIT, false, false).active);
        assert!(m.begin_close(t + Duration::from_secs(1), true));
        assert!(m.sample(t + Duration::from_secs(1), true, true).closed);
        let mut reduced = Motion::new(t, true, false);
        assert_eq!(reduced.sample(t, false, true).progress, 1.);
    }
    #[::core::prelude::v1::test]
    fn captured_source_uses_selected_album_identity_and_actual_projected_bounds() {
        use super::super::album_view::listenfree_flow::{
            FlowAlbumItem, FlowConfig, FlowGeometryMode, FlowSnapshot, FlowState,
        };
        use std::sync::Arc;
        let mut flow = FlowState::new(FlowConfig::default());
        flow.set_viewport(1100., 730.);
        flow.sync_snapshot(
            FlowSnapshot {
                generation: 1,
                filter_text: String::new(),
                albums: Arc::from([
                    FlowAlbumItem {
                        album_id: 11,
                        title: "same".into(),
                        artist: "a".into(),
                        color_rgb: None,
                        cover_uri: None,
                        request_artwork: true,
                    },
                    FlowAlbumItem {
                        album_id: 92,
                        title: "same".into(),
                        artist: "b".into(),
                        color_rgb: None,
                        cover_uri: None,
                        request_artwork: true,
                    },
                ]),
            },
            0.,
        );
        flow.set_geometry_mode(FlowGeometryMode::Projected3D);
        let id = flow.selected_album_id().unwrap();
        let event = flow.activate_selected().unwrap();
        let source = Source::from_event(&event, (1100., 730.)).unwrap();
        assert_eq!(source.album_id, id);
        assert!(source.can_animate());
        if let FlowEvent::OpenAlbumRequested { source_artwork, .. } = event {
            assert_eq!(
                source.geometry.artwork,
                Frame::from_flow(source_artwork, 18.)
            );
        } else {
            panic!("expected open event");
        }
        assert!(
            !Source {
                viewport: (100., 100.),
                ..source
            }
            .can_animate()
        );
    }
    #[::core::prelude::v1::test]
    fn coordinates_interpolate_exact_endpoints_and_reject_clipped_anchors() {
        let a = Frame::new(10., 20., 200., 200., 18.);
        let b = Frame::new(40., 12., 300., 300., 18.);
        assert_eq!(a.mix(b, 0.), a);
        assert_eq!(a.mix(b, 1.), b);
        assert!(a.within(500., 500.));
        assert!(!a.within(200., 200.));
        assert!(!Frame::new(f32::NAN, 0., 30., 30., 10.).valid());
    }

    #[::core::prelude::v1::test]
    fn grid_cover_flight_interpolates_smoothly_and_honors_reduced_motion() {
        let from = Frame::new(100., 220., 132., 132., 13.2);
        let to = Frame::new(32., 40., 160., 160., 16.0);
        let (f0, op0, done0) = sample_grid_cover_flight(from, to, 0.0, 500.0, false);
        assert_eq!(f0, from);
        assert_eq!(op0, 0.0);
        assert!(!done0);

        let (fmid, op_mid, done_mid) = sample_grid_cover_flight(from, to, 250.0, 500.0, false);
        assert!(!done_mid);
        assert!(fmid.x < from.x && fmid.x > to.x);
        assert!(op_mid > 0.0 && op_mid < 1.0);

        let (fend, op_end, done_end) = sample_grid_cover_flight(from, to, 500.0, 500.0, false);
        assert_eq!(fend, to);
        assert_eq!(op_end, 1.0);
        assert!(done_end);

        let (fsnap, op_snap, done_snap) = sample_grid_cover_flight(from, to, 1.0, 500.0, true);
        assert_eq!(fsnap, to);
        assert_eq!(op_snap, 1.0);
        assert!(done_snap);
    }
}

// ---------------------------------------------------------------------------
// Grid -> Detail shared-element cover flight (`AppShell.qml:1428-1495`)
// ---------------------------------------------------------------------------

const GRID_FLIGHT_MS: f32 = 500.0;
const GRID_ARM_WINDOW: Duration = Duration::from_millis(350);

static GRID_FLIGHT_SERIAL: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
struct PendingGridSource {
    bounds: Bounds<Pixels>,
    radius: f32,
    artwork: ManagedImageKey,
    armed_at: Instant,
}

#[derive(Clone)]
struct ActiveGridFlight {
    id: u64,
    route: crate::ui::library::ViewSwitchMessage,
    source_bounds: Bounds<Pixels>,
    source_radius: f32,
    artwork: ManagedImageKey,
    target_probe: Rc<Cell<Option<(Bounds<Pixels>, f32)>>>,
    started: Instant,
    duration_ms: f32,
}

#[derive(Default)]
struct GridCoverMorphGlobal {
    clicked_bounds: Option<(Bounds<Pixels>, f32, Instant)>,
    pending: Option<PendingGridSource>,
    active: Option<ActiveGridFlight>,
}
impl Global for GridCoverMorphGlobal {}

/// Records the window-space bounds of the cover card that was just clicked so
/// decoupled hosts (like `OnlinePlaylistHost` -> `OnlineCatalog::open_detail`)
/// can arm the shared-element flight once the catalog item's artwork URL is resolved.
pub(crate) fn remember_clicked_cover_bounds(
    source_bounds: Option<Bounds<Pixels>>,
    source_radius: f32,
    cx: &mut App,
) {
    let Some(bounds) = source_bounds else {
        return;
    };
    if !Frame::from_bounds(bounds, source_radius).valid() {
        return;
    }
    if !cx.has_global::<GridCoverMorphGlobal>() {
        cx.set_global(GridCoverMorphGlobal::default());
    }
    cx.global_mut::<GridCoverMorphGlobal>().clicked_bounds =
        Some((bounds, source_radius, Instant::now()));
}

/// Arms the grid cover morph using the most recently clicked card bounds (if
/// recorded within `GRID_ARM_WINDOW`) and updates `Models::route_artwork` for
/// the 500ms background crossfade.
pub(crate) fn arm_grid_cover_morph_from_remembered(
    artwork: Option<ManagedImageKey>,
    cx: &mut App,
) {
    let remembered = cx
        .try_global::<GridCoverMorphGlobal>()
        .and_then(|g| g.clicked_bounds)
        .filter(|(_, _, at)| at.elapsed() <= GRID_ARM_WINDOW);
    if cx.has_global::<GridCoverMorphGlobal>() {
        cx.global_mut::<GridCoverMorphGlobal>().clicked_bounds = None;
    }
    let (bounds, radius) = match remembered {
        Some((b, r, _)) => (Some(b), r),
        None => (None, 14.0),
    };
    arm_grid_cover_morph(bounds, radius, artwork, cx);
}

/// Pure helper sampling the 500ms `[0.4, 0.0, 0.2, 1.0]` shared-element flight
/// and `AppShell.qml:1464` detail content fade `((p - 0.25) / 0.75).clamp(0, 1)`.
pub(crate) fn sample_grid_cover_flight(
    from: Frame,
    to: Frame,
    elapsed_ms: f32,
    duration_ms: f32,
    reduced: bool,
) -> (Frame, f32, bool) {
    if reduced || !duration_ms.is_finite() || duration_ms <= 0.0 || elapsed_ms >= duration_ms {
        return (to, 1.0, true);
    }
    let linear = (elapsed_ms.max(0.0) / duration_ms).clamp(0.0, 1.0);
    let eased = crate::ui::now_playing_morph::spline(linear, 0.4, 0.0, 0.2, 1.0);
    let content_opacity = ((eased - 0.25) / 0.75).clamp(0.0, 1.0);
    (from.mix(to, eased), content_opacity, linear >= 1.0)
}

/// Captures a clicked grid card's cover bounds and artwork immediately before
/// route navigation, and pre-updates `Models::route_artwork` so the global
/// background begins its 500ms crossfade on frame 0.
pub(crate) fn arm_grid_cover_morph(
    source_bounds: Option<Bounds<Pixels>>,
    source_radius: f32,
    artwork: Option<ManagedImageKey>,
    cx: &mut App,
) {
    if let Some(key) = artwork.clone() {
        let route_artwork = cx.global::<crate::ui::models::Models>().route_artwork.clone();
        if route_artwork.read(cx).as_ref() != Some(&key) {
            route_artwork.write(cx, Some(key));
        }
    }
    let (Some(bounds), Some(artwork)) = (source_bounds, artwork) else {
        return;
    };
    if !Frame::from_bounds(bounds, source_radius).valid() {
        return;
    }
    if !cx.has_global::<GridCoverMorphGlobal>() {
        cx.set_global(GridCoverMorphGlobal::default());
    }
    cx.global_mut::<GridCoverMorphGlobal>().pending = Some(PendingGridSource {
        bounds,
        radius: source_radius,
        artwork,
        armed_at: Instant::now(),
    });
}

/// Promotes a freshly armed card source into an active shared-element flight
/// when `Library` lands on a detail route (`Playlist`, `OnlineCollection`,
/// or Grid `Release`).
pub(crate) fn activate_grid_cover_morph(
    destination: crate::ui::library::ViewSwitchMessage,
    cx: &mut App,
) -> bool {
    if !cx.has_global::<GridCoverMorphGlobal>() {
        return false;
    }
    let pending = cx.global_mut::<GridCoverMorphGlobal>().pending.take();
    let Some(pending) = pending else {
        cx.global_mut::<GridCoverMorphGlobal>().active = None;
        return false;
    };
    if pending.armed_at.elapsed() > GRID_ARM_WINDOW {
        cx.global_mut::<GridCoverMorphGlobal>().active = None;
        return false;
    }
    let reduced = crate::ui::util::reduced_motion_enabled(cx);
    if reduced {
        cx.global_mut::<GridCoverMorphGlobal>().active = None;
        return false;
    }
    let style = crate::ui::util::motion_style(cx);
    let duration_ms = style.duration_ms(GRID_FLIGHT_MS as u64) as f32;
    let id = GRID_FLIGHT_SERIAL.fetch_add(1, Ordering::Relaxed);
    cx.global_mut::<GridCoverMorphGlobal>().active = Some(ActiveGridFlight {
        id,
        route: destination,
        source_bounds: pending.bounds,
        source_radius: pending.radius,
        artwork: pending.artwork,
        target_probe: Rc::new(Cell::new(None)),
        started: Instant::now(),
        duration_ms,
    });
    true
}

pub(crate) fn cancel_grid_cover_morph(cx: &mut App) {
    if cx.has_global::<GridCoverMorphGlobal>() {
        let g = cx.global_mut::<GridCoverMorphGlobal>();
        g.clicked_bounds = None;
        g.pending = None;
        g.active = None;
    }
}

/// Returns `true` while an active cover flight is flying into `route`'s header
/// cover so the destination header hides its static copy (`opacity(0)`).
pub(crate) fn is_target_cover_hidden(
    route: crate::ui::library::ViewSwitchMessage,
    cx: &App,
) -> bool {
    cx.try_global::<GridCoverMorphGlobal>()
        .and_then(|g| g.active.as_ref())
        .is_some_and(|flight| flight.route == route)
}

/// Reports the real measured window-space bounds of a detail page header cover.
pub(crate) fn report_target_cover_bounds(
    route: crate::ui::library::ViewSwitchMessage,
    bounds: Bounds<Pixels>,
    radius: f32,
    cx: &App,
) {
    if let Some(flight) = cx
        .try_global::<GridCoverMorphGlobal>()
        .and_then(|g| g.active.as_ref())
        .filter(|f| f.route == route)
    {
        if Frame::from_bounds(bounds, radius).valid() {
            flight.target_probe.set(Some((bounds, radius)));
        }
    }
}

/// Samples and renders the active shared-element cover flight over `Library`.
/// Returns `Some((detail_content_opacity, flying_cover_overlay))` while flying.
pub(crate) fn render_grid_cover_morph(
    current_route: crate::ui::library::ViewSwitchMessage,
    library_bounds: Option<Bounds<Pixels>>,
    window: &mut Window,
    cx: &mut App,
) -> Option<(f32, AnyElement)> {
    let flight = cx
        .try_global::<GridCoverMorphGlobal>()
        .and_then(|g| g.active.clone())?;
    if flight.route != current_route {
        cx.global_mut::<GridCoverMorphGlobal>().active = None;
        return None;
    }
    let lib_bounds = library_bounds?;
    let lib_frame = Frame::from_bounds(lib_bounds, 0.0);
    if !lib_frame.valid() {
        return None;
    }
    let from = Frame::from_bounds(flight.source_bounds, flight.source_radius).relative_to(lib_frame);
    let to = if let Some((tb, tr)) = flight.target_probe.get() {
        Frame::from_bounds(tb, tr).relative_to(lib_frame)
    } else {
        // Fallback matching `CollectionPage.qml` header cover (`x=32, y=40, 160×160, r=16`)
        // until the first paint probe reports the exact measured rect.
        Frame::new(32.0, 40.0, 160.0, 160.0, 16.0)
    };
    let reduced = crate::ui::util::reduced_motion_enabled(cx);
    let elapsed_ms = flight.started.elapsed().as_secs_f32() * 1000.0;
    let (cur, content_opacity, done) =
        sample_grid_cover_flight(from, to, elapsed_ms, flight.duration_ms, reduced);
    if done {
        cx.global_mut::<GridCoverMorphGlobal>().active = None;
        return None;
    }
    window.request_animation_frame();
    let thumb_pixels = (cur.w.max(cur.h) * window.scale_factor()).round().clamp(128.0, 640.0) as u32;
    let overlay = div()
        .id(("grid-cover-morph-flight", flight.id))
        .absolute()
        .left(px(cur.x))
        .top(px(cur.y))
        .w(px(cur.w))
        .h(px(cur.h))
        .rounded(px(cur.radius))
        .overflow_hidden()
        .shadow_md()
        .bg(rgb(0x8597a5))
        .flex()
        .items_center()
        .justify_center()
        .child(
            icon(LISTENFREE_MUSIC)
                .size(px((cur.w * 0.25).clamp(20.0, 44.0)))
                .text_color(rgba(0xffffffe0)),
        )
        .child(
            div().absolute().inset_0().child(
                managed_image(("grid-cover-morph-art", flight.id), flight.artwork)
                    .size_full()
                    .rounded(px(cur.radius))
                    .thumb_max(thumb_pixels)
                    .object_fit(ObjectFit::Cover),
            ),
        )
        .into_any_element();
    Some((content_opacity, overlay))
}
