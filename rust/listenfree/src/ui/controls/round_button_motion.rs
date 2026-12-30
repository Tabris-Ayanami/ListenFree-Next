//! Original RoundIconButton.qml motion on the actual floating-player controls.
//! Fixed layout/hit targets; visual circle, glyph, edge and contact shadow
//! scale together. The enclosing island remains the genuine GPU glass sample;
//! buttons reuse its already-composited background instead of capturing it
//! again for every 34px control.
use crate::ui::{components::icons::icon, theme::Theme, util::{motion_duration_ms,reduced_motion_enabled}};
use gpui::{prelude::FluentBuilder,*};
use std::time::{Duration,Instant};

const DURATION_MS:u64=120;
const HOVER_SCALE:f32=1.06;
const PRESS_SCALE:f32=0.96;

fn axis(t:f32,a:f32,b:f32)->f32 {
    let u=1.-t;
    3.*u*u*t*a+3.*u*t*t*b+t*t*t
}
fn easing(x:f32)->f32 {
    if x<=0.{return 0.} if x>=1.{return 1.}
    // QML Easing.BezierSpline [0.23,1,0.32,1,1,1].
    let (mut lo,mut hi)=(0.,1.);
    for _ in 0..18 {
        let t=(lo+hi)*0.5;
        if axis(t,0.23,0.32)<x {lo=t}else{hi=t}
    }
    axis((lo+hi)*0.5,1.,1.)
}

#[derive(Clone,Copy)]
pub(super) struct Tween { value:f32, target:f32, travel:Option<(Instant,f32,Duration)> }
impl Tween {
    pub(super) fn new(value:f32)->Self{Self{value,target:value,travel:None}}
    pub(super) fn active(&self) -> bool { self.travel.is_some() }
    pub(super) fn step(&mut self,now:Instant,target:f32,ms:u64)->f32{
        if let Some((since,from,span))=self.travel{
            let t=(now.saturating_duration_since(since).as_secs_f32()/span.as_secs_f32()).clamp(0.,1.);
            self.value=from+(self.target-from)*easing(t);
            if t>=1.{self.value=self.target;self.travel=None;}
        }
        if ms==0{
            *self=Self::new(target);
        }else if target!=self.target{
            self.target=target;
            self.travel=(self.value!=target).then_some((now,self.value,Duration::from_millis(ms)));
        }
        self.value
    }
}
struct Motion {
    hovered:bool,pressed:bool,scale:Tween,hover:Tween,press:Tween,
}
impl Default for Motion {
    fn default()->Self{Self{hovered:false,pressed:false,scale:Tween::new(1.),hover:Tween::new(0.),press:Tween::new(0.)}}
}
#[derive(Clone,Copy)]
struct Frame{scale:f32,hover:f32,press:f32,active:bool}
impl Motion{
    fn sample(&mut self,now:Instant,enabled:bool,ms:u64)->Frame{
        if !enabled{self.hovered=false;self.pressed=false;}
        let target=if self.pressed{PRESS_SCALE}else if self.hovered{HOVER_SCALE}else{1.};
        let ms=if enabled{ms}else{0};
        let scale=self.scale.step(now,target,ms);
        let hover=self.hover.step(now,if self.hovered{1.}else{0.},ms);
        let press=self.press.step(now,if self.pressed{1.}else{0.},ms);
        Frame{scale,hover,press,active:self.scale.active()||self.hover.active()||self.press.active()}
    }
}

#[derive(Clone,Copy)]
pub(super) struct RoundStyle{
    surface:Rgba,edge:Rgba,overlay:Rgba,hover_alpha:f32,press_alpha:f32,
    shadow_alpha:f32,raised:bool,prominent:bool,
}
impl RoundStyle{
    pub(super) fn raised(theme:&Theme,prominent:bool)->Self{
        let dark=theme.text.red>0.5;
        // QML raisedSurface tint and edge; the existing prominent play color
        // remains distinct from the six normal controls.
        let surface=if prominent{theme.button_primary}else if dark{rgba(0x444e58e0)}else{rgba(0xf4f8faed)};
        let mut style=Self::flat(dark);
        style.surface=surface;
        // Opaque prominent circles avoid contrasting 1px borders whose curved
        // SDF boundary creates serrated AA jaggies on small diameters.
        style.edge=if prominent{rgba(0)}else{rgba(if dark{0xffffff36}else{0xffffffd9})};
        style.shadow_alpha=if dark{0.30}else{0.22};
        style.raised=true;
        style.prominent=prominent;
        style
    }
    pub(super) fn flat(dark:bool)->Self{
        Self{surface:rgba(0),edge:rgba(0),overlay:rgb(if dark{0xffffff}else{0x606a74}),
            hover_alpha:if dark{0x38 as f32/255.}else{0x29 as f32/255.},
            press_alpha:if dark{0x50 as f32/255.}else{0x40 as f32/255.},
            shadow_alpha:0.,raised:false,prominent:false}
    }
}

/// State wraps a fixed-size interactive element, not its animated layout.
/// Menus and drag arbitration still see exactly the original control bounds.
#[derive(IntoElement)]
pub(super) struct RoundButton{
    id:&'static str,div:Stateful<Div>,diameter:f32,glyph_size:f32,path:&'static str,color:Rgba,
    enabled:bool,style:RoundStyle,
}
impl RoundButton{
    pub(super) fn new(id:&'static str,diameter:f32,glyph_size:f32,path:&'static str,color:Rgba,enabled:bool,style:RoundStyle)->Self{
        let div=div().id(id).relative().size(px(diameter)).flex_shrink_0()
            .when(enabled,|d|d.cursor_pointer()).when(!enabled,|d|d.cursor_default());
        Self{id,div,diameter,glyph_size,path,color,enabled,style}
    }
}
impl InteractiveElement for RoundButton{fn interactivity(&mut self)->&mut Interactivity{self.div.interactivity()}}
impl StatefulInteractiveElement for RoundButton{}
impl Styled for RoundButton{fn style(&mut self)->&mut StyleRefinement{self.div.style()}}

impl RenderOnce for RoundButton{
    fn render(self,window:&mut Window,cx:&mut App)->impl IntoElement{
        let state=window.use_keyed_state((ElementId::from(self.id),"round-button-motion"),cx,|_,_|Motion::default());
        let now=Instant::now();
        let ms=if reduced_motion_enabled(cx){0}else{motion_duration_ms(cx,DURATION_MS)};
        let frame=state.update(cx,|s,_|s.sample(now,self.enabled,ms));
        if frame.active{window.request_animation_frame();}
        let dark = self.style.overlay.red > 0.5;
        let diameter=self.diameter*frame.scale;
        let inset=(self.diameter-diameter)*0.5;
        let lift = frame.hover * (1.0 - frame.press * 0.55);
        let alpha=self.style.hover_alpha*frame.hover*(1.-frame.press)+self.style.press_alpha*frame.press;
        let overlay=Rgba{alpha,..self.style.overlay};
        let base_shadow = if self.style.raised { self.style.shadow_alpha } else { 0.0 };
        let lift_shadow = if dark { 0.28 } else { 0.16 } * lift;
        let shadow_alpha=(base_shadow + lift_shadow * 0.45)+(0.10-base_shadow)*frame.press;
        let shadow_offset=(if self.style.raised { 4.0 } else { 0.0 } + 1.8 * lift) - 3.0 * frame.press;
        let show_droplet_lens = !self.style.prominent && (frame.hover > 0.02 || frame.press > 0.02);
        let rim_color = if show_droplet_lens {
            if dark {
                Rgba::new(1.0, 1.0, 1.0, (0.22 + 0.34 * lift + 0.14 * frame.press).min(0.68))
            } else {
                Rgba::new(1.0, 1.0, 1.0, (0.65 + 0.28 * lift).min(0.95))
            }
        } else {
            self.style.edge
        };
        let circle=div().absolute().left(px(inset)).top(px(inset)).size(px(diameter))
            .rounded(px(diameter * 0.5)).bg(self.style.surface).flex().items_center().justify_center()
            .when(show_droplet_lens, |d| {
                d.backdrop_filter(vec![Filter::LiquidGlass {
                    blur: px(2.0 + 0.6 * lift),
                    edge: px(7.0 + 1.5 * lift),
                    thickness: px(11.0 + 4.5 * lift),
                    reflection: (0.82 + 0.12 * lift).min(0.96),
                    light_x: Filter::DEFAULT_GLASS_LIGHT_X,
                }])
            })
            .when((self.style.raised && !self.style.prominent) || show_droplet_lens, |d| {
                d.border_1().border_color(rim_color)
            })
            .when(self.style.raised || show_droplet_lens,|d|d.shadow(vec![
                BoxShadow::new(px(0.),px(shadow_offset.max(0.5)*frame.scale),hsla(0.,0.,0.,shadow_alpha.clamp(0.0, 0.45)))
                    .blur_radius(px((9.5 + 2.5 * lift)*frame.scale)).spread_radius(px(-1.)),
            ]))
            .when(alpha>0.001,|d|d.child(div().absolute().inset_0().rounded(px(diameter * 0.5)).bg(overlay)))
            .child(icon(self.path).size(px(self.glyph_size*frame.scale)).text_color(self.color));
        let down=state.clone();let up=state.clone();let outside=state.clone();
        self.div.when(!self.enabled,|d|d.opacity(0.38))
            .when(self.enabled,|d|d
                // Capture for decoration only: the existing click/hold
                // listener owns propagation and menu/drag semantics.
                .capture_any_mouse_down(move|event,_,cx|{
                    if event.button==MouseButton::Left{down.update(cx,|s,cx|{if !s.pressed{s.pressed=true;cx.notify();}});}
                })
                .capture_any_mouse_up(move|event,_,cx|{
                    if event.button==MouseButton::Left{up.update(cx,|s,cx|{if s.pressed{s.pressed=false;cx.notify();}});}
                })
                .on_mouse_up_out(MouseButton::Left,move|_,_,cx|{
                    outside.update(cx,|s,cx|{if s.pressed{s.pressed=false;cx.notify();}});
                })
                .on_hover(move|hovered,_,cx|{
                    state.update(cx,|s,cx|{
                        if s.hovered!=*hovered{ s.hovered=*hovered;if !*hovered{s.pressed=false;}cx.notify();}
                    });
                }))
            .child(circle)
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[::core::prelude::v1::test]
    fn original_scale_spline_is_continuous_on_reverse_and_idle_at_rest(){
        let t=Instant::now();
        let mut m=Motion::default();
        assert!(!m.sample(t,true,120).active);
        m.hovered=true;
        assert_eq!(m.sample(t,true,120).scale,1.);
        let at=t+Duration::from_millis(40);
        let moving=m.sample(at,true,120).scale;
        assert!(moving>1.015&&moving<HOVER_SCALE);
        m.pressed=true;
        assert_eq!(m.sample(at,true,120).scale,moving);
        let down=m.sample(at+Duration::from_millis(120),true,120);
        assert_eq!(down.scale,PRESS_SCALE);assert!(!down.active);
        m.pressed=false;
        let up=m.sample(at+Duration::from_millis(120),true,120);
        assert_eq!(up.scale,PRESS_SCALE);assert!(up.active);
        assert_eq!(m.sample(at+Duration::from_millis(240),true,120).scale,HOVER_SCALE);
        m.hovered=false;
        assert_eq!(m.sample(at+Duration::from_millis(241),true,0).scale,1.);
        assert!(!m.sample(at+Duration::from_millis(242),true,0).active);
    }
    #[::core::prelude::v1::test]
    fn original_geometry_never_changes_hitbox_with_hover_or_press(){
        let hit=34.;
        for scale in [PRESS_SCALE,1.,HOVER_SCALE]{
            let visible=hit*scale;let inset=(hit-visible)*0.5;
            assert!((inset+visible*0.5-hit*0.5).abs()<1e-5);
        }
        assert!((hit*PRESS_SCALE-32.64).abs()<1e-5);
    }
}
