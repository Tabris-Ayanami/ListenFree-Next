//! Controlled GPUI product view for ListenFree's original online `PlaylistPage.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/PlaylistPage.qml` (lines 1-395)
//! - `music_player_desktop/AppShell.qml` (lines 535-575, 1898-1918)
//! - `music_player_desktop/components/ArtworkTile.qml` (lines 1-44)
//! - `music_player_desktop/components/CoverArt.qml` (lines 60-76)
//! - `music_player_desktop/components/ScrollPosition.qml` (lines 1-51)
//! - `music_player_desktop/components/SegmentedTabBar.qml` (lines 1-93)
//! - `music_player_desktop/components/RoundIconButton.qml` (lines 1-146)
//! - `music_player_desktop/components/UiButton.qml` (lines 1-55)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-114)
//! - `music_player_desktop/translations/en_US.tsv`
//! - `src/qmlbridge/collection_service.{h,cpp}`
//!
//! Integration boundaries & honest differences:
//! - **Controlled view (no network, URL parsing, file I/O, logging, playback, or settings writes)**:
//!   Dot wires this view into the sidebar "歌单" route, injects `Arc<OnlinePlaylistSnapshot>`,
//!   handles [`OnlinePlaylistEvent`] callbacks (including safe URL/authorization parsing for
//!   [`OnlinePlaylistEvent::ShareLinkSubmitted`]), and supplies an authorized
//!   [`OnlinePlaylistArtworkRenderer`] using opaque host keys. Share links are held transiently
//!   in the `TextInput` only while the modal is open, never logged or persisted, and cleared on
//!   close or submit.
//! - **Glass / material layer**: toolbar capsules keep exact QML tints and radii (`22px`,
//!   `canvasDark ? #20262c@12% : #f2f4f6@16%`). Filter popover (`16px` radius) and share modal
//!   (`24px` radius) use opaque RGB fallbacks (`| 0xff`) until real shared backdrop sampling is
//!   wired, preventing underlying text ghosting without faking liquid-glass refraction shaders.
//! - **Filter icon**: reused byte-exact owner filter.svg; see asset attribution.
//! - **Global font inheritance**: no hardcoded font family is set so every text node inherits
//!   the active application font (#98).
//! - **Narrow-window toolbar guard**: below `693px` page width (`toolbar.width < 675px`), raw
//!   single-row QML coordinates collide; the platform capsule wraps cleanly onto row 2 with a
//!   horizontally scrollable strip and shifts `status`/`grid` downward by `52px`.
//! - **Five-column virtualized grid**: `OnlinePlaylistVirtualGrid` is a custom GPUI `Element`
//!   reusing `UniformListScrollHandle` semantics, rendering strictly rows inside
//!   `[scroll_y - 320, scroll_y + grid_height + 320]` (`GridView` default `cacheBuffer: 320px`).
//! - **Zero idle redraws**: `window.request_animation_frame()` is invoked ONLY while entry,
//!   popover, tab slide, button scale/color, chip color, or tile scale animations are running.
//! - **Verification status**: `layout.rs`, `model.rs`, and `tests.rs` are verified offline via
//!   `rustc --edition=2024 --test -D warnings`. Full GPUI crate compilation, Windows x64 MSVC
//!   build, and GPU/165Hz runtime checks require an environment with crates.io / locked deps.

pub mod layout;
pub mod model;
#[cfg(test)]
mod tests;

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Instant};

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Context, Element, ElementId, Entity,
    FocusHandle, FontWeight, GlobalElementId, Hitbox, InspectorElementId, InteractiveElement,
    Interactivity, IntoElement, ItemSize, KeyDownEvent, LayoutId, MouseButton, Overflow,
    ParentElement, Pixels, Point, Render, Role, ScrollDelta, ScrollHandle, ScrollWheelEvent,
    SharedString, StatefulInteractiveElement, Styled, UniformListScrollHandle, WeakEntity, Window,
    anchored, deferred, div, point, prelude::FluentBuilder, px, relative, rgb, rgba, size,
};
use meliora_ui_core::glass::{self, Material};

use crate::ui::{
    components::{
        icons::{LISTENFREE_MUSIC, icon},
        input::{EnrichedInputAction, TextInput},
        modal::{CloseModal, ModalActive},
        tooltip::build_tooltip,
    },
    global_actions::{CloseWindow, PlayPause},
    util::reduced_motion_enabled,
};

const LISTENFREE_CLOSE: &str = "!bundled:icons/listenfree-close.svg";

pub use self::layout::{
    FILTER_POPOVER_HEIGHT, FILTER_POPOVER_MAX_WIDTH, FILTER_POPOVER_RADIUS, GRID_BOTTOM_MARGIN,
    GRID_CACHE_BUFFER_PX, GRID_COLUMNS, GRID_X, GRID_Y, OnlinePlaylistGridMetrics,
    OnlinePlaylistPageLayout, OnlinePlaylistPalette, OnlinePlaylistRect,
    OnlinePlaylistShareDialogLayout, OnlinePlaylistToolbarLayout, SHARE_DIALOG_HEIGHT,
    SHARE_DIALOG_MAX_WIDTH, SHARE_DIALOG_RADIUS,
};
pub use self::model::{
    DEFAULT_FILTER_KEY, DEFAULT_FILTER_LABEL_EN, DEFAULT_FILTER_LABEL_ZH, OnlineCollectionKind,
    OnlinePlaylistArtworkToken, OnlinePlaylistCapabilities, OnlinePlaylistCopy,
    OnlinePlaylistEmptyState, OnlinePlaylistEvent, OnlinePlaylistFilterGroup, OnlinePlaylistId,
    OnlinePlaylistItem, OnlinePlaylistLocale, OnlinePlaylistModel, OnlinePlaylistMotion,
    OnlinePlaylistMotionFrame, OnlinePlaylistMotionStyle, OnlinePlaylistNavigationState,
    OnlinePlaylistProvider, OnlinePlaylistSnapshot, OnlinePlaylistSort, OnlinePlaylistTag,
    OnlinePlaylistTheme, PROVIDERS,
};

gpui::actions!(listenfree_online_playlists, [Activate]);

/// Read-only borrowed artwork request passed to the host renderer for each visible tile.
pub struct OnlinePlaylistArtworkRequest<'a> {
    pub item_id: &'a OnlinePlaylistId,
    pub resource_key: &'a str,
    pub element_key: &'a str,
    /// Currently painted square cover edge (`tile_size * scale`).
    pub visual_size: f32,
    /// Currently painted corner radius (`visual_size / 10.0`).
    pub corner_radius: f32,
    /// Unscaled DPR-aware decode size hint (`ArtworkTile.qml:11`: 320, capped at 2400).
    pub source_pixel_size: u32,
}

/// Host callback returning the authorized artwork element, or `None` to keep the
/// bare `#8597a5` + `LISTENFREE_MUSIC` placeholder visible.
pub type OnlinePlaylistArtworkRenderer = Rc<
    dyn Fn(OnlinePlaylistArtworkRequest<'_>, &mut Window, &mut App) -> Option<AnyElement> + 'static,
>;

/// Event callback cloned out of the entity before invocation so hosts may safely
/// call `sync_snapshot` without re-entrant borrow panics.
pub type OnlinePlaylistEventHandler =
    Rc<dyn Fn(OnlinePlaylistEvent, &mut Window, &mut App) + 'static>;

struct PlaylistBridge {
    model: OnlinePlaylistModel,
    applied_scroll_rev: u64,
}

impl PlaylistBridge {
    fn new(snapshot: Arc<OnlinePlaylistSnapshot>) -> Self {
        let model = OnlinePlaylistModel::new(snapshot);
        let applied_scroll_rev = model.scroll_revision();
        Self {
            model,
            applied_scroll_rev,
        }
    }
}

/// Controlled GPUI view for ListenFree's original online `PlaylistPage.qml`.
pub struct ListenFreeOnlinePlaylists {
    id: ElementId,
    bridge: Rc<RefCell<PlaylistBridge>>,
    scroll_handle: UniformListScrollHandle,
    filter_scroll: ScrollHandle,
    platform_scroll: ScrollHandle,
    // Focus handles for keyboard navigation and modal/popover focus-return.
    page_focus: FocusHandle,
    filter_btn_focus: FocusHandle,
    filter_popover_focus: FocusHandle,
    share_btn_focus: FocusHandle,
    dialog_focus: FocusHandle,
    close_btn_focus: FocusHandle,
    source_tabs_focus: FocusHandle,
    link_input_focus: FocusHandle,
    cancel_btn_focus: FocusHandle,
    submit_btn_focus: FocusHandle,
    link_input: Entity<TextInput>,
    suppress_link_sync: bool,
    last_placeholder: SharedString,
    artwork_renderer: Option<OnlinePlaylistArtworkRenderer>,
    on_event: Option<OnlinePlaylistEventHandler>,
    origin_instant: Instant,
    entered_started: bool,
    page_size: (f32, f32),
}

impl ListenFreeOnlinePlaylists {
    pub fn new(snapshot: Arc<OnlinePlaylistSnapshot>, cx: &mut Context<Self>) -> Self {
        let initial_placeholder = SharedString::from(snapshot.locale.copy().share_placeholder);
        let link_input_focus = cx.focus_handle();
        let cancel_btn_focus = cx.focus_handle();
        let submit_btn_focus = cx.focus_handle();
        let source_tabs_focus = cx.focus_handle();

        let weak = cx.entity().downgrade();
        let next_focus = cancel_btn_focus.clone();
        let prev_focus = source_tabs_focus.clone();
        let handler = Box::new(
            move |action: EnrichedInputAction, window: &mut Window, cx: &mut App| match action {
                EnrichedInputAction::Next => next_focus.focus(window, cx),
                EnrichedInputAction::Previous => prev_focus.focus(window, cx),
                EnrichedInputAction::Accept => {
                    let weak = weak.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.submit_share_link(window, cx);
                        });
                    });
                }
            },
        );
        let link_input = TextInput::new(
            cx,
            link_input_focus.clone(),
            None,
            Some(initial_placeholder.clone()),
            Some(handler),
        );
        cx.subscribe(
            &link_input,
            |this: &mut Self, input_entity, value: &SharedString, cx| {
                if this.suppress_link_sync {
                    return;
                }
                let cleaned = this
                    .bridge
                    .borrow_mut()
                    .model
                    .set_share_link_draft(value.as_ref());
                if cleaned != value.as_ref() {
                    this.suppress_link_sync = true;
                    input_entity.update(cx, |input, cx| {
                        input.set_value(cx, SharedString::from(cleaned));
                    });
                    this.suppress_link_sync = false;
                }
                cx.notify();
            },
        )
        .detach();

        Self {
            id: ElementId::Name(SharedString::from("listenfree-online-playlists-page")),
            bridge: Rc::new(RefCell::new(PlaylistBridge::new(snapshot))),
            scroll_handle: UniformListScrollHandle::new(),
            filter_scroll: ScrollHandle::new(),
            platform_scroll: ScrollHandle::new(),
            page_focus: cx.focus_handle(),
            filter_btn_focus: cx.focus_handle(),
            filter_popover_focus: cx.focus_handle(),
            share_btn_focus: cx.focus_handle(),
            dialog_focus: cx.focus_handle(),
            close_btn_focus: cx.focus_handle(),
            source_tabs_focus,
            link_input_focus,
            cancel_btn_focus,
            submit_btn_focus,
            link_input,
            suppress_link_sync: false,
            last_placeholder: initial_placeholder,
            artwork_renderer: None,
            on_event: None,
            origin_instant: Instant::now(),
            entered_started: false,
            page_size: (784., 602.),
        }
    }

    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.page_focus
    }

    pub fn scroll_handle(&self) -> UniformListScrollHandle {
        self.scroll_handle.clone()
    }

    pub fn set_on_event(&mut self, handler: OnlinePlaylistEventHandler) {
        self.on_event = Some(handler);
    }

    pub fn set_artwork_renderer(
        &mut self,
        renderer: Option<OnlinePlaylistArtworkRenderer>,
        cx: &mut Context<Self>,
    ) {
        self.artwork_renderer = renderer;
        cx.notify();
    }

    pub fn snapshot(&self) -> Arc<OnlinePlaylistSnapshot> {
        self.bridge.borrow().model.snapshot().clone()
    }

    pub fn sync_snapshot(&mut self, next: Arc<OnlinePlaylistSnapshot>, cx: &mut Context<Self>) {
        let now_ms = self.now_ms();
        let next_placeholder = SharedString::from(next.locale.copy().share_placeholder);
        let prev_share_open = self.bridge.borrow().model.snapshot().share_open;
        let next_share_open = next.share_open;
        let (reset, target_y) = {
            let mut bridge = self.bridge.borrow_mut();
            let r = bridge.model.sync_snapshot(next, now_ms);
            let y = bridge.model.scroll_y();
            (r, y)
        };
        if next_placeholder != self.last_placeholder {
            self.last_placeholder = next_placeholder.clone();
            self.link_input.update(cx, |input, cx| {
                input.set_placeholder(cx, next_placeholder);
            });
        }
        if prev_share_open != next_share_open {
            self.clear_link_input(cx);
        }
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

    pub fn save_navigation_state(&self) -> OnlinePlaylistNavigationState {
        let raw_y: f32 = (-self.scroll_handle.0.borrow().base_handle.offset().y).into();
        let mut bridge = self.bridge.borrow_mut();
        bridge.model.set_scroll_y(raw_y);
        bridge.model.save_navigation_state()
    }

    pub fn restore_navigation_state(
        &mut self,
        saved: &OnlinePlaylistNavigationState,
        cx: &mut Context<Self>,
    ) -> bool {
        self.entered_started = true;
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

    fn now_ms(&self) -> f64 {
        self.origin_instant.elapsed().as_secs_f64() * 1000.0
    }

    fn clear_link_input(&mut self, cx: &mut Context<Self>) {
        self.suppress_link_sync = true;
        self.link_input.update(cx, |input, cx| {
            input.set_value(cx, SharedString::from(""));
        });
        self.suppress_link_sync = false;
    }

    fn emit_event(&self, event: OnlinePlaylistEvent, window: &mut Window, cx: &mut App) {
        if let Some(handler) = self.on_event.clone() {
            window.defer(cx, move |window, cx| {
                handler(event, window, cx);
            });
        }
    }

    fn request_share_close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let maybe_ev = {
            let b = self.bridge.borrow();
            let generation = b.model.snapshot().generation;
            b.model.resolve_share_close(generation)
        };
        if let Some(ev) = maybe_ev {
            self.emit_event(ev, window, cx);
        }
    }

    fn request_filter_popover(&self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        let maybe_ev = {
            let b = self.bridge.borrow();
            let generation = b.model.snapshot().generation;
            b.model.resolve_filter_popover_changed(open, generation)
        };
        if let Some(ev) = maybe_ev {
            self.emit_event(ev, window, cx);
        }
    }

    fn submit_share_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let maybe_ev = {
            let mut b = self.bridge.borrow_mut();
            let generation = b.model.snapshot().generation;
            b.model.resolve_share_link_submit(generation)
        };
        if let Some(ev) = maybe_ev {
            self.clear_link_input(cx);
            self.emit_event(ev, window, cx);
            cx.notify();
        }
    }

    fn cycle_modal_focus(&self, reverse: bool, window: &mut Window, cx: &mut App) {
        let submit_enabled = self.bridge.borrow().model.submit_enabled();
        let mut ring: Vec<FocusHandle> = Vec::with_capacity(5);
        ring.push(self.close_btn_focus.clone());
        ring.push(self.source_tabs_focus.clone());
        ring.push(self.link_input_focus.clone());
        ring.push(self.cancel_btn_focus.clone());
        if submit_enabled {
            ring.push(self.submit_btn_focus.clone());
        }
        let current = ring.iter().position(|h| h.is_focused(window));
        let next_idx = match current {
            None => 0,
            Some(idx) if reverse => (idx + ring.len() - 1) % ring.len(),
            Some(idx) => (idx + 1) % ring.len(),
        };
        ring[next_idx].focus(window, cx);
    }

    fn handle_page_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = ev.keystroke.key.as_str();
        let mods = &ev.keystroke.modifiers;
        let plain = !mods.control && !mods.alt && !mods.platform;
        if !plain {
            return;
        }
        let (share_open, filter_open, generation) = {
            let b = self.bridge.borrow();
            let snap = b.model.snapshot();
            (snap.share_open, snap.filter_open, snap.generation)
        };
        if share_open {
            if key.eq_ignore_ascii_case("escape") && !mods.shift {
                cx.stop_propagation();
                self.request_share_close(window, cx);
            } else if key.eq_ignore_ascii_case("tab") {
                cx.stop_propagation();
                self.cycle_modal_focus(mods.shift, window, cx);
            }
            return;
        }
        if filter_open {
            if key.eq_ignore_ascii_case("escape") && !mods.shift {
                cx.stop_propagation();
                self.request_filter_popover(false, window, cx);
            }
            return;
        }
        let moved = match key {
            "left" => self
                .bridge
                .borrow_mut()
                .model
                .move_selection(-1, 0)
                .is_some(),
            "right" => self
                .bridge
                .borrow_mut()
                .model
                .move_selection(1, 0)
                .is_some(),
            "up" => self
                .bridge
                .borrow_mut()
                .model
                .move_selection(0, -1)
                .is_some(),
            "down" => self
                .bridge
                .borrow_mut()
                .model
                .move_selection(0, 1)
                .is_some(),
            "enter" | "space" => {
                let maybe_ev = (|| {
                    let raw_y: f32 = (-self.scroll_handle.0.borrow().base_handle.offset().y).into();
                    let mut b = self.bridge.borrow_mut();
                    b.model.set_scroll_y(raw_y);
                    let pl = b.model.last_layout()?.clone();
                    b.model.resolve_selected_activation(&pl, generation)
                })();
                if let Some(event) = maybe_ev {
                    cx.stop_propagation();
                    self.emit_event(event, window, cx);
                }
                return;
            }
            _ => false,
        };
        if moved {
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn render_toolbar(
        &self,
        snapshot: &OnlinePlaylistSnapshot,
        palette: OnlinePlaylistPalette,
        page_layout: &OnlinePlaylistPageLayout,
        frame: &OnlinePlaylistMotionFrame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tb = &page_layout.toolbar;
        let dark = palette.canvas_dark;
        let active_border = if dark {
            rgba(0xffffff_58)
        } else {
            rgba(0xffffff_cc)
        };
        let hover_tint = glass::pill_hover_tint(dark, false);
        let copy = snapshot.locale.copy();
        let generation = snapshot.generation;
        let filter_open = snapshot.filter_open;
        let share_open = snapshot.share_open;
        let allow_filter = snapshot.capabilities.allow_filter_tags;
        let allow_sort = snapshot.capabilities.allow_sort;
        let allow_platform = snapshot.capabilities.allow_platform_switch;
        let allow_share = snapshot.capabilities.allow_share_link;

        // 1. Circular filter button (`44×44`, Liquid Glass pill, original filter SVG)
        let filter_scaled = tb.filter_button.width * frame.filter_btn_scale;
        let filter_btn = div()
            .id("lf-online-pl-filter-btn")
            .role(Role::Button)
            .track_focus(&self.filter_btn_focus)
            .tab_index(0)
            .absolute()
            .left(px(
                tb.filter_button.x + (tb.filter_button.width - filter_scaled) * 0.5
            ))
            .top(px(
                tb.filter_button.y + (tb.filter_button.height - filter_scaled) * 0.5
            ))
            .size(px(filter_scaled))
            .rounded_full()
            .overflow_hidden()
            .backdrop_filter(Material::GlassPill.filters())
            .bg(glass::pill_tint(dark, filter_open))
            .border_1()
            .border_color(if filter_open {
                active_border
            } else {
                glass::rim_border(dark)
            })
            .shadow(vec![glass::pill_shadow(dark)])
            .flex()
            .items_center()
            .justify_center()
            .when(allow_filter, |d| {
                d.cursor_pointer()
                    .hover(move |h| h.bg(glass::pill_hover_tint(dark, filter_open)))
            })
            .when(!allow_filter, |d| {
                d.opacity(layout::ROUND_BTN_DISABLED_OPACITY)
                    .cursor_default()
            })
            .tooltip(build_tooltip(copy.filter_tooltip))
            .on_hover(cx.listener(|this, yes: &bool, _, cx| {
                let now = this.now_ms();
                this.bridge
                    .borrow_mut()
                    .model
                    .set_filter_button_pointer(*yes, false, now);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let now = this.now_ms();
                    this.bridge
                        .borrow_mut()
                        .model
                        .set_filter_button_pointer(true, true, now);
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let now = this.now_ms();
                    this.bridge
                        .borrow_mut()
                        .model
                        .set_filter_button_pointer(true, false, now);
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.request_filter_popover(!filter_open, window, cx);
            }))
            .child(
                icon("!bundled:icons/listenfree-filter.svg")
                    .size(px(layout::FILTER_BTN_GLYPH_SIZE))
                    .text_color(rgb(palette.round_btn_glyph_rgb)),
            );

        // 2. Mode capsule (`x: 49`, `115×44`, `[最新, 最热]`, default `最热` = `"hot"`)
        let mode_pad = (layout::MODE_TABS_OUTER_PADDING - 1.0).max(0.0);
        let mode_indicator_left =
            mode_pad + frame.mode_indicator_x * layout::MODE_TABS_CELL_WIDTH;
        let mut mode_row = div()
            .relative()
            .w_full()
            .h_full()
            .rounded(px(layout::MODE_TABS_RADIUS))
            .overflow_hidden()
            .backdrop_filter(Material::Toolbar.filters())
            .bg(glass::pill_tint(dark, false))
            .border_1()
            .border_color(glass::rim_border(dark))
            .shadow(vec![glass::pill_shadow(dark)])
            .child(
                div()
                    .absolute()
                    .left(px(mode_indicator_left))
                    .top(px(mode_pad))
                    .w(px(layout::MODE_TABS_CELL_WIDTH))
                    .h(px(layout::MODE_TABS_CELL_HEIGHT))
                    .rounded(px(layout::MODE_TABS_CELL_RADIUS))
                    .bg(glass::pill_tint(dark, true))
                    .border_1()
                    .border_color(active_border)
                    .shadow_sm(),
            );
        for sort in [OnlinePlaylistSort::New, OnlinePlaylistSort::Hot] {
            let selected = snapshot.sort == sort;
            let cell_x = mode_pad + sort.index() as f32 * layout::MODE_TABS_CELL_WIDTH;
            mode_row = mode_row.child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "lf-online-pl-sort-{}",
                        sort.as_str()
                    ))))
                    .role(Role::Button)
                    .absolute()
                    .left(px(cell_x))
                    .top(px(mode_pad))
                    .w(px(layout::MODE_TABS_CELL_WIDTH))
                    .h(px(layout::MODE_TABS_CELL_HEIGHT))
                    .rounded(px(layout::MODE_TABS_CELL_RADIUS))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(allow_sort, |d| {
                        d.cursor_pointer().when(!selected, |d| {
                            d.hover(move |h| h.bg(hover_tint))
                        })
                    })
                    .when(!allow_sort, |d| d.opacity(0.45).cursor_default())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        let maybe_ev = this
                            .bridge
                            .borrow()
                            .model
                            .resolve_sort_selected(sort, generation);
                        if let Some(ev) = maybe_ev {
                            this.emit_event(ev, window, cx);
                        }
                    }))
                    .child(
                        div()
                            .whitespace_nowrap()
                            .text_size(px(layout::MODE_TABS_FONT_SIZE))
                            .font_weight(if selected {
                                FontWeight::BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(rgb(if selected {
                                if dark { 0xFF_FF_FF } else { 0x1D_22_26 }
                            } else {
                                palette.canvas_text_rgb
                            }))
                            .child(sort.label(snapshot.locale)),
                    ),
            );
        }
        let mode_capsule = div()
            .id("lf-online-pl-mode-tabs")
            .role(Role::Group)
            .absolute()
            .left(px(tb.mode_tabs.x))
            .top(px(tb.mode_tabs.y))
            .w(px(tb.mode_tabs.width))
            .h(px(tb.mode_tabs.height))
            .child(mode_row);

        // 3. Share trigger button (`104×44`, `打开歌单`)
        let share_btn = div()
            .id("lf-online-pl-share-btn")
            .role(Role::Button)
            .track_focus(&self.share_btn_focus)
            .tab_index(0)
            .absolute()
            .left(px(tb.share_button.x))
            .top(px(tb.share_button.y))
            .w(px(tb.share_button.width))
            .h(px(tb.share_button.height))
            .rounded(px(layout::SHARE_BTN_RADIUS))
            .overflow_hidden()
            .backdrop_filter(Material::GlassPill.filters())
            .bg(glass::pill_tint(dark, share_open))
            .border_1()
            .border_color(if share_open {
                active_border
            } else {
                glass::rim_border(dark)
            })
            .shadow(vec![glass::pill_shadow(dark)])
            .when(!allow_share, |d| {
                d.opacity(layout::SHARE_SUBMIT_DISABLED_OPACITY)
                    .cursor_default()
                    .tooltip(build_tooltip(copy.share_disabled_hint))
            })
            .when(allow_share, |d| {
                d.cursor_pointer()
                    .hover(move |h| h.bg(glass::pill_hover_tint(dark, share_open)))
            })
            .on_hover(cx.listener(|this, yes: &bool, _, cx| {
                let now = this.now_ms();
                this.bridge
                    .borrow_mut()
                    .model
                    .set_share_button_pointer(*yes, false, now);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let now = this.now_ms();
                    this.bridge
                        .borrow_mut()
                        .model
                        .set_share_button_pointer(true, true, now);
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let now = this.now_ms();
                    this.bridge
                        .borrow_mut()
                        .model
                        .set_share_button_pointer(true, false, now);
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                let maybe_ev = this.bridge.borrow().model.resolve_share_open(generation);
                if let Some(ev) = maybe_ev {
                    this.emit_event(ev, window, cx);
                }
            }))
            .child(
                div()
                    .size_full()
                    .rounded(px(layout::SHARE_BTN_RADIUS))
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(8.0))
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(layout::SHARE_BTN_FONT_SIZE))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(palette.canvas_text_rgb))
                            .child(copy.open_playlist),
                    ),
            );

        // 4. Five-provider capsule (`383×44`, exact order 酷我/酷狗/QQ/网易云/咪咕)
        let plat_pad = (layout::PLATFORM_TABS_OUTER_PADDING - 1.0).max(0.0);
        let plat_indicator_left =
            plat_pad + frame.platform_indicator_x * layout::PLATFORM_TABS_CELL_WIDTH;
        let mut platform_inner = div()
            .relative()
            .flex_shrink_0()
            .w(px(layout::PLATFORM_TABS_WIDTH))
            .h(px(layout::PLATFORM_TABS_HEIGHT))
            .rounded(px(layout::PLATFORM_TABS_RADIUS))
            .overflow_hidden()
            .backdrop_filter(Material::Toolbar.filters())
            .bg(glass::pill_tint(dark, false))
            .border_1()
            .border_color(glass::rim_border(dark))
            .shadow(vec![glass::pill_shadow(dark)])
            .child(
                div()
                    .absolute()
                    .left(px(plat_indicator_left))
                    .top(px(plat_pad))
                    .w(px(layout::PLATFORM_TABS_CELL_WIDTH))
                    .h(px(layout::PLATFORM_TABS_CELL_HEIGHT))
                    .rounded(px(layout::PLATFORM_TABS_CELL_RADIUS))
                    .bg(glass::pill_tint(dark, true))
                    .border_1()
                    .border_color(active_border)
                    .shadow_sm(),
            );
        for provider in PROVIDERS {
            let selected = snapshot.platform == provider;
            let cell_x = plat_pad + provider.index() as f32 * layout::PLATFORM_TABS_CELL_WIDTH;
            let label = snapshot.provider_label(provider).to_owned();
            platform_inner = platform_inner.child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "lf-online-pl-plat-{}",
                        provider.id()
                    ))))
                    .role(Role::Button)
                    .absolute()
                    .left(px(cell_x))
                    .top(px(plat_pad))
                    .w(px(layout::PLATFORM_TABS_CELL_WIDTH))
                    .h(px(layout::PLATFORM_TABS_CELL_HEIGHT))
                    .rounded(px(layout::PLATFORM_TABS_CELL_RADIUS))
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(6.0))
                    .when(allow_platform, |d| {
                        d.cursor_pointer().when(!selected, |d| {
                            d.hover(move |h| h.bg(hover_tint))
                        })
                    })
                    .when(!allow_platform, |d| d.opacity(0.45).cursor_default())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        let maybe_ev = this
                            .bridge
                            .borrow()
                            .model
                            .resolve_platform_selected(provider, generation);
                        if let Some(ev) = maybe_ev {
                            this.emit_event(ev, window, cx);
                        }
                    }))
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(layout::MODE_TABS_FONT_SIZE))
                            .font_weight(if selected {
                                FontWeight::BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(rgb(if selected {
                                if dark { 0xFF_FF_FF } else { 0x1D_22_26 }
                            } else {
                                palette.canvas_text_rgb
                            }))
                            .child(label),
                    ),
            );
        }

        let max_plat_scroll =
            (layout::PLATFORM_TABS_WIDTH - tb.platform_tabs_visible_width).max(0.0);
        let platform_capsule = div()
            .id("lf-online-pl-platform-tabs")
            .role(Role::Group)
            .absolute()
            .left(px(tb.platform_tabs.x))
            .top(px(tb.platform_tabs.y))
            .w(px(tb.platform_tabs_visible_width))
            .h(px(tb.platform_tabs.height))
            .when(tb.wrapped && max_plat_scroll > 0.0, |d| {
                d.overflow_x_scroll()
                    .track_scroll(&self.platform_scroll)
                    .on_scroll_wheel(cx.listener(move |this, ev: &ScrollWheelEvent, _, cx| {
                        let (px_x, px_y, ln_x, ln_y) = wheel_deltas(ev);
                        let delta = layout::horizontal_wheel_scroll(px_x, ln_x, px_y, ln_y);
                        if delta.abs() > 0.0 {
                            let mut b = this.bridge.borrow_mut();
                            let next_x = b.model.platform_scroll_x() + delta;
                            b.model.set_platform_scroll_x(next_x, max_plat_scroll);
                            let clamped = b.model.platform_scroll_x();
                            this.platform_scroll
                                .set_offset(point(px(-clamped), px(0.0)));
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
            })
            .child(platform_inner);

        div()
            .id("lf-online-pl-toolbar")
            .role(Role::Region)
            .absolute()
            .left(px(tb.bounds.x))
            .top(px(tb.bounds.y))
            .w(px(tb.bounds.width))
            .h(px(tb.bounds.height))
            .opacity(frame.toolbar_opacity)
            .child(filter_btn)
            .child(mode_capsule)
            .child(share_btn)
            .child(platform_capsule)
            .into_any_element()
    }

    fn render_filter_popover(
        &self,
        snapshot: &OnlinePlaylistSnapshot,
        palette: OnlinePlaylistPalette,
        page_layout: &OnlinePlaylistPageLayout,
        frame: &OnlinePlaylistMotionFrame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let generation = snapshot.generation;
        let pop = page_layout.filter_popover;
        let default_selected = snapshot.is_default_filter_selected();
        let selected_key = snapshot.selected_filter_key.clone();
        let selected_label = snapshot.selected_filter_label.clone();

        let make_chip = |tag: OnlinePlaylistTag, cx: &mut Context<Self>| {
            let chip_key = tag.canonical_key();
            let is_sel = if tag.is_default {
                default_selected
            } else {
                selected_key == chip_key
                    || (!selected_label.is_empty() && selected_label == tag.label)
            };
            let bg = self.bridge.borrow().model.chip_bg_rgba(&chip_key, is_sel);
            let border = palette.chip_border_rgba(is_sel);
            let hover_key = chip_key.clone();
            let sel_key_for_hover = if default_selected {
                format!("default:{DEFAULT_FILTER_KEY}")
            } else {
                selected_key.clone()
            };
            let tag_click = tag.clone();
            let label = tag.label.clone();
            div()
                .id(ElementId::Name(SharedString::from(format!(
                    "lf-online-pl-chip-{chip_key}"
                ))))
                .role(Role::Button)
                .h(px(layout::FILTER_CHIP_HEIGHT))
                .px(px(layout::FILTER_CHIP_PAD_X))
                .rounded(px(layout::FILTER_CHIP_RADIUS))
                .bg(rgba(bg))
                .border_1()
                .border_color(rgba(border))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_hover(cx.listener(move |this, yes: &bool, _, cx| {
                    let now = this.now_ms();
                    this.bridge.borrow_mut().model.set_chip_hovered(
                        if *yes { Some(hover_key.clone()) } else { None },
                        &sel_key_for_hover,
                        now,
                    );
                    cx.notify();
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    let (maybe_sel, maybe_close) = {
                        let b = this.bridge.borrow();
                        (
                            b.model.resolve_filter_selected(&tag_click, generation),
                            b.model.resolve_filter_popover_changed(false, generation),
                        )
                    };
                    if let Some(ev) = maybe_close {
                        this.emit_event(ev, window, cx);
                    }
                    if let Some(ev) = maybe_sel {
                        this.emit_event(ev, window, cx);
                    }
                }))
                .child(
                    div()
                        .whitespace_nowrap()
                        .text_size(px(layout::FILTER_CHIP_FONT_SIZE))
                        .text_color(rgb(palette.text_primary_rgb))
                        .child(label),
                )
        };

        let mut col = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(layout::FILTER_POPOVER_GROUP_SPACING));

        // Always start with the default group (`PlaylistPage.qml:263-266`)
        let default_tag = OnlinePlaylistTag::default_tag(snapshot.locale);
        col = col.child(
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .gap(px(layout::FILTER_CHIP_SPACING))
                .child(make_chip(default_tag, cx)),
        );

        for group in &snapshot.filter_groups {
            if group.tags.is_empty() {
                continue;
            }
            let mut flow = div()
                .w_full()
                .flex()
                .flex_wrap()
                .gap(px(layout::FILTER_CHIP_SPACING));
            for tag in &group.tags {
                flow = flow.child(make_chip(tag.clone(), cx));
            }
            let mut group_box = div().w_full().flex().flex_col();
            if !group.title.is_empty() {
                group_box = group_box.child(
                    div()
                        .h(px(layout::FILTER_GROUP_TITLE_HEIGHT))
                        .flex()
                        .items_start()
                        .text_size(px(layout::FILTER_GROUP_TITLE_FONT_SIZE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.text_secondary_rgb))
                        .child(group.title.clone()),
                );
            }
            col = col.child(group_box.child(flow));
        }

        // Scale outer container around TopLeft without reflowing chip rows excessively.
        let pop_w = (pop.width * frame.popover_scale).max(0.0);
        let pop_h = (pop.height * frame.popover_scale).max(0.0);

        div()
            .id("lf-online-pl-filter-layer")
            .absolute()
            .inset_0()
            .when(snapshot.filter_open, |d| {
                d.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.request_filter_popover(false, window, cx);
                    }),
                )
            })
            .child(
                div()
                    .id("lf-online-pl-filter-popover")
                    .role(Role::Group)
                    .track_focus(&self.filter_popover_focus)
                    .occlude()
                    .absolute()
                    .left(px(pop.x))
                    .top(px(pop.y))
                    .w(px(pop_w))
                    .h(px(pop_h))
                    .opacity(frame.popover_opacity)
                    .rounded(px(layout::FILTER_POPOVER_RADIUS))
                    .backdrop_filter(Material::Popover.filters())
                    .bg(Material::Popover.tint(palette.popover_bg_rgba))
                    .border_1()
                    .border_color(glass::rim_border(palette.dark_mode))
                    .shadow_lg()
                    .overflow_hidden()
                    .on_any_mouse_down(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                        if ev.keystroke.key.eq_ignore_ascii_case("escape") {
                            cx.stop_propagation();
                            this.request_filter_popover(false, window, cx);
                        }
                    }))
                    .child(
                        div()
                            .id("lf-online-pl-filter-scroll")
                            .w_full()
                            .h_full()
                            .p(px(layout::FILTER_POPOVER_PADDING))
                            .overflow_y_scroll()
                            .overflow_x_hidden()
                            .track_scroll(&self.filter_scroll)
                            .child(col),
                    ),
            )
            .into_any_element()
    }

    fn render_share_dialog(
        &self,
        snapshot: &OnlinePlaylistSnapshot,
        palette: OnlinePlaylistPalette,
        page_layout: &OnlinePlaylistPageLayout,
        frame: &OnlinePlaylistMotionFrame,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let sd = page_layout.share_dialog;
        let dark = palette.dark_mode;
        let active_border = if dark {
            rgba(0xffffff_58)
        } else {
            rgba(0xffffff_cc)
        };
        let hover_tint = glass::pill_hover_tint(dark, false);
        let (accent_bg, accent_text) = cx
            .try_global::<crate::ui::theme::Theme>()
            .map(|t| (t.button_primary, t.button_primary_text))
            .unwrap_or_else(|| {
                (
                    if dark {
                        rgba(0x0a84ff_e6)
                    } else {
                        rgba(0x007aff_f0)
                    },
                    rgb(0xffffff),
                )
            });
        let copy = snapshot.locale.copy();
        let generation = snapshot.generation;
        let (share_source, submit_enabled) = {
            let b = self.bridge.borrow();
            (b.model.share_source(), b.model.submit_enabled())
        };
        let input_focused = self.link_input_focus.is_focused(window);
        let input_border = if input_focused {
            accent_bg
        } else if dark {
            rgba(0xffffff_22)
        } else {
            rgba(0x000000_16)
        };

        // Close button (`30×30`, circular Liquid Glass surface, bundled owner `listenfree-close.svg`)
        let close_scaled = sd.close_button.width * frame.close_btn_scale;
        let close_btn = div()
            .id("lf-online-pl-share-close")
            .role(Role::Button)
            .track_focus(&self.close_btn_focus)
            .tab_index(0)
            .absolute()
            .left(px(
                sd.close_button.x + (sd.close_button.width - close_scaled) * 0.5
            ))
            .top(px(
                sd.close_button.y + (sd.close_button.height - close_scaled) * 0.5
            ))
            .size(px(close_scaled))
            .rounded_full()
            .overflow_hidden()
            .backdrop_filter(Material::GlassControl.filters())
            .bg(glass::pill_tint(dark, false))
            .border_1()
            .border_color(glass::rim_border(dark))
            .shadow(vec![glass::pill_shadow(dark)])
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |h| h.bg(hover_tint))
            .tooltip(build_tooltip(copy.close_tooltip))
            .on_hover(cx.listener(|this, yes: &bool, _, cx| {
                let now = this.now_ms();
                this.bridge
                    .borrow_mut()
                    .model
                    .set_close_button_pointer(*yes, false, now);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let now = this.now_ms();
                    this.bridge
                        .borrow_mut()
                        .model
                        .set_close_button_pointer(true, true, now);
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let now = this.now_ms();
                    this.bridge
                        .borrow_mut()
                        .model
                        .set_close_button_pointer(true, false, now);
                    cx.notify();
                }),
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.request_share_close(window, cx);
            }))
            .child(
                icon(LISTENFREE_CLOSE)
                    .size(px(layout::SHARE_CLOSE_GLYPH_SIZE))
                    .text_color(rgb(palette.text_primary_rgb)),
            );

        // Five-source selector (`y: 72`, `height: 40`, Liquid Glass segmented pill)
        let share_pad = (layout::SHARE_SOURCES_OUTER_PADDING - 1.0).max(0.0);
        let indicator_x = share_pad + frame.share_source_indicator_x * sd.source_cell_width;
        let mut source_bar = div()
            .id("lf-online-pl-share-sources")
            .role(Role::Group)
            .track_focus(&self.source_tabs_focus)
            .tab_index(0)
            .absolute()
            .left(px(sd.source_tabs.x))
            .top(px(sd.source_tabs.y))
            .w(px(sd.source_tabs.width))
            .h(px(sd.source_tabs.height))
            .rounded_full()
            .overflow_hidden()
            .backdrop_filter(Material::GlassPill.filters())
            .bg(glass::pill_tint(dark, false))
            .border_1()
            .border_color(glass::rim_border(dark))
            .shadow(vec![glass::pill_shadow(dark)])
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                let key = ev.keystroke.key.as_str();
                let delta = match key {
                    "left" => -1_i32,
                    "right" => 1_i32,
                    _ => return,
                };
                let now = this.now_ms();
                let mut b = this.bridge.borrow_mut();
                let cur = b.model.share_source().index() as i32;
                let next_idx = (cur + delta).clamp(0, (PROVIDERS.len() - 1) as i32) as usize;
                if let Some(p) = OnlinePlaylistProvider::from_index(next_idx) {
                    if b.model.select_share_source(p, now) {
                        cx.stop_propagation();
                        cx.notify();
                    }
                }
            }))
            .child(
                div()
                    .absolute()
                    .left(px(indicator_x))
                    .top(px(share_pad))
                    .w(px(sd.source_cell_width))
                    .h(px(layout::SHARE_SOURCES_CELL_HEIGHT))
                    .rounded(px(layout::SHARE_SOURCES_CELL_RADIUS))
                    .bg(glass::pill_tint(dark, true))
                    .border_1()
                    .border_color(active_border)
                    .shadow_sm(),
            );
        for provider in PROVIDERS {
            let selected = share_source == provider;
            let cell_x = share_pad + provider.index() as f32 * sd.source_cell_width;
            let label = snapshot.provider_label(provider).to_owned();
            source_bar = source_bar.child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "lf-online-pl-share-src-{}",
                        provider.id()
                    ))))
                    .role(Role::Button)
                    .absolute()
                    .left(px(cell_x))
                    .top(px(share_pad))
                    .w(px(sd.source_cell_width))
                    .h(px(layout::SHARE_SOURCES_CELL_HEIGHT))
                    .rounded(px(layout::SHARE_SOURCES_CELL_RADIUS))
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(4.0))
                    .cursor_pointer()
                    .when(!selected, |d| {
                        d.hover(move |h| h.bg(hover_tint))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let now = this.now_ms();
                        if this
                            .bridge
                            .borrow_mut()
                            .model
                            .select_share_source(provider, now)
                        {
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(layout::MODE_TABS_FONT_SIZE))
                            .font_weight(if selected {
                                FontWeight::BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(rgb(if selected {
                                palette.text_primary_rgb
                            } else {
                                palette.text_secondary_rgb
                            }))
                            .child(label),
                    ),
            );
        }

        // Link input field (`y: 128`, `height: 44`, `radius: 14`, translucent inset well)
        let link_box = div()
            .id("lf-online-pl-share-link-box")
            .absolute()
            .left(px(sd.link_input.x))
            .top(px(sd.link_input.y))
            .w(px(sd.link_input.width))
            .h(px(sd.link_input.height))
            .px(px(layout::SHARE_LINK_PAD_X))
            .rounded(px(layout::SHARE_LINK_RADIUS))
            .bg(if dark {
                rgba(0x0b0f14_4a)
            } else {
                rgba(0xffffff_9c)
            })
            .border_1()
            .border_color(input_border)
            .flex()
            .items_center()
            .text_size(px(layout::SHARE_LINK_FONT_SIZE))
            .text_color(rgb(palette.text_primary_rgb))
            .child(
                div()
                    .w_full()
                    .line_height(px(18.0))
                    .child(self.link_input.clone()),
            );

        // Action buttons (`取消` + `打开歌单`)
        let cancel_btn = div()
            .id("lf-online-pl-share-cancel")
            .role(Role::Button)
            .track_focus(&self.cancel_btn_focus)
            .tab_index(0)
            .h(px(layout::SHARE_BUTTON_HEIGHT))
            .min_w(px(layout::SHARE_BUTTON_MIN_WIDTH))
            .px(px(16.0))
            .rounded_full()
            .overflow_hidden()
            .backdrop_filter(Material::GlassControl.filters())
            .bg(glass::pill_tint(dark, false))
            .border_1()
            .border_color(glass::rim_border(dark))
            .shadow(vec![glass::pill_shadow(dark)])
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |h| h.bg(hover_tint))
            .on_hover(cx.listener(|this, yes: &bool, _, cx| {
                let now = this.now_ms();
                this.bridge
                    .borrow_mut()
                    .model
                    .set_cancel_button_pointer(*yes, false, now);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let now = this.now_ms();
                    this.bridge
                        .borrow_mut()
                        .model
                        .set_cancel_button_pointer(true, true, now);
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let now = this.now_ms();
                    this.bridge
                        .borrow_mut()
                        .model
                        .set_cancel_button_pointer(true, false, now);
                    cx.notify();
                }),
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.request_share_close(window, cx);
            }))
            .child(
                div()
                    .whitespace_nowrap()
                    .text_size(px(layout::SHARE_BTN_FONT_SIZE))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(palette.text_primary_rgb))
                    .child(copy.cancel),
            );

        let submit_btn = div()
            .id("lf-online-pl-share-submit")
            .role(Role::Button)
            .track_focus(&self.submit_btn_focus)
            .when(submit_enabled, |d| d.tab_index(0).cursor_pointer())
            .when(!submit_enabled, |d| {
                d.opacity(layout::SHARE_SUBMIT_DISABLED_OPACITY)
                    .cursor_default()
            })
            .h(px(layout::SHARE_BUTTON_HEIGHT))
            .min_w(px(layout::SHARE_BUTTON_MIN_WIDTH))
            .px(px(16.0))
            .rounded_full()
            .overflow_hidden()
            .backdrop_filter(Material::GlassControl.filters())
            .bg(accent_bg)
            .border_1()
            .border_color(rgba(0xffffff_48))
            .shadow_sm()
            .flex()
            .items_center()
            .justify_center()
            .on_hover(cx.listener(|this, yes: &bool, _, cx| {
                let now = this.now_ms();
                this.bridge
                    .borrow_mut()
                    .model
                    .set_submit_button_pointer(*yes, false, now);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let now = this.now_ms();
                    this.bridge
                        .borrow_mut()
                        .model
                        .set_submit_button_pointer(true, true, now);
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let now = this.now_ms();
                    this.bridge
                        .borrow_mut()
                        .model
                        .set_submit_button_pointer(true, false, now);
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                if submit_enabled {
                    this.submit_share_link(window, cx);
                }
            }))
            .child(
                div()
                    .whitespace_nowrap()
                    .text_size(px(layout::SHARE_BTN_FONT_SIZE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(accent_text)
                    .child(copy.open_playlist),
            );

        let card = div()
            .id("lf-online-pl-share-card")
            .role(Role::Dialog)
            .track_focus(&self.dialog_focus)
            .key_context("ListenFreeOnlinePlaylistShareDialog")
            .occlude()
            .w(px(sd.card.width))
            .h(px(sd.card.height))
            .p(px(layout::SHARE_DIALOG_PADDING))
            .rounded(px(24.0))
            .backdrop_filter(Material::Sheet.filters())
            .bg(Material::Sheet.tint(palette.modal_bg_rgba))
            .border_1()
            .border_color(glass::rim_border(dark))
            .shadow_lg()
            .on_any_mouse_down(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_scroll_wheel(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_action(cx.listener(|this, _: &CloseModal, window, cx| {
                this.request_share_close(window, cx);
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| {
                this.request_share_close(window, cx);
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|this, _: &PlayPause, _, cx| {
                // Keep Space inside the share modal from toggling playback.
                let _ = this;
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|this, _: &Activate, window, cx| {
                this.submit_share_link(window, cx);
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(Self::handle_page_key_down))
            .child(
                div()
                    .relative()
                    .w_full()
                    .h_full()
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .text_size(px(layout::SHARE_TITLE_FONT_SIZE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.text_primary_rgb))
                            .child(copy.share_title),
                    )
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(layout::SHARE_DESC_Y))
                            .text_size(px(layout::SHARE_DESC_FONT_SIZE))
                            .text_color(rgb(palette.text_secondary_rgb))
                            .child(copy.share_desc),
                    )
                    .child(close_btn)
                    .child(source_bar)
                    .child(link_box)
                    .child(
                        div()
                            .absolute()
                            .right_0()
                            .bottom_0()
                            .flex()
                            .flex_row()
                            .gap(px(layout::SHARE_BUTTONS_SPACING))
                            .child(cancel_btn)
                            .child(submit_btn),
                    ),
            );

        anchored()
            .position(point(px(0.0), px(0.0)))
            .child(deferred(
                div()
                    .id("lf-online-pl-share-overlay")
                    .occlude()
                    .w(px(page_layout.page_width))
                    .h(px(page_layout.page_height))
                    .rounded(px(layout::SHARE_DIALOG_SCRIM_RADIUS))
                    .bg(rgba(palette.modal_scrim_rgba))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_scroll_wheel(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            let _ = generation;
                            this.request_share_close(window, cx);
                        }),
                    )
                    .child(card),
            ))
            .into_any_element()
    }
}

impl Render for ListenFreeOnlinePlaylists {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now_ms = self.now_ms();
        if !self.entered_started {
            self.entered_started = true;
            self.bridge.borrow_mut().model.mark_entered(now_ms);
        }

        let host_reduced = reduced_motion_enabled(cx);
        let (
            snapshot,
            palette,
            frame,
            empty_state,
            pending_share_open,
            pending_share_ret,
            pending_filter_open,
            pending_filter_ret,
        ) = {
            let mut b = self.bridge.borrow_mut();
            b.model.set_host_reduced_motion(host_reduced);
            let frame = b.model.advance_motion(now_ms);
            let snap = b.model.snapshot().clone();
            let pal = OnlinePlaylistPalette::for_theme(
                snap.theme.dark_mode,
                snap.theme.canvas_dark,
            );
            let empty = b.model.empty_state().clone();
            let so = b.model.take_pending_share_open_focus();
            let sr = b.model.take_pending_share_return_focus();
            let fo = b.model.take_pending_filter_open_focus();
            let fr = b.model.take_pending_filter_return_focus();
            (snap, pal, frame, empty, so, sr, fo, fr)
        };

        if frame.animating {
            window.request_animation_frame();
        }

        // Apply modal active flag & focus-return choreography cleanly via `window.defer`.
        if snapshot.share_open {
            if let Some(modal_active) = cx.try_global::<ModalActive>() {
                modal_active.mark(window.window_handle().window_id());
            }
            if pending_share_open {
                let focus = self.link_input_focus.clone();
                let muted = palette::IntoColor::into_color(rgb(palette.text_muted_rgb));
                self.link_input.update(cx, |input, cx| {
                    input.set_placeholder_contrast(muted, muted, cx);
                });
                window.defer(cx, move |window, cx| {
                    focus.focus(window, cx);
                });
            }
        } else if pending_share_ret {
            let ret = self.share_btn_focus.clone();
            window.defer(cx, move |window, cx| {
                ret.focus(window, cx);
            });
        }

        if pending_filter_open {
            let focus = self.filter_popover_focus.clone();
            window.defer(cx, move |window, cx| {
                focus.focus(window, cx);
            });
        } else if pending_filter_ret {
            let ret = self.filter_btn_focus.clone();
            window.defer(cx, move |window, cx| {
                ret.focus(window, cx);
            });
        }

        let (vw, vh) = self.page_size;
        let weak_probe = cx.entity().downgrade();
        let probe = div().absolute().inset_0().child(
            gpui::canvas(
                |b, _, _| (f32::from(b.size.width), f32::from(b.size.height)),
                move |_, (w, h), _, cx| {
                    if (w - vw).abs() > 0.5 || (h - vh).abs() > 0.5 {
                        let weak = weak_probe.clone();
                        cx.defer(move |cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.page_size = (w, h);
                                cx.notify();
                            });
                        });
                    }
                },
            )
            .size_full(),
        );
        let dpr = window.scale_factor();
        let page_layout = layout::compute_page_layout(vw, vh, frame.toolbar_y, frame.popover_y);
        self.bridge.borrow_mut().model.set_last_layout(page_layout);

        let status_text = snapshot.status_text();
        let copy = snapshot.locale.copy();
        let toolbar = self.render_toolbar(&snapshot, palette, &page_layout, &frame, cx);
        let base_handle = self.scroll_handle.0.borrow().base_handle.clone();
        let grid_el = OnlinePlaylistVirtualGrid {
            id: ElementId::Name(SharedString::from("lf-online-pl-grid")),
            bridge: self.bridge.clone(),
            scroll_handle: self.scroll_handle.clone(),
            artwork_renderer: self.artwork_renderer.clone(),
            on_event: self.on_event.clone(),
            page_layout,
            dpr,
            entity: cx.entity().downgrade(),
            interactivity: Interactivity::new(),
        }
        .track_scroll(&base_handle);

        let mut root = div()
            .id(self.id.clone())
            .role(Role::Region)
            .track_focus(&self.page_focus)
            .key_context("ListenFreeOnlinePlaylists")
            .relative()
            .w_full()
            .h_full()
            .overflow_hidden()
            .on_key_down(cx.listener(Self::handle_page_key_down))
            .child(probe)
            // Grid below toolbar & popovers (`PlaylistPage.qml:189-220`)
            .child(
                div()
                    .absolute()
                    .left(px(page_layout.grid.x))
                    .top(px(page_layout.grid.y))
                    .w(px(page_layout.grid.width))
                    .h(px(page_layout.grid.height))
                    .child(grid_el),
            )
            // Status line (`x: 22`, `y: 65`, `12px`)
            .child(
                div()
                    .absolute()
                    .left(px(page_layout.status.x))
                    .top(px(page_layout.status.y))
                    .w(px(page_layout.status.width))
                    .h(px(page_layout.status.height))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(layout::STATUS_FONT_SIZE))
                    .text_color(rgb(palette.canvas_secondary_rgb))
                    .child(status_text),
            )
            // Toolbar (`z: 12`)
            .child(toolbar);

        // Non-interactive centered empty / no-results state (`PlaylistPage.qml:183-188`)
        let empty_msg = match empty_state {
            OnlinePlaylistEmptyState::None => None,
            OnlinePlaylistEmptyState::FilterNoResults(ref term) => Some(format!(
                "{}{}{}",
                copy.no_results_prefix, term, copy.no_results_suffix
            )),
            OnlinePlaylistEmptyState::FavoritesEmpty => Some(copy.favorites_empty.to_owned()),
            OnlinePlaylistEmptyState::CatalogEmpty => Some(copy.catalog_empty.to_owned()),
        };
        if let Some(msg) = empty_msg {
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(24.0))
                    .child(
                        div()
                            .text_size(px(layout::EMPTY_STATE_FONT_SIZE))
                            .text_color(rgb(palette.canvas_secondary_rgb))
                            .child(msg),
                    ),
            );
        }

        // Filter popover (`z: 18/20`)
        if frame.popover_visible {
            root = root.child(self.render_filter_popover(
                &snapshot,
                palette,
                &page_layout,
                &frame,
                cx,
            ));
        }

        // Five-source share modal overlay
        if snapshot.share_open {
            let vp = window.viewport_size();
            let modal_layout = layout::compute_page_layout(
                vp.width.into(),
                vp.height.into(),
                frame.toolbar_y,
                frame.popover_y,
            );
            root = root.child(self.render_share_dialog(
                &snapshot,
                palette,
                &modal_layout,
                &frame,
                window,
                cx,
            ));
        }

        root
    }
}

// ---------------------------------------------------------------------------
// Virtualized five-column `ArtworkTile` grid (`PlaylistPage.qml:189-220`)
// ---------------------------------------------------------------------------

struct GridFrameState {
    items: Vec<AnyElement>,
}

struct OnlinePlaylistVirtualGrid {
    id: ElementId,
    bridge: Rc<RefCell<PlaylistBridge>>,
    scroll_handle: UniformListScrollHandle,
    artwork_renderer: Option<OnlinePlaylistArtworkRenderer>,
    on_event: Option<OnlinePlaylistEventHandler>,
    page_layout: OnlinePlaylistPageLayout,
    dpr: f32,
    entity: WeakEntity<ListenFreeOnlinePlaylists>,
    interactivity: Interactivity,
}

impl IntoElement for OnlinePlaylistVirtualGrid {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl InteractiveElement for OnlinePlaylistVirtualGrid {
    fn interactivity(&mut self) -> &mut Interactivity {
        &mut self.interactivity
    }
}
impl StatefulInteractiveElement for OnlinePlaylistVirtualGrid {}

impl Element for OnlinePlaylistVirtualGrid {
    type RequestLayoutState = GridFrameState;
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.interactivity.element_id = Some(self.id.clone());
        self.interactivity.base_style.overflow.y = Some(Overflow::Scroll);
        self.interactivity.base_style.overflow.x = Some(Overflow::Hidden);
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
        (layout_id, GridFrameState { items: Vec::new() })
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
        let mut pl = self.page_layout;
        pl.grid = OnlinePlaylistRect::new(
            pl.grid.x,
            pl.grid.y,
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
        );
        pl.metrics = layout::compute_grid_metrics(pl.grid.width, pl.grid.height);

        let (snapshot, palette, item_count, total_h) = {
            let b = self.bridge.borrow();
            let snap = b.model.snapshot().clone();
            let pal = OnlinePlaylistPalette::for_theme(
                snap.theme.dark_mode,
                snap.theme.canvas_dark,
            );
            let count = b.model.filtered_count();
            let total = layout::total_scroll_height(count, GRID_COLUMNS, pl.metrics.cell_height);
            (snap, pal, count, total)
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

                let visible = layout::compute_visible_window(
                    clamped_y,
                    pl.grid.height,
                    pl.metrics.cell_height,
                    item_count,
                    GRID_COLUMNS,
                );
                let content_mask = ContentMask { bounds };
                let source_px =
                    layout::resolve_source_pixel_size(layout::TILE_SOURCE_PIXEL_SIZE, dpr);

                window.with_content_mask(Some(content_mask), |window| {
                    for row in visible.prefetch_rows {
                        for visible_idx in layout::row_item_range(row, item_count, GRID_COLUMNS) {
                            let Some(cell) =
                                layout::cell_rect(&pl.metrics, visible_idx, item_count)
                            else {
                                continue;
                            };
                            let (item, key, tile_scale, is_selected) = {
                                let b = bridge_rc.borrow();
                                let Some(it) = b.model.filtered_item(visible_idx) else {
                                    continue;
                                };
                                let k = it.id.canonical_key();
                                let sc = b.model.tile_scale(&k);
                                let sel = b.model.selected_item_key() == Some(k.as_str());
                                (it.clone(), k, sc, sel)
                            };
                            let mut el = render_artwork_tile(
                                &item,
                                key,
                                visible_idx,
                                &pl,
                                tile_scale,
                                is_selected,
                                source_px,
                                snapshot.generation,
                                palette,
                                artwork_renderer.clone(),
                                on_event.clone(),
                                entity.clone(),
                            );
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

#[allow(clippy::too_many_arguments)]
fn render_artwork_tile(
    item: &OnlinePlaylistItem,
    canonical_key: String,
    visible_index: usize,
    page_layout: &OnlinePlaylistPageLayout,
    tile_scale: f32,
    is_selected: bool,
    source_pixel_size: u32,
    generation: u64,
    palette: OnlinePlaylistPalette,
    artwork_renderer: Option<OnlinePlaylistArtworkRenderer>,
    on_event: Option<OnlinePlaylistEventHandler>,
    entity: WeakEntity<ListenFreeOnlinePlaylists>,
) -> AnyElement {
    let base_size = page_layout.metrics.tile_size;
    let cover_size = (base_size * tile_scale).max(0.0);
    let cover_radius = cover_size / layout::TILE_COVER_RADIUS_DIVISOR;
    let tile_h = cover_size + layout::TILE_TEXT_ALLOWANCE;
    let ent_hover = entity.clone();
    let ent_down = entity.clone();
    let ent_up = entity.clone();
    let ent_click = entity;
    let k_hover = canonical_key.clone();
    let k_down = canonical_key.clone();
    let k_up = canonical_key.clone();
    let id_click = item.id.clone();
    let element_key = format!("lf-online-pl-card-{visible_index}-{canonical_key}");
    let title = item.title.clone();
    let subtitle = item.subtitle.clone();
    let pl_copy = *page_layout;

    let cover_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>> =
        std::rc::Rc::new(std::cell::Cell::new(None));
    let cover_probe = cover_bounds.clone();
    div()
        .w_full()
        .h_full()
        .flex()
        .justify_center()
        .items_start()
        .child(
            div()
                .id(ElementId::Name(SharedString::from(element_key.clone())))
                .role(Role::Button)
                .relative()
                .w(px(cover_size))
                .h(px(tile_h))
                .cursor_pointer()
                .on_hover(move |yes, _, cx| {
                    let _ = ent_hover.update(cx, |this, cx| {
                        let now = this.now_ms();
                        this.bridge
                            .borrow_mut()
                            .model
                            .set_item_hovered(if *yes { Some(k_hover.clone()) } else { None }, now);
                        cx.notify();
                    });
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let _ = ent_down.update(cx, |this, cx| {
                        let now = this.now_ms();
                        this.bridge
                            .borrow_mut()
                            .model
                            .set_item_pressed(Some(k_down.clone()), now);
                        cx.notify();
                    });
                })
                .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                    let _ = ent_up.update(cx, |this, cx| {
                        let now = this.now_ms();
                        let cur = this
                            .bridge
                            .borrow()
                            .model
                            .hovered_item_key()
                            .map(str::to_owned);
                        if cur.as_deref() == Some(k_up.as_str()) || cur.is_none() {
                            this.bridge.borrow_mut().model.set_item_pressed(None, now);
                            cx.notify();
                        }
                    });
                })
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    crate::ui::library::collection_morph::remember_clicked_cover_bounds(
                        cover_bounds.get(),
                        cover_radius,
                        cx,
                    );
                    let Ok(Some((handler, event))) = ent_click.update(cx, |this, _| {
                        let raw_y: f32 =
                            (-this.scroll_handle.0.borrow().base_handle.offset().y).into();
                        let mut b = this.bridge.borrow_mut();
                        b.model.set_scroll_y(raw_y);
                        let ev = b
                            .model
                            .resolve_collection_activated(&id_click, &pl_copy, generation)?;
                        Some((on_event.clone()?, ev))
                    }) else {
                        return;
                    };
                    handler(event, window, cx);
                })
                // Bare cover placeholder inset 1px behind artwork to avoid rounded-corner AA halo
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .size(px(cover_size))
                        .rounded(px(cover_radius))
                        .when(is_selected, |d| {
                            d.border_1().border_color(rgb(palette.accent_rgb))
                        })
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .left(px(1.0))
                                .top(px(1.0))
                                .right(px(1.0))
                                .bottom(px(1.0))
                                .rounded(px((cover_radius - 1.0).max(0.0)))
                                .bg(rgb(palette.placeholder_bg_rgb))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    icon(LISTENFREE_MUSIC)
                                        .size(px(layout::placeholder_glyph_size(cover_size)))
                                        .text_color(rgba(palette.placeholder_glyph_rgba)),
                                ),
                        )
                        .child(div().absolute().inset_0().child(HostArtworkMount {
                            renderer: artwork_renderer,
                            item_id: item.id.clone(),
                            resource_key: item.artwork_key().map(str::to_owned),
                            element_key,
                            visual_size: cover_size,
                            corner_radius: cover_radius,
                            source_pixel_size,
                        }))
                        .child(
                            gpui::canvas(|_, _, _| (), move |bounds, _, _, _| {
                                cover_probe.set(Some(bounds));
                            })
                            .absolute()
                            .inset_0(),
                        ),
                )
                // Title (`y: size + 7`, `13px`, `Medium`, centered ellipsis)
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(cover_size + layout::TILE_TITLE_Y_OFFSET))
                        .w(px(cover_size))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_center()
                        .text_size(px(layout::TILE_TITLE_FONT_SIZE))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.canvas_text_rgb))
                        .child(title),
                )
                // Subtitle (`y: size + 26`, `10px`, centered ellipsis)
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(cover_size + layout::TILE_SUBTITLE_Y_OFFSET))
                        .w(px(cover_size))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_center()
                        .text_size(px(layout::TILE_SUBTITLE_FONT_SIZE))
                        .text_color(rgb(palette.canvas_secondary_rgb))
                        .child(subtitle),
                ),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Opaque host artwork mount
// ---------------------------------------------------------------------------

struct HostArtworkMount {
    renderer: Option<OnlinePlaylistArtworkRenderer>,
    item_id: OnlinePlaylistId,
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
            OnlinePlaylistArtworkRequest {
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
