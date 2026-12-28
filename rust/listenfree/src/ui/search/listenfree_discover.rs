//! Controlled GPUI product view for ListenFree's original `DiscoverPage.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/DiscoverPage.qml` (lines 1-261)
//! - `music_player_desktop/AppShell.qml` (lines 173, 352, 892, 1251, 1880-1896)
//! - `music_player_desktop/components/CoverArt.qml` (lines 60-76)
//! - `music_player_desktop/components/SongRow.qml` (lines 31-149)
//! - `music_player_desktop/components/RoundIconButton.qml` (lines 15-146)
//! - `music_player_desktop/components/UiButton.qml` (lines 13-55)
//! - `music_player_desktop/components/ScrollPosition.qml` (lines 11-50)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 56-92)
//! - `music_player_desktop/translations/en_US.json`
//!
//! Integration boundaries & honest differences:
//! - **Controlled view (no network, audio, lyrics, files, settings, or queues)**:
//!   Dot wires this module into `online_catalog.rs`, injects `Arc<DiscoverSnapshot>`,
//!   handles [`DiscoverEvent`] callbacks, and supplies an authorized
//!   [`DiscoverArtworkRenderer`]. No recommendations, charts, or daily tracks are
//!   ever fabricated when unavailable.
//! - **Global font inheritance**: no hardcoded font family is applied so every
//!   text node inherits the active application font (#98).
//! - **Cover placeholder**: bare `#8597a5` rounded container with centered
//!   `LISTENFREE_MUSIC` glyph (`#e0ffffff`, `min(30, size * 0.5)`), no drop shadow
//!   (`CoverArt.qml:62-63, 69-76`).
//! - **Virtualized horizontal views**: `HorizontalChartsGrid` (2-row
//!   `FlowTopToBottom`, `cellWidth: 146`, `cacheBuffer: 146`) and
//!   `HorizontalDailyList` (`itemWidth: 156`, `spacing: 18`, `cacheBuffer: 180`)
//!   are custom GPUI `Element`s rendering only visible + buffered items.
//! - **Zero idle redraws**: `window.request_animation_frame()` is called ONLY
//!   while recommendation swap, chart slide, card press, or button scale
//!   animations are active.
//! - **Glass / material layer**: chart preview cards retain the exact QML tint
//!   (`canvasDark ? #20ffffff : #26ffffff`, `radius: 18`); shared liquid-glass
//!   sampling belongs to the underlying surface task and is not faked here.
//! - **Horizontal wheel conversion**: `ScrollDelta::Pixels` passes straight
//!   through; `ScrollDelta::Lines` scales by `50.0` before QML's `0.8` angle
//!   multiplier (`40px/line`), matching `original_color_picker.rs`.
//! - **Standalone verification status**: `layout.rs`, `model.rs`, and `tests.rs`
//!   are verified offline via `rustc --edition=2024 --test -D warnings`. Full
//!   GPUI crate compilation and Windows x64 / GPU runtime checks require an
//!   environment with crates.io / locked dependencies.

pub mod layout;
pub mod model;
#[cfg(test)]
mod tests;

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Instant};

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ClickEvent, ContentMask, Context, Element, ElementId,
    FontWeight, GlobalElementId, Hitbox, InspectorElementId, InteractiveElement, Interactivity,
    IntoElement, LayoutId, MouseButton, MouseDownEvent, ParentElement, Pixels, Render,
    ScrollDelta, ScrollHandle, ScrollWheelEvent, SharedString, StatefulInteractiveElement, Styled,
    WeakEntity, Window, canvas, div, point, prelude::FluentBuilder, px, relative, rgb, rgba, size,
};

use crate::ui::components::{
    icons::{
        LISTENFREE_CHEVRON_LEFT, LISTENFREE_HEART, LISTENFREE_HEART_FILLED, LISTENFREE_MUSIC,
        LISTENFREE_PLAY, LISTENFREE_REPEAT, icon,
    },
    tooltip::build_tooltip,
};

const LISTENFREE_DOWNLOAD: &str = "!bundled:icons/listenfree-download.svg";
const LISTENFREE_PLAY_NEXT: &str = "!bundled:icons/listenfree-playNext.svg";

pub use self::layout::{
    CHART_STAGE_HEIGHT, ChartGridGeometry, DiscoverPalette, DiscoverRect, DiscoverSongRowMetrics,
    DiscoverVerticalLayout, MAX_RECOMMENDATIONS, RECOMMENDATION_COLUMNS, SCROLL_BOTTOM_CLEARANCE,
    SCROLL_MARGIN_LEFT, SCROLL_MARGIN_RIGHT, SCROLL_MARGIN_TOP, SECTION_SPACING,
};
pub use self::model::{
    DiscoverArtworkToken, DiscoverCapabilities, DiscoverChartPreview, DiscoverCollectionId,
    DiscoverCollectionItem, DiscoverCollectionKind, DiscoverCollectionOrigin, DiscoverControlKey,
    DiscoverCopy, DiscoverEvent, DiscoverLocale, DiscoverModel, DiscoverMotion,
    DiscoverNavigationState, DiscoverProviderId, DiscoverSectionStatus, DiscoverSnapshot,
    DiscoverTheme, DiscoverTrackCommand, DiscoverTrackContext, DiscoverTrackId, DiscoverTrackItem,
    DiscoverViewport,
};

/// Domain of the requested cover artwork so hosts can choose decode tiers/policies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiscoverArtworkScope {
    Recommendation,
    ChartCard,
    ChartPreviewTrack,
    DailyTrack,
}

/// Read-only borrowed artwork request passed to the host renderer for each visible cover.
pub struct DiscoverArtworkRequest<'a> {
    pub scope: DiscoverArtworkScope,
    pub collection_id: Option<&'a DiscoverCollectionId>,
    pub track_id: Option<&'a DiscoverTrackId>,
    pub resource_key: &'a str,
    pub element_key: &'a str,
    pub visual_size: f32,
    pub corner_radius: f32,
    pub source_pixel_size: u32,
}

/// Host callback returning the authorized cover element, or `None` to keep the
/// bare `#8597a5` + `LISTENFREE_MUSIC` placeholder visible.
pub type DiscoverArtworkRenderer =
    Rc<dyn Fn(DiscoverArtworkRequest<'_>, &mut Window, &mut App) -> Option<AnyElement> + 'static>;

/// Event callback cloned out of the entity before invocation so hosts may
/// safely call `sync_snapshot` without re-entrant borrow panics.
pub type DiscoverEventHandler =
    Rc<dyn Fn(DiscoverEvent, &mut Window, &mut App) + 'static>;

struct DiscoverBridge {
    model: DiscoverModel,
    applied_vertical_rev: u64,
    page_origin: (f32, f32),
}

impl DiscoverBridge {
    fn new(snapshot: Arc<DiscoverSnapshot>) -> Self {
        let model = DiscoverModel::new(snapshot);
        let applied_vertical_rev = model.vertical_scroll_revision();
        Self {
            model,
            applied_vertical_rev,
            page_origin: (0.0, 0.0),
        }
    }
}

/// Controlled GPUI view for ListenFree's original `DiscoverPage.qml`.
pub struct ListenFreeDiscover {
    id: ElementId,
    bridge: Rc<RefCell<DiscoverBridge>>,
    vertical_scroll: ScrollHandle,
    pending_external_scroll: Option<(u64,f32)>,
    artwork_renderer: Option<DiscoverArtworkRenderer>,
    on_event: Option<DiscoverEventHandler>,
    origin_instant: Instant,
}

impl ListenFreeDiscover {
    pub fn new(snapshot: Arc<DiscoverSnapshot>, _cx: &mut Context<Self>) -> Self {
        Self {
            id: ElementId::Name(SharedString::from("listenfree-discover-page")),
            bridge: Rc::new(RefCell::new(DiscoverBridge::new(snapshot))),
            vertical_scroll: ScrollHandle::new(),
            pending_external_scroll:None,
            artwork_renderer: None,
            on_event: None,
            origin_instant: Instant::now(),
        }
    }

    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn vertical_scroll_handle(&self) -> ScrollHandle {
        self.vertical_scroll.clone()
    }

    pub(crate) fn persisted_scroll(&self)->f32{
        self.pending_external_scroll.map(|(_,y)|y)
            .unwrap_or_else(||f32::from(-self.vertical_scroll.offset().y).max(0.))
    }
    /// Do not clamp a persisted position against a placeholder/default
    /// layout before the real directory and actual window have been painted.
    pub(crate) fn restore_persisted_y(&mut self,y:f32,cx:&mut Context<Self>){
        let snapshot=self.snapshot();
        if snapshot.remember_scroll_position && y.is_finite(){
            self.pending_external_scroll=Some((snapshot.generation,y.max(0.)));
            cx.notify();
        }
    }

    pub fn set_on_event(&mut self, handler: DiscoverEventHandler) {
        self.on_event = Some(handler);
    }

    pub fn set_artwork_renderer(
        &mut self,
        renderer: Option<DiscoverArtworkRenderer>,
        cx: &mut Context<Self>,
    ) {
        self.artwork_renderer = renderer;
        cx.notify();
    }

    pub fn snapshot(&self) -> Arc<DiscoverSnapshot> {
        self.bridge.borrow().model.snapshot().clone()
    }

    pub fn sync_snapshot(&mut self, next: Arc<DiscoverSnapshot>, cx: &mut Context<Self>) {
        let remember_off=self.snapshot().remember_scroll_position && !next.remember_scroll_position;
        if !next.remember_scroll_position || self.pending_external_scroll.is_some_and(|(generation,_)|generation!=next.generation){
            self.pending_external_scroll=None;
        }
        let now_ms = self.now_ms();
        let reset = {
            let mut bridge = self.bridge.borrow_mut();
            bridge.model.sync_snapshot(next, now_ms)
        };
        if reset || remember_off {
            self.vertical_scroll.set_offset(point(px(0.0), px(0.0)));
            let mut bridge = self.bridge.borrow_mut();
            bridge.applied_vertical_rev = bridge.model.vertical_scroll_revision();
        }
        cx.notify();
    }

    /// Host override for toggling between chart previews and the all-charts grid.
    pub fn set_all_charts(&mut self, all_charts: bool, animate: bool, cx: &mut Context<Self>) {
        let now_ms = self.now_ms();
        let changed = self
            .bridge
            .borrow_mut()
            .model
            .set_all_charts(all_charts, now_ms, animate);
        if changed {
            cx.notify();
        }
    }

    /// Returns the current generation-scoped scroll and chart-stage state.
    pub fn save_navigation_state(&self) -> DiscoverNavigationState {
        let raw_y: f32 = (-self.vertical_scroll.offset().y).into();
        let mut bridge = self.bridge.borrow_mut();
        bridge.model.set_vertical_scroll(raw_y);
        bridge.model.save_navigation_state()
    }

    /// Restores navigation state (`DiscoverPage.qml:20-33`). Returns `false` if
    /// `saved.generation` does not match the active snapshot generation.
    pub fn restore_navigation_state(
        &mut self,
        saved: &DiscoverNavigationState,
        cx: &mut Context<Self>,
    ) -> bool {
        let (accepted, target_y) = {
            let mut bridge = self.bridge.borrow_mut();
            let ok = bridge.model.restore_navigation_state(saved);
            let y = bridge.model.scroll_y();
            (ok, y)
        };
        if accepted {
            self.vertical_scroll.set_offset(point(px(0.0), px(-target_y)));
            cx.notify();
        }
        accepted
    }

    /// Queues a persisted scroll restore (`ScrollPosition.qml:15-19`).
    /// Returns `false` if scroll memory is disabled or generation is stale.
    pub fn restore_persisted_scroll(
        &mut self,
        saved: &DiscoverNavigationState,
        cx: &mut Context<Self>,
    ) -> bool {
        let (accepted, target_y) = {
            let mut bridge = self.bridge.borrow_mut();
            let ok = bridge.model.queue_persisted_scroll_restore(saved);
            let y = bridge.model.scroll_y();
            (ok, y)
        };
        if accepted {
            self.vertical_scroll.set_offset(point(px(0.0), px(-target_y)));
            cx.notify();
        }
        accepted
    }

    fn now_ms(&self) -> f64 {
        self.origin_instant.elapsed().as_secs_f64() * 1000.0
    }

    fn emit_event(&self, event: DiscoverEvent, window: &mut Window, cx: &mut App) {
        if let Some(handler) = self.on_event.clone() {
            handler(event, window, cx);
        }
    }

    fn apply_pending_vertical_restore(&mut self) {
        let (needs_apply, target_y, rev) = {
            let mut bridge = self.bridge.borrow_mut();
            let current_rev = bridge.model.vertical_scroll_revision();
            let has_pending = bridge.model.has_pending_vertical_restore();
            if current_rev == bridge.applied_vertical_rev && !has_pending {
                return;
            }
            let max_y: f32 = self.vertical_scroll.max_offset().y.max(px(0.0)).into();
            let view_h: f32 = self.vertical_scroll.bounds().size.height.max(px(0.0)).into();
            let vl = bridge.model.vertical_layout();
            let (content_h, eff_view_h) = if view_h > 0.0 {
                (view_h + max_y, view_h)
            } else {
                (vl.content_height, vl.viewport_height)
            };
            let resolved = bridge
                .model
                .take_vertical_restore(content_h, eff_view_h)
                .unwrap_or_else(|| bridge.model.scroll_y());
            (true, resolved, current_rev)
        };
        if needs_apply {
            self.vertical_scroll.set_offset(point(px(0.0), px(-target_y)));
            self.bridge.borrow_mut().applied_vertical_rev = rev;
        }
    }

    fn render_recommendations_section(
        &self,
        snapshot: &DiscoverSnapshot,
        palette: DiscoverPalette,
        vl: &DiscoverVerticalLayout,
        dpr: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let copy = snapshot.locale.copy();
        let bridge = self.bridge.borrow();
        let source_text = bridge.model.recommendations_source_text();
        let error_text = bridge.model.home_error_text();
        let empty_text = bridge.model.recommendations_empty_text();
        let rows: Vec<DiscoverCollectionItem> = bridge.model.displayed_recommendations().to_vec();
        let grid_opacity = bridge.model.recommendation_opacity();
        let refresh_enabled = !snapshot.home_busy && snapshot.capabilities.allow_refresh;
        let refresh_scale = bridge.model.round_button_scale(&DiscoverControlKey::Refresh);
        let refresh_pressed = bridge.model.is_round_button_pressed(&DiscoverControlKey::Refresh);
        let rec_cards_enabled = !bridge.model.is_recommendation_transition_running()
            && snapshot.capabilities.allow_collection_activate;
        let generation = snapshot.generation;
        drop(bridge);

        let refresh_btn = render_round_icon_button(
            ElementId::Name(SharedString::from("lf-discover-refresh")),
            DiscoverControlKey::Refresh,
            layout::REFRESH_DIAMETER,
            LISTENFREE_REPEAT,
            refresh_enabled,
            refresh_pressed,
            refresh_scale,
            copy.refresh_tooltip,
            palette,
            generation,
            cx.entity().downgrade(),
            |this, expected_gen| this.bridge.borrow().model.resolve_refresh(expected_gen),
        );

        let header = div()
            .w_full()
            .h(px(layout::RECOMMENDATIONS_HEADER_HEIGHT))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(layout::HEADING_FONT_SIZE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(palette.canvas_text_rgb))
                    .child(copy.recommendations_heading),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(layout::REFRESH_SOURCE_GAP))
                    .child(
                        div()
                            .text_size(px(layout::SOURCE_LABEL_FONT_SIZE))
                            .text_color(rgb(palette.canvas_secondary_rgb))
                            .child(source_text),
                    )
                    .child(refresh_btn),
            );

        let card_w = layout::recommendation_card_width(vl.content_width);
        let entity = cx.entity().downgrade();
        let mut grid = div()
            .id("lf-discover-recommendations")
            .w_full()
            .flex()
            .flex_col()
            .gap(px(layout::RECOMMENDATION_ROW_SPACING))
            .opacity(grid_opacity);

        for (row_idx, chunk) in rows.chunks(layout::RECOMMENDATION_COLUMNS).enumerate() {
            let mut row_el = div()
                .w_full()
                .flex()
                .flex_row()
                .gap(px(layout::RECOMMENDATION_COL_SPACING));
            for (col_idx, item) in chunk.iter().enumerate() {
                let idx = row_idx * layout::RECOMMENDATION_COLUMNS + col_idx;
                let caption = model::format_play_count(item.play_count, snapshot.locale);
                let scale = self
                    .bridge
                    .borrow()
                    .model
                    .card_scale(DiscoverCollectionOrigin::Recommendation, &item.id);
                let key = collection_element_key("rec", &item.id, idx);
                let card = render_collection_card(
                    item,
                    DiscoverCollectionOrigin::Recommendation,
                    DiscoverArtworkScope::Recommendation,
                    key,
                    card_w,
                    caption,
                    rec_cards_enabled,
                    scale,
                    dpr,
                    palette,
                    generation,
                    self.artwork_renderer.clone(),
                    entity.clone(),
                );
                row_el = row_el.child(card);
            }
            grid = grid.child(row_el);
        }

        div()
            .w_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(layout::RECOMMENDATIONS_SPACING))
            .child(header)
            .when_some(error_text, |this, err| {
                this.child(
                    div()
                        .w_full()
                        .whitespace_normal()
                        .text_size(px(layout::ERROR_LABEL_FONT_SIZE))
                        .text_color(rgb(palette.canvas_secondary_rgb))
                        .child(err),
                )
            })
            .when(!rows.is_empty(), |this| this.child(grid))
            .when_some(empty_text, |this, msg| {
                this.child(
                    div()
                        .w_full()
                        .text_size(px(layout::EMPTY_NOTICE_FONT_SIZE))
                        .text_color(rgb(palette.canvas_secondary_rgb))
                        .child(msg),
                )
            })
            .into_any_element()
    }

    fn render_chart_stage(
        &self,
        snapshot: &DiscoverSnapshot,
        palette: DiscoverPalette,
        vl: &DiscoverVerticalLayout,
        dpr: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let copy = snapshot.locale.copy();
        let stage_w = vl.content_width;
        let (all_charts, progress, charts_empty, charts_heading, back_scale, back_pressed) = {
            let bridge = self.bridge.borrow();
            (
                bridge.model.all_charts(),
                bridge.model.charts_progress(),
                bridge.model.charts_empty_text(),
                bridge.model.charts_heading_text(),
                bridge
                    .model
                    .round_button_scale(&DiscoverControlKey::ChartsBack),
                bridge
                    .model
                    .is_round_button_pressed(&DiscoverControlKey::ChartsBack),
            )
        };
        let (previews_x, all_charts_x) = layout::chart_stage_offsets(stage_w, progress);
        let previews: Vec<DiscoverChartPreview> = self
            .bridge
            .borrow()
            .model
            .visible_chart_previews()
            .to_vec();
        let generation = snapshot.generation;
        let entity = cx.entity().downgrade();

        let previews_layer = if previews.is_empty() {
            div()
                .id("lf-discover-chart-previews-empty")
                .absolute()
                .top_0()
                .left(px(previews_x))
                .w(px(stage_w))
                .h(px(layout::CHART_STAGE_HEIGHT))
                .rounded(px(layout::CHART_PREVIEW_RADIUS))
                .bg(rgba(palette.chart_preview_bg_rgba))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(layout::EMPTY_NOTICE_FONT_SIZE))
                .text_color(rgb(palette.canvas_secondary_rgb))
                .child(charts_empty.clone())
                .into_any_element()
        } else {
            let preview_w = layout::chart_preview_width(stage_w);
            let mut row = div()
                .id("lf-discover-chart-previews")
                .absolute()
                .top_0()
                .left(px(previews_x))
                .w(px(stage_w))
                .h(px(layout::CHART_STAGE_HEIGHT))
                .flex()
                .flex_row()
                .gap(px(layout::CHART_PREVIEW_SPACING));

            for (p_idx, preview) in previews.iter().enumerate() {
                let more_key = DiscoverControlKey::MoreCharts(preview.chart_id.clone());
                let (more_scale, more_pressed) = {
                    let b = self.bridge.borrow();
                    (
                        b.model.ui_button_scale(&more_key),
                        b.model.is_ui_button_pressed(&more_key),
                    )
                };
                let more_enabled = !all_charts;
                let tracks_w = (preview_w - layout::CHART_PREVIEW_TRACKS_INSET).max(0.0);
                let row_metrics = layout::compute_song_row_metrics(tracks_w);
                let ctx_id = DiscoverTrackContext::ChartPreview {
                    chart_id: preview.chart_id.clone(),
                };
                let ent_more_click = entity.clone();
                let ent_more_down = entity.clone();
                let ent_more_up = entity.clone();
                let ent_more_up_out = entity.clone();
                let key_down = more_key.clone();
                let key_up = more_key.clone();
                let key_up_out = more_key;

                let more_btn = div()
                    .id(ElementId::Name(SharedString::from(collection_element_key(
                        "more-charts",
                        &preview.chart_id,
                        p_idx,
                    ))))
                    .h(px(layout::CHART_PREVIEW_MORE_HEIGHT))
                    .px(px(14.0))
                    .rounded(px(layout::CHART_PREVIEW_MORE_RADIUS))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(more_pressed, |d| d.bg(rgba(palette.action_pressed_rgba)))
                    .when(more_enabled, |d| {
                        d.cursor_pointer()
                            .when(!more_pressed, |h| {
                                h.hover(|this| this.bg(rgba(palette.action_hover_rgba)))
                            })
                    })
                    .when(!more_enabled, |d| d.cursor_default())
                    .text_size(px(layout::UI_BTN_FONT_SIZE * more_scale))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(palette.canvas_secondary_rgb))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        if !more_enabled {
                            return;
                        }
                        let _ = ent_more_down.update(cx, |this, cx| {
                            if this.bridge.borrow_mut().model.set_ui_button_pressed(
                                key_down.clone(),
                                true,
                                this.now_ms(),
                            ) {
                                cx.notify();
                            }
                        });
                    })
                    .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                        let _ = ent_more_up.update(cx, |this, cx| {
                            if this.bridge.borrow_mut().model.set_ui_button_pressed(
                                key_up.clone(),
                                false,
                                this.now_ms(),
                            ) {
                                cx.notify();
                            }
                        });
                    })
                    .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                        let _ = ent_more_up_out.update(cx, |this, cx| {
                            if this.bridge.borrow_mut().model.set_ui_button_pressed(
                                key_up_out.clone(),
                                false,
                                this.now_ms(),
                            ) {
                                cx.notify();
                            }
                        });
                    })
                    .on_click(move |_, window, cx| {
                        if !more_enabled {
                            return;
                        }
                        let Ok(Some((handler, event))) = ent_more_click.update(cx, |this, cx| {
                            let now_ms = this.now_ms();
                            let event = this
                                .bridge
                                .borrow_mut()
                                .model
                                .resolve_show_all_charts(generation, now_ms)?;
                            cx.notify();
                            Some((this.on_event.clone()?, event))
                        }) else {
                            return;
                        };
                        handler(event, window, cx);
                    })
                    .child(copy.more_charts);

                let tracks_body = if preview.tracks.is_empty() {
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(layout::EMPTY_NOTICE_FONT_SIZE))
                        .text_color(rgb(palette.canvas_secondary_rgb))
                        .child(charts_empty.clone())
                        .into_any_element()
                } else {
                    let mut col = div()
                        .absolute()
                        .left(px(layout::CHART_PREVIEW_TRACKS_X))
                        .top(px(layout::CHART_PREVIEW_TRACKS_Y))
                        .w(px(tracks_w))
                        .h(px(layout::CHART_STAGE_HEIGHT - layout::CHART_PREVIEW_TRACKS_Y))
                        .overflow_hidden()
                        .flex()
                        .flex_col();
                    for (t_idx, track) in preview.tracks.iter().enumerate() {
                        let (is_selected, is_hovered) = {
                            let b = self.bridge.borrow();
                            (
                                b.model.is_selected_track(&ctx_id, &track.id),
                                b.model.is_hovered_track(&ctx_id, &track.id),
                            )
                        };
                        col = col.child(render_chart_song_row(
                            track,
                            t_idx,
                            ctx_id.clone(),
                            row_metrics,
                            snapshot,
                            palette,
                            is_selected,
                            is_hovered,
                            dpr,
                            generation,
                            self.artwork_renderer.clone(),
                            entity.clone(),
                        ));
                    }
                    col.into_any_element()
                };

                row = row.child(
                    div()
                        .relative()
                        .w(px(preview_w))
                        .h(px(layout::CHART_STAGE_HEIGHT))
                        .rounded(px(layout::CHART_PREVIEW_RADIUS))
                        .bg(rgba(palette.chart_preview_bg_rgba))
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .left(px(layout::CHART_PREVIEW_TITLE_X))
                                .top(px(layout::CHART_PREVIEW_TITLE_Y))
                                .max_w(px((preview_w - 120.0).max(0.0)))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(layout::HEADING_FONT_SIZE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(palette.canvas_text_rgb))
                                .child(model::sanitize_single_line_text(&preview.title)),
                        )
                        .child(
                            div()
                                .absolute()
                                .right(px(layout::CHART_PREVIEW_MORE_RIGHT))
                                .top(px(layout::CHART_PREVIEW_MORE_Y))
                                .child(more_btn),
                        )
                        .child(tracks_body),
                );
            }
            row.into_any_element()
        };

        let back_btn = render_round_icon_button(
            ElementId::Name(SharedString::from("lf-discover-charts-back")),
            DiscoverControlKey::ChartsBack,
            layout::CHART_BACK_DIAMETER,
            LISTENFREE_CHEVRON_LEFT,
            all_charts,
            back_pressed,
            back_scale,
            copy.charts_back_tooltip,
            palette,
            generation,
            entity.clone(),
            |this, expected_gen| {
                let now_ms = this.now_ms();
                this.bridge
                    .borrow_mut()
                    .model
                    .resolve_back_from_charts(expected_gen, now_ms)
            },
        );

        let chart_grid_el = HorizontalChartsGrid {
            interactivity: {
                let mut i = Interactivity::new();
                i.element_id = Some(ElementId::Name(SharedString::from("lf-discover-charts-grid")));
                i
            },
            bridge: self.bridge.clone(),
            artwork_renderer: self.artwork_renderer.clone(),
            dpr,
            entity: entity.clone(),
        };

        let all_charts_layer = div()
            .id("lf-discover-all-charts")
            .absolute()
            .top_0()
            .left(px(all_charts_x))
            .w(px(stage_w))
            .h(px(layout::CHART_STAGE_HEIGHT))
            .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, window, cx| {
                let (px_x, px_y, ang_x, ang_y) = wheel_deltas(ev);
                let consumed = this
                    .bridge
                    .borrow_mut()
                    .model
                    .apply_charts_wheel(px_x, px_y, ang_x, ang_y);
                if consumed {
                    window.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(layout::CHART_BACK_DIAMETER))
                    .child(back_btn)
                    .child(
                        div()
                            .absolute()
                            .left(px(layout::CHART_ALL_HEADING_X))
                            .top_0()
                            .text_size(px(layout::CHART_ALL_HEADING_FONT_SIZE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.canvas_text_rgb))
                            .child(charts_heading),
                    )
                    .child(
                        div()
                            .absolute()
                            .right_0()
                            .top(px(layout::CHART_ALL_HINT_Y))
                            .text_size(px(layout::CHART_ALL_HINT_FONT_SIZE))
                            .text_color(rgb(palette.canvas_secondary_rgb))
                            .child(copy.charts_scroll_hint),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(layout::CHART_GRID_Y))
                    .w_full()
                    .h(px(layout::CHART_STAGE_HEIGHT - layout::CHART_GRID_Y))
                    .overflow_hidden()
                    .child(chart_grid_el),
            );

        div()
            .id("lf-discover-chart-stage")
            .flex_shrink_0()
            .relative()
            .w_full()
            .h(px(layout::CHART_STAGE_HEIGHT))
            .overflow_hidden()
            .child(previews_layer)
            .child(all_charts_layer)
            .into_any_element()
    }

    fn render_daily_section(
        &self,
        snapshot: &DiscoverSnapshot,
        palette: DiscoverPalette,
        dpr: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let copy = snapshot.locale.copy();
        let daily_empty = self.bridge.borrow().model.daily_empty_text();
        let source_text = model::sanitize_single_line_text(&snapshot.daily_source);

        let list_el = HorizontalDailyList {
            interactivity: {
                let mut i = Interactivity::new();
                i.element_id = Some(ElementId::Name(SharedString::from("lf-discover-daily-list")));
                i
            },
            bridge: self.bridge.clone(),
            artwork_renderer: self.artwork_renderer.clone(),
            dpr,
            entity: cx.entity().downgrade(),
        };

        div()
            .id("lf-discover-daily-section")
            .flex_shrink_0()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(layout::DAILY_SECTION_SPACING))
            .child(
                div()
                    .w_full()
                    .h(px(layout::DAILY_HEADER_HEIGHT))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(layout::HEADING_FONT_SIZE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.canvas_text_rgb))
                            .child(copy.daily_heading),
                    )
                    .child(
                        div()
                            .text_size(px(layout::SOURCE_LABEL_FONT_SIZE))
                            .text_color(rgb(palette.canvas_secondary_rgb))
                            .child(source_text),
                    ),
            )
            .child(
                div()
                    .id("lf-discover-daily-tracks")
            .flex_shrink_0()
                    .relative()
                    .w_full()
                    .h(px(layout::DAILY_LIST_HEIGHT))
                    .overflow_hidden()
                    .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, window, cx| {
                        let (px_x, px_y, ang_x, ang_y) = wheel_deltas(ev);
                        let consumed = this
                            .bridge
                            .borrow_mut()
                            .model
                            .apply_daily_wheel(px_x, px_y, ang_x, ang_y);
                        if consumed {
                            window.prevent_default();
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .child(list_el)
                    .when_some(daily_empty, |this, msg| {
                        this.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(layout::EMPTY_NOTICE_FONT_SIZE))
                                .text_color(rgb(palette.canvas_secondary_rgb))
                                .child(msg),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_history_section(
        &self,
        snapshot: &DiscoverSnapshot,
        palette: DiscoverPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let copy = snapshot.locale.copy();
        let has_history = !snapshot.search_history.is_empty();
        let generation = snapshot.generation;
        let entity = cx.entity().downgrade();
        let (clear_scale, clear_pressed) = {
            let b = self.bridge.borrow();
            (
                b.model.ui_button_scale(&DiscoverControlKey::ClearHistory),
                b.model.is_ui_button_pressed(&DiscoverControlKey::ClearHistory),
            )
        };

        let clear_btn = render_ui_button(
            ElementId::Name(SharedString::from("lf-discover-clear-history")),
            DiscoverControlKey::ClearHistory,
            copy.history_clear,
            layout::HISTORY_CLEAR_HEIGHT,
            layout::HISTORY_CLEAR_RADIUS,
            palette.canvas_secondary_rgb,
            has_history,
            clear_pressed,
            if has_history {
                1.0
            } else {
                layout::HISTORY_CLEAR_DISABLED_OPACITY
            },
            clear_scale,
            palette,
            entity.clone(),
            move |this, window, cx| {
                let Some(event) = this
                    .bridge
                    .borrow()
                    .model
                    .resolve_clear_history(generation)
                else {
                    return;
                };
                this.emit_event(event, window, cx);
            },
        );

        let body = if !has_history {
            div()
                .text_size(px(layout::HISTORY_HINT_FONT_SIZE))
                .text_color(rgb(palette.canvas_secondary_rgb))
                .child(copy.history_empty_hint)
                .into_any_element()
        } else {
            let mut flow = div()
                .id("lf-discover-history-pills")
                .w_full()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(layout::HISTORY_PILL_SPACING));
            for (idx, term) in snapshot.search_history.iter().enumerate() {
                let key = DiscoverControlKey::HistoryPill(idx, term.clone());
                let (scale, pressed) = {
                    let b = self.bridge.borrow();
                    (
                        b.model.ui_button_scale(&key),
                        b.model.is_ui_button_pressed(&key),
                    )
                };
                let term_display = model::sanitize_single_line_text(term);
                let term_event = term.clone();
                let pill = render_ui_button(
                    ElementId::Name(SharedString::from(format!(
                        "lf-discover-history-pill-{idx}-{}",
                        term.len()
                    ))),
                    key,
                    term_display,
                    layout::HISTORY_PILL_HEIGHT,
                    layout::HISTORY_PILL_RADIUS,
                    palette.canvas_text_rgb,
                    true,
                    pressed,
                    1.0,
                    scale,
                    palette,
                    entity.clone(),
                    move |this, window, cx| {
                        let Some(event) = this
                            .bridge
                            .borrow()
                            .model
                            .resolve_history_request(&term_event, generation)
                        else {
                            return;
                        };
                        this.emit_event(event, window, cx);
                    },
                );
                flow = flow.child(pill);
            }
            flow.into_any_element()
        };

        div()
            .id("lf-discover-history-section")
            .flex_shrink_0()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(layout::HISTORY_SECTION_SPACING))
            .child(
                div()
                    .w_full()
                    .h(px(layout::HISTORY_HEADER_HEIGHT))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(layout::HEADING_FONT_SIZE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.canvas_text_rgb))
                            .child(copy.history_heading),
                    )
                    .child(clear_btn),
            )
            .child(body)
            .into_any_element()
    }
}

impl Render for ListenFreeDiscover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.apply_pending_vertical_restore();

        let now_ms = self.now_ms();
        let (snapshot, palette, vl, still_animating) = {
            let mut bridge = self.bridge.borrow_mut();
            let animating = bridge.model.advance_animations(now_ms);
            let snap = bridge.model.snapshot().clone();
            let pal = bridge.model.palette();
            let layout = bridge.model.vertical_layout();
            (snap, pal, layout, animating)
        };

        // Zero idle redraws: request next frame strictly while animations run.
        if still_animating {
            window.request_animation_frame();
        }

        let dpr = snapshot
            .viewport
            .map(|vp| vp.device_pixel_ratio)
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or_else(|| window.scale_factor());

        let bridge_probe = self.bridge.clone();
        let weak_probe = cx.entity().downgrade();
        let probe = div().absolute().inset_0().child(
            canvas(
                |b, _, _| {
                    (
                        f32::from(b.origin.x),
                        f32::from(b.origin.y),
                        f32::from(b.size.width),
                        f32::from(b.size.height),
                    )
                },
                move |_, (ox, oy, w, h), _, cx| {
                    let resized = {
                        let mut b = bridge_probe.borrow_mut();
                        b.page_origin = (ox, oy);
                        b.model.set_viewport_size(w, h)
                    };
                    if resized {
                        let weak = weak_probe.clone();
                        cx.defer(move |cx| {
                            let _ = weak.update(cx, |_, cx| cx.notify());
                        });
                    }
                },
            )
            .size_full(),
        );

        let rec_section = self.render_recommendations_section(&snapshot, palette, &vl, dpr, cx);
        let chart_stage = self.render_chart_stage(&snapshot, palette, &vl, dpr, cx);
        let daily_section = self.render_daily_section(&snapshot, palette, dpr, cx);
        let history_section = self.render_history_section(&snapshot, palette, cx);

        let mut root = div().id(self.id.clone()).relative().overflow_hidden();
        root = match snapshot.viewport {
            Some(vp) => root
                .w(px(layout::finite_non_negative(vp.width)))
                .h(px(layout::finite_non_negative(vp.height))),
            None => root.w_full().h_full(),
        };

        let restore_probe=self.pending_external_scroll.map(|pending|{
            let scroll=self.vertical_scroll.clone();
            let weak=cx.weak_entity();
            canvas(|_,_,_|(),move|_,_,_,cx|{
                let max_y=f32::from(scroll.max_offset().y);
                // Original ScrollPosition waits for scrollable content.
                if max_y<=0. || f32::from(scroll.bounds().size.height)<=0. {return;}
                let weak=weak.clone();
                cx.defer(move |cx|{let _=weak.update(cx,|this,cx|{
                    if this.pending_external_scroll!=Some(pending){return;}
                    this.pending_external_scroll=None;
                    let y=pending.1.clamp(0.,max_y);
                    this.vertical_scroll.set_offset(point(px(0.),px(-y)));
                    this.bridge.borrow_mut().model.set_vertical_scroll(y);
                    cx.notify();
                });});
            }).absolute().inset_0()
        });
        root.child(probe)
            .child(
                div()
                    .id("lf-discover-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.vertical_scroll)
                    .pl(px(layout::SCROLL_MARGIN_LEFT))
                    .pr(px(layout::SCROLL_MARGIN_RIGHT))
                    .pt(px(layout::SCROLL_MARGIN_TOP))
                    .pb(px(layout::SCROLL_BOTTOM_CLEARANCE))
                    .flex()
                    .flex_col()
                    .gap(px(layout::SECTION_SPACING))
                    .child(rec_section)
                    .child(chart_stage)
                    .child(daily_section)
                    .child(history_section),
            )
            .when_some(restore_probe,|root,probe|root.child(probe))
            .into_any_element()
    }
}

// ---------------------------------------------------------------------------
// Virtualized horizontal chart grid (`DiscoverPage.qml:187-200`)
// ---------------------------------------------------------------------------

struct HorizontalChartsGrid {
    interactivity: Interactivity,
    bridge: Rc<RefCell<DiscoverBridge>>,
    artwork_renderer: Option<DiscoverArtworkRenderer>,
    dpr: f32,
    entity: WeakEntity<ListenFreeDiscover>,
}

impl IntoElement for HorizontalChartsGrid {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl InteractiveElement for HorizontalChartsGrid {
    fn interactivity(&mut self) -> &mut Interactivity {
        &mut self.interactivity
    }
}

impl StatefulInteractiveElement for HorizontalChartsGrid {}

impl Element for HorizontalChartsGrid {
    type RequestLayoutState = Vec<AnyElement>;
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
                style.size.width = relative(1.0).into();
                style.size.height = relative(1.0).into();
                window.request_layout(style, [], cx)
            },
        );
        (layout_id, Vec::new())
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
        frame_state.clear();
        let grid_w: f32 = bounds.size.width.into();
        let grid_h: f32 = bounds.size.height.into();
        let (snapshot, palette, geom, clamped_x, charts_enabled, should_render) = {
            let mut b = self.bridge.borrow_mut();
            let snap = b.model.snapshot().clone();
            let pal = b.model.palette();
            let g = layout::compute_chart_grid_geometry(
                grid_w,
                grid_h + layout::CHART_GRID_Y,
                snap.all_charts.len(),
            );
            let cx_scroll = b.model.clamp_charts_scroll_to(g.content_width, g.grid_width);
            let enabled = b.model.all_charts() && snap.capabilities.allow_collection_activate;
            let visible_panel = b.model.all_charts() || b.model.charts_progress() > 0.0001;
            (snap, pal, g, cx_scroll, enabled, visible_panel)
        };
        let visible = if should_render {
            layout::visible_chart_item_range(clamped_x, &geom)
        } else {
            0..0
        };
        let dpr = self.dpr;
        let renderer = self.artwork_renderer.clone();
        let entity = self.entity.clone();
        let bridge_rc = self.bridge.clone();

        self.interactivity.prepaint(
            id,
            inspector_id,
            bounds,
            bounds.size,
            window,
            cx,
            move |_, _, hitbox, window, cx| {
                let mask = ContentMask { bounds };
                window.with_content_mask(Some(mask), |window| {
                    for idx in visible {
                        let Some((card_rect, _)) = layout::chart_card_rects(&geom, idx) else {
                            continue;
                        };
                        let item = &snapshot.all_charts[idx];
                        let scale = bridge_rc
                            .borrow()
                            .model
                            .card_scale(DiscoverCollectionOrigin::AllCharts, &item.id);
                        let key = collection_element_key("chart-card", &item.id, idx);
                        let mut el = render_collection_card(
                            item,
                            DiscoverCollectionOrigin::AllCharts,
                            DiscoverArtworkScope::ChartCard,
                            key,
                            geom.card_width,
                            model::sanitize_single_line_text(&item.subtitle),
                            charts_enabled,
                            scale,
                            dpr,
                            palette,
                            snapshot.generation,
                            renderer.clone(),
                            entity.clone(),
                        );
                        let origin = point(
                            bounds.origin.x + px(card_rect.x - clamped_x),
                            bounds.origin.y + px(card_rect.y),
                        );
                        let avail = size(
                            AvailableSpace::Definite(px(geom.card_width)),
                            AvailableSpace::Definite(px(geom.card_height)),
                        );
                        el.layout_as_root(avail, window, cx);
                        el.prepaint_at(origin, window, cx);
                        frame_state.push(el);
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
                for el in frame_state.iter_mut() {
                    el.paint(window, cx);
                }
            },
        )
    }
}

// ---------------------------------------------------------------------------
// Virtualized horizontal daily tracks list (`DiscoverPage.qml:212-235`)
// ---------------------------------------------------------------------------

struct HorizontalDailyList {
    interactivity: Interactivity,
    bridge: Rc<RefCell<DiscoverBridge>>,
    artwork_renderer: Option<DiscoverArtworkRenderer>,
    dpr: f32,
    entity: WeakEntity<ListenFreeDiscover>,
}

impl IntoElement for HorizontalDailyList {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl InteractiveElement for HorizontalDailyList {
    fn interactivity(&mut self) -> &mut Interactivity {
        &mut self.interactivity
    }
}

impl StatefulInteractiveElement for HorizontalDailyList {}

impl Element for HorizontalDailyList {
    type RequestLayoutState = Vec<AnyElement>;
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
                style.size.width = relative(1.0).into();
                style.size.height = relative(1.0).into();
                window.request_layout(style, [], cx)
            },
        );
        (layout_id, Vec::new())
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
        frame_state.clear();
        let view_w: f32 = bounds.size.width.into();
        let (snapshot, palette, clamped_x) = {
            let mut b = self.bridge.borrow_mut();
            let snap = b.model.snapshot().clone();
            let pal = b.model.palette();
            let cw = layout::daily_content_width(snap.daily_tracks.len());
            let sx = b.model.clamp_daily_scroll_to(cw, view_w);
            (snap, pal, sx)
        };
        let visible = layout::visible_daily_range(clamped_x, view_w, snapshot.daily_tracks.len());
        let dpr = self.dpr;
        let renderer = self.artwork_renderer.clone();
        let entity = self.entity.clone();
        let copy = snapshot.locale.copy();

        self.interactivity.prepaint(
            id,
            inspector_id,
            bounds,
            bounds.size,
            window,
            cx,
            move |_, _, hitbox, window, cx| {
                let mask = ContentMask { bounds };
                window.with_content_mask(Some(mask), |window| {
                    for idx in visible {
                        let track = &snapshot.daily_tracks[idx];
                        let key = track_element_key("daily", &track.id, idx);
                        let source_px = track
                            .artwork
                            .as_ref()
                            .map(|a| layout::resolve_source_pixel_size(a.source_pixel_size, dpr))
                            .unwrap_or_else(|| {
                                layout::resolve_source_pixel_size(
                                    layout::DAILY_SOURCE_PIXEL_SIZE,
                                    dpr,
                                )
                            });
                        let art_el = track.active_artwork_key().and_then(|rk| {
                            let r = renderer.as_ref()?;
                            r(
                                DiscoverArtworkRequest {
                                    scope: DiscoverArtworkScope::DailyTrack,
                                    collection_id: None,
                                    track_id: Some(&track.id),
                                    resource_key: rk,
                                    element_key: &key,
                                    visual_size: layout::DAILY_ITEM_COVER_SIZE,
                                    corner_radius: layout::COVER_CORNER_RADIUS,
                                    source_pixel_size: source_px,
                                },
                                window,
                                cx,
                            )
                        });
                        let title = {
                            let t = model::sanitize_single_line_text(&track.title);
                            if t.is_empty() {
                                copy.unknown_track.to_owned()
                            } else {
                                t
                            }
                        };
                        let artist = {
                            let a = model::sanitize_single_line_text(&track.artist);
                            if a.is_empty() {
                                copy.unknown_artist.to_owned()
                            } else {
                                a
                            }
                        };

                        let tid_click = track.id.clone();
                        let tid_rclick = track.id.clone();
                        let ent_click = entity.clone();
                        let ent_rclick = entity.clone();
                        let generation = snapshot.generation;
                        let clickable = track.available && snapshot.capabilities.allow_track_activate;

                        let mut cover = div()
                            .id(ElementId::Name(SharedString::from(key)))
                            .size(px(layout::DAILY_ITEM_COVER_SIZE))
                            .rounded(px(layout::COVER_CORNER_RADIUS))
                            .bg(rgb(palette.placeholder_bg_rgb))
                            .overflow_hidden()
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(clickable, |d| d.cursor_pointer())
                            .when(!track.available, |d| d.opacity(layout::ROUND_BTN_DISABLED_OPACITY))
                            .child(
                                icon(LISTENFREE_MUSIC)
                                    .size(px(layout::placeholder_glyph_size(
                                        layout::DAILY_ITEM_COVER_SIZE,
                                    )))
                                    .text_color(rgba(palette.placeholder_glyph_rgba)),
                            )
                            .when_some(art_el, |d, el| {
                                d.child(div().absolute().inset_0().child(el))
                            })
                            .on_click(move |_, window, cx| {
                                let Ok(Some((handler, event))) = ent_click.update(cx, |this, _| {
                                    let ev = this.bridge.borrow().model.resolve_track_activation(
                                        &tid_click,
                                        &DiscoverTrackContext::DailyRecommendations,
                                        generation,
                                    )?;
                                    Some((this.on_event.clone()?, ev))
                                }) else {
                                    return;
                                };
                                handler(event, window, cx);
                            })
                            .on_mouse_down(MouseButton::Right, move |ev: &MouseDownEvent, window, cx| {
                                let Ok(Some((handler, event))) = ent_rclick.update(cx, |this, _| {
                                    let b = this.bridge.borrow();
                                    let (ox, oy) = b.page_origin;
                                    let px_x = f32::from(ev.position.x) - ox;
                                    let px_y = f32::from(ev.position.y) - oy;
                                    let ev = b.model.resolve_track_command(
                                        DiscoverTrackCommand::OpenContextMenu {
                                            page_x: px_x,
                                            page_y: px_y,
                                        },
                                        &tid_rclick,
                                        &DiscoverTrackContext::DailyRecommendations,
                                        generation,
                                    )?;
                                    Some((this.on_event.clone()?, ev))
                                }) else {
                                    return;
                                };
                                cx.stop_propagation();
                                handler(event, window, cx);
                            });

                        if !track.available {
                            cover = cover.cursor_default();
                        }

                        let mut card = div()
                            .w(px(layout::DAILY_ITEM_WIDTH))
                            .flex()
                            .flex_col()
                            .gap(px(layout::COLLECTION_CARD_SPACING))
                            .child(cover)
                            .child(
                                div()
                                    .w_full()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(layout::DAILY_TITLE_FONT_SIZE))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(palette.canvas_text_rgb))
                                    .child(title),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(layout::DAILY_ARTIST_FONT_SIZE))
                                    .text_color(rgb(palette.canvas_secondary_rgb))
                                    .child(artist),
                            )
                            .into_any_element();

                        let origin = point(
                            bounds.origin.x + px(layout::daily_item_x(idx) - clamped_x),
                            bounds.origin.y,
                        );
                        let avail = size(
                            AvailableSpace::Definite(px(layout::DAILY_ITEM_WIDTH)),
                            AvailableSpace::Definite(px(layout::DAILY_LIST_HEIGHT)),
                        );
                        card.layout_as_root(avail, window, cx);
                        card.prepaint_at(origin, window, cx);
                        frame_state.push(card);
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
                for el in frame_state.iter_mut() {
                    el.paint(window, cx);
                }
            },
        )
    }
}

// ---------------------------------------------------------------------------
// Shared render builders (CollectionCard, SongRow, RoundIconButton, UiButton)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn render_collection_card(
    item: &DiscoverCollectionItem,
    origin: DiscoverCollectionOrigin,
    scope: DiscoverArtworkScope,
    element_key: String,
    width: f32,
    caption: String,
    enabled: bool,
    scale: f32,
    dpr: f32,
    palette: DiscoverPalette,
    generation: u64,
    artwork_renderer: Option<DiscoverArtworkRenderer>,
    entity: WeakEntity<ListenFreeDiscover>,
) -> AnyElement {
    let visual_size = (width * scale).max(0.0);
    let offset = (width - visual_size) * 0.5;
    let radius = layout::COVER_CORNER_RADIUS * scale;
    let source_px = item
        .artwork
        .as_ref()
        .map(|a| layout::resolve_source_pixel_size(a.source_pixel_size, dpr))
        .unwrap_or_else(|| {
            layout::resolve_source_pixel_size(layout::COLLECTION_SOURCE_PIXEL_SIZE, dpr)
        });

    let id_down = item.id.clone();
    let id_up = item.id.clone();
    let id_up_out = item.id.clone();
    let id_click = item.id.clone();
    let ent_down = entity.clone();
    let ent_up = entity.clone();
    let ent_up_out = entity.clone();
    let ent_click = entity;
    let rk_opt = item.active_artwork_key().map(str::to_owned);
    let key_for_art = element_key.clone();
    let item_id_for_art = item.id.clone();

    let cover_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>> =
        std::rc::Rc::new(std::cell::Cell::new(None));
    let cover_probe = cover_bounds.clone();
    let art_id = format!("{element_key}-art");
    let art_slot = div()
        .id(ElementId::Name(SharedString::from(art_id)))
        .relative()
        .size(px(width))
        .when(enabled, |d| d.cursor_pointer())
        .when(!enabled, |d| d.cursor_default())
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            if !enabled {
                return;
            }
            let _ = ent_down.update(cx, |this, cx| {
                this.bridge.borrow_mut().model.set_card_pressed(
                    origin,
                    id_down.clone(),
                    true,
                    this.now_ms(),
                );
                cx.notify();
            });
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            let _ = ent_up.update(cx, |this, cx| {
                this.bridge.borrow_mut().model.set_card_pressed(
                    origin,
                    id_up.clone(),
                    false,
                    this.now_ms(),
                );
                cx.notify();
            });
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            let _ = ent_up_out.update(cx, |this, cx| {
                this.bridge.borrow_mut().model.set_card_pressed(
                    origin,
                    id_up_out.clone(),
                    false,
                    this.now_ms(),
                );
                cx.notify();
            });
        })
        .on_click({
            let cover_bounds = cover_bounds.clone();
            move |_, window, cx| {
                if !enabled {
                    return;
                }
                crate::ui::library::collection_morph::remember_clicked_cover_bounds(
                    cover_bounds.get(),
                    radius,
                    cx,
                );
                let Ok(Some((handler, event))) = ent_click.update(cx, |this, _| {
                    let ev = this.bridge.borrow().model.resolve_collection_activation(
                        &id_click,
                        origin,
                        generation,
                    )?;
                    Some((this.on_event.clone()?, ev))
                }) else {
                    return;
                };
                handler(event, window, cx);
            }
        })
        .child(
            div()
                .absolute()
                .left(px(offset))
                .top(px(offset))
                .size(px(visual_size))
                .rounded(px(radius))
                .bg(rgb(palette.placeholder_bg_rgb))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    icon(LISTENFREE_MUSIC)
                        .size(px(layout::placeholder_glyph_size(visual_size)))
                        .text_color(rgba(palette.placeholder_glyph_rgba)),
                )
                .child(
                    div().absolute().inset_0().child(HostArtworkMount {
                        renderer: artwork_renderer,
                        scope,
                        collection_id: Some(item_id_for_art),
                        track_id: None,
                        resource_key: rk_opt,
                        element_key: key_for_art,
                        visual_size,
                        corner_radius: radius,
                        source_pixel_size: source_px,
                    }),
                )
                .child(
                    gpui::canvas(|_, _, _| (), move |bounds, _, _, _| {
                        cover_probe.set(Some(bounds));
                    })
                    .absolute()
                    .inset_0(),
                ),
        );

    div()
        .id(ElementId::Name(SharedString::from(element_key)))
        .w(px(width))
        .flex()
        .flex_col()
        .gap(px(layout::COLLECTION_CARD_SPACING))
        .child(art_slot)
        .child(
            div()
                .w_full()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(layout::COLLECTION_CARD_TITLE_FONT_SIZE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.canvas_text_rgb))
                .child(model::sanitize_single_line_text(&item.title)),
        )
        .child(
            div()
                .w_full()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(layout::COLLECTION_CARD_CAPTION_FONT_SIZE))
                .text_color(rgb(palette.canvas_secondary_rgb))
                .child(caption),
        )
        .into_any_element()
}

/// Thin GPUI `Element` adapter invoking the host artwork renderer inside
/// `prepaint` where `Window` and `App` are available.
struct HostArtworkMount {
    renderer: Option<DiscoverArtworkRenderer>,
    scope: DiscoverArtworkScope,
    collection_id: Option<DiscoverCollectionId>,
    track_id: Option<DiscoverTrackId>,
    resource_key: Option<String>,
    element_key: String,
    visual_size: f32,
    corner_radius: f32,
    source_pixel_size: u32,
}

impl IntoElement for HostArtworkMount {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for HostArtworkMount {
    type RequestLayoutState = Option<AnyElement>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = gpui::Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        let layout_id = window.request_layout(style, [], cx);
        (layout_id, None)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let (Some(renderer), Some(rk)) = (self.renderer.as_ref(), self.resource_key.as_deref())
        else {
            return;
        };
        if let Some(mut el) = renderer(
            DiscoverArtworkRequest {
                scope: self.scope,
                collection_id: self.collection_id.as_ref(),
                track_id: self.track_id.as_ref(),
                resource_key: rk,
                element_key: &self.element_key,
                visual_size: self.visual_size,
                corner_radius: self.corner_radius,
                source_pixel_size: self.source_pixel_size,
            },
            window,
            cx,
        ) {
            let avail = size(
                AvailableSpace::Definite(bounds.size.width),
                AvailableSpace::Definite(bounds.size.height),
            );
            el.layout_as_root(avail, window, cx);
            el.prepaint_at(bounds.origin, window, cx);
            *state = Some(el);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(el) = state.as_mut() {
            el.paint(window, cx);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_chart_song_row(
    track: &DiscoverTrackItem,
    row_index: usize,
    ctx_id: DiscoverTrackContext,
    m: DiscoverSongRowMetrics,
    snapshot: &DiscoverSnapshot,
    palette: DiscoverPalette,
    is_selected: bool,
    is_hovered: bool,
    dpr: f32,
    generation: u64,
    artwork_renderer: Option<DiscoverArtworkRenderer>,
    entity: WeakEntity<ListenFreeDiscover>,
) -> AnyElement {
    let copy = snapshot.locale.copy();
    let title = {
        let t = model::sanitize_single_line_text(&track.title);
        if t.is_empty() {
            copy.unknown_track.to_owned()
        } else {
            t
        }
    };
    let subtitle = model::format_track_subtitle(&track.artist, &track.album, m.compact, snapshot.locale);
    let album = {
        let a = model::sanitize_single_line_text(&track.album);
        if a.is_empty() {
            copy.unknown_album.to_owned()
        } else {
            a
        }
    };
    let duration = model::format_duration(track.duration_ms, track.duration_text.as_deref());
    let key = track_element_key("chart-row", &track.id, row_index);
    let source_px = track
        .artwork
        .as_ref()
        .map(|a| layout::resolve_source_pixel_size(a.source_pixel_size, dpr))
        .unwrap_or_else(|| layout::resolve_source_pixel_size(layout::SONG_ROW_SOURCE_PIXEL_SIZE, dpr));

    let caps = &snapshot.capabilities;
    let can_play = caps.allow_track_activate && track.available;
    let can_download = track.can_download(caps);
    let can_favorite = caps.allow_track_favorite;
    let can_next = caps.allow_track_play_next && track.available;

    let download_tip = if track.is_local {
        copy.download_local_tooltip
    } else {
        copy.download_tooltip
    };
    let favorite_tip = if track.liked {
        copy.unfavorite_tooltip
    } else {
        copy.favorite_tooltip
    };

    let row_bg = if is_selected {
        rgba(palette.canvas_selected_rgba)
    } else if is_hovered {
        rgba(palette.canvas_hover_rgba)
    } else {
        rgba(0x00_00_00_00)
    };

    let ctx_hover = ctx_id.clone();
    let tid_hover = track.id.clone();
    let ent_hover = entity.clone();

    let ctx_click = ctx_id.clone();
    let tid_click = track.id.clone();
    let ent_click = entity.clone();

    let ctx_rclick = ctx_id.clone();
    let tid_rclick = track.id.clone();
    let ent_rclick = entity.clone();

    let ctx_play = ctx_id.clone();
    let tid_play = track.id.clone();
    let ent_play = entity.clone();

    let make_action = |suffix: &'static str,
                       glyph: &'static str,
                       tip: &'static str,
                       enabled: bool,
                       highlighted: bool,
                       cmd: DiscoverTrackCommand| {
        let ctx_a = ctx_id.clone();
        let tid_a = track.id.clone();
        let ent_a = entity.clone();
        div()
            .id(ElementId::Name(SharedString::from(format!("{key}-{suffix}"))))
            .w(px(m.action_slot_width))
            .h(px(34.0))
            .flex()
            .items_center()
            .justify_center()
            .opacity(if enabled {
                1.0
            } else {
                layout::SONG_ROW_ACTION_DISABLED_OPACITY
            })
            .when(enabled, |d| d.cursor_pointer())
            .when(!enabled, |d| d.cursor_default())
            .tooltip(build_tooltip(tip))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                if !enabled {
                    return;
                }
                let Ok(Some((handler, event))) = ent_a.update(cx, |this, _| {
                    let ev = this.bridge.borrow().model.resolve_track_command(
                        cmd,
                        &tid_a,
                        &ctx_a,
                        generation,
                    )?;
                    Some((this.on_event.clone()?, ev))
                }) else {
                    return;
                };
                handler(event, window, cx);
            })
            .child(
                div()
                    .size(px(28.0))
                    .rounded(px(8.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(enabled, |d| {
                        d.hover(|h| h.bg(rgba(palette.canvas_hover_rgba)))
                    })
                    .child(icon(glyph).size(px(18.0)).text_color(rgb(if highlighted {
                        palette.accent_rgb
                    } else {
                        palette.canvas_secondary_rgb
                    }))),
            )
    };

    div()
        .id(ElementId::Name(SharedString::from(key.clone())))
        .relative()
        .w(px(m.row_width))
        .h(px(m.row_height))
        .rounded(px(m.row_radius))
        .bg(row_bg)
        .on_hover(move |yes, _, cx| {
            let _ = ent_hover.update(cx, |this, cx| {
                if this.bridge.borrow_mut().model.set_hovered_track(
                    ctx_hover.clone(),
                    tid_hover.clone(),
                    *yes,
                ) {
                    cx.notify();
                }
            });
        })
        .on_click(move |ev: &ClickEvent, window, cx| {
            let Ok(maybe_emit) = ent_click.update(cx, |this, cx| {
                this.bridge
                    .borrow_mut()
                    .model
                    .set_selected_track(ctx_click.clone(), tid_click.clone());
                cx.notify();
                if ev.click_count() >= 2 {
                    let event = this.bridge.borrow().model.resolve_track_activation(
                        &tid_click,
                        &ctx_click,
                        generation,
                    )?;
                    return Some((this.on_event.clone()?, event));
                }
                None
            }) else {
                return;
            };
            if let Some((handler, event)) = maybe_emit {
                handler(event, window, cx);
            }
        })
        .on_mouse_down(MouseButton::Right, move |ev: &MouseDownEvent, window, cx| {
            let Ok(Some((handler, event))) = ent_rclick.update(cx, |this, _| {
                let b = this.bridge.borrow();
                let (ox, oy) = b.page_origin;
                let px_x = f32::from(ev.position.x) - ox;
                let px_y = f32::from(ev.position.y) - oy;
                let event = b.model.resolve_track_command(
                    DiscoverTrackCommand::OpenContextMenu {
                        page_x: px_x,
                        page_y: px_y,
                    },
                    &tid_rclick,
                    &ctx_rclick,
                    generation,
                )?;
                Some((this.on_event.clone()?, event))
            }) else {
                return;
            };
            cx.stop_propagation();
            handler(event, window, cx);
        })
        .child(if !is_hovered {
            div()
                .absolute()
                .left(px(2.0))
                .w(px(m.number_width - 2.0))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(rgb(palette.canvas_secondary_rgb))
                .child((row_index + 1).to_string())
                .into_any_element()
        } else {
            div()
                .id(ElementId::Name(SharedString::from(format!("{key}-play"))))
                .absolute()
                .left_0()
                .w(px(m.number_width))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .when(can_play, |d| d.cursor_pointer())
                .when(!can_play, |d| {
                    d.opacity(layout::SONG_ROW_ACTION_DISABLED_OPACITY)
                        .cursor_default()
                })
                .tooltip(build_tooltip(copy.play_now_tooltip))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    if !can_play {
                        return;
                    }
                    let Ok(Some((handler, event))) = ent_play.update(cx, |this, _| {
                        let ev = this.bridge.borrow().model.resolve_track_activation(
                            &tid_play,
                            &ctx_play,
                            generation,
                        )?;
                        Some((this.on_event.clone()?, ev))
                    }) else {
                        return;
                    };
                    handler(event, window, cx);
                })
                .child(
                    icon(LISTENFREE_PLAY)
                        .size(px(16.0))
                        .text_color(rgb(palette.canvas_text_rgb)),
                )
                .into_any_element()
        })
        .child(
            div()
                .absolute()
                .left(px(m.cover_x))
                .top(px((m.row_height - m.cover_size) * 0.5))
                .size(px(m.cover_size))
                .rounded(px(m.cover_radius))
                .bg(rgb(palette.placeholder_bg_rgb))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    icon(LISTENFREE_MUSIC)
                        .size(px(layout::placeholder_glyph_size(m.cover_size)))
                        .text_color(rgba(palette.placeholder_glyph_rgba)),
                )
                .child(
                    div().absolute().inset_0().child(HostArtworkMount {
                        renderer: artwork_renderer,
                        scope: DiscoverArtworkScope::ChartPreviewTrack,
                        collection_id: None,
                        track_id: Some(track.id.clone()),
                        resource_key: track.active_artwork_key().map(str::to_owned),
                        element_key: key.clone(),
                        visual_size: m.cover_size,
                        corner_radius: m.cover_radius,
                        source_pixel_size: source_px,
                    }),
                ),
        )
        .child(
            div()
                .absolute()
                .left(px(m.title_x))
                .w(px(m.title_width))
                .h_full()
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(4.0))
                .child(
                    div()
                        .w_full()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(m.title_font_size))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.canvas_text_rgb))
                        .child(title),
                )
                .child(
                    div()
                        .w_full()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(m.subtitle_font_size))
                        .text_color(rgb(palette.canvas_secondary_rgb))
                        .child(subtitle),
                ),
        )
        .when(is_hovered, |d| {
            d.child(
                div()
                    .absolute()
                    .left(px(m.actions_x))
                    .w(px(m.actions_width))
                    .h_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(make_action(
                        "dl",
                        LISTENFREE_DOWNLOAD,
                        download_tip,
                        can_download,
                        false,
                        DiscoverTrackCommand::Download,
                    ))
                    .child(make_action(
                        "fav",
                        if track.liked {
                            LISTENFREE_HEART_FILLED
                        } else {
                            LISTENFREE_HEART
                        },
                        favorite_tip,
                        can_favorite,
                        track.liked,
                        DiscoverTrackCommand::Favorite,
                    ))
                    .child(make_action(
                        "next",
                        LISTENFREE_PLAY_NEXT,
                        copy.play_next_tooltip,
                        can_next,
                        false,
                        DiscoverTrackCommand::PlayNext,
                    )),
            )
        })
        .when(!m.compact, |d| {
            d.child(
                div()
                    .absolute()
                    .left(px(m.album_x))
                    .w(px((m.album_width - 16.0).max(0.0)))
                    .h_full()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(m.album_font_size))
                            .text_color(rgb(palette.canvas_secondary_rgb))
                            .child(album),
                    ),
            )
        })
        .child(
            div()
                .absolute()
                .left(px(m.time_x))
                .w(px(m.time_width))
                .h_full()
                .flex()
                .items_center()
                .justify_end()
                .text_size(px(m.time_font_size))
                .text_color(rgb(palette.canvas_secondary_rgb))
                .child(duration),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_round_icon_button<F>(
    id: ElementId,
    key: DiscoverControlKey,
    diameter: f32,
    glyph: &'static str,
    enabled: bool,
    pressed: bool,
    scale: f32,
    tooltip: &'static str,
    palette: DiscoverPalette,
    generation: u64,
    entity: WeakEntity<ListenFreeDiscover>,
    resolver: F,
) -> AnyElement
where
    F: Fn(&ListenFreeDiscover, u64) -> Option<DiscoverEvent> + 'static,
{
    let visual = (diameter * scale).max(0.0);
    let offset = (diameter - visual) * 0.5;
    let glyph_size = diameter * layout::ROUND_BTN_GLYPH_RATIO * scale;

    let key_hover = key.clone();
    let key_down = key.clone();
    let key_up = key.clone();
    let key_up_out = key;
    let ent_hover = entity.clone();
    let ent_down = entity.clone();
    let ent_up = entity.clone();
    let ent_up_out = entity.clone();
    let ent_click = entity;

    div()
        .id(id)
        .relative()
        .size(px(diameter))
        .opacity(if enabled {
            1.0
        } else {
            layout::ROUND_BTN_DISABLED_OPACITY
        })
        .when(enabled, |d| d.cursor_pointer())
        .when(!enabled, |d| d.cursor_default())
        .tooltip(build_tooltip(tooltip))
        .on_hover(move |yes, _, cx| {
            if !enabled {
                return;
            }
            let _ = ent_hover.update(cx, |this, cx| {
                if this.bridge.borrow_mut().model.set_round_button_pointer(
                    key_hover.clone(),
                    Some(*yes),
                    None,
                    this.now_ms(),
                ) {
                    cx.notify();
                }
            });
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            if !enabled {
                return;
            }
            let _ = ent_down.update(cx, |this, cx| {
                if this.bridge.borrow_mut().model.set_round_button_pointer(
                    key_down.clone(),
                    None,
                    Some(true),
                    this.now_ms(),
                ) {
                    cx.notify();
                }
            });
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            let _ = ent_up.update(cx, |this, cx| {
                if this.bridge.borrow_mut().model.set_round_button_pointer(
                    key_up.clone(),
                    None,
                    Some(false),
                    this.now_ms(),
                ) {
                    cx.notify();
                }
            });
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            let _ = ent_up_out.update(cx, |this, cx| {
                if this.bridge.borrow_mut().model.set_round_button_pointer(
                    key_up_out.clone(),
                    None,
                    Some(false),
                    this.now_ms(),
                ) {
                    cx.notify();
                }
            });
        })
        .on_click(move |_, window, cx| {
            if !enabled {
                return;
            }
            let Ok(Some((handler, event))) = ent_click.update(cx, |this, cx| {
                let ev = resolver(this, generation)?;
                cx.notify();
                Some((this.on_event.clone()?, ev))
            }) else {
                return;
            };
            handler(event, window, cx);
        })
        .child(
            div()
                .absolute()
                .left(px(offset))
                .top(px(offset))
                .size(px(visual))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .when(pressed, |d| d.bg(rgba(palette.action_pressed_rgba)))
                .when(enabled && !pressed, |d| {
                    d.hover(|h| h.bg(rgba(palette.action_hover_rgba)))
                })
                .child(
                    icon(glyph)
                        .size(px(glyph_size))
                        .text_color(rgb(palette.canvas_text_rgb)),
                ),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_ui_button<F>(
    id: ElementId,
    key: DiscoverControlKey,
    label: impl Into<SharedString>,
    height: f32,
    radius: f32,
    fg_rgb: u32,
    enabled: bool,
    pressed: bool,
    opacity: f32,
    scale: f32,
    palette: DiscoverPalette,
    entity: WeakEntity<ListenFreeDiscover>,
    on_click: F,
) -> AnyElement
where
    F: Fn(&mut ListenFreeDiscover, &mut Window, &mut App) + 'static,
{
    let key_down = key.clone();
    let key_up = key.clone();
    let key_up_out = key;
    let ent_down = entity.clone();
    let ent_up = entity.clone();
    let ent_up_out = entity.clone();
    let ent_click = entity;

    div()
        .id(id)
        .min_w(px(layout::HISTORY_PILL_MIN_WIDTH))
        .h(px(height))
        .px(px(14.0))
        .rounded(px(radius))
        .bg(rgba(if pressed {
            palette.action_pressed_rgba
        } else {
            palette.action_surface_rgba
        }))
        .border_1()
        .border_color(rgba(palette.action_border_rgba))
        .flex()
        .items_center()
        .justify_center()
        .opacity(opacity)
        .text_size(px(layout::UI_BTN_FONT_SIZE * scale))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(fg_rgb))
        .when(enabled, |d| {
            d.cursor_pointer()
                .when(!pressed, |h| h.hover(|hv| hv.bg(rgba(palette.action_hover_rgba))))
        })
        .when(!enabled, |d| d.cursor_default())
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            if !enabled {
                return;
            }
            let _ = ent_down.update(cx, |this, cx| {
                if this.bridge.borrow_mut().model.set_ui_button_pressed(
                    key_down.clone(),
                    true,
                    this.now_ms(),
                ) {
                    cx.notify();
                }
            });
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            let _ = ent_up.update(cx, |this, cx| {
                if this.bridge.borrow_mut().model.set_ui_button_pressed(
                    key_up.clone(),
                    false,
                    this.now_ms(),
                ) {
                    cx.notify();
                }
            });
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            let _ = ent_up_out.update(cx, |this, cx| {
                if this.bridge.borrow_mut().model.set_ui_button_pressed(
                    key_up_out.clone(),
                    false,
                    this.now_ms(),
                ) {
                    cx.notify();
                }
            });
        })
        .on_click(move |_, window, cx| {
            if !enabled {
                return;
            }
            let _ = ent_click.update(cx, |this, cx| {
                on_click(this, window, cx);
            });
        })
        .child(label.into())
        .into_any_element()
}

fn wheel_deltas(ev: &ScrollWheelEvent) -> (f32, f32, f32, f32) {
    match ev.delta {
        ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y), 0.0, 0.0),
        ScrollDelta::Lines(p) => (0.0, 0.0, p.x * 50.0, p.y * 50.0),
    }
}

fn collection_element_key(prefix: &str, id: &DiscoverCollectionId, idx: usize) -> String {
    format!(
        "lf-discover-{prefix}-{idx}-{}:{}-{}-{}:{}",
        id.provider.as_str().len(),
        id.provider.as_str(),
        id.kind.id_str(),
        id.id.len(),
        id.id
    )
}

fn track_element_key(prefix: &str, id: &DiscoverTrackId, idx: usize) -> String {
    let sub = id.sub_id.as_deref().unwrap_or("");
    format!(
        "lf-discover-{prefix}-{idx}-{}:{}-{}:{}-{}:{}",
        id.provider.as_str().len(),
        id.provider.as_str(),
        id.id.len(),
        id.id,
        sub.len(),
        sub
    )
}
