//! Controlled GPUI product view for ListenFree's original `RadioPage.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/RadioPage.qml` (lines 1-198)
//! - `music_player_desktop/AppShell.qml` (lines 894, 1253, 1862-1867, 1920-1937)
//! - `music_player_desktop/components/SegmentedTabBar.qml` (lines 1-93)
//! - `music_player_desktop/components/CoverArt.qml` (lines 60-76)
//! - `music_player_desktop/components/SongRow.qml` (lines 31-149)
//! - `music_player_desktop/components/UiButton.qml` (lines 13-55)
//! - `music_player_desktop/components/RoundIconButton.qml` (lines 15-146)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 56-114)
//! - `music_player_desktop/components/ScrollPosition.qml` (lines 11-50)
//! - `src/qmlbridge/radio_service.h` / `radio_service.cpp`
//! - `src/online/radio_catalog.h` / `radio_catalog.cpp`
//! - `music_player_desktop/translations/en_US.json`
//!
//! Integration boundaries & honest differences:
//! - **Controlled view (no network, scripts, playback, files, or settings writes)**:
//!   Dot wires this module into the sidebar radio route and directory host,
//!   injects `Arc<RadioSnapshot>`, handles [`RadioEvent`] callbacks, and supplies
//!   an authorized [`RadioArtworkRenderer`] with opaque keys. `300ms` filter
//!   debounce remains in the host controller; this view only emits normalized
//!   [`RadioEvent::FilterChanged`] when requested.
//! - **Real glass material boundary**: the sources bar records exact QML tint
//!   and corner radius (`22px`, `canvasDark ? #20262c@12% : #f2f4f6@16%`), while
//!   real backdrop sampling/refraction belongs to the shared underlying surface
//!   layer and is not faked here.
//! - **Global font inheritance**: no hardcoded font family is applied so every
//!   text node inherits the active application font (#98).
//! - **Cover placeholder**: bare `#8597a5` rounded container with centered
//!   `LISTENFREE_MUSIC` glyph (`#e0ffffff`, `min(30, size * 0.5)`), no drop shadow.
//! - **Virtualized vertical grid**: `RadioVirtualGrid` is a custom GPUI
//!   `Element` reusing `UniformListScrollHandle` semantics and rendering strictly
//!   rows within `[scroll_y - height, scroll_y + 2 * height]` (`cacheBuffer: height`)
//!   plus the inline `58px` pagination footer and `102px` bottom clearance.
//! - **Zero idle redraws**: `window.request_animation_frame()` is called ONLY
//!   while source weight/color, segmented tab slide/color, or button scale/color
//!   animations are running.
//! - **GPUI Role note**: uses `Role::Region`, `Role::Group`, and `Role::Button`
//!   verified across this repository rather than unverified enum variants.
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
    FocusHandle, FontWeight, GlobalElementId, Hitbox, InspectorElementId, InteractiveElement,
    Interactivity, IntoElement, ItemSize, KeyDownEvent, LayoutId, MouseButton, Overflow,
    ParentElement, Pixels, Point, Render, Role, ScrollDelta, ScrollWheelEvent, SharedString,
    StatefulInteractiveElement, Styled, UniformListScrollHandle, WeakEntity, Window, canvas, div,
    point, prelude::FluentBuilder, px, relative, rgb, rgba, size,
};
use meliora_ui_core::glass::{self, Material};

use crate::ui::components::{
    icons::{
        LISTENFREE_CHEVRON_LEFT, LISTENFREE_HEART, LISTENFREE_HEART_FILLED, LISTENFREE_MUSIC,
        LISTENFREE_PLAY, LISTENFREE_REPEAT, icon,
    },
    tooltip::build_tooltip,
};

const LISTENFREE_PLAY_NEXT: &str = "!bundled:icons/listenfree-playNext.svg";

pub use self::layout::{
    CARD_COVER_RADIUS, CARD_COVER_SIZE, CARD_RADIUS, CATEGORIES_HEIGHT, FOOTER_HEIGHT,
    LIST_BOTTOM_MARGIN, MODE_TAB_CELL_HEIGHT, MODE_TAB_CELL_WIDTH, MODE_TAB_OUTER_PADDING,
    MODE_TAB_RADIUS, PROGRAM_CELL_HEIGHT, RadioPageLayout, RadioPalette, RadioProgramRowMetrics,
    RadioRect, SOURCES_HEIGHT, SOURCES_RADIUS, STATION_CELL_HEIGHT, STATION_COLUMN_BREAKPOINT,
};
pub use self::model::{
    PROVIDERS, RadioArtworkToken, RadioCapabilities, RadioCategory, RadioControlKey, RadioEvent,
    RadioItemId, RadioItemKind, RadioListKey, RadioLocale, RadioMode, RadioModel, RadioMotion,
    RadioMotionStyle, RadioNavigationState, RadioPodcastHeader, RadioProvider, RadioRow,
    RadioSnapshot, RadioTheme, RadioViewport,
};

/// Domain of the requested cover artwork so hosts can choose decode tiers/policies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RadioArtworkScope {
    StationCard,
    PodcastCard,
    ProgramRow,
}

/// Read-only borrowed artwork request passed to the host renderer for each visible cover.
pub struct RadioArtworkRequest<'a> {
    pub scope: RadioArtworkScope,
    pub item_id: &'a RadioItemId,
    pub resource_key: &'a str,
    pub element_key: &'a str,
    pub visual_size: f32,
    pub corner_radius: f32,
    pub source_pixel_size: u32,
}

/// Host callback returning the authorized cover element, or `None` to keep the
/// bare `#8597a5` + `LISTENFREE_MUSIC` placeholder visible.
pub type RadioArtworkRenderer =
    Rc<dyn Fn(RadioArtworkRequest<'_>, &mut Window, &mut App) -> Option<AnyElement> + 'static>;

/// Event callback cloned out of the entity before invocation so hosts may
/// safely call `sync_snapshot` without re-entrant borrow panics.
pub type RadioEventHandler = Rc<dyn Fn(RadioEvent, &mut Window, &mut App) + 'static>;

struct RadioBridge {
    model: RadioModel,
    applied_scroll_rev: u64,
    categories_content_width: f32,
}

impl RadioBridge {
    fn new(snapshot: Arc<RadioSnapshot>) -> Self {
        let model = RadioModel::new(snapshot);
        let applied_scroll_rev = model.scroll_revision();
        Self {
            model,
            applied_scroll_rev,
            categories_content_width: 0.0,
        }
    }
}

/// Controlled GPUI view for ListenFree's original `RadioPage.qml`.
pub struct ListenFreeRadio {
    id: ElementId,
    focus_handle: FocusHandle,
    bridge: Rc<RefCell<RadioBridge>>,
    scroll_handle: UniformListScrollHandle,
    artwork_renderer: Option<RadioArtworkRenderer>,
    on_event: Option<RadioEventHandler>,
    origin_instant: Instant,
}

impl ListenFreeRadio {
    pub fn new(snapshot: Arc<RadioSnapshot>, cx: &mut Context<Self>) -> Self {
        Self {
            id: ElementId::Name(SharedString::from("listenfree-radio-page")),
            focus_handle: cx.focus_handle(),
            bridge: Rc::new(RefCell::new(RadioBridge::new(snapshot))),
            scroll_handle: UniformListScrollHandle::new(),
            artwork_renderer: None,
            on_event: None,
            origin_instant: Instant::now(),
        }
    }

    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus_handle
    }

    pub fn scroll_handle(&self) -> UniformListScrollHandle {
        self.scroll_handle.clone()
    }

    pub fn set_on_event(&mut self, handler: RadioEventHandler) {
        self.on_event = Some(handler);
    }

    pub fn set_artwork_renderer(
        &mut self,
        renderer: Option<RadioArtworkRenderer>,
        cx: &mut Context<Self>,
    ) {
        self.artwork_renderer = renderer;
        cx.notify();
    }

    pub fn snapshot(&self) -> Arc<RadioSnapshot> {
        self.bridge.borrow().model.snapshot().clone()
    }

    pub fn sync_snapshot(&mut self, next: Arc<RadioSnapshot>, cx: &mut Context<Self>) {
        let now_ms = self.now_ms();
        let (reset, target_y) = {
            let mut bridge = self.bridge.borrow_mut();
            let r = bridge.model.sync_snapshot(next, now_ms);
            let y = bridge.model.scroll_y();
            (r, y)
        };
        if reset {
            self.scroll_handle
                .0
                .borrow()
                .base_handle
                .set_offset(point(px(0.0), px(-target_y)));
            let mut bridge = self.bridge.borrow_mut();
            bridge.applied_scroll_rev = bridge.model.scroll_revision();
        }
        cx.notify();
    }

    /// Host bridge forwarding search-bar text changes into normalized `FilterChanged` events.
    /// `300ms` debounce stays in the host controller per `RadioPage.qml:30` / #107.
    pub fn request_filter_change(
        &self,
        raw_filter: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let maybe = (|| {
            let b = self.bridge.borrow();
            let generation = b.model.snapshot().generation;
            let ev = b.model.resolve_filter_changed(raw_filter, generation)?;
            Some((self.on_event.clone()?, ev))
        })();
        if let Some((handler, event)) = maybe {
            handler(event, window, cx);
            true
        } else {
            false
        }
    }

    pub fn save_navigation_state(&self) -> RadioNavigationState {
        let raw_y: f32 = (-self.scroll_handle.0.borrow().base_handle.offset().y).into();
        let mut bridge = self.bridge.borrow_mut();
        bridge.model.set_scroll_y(raw_y);
        bridge.model.save_navigation_state()
    }

    pub fn restore_navigation_state(
        &mut self,
        saved: &RadioNavigationState,
        cx: &mut Context<Self>,
    ) -> bool {
        let (accepted, target_y) = {
            let mut bridge = self.bridge.borrow_mut();
            let ok = bridge.model.restore_navigation_state(saved);
            let y = bridge.model.scroll_y();
            (ok, y)
        };
        if accepted {
            self.scroll_handle
                .0
                .borrow()
                .base_handle
                .set_offset(point(px(0.0), px(-target_y)));
            cx.notify();
        }
        accepted
    }

    pub fn restore_persisted_scroll(
        &mut self,
        saved: &RadioNavigationState,
        cx: &mut Context<Self>,
    ) -> bool {
        let (accepted, target_y) = {
            let mut bridge = self.bridge.borrow_mut();
            let ok = bridge.model.queue_persisted_scroll_restore(saved);
            let y = bridge.model.scroll_y();
            (ok, y)
        };
        if accepted {
            self.scroll_handle
                .0
                .borrow()
                .base_handle
                .set_offset(point(px(0.0), px(-target_y)));
            cx.notify();
        }
        accepted
    }

    fn now_ms(&self) -> f64 {
        self.origin_instant.elapsed().as_secs_f64() * 1000.0
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let mods = &ev.keystroke.modifiers;
        if mods.control || mods.alt || mods.platform {
            return;
        }
        let generation = self.bridge.borrow().model.snapshot().generation;
        match ev.keystroke.key.as_str() {
            "escape" => {
                let maybe_ev = self.bridge.borrow().model.resolve_podcast_closed(generation);
                if let (Some(handler), Some(event)) = (self.on_event.clone(), maybe_ev) {
                    cx.stop_propagation();
                    handler(event, window, cx);
                }
            }
            "down" => {
                if self.bridge.borrow_mut().model.resolve_row_move(1).is_some() {
                    cx.stop_propagation();
                    cx.notify();
                }
            }
            "up" => {
                if self
                    .bridge
                    .borrow_mut()
                    .model
                    .resolve_row_move(-1)
                    .is_some()
                {
                    cx.stop_propagation();
                    cx.notify();
                }
            }
            "enter" | "space" => {
                let maybe_ev = self
                    .bridge
                    .borrow()
                    .model
                    .resolve_selected_activation(generation);
                if let (Some(handler), Some(event)) = (self.on_event.clone(), maybe_ev) {
                    cx.stop_propagation();
                    handler(event, window, cx);
                }
            }
            _ => {}
        }
    }

    fn render_sources_bar(
        &self,
        snapshot: &RadioSnapshot,
        palette: RadioPalette,
        pl: &RadioPageLayout,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let copy = snapshot.locale.copy();
        let dark = palette.canvas_dark;
        let active_border = if dark {
            rgba(0xffffff_58)
        } else {
            rgba(0xffffff_cc)
        };
        let hover_tint = glass::pill_hover_tint(dark, false);
        let weights = self.bridge.borrow().model.slot_weights();
        let slot_rects = layout::compute_source_slot_rects(pl.sources.width, weights);
        let generation = snapshot.generation;
        let allow_switch = snapshot.capabilities.allow_provider_select;
        let entity = cx.entity().downgrade();
        let inner_pad = (layout::SOURCES_INNER_MARGIN - 1.0).max(0.0);

        let mut row = div()
            .absolute()
            .left(px(inner_pad))
            .top(px(inner_pad))
            .w(px((pl.sources.width - layout::SOURCES_INNER_MARGIN * 2.0).max(0.0)))
            .h(px(layout::SOURCE_SLOT_HEIGHT))
            .flex()
            .flex_row();

        for (idx, &provider) in PROVIDERS.iter().enumerate() {
            let selected = snapshot.provider == provider;
            let rect = slot_rects[idx];
            let title_rgb = if selected {
                if dark { 0xFF_FF_FF } else { 0x1D_22_26 }
            } else {
                palette.canvas_text_rgb
            };
            let desc_rgb = palette.canvas_secondary_rgb;
            let text_w = layout::source_text_width(rect.width);
            let ent_hover = entity.clone();
            let ent_down = entity.clone();
            let ent_up = entity.clone();
            let ent_up_out = entity.clone();
            let ent_click = entity.clone();

            let slot = div()
                .id(ElementId::Name(SharedString::from(format!(
                    "lf-radio-source-{idx}"
                ))))
                .role(Role::Button)
                .relative()
                .flex_shrink_0()
                .w(px(rect.width))
                .h(px(rect.height))
                .rounded(px(layout::SOURCE_SLOT_RADIUS))
                .when(selected, |d| {
                    d.bg(glass::pill_tint(dark, true))
                        .border_1()
                        .border_color(active_border)
                        .shadow_sm()
                })
                .overflow_hidden()
                .when(allow_switch, |d| {
                    d.cursor_pointer().when(!selected, |d| {
                        d.hover(move |h| h.bg(hover_tint))
                    })
                })
                .when(!allow_switch, |d| d.cursor_default())
                .on_hover(move |hovered, _, cx| {
                    let _ = ent_hover.update(cx, |this, cx| {
                        if this.bridge.borrow_mut().model.set_slot_hovered(
                            provider,
                            *hovered,
                            this.now_ms(),
                        ) {
                            cx.notify();
                        }
                    });
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let _ = ent_down.update(cx, |this, cx| {
                        if this.bridge.borrow_mut().model.set_slot_pressed(
                            provider,
                            true,
                            this.now_ms(),
                        ) {
                            cx.notify();
                        }
                    });
                })
                .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                    let _ = ent_up.update(cx, |this, cx| {
                        if this.bridge.borrow_mut().model.set_slot_pressed(
                            provider,
                            false,
                            this.now_ms(),
                        ) {
                            cx.notify();
                        }
                    });
                })
                .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                    let _ = ent_up_out.update(cx, |this, cx| {
                        if this.bridge.borrow_mut().model.set_slot_pressed(
                            provider,
                            false,
                            this.now_ms(),
                        ) {
                            cx.notify();
                        }
                    });
                })
                .on_click(move |_, window, cx| {
                    let Ok(Some((handler, event))) = ent_click.update(cx, |this, _| {
                        let ev = this
                            .bridge
                            .borrow()
                            .model
                            .resolve_provider_selected(provider, generation)?;
                        Some((this.on_event.clone()?, ev))
                    }) else {
                        return;
                    };
                    handler(event, window, cx);
                })
                .child(
                    div()
                        .absolute()
                        .left(px(layout::SOURCE_SLOT_TEXT_X))
                        .top_0()
                        .bottom_0()
                        .w(px(text_w))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(layout::SOURCE_SLOT_TEXT_SPACING))
                        .child(
                            div()
                                .w_full()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(layout::SOURCE_TITLE_FONT_SIZE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(title_rgb))
                                .child(copy.provider_names[idx]),
                        )
                        .child(
                            div()
                                .w_full()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(layout::SOURCE_DESC_FONT_SIZE))
                                .text_color(rgb(desc_rgb))
                                .child(copy.provider_descriptions[idx]),
                        ),
                );
            row = row.child(slot);
        }

        div()
            .id("lf-radio-sources")
            .role(Role::Group)
            .flex_shrink_0()
            .relative()
            .w(px(pl.sources.width))
            .h(px(layout::SOURCES_HEIGHT))
            .rounded(px(layout::SOURCES_RADIUS))
            .overflow_hidden()
            .backdrop_filter(Material::GlassPill.filters())
            .bg(glass::pill_tint(dark, false))
            .border_1()
            .border_color(glass::rim_border(dark))
            .shadow(vec![glass::pill_shadow(dark)])
            .child(row)
            .into_any_element()
    }

    fn render_filters_bar(
        &self,
        snapshot: &RadioSnapshot,
        palette: RadioPalette,
        pl: &RadioPageLayout,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let copy = snapshot.locale.copy();
        let generation = snapshot.generation;
        let entity = cx.entity().downgrade();
        let (is_programs, mode_tabs_visible, effective_mode, header_title) = {
            let b = self.bridge.borrow();
            (
                b.model.is_programs(),
                b.model.mode_tabs_visible(),
                b.model.effective_mode(),
                b.model.header_title(),
            )
        };

        let mut left = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(layout::FILTERS_ROW_SPACING))
            .min_w(px(0.0));

        if is_programs {
            let can_close = snapshot.capabilities.allow_podcast_close;
            let ent_close = entity.clone();
            let back_btn = self.render_ui_button(
                "lf-radio-podcast-back",
                RadioControlKey::PodcastBack,
                "",
                Some(LISTENFREE_CHEVRON_LEFT),
                Some(copy.back_tooltip),
                true,
                false,
                can_close,
                layout::BACK_BUTTON_SIZE,
                layout::BACK_BUTTON_RADIUS,
                true,
                palette.canvas_text_rgb,
                palette,
                false,
                cx,
                move |window, cx| {
                    let Ok(Some((handler, event))) = ent_close.update(cx, |this, _| {
                        let ev = this.bridge.borrow().model.resolve_podcast_closed(generation)?;
                        Some((this.on_event.clone()?, ev))
                    }) else {
                        return;
                    };
                    handler(event, window, cx);
                },
            );
            left = left.child(back_btn);
        }

        left = left.child(
            div()
                .max_w(px(pl.title_max_width))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(layout::TITLE_FONT_SIZE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.canvas_text_rgb))
                .child(header_title),
        );

        if mode_tabs_visible {
            left = left.child(self.render_mode_segmented_bar(
                snapshot,
                effective_mode,
                palette,
                cx,
            ));
        }

        let can_fav = snapshot.capabilities.allow_favorites_toggle;
        let ent_fav = entity.clone();
        let fav_btn = self.render_ui_button(
            "lf-radio-favorites-toggle",
            RadioControlKey::FavoritesToggle,
            copy.favorites_button,
            Some(LISTENFREE_HEART),
            None,
            false,
            snapshot.favorites_only,
            can_fav,
            layout::FAVORITES_BUTTON_HEIGHT,
            layout::FAVORITES_BUTTON_RADIUS,
            true,
            palette.canvas_text_rgb,
            palette,
            false,
            cx,
            move |window, cx| {
                let Ok(Some((handler, event))) = ent_fav.update(cx, |this, _| {
                    let ev = this.bridge.borrow().model.resolve_favorites_toggled(generation)?;
                    Some((this.on_event.clone()?, ev))
                }) else {
                    return;
                };
                handler(event, window, cx);
            },
        );

        let can_refresh = snapshot.capabilities.allow_refresh;
        let ent_refresh = entity;
        let refresh_btn = self.render_ui_button(
            "lf-radio-refresh",
            RadioControlKey::RefreshButton,
            "",
            Some(LISTENFREE_REPEAT),
            Some(copy.refresh_tooltip),
            true,
            false,
            can_refresh,
            layout::REFRESH_BUTTON_SIZE,
            layout::REFRESH_BUTTON_RADIUS,
            true,
            palette.canvas_text_rgb,
            palette,
            false,
            cx,
            move |window, cx| {
                let Ok(Some((handler, event))) = ent_refresh.update(cx, |this, _| {
                    let ev = this.bridge.borrow().model.resolve_refresh(generation)?;
                    Some((this.on_event.clone()?, ev))
                }) else {
                    return;
                };
                handler(event, window, cx);
            },
        );

        let right = div()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(layout::FILTERS_ROW_SPACING))
            .child(fav_btn)
            .child(refresh_btn);

        div()
            .id("lf-radio-filters")
            .flex_shrink_0()
            .w(px(pl.filters.width))
            .h(px(layout::FILTERS_HEIGHT))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(left)
            .child(right)
            .into_any_element()
    }

    fn render_mode_segmented_bar(
        &self,
        snapshot: &RadioSnapshot,
        effective_mode: RadioMode,
        palette: RadioPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let copy = snapshot.locale.copy();
        let dark = palette.canvas_dark;
        let active_border = if dark {
            rgba(0xffffff_58)
        } else {
            rgba(0xffffff_cc)
        };
        let hover_tint = glass::pill_hover_tint(dark, false);
        let generation = snapshot.generation;
        let allow_mode = snapshot.capabilities.allow_mode_select;
        let (indicator_x, hovered_tab) = {
            let b = self.bridge.borrow();
            (
                b.model.mode_tab_indicator_x(),
                b.model.hovered_mode_tab(),
            )
        };
        let entity = cx.entity().downgrade();
        let inner_pad = (layout::MODE_TAB_OUTER_PADDING - 1.0).max(0.0);

        let mut cells = div()
            .absolute()
            .left(px(inner_pad))
            .top(px(inner_pad))
            .flex()
            .flex_row();

        for (idx, mode) in [RadioMode::Broadcast, RadioMode::Podcast]
            .into_iter()
            .enumerate()
        {
            let selected = mode == effective_mode;
            let hovered = hovered_tab == Some(mode) && !selected;
            let fg_rgb = if selected {
                if dark { 0xFF_FF_FF } else { 0x1D_22_26 }
            } else {
                palette.canvas_secondary_rgb
            };
            let weight = if selected {
                FontWeight::BOLD
            } else {
                FontWeight::MEDIUM
            };
            let ent_hover = entity.clone();
            let ent_click = entity.clone();

            cells = cells.child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "lf-radio-mode-tab-{idx}"
                    ))))
                    .role(Role::Button)
                    .w(px(layout::MODE_TAB_CELL_WIDTH))
                    .h(px(layout::MODE_TAB_CELL_HEIGHT))
                    .rounded(px(layout::MODE_TAB_CELL_RADIUS))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(hovered, |d| d.bg(hover_tint))
                    .when(allow_mode, |d| d.cursor_pointer())
                    .when(!allow_mode, |d| d.cursor_default())
                    .on_hover(move |yes, _, cx| {
                        let _ = ent_hover.update(cx, |this, cx| {
                            if this.bridge.borrow_mut().model.set_mode_tab_hovered(mode, *yes) {
                                cx.notify();
                            }
                        });
                    })
                    .on_click(move |_, window, cx| {
                        let Ok(Some((handler, event))) = ent_click.update(cx, |this, _| {
                            let ev = this
                                .bridge
                                .borrow()
                                .model
                                .resolve_mode_selected(mode, generation)?;
                            Some((this.on_event.clone()?, ev))
                        }) else {
                            return;
                        };
                        handler(event, window, cx);
                    })
                    .child(
                        div()
                            .max_w(px(layout::MODE_TAB_CELL_WIDTH - layout::MODE_TAB_TEXT_INSET))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(layout::MODE_TAB_FONT_SIZE))
                            .font_weight(weight)
                            .text_color(rgb(fg_rgb))
                            .child(copy.mode_tabs[idx]),
                    ),
            );
        }

        div()
            .id("lf-radio-mode-tabs")
            .role(Role::Group)
            .flex_shrink_0()
            .relative()
            .w(px(layout::MODE_TAB_TOTAL_WIDTH))
            .h(px(layout::MODE_TAB_TOTAL_HEIGHT))
            .rounded(px(layout::MODE_TAB_RADIUS))
            .overflow_hidden()
            .backdrop_filter(Material::GlassPill.filters())
            .bg(glass::pill_tint(dark, false))
            .border_1()
            .border_color(glass::rim_border(dark))
            .shadow(vec![glass::pill_shadow(dark)])
            .child(
                div()
                    .absolute()
                    .left(px(inner_pad + indicator_x))
                    .top(px(inner_pad))
                    .w(px(layout::MODE_TAB_CELL_WIDTH))
                    .h(px(layout::MODE_TAB_CELL_HEIGHT))
                    .rounded(px(layout::MODE_TAB_CELL_RADIUS))
                    .bg(glass::pill_tint(dark, true))
                    .border_1()
                    .border_color(active_border)
                    .shadow_sm(),
            )
            .child(cells)
            .into_any_element()
    }

    fn render_categories_strip(
        &self,
        snapshot: &RadioSnapshot,
        palette: RadioPalette,
        pl: &RadioPageLayout,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let categories = {
            let b = self.bridge.borrow();
            b.model.effective_categories().to_vec()
        };
        if categories.is_empty() {
            return None;
        }
        let generation = snapshot.generation;
        let can_select = snapshot.capabilities.allow_category_select;
        let categories_w = pl.categories.width;
        let measured_cw = self.bridge.borrow().categories_content_width;
        let scroll_x = if measured_cw > 0.0 {
            self.bridge
                .borrow()
                .model
                .categories_scroll_x()
                .clamp(0.0, (measured_cw - categories_w).max(0.0))
        } else {
            self.bridge.borrow().model.categories_scroll_x()
        };
        let entity = cx.entity().downgrade();
        let bridge_probe = self.bridge.clone();

        let probe = div().absolute().inset_0().child(
            canvas(
                |b, _, _| f32::from(b.size.width),
                move |_, w, _, _| {
                    bridge_probe.borrow_mut().categories_content_width = w;
                },
            )
            .size_full(),
        );

        let mut row = div()
            .id("lf-radio-categories-row")
            .relative()
            .flex_shrink_0()
            .h(px(layout::CATEGORIES_HEIGHT))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(layout::CATEGORY_PILL_SPACING))
            .ml(px(-scroll_x))
            .child(probe);

        let dark = palette.canvas_dark;
        let active_border = if dark {
            rgba(0xffffff_58)
        } else {
            rgba(0xffffff_cc)
        };
        for (idx, cat) in categories.iter().enumerate() {
            let selected = self
                .bridge
                .borrow()
                .model
                .is_category_selected(&cat.id);
            let fg_rgb = if selected {
                if dark { 0xFF_FF_FF } else { 0x1D_22_26 }
            } else {
                palette.canvas_text_rgb
            };
            let cat_id = cat.id.clone();
            let ent_click = entity.clone();
            let ent_hover = entity.clone();
            let ent_down = entity.clone();
            let ent_up = entity.clone();
            let ent_up_out = entity.clone();
            let ctrl_key = RadioControlKey::CategoryPill(idx);
            let scale = self.bridge.borrow().model.control_scale(ctrl_key);
            let h = layout::CATEGORY_PILL_HEIGHT * scale;
            let py_off = (layout::CATEGORY_PILL_HEIGHT - h) * 0.5;

            row = row.child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "lf-radio-category-{idx}"
                    ))))
                    .role(Role::Button)
                    .flex_shrink_0()
                    .mt(px(py_off))
                    .h(px(h))
                    .min_w(px(layout::CATEGORY_PILL_MIN_WIDTH))
                    .px(px(layout::CATEGORY_PILL_TEXT_PAD * 0.5))
                    .rounded(px(layout::CATEGORY_PILL_RADIUS * scale))
                    .overflow_hidden()
                    .backdrop_filter(Material::GlassControl.filters())
                    .bg(glass::pill_tint(dark, selected))
                    .border_1()
                    .border_color(if selected {
                        active_border
                    } else {
                        glass::rim_border(dark)
                    })
                    .when(selected, |d| d.shadow_sm())
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(can_select, |d| {
                        d.cursor_pointer()
                            .hover(move |h| h.bg(glass::pill_hover_tint(dark, selected)))
                    })
                    .when(!can_select, |d| d.cursor_default())
                    .on_hover(move |yes, _, cx| {
                        let _ = ent_hover.update(cx, |this, cx| {
                            if this.bridge.borrow_mut().model.set_control_state(
                                ctrl_key,
                                Some(*yes),
                                None,
                                selected,
                                this.now_ms(),
                            ) {
                                cx.notify();
                            }
                        });
                    })
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        let _ = ent_down.update(cx, |this, cx| {
                            if this.bridge.borrow_mut().model.set_control_state(
                                ctrl_key,
                                None,
                                Some(true),
                                selected,
                                this.now_ms(),
                            ) {
                                cx.notify();
                            }
                        });
                    })
                    .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                        let _ = ent_up.update(cx, |this, cx| {
                            if this.bridge.borrow_mut().model.set_control_state(
                                ctrl_key,
                                None,
                                Some(false),
                                selected,
                                this.now_ms(),
                            ) {
                                cx.notify();
                            }
                        });
                    })
                    .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                        let _ = ent_up_out.update(cx, |this, cx| {
                            if this.bridge.borrow_mut().model.set_control_state(
                                ctrl_key,
                                None,
                                Some(false),
                                selected,
                                this.now_ms(),
                            ) {
                                cx.notify();
                            }
                        });
                    })
                    .on_click(move |_, window, cx| {
                        let Ok(Some((handler, event))) = ent_click.update(cx, |this, _| {
                            let ev = this
                                .bridge
                                .borrow()
                                .model
                                .resolve_category_selected(&cat_id, generation)?;
                            Some((this.on_event.clone()?, ev))
                        }) else {
                            return;
                        };
                        handler(event, window, cx);
                    })
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(layout::CATEGORY_PILL_FONT_SIZE))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(fg_rgb))
                            .child(model::sanitize_single_line_text(&cat.name)),
                    ),
            );
        }

        Some(
            div()
                .id("lf-radio-categories")
                .flex_shrink_0()
                .relative()
                .w(px(pl.categories.width))
                .h(px(layout::CATEGORIES_HEIGHT))
                .overflow_hidden()
                .flex()
                .flex_row()
                .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, window, cx| {
                    let (px_x, px_y, line_x, line_y) = wheel_deltas(ev);
                    let consumed = {
                        let mut b = this.bridge.borrow_mut();
                        let cw = b.categories_content_width;
                        b.model
                            .apply_categories_wheel(px_x, px_y, line_x, line_y, cw)
                    };
                    if consumed {
                        window.prevent_default();
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .child(row)
                .into_any_element(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_ui_button<F>(
        &self,
        dom_id: impl Into<SharedString>,
        ctrl_key: RadioControlKey,
        label: &'static str,
        icon_path: Option<&'static str>,
        tooltip: Option<&'static str>,
        compact: bool,
        selected: bool,
        enabled: bool,
        height: f32,
        radius: f32,
        show_border: bool,
        fg_rgb: u32,
        palette: RadioPalette,
        disabled_fade_40: bool,
        cx: &mut Context<Self>,
        on_click_cb: F,
    ) -> AnyElement
    where
        F: Fn(&mut Window, &mut App) + 'static,
    {
        let (scale, bg_rgba) = {
            let b = self.bridge.borrow();
            (
                b.model.control_scale(ctrl_key),
                b.model.control_bg(ctrl_key, selected),
            )
        };
        let entity = cx.entity().downgrade();
        let ent_h = entity.clone();
        let ent_d = entity.clone();
        let ent_u = entity.clone();
        let ent_uo = entity;

        let icon_size = if compact {
            layout::UI_BTN_COMPACT_ICON
        } else {
            layout::UI_BTN_REGULAR_ICON
        };
        let eff_h = height * scale;
        let v_pad = (height - eff_h) * 0.5;

        let mut btn = div()
            .id(ElementId::Name(dom_id.into()))
            .role(Role::Button)
            .flex_shrink_0()
            .mt(px(v_pad))
            .h(px(eff_h))
            .rounded(px(radius * scale))
            .bg(rgba(bg_rgba))
            .when(show_border, |d| {
                d.border_1().border_color(rgba(palette.action_border_rgba))
            })
            .when(compact, |d| d.w(px(layout::UI_BTN_COMPACT_SIZE * scale)))
            .when(!compact, |d| {
                d.min_w(px(layout::FAVORITES_BUTTON_MIN_WIDTH))
                    .px(px(if icon_path.is_some() { 12.0 } else { 14.0 }))
            })
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(layout::UI_BTN_ICON_GAP))
            .when(!enabled && disabled_fade_40, |d| {
                d.opacity(layout::FOOTER_DISABLED_OPACITY)
            })
            .when(!enabled && !disabled_fade_40, |d| {
                d.opacity(layout::ROUND_BTN_DISABLED_OPACITY)
            })
            .when(enabled, |d| d.cursor_pointer())
            .when(!enabled, |d| d.cursor_default())
            .when_some(tooltip, |d, t| d.tooltip(build_tooltip(t)))
            .on_hover(move |yes, _, cx| {
                let _ = ent_h.update(cx, |this, cx| {
                    if this.bridge.borrow_mut().model.set_control_state(
                        ctrl_key,
                        Some(*yes),
                        None,
                        selected,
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
                let _ = ent_d.update(cx, |this, cx| {
                    if this.bridge.borrow_mut().model.set_control_state(
                        ctrl_key,
                        None,
                        Some(true),
                        selected,
                        this.now_ms(),
                    ) {
                        cx.notify();
                    }
                });
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                let _ = ent_u.update(cx, |this, cx| {
                    if this.bridge.borrow_mut().model.set_control_state(
                        ctrl_key,
                        None,
                        Some(false),
                        selected,
                        this.now_ms(),
                    ) {
                        cx.notify();
                    }
                });
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                let _ = ent_uo.update(cx, |this, cx| {
                    if this.bridge.borrow_mut().model.set_control_state(
                        ctrl_key,
                        None,
                        Some(false),
                        selected,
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
                on_click_cb(window, cx);
            });

        if let Some(glyph) = icon_path {
            btn = btn.child(icon(glyph).size(px(icon_size)).text_color(rgb(fg_rgb)));
        }
        if !label.is_empty() {
            btn = btn.child(
                div()
                    .whitespace_nowrap()
                    .text_size(px(layout::UI_BTN_FONT_SIZE))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(fg_rgb))
                    .child(label),
            );
        }
        btn.into_any_element()
    }
}

impl Render for ListenFreeRadio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now_ms = self.now_ms();
        let (snapshot, palette, pl, status_text, empty_text, still_animating) = {
            let mut bridge = self.bridge.borrow_mut();
            let animating = bridge.model.advance_animations(now_ms);
            let snap = bridge.model.snapshot().clone();
            let pal = bridge.model.palette();
            let layout = bridge.model.page_layout();
            let status = bridge.model.status_text();
            let empty = bridge.model.empty_state_text();
            (snap, pal, layout, status, empty, animating)
        };

        // Zero idle redraws: schedule animation frame only while transitioning.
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
                |b, _, _| (f32::from(b.size.width), f32::from(b.size.height)),
                move |_, (w, h), _, cx| {
                    let resized = bridge_probe.borrow_mut().model.set_viewport_size(w, h);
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

        let sources_bar = self.render_sources_bar(&snapshot, palette, &pl, cx);
        let filters_bar = self.render_filters_bar(&snapshot, palette, &pl, cx);
        let categories_bar = self.render_categories_strip(&snapshot, palette, &pl, cx);

        let status_line = div()
            .id("lf-radio-status")
            .flex_shrink_0()
            .ml(px(layout::STATUS_X - layout::PAGE_MARGIN_X))
            .w(px(pl.status.width))
            .h(px(layout::STATUS_HEIGHT))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(px(layout::STATUS_FONT_SIZE))
            .text_color(rgb(palette.canvas_secondary_rgb))
            .child(status_text);

        let virtual_grid = RadioVirtualGrid::new(
            ElementId::Name(SharedString::from("lf-radio-list")),
            self.bridge.clone(),
            self.scroll_handle.clone(),
            self.artwork_renderer.clone(),
            self.on_event.clone(),
            dpr,
            cx.entity().downgrade(),
        );

        let mut list_container = div()
            .relative()
            .w(px(pl.list.width))
            .flex_1()
            .min_h(px(0.0))
            .overflow_hidden()
            .child(virtual_grid);

        if let Some(msg) = empty_text {
            list_container = list_container.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_size(px(layout::EMPTY_STATE_FONT_SIZE))
                            .text_color(rgb(palette.canvas_secondary_rgb))
                            .child(msg),
                    ),
            );
        }

        let mut content = div()
            .w_full()
            .h_full()
            .pl(px(layout::PAGE_MARGIN_X))
            .pr(px(layout::PAGE_MARGIN_X))
            .pt(px(layout::SOURCES_Y))
            .flex()
            .flex_col()
            .child(sources_bar)
            .child(div().flex_shrink_0().h(px(layout::FILTERS_GAP_TOP)))
            .child(filters_bar)
            .child(div().flex_shrink_0().h(px(layout::CATEGORIES_GAP_TOP)));

        if let Some(cats) = categories_bar {
            content = content.child(cats);
        }

        content = content
            .child(div().flex_shrink_0().h(px(layout::STATUS_GAP_TOP)))
            .child(status_line)
            .child(div().flex_shrink_0().h(px(layout::LIST_GAP_TOP)))
            .child(list_container);

        let mut root = div()
            .id(self.id.clone())
            .role(Role::Region)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .relative()
            .overflow_hidden();
        root = match snapshot.viewport {
            Some(vp) => root
                .w(px(layout::finite_non_negative(vp.width)))
                .h(px(layout::finite_non_negative(vp.height))),
            None => root.w_full().h_full(),
        };

        root.child(probe).child(content).into_any_element()
    }
}

// ---------------------------------------------------------------------------
// Virtualized vertical grid (`RadioPage.qml:128-197`)
// ---------------------------------------------------------------------------

struct RadioVirtualGridFrameState {
    items: Vec<AnyElement>,
}

struct RadioVirtualGrid {
    interactivity: Interactivity,
    bridge: Rc<RefCell<RadioBridge>>,
    scroll_handle: UniformListScrollHandle,
    artwork_renderer: Option<RadioArtworkRenderer>,
    on_event: Option<RadioEventHandler>,
    dpr: f32,
    entity: WeakEntity<ListenFreeRadio>,
}

impl RadioVirtualGrid {
    #[allow(clippy::too_many_arguments)]
    fn new(
        id: ElementId,
        bridge: Rc<RefCell<RadioBridge>>,
        scroll_handle: UniformListScrollHandle,
        artwork_renderer: Option<RadioArtworkRenderer>,
        on_event: Option<RadioEventHandler>,
        dpr: f32,
        entity: WeakEntity<ListenFreeRadio>,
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
            on_event,
            dpr,
            entity,
        };
        this.track_scroll(&base_handle)
    }
}

impl IntoElement for RadioVirtualGrid {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl InteractiveElement for RadioVirtualGrid {
    fn interactivity(&mut self) -> &mut Interactivity {
        &mut self.interactivity
    }
}

impl StatefulInteractiveElement for RadioVirtualGrid {}

impl Element for RadioVirtualGrid {
    type RequestLayoutState = RadioVirtualGridFrameState;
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
                style.flex_grow = 1.0;
                style.flex_shrink = 1.0;
                window.request_layout(style, [], cx)
            },
        );
        (
            layout_id,
            RadioVirtualGridFrameState { items: Vec::new() },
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

        let list_w: f32 = bounds.size.width.into();
        let list_h: f32 = bounds.size.height.into();
        let (snapshot, palette, pl, is_programs, show_footer, total_h) = {
            let b = self.bridge.borrow();
            let snap = b.model.snapshot().clone();
            let pal = b.model.palette();
            let prog = b.model.is_programs();
            let cats_vis = b.model.categories_visible();
            let footer = b.model.footer_visible();
            let mut layout = layout::compute_page_layout(
                list_w + layout::SOURCES_WIDTH_INSET,
                list_h,
                cats_vis,
                prog,
            );
            layout.list = RadioRect::new(0.0, 0.0, list_w, list_h);
            layout.cache_buffer_px = list_h;
            let th = layout::total_scroll_height(
                snap.rows.len(),
                layout.columns,
                layout.cell_height,
                footer,
            );
            (snap, pal, layout, prog, footer, th)
        };
        let content_size = size(bounds.size.width, px(total_h));

        {
            let mut b = self.bridge.borrow_mut();
            let cur_rev = b.model.scroll_revision();
            let force_rev = cur_rev != b.applied_scroll_rev;
            if force_rev || b.model.has_pending_scroll_restore() {
                let raw_y: f32 = (-self.scroll_handle.0.borrow().base_handle.offset().y).into();
                let resolved_y = b.model.resolve_scroll_for_layout(&pl, raw_y);
                if force_rev {
                    b.applied_scroll_rev = cur_rev;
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
        let on_event = self.on_event.clone();
        let dpr = self.dpr;
        let entity = self.entity.clone();
        let item_count = snapshot.rows.len();
        let items_h = layout::items_content_height(item_count, pl.columns, pl.cell_height);

        self.interactivity.prepaint(
            id,
            inspector_id,
            bounds,
            content_size,
            window,
            cx,
            move |_, mut scroll_offset, hitbox, window, cx| {
                {
                    let mut st = scroll_handle.0.borrow_mut();
                    st.last_item_size = Some(ItemSize {
                        item: bounds.size,
                        contents: content_size,
                    });
                    st.y_flipped = false;
                }

                let raw_y: f32 = (-scroll_offset.y).into();
                let clamped_y = bridge_rc
                    .borrow_mut()
                    .model
                    .resolve_scroll_for_layout(&pl, raw_y);
                scroll_offset.y = px(-clamped_y);
                scroll_handle
                    .0
                    .borrow()
                    .base_handle
                    .set_offset(Point::new(scroll_offset.x, scroll_offset.y));

                let visible = layout::compute_visible_window(clamped_y, &pl, item_count, show_footer);
                let content_mask = ContentMask { bounds };

                window.with_content_mask(Some(content_mask), |window| {
                    for row in visible.prefetch_rows {
                        for idx in layout::row_item_range(row, item_count, pl.columns) {
                            let Some(cell) = layout::cell_rect(&pl, idx, item_count) else {
                                continue;
                            };
                            let item = &snapshot.rows[idx];
                            let (is_current, is_favorite, is_hovered, is_selected, fav_scale) = {
                                let b = bridge_rc.borrow();
                                let key = item.id.canonical_key();
                                (
                                    b.model.is_current_item(item),
                                    b.model.is_favorite(item),
                                    b.model.hovered_item_key() == Some(key.as_str()),
                                    b.model.selected_item_key() == Some(key.as_str()),
                                    b.model.favorite_btn_scale(&key),
                                )
                            };
                            let mut el = if is_programs {
                                let m = layout::compute_program_row_metrics(cell.width);
                                render_program_row(
                                    item,
                                    idx,
                                    m,
                                    &snapshot,
                                    palette,
                                    is_current,
                                    is_favorite,
                                    is_hovered,
                                    is_selected,
                                    dpr,
                                    artwork_renderer.clone(),
                                    entity.clone(),
                                )
                            } else {
                                render_station_card(
                                    item,
                                    idx,
                                    cell.width,
                                    cell.height,
                                    &snapshot,
                                    palette,
                                    is_current,
                                    is_favorite,
                                    is_hovered,
                                    fav_scale,
                                    dpr,
                                    artwork_renderer.clone(),
                                    entity.clone(),
                                )
                            };

                            let origin = point(
                                bounds.origin.x + px(cell.x),
                                bounds.origin.y + px(cell.y) + scroll_offset.y,
                            );
                            let avail = size(
                                AvailableSpace::Definite(px(cell.width)),
                                AvailableSpace::Definite(px(cell.height)),
                            );
                            el.layout_as_root(avail, window, cx);
                            el.prepaint_at(origin, window, cx);
                            frame_state.items.push(el);
                        }
                    }

                    if visible.footer_visible {
                        let mut footer_el = render_pagination_footer(
                            &snapshot,
                            palette,
                            pl.list.width,
                            on_event.clone(),
                            entity.clone(),
                        );
                        let origin = point(
                            bounds.origin.x,
                            bounds.origin.y + px(items_h) + scroll_offset.y,
                        );
                        let avail = size(
                            AvailableSpace::Definite(bounds.size.width),
                            AvailableSpace::Definite(px(layout::FOOTER_HEIGHT)),
                        );
                        footer_el.layout_as_root(avail, window, cx);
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
                for el in frame_state.items.iter_mut() {
                    el.paint(window, cx);
                }
            },
        )
    }
}

// ---------------------------------------------------------------------------
// Station / podcast card (`RadioPage.qml:160-185`)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn render_station_card(
    item: &RadioRow,
    index: usize,
    card_w: f32,
    card_h: f32,
    snapshot: &RadioSnapshot,
    palette: RadioPalette,
    is_current: bool,
    is_favorite: bool,
    is_hovered: bool,
    fav_scale: f32,
    dpr: f32,
    artwork_renderer: Option<RadioArtworkRenderer>,
    entity: WeakEntity<ListenFreeRadio>,
) -> AnyElement {
    let copy = snapshot.locale.copy();
    let generation = snapshot.generation;
    let ckey = item.id.canonical_key();
    let element_key = item.id.element_key(index);
    let is_podcast = item.id.kind == RadioItemKind::Podcast;
    let scope = if is_podcast {
        RadioArtworkScope::PodcastCard
    } else {
        RadioArtworkScope::StationCard
    };
    let can_activate = item.available
        && if is_podcast {
            snapshot.capabilities.allow_podcast_open
        } else {
            snapshot.capabilities.allow_station_activate
        };
    let can_favorite = snapshot.capabilities.allow_favorite;
    let source_px = item
        .artwork
        .as_ref()
        .and_then(|a| a.source_pixel_size)
        .map(|s| layout::resolve_source_pixel_size(s, dpr))
        .unwrap_or_else(|| {
            layout::resolve_source_pixel_size(layout::THUMBNAIL_SOURCE_PIXEL_SIZE, dpr)
        });

    let bg_rgba = palette.card_bg(is_current, is_hovered);
    let text_w = layout::card_text_width(card_w);
    let subtitle = item.station_subtitle(snapshot.locale);
    let meta = item.station_meta(is_current, snapshot.locale);
    let fav_icon = if is_favorite {
        LISTENFREE_HEART_FILLED
    } else {
        LISTENFREE_HEART
    };
    let fav_tip = if is_favorite {
        copy.unfavorite_tooltip
    } else {
        copy.favorite_tooltip
    };
    let fav_d = layout::CARD_FAVORITE_SIZE * fav_scale;
    let fav_top = (card_h - fav_d) * 0.5;
    let fav_right = layout::CARD_FAVORITE_RIGHT_MARGIN + (layout::CARD_FAVORITE_SIZE - fav_d) * 0.5;

    let key_hover = ckey.clone();
    let ent_hover = entity.clone();
    let id_click = item.id.clone();
    let ent_click = entity.clone();
    let key_fav_h = ckey.clone();
    let key_fav_d = ckey.clone();
    let key_fav_u = ckey.clone();
    let key_fav_uo = ckey;
    let ent_fav_h = entity.clone();
    let ent_fav_d = entity.clone();
    let ent_fav_u = entity.clone();
    let ent_fav_uo = entity.clone();
    let id_fav = item.id.clone();
    let ent_fav_click = entity;

    div()
        .id(ElementId::Name(SharedString::from(element_key.clone())))
        .role(Role::Button)
        .relative()
        .w(px(card_w))
        .h(px(card_h))
        .rounded(px(layout::CARD_RADIUS))
        .bg(rgba(bg_rgba))
        .when(can_activate, |d| d.cursor_pointer())
        .when(!item.available, |d| {
            d.opacity(layout::ROUND_BTN_DISABLED_OPACITY)
                .cursor_default()
        })
        .on_hover(move |yes, _, cx| {
            let _ = ent_hover.update(cx, |this, cx| {
                if this
                    .bridge
                    .borrow_mut()
                    .model
                    .set_hovered_item(key_hover.clone(), *yes)
                {
                    cx.notify();
                }
            });
        })
        .on_click(move |_, window, cx| {
            if !can_activate {
                return;
            }
            let Ok(Some((handler, event))) = ent_click.update(cx, |this, _| {
                let b = this.bridge.borrow();
                let ev = if is_podcast {
                    b.model.resolve_podcast_opened(&id_click, generation)?
                } else {
                    b.model.resolve_station_activated(&id_click, generation)?
                };
                Some((this.on_event.clone()?, ev))
            }) else {
                return;
            };
            handler(event, window, cx);
        })
        .child(
            div()
                .absolute()
                .left(px(layout::CARD_COVER_X))
                .top(px((card_h - layout::CARD_COVER_SIZE) * 0.5))
                .size(px(layout::CARD_COVER_SIZE))
                .rounded(px(layout::CARD_COVER_RADIUS))
                .bg(rgb(palette.placeholder_bg_rgb))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    icon(LISTENFREE_MUSIC)
                        .size(px(layout::placeholder_glyph_size(layout::CARD_COVER_SIZE)))
                        .text_color(rgba(palette.placeholder_glyph_rgba)),
                )
                .child(
                    div().absolute().inset_0().child(HostArtworkMount {
                        renderer: artwork_renderer,
                        scope,
                        item_id: item.id.clone(),
                        resource_key: item.active_artwork_key().map(str::to_owned),
                        element_key: element_key.clone(),
                        visual_size: layout::CARD_COVER_SIZE,
                        corner_radius: layout::CARD_COVER_RADIUS,
                        source_pixel_size: source_px,
                    }),
                ),
        )
        .child(
            div()
                .absolute()
                .left(px(layout::CARD_TEXT_X))
                .top_0()
                .bottom_0()
                .w(px(text_w))
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(layout::CARD_TEXT_SPACING))
                .child(
                    div()
                        .w_full()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(layout::CARD_TITLE_FONT_SIZE))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.canvas_text_rgb))
                        .child(model::sanitize_single_line_text(&item.title)),
                )
                .child(
                    div()
                        .w_full()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(layout::CARD_SUBTITLE_FONT_SIZE))
                        .text_color(rgb(palette.canvas_secondary_rgb))
                        .child(subtitle),
                )
                .child(
                    div()
                        .w_full()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(layout::CARD_META_FONT_SIZE))
                        .text_color(rgb(palette.canvas_secondary_rgb))
                        .child(meta),
                ),
        )
        .child(
            div()
                .id(ElementId::Name(SharedString::from(format!(
                    "{element_key}-fav"
                ))))
                .role(Role::Button)
                .absolute()
                .right(px(fav_right))
                .top(px(fav_top))
                .size(px(fav_d))
                .rounded(px(fav_d * 0.5))
                .bg(rgba(palette.round_btn_surface_rgba))
                .border_1()
                .border_color(rgba(palette.round_btn_border_rgba))
                .flex()
                .items_center()
                .justify_center()
                .when(can_favorite, |d| {
                    d.cursor_pointer()
                        .hover(|h| h.bg(rgba(palette.action_hover_rgba)))
                })
                .when(!can_favorite, |d| {
                    d.opacity(layout::ROUND_BTN_DISABLED_OPACITY)
                        .cursor_default()
                })
                .tooltip(build_tooltip(fav_tip))
                .on_hover(move |yes, _, cx| {
                    let _ = ent_fav_h.update(cx, |this, cx| {
                        if this.bridge.borrow_mut().model.set_favorite_btn_state(
                            key_fav_h.clone(),
                            Some(*yes),
                            None,
                            this.now_ms(),
                        ) {
                            cx.notify();
                        }
                    });
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    if !can_favorite {
                        return;
                    }
                    let _ = ent_fav_d.update(cx, |this, cx| {
                        if this.bridge.borrow_mut().model.set_favorite_btn_state(
                            key_fav_d.clone(),
                            None,
                            Some(true),
                            this.now_ms(),
                        ) {
                            cx.notify();
                        }
                    });
                })
                .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    let _ = ent_fav_u.update(cx, |this, cx| {
                        if this.bridge.borrow_mut().model.set_favorite_btn_state(
                            key_fav_u.clone(),
                            None,
                            Some(false),
                            this.now_ms(),
                        ) {
                            cx.notify();
                        }
                    });
                })
                .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                    let _ = ent_fav_uo.update(cx, |this, cx| {
                        if this.bridge.borrow_mut().model.set_favorite_btn_state(
                            key_fav_uo.clone(),
                            None,
                            Some(false),
                            this.now_ms(),
                        ) {
                            cx.notify();
                        }
                    });
                })
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    if !can_favorite {
                        return;
                    }
                    let Ok(Some((handler, event))) = ent_fav_click.update(cx, |this, _| {
                        let ev = this
                            .bridge
                            .borrow()
                            .model
                            .resolve_track_favorite(&id_fav, generation)?;
                        Some((this.on_event.clone()?, ev))
                    }) else {
                        return;
                    };
                    handler(event, window, cx);
                })
                .child(
                    icon(fav_icon)
                        .size(px(fav_d * layout::ROUND_BTN_GLYPH_RATIO))
                        .text_color(rgb(palette.round_btn_glyph_rgb)),
                ),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Podcast program row (`RadioPage.qml:147-158`, `SongRow.qml:31-149`)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn render_program_row(
    item: &RadioRow,
    row_index: usize,
    m: RadioProgramRowMetrics,
    snapshot: &RadioSnapshot,
    palette: RadioPalette,
    is_current: bool,
    is_favorite: bool,
    is_hovered: bool,
    is_selected: bool,
    dpr: f32,
    artwork_renderer: Option<RadioArtworkRenderer>,
    entity: WeakEntity<ListenFreeRadio>,
) -> AnyElement {
    let copy = snapshot.locale.copy();
    let generation = snapshot.generation;
    let ckey = item.id.canonical_key();
    let element_key = item.id.element_key(row_index);
    let title = {
        let t = model::sanitize_single_line_text(&item.title);
        if t.is_empty() {
            copy.unknown_track.to_owned()
        } else {
            t
        }
    };
    let subtitle = item.program_subtitle(m.compact, snapshot.locale);
    let album = {
        let a = model::sanitize_single_line_text(&item.album);
        if a.is_empty() {
            copy.unknown_album.to_owned()
        } else {
            a
        }
    };
    let duration = model::format_duration(item.duration_ms, item.duration_text.as_deref());
    let source_px = item
        .artwork
        .as_ref()
        .and_then(|a| a.source_pixel_size)
        .map(|s| layout::resolve_source_pixel_size(s, dpr))
        .unwrap_or_else(|| {
            layout::resolve_source_pixel_size(layout::THUMBNAIL_SOURCE_PIXEL_SIZE, dpr)
        });

    let can_play = item.available && snapshot.capabilities.allow_program_activate;
    let can_fav = snapshot.capabilities.allow_favorite;
    let can_next = item.available && snapshot.capabilities.allow_play_next;

    let row_bg = if is_current || is_selected {
        rgba(palette.canvas_selected_rgba)
    } else if is_hovered {
        rgba(palette.canvas_hover_rgba)
    } else {
        rgba(0x00_00_00_00)
    };

    let key_hover = ckey.clone();
    let ent_hover = entity.clone();
    let key_click = ckey;
    let id_click = item.id.clone();
    let ent_click = entity.clone();
    let id_play = item.id.clone();
    let ent_play = entity.clone();
    let id_fav = item.id.clone();
    let ent_fav = entity.clone();
    let id_next = item.id.clone();
    let ent_next = entity;

    let fav_glyph = if is_favorite {
        LISTENFREE_HEART_FILLED
    } else {
        LISTENFREE_HEART
    };
    let fav_tip = if is_favorite {
        copy.unfavorite_tooltip
    } else {
        copy.favorite_tooltip
    };

    let make_action = |suffix: &'static str,
                       glyph: &'static str,
                       tip: &'static str,
                       enabled: bool,
                       highlighted: bool,
                       is_fav_action: bool,
                       item_id: RadioItemId,
                       ent: WeakEntity<ListenFreeRadio>| {
        div()
            .id(ElementId::Name(SharedString::from(format!(
                "{element_key}-{suffix}"
            ))))
            .role(Role::Button)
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
                let Ok(Some((handler, event))) = ent.update(cx, |this, _| {
                    let b = this.bridge.borrow();
                    let ev = if is_fav_action {
                        b.model.resolve_track_favorite(&item_id, generation)?
                    } else {
                        b.model.resolve_play_next(&item_id, generation)?
                    };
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

    let mut row = div()
        .id(ElementId::Name(SharedString::from(element_key.clone())))
        .relative()
        .w(px(m.row_width))
        .h(px(m.row_height))
        .rounded(px(m.row_radius))
        .bg(row_bg)
        .on_hover(move |yes, _, cx| {
            let _ = ent_hover.update(cx, |this, cx| {
                if this
                    .bridge
                    .borrow_mut()
                    .model
                    .set_hovered_item(key_hover.clone(), *yes)
                {
                    cx.notify();
                }
            });
        })
        .on_click(move |ev: &ClickEvent, window, cx| {
            let Ok(maybe_emit) = ent_click.update(cx, |this, cx| {
                this.bridge
                    .borrow_mut()
                    .model
                    .set_selected_item(key_click.clone());
                cx.notify();
                if ev.click_count() >= 2 {
                    let event = this
                        .bridge
                        .borrow()
                        .model
                        .resolve_program_activated(&id_click, generation)?;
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
                .text_color(rgb(if is_current {
                    palette.accent_rgb
                } else {
                    palette.canvas_secondary_rgb
                }))
                .child((row_index + 1).to_string())
                .into_any_element()
        } else {
            div()
                .id(ElementId::Name(SharedString::from(format!(
                    "{element_key}-play"
                ))))
                .role(Role::Button)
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
                        let ev = this
                            .bridge
                            .borrow()
                            .model
                            .resolve_program_activated(&id_play, generation)?;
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
                        scope: RadioArtworkScope::ProgramRow,
                        item_id: item.id.clone(),
                        resource_key: item.active_artwork_key().map(str::to_owned),
                        element_key: element_key.clone(),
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
                .top_0()
                .bottom_0()
                .w(px(m.title_width))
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
                        .text_size(px(if m.compact { 12.0 } else { 14.0 }))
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
                        .text_size(px(11.0))
                        .text_color(rgb(palette.canvas_secondary_rgb))
                        .child(subtitle),
                ),
        );

    // Geometry reserved even when hidden (`SongRow.qml:116`); showDownload is false (`RadioPage.qml:150`).
    if is_hovered {
        row = row.child(
            div()
                .absolute()
                .left(px(m.actions_x))
                .top(px((m.row_height - 34.0) * 0.5))
                .w(px(m.actions_width))
                .h(px(34.0))
                .flex()
                .flex_row()
                .justify_end()
                .child(make_action(
                    "fav",
                    fav_glyph,
                    fav_tip,
                    can_fav,
                    is_favorite,
                    true,
                    id_fav,
                    ent_fav,
                ))
                .child(make_action(
                    "next",
                    LISTENFREE_PLAY_NEXT,
                    copy.play_next_tooltip,
                    can_next,
                    false,
                    false,
                    id_next,
                    ent_next,
                )),
        );
    }

    if !m.compact {
        row = row.child(
            div()
                .absolute()
                .left(px(m.album_x))
                .top_0()
                .bottom_0()
                .w(px(m.album_width))
                .flex()
                .items_center()
                .child(
                    div()
                        .w_full()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(12.0))
                        .text_color(rgb(palette.canvas_secondary_rgb))
                        .child(album),
                ),
        );
    }

    row.child(
        div()
            .absolute()
            .left(px(m.time_x))
            .top_0()
            .bottom_0()
            .w(px(m.time_width))
            .flex()
            .items_center()
            .justify_end()
            .text_size(px(11.0))
            .text_color(rgb(palette.canvas_secondary_rgb))
            .child(duration),
    )
    .into_any_element()
}

// ---------------------------------------------------------------------------
// Pagination footer (`RadioPage.qml:187-195`)
// ---------------------------------------------------------------------------

fn render_pagination_footer(
    snapshot: &RadioSnapshot,
    palette: RadioPalette,
    width: f32,
    on_event: Option<RadioEventHandler>,
    entity: WeakEntity<ListenFreeRadio>,
) -> AnyElement {
    let copy = snapshot.locale.copy();
    let generation = snapshot.generation;
    let page = snapshot.page.max(1);
    let prev_enabled = page > 1 && !snapshot.busy && snapshot.capabilities.allow_pagination;
    let next_enabled =
        snapshot.has_more && !snapshot.busy && snapshot.capabilities.allow_pagination;

    let make_page_btn = |id: &'static str, label: &'static str, target: u32, enabled: bool| {
        let ent = entity.clone();
        let cb = on_event.clone();
        div()
            .id(ElementId::Name(SharedString::from(id)))
            .role(Role::Button)
            .h(px(layout::FOOTER_BUTTON_HEIGHT))
            .min_w(px(layout::FAVORITES_BUTTON_MIN_WIDTH))
            .px(px(14.0))
            .rounded(px(layout::FOOTER_BUTTON_RADIUS))
            .bg(rgba(palette.action_surface_rgba))
            .border_1()
            .border_color(rgba(palette.action_border_rgba))
            .flex()
            .items_center()
            .justify_center()
            .when(enabled, |d| {
                d.cursor_pointer()
                    .hover(|h| h.bg(rgba(palette.action_hover_rgba)))
            })
            .when(!enabled, |d| {
                d.opacity(layout::FOOTER_DISABLED_OPACITY)
                    .cursor_default()
            })
            .on_click(move |_, window, cx| {
                if !enabled {
                    return;
                }
                let Ok(Some(event)) = ent.update(cx, |this, _| {
                    this.bridge
                        .borrow()
                        .model
                        .resolve_page_requested(target, generation)
                }) else {
                    return;
                };
                if let Some(ref handler) = cb {
                    handler(event, window, cx);
                }
            })
            .child(
                div()
                    .whitespace_nowrap()
                    .text_size(px(layout::UI_BTN_FONT_SIZE))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(palette.canvas_text_rgb))
                    .child(label),
            )
    };

    div()
        .id("lf-radio-footer")
        .w(px(width))
        .h(px(layout::FOOTER_HEIGHT))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(layout::FOOTER_SPACING))
        .child(make_page_btn(
            "lf-radio-prev-page",
            copy.prev_page,
            page.saturating_sub(1),
            prev_enabled,
        ))
        .child(
            div()
                .w(px(layout::FOOTER_PAGE_WIDTH))
                .h(px(layout::FOOTER_BUTTON_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(layout::FOOTER_PAGE_FONT_SIZE))
                .text_color(rgb(palette.canvas_text_rgb))
                .child(page.to_string()),
        )
        .child(make_page_btn(
            "lf-radio-next-page",
            copy.next_page,
            page.saturating_add(1),
            next_enabled,
        ))
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Opaque host artwork adapter
// ---------------------------------------------------------------------------

struct HostArtworkMount {
    renderer: Option<RadioArtworkRenderer>,
    scope: RadioArtworkScope,
    item_id: RadioItemId,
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
            RadioArtworkRequest {
                scope: self.scope,
                item_id: &self.item_id,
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

fn wheel_deltas(ev: &ScrollWheelEvent) -> (f32, f32, f32, f32) {
    match ev.delta {
        ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y), 0.0, 0.0),
        ScrollDelta::Lines(l) => (0.0, 0.0, l.x, l.y),
    }
}
