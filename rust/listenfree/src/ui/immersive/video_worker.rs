//! Bounded video frame handoff: one decoded image in the mailbox, one on the
//! UI, one native sample awaiting its presentation time. No audio output.
use std::{path::PathBuf,sync::{Arc,Condvar,Mutex,atomic::{AtomicUsize,Ordering}},time::{Duration,Instant}};
use futures::channel::mpsc;
use gpui::RenderImage;
use super::{video_clock::Clock,video_mf::Source};
use windows::Win32::{Foundation::HWND,UI::WindowsAndMessaging::{IsIconic,IsWindowVisible,IsWindow}};

pub(super) fn visible(handle:usize)->bool{let hwnd=HWND(handle as *mut _);unsafe{IsWindow(Some(hwnd)).as_bool()&&IsWindowVisible(hwnd).as_bool()&&!IsIconic(hwnd).as_bool()}}
struct Shared{clock:Clock,stop:bool,frame:Option<Arc<RenderImage>>,status:Status}
#[derive(Clone,Debug,PartialEq,Eq)]pub(super) enum Status{Opening,Ready(u32,u32),Suspended,Ended,Failed(String)}
struct State{data:Mutex<Shared>,wake:Condvar}
pub(super) struct Worker{state:Arc<State>}
impl Drop for Worker{fn drop(&mut self){let mut d=self.state.data.lock().unwrap();d.stop=true;d.frame=None;self.state.wake.notify_all();}}
static ACTIVE_DECODERS:AtomicUsize=AtomicUsize::new(0);
struct Permit;
impl Permit{fn acquire()->Option<Self>{ACTIVE_DECODERS.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n|(n<2).then_some(n+1)).ok().map(|_|Self)}}
impl Drop for Permit{fn drop(&mut self){ACTIVE_DECODERS.fetch_sub(1,Ordering::AcqRel);}}
impl Worker{
    pub fn start(path:PathBuf,clock:Clock,handle:usize)->Result<(Self,mpsc::Receiver<()>),String>{
        let permit=Permit::acquire().ok_or("上一个视频解码器尚未退出，请稍后重试")?;
        let(mut tx,rx)=mpsc::channel(1);
        let state=Arc::new(State{data:Mutex::new(Shared{clock,stop:false,frame:None,status:Status::Opening}),wake:Condvar::new()});
        let thread_state=state.clone();
        std::thread::Builder::new().name("listenfree-mv".into()).spawn(move||{
            let _permit=permit;
            let result=run(path,&thread_state,handle,&mut tx);
            let mut d=thread_state.data.lock().unwrap();
            if d.stop{return;}
            d.status=match result{Ok(())=>Status::Suspended,Err(e)=>Status::Failed(format!("{e:#}"))};d.frame=None;
            let _=tx.try_send(());
        }).map_err(|e|e.to_string())?;
        Ok((Self{state},rx))
    }
    pub fn sync(&self,pos:u64,playing:bool,offset:i64)->bool{let mut d=self.state.data.lock().unwrap();let generation=d.clock.generation;if d.clock.update(pos,playing,offset,Instant::now()){if d.clock.generation!=generation{d.frame=None;d.status=Status::Opening;}self.state.wake.notify_all();}d.clock.generation!=generation}
    pub fn terminal_status(&self)->Option<Status>{let d=self.state.data.lock().unwrap();matches!(d.status,Status::Suspended|Status::Failed(_)).then(||d.status.clone())}
    pub fn take(&self)->(Status,Option<Arc<RenderImage>>){let mut d=self.state.data.lock().unwrap();(d.status.clone(),d.frame.take())}
}
fn run(path:PathBuf,state:&State,handle:usize,tx:&mut mpsc::Sender<()>)->anyhow::Result<()> {
    if !visible(handle){return Ok(());}
    let mut source=Source::open(&path)?;
    let mut generation=None;let mut pending=None;let mut last_pts=None;let mut eof=false;
    loop {
        let mut d=state.data.lock().unwrap();
        if d.stop||!visible(handle){return Ok(());}
        let clock=d.clock;let now=Instant::now();let target=source.duration_ms.map_or(clock.video_ms(now),|ms|clock.video_ms(now).min(ms.saturating_sub(1)));
        if generation!=Some(clock.generation){
            generation=Some(clock.generation);last_pts=None;pending=None;eof=false;d.frame=None;drop(d);source.seek(target)?;continue;
        }
        if eof||(!clock.playing()&&last_pts.is_some()){
            // Sleep until the audio clock changes or the window becomes hidden.
            let _=state.wake.wait_timeout(d,Duration::from_millis(250)).unwrap();continue;
        }
        if pending.is_none(){
            drop(d);pending=source.next()?;
            if pending.is_none(){let mut d=state.data.lock().unwrap();if d.clock.generation==clock.generation&&!d.stop{eof=true;d.status=Status::Ended;let _=tx.try_send(());} }
            continue;
        }
        let pts=pending.as_ref().unwrap().pts_ms;
        // Late frames are discarded before pixel conversion/allocation. On a
        // fixed paused seek, tolerate at most one ordinary frame interval.
        if pts.saturating_add(80)<target { drop(d);pending=None;continue; }
        if clock.playing()&&pts>target.saturating_add(8){
            let _=state.wake.wait_timeout(d,Duration::from_millis(pts.saturating_sub(target).min(250))).unwrap();continue;
        }
        drop(d);
        let(w,h,bytes)=source.pixels(pending.take().unwrap())?;
        let pixels=image::RgbaImage::from_raw(w,h,bytes).ok_or_else(||anyhow::anyhow!("视频帧大小不匹配"))?;
        let image=Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(pixels)]));
        let mut d=state.data.lock().unwrap();
        if d.stop{return Ok(());}
        if d.clock.generation!=clock.generation{continue;}
        d.status=Status::Ready(w,h);d.frame=Some(image);last_pts=Some(pts);
        let _=tx.try_send(());
    }
}
