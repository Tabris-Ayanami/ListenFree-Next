use std::{cell::Cell, rc::Rc, time::{Duration, Instant}};

use crate::design::ICON_MD;
use cntp_i18n::tr;
use gpui::{
    Anchor, App, Div, ElementId, FontWeight, PathBuilder, Rgba, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    RenderOnce, ScrollHandle, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, TextRun,
    Window, actions, anchored, canvas, deferred, div, point, prelude::FluentBuilder, px, rgb, rgba,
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
const SELECT_ROW: f32 = 28.0;
const SELECT_TRIGGER: f32 = 30.0;
const MAX_EXTRA_ROWS: usize = 6;

/// The selected row is the lens anchor, not a duplicated header. Allocate
/// whole rows above/below in original option order, then expand both portions
/// with the same progress. A one-pixel outer rim surrounds the 28px row.
#[derive(Clone, Copy, Debug)]
struct LensGeometry { height: f32, offset: f32, scroll: f32 }
fn lens_geometry(count:usize, selected:usize, progress:f32, top:f32, viewport:f32) -> LensGeometry {
    let selected=selected.min(count.saturating_sub(1));
    let before=selected;
    let after=count.saturating_sub(selected+1);
    let above_limit=((top-8.0).max(0.0)/SELECT_ROW).floor() as usize;
    let below_limit=((viewport-top-SELECT_TRIGGER-8.0).max(0.0)/SELECT_ROW).floor() as usize;
    let above_available=before.min(above_limit);
    let below_available=after.min(below_limit);
    let mut above=above_available.min(MAX_EXTRA_ROWS/2);
    let mut below=below_available.min(MAX_EXTRA_ROWS/2);
    below+=(MAX_EXTRA_ROWS-above-below).min(below_available-below);
    above+=(MAX_EXTRA_ROWS-above-below).min(above_available-above);
    let p=progress.clamp(0.0,1.0);
    let upper=above as f32*SELECT_ROW*p;
    let lower=below as f32*SELECT_ROW*p;
    LensGeometry{height:SELECT_TRIGGER+upper+lower,offset:-SELECT_TRIGGER-upper,scroll:upper-selected as f32*SELECT_ROW}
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
    display_progress: f32,
    highlights: SmallVec<[(usize,SelectTrack);4]>,
}
#[derive(Clone, Debug)]
struct SelectFrame {
    progress: f32, arrow: f32, hover: f32, focus: f32,
    display_progress: f32, paint_visible: bool, paint_animating: bool,
    highlights: SmallVec<[(usize,f32);4]>, visible: bool, animating: bool,
}
impl SelectFrame {
    fn settled(open: bool) -> Self { let progress = if open {1.} else {0.}; Self{progress,arrow:progress,hover:0.,focus:0.,display_progress:progress,paint_visible:open,paint_animating:false,highlights:SmallVec::new(),visible:open,animating:false} }
    fn highlight(&self, index: usize) -> f32 { self.highlights.iter().find(|(i,_)| *i==index).map_or(0.,|(_,v)|*v) }
}
impl SelectMotion {
    #[allow(clippy::too_many_arguments)]
    fn step(&mut self, now: Instant, open: bool, popup_ms: u64, arrow_ms: u64,
        hovered: bool, focused: bool, tint_ms: u64, highlighted: Option<usize>, row_ms: u64) -> SelectFrame {
        let target = if open {1.} else {0.};
        let progress = self.popup.step(now, target, Duration::from_millis(popup_ms), 2);
        // Avoid a one-frame geometry jump after a delayed render. At a normal
        // 60–165 Hz the time-based curve advances less than this bound; only
        // missed/very late frames receive the extra intermediate positions.
        self.display_progress = if popup_ms == 0 { progress } else {
            self.display_progress + (progress-self.display_progress).clamp(-0.34,0.34)
        };
        let paint_visible = open || self.display_progress > 0.001;
        let paint_animating = (self.display_progress-progress).abs() > 0.001;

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
        SelectFrame{progress,arrow,hover,focus,display_progress:self.display_progress,paint_visible,paint_animating,highlights,visible,animating}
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
        // A paint-time bounds sample is available before the click, so the
        // lens can allocate only rows that fit on either side of its anchor.
        let trigger_top = window.use_keyed_state((self.id.clone(),"select-trigger-top"),cx,|_,_|Rc::new(Cell::new(None::<f32>))).read(cx).clone();
        let lens_settled = window.use_keyed_state((self.id.clone(),"select-lens-settled"),cx,|_,_|Rc::new(Cell::new(false))).read(cx).clone();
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
            let popup_ms = if reduced {0} else {crate::util::motion_duration_ms(cx, if open {280} else {220})};
            let arrow_ms = if reduced {0} else {crate::util::motion_duration_ms(cx,160)};
            let tint_ms = if reduced {0} else {crate::util::motion_duration_ms(cx,100)};
            let row_ms = if reduced {0} else {crate::util::motion_duration_ms(cx,90)};
            let hovered=trigger_hover.as_ref().is_some_and(|state|*state.read(cx));
            let motion = window.use_keyed_state((self.id.clone(), "settings-select-motion"), cx, |_, _| SelectMotion::default());
            motion.update(cx, |state, _| state.step(Instant::now(),open,popup_ms,arrow_ms,hovered,focused,tint_ms,selected_highlight,row_ms))
        } else { SelectFrame::settled(open) };
        if menu_frame.animating || menu_frame.paint_animating { window.request_animation_frame(); }
        let theme = cx.global::<Theme>();
        let dark = if original {
            crate::canvas_background::is_dark_theme(cx)
        } else {
            theme.background_primary.red * 0.2126
                + theme.background_primary.green * 0.7152
                + theme.background_primary.blue * 0.0722
                < 0.5
        };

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
            let lens_settled=lens_settled.clone();
            move |show: bool, window: &mut Window, cx: &mut App| {
                is_open.write(cx, show);
                if show {
                    let selected = selected_index.filter(|&i| options[i].2);
                    highlighted.write(cx, selected);
                    lens_settled.set(false);
                    if original {
                        // Each morph frame places the selected row exactly at
                        // its original screen position; native scrolling resumes
                        // after the lens reaches its final geometry.
                    } else if let Some(index) = selected {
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
            lens_mark(dark,0.0).into_any_element()
        } else { icon(CHEVRON_DOWN).size(ICON_MD).flex_shrink_0().text_color(theme.text_secondary).into_any_element() };
        let button = self
            .div
            .backdrop_filter(crate::glass::Material::GlassControl.filters())
            .shadow(vec![crate::glass::pill_shadow(dark)])
            .bg(crate::glass::pill_tint(dark, false))
            .border_color(crate::glass::rim_border(dark))
            .id(self.id)
            .when(original, |d| {
                let base_bg = crate::glass::pill_tint(dark, false);
                let hover_bg = crate::glass::pill_hover_tint(dark, false);
                let rest_border = if dark {
                    crate::glass::rim_border(true)
                } else {
                    rgba(0x1c2630_20)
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
                .overflow_hidden().whitespace_nowrap().text_ellipsis().child(display_text.clone()))
            .child(arrow)
            .when(original, |d| {
                let top=trigger_top.clone();
                d.relative().child(canvas(move |bounds,_,_|top.set(Some(bounds.origin.y.as_f32())),|_,_,_,_|{})
                    .absolute().inset_0())
            })
            .when(original && menu_frame.paint_visible, |d|d.opacity(0.0))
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

        let popup = if menu_frame.paint_visible {
            let highlighted = *highlighted_index.read(cx);
            let lens=lens_geometry(options.len(),selected_index.unwrap_or(0),menu_frame.display_progress,
                trigger_top.get().unwrap_or((window.viewport_size().height.as_f32()-SELECT_TRIGGER)*0.5),
                window.viewport_size().height.as_f32());
            if original && open && !lens_settled.get() {
                scroll_handle.set_offset(point(px(0.0),px(lens.scroll)));
                if menu_frame.display_progress>=0.999 { lens_settled.set(true); }
            }
            let glass = crate::glass::Material::Popover;
            let mut rows = Vec::with_capacity(options.len());
            for (idx, option) in options.iter().enumerate() {
                let is_selected = selected_index == Some(idx);
                let enabled = option.2;
                let is_highlighted = enabled && highlighted == Some(idx);
                let label = option.1.clone();
                let row = div().id(idx).px(px(6.)).py(px(5.)).rounded(px(theme.radius_sm))
                    .flex().items_center().gap(px(7.)).text_sm().border_1()
                    .when(original, |d| d.h(px(SELECT_ROW)).w_full().flex_shrink_0().pl(px(11.0)).pr(px(9.0)).py(px(0.0))
                        .gap(px(4.0)).border_0().rounded(px(8.0)).text_size(px(11.0))
                        .line_height(px(14.0)).font_weight(FontWeight::NORMAL))
                    .when(open && enabled, |d| d.cursor_pointer())
                    .when(original && menu_frame.highlight(idx)>0., |d| {
                        let mut color=rgba(if dark {0xffffff20} else {0x20212410});
                        color.alpha*=menu_frame.highlight(idx)*menu_frame.display_progress;d.bg(color)
                    })
                    .when(!original && is_highlighted, |d| d.bg(theme.menu_item_hover).border_color(theme.menu_item_border_hover))
                    .when(!original, |d|d.child(div().w(px(18.)).h(px(18.)).pt(px(0.5))
                        .flex().items_center().justify_center()
                        .when(is_selected, |d| d.child(icon(CHECK).size(px(12.)).text_color(theme.text_secondary)))))
                    .child(div().flex_grow(1.).min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis()
                        .text_color(if !enabled {theme.text_disabled} else if original {rgb(if dark {0xf0f4f7} else {0x25282b})} else {theme.text})
                        .child(label))
                    .when(original, |d| d.child(div().w(px(12.0)).h(px(18.0)).flex_shrink_0()
                        .when(is_selected,|d|d.child(lens_mark(dark,menu_frame.display_progress)))))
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
                .when(original, |d| d.w(px(measured_width)).h(px(lens.height)).max_h(px(lens.height))
                    .mt(px(0.)).p(px(0.)).rounded(px(15. + 5.*menu_frame.display_progress))
                    .bg(crate::components::alert::surface(dark)).overflow_hidden()
                    .flex().flex_col().border_color(crate::glass::rim_border(dark)))
                .when(open, |d| d.occlude()
                    .when(!original,|d|d.overflow_y_scroll().overflow_x_hidden().track_scroll(&scroll_handle))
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
            let popup_content = if original {
                // The selected option is one ordinary row, at a fixed
                // window-space center throughout expansion. No duplicate
                // header. Native wheel/keyboard scrolling takes over once open.
                let list=div().id("expanded-select-list").flex_1().min_h(px(0.0)).w_full().flex().flex_col();
                let list=if open {
                    list.overflow_y_scroll().overflow_x_hidden().track_scroll(&scroll_handle).children(rows)
                } else {
                    list.overflow_hidden().child(div().relative().size_full()
                        .child(div().absolute().left_0().right_0().top(px(lens.scroll))
                            .flex().flex_col().children(rows)))
                };
                popup_content.child(list)
            } else if open { popup_content.children(rows) } else {
                popup_content.overflow_hidden().child(div().relative().size_full().overflow_hidden()
                    .child(div().absolute().left_0().right_0().top(scroll_handle.offset().y).flex().flex_col().children(rows)))
            };
            Some(if original {
                anchored().anchor(Anchor::TopLeft).offset(gpui::point(px(0.),px(lens.offset)))
                    .snap_to_window().child(deferred(popup_content))
            } else { anchored().anchor(Anchor::TopLeft).child(deferred(popup_content)) })
        } else { None };

        div()
            .id("dropdown-container")
            .relative()
            .child(button)
            .children(popup)
    }
}

/// Both chevron ends travel together with the lens geometry. At full
/// expansion the four joined strokes form a diamond on the selected row.
fn lens_mark(dark:bool, progress:f32) -> Div {
    let p=progress.clamp(0.0,1.0);
    let color:Rgba=rgb(if dark {0xd1d1d7} else {0x66686e});
    div().w(px(12.)).h(px(18.)).flex_shrink_0().child(
        canvas(|_,_,_|(),move|bounds,_,window,_|{
            let c=point(bounds.origin.x+bounds.size.width/2.0,bounds.origin.y+bounds.size.height/2.0);
            let half=px(3.4+0.6*p);let gap=px(1.9*(1.0-p));let tip=px(5.0-1.0*p);
            let mut path=PathBuilder::stroke(px(1.35));
            path.move_to(point(c.x-half,c.y-gap));path.line_to(point(c.x,c.y-tip));path.line_to(point(c.x+half,c.y-gap));
            path.move_to(point(c.x-half,c.y+gap));path.line_to(point(c.x,c.y+tip));path.line_to(point(c.x+half,c.y+gap));
            if let Ok(path)=path.build(){window.paint_path(path,color);}
        }).w_full().h_full()
    )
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
    fn lens_keeps_selected_row_fixed_and_respects_option_order() {
        for (count,selected,top,viewport) in [(12,6,300.,700.),(12,0,200.,700.),(12,11,460.,600.),(12,5,40.,400.),(200,85,200.,550.)] {
            for p in [0.0,0.15,0.4,0.7,1.0] {
                let g=lens_geometry(count,selected,p,top,viewport);
                let popup_top=top+SELECT_TRIGGER+g.offset;
                let selected_center=popup_top+1.0+g.scroll+selected as f32*SELECT_ROW+SELECT_ROW/2.0;
                assert!((selected_center-(top+15.0)).abs()<0.001);
                assert!(popup_top>=7.99 && popup_top+g.height<=viewport-7.99);
                assert!(g.scroll<=0.0);
            }
        }
        let first=lens_geometry(12,0,1.0,200.,700.);
        assert_eq!(first.offset,-SELECT_TRIGGER);
        let last=lens_geometry(12,11,1.0,460.,600.);
        assert_eq!(last.height,-last.offset);
    }

    #[test]
    fn delayed_renders_still_show_intermediate_lens_geometry() {
        let start=Instant::now();
        let mut m=SelectMotion::default();
        m.step(start,true,280,160,false,false,0,None,0);
        let late=start+Duration::from_millis(600);
        let a=m.step(late,true,280,160,false,false,0,None,0);
        assert_eq!(a.progress,1.0);
        assert!(a.display_progress>0.0 && a.display_progress<0.5 && a.paint_animating);
        let b=m.step(late+Duration::from_millis(50),true,280,160,false,false,0,None,0);
        assert!(b.display_progress>a.display_progress && b.display_progress<1.0);
        let c=m.step(late+Duration::from_millis(100),true,280,160,false,false,0,None,0);
        assert_eq!(c.display_progress,1.0);assert!(!c.paint_animating);
        let end=m.step(late+Duration::from_millis(110),false,0,0,false,false,0,None,0);
        assert_eq!(end.display_progress,0.0);assert!(!end.paint_visible);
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
