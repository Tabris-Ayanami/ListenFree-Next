use std::rc::Rc;

use crate::design::ICON_MD;
use cntp_i18n::tr;
use gpui::{
    Anchor, App, Div, ElementId, InteractiveElement, IntoElement, MouseButton, ParentElement,
    RenderOnce, ScrollHandle, SharedString, StatefulInteractiveElement, StyleRefinement, Styled,
    Window, actions, anchored, deferred, div, prelude::FluentBuilder, px,
};
use smallvec::SmallVec;

use crate::{
    components::{
        icons::{CHECK, CHEVRON_DOWN, icon},
        segmented_control::ChangeHandler,
    },
    theme::Theme,
};

actions!(
    dropdown,
    [
        Close,
        SelectNext,
        SelectPrev,
        Confirm,
        SelectFirst,
        SelectLast
    ]
);

/// 主题化的类 select 下拉框：一个按钮，打开可键盘导航的锚定选项列表，并通过 `on_change`
/// 上报选择结果。
#[derive(IntoElement)]
pub struct Dropdown<T: Clone + PartialEq + 'static> {
    id: ElementId,
    options: SmallVec<[(T, SharedString, bool); 10]>,
    selected: Option<T>,
    on_change: Option<Rc<ChangeHandler<T>>>,
    div: Div,
}

impl<T: Clone + PartialEq + 'static> Dropdown<T> {
    pub fn selected(mut self, selected: T) -> Self {
        self.selected = Some(selected);
        self
    }

    pub fn option(mut self, value: T, label: impl Into<SharedString>) -> Self {
        self.options.push((value, label.into(), true));
        self
    }

    pub fn disabled_option(mut self, value: T, label: impl Into<SharedString>) -> Self {
        self.options.push((value, label.into(), false));
        self
    }

    pub fn on_change(mut self, on_change: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(on_change));
        self
    }
}

impl<T: Clone + PartialEq + 'static> Styled for Dropdown<T> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.div.style()
    }
}

/// 高亮选项的键盘导航：前后一步并环绕；`None`（尚未高亮任何东西）时从列表对应的一端进入。
fn enabled_highlight<T>(
    current: Option<usize>,
    options: &[(T, SharedString, bool)],
    forward: bool,
) -> Option<usize> {
    if options.is_empty() {
        return None;
    }
    let mut next = current.filter(|&i| i < options.len());
    for _ in 0..options.len() {
        next = cycled_highlight(next, options.len(), forward);
        if next.is_some_and(|i| options[i].2) {
            return next;
        }
    }
    None
}

fn cycled_highlight(current: Option<usize>, option_count: usize, forward: bool) -> Option<usize> {
    let last = option_count.saturating_sub(1);
    match (current, forward) {
        (Some(index), true) => Some(if index < last { index + 1 } else { 0 }),
        (Some(index), false) => Some(if index > 0 { index - 1 } else { last }),
        (None, true) => Some(0),
        (None, false) => Some(last),
    }
}

impl<T: Clone + PartialEq + 'static> RenderOnce for Dropdown<T> {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let is_open = window.use_keyed_state((self.id.clone(), "open"), cx, |_, _| false);
        let highlighted_index =
            window.use_keyed_state((self.id.clone(), "highlighted"), cx, |_, _| None::<usize>);
        let scroll_handle = window
            .use_keyed_state((self.id.clone(), "scroll"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        let focus_handle = window
            .use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx);

        let theme = cx.global::<Theme>();

        // 用 Rc 共享选项：打开弹窗的路径每帧会把它克隆进好几个闭包，否则每次都要深拷贝整个
        // SmallVec。
        let options = Rc::new(self.options);

        let display_text = if let Some(option) = &self.selected {
            options
                .iter()
                .find(|(v, _, _)| v == option)
                .map(|(_, l, _)| l.clone())
                .unwrap_or_else(|| tr!("DROPDOWN_PLACEHOLDER").into())
        } else {
            tr!("DROPDOWN_PLACEHOLDER", "Select...").into()
        };

        let width = self.div.style().size.width;

        let button = self
            .div
            .bg(theme.button_secondary)
            .border_color(theme.button_secondary_border)
            .id(self.id)
            .child(
                div()
                    .flex_grow(1.0)
                    .flex_shrink(1.0)
                    .text_sm()
                    .line_height(px(14.0))
                    .text_color(theme.text)
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(display_text),
            )
            .child(
                icon(CHEVRON_DOWN)
                    .size(ICON_MD)
                    .flex_shrink_0()
                    .text_color(theme.text_secondary),
            )
            .hover(|this| {
                this.bg(theme.button_secondary_hover)
                    .border_color(theme.button_secondary_border_hover)
            })
            .active(|this| {
                this.bg(theme.button_secondary_active)
                    .border_color(theme.button_secondary_border_active)
            })
            .on_mouse_down(MouseButton::Left, {
                let was_open = *is_open.read(cx);
                let is_open = is_open.clone();
                let highlighted = highlighted_index.clone();
                let focus_handle = focus_handle.clone();
                let scroll_handle = scroll_handle.clone();
                let selected_index = self
                    .selected
                    .as_ref()
                    .and_then(|v| options.iter().position(|(x, _, _)| x == v));

                let options = options.clone();
                move |_, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();

                    is_open.write(cx, !was_open);
                    if !was_open {
                        let selected = selected_index.filter(|&i| options[i].2);
                        highlighted.write(cx, selected);
                        if let Some(index) = selected {
                            scroll_handle.scroll_to_item(index);
                            // First prepaint can precede the scroll viewport's
                            // geometry initialization. Reveal again once the
                            // popup has been laid out, only on this opening and
                            // only while the user has not moved the highlight.
                            let scroll = scroll_handle.clone();
                            let is_open = is_open.clone();
                            let highlighted = highlighted.clone();
                            window.on_next_frame(move |window, cx| {
                                if *is_open.read(cx) && *highlighted.read(cx) == Some(index) {
                                    // Frame callbacks run before paint, so the
                                    // following frame is the first one with
                                    // measured popup child/viewport bounds.
                                    window.on_next_frame(move |window, cx| {
                                        if *is_open.read(cx) && *highlighted.read(cx) == Some(index)
                                        {
                                            scroll.scroll_to_item(index);
                                            window.refresh();
                                        }
                                    });
                                    window.refresh();
                                }
                            });
                        } else {
                            scroll_handle.set_offset(gpui::point(px(0.), px(0.)));
                        }
                        focus_handle.focus(window, cx);
                    }
                }
            });

        let popup = if *is_open.read(cx) {
            let selected_index = self
                .selected
                .and_then(|i| options.iter().position(|(v, _, _)| v == &i));
            let highlighted = *highlighted_index.read(cx);

            let popup_content = div()
                .id("dropdown-popup")
                .occlude()
                .w(width.unwrap_or(px(150.0).into()))
                .max_h(px(300.0))
                .overflow_y_scroll()
                .track_scroll(&scroll_handle)
                .bg(theme.elevated_background)
                .border_1()
                .border_color(theme.elevated_border_color)
                .rounded(px(theme.radius_md))
                .shadow_md()
                .p(px(3.0))
                .mt(px(4.0))
                .track_focus(focus_handle)
                // 弹层是"从固定集合里选一个值"的选项列表，不是命令菜单。
                .role(gpui::Role::ListBox)
                .key_context("Dropdown")
                .on_action({
                    let is_open = is_open.clone();
                    move |_: &Close, _, cx| {
                        is_open.write(cx, false);
                    }
                })
                .on_action({
                    let highlighted = highlighted_index.clone();
                    let options = options.clone();
                    let scroll = scroll_handle.clone();
                    move |_: &SelectNext, _, cx| {
                        highlighted.update(cx, |v, cx| {
                            *v = enabled_highlight(*v, &options, true);
                            if let Some(index) = *v {
                                scroll.scroll_to_item(index);
                            }
                            cx.notify();
                        });
                    }
                })
                .on_action({
                    let highlighted = highlighted_index.clone();
                    let options = options.clone();
                    let scroll = scroll_handle.clone();
                    move |_: &SelectPrev, _, cx| {
                        highlighted.update(cx, |v, cx| {
                            *v = enabled_highlight(*v, &options, false);
                            if let Some(index) = *v {
                                scroll.scroll_to_item(index);
                            }
                            cx.notify();
                        });
                    }
                })
                .on_action({
                    let highlighted = highlighted_index.clone();
                    let options = options.clone();
                    let scroll = scroll_handle.clone();
                    move |_: &SelectFirst, _, cx| {
                        let index = enabled_highlight(None, &options, true);
                        highlighted.write(cx, index);
                        if let Some(index) = index {
                            scroll.scroll_to_item(index);
                        }
                    }
                })
                .on_action({
                    let highlighted = highlighted_index.clone();
                    let options = options.clone();
                    let scroll = scroll_handle.clone();
                    move |_: &SelectLast, _, cx| {
                        let index = enabled_highlight(None, &options, false);
                        highlighted.write(cx, index);
                        if let Some(index) = index {
                            scroll.scroll_to_item(index);
                        }
                    }
                })
                .on_action({
                    let is_open = is_open.clone();
                    let highlighted = highlighted_index.clone();
                    let options = options.clone();
                    let on_change = self.on_change.clone();
                    move |_: &Confirm, window, cx| {
                        if let Some(option) = highlighted.read(cx).and_then(|i| options.get(i))
                            && option.2
                            && let Some(on_change) = &on_change
                        {
                            (on_change)(&option.0, window, cx);
                            is_open.write(cx, false);
                        }
                    }
                })
                .on_mouse_down_out({
                    let is_open = is_open.clone();
                    move |_, _, cx| {
                        is_open.write(cx, false);
                    }
                })
                .children(options.iter().enumerate().map(|(idx, option)| {
                    let is_selected = selected_index.is_some_and(|v| v == idx);
                    let enabled = option.2;
                    let is_highlighted = enabled && highlighted.is_some_and(|v| v == idx);
                    let label = option.1.clone();

                    div()
                        .id(idx)
                        .px(px(6.0))
                        .py(px(5.0))
                        .rounded(px(theme.radius_sm))
                        .when(enabled, |el| el.cursor_pointer())
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .text_sm()
                        .border_1()
                        .when(is_highlighted, |this| {
                            this.bg(theme.menu_item_hover)
                                .border_color(theme.menu_item_border_hover)
                        })
                        .child(
                            div()
                                .w(px(18.0))
                                .h(px(18.0))
                                .pt(px(0.5))
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(is_selected, |this| {
                                    this.child(
                                        icon(CHECK).size(ICON_MD).text_color(theme.text_secondary),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex_grow(1.0)
                                .overflow_hidden()
                                .text_ellipsis()
                                .text_color(if enabled {
                                    theme.text
                                } else {
                                    theme.text_disabled
                                })
                                .child(label),
                        )
                        .on_click({
                            let highlighted = highlighted_index.clone();
                            let on_change = self.on_change.clone();
                            let is_open = is_open.clone();
                            let value = option.0.clone();

                            move |_, window, cx| {
                                if !enabled {
                                    return;
                                }
                                highlighted.write(cx, Some(idx));
                                if let Some(on_change) = &on_change {
                                    (on_change)(&value, window, cx);
                                }
                                is_open.write(cx, false);
                            }
                        })
                }));

            Some(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .child(deferred(popup_content)),
            )
        } else {
            None
        };

        div()
            .id("dropdown-container")
            .relative()
            .child(button)
            .children(popup)
    }
}

pub fn dropdown<T: Clone + PartialEq + 'static>(id: impl Into<ElementId>) -> Dropdown<T> {
    Dropdown {
        id: id.into(),
        options: SmallVec::new(),
        selected: None,
        on_change: None,
        div: div()
            .px(px(10.0))
            .py(px(8.0))
            .text_sm()
            .border_1()
            .rounded(px(4.0))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .w(px(150.0)),
    }
}

#[cfg(test)]
mod disabled_tests {
    use super::*;
    #[test]
    fn disabled_choices_are_skipped_by_keyboard_navigation() {
        let options = [
            ("Flow", "Flow".into(), false),
            ("Grid", "Grid".into(), true),
            ("Mosaic", "Mosaic".into(), true),
        ];
        assert_eq!(enabled_highlight(None, &options, true), Some(1));
        assert_eq!(enabled_highlight(None, &options, false), Some(2));
        assert_eq!(enabled_highlight(Some(2), &options, true), Some(1));
        assert_eq!(enabled_highlight(Some(1), &options, false), Some(2));
        assert_eq!(enabled_highlight(None, &options[..1], true), None);
        assert_eq!(enabled_highlight(None, &options[..0], false), None);
        assert_eq!(enabled_highlight(Some(99), &options, false), Some(2));
    }
}
