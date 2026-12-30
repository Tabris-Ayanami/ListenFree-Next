use std::time::{Duration, Instant};

use crate::ui::design::{ICON_LG, ICON_SM};
use gpui::{
    Anchor, App, AppContext, ColorExt, Context, ElementId, Entity, InteractiveElement, IntoElement,
    ParentElement, Render, Rgba, StatefulInteractiveElement, Styled, Window, anchored, deferred,
    div, point, prelude::FluentBuilder, px, relative,
};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::ui::{
    components::{
        button::{ButtonIntent, ButtonSize, ButtonStyle, button},
        icons::{ALERT_CIRCLE, CHECK, CROSS, icon},
    },
    theme::Theme,
    util::{motion_duration_ms, reduced_motion_enabled},
};
use meliora_core::toasts::{Severity, Toast, ToastAction};

const MAX_VISIBLE: usize = 4;
const TOAST_WIDTH_PX: f32 = 340.0;
const SLIDE_DISTANCE_PX: f32 = TOAST_WIDTH_PX + 28.0;
const ENTER_DURATION_MS: u64 = 140;
const EXIT_DURATION_MS: u64 = 115;

/// 倒计时进度条刷新节拍（25Hz 足够丝滑，且仅在有倒计时条存活时运行，悬停后暂停）。
const PROGRESS_TICK: Duration = Duration::from_millis(40);

/// 动作按钮把 `(toast id, action index)` 打包进一个整数元素 id：索引住在低位，
/// toast id 在它上面。
const ACTION_INDEX_SHIFT: u32 = 16;

struct ActiveToast {
    id: u64,
    toast: Toast,
    /// 首次入场时间，驱动右侧快速滑入动画。
    entered_at: Instant,
    /// 倒计时起点，去重刷新时会更新。
    countdown_started_at: Instant,
    /// 递增代号，用于使旧的自动消失定时器失效。
    timer_gen: u64,
    /// 当前鼠标是否悬停在通知上。
    hovered: bool,
    /// 鼠标曾经放上去过：隐藏倒计时条并驻留，移开后立刻滑出消失。
    pinned_by_hover: bool,
    /// 正在向右侧滑出退场的时间点。
    leaving_at: Option<Instant>,
    /// 该条当前是否计入 `bar_count`。
    counting_bar: bool,
}

impl ActiveToast {
    fn shows_countdown_bar(&self) -> bool {
        self.toast.duration.is_some()
            && !self.hovered
            && !self.pinned_by_hover
            && self.leaving_at.is_none()
    }

    fn remaining(&self, now: Instant) -> f32 {
        let Some(duration) = self.toast.duration else {
            return 0.0;
        };
        let total = duration.as_secs_f32();
        if total <= 0.0 {
            return 0.0;
        }
        let elapsed = now.saturating_duration_since(self.countdown_started_at);
        (1.0 - elapsed.as_secs_f32() / total).clamp(0.0, 1.0)
    }

    /// 返回 `(x_offset_px, opacity, animating, finished_exit)`。
    fn motion_state(
        &self,
        now: Instant,
        reduced_motion: bool,
        enter_ms: f32,
        exit_ms: f32,
    ) -> (f32, f32, bool, bool) {
        if let Some(leaving_at) = self.leaving_at {
            if reduced_motion || exit_ms <= 0.0 {
                return (SLIDE_DISTANCE_PX, 0.0, false, true);
            }
            let elapsed_ms = now.saturating_duration_since(leaving_at).as_secs_f32() * 1000.0;
            let t = (elapsed_ms / exit_ms).clamp(0.0, 1.0);
            let eased = t * t * t; // Fast InCubic exit
            return (
                SLIDE_DISTANCE_PX * eased,
                (1.0 - eased).clamp(0.0, 1.0),
                t < 1.0,
                t >= 1.0,
            );
        }
        if reduced_motion || enter_ms <= 0.0 {
            return (0.0, 1.0, false, false);
        }
        let elapsed_ms = now.saturating_duration_since(self.entered_at).as_secs_f32() * 1000.0;
        let t = (elapsed_ms / enter_ms).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3); // Snappy OutCubic enter
        (
            SLIDE_DISTANCE_PX * (1.0 - eased),
            (0.25 + 0.75 * eased).clamp(0.0, 1.0),
            t < 1.0,
            false,
        )
    }
}

pub struct ToastLayer {
    toasts: Vec<ActiveToast>,
    next_id: u64,
    bar_count: usize,
    ticker_running: bool,
}

impl ToastLayer {
    pub fn new(cx: &mut App, mut receiver: UnboundedReceiver<Toast>) -> Entity<Self> {
        cx.new(|cx| {
            cx.spawn(async move |this, cx| {
                while let Some(toast) = receiver.recv().await {
                    this.update(cx, |layer: &mut Self, cx| layer.push(toast, cx))
                        .ok();
                }
            })
            .detach();

            Self {
                toasts: Vec::new(),
                next_id: 1,
                bar_count: 0,
                ticker_running: false,
            }
        })
    }

    fn schedule_auto_dismiss(
        &mut self,
        id: u64,
        timer_gen: u64,
        duration: Duration,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(duration).await;
            this.update(cx, |layer, cx| {
                layer.dismiss_from_timer(id, timer_gen, cx);
            })
            .ok();
        })
        .detach();
    }

    fn push(&mut self, toast: Toast, cx: &mut Context<Self>) {
        let now = Instant::now();

        // Deduplicate identical transient toasts already visible on screen:
        // refresh their countdown cleanly without duplicating or re-sliding.
        if toast.actions.is_empty()
            && let Some(pos) = self.toasts.iter().position(|active| {
                active.leaving_at.is_none()
                    && active.toast.severity == toast.severity
                    && active.toast.message == toast.message
                    && active.toast.actions.is_empty()
            })
        {
            let duration = toast.duration;
            let (id, timer_gen, needs_timer) = {
                let existing = &mut self.toasts[pos];
                existing.toast = toast;
                existing.countdown_started_at = now;
                existing.timer_gen = existing.timer_gen.wrapping_add(1);
                let active_countdown = duration.is_some() && !existing.hovered && !existing.pinned_by_hover;
                if active_countdown && !existing.counting_bar {
                    existing.counting_bar = true;
                    self.bar_count += 1;
                }
                (existing.id, existing.timer_gen, active_countdown)
            };
            if needs_timer && let Some(duration) = duration {
                self.start_ticker(cx);
                self.schedule_auto_dismiss(id, timer_gen, duration, cx);
            }
            cx.notify();
            return;
        }

        let id = self.next_id;
        self.next_id += 1;

        let duration = toast.duration;
        let counting_bar = duration.is_some();
        self.toasts.push(ActiveToast {
            id,
            toast,
            entered_at: now,
            countdown_started_at: now,
            timer_gen: 1,
            hovered: false,
            pinned_by_hover: false,
            leaving_at: None,
            counting_bar,
        });

        let active_visible = self
            .toasts
            .iter()
            .filter(|t| t.leaving_at.is_none())
            .count();
        if active_visible > MAX_VISIBLE
            && let Some(evict_pos) = self.toasts.iter().position(|t| t.leaving_at.is_none())
        {
            let evicted = self.toasts.remove(evict_pos);
            self.retire(&evicted);
        }

        if let Some(duration) = duration {
            self.bar_count += 1;
            self.start_ticker(cx);
            self.schedule_auto_dismiss(id, 1, duration, cx);
        }

        cx.notify();
    }

    fn retire(&mut self, removed: &ActiveToast) {
        if removed.counting_bar {
            self.bar_count = self.bar_count.saturating_sub(1);
        }
    }

    fn stop_counting_bar(&mut self, pos: usize) {
        if self.toasts[pos].counting_bar {
            self.toasts[pos].counting_bar = false;
            self.bar_count = self.bar_count.saturating_sub(1);
        }
    }

    fn start_ticker(&mut self, cx: &mut Context<Self>) {
        if self.ticker_running || self.bar_count == 0 {
            return;
        }
        self.ticker_running = true;
        cx.spawn(async move |this, cx| {
            loop {
                if !this.update(cx, |layer, cx| layer.tick(cx)).unwrap_or(false) {
                    return;
                }
                cx.background_executor().timer(PROGRESS_TICK).await;
            }
        })
        .detach();
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        if self.bar_count == 0 {
            self.ticker_running = false;
            return false;
        }
        if !reduced_motion_enabled(cx) {
            cx.notify();
        }
        true
    }

    fn set_hovered(&mut self, id: u64, hovered: bool, cx: &mut Context<Self>) {
        let Some(pos) = self.toasts.iter().position(|t| t.id == id) else {
            return;
        };
        if self.toasts[pos].leaving_at.is_some() {
            return;
        }
        if hovered {
            if !self.toasts[pos].hovered || !self.toasts[pos].pinned_by_hover {
                self.toasts[pos].hovered = true;
                self.toasts[pos].pinned_by_hover = true;
                self.toasts[pos].timer_gen = self.toasts[pos].timer_gen.wrapping_add(1);
                self.stop_counting_bar(pos);
                cx.notify();
            }
        } else if self.toasts[pos].hovered {
            self.toasts[pos].hovered = false;
            if self.toasts[pos].pinned_by_hover {
                self.begin_dismiss(id, cx);
            } else {
                cx.notify();
            }
        }
    }

    fn dismiss_from_timer(&mut self, id: u64, timer_gen: u64, cx: &mut Context<Self>) {
        let should_dismiss = self.toasts.iter().any(|t| {
            t.id == id
                && t.timer_gen == timer_gen
                && !t.hovered
                && !t.pinned_by_hover
                && t.leaving_at.is_none()
        });
        if should_dismiss {
            self.begin_dismiss(id, cx);
        }
    }

    fn begin_dismiss(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(pos) = self.toasts.iter().position(|t| t.id == id) else {
            return;
        };
        if self.toasts[pos].leaving_at.is_some() {
            return;
        }
        if reduced_motion_enabled(cx) {
            let removed = self.toasts.remove(pos);
            self.retire(&removed);
            cx.notify();
            return;
        }
        self.stop_counting_bar(pos);
        self.toasts[pos].leaving_at = Some(Instant::now());
        cx.notify();

        let exit_ms = motion_duration_ms(cx, EXIT_DURATION_MS).max(16);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(exit_ms + 24))
                .await;
            this.update(cx, |layer, cx| layer.remove_now(id, cx)).ok();
        })
        .detach();
    }

    fn remove_now(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(pos) = self.toasts.iter().position(|t| t.id == id) {
            let removed = self.toasts.remove(pos);
            self.retire(&removed);
            cx.notify();
        }
    }

    fn activate_action(&mut self, id: u64, idx: usize, cx: &mut Context<Self>) {
        let Some(pos) = self.toasts.iter().position(|t| t.id == id) else {
            return;
        };
        let mut removed = self.toasts.remove(pos);
        self.retire(&removed);
        cx.notify();

        if idx < removed.toast.actions.len() {
            let ToastAction { callback, .. } = removed.toast.actions.swap_remove(idx);
            callback(cx);
        }
    }
}

impl Render for ToastLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.toasts.is_empty() {
            return div().into_any_element();
        }

        let now = Instant::now();
        let viewport = window.viewport_size();
        let reduced_motion = reduced_motion_enabled(cx);
        let enter_ms = motion_duration_ms(cx, ENTER_DURATION_MS) as f32;
        let exit_ms = motion_duration_ms(cx, EXIT_DURATION_MS) as f32;

        // Prune any toasts whose exit slide has completed.
        let mut i = 0;
        while i < self.toasts.len() {
            let (_, _, _, finished_exit) =
                self.toasts[i].motion_state(now, reduced_motion, enter_ms, exit_ms);
            if finished_exit {
                let removed = self.toasts.remove(i);
                self.retire(&removed);
            } else {
                i += 1;
            }
        }
        if self.toasts.is_empty() {
            return div().into_any_element();
        }

        let dark = {
            let immersive = cx
                .try_global::<crate::ui::models::Models>()
                .is_some_and(|m| *m.immersive.read(cx));
            let bg = cx.global::<Theme>().background_primary;
            immersive || (0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5)
        };

        let mut any_animating = false;
        let mut column = div().flex().flex_col().gap(px(8.0)).w(px(TOAST_WIDTH_PX));
        for toast in &self.toasts {
            let (offset_x, opacity, animating, _) =
                toast.motion_state(now, reduced_motion, enter_ms, exit_ms);
            any_animating |= animating;
            let base = if dark && cx.global::<Theme>().background_primary.red >= 0.5 {
                Theme::default()
            } else {
                cx.global::<Theme>().clone()
            };
            let colors = toast_colors(&base, toast.toast.severity);
            column = column.child(render_toast(
                toast,
                now,
                offset_x,
                opacity,
                colors,
                reduced_motion,
                dark,
                cx,
            ));
        }

        if any_animating {
            window.request_animation_frame();
        }

        anchored()
            // 38（window_header 含边框的高度）+ 16 = 54
            .position(point(viewport.width - px(16.0), px(54.0)))
            .anchor(Anchor::TopRight)
            .child(deferred(column))
            .into_any_element()
    }
}

/// 一条 toast 会用的四个主题色，按严重级别解析。
struct ToastColors {
    background: Rgba,
    border: Rgba,
    text: Rgba,
    /// 自动消失进度条的颜色。
    track: Rgba,
}

fn toast_colors(theme: &Theme, severity: Severity) -> ToastColors {
    match severity {
        Severity::Info => ToastColors {
            background: theme.toast_info_background,
            border: theme.toast_info_border,
            text: theme.toast_info_text,
            track: theme.toast_info_track,
        },
        Severity::Success => ToastColors {
            background: theme.toast_success_background,
            border: theme.toast_success_border,
            text: theme.toast_success_text,
            track: theme.toast_success_track,
        },
        Severity::Warning => ToastColors {
            background: theme.toast_warning_background,
            border: theme.toast_warning_border,
            text: theme.toast_warning_text,
            track: theme.toast_warning_track,
        },
        Severity::Error => ToastColors {
            background: theme.toast_error_background,
            border: theme.toast_error_border,
            text: theme.toast_error_text,
            track: theme.toast_error_track,
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn render_toast(
    active: &ActiveToast,
    now: Instant,
    offset_x: f32,
    opacity: f32,
    colors: ToastColors,
    reduced_motion: bool,
    dark: bool,
    cx: &mut Context<ToastLayer>,
) -> impl IntoElement {
    use meliora_ui_core::glass::{self, Material};

    let id = active.id;
    let toast = &active.toast;
    let icon_path = match toast.severity {
        Severity::Success => CHECK,
        Severity::Info | Severity::Warning | Severity::Error => ALERT_CIRCLE,
    };

    let mut actions_row = div().flex().gap(px(6.0)).pt(px(2.0));
    for (idx, action) in toast.actions.iter().enumerate() {
        actions_row = actions_row.child(
            button()
                .id(ElementId::from((
                    "toast-action",
                    (id << ACTION_INDEX_SHIFT) | idx as u64,
                )))
                .style(ButtonStyle::Regular)
                .size(ButtonSize::Regular)
                .intent(match toast.severity {
                    Severity::Info => ButtonIntent::Secondary,
                    Severity::Success => ButtonIntent::Primary,
                    Severity::Warning => ButtonIntent::Warning,
                    Severity::Error => ButtonIntent::Danger,
                })
                .child(action.label.clone())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.activate_action(id, idx, cx);
                })),
        );
    }

    let close_hover = glass::pill_hover_tint(dark, false);
    let main_row = div()
        .flex()
        .items_center()
        .px(px(12.0))
        .pt(px(10.0))
        .pb(px(12.0))
        .gap(px(10.0))
        .child(
            div()
                .size(px(26.0))
                .rounded_full()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(colors.track.opacity(if dark { 0.22 } else { 0.16 }))
                .border_1()
                .border_color(colors.border.opacity(0.45))
                .child(icon(icon_path).size(ICON_LG).text_color(colors.track)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(6.0))
                .overflow_hidden()
                .child(
                    div()
                        .flex_shrink(1.0)
                        .text_sm()
                        .overflow_hidden()
                        .child(toast.message.clone()),
                )
                .when(!toast.actions.is_empty(), |this| this.child(actions_row)),
        )
        .child(
            div()
                .id(ElementId::from(("toast-close", id)))
                .size(px(24.0))
                .rounded_full()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(close_hover))
                .child(icon(CROSS).size(ICON_SM))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.begin_dismiss(id, cx);
                })),
        );

    let show_bar = active.shows_countdown_bar() && !reduced_motion;
    let remaining = active.remaining(now);

    div()
        .id(ElementId::from(("toast-card", id)))
        .relative()
        .left(px(offset_x))
        .opacity(opacity)
        .w_full()
        .occlude()
        .rounded(px(14.0))
        .backdrop_filter(Material::Popover.filters())
        .bg(colors.background.opacity(if dark { 0.88 } else { 0.93 }))
        .border_1()
        .border_color(glass::rim_border(dark))
        .text_color(colors.text)
        .overflow_hidden()
        .shadow(vec![glass::contact_shadow(dark)])
        .flex()
        .flex_col()
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            this.set_hovered(id, *hovered, cx);
        }))
        .child(main_row)
        .when(show_bar, |this| {
            this.child(
                div()
                    .absolute()
                    .left(px(12.0))
                    .right(px(12.0))
                    .bottom(px(3.5))
                    .h(px(2.5))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(colors.track.opacity(if dark { 0.22 } else { 0.16 }))
                    .child(
                        div()
                            .h_full()
                            .w(relative(remaining))
                            .rounded_full()
                            .bg(colors.track),
                    ),
            )
        })
}
