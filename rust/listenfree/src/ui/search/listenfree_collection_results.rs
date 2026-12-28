//! Controlled GPUI product view for ListenFree's original `SearchPage`
//! collection results grid (`searchCollectionGrid`, playlists & albums) and
//! centered empty-result state.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SearchPage.qml` (lines 13-38, 100-125, 178-198)
//! - `music_player_desktop/components/ArtworkTile.qml`
//! - `music_player_desktop/components/CoverArt.qml` (lines 60-76)
//! - `music_player_desktop/components/ScrollPosition.qml` (lines 11-50)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 56-62, 80-86)
//! - `music_player_desktop/translations/en_US.json`
//!
//! Integration boundaries & honest differences:
//! - **Controlled widget (no networking, persistence, source parsing, or queues)**:
//!   Dot wires this module into `search.rs`, feeds `Arc<CollectionResultsSnapshot>`,
//!   handles [`CollectionResultsEvent::CollectionActivated`], injects the
//!   authorized artwork element callback, and optionally mounts #78's
//!   `ListenFreeOnlineSearchFooter` via [`Self::set_footer_renderer`].
//! - **Songs remain on existing real `SongTable` host**: when
//!   `dataset.key.category == CollectionCategory::Songs`, this view renders an
//!   empty element (`SearchPage.qml:103`).
//! - **Global font inheritance**: no hardcoded font family is applied so every
//!   text node inherits the active application font (#98).
//! - **Cover placeholder**: renders bare `#8597a5` rounded rectangle (`size / 10`)
//!   with centered `LISTENFREE_MUSIC` glyph (`#e0ffffff`, `min(30, size * 0.5)`),
//!   no drop shadow (`CoverArt.qml:62-63`). When the host returns `None` or
//!   `item.artwork` is missing/blank, the placeholder stays visible.
//! - **Virtualized bounded scrolling**: custom GPUI `Element` renders only rows
//!   within `[scroll_y - 120, scroll_y + grid_height + 120]` (`cacheBuffer: 120`)
//!   plus the optional inline pagination footer directly beneath the last row.
//!   Reuses exact `UniformListScrollHandle` semantics from `uniform_grid.rs`
//!   without altering any shared component.
//! - **Zero idle redraws**: `window.request_animation_frame()` is scheduled only
//!   while at least one tile hover/press `150ms OutCubic` transition is active.
//! - **Non-intrusive empty state**: centered in the enclosing page coordinates
//!   with `8px` spacing and `16px`/`12px` bilingual text (host-sanitized error
//!   preferred), without capturing pointer events over the grid or footer.
//! - **Standalone verification status**: `model.rs`, `layout.rs`, and `tests.rs`
//!   are verified offline via `rustc --edition=2024 --test -D warnings`. Full
//!   GPUI crate compilation and Windows x64 runtime checks must be executed in an
//!   environment with crates.io/locked dependencies available.

pub mod layout;
pub mod model;
#[cfg(test)]
mod tests;

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Instant};

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Context, Element, ElementId, FontWeight,
    GlobalElementId, Hitbox, InspectorElementId, InteractiveElement, Interactivity, IntoElement,
    ItemSize, LayoutId, MouseButton, Overflow, ParentElement, Pixels, Point, Render, SharedString,
    StatefulInteractiveElement, Styled, UniformListScrollHandle, WeakEntity, Window, div, point,
    prelude::FluentBuilder, px, relative, rgb, rgba, size,
};

use crate::ui::components::icons::{LISTENFREE_MUSIC, icon};

pub use self::layout::{
    CollectionGridLayout, CollectionPalette, FOOTER_TOTAL_HEIGHT, GRID_CACHE_BUFFER_PX,
    GRID_HORIZONTAL_INSET, GRID_WIDTH_PADDING, GRID_X, GRID_Y,
};
pub use self::model::{
    CollectionArtwork, CollectionCategory, CollectionDatasetId, CollectionDatasetKey,
    CollectionItem, CollectionItemId, CollectionKind, CollectionLocale, CollectionMotion,
    CollectionResultsEvent, CollectionResultsModel, CollectionResultsSnapshot,
    CollectionScrollState, CollectionTheme, CollectionViewport, EmptyStateCopy, PROVIDER_BILI,
    PROVIDER_KG, PROVIDER_KW, PROVIDER_MG, PROVIDER_TX, PROVIDER_WY, ProviderId,
};

/// Read-only borrowed artwork request passed to the host renderer for each
/// visible tile that carries a non-empty host-authorized artwork token.
pub struct CollectionArtworkRequest<'a> {
    pub item_id: &'a CollectionItemId,
    pub resource_key: &'a str,
    pub element_key: &'a str,
    /// Currently painted square edge (`tile_size * scale`).
    pub visual_size: f32,
    /// Currently painted corner radius (`visual_size / 10.0`).
    pub corner_radius: f32,
    /// Unscaled decode size hint (`ArtworkTile.qml:11`: 320, or DPR-scaled).
    pub source_pixel_size: u32,
}

/// Host callback returning the authorized artwork `AnyElement`, or `None` to
/// keep the `#8597a5` + music-glyph placeholder visible.
pub type CollectionArtworkRenderer =
    Rc<dyn Fn(CollectionArtworkRequest<'_>, &mut Window, &mut App) -> Option<AnyElement> + 'static>;

/// Layout request passed to the host-injected pagination footer renderer (e.g.
/// #78's `ListenFreeOnlineSearchFooter`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollectionFooterRequest {
    /// Full enclosing `SearchPage` width (`grid_width + 16.0`), matching
    /// `ListenFreeOnlineSearchFooter::set_page_width`.
    pub page_width: f32,
    /// Inner `collectionGrid` width (`page_width - 16.0`).
    pub grid_width: f32,
    /// Reserved vertical height matching `SearchPage.qml:132` (`56 + 110 = 166.0`).
    pub height: f32,
}

pub type CollectionFooterRenderer =
    Rc<dyn Fn(CollectionFooterRequest, &mut Window, &mut App) -> AnyElement + 'static>;

/// Event callback cloned out of the entity before invocation so hosts may
/// immediately call `sync_snapshot` without re-entrant borrow panics.
pub type CollectionResultsEventHandler =
    Rc<dyn Fn(CollectionResultsEvent, &mut Window, &mut App) + 'static>;

/// Shared bridge allowing `CollectionVirtualGrid::prepaint` to resolve scroll
/// resets and pending restores using exact measured viewport bounds without
/// calling `cx.notify()` during prepaint.
struct ScrollSyncBridge {
    model: CollectionResultsModel,
    applied_revision: u64,
}

impl ScrollSyncBridge {
    fn new(snapshot: Arc<CollectionResultsSnapshot>) -> Self {
        let model = CollectionResultsModel::new(snapshot);
        let applied_revision = model.scroll_revision();
        Self {
            model,
            applied_revision,
        }
    }
}

/// Controlled GPUI view rendering ListenFree's online `SearchPage` collection
/// grid (`Playlists` / `Albums`) with an optional host-injected footer.
pub struct ListenFreeCollectionResults {
    id: ElementId,
    bridge: Rc<RefCell<ScrollSyncBridge>>,
    scroll_handle: UniformListScrollHandle,
    artwork_renderer: Option<CollectionArtworkRenderer>,
    footer_renderer: Option<CollectionFooterRenderer>,
    footer_height: f32,
    footer_height_override: Option<f32>,
    on_event: Option<CollectionResultsEventHandler>,
    origin_instant: Instant,
}

impl ListenFreeCollectionResults {
    pub fn new(snapshot: Arc<CollectionResultsSnapshot>, _cx: &mut Context<Self>) -> Self {
        let footer_height = layout::finite_non_negative(snapshot.footer_height);
        Self {
            id: ElementId::Name(SharedString::from("listenfree-search-collection-results")),
            bridge: Rc::new(RefCell::new(ScrollSyncBridge::new(snapshot))),
            scroll_handle: UniformListScrollHandle::new(),
            artwork_renderer: None,
            footer_renderer: None,
            footer_height,
            footer_height_override: None,
            on_event: None,
            origin_instant: Instant::now(),
        }
    }

    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    /// Exposes the underlying `UniformListScrollHandle` if the host attaches a
    /// companion scrollbar without mutating this widget.
    pub fn scroll_handle(&self) -> UniformListScrollHandle {
        self.scroll_handle.clone()
    }

    pub fn set_on_event(&mut self, handler: CollectionResultsEventHandler) {
        self.on_event = Some(handler);
    }

    pub fn set_artwork_renderer(
        &mut self,
        renderer: Option<CollectionArtworkRenderer>,
        cx: &mut Context<Self>,
    ) {
        self.artwork_renderer = renderer;
        cx.notify();
    }

    /// Mounts the host-injected pagination footer (typically #78's
    /// `ListenFreeOnlineSearchFooter` with `height = FOOTER_TOTAL_HEIGHT`).
    pub fn set_footer_renderer(
        &mut self,
        renderer: Option<CollectionFooterRenderer>,
        height: f32,
        cx: &mut Context<Self>,
    ) {
        if renderer.is_some() {
            let sanitized = layout::finite_non_negative(height);
            self.footer_height = sanitized;
            self.footer_height_override = Some(sanitized);
        } else {
            self.footer_height = 0.0;
            self.footer_height_override = None;
        }
        self.footer_renderer = renderer;
        cx.notify();
    }

    pub fn snapshot(&self) -> Arc<CollectionResultsSnapshot> {
        self.bridge.borrow().model.snapshot().clone()
    }

    /// Replaces the host snapshot. Resets scroll to `0.0` immediately when the
    /// structured dataset identity (`query`, `platform`, `category`, `page`, or
    /// `generation`) changes.
    pub fn sync_snapshot(&mut self, next: Arc<CollectionResultsSnapshot>, cx: &mut Context<Self>) {
        let next_footer_h = layout::finite_non_negative(next.footer_height);
        let reset = {
            let mut bridge = self.bridge.borrow_mut();
            bridge.model.sync_snapshot(next)
        };
        if self.footer_height_override.is_none() {
            self.footer_height = next_footer_h;
        }
        if reset {
            self.scroll_handle
                .0
                .borrow()
                .base_handle
                .set_offset(point(px(0.0), px(0.0)));
        }
        cx.notify();
    }

    /// Returns the active dataset-scoped scroll offset for host persistence or
    /// navigation history storage (`SearchPage.qml:26-27`).
    pub fn save_scroll_state(&self) -> CollectionScrollState {
        self.bridge.borrow().model.save_scroll_state()
    }

    /// Queues a persisted scroll restore (`ScrollPosition.qml:15-19`).
    /// Returns `false` if `saved.dataset` is stale or scroll memory is disabled.
    pub fn restore_scroll_state(
        &mut self,
        saved: &CollectionScrollState,
        cx: &mut Context<Self>,
    ) -> bool {
        let accepted = self
            .bridge
            .borrow_mut()
            .model
            .queue_persisted_scroll_restore(saved);
        cx.notify();
        accepted
    }

    /// Queues a navigation scroll restore (`ScrollPosition.qml:27-33`).
    /// Returns `false` if `saved.dataset` does not match the active dataset.
    pub fn restore_navigation_state(
        &mut self,
        saved: &CollectionScrollState,
        cx: &mut Context<Self>,
    ) -> bool {
        let accepted = self
            .bridge
            .borrow_mut()
            .model
            .queue_navigation_scroll_restore(saved);
        cx.notify();
        accepted
    }

    fn now_ms(&self) -> f64 {
        self.origin_instant.elapsed().as_secs_f64() * 1000.0
    }

    fn update_tile_pointer(
        &mut self,
        item_id: &CollectionItemId,
        hovered: Option<bool>,
        pressed: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let now_ms = self.now_ms();
        let changed = self
            .bridge
            .borrow_mut()
            .model
            .set_tile_pointer(item_id, hovered, pressed, now_ms);
        if changed {
            cx.notify();
        }
    }
}

fn render_collection_tile(
    item: &CollectionItem,
    element_key: String,
    grid_layout: &CollectionGridLayout,
    palette: CollectionPalette,
    scale: f32,
    dpr: f32,
    expected_dataset: CollectionDatasetId,
    artwork_renderer: Option<&CollectionArtworkRenderer>,
    entity: WeakEntity<ListenFreeCollectionResults>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let sm = layout::scaled_tile_metrics(grid_layout, scale);
    let source_pixel_size = item
        .artwork
        .as_ref()
        .map(|art| layout::resolve_source_pixel_size(art.source_pixel_size, dpr))
        .unwrap_or_else(|| layout::resolve_source_pixel_size(0, dpr));

    let artwork_el = item.active_artwork_key().and_then(|resource_key| {
        let renderer = artwork_renderer?;
        renderer(
            CollectionArtworkRequest {
                item_id: &item.id,
                resource_key,
                element_key: &element_key,
                visual_size: sm.artwork_size,
                corner_radius: sm.corner_radius,
                source_pixel_size,
            },
            window,
            cx,
        )
    });

    let cover_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>> =
        std::rc::Rc::new(std::cell::Cell::new(None));
    let cover_probe = cover_bounds.clone();
    // Bare rounded backing (#8597a5) + music glyph (#e0ffffff), no drop shadow
    // (`CoverArt.qml:62-63, 69-76`).
    let cover = div()
        .size(px(sm.artwork_size))
        .rounded(px(sm.corner_radius))
        .bg(rgb(palette.placeholder_bg_rgb))
        .overflow_hidden()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .child(
            icon(LISTENFREE_MUSIC)
                .size(px(sm.glyph_size))
                .text_color(rgba(palette.placeholder_glyph_rgba)),
        )
        .when_some(artwork_el, |this, el| {
            this.child(div().absolute().inset_0().child(el))
        })
        .child(
            gpui::canvas(|_, _, _| (), move |bounds, _, _, _| {
                cover_probe.set(Some(bounds));
            })
            .absolute()
            .inset_0(),
        );

    let title = model::sanitize_single_line_text(&item.title);
    let subtitle = model::sanitize_single_line_text(&item.subtitle);

    let id_hover = item.id.clone();
    let id_down = item.id.clone();
    let id_up = item.id.clone();
    let id_up_out = item.id.clone();
    let id_click = item.id.clone();

    let ent_hover = entity.clone();
    let ent_down = entity.clone();
    let ent_up = entity.clone();
    let ent_up_out = entity.clone();
    let ent_click = entity;

    // Fixed unscaled outer hitbox (`x: 14/3, y: 2, size x (size + 43)`) prevents
    // hover oscillation and keeps clicks stable during 150ms OutCubic scaling.
    let tile = div()
        .id(ElementId::Name(SharedString::from(element_key)))
        .absolute()
        .left(px(grid_layout.tile_inset_x))
        .top(px(grid_layout.tile_inset_y))
        .w(px(grid_layout.tile_size))
        .h(px(grid_layout.tile_height))
        .cursor_pointer()
        .on_hover(move |yes, _, cx| {
            let _ = ent_hover.update(cx, |this, cx| {
                this.update_tile_pointer(&id_hover, Some(*yes), None, cx);
            });
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            let _ = ent_down.update(cx, |this, cx| {
                this.update_tile_pointer(&id_down, None, Some(true), cx);
            });
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            let _ = ent_up.update(cx, |this, cx| {
                this.update_tile_pointer(&id_up, None, Some(false), cx);
            });
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            let _ = ent_up_out.update(cx, |this, cx| {
                this.update_tile_pointer(&id_up_out, None, Some(false), cx);
            });
        })
        .on_click(move |_, window, cx| {
            crate::ui::library::collection_morph::remember_clicked_cover_bounds(
                cover_bounds.get(),
                sm.corner_radius,
                cx,
            );
            let Ok(Some((handler, event))) = ent_click.update(cx, |this, _| {
                let event = this
                    .bridge
                    .borrow()
                    .model
                    .resolve_activation(&id_click, &expected_dataset)?;
                let handler = this.on_event.clone()?;
                Some((handler, event))
            }) else {
                return;
            };
            handler(event, window, cx);
        })
        .child(
            div()
                .absolute()
                .left(px(sm.visual_left))
                .top(px(sm.visual_top))
                .w(px(sm.visual_width))
                .h(px(sm.visual_height))
                .child(cover)
                .child(
                    div()
                        .absolute()
                        .top(px(sm.title_y))
                        .w_full()
                        .text_size(px(sm.title_font_size))
                        .font_weight(FontWeight::MEDIUM)
                        .text_center()
                        .text_color(rgb(palette.canvas_text_rgb))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(title),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(sm.subtitle_y))
                        .w_full()
                        .text_size(px(sm.subtitle_font_size))
                        .text_center()
                        .text_color(rgb(palette.canvas_secondary_rgb))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(subtitle),
                ),
        );

    div()
        .relative()
        .w(px(grid_layout.cell_width))
        .h(px(grid_layout.cell_height))
        .child(tile)
        .into_any_element()
}

struct CollectionVirtualGridFrameState {
    items: Vec<AnyElement>,
}

struct CollectionVirtualGrid {
    interactivity: Interactivity,
    bridge: Rc<RefCell<ScrollSyncBridge>>,
    scroll_handle: UniformListScrollHandle,
    artwork_renderer: Option<CollectionArtworkRenderer>,
    footer_renderer: Option<CollectionFooterRenderer>,
    injected_footer_height: f32,
    dpr_override: Option<f32>,
    entity: WeakEntity<ListenFreeCollectionResults>,
}

impl CollectionVirtualGrid {
    fn new(
        id: ElementId,
        bridge: Rc<RefCell<ScrollSyncBridge>>,
        scroll_handle: UniformListScrollHandle,
        artwork_renderer: Option<CollectionArtworkRenderer>,
        footer_renderer: Option<CollectionFooterRenderer>,
        injected_footer_height: f32,
        dpr_override: Option<f32>,
        entity: WeakEntity<ListenFreeCollectionResults>,
    ) -> Self {
        let mut interactivity = Interactivity::new();
        interactivity.element_id = Some(id);
        interactivity.base_style.overflow.y = Some(Overflow::Scroll);

        let base_handle = scroll_handle.0.borrow().base_handle.clone();
        let this = Self {
            interactivity,
            bridge,
            scroll_handle,
            artwork_renderer,
            footer_renderer,
            injected_footer_height,
            dpr_override,
            entity,
        };
        this.track_scroll(&base_handle)
    }
}

impl IntoElement for CollectionVirtualGrid {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl InteractiveElement for CollectionVirtualGrid {
    fn interactivity(&mut self) -> &mut Interactivity {
        &mut self.interactivity
    }
}

impl StatefulInteractiveElement for CollectionVirtualGrid {}

impl Element for CollectionVirtualGrid {
    type RequestLayoutState = CollectionVirtualGridFrameState;
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        self.interactivity.element_id.clone()
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.interactivity.source_location()
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let layout_id = self.interactivity.request_layout(
            id,
            inspector_id,
            window,
            cx,
            |mut style, window, cx| {
                style.size.width = relative(1.).into();
                style.size.height = relative(1.).into();
                style.flex_grow = 1.0;
                style.flex_shrink = 1.0;
                window.request_layout(style, [], cx)
            },
        );
        (
            layout_id,
            CollectionVirtualGridFrameState { items: Vec::new() },
        )
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        frame_state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        frame_state.items.clear();

        let grid_w: f32 = bounds.size.width.into();
        let grid_h: f32 = bounds.size.height.into();
        let grid_layout = layout::compute_collection_grid_layout_for_grid_size(grid_w, grid_h);

        let has_footer_renderer = self.footer_renderer.is_some();
        let requested_footer_h = if has_footer_renderer {
            self.injected_footer_height
        } else {
            0.0
        };

        let (snapshot, eff_footer_h, items_h, total_h) = {
            let bridge = self.bridge.borrow();
            let snap = bridge.model.snapshot().clone();
            let efh = bridge.model.effective_footer_height(requested_footer_h);
            let ih = layout::items_content_height(snap.results.len(), &grid_layout);
            let th = layout::total_content_height(snap.results.len(), &grid_layout, efh);
            (snap, efh, ih, th)
        };
        let content_size = size(bounds.size.width, px(total_h));

        // Pre-apply pending dataset reset or scroll restore before interactivity
        // reads `base_handle.offset()` so the very first frame lands accurately.
        {
            let mut bridge = self.bridge.borrow_mut();
            let current_rev = bridge.model.scroll_revision();
            let force_rev = current_rev != bridge.applied_revision;
            if force_rev || bridge.model.has_pending_restore() {
                let raw_y: f32 = (-self.scroll_handle.0.borrow().base_handle.offset().y).into();
                let resolved_y = bridge.model.resolve_scroll_for_viewport(
                    &grid_layout,
                    requested_footer_h,
                    raw_y,
                    force_rev,
                );
                if force_rev {
                    bridge.applied_revision = current_rev;
                }
                self.scroll_handle
                    .0
                    .borrow()
                    .base_handle
                    .set_offset(point(px(0.0), px(-resolved_y)));
            }
        }

        let bridge_rc = self.bridge.clone();
        let scroll_handle = self.scroll_handle.clone();
        let artwork_renderer = self.artwork_renderer.clone();
        let footer_renderer = self.footer_renderer.clone();
        let dpr = self.dpr_override.unwrap_or_else(|| window.scale_factor());
        let entity = self.entity.clone();
        let palette = snapshot.theme.palette();
        let expected_dataset = snapshot.dataset.clone();
        let item_count = snapshot.results.len();

        self.interactivity.prepaint(
            id,
            inspector_id,
            bounds,
            content_size,
            window,
            cx,
            move |_, mut scroll_offset, hitbox, window, cx| {
                {
                    let mut state = scroll_handle.0.borrow_mut();
                    state.last_item_size = Some(ItemSize {
                        item: bounds.size,
                        contents: content_size,
                    });
                    state.y_flipped = false;
                }

                let raw_scroll_y: f32 = (-scroll_offset.y).into();
                let clamped_scroll_y = bridge_rc.borrow_mut().model.resolve_scroll_for_viewport(
                    &grid_layout,
                    requested_footer_h,
                    raw_scroll_y,
                    false,
                );
                scroll_offset.y = px(-clamped_scroll_y);
                scroll_handle
                    .0
                    .borrow()
                    .base_handle
                    .set_offset(Point::new(scroll_offset.x, scroll_offset.y));

                let visible = layout::compute_visible_window(
                    &grid_layout,
                    item_count,
                    clamped_scroll_y,
                    eff_footer_h,
                );

                let content_mask = ContentMask { bounds };
                window.with_content_mask(Some(content_mask), |window| {
                    for row in visible.prefetch_range {
                        let range = layout::row_item_range(row, item_count, grid_layout.columns);
                        for idx in range {
                            let Some(cell) = layout::cell_rect(&grid_layout, idx, item_count)
                            else {
                                continue;
                            };
                            let item = &snapshot.results[idx];
                            let (element_key, scale) = {
                                let bridge = bridge_rc.borrow();
                                let key = bridge
                                    .model
                                    .item_meta(idx)
                                    .map(|m| m.element_key.clone())
                                    .unwrap_or_else(|| item.id.canonical_element_key(idx));
                                let s = bridge.model.tile_scale(&item.id);
                                (key, s)
                            };

                            let mut el = render_collection_tile(
                                item,
                                element_key,
                                &grid_layout,
                                palette,
                                scale,
                                dpr,
                                expected_dataset.clone(),
                                artwork_renderer.as_ref(),
                                entity.clone(),
                                window,
                                cx,
                            );
                            let origin = point(
                                bounds.origin.x + px(cell.x) + scroll_offset.x,
                                bounds.origin.y + px(cell.y) + scroll_offset.y,
                            );
                            let available = size(
                                AvailableSpace::Definite(px(cell.width)),
                                AvailableSpace::Definite(px(cell.height)),
                            );
                            el.layout_as_root(available, window, cx);
                            el.prepaint_at(origin, window, cx);
                            frame_state.items.push(el);
                        }
                    }

                    if visible.footer_visible
                        && let Some(ref render_footer) = footer_renderer
                    {
                        let mut footer_el = render_footer(
                            CollectionFooterRequest {
                                page_width: grid_layout.page_width,
                                grid_width: grid_layout.grid_width,
                                height: eff_footer_h,
                            },
                            window,
                            cx,
                        );
                        let origin = point(
                            bounds.origin.x + scroll_offset.x,
                            bounds.origin.y + px(items_h) + scroll_offset.y,
                        );
                        let available = size(
                            AvailableSpace::Definite(bounds.size.width),
                            AvailableSpace::Definite(px(eff_footer_h)),
                        );
                        footer_el.layout_as_root(available, window, cx);
                        footer_el.prepaint_at(origin, window, cx);
                        frame_state.items.push(footer_el);
                    }
                });

                hitbox
            },
        )
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        frame_state: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.interactivity.paint(
            id,
            inspector_id,
            bounds,
            hitbox.as_ref(),
            window,
            cx,
            |_, window, cx| {
                for item in &mut frame_state.items {
                    item.paint(window, cx);
                }
            },
        )
    }
}

impl Render for ListenFreeCollectionResults {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now_ms = self.now_ms();
        let (is_visible, empty_state, palette, viewport_override, still_animating) = {
            let mut bridge = self.bridge.borrow_mut();
            let animating = bridge.model.advance_animations(now_ms);
            let visible = bridge.model.is_grid_visible();
            let empty = bridge.model.empty_state();
            let pal = bridge.model.palette();
            let vp = bridge.model.snapshot().viewport;
            (visible, empty, pal, vp, animating)
        };

        if !is_visible {
            return div().into_any_element();
        }
        if still_animating {
            window.request_animation_frame();
        }

        let dpr_override = viewport_override
            .map(|vp| vp.device_pixel_ratio)
            .filter(|dpr| dpr.is_finite() && *dpr > 0.0);

        let grid = CollectionVirtualGrid::new(
            ElementId::from((self.id.clone(), SharedString::from("grid"))),
            self.bridge.clone(),
            self.scroll_handle.clone(),
            self.artwork_renderer.clone(),
            self.footer_renderer.clone(),
            self.footer_height,
            dpr_override,
            cx.entity().downgrade(),
        );

        let mut root = div().id(self.id.clone()).relative();
        root = match viewport_override {
            Some(vp) => root
                .w(px(layout::finite_non_negative(vp.width)))
                .h(px(layout::finite_non_negative(vp.height))),
            None => root.w_full().h_full(),
        };

        root.child(
            div()
                .w_full()
                .h_full()
                .flex()
                .flex_col()
                .min_h(px(0.0))
                .pt(px(layout::GRID_Y))
                .px(px(layout::GRID_HORIZONTAL_INSET))
                .child(grid),
        )
        .when_some(empty_state, |this, empty| {
            // Centered in the enclosing `SearchPage` (`SearchPage.qml:185-198`),
            // non-interactive so pagination controls remain clickable.
            this.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(layout::EMPTY_SPACING))
                    .px(px(16.0))
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .whitespace_normal()
                            .text_size(px(layout::EMPTY_TITLE_FONT_SIZE))
                            .text_color(rgb(palette.canvas_text_rgb))
                            .child(empty.primary),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .whitespace_normal()
                            .text_size(px(layout::EMPTY_SUBTITLE_FONT_SIZE))
                            .text_color(rgb(palette.canvas_secondary_rgb))
                            .child(empty.secondary),
                    ),
            )
        })
        .into_any_element()
    }
}
