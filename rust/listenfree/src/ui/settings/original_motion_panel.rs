//! Controlled GPUI component for ListenFree's original General / Display
//! settings cards (`animationSettings` and `refreshSettings`).
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml` (lines 12, 27-31, 62-63,
//!   196-199, 543, 584-715)
//! - `music_player_desktop/components/SegmentedTabBar.qml` (lines 8-93)
//! - `music_player_desktop/components/SettingsSwitch.qml` (lines 6-52)
//! - `music_player_desktop/components/AppTheme.qml` (lines 62, 76, 80-88,
//!   99, 106-107)
//! - `music_player_desktop/translations/en_US.json` (lines 60, 78, 151, 210,
//!   291, 294-297, 380, 509)
//!
//! Integration boundaries & honest differences:
//! - **Controlled widget (no persistence, no fake scheduler)**: hosts inject
//!   [`MotionPanelSnapshot`] (including [`MotionPanelCapabilities`]) and
//!   subscribe to [`MotionPanelIntent`] via [`OriginalMotionPanel::set_on_intent`].
//!   Values only update after the host confirms via [`Self::sync_snapshot`].
//! - **Unwired capabilities stay visible & disabled in place**: by default
//!   `ui.motionEnabled` is enabled (`true`) while `ui.motionStyle` and
//!   `ui.refreshRateLimit` are disabled (`false`) with honest tooltips until
//!   Dot wires the global duration scaler and animation/lyric frame limiter.
//! - **Strict original refresh domain**: exposes ONLY `60 / 90 / 120 Hz`
//!   (`60 Hz` default). The project's `165 Hz` hardware performance target is
//!   tracked separately and does not alter this original setting panel. Never
//!   changes OS display settings.
//! - **Typography delta**: GPUI CE `Div` does not expose `.letter_spacing(...)`,
//!   so QML's `font.letterSpacing: 0.3` on the 10px `"显示设置"` header is omitted.
//! - **Static surface (NOT final Liquid Glass)**: uses exact `SettingsPage.qml`
//!   / `AppTheme.qml` colors without fabricating glass or blur.
//! - **Whitespace trim guard**: search visibility uses `!filter.trim().is_empty()`
//!   rather than raw `filterText.length > 0` to match `matches()` and
//!   `original_settings.rs`.
//! - **Zero idle redraws**: `window.request_animation_frame()` is called only
//!   while [`MotionFrame::animating`] is `true`.

pub mod layout;
pub mod model;
#[cfg(test)]
mod tests;

use std::{rc::Rc, time::Instant};

use gpui::{
    AnyElement, App, Context, ElementId, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, rgb, rgba,
};

use crate::ui::components::tooltip::build_tooltip;

use self::{
    layout::MotionPanelPalette,
    model::{
        MotionPanelIntent, MotionPanelSnapshot, MotionPanelState, MotionPanelVisibility,
        MotionStyle, RefreshRateLimit, TEXT_ANIMATION_DETAIL_EN, TEXT_ANIMATION_DETAIL_ZH,
        TEXT_ANIMATION_TITLE_EN, TEXT_ANIMATION_TITLE_ZH, TEXT_REFRESH_DETAIL_EN,
        TEXT_REFRESH_DETAIL_ZH, TEXT_REFRESH_TITLE_EN, TEXT_REFRESH_TITLE_ZH,
        TEXT_SECTION_DISPLAY_EN, TEXT_SECTION_DISPLAY_ZH,
    },
};

/// Default settings body inset used when the host has not injected an explicit
/// container width (`SettingsPage.qml:463, 540-542`: `223 + 29 * 2 = 281`).
const SETTINGS_BODY_CHROME_WIDTH: f32 = 223.0 + 29.0 * 2.0;

/// Callback invoked via `window.defer` whenever the user emits a controlled
/// setting intent, preventing borrow conflicts if the host calls back into
/// [`OriginalMotionPanel::sync_snapshot`] synchronously.
pub type MotionPanelIntentHandler =
    Rc<dyn Fn(MotionPanelIntent, &mut Window, &mut App) + 'static>;

// Context-specific keyboard activation outranks the player's Space action.
gpui::actions!(original_motion_panel, [Activate]);

/// Reusable GPUI view rendering the original ListenFree `animationSettings`
/// and `refreshSettings` cards under General → Display settings.
pub struct OriginalMotionPanel {
    id: ElementId,
    state: MotionPanelState,
    switch_focus: FocusHandle,
    style_focus: [FocusHandle; 2],
    refresh_focus: [FocusHandle; 3],
    origin_instant: Instant,
    container_width_override: Option<f32>,
    on_intent: Option<MotionPanelIntentHandler>,
}

impl OriginalMotionPanel {
    pub fn new(snapshot: MotionPanelSnapshot, cx: &mut Context<Self>) -> Self {
        Self {
            id: ElementId::Name(SharedString::from("original-motion-panel")),
            state: MotionPanelState::new(snapshot),
            switch_focus: cx.focus_handle(),
            style_focus: [cx.focus_handle(), cx.focus_handle()],
            refresh_focus: [cx.focus_handle(), cx.focus_handle(), cx.focus_handle()],
            origin_instant: Instant::now(),
            container_width_override: None,
            on_intent: None,
        }
    }

    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn with_container_width(mut self, width: f32) -> Self {
        self.container_width_override = width.is_finite().then_some(width.max(0.0));
        self
    }

    pub fn set_container_width(&mut self, width: Option<f32>, cx: &mut Context<Self>) {
        let next = width.filter(|w| w.is_finite()).map(|w| w.max(0.0));
        if self.container_width_override != next {
            self.container_width_override = next;
            cx.notify();
        }
    }

    pub fn set_on_intent(&mut self, handler: MotionPanelIntentHandler) {
        self.on_intent = Some(handler);
    }

    pub fn snapshot(&self) -> &MotionPanelSnapshot {
        self.state.snapshot()
    }

    pub fn visibility(&self) -> MotionPanelVisibility {
        self.state.visibility()
    }

    pub fn is_animating(&self) -> bool {
        self.state.is_animating()
    }

    pub fn switch_focus_handle(&self) -> &FocusHandle {
        &self.switch_focus
    }

    fn now_ms(&self) -> f64 {
        self.origin_instant.elapsed().as_secs_f64() * 1000.0
    }

    /// Feeds a new host-confirmed snapshot into the controlled panel.
    pub fn sync_snapshot(&mut self, snapshot: MotionPanelSnapshot, cx: &mut Context<Self>) {
        let _ = self.state.sync_snapshot(snapshot, self.now_ms());
        cx.notify();
    }

    fn emit_intent(&self, intent: MotionPanelIntent, window: &mut Window, cx: &mut App) {
        if let Some(handler) = self.on_intent.clone() {
            window.defer(cx, move |window, cx| handler(intent, window, cx));
        }
    }

    fn toggle_motion(&self, window: &mut Window, cx: &mut App) {
        if let Some(intent) = self.state.request_toggle_motion() {
            self.emit_intent(intent, window, cx);
        }
    }

    fn select_style(&self, style: MotionStyle, window: &mut Window, cx: &mut App) {
        if let Some(intent) = self.state.request_set_motion_style(style) {
            self.emit_intent(intent, window, cx);
        }
    }

    fn select_refresh(&self, rate: RefreshRateLimit, window: &mut Window, cx: &mut App) {
        if let Some(intent) = self.state.request_set_refresh_limit(rate) {
            self.emit_intent(intent, window, cx);
        }
    }

    fn render_switch(
        &self,
        frame_track_rgba: u32,
        frame_thumb_progress: f32,
        palette: MotionPanelPalette,
        vis: MotionPanelVisibility,
        chinese: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let enabled = vis.animation_switch_enabled;
        let focused = enabled && self.switch_focus.is_focused(window);
        let opacity = if !enabled {
            layout::SWITCH_DISABLED_OPACITY
        } else if self.state.switch_hovered() {
            layout::SWITCH_HOVER_OPACITY
        } else {
            layout::SWITCH_IDLE_OPACITY
        };
        let tip = self
            .state
            .snapshot()
            .capabilities
            .motion_enabled_reason(chinese)
            .map(|r| SharedString::from(r.to_owned()));

        div()
            .id("lf-motion-enabled-switch")
            .relative()
            .w(px(layout::SWITCH_WIDTH))
            .h(px(layout::SWITCH_HEIGHT))
            .rounded(px(layout::SWITCH_RADIUS))
            .bg(rgba(frame_track_rgba))
            .opacity(opacity)
            .flex_shrink_0()
            .when_some(tip, |this, text| this.tooltip(build_tooltip(text)))
            .when(enabled, |this| {
                this.track_focus(&self.switch_focus)
                    .key_context("OriginalMotionControl")
                    .tab_index(0)
                    .role(Role::Button)
                    .cursor_pointer()
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if this.state.set_switch_hovered(*hovered) {
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.switch_focus.focus(window, cx);
                        this.toggle_motion(window, cx);
                    }))
                    .on_action(cx.listener(|this, _: &Activate, window, cx| {
                        this.toggle_motion(window,cx);
                        cx.stop_propagation();
                    }))
                    // If a global/user key binding wins over the scoped binding,
                    // absorb the player action as activation while focused.
                    .on_action(cx.listener(|this, _: &crate::ui::global_actions::PlayPause, window, cx| {
                        this.toggle_motion(window,cx);
                        cx.stop_propagation();
                    }))

            })
            // Render focus ring as an overlay so thumb coordinates stay exact.
            .when(focused, |this| {
                this.child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .top(px(0.0))
                        .w(px(layout::SWITCH_WIDTH))
                        .h(px(layout::SWITCH_HEIGHT))
                        .rounded(px(layout::SWITCH_RADIUS))
                        .border(px(layout::SWITCH_FOCUS_BORDER_WIDTH))
                        .border_color(rgb(palette.accent_rgb)),
                )
            })
            .child(
                div()
                    .absolute()
                    .left(px(layout::switch_thumb_x(frame_thumb_progress)))
                    .top(px(layout::SWITCH_THUMB_INSET))
                    .size(px(layout::SWITCH_THUMB_SIZE))
                    .rounded(px(layout::SWITCH_THUMB_RADIUS))
                    .bg(rgb(palette.switch_thumb_rgb))
                    .border_1()
                    .border_color(rgba(palette.switch_thumb_border_rgba)),
            )
            .into_any_element()
    }

    fn render_style_tabs(
        &self,
        tab_cell_width: f32,
        tab_total_width: f32,
        tab_progress: f32,
        tab_selected_bg_rgba: u32,
        palette: MotionPanelPalette,
        vis: MotionPanelVisibility,
        chinese: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let enabled = vis.style_row_enabled;
        let current_style = self.state.snapshot().motion_style;
        let hovered_style = self.state.style_hovered();
        let tip = if !self.state.snapshot().capabilities.motion_style_available {
            self.state
                .snapshot()
                .capabilities
                .motion_style_reason(chinese)
                .map(|r| SharedString::from(r.to_owned()))
        } else {
            None
        };

        // `TAB_OUTER_PADDING == TAB_BORDER_WIDTH == 1.0`, so the padding box
        // origin already matches QML's `(outerPadding, outerPadding)` offset.
        let inner_inset = (layout::TAB_OUTER_PADDING - layout::TAB_BORDER_WIDTH).max(0.0);
        let pill_left = layout::tab_indicator_x(tab_progress, tab_cell_width, inner_inset);

        let mut row = div()
            .relative()
            .flex()
            .flex_row()
            .items_center()
            .w_full()
            .h_full();

        for style in MotionStyle::ALL {
            let selected = style == current_style;
            let hovered = hovered_style == Some(style);
            let bg_rgba = if enabled && hovered && !selected {
                palette.tab_hover_bg_rgba
            } else {
                0x00_00_00_00
            };
            let text_rgb = if selected {
                palette.tab_accent_text_rgb
            } else {
                palette.primary_text_rgb
            };
            let weight = if selected {
                FontWeight::BOLD
            } else {
                FontWeight::MEDIUM
            };
            let label = SharedString::from(style.label(chinese));
            let idx = style.index();

            let cell = div()
                .id(("lf-motion-style-tab", idx))
                .w(px(tab_cell_width))
                .h(px(layout::TAB_CELL_HEIGHT))
                .rounded(px(layout::TAB_CELL_RADIUS))
                .bg(rgba(bg_rgba))
                .px(px(layout::TAB_LABEL_PAD_X))
                .flex()
                .items_center()
                .justify_center()
                .when(enabled, |this| {
                    this.track_focus(&self.style_focus[idx])
                        .key_context("OriginalMotionControl")
                        .tab_index(0)
                        .role(Role::Button)
                        .cursor_pointer()
                        .on_hover(cx.listener(move |this, yes: &bool, _, cx| {
                            let target = if *yes {
                                Some(style)
                            } else if this.state.style_hovered() == Some(style) {
                                None
                            } else {
                                return;
                            };
                            if this.state.set_style_hovered(target) {
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.style_focus[idx].focus(window, cx);
                            this.select_style(style, window, cx);
                        }))
                        .on_action(cx.listener(move |this, _: &Activate,window,cx| {
                            this.select_style(style,window,cx); cx.stop_propagation();
                        }))
                        .on_action(cx.listener(move |this, _: &crate::ui::global_actions::PlayPause,window,cx| {
                            this.select_style(style,window,cx); cx.stop_propagation();
                        }))
                        .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                            let key = ev.keystroke.key.as_str();
                            if key.eq_ignore_ascii_case("left") {
                                window.prevent_default();
                                cx.stop_propagation();
                                this.style_focus[MotionStyle::Elegant.index()].focus(window, cx);
                                this.select_style(MotionStyle::Elegant, window, cx);
                            } else if key.eq_ignore_ascii_case("right") {
                                window.prevent_default();
                                cx.stop_propagation();
                                this.style_focus[MotionStyle::Bright.index()].focus(window, cx);
                                this.select_style(MotionStyle::Bright, window, cx);
                            }
                        }))
                })
                .child(
                    div()
                        .w_full()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_center()
                        .text_size(px(layout::TAB_FONT_SIZE))
                        .font_weight(weight)
                        .text_color(rgb(text_rgb))
                        .when(cfg!(target_os = "windows"), |this| {
                            this.font_family(layout::FONT_FAMILY_WINDOWS)
                        })
                        .child(label),
                );
            row = row.child(cell);
        }

        div()
            .id("lf-motion-style-tabs")
            .relative()
            .w(px(tab_total_width))
            .h(px(layout::TAB_TOTAL_HEIGHT))
            .rounded(px(layout::TAB_OUTER_RADIUS))
            .border_1()
            .border_color(rgba(palette.tab_container_border_rgba))
            .bg(rgba(palette.tab_container_bg_rgba))
            .overflow_hidden()
            .when(!enabled, |this| this.opacity(layout::UNAVAILABLE_CONTROL_OPACITY))
            .when_some(tip, |this, text| this.tooltip(build_tooltip(text)))
            .child(
                div()
                    .absolute()
                    .top(px(inner_inset))
                    .left(px(pill_left))
                    .w(px(tab_cell_width))
                    .h(px(layout::TAB_CELL_HEIGHT))
                    .rounded(px(layout::TAB_CELL_RADIUS))
                    .bg(rgba(tab_selected_bg_rgba)),
            )
            .child(row)
            .into_any_element()
    }

    fn render_animation_card(
        &self,
        panel_layout: layout::MotionPanelLayout,
        frame: model::MotionFrame,
        palette: MotionPanelPalette,
        vis: MotionPanelVisibility,
        chinese: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = if chinese {
            TEXT_ANIMATION_TITLE_ZH
        } else {
            TEXT_ANIMATION_TITLE_EN
        };
        let detail = if chinese {
            TEXT_ANIMATION_DETAIL_ZH
        } else {
            TEXT_ANIMATION_DETAIL_EN
        };

        // Subtract `CARD_BORDER_WIDTH` (1px) so absolute offsets inside the
        // `border_1()` padding box match QML's outer-edge anchors exactly.
        let border = layout::CARD_BORDER_WIDTH;
        let detail_right =
            layout::ANIM_SWITCH_RIGHT + layout::SWITCH_WIDTH + layout::ANIM_DETAIL_TO_SWITCH_GAP
                - border;

        div()
            .id("lf-animation-settings-card")
            .relative()
            .w_full()
            .h(px(frame.card_height.max(0.0)))
            .rounded(px(layout::CARD_RADIUS))
            .border_1()
            .border_color(rgb(palette.card_border_rgb))
            .bg(rgba(palette.panel_rgba))
            .overflow_hidden()
            .when(vis.animation_row_visible, |this| {
                this.child(
                    div()
                        .absolute()
                        .left(px(layout::ANIM_TITLE_LEFT - border))
                        .top(px(layout::ANIM_TITLE_TOP - border))
                        .text_size(px(layout::ANIM_TITLE_FONT_SIZE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.primary_text_rgb))
                        .when(cfg!(target_os = "windows"), |d| {
                            d.font_family(layout::FONT_FAMILY_WINDOWS)
                        })
                        .child(title),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(layout::ANIM_DETAIL_LEFT - border))
                        .right(px(detail_right))
                        .top(px(layout::ANIM_DETAIL_TOP - border))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(layout::ANIM_DETAIL_FONT_SIZE))
                        .text_color(rgb(palette.secondary_text_rgb))
                        .when(cfg!(target_os = "windows"), |d| {
                            d.font_family(layout::FONT_FAMILY_WINDOWS)
                        })
                        .child(detail),
                )
                .child(
                    div()
                        .absolute()
                        .right(px(layout::ANIM_SWITCH_RIGHT - border))
                        .top(px(layout::ANIM_SWITCH_TOP - border))
                        .child(self.render_switch(
                            frame.switch_track_rgba,
                            frame.switch_thumb_progress,
                            palette,
                            vis,
                            chinese,
                            window,
                            cx,
                        )),
                )
            })
            .when(vis.style_row_visible, |this| {
                this.child(
                    div()
                        .absolute()
                        .left(px(layout::STYLE_TAB_LEFT - border))
                        .bottom(px(layout::STYLE_TAB_BOTTOM - border))
                        .child(self.render_style_tabs(
                            panel_layout.tab_cell_width,
                            panel_layout.tab_total_width,
                            frame.tab_progress,
                            frame.tab_selected_bg_rgba,
                            palette,
                            vis,
                            chinese,
                            cx,
                        )),
                )
                .when(!self.state.snapshot().capabilities.motion_style_available, |this| {
                    this.child(div().absolute()
                        .left(px(layout::STYLE_TAB_LEFT-border+panel_layout.tab_total_width+8.0))
                        .right(px(8.0))
                        .bottom(px(layout::STYLE_TAB_BOTTOM+8.0-border))
                        .text_size(px(11.0)).text_color(rgb(palette.secondary_text_rgb))
                        .overflow_hidden().whitespace_nowrap().text_ellipsis()
                        .child(if chinese {"待接入"} else {"Pending"}))
                })
            })
            .into_any_element()
    }

    fn render_refresh_card(
        &self,
        panel_layout: layout::MotionPanelLayout,
        palette: MotionPanelPalette,
        vis: MotionPanelVisibility,
        chinese: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let enabled = vis.refresh_buttons_enabled;
        let current = self.state.snapshot().refresh_rate_limit;
        let hovered_rate = self.state.refresh_hovered();
        let title = if chinese {
            TEXT_REFRESH_TITLE_ZH
        } else {
            TEXT_REFRESH_TITLE_EN
        };
        let detail = if chinese {
            TEXT_REFRESH_DETAIL_ZH
        } else {
            TEXT_REFRESH_DETAIL_EN
        };
        let tip = if !self.state.snapshot().capabilities.refresh_rate_available {
            self.state
                .snapshot()
                .capabilities
                .refresh_rate_reason(chinese)
                .map(|r| SharedString::from(r.to_owned()))
        } else {
            None
        };

        let mut buttons = div()
            .id("lf-refresh-rate-buttons")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(layout::REFRESH_BUTTON_SPACING))
            .when(!enabled, |this| this.opacity(layout::UNAVAILABLE_CONTROL_OPACITY))
            .when_some(tip, |this, text| this.tooltip(build_tooltip(text)));

        for (idx, rate) in RefreshRateLimit::ALL.into_iter().enumerate() {
            let selected = rate == current;
            let hovered = hovered_rate == Some(rate);
            let bg_rgba = palette.refresh_button_bg_rgba(selected, hovered, enabled);
            let border_rgb = palette.refresh_button_border_rgb(selected);

            let btn = div()
                .id(("lf-refresh-rate-btn", idx))
                .w(px(panel_layout.refresh_button_width))
                .h(px(layout::REFRESH_BUTTON_HEIGHT))
                .rounded(px(layout::REFRESH_BUTTON_RADIUS))
                .border_1()
                .border_color(rgb(border_rgb))
                .bg(rgba(bg_rgba))
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .when(enabled, |this| {
                    this.track_focus(&self.refresh_focus[idx])
                        .key_context("OriginalMotionControl")
                        .tab_index(0)
                        .role(Role::Button)
                        .cursor_pointer()
                        .on_hover(cx.listener(move |this, yes: &bool, _, cx| {
                            let target = if *yes {
                                Some(rate)
                            } else if this.state.refresh_hovered() == Some(rate) {
                                None
                            } else {
                                return;
                            };
                            if this.state.set_refresh_hovered(target) {
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.refresh_focus[idx].focus(window, cx);
                            this.select_refresh(rate, window, cx);
                        }))
                        .on_action(cx.listener(move |this, _: &Activate,window,cx| {
                            this.select_refresh(rate,window,cx); cx.stop_propagation();
                        }))
                        .on_action(cx.listener(move |this, _: &crate::ui::global_actions::PlayPause,window,cx| {
                            this.select_refresh(rate,window,cx); cx.stop_propagation();
                        }))

                })
                .child(
                    div()
                        .whitespace_nowrap()
                        .text_size(px(layout::REFRESH_BUTTON_FONT_SIZE))
                        .text_color(rgb(palette.primary_text_rgb))
                        .when(cfg!(target_os = "windows"), |d| {
                            d.font_family(layout::FONT_FAMILY_WINDOWS)
                        })
                        .child(rate.label()),
                );

            buttons = buttons.child(btn);
        }

        div()
            .id("lf-refresh-settings-card")
            .w_full()
            .when(!panel_layout.refresh_allow_wrap, |d| {
                d.h(px(layout::REFRESH_CARD_HEIGHT))
            })
            .when(panel_layout.refresh_allow_wrap, |d| {
                d.min_h(px(layout::REFRESH_CARD_HEIGHT))
            })
            .rounded(px(layout::CARD_RADIUS))
            .border_1()
            .border_color(rgb(palette.card_border_rgb))
            .bg(rgba(palette.panel_rgba))
            .p(px(layout::REFRESH_CARD_MARGIN - layout::CARD_BORDER_WIDTH))
            .flex()
            .flex_col()
            .gap(px(layout::REFRESH_COLUMN_SPACING))
            .child(
                div()
                    .text_size(px(layout::REFRESH_TITLE_FONT_SIZE))
                    .line_height(px(18.0))
                    .h(px(18.0))
                    .flex_shrink_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(palette.primary_text_rgb))
                    .when(cfg!(target_os = "windows"), |d| {
                        d.font_family(layout::FONT_FAMILY_WINDOWS)
                    })
                    .flex().items_center().justify_between()
                    .child(title)
                    .when(!enabled,|d| d.child(div().text_size(px(11.0)).font_weight(FontWeight::NORMAL)
                        .text_color(rgb(palette.secondary_text_rgb))
                        .child(if chinese {"待接入"} else {"Pending"}))),
            )
            .child(
                div()
                    .text_size(px(layout::REFRESH_DETAIL_FONT_SIZE))
                    .line_height(px(14.0))
                    .flex_shrink_0()
                    .text_color(rgb(palette.secondary_text_rgb))
                    .when(!panel_layout.refresh_allow_wrap, |d| {
                        d.h(px(14.0)).overflow_hidden().whitespace_nowrap().text_ellipsis()
                    })
                    .when(panel_layout.refresh_allow_wrap, |d| d.min_h(px(14.0)))
                    .when(cfg!(target_os = "windows"), |d| {
                        d.font_family(layout::FONT_FAMILY_WINDOWS)
                    })
                    .child(detail),
            )
            .child(buttons)
            .into_any_element()
    }
}

impl Render for OriginalMotionPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.state.advance(self.now_ms());
        if frame.animating {
            window.request_animation_frame();
        }

        let vis = self.state.visibility();
        if !vis.section_visible {
            return div().id(self.id.clone()).into_any_element();
        }

        let snapshot = self.state.snapshot();
        let chinese = snapshot.chinese;
        let palette = MotionPanelPalette::for_theme(snapshot.dark_mode);
        let container_w = self.container_width_override.unwrap_or_else(|| {
            (f32::from(window.viewport_size().width) - SETTINGS_BODY_CHROME_WIDTH).max(0.0)
        });
        let panel_layout = layout::compute_panel_layout(container_w);

        let section_title = if chinese {
            TEXT_SECTION_DISPLAY_ZH
        } else {
            TEXT_SECTION_DISPLAY_EN
        };

        div()
            .id(self.id.clone())
            .w_full()
            .flex()
            .flex_col()
            .gap(px(layout::SECTION_BODY_SPACING))
            .child(
                div()
                    .text_size(px(layout::SECTION_TITLE_FONT_SIZE))
                    .text_color(rgb(palette.section_text_rgb))
                    .when(cfg!(target_os = "windows"), |d| {
                        d.font_family(layout::FONT_FAMILY_WINDOWS)
                    })
                    .child(section_title),
            )
            .when(vis.animation_card_visible, |this| {
                this.child(self.render_animation_card(
                    panel_layout,
                    frame,
                    palette,
                    vis,
                    chinese,
                    window,
                    cx,
                ))
            })
            .when(vis.refresh_card_visible, |this| {
                this.child(self.render_refresh_card(panel_layout, palette, vis, chinese, cx))
            })
            .into_any_element()
    }
}
