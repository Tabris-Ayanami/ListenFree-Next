//! Formal GPUI controlled product component for ListenFree's original album
//! Cover Flow layout (`appearance.albumLayout = "Flow"`).
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/LibraryPage.qml` (lines 1-68, 95-130, 132-151,
//!   170-188, 215-449, 489-495)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 57, 59-62,
//!   76, 80-86, 100)
//! - `music_player_desktop/components/CoverArt.qml` (lines 60, 65, 69-75)
//! - `music_player_desktop/components/GlassSurface.qml` (lines 10-14, 23-29, 86-96)
//! - `music_player_desktop/AppShell.qml` (lines 130-145, 251-259, 1410-1488)
//! - `music_player_desktop/pages/SettingsPage.qml` (line 848)
//! - `music_player_desktop/translations/en_US.json`
//!
//! The production native path uses GPUI's isolated projective-layer shader on
//! D3D11/WGPU (Metal companion), exact projected hit targets, and a flipped,
//! alpha-masked reflection of the same decoded cover. The old controlled GPU
//! callback contracts remain available without introducing a second layout.
//! No per-card database/network requests: bounded ±4 delegates and ±3 cover
//! decode prefetch share the existing ManagedImage LRU. Static frames do not
//! request animation. The host owns routing, filtering and persisted index.

pub mod layout;
pub mod model;
#[cfg(test)]
mod tests;

use std::{cell::Cell, path::Path, rc::Rc, time::Instant};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, CursorStyle, Element, ElementId, FocusHandle, Focusable, GlobalElementId, InspectorElementId, LayoutId, Pixels,
    FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Render, ScrollWheelEvent, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, canvas, div, img, linear_color_stop, point, size,
    linear_gradient, prelude::FluentBuilder, px, rgb, rgba,
};

use crate::ui::components::{
    icons::{LISTENFREE_MUSIC, icon},
    managed_image::{CurrentArtwork,ManagedImageKey, managed_image},
};

use self::layout::{CoverTarget, FlowPalette};
pub use self::layout::{FlowLocale, FlowMetrics, FlowQuad, PointF32, RectF32, SizeF32};
pub use self::model::{
    FlowAlbumItem, FlowCardBinding, FlowCardHitTarget, FlowCardRenderPayload, FlowConfig,
    FlowEvent, FlowGeometryMode, FlowNavigationState, FlowReflectionRenderPayload, FlowRenderFrame,
    FlowSnapshot, FlowState,
};

/// Host event callback always invoked through `cx.defer` to avoid re-entrancy.
pub type FlowEventHandler = Rc<dyn Fn(FlowEvent, &mut App) + 'static>;

/// Optional GPU callback supplied by Dot to paint a card with true ±28° Y-axis
/// perspective projection. Returned elements are mounted unclipped in
/// `#albumFlow`-local coordinates (`(0, 0)` at top-left of `#albumFlow`).
pub type FlowPerspectiveCardRenderer = Rc<
    dyn Fn(&FlowCardRenderPayload, &FlowMetrics, &mut Window, &mut App) -> Option<AnyElement>
        + 'static,
>;

/// Optional GPU callback supplied by Dot to paint a vertically flipped artwork
/// reflection beneath the 3-stop vertical fade mask. Returned elements are
/// mounted in `#albumFlow`-local coordinates and clipped by `#reflectionClip`.
pub type FlowReflectionRenderer =
    Rc<dyn Fn(&FlowReflectionRenderPayload, &mut Window, &mut App) -> Option<AnyElement> + 'static>;

fn render_placeholder(cover_size: f32, palette: FlowPalette, corner_radius: f32) -> impl IntoElement {
    let glyph_size = layout::COVER_PLACEHOLDER_MAX_GLYPH.min((cover_size * 0.5).max(0.0));
    div()
        .absolute()
        .inset_0()
        .when(corner_radius > 0.0, |d| d.rounded(px(corner_radius)))
        .bg(rgb(palette.placeholder_bg_rgb))
        .flex()
        .items_center()
        .justify_center()
        .child(
            icon(LISTENFREE_MUSIC)
                .size(px(glyph_size))
                .text_color(rgba(palette.placeholder_glyph_rgba)),
        )
}

fn render_cover_layer(
    element_id: ElementId,
    target: &CoverTarget,
    thumb_px: u32,
    corner_radius: f32,
) -> Option<AnyElement> {
    match target {
        CoverTarget::None => None,
        CoverTarget::LibraryAlbum(album_id) => Some(
            managed_image(element_id, ManagedImageKey::Album(*album_id))
                .size_full()
                .when(corner_radius > 0.0, |d| d.rounded(px(corner_radius)))
                .thumb_max(thumb_px)
                .object_fit(gpui::ObjectFit::Cover)
                .into_any_element(),
        ),
        CoverTarget::LocalFile(path) => Some(
            managed_image(element_id, ManagedImageKey::track_file(Path::new(path)))
                .size_full()
                .when(corner_radius > 0.0, |d| d.rounded(px(corner_radius)))
                .thumb_max(thumb_px)
                .object_fit(gpui::ObjectFit::Cover)
                .into_any_element(),
        ),
        CoverTarget::AssetUri(uri) => Some(
            img(SharedString::from(uri.clone()))
                .size_full()
                .when(corner_radius > 0.0, |d| d.rounded(px(corner_radius)))
                .object_fit(gpui::ObjectFit::Cover)
                .into_any_element(),
        ),
    }
}

/// Contiguous two-band vertical gradient reproducing a 3-stop linear gradient.
/// Applies explicit per-corner radii to the top and bottom bands so GPUI's
/// rectangular `overflow_hidden` clip never leaves sharp corner overhangs.
fn three_stop_vertical_gradient(
    mid_stop: f32,
    stop_0_rgba: u32,
    stop_mid_rgba: u32,
    stop_1_rgba: u32,
    corner_radius: f32,
) -> impl IntoElement {
    let top_pct = mid_stop.clamp(0.0, 1.0) * 100.0;
    let bottom_pct = 100.0 - top_pct;
    let radius = corner_radius.max(0.0);
    div()
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .flex_basis(px(0.0))
                .flex_grow(top_pct)
                .when(radius > 0.0, |d| {
                    d.rounded_tl(px(radius)).rounded_tr(px(radius))
                })
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgba(stop_0_rgba), 0.0),
                    linear_color_stop(rgba(stop_mid_rgba), 1.0),
                )),
        )
        .child(
            div()
                .w_full()
                .flex_basis(px(0.0))
                .flex_grow(bottom_pct)
                .when(radius > 0.0, |d| {
                    d.rounded_bl(px(radius)).rounded_br(px(radius))
                })
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgba(stop_mid_rgba), 0.0),
                    linear_color_stop(rgba(stop_1_rgba), 1.0),
                )),
        )
}

/// Paint-only wrapper around the existing exact card visual. Its child lays out
/// in a centered staging rectangle; projected hit testing stays in FlowState.
struct ProjectedVisual {
    child: AnyElement,
    source: RectF32,
    source_center: PointF32,
    target_center: PointF32,
    clip: RectF32,
    angle: f32,
    distance: f32,
    flip_y: bool,
}
impl IntoElement for ProjectedVisual {
    type Element = Self;
    fn into_element(self) -> Self { self }
}
impl Element for ProjectedVisual {
    type RequestLayoutState=();
    type PrepaintState=();
    fn id(&self) -> Option<ElementId> { None }
    fn source_location(&self)->Option<&'static std::panic::Location<'static>> { None }
    fn request_layout(&mut self,_:Option<&GlobalElementId>,_:Option<&InspectorElementId>,
        window:&mut Window,cx:&mut App)->(LayoutId,()) {
        (self.child.request_layout(window,cx),())
    }
    fn prepaint(&mut self,_:Option<&GlobalElementId>,_:Option<&InspectorElementId>,
        _:Bounds<Pixels>,_:&mut (),window:&mut Window,cx:&mut App) {
        self.child.prepaint(window,cx);
    }
    fn paint(&mut self,_:Option<&GlobalElementId>,_:Option<&InspectorElementId>,
        bounds:Bounds<Pixels>,_:&mut (),_:&mut (),window:&mut Window,cx:&mut App) {
        let origin=point(bounds.origin.x-px(self.source.x),bounds.origin.y-px(self.source.y));
        let mk_point=|p:PointF32|point(origin.x+px(p.x),origin.y+px(p.y));
        let mk_bounds=|r:RectF32|Bounds{origin:mk_point(PointF32::new(r.x,r.y)),size:size(px(r.width),px(r.height))};
        window.with_projective_layer(mk_bounds(self.source),mk_point(self.source_center),
            mk_point(self.target_center),mk_bounds(self.clip),self.angle,self.distance,
            self.flip_y,|window|self.child.paint(window,cx));
    }
}

/// Controlled GPUI view for ListenFree's original album Cover Flow page.
pub struct ListenFreeAlbumFlow {
    id: ElementId,
    focus_handle: FocusHandle,
    epoch: Instant,
    state: FlowState,
    viewport_override: Option<(f32, f32)>,
    on_event: Option<FlowEventHandler>,
    native_gpu: bool,
    perspective_renderer: Option<FlowPerspectiveCardRenderer>,
    reflection_renderer: Option<FlowReflectionRenderer>,
    /// Window-space logical origin of `#library-album-flow`, updated in `canvas` prepaint.
    stage_origin: Rc<Cell<Option<(f32, f32)>>>,
    /// Per-card hit targets matching the exact geometry rendered in the last frame
    /// (bounded to `<= 5` interactive cards). Used in GPU mode for quad + z-order hits.
    hit_targets: Vec<FlowCardHitTarget>,
    pointer_over_interactive: bool,
    pressed_binding: Option<FlowCardBinding>,
    collection_blocked: bool,
    collection_hidden_album: Option<i64>,
    collection_artwork: CurrentArtwork,
}

impl ListenFreeAlbumFlow {
    pub fn new(id: impl Into<ElementId>, config: FlowConfig, cx: &mut Context<Self>) -> Self {
        Self {
            id: id.into(),
            focus_handle: cx.focus_handle(),
            epoch: Instant::now(),
            state: FlowState::new(config),
            viewport_override: None,
            on_event: None,
            native_gpu: false,
            perspective_renderer: None,
            reflection_renderer: None,
            stage_origin: Rc::new(Cell::new(None)),
            hit_targets: Vec::with_capacity(layout::INTERACTIVE_RADIUS * 2 + 1),
            pointer_over_interactive: false,
            pressed_binding: None,
            collection_blocked: false,
            collection_hidden_album: None,
            collection_artwork: CurrentArtwork::default(),
        }
    }

    pub fn set_on_event(&mut self, handler: Option<FlowEventHandler>) {
        self.on_event = handler;
    }

    /// Activate the pinned GPUI device-space isolation/composite implementation.
    pub fn enable_native_gpu(&mut self) {
        self.native_gpu = true;
        self.state.set_geometry_mode(FlowGeometryMode::Projected3D);
    }

    /// Attaches Dot's GPU renderer for true ±28° Y-axis perspective cards.
    pub fn set_perspective_renderer(&mut self, renderer: Option<FlowPerspectiveCardRenderer>) {
        let mode = if self.native_gpu || renderer.is_some() {
            FlowGeometryMode::Projected3D
        } else {
            FlowGeometryMode::FlatFallback
        };
        self.perspective_renderer = renderer;
        self.state.set_geometry_mode(mode);
        self.hit_targets.clear();
        self.pointer_over_interactive = false;
        self.pressed_binding = None;
    }

    fn local_stage_point(&self, window_x: f32, window_y: f32) -> Option<PointF32> {
        let (ox, oy) = self.stage_origin.get()?;
        let lx = window_x - ox;
        let ly = window_y - oy;
        if lx.is_finite() && ly.is_finite() {
            Some(PointF32::new(lx, ly))
        } else {
            None
        }
    }

    fn selected_rendered_mode(&self) -> FlowGeometryMode {
        self.state
            .selected_album_id()
            .and_then(|id| {
                let idx = self.state.selected_album_index();
                self.hit_targets
                    .iter()
                    .find(|t| t.binding.album_index == idx && t.binding.album_id == id)
                    .map(|t| t.geometry_mode)
            })
            .unwrap_or_else(|| self.state.geometry_mode())
    }

    /// Attaches Dot's GPU renderer for vertically flipped artwork reflections.
    pub fn set_reflection_renderer(&mut self, renderer: Option<FlowReflectionRenderer>) {
        self.reflection_renderer = renderer;
    }

    pub fn supports_true_perspective(&self) -> bool {
        self.native_gpu || self.perspective_renderer.is_some()
    }

    pub fn supports_flipped_reflection(&self) -> bool {
        self.native_gpu || self.reflection_renderer.is_some()
    }

    /// Returns `true` only once both GPU perspective and flipped-reflection
    /// callbacks are attached.
    pub fn is_production_flow_ready(&self) -> bool {
        self.supports_true_perspective() && self.supports_flipped_reflection()
    }

    /// Optional explicit page dimensions for embedded/test hosts where the flow
    /// view does not fill the entire window viewport.
    pub fn set_viewport_override(&mut self, size: Option<(f32, f32)>, cx: &mut Context<Self>) {
        self.viewport_override = size;
        if let Some((w, h)) = size {
            self.state.set_viewport(w, h);
        }
        cx.notify();
    }

    pub fn set_collection_presentation(&mut self, blocked:bool, hidden:Option<i64>, cx:&mut Context<Self>){
        if self.collection_blocked==blocked && self.collection_hidden_album==hidden{return;}
        self.collection_blocked=blocked;
        self.collection_hidden_album=hidden;
        if blocked {
            self.state.clear_hover(self.now_ms());
            self.pointer_over_interactive=false;
            self.pressed_binding=None;
            self.hit_targets.clear();
        }
        cx.notify();
    }

    pub(super) fn collection_artwork(&self)->CurrentArtwork {self.collection_artwork.clone()}

    pub fn state(&self) -> &FlowState {
        &self.state
    }

    pub fn sync_snapshot(&mut self, snapshot: FlowSnapshot, cx: &mut Context<Self>) -> bool {
        let now_ms = self.now_ms();
        let (accepted, events) = self.state.sync_snapshot(snapshot, now_ms);
        if accepted {
            self.emit_events(events, cx);
            cx.notify();
        }
        accepted
    }

    pub fn sync_config(&mut self, config: FlowConfig, cx: &mut Context<Self>) {
        let now_ms = self.now_ms();
        let events = self.state.sync_config(config, now_ms);
        self.emit_events(events, cx);
        cx.notify();
    }

    pub fn save_navigation_state(&self) -> FlowNavigationState {
        self.state.save_navigation_state()
    }

    pub fn restore_navigation_state(&mut self, state: FlowNavigationState, cx: &mut Context<Self>) {
        let events = self.state.restore_navigation_state(state, self.now_ms());
        self.emit_events(events, cx);
        cx.notify();
    }

    fn now_ms(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64() * 1000.0
    }

    fn emit_events(&self, events: Vec<FlowEvent>, cx: &mut Context<Self>) {
        if events.is_empty() {
            return;
        }
        let Some(handler) = self.on_event.clone() else {
            return;
        };
        cx.defer(move |cx| {
            for ev in events {
                handler(ev, cx);
            }
        });
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.collection_blocked {return;}
        let mods = &ev.keystroke.modifiers;
        if mods.control || mods.alt || mods.platform || mods.shift {
            return;
        }
        let now_ms = self.now_ms();
        let handled = match ev.keystroke.key.as_str() {
            "left" => {
                let events = self.state.select_relative(-1, now_ms);
                let changed = !events.is_empty();
                self.emit_events(events, cx);
                changed
            }
            "right" => {
                let events = self.state.select_relative(1, now_ms);
                let changed = !events.is_empty();
                self.emit_events(events, cx);
                changed
            }
            "home" => {
                let events = self.state.select_index(0, now_ms);
                let changed = !events.is_empty();
                self.emit_events(events, cx);
                changed
            }
            "end" => {
                let last = self.state.snapshot().albums.len().saturating_sub(1);
                let events = self.state.select_index(last, now_ms);
                let changed = !events.is_empty();
                self.emit_events(events, cx);
                changed
            }
            "enter" | "space" => {
                let mode = self.selected_rendered_mode();
                if let Some(open_ev) = self.state.activate_selected_with_mode(mode) {
                    self.emit_events(vec![open_ev], cx);
                    true
                } else {
                    false
                }
            }
            _ => false,
        };
        if handled {
            window.prevent_default();
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// Original flat card visual. The native projection transforms this entire
    /// subtree, including both text lines, cover, border and shadow together.
    fn render_flat_card_visual(
        &self,
        payload: &FlowCardRenderPayload,
        metrics: &FlowMetrics,
        palette: FlowPalette,
        dpr: f32,
    ) -> AnyElement {
        let b = payload.unprojected_bounds;
        let tint_rgba = palette.card_tint_rgba(payload.is_active);
        let tint_top = layout::scale_rgba_lightness(tint_rgba, layout::GLASS_LIGHTER_FACTOR);
        let tint_bottom =
            layout::scale_rgba_lightness(tint_rgba, 1.0 / layout::GLASS_DARKER_FACTOR);
        let edge_rgba = palette.card_edge_rgba(payload.is_active);
        let shadow_rgba = palette.card_shadow_rgba(payload.is_active);
        let border_w = layout::physical_border_width(dpr);

        let cover_rect = payload.artwork_unprojected_rect;
        let cover_local_x = cover_rect.x - b.x;
        let cover_local_y = cover_rect.y - b.y;
        let cover_id = ElementId::Name(SharedString::from(format!(
            "flow-art:{}:{}",
            payload.binding.album_index, payload.binding.album_id
        )));
        let cover_el=if payload.is_active {
            if let CoverTarget::LibraryAlbum(id)=&payload.cover_target {
                let key=ManagedImageKey::Album(*id);
                Some(managed_image(cover_id,key.clone()).size_full()
                    .rounded(px(payload.artwork_corner_radius))
                    .thumb_max(payload.cover_pixel_size).object_fit(gpui::ObjectFit::Cover)
                    .capture_current(self.collection_artwork.clone())
                    .fallback_frame(self.collection_artwork.for_key(&key)).into_any_element())
            }else{render_cover_layer(cover_id,&payload.cover_target,payload.cover_pixel_size,payload.artwork_corner_radius)}
        }else{render_cover_layer(cover_id,&payload.cover_target,payload.cover_pixel_size,payload.artwork_corner_radius)};

        let text_scale = metrics.layout_scale.min(layout::CARD_TEXT_SCALE_MAX);
        let effective_scale = payload.effective_scale;
        let title_top = layout::TITLE_TOP_MARGIN * metrics.layout_scale * effective_scale;
        let title_font_px = layout::TITLE_FONT_SIZE * text_scale * effective_scale;
        let artist_top = layout::ARTIST_TOP_MARGIN * metrics.layout_scale * effective_scale;
        let artist_font_px = layout::ARTIST_FONT_SIZE * text_scale * effective_scale;
        let text_w = (b.width - layout::TITLE_SIDE_MARGIN_TOTAL * effective_scale).max(0.0);
        let text_x = (b.width - text_w) * 0.5;
        let artist_color = if payload.is_active {
            palette.card_artist_active_rgb
        } else {
            palette.card_artist_inactive_rgb
        };

        // Only the native, unrotated center card samples the actual previous
        // scene directly. Projected side-card staging cannot capture that
        // background correctly, so retains its existing shell. When the
        // album detail owns a stronger backdrop, skip this redundant capture.
        let optical=self.native_gpu&&payload.is_active&&payload.angle_deg.abs()<0.0001&&!self.collection_blocked;
        let dark=self.state.config().dark_mode;
        let material=crate::ui::library::collection_morph::Frame::new(0.,0.,b.width,b.height,payload.card_corner_radius);
        div()
            .absolute()
            .left(px(b.x))
            .top(px(b.y))
            .w(px(b.width))
            .h(px(b.height))
            .opacity(payload.opacity)
            .when(optical,|d|d.child(crate::ui::library::collection_morph::glass(material,dark,0.)))
            // Original side-card shadow/tint (no misleading isolated blur).
            .when(!optical,|d|d.child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(layout::GLASS_SHADOW_OFFSET_Y))
                    .w(px(b.width))
                    .h(px(b.height))
                    .rounded(px(payload.card_corner_radius))
                    .bg(rgba(shadow_rgba)),
            ))
            // Non-frosted GlassSurface gradient + 1 physical-px highlight border for projected cards.
            .when(!optical, |d| {
                let inner_radius = (payload.card_corner_radius - border_w).max(0.0);
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(payload.card_corner_radius))
                        .border(px(border_w))
                        .border_color(rgba(edge_rgba))
                        .child(
                            div()
                                .relative()
                                .size_full()
                                .child(three_stop_vertical_gradient(
                                    layout::GLASS_GRADIENT_MID_STOP,
                                    tint_top,
                                    tint_rgba,
                                    tint_bottom,
                                    inner_radius,
                                )),
                        ),
                )
            })
            // Title (`LibraryPage.qml:332-344`).
            .child(
                div()
                    .absolute()
                    .left(px(text_x))
                    .top(px(title_top))
                    .w(px(text_w))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_center()
                    .text_size(px(title_font_px))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(palette.card_title_rgb))
                    .child(SharedString::from(payload.title.clone())),
            )
            // Artist (`LibraryPage.qml:346-357`).
            .child(
                div()
                    .absolute()
                    .left(px(text_x))
                    .top(px(artist_top))
                    .w(px(text_w))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_center()
                    .text_size(px(artist_font_px))
                    .text_color(rgb(artist_color))
                    .child(SharedString::from(payload.artist.clone())),
            )
            // CoverArt (`LibraryPage.qml:318-330`, `CoverArt.qml:69-75`).
            .child(
                div()
                    .absolute()
                    .left(px(cover_local_x))
                    .top(px(cover_local_y))
                    .w(px(cover_rect.width))
                    .h(px(cover_rect.height))
                    .rounded(px(payload.artwork_corner_radius))
                    .overflow_hidden()
                    .child(render_placeholder(
                        cover_rect.width,
                        palette,
                        payload.artwork_corner_radius,
                    ))
                    .when_some(cover_el, |this, el| {
                        this.child(div().absolute().inset_0().child(el))
                    }),
            )
            .into_any_element()
    }

    fn render_native_card(&self,payload:&FlowCardRenderPayload,metrics:&FlowMetrics,
        palette:FlowPalette,dpr:f32)->AnyElement {
        // The center card can draw normally: zero rotation is identical.
        if payload.angle_deg.abs()<0.0001 {
            return self.render_flat_card_visual(payload,metrics,palette,dpr);
        }
        let mut staged=payload.clone();
        let b=payload.unprojected_bounds;
        let x=((metrics.flow_width-b.width)*0.5).max(0.0);
        let y=((metrics.flow_height-b.height)*0.5).max(0.0);
        staged.unprojected_bounds.x=x;
        staged.unprojected_bounds.y=y;
        staged.artwork_unprojected_rect.x+=x-b.x;
        staged.artwork_unprojected_rect.y+=y-b.y;
        let child=self.render_flat_card_visual(&staged,metrics,palette,dpr);
        let source=RectF32::new(x,y,b.width,b.height+layout::GLASS_SHADOW_OFFSET_Y);
        ProjectedVisual { child,source,source_center:PointF32::new(x+b.width*0.5,y+b.height*0.5),
            target_center:payload.center,clip:payload.clip_rect,angle:payload.angle_deg,
            distance:payload.perspective_distance_px,flip_y:false }.into_any_element()
    }

    fn render_native_reflection(
        &self,
        payload: &FlowReflectionRenderPayload,
        card: Option<&FlowCardRenderPayload>,
        metrics: &FlowMetrics,
    ) -> Option<AnyElement> {
        let proj = model::compute_coplanar_reflection_projection(payload, card, metrics)?;
        let id = ElementId::Name(SharedString::from(format!(
            "flow-reflect:{}:{}",
            payload.binding.album_index, payload.binding.album_id
        )));
        let cover = render_cover_layer(
            id,
            &payload.cover_target,
            payload.cover_pixel_size,
            proj.corner_radius,
        )?;
        let child = div()
            .absolute()
            .left(px(proj.source.x))
            .top(px(proj.source.y))
            .w(px(proj.source.width))
            .h(px(proj.source.height))
            .when(proj.corner_radius > 0.0, |d| {
                d.rounded(px(proj.corner_radius))
            })
            .overflow_hidden()
            .opacity(payload.effective_opacity)
            .child(cover)
            .into_any_element();
        // Compose only the reflected artwork; native shader projects it onto the
        // exact same Y-axis plane as its card and applies the 3-stop vertical fade.
        Some(
            ProjectedVisual {
                child,
                source: proj.source,
                source_center: proj.source_center,
                target_center: proj.target_center,
                clip: proj.clip,
                angle: proj.angle_deg,
                distance: proj.perspective_distance_px,
                flip_y: true,
            }
            .into_any_element(),
        )
    }

    /// Flat fallback rectangular hitbox used ONLY when no interactive card is
    /// rendered through Dot's GPU perspective callback.
    fn render_card_hitbox(
        &self,
        payload: &FlowCardRenderPayload,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let b = payload.unprojected_bounds;
        let binding = payload.binding;
        let card_id = ElementId::Name(SharedString::from(format!(
            "flow-card:{}:{}",
            binding.album_index, binding.album_id
        )));

        div()
            .id(card_id)
            .absolute()
            .left(px(b.x))
            .top(px(b.y))
            .w(px(b.width))
            .h(px(b.height))
            .when(payload.interactive, |this| {
                this.cursor_pointer()
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if this
                            .state
                            .set_card_hovered(binding, *hovered, this.now_ms())
                        {
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        let events = this.state.click_card_bound_with_mode(
                            binding,
                            FlowGeometryMode::FlatFallback,
                            this.now_ms(),
                        );
                        this.focus_handle.focus(window, cx);
                        this.emit_events(events, cx);
                        cx.stop_propagation();
                        cx.notify();
                    }))
            })
            .into_any_element()
    }
}

impl Focusable for ListenFreeAlbumFlow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ListenFreeAlbumFlow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now_ms = self.now_ms();
        let dpr = window.scale_factor();
        let (page_w, page_h) = self.viewport_override.unwrap_or_else(|| {
            let vp = window.viewport_size();
            (f32::from(vp.width), f32::from(vp.height))
        });
        let mut cfg = self.state.config();
        let dpr_changed = (cfg.dpr - layout::sanitize_dpr(dpr)).abs() > 1e-4;
        if dpr_changed {
            cfg.dpr = layout::sanitize_dpr(dpr);
            let _ = self.state.sync_config(cfg, now_ms);
        }
        self.state.set_viewport(page_w, page_h);

        if self.state.tick(now_ms) {
            window.request_animation_frame();
        }

        let cfg = self.state.config();
        let palette = FlowPalette::for_theme(cfg.dark_mode, cfg.canvas_dark);
        let frame = self.state.build_render_frame();
        let metrics = frame.metrics;

        // Build visual layers (back-to-front by ascending z_index) and record
        // exact per-card rendered geometry modes for hit-testing and open events.
        self.hit_targets.clear();
        let mut has_projected_interactive = false;
        let mut visual_elements = Vec::with_capacity(frame.cards.len());
        let mut flat_hitbox_cards = Vec::with_capacity(frame.cards.len());
        for card in &frame.cards {
            if !card.visual_loaded || self.collection_hidden_album==Some(card.binding.album_id) { continue; }
            let rect=card.corners.bounding_rect();
            let clip=card.clip_rect;
            if self.native_gpu && (card.opacity<=0.001 || rect.x+rect.width<clip.x ||
                rect.x>clip.x+clip.width || rect.y+rect.height+layout::GLASS_SHADOW_OFFSET_Y<clip.y ||
                rect.y>clip.y+clip.height || clip.width<=0. || clip.height<=0.) {
                // The QML loader keeps distance-three covers ready. Lay out an
                // invisible zero-sized image only; no draw or isolation pass.
                let id=ElementId::Name(SharedString::from(format!("flow-art:{}:{}",card.binding.album_index,card.binding.album_id)));
                if let Some(cover)=render_cover_layer(id,&card.cover_target,card.cover_pixel_size,0.0){
                    visual_elements.push(div().absolute().size(px(0.)).child(cover).into_any_element());
                }
                continue;
            }
            let projected_visual = if self.native_gpu {
                Some(self.render_native_card(card,&metrics,palette,cfg.dpr))
            } else { self.perspective_renderer.as_ref()
                .and_then(|renderer| renderer(card, &metrics, window, cx)) };
            let card_mode = if projected_visual.is_some() {
                FlowGeometryMode::Projected3D
            } else {
                FlowGeometryMode::FlatFallback
            };
            let visual = projected_visual
                .unwrap_or_else(|| self.render_flat_card_visual(card, &metrics, palette, cfg.dpr));
            visual_elements.push(visual);
            if card.interactive && !self.collection_blocked {
                self.hit_targets.push(card.hit_target(card_mode));
                if card_mode == FlowGeometryMode::Projected3D {
                    has_projected_interactive = true;
                } else {
                    flat_hitbox_cards.push(card);
                }
            }
        }

        // Only mount axis-aligned per-card hitbox divs in pure flat fallback mode.
        // When any interactive card renders with true perspective, pointer hit-testing
        // runs on `#library-album-flow` across `self.hit_targets` using each card's
        // actual geometry (4-corner projected quad or flat fallback rect) and z-order.
        let mut hitbox_elements = Vec::new();
        if !has_projected_interactive {
            self.pointer_over_interactive = false;
            self.pressed_binding = None;
            hitbox_elements.reserve(flat_hitbox_cards.len());
            for card in flat_hitbox_cards {
                hitbox_elements.push(self.render_card_hitbox(card, cx));
            }
        }

        // Build reflection elements ONLY via Dot's GPU flipped-UV renderer;
        // never emit an unflipped copy pretending to be a reflection.
        let mut reflection_elements = Vec::with_capacity(frame.reflections.len());
        if self.native_gpu {
            for reflection in &frame.reflections {
                if self.collection_hidden_album != Some(reflection.binding.album_id) {
                    let matching_card = frame.cards.iter().find(|card| {
                        card.binding.album_id == reflection.binding.album_id
                            && card.binding.album_index == reflection.binding.album_index
                    });
                    if let Some(el) =
                        self.render_native_reflection(reflection, matching_card, &metrics)
                    {
                        reflection_elements.push(el);
                    }
                }
            }
        } else if let Some(renderer) = self.reflection_renderer.as_ref() {
            for reflection in &frame.reflections {
                if let Some(el) = renderer(reflection, window, cx) {
                    reflection_elements.push(el);
                }
            }
        }

        let stops = palette.reflection_stops();
        let empty_search = frame.empty_search_text;
        let origin_cell = self.stage_origin.clone();

        div()
            .id(self.id.clone())
            .track_focus(&self.focus_handle)
            .when(!self.collection_blocked,|d|d.tab_index(0))
            .relative()
            .w_full()
            .h_full()
            .overflow_hidden()
            .on_key_down(cx.listener(Self::handle_key_down))
            // Header (`LibraryPage.qml:170-188`, non-grid Flow positioning).
            .child(
                div()
                    .absolute()
                    .left(px(layout::HEADER_TITLE_X))
                    .top(px(layout::HEADER_TITLE_Y))
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(layout::HEADER_COUNT_GAP))
                    .child(
                        div()
                            .text_size(px(layout::HEADER_TITLE_FONT_SIZE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.header_title_rgb))
                            .child(frame.header_title),
                    )
                    .child(
                        div()
                            .mt(px(layout::HEADER_COUNT_OFFSET_Y))
                            .text_size(px(layout::HEADER_COUNT_FONT_SIZE))
                            .text_color(rgb(palette.header_count_rgb))
                            .child(SharedString::from(frame.header_count_text)),
                    ),
            )
            // Bounded Cover Flow stage (`LibraryPage.qml:215-449`).
            .when(frame.flow_enabled, |this| {
                this.child(
                    div()
                        .id("library-album-flow")
                        .absolute()
                        .left_0()
                        .top(px(metrics.flow_y))
                        .w(px(metrics.flow_width))
                        .h(px(metrics.flow_height))
                        .overflow_hidden()
                        .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, window, cx| {
                            if this.collection_blocked {return;}
                            let dy: f32 = ev.delta.pixel_delta(px(1.0)).y.into();
                            let events = this.state.step_wheel(dy as f64, this.now_ms());
                            if !events.is_empty() {
                                this.emit_events(events, cx);
                                window.prevent_default();
                                cx.stop_propagation();
                                cx.notify();
                            }
                        }))
                        .when(has_projected_interactive, |stage| {
                            stage
                                .cursor(if self.pointer_over_interactive {
                                    CursorStyle::PointingHand
                                } else {
                                    CursorStyle::Arrow
                                })
                                .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                                    let wx: f32 = ev.position.x.into();
                                    let wy: f32 = ev.position.y.into();
                                    let hit = this
                                        .local_stage_point(wx, wy)
                                        .and_then(|pt| model::hit_test_targets(&this.hit_targets, pt));
                                    let now_ms = this.now_ms();
                                    let over = hit.is_some();
                                    let hover_changed = match hit {
                                        Some(target) => {
                                            this.state.set_card_hovered(target.binding, true, now_ms)
                                        }
                                        None => this.state.clear_hover(now_ms),
                                    };
                                    if over != this.pointer_over_interactive || hover_changed {
                                        this.pointer_over_interactive = over;
                                        cx.notify();
                                    }
                                }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                                        let wx: f32 = ev.position.x.into();
                                        let wy: f32 = ev.position.y.into();
                                        let hit = this.local_stage_point(wx, wy).and_then(|pt| {
                                            model::hit_test_targets(&this.hit_targets, pt)
                                        });
                                        if let Some(target) = hit {
                                            this.pressed_binding = Some(target.binding);
                                            this.focus_handle.focus(window, cx);
                                            cx.stop_propagation();
                                        } else {
                                            this.pressed_binding = None;
                                        }
                                    }),
                                )
                                .on_mouse_up(
                                    MouseButton::Left,
                                    cx.listener(|this, ev: &MouseUpEvent, _, cx| {
                                        let Some(pressed) = this.pressed_binding.take() else {
                                            return;
                                        };
                                        let wx: f32 = ev.position.x.into();
                                        let wy: f32 = ev.position.y.into();
                                        let hit = this.local_stage_point(wx, wy).and_then(|pt| {
                                            model::hit_test_targets(&this.hit_targets, pt)
                                        });
                                        if let Some(target) = hit
                                            && target.binding == pressed
                                        {
                                            let events = this.state.click_card_bound_with_mode(
                                                pressed,
                                                target.geometry_mode,
                                                this.now_ms(),
                                            );
                                            this.emit_events(events, cx);
                                            cx.stop_propagation();
                                            cx.notify();
                                        }
                                    }),
                                )
                                .on_mouse_up_out(
                                    MouseButton::Left,
                                    cx.listener(|this, _: &MouseUpEvent, _, _| {
                                        this.pressed_binding = None;
                                    }),
                                )
                                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                    if !*hovered {
                                        let hover_changed = this.state.clear_hover(this.now_ms());
                                        if this.pointer_over_interactive || hover_changed {
                                            this.pointer_over_interactive = false;
                                            cx.notify();
                                        }
                                    }
                                }))
                                .child(
                                    div().absolute().inset_0().child(
                                        canvas(
                                            move |bounds, _, _| {
                                                let ox: f32 = bounds.origin.x.into();
                                                let oy: f32 = bounds.origin.y.into();
                                                if ox.is_finite() && oy.is_finite() {
                                                    origin_cell.set(Some((ox, oy)));
                                                }
                                            },
                                            |_, (), _, _| {},
                                        )
                                        .size_full(),
                                    ),
                                )
                        })
                        // Reflection clip slot at z = 0 behind cards (`LibraryPage.qml:378-448`;
                        // cards have `z = 26..=30`). When `reflection_renderer` is unattached,
                        // keep the slot empty rather than painting an unflipped copy or mask slab.
                        .map(|stage| {
                          if self.native_gpu { stage.children(reflection_elements) }
                          else { stage.child(
                            div()
                                .id("library-album-flow-reflections")
                                .absolute()
                                .left_0()
                                .top(px(metrics.reflection_clip_y))
                                .w(px(metrics.flow_width))
                                .h(px(metrics.reflection_clip_height))
                                .overflow_hidden()
                                .when(!reflection_elements.is_empty(), |slot| {
                                    // Translate child back to `#albumFlow`-local coordinates so
                                    // GPU reflection callbacks share one unified coordinate space.
                                    // Note: `slot` already applies `opacity(0.18)` so callbacks
                                    // inside it should use `payload.item_opacity` (not
                                    // `effective_opacity`). GPUI does not group-composite container
                                    // opacity like Qt Quick; for dynamic backgrounds Dot's GPU
                                    // shader may apply `payload.gradient_stops` alpha directly.
                                    slot.opacity(layout::REFLECTION_LAYER_OPACITY)
                                        .child(
                                            div()
                                                .absolute()
                                                .left_0()
                                                .top(px(-metrics.reflection_clip_y))
                                                .w(px(metrics.flow_width))
                                                .h(px(metrics.flow_height))
                                                .children(reflection_elements),
                                        )
                                        // 3-stop vertical fade mask (`LibraryPage.qml:439-447`).
                                        .child(three_stop_vertical_gradient(
                                            stops[1].0, stops[0].1, stops[1].1, stops[2].1, 0.0,
                                        ))
                                }),
                        ) } })
                        // Visual cards back-to-front (`z = 26..=30`).
                        .children(visual_elements)
                        // Flat fallback hitboxes only; empty in GPU true-perspective mode.
                        .children(hitbox_elements),
                )
            })
            // Empty search message (`LibraryPage.qml:489-495`).
            .when_some(empty_search, |this, text| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .text_size(px(layout::EMPTY_SEARCH_FONT_SIZE))
                                .text_color(rgb(palette.empty_search_rgb))
                                .child(SharedString::from(text)),
                        ),
                )
            })
    }
}
