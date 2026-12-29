use cntp_i18n::tr;
use gpui::*;
use prelude::FluentBuilder;

use crate::ui::queue::listenfree_queue_layout::PANEL_REGULAR_WIDTH;
use crate::ui::{
    components::{
        icons::CROSS,
        nav_button::nav_button,
        resizable::{ResizeEdge, resizable},
        tooltip::build_tooltip,
    },
    lyrics::Lyrics,
    models::Models,
    queue::Queue,
    theme::Theme,
};

// ─── RightSidebar 组件 ─────────────────────────────────────────────────

/// 队列面板的宽度上下限（px），由左边缘的拖拽手柄做钳位。
const QUEUE_MIN_WIDTH: f32 = 225.0;
const QUEUE_MAX_WIDTH: f32 = 800.0;

/// 队列 + 歌词这一列：队列面板可从其左边缘拖宽；歌词面板贴在底部，
/// 队列显示时可从其顶边缘拖高。
pub struct RightSidebar {
    queue: Entity<Queue>,
    lyrics: Entity<Lyrics>,
}

impl RightSidebar {
    pub fn new(cx: &mut App) -> Self {
        let queue = Queue::new(cx, cx.global::<Models>().show_queue.clone());
        let lyrics = Lyrics::new(cx);

        Self { queue, lyrics }
    }

    /// 共享的歌词模型：沉浸视图镜像它的已解析状态（含在线抓取），而不是二次加载
    /// 歌词。
    pub(crate) fn lyrics(&self) -> Entity<Lyrics> {
        self.lyrics.clone()
    }

    pub(super) fn set_detail_presentation(&self,detail:bool,cx:&mut App) {
        let models=cx.global::<Models>();
        let visible=if detail {models.detail_show_queue.clone()} else {models.show_queue.clone()};
        self.queue.update(cx,|queue,cx|queue.set_visibility_model(visible,detail,cx));
    }

    pub(super) fn detail_queue(&self)->Entity<Queue> { self.queue.clone() }

    /// 渲染可拖宽的右侧面板：队列与歌词采用全高度独立或分段呈现，避免挤压截断。
    pub fn render(&self, cx: &mut App, show_queue: bool, show_lyrics: bool) -> impl IntoElement {
        let theme = meliora_ui_core::canvas_background::theme(cx);
        use meliora_ui_core::{canvas_background as canvas, glass::Material};
        let optical = canvas::artwork_panel_glass(cx);
        let panel_tint = if optical {
            Material::Panel.tint_color(canvas::glass_theme(cx).background_secondary)
        } else { theme.background_secondary };

        let queue_width = cx.global::<Models>().queue_width.clone();
        let show_queue_model = cx.global::<Models>().show_queue.clone();
        let show_lyrics_model = cx.global::<Models>().show_lyrics.clone();

        let queue_entity = self.queue.clone();
        let lyrics =
            AnyView::from(self.lyrics.clone()).cached(StyleRefinement::default().size_full());

        resizable("queue-resizable", queue_width, ResizeEdge::Left)
            .min_size(px(QUEUE_MIN_WIDTH))
            .max_size(px(QUEUE_MAX_WIDTH))
            .default_size(px(PANEL_REGULAR_WIDTH))
            .h_full()
            .child(
                div()
                    .h_full()
                    .w_full()
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .when(optical, |el| el.backdrop_filter(Material::Panel.filters()))
                    .bg(panel_tint)
                    .when(crate::ui::library::album_view::mosaic_host::mosaic_active(cx), |el|el.occlude())
                    .flex()
                    .flex_col()
                    .when(show_queue && !show_lyrics, {
                        let queue_entity = queue_entity.clone();
                        move |d| {
                            let queue_view = AnyView::from(queue_entity)
                                .cached(StyleRefinement::default().size_full());
                            d.child(
                                div()
                                    .h_full()
                                    .w_full()
                                    .min_w(px(0.0))
                                    .min_h(px(0.0))
                                    .overflow_hidden()
                                    .child(queue_view),
                            )
                        }
                    })
                    .when(!show_queue && show_lyrics, |d| {
                        let show_lyrics_model = show_lyrics_model.clone();
                        d.child(
                            div()
                                .h_full()
                                .w_full()
                                .flex()
                                .flex_col()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .h(px(40.0))
                                        .px(px(14.0))
                                        .border_b_1()
                                        .border_color(theme.border_color)
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::BOLD)
                                                .child(tr!("LYRICS")),
                                        )
                                        .child(
                                            nav_button("close-lyrics", CROSS).canvas()
                                                .on_click(move |_, _, cx| {
                                                    show_lyrics_model.update(cx, |v, cx| {
                                                        *v = false;
                                                        // gpui 的 update 不自动通知：暂停/静止时
                                                        // 没有其它失效源，不补会表现为"点了没
                                                        // 反应"（controls.rs 同款惯例）
                                                        cx.notify();
                                                    });
                                                })
                                                .tooltip(build_tooltip(tr!("CLOSE"))),
                                        ),
                                )
                                .child(div().flex_1().h_full().overflow_hidden().child(lyrics)),
                        )
                    })
                    .when(show_queue && show_lyrics, {
                        let show_queue_model = show_queue_model.clone();
                        let show_lyrics_model = show_lyrics_model.clone();
                        let base_bg = theme.background_primary;
                        let dark = if base_bg.alpha == 0.0 {
                            0.2126 * theme.text.red
                                + 0.7152 * theme.text.green
                                + 0.0722 * theme.text.blue
                                > 0.5
                        } else {
                            0.2126 * base_bg.red + 0.7152 * base_bg.green + 0.0722 * base_bg.blue
                                < 0.5
                        };
                        move |d| {
                            use meliora_ui_core::glass;
                            // 两者同时开启时，默认呈现队列，并在顶部提供 Liquid Glass 分段开关切换
                            let queue_view = AnyView::from(queue_entity)
                                .cached(StyleRefinement::default().size_full());
                            d.child(
                                div()
                                    .h_full()
                                    .w_full()
                                    .flex()
                                    .flex_col()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .h(px(42.0))
                                            .px(px(10.0))
                                            .border_b_1()
                                            .border_color(theme.border_color)
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(2.0))
                                                    .p(px(2.5))
                                                    .rounded_full()
                                                    .backdrop_filter(Material::GlassPill.filters())
                                                    .bg(glass::pill_tint(dark, false))
                                                    .border_1()
                                                    .border_color(glass::rim_border(dark))
                                                    .shadow(vec![glass::pill_shadow(dark)])
                                                    .child(
                                                        div()
                                                            .id("right-sidebar-queue-tab")
                                                            .px(px(12.0))
                                                            .py(px(3.5))
                                                            .rounded_full()
                                                            .text_xs()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .bg(if dark {
                                                                rgba(0xffffff_34)
                                                            } else {
                                                                rgba(0xffffff_c4)
                                                            })
                                                            .border_1()
                                                            .border_color(glass::rim_border(dark))
                                                            .shadow(vec![glass::pill_shadow(dark)])
                                                            .text_color(theme.text)
                                                            .cursor_pointer()
                                                            .child(tr!("QUEUE_TITLE")),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("right-sidebar-lyrics-tab")
                                                            .px(px(12.0))
                                                            .py(px(3.5))
                                                            .rounded_full()
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(theme.text_secondary)
                                                            .cursor_pointer()
                                                            .hover(move |s| {
                                                                s.bg(glass::pill_hover_tint(
                                                                    dark, false,
                                                                ))
                                                                .text_color(theme.text)
                                                            })
                                                            .on_click(move |_, _, cx| {
                                                                show_queue_model.update(
                                                                    cx,
                                                                    |v, cx| {
                                                                        *v = false;
                                                                        // update 不自动通知，见 close-lyrics
                                                                        cx.notify();
                                                                    },
                                                                );
                                                            })
                                                            .child(tr!("LYRICS", "Lyrics")),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .id("close-sidebar-wrap")
                                                    .size(px(26.0))
                                                    .rounded_full()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .hover(|s| s.bg(theme.nav_button_hover))
                                                    .child(
                                                        nav_button("close-sidebar", CROSS).canvas()
                                                            .on_click(move |_, _, cx| {
                                                                show_lyrics_model.update(
                                                                    cx,
                                                                    |v, cx| {
                                                                        *v = false;
                                                                        // update 不自动通知，见 close-lyrics
                                                                        cx.notify();
                                                                    },
                                                                );
                                                            })
                                                            .tooltip(build_tooltip(tr!(
                                                                "CLOSE", "Close"
                                                            ))),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .h_full()
                                            .min_w(px(0.0))
                                            .min_h(px(0.0))
                                            .overflow_hidden()
                                            .child(queue_view),
                                    ),
                            )
                        }
                    }),
            )
    }
}
