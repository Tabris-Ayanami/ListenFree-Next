//! Selected local MV lives only with this immersive stage/track. Frame images
//! are explicitly removed from GPUI's GPU atlas on replacement and teardown.
use super::*;
use futures::StreamExt;
use raw_window_handle::{HasWindowHandle,RawWindowHandle};
use std::{path::PathBuf,sync::atomic::{AtomicU64,Ordering}};
static PICKER_GENERATION:AtomicU64=AtomicU64::new(1);
static WORKER_GENERATION:AtomicU64=AtomicU64::new(1);
use crate::ui::{video_clock::Clock,video_worker::{self,Status,Worker}};

#[derive(Default)]pub(super) struct VideoBackdrop{
    epoch:Option<u64>,path:Option<PathBuf>,offset:i64,worker:Option<Worker>,task:Option<Task<()>>,
    image:Option<Arc<gpui::RenderImage>>,status:Option<Status>,picker:u64,worker_generation:u64,
}
impl VideoBackdrop{
    pub fn reset(&mut self,cx:&mut App){self.release(cx);self.path=None;self.epoch=None;self.offset=0;self.status=None;self.picker=0;}
    fn release(&mut self,cx:&mut App){self.worker_generation=0;self.task=None;self.worker=None;if let Some(old)=self.image.take(){cx.defer(move|cx|cx.drop_image(old,None));}}
    fn retire_if_terminal(&mut self,generation:u64,cx:&mut App){
        if generation!=self.worker_generation{return;}
        if let Some(status)=self.worker.as_ref().and_then(Worker::terminal_status){
            self.worker=None;self.status=Some(status);
            // A minimized window may never draw again: retire the GPU tile from
            // the async wake, not only from the next Render callback.
            if let Some(old)=self.image.take(){cx.defer(move|cx|cx.drop_image(old,None));}
        }
    }
    pub fn status(&self)->String{match &self.status{
        Some(Status::Opening)=>"正在加载本地 MV…".into(),
        Some(Status::Ready(w,h))=>format!("MV 已加载 · {w}×{h} · {}",self.path.as_ref().and_then(|p|p.file_name()).map(|n|n.to_string_lossy()).unwrap_or_default()),
        Some(Status::Ended)=>"视频已结束".into(),
        Some(Status::Suspended)=>"视频画面已暂停，窗口恢复后继续".into(),
        Some(Status::Failed(error))=>format!("无法加载 MV：{error}"),
        None=>"可选择本地视频；在线 MV 来源尚未接入".into(),
    }}
    pub fn offset(&self)->i64{self.offset}
    pub fn shift(&mut self,ms:i64){self.offset=self.offset.saturating_add(ms);}
    pub fn begin_picker(&mut self)->u64{self.picker=PICKER_GENERATION.fetch_add(1,Ordering::Relaxed);self.picker}
    pub fn select(&mut self,picker:u64,epoch:u64,path:PathBuf,cx:&mut App)->bool{
        if picker!=self.picker{return false;}
        let ext=path.extension().and_then(|v|v.to_str()).unwrap_or_default().to_ascii_lowercase();let allowed=matches!(ext.as_str(),"mp4"|"mkv"|"webm"|"mov"|"avi"|"m4v");
        self.release(cx);self.epoch=Some(epoch);self.path=Some(path);self.offset=0;self.status=if allowed{None}else{Some(Status::Failed("请选择 MP4、MKV、WebM、MOV、AVI 或 M4V 视频。".into()))};true
    }
    pub fn render(&mut self,epoch:u64,enabled:bool,pos:u64,playing:bool,window:&mut Window,cx:&mut Context<ImmersiveView>)->Option<Arc<gpui::RenderImage>>{
        if self.epoch!=Some(epoch){self.reset(cx);self.epoch=Some(epoch);}
        let handle=HasWindowHandle::window_handle(window).ok().and_then(|h|match h.as_raw(){RawWindowHandle::Win32(w)=>Some(w.hwnd.get()as usize),_=>None});
        let visible=handle.is_some_and(video_worker::visible);
        if !enabled{if self.path.is_some()||self.image.is_some(){self.reset(cx);self.epoch=Some(epoch);}return None;}
        if !visible{if self.worker.is_some()||self.image.is_some(){self.release(cx);self.status=Some(Status::Suspended);}return None;}
        if let Some(worker)=&self.worker{
            if worker.sync(pos,playing,self.offset){if let Some(old)=self.image.take(){let _=window.drop_image(old);}}
            let(status,frame)=worker.take();
            if matches!(status,Status::Failed(_)|Status::Suspended){if let Some(old)=self.image.take(){let _=window.drop_image(old);}self.worker=None;self.task=None;}
            self.status=Some(status);
            if let Some(frame)=frame{if let Some(old)=self.image.replace(frame){let _=window.drop_image(old);}}
        }
        if self.worker.is_none()&&!matches!(self.status,Some(Status::Failed(_))) {
            if let(Some(path),Some(handle))=(self.path.clone(),handle){
                match Worker::start(path,Clock::new(pos,playing,self.offset,Instant::now()),handle){
                    Ok((worker,mut rx))=>{self.status=Some(Status::Opening);self.worker=Some(worker);self.worker_generation=WORKER_GENERATION.fetch_add(1,Ordering::Relaxed);let generation=self.worker_generation;self.task=Some(cx.spawn(async move|weak,cx|{while rx.next().await.is_some(){if weak.update(cx,|this,cx|{this.original_stage.video.retire_if_terminal(generation,cx);cx.notify();}).is_err(){break;}}}));}
                    Err(error)=>self.status=Some(Status::Failed(error)),
                }
            }
        }
        self.image.clone()
    }
}
