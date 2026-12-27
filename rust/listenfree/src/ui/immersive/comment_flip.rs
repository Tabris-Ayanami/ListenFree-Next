//! Original QML Flipable angle and 280ms spline. Only the visible face is
//! drawn. During motion the production projective layer isolates the actual
//! child and composites it with true GPU Y-axis perspective; settled content
//! uses the ordinary direct path with no extra capture or redraw pump.
use gpui::*;
use std::time::{Duration,Instant};
#[derive(Clone,Copy)]
struct Travel{from:f32,to:f32,started:Instant,duration:Duration}
#[derive(Default)]
pub(super) struct FlipMotion{phase:f32,target:f32,travel:Option<Travel>}
#[derive(Clone,Copy,Debug)]
pub(super) struct Sample{pub phase:f32,pub back:bool,pub angle:f32,pub moving:bool}
impl FlipMotion{
    pub fn reset(&mut self){*self=Self::default();}
    pub fn sample(&self)->Sample{
        let back=self.phase>=0.5;
        Sample{phase:self.phase,back,angle:if back{self.phase*180.-180.}else{self.phase*180.},moving:self.travel.is_some()}
    }
    pub fn update(&mut self,now:Instant,open:bool,ms:u64)->Sample{
        let target=if open{1.}else{0.};
        if ms==0{self.phase=target;self.target=target;self.travel=None;return self.sample();}
        if let Some(t)=self.travel{
            let f=(now.saturating_duration_since(t.started).as_secs_f32()/t.duration.as_secs_f32()).clamp(0.,1.);
            self.phase=t.from+(t.to-t.from)*super::super::now_playing_morph::spline(f,0.23,1.,0.32,1.);
            if f>=1.{self.phase=t.to;self.travel=None;}
        }
        if target!=self.target{self.target=target;self.travel=(self.phase!=target).then_some(Travel{from:self.phase,to:target,started:now,duration:Duration::from_millis(ms)});}
        self.sample()
    }
}
struct FlipVisual{child:AnyElement,angle:f32}
impl IntoElement for FlipVisual{type Element=Self;fn into_element(self)->Self{self}}
impl Element for FlipVisual{
    type RequestLayoutState=();type PrepaintState=();
    fn id(&self)->Option<ElementId>{None}
    fn source_location(&self)->Option<&'static std::panic::Location<'static>>{None}
    fn request_layout(&mut self,_:Option<&GlobalElementId>,_:Option<&InspectorElementId>,window:&mut Window,cx:&mut App)->(LayoutId,()){
        (self.child.request_layout(window,cx),())
    }
    fn prepaint(&mut self,_:Option<&GlobalElementId>,_:Option<&InspectorElementId>,_:Bounds<Pixels>,_:&mut (),window:&mut Window,cx:&mut App){self.child.prepaint(window,cx);}
    fn paint(&mut self,_:Option<&GlobalElementId>,_:Option<&InspectorElementId>,bounds:Bounds<Pixels>,_:&mut (),_:&mut (),window:&mut Window,cx:&mut App){
        let center=bounds.center();let distance=(bounds.size.width.as_f32()*2.5).max(1.);
        window.with_flip_layer(bounds,center,bounds,self.angle,distance,|window|self.child.paint(window,cx));
    }
}
pub(super) fn face(child:AnyElement,sample:Sample)->AnyElement{
    if !sample.moving{return child;}
    div().relative().size_full().child(FlipVisual{child,angle:sample.angle})
        // Projection is paint-only. During the brief flip do not dispatch a
        // pointer to unprojected row or lyric hitboxes behind the moving plane.
        .child(div().absolute().inset_0().occlude().on_any_mouse_down(|_,_,cx|cx.stop_propagation()).on_scroll_wheel(|_,_,cx|cx.stop_propagation()))
        .into_any_element()
}
#[cfg(test)]
mod tests{use super::*;
    #[::core::prelude::v1::test]fn original_180_degree_flip_reverses_continuously_and_stops(){
        let t=Instant::now();let mut m=FlipMotion::default();assert!(!m.sample().back);
        assert!(m.update(t,true,280).moving);let at=t+Duration::from_millis(70);let mid=m.update(at,true,280);assert!(mid.phase>0.&&mid.phase<1.);
        let rev=m.update(at,false,280);assert_eq!(mid.phase,rev.phase);assert_eq!(mid.angle,rev.angle);
        let end=m.update(at+Duration::from_millis(280),false,280);assert!(!end.moving&&!end.back&&end.angle==0.);
        let open=m.update(at,true,0);assert!(open.back&&!open.moving&&open.angle==0.);m.reset();assert!(!m.sample().back);
    }
}
