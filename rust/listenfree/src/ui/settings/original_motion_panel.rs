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
//! - **Unwired capabilities stay visible & disabled in place**: the host
//!   enables `ui.motionEnabled` and the real animation refresh limit.
//!   `ui.motionStyle` stays disabled until the global duration scaler is wired.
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
    IntoElement, KeyDownEvent, MouseButton, ParentElement, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, rgb, rgba,
};

use crate::ui::components::tooltip::build_tooltip;
use meliora_ui_core::glass::{self, Material};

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
    switch_pressed: bool,
    switch_hover_anim: layout::ScalarAnimator,
    switch_press_anim: layout::ScalarAnimator,
    style_focus: [FocusHandle; 2],
    refresh_focus: [FocusHandle; 4],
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
            switch_pressed: false,
            switch_hover_anim: layout::ScalarAnimator::new(0.0, layout::EasingKind::OutCubic),
            switch_press_anim: layout::ScalarAnimator::new(0.0, layout::EasingKind::OutCubic),
            style_focus: [cx.focus_handle(), cx.focus_handle()],
            refresh_focus: [cx.focus_handle(), cx.focus_handle(), cx.focus_handle(), cx.focus_handle()],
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
        switch_hover_t: f32,
        switch_press_t: f32,
        palette: MotionPanelPalette,
        vis: MotionPanelVisibility,
        chinese: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let enabled = vis.animation_switch_enabled;
        let focused =
            enabled && self.switch_focus.is_focused(window) && window.last_input_was_keyboard();
        let dark = palette.is_dark;
        let opacity = if !enabled {
            layout::SWITCH_DISABLED_OPACITY
        } else {
            1.0
        };
        let tip = self
            .state
            .snapshot()
            .capabilities
            .motion_enabled_reason(chinese)
            .map(|r| SharedString::from(r.to_owned()));

        let track_color = super::original_toggle::liquid_switch_track_color(
            rgba(frame_track_rgba),
            frame_thumb_progress,
            dark,
        );
        let (knob_left, knob_top, knob_w, knob_h) =
            super::original_toggle::liquid_switch_knob_bounds(frame_thumb_progress, switch_press_t);

        div()
            .id("lf-motion-enabled-switch")
            .relative()
            .w(px(layout::SWITCH_WIDTH))
            .h(px(layout::SWITCH_HEIGHT))
            .rounded(px(layout::SWITCH_RADIUS))
            .bg(track_color)
            .opacity(opacity)
            .flex_shrink_0()
            .when_some(tip, |this, text| this.tooltip(build_tooltip(text)))
            .when(enabled, |this| {
                this.track_focus(&self.switch_focus)
                    .key_context("OriginalMotionControl")
                    .tab_index(0)
                    .role(Role::Switch)
                    .cursor_pointer()
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        let mut changed = this.state.set_switch_hovered(*hovered);
                        if !*hovered && this.switch_pressed {
                            this.switch_pressed = false;
                            changed = true;
                        }
                        if changed {
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.switch_focus.focus(window, cx);
                            if !this.switch_pressed {
                                this.switch_pressed = true;
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            if this.switch_pressed {
                                this.switch_pressed = false;
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            let mut changed = false;
                            if this.switch_pressed {
                                this.switch_pressed = false;
                                changed = true;
                            }
                            if this.state.set_switch_hovered(false) {
                                changed = true;
                            }
                            if changed {
                                cx.notify();
                            }
                        }),
                    )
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
            // Subtle inner rim border so off-state translucent track stays crisp.
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(layout::SWITCH_RADIUS))
                    .border_1()
                    .border_color(super::original_toggle::liquid_switch_track_border(
                        frame_thumb_progress,
                        dark,
                    )),
            )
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
                super::original_toggle::liquid_glass_switch_knob(
                    dark,
                    switch_press_t,
                    switch_hover_t,
                )
                .absolute()
                .left(px(knob_left))
                .top(px(knob_top))
                .w(px(knob_w))
                .h(px(knob_h)),
            )
            .into_any_element()
    }

    fn render_style_tabs(
        &self,
        tab_cell_width: f32,
        tab_total_width: f32,
        tab_progress: f32,
        _tab_selected_bg_rgba: u32,
        palette: MotionPanelPalette,
        vis: MotionPanelVisibility,
        chinese: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let enabled = vis.style_row_enabled;
        let current_style = self.state.snapshot().motion_style;
        let hovered_style = self.state.style_hovered();
        let dark = palette.is_dark;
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
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            };
            let label = SharedString::from(style.label(chinese));
            let idx = style.index();

            let cell = div()
                .id(("lf-motion-style-tab", idx))
                .w(px(tab_cell_width))
                .h(px(layout::TAB_CELL_HEIGHT))
                .rounded_full()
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
                        .child(label),
                );
            row = row.child(cell);
        }

        div()
            .id("lf-motion-style-tabs")
            .relative()
            .w(px(tab_total_width))
            .h(px(layout::TAB_TOTAL_HEIGHT))
            .rounded_full()
            .backdrop_filter(Material::GlassPill.filters())
            .bg(glass::pill_tint(dark, false))
            .border_1()
            .border_color(glass::rim_border(dark))
            .shadow(vec![glass::pill_shadow(dark)])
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
                    .rounded_full()
                    .backdrop_filter(Material::GlassControl.filters())
                    .bg(glass::pill_tint(dark, true))
                    .border_1()
                    .border_color(glass::rim_border(dark))
                    .shadow(vec![glass::pill_shadow(dark)]),
            )
            .child(row)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_animation_card(
        &self,
        panel_layout: layout::MotionPanelLayout,
        frame: model::MotionFrame,
        switch_hover_t: f32,
        switch_press_t: f32,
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
            .rounded(px(18.0))
            .backdrop_filter(Material::GlassCard.filters())
            .bg(Material::GlassCard.tint(palette.panel_rgba))
            .border_1()
            .border_color(glass::rim_border(palette.is_dark))
            .shadow(vec![glass::contact_shadow(palette.is_dark)])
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
                            switch_hover_t,
                            switch_press_t,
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
            .gap(px(panel_layout.refresh_gap))
            .min_w(px(0.0))
            .w(px(panel_layout.refresh_row_width))
            .when(panel_layout.refresh_columns < layout::REFRESH_BUTTON_COUNT, |d| d.flex_wrap())
            .when(!enabled, |this| this.opacity(layout::UNAVAILABLE_CONTROL_OPACITY))
            .when_some(tip, |this, text| this.tooltip(build_tooltip(text)));

        let dark = palette.is_dark;
        for (idx, rate) in RefreshRateLimit::ALL.into_iter().enumerate() {
            let selected = rate == current;
            let hovered = hovered_rate == Some(rate);
            let bg = if enabled && hovered {
                glass::pill_hover_tint(dark, selected)
            } else {
                glass::pill_tint(dark, selected)
            };
            let border = if selected {
                rgb(palette.accent_rgb).into()
            } else {
                glass::rim_border(dark)
            };

            let btn = div()
                .id(("lf-refresh-rate-btn", idx))
                .w(px(panel_layout.refresh_button_width))
                .h(px(layout::REFRESH_BUTTON_HEIGHT))
                .rounded_full()
                .backdrop_filter(Material::GlassControl.filters())
                .bg(bg)
                .border_1()
                .border_color(border)
                .shadow(vec![glass::pill_shadow(dark)])
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .when(rate == RefreshRateLimit::Unlimited, |d| {
                    d.tooltip(build_tooltip(if chinese {
                        "取消应用动画帧率上限，仍遵循显示器、后台及温控策略。"
                    } else {
                        "Remove the app animation cap; display, background and thermal policy still apply."
                    }))
                })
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
                    .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(rgb(palette.primary_text_rgb))
                    .min_w(px(0.0))
                    .overflow_hidden().text_ellipsis()
                    .child(rate.label(chinese)),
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
            .rounded(px(18.0))
            .backdrop_filter(Material::GlassCard.filters())
            .bg(Material::GlassCard.tint(palette.panel_rgba))
            .border_1()
            .border_color(glass::rim_border(dark))
            .shadow(vec![glass::contact_shadow(dark)])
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
                    .child(detail),
            )
            .child(buttons)
            .into_any_element()
    }
}

impl Render for OriginalMotionPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now_ms = self.now_ms();
        let frame = self.state.advance(now_ms);

        let vis = self.state.visibility();
        let snapshot = self.state.snapshot();
        let bright = snapshot.motion_style == MotionStyle::Bright;
        let reduced = snapshot.reduced_motion || meliora_ui_core::util::reduced_motion_enabled(cx);
        let ptr_dur = layout::effective_duration_ms(130.0, snapshot.motion_enabled, bright, reduced);
        let enabled = vis.animation_switch_enabled;
        if !enabled {
            self.switch_pressed = false;
        }
        let hover_target = if enabled && (self.state.switch_hovered() || self.switch_pressed) {
            1.0
        } else {
            0.0
        };
        let press_target = if enabled && self.switch_pressed { 1.0 } else { 0.0 };
        self.switch_hover_anim.set_target(hover_target, now_ms, ptr_dur);
        self.switch_press_anim.set_target(press_target, now_ms, ptr_dur);
        let (switch_hover_t, sw_hover_anim) = self.switch_hover_anim.advance(now_ms);
        let (switch_press_t, sw_press_anim) = self.switch_press_anim.advance(now_ms);
        if frame.animating || sw_hover_anim || sw_press_anim {
            window.request_animation_frame();
        }

        if !vis.section_visible {
            return div().id(self.id.clone()).into_any_element();
        }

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
                    .child(section_title),
            )
            .when(vis.animation_card_visible, |this| {
                this.child(self.render_animation_card(
                    panel_layout,
                    frame,
                    switch_hover_t,
                    switch_press_t,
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
