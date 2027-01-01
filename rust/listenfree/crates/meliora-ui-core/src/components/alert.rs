//! Shared visual language for informational alerts, confirmations and notifications.
//! Uses the existing GPU material (not a second renderer or a translucent mock).
use gpui::{
    App, AppContext, ColorExt, Context, Div, EventEmitter, FocusHandle, Focusable,
    FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, PromptButton,
    PromptHandle, PromptLevel, PromptResponse, Render, RenderablePromptHandle, Rgba, Role,
    Stateful, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, rgb, rgba,
};
use std::time::Instant;
use crate::{components::{icons::{self, icon}, modal::ModalActive}, glass::{self, Material}, theme::Theme};

pub const RADIUS: f32 = 28.0;
pub const BUTTON_HEIGHT: f32 = 44.0;
pub const TITLE_SIZE: f32 = 19.0;
pub const BODY_SIZE: f32 = 14.0;

pub fn dark(theme: &Theme) -> bool {
    let bg = theme.background_primary;
    bg.red * 0.2126 + bg.green * 0.7152 + bg.blue * 0.0722 < 0.5
}
pub fn surface(dark: bool) -> Rgba {
    // Regular, text-protecting glass: neutral rather than severity-tinted.
    Material::Sheet.tint(if dark { 0x292b30ff } else { 0xf9f9fbff })
}
pub fn primary(dark: bool) -> Rgba {
    rgb(if dark { 0xf5f5f7 } else { 0x202124 })
}
pub fn secondary(dark: bool) -> Rgba {
    rgb(if dark { 0xc7c7ce } else { 0x55575e })
}
pub fn scrim(dark: bool) -> Rgba {
    rgba(if dark { 0x08090d66 } else { 0x17192345 })
}
pub fn inset(dark: bool) -> Rgba {
    rgba(if dark { 0xffffff0d } else { 0x2226380b })
}
pub fn card<E: Styled>(element: E, dark: bool) -> E {
    element.rounded(px(RADIUS))
        .backdrop_filter(Material::Sheet.filters())
        .bg(surface(dark))
        .border_1().border_color(glass::rim_border(dark))
        .shadow_lg().text_color(primary(dark))
}
pub fn badge(path: &'static str, tone: Rgba, dark: bool, size: f32) -> Div {
    div().size(px(size)).rounded(px(size * 0.29)).flex_shrink_0()
        .flex().items_center().justify_center()
        .bg(tone.opacity(if dark { 0.23 } else { 0.13 }))
        .child(icon(path).size(px(size * 0.58)).text_color(tone))
}
pub fn warning_color(dark: bool) -> Rgba { rgb(if dark { 0xffb956 } else { 0xa65c00 }) }
pub fn danger_color(dark: bool) -> Rgba { rgb(if dark { 0xff706a } else { 0xc82c2c }) }

/// Dialog actions are semantic, not artwork accents. Stable system-blue and
/// warning-red roles remain recognizable while the album/background changes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ButtonTone { Neutral, Primary, Danger }

pub fn blue(dark:bool)->Rgba { rgb(if dark {0x0a84ff} else {0x007aff}) }
pub fn button_colors(tone:ButtonTone,dark:bool)->(Rgba,Rgba) {
    match tone {
        ButtonTone::Neutral => (glass::pill_tint(dark,false),primary(dark)),
        ButtonTone::Primary => (rgb(if dark {0x007aff} else {0x005ecb}).opacity(0.86),rgb(0xffffff)),
        ButtonTone::Danger => (rgb(if dark {0xdf332f} else {0xc52525}).opacity(0.86),rgb(0xffffff)),
    }
}
pub fn primary_button(dark:bool)->(Rgba,Rgba){button_colors(ButtonTone::Primary,dark)}

/// A local palette for controls inside a functional dialog; never changes the
/// actual app theme and never changes cover-derived playback accents.
pub fn dialog_theme(cx:&App)->Theme {
    let mut t=crate::canvas_background::accent_theme(cx).clone();
    let dark=dark(cx.global::<Theme>());
    let (bg,text)=primary_button(dark);
    t.button_primary=bg;t.button_primary_text=text;
    t.button_primary_hover=rgb(if dark{0x1688ff}else{0x1478df}).opacity(0.84);
    t.button_primary_active=rgb(if dark{0x0068de}else{0x004fae}).opacity(0.92);
    t.button_primary_border=glass::rim_border(dark);
    t.button_primary_border_hover=rgba(0xffffff9c);
    t.button_primary_border_active=rgba(0xffffff62);
    t
}

/// Region-only GPU optical sampling, a colored tint, specular rim, and contact
/// shadow. Text remains opaque; reinforced tint keeps the glyph readable.
pub fn button_style(el: Stateful<Div>, dark: bool, tone:ButtonTone, focused: bool) -> Stateful<Div> {
    let (bg,text)=button_colors(tone,dark);
    let hover=match tone {
        ButtonTone::Neutral=>glass::pill_hover_tint(dark,false),
        ButtonTone::Primary=>rgb(if dark {0x1688ff}else{0x1478df}).opacity(0.84),
        ButtonTone::Danger=>rgb(if dark {0xff4b46}else{0xd43f3c}).opacity(0.84),
    };
    let press=match tone {
        ButtonTone::Neutral=>glass::pill_tint(dark,true),
        ButtonTone::Primary=>rgb(if dark {0x0068de}else{0x004fae}).opacity(0.92),
        ButtonTone::Danger=>rgb(if dark {0xc92b28}else{0xab1c1c}).opacity(0.92),
    };
    el.min_h(px(BUTTON_HEIGHT)).rounded_full().px(px(14.0))
        .backdrop_filter(Material::GlassControl.filters())
        .bg(bg).text_color(text)
        .shadow(vec![glass::pill_shadow(dark)])
        .border_1().border_color(if focused {blue(dark)}else{glass::rim_border(dark)})
        .font_weight(FontWeight::SEMIBOLD).text_size(px(14.0))
        .flex().items_center().justify_center()
        .hover(move|s|s.bg(hover).backdrop_filter(Material::GlassPill.filters()))
        .active(move|s|s.bg(press).backdrop_filter(Material::GlassControl.filters()))
}

struct AlertPrompt {
    title: String,
    detail: Option<String>,
    buttons: Vec<PromptButton>,
    level: PromptLevel,
    focus: FocusHandle,
    selected: usize,
    started: Instant,
}

fn safe_index(buttons: &[PromptButton]) -> Option<usize> {
    buttons.iter().position(PromptButton::is_cancel)
}
impl EventEmitter<PromptResponse> for AlertPrompt {}
impl Focusable for AlertPrompt {
    fn focus_handle(&self, _: &App) -> FocusHandle { self.focus.clone() }
}
impl AlertPrompt {
    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let mods = &ev.keystroke.modifiers;
        if !mods.control && !mods.alt && !mods.platform {
            match ev.keystroke.key.as_str() {
                "escape" => if let Some(i) = safe_index(&self.buttons) { cx.emit(PromptResponse(i)); },
                "tab" | "left" | "right" => {
                    let n = self.buttons.len();
                    if n > 0 {
                        let back = mods.shift || ev.keystroke.key == "left";
                        self.selected = (self.selected + if back {n-1} else {1}) % n;
                        cx.notify();
                    }
                }
                // The initial selection is always Cancel when available;
                // intentional navigation is needed before keyboard confirmation.
                "enter" | "space" if !mods.shift && self.selected < self.buttons.len() => {
                    cx.emit(PromptResponse(self.selected));
                }
                _ => {}
            }
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}
impl Render for AlertPrompt {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        cx.global::<ModalActive>().mark(window.window_handle().window_id());
        let theme = cx.global::<Theme>();
        let dark = dark(theme);

        let warning = !matches!(self.level, PromptLevel::Info);
        let (glyph, tone) = if warning {
            (icons::ALERT_CIRCLE, warning_color(dark))
        } else { (icons::LISTENFREE_MUSIC, blue(dark)) };
        let limit = if crate::util::reduced_motion_enabled(cx) { 0.0 }
            else { crate::util::motion_duration_ms(cx, 150) as f32 };
        let t = if limit <= 0.0 {1.0} else { (self.started.elapsed().as_secs_f32()*1000.0/limit).clamp(0.0,1.0) };
        if t < 1.0 { window.request_animation_frame(); }
        let eased = 1.0-(1.0-t).powi(3);
        let card_w = (window.viewport_size().width.as_f32()-32.0).clamp(120.0, 384.0);
        let row = div().w_full().flex().gap(px(10.0))
            .when(self.buttons.len()>2, |d|d.flex_col())
            .children(self.buttons.iter().enumerate().map(|(i,b)| {
                let color=if b.is_cancel(){ButtonTone::Neutral}else if warning{ButtonTone::Danger}else{ButtonTone::Primary};
                button_style(div().id(("alert-answer",i)).flex_1(),dark,color,self.selected==i && window.last_input_was_keyboard())
                    .role(Role::Button).cursor_pointer()
                    .on_click(cx.listener(move |_,_,_,cx|{cx.emit(PromptResponse(i));cx.stop_propagation();}))
                    .child(b.label().clone())
            }).collect::<Vec<_>>());
        div().id("alert-scrim").size_full().occlude().cursor_default()
            .bg(scrim(dark)).opacity(eased)
            .flex().items_center().justify_center()
            .track_focus(&self.focus).on_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, _: &crate::components::modal::CloseModal, _, cx| {
                if let Some(i)=safe_index(&this.buttons) { cx.emit(PromptResponse(i)); }
                cx.stop_propagation();
            }))
            .on_action(|_: &crate::components::input::PlayPause, _, cx| cx.stop_propagation())
            .on_any_mouse_down(|_,_,cx|cx.stop_propagation())
            .child(card(div().id("alert-card").w(px(card_w*(0.96+0.04*eased))).max_h(window.viewport_size().height-px(24.0))
                .p(px(24.0)).flex().flex_col().items_center().gap(px(12.0)), dark)
                .role(Role::Dialog)
                .child(badge(glyph,tone,dark,48.0))
                .child(div().w_full().text_center().text_size(px(TITLE_SIZE)).font_weight(FontWeight::SEMIBOLD).child(self.title.clone()))
                .when_some(self.detail.clone(), |d,detail|d.child(div().id("alert-detail").w_full().max_h(px((window.viewport_size().height.as_f32()-210.0).max(40.0)))
                    .overflow_y_scroll().text_center().text_color(secondary(dark)).text_size(px(BODY_SIZE)).line_height(px(20.0)).child(detail)))
                .child(row))
    }
}

pub fn prompt_renderer(level: PromptLevel, message: &str, detail: Option<&str>, actions: &[PromptButton],
    handle: PromptHandle, window: &mut Window, cx: &mut App) -> RenderablePromptHandle {
    let view = cx.new(|cx| AlertPrompt {
        level, title: message.to_owned(), detail: detail.map(str::to_owned),
        buttons: actions.to_vec(), focus: cx.focus_handle(), selected: safe_index(actions).unwrap_or(0),
        started: Instant::now(),
    });
    handle.with_view(view,window,cx)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dialog_roles_use_tinted_semantic_colors_not_album_accent() {
        for dark in [false,true] {
            let (blue,white)=button_colors(ButtonTone::Primary,dark);
            let (red,red_text)=button_colors(ButtonTone::Danger,dark);
            assert!(blue.blue>blue.red+0.5&&blue.blue>blue.green);
            assert!(red.red>red.green+0.5&&red.red>red.blue+0.5);
            assert!(blue.alpha<1.0&&red.alpha<1.0);
            assert_eq!(white,rgb(0xffffff));assert_eq!(red_text,rgb(0xffffff));
            let mut surface=button_style(div().id("semantic-test"),dark,ButtonTone::Primary,false);
            assert!(surface.style().backdrop_filter.is_some());
        }
    }
    #[test]
    fn cancel_selection_preserves_original_answer_index() {
        assert_eq!(safe_index(&[PromptButton::new("Remove"),PromptButton::cancel("Cancel")]),Some(1));
        assert_eq!(safe_index(&[PromptButton::ok("OK")]),None);
    }
}
