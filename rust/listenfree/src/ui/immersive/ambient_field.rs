//! Independent Now Playing GPU optical colour field. A bounded visual clock
//! advances only while real audio samples arrive; it is continuous through
//! seeks, track changes, pauses and resume without modifying playback time.
//! Three opaque palette colours are interpolated before the one GPU quad.
//! The shader's weighted field is linear in those colours, so this is the
//! same colour crossfade without drawing two full-window optical surfaces.
use std::time::{Duration, Instant};

use gpui::{
    BoxShadow, Context, IntoElement, ParentElement, Render, Rgba, Styled, Window, div,
    linear_color_stop, linear_gradient, px,
};
use palette::IntoColor;
use super::super::now_playing_morph::Frame;
use meliora_playback::thread::PlaybackState;
use meliora_settings::SettingsGlobal;

use crate::ui::{models::PlaybackInfo, scroll_follow::ease_out_cubic, util::reduced_motion_enabled};

use super::BACKDROP_FADE;

const MAX_PREDICTION: Duration = Duration::from_millis(350);

type Palette = [Rgba; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SurfaceMode {
    DynamicFlow,
    SolidMaterial,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Surface {
    pub mode: SurfaceMode,
    pub palettes: [Option<Palette>; 2],
    pub active_slot: usize,
    pub fade_started: Option<Instant>,
    /// Actual sharp cover/vinyl frame in Now Playing, never a second artwork image.
    pub halo_frame: Option<Frame>,
}
fn neutral(mode: SurfaceMode) -> Palette {
    match mode {
        SurfaceMode::DynamicFlow => [gpui::rgb(0x141924), gpui::rgb(0x2d3f5e), gpui::rgb(0x3f3352)],
        SurfaceMode::SolidMaterial => [gpui::rgb(0x171c25), gpui::rgb(0x252e3d), gpui::rgb(0x344257)],
    }
}
impl Surface {
    fn target(self)->Palette {self.palettes[self.active_slot].unwrap_or_else(|| neutral(self.mode))}
    fn previous(self)->Palette {self.palettes[1-self.active_slot].unwrap_or_else(|| neutral(self.mode))}
}
fn mix_palette(a:Palette,b:Palette,t:f32)->Palette{
    std::array::from_fn(|i|crate::ui::lyrics::lerp_color(a[i],b[i],t))
}

/// Same ease-out cadence as the original background crossfade. The source
/// on interruption is the colour actually on screen, not the former target
/// slot. Rapid next/previous can never snap through an unseen palette.
struct PaletteTransition {
    from:Palette,
    to:Palette,
    started:Option<Instant>,
}
impl PaletteTransition{
    fn new(palette:Palette)->Self{Self{from:palette,to:palette,started:None}}
    fn sample(&self,now:Instant)->Palette{
        let t=self.started.map_or(1.,|start|ease_out_cubic(
            (now.saturating_duration_since(start).as_secs_f32()/BACKDROP_FADE.as_secs_f32()).min(1.)));
        if t>=1. {self.to} else {mix_palette(self.from,self.to,t)}
    }
    fn moving(&self,now:Instant)->bool{
        self.started.is_some_and(|start|now.saturating_duration_since(start)<BACKDROP_FADE)
            && self.from!=self.to
    }
    fn retarget(&mut self,target:Palette,now:Instant,reduced:bool){
        if reduced {*self=Self::new(target);return;}
        if self.to==target{return;}
        self.from=self.sample(now);
        self.to=target;
        self.started=(self.from!=self.to).then_some(now);
    }
    fn snap(&mut self){*self=Self::new(self.to);}
}

const HALO_FADE:Duration=Duration::from_millis(180);

/// The luminous spill follows the same cover frame. It does not participate
/// in hit testing, duplicate artwork, or allocate a blur render target.
/// GPUI's Windows/WGPU/Metal shadow primitive evaluates the rounded-rect
/// soft field directly within a bounded local rectangle.
struct HaloTransition {
    frame:Frame,
    from:f32,
    to:f32,
    started:Instant,
}
impl HaloTransition{
    fn sample(&self,now:Instant)->f32{
        let p=(now.saturating_duration_since(self.started).as_secs_f32()/HALO_FADE.as_secs_f32()).min(1.);
        self.from+(self.to-self.from)*ease_out_cubic(p)
    }
    fn moving(&self,now:Instant)->bool{
        self.from!=self.to&&now.saturating_duration_since(self.started)<HALO_FADE
    }
    fn update(&mut self,target:Option<Frame>,now:Instant,reduced:bool){
        if let Some(frame)=target {self.frame=frame;}
        let alpha=if target.is_some(){1.}else{0.};
        if reduced {self.from=alpha;self.to=alpha;self.started=now;return;}
        if self.to!=alpha {self.from=self.sample(now);self.to=alpha;self.started=now;}
    }
}
#[derive(Clone,Copy,Debug,PartialEq)]
struct HaloOptics {blur:f32,spread:f32,offset:f32}
fn halo_optics(side:f32)->Option<HaloOptics>{
    if !side.is_finite()||side<24.{return None;}
    Some(HaloOptics{blur:(side*0.15).clamp(18.,66.),
        spread:(side*0.026).clamp(3.,12.),offset:(side*0.028).clamp(3.,13.)})
}
fn cover_halo(frame:Frame,palette:Palette,alpha:f32)->Option<impl IntoElement>{
    let optics=halo_optics(frame.w.min(frame.h))?;
    if ![frame.x,frame.y,frame.w,frame.h,frame.radius,alpha].into_iter().all(f32::is_finite)||alpha<0.002{return None;}
    let a=crate::ui::lyrics::lerp_color(palette[1],palette[2],0.30);
    // Cover-derived hue, a smooth broad fade plus the nearby rim. No
    // additive whitewash or sharp visible ellipse across the lyric column.
    let color=Rgba::new((a.red*1.24).min(1.),(a.green*1.24).min(1.),
        (a.blue*1.24).min(1.),0.36*alpha.clamp(0.,1.));
    let rim=Rgba::new(a.red,a.green,a.blue,0.19*alpha.clamp(0.,1.));
    Some(div().absolute().left(px(frame.x)).top(px(frame.y)).w(px(frame.w)).h(px(frame.h))
        .rounded(px(frame.radius)).shadow(vec![
            BoxShadow::new(px(0.),px(optics.offset),color.into_color())
                .blur_radius(px(optics.blur)).spread_radius(px(optics.spread)),
            BoxShadow::new(px(0.),px(2.),rim.into_color())
                .blur_radius(px((optics.blur*0.40).max(8.))).spread_radius(px(1.)),
        ]))
}

struct VisualClock {
    position_ms:u64,
    visual_ms:f64,
    received:Instant,
    playing:bool,
    motion_enabled:bool,
}
impl VisualClock {
    fn new(position_ms:u64,playing:bool,now:Instant)->Self{
        Self{position_ms,visual_ms:position_ms as f64,received:now,playing,motion_enabled:true}
    }
    fn sample(&self,now:Instant)->f64{
        let elapsed=if self.playing&&self.motion_enabled{
            now.saturating_duration_since(self.received).min(MAX_PREDICTION)
        }else{Duration::ZERO};
        self.visual_ms+elapsed.as_secs_f64()*1000.
    }
    fn advancing(&self,now:Instant)->bool{
        self.playing&&self.motion_enabled&&now.saturating_duration_since(self.received)<MAX_PREDICTION
    }
    fn reanchor(&mut self,position_ms:u64,playing:bool,now:Instant)->bool{
        let was_advancing=self.advancing(now);
        if position_ms==self.position_ms&&playing==self.playing{return false;}
        let state_changed=self.playing!=playing;
        // The confirmed position keeps the visual clock alive, but a seek
        // or a new track can jump arbitrarily. Preserve displayed phase.
        self.visual_ms=self.sample(now);
        self.position_ms=position_ms;
        self.received=now;
        self.playing=playing;
        state_changed||!was_advancing||!playing
    }
    fn set_motion_enabled(&mut self,enabled:bool,now:Instant){
        if self.motion_enabled==enabled{return;}
        self.visual_ms=self.sample(now);
        self.received=now;
        self.motion_enabled=enabled;
    }
    fn phase(&self,now:Instant)->f32{
        // Visibly fluid drifting motion (~8.7s per full 2π cycle).
        (self.sample(now)*0.00072).rem_euclid(std::f64::consts::TAU) as f32
    }
}

pub(super) struct AmbientField {
    pub surface:Option<Surface>,
    transition:Option<PaletteTransition>,
    halo:Option<HaloTransition>,
    clock:VisualClock,
    reduced:bool,
}
impl AmbientField {
    pub fn new(info:&PlaybackInfo,cx:&mut Context<Self>)->Self{
        let pos=*info.position.read(cx);
        let playing=*info.playback_state.read(cx)==PlaybackState::Playing;
        let settings=cx.global::<SettingsGlobal>().model.clone();
        cx.observe(&info.position,|this,position,cx|{
            if this.surface.is_some(){
                let playing=this.clock.playing;
                let wake=this.clock.reanchor(*position.read(cx),playing,Instant::now());
                if wake&&!this.reduced{cx.notify();}
            }
        }).detach();
        let position=info.position.clone();
        cx.observe(&info.playback_state,move|this,state,cx|{
            if this.surface.is_some(){
                let wake=this.clock.reanchor(*position.read(cx),*state.read(cx)==PlaybackState::Playing,Instant::now());
                if wake&&!this.reduced{cx.notify();}
            }
        }).detach();
        cx.observe(&settings,|this,_,cx|{
            let reduced=reduced_motion_enabled(cx);
            if this.reduced!=reduced{
                this.reduced=reduced;
                this.clock.set_motion_enabled(!reduced,Instant::now());
                if reduced&&let Some(palette)=&mut this.transition{palette.snap();}
                if reduced&&let Some(halo)=&mut this.halo {
                    halo.update(this.surface.and_then(|s|s.halo_frame),Instant::now(),true);
                }
                if this.surface.is_some(){cx.notify();}
            }
        }).detach();
        let reduced=reduced_motion_enabled(cx);
        let now=Instant::now();
        let mut clock=VisualClock::new(pos,playing,now);
        clock.set_motion_enabled(!reduced,now);
        Self{surface:None,transition:None,halo:None,clock,reduced}
    }

    pub fn sync_surface(&mut self,surface:Option<Surface>,position_ms:u64,playing:bool,cx:&mut Context<Self>){
        if self.surface==surface{return;}
        let now=Instant::now();
        if let Some(next)=surface{
            if self.surface.is_none(){
                self.clock=VisualClock::new(position_ms,playing,now);
                self.clock.set_motion_enabled(!self.reduced,now);
            }
            if let Some(palette)=&mut self.transition{
                palette.retarget(next.target(),now,self.reduced);
            }else{
                let mut palette=if let Some(start)=next.fade_started.filter(|_|!self.reduced){
                    PaletteTransition{from:next.previous(),to:next.target(),started:Some(start)}
                }else{PaletteTransition::new(next.target())};
                if self.reduced{palette.snap();}
                self.transition=Some(palette);
            }
            if let Some(halo)=&mut self.halo {
                halo.update(next.halo_frame,now,self.reduced);
            }else if let Some(frame)=next.halo_frame{
                self.halo=Some(HaloTransition{frame,from:if self.reduced{1.}else{0.},
                    to:1.,started:now});
            }
        }else{self.transition=None;self.halo=None;}
        self.surface=surface;
        cx.notify();
    }
    pub fn hide(&mut self,cx:&mut Context<Self>){
        self.transition=None;
        self.halo=None;
        if self.surface.take().is_some(){cx.notify();}
    }
}

impl Render for AmbientField {
    fn render(&mut self,window:&mut Window,_cx:&mut Context<Self>)->impl IntoElement{
        let _render=crate::tally_render(crate::RenderedView::AmbientField);
        let mut field=div().absolute().inset_0().overflow_hidden();
        let mode = self.surface.map_or(SurfaceMode::DynamicFlow, |s| s.mode);
        if let Some(palette)=&self.transition{
            let now=Instant::now();
            let colors=palette.sample(now);
            let [base,a,b]=colors;
            let flow_moving = mode == SurfaceMode::DynamicFlow && self.clock.advancing(now);
            if !self.reduced&&(flow_moving||palette.moving(now)
                ||self.halo.as_ref().is_some_and(|halo|halo.moving(now))){
                window.request_animation_frame();
            }
            match mode {
                SurfaceMode::DynamicFlow => {
                    // Dual counter-drifting GPU ambient quads create multi-lobe
                    // silk-like color ribbons with zero texture allocation.
                    let raw = self.clock.phase(now);
                    let phase_a = (raw + 0.18 * (raw * 0.65).sin()).rem_euclid(std::f32::consts::TAU);
                    let phase_b = (-raw * 1.32 + 2.25).rem_euclid(std::f32::consts::TAU);
                    let breathe_a = 1.0 + 0.08 * (raw * 1.25).sin();
                    let breathe_b = 1.0 + 0.08 * (raw * 1.15 + 2.1).cos();
                    let scale_rgb = |c: Rgba, k: f32| {
                        Rgba::new((c.red * k).clamp(0.0, 1.0), (c.green * k).clamp(0.0, 1.0), (c.blue * k).clamp(0.0, 1.0), 1.0)
                    };
                    let a_live = scale_rgb(a, breathe_a);
                    let b_live = scale_rgb(b, breathe_b);
                    let a_lift = scale_rgb(a, (breathe_a * 1.08).min(1.18));
                    field = field
                        .child(div().absolute().inset_0().bg(gpui::ambient_flow(phase_a, base, a_live, b_live)))
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .opacity(0.42)
                                .bg(gpui::ambient_flow(phase_b, base, b_live, a_lift)),
                        );
                }
                SurfaceMode::SolidMaterial => {
                    // Deep cover-derived solid material with a delicate atmospheric sheen
                    // so the page carries unmistakable album color without busy motion.
                    let sheen = Rgba::new(a.red, a.green, a.blue, 0.42);
                    let tail = Rgba::new(base.red, base.green, base.blue, 0.0);
                    field = field
                        .child(div().absolute().inset_0().bg(base))
                        .child(div().absolute().inset_0().bg(linear_gradient(
                            135.0,
                            linear_color_stop(sheen, 0.0),
                            linear_color_stop(tail, 1.0),
                        )));
                }
            }
            if let Some(halo)=&self.halo && let Some(spill)=cover_halo(halo.frame,colors,halo.sample(now)){
                field=field.child(spill);
            }
        }
        field
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn interpolates_confirmed_positions_and_freezes_after_stall(){
        let t=Instant::now();
        let clock=VisualClock::new(1000,true,t);
        assert_eq!(clock.sample(t+Duration::from_millis(17)),1017.);
        assert!(clock.advancing(t+Duration::from_millis(250)));
        assert_eq!(clock.sample(t+Duration::from_secs(2)),1350.);
        assert!(!clock.advancing(t+Duration::from_secs(2)));
    }
    #[test]
    fn seek_switch_pause_and_reduced_motion_keep_visual_phase_continuous(){
        let t=Instant::now();
        let mut clock=VisualClock::new(500,true,t);
        assert!(!clock.reanchor(525,true,t+Duration::from_millis(25)));
        let stalled=t+Duration::from_secs(1);
        let old=clock.sample(stalled);
        assert!(clock.reanchor(0,true,stalled)); // a new track
        assert_eq!(clock.sample(stalled),old);
        let paused=stalled+Duration::from_millis(100);
        let frozen=clock.sample(paused);
        assert!(clock.reanchor(20_000,false,paused)); // pause with seek
        assert_eq!(clock.sample(paused+Duration::from_secs(10)),frozen);
        let resume=paused+Duration::from_secs(11);
        assert!(clock.reanchor(20_000,true,resume));
        assert_eq!(clock.sample(resume),frozen);
        clock.set_motion_enabled(false,resume);
        assert_eq!(clock.sample(resume+Duration::from_secs(1)),frozen);
        assert!(!clock.advancing(resume+Duration::from_millis(100)));
        clock.reanchor(21_000,true,resume+Duration::from_secs(1));
        let again=resume+Duration::from_secs(2);
        clock.set_motion_enabled(true,again);
        assert_eq!(clock.sample(again),frozen);
        assert_eq!(clock.sample(again+Duration::from_millis(10)),frozen+10.);
    }
    #[test]
    fn interrupted_fade_uses_displayed_palette_and_settles_exactly(){
        let t=Instant::now();
        let a=neutral(SurfaceMode::DynamicFlow);
        let b=[gpui::rgb(0xff0000),gpui::rgb(0x55ff22),gpui::rgb(0x3344ff)];
        let c=[gpui::rgb(0x111111),gpui::rgb(0x888888),gpui::rgb(0xffffff)];
        let mut transition=PaletteTransition::new(a);
        transition.retarget(b,t,false);
        let turn=t+Duration::from_millis(170);
        let displayed=transition.sample(turn);
        assert_ne!(displayed,a);
        assert_ne!(displayed,b);
        transition.retarget(c,turn,false);
        assert_eq!(transition.sample(turn),displayed);
        assert!(transition.moving(turn));
        assert_eq!(transition.sample(turn+BACKDROP_FADE),c);
        assert!(!transition.moving(turn+BACKDROP_FADE));
        transition.retarget(a,turn+BACKDROP_FADE,true);
        assert_eq!(transition.sample(turn+BACKDROP_FADE),a);
    }
    #[test]
    fn halo_is_cover_local_and_reverses_without_a_flash(){
        let t=Instant::now();
        let frame=Frame::new(180.,90.,360.,360.,20.);
        let mut halo=HaloTransition{frame,from:0.,to:1.,started:t};
        let mid=t+Duration::from_millis(70);
        let shown=halo.sample(mid);
        assert!(shown>0.&&shown<1.);
        halo.update(None,mid,false);
        assert_eq!(halo.sample(mid),shown);
        assert_eq!(halo.sample(mid+HALO_FADE),0.);
        halo.update(Some(frame),mid+HALO_FADE,true);
        assert_eq!(halo.sample(mid+HALO_FADE),1.);
        assert!(halo_optics(0.).is_none());
        assert!(halo_optics(f32::NAN).is_none());
        for side in [24.,140.,360.,720.]{
            let optics=halo_optics(side).unwrap();
            assert!((18.0..=66.0).contains(&optics.blur));
            assert!(optics.spread<=12.&&optics.offset<=13.);
        }
    }
    #[test]
    fn opaque_palette_interpolation_is_equivalent_to_two_field_passes(){
        // All three real GPUI shaders use this normalized weighted sum.
        // The weights depend only on geometry and phase, never the palette.
        let a=neutral(SurfaceMode::DynamicFlow);
        let b=[gpui::rgb(0xff2266),gpui::rgb(0x33ee55),gpui::rgb(0x4455ff)];
        for phase in [0.0f32,1.0,3.0,6.0]{
            for (x,y) in [(0.0f32,0.0f32),(0.5,0.5),(0.2,0.8),(1.,1.)]{
                let d=|u:f32,v:f32|(x-u).powi(2)+(y-v).powi(2);
                let w0=(-8.*d(0.30+0.23*phase.cos(),0.38+0.20*phase.sin())).exp2();
                let w1=(-8.*d(0.68+0.20*(phase+1.8).sin(),0.61+0.24*phase.cos())).exp2();
                let w2=0.32+0.36*(-5.*d(0.48+0.19*(2.*phase).sin(),0.48+0.22*(phase+2.4).cos())).exp2();
                let field=|p:Palette|std::array::from_fn::<_,3,_>(|i|{
                    let channel=|c:Rgba|[c.red,c.green,c.blue][i];
                    (channel(p[0])*w2+channel(p[1])*w0+channel(p[2])*w1)/(w2+w0+w1)
                });
                for t in [0.,0.25,0.5,0.875,1.]{
                    let mixed=field(mix_palette(a,b,t));
                    let lhs=field(a);let rhs=field(b);
                    for i in 0..3{assert!((mixed[i]-(lhs[i]+(rhs[i]-lhs[i])*t)).abs()<0.000002);}
                }
            }
        }
    }
}
