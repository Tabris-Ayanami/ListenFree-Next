use std::rc::Rc;

use crate::design::ICON_MD;
use gpui::{
    App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, Window, div, prelude::FluentBuilder, px,
};
use smallvec::SmallVec;

use crate::components::{icons::icon_shared, tooltip::build_tooltip};

pub type ChangeHandler<T> = dyn Fn(&T, &mut Window, &mut App);

#[derive(Clone)]
pub enum SegmentContent {
    Label(SharedString),
    Icon {
        path: SharedString,
        tooltip: SharedString,
    },
}

#[derive(IntoElement)]
pub struct SegmentedControl<T: Clone + PartialEq + 'static> {
    id: ElementId,
    options: SmallVec<[(T, SegmentContent); 5]>,
    selected: Option<T>,
    on_change: Option<Rc<ChangeHandler<T>>>,
    fit_content: bool,
    dialog_palette: bool,
    div: Div,
}

impl<T: Clone + PartialEq + 'static> SegmentedControl<T> {
    pub fn selected(mut self, selected: T) -> Self {
        self.selected = Some(selected);
        self
    }

    pub fn dialog_palette(mut self)->Self{self.dialog_palette=true;self}

    pub fn fit_content(mut self) -> Self {
        self.fit_content = true;
        self
    }

    pub fn option(mut self, value: T, label: impl Into<SharedString>) -> Self {
        self.options
            .push((value, SegmentContent::Label(label.into())));
        self
    }

    pub fn option_icon(
        mut self,
        value: T,
        path: impl Into<SharedString>,
        tooltip: impl Into<SharedString>,
    ) -> Self {
        self.options.push((
            value,
            SegmentContent::Icon {
                path: path.into(),
                tooltip: tooltip.into(),
            },
        ));
        self
    }

    pub fn on_change(mut self, on_change: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(on_change));
        self
    }
}

impl<T: Clone + PartialEq + 'static> Styled for SegmentedControl<T> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.div.style()
    }
}

impl<T: Clone + PartialEq + 'static> RenderOnce for SegmentedControl<T> {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let dialog_theme=self.dialog_palette.then(||super::alert::dialog_theme(cx));
        let theme=dialog_theme.as_ref().unwrap_or_else(||crate::canvas_background::accent_theme(cx));
        let bg = theme.background_primary;
        let dark = 0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5;

        let mut row = div()
            .flex()
            .when(!self.fit_content, |this| this.w_full())
            .rounded_full()
            .gap(px(3.0))
            .p(px(3.0))
            .backdrop_filter(crate::glass::Material::GlassPill.filters())
            .shadow(vec![crate::glass::pill_shadow(dark)])
            .border_1()
            .border_color(crate::glass::rim_border(dark))
            .bg(crate::glass::pill_tint(dark, false));

        for (i, (value, content)) in self.options.iter().enumerate() {
            let is_selected = self.selected.as_ref() == Some(value);
            let on_change = self.on_change.clone();
            let value = value.clone();
            // 复合 (名称, 索引) id：零每帧分配。各段被限定在本控件自己的 `.id(self.id)`
            // （下一行）之下，所以 `seg` + 索引对每个控件都唯一。
            let segment_id = ElementId::named_usize("seg", i);

            let segment = div()
                .id(segment_id)
                .when(!self.fit_content, |this| this.flex_1())
                .flex()
                .items_center()
                .justify_center()
                .px(px(11.0))
                .py(px(4.5))
                .text_xs()
                .font_weight(if is_selected {
                    gpui::FontWeight::SEMIBOLD
                } else {
                    gpui::FontWeight::MEDIUM
                })
                .cursor_pointer()
                .rounded_full()
                .when(is_selected, |this| {
                    this.bg(theme.button_primary)
                        .when(self.dialog_palette,|d|d.backdrop_filter(crate::glass::Material::GlassControl.filters()))
                        .border_1()
                        .border_color(gpui::rgba(0xffffff_3a))
                        .text_color(theme.button_primary_text)
                        .shadow_sm()
                })
                .when(!is_selected, |this| {
                    this.text_color(theme.text_secondary)
                        .hover(|this| this.bg(crate::glass::pill_hover_tint(dark, false)).text_color(theme.text))
                })
                .on_click(move |_, window, cx| {
                    if let Some(on_change) = &on_change {
                        on_change(&value, window, cx);
                    }
                });

            let segment = match content {
                SegmentContent::Label(label) => segment.child(label.clone()),
                SegmentContent::Icon { path, tooltip } => {
                    let text_color = if is_selected {
                        theme.button_primary_text
                    } else {
                        theme.text_secondary
                    };
                    segment
                        .child(
                            icon_shared(path.clone())
                                .size(ICON_MD)
                                .text_color(text_color),
                        )
                        .tooltip(build_tooltip(tooltip.clone()))
                }
            };

            row = row.child(segment);
        }

        self.div.id(self.id).child(row)
    }
}

pub fn segmented_control<T: Clone + PartialEq + 'static>(
    id: impl Into<ElementId>,
) -> SegmentedControl<T> {
    SegmentedControl {
        id: id.into(),
        options: SmallVec::new(),
        selected: None,
        on_change: None,
        fit_content: false,
        dialog_palette: false,
        div: div(),
    }
}
