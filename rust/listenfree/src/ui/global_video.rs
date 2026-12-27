//! GlobalBackground's independently looping, silent local video. Same native
//! decoder as immersive MV; no second audio engine or network access.
use gpui::{App,Context,RenderImage,Task,Window};
use futures::StreamExt;
use raw_window_handle::{HasWindowHandle,RawWindowHandle};
use std::{path::PathBuf,sync::{Arc,atomic::{AtomicU64,Ordering}},time::Instant};
use super::{global_background::GlobalBackground,video_clock::Clock,video_worker::{self,Worker,Status}};
static GENERATION:AtomicU64=AtomicU64::new(1);
static REVISION:AtomicU64=AtomicU64::new(0);
pub(super) fn invalidate(){REVISION.fetch_add(1,Ordering::AcqRel);}
pub(super)fn revision()->u64{REVISION.load(Ordering::Acquire)}
#[derive(Default)]pub(super) struct GlobalVideo{
    path:Option<PathBuf>,worker:Option<Worker>,wake:Option<Task<()>>,frame:Option<Arc<RenderImage>>,
    status:Option<Status>,generation:u64,resume_ms:u64,revision:u64,
}
impl GlobalVideo{
    pub fn clear(&mut self,cx:&mut App)->bool{let had=self.path.is_some()||self.frame.is_some()||self.worker.is_some();self.suspend(cx);self.path=None;self.status=None;self.resume_ms=0;had}
    pub fn suspend(&mut self,cx:&mut App){self.generation=0;self.wake=None;if let Some(worker)=self.worker.take(){self.resume_ms=worker.position_ms();}if let Some(old)=self.frame.take(){cx.defer(move|cx|cx.drop_image(old,None));}if self.path.is_some()&&!matches!(self.status,Some(Status::Failed(_))){self.status=Some(Status::Suspended);}}
    fn terminal(&mut self,generation:u64,cx:&mut App){if generation!=self.generation{return;}if let Some(status)=self.worker.as_ref().and_then(Worker::terminal_status){if let Some(worker)=self.worker.take(){self.resume_ms=worker.position_ms();}self.status=Some(status);if let Some(old)=self.frame.take(){cx.defer(move|cx|cx.drop_image(old,None));}}}
    pub fn error(&self)->Option<&str>{match self.status.as_ref(){Some(Status::Failed(s))=>Some(s),_=>None}}
    pub fn render(&mut self,path:Option<PathBuf>,exposed:bool,window:&mut Window,cx:&mut Context<GlobalBackground>)->Option<Arc<RenderImage>>{
        let revision=revision();if self.path!=path||self.revision!=revision {self.suspend(cx);self.path=path;self.resume_ms=0;self.status=None;self.revision=revision;}
        let hwnd=HasWindowHandle::window_handle(window).ok().and_then(|h|match h.as_raw(){RawWindowHandle::Win32(w)=>Some(w.hwnd.get()as usize),_=>None});
        if !exposed||!hwnd.is_some_and(video_worker::visible)||self.path.is_none(){self.suspend(cx);return None;}
        if let Some(worker)=&self.worker{
            let(status,frame)=worker.take();self.resume_ms=worker.position_ms();
            if matches!(status,Status::Failed(_)|Status::Suspended){self.worker=None;self.wake=None;if let Some(old)=self.frame.take(){let _=window.drop_image(old);}}
            self.status=Some(status);
            if let Some(frame)=frame{if let Some(old)=self.frame.replace(frame){let _=window.drop_image(old);}}
        }
        if self.worker.is_none()&&!matches!(self.status,Some(Status::Failed(_))){
            if let(Some(path),Some(hwnd))=(self.path.clone(),hwnd){match Worker::start_loop(path,Clock::new(self.resume_ms,true,0,Instant::now()),hwnd){
                Ok((worker,mut rx))=>{self.worker=Some(worker);self.status=Some(Status::Opening);self.generation=GENERATION.fetch_add(1,Ordering::Relaxed);let generation=self.generation;
                    self.wake=Some(cx.spawn(async move|weak,cx|{while rx.next().await.is_some(){if weak.update(cx,|this,cx|{this.video.terminal(generation,cx);cx.notify();}).is_err(){break;}}}));}
                Err(error)=>self.status=Some(Status::Failed(error)),
            }}
        }
        self.frame.clone()
    }
}
