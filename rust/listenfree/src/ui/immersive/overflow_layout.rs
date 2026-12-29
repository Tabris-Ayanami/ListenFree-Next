//! Geometry and reveal state of the Now Playing Overflow style.
//! Features a full-height feathered album cover on the left, balanced right-hand
//! lyrics/comments column, centered top glass title capsule, and a floating
//! bottom Apple Liquid Glass control dock with non-polling reveal/hide motion.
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
    pub artwork: Rect,
    pub lyrics: Rect,
    pub heading: Rect,
    pub dock: Rect,
    pub dock_progress: Rect,
    pub favorite_anchor: (f32, f32),
    pub hotzone: Rect,
}
pub(super) fn layout(w: f32, h: f32, scale: f32) -> OverflowLayout {
    let (w, h) = (w.max(0.), h.max(0.));
    let scale = scale.clamp(0.75, 1.25);
    let dock_margin_x = 24.0;
    let dock_margin_y = 18.0;
    let dock_h = (96.0 * scale).clamp(88.0, 108.0);
    let dock_w = (w - dock_margin_x * 2.0).max(0.0);
    let dock_y = (h - dock_h - dock_margin_y).max(0.0);
    let dock = Rect::new(dock_margin_x, dock_y, dock_w, dock_h);
    let dock_pad_x = 20.0;
    let dock_progress = Rect::new(
        dock.x + dock_pad_x,
        dock.y + 9.0,
        (dock.w - dock_pad_x * 2.0).max(0.0),
        24.0,
    );

    let heading_w = (w - 400.0).clamp(180.0, 560.0).min((w - 24.0).max(0.0));
    let heading = Rect::new((w - heading_w) * 0.5, 13.0, heading_w, 32.0);

    let lyrics_x = w * 0.56;
    let lyrics_top = 58.0;
    let lyrics_right_margin = 44.0;
    let lyrics_bottom_clearance = 14.0;
    let lyrics_w = (w - lyrics_x - lyrics_right_margin).max(0.0);
    let lyrics_h = (dock_y - lyrics_top - lyrics_bottom_clearance).max(0.0);
    let lyrics = Rect::new(lyrics_x, lyrics_top, lyrics_w, lyrics_h);

    // Anchored near the Favorite star button inside the right cluster of the dock.
    let favorite_anchor = ((dock.x + dock.w - 196.0).max(16.0), dock.y + 42.0);

    let hotzone_pad_top = 24.0;
    let hotzone_h = h.min(dock_h + dock_margin_y + hotzone_pad_top);
    let hotzone = Rect::new(0.0, (h - hotzone_h).max(0.0), w, hotzone_h);

    OverflowLayout {
        artwork: Rect::new(0.0, 0.0, w * 0.68, h),
        lyrics,
        heading,
        dock,
        dock_progress,
        favorite_anchor,
        hotzone,
    }
}

pub(super) const HIDE_DELAY: Duration = Duration::from_millis(850);
pub(super) const INITIAL_REVEAL_DELAY: Duration = Duration::from_millis(2400);
/// Bottom hover band (px) that smoothly reveals the dock while hidden.
const CLOSED_REVEAL_STRIP_PX: f32 = 52.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Change { pub repaint: bool, pub hide_token: Option<u64> }
#[derive(Debug, Clone, Copy)]
struct Fade { from: f32, to: f32, started: Instant, duration: Duration }
impl Fade {
    fn value(self, now: Instant) -> (f32, bool) {
        let t = (now.saturating_duration_since(self.started).as_secs_f32()/self.duration.as_secs_f32()).clamp(0.,1.);
        // Smooth OutCubic curve so dock reveal/dismiss feels fluid instead of linear.
        let eased = 1.0 - (1.0 - t).powi(3);
        (self.from+(self.to-self.from)*eased,t<1.)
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
    /// Show the floating dock immediately on entering Overflow mode, then
    /// auto-hide unless the pointer moves inside the dock hotzone.
    pub fn reveal_briefly(&mut self, now: Instant, duration_ms: u64) -> Change {
        self.in_controls = false;
        self.pending_hide = None;
        let repaint = self.set_open(true, now, duration_ms);
        let hide_token = self.schedule();
        Change { repaint, hide_token }
    }
    /// When opened, the entire dock hotzone retains the controls. When
    /// closed, the bottom reveal strip smoothly summons them. Dragging inside
    /// the dock suspends hide until release.
    pub fn pointer(&mut self, layout: OverflowLayout, pos: Option<(f32,f32)>, now: Instant, duration_ms: u64) -> Change {
        if self.held { return Change::default(); }
        self.in_controls = pos.is_some_and(|(x,y)|layout.hotzone.contains(x,y)
            && (self.open || y >= layout.hotzone.y+layout.hotzone.h-CLOSED_REVEAL_STRIP_PX));
        if self.in_controls {
            self.pending_hide = None;
            Change { repaint: self.set_open(true,now,duration_ms), hide_token:None }
        } else { Change { repaint:false, hide_token:self.schedule() } }
    }
    pub fn grab(&mut self, layout: OverflowLayout, x: f32, y: f32) {
        if self.open && layout.dock.contains(x,y) {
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
    #[test] fn overflow_dock_geometry_clears_heading_and_lyrics_across_viewports() {
        for (w,h) in [(800.,600.),(1066.,709.),(1440.,900.),(2560.,1600.)] {
            let s=(w/1066.0_f32).min(h/709.).clamp(0.75,1.25);
            let g=layout(w,h,s);
            assert_eq!(g.artwork,Rect::new(0.,0.,w*0.68,h));
            assert!(g.heading.y + g.heading.h < g.lyrics.y);
            assert!(g.lyrics.y + g.lyrics.h < g.dock.y);
            assert!(g.dock.y + g.dock.h < h);
            assert!(g.dock_progress.x >= g.dock.x && g.dock_progress.x + g.dock_progress.w <= g.dock.x + g.dock.w);
            assert!(g.lyrics.w >= 280.0);
        }
    }
    #[test] fn reveal_briefly_pointer_grab_release_and_reset() {
        let l=layout(1000.,700.,1.); let t=Instant::now();let mut s=OverflowControls::default();
        assert!(!s.pointer(l,Some((400.,620.)),t,180).repaint);
        assert!(s.pointer(l,Some((400.,660.)),t,180).repaint);
        assert!(s.open()); assert_eq!(s.alpha(t,false),(0.,true));
        let (mid_alpha, mid_moving) = s.alpha(t+Duration::from_millis(90),false);
        assert!(mid_moving && mid_alpha > 0.5 && mid_alpha < 1.0);
        assert!(s.pointer(l,Some((400.,600.)),t,180).hide_token.is_none());
        let old=s.pointer(l,None,t,180).hide_token.unwrap();
        assert!(s.pointer(l,None,t,180).hide_token.is_none());
        s.pointer(l,Some((400.,660.)),t,180);
        assert!(!s.hide(old,t,180));
        s.grab(l,400.,620.); assert!(s.pointer(l,None,t,180).hide_token.is_none());
        let new=s.release(l,None,t,180).hide_token.unwrap();
        let end=t+HIDE_DELAY;assert!(s.hide(new,end,180));
        let mid=end+Duration::from_millis(90);
        let (fade_alpha, fade_moving) = s.alpha(mid,false);
        assert!(fade_moving && fade_alpha > 0.0 && fade_alpha < 0.5);
        assert!(s.pointer(l,Some((400.,660.)),mid,180).repaint);
        s.reset();assert_eq!(s.alpha(mid,false),(0.,false));assert!(!s.hide(new,mid,180));
        let brief = s.reveal_briefly(mid, 0);
        assert!(brief.repaint && brief.hide_token.is_some());
        assert_eq!(s.alpha(mid,true),(1.,false));
    }
}
