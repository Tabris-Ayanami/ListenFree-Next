//! Geometry and reveal state of the original QML Now Playing Overflow style.
//! The state has no polling: a single cancellable 650ms hide deadline and
//! frame requests only while the 180ms opacity transition is in flight.
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
impl Rect {
    fn new(x: f32, y: f32, w: f32, h: f32) -> Self { Self { x, y, w: w.max(0.), h: h.max(0.) } }
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x <= self.x + self.w && y <= self.y + self.h
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct OverflowLayout {
    pub artwork: Rect, pub lyrics: Rect, pub heading: Rect, pub transport: Rect,
    pub volume: Rect, pub volume_slider: Rect, pub progress: Rect, pub times: Rect,
    pub favorite: Rect, pub media: Rect, pub utilities: Rect, pub hotzone: Rect,
}
pub(super) fn layout(w: f32, h: f32, scale: f32) -> OverflowLayout {
    let (w, h) = (w.max(0.), h.max(0.));
    let scale = scale.clamp(0.75, 1.25);
    let transport_width = 280. * scale;
    let transport_height = 64. * scale;
    let volume_width = (w * 0.2).min(200.);
    let volume = Rect::new(32., h-76., volume_width, 30.*scale);
    let volume_slider = Rect::new(volume.x + (20.+14.)*scale,
        volume.y, volume.w-(20.+22.+28.)*scale,volume.h);
    let utilities = Rect::new(w-24.-118.,h-77.,118.,30.);
    let media = Rect::new(w-32.-118.-48.,h-78.,32.,32.);
    OverflowLayout {
        artwork: Rect::new(0.,0.,w*0.68,h),
        lyrics: Rect::new(w*0.64,50.,w-w*0.64-62.,h-105.),
        heading: Rect::new((w-(w-400.).max(0.))/2.,8.,w-400.,22.),
        transport: Rect::new((w-transport_width)/2.,h-transport_height-38.,transport_width,transport_height),
        volume, volume_slider,
        progress: Rect::new(0.,h-24.,w,24.),
        times: Rect::new(32.,h-34.,w-64.,16.*scale),
        favorite: Rect::new(media.x-42.,media.y,32.,32.), media, utilities,
        hotzone: Rect::new(0.,(h-130.).max(0.),w,h.min(130.)),
    }
}

pub(super) const HIDE_DELAY: Duration = Duration::from_millis(650);
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Change { pub repaint: bool, pub hide_token: Option<u64> }
#[derive(Debug, Clone, Copy)]
struct Fade { from: f32, to: f32, started: Instant, duration: Duration }
impl Fade {
    fn value(self, now: Instant) -> (f32, bool) {
        let t = (now.saturating_duration_since(self.started).as_secs_f32()/self.duration.as_secs_f32()).clamp(0.,1.);
        (self.from+(self.to-self.from)*t,t<1.)
    }
}
#[derive(Default)]
pub(super) struct OverflowControls {
    open: bool, in_controls: bool, held: bool,
    sequence: u64, pending_hide: Option<u64>, fade: Option<Fade>,
}
impl OverflowControls {
    pub fn open(&self) -> bool { self.open }
    pub fn has_pending_hide(&self)->bool {self.pending_hide.is_some()}
    pub fn alpha(&self, now: Instant, reduced: bool) -> (f32, bool) {
        if reduced { return (if self.open {1.}else{0.},false); }
        self.fade.map_or((if self.open{1.}else{0.},false), |fade|fade.value(now))
    }
    fn set_open(&mut self, open: bool, now: Instant, duration_ms: u64) -> bool {
        if self.open == open { return false; }
        let from = self.alpha(now, duration_ms==0).0;
        self.open = open;
        self.fade = if duration_ms == 0 {None} else {Some(Fade {from,to:if open{1.}else{0.},started:now,duration:Duration::from_millis(duration_ms)})};
        true
    }
    fn schedule(&mut self) -> Option<u64> {
        if !self.open || self.pending_hide.is_some() { return None; }
        self.sequence = self.sequence.wrapping_add(1);
        self.pending_hide = Some(self.sequence);
        self.pending_hide
    }
    /// When opened, the entire fixed 130px zone retains the controls. When
    /// closed, only the bottom 21px reveals them. A slider grab suspends hide.
    pub fn pointer(&mut self, layout: OverflowLayout, pos: Option<(f32,f32)>, now: Instant, duration_ms: u64) -> Change {
        if self.held { return Change::default(); }
        self.in_controls = pos.is_some_and(|(x,y)|layout.hotzone.contains(x,y)
            && (self.open || y >= layout.hotzone.y+layout.hotzone.h-21.));
        if self.in_controls {
            self.pending_hide = None;
            Change { repaint: self.set_open(true,now,duration_ms), hide_token:None }
        } else { Change { repaint:false, hide_token:self.schedule() } }
    }
    pub fn grab(&mut self, layout: OverflowLayout, x: f32, y: f32) {
        if self.open && (layout.progress.contains(x,y)||layout.volume_slider.contains(x,y)) {
            self.held=true;
            self.pending_hide=None;
        }
    }
    pub fn release(&mut self, layout: OverflowLayout,pos: Option<(f32,f32)>,now: Instant,duration_ms:u64)->Change {
        self.held=false; self.pointer(layout,pos,now,duration_ms)
    }
    pub fn hide(&mut self, token: u64, now: Instant, duration_ms: u64) -> bool {
        if self.pending_hide != Some(token) || self.in_controls || self.held { return false; }
        self.pending_hide=None;
        self.set_open(false,now,duration_ms)
    }
    pub fn reset(&mut self) {
        // Keep the sequence monotonic so a previously queued timer cannot
        // affect a different detail page after close/reopen.
        self.pending_hide=None; self.open=false; self.in_controls=false;
        self.held=false; self.fade=None;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn exact_qml_overflow_geometry_at_standard_and_high_res() {
        for (w,h) in [(800.,600.),(1066.,709.),(1440.,900.),(2560.,1600.)] {
            let s=(w/1066.0_f32).min(h/709.).clamp(0.75,1.25);
            let g=layout(w,h,s);
            assert_eq!(g.artwork,Rect::new(0.,0.,w*0.68,h));
            assert_eq!(g.lyrics,Rect::new(w*0.64,50.,w-w*0.64-62.,h-105.));
            assert_eq!(g.transport.y+g.transport.h,h-38.);
            assert_eq!(g.volume.y,h-76.); assert_eq!(g.utilities.x+g.utilities.w,w-24.);
            assert_eq!(g.progress.y,h-24.); assert_eq!(g.favorite.x+g.favorite.w+10.,g.media.x);
        }
    }
    #[test] fn reveal_hide_grab_release_reversal_and_reset() {
        let l=layout(1000.,700.,1.); let t=Instant::now();let mut s=OverflowControls::default();
        assert!(!s.pointer(l,Some((400.,670.)),t,180).repaint);
        assert!(s.pointer(l,Some((400.,680.)),t,180).repaint);
        assert!(s.open()); assert_eq!(s.alpha(t,false),(0.,true));
        assert_eq!(s.alpha(t+Duration::from_millis(90),false),(0.5,true));
        assert!(s.pointer(l,Some((400.,580.)),t,180).hide_token.is_none());
        let old=s.pointer(l,None,t,180).hide_token.unwrap();
        assert!(s.pointer(l,None,t,180).hide_token.is_none());
        s.pointer(l,Some((400.,680.)),t,180);
        assert!(!s.hide(old,t,180));
        s.grab(l,400.,690.); assert!(s.pointer(l,None,t,180).hide_token.is_none());
        let new=s.release(l,None,t,180).hide_token.unwrap();
        let end=t+HIDE_DELAY;assert!(s.hide(new,end,180));
        let mid=end+Duration::from_millis(90);assert_eq!(s.alpha(mid,false),(0.5,true));
        assert!(s.pointer(l,Some((400.,680.)),mid,180).repaint);
        assert_eq!(s.alpha(mid,false),(0.5,true));
        s.reset();assert_eq!(s.alpha(mid,false),(0.,false));assert!(!s.hide(new,mid,180));
        assert!(s.pointer(l,Some((400.,680.)),mid,0).repaint);assert_eq!(s.alpha(mid,true),(1.,false));
    }
}
