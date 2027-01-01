//! Bounded video frame handoff: one decoded image in the mailbox, one on the
//! UI, one native sample awaiting its presentation time. No audio output.
use std::{path::PathBuf,sync::{Arc,Condvar,Mutex,atomic::{AtomicUsize,Ordering}},time::{Duration,Instant}};
use futures::channel::mpsc;
use gpui::RenderImage;
use super::{video_clock::Clock,video_mf::Source};
use windows::Win32::{Foundation::HWND,UI::WindowsAndMessaging::{IsIconic,IsWindowVisible,IsWindow}};

pub(super) fn visible(handle:usize)->bool{let hwnd=HWND(handle as *mut _);unsafe{IsWindow(Some(hwnd)).as_bool()&&IsWindowVisible(hwnd).as_bool()&&!IsIconic(hwnd).as_bool()}}
struct Shared{clock:Clock,stop:bool,frame:Option<Arc<RenderImage>>,status:Status,position_ms:u64}
#[derive(Clone,Debug,PartialEq,Eq)]pub(super) enum Status{Opening,Ready(u32,u32),Suspended,Ended,Failed(String)}
struct State{data:Mutex<Shared>,wake:Condvar}
pub(super) struct Worker{state:Arc<State>}
impl Drop for Worker{fn drop(&mut self){let mut d=self.state.data.lock().unwrap();d.stop=true;d.frame=None;self.state.wake.notify_all();}}
static ACTIVE_DECODERS:AtomicUsize=AtomicUsize::new(0);
struct Permit;
impl Permit{fn acquire()->Option<Self>{ACTIVE_DECODERS.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n|(n<3).then_some(n+1)).ok().map(|_|Self)}}
impl Drop for Permit{fn drop(&mut self){ACTIVE_DECODERS.fetch_sub(1,Ordering::AcqRel);}}
/// Decoder admission is transient: dropping a Worker requests asynchronous
/// shutdown, so its permit may remain occupied by the native decoder briefly.
#[derive(Debug)]
pub(super) enum StartError {
    Busy,
    Spawn(std::io::Error),
}
impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy => f.write_str("上一个视频解码器尚未退出，请稍后重试"),
            Self::Spawn(error) => write!(f, "{error}"),
        }
    }
}
impl Worker{
    pub fn start(path:PathBuf,clock:Clock,handle:usize)->Result<(Self,mpsc::Receiver<()>),String>{
        Self::start_inner(path,clock,handle,false).map_err(|error|error.to_string())
    }
    pub fn start_loop(path:PathBuf,clock:Clock,handle:usize)->Result<(Self,mpsc::Receiver<()>),String>{
        Self::try_start_loop(path,clock,handle).map_err(|error|error.to_string())
    }
    pub fn try_start_loop(path:PathBuf,clock:Clock,handle:usize)->Result<(Self,mpsc::Receiver<()>),StartError>{
        Self::start_inner(path,clock,handle,true)
    }
    fn start_inner(path:PathBuf,clock:Clock,handle:usize,looping:bool)->Result<(Self,mpsc::Receiver<()>),StartError>{
        let permit=Permit::acquire().ok_or(StartError::Busy)?;
        let(mut tx,rx)=mpsc::channel(1);
        let state=Arc::new(State{data:Mutex::new(Shared{clock,stop:false,frame:None,status:Status::Opening,position_ms:clock.video_ms(Instant::now())}),wake:Condvar::new()});
        let thread_state=state.clone();
        std::thread::Builder::new().name("listenfree-mv".into()).spawn(move||{
            let _permit=permit;
            let result=run(path,&thread_state,handle,looping,&mut tx);
            let mut d=thread_state.data.lock().unwrap();
            if d.stop{return;}
            d.status=match result{Ok(())=>Status::Suspended,Err(e)=>Status::Failed(format!("{e:#}"))};d.frame=None;
            let _=tx.try_send(());
        }).map_err(StartError::Spawn)?;
        Ok((Self{state},rx))
    }
    pub fn sync(&self,pos:u64,playing:bool,offset:i64)->bool{let mut d=self.state.data.lock().unwrap();let generation=d.clock.generation;if d.clock.update(pos,playing,offset,Instant::now()){if d.clock.generation!=generation{d.frame=None;d.status=Status::Opening;}self.state.wake.notify_all();}d.clock.generation!=generation}
    pub fn position_ms(&self)->u64{self.state.data.lock().unwrap().position_ms}
    pub fn terminal_status(&self)->Option<Status>{let d=self.state.data.lock().unwrap();matches!(d.status,Status::Suspended|Status::Failed(_)).then(||d.status.clone())}
    pub fn take(&self)->(Status,Option<Arc<RenderImage>>){let mut d=self.state.data.lock().unwrap();(d.status.clone(),d.frame.take())}
}
fn run(path:PathBuf,state:&State,handle:usize,looping:bool,tx:&mut mpsc::Sender<()>)->anyhow::Result<()> {
    if !visible(handle){return Ok(());}
    let mut source=Source::open(&path)?;
    let mut generation=None;let mut pending=None;let mut last_pts=None;let mut eof=false;let mut saw_sample=false;let mut empty_cycles=0u8;
    loop {
        let mut d=state.data.lock().unwrap();
        if d.stop||!visible(handle){return Ok(());}
        let clock=d.clock;let now=Instant::now();let raw=clock.video_ms(now);
        let (cycle,target)=if looping{let t=super::video_loop_clock::target(raw,source.duration_ms);(t.cycle,t.media_ms)}else{(0,source.duration_ms.map_or(raw,|ms|raw.min(ms.saturating_sub(1))))};
        let key=(clock.generation,cycle);
        if generation!=Some(key){
            generation=Some(key);last_pts=None;pending=None;eof=false;saw_sample=false;d.frame=None;drop(d);source.seek(target)?;continue;
        }
        if eof||(!clock.playing()&&last_pts.is_some()){
            // Sleep until the audio clock changes or the window becomes hidden.
            let wait=if looping&&eof{source.duration_ms.filter(|n|*n>0).map_or(250,|n|n.saturating_sub(target).clamp(1,250))}else{250};
            let _=state.wake.wait_timeout(d,Duration::from_millis(wait)).unwrap();continue;
        }
        if pending.is_none(){
            drop(d);pending=source.next()?;
            if pending.is_some(){saw_sample=true;empty_cycles=0;}
            if pending.is_none(){let mut d=state.data.lock().unwrap();if d.clock.generation==clock.generation&&!d.stop{
                if !saw_sample{empty_cycles=empty_cycles.saturating_add(1);if !looping||empty_cycles>=2{return Err(anyhow::anyhow!("视频流未产生有效画面"));}}
                if looping&&source.duration_ms.filter(|n|*n>0).is_none(){d.clock=Clock::new(0,true,0,Instant::now());generation=None;eof=false;}
                else{eof=true;if !looping{d.status=Status::Ended;let _=tx.try_send(());}}
            }}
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
        if looping&&super::video_loop_clock::target(d.clock.video_ms(Instant::now()),source.duration_ms).cycle!=cycle{continue;}
        d.status=Status::Ready(w,h);d.frame=Some(image);d.position_ms=pts;last_pts=Some(pts);
        let _=tx.try_send(());
    }
}
