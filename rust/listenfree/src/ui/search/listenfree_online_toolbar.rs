//! Formal GPUI product components for ListenFree's original `SearchPage`
//! platform/category toolbars and inline pagination footer.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SearchPage.qml` (lines 13-199)
//! - `music_player_desktop/components/SegmentedTabBar.qml` (lines 8-93)
//! - `music_player_desktop/components/GlassSurface.qml` (lines 10-101)
//! - `music_player_desktop/components/AppTheme.qml` (lines 56-86, 99, 106)
//! - `music_player_desktop/AppShell.qml` (lines 269-273, `source.nameStyle`)
//!
//! Integration boundaries & honest differences:
//! - **Controlled widget (no network, persistence, or routing)**: hosts inject
//!   [`OnlineSearchToolbarState`] and handle [`OnlineSearchToolbarEvent`] via
//!   `set_on_event`. Global cross-library `SearchView` / `SearchModel` is untouched.
//! - **Static surface (NOT live Liquid Glass)**: `ToolbarGlass` renders the exact
//!   QML `tint` + `tintStrength` capsule fill and `1px` drop-shadow offset
//!   without claiming live `ShaderEffectSource` / `MultiEffect` backdrop blur;
//!   Dot can swap in the shared glass backdrop layer during integration.
//! - **Why not `meliora_ui_core::components::segmented_control`**: that shared
//!   control lacks sliding pill animation (`220ms` Bezier `[0.77, 0, 0.175, 1]`),
//!   borderless transparent capsule framing, `dark_mode`/`canvas_dark` token
//!   split, and exact `28px`/`36px`/`4px` geometry.
//! - **Zero idle redraws**: `window.request_animation_frame()` is scheduled only
//!   while a tab indicator slide or pagination button press scale is active.
//! - **Verification status**: `layout.rs` and `tests.rs` are verified standalone
//!   under `rustc --edition=2024 --test -D warnings`. This GPUI module has NOT
//!   been compiled in this offline environment (no crates.io/rustup access or
//!   cargo cache) and requires Dot's workspace / Windows MSVC build.

pub mod layout;
#[cfg(test)]
mod tests;

use std::{rc::Rc, time::Instant};

use gpui::{
    App, Context, Div, ElementId, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window,
    div, prelude::FluentBuilder, px, rgb, rgba,
};

use crate::ui::util::reduced_motion_enabled;

use self::layout::ValueAnimator;
pub use self::layout::{
    OnlineSearchPalette, OnlineSearchToolbarState, PageButton, PageButtonKind, PlatformNameStyle,
    SearchCategory, SearchPlatform, TabBarGeometry, ToolbarsGeometry,
};

/// Controlled events emitted upward to Dot's online search host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnlineSearchToolbarEvent {
    PlatformSelected(SearchPlatform),
    CategorySelected(SearchCategory),
    PageRequested(u32),
}

/// Event callback wrapped in `Rc` so it can be cloned out safely before calling
/// back into the host (which may immediately call `sync_state`).
pub type OnlineSearchToolbarEventHandler =
    Rc<dyn Fn(OnlineSearchToolbarEvent, &mut Window, &mut App) + 'static>;

fn capsule_surface(width: f32, height: f32, radius: f32, palette: OnlineSearchPalette) -> Div {
    // Static QML surface placeholder (`SearchPage.qml:39-49`); real backdrop
    // blur/refraction awaits Dot's shared Liquid Glass pipeline.
    div()
        .relative()
        .w(px(width))
        .h(px(height))
        .child(
            div()
                .absolute()
                .left(px(0.0))
                .top(px(layout::GLASS_SHADOW_OFFSET_Y))
                .w(px(width))
                .h(px(height))
                .rounded(px(radius))
                .bg(rgba(palette.toolbar_glass_shadow_rgba)),
        )
        .child(
            div()
                .relative()
                .w(px(width))
                .h(px(height))
                .rounded(px(radius))
                .overflow_hidden()
                .bg(rgba(palette.toolbar_glass_tint_rgba)),
        )
}

fn render_tab_bar<T: Copy + 'static>(
    bar_id: ElementId,
    cell_prefix: &'static str,
    geom: TabBarGeometry,
    items: &'static [T],
    label_of: impl Fn(T) -> &'static str,
    palette: OnlineSearchPalette,
    indicator_x: f32,
    controls_enabled: bool,
    entity: WeakEntity<ListenFreeOnlineSearchToolbars>,
    make_event: impl Fn(&ListenFreeOnlineSearchToolbars, T) -> Option<OnlineSearchToolbarEvent>
    + Copy
    + 'static,
) -> impl IntoElement {
    let mut row = div()
        .absolute()
        .left(px(layout::TAB_OUTER_PADDING))
        .top(px(layout::TAB_OUTER_PADDING))
        .flex()
        .items_center();

    for (i, &item) in items.iter().enumerate() {
        let is_selected = i == geom.selected_index;
        let entity_click = entity.clone();
        let hover_bg = palette.tab_hover_bg_rgba;
        let label_color = if is_selected {
            palette.tab_selected_text_rgb
        } else {
            palette.tab_text_rgb
        };
        let weight = if is_selected {
            FontWeight::BOLD
        } else {
            FontWeight::MEDIUM
        };

        let cell = div()
            .id(ElementId::named_usize(cell_prefix, i))
            .flex_shrink_0()
            .w(px(geom.cell_width))
            .h(px(layout::TAB_CELL_HEIGHT))
            .rounded(px(layout::TAB_CELL_RADIUS))
            .px(px(layout::TAB_LABEL_H_PADDING))
            .flex()
            .items_center()
            .justify_center()
            .when(!is_selected && controls_enabled, |this| {
                this.cursor_pointer().hover(move |s| s.bg(rgba(hover_bg)))
            })
            .when(is_selected && controls_enabled, |this| {
                this.cursor_pointer()
            })
            .when(controls_enabled, |this| {
                this.on_click(move |_, window, cx| {
                    let Ok(Some((handler, event))) = entity_click.update(cx, |this, _| {
                        let event = make_event(this, item)?;
                        let handler = this.on_event.clone()?;
                        Some((handler, event))
                    }) else {
                        return;
                    };
                    handler(event, window, cx);
                })
            })
            .child(
                div()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(layout::TAB_FONT_SIZE))
                    .font_weight(weight)
                    .text_color(rgb(label_color))
                    .when(cfg!(target_os = "windows"), |this| {
                        this.font_family(layout::FONT_FAMILY_WINDOWS)
                    })
                    .child(label_of(item)),
            );

        row = row.child(cell);
    }

    div()
        .id(bar_id)
        .absolute()
        .left(px(geom.bounds.x))
        .top(px(geom.bounds.y))
        .w(px(geom.bounds.width))
        .h(px(geom.bounds.height))
        .child(
            div()
                .absolute()
                .left(px(0.0))
                .top(px(layout::GLASS_SHADOW_OFFSET_Y))
                .w(px(geom.bounds.width))
                .h(px(geom.bounds.height))
                .rounded(px(layout::TOOLBAR_RADIUS))
                .bg(rgba(palette.toolbar_glass_shadow_rgba)),
        )
        .child(
            div()
                .relative()
                .w(px(geom.bounds.width))
                .h(px(geom.bounds.height))
                .rounded(px(layout::TOOLBAR_RADIUS))
                .overflow_hidden()
                .bg(rgba(palette.toolbar_glass_tint_rgba))
                .child(
                    div()
                        .absolute()
                        .left(px(indicator_x))
                        .top(px(layout::TAB_OUTER_PADDING))
                        .w(px(geom.cell_width))
                        .h(px(layout::TAB_CELL_HEIGHT))
                        .rounded(px(layout::TAB_CELL_RADIUS))
                        .bg(rgba(palette.tab_selected_bg_rgba)),
                )
                .child(row),
        )
}

/// Top row hosting `searchPlatformToolbar` (left) and `searchCategoryToolbar`
/// (right) following `SearchPage.qml:59-85`.
pub struct ListenFreeOnlineSearchToolbars {
    id: ElementId,
    state: OnlineSearchToolbarState,
    page_width_override: Option<f32>,
    platform_anim: ValueAnimator,
    category_anim: ValueAnimator,
    origin_instant: Instant,
    on_event: Option<OnlineSearchToolbarEventHandler>,
}

impl ListenFreeOnlineSearchToolbars {
    pub fn new(state: OnlineSearchToolbarState, _cx: &mut Context<Self>) -> Self {
        let p_idx = state.selected_platform_index() as f32;
        let c_idx = state.selected_category_index() as f32;
        Self {
            id: ElementId::Name(SharedString::from("listenfree-search-toolbars")),
            state,
            page_width_override: None,
            platform_anim: ValueAnimator::new(p_idx, true),
            category_anim: ValueAnimator::new(c_idx, true),
            origin_instant: Instant::now(),
            on_event: None,
        }
    }

    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn set_on_event(&mut self, handler: OnlineSearchToolbarEventHandler) {
        self.on_event = Some(handler);
    }

    /// Sets the host content pane width; `None` falls back to `window.viewport_size().width`.
    pub fn set_page_width(&mut self, width: Option<f32>, cx: &mut Context<Self>) {
        if self.page_width_override != width {
            self.page_width_override = width;
            cx.notify();
        }
    }

    pub fn state(&self) -> &OnlineSearchToolbarState {
        &self.state
    }

    pub fn sync_state(&mut self, next: OnlineSearchToolbarState, cx: &mut Context<Self>) {
        let prev_p_count = self.state.visible_platforms().len();
        let prev_p_idx = self.state.selected_platform_index();
        let prev_c_count = self.state.visible_categories().len();
        let prev_c_idx = self.state.selected_category_index();

        let next_p_count = next.visible_platforms().len();
        let next_p_idx = next.selected_platform_index();
        let next_c_count = next.visible_categories().len();
        let next_c_idx = next.selected_category_index();

        let motion_active = next.motion_active() && !reduced_motion_enabled(cx);
        let now_ms = self.now_ms();
        let bright = next.bright_motion_style;

        if prev_p_count != next_p_count || !motion_active {
            self.platform_anim.snap(next_p_idx as f32);
        } else if prev_p_idx != next_p_idx {
            let _ = self.platform_anim.set_target(
                next_p_idx as f32,
                now_ms,
                layout::TAB_SLIDE_ANIM_BASE_MS,
                next.motion_enabled,
                bright,
                next.reduced_motion,
            );
        }

        if prev_c_count != next_c_count || !motion_active {
            self.category_anim.snap(next_c_idx as f32);
        } else if prev_c_idx != next_c_idx {
            let _ = self.category_anim.set_target(
                next_c_idx as f32,
                now_ms,
                layout::TAB_SLIDE_ANIM_BASE_MS,
                next.motion_enabled,
                bright,
                next.reduced_motion,
            );
        }

        self.state = next;
        cx.notify();
    }

    fn now_ms(&self) -> f64 {
        self.origin_instant.elapsed().as_secs_f64() * 1000.0
    }
}

impl Render for ListenFreeOnlineSearchToolbars {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport_w: f32 = window.viewport_size().width.into();
        let page_width = self.page_width_override.unwrap_or(viewport_w);
        let geom = layout::compute_toolbars_geometry(page_width, &self.state);
        let palette = self.state.palette();
        let name_style = self.state.name_style;
        let controls_enabled = self.state.controls_enabled;

        let motion_active = self.state.motion_active() && !reduced_motion_enabled(cx);
        if !motion_active {
            self.platform_anim
                .snap(geom.platforms.selected_index as f32);
            self.category_anim
                .snap(geom.categories.selected_index as f32);
        }
        let now_ms = self.now_ms();
        let (p_visual, p_animating) = self.platform_anim.advance(now_ms);
        let (c_visual, c_animating) = self.category_anim.advance(now_ms);
        if p_animating || c_animating {
            window.request_animation_frame();
        }

        let entity = cx.entity().downgrade();
        let platforms_bar = render_tab_bar(
            ElementId::from((self.id.clone(), SharedString::from("platforms"))),
            "lf-search-platform",
            geom.platforms,
            self.state.visible_platforms(),
            move |p| p.label(name_style),
            palette,
            geom.platforms.indicator_x_for(p_visual),
            controls_enabled,
            entity.clone(),
            |this, p| {
                this.state
                    .resolve_platform_click(p)
                    .map(OnlineSearchToolbarEvent::PlatformSelected)
            },
        );
        let categories_bar = render_tab_bar(
            ElementId::from((self.id.clone(), SharedString::from("categories"))),
            "lf-search-category",
            geom.categories,
            self.state.visible_categories(),
            SearchCategory::label,
            palette,
            geom.categories.indicator_x_for(c_visual),
            controls_enabled,
            entity,
            |this, c| {
                this.state
                    .resolve_category_click(c)
                    .map(OnlineSearchToolbarEvent::CategorySelected)
            },
        );

        div()
            .id(self.id.clone())
            .relative()
            .w(px(geom.page_width))
            .h(px(geom.content_top_y))
            .child(platforms_bar)
            .child(categories_bar)
    }
}

/// Inline pagination footer (`searchInlineFooter` + `searchPaginationToolbar`)
/// following `SearchPage.qml:125-184`. Hidden when `!state.should_show_footer()`.
pub struct ListenFreeOnlineSearchFooter {
    id: ElementId,
    state: OnlineSearchToolbarState,
    page_width_override: Option<f32>,
    pressed_index: Option<usize>,
    scale_anims: [ValueAnimator; layout::MAX_PAGINATION_ITEMS],
    origin_instant: Instant,
    on_event: Option<OnlineSearchToolbarEventHandler>,
}

impl ListenFreeOnlineSearchFooter {
    pub fn new(state: OnlineSearchToolbarState, _cx: &mut Context<Self>) -> Self {
        Self {
            id: ElementId::Name(SharedString::from("listenfree-search-footer")),
            state,
            page_width_override: None,
            pressed_index: None,
            scale_anims: [ValueAnimator::new(1.0, false); layout::MAX_PAGINATION_ITEMS],
            origin_instant: Instant::now(),
            on_event: None,
        }
    }

    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn set_on_event(&mut self, handler: OnlineSearchToolbarEventHandler) {
        self.on_event = Some(handler);
    }

    pub fn set_page_width(&mut self, width: Option<f32>, cx: &mut Context<Self>) {
        if self.page_width_override != width {
            self.page_width_override = width;
            cx.notify();
        }
    }

    pub fn state(&self) -> &OnlineSearchToolbarState {
        &self.state
    }

    pub fn sync_state(&mut self, next: OnlineSearchToolbarState, cx: &mut Context<Self>) {
        let prev_buttons =
            layout::compute_pagination_items(self.state.current_page, self.state.page_count);
        let next_buttons = layout::compute_pagination_items(next.current_page, next.page_count);
        let motion_active = next.motion_active() && !reduced_motion_enabled(cx);

        if prev_buttons != next_buttons || !next.controls_enabled || !motion_active {
            self.pressed_index = None;
            for anim in &mut self.scale_anims {
                anim.snap(1.0);
            }
        }
        self.state = next;
        cx.notify();
    }

    fn now_ms(&self) -> f64 {
        self.origin_instant.elapsed().as_secs_f64() * 1000.0
    }

    fn set_pressed_slot(&mut self, idx: usize, pressed: bool, cx: &mut Context<Self>) {
        if idx >= layout::MAX_PAGINATION_ITEMS {
            return;
        }
        if pressed {
            self.pressed_index = Some(idx);
        } else if self.pressed_index == Some(idx) {
            self.pressed_index = None;
        } else if !pressed && !self.scale_anims[idx].is_animating() {
            return;
        }
        let target = if pressed {
            layout::PAGER_PRESSED_SCALE
        } else {
            1.0
        };
        let motion_enabled = self.state.motion_enabled;
        let bright = self.state.bright_motion_style;
        let reduced = self.state.reduced_motion || reduced_motion_enabled(cx);
        let _ = self.scale_anims[idx].set_target(
            target,
            self.now_ms(),
            layout::PAGER_SCALE_ANIM_BASE_MS,
            motion_enabled,
            bright,
            reduced,
        );
        cx.notify();
    }
}

impl Render for ListenFreeOnlineSearchFooter {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.state.should_show_footer() {
            return div().into_any_element();
        }

        let viewport_w: f32 = window.viewport_size().width.into();
        let page_width = self.page_width_override.unwrap_or(viewport_w);
        let footer = layout::compute_footer_geometry(page_width, &self.state);
        let palette = self.state.palette();
        let controls_enabled = self.state.controls_enabled;
        let motion_active = self.state.motion_active() && !reduced_motion_enabled(cx);

        let now_ms = self.now_ms();
        let mut still_animating = false;
        let mut scales = [1.0_f32; layout::MAX_PAGINATION_ITEMS];
        for (i, anim) in self.scale_anims.iter_mut().enumerate() {
            if !motion_active {
                let target = if self.pressed_index == Some(i) {
                    layout::PAGER_PRESSED_SCALE
                } else {
                    1.0
                };
                anim.snap(target);
                scales[i] = target;
            } else {
                let (v, active) = anim.advance(now_ms);
                scales[i] = v;
                still_animating |= active;
            }
        }
        if still_animating {
            window.request_animation_frame();
        }

        let mut button_row = div()
            .absolute()
            .left(px(layout::PAGER_H_PADDING))
            .top(px(layout::PAGER_V_PADDING))
            .flex()
            .items_center()
            .gap(px(layout::PAGER_BUTTON_SPACING));

        let entity = cx.entity().downgrade();
        for (i, &button) in footer.buttons.iter().enumerate() {
            let interactive = controls_enabled && button.enabled;
            let visual_size = layout::PAGER_BUTTON_SIZE * scales[i];
            let weight = if button.selected {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            };
            let entity_down = entity.clone();
            let entity_up = entity.clone();
            let entity_hover = entity.clone();
            let entity_click = entity.clone();
            let hover_bg = palette.pager_hover_bg_rgba;

            let pill = div()
                .id(ElementId::named_usize("lf-search-page-btn", i))
                .w(px(visual_size))
                .h(px(visual_size))
                .rounded(px(visual_size * 0.5))
                .flex()
                .items_center()
                .justify_center()
                .opacity(button.opacity)
                .when(button.selected, |this| {
                    this.bg(rgba(palette.pager_selected_bg_rgba))
                })
                .when(interactive, |this| {
                    this.cursor_pointer()
                        .when(!button.selected, |this| {
                            this.hover(move |s| s.bg(rgba(hover_bg)))
                        })
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            let _ = entity_down.update(cx, |this, cx| {
                                this.set_pressed_slot(i, true, cx);
                            });
                        })
                        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                            let _ = entity_up.update(cx, |this, cx| {
                                this.set_pressed_slot(i, false, cx);
                            });
                        })
                        .on_hover(move |hovered, _, cx| {
                            if !*hovered {
                                let _ = entity_hover.update(cx, |this, cx| {
                                    if this.pressed_index == Some(i) {
                                        this.set_pressed_slot(i, false, cx);
                                    }
                                });
                            }
                        })
                        .on_click(move |_, window, cx| {
                            let Ok(Some((handler, event))) = entity_click.update(cx, |this, _| {
                                let dest = this.state.resolve_page_click(button)?;
                                let handler = this.on_event.clone()?;
                                Some((handler, OnlineSearchToolbarEvent::PageRequested(dest)))
                            }) else {
                                return;
                            };
                            handler(event, window, cx);
                        })
                })
                .child(
                    div()
                        .text_size(px(button.kind.font_size()))
                        .font_weight(weight)
                        .text_color(rgb(palette.tab_text_rgb))
                        .when(cfg!(target_os = "windows"), |this| {
                            this.font_family(layout::FONT_FAMILY_WINDOWS)
                        })
                        .child(button.kind.format_label()),
                );

            button_row = button_row.child(
                div()
                    .flex_shrink_0()
                    .w(px(layout::PAGER_BUTTON_SIZE))
                    .h(px(layout::PAGER_BUTTON_SIZE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(pill),
            );
        }

        let pager = div()
            .absolute()
            .left(px(footer.pager.x))
            .top(px(footer.pager.y))
            .w(px(footer.pager.width))
            .h(px(footer.pager.height))
            .child(capsule_surface(
                footer.pager.width,
                footer.pager.height,
                layout::PAGER_RADIUS,
                palette,
            ))
            .child(button_row);

        let result_label = div()
            .absolute()
            .left(px(footer.result_count_left))
            .top(px(layout::PAGER_TOP_Y))
            .h(px(layout::PAGER_HEIGHT))
            .max_w(px(footer.result_count_max_width))
            .flex()
            .items_center()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(px(layout::FOOTER_RESULT_FONT_SIZE))
            .text_color(rgb(palette.canvas_secondary_rgb))
            .when(cfg!(target_os = "windows"), |this| {
                this.font_family(layout::FONT_FAMILY_WINDOWS)
            })
            .child(self.state.result_count_text());

        div()
            .id(self.id.clone())
            .relative()
            .w(px(footer.width))
            .h(px(footer.height))
            .child(result_label)
            .child(pager)
            .into_any_element()
    }
}
