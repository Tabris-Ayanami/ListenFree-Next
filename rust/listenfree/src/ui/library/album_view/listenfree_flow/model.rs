//! Controlled state, bounded ±4 delegate window, animation driver, snapshot
//! generation/token invalidation, and GPU render callback payloads for
//! ListenFree's original Cover Flow album view (`appearance.albumLayout = "Flow"`).
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/LibraryPage.qml` (lines 1-68, 95-130, 132-151,
//!   170-188, 215-449, 489-495)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 80-86)
//! - `music_player_desktop/pages/SettingsPage.qml` (line 848)
//!
//! Zero GPUI or external crate dependencies so this module compiles and tests
//! standalone under `rustc --edition=2024 --test -D warnings`.

use std::sync::Arc;

use super::layout::{
    self, ANGLE_DURATION_MS, CARD_CORNER_RADIUS, COVER_CORNER_RADIUS, CoverTarget,
    DEFAULT_COLLECTION_TINT_RGB, DEFAULT_PERSPECTIVE_DISTANCE_PX, DEFAULT_SELECTED_INDEX,
    DELEGATE_WINDOW_RADIUS, FlowEasing, FlowLocale, FlowMetrics, FlowQuad, FlowStrings,
    HOVER_BEZIER, HOVER_DURATION_MS, HOVER_SCALE, INTERACTIVE_RADIUS, LOADER_ACTIVE_RADIUS,
    MOTION_BEZIER, MOTION_DURATION_MS, OPACITY_DURATION_MS, PointF32, REFLECTION_LAYER_OPACITY,
    REFLECTION_SOURCE_RADIUS, RectF32, SizeF32,
};

// ---------------------------------------------------------------------------
// Host-supplied snapshots & configuration
// ---------------------------------------------------------------------------

/// One real album entry supplied by the host library snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FlowAlbumItem {
    /// Stable SQLite/library album ID. Never grouped or matched by title string.
    pub album_id: i64,
    pub title: String,
    pub artist: String,
    /// Optional accent tint RGB (`0xRR_GG_BB`) passed to `collectionTransitionRequested`
    /// (`LibraryPage.qml:367`, defaults to `#efb52c`).
    pub color_rgb: Option<u32>,
    /// Optional local/bundled cover URI. Network `http(s)://` / `image://` URIs are
    /// ignored by this non-networking local component.
    pub cover_uri: Option<String>,
    /// When `false`, skips cover lookup and renders only the placeholder backing.
    pub request_artwork: bool,
}

/// Filtered album snapshot injected by the host (`Arc<[FlowAlbumItem]>` + `generation`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowSnapshot {
    pub generation: u64,
    pub filter_text: String,
    pub albums: Arc<[FlowAlbumItem]>,
}

impl FlowSnapshot {
    pub fn empty(generation: u64) -> Self {
        Self {
            generation,
            filter_text: String::new(),
            albums: Arc::from([]),
        }
    }
}

/// Display, motion, persistence, and camera preferences injected by the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowConfig {
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub dpr: f32,
    pub dark_mode: bool,
    pub canvas_dark: bool,
    pub locale: FlowLocale,
    /// Mirrors `albumFlowEnabled: section === "albums" && !albumGridLayout` (`LibraryPage.qml:42`)
    /// extended for `Mosaic` exclusion (`appearance.albumLayout == "Flow"`).
    pub flow_enabled: bool,
    pub motion_enabled: bool,
    pub bright_motion_style: bool,
    pub reduced_motion: bool,
    /// Mirrors `list.rememberScrollPosition` (`LibraryPage.qml:30, 36, 64`).
    pub remember_scroll_position: bool,
    /// Mirrors `scroll.library.albumIndex` (`LibraryPage.qml:31`, default `1`).
    pub remembered_album_index: usize,
    /// Configurable camera distance for true Y-axis perspective quad projection.
    pub perspective_distance_px: f32,
}

impl Default for FlowConfig {
    fn default() -> Self {
        Self {
            viewport_width: 1000.0,
            viewport_height: 700.0,
            dpr: 1.0,
            dark_mode: false,
            canvas_dark: false,
            locale: FlowLocale::ZhCn,
            flow_enabled: true,
            motion_enabled: true,
            bright_motion_style: false,
            reduced_motion: false,
            remember_scroll_position: true,
            remembered_album_index: DEFAULT_SELECTED_INDEX,
            perspective_distance_px: DEFAULT_PERSPECTIVE_DISTANCE_PX,
        }
    }
}

impl FlowConfig {
    fn sanitized(mut self) -> Self {
        self.viewport_width = layout::finite_non_negative(self.viewport_width);
        self.viewport_height = layout::finite_non_negative(self.viewport_height);
        self.dpr = layout::sanitize_dpr(self.dpr);
        self.perspective_distance_px =
            layout::sanitize_perspective_distance(self.perspective_distance_px);
        self
    }

    fn motion_duration(&self, base_ms: f32) -> f64 {
        layout::effective_duration_ms(
            base_ms,
            self.motion_enabled,
            self.bright_motion_style,
            self.reduced_motion,
        )
    }
}

/// Saved navigation state mirroring `LibraryPage.qml:67-76`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlowNavigationState {
    pub album_index: usize,
    pub album_id: Option<i64>,
}

/// Immutable render-time identity captured by every card element, click handler,
/// hover handler, and emitted event so late callbacks after a reorder, filter,
/// or snapshot change are deterministically rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FlowCardBinding {
    pub album_id: i64,
    pub album_index: usize,
    pub generation: u64,
    pub snapshot_token: u64,
}

/// Geometry space actively rendered for a Cover Flow card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlowGeometryMode {
    /// Planar unprojected GPUI fallback (`unprojected_bounds` / `artwork_unprojected_rect`).
    #[default]
    FlatFallback,
    /// True Y-axis 3D perspective quad (`corners` / `artwork_corners`).
    Projected3D,
}

/// Compact hit-test entry for one interactive card in `#albumFlow`-local coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowCardHitTarget {
    pub binding: FlowCardBinding,
    pub z_index: i32,
    pub interactive: bool,
    pub clip_rect: RectF32,
    pub geometry_mode: FlowGeometryMode,
    pub unprojected_bounds: RectF32,
    pub projected_corners: FlowQuad,
}

impl FlowCardHitTarget {
    /// Returns `true` when `point` falls inside `#albumFlow`'s clip bounds and
    /// inside this interactive card's active geometry (projected quad or flat rect).
    pub fn contains_point(self, point: PointF32) -> bool {
        if !self.interactive || !self.clip_rect.contains_point(point) {
            return false;
        }
        match self.geometry_mode {
            FlowGeometryMode::FlatFallback => self.unprojected_bounds.contains_point(point),
            FlowGeometryMode::Projected3D => self.projected_corners.contains_point(point),
        }
    }
}

/// Returns the topmost interactive hit target containing `point`, matching the
/// exact reverse of back-to-front paint order `(z_index, album_index)`.
///
/// Independent of slice ordering so callers never rely on pre-sorted inputs.
pub fn hit_test_targets(targets: &[FlowCardHitTarget], point: PointF32) -> Option<FlowCardHitTarget> {
    let mut best: Option<FlowCardHitTarget> = None;
    for &target in targets {
        if !target.contains_point(point) {
            continue;
        }
        let key = (target.z_index, target.binding.album_index);
        if best.is_none_or(|prev| key > (prev.z_index, prev.binding.album_index)) {
            best = Some(target);
        }
    }
    best
}

/// Events emitted by [`FlowState`] toward the host (always dispatched via `cx.defer`
/// inside `ListenFreeAlbumFlow`).
#[derive(Clone, Debug, PartialEq)]
pub enum FlowEvent {
    SelectionChanged {
        binding: FlowCardBinding,
        previous_album_id: Option<i64>,
    },
    /// Mirrors `backendSettingsController.setValue("scroll.library.albumIndex", selectedAlbumIndex)`
    /// (`LibraryPage.qml:35-38`). `is_filtered` lets hosts decide whether to skip overwriting
    /// the unfiltered scroll anchor when `filterText` is active.
    PersistAlbumIndex {
        album_index: usize,
        album_id: i64,
        generation: u64,
        is_filtered: bool,
    },
    /// Mirrors `prepareCollectionTransition("Album", ...)` (`LibraryPage.qml:139-151, 365-370`).
    ///
    /// All rectangles and quads are expressed in page coordinates (including
    /// `FLOW_TOP_Y = 82.0`), matching `mappedRect(item)` relative to `LibraryPage`.
    /// Both flat fallback and true perspective-projected geometries are always
    /// supplied; `source_frame` and `source_artwork` resolve to whichever mode
    /// matches `geometry_mode` so neither flat fallback nor GPU perspective jumps
    /// on transition start (including mid-animation opens).
    OpenAlbumRequested {
        binding: FlowCardBinding,
        title: String,
        artist: String,
        tint_rgb: u32,
        cover_target: CoverTarget,
        cover_pixel_size: u32,
        geometry_mode: FlowGeometryMode,
        angle_deg: f32,
        source_frame: RectF32,
        source_artwork: RectF32,
        flat_source_frame: RectF32,
        flat_source_artwork: RectF32,
        /// Original LibraryPage.qml:132–137 maps only the top-left and
        /// bottom-right endpoints. The full quad remains available separately
        /// for actual GPU rendering, clipping and hit testing.
        projected_source_frame: RectF32,
        /// Original mappedRect of the artwork's two projected diagonal endpoints.
        projected_source_artwork: RectF32,
        projected_frame_corners: FlowQuad,
        projected_artwork_corners: FlowQuad,
    },
}

// ---------------------------------------------------------------------------
// GPU perspective & reflection callback payload contracts
// ---------------------------------------------------------------------------

/// Complete geometric, styling, and asset payload for Dot's GPU ±28° Y-axis
/// perspective card renderer. Contains exact 3D-projected corners, angle, center,
/// clip rect, and shared cover decode target so no planar skew/shear fallback is
/// ever required once the GPU backend is attached.
#[derive(Clone, Debug, PartialEq)]
pub struct FlowCardRenderPayload {
    pub binding: FlowCardBinding,
    pub relative_index: i64,
    pub distance: usize,
    pub is_active: bool,
    pub interactive: bool,
    /// Visual loader mounts for `distance <= 3` (`LibraryPage.qml:297`).
    pub visual_loaded: bool,
    pub z_index: i32,
    /// Center of the card in `albumFlow`-local logical coordinates.
    pub center: PointF32,
    /// Card width/height after spatial scale AND hover scale (`effective_scale`).
    pub local_size: SizeF32,
    /// Unprojected axis-aligned bounds in `albumFlow`-local logical coordinates.
    pub unprojected_bounds: RectF32,
    /// Clip bounds of `#albumFlow` (`(0, 0, flow_width, flow_height)`).
    pub clip_rect: RectF32,
    /// Animated Y-axis rotation angle in degrees (`+28.0` left, `0.0` center, `-28.0` right).
    pub angle_deg: f32,
    /// Animated spatial scale (`1.0 / 0.88 / 0.76 / 0.68`).
    pub scale: f32,
    /// Animated hover scale (`1.0` resting, `1.016` hovered).
    pub hover_scale: f32,
    /// `scale * hover_scale` already applied to `local_size`, `corners`, and `artwork_corners`.
    pub effective_scale: f32,
    /// Animated card opacity (`1.0 / 0.86 / 0.50 / 0.0`).
    pub opacity: f32,
    pub perspective_distance_px: f32,
    /// True pinhole-projected card corners in `albumFlow`-local logical coordinates.
    pub corners: FlowQuad,
    /// True pinhole-projected `CoverArt` corners sharing the exact same Y-axis plane.
    pub artwork_corners: FlowQuad,
    /// Unprojected `CoverArt` rectangle inside `unprojected_bounds`.
    pub artwork_unprojected_rect: RectF32,
    pub card_corner_radius: f32,
    pub artwork_corner_radius: f32,
    pub cover_target: CoverTarget,
    /// `AppTheme.artworkPixels("Large", dpr)` — shared identically with the reflection.
    pub cover_pixel_size: u32,
    pub title: String,
    pub artist: String,
    pub hovered: bool,
}

/// Complete geometric, masking, and shared-decode payload for Dot's GPU vertical
/// reflection renderer (`LibraryPage.qml:378-448`). Only artwork is reflected.
#[derive(Clone, Debug, PartialEq)]
pub struct FlowReflectionRenderPayload {
    pub binding: FlowCardBinding,
    pub relative_index: i64,
    pub distance: usize,
    pub z_index: i32,
    /// `reflectionClip` bounds in `albumFlow`-local logical coordinates.
    pub clip_rect: RectF32,
    /// Reflection artwork bounds in `albumFlow`-local logical coordinates (`274 * layoutScale * scale`).
    pub rect: RectF32,
    pub center: PointF32,
    /// Always `true`: image must be vertically flipped about `center` (`yScale = -1`).
    pub flip_y: bool,
    /// Container layer opacity (`0.18`, `LibraryPage.qml:386`).
    pub layer_opacity: f32,
    /// Per-delegate animated opacity (`1.0 / 0.82 / 0.42 / 0.0`, `LibraryPage.qml:401`).
    /// Callbacks mounted inside `#library-album-flow-reflections` (which applies
    /// `opacity(0.18)`) should use `item_opacity` so `0.18` is not multiplied twice.
    pub item_opacity: f32,
    /// `layer_opacity * item_opacity` for standalone shaders outside the `0.18` slot.
    pub effective_opacity: f32,
    pub scale: f32,
    /// Animated Y-axis angle exposed for optional GPU parity; note QML line 410-427
    /// omits `Rotation` on `reflectionImage`.
    pub angle_deg: f32,
    /// Shared decoded artwork target matching the primary `CoverArt` exactly.
    pub cover_target: CoverTarget,
    /// Shared decode pixel size matching `FlowCardRenderPayload::cover_pixel_size`.
    pub cover_pixel_size: u32,
    /// Three-stop vertical fade mask stops (`0.0`, `0.48`, `1.0`) in `0xRR_GG_BB_AA`.
    pub gradient_stops: [(f32, u32); 3],
}

/// Coplanar 3D perspective projection parameters for GPUI's `LayerProjection` (`flip_y = true`),
/// placing a card's vertically flipped cover reflection on the exact same Y-axis-rotated plane
/// as its parent card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoplanarReflectionProjection {
    /// Staging rectangle in `#albumFlow`-local coordinates where the unflipped cover is laid out.
    pub source: RectF32,
    /// Projection pivot in `#albumFlow`-local source space (shifted below `source` by `top_offset`
    /// so `flip_y = true` aligns the reflection seamlessly beneath the tilted card).
    pub source_center: PointF32,
    /// Projection pivot in `#albumFlow`-local destination space (`card.center`).
    pub target_center: PointF32,
    /// Per-reflection clip & vertical fade region in `#albumFlow`-local coordinates, starting at
    /// the higher (farther) top corner so tilted side reflections are never horizontally chopped.
    pub clip: RectF32,
    /// Y-axis rotation angle in degrees (`+28°` left, `0°` center, `-28°` right).
    pub angle_deg: f32,
    /// Pinhole camera distance in logical pixels matching the parent card.
    pub perspective_distance_px: f32,
    /// Corner radius for the reflected cover matching the parent card's artwork radius.
    pub corner_radius: f32,
    /// Projected 4 corners of the flipped reflection in `#albumFlow`-local coordinates:
    /// `top_left`/`top_right` lie along the reflection's top edge (tucked 3px behind the card's
    /// bottom edge); `bottom_left`/`bottom_right` lie along its far bottom edge.
    pub projected_corners: FlowQuad,
}

/// Computes exact coplanar 3D reflection projection parameters for `payload` paired with its
/// matching `card` (`binding.album_id` & `binding.album_index`).
///
/// Returns `None` when the reflection has zero opacity, degenerate dimensions, or its projected
/// bounding box lies completely outside its clip bounds.
pub fn compute_coplanar_reflection_projection(
    payload: &FlowReflectionRenderPayload,
    card: Option<&FlowCardRenderPayload>,
    metrics: &FlowMetrics,
) -> Option<CoplanarReflectionProjection> {
    if payload.item_opacity <= 0.001 || metrics.flow_width <= 0.0 || metrics.flow_height <= 0.0 {
        return None;
    }

    let (cover_w, cover_h, target_center, angle_deg, distance, top_offset, corner_radius) =
        if let Some(card) = card {
            let cw = card.artwork_unprojected_rect.width;
            let ch = card.artwork_unprojected_rect.height;
            let top_offset = card.unprojected_bounds.height * 0.5
                - 3.0 * metrics.layout_scale * card.effective_scale;
            (
                cw,
                ch,
                card.center,
                payload.angle_deg,
                layout::sanitize_perspective_distance(card.perspective_distance_px),
                top_offset,
                card.artwork_corner_radius,
            )
        } else {
            let cw = payload.rect.width;
            let ch = payload.rect.height;
            let top_offset = -ch * 0.5;
            (
                cw,
                ch,
                payload.center,
                0.0,
                DEFAULT_PERSPECTIVE_DISTANCE_PX,
                top_offset,
                0.0,
            )
        };

    if !cover_w.is_finite()
        || !cover_h.is_finite()
        || cover_w <= 0.0
        || cover_h <= 0.0
        || !target_center.x.is_finite()
        || !target_center.y.is_finite()
        || !top_offset.is_finite()
    {
        return None;
    }

    let x = ((metrics.flow_width - cover_w) * 0.5).max(0.0);
    let y = ((metrics.flow_height - cover_h) * 0.5).max(0.0);
    let source = RectF32::new(x, y, cover_w, cover_h);
    let source_center = PointF32::new(x + cover_w * 0.5, y + cover_h + top_offset);

    let angle_deg = if angle_deg.is_finite() {
        angle_deg
    } else {
        0.0
    };
    let (sin_y, cos_y) = angle_deg.to_radians().sin_cos();
    let half_w = cover_w * 0.5;
    let d = distance.max(half_w * sin_y.abs() + 1.0);

    let project_flipped = |lx: f32, ly_flipped: f32| -> PointF32 {
        let q = d / (d + lx * sin_y).max(1.0);
        PointF32::new(
            target_center.x + lx * cos_y * q,
            target_center.y + ly_flipped * q,
        )
    };

    // With flip_y = true:
    // - bottom of source (`y + cover_h`) -> ly = +top_offset (top edge of reflection)
    // - top of source (`y`)              -> ly = +(top_offset + cover_h) (bottom edge of reflection)
    let top_left = project_flipped(-half_w, top_offset);
    let top_right = project_flipped(half_w, top_offset);
    let bottom_right = project_flipped(half_w, top_offset + cover_h);
    let bottom_left = project_flipped(-half_w, top_offset + cover_h);
    let projected_corners = FlowQuad {
        top_left,
        top_right,
        bottom_right,
        bottom_left,
    };

    let y_top_min = top_left.y.min(top_right.y).clamp(0.0, metrics.flow_height);
    let clip = if card.is_some() {
        RectF32::new(
            0.0,
            y_top_min,
            metrics.flow_width,
            (metrics.flow_height - y_top_min).max(0.0),
        )
    } else {
        payload.clip_rect
    };

    if clip.width <= 0.0 || clip.height <= 0.0 {
        return None;
    }

    let bbox = projected_corners.bounding_rect();
    if bbox.width <= 0.0
        || bbox.height <= 0.0
        || bbox.x + bbox.width < clip.x
        || bbox.x > clip.x + clip.width
        || bbox.y + bbox.height < clip.y
        || bbox.y > clip.y + clip.height
    {
        return None;
    }

    Some(CoplanarReflectionProjection {
        source,
        source_center,
        target_center,
        clip,
        angle_deg,
        perspective_distance_px: d,
        corner_radius,
        projected_corners,
    })
}

/// Complete immutable frame snapshot emitted by [`FlowState::build_render_frame`].
/// Both `cards` and `reflections` are bounded to at most 9 entries (`±4`) and
/// sorted back-to-front by ascending `z_index` (ties broken by `album_index`).
#[derive(Clone, Debug, PartialEq)]
pub struct FlowRenderFrame {
    pub metrics: FlowMetrics,
    pub flow_enabled: bool,
    pub flow_clip_rect: RectF32,
    pub reflection_clip_rect: RectF32,
    pub album_count: usize,
    pub header_title: &'static str,
    pub header_count_text: String,
    pub empty_search_text: Option<String>,
    pub cards: Vec<FlowCardRenderPayload>,
    pub reflections: Vec<FlowReflectionRenderPayload>,
}

impl FlowCardRenderPayload {
    /// Builds a compact hit-test target using the geometry mode actually rendered
    /// for this card (`Projected3D` quad or `FlatFallback` axis-aligned rect).
    pub fn hit_target(&self, mode: FlowGeometryMode) -> FlowCardHitTarget {
        FlowCardHitTarget {
            binding: self.binding,
            z_index: self.z_index,
            interactive: self.interactive,
            clip_rect: self.clip_rect,
            geometry_mode: mode,
            unprojected_bounds: self.unprojected_bounds,
            projected_corners: self.corners,
        }
    }

    /// Axis-aligned bounds representing this card under `mode`.
    pub fn hit_bounds(&self, mode: FlowGeometryMode) -> RectF32 {
        match mode {
            FlowGeometryMode::FlatFallback => self.unprojected_bounds,
            FlowGeometryMode::Projected3D => self.corners.bounding_rect(),
        }
    }

    /// Returns `true` if `point` (in `#albumFlow`-local coordinates) hits this card.
    pub fn hit_test_point(&self, point: PointF32, mode: FlowGeometryMode) -> bool {
        self.hit_target(mode).contains_point(point)
    }
}

impl FlowRenderFrame {
    /// Hit-tests `point` (in `#albumFlow`-local coordinates) front-to-back across
    /// interactive cards using `mode`, respecting `z_index` and `#albumFlow` clipping.
    pub fn hit_test_point(
        &self,
        point: PointF32,
        mode: FlowGeometryMode,
    ) -> Option<FlowCardBinding> {
        let mut best: Option<FlowCardHitTarget> = None;
        for card in &self.cards {
            let target = card.hit_target(mode);
            if !target.contains_point(point) {
                continue;
            }
            let key = (target.z_index, target.binding.album_index);
            if best.is_none_or(|prev| key > (prev.z_index, prev.binding.album_index)) {
                best = Some(target);
            }
        }
        best.map(|target| target.binding)
    }
}

// ---------------------------------------------------------------------------
// Mid-flight retargetable scalar animator
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct FlowAnimator {
    current: f64,
    from: f64,
    target: f64,
    start_ms: f64,
    duration_ms: f64,
    easing: FlowEasing,
    animating: bool,
}

impl FlowAnimator {
    fn settled(value: f64, easing: FlowEasing) -> Self {
        let v = if value.is_finite() { value } else { 0.0 };
        Self {
            current: v,
            from: v,
            target: v,
            start_ms: 0.0,
            duration_ms: 0.0,
            easing,
            animating: false,
        }
    }

    fn retarget(&mut self, target: f64, duration_ms: f64, easing: FlowEasing, now_ms: f64) {
        let target = if target.is_finite() {
            target
        } else {
            self.target
        };
        let duration_ms = if duration_ms.is_finite() && duration_ms > 0.0 {
            duration_ms
        } else {
            0.0
        };
        if duration_ms == 0.0 || !now_ms.is_finite() {
            self.current = target;
            self.from = target;
            self.target = target;
            self.duration_ms = 0.0;
            self.easing = easing;
            self.animating = false;
            return;
        }
        if (self.target - target).abs() <= 1e-6
            && (self.animating || (self.current - target).abs() <= 1e-6)
        {
            self.easing = easing;
            return;
        }
        if (self.current - target).abs() <= 1e-6 {
            self.current = target;
            self.from = target;
            self.target = target;
            self.animating = false;
            self.duration_ms = 0.0;
            self.easing = easing;
            return;
        }
        self.from = self.current;
        self.target = target;
        self.start_ms = now_ms;
        self.duration_ms = duration_ms;
        self.easing = easing;
        self.animating = true;
    }

    fn snap_to_target(&mut self) {
        self.current = self.target;
        self.from = self.target;
        self.duration_ms = 0.0;
        self.animating = false;
    }

    fn advance(&mut self, now_ms: f64) -> bool {
        if !self.animating {
            return false;
        }
        if !now_ms.is_finite() || self.duration_ms <= 0.0 {
            self.snap_to_target();
            return false;
        }
        let elapsed = (now_ms - self.start_ms).max(0.0);
        if elapsed >= self.duration_ms {
            self.snap_to_target();
            return false;
        }
        let progress = elapsed / self.duration_ms;
        let eased = self.easing.eval(progress);
        self.current = self.from + (self.target - self.from) * eased;
        true
    }
}

// ---------------------------------------------------------------------------
// Bounded delegate state (`ListModel { id: albumWindow }`, `LibraryPage.qml:48-60`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct FlowDelegateState {
    album_index: usize,
    album_id: i64,
    offset_x: FlowAnimator,
    offset_y: FlowAnimator,
    scale: FlowAnimator,
    opacity: FlowAnimator,
    angle_deg: FlowAnimator,
    hover_scale: FlowAnimator,
    reflection_scale: FlowAnimator,
    reflection_opacity: FlowAnimator,
    hovered: bool,
}

impl FlowDelegateState {
    fn new_settled(
        album_index: usize,
        album_id: i64,
        selected_index: usize,
        layout_scale: f32,
    ) -> Self {
        let rel = relative_index(album_index, selected_index);
        let dist = rel.unsigned_abs() as usize;
        let ox = layout::album_offset_x(rel, layout_scale) as f64;
        let oy = layout::vertical_offset_y(dist, layout_scale) as f64;
        let sc = layout::spatial_scale(dist) as f64;
        let op = layout::spatial_opacity(dist) as f64;
        let ang = layout::rotation_angle_deg(rel) as f64;
        let r_op = layout::reflection_item_opacity(dist) as f64;
        Self {
            album_index,
            album_id,
            offset_x: FlowAnimator::settled(ox, FlowEasing::CubicBezier(MOTION_BEZIER)),
            offset_y: FlowAnimator::settled(oy, FlowEasing::CubicBezier(MOTION_BEZIER)),
            scale: FlowAnimator::settled(sc, FlowEasing::CubicBezier(MOTION_BEZIER)),
            opacity: FlowAnimator::settled(op, FlowEasing::Linear),
            angle_deg: FlowAnimator::settled(ang, FlowEasing::Linear),
            hover_scale: FlowAnimator::settled(1.0, FlowEasing::CubicBezier(HOVER_BEZIER)),
            reflection_scale: FlowAnimator::settled(sc, FlowEasing::CubicBezier(MOTION_BEZIER)),
            reflection_opacity: FlowAnimator::settled(r_op, FlowEasing::Linear),
            hovered: false,
        }
    }

    fn retarget(
        &mut self,
        selected_index: usize,
        layout_scale: f32,
        config: &FlowConfig,
        now_ms: f64,
    ) {
        let rel = relative_index(self.album_index, selected_index);
        let dist = rel.unsigned_abs() as usize;
        let motion_ms = config.motion_duration(MOTION_DURATION_MS);
        let opacity_ms = config.motion_duration(OPACITY_DURATION_MS);
        let angle_ms = config.motion_duration(ANGLE_DURATION_MS);
        let hover_ms = config.motion_duration(HOVER_DURATION_MS);

        self.offset_x.retarget(
            layout::album_offset_x(rel, layout_scale) as f64,
            motion_ms,
            FlowEasing::CubicBezier(MOTION_BEZIER),
            now_ms,
        );
        self.offset_y.retarget(
            layout::vertical_offset_y(dist, layout_scale) as f64,
            motion_ms,
            FlowEasing::CubicBezier(MOTION_BEZIER),
            now_ms,
        );
        let sc = layout::spatial_scale(dist) as f64;
        self.scale.retarget(
            sc,
            motion_ms,
            FlowEasing::CubicBezier(MOTION_BEZIER),
            now_ms,
        );
        self.opacity.retarget(
            layout::spatial_opacity(dist) as f64,
            opacity_ms,
            FlowEasing::Linear,
            now_ms,
        );
        self.angle_deg.retarget(
            layout::rotation_angle_deg(rel) as f64,
            angle_ms,
            FlowEasing::Linear,
            now_ms,
        );
        self.reflection_scale.retarget(
            sc,
            motion_ms,
            FlowEasing::CubicBezier(MOTION_BEZIER),
            now_ms,
        );
        self.reflection_opacity.retarget(
            layout::reflection_item_opacity(dist) as f64,
            opacity_ms,
            FlowEasing::Linear,
            now_ms,
        );
        if dist > INTERACTIVE_RADIUS && self.hovered {
            self.hovered = false;
            self.hover_scale
                .retarget(1.0, hover_ms, FlowEasing::CubicBezier(HOVER_BEZIER), now_ms);
        }
    }

    fn snap_all(&mut self) {
        self.offset_x.snap_to_target();
        self.offset_y.snap_to_target();
        self.scale.snap_to_target();
        self.opacity.snap_to_target();
        self.angle_deg.snap_to_target();
        self.hover_scale.snap_to_target();
        self.reflection_scale.snap_to_target();
        self.reflection_opacity.snap_to_target();
    }

    fn advance(&mut self, now_ms: f64) -> bool {
        let mut active = false;
        active |= self.offset_x.advance(now_ms);
        active |= self.offset_y.advance(now_ms);
        active |= self.scale.advance(now_ms);
        active |= self.opacity.advance(now_ms);
        active |= self.angle_deg.advance(now_ms);
        active |= self.hover_scale.advance(now_ms);
        active |= self.reflection_scale.advance(now_ms);
        active |= self.reflection_opacity.advance(now_ms);
        active
    }

    fn is_animating(&self) -> bool {
        self.offset_x.animating
            || self.offset_y.animating
            || self.scale.animating
            || self.opacity.animating
            || self.angle_deg.animating
            || self.hover_scale.animating
            || self.reflection_scale.animating
            || self.reflection_opacity.animating
    }
}

fn relative_index(album_index: usize, selected_index: usize) -> i64 {
    (album_index as i128 - selected_index as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

// ---------------------------------------------------------------------------
// Controlled Cover Flow state machine
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct FlowState {
    has_snapshot: bool,
    snapshot: FlowSnapshot,
    snapshot_token: u64,
    next_token: u64,
    config: FlowConfig,
    metrics: FlowMetrics,
    /// Starts at `1` (`LibraryPage.qml:26`). Clamped once non-empty albums arrive.
    selected_album_index: usize,
    selected_album_id: Option<i64>,
    position_restored: bool,
    last_persisted_index: Option<usize>,
    /// Active geometry mode used by default for `OpenAlbumRequested` and point hit-testing.
    /// Defaults to `FlatFallback` until a GPU perspective renderer is attached.
    geometry_mode: FlowGeometryMode,
    /// Bounded window of at most `2 * DELEGATE_WINDOW_RADIUS + 1` (9) live delegates.
    delegates: Vec<FlowDelegateState>,
}

impl Default for FlowState {
    fn default() -> Self {
        Self::new(FlowConfig::default())
    }
}

impl FlowState {
    pub fn new(config: FlowConfig) -> Self {
        let config = config.sanitized();
        let metrics = layout::compute_flow_metrics(config.viewport_width, config.viewport_height);
        Self {
            has_snapshot: false,
            snapshot: FlowSnapshot::empty(0),
            snapshot_token: 0,
            next_token: 1,
            config,
            metrics,
            selected_album_index: DEFAULT_SELECTED_INDEX,
            selected_album_id: None,
            position_restored: false,
            last_persisted_index: None,
            geometry_mode: FlowGeometryMode::FlatFallback,
            delegates: Vec::new(),
        }
    }

    pub fn geometry_mode(&self) -> FlowGeometryMode {
        self.geometry_mode
    }

    pub fn set_geometry_mode(&mut self, mode: FlowGeometryMode) {
        self.geometry_mode = mode;
    }

    fn allocate_token(&mut self) -> u64 {
        let token = self.next_token;
        self.next_token = self.next_token.wrapping_add(1);
        if self.next_token == 0 {
            self.next_token = 1;
        }
        token
    }

    pub fn config(&self) -> FlowConfig {
        self.config
    }

    pub fn metrics(&self) -> FlowMetrics {
        self.metrics
    }

    pub fn snapshot(&self) -> &FlowSnapshot {
        &self.snapshot
    }

    pub fn snapshot_token(&self) -> u64 {
        self.snapshot_token
    }

    pub fn selected_album_index(&self) -> usize {
        self.selected_album_index
    }

    pub fn selected_album_id(&self) -> Option<i64> {
        self.selected_album_id
    }

    pub fn position_restored(&self) -> bool {
        self.position_restored
    }

    /// Mirrors `loadedAlbumCount: albumWindow.count` (`LibraryPage.qml:43`).
    pub fn loaded_album_count(&self) -> usize {
        self.delegates.len()
    }

    pub fn is_animating(&self) -> bool {
        self.delegates.iter().any(FlowDelegateState::is_animating)
    }

    /// Strictly O(1) lookup by `selected_album_index` verified against stable `album_id`.
    /// Never scans the snapshot linearly.
    pub fn selected_album(&self) -> Option<&FlowAlbumItem> {
        let id = self.selected_album_id?;
        self.snapshot
            .albums
            .get(self.selected_album_index)
            .filter(|album| album.album_id == id)
    }

    pub fn set_viewport(&mut self, width: f32, height: f32) -> bool {
        let w = layout::finite_non_negative(width);
        let h = layout::finite_non_negative(height);
        if (self.config.viewport_width - w).abs() <= 1e-4
            && (self.config.viewport_height - h).abs() <= 1e-4
        {
            return false;
        }
        self.config.viewport_width = w;
        self.config.viewport_height = h;
        self.metrics = layout::compute_flow_metrics(w, h);
        // Geometry resize updates target offsets cleanly without restarting motion unnecessarily.
        self.retarget_window(0.0, true);
        true
    }

    /// Replaces the host config while preserving exact `list.rememberScrollPosition`
    /// reset semantics (`LibraryPage.qml:64`) and snapping animators under reduced motion.
    pub fn sync_config(&mut self, next: FlowConfig, now_ms: f64) -> Vec<FlowEvent> {
        let next = next.sanitized();
        let prev = self.config;
        let remember_turned_off = prev.remember_scroll_position && !next.remember_scroll_position;
        let layout_changed = (prev.viewport_width - next.viewport_width).abs() > 1e-4
            || (prev.viewport_height - next.viewport_height).abs() > 1e-4;
        let motion_disabled = (!next.motion_enabled || next.reduced_motion)
            && (prev.motion_enabled && !prev.reduced_motion);

        self.config = next;
        if layout_changed {
            self.metrics = layout::compute_flow_metrics(next.viewport_width, next.viewport_height);
        }

        let mut events = Vec::new();
        if remember_turned_off {
            let prev_id = self.selected_album_id;
            self.selected_album_index = 0;
            self.selected_album_id = self.snapshot.albums.first().map(|a| a.album_id);
            self.last_persisted_index = None;
            if let Some(binding) = self.current_binding()
                && self.selected_album_id != prev_id
            {
                events.push(FlowEvent::SelectionChanged {
                    binding,
                    previous_album_id: prev_id,
                });
            }
            self.sync_album_window(now_ms, false);
        } else if !self.config.flow_enabled {
            self.delegates.clear();
        } else if prev.flow_enabled != self.config.flow_enabled {
            self.sync_album_window(now_ms, true);
        } else if layout_changed {
            self.retarget_window(now_ms, true);
        }

        if motion_disabled {
            for delegate in &mut self.delegates {
                delegate.snap_all();
            }
        }
        events
    }

    /// Applies a new host snapshot. Rejects stale or duplicate generations
    /// (`has_snapshot && next.generation <= self.snapshot.generation`).
    ///
    /// Complexity: O(1) when the previously selected `album_id` stays at its slot;
    /// at most one scan during snapshot replacement (never per frame) when reordered
    /// or filtered.
    pub fn sync_snapshot(&mut self, next: FlowSnapshot, now_ms: f64) -> (bool, Vec<FlowEvent>) {
        if self.has_snapshot && next.generation <= self.snapshot.generation {
            return (false, Vec::new());
        }
        let prev_album_id = self.selected_album_id;
        let prev_index = self.selected_album_index;
        let filter_changed = next.filter_text != self.snapshot.filter_text;
        let len = next.albums.len();

        self.has_snapshot = true;
        self.snapshot = next;
        self.snapshot_token = self.allocate_token();

        let mut events = Vec::new();
        if len == 0 {
            self.selected_album_id = None;
            if self.position_restored {
                self.selected_album_index = 0;
            }
            self.delegates.clear();
            return (true, events);
        }

        let mut index_changed = false;
        if !self.position_restored {
            // Mirrors `restoreAlbumPosition()` (`LibraryPage.qml:28-34`).
            let raw = if self.config.remember_scroll_position {
                self.config.remembered_album_index
            } else {
                self.selected_album_index
            };
            self.selected_album_index = raw.min(len - 1);
            self.position_restored = true;
            index_changed = true;
        } else if let Some(target_id) = prev_album_id {
            // Fast path O(1): verify same slot first before scanning on reorder.
            if self
                .snapshot
                .albums
                .get(prev_index)
                .is_some_and(|a| a.album_id == target_id)
            {
                self.selected_album_index = prev_index;
            } else if let Some(found) = self
                .snapshot
                .albums
                .iter()
                .position(|a| a.album_id == target_id)
            {
                self.selected_album_index = found;
                index_changed = found != prev_index;
            } else {
                self.selected_album_index = prev_index.min(len - 1);
                index_changed = self.selected_album_index != prev_index;
            }
        } else {
            self.selected_album_index = prev_index.min(len - 1);
            index_changed = true;
        }

        self.selected_album_id = self
            .snapshot
            .albums
            .get(self.selected_album_index)
            .map(|a| a.album_id);

        if filter_changed || index_changed {
            // Snap window when the underlying list order/membership replaced so old
            // album IDs never impersonate new slots mid-animation.
            self.sync_album_window(now_ms, true);
        } else {
            self.reconcile_delegate_ids(now_ms);
        }

        if let Some(binding) = self.current_binding() {
            if self.selected_album_id != prev_album_id || index_changed {
                events.push(FlowEvent::SelectionChanged {
                    binding,
                    previous_album_id: prev_album_id,
                });
            }
            if let Some(persist) =
                self.maybe_persist_event(index_changed || prev_album_id.is_none())
            {
                events.push(persist);
            }
        }

        (true, events)
    }

    pub fn save_navigation_state(&self) -> FlowNavigationState {
        FlowNavigationState {
            album_index: self.selected_album_index,
            album_id: self.selected_album_id,
        }
    }

    /// Mirrors `restoreNavigationState(state)` (`LibraryPage.qml:71-76`),
    /// resolving by stable `album_id` first when present before falling back to
    /// clamped `album_index`.
    pub fn restore_navigation_state(
        &mut self,
        state: FlowNavigationState,
        now_ms: f64,
    ) -> Vec<FlowEvent> {
        let len = self.snapshot.albums.len();
        if len == 0 {
            self.selected_album_index = 0;
            self.selected_album_id = None;
            self.position_restored = true;
            self.delegates.clear();
            return Vec::new();
        }
        let target = if let Some(id) = state.album_id {
            if self
                .snapshot
                .albums
                .get(state.album_index)
                .is_some_and(|a| a.album_id == id)
            {
                state.album_index
            } else {
                self.snapshot
                    .albums
                    .iter()
                    .position(|a| a.album_id == id)
                    .unwrap_or_else(|| state.album_index.min(len - 1))
            }
        } else {
            state.album_index.min(len - 1)
        };
        self.position_restored = true;
        self.apply_selection_index(target, now_ms, true)
    }

    /// Handles a scroll-wheel vertical delta (`LibraryPage.qml:228-234`).
    /// Negative `delta_y` steps forward (`+1`); positive steps back (`-1`).
    pub fn step_wheel(&mut self, delta_y: f64, now_ms: f64) -> Vec<FlowEvent> {
        if !self.config.flow_enabled || self.snapshot.albums.is_empty() {
            return Vec::new();
        }
        let Some(direction) = layout::wheel_step_direction(delta_y) else {
            return Vec::new();
        };
        let target = if direction > 0 {
            self.selected_album_index
                .saturating_add(1)
                .min(self.snapshot.albums.len() - 1)
        } else {
            self.selected_album_index.saturating_sub(1)
        };
        self.apply_selection_index(target, now_ms, false)
    }

    /// Finite, clamped index selection (never wraps modulo `len`).
    pub fn select_index(&mut self, target_index: usize, now_ms: f64) -> Vec<FlowEvent> {
        if !self.config.flow_enabled || self.snapshot.albums.is_empty() {
            return Vec::new();
        }
        let clamped = target_index.min(self.snapshot.albums.len() - 1);
        self.apply_selection_index(clamped, now_ms, false)
    }

    pub fn select_relative(&mut self, delta: isize, now_ms: f64) -> Vec<FlowEvent> {
        if !self.config.flow_enabled || self.snapshot.albums.is_empty() || delta == 0 {
            return Vec::new();
        }
        let len = self.snapshot.albums.len();
        let target = (self.selected_album_index as i128 + delta as i128).clamp(0, (len - 1) as i128)
            as usize;
        self.apply_selection_index(target, now_ms, false)
    }

    /// Validates a render-time `FlowCardBinding` against the live snapshot and
    /// executes `TapHandler` semantics (`LibraryPage.qml:360-372`):
    /// - stale binding or `distance > 2`: ignored;
    /// - adjacent card (`distance == 1 || distance == 2`): select first (no open);
    /// - center card (`distance == 0`): emit `OpenAlbumRequested`.
    pub fn click_card_bound(&mut self, binding: FlowCardBinding, now_ms: f64) -> Vec<FlowEvent> {
        self.click_card_bound_with_mode(binding, self.geometry_mode, now_ms)
    }

    /// Mode-explicit variant of [`Self::click_card_bound`] so callers tracking
    /// per-card GPU vs flat fallback rendering emit matching open geometry.
    pub fn click_card_bound_with_mode(
        &mut self,
        binding: FlowCardBinding,
        mode: FlowGeometryMode,
        now_ms: f64,
    ) -> Vec<FlowEvent> {
        if !self.validate_binding(binding) {
            return Vec::new();
        }
        let dist =
            relative_index(binding.album_index, self.selected_album_index).unsigned_abs() as usize;
        if dist > INTERACTIVE_RADIUS {
            return Vec::new();
        }
        if dist > 0 {
            return self.apply_selection_index(binding.album_index, now_ms, false);
        }
        self.build_open_event(binding, mode).into_iter().collect()
    }

    /// Activates the currently selected center card (e.g., keyboard `Enter` / `Space`).
    pub fn activate_selected(&self) -> Option<FlowEvent> {
        self.activate_selected_with_mode(self.geometry_mode)
    }

    /// Mode-explicit variant of [`Self::activate_selected`].
    pub fn activate_selected_with_mode(&self, mode: FlowGeometryMode) -> Option<FlowEvent> {
        if !self.config.flow_enabled {
            return None;
        }
        let binding = self.current_binding()?;
        self.build_open_event(binding, mode)
    }

    /// Zero-allocation hit-test in `#albumFlow`-local coordinates using `self.geometry_mode`.
    pub fn hit_test_point(&self, point: PointF32) -> Option<FlowCardHitTarget> {
        self.hit_test_point_with_mode(point, self.geometry_mode)
    }

    /// Zero-allocation hit-test in `#albumFlow`-local coordinates matching exact
    /// back-to-front paint order (`(z_index, album_index)` descending).
    pub fn hit_test_point_with_mode(
        &self,
        point: PointF32,
        mode: FlowGeometryMode,
    ) -> Option<FlowCardHitTarget> {
        if !self.config.flow_enabled || self.snapshot.albums.is_empty() {
            return None;
        }
        let clip_rect = RectF32::new(0.0, 0.0, self.metrics.flow_width, self.metrics.flow_height);
        if !clip_rect.contains_point(point) {
            return None;
        }
        let mut best: Option<FlowCardHitTarget> = None;
        for delegate in &self.delegates {
            let Some(album) = self
                .snapshot
                .albums
                .get(delegate.album_index)
                .filter(|a| a.album_id == delegate.album_id)
            else {
                continue;
            };
            let rel = relative_index(delegate.album_index, self.selected_album_index);
            let dist = rel.unsigned_abs() as usize;
            if dist > INTERACTIVE_RADIUS {
                continue;
            }
            let ox = delegate.offset_x.current as f32;
            let oy = delegate.offset_y.current as f32;
            let effective_scale = (delegate.scale.current * delegate.hover_scale.current) as f32;
            let angle_deg = delegate.angle_deg.current as f32;
            let unprojected_bounds =
                layout::scaled_card_rect(&self.metrics, ox, oy, effective_scale);
            let projected_corners = layout::project_y_axis_quad(
                unprojected_bounds.center(),
                SizeF32::new(unprojected_bounds.width, unprojected_bounds.height),
                angle_deg,
                self.config.perspective_distance_px,
            );
            let target = FlowCardHitTarget {
                binding: FlowCardBinding {
                    album_id: album.album_id,
                    album_index: delegate.album_index,
                    generation: self.snapshot.generation,
                    snapshot_token: self.snapshot_token,
                },
                z_index: layout::z_index(dist),
                interactive: true,
                clip_rect,
                geometry_mode: mode,
                unprojected_bounds,
                projected_corners,
            };
            if !target.contains_point(point) {
                continue;
            }
            let key = (target.z_index, target.binding.album_index);
            if best.is_none_or(|prev| key > (prev.z_index, prev.binding.album_index)) {
                best = Some(target);
            }
        }
        best
    }

    pub fn click_point(&mut self, point: PointF32, now_ms: f64) -> Vec<FlowEvent> {
        self.click_point_with_mode(point, self.geometry_mode, now_ms)
    }

    pub fn click_point_with_mode(
        &mut self,
        point: PointF32,
        mode: FlowGeometryMode,
        now_ms: f64,
    ) -> Vec<FlowEvent> {
        let Some(target) = self.hit_test_point_with_mode(point, mode) else {
            return Vec::new();
        };
        self.click_card_bound_with_mode(target.binding, mode, now_ms)
    }

    pub fn hover_point(&mut self, point: Option<PointF32>, now_ms: f64) -> bool {
        self.hover_point_with_mode(point, self.geometry_mode, now_ms)
    }

    pub fn hover_point_with_mode(
        &mut self,
        point: Option<PointF32>,
        mode: FlowGeometryMode,
        now_ms: f64,
    ) -> bool {
        let Some(target) = point.and_then(|pt| self.hit_test_point_with_mode(pt, mode)) else {
            return self.clear_hover(now_ms);
        };
        self.set_card_hovered(target.binding, true, now_ms)
    }

    pub fn set_card_hovered(
        &mut self,
        binding: FlowCardBinding,
        hovered: bool,
        now_ms: f64,
    ) -> bool {
        if !self.validate_binding(binding) {
            return false;
        }
        let dist =
            relative_index(binding.album_index, self.selected_album_index).unsigned_abs() as usize;
        if hovered && dist > INTERACTIVE_RADIUS {
            return false;
        }
        let hover_ms = self.config.motion_duration(HOVER_DURATION_MS);
        let mut changed = false;
        for delegate in &mut self.delegates {
            if delegate.album_index == binding.album_index && delegate.album_id == binding.album_id
            {
                if delegate.hovered != hovered {
                    delegate.hovered = hovered;
                    delegate.hover_scale.retarget(
                        if hovered { HOVER_SCALE as f64 } else { 1.0 },
                        hover_ms,
                        FlowEasing::CubicBezier(HOVER_BEZIER),
                        now_ms,
                    );
                    changed = true;
                }
            } else if hovered && delegate.hovered {
                delegate.hovered = false;
                delegate.hover_scale.retarget(
                    1.0,
                    hover_ms,
                    FlowEasing::CubicBezier(HOVER_BEZIER),
                    now_ms,
                );
                changed = true;
            }
        }
        changed
    }

    pub fn clear_hover(&mut self, now_ms: f64) -> bool {
        let hover_ms = self.config.motion_duration(HOVER_DURATION_MS);
        let mut changed = false;
        for delegate in &mut self.delegates {
            if delegate.hovered {
                delegate.hovered = false;
                delegate.hover_scale.retarget(
                    1.0,
                    hover_ms,
                    FlowEasing::CubicBezier(HOVER_BEZIER),
                    now_ms,
                );
                changed = true;
            }
        }
        changed
    }

    /// Advances active animators. Returns `false` when idle so the GPUI view
    /// requests zero redundant frames.
    pub fn tick(&mut self, now_ms: f64) -> bool {
        let mut animating = false;
        for delegate in &mut self.delegates {
            animating |= delegate.advance(now_ms);
        }
        animating
    }

    /// Builds the complete back-to-front render frame (`<= 9` cards & reflections).
    /// Strictly O(1) relative to total library size (never scans `snapshot.albums`).
    pub fn build_render_frame(&self) -> FlowRenderFrame {
        let strings = FlowStrings::for_locale(self.config.locale);
        let palette =
            layout::FlowPalette::for_theme(self.config.dark_mode, self.config.canvas_dark);
        let metrics = self.metrics;
        let flow_clip_rect = RectF32::new(0.0, 0.0, metrics.flow_width, metrics.flow_height);
        let reflection_clip_rect = RectF32::new(
            0.0,
            metrics.reflection_clip_y,
            metrics.flow_width,
            metrics.reflection_clip_height,
        );
        let cover_pixel_size = layout::artwork_large_pixels(self.config.dpr);
        let album_count = self.snapshot.albums.len();
        let empty_search_text =
            if layout::should_show_empty_search(&self.snapshot.filter_text, album_count) {
                Some(strings.format_empty_search(&self.snapshot.filter_text))
            } else {
                None
            };

        let mut cards = Vec::with_capacity(self.delegates.len());
        let mut reflections = Vec::with_capacity(self.delegates.len());

        if self.config.flow_enabled && album_count > 0 {
            let reflection_stops = palette.reflection_stops();
            for delegate in &self.delegates {
                let Some(album) = self
                    .snapshot
                    .albums
                    .get(delegate.album_index)
                    .filter(|a| a.album_id == delegate.album_id)
                else {
                    continue;
                };
                let rel = relative_index(delegate.album_index, self.selected_album_index);
                let dist = rel.unsigned_abs() as usize;
                let z_index = layout::z_index(dist);
                let binding = FlowCardBinding {
                    album_id: album.album_id,
                    album_index: delegate.album_index,
                    generation: self.snapshot.generation,
                    snapshot_token: self.snapshot_token,
                };
                let ox = delegate.offset_x.current as f32;
                let oy = delegate.offset_y.current as f32;
                let scale = delegate.scale.current as f32;
                let hover_scale = delegate.hover_scale.current as f32;
                let effective_scale = scale * hover_scale;
                let opacity = (delegate.opacity.current as f32).clamp(0.0, 1.0);
                let angle_deg = delegate.angle_deg.current as f32;

                let unprojected_bounds =
                    layout::scaled_card_rect(&metrics, ox, oy, effective_scale);
                let center = unprojected_bounds.center();
                let local_size = SizeF32::new(unprojected_bounds.width, unprojected_bounds.height);
                let artwork_unprojected_rect =
                    layout::cover_rect_for_card(unprojected_bounds, metrics.layout_scale);
                let corners = layout::project_y_axis_quad(
                    center,
                    local_size,
                    angle_deg,
                    self.config.perspective_distance_px,
                );
                let artwork_corners = layout::project_subrect_on_y_axis_plane(
                    center,
                    artwork_unprojected_rect,
                    angle_deg,
                    self.config.perspective_distance_px,
                );
                let cover_target = layout::resolve_cover_target(
                    album.album_id,
                    album.cover_uri.as_deref(),
                    album.request_artwork,
                );

                cards.push(FlowCardRenderPayload {
                    binding,
                    relative_index: rel,
                    distance: dist,
                    is_active: dist == 0,
                    interactive: dist <= INTERACTIVE_RADIUS,
                    visual_loaded: dist <= LOADER_ACTIVE_RADIUS,
                    z_index,
                    center,
                    local_size,
                    unprojected_bounds,
                    clip_rect: flow_clip_rect,
                    angle_deg,
                    scale,
                    hover_scale,
                    effective_scale,
                    opacity,
                    perspective_distance_px: self.config.perspective_distance_px,
                    corners,
                    artwork_corners,
                    artwork_unprojected_rect,
                    card_corner_radius: CARD_CORNER_RADIUS,
                    artwork_corner_radius: COVER_CORNER_RADIUS,
                    cover_target: cover_target.clone(),
                    cover_pixel_size,
                    title: album.title.clone(),
                    artist: album.artist.clone(),
                    hovered: delegate.hovered && dist <= INTERACTIVE_RADIUS,
                });

                if dist <= REFLECTION_SOURCE_RADIUS {
                    let r_scale = delegate.reflection_scale.current as f32;
                    let r_item_opacity =
                        (delegate.reflection_opacity.current as f32).clamp(0.0, 1.0);
                    let rect = layout::reflection_rect(&metrics, ox, r_scale);
                    reflections.push(FlowReflectionRenderPayload {
                        binding,
                        relative_index: rel,
                        distance: dist,
                        z_index,
                        clip_rect: reflection_clip_rect,
                        center: rect.center(),
                        rect,
                        flip_y: true,
                        layer_opacity: REFLECTION_LAYER_OPACITY,
                        item_opacity: r_item_opacity,
                        effective_opacity: REFLECTION_LAYER_OPACITY * r_item_opacity,
                        scale: r_scale,
                        angle_deg,
                        cover_target,
                        cover_pixel_size,
                        gradient_stops: reflection_stops,
                    });
                }
            }

            // Back-to-front paint order: lowest `z_index` (furthest) first, center card last.
            cards.sort_by_key(|c| (c.z_index, c.binding.album_index));
            reflections.sort_by_key(|r| (r.z_index, r.binding.album_index));
        }

        FlowRenderFrame {
            metrics,
            flow_enabled: self.config.flow_enabled,
            flow_clip_rect,
            reflection_clip_rect,
            album_count,
            header_title: strings.albums_title,
            header_count_text: strings.format_album_count(album_count),
            empty_search_text,
            cards,
            reflections,
        }
    }

    // -----------------------------------------------------------------------
    // Internal helpers
    // -----------------------------------------------------------------------

    fn current_binding(&self) -> Option<FlowCardBinding> {
        let album = self.selected_album()?;
        Some(FlowCardBinding {
            album_id: album.album_id,
            album_index: self.selected_album_index,
            generation: self.snapshot.generation,
            snapshot_token: self.snapshot_token,
        })
    }

    fn validate_binding(&self, binding: FlowCardBinding) -> bool {
        if !self.config.flow_enabled || !self.has_snapshot || binding.snapshot_token == 0 {
            return false;
        }
        binding.snapshot_token == self.snapshot_token
            && binding.generation == self.snapshot.generation
            && self
                .snapshot
                .albums
                .get(binding.album_index)
                .is_some_and(|a| a.album_id == binding.album_id)
    }

    fn apply_selection_index(
        &mut self,
        target: usize,
        now_ms: f64,
        snap_window: bool,
    ) -> Vec<FlowEvent> {
        let prev_id = self.selected_album_id;
        let prev_index = self.selected_album_index;
        let next_id = self.snapshot.albums.get(target).map(|a| a.album_id);
        if target == prev_index && next_id == prev_id {
            return Vec::new();
        }
        self.selected_album_index = target;
        self.selected_album_id = next_id;
        self.sync_album_window(now_ms, snap_window);

        let mut events = Vec::new();
        if let Some(binding) = self.current_binding() {
            events.push(FlowEvent::SelectionChanged {
                binding,
                previous_album_id: prev_id,
            });
            if let Some(persist) = self.maybe_persist_event(false) {
                events.push(persist);
            }
        }
        events
    }

    fn maybe_persist_event(&mut self, force: bool) -> Option<FlowEvent> {
        if !self.position_restored
            || !self.config.flow_enabled
            || !self.config.remember_scroll_position
        {
            return None;
        }
        let album_id = self.selected_album_id?;
        if !force && self.last_persisted_index == Some(self.selected_album_index) {
            return None;
        }
        self.last_persisted_index = Some(self.selected_album_index);
        Some(FlowEvent::PersistAlbumIndex {
            album_index: self.selected_album_index,
            album_id,
            generation: self.snapshot.generation,
            is_filtered: !self.snapshot.filter_text.trim().is_empty(),
        })
    }

    fn build_open_event(&self, binding: FlowCardBinding, mode: FlowGeometryMode) -> Option<FlowEvent> {
        if !self.validate_binding(binding) {
            return None;
        }
        let album = self.snapshot.albums.get(binding.album_index)?;
        if album.album_id != binding.album_id {
            return None;
        }
        let rel = relative_index(binding.album_index, self.selected_album_index);
        let dist = rel.unsigned_abs() as usize;
        let (ox, oy, scale, angle_deg) = if let Some(d) = self
            .delegates
            .iter()
            .find(|d| d.album_index == binding.album_index && d.album_id == binding.album_id)
        {
            (
                d.offset_x.current as f32,
                d.offset_y.current as f32,
                (d.scale.current * d.hover_scale.current) as f32,
                d.angle_deg.current as f32,
            )
        } else {
            (
                layout::album_offset_x(rel, self.metrics.layout_scale),
                layout::vertical_offset_y(dist, self.metrics.layout_scale),
                layout::spatial_scale(dist),
                layout::rotation_angle_deg(rel),
            )
        };
        let local_frame = layout::scaled_card_rect(&self.metrics, ox, oy, scale);
        let center = local_frame.center();
        let local_size = SizeF32::new(local_frame.width, local_frame.height);
        let local_art = layout::cover_rect_for_card(local_frame, self.metrics.layout_scale);
        let projected_local_corners = layout::project_y_axis_quad(
            center,
            local_size,
            angle_deg,
            self.config.perspective_distance_px,
        );
        let projected_local_art_corners = layout::project_subrect_on_y_axis_plane(
            center,
            local_art,
            angle_deg,
            self.config.perspective_distance_px,
        );
        let flat_source_frame = local_frame.offset_y(self.metrics.flow_y);
        let flat_source_artwork = local_art.offset_y(self.metrics.flow_y);
        let projected_frame_corners = projected_local_corners.offset_y(self.metrics.flow_y);
        let projected_artwork_corners = projected_local_art_corners.offset_y(self.metrics.flow_y);
        let projected_source_frame = projected_local_corners
            .mapped_diagonal_rect()
            .offset_y(self.metrics.flow_y);
        let projected_source_artwork = projected_local_art_corners
            .mapped_diagonal_rect()
            .offset_y(self.metrics.flow_y);
        let (source_frame, source_artwork) = match mode {
            FlowGeometryMode::FlatFallback => (flat_source_frame, flat_source_artwork),
            FlowGeometryMode::Projected3D => (projected_source_frame, projected_source_artwork),
        };
        let cover_target = layout::resolve_cover_target(
            album.album_id,
            album.cover_uri.as_deref(),
            album.request_artwork,
        );
        Some(FlowEvent::OpenAlbumRequested {
            binding,
            title: album.title.clone(),
            artist: album.artist.clone(),
            tint_rgb: album.color_rgb.unwrap_or(DEFAULT_COLLECTION_TINT_RGB),
            cover_target,
            cover_pixel_size: layout::artwork_large_pixels(self.config.dpr),
            geometry_mode: mode,
            angle_deg,
            source_frame,
            source_artwork,
            flat_source_frame,
            flat_source_artwork,
            projected_source_frame,
            projected_source_artwork,
            projected_frame_corners,
            projected_artwork_corners,
        })
    }

    /// Maintains the bounded `[selected - 4, selected + 4]` window while keeping
    /// overlapping delegates alive so rapid wheel steps retarget mid-flight animations
    /// (`LibraryPage.qml:46-60`).
    fn sync_album_window(&mut self, now_ms: f64, snap_all: bool) {
        let len = self.snapshot.albums.len();
        if !self.config.flow_enabled || len == 0 {
            self.delegates.clear();
            return;
        }
        let first = self
            .selected_album_index
            .saturating_sub(DELEGATE_WINDOW_RADIUS);
        let last = (len - 1).min(
            self.selected_album_index
                .saturating_add(DELEGATE_WINDOW_RADIUS),
        );

        if snap_all {
            self.delegates.clear();
            for idx in first..=last {
                if let Some(album) = self.snapshot.albums.get(idx) {
                    self.delegates.push(FlowDelegateState::new_settled(
                        idx,
                        album.album_id,
                        self.selected_album_index,
                        self.metrics.layout_scale,
                    ));
                }
            }
            return;
        }

        self.delegates.retain(|d| {
            d.album_index >= first
                && d.album_index <= last
                && self
                    .snapshot
                    .albums
                    .get(d.album_index)
                    .is_some_and(|a| a.album_id == d.album_id)
        });

        let mut next_delegates = Vec::with_capacity(last - first + 1);
        for idx in first..=last {
            let Some(album) = self.snapshot.albums.get(idx) else {
                continue;
            };
            if let Some(pos) = self
                .delegates
                .iter()
                .position(|d| d.album_index == idx && d.album_id == album.album_id)
            {
                let mut existing = self.delegates.swap_remove(pos);
                existing.retarget(
                    self.selected_album_index,
                    self.metrics.layout_scale,
                    &self.config,
                    now_ms,
                );
                next_delegates.push(existing);
            } else {
                next_delegates.push(FlowDelegateState::new_settled(
                    idx,
                    album.album_id,
                    self.selected_album_index,
                    self.metrics.layout_scale,
                ));
            }
        }
        self.delegates = next_delegates;
    }

    fn reconcile_delegate_ids(&mut self, now_ms: f64) {
        let len = self.snapshot.albums.len();
        if !self.config.flow_enabled || len == 0 {
            self.delegates.clear();
            return;
        }
        let first = self
            .selected_album_index
            .saturating_sub(DELEGATE_WINDOW_RADIUS);
        let last = (len - 1).min(
            self.selected_album_index
                .saturating_add(DELEGATE_WINDOW_RADIUS),
        );
        let mut stale_mismatch = false;
        for d in &self.delegates {
            if !self
                .snapshot
                .albums
                .get(d.album_index)
                .is_some_and(|a| a.album_id == d.album_id)
            {
                stale_mismatch = true;
                break;
            }
        }
        if stale_mismatch || self.delegates.len() != (last - first + 1) {
            self.sync_album_window(now_ms, true);
        }
    }

    fn retarget_window(&mut self, now_ms: f64, snap_layout: bool) {
        let layout_scale = self.metrics.layout_scale;
        for delegate in &mut self.delegates {
            if snap_layout {
                let rel = relative_index(delegate.album_index, self.selected_album_index);
                let dist = rel.unsigned_abs() as usize;
                let ox = layout::album_offset_x(rel, layout_scale) as f64;
                let oy = layout::vertical_offset_y(dist, layout_scale) as f64;
                delegate.offset_x =
                    FlowAnimator::settled(ox, FlowEasing::CubicBezier(MOTION_BEZIER));
                delegate.offset_y =
                    FlowAnimator::settled(oy, FlowEasing::CubicBezier(MOTION_BEZIER));
            } else {
                delegate.retarget(
                    self.selected_album_index,
                    layout_scale,
                    &self.config,
                    now_ms,
                );
            }
        }
    }
}
