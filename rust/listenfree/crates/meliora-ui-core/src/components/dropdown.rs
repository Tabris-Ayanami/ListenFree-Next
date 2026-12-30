use std::{rc::Rc, time::{Duration, Instant}};

use crate::design::ICON_MD;
use cntp_i18n::tr;
use gpui::{
    Anchor, App, Div, ElementId, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    RenderOnce, ScrollHandle, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, TextRun, Transformation,
    Window, actions, anchored, deferred, div, prelude::FluentBuilder, px, rgb, rgba, svg, radians,
};
use smallvec::SmallVec;
use palette::Mix;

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
    original_settings: bool,
}

impl<T: Clone + PartialEq + 'static> Dropdown<T> {
    /// Use the original SettingsSelect.qml row sizing, palette and popup motion.
    /// Other Meliora dropdown call sites retain their existing layout.
    pub fn original_settings_select(mut self) -> Self {
        self.original_settings = true;
        self
    }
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

// Original SettingsSelect.qml (28px trigger, six 34px rows at most,
// 190/150ms menu and 160ms chevron; AppTheme scales all durations).
fn settings_select_width(text_width: f32) -> f32 {
    (text_width + 38.).clamp(96., 206.)
}
fn settings_menu_height(count: usize) -> f32 {
    count.min(6) as f32 * 34. + 10.
}
#[derive(Clone, Copy, Debug)]
struct SelectTrack {
    current: f32,
    from: f32,
    target: f32,
    transition: Option<(Instant, Duration)>,
}
impl Default for SelectTrack {
    fn default() -> Self { Self { current: 0., from: 0., target: 0., transition: None } }
}
impl SelectTrack {
    fn step(&mut self, now: Instant, target: f32, duration: Duration, easing: u8) -> f32 {
        if let Some((start, span)) = self.transition {
            let t = (now.saturating_duration_since(start).as_secs_f32() / span.as_secs_f32()).clamp(0.,1.);
            let eased = match easing { 0 => t, 2 if self.target == 0. => t.powi(3), _ => 1. - (1. - t).powi(3) };
            self.current = self.from + (self.target - self.from) * eased;
            if t >= 1. { self.current = self.target; self.transition = None; }
        }
        if duration.is_zero() {
            self.current = target; self.from = target; self.target = target; self.transition = None;
        } else if self.target != target {
            self.from = self.current;
            self.target = target;
            self.transition = if self.current == target { None } else { Some((now, duration)) };
        }
        self.current
    }
}
#[derive(Clone, Debug, Default)]
struct SelectMotion {
    popup: SelectTrack, arrow: SelectTrack, hover: SelectTrack, focus: SelectTrack,
    highlights: SmallVec<[(usize,SelectTrack);4]>,
}
#[derive(Clone, Debug)]
struct SelectFrame {
    progress: f32, arrow: f32, hover: f32, focus: f32,
    highlights: SmallVec<[(usize,f32);4]>, visible: bool, animating: bool,
}
impl SelectFrame {
    fn settled(open: bool) -> Self { let progress = if open {1.} else {0.}; Self{progress,arrow:progress,hover:0.,focus:0.,highlights:SmallVec::new(),visible:open,animating:false} }
    fn highlight(&self, index: usize) -> f32 { self.highlights.iter().find(|(i,_)| *i==index).map_or(0.,|(_,v)|*v) }
}
impl SelectMotion {
    #[allow(clippy::too_many_arguments)]
    fn step(&mut self, now: Instant, open: bool, popup_ms: u64, arrow_ms: u64,
        hovered: bool, focused: bool, tint_ms: u64, highlighted: Option<usize>, row_ms: u64) -> SelectFrame {
        let target = if open {1.} else {0.};
        let progress = self.popup.step(now, target, Duration::from_millis(popup_ms), 2);
        let arrow = self.arrow.step(now, target, Duration::from_millis(arrow_ms), 1);
        let hover = self.hover.step(now, if hovered||open {1.} else {0.}, Duration::from_millis(tint_ms), 0);
        let focus = self.focus.step(now, if focused||open {1.} else {0.}, Duration::from_millis(tint_ms), 0);
        let visible=open||progress>0.;
        // Only the highlighted and fading-out rows need a state entry. A long
        // font list does not allocate a transition state for every static row.
        if visible {
            if let Some(index)=highlighted && !self.highlights.iter().any(|(i,_)|*i==index){
                self.highlights.push((index,SelectTrack::default()));
            }
            for (i,track) in &mut self.highlights {
                track.step(now,if Some(*i)==highlighted{1.}else{0.},Duration::from_millis(row_ms),0);
            }
            self.highlights.retain(|(_,track)|track.current>0.||track.transition.is_some()||track.target>0.);
        }else{self.highlights.clear();}
        let highlights=self.highlights.iter().map(|(i,track)|(*i,track.current)).collect();
        let animating=self.popup.transition.is_some()||self.arrow.transition.is_some()||self.hover.transition.is_some()||self.focus.transition.is_some()||self.highlights.iter().any(|(_,track)|track.transition.is_some());
        SelectFrame{progress,arrow,hover,focus,highlights,visible,animating}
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
            .read(cx).clone();
        let original = self.original_settings;
        let open = *is_open.read(cx);
        let trigger_focus = if original {
            Some(window.use_keyed_state((self.id.clone(), "trigger-focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone())
        } else { None };
        let trigger_hover = if original { Some(window.use_keyed_state((self.id.clone(), "trigger-hover"), cx, |_, _| false)) } else { None };
        let focused = trigger_focus
            .as_ref()
            .is_some_and(|focus| focus.is_focused(window))
            && window.last_input_was_keyboard();
        let selected_highlight = highlighted_index.read(cx).filter(|&idx| idx < self.options.len() && self.options[idx].2);
        let menu_frame = if original {
            let reduced = crate::util::reduced_motion_enabled(cx);
            let popup_ms = if reduced {0} else {crate::util::motion_duration_ms(cx, if open {190} else {150})};
            let arrow_ms = if reduced {0} else {crate::util::motion_duration_ms(cx,160)};
            let tint_ms = if reduced {0} else {crate::util::motion_duration_ms(cx,100)};
            let row_ms = if reduced {0} else {crate::util::motion_duration_ms(cx,90)};
            let hovered=trigger_hover.as_ref().is_some_and(|state|*state.read(cx));
            let motion = window.use_keyed_state((self.id.clone(), "settings-select-motion"), cx, |_, _| SelectMotion::default());
            motion.update(cx, |state, _| state.step(Instant::now(),open,popup_ms,arrow_ms,hovered,focused,tint_ms,selected_highlight,row_ms))
        } else { SelectFrame::settled(open) };
        if menu_frame.animating { window.request_animation_frame(); }
        let theme = cx.global::<Theme>();
        let dark = theme.background_primary.red * 0.2126 + theme.background_primary.green * 0.7152 + theme.background_primary.blue * 0.0722 < 0.5;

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

        // SettingsRow.qml reserves a 206px editor, while SettingsSelect.qml
        // uses a measured 96px minimum and text width + 38px, not a fixed bar.
        let measured_width = if original {
            let style = window.text_style();
            let run = TextRun { len: display_text.len(), font: style.font(), color: style.color,
                background_color: None, underline: None, strikethrough: None, letter_spacing: None };
            let line = window.text_system().shape_line(display_text.clone(), px(11.), &[run], None);
            settings_select_width(f32::from(line.x_for_index(line.len())))
        } else { 0. };
        if original {
            // QML draws the border inside its background rectangle: compensate
            // GPUI's layout border so the text stays 11px from the left and
            // chevron 9px from the right even when the focus border is 2px.
            let border = if focused || open { 1.5 } else { 1. };
            self.div = self
                .div
                .w(px(measured_width))
                .h(px(30.))
                .py(px(0.))
                .pl(px(12. - border))
                .pr(px(10. - border))
                .rounded_full()
                .gap(px(4.))
                .max_w_full();
        }
        let width = self.div.style().size.width;
        let selected_index = self.selected.as_ref().and_then(|v| options.iter().position(|(x,_,_)|x==v));
        let change_open = Rc::new({
            let is_open = is_open.clone();
            let highlighted = highlighted_index.clone();
            let focus_handle = focus_handle.clone();
            let trigger_focus = trigger_focus.clone();
            let scroll_handle = scroll_handle.clone();
            let options = options.clone();
            move |show: bool, window: &mut Window, cx: &mut App| {
                is_open.write(cx, show);
                if show {
                    let selected = selected_index.filter(|&i| options[i].2);
                    highlighted.write(cx, selected);
                    if let Some(index) = selected {
                        scroll_handle.scroll_to_item(index);
                        let scroll = scroll_handle.clone();
                        let is_open = is_open.clone();
                        let highlighted = highlighted.clone();
                        window.on_next_frame(move |window, cx| {
                            if *is_open.read(cx) && *highlighted.read(cx) == Some(index) {
                                window.on_next_frame(move |window,cx| {
                                    if *is_open.read(cx) && *highlighted.read(cx) == Some(index) {
                                        scroll.scroll_to_item(index);
                                        window.refresh();
                                    }
                                });
                                window.refresh();
                            }
                        });
                    } else { scroll_handle.set_offset(gpui::point(px(0.),px(0.))); }
                    focus_handle.focus(window,cx);
                } else if window.last_input_was_keyboard()
                    && let Some(focus) = &trigger_focus
                {
                    focus.focus(window, cx);
                }
            }
        });
        let arrow = if original {
            svg().path(SharedString::new_static(CHEVRON_DOWN)).size(px(10.)).flex_shrink_0()
                .text_color(rgb(if dark {0xc8d0d6} else {0x72767a}))
                .with_transformation(Transformation::rotate(radians(std::f32::consts::PI * menu_frame.arrow)))
                .into_any_element()
        } else { icon(CHEVRON_DOWN).size(ICON_MD).flex_shrink_0().text_color(theme.text_secondary).into_any_element() };
        let button = self
            .div
            .backdrop_filter(crate::glass::Material::GlassControl.filters())
            .shadow(vec![crate::glass::pill_shadow(dark)])
            .bg(crate::glass::pill_tint(dark, false))
            .border_color(crate::glass::rim_border(dark))
            .id(self.id)
            .when(original, |d| {
                let base_bg = if dark {
                    rgba(0x28323e_66)
                } else {
                    rgba(0xffffff_8c)
                };
                let hover_bg = if dark {
                    rgba(0x3a4858_82)
                } else {
                    rgba(0xffffff_b8)
                };
                let rest_border = if dark {
                    rgba(0xffffff_36)
                } else {
                    rgba(0x1c2630_24)
                };
                let focus_border = if dark {
                    rgba(0xffffff_74)
                } else {
                    rgba(0x3b6899_7a)
                };
                d.bg(base_bg.mix(hover_bg, menu_frame.hover))
                    .border_color(rest_border.mix(focus_border, menu_frame.focus))
                    .when(focused || open, |d| d.border_color(focus_border))
            })
            .when_some(trigger_focus.clone(), |d,focus| d.track_focus(&focus).tab_index(0).role(gpui::Role::Button))
            .child(div().flex_grow(1.0).flex_shrink(1.0).min_w_0()
                .text_sm().line_height(px(14.0)).text_color(theme.text)
                .when(original, |d| d.text_size(px(11.)).text_color(rgb(if dark {0xeef2f5} else {0x303236})))
                .overflow_hidden().whitespace_nowrap().text_ellipsis().child(display_text))
            .child(arrow)
            .when(!original, |d| d.hover(|d| d.bg(theme.button_secondary_hover).border_color(theme.button_secondary_border_hover))
                .active(|d|d.bg(theme.button_secondary_active).border_color(theme.button_secondary_border_active)))
            .when_some(trigger_hover, |d,state| d.on_hover(move|hovered:&bool,_,cx|state.write(cx,*hovered)))
            .on_mouse_down(MouseButton::Left, {
                let toggle=change_open.clone();
                move |_,window,cx| { cx.stop_propagation();window.prevent_default();toggle(!open,window,cx); }
            })
            .when(original, |d| d.on_key_down({
                let toggle=change_open.clone();
                move |event:&KeyDownEvent,window,cx| {
                    let next=match event.keystroke.key.as_str(){
                        "space"|" "|"enter"|"return" => Some(!open),
                        "down" => Some(true),
                        "escape" if open => Some(false),
                        _=>None,
                    };
                    if let Some(next)=next { cx.stop_propagation();window.prevent_default();toggle(next,window,cx); }
                }
            }));

        let popup = if menu_frame.visible {
            let highlighted = *highlighted_index.read(cx);
            let scale = if original { 0.985 + 0.015 * menu_frame.progress } else { 1. };
            let popup_height = settings_menu_height(options.len()) * scale;
            let glass = crate::glass::Material::Popover;
            let mut rows = Vec::with_capacity(options.len());
            for (idx, option) in options.iter().enumerate() {
                let is_selected = selected_index == Some(idx);
                let enabled = option.2;
                let is_highlighted = enabled && highlighted == Some(idx);
                let label = option.1.clone();
                let row = div().id(idx).px(px(6.)).py(px(5.)).rounded(px(theme.radius_sm))
                    .flex().items_center().gap(px(7.)).text_sm().border_1()
                    .when(original, |d| d.h(px(34.*scale)).flex_shrink_0().px(px(11.*scale)).py(px(0.))
                        .gap(px(0.)).border_0().rounded(px(8.*scale)).text_size(px(11.*scale))
                        .font_weight(if is_selected {FontWeight::SEMIBOLD} else {FontWeight::NORMAL}))
                    .when(open && enabled, |d| d.cursor_pointer())
                    .when(original && menu_frame.highlight(idx)>0., |d| {
                        let mut color=rgba(if dark {0x4f647534} else {0xdbeef9ff});color.alpha*=menu_frame.highlight(idx);d.bg(color)
                    })
                    .when(!original && is_highlighted, |d| d.bg(theme.menu_item_hover).border_color(theme.menu_item_border_hover))
                    .when(!original, |d| d.child(div().w(px(18.)).h(px(18.)).pt(px(0.5))
                        .flex().items_center().justify_center()
                        .when(is_selected, |d| d.child(icon(CHECK).size(ICON_MD).text_color(theme.text_secondary)))))
                    .child(div().flex_grow(1.).min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis()
                        .text_color(if !enabled {theme.text_disabled} else if original {rgb(if dark {0xf0f4f7} else {0x25282b})} else {theme.text})
                        .child(label))
                    .when(open && enabled && original, |d| d.on_hover({
                        let highlighted=highlighted_index.clone();
                        move |hovered:&bool,_,cx| if *hovered {highlighted.write(cx,Some(idx));}
                    }))
                    .when(open, |d| d.on_click({
                        let highlighted=highlighted_index.clone();
                        let on_change=self.on_change.clone();
                        let toggle=change_open.clone();
                        let value=option.0.clone();
                        move |_,window,cx| {
                            if !enabled {return;}
                            highlighted.write(cx,Some(idx));
                            if let Some(on_change)=&on_change {(on_change)(&value,window,cx);}
                            toggle(false,window,cx);
                        }
                    }));
                rows.push(row.into_any_element());
            }
            let popup_content = div().id("dropdown-popup")
                .w(width.unwrap_or(px(150.0).into())).max_h(px(300.))
                .backdrop_filter(glass.filters()).bg(glass.tint_color(theme.elevated_background))
                .border_1().border_color(crate::glass::rim_border(dark)).rounded(px(14.))
                .shadow_lg().p(px(4.)).mt(px(4.))
                .when(original, |d| d.w(px(measured_width*scale)).h(px(popup_height)).max_h(px(popup_height))
                    .ml(px(measured_width*(1.-scale)*0.5)).mt(px(4.-5.*(1.-menu_frame.progress)))
                    // 5px total inset including GPUI's layout border, as in
                    // the Qt popup's painted background border and padding.
                    .p(px((5.*scale-1.).max(0.))).rounded(px(14.*scale)).opacity(menu_frame.progress.clamp(0.,1.))
                    .bg(glass.tint(if dark {0x222a34f2} else {0xf9fbfef5}))
                    .border_color(crate::glass::rim_border(dark)))
                .when(open, |d| d.occlude().overflow_y_scroll().overflow_x_hidden().track_scroll(&scroll_handle)
                    .track_focus(&focus_handle).role(gpui::Role::ListBox).key_context("Dropdown")
                    .on_action({let toggle=change_open.clone();move |_:&Close,window,cx| toggle(false,window,cx)})
                    .on_action({
                        let highlighted=highlighted_index.clone();let options=options.clone();let scroll=scroll_handle.clone();
                        move |_:&SelectNext,_,cx| highlighted.update(cx,|v,cx|{*v=enabled_highlight(*v,&options,true);if let Some(i)=*v{scroll.scroll_to_item(i);}cx.notify();})
                    })
                    .on_action({
                        let highlighted=highlighted_index.clone();let options=options.clone();let scroll=scroll_handle.clone();
                        move |_:&SelectPrev,_,cx| highlighted.update(cx,|v,cx|{*v=enabled_highlight(*v,&options,false);if let Some(i)=*v{scroll.scroll_to_item(i);}cx.notify();})
                    })
                    .on_action({
                        let highlighted=highlighted_index.clone();let options=options.clone();let scroll=scroll_handle.clone();
                        move |_:&SelectFirst,_,cx|{let i=enabled_highlight(None,&options,true);highlighted.write(cx,i);if let Some(i)=i{scroll.scroll_to_item(i);}}
                    })
                    .on_action({
                        let highlighted=highlighted_index.clone();let options=options.clone();let scroll=scroll_handle.clone();
                        move |_:&SelectLast,_,cx|{let i=enabled_highlight(None,&options,false);highlighted.write(cx,i);if let Some(i)=i{scroll.scroll_to_item(i);}}
                    })
                    .on_action({
                        let highlighted=highlighted_index.clone();let options=options.clone();let on_change=self.on_change.clone();let toggle=change_open.clone();
                        move |_:&Confirm,window,cx| if let Some(option)=highlighted.read(cx).and_then(|i|options.get(i)) && option.2 && let Some(on_change)=&on_change {(on_change)(&option.0,window,cx);toggle(false,window,cx);}
                    })
                    .on_mouse_down_out({let is_open=is_open.clone();move |_,_,cx|is_open.write(cx,false)}));
            let popup_content = if open { popup_content.children(rows) } else {
                // Exit is paint-only: preserve its last scroll offset without
                // handing old options, focus, or pointer events to the user.
                popup_content.overflow_hidden().child(div().relative().size_full().overflow_hidden()
                    .child(div().absolute().left_0().right_0().top(scroll_handle.offset().y).flex().flex_col().children(rows)))
            };
            Some(anchored().anchor(Anchor::TopLeft).child(deferred(popup_content)))
        } else { None };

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
        original_settings: false,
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

#[cfg(test)]
mod settings_select_tests {
    use super::*;
    #[test]
    fn original_settings_select_measures_and_caps_window_geometry() {
        assert_eq!(settings_select_width(20.),96.);
        assert_eq!(settings_select_width(100.),138.);
        assert_eq!(settings_select_width(500.),206.);
        assert_eq!(settings_menu_height(2),78.);
        assert_eq!(settings_menu_height(6),214.);
        assert_eq!(settings_menu_height(300),214.);
    }
    #[test]
    fn original_trigger_and_highlight_colors_are_independent_bounded_transitions() {
        let t=Instant::now();let at=|ms|t+Duration::from_millis(ms);
        let mut m=SelectMotion::default();
        m.step(at(0),false,150,160,true,true,100,None,90);
        let half=m.step(at(50),false,150,160,true,true,100,None,90);
        assert!((half.hover-0.5).abs()<1e-6&&(half.focus-0.5).abs()<1e-6);
        m.step(at(100),true,190,160,true,true,100,Some(4),90);
        let half=m.step(at(145),true,190,160,true,true,100,Some(4),90);
        assert!((half.highlight(4)-0.5).abs()<1e-6);
        let change=m.step(at(145),true,190,160,true,true,100,Some(9),90);
        assert!((change.highlight(4)-0.5).abs()<1e-6&&change.highlight(9)==0.);
        let end=m.step(at(235),true,190,160,true,true,100,Some(9),90);
        assert_eq!(end.highlight(4),0.);assert_eq!(end.highlight(9),1.);
        assert_eq!(m.highlights.len(),1);
        let closed=m.step(at(300),false,0,0,false,false,0,None,0);
        assert!(!closed.visible&&!closed.animating&&m.highlights.is_empty());
    }
    #[test]
    fn original_select_motion_reverses_continuously_and_stops_at_rest() {
        let start=Instant::now(); let at=|ms|start+Duration::from_millis(ms);
        let mut m=SelectMotion::default();
        let a=m.step(at(0),true,190,160,false,false,0,None,0);
        assert!(a.visible&&a.animating&&a.progress==0.&&a.arrow==0.);
        let a=m.step(at(95),true,190,160,false,false,0,None,0);
        assert!((a.progress-0.875).abs()<1e-6);
        let b=m.step(at(95),false,150,160,false,false,0,None,0);
        assert!((a.progress-b.progress).abs()<1e-6 && b.visible);
        let b=m.step(at(170),false,150,160,false,false,0,None,0);
        assert!((b.progress-0.875*(1.-0.125)).abs()<1e-6);
        let c=m.step(at(170),true,190,160,false,false,0,None,0);
        assert!((b.progress-c.progress).abs()<1e-6);
        let c=m.step(at(360),true,190,160,false,false,0,None,0);
        assert!(c.visible&&!c.animating&&c.progress==1.&&c.arrow==1.);
        assert!(m.step(at(361),false,150,160,false,false,0,None,0).animating);
        let c=m.step(at(521),false,150,160,false,false,0,None,0);
        assert!(!c.visible&&!c.animating&&c.progress==0.&&c.arrow==0.);
        assert!(m.step(at(522),true,0,0,false,false,0,None,0).visible);
        assert!(!m.step(at(523),false,0,0,false,false,0,None,0).animating);
        // Bright rhythm duration is supplied by the original motion setting.
        let c=m.step(at(525),true,137,115,false,false,0,None,0);
        assert!(c.animating);
        assert!(!m.step(at(662),true,137,115,false,false,0,None,0).animating);
    }
}
