//! Product transition translated from AppShell.qml:1279–1401,1492–1511.
//! One geometry clock, two original cubic Beziers, reversible from sampled position.
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Frame {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
}
impl Frame {
    pub const fn new(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Self {
        Self { x, y, w, h, radius }
    }
    pub fn mix(self, to: Self, t: f32) -> Self {
        let m = |a, b| a + (b-a)*t;
        Self::new(m(self.x,to.x),m(self.y,to.y),m(self.w,to.w),m(self.h,to.h),m(self.radius,to.radius))
    }
    pub fn cover_arc(self, to: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        if t <= 0.0 {
            return self;
        }
        if t >= 1.0 {
            return to;
        }
        let mix = |a, b| a + (b - a) * t;
        let w = mix(self.w, to.w);
        let h = mix(self.h, to.h);
        let radius = mix(self.radius, to.radius);

        let from_cx = self.x + self.w * 0.5;
        let from_cy = self.y + self.h * 0.5;
        let to_cx = to.x + to.w * 0.5;
        let to_cy = to.y + to.h * 0.5;
        let dx = to_cx - from_cx;
        let dy = to_cy - from_cy;
        let dist = dx.hypot(dy);

        // Symmetric parabolic shooting-star arc so expanding and collapsing
        // trace the exact same curved path with matching velocity feel.
        let bell = 4.0 * t * (1.0 - t);
        let (arc_x, arc_y) = if dist > 1.0 {
            let amp = (dist * 0.115).clamp(0.0, 74.0);
            if dx.abs() > dy.abs() {
                // Wide cross-screen flight (e.g., island bottom-left <-> vinyl top-right):
                // sweep gracefully upward like a shooting star.
                let mut nx = -dy / dist;
                let mut ny = dx / dist;
                if ny > 0.0 {
                    nx = -nx;
                    ny = -ny;
                }
                (nx * amp * bell, ny * amp * bell)
            } else {
                // Vertical-dominant flight (e.g., Classic): bow cleanly outward-right.
                let mut nx = -dy / dist;
                let mut ny = dx / dist;
                if nx < 0.0 {
                    nx = -nx;
                    ny = -ny;
                }
                (nx * amp * bell, ny * amp * bell)
            }
        } else {
            (0.0, 0.0)
        };

        let cx = mix(from_cx, to_cx) + arc_x;
        let cy = mix(from_cy, to_cy) + arc_y;
        Self::new(cx - w * 0.5, cy - h * 0.5, w, h, radius)
    }
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Source {
    pub surface: Frame,
    pub cover: Frame,
    pub dock_frame: Frame,
    pub viewport: (f32,f32),
    pub expanded: bool,
    pub edge_margin: f32,
    pub light_x: f32,
    pub light_started: Instant,
}
impl Source {
    /// The moving common optical shell begins with the exact sampled island
    /// light, then lets it settle to the fixed light while its cover travels.
    /// Time, not direction, controls the envelope; reversals do not flash.
    pub fn light_at(&self, now: Instant) -> f32 {
        let base=gpui::Filter::DEFAULT_GLASS_LIGHT_X;
        let delta=(self.light_x-base)*(-now.saturating_duration_since(self.light_started).as_secs_f32()/0.052).exp();
        if delta.abs() < 0.004 { base } else { base+delta }
    }

    pub fn resized(mut self, w:f32,h:f32) -> Self {
        let (dw,dh)=(w-self.viewport.0,h-self.viewport.1);
        self.surface.y+=dh;
        self.cover.y+=dh;
        self.dock_frame.y+=dh;
        self.dock_frame.w=(self.dock_frame.w+dw).max(1.0);
        if self.expanded { self.surface.w=(self.surface.w+dw).max(1.0); }
        self.viewport=(w,h);
        self
    }
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Sample {
    pub surface: f32,
    pub cover: f32,
    pub moving: bool,
    pub target_open: bool,
}
#[derive(Clone, Copy)]
struct Travel {
    started: Instant,
    duration: Duration,
    from_surface: f32,
    from_cover: f32,
    style: meliora_settings::interface::UiMotionStyle,
}
pub(super) struct Motion {
    surface: f32,
    cover: f32,
    target_open: bool,
    travel: Option<Travel>,
}
fn morph_duration_ms(style: meliora_settings::interface::UiMotionStyle) -> u64 {
    if style.is_bright() { 360 } else { 780 }
}
fn queue_duration_ms(style: meliora_settings::interface::UiMotionStyle) -> u64 {
    if style.is_bright() { 180 } else { 420 }
}
fn axis(t:f32,a:f32,b:f32)->f32 {
    let u=1.0-t;
    3.0*u*u*t*a+3.0*u*t*t*b+t*t*t
}
pub(super) fn spline(x:f32,x1:f32,y1:f32,x2:f32,y2:f32)->f32 {
    if x<=0.0 {return 0.0}
    if x>=1.0 {return 1.0}
    let (mut lo,mut hi)=(0.0,1.0);
    for _ in 0..18 {
        let m=(lo+hi)*0.5;
        if axis(m,x1,x2)<x {lo=m;} else {hi=m;}
    }
    axis((lo+hi)*0.5,y1,y2)
}
impl Motion {
    pub const fn new(open:bool)->Self {
        let value=if open {1.0} else {0.0};
        Self{surface:value,cover:value,target_open:open,travel:None}
    }
    #[cfg(test)]
    pub fn update(&mut self,now:Instant,open:bool,reduced:bool)->Sample {
        self.update_with_style(now,open,reduced,meliora_settings::interface::UiMotionStyle::Elegant)
    }
    pub fn update_with_style(&mut self,now:Instant,open:bool,reduced:bool,style:meliora_settings::interface::UiMotionStyle)->Sample {
        if reduced { *self=Self::new(open); }
        if let Some(travel)=self.travel {
            let t=(now.saturating_duration_since(travel.started).as_secs_f32()/travel.duration.as_secs_f32()).clamp(0.0,1.0);
            let to=if self.target_open{1.0}else{0.0};
            let (surface_t, cover_t) = if travel.style.is_bright() {
                // Crisp, symmetric S-curve for Bright mode (matching pace open & collapse).
                (spline(t, 0.32, 0.0, 0.24, 1.0), spline(t, 0.28, 0.0, 0.22, 1.0))
            } else {
                // Unhurried, symmetric ease-in-out S-curve for Elegant mode: poised takeoff,
                // graceful mid-arc glide, and velvety settle at identical pace open & collapse.
                (spline(t, 0.40, 0.0, 0.26, 1.0), spline(t, 0.36, 0.0, 0.24, 1.0))
            };
            self.surface=travel.from_surface+(to-travel.from_surface)*surface_t;
            self.cover=travel.from_cover+(to-travel.from_cover)*cover_t;
            if t>=1.0 {self.travel=None;}
        }
        if open!=self.target_open {
            self.target_open=open;
            let to=if open{1.0}else{0.0};
            let distance=(to-self.surface).abs();
            if distance<1e-5 {(self.surface,self.cover)=(to,to);self.travel=None;}
            else { self.travel=Some(Travel{started:now,duration:Duration::from_millis((morph_duration_ms(style) as f32*distance).round().max(1.0) as u64),from_surface:self.surface,from_cover:self.cover,style}); }
        }
        Sample{surface:self.surface,cover:self.cover,moving:self.travel.is_some(),target_open:self.target_open}
    }
}

/// AppShell.qml:243–245,1533–1542: classic queue slides from the left over
/// 220 ms, with a shared scrim phase. The same sampled value reverses cleanly.
pub(super) struct QueueMotion {
    value:f32,
    target:f32,
    travel:Option<(Instant,f32,Duration)>,
}
impl QueueMotion {
    pub const fn new()->Self {Self{value:0.0,target:0.0,travel:None}}
    #[cfg(test)]
    pub fn update(&mut self,now:Instant,open:bool,reduced:bool)->(f32,bool) {
        self.update_with_style(now,open,reduced,meliora_settings::interface::UiMotionStyle::Elegant)
    }
    pub fn update_with_style(&mut self,now:Instant,open:bool,reduced:bool,style:meliora_settings::interface::UiMotionStyle)->(f32,bool) {
        let to=if open{1.0}else{0.0};
        if reduced {self.value=to;self.target=to;self.travel=None;return(to,false);}
        if let Some((start,from,duration))=self.travel {
            let t=(now.saturating_duration_since(start).as_secs_f32()/duration.as_secs_f32()).clamp(0.0,1.0);
            let eased=if t<0.5 {4.0*t*t*t}else{1.0-(-2.0*t+2.0).powi(3)*0.5};
            self.value=from+(self.target-from)*eased;
            if t>=1.0 {self.travel=None;}
        }
        if to!=self.target {self.target=to;self.travel=Some((now,self.value,Duration::from_millis(queue_duration_ms(style))));}
        (self.value,self.travel.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn reversible_and_original_endpoints(){
        let t=Instant::now(); let mut m=Motion::new(false);
        assert!(m.update(t,true,false).moving);
        let mid=m.update(t+Duration::from_millis(130),true,false);
        let rev=m.update(t+Duration::from_millis(130),false,false);
        assert_eq!((mid.surface,mid.cover),(rev.surface,rev.cover));
        assert!(rev.moving && rev.cover>0.0 && rev.surface<1.0);
        let end=m.update(t+Duration::from_millis(900),false,false);
        assert_eq!((end.surface,end.cover,end.moving),(0.0,0.0,false));
        let _=m.update(t+Duration::from_millis(900),true,false);
        let open=m.update(t+Duration::from_millis(1700),true,false);
        assert_eq!((open.surface,open.cover,open.moving),(1.0,1.0,false));
        assert_eq!(m.update(t+Duration::from_millis(1700),false,true).surface,0.0);
    }
    #[test] fn expand_and_collapse_have_matching_symmetric_velocity() {
        let t = Instant::now();
        let mut open = Motion::new(false);
        let mut close = Motion::new(true);
        open.update(t, true, false);
        close.update(t, false, false);
        for ms in [120, 260, 390, 540, 680] {
            let s_open = open.update(t + Duration::from_millis(ms), true, false);
            let s_close = close.update(t + Duration::from_millis(ms), false, false);
            assert!((s_open.surface - (1.0 - s_close.surface)).abs() < 1e-5, "ms={ms}");
            assert!((s_open.cover - (1.0 - s_close.cover)).abs() < 1e-5, "ms={ms}");
        }
    }
    #[test] fn queue_motion_uses_elegant_duration_and_reverses_from_current_value() {
        let start=Instant::now();let mut q=QueueMotion::new();
        q.update(start,true,false);
        let half=q.update(start+Duration::from_millis(210),true,false);
        assert!((half.0-0.5).abs()<0.001);
        assert_eq!(q.update(start+Duration::from_millis(210),false,false).0,half.0);
        assert_eq!(q.update(start+Duration::from_millis(630),false,false),(0.0,false));
    }
    #[test] fn shallow_arc_keeps_endpoints_and_square(){
        let a=Frame::new(29.,640.,52.,52.,10.);
        let b=Frame::new(93.,65.,340.,340.,20.);
        assert_eq!(a.cover_arc(b,0.0),a);
        assert_eq!(a.cover_arc(b,1.0),b);
        let mid=a.cover_arc(b,0.5);
        assert_eq!(mid.w,mid.h); assert!(mid.x>(a.x+b.x)*0.5);
    }
    #[test] fn shared_optical_light_settles_without_reverse_flash() {
        let t=Instant::now();
        let source=Source {
            surface:Frame::new(10.,50.,100.,60.,20.),
            cover:Frame::new(15.,55.,40.,40.,12.),
            dock_frame:Frame::new(0.,48.,120.,72.,0.),
            viewport:(200.,160.),expanded:true,edge_margin:10.,
            light_x:0.2,light_started:t,
        };
        assert!((source.light_at(t)-0.2).abs()<1e-6);
        let mid=source.light_at(t+Duration::from_millis(50));
        assert!(mid<0.2 && mid>gpui::Filter::DEFAULT_GLASS_LIGHT_X);
        assert_eq!(source.resized(300.,200.).light_at(t+Duration::from_millis(50)),mid);
        assert_eq!(source.light_at(t+Duration::from_secs(1)),gpui::Filter::DEFAULT_GLASS_LIGHT_X);
    }

    #[test] fn dock_frame_resizes_cleanly_when_expanded_and_collapsed() {
        let t=Instant::now();
        let expanded=Source {
            surface:Frame::new(22.,614.,996.,80.,18.),
            cover:Frame::new(36.,628.,52.,52.,11.),
            dock_frame:Frame::new(8.,612.,1024.,96.,0.),
            viewport:(1040.,709.),expanded:true,edge_margin:14.,
            light_x:gpui::Filter::DEFAULT_GLASS_LIGHT_X,light_started:t,
        };
        let grown=expanded.resized(1240.,809.);
        assert_eq!(grown.dock_frame,Frame::new(8.,712.,1224.,96.,0.));
        assert_eq!(grown.surface,Frame::new(22.,714.,1196.,80.,18.));
        assert_eq!(grown.cover,Frame::new(36.,728.,52.,52.,11.));

        let collapsed=Source {
            surface:Frame::new(22.,632.,166.,62.,31.),
            cover:Frame::new(32.,640.,46.,46.,23.),
            dock_frame:Frame::new(8.,630.,1024.,78.,0.),
            viewport:(1040.,709.),expanded:false,edge_margin:14.,
            light_x:gpui::Filter::DEFAULT_GLASS_LIGHT_X,light_started:t,
        };
        let resized_pill=collapsed.resized(1240.,809.);
        assert_eq!(resized_pill.dock_frame,Frame::new(8.,730.,1224.,78.,0.));
        assert_eq!(resized_pill.surface,Frame::new(22.,732.,166.,62.,31.));
        assert_eq!(resized_pill.cover,Frame::new(32.,740.,46.,46.,23.));

        let clamped=expanded.resized(10.,709.);
        assert_eq!(clamped.dock_frame.w,1.0);
        assert_eq!(clamped.surface.w,1.0);
    }

    #[test] fn bright_original_scale_applies_to_real_morph_and_queue(){
        use meliora_settings::interface::UiMotionStyle::{Bright,Elegant};
        let t=Instant::now();let mut bright=Motion::new(false);let mut elegant=Motion::new(false);
        bright.update_with_style(t,true,false,Bright);
        elegant.update_with_style(t,true,false,Elegant);
        let now=t+Duration::from_millis(360);
        assert!(!bright.update_with_style(now,true,false,Bright).moving);
        assert!(elegant.update_with_style(now,true,false,Elegant).moving);
        let mut q=QueueMotion::new();
        q.update_with_style(t,true,false,Bright);
        let mid=t+Duration::from_millis(90);
        let (value,moving)=q.update_with_style(mid,true,false,Bright);
        assert!(moving && (value-0.5).abs()<0.001);
        assert_eq!(q.update_with_style(t+Duration::from_millis(180),true,false,Bright),(1.,false));
    }

}
