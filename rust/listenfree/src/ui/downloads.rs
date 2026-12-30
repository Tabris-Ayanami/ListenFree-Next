//! Original AppShell.qml download specification popup + DownloadPanel.qml.
//! Formal catalog identity and bounded workers, no ambient stream downloads.
mod worker;
use gpui::{AnyElement,App,AppContext,ClickEvent,ColorExt,Context,Div,Entity,FocusHandle,FontWeight,Global,
    InteractiveElement,IntoElement,ParentElement,Render,SharedString,Stateful,
    StatefulInteractiveElement,Styled,UniformListScrollHandle,Window,div,prelude::FluentBuilder,
    px,rgba,uniform_list};
use meliora_core::{media::authorized_download::{DownloadError,DownloadResult,ResumeSlot,ResumeSnapshot},
    online_sources::{OnlineIdentity,lx_resolver::{self,AuthorizedLxTrack,LxQuality},catalog_search::{CatalogItem,CatalogProvider}}};
use meliora_library::mixed_playlist::OnlineTrackRef;
use meliora_settings::SettingsGlobal;
use serde::{Serialize,Deserialize};
use std::{collections::{HashMap,HashSet},fs::{self,File,OpenOptions},io::{Read,Write},path::{Path,PathBuf},time::{Instant,Duration},sync::{Arc,Mutex}};
use tokio::sync::{mpsc,watch};
use crate::ui::{components::{icons::{icon,PLAY,PAUSE,CROSS,FOLDER,LISTENFREE_MUSIC},
    tooltip::build_tooltip,modal::{modal,ModalActive}},library::mixed_catalog,theme::Theme};

const MAX_JOBS:usize=4096;
const HISTORY_LIMIT:u64=12*1024*1024;
fn zh(cx:&App)->bool{
    let language=&cx.global::<SettingsGlobal>().model.read(cx).interface.language;
    language.is_empty()||language.starts_with("zh")
}
fn l(z:bool,a:&'static str,b:&'static str)->&'static str{if z{a}else{b}}
fn toast(cx:&App,a:&'static str,b:&'static str){mixed_catalog::toast(cx,a,b);}

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub(super) enum DownloadQuality { Standard, Medium, High, Flac, Auto }
impl DownloadQuality {
    fn lx_value(self)->Option<&'static str>{Some(match self{Self::Standard=>"128k",Self::Medium=>"192k",Self::High=>"320k",Self::Flac=>"flac",Self::Auto=>return None})}
    fn badge(self)->&'static str{match self{
        Self::Standard=>"128K",Self::Medium=>"192K",Self::High=>"320K",Self::Flac=>"FLAC",Self::Auto=>"AUTO"
    }}
    fn label(self,z:bool)->&'static str{match self{
        Self::Standard=>l(z,"标准 · MP3 · 128 kbps","Standard · MP3 · 128 kbps"),
        Self::Medium=>l(z,"高音质 · MP3 · 192 kbps","High quality · MP3 · 192 kbps"),
        Self::High=>l(z,"极高音质 · MP3 · 320 kbps","Highest quality · MP3 · 320 kbps"),
        Self::Flac=>l(z,"无损 · FLAC","Lossless · FLAC"),
        Self::Auto=>l(z,"原始音频 · 自动选择可用音质","Original audio · best available"),
    }}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub(super) enum JobState{Queued,Resolving,Downloading,Paused,Finalizing,Completed,Cancelled,Error}
impl JobState{
    fn active(self)->bool{matches!(self,Self::Resolving|Self::Downloading|Self::Finalizing)}
    fn stoppable(self)->bool{matches!(self,Self::Queued|Self::Resolving|Self::Downloading)}
    fn label(self,z:bool)->&'static str{match self{
        Self::Queued=>l(z,"等待下载","Queued"),Self::Resolving=>l(z,"获取音源","Resolving"),
        Self::Downloading=>l(z,"下载中","Downloading"),Self::Paused=>l(z,"已暂停","Paused"),
        Self::Finalizing=>l(z,"写入标签与歌词","Writing tags and lyrics"),Self::Completed=>l(z,"已完成","Completed"),
        Self::Cancelled=>l(z,"已取消","Cancelled"),Self::Error=>l(z,"下载失败","Download failed"),
    }}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub(super) enum Notice{Denied,Network,InvalidAudio,Size,File,Conflict,Skipped,LyricsUnavailable,TagsUnavailable,SidecarUnavailable}
impl Notice{
    fn from_error(error:DownloadError)->Self{match error{
        DownloadError::Denied=>Self::Denied,DownloadError::Cancelled=>Self::Network,DownloadError::Network=>Self::Network,
        DownloadError::InvalidAudio=>Self::InvalidAudio,DownloadError::Size=>Self::Size,
        DownloadError::File=>Self::File,DownloadError::Conflict=>Self::Conflict}}
    fn label(self,z:bool)->&'static str{match self{
        Self::Denied=>l(z,"音源连接或授权失效","Source connection or authorization expired"),
        Self::Network=>l(z,"网络传输未完成，可重试","Incomplete network transfer; retry"),
        Self::InvalidAudio=>l(z,"未返回所选有效音频格式","Invalid or different audio format"),
        Self::Size=>l(z,"文件大小超过支持范围","File exceeds size limit"),
        Self::File=>l(z,"无法安全保存文件","Could not safely save the file"),
        Self::Conflict=>l(z,"目标文件已变化或正在使用","Target changed or is in use"),
        Self::Skipped=>l(z,"文件已存在，已跳过","Existing file skipped"),
        Self::LyricsUnavailable=>l(z,"未获取到可用歌词","No authorized lyrics available"),
        Self::TagsUnavailable=>l(z,"标签未能保存，保留原始音频","Tags not saved; original audio retained"),
        Self::SidecarUnavailable=>l(z,"独立歌词未能保存","Could not save lyric sidecar"),
    }}
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
struct FileStamp{len:u64,modified:u128,volume:u64,index:u64}
fn file_stamp(path:&Path)->Option<FileStamp>{
    let m=fs::symlink_metadata(path).ok()?;
    if !m.is_file()||m.file_type().is_symlink(){return None;}
    #[cfg(windows)]{
        use std::os::windows::{fs::MetadataExt,io::AsRawHandle};
        use windows::Win32::{Foundation::HANDLE,Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION,GetFileInformationByHandle}};
        if m.file_attributes()&0x400!=0{return None;}
        let f=File::open(path).ok()?;
        let mut info=BY_HANDLE_FILE_INFORMATION::default();
        unsafe{GetFileInformationByHandle(HANDLE(f.as_raw_handle()),&mut info)}.ok()?;
        if info.nNumberOfLinks!=1{return None;}
        let volume=info.dwVolumeSerialNumber as u64;let index=(info.nFileIndexHigh as u64)<<32|info.nFileIndexLow as u64;
        Some(FileStamp{len:m.len(),modified:m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos(),volume,index})
    }
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        if m.nlink()!=1{return None;}
        Some(FileStamp{len:m.len(),modified:m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos(),volume:m.dev(),index:m.ino()})
    }
    #[cfg(not(any(windows,unix)))]{None}
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub(super) struct CompletedFile{path:PathBuf,stamp:Option<FileStamp>}
impl CompletedFile{
    fn from_result(result:DownloadResult)->Result<Self,DownloadError>{
        // A skipped pre-existing file can be located, but is not owned by this
        // download. Never offer to recycle someone else's pre-existing file.
        let (path,owned)=match result{DownloadResult::Saved(p)=>(p,true),DownloadResult::Skipped(p)=>(p,false)};
        let stamp=owned.then(||file_stamp(&path)).flatten();
        Ok(Self{path,stamp})
    }
    fn valid(&self)->bool{self.path.is_absolute()&&self.path.extension().and_then(|s|s.to_str()).is_some_and(|s|meliora_core::media::SUPPORTED_EXTENSIONS.contains(&s))}
    fn can_recycle(&self)->bool{cfg!(windows)&&self.stamp.is_some()}
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id:u64,track:OnlineTrackRef,quality:DownloadQuality,state:JobState,
    received:u64,total:Option<u64>,file:Option<CompletedFile>,notice:Option<Notice>,
    #[serde(default)] resume:Option<StoredResume>,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredResume{identity:OnlineIdentity,snapshot:ResumeSnapshot}
impl StoredResume{
    fn matches_track(&self,track:&OnlineTrackRef)->bool{
        match &self.identity{
            OnlineIdentity::AuthorizedLx(key)=>key.platform().id()==track.provider&&key.track_id()==track.catalog_id,
            OnlineIdentity::AuthorizedBili(key)=>track.provider=="bili"&&key.key().catalog_id()==track.catalog_id,
            _=>false,
        }
    }
    fn discard(self){meliora_core::RUNTIME.spawn_blocking(move||{let _=self.snapshot.discard();});}
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct History{version:u8,records:Vec<Record>}
fn history_path(settings_path:&Path)->PathBuf{settings_path.with_file_name("downloads.json")}
fn recover_records(records:Vec<Record>)->Vec<Record>{
    let mut seen=HashSet::new();
    records.into_iter().take(MAX_JOBS).filter_map(|mut r|{
        if r.id==0||!seen.insert(r.id){return None;}
        r.track=r.track.validated().ok()?;
        if (r.track.provider=="bili")!=(r.quality==DownloadQuality::Auto){return None;}
        // Never resume a network job merely because it was active in a
        // previous process. Explicit resume will recapture current authority.
        if r.state.active()||r.state==JobState::Queued{r.state=JobState::Paused;}
        if r.state!=JobState::Completed{
            r.file=None;
            r.resume=r.resume.filter(|p|p.matches_track(&r.track));
            r.received=r.resume.as_ref().map_or(0,|p|p.snapshot.received());
            r.total=r.resume.as_ref().and_then(|p|p.snapshot.total());
        }else{r.resume=None;}
        if r.file.as_ref().is_some_and(|f|!f.valid()){r.file=None;}
        if r.state==JobState::Completed&&r.file.is_none(){r.state=JobState::Error;r.notice=Some(Notice::File);}
        Some(r)
    }).collect()
}
fn read_history(path:&Path)->std::io::Result<Vec<Record>>{
    let meta=match fs::symlink_metadata(path){Ok(m)=>m,Err(e)if e.kind()==std::io::ErrorKind::NotFound=>return Ok(vec![]),Err(e)=>return Err(e)};
    if !meta.is_file()||meta.file_type().is_symlink()||meta.len()>HISTORY_LIMIT{return Err(std::io::Error::other("unsafe download history"));}
    #[cfg(windows)]{use std::os::windows::fs::MetadataExt;if meta.file_attributes()&0x400!=0{return Err(std::io::Error::other("unsafe download history"));}}
    let mut bytes=Vec::new();File::open(path)?.take(HISTORY_LIMIT+1).read_to_end(&mut bytes)?;
    if bytes.len() as u64>HISTORY_LIMIT{return Err(std::io::Error::other("download history limit"));}
    let doc:History=serde_json::from_slice(&bytes)?;
    if doc.version!=1{return Err(std::io::Error::other("unknown download history version"));}
    Ok(recover_records(doc.records))
}
fn history_bytes(records:&[Record])->std::io::Result<Vec<u8>>{
    // Never serialize signed media URLs, grant credentials or partial buffers.
    let bytes=serde_json::to_vec(&History{version:1,records:records.to_vec()})?;
    if bytes.len() as u64>HISTORY_LIMIT{return Err(std::io::Error::other("download history limit"));}
    Ok(bytes)
}
#[cfg(test)]
fn write_history(path:&Path,records:&[Record])->std::io::Result<()>{write_history_bytes(path,&history_bytes(records)?)}
fn write_history_bytes(path:&Path,bytes:&[u8])->std::io::Result<()>{
    let tmp=path.with_file_name(format!(".download-history-{:032x}.tmp",rand::random::<u128>()));
    let mut options=OpenOptions::new();options.write(true).create_new(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut f=options.open(&tmp)?;
    let result=(||{f.write_all(&bytes)?;f.sync_all()?;drop(f);fs::rename(&tmp,path)})();
    if result.is_err(){let _=fs::remove_file(&tmp);}
    result
}

// Serialize writes off the GPUI thread. Generation order protects against
// an older progress transition or cancelled job overwriting newer history.
struct HistoryWriter{path:PathBuf,revision:u64,last:Option<[u8;32]>}
impl HistoryWriter{
    fn write(&mut self,revision:u64,records:&[Record])->std::io::Result<()>{
        use sha2::{Digest,Sha256};
        if revision<self.revision{return Ok(());}
        self.revision=revision;
        let bytes=history_bytes(records)?;
        let hash:[u8;32]=Sha256::digest(&bytes).into();
        if self.last==Some(hash){return Ok(());}
        write_history_bytes(&self.path,&bytes)?;
        self.last=Some(hash);Ok(())
    }
}
pub(crate) struct HistoryTicket{writer:Arc<Mutex<HistoryWriter>>,revision:u64,records:Vec<Record>}
impl HistoryTicket{
    pub(crate) fn execute(self)->std::io::Result<()>{
        self.writer.lock().unwrap_or_else(|p|p.into_inner()).write(self.revision,&self.records)
    }
}

#[derive(Clone)]
struct DownloadGlobal(Entity<DownloadHost>);
impl Global for DownloadGlobal{}
struct Picker{tracks:Vec<OnlineTrackRef>,specs:Vec<DownloadQuality>}
struct ActiveJob{cancel:watch::Sender<bool>,resume:ResumeSlot,identity:OnlineIdentity,restored:Option<ResumeSnapshot>}
struct DrawerMotion{value:f32,target:f32,from:f32,start:Instant}
impl DrawerMotion{
    fn new()->Self{Self{value:0.,target:0.,from:0.,start:Instant::now()}}
    fn sample(&mut self,open:bool,now:Instant,reduced:bool,duration:Duration)->(f32,bool){
        let target=if open{1.}else{0.};
        if reduced{self.value=target;self.target=target;self.from=target;self.start=now;return(target,false);}
        let t=(now.saturating_duration_since(self.start).as_secs_f32()/duration.as_secs_f32()).clamp(0.,1.);
        self.value=self.from+(self.target-self.from)*(1.-(1.-t).powi(3));
        if target!=self.target{self.from=self.value;self.target=target;self.start=now;}
        (self.value,(self.target-self.value).abs()>0.0001)
    }
}
pub(crate) struct DownloadHost{
    records:Vec<Record>,writer:Arc<Mutex<HistoryWriter>>,history_loaded:bool,history_ok:bool,revision:u64,next_id:u64,
    queued:HashMap<u64,OnlineIdentity>,running:HashMap<u64,ActiveJob>,partials:HashMap<u64,ResumeSlot>,
    drawer_open:bool,picker:Option<Picker>,deleting:Option<u64>,focus:FocusHandle,focus_pending:bool,
    motion:DrawerMotion,scroll:UniformListScrollHandle,idle:watch::Sender<bool>,
}
pub(crate) fn host(cx:&mut App)->Entity<DownloadHost>{
    if let Some(g)=cx.try_global::<DownloadGlobal>(){return g.0.clone();}
    let settings=cx.global::<SettingsGlobal>().model.clone();
    let path=history_path(&cx.global::<SettingsGlobal>().path);
    let writer=Arc::new(Mutex::new(HistoryWriter{path:path.clone(),revision:0,last:None}));
    let entity=cx.new(|cx|{
        let mut limit=settings.read(cx).download.limit();
        cx.observe(&settings,move |this:&mut DownloadHost,settings,cx|{
            let next=settings.read(cx).download.limit();
            if next!=limit{limit=next;this.pump(cx);}
        }).detach();
        cx.spawn(async move|owner,cx|{
            let loaded=meliora_core::RUNTIME.spawn_blocking(move||read_history(&path)).await;
            let _=owner.update(cx,|this,cx|{
                this.history_loaded=true;
                match loaded{
                    Ok(Ok(records))=>{
                        this.next_id=records.iter().map(|r|r.id).max().unwrap_or(0).saturating_add(1);
                        this.records=records;this.history_ok=true;
                    }
                    _=>{this.history_ok=false;if this.drawer_open{toast(cx,"下载历史无法读取，原文件已保留","Download history could not be read; original file kept");}}
                }
                this.refresh(cx);
            });
        }).detach();
        DownloadHost{records:vec![],writer,history_loaded:false,history_ok:false,revision:0,next_id:1,queued:HashMap::new(),running:HashMap::new(),partials:HashMap::new(),
            drawer_open:false,picker:None,deleting:None,focus:cx.focus_handle(),focus_pending:false,motion:DrawerMotion::new(),scroll:UniformListScrollHandle::new(),idle:watch::channel(true).0}
    });
    cx.set_global(DownloadGlobal(entity.clone()));entity
}
pub(crate) fn drawer_open(cx:&App)->bool{cx.try_global::<DownloadGlobal>().is_some_and(|g|g.0.read(cx).drawer_open)}
pub(crate) fn dismiss_top(cx:&mut App)->bool{
    let Some(host)=cx.try_global::<DownloadGlobal>().map(|g|g.0.clone())else{return false;};
    host.update(cx,|this,cx|{
        if this.deleting.take().is_some(){cx.notify();true}
        else if this.picker.is_some(){this.dismiss_picker(cx);true}
        else if this.drawer_open{this.close_drawer(cx);true}else{false}
    })
}
pub(crate) fn finish(cx:&mut App)->Option<HistoryTicket>{
    let host=cx.try_global::<DownloadGlobal>()?.0.clone();
    host.update(cx,|this,_|{
        for active in this.running.values(){let _=active.cancel.send(true);}
        for record in &mut this.records{
            if record.state.active()||record.state==JobState::Queued{record.state=JobState::Paused;record.notice=None;}
        }
        this.queued.clear();
        this.write_ticket()
    })
}
/// Explicit exit pauses queued and transferring jobs, allows already
/// finalizing files to settle, and waits for verified resume checkpoints.
pub(crate) fn pause_for_quit(cx:&mut App)->Option<watch::Receiver<bool>>{
    let host=cx.try_global::<DownloadGlobal>()?.0.clone();
    host.update(cx,|this,cx|{
        if this.running.is_empty(){return None;}
        this.pause_all(cx);Some(this.idle.subscribe())
    })
}
pub(crate) fn busy(cx:&App)->bool{cx.try_global::<DownloadGlobal>().is_some_and(|g|!g.0.read(cx).running.is_empty())}
pub(crate) fn toggle_drawer(cx:&mut App){
    let host=host(cx);host.update(cx,|this,cx|{
        this.drawer_open=!this.drawer_open;this.deleting=None;this.focus_pending=this.drawer_open;
        cx.notify();cx.refresh_windows();
    });
}
pub(crate) fn enabled(cx:&App)->bool{cx.global::<SettingsGlobal>().model.read(cx).download.enabled}
pub(crate) fn can_request(provider:CatalogProvider,cx:&App)->bool{
    enabled(cx)&&if provider==CatalogProvider::Bilibili{mixed_catalog::playback_available(provider,cx)}
        else{!lx_resolver::download_qualities(provider).is_empty()}
}
pub(crate) fn item_can_download(item:&CatalogItem,cx:&App)->bool{
    let identity_ready=item.provider==CatalogProvider::Bilibili||lx_resolver::catalog_identity_available(item);
    identity_ready&&can_request(item.provider,cx)
}
fn lx_track_supports(track:&OnlineTrackRef,quality:DownloadQuality)->bool{
    let Some(value)=quality.lx_value()else{return false;};
    mixed_catalog::to_catalog(track).is_some_and(|item|
        item.provider!=CatalogProvider::Bilibili
            &&lx_resolver::download_qualities(item.provider).contains(&value)
            &&lx_resolver::catalog_quality_available(&item,value))
}
fn specs(tracks:&[OnlineTrackRef],cx:&App)->Vec<DownloadQuality>{
    if tracks.is_empty()||!enabled(cx){return vec![];}
    if tracks.iter().all(|t|t.provider=="bili"){
        return if can_request(CatalogProvider::Bilibili,cx){vec![DownloadQuality::Auto]}else{vec![]};
    }
    [DownloadQuality::Standard,DownloadQuality::Medium,DownloadQuality::High,DownloadQuality::Flac].into_iter()
        .filter(|&q|tracks.iter().any(|t|lx_track_supports(t,q))).collect()
}
fn resolve_track_quality(track:&OnlineTrackRef,requested:DownloadQuality,allow_fallback:bool,cx:&App)->Option<DownloadQuality>{
    if track.provider=="bili"{
        return can_request(CatalogProvider::Bilibili,cx).then_some(DownloadQuality::Auto);
    }
    if lx_track_supports(track,requested){return Some(requested);}
    if !allow_fallback{return None;}
    let fallback:&[DownloadQuality]=match requested{
        DownloadQuality::Flac=>&[DownloadQuality::High,DownloadQuality::Medium,DownloadQuality::Standard],
        DownloadQuality::High=>&[DownloadQuality::Medium,DownloadQuality::Standard],
        DownloadQuality::Medium=>&[DownloadQuality::Standard],
        DownloadQuality::Standard|DownloadQuality::Auto=>&[],
    };
    fallback.iter().copied().find(|&q|lx_track_supports(track,q))
}
fn authority(track:&OnlineTrackRef,quality:DownloadQuality,cx:&App)->Option<OnlineIdentity>{
    let item=mixed_catalog::to_catalog(track)?;
    if item.provider==CatalogProvider::Bilibili&&quality==DownloadQuality::Auto{
        if !mixed_catalog::playback_available(item.provider,cx){return None;}
        let auth=meliora_core::online_sources::bilibili_playback::BiliAuthorization::for_play()?;
        return Some(OnlineIdentity::AuthorizedBili(auth.track(&item)?));
    }
    if !lx_resolver::download_qualities(item.provider).contains(&quality.lx_value()?)||!lx_resolver::catalog_quality_available(&item,quality.lx_value()?){return None;}
    let selection=lx_resolver::selection_for_play(item.provider)?;
    Some(OnlineIdentity::AuthorizedLx(AuthorizedLxTrack::from_catalog(selection,&item,LxQuality::Standard).ok()?))
}
pub(crate) fn choose(items:Vec<CatalogItem>,cx:&mut App){
    if !enabled(cx){toast(cx,"请先在设置中开启下载","Enable downloading in Settings first");return;}
    let tracks=items.iter().filter_map(mixed_catalog::from_catalog).collect::<Vec<_>>();
    if tracks.is_empty(){return;}
    let options=specs(&tracks,cx);
    host(cx).update(cx,|this,cx|{this.picker=Some(Picker{tracks,specs:options});this.focus_pending=true;cx.notify();});
}
impl DownloadHost{
    fn persist(&mut self,cx:&mut Context<Self>){
        let Some(ticket)=self.write_ticket()else{return;};
        let revision=ticket.revision;
        let write=cx.background_executor().spawn(async move{ticket.execute()});
        cx.spawn(async move|owner,cx|{
            if write.await.is_err(){
                let _=owner.update(cx,|this,cx|{
                    if revision==this.revision&&this.history_ok{
                        this.history_ok=false;toast(cx,"下载记录保存失败，本次记录仅保留在内存","Download history could not be saved; records remain in memory");
                    }
                });
            }
        }).detach();
    }
    fn write_ticket(&mut self)->Option<HistoryTicket>{
        if !self.history_loaded||!self.history_ok{return None;}
        self.revision=self.revision.saturating_add(1);
        Some(HistoryTicket{writer:self.writer.clone(),revision:self.revision,records:self.records.clone()})
    }
    fn refresh(&self,cx:&mut Context<Self>){if self.drawer_open||self.picker.is_some()||self.deleting.is_some(){cx.notify();}}
    fn close_drawer(&mut self,cx:&mut Context<Self>){self.drawer_open=false;self.deleting=None;cx.notify();cx.refresh_windows();}
    fn dismiss_picker(&mut self,cx:&mut Context<Self>){self.picker=None;cx.notify();}
    // Enqueues one or more selected online tracks using a single quality choice.
    // Respects `DownloadSettings::limit()` via `pump()`; `DownloadSettings::try_alternate_source`
    // remains intentionally uninvoked until an independently authorized secondary source exists.
    fn add(&mut self,q:DownloadQuality,cx:&mut Context<Self>){
        if !self.history_loaded{toast(cx,"正在读取下载记录，请稍候","Loading download history; please wait");return;}
        let Some(picker)=self.picker.take()else{return;};
        if !specs(&picker.tracks,cx).contains(&q){toast(cx,"音源规格或授权已经变化","Source specification or authorization changed");cx.notify();return;}
        let batch=picker.tracks.len()>1;
        let mut added=0usize;
        for track in picker.tracks{
            if self.records.len()>=MAX_JOBS{toast(cx,"下载记录已达上限，请清空不需要的记录","Download history is full; clear unneeded records");break;}
            if self.records.iter().any(|r|r.track.provider==track.provider&&r.track.catalog_id==track.catalog_id&&!matches!(r.state,JobState::Completed|JobState::Cancelled)){continue;}
            let Some(effective_q)=resolve_track_quality(&track,q,batch,cx)else{continue;};
            let Some(identity)=authority(&track,effective_q,cx)else{continue;};
            let id=self.next_id;if id==u64::MAX{break;}self.next_id+=1;
            self.records.insert(0,Record{id,track,quality:effective_q,state:JobState::Queued,received:0,total:None,file:None,notice:None,resume:None});
            self.queued.insert(id,identity);added+=1;
        }
        if added>0{
            self.persist(cx);self.pump(cx);
            if added>1{
                let zh_msg=format!("已添加 {added} 首下载任务");
                let en_msg=format!("Added {added} download tasks");
                mixed_catalog::toast(cx,&zh_msg,&en_msg);
            }else{
                toast(cx,"已添加下载任务","Download task added");
            }
        }
        else{toast(cx,"没有新增可授权的下载任务","No new authorized download tasks");}
        cx.notify();
    }
    fn pump(&mut self,cx:&mut Context<Self>){
        let settings=cx.global::<SettingsGlobal>().model.read(cx).download.clone();
        while self.running.len()<settings.limit(){
            // Original view newest-first; dispatch oldest queued task first.
            let Some(index)=self.records.iter().rposition(|r|r.state==JobState::Queued&&!self.running.contains_key(&r.id))else{break;};
            let record=&mut self.records[index];
            let id=record.id;
            let Some(identity)=self.queued.remove(&id)else{record.state=JobState::Error;record.notice=Some(Notice::Denied);continue;};
            let Some(item)=mixed_catalog::to_catalog(&record.track)else{record.state=JobState::Error;record.notice=Some(Notice::Denied);continue;};
            let resume=self.partials.remove(&id).unwrap_or_default();
            // Never restore a partial under a different script/account
            // generation or an unrelated catalog identity.
            if record.resume.as_ref().is_some_and(|p|p.identity!=identity){
                resume.clear();if let Some(old)=record.resume.take(){old.discard();}
            }
            let restored=record.resume.as_ref().map(|p|p.snapshot.clone());
            let (tx,rx)=watch::channel(false);
            record.state=JobState::Resolving;record.notice=None;
            record.received=resume.received().max(restored.as_ref().map_or(0,ResumeSnapshot::received));
            record.total=restored.as_ref().and_then(ResumeSnapshot::total);
            self.running.insert(id,ActiveJob{cancel:tx,resume:resume.clone(),identity:identity.clone(),restored:restored.clone()});
            self.idle.send_replace(false);
            let quality=record.quality;let prefs=settings.clone();
            let (events,mut listener)=mpsc::unbounded_channel();
            let worker=meliora_core::RUNTIME.spawn(worker::start(identity,item,quality,prefs,rx,resume,restored,events));
            cx.spawn(async move|owner,cx|{
                while let Some(event)=listener.recv().await{
                    let terminal=matches!(event,worker::Event::Done(_,_));
                    let _=owner.update(cx,|this,cx|this.event(id,event,cx));
                    if terminal{let _=worker.await;return;}
                }
                let _=worker.await;
                let _=owner.update(cx,|this,cx|this.event(id,worker::Event::Done(Err(DownloadError::Network),None),cx));
            }).detach();
        }
        self.idle.send_replace(self.running.is_empty());
        self.persist(cx);self.refresh(cx);
    }
    fn event(&mut self,id:u64,event:worker::Event,cx:&mut Context<Self>){
        if !self.running.contains_key(&id){return;}
        match event{
            worker::Event::State(state)=>{
                if let Some(r)=self.records.iter_mut().find(|r|r.id==id){
                    if r.state.active(){r.state=state;self.persist(cx);}
                }self.refresh(cx);
            }
            worker::Event::Progress(p)=>{
                if let Some(r)=self.records.iter_mut().find(|r|r.id==id&&r.state.active()){
                    r.received=p.received;r.total=p.total;
                }self.refresh(cx);
            }
            worker::Event::Done(result,checkpoint)=>{
                let active=self.running.remove(&id).expect("active worker");
                if let Some(r)=self.records.iter_mut().find(|r|r.id==id){
                    match result{
                        Ok((file,notice))=>{
                            r.state=JobState::Completed;r.file=Some(file.clone());r.notice=notice;r.resume=None;
                            if let Some(stamp)=file.stamp.as_ref(){r.received=stamp.len;r.total=Some(stamp.len);}
                            self.queued.remove(&id);
                            // The download folder is never automatically added
                            // to the library. Existing configured folders may
                            // discover the newly completed audio normally.
                            if cx.global::<SettingsGlobal>().model.read(cx).scanning.paths.iter().any(|p|file.path.starts_with(p.as_std_path())){
                                cx.global::<meliora_library::scan::ScanInterface>().scan();
                            }
                        }
                        Err(error)=>{
                            if r.state==JobState::Cancelled{
                                active.resume.clear();r.received=0;r.total=None;
                                if let Some(old)=r.resume.take(){old.discard();}
                                if let Some(snapshot)=active.restored{meliora_core::RUNTIME.spawn_blocking(move||{let _=snapshot.discard();});}
                            }
                            else{
                                if !matches!(r.state,JobState::Paused|JobState::Queued){r.state=if error==DownloadError::Cancelled{JobState::Paused}else{JobState::Error};r.notice=Some(Notice::from_error(error));}
                                if error==DownloadError::Denied{active.resume.clear();if let Some(old)=r.resume.take(){old.discard();}}
                                else if let Some(snapshot)=checkpoint{r.resume=Some(StoredResume{identity:active.identity.clone(),snapshot});}
                                else if error!=DownloadError::Cancelled{r.resume=None;}
                                r.received=active.resume.received().max(r.resume.as_ref().map_or(0,|p|p.snapshot.received()));
                                r.total=r.resume.as_ref().and_then(|p|p.snapshot.total());
                                if r.received>0{self.partials.insert(id,active.resume);}
                            }
                        }
                    }
                }else{
                    active.resume.clear();
                    if let Some(snapshot)=active.restored{meliora_core::RUNTIME.spawn_blocking(move||{let _=snapshot.discard();});}
                }
                self.persist(cx);self.pump(cx);self.refresh(cx);
                #[cfg(windows)]
                if self.running.is_empty(){cx.defer(|cx|crate::tray::reconsider_hidden_interface(cx));}
            }
        }
    }
    fn pause(&mut self,id:u64,cancel:bool,cx:&mut Context<Self>){
        let Some(r)=self.records.iter_mut().find(|r|r.id==id)else{return;};
        if r.state==JobState::Completed||r.state==JobState::Finalizing{return;}
        if let Some(a)=self.running.get(&id){let _=a.cancel.send(true);}
        self.queued.remove(&id);
        if cancel{
            if let Some(p)=self.partials.remove(&id){p.clear();}
            if !self.running.contains_key(&id){if let Some(old)=r.resume.take(){old.discard();}}
            r.received=0;r.total=None;
        }
        r.state=if cancel{JobState::Cancelled}else{JobState::Paused};r.notice=None;
        self.persist(cx);self.pump(cx);self.refresh(cx);
    }
    fn resume(&mut self,id:u64,cx:&mut Context<Self>){
        let Some(r)=self.records.iter_mut().find(|r|r.id==id)else{return;};
        if !matches!(r.state,JobState::Paused|JobState::Error|JobState::Cancelled){return;}
        let Some(identity)=authority(&r.track,r.quality,cx)else{
            r.state=JobState::Error;r.notice=Some(Notice::Denied);self.persist(cx);self.refresh(cx);return;
        };
        self.queued.insert(id,identity);r.state=JobState::Queued;r.notice=None;self.persist(cx);self.pump(cx);
    }
    fn pause_all(&mut self,cx:&mut Context<Self>){
        if !self.history_loaded{return;}
        for record in &mut self.records{
            if record.state.stoppable(){
                if let Some(a)=self.running.get(&record.id){let _=a.cancel.send(true);}
                self.queued.remove(&record.id);record.state=JobState::Paused;record.notice=None;
            }
        }
        self.persist(cx);self.refresh(cx);
    }
    fn clear_records(&mut self,cx:&mut Context<Self>){
        if !self.history_loaded{return;}
        self.pause_all(cx);
        for (_,partial) in self.partials.drain(){partial.clear();}
        for record in self.records.drain(..){if !self.running.contains_key(&record.id){if let Some(old)=record.resume{old.discard();}}}
        self.queued.clear();
        // Existing completed files are untouched. Finalizers that already
        // committed their file may finish after the record is gone.
        self.persist(cx);self.refresh(cx);
    }
    fn action(&mut self,id:u64,cx:&mut Context<Self>){
        let Some(r)=self.records.iter().find(|r|r.id==id)else{return;};
        match r.state{
            JobState::Completed=>{if let Some(file)=&r.file{if file.valid(){crate::ui::util::reveal_path_for_file_manager(&file.path,cx);}}}
            JobState::Queued|JobState::Resolving|JobState::Downloading=>self.pause(id,false,cx),
            JobState::Finalizing=>{},
            _=>self.resume(id,cx),
        }
    }
    fn remove(&mut self,id:u64,cx:&mut Context<Self>){
        let Some(r)=self.records.iter().find(|r|r.id==id)else{return;};
        if r.state==JobState::Finalizing{return;}
        if r.state==JobState::Completed{
            if r.file.as_ref().is_some_and(CompletedFile::can_recycle){
                self.deleting=Some(id);self.focus_pending=true;cx.notify();
            }else{
                // Skipped or unverifiable file: remove only the record.
                self.records.retain(|r|r.id!=id);self.persist(cx);self.refresh(cx);
            }
        }else{self.pause(id,true,cx);}
    }
    fn recycle_confirmed(&mut self,cx:&mut Context<Self>){
        let Some(id)=self.deleting.take()else{return;};
        let Some(file)=self.records.iter().find(|r|r.id==id&&r.state==JobState::Completed).and_then(|r|r.file.clone())else{return;};
        cx.spawn(async move|owner,cx|{
            let result=meliora_core::RUNTIME.spawn_blocking(move||recycle_file(&file)).await.unwrap_or(false);
            let _=owner.update(cx,|this,cx|{
                if result{this.records.retain(|r|r.id!=id);this.persist(cx);}
                else{toast(cx,"文件已变化或无法移入回收站，已保留","File changed or cannot be recycled; retained");}
                this.refresh(cx);
            });
        }).detach();cx.notify();
    }
}
#[cfg(windows)]
fn recycle_file(file:&CompletedFile)->bool{
    if file.stamp.is_none()||file_stamp(&file.path)!=file.stamp{return false;}
    let Ok(_lease)=meliora_core::media::local_write_lease::try_writer(&file.path)else{return false;};
    if file_stamp(&file.path)!=file.stamp{return false;}
    use std::os::windows::ffi::OsStrExt;
    use windows::{core::PCWSTR,Win32::{System::Com::{CoInitializeEx,CoUninitialize,CoCreateInstance,COINIT_APARTMENTTHREADED,CLSCTX_INPROC_SERVER},
        UI::Shell::{FileOperation,IFileOperation,IShellItem,SHCreateItemFromParsingName,FOFX_RECYCLEONDELETE,FOF_ALLOWUNDO,FOF_NOERRORUI,FOF_SILENT}}};
    // Shell recycle operation only, never a permanent-delete fallback.
    unsafe{
        if CoInitializeEx(None,COINIT_APARTMENTTHREADED).is_err(){return false;}
        let ok=(||->windows::core::Result<bool>{
            let operation:IFileOperation=CoCreateInstance(&FileOperation,None,CLSCTX_INPROC_SERVER)?;
            operation.SetOperationFlags(FOFX_RECYCLEONDELETE|FOF_ALLOWUNDO|FOF_NOERRORUI|FOF_SILENT)?;
            let raw=file.path.to_string_lossy();
            let regular=raw.strip_prefix(r"\\?\").unwrap_or(&raw);
            if regular.starts_with("UNC\\")||regular.starts_with(r"\\")||regular.as_bytes().get(1)!=Some(&b':'){return Ok(false);}
            let path=std::ffi::OsStr::new(regular).encode_wide().chain(Some(0)).collect::<Vec<_>>();
            let item:IShellItem=SHCreateItemFromParsingName(PCWSTR(path.as_ptr()),None)?;
            operation.DeleteItem(&item,None)?;
            operation.PerformOperations()?;
            Ok(!operation.GetAnyOperationsAborted()?.as_bool()&&!file.path.exists())
        })().unwrap_or(false);
        CoUninitialize();ok
    }
}
#[cfg(not(windows))]
fn recycle_file(_file:&CompletedFile)->bool{false}

fn is_dark_surface(theme: &Theme) -> bool {
    let bg = theme.background_primary;
    if bg.alpha == 0.0 {
        0.2126 * theme.text.red + 0.7152 * theme.text.green + 0.0722 * theme.text.blue > 0.5
    } else {
        0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
    }
}

fn header_pill_button(
    id: &'static str,
    label: SharedString,
    enabled: bool,
    theme: &Theme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    use meliora_ui_core::glass::{self, Material};

    let dark = is_dark_surface(theme);
    let bg = glass::pill_tint(dark, false);
    let border = if enabled {
        glass::rim_border(dark)
    } else {
        glass::rim_border(dark).opacity(0.45)
    };
    let text = if enabled {
        theme.text
    } else {
        theme.text_disabled
    };
    let hover_bg = glass::pill_hover_tint(dark, false);
    let hover_border = if dark {
        rgba(0xffffff_5c)
    } else {
        rgba(0xffffff_c0)
    };
    let active_bg = glass::pill_tint(dark, true);

    let mut pill = div()
        .id(id)
        .h(px(30.0))
        .px(px(12.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(15.0))
        .backdrop_filter(Material::GlassPill.filters())
        .shadow(vec![glass::pill_shadow(dark)])
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_size(px(11.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(text)
        .whitespace_nowrap()
        .child(label);

    if enabled {
        pill = pill
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg).border_color(hover_border))
            .active(move |s| s.bg(active_bg))
            .on_click(on_click);
    } else {
        pill = pill.opacity(0.45).cursor_default();
    }

    pill
}

fn compact_icon_button(
    id: impl Into<gpui::ElementId>,
    glyph: &'static str,
    label: &'static str,
    size: f32,
    icon_size: f32,
    radius: f32,
    enabled: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let hover_bg = theme.nav_button_hover;
    let active_bg = theme.nav_button_active;
    let glyph_color = theme.text_secondary;
    div()
        .id(id)
        .size(px(size))
        .rounded(px(radius))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .tooltip(build_tooltip(label))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .active(move |s| s.bg(active_bg))
        })
        .when(!enabled, |d| d.opacity(0.35).cursor_default())
        .child(icon(glyph).size(px(icon_size)).text_color(glyph_color))
}

fn render_row(record: Record, host: gpui::WeakEntity<DownloadHost>, cx: &App) -> AnyElement {
    let z = zh(cx);
    let theme = meliora_ui_core::canvas_background::glass_theme(cx).clone();
    let id = record.id;
    let mut status = record.state.label(z).to_owned();
    if record.received > 0 {
        status.push_str(&format!(" · {:.1} MB", record.received as f64 / 1048576.));
    }
    if let Some(notice) = record.notice {
        status.push_str(" · ");
        status.push_str(notice.label(z));
    }
    let progress = record
        .total
        .filter(|t| *t > 0)
        .map_or(0., |t| (record.received as f32 / t as f32).clamp(0., 1.));
    let show_progress = !matches!(record.state, JobState::Completed | JobState::Cancelled);
    let glyph = if record.state == JobState::Completed {
        FOLDER
    } else if record.state.stoppable() {
        PAUSE
    } else {
        PLAY
    };
    let label = if record.state == JobState::Completed {
        l(z, "打开文件位置", "Show in folder")
    } else if record.state.stoppable() {
        l(z, "暂停", "Pause")
    } else {
        l(z, "继续", "Resume")
    };
    let enabled = record.state != JobState::Finalizing;
    let a = host.clone();
    let b = host;
    let row_hover_bg = theme.queue_item_hover;
    let row_active_bg = theme.queue_item_active;
    let cover = record
        .track
        .artwork
        .as_deref()
        .map(|url| {
            crate::ui::search::online_catalog::render_catalog_cover(
                &format!("download-cover-{id}"),
                url,
                40.,
                7.,
                96,
            )
        })
        .unwrap_or_else(|| {
            div()
                .size(px(40.))
                .rounded(px(7.))
                .bg(theme.album_art_background)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    icon(LISTENFREE_MUSIC)
                        .size(px(16.))
                        .text_color(theme.text_disabled),
                )
                .into_any_element()
        });
    div()
        .h(px(70.))
        .py(px(2.))
        .w_full()
        .child(
            div()
                .id(("download-row", id))
                .h(px(66.))
                .w_full()
                .rounded(px(10.))
                .hover(move |s| s.bg(row_hover_bg))
                .active(move |s| s.bg(row_active_bg))
                .flex()
                .items_center()
                .px(px(10.))
                .gap(px(10.))
                .child(cover)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .truncate()
                                .child(record.track.title),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(theme.text_secondary)
                                .truncate()
                                .child(status),
                        )
                        .when(show_progress, |col| {
                            col.child(
                                div()
                                    .w_full()
                                    .h(px(2.5))
                                    .mt(px(2.))
                                    .rounded_full()
                                    .bg(theme.border_color)
                                    .child(
                                        div()
                                            .h_full()
                                            .w(gpui::relative(progress))
                                            .rounded_full()
                                            .bg(theme.text_link),
                                    ),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .child(
                            compact_icon_button(
                                ("download-action", id),
                                glyph,
                                label,
                                28.,
                                16.,
                                8.,
                                enabled,
                                &theme,
                            )
                            .when(enabled, |d| {
                                d.on_click(move |_, _, cx| {
                                    let _ = a.update(cx, |this, cx| this.action(id, cx));
                                })
                            }),
                        )
                        .child(
                            compact_icon_button(
                                ("download-remove", id),
                                CROSS,
                                l(z, "移除", "Remove"),
                                28.,
                                15.,
                                8.,
                                enabled,
                                &theme,
                            )
                            .when(enabled, |d| {
                                d.on_click(move |_, _, cx| {
                                    let _ = b.update(cx, |this, cx| this.remove(id, cx));
                                })
                            }),
                        ),
                ),
        )
        .into_any_element()
}

impl Render for DownloadHost{
    fn render(&mut self,window:&mut Window,cx:&mut Context<Self>)->impl IntoElement{
        let z=zh(cx);let reduced=crate::ui::util::reduced_motion_enabled(cx);
        let duration = Duration::from_millis(if crate::ui::util::bright_motion_style(cx) {
            180
        } else {
            340
        });
        let (phase,moving)=self.motion.sample(self.drawer_open,Instant::now(),reduced,duration);
        if moving{window.request_animation_frame();}
        let visible=phase>0.001||moving||self.drawer_open;
        if self.focus_pending&&(visible||self.picker.is_some()||self.deleting.is_some()){
            self.focus_pending=false;self.focus.focus(window,cx);
        }
        let mut root=div().id("listenfree-downloads-root");
        if visible||self.picker.is_some()||self.deleting.is_some(){
            root=root.absolute().inset_0().track_focus(&self.focus).on_action(cx.listener(|this,_:&crate::ui::library::EscapeBack,_,cx|{
                if this.picker.is_some(){this.dismiss_picker(cx);}else if this.deleting.take().is_some(){cx.notify();}else{this.close_drawer(cx);}cx.stop_propagation();
            })).on_key_down(cx.listener(|this,ev:&gpui::KeyDownEvent,_,cx|{
                if ev.keystroke.key=="escape"{if this.picker.is_some(){this.dismiss_picker(cx);}else if this.deleting.take().is_some(){cx.notify();}else{this.close_drawer(cx);}cx.stop_propagation();}
            }));
        }
        if visible{
            cx.global::<ModalActive>().mark(window.window_handle().window_id());
            let width=390f32.min(window.viewport_size().width.as_f32());
            let dark=meliora_ui_core::canvas_background::is_dark_theme(cx);
            let theme=meliora_ui_core::canvas_background::glass_theme(cx).clone();
            let drawer_bg=if dark{rgba(0x14_19_21_c8)}else{rgba(0xf8_fa_fc_d8)};
            let count=self.records.len();
            let has_stoppable=self.history_loaded&&self.records.iter().any(|r|r.state.stoppable());
            let has_records=self.history_loaded&&count>0;
            let count_text:SharedString=if z{format!("{count} 项").into()}else if count==1{"1 item".into()}else{format!("{count} items").into()};
            let weak=cx.weak_entity();
            let list=uniform_list("downloadTaskList",count,move|range,_,cx|{
                let Some(host)=weak.upgrade()else{return Vec::<AnyElement>::new();};
                let rows=range.filter_map(|i|host.read(cx).records.get(i).cloned()).collect::<Vec<_>>();
                rows.into_iter().map(|r|render_row(r,weak.clone(),cx)).collect()
            }).track_scroll(&self.scroll).size_full();
            root=root
                .child(div().id("download-mask").absolute().top(px(58.)).left_0().right_0().bottom_0().occlude()
                    .bg(rgba(0x00000048)).opacity(phase)
                    .on_scroll_wheel(|_,_,cx|cx.stop_propagation())
                    .on_click(cx.listener(|this,_,_,cx|this.close_drawer(cx))))
                .child(div().id("downloadPanel").absolute().top(px(58.)).bottom_0().right(px(-width*(1.-phase))).w(px(width))
                    .rounded_tl(px(20.)).rounded_bl(px(20.)).overflow_hidden()
                    .border_1().border_color(meliora_ui_core::glass::rim_border(dark))
                    .opacity(0.82+0.18*phase).occlude()
                    .backdrop_filter(crate::ui::controls::island_glass_filters())
                    .bg(drawer_bg).text_color(theme.text)
                    .flex().flex_col()
                    .child(div().w_full().flex_shrink_0().px(px(20.)).pt(px(14.)).pb(px(12.)).flex().flex_col().gap(px(10.))
                        .child(div().w_full().flex().items_center().justify_between().gap(px(8.))
                            .child(div().flex().items_baseline().min_w(px(0.)).overflow_hidden()
                                .child(div().flex_shrink_0().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).whitespace_nowrap().child(l(z,"下载管理","Downloads")))
                                .child(div().ml(px(9.)).flex_shrink_0().text_size(px(12.)).text_color(theme.text_secondary).whitespace_nowrap().child(count_text)))
                            .child(compact_icon_button("download-panel-close",CROSS,l(z,"关闭","Close"),28.,16.,14.,true,&theme)
                                .on_click(cx.listener(|this,_,_,cx|this.close_drawer(cx)))))
                        .child(div().w_full().flex().items_center().justify_between().gap(px(8.))
                            .child(div().flex_1().min_w(px(0.)).text_size(px(11.)).text_color(theme.text_secondary).truncate().child(l(z,"按添加时间 · 清空保留文件","By added time · clear keeps files")))
                            .child(div().flex().items_center().gap(px(7.)).flex_shrink_0()
                                .child(header_pill_button("download-pause-all",l(z,"全部暂停","Pause all").into(),has_stoppable,&theme,cx.listener(|this,_,_,cx|{cx.stop_propagation();this.pause_all(cx);})))
                                .child(header_pill_button("download-clear-records",l(z,"清空记录","Clear").into(),has_records,&theme,cx.listener(|this,_,_,cx|{cx.stop_propagation();this.clear_records(cx);}))))))
                    .child(div().flex_shrink_0().mx(px(20.)).h(px(1.)).bg(theme.border_color))
                    .child(div().flex_1().min_h(px(0.)).px(px(12.)).pt(px(8.)).pb(px(10.)).relative()
                        .when(count==0,|d|d.flex().items_center().justify_center().child(div().text_size(px(13.)).text_color(theme.text_secondary).child(if self.history_loaded{l(z,"暂无下载任务","No download tasks")}else{l(z,"正在读取下载记录…","Loading download history…")})))
                        .when(count>0,|d|d.child(list))));
        }
        if let Some(picker)=self.picker.as_ref(){
            use meliora_ui_core::glass;
            let weak=cx.weak_entity();let options=picker.specs.clone();let batch_count=picker.tracks.len();
            let sheet_theme=cx.global::<Theme>().clone();
            let dark=is_dark_surface(&sheet_theme);
            let divider=if dark{rgba(0xffffff_1a)}else{rgba(0x000000_12)};
            let group_bg=if dark{rgba(0xffffff_0c)}else{rgba(0x000000_06)};
            let group_border=if dark{rgba(0xffffff_1c)}else{rgba(0x000000_12)};
            let badge_bg=if dark{rgba(0xffffff_18)}else{rgba(0x000000_0c)};
            let pill_bg=glass::pill_tint(dark,false);
            let pill_hover=glass::pill_hover_tint(dark,false);
            let pill_active=glass::pill_tint(dark,true);
            let pill_border=glass::rim_border(dark);
            let picker_title:SharedString=if batch_count>1{
                if z{format!("批量下载（{batch_count} 首）").into()}else{format!("Batch download ({batch_count} tracks)").into()}
            }else{
                l(z,"选择下载规格","Choose download quality").into()
            };
            let picker_subtitle:SharedString=if options.is_empty(){
                l(z,"当前音源未提供这些歌曲的可用下载规格。请在设置中选择支持对应平台的音源。","No declared download quality for these tracks. Select a supported source in Settings.").into()
            }else if batch_count>1{
                l(z,"为选中的歌曲统一选择目标音质；不支持该音质的曲目将自动匹配最高可用音质。","Choose target quality for selected tracks; unsupported tracks fall back to their highest available quality.").into()
            }else{
                l(z,"按当前音源声明的能力提供选项，具体歌曲以解析结果为准。","Options follow the current source declaration; the resolved track must match.").into()
            };
            root=root.child(modal().on_exit(move|_,cx|{let _=weak.update(cx,|this,cx|this.dismiss_picker(cx));})
                .child(div().id("downloadSpecificationDialog").w(px(400.)).max_w_full().flex().flex_col()
                    .child(div().px(px(22.)).pt(px(20.)).pb(px(14.)).flex().flex_col().gap(px(6.))
                        .child(div().flex().items_center().justify_between().gap(px(10.))
                            .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_color(sheet_theme.text).child(picker_title))
                            .child(div().id("download-picker-close").size(px(26.)).rounded_full().flex().items_center().justify_center().cursor_pointer()
                                .bg(pill_bg).border_1().border_color(pill_border)
                                .hover(move|s|s.bg(pill_hover)).active(move|s|s.bg(pill_active))
                                .on_click(cx.listener(|this,_,_,cx|this.dismiss_picker(cx)))
                                .child(icon(CROSS).size(px(12.)).text_color(sheet_theme.text_secondary))))
                        .child(div().text_size(px(12.)).line_height(px(17.)).text_color(sheet_theme.text_secondary).child(picker_subtitle)))
                    .when(!options.is_empty(),|sheet|{
                        sheet.child(div().px(px(18.)).pb(px(16.))
                            .child(div().w_full().rounded(px(14.)).p(px(6.)).bg(group_bg).border_1().border_color(group_border).flex().flex_col().gap(px(4.))
                                .children(options.into_iter().map(|q|
                                    div().id(("download-quality",q as usize)).w_full().h(px(38.)).px(px(14.)).rounded(px(10.))
                                        .flex().items_center().justify_between().gap(px(10.)).cursor_pointer()
                                        .bg(pill_bg).border_1().border_color(pill_border.opacity(0.65))
                                        .hover(move|s|s.bg(pill_hover).border_color(pill_border))
                                        .active(move|s|s.bg(pill_active))
                                        .on_click(cx.listener(move|this,_,_,cx|this.add(q,cx)))
                                        .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(sheet_theme.text).child(q.label(z)))
                                        .child(div().px(px(7.)).py(px(2.)).rounded_full().bg(badge_bg)
                                            .text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(sheet_theme.text_secondary).child(q.badge()))
                                ))))
                    })
                    .child(div().px(px(22.)).py(px(14.)).border_t_1().border_color(divider).flex().items_center().justify_end()
                        .child(div().id("download-picker-cancel").h(px(32.)).px(px(18.)).rounded_full()
                            .flex().items_center().justify_center().cursor_pointer()
                            .bg(pill_bg).border_1().border_color(pill_border).shadow(vec![glass::pill_shadow(dark)])
                            .hover(move|s|s.bg(pill_hover)).active(move|s|s.bg(pill_active))
                            .text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(sheet_theme.text)
                            .on_click(cx.listener(|this,_,_,cx|this.dismiss_picker(cx)))
                            .child(l(z,"取消","Cancel"))))));
        }
        if self.deleting.is_some(){
            use meliora_ui_core::glass;
            let weak=cx.weak_entity();
            let sheet_theme=cx.global::<Theme>().clone();
            let dark=is_dark_surface(&sheet_theme);
            let divider=if dark{rgba(0xffffff_1a)}else{rgba(0x000000_12)};
            let pill_bg=glass::pill_tint(dark,false);
            let pill_hover=glass::pill_hover_tint(dark,false);
            let pill_active=glass::pill_tint(dark,true);
            let pill_border=glass::rim_border(dark);
            let danger_bg=sheet_theme.button_danger.opacity(if dark{0.84}else{0.92});
            let danger_hover=sheet_theme.button_danger_hover.opacity(if dark{0.92}else{0.98});
            let danger_active=sheet_theme.button_danger_active;
            let danger_border=if dark{rgba(0xffffff_44)}else{rgba(0xffffff_96)};
            root=root.child(modal().on_exit(move|_,cx|{let _=weak.update(cx,|this,cx|{this.deleting=None;cx.notify();});})
                .child(div().id("download-delete-confirm").w(px(390.)).max_w_full().flex().flex_col()
                    .child(div().px(px(22.)).pt(px(20.)).pb(px(18.)).flex().flex_col().gap(px(8.))
                        .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_color(sheet_theme.text).child(l(z,"删除下载文件","Delete downloaded file")))
                        .child(div().text_size(px(12.5)).line_height(px(18.)).text_color(sheet_theme.text_secondary).child(l(z,"将此音频移入回收站，并移除下载记录。","Move this audio to the recycle bin and remove its record."))))
                    .child(div().px(px(22.)).py(px(14.)).border_t_1().border_color(divider).flex().items_center().justify_end().gap(px(10.))
                        .child(div().id("delete-download-cancel").h(px(32.)).px(px(16.)).rounded_full()
                            .flex().items_center().justify_center().cursor_pointer()
                            .bg(pill_bg).border_1().border_color(pill_border).shadow(vec![glass::pill_shadow(dark)])
                            .hover(move|s|s.bg(pill_hover)).active(move|s|s.bg(pill_active))
                            .text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(sheet_theme.text)
                            .on_click(cx.listener(|this,_,_,cx|{this.deleting=None;cx.notify();}))
                            .child(l(z,"取消","Cancel")))
                        .child(div().id("delete-download-confirm").h(px(32.)).px(px(18.)).rounded_full()
                            .flex().items_center().justify_center().cursor_pointer()
                            .bg(danger_bg).border_1().border_color(danger_border).shadow(vec![glass::pill_shadow(dark)])
                            .hover(move|s|s.bg(danger_hover)).active(move|s|s.bg(danger_active))
                            .text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(sheet_theme.button_danger_text)
                            .on_click(cx.listener(|this,_,_,cx|this.recycle_confirmed(cx)))
                            .child(l(z,"删除","Delete"))))));
        }
        root
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn song()->OnlineTrackRef{OnlineTrackRef{source_fields:None,provider:"kw".into(),catalog_id:"123".into(),title:"Synthetic".into(),artist:"Fixture".into(),album:"Test".into(),album_id:None,duration_ms:None,artwork:None}}
    #[test]fn history_recovers_paused_identity_without_transient_transport(){
        let dir=meliora_test_support::TestDir::new("download-history");let p=dir.join("downloads.json");
        let record=Record{id:1,track:song(),quality:DownloadQuality::Flac,state:JobState::Downloading,received:120,total:Some(200),file:None,notice:None,resume:None};
        write_history(&p,&[record]).unwrap();let reopened=read_history(&p).unwrap();
        assert_eq!(reopened[0].state,JobState::Paused);assert_eq!(reopened[0].received,0);
        let text=fs::read_to_string(p).unwrap();assert!(!text.contains("https://")&&!text.contains("cookie")&&!text.contains("token"));
    }
    #[test]fn stale_history_writer_does_not_restore_cleared_records(){
        let dir=meliora_test_support::TestDir::new("download-history-revision");let p=dir.join("downloads.json");
        let record=Record{id:1,track:song(),quality:DownloadQuality::Flac,state:JobState::Paused,received:0,total:None,file:None,notice:None,resume:None};
        let mut writer=HistoryWriter{path:p.clone(),revision:0,last:None};
        writer.write(1,&[record.clone()]).unwrap();writer.write(3,&[]).unwrap();writer.write(2,&[record]).unwrap();
        assert!(read_history(&p).unwrap().is_empty());
    }
    #[test]fn motion_out_cubic_reverses_and_reduced_is_immediate(){
        let now=Instant::now();let mut m=DrawerMotion::new();let d=Duration::from_millis(240);
        assert!(m.sample(true,now,false,d).1);
        let mid=m.sample(true,now+d/2,false,d).0;assert!((mid-0.875).abs()<0.001);
        assert_eq!(m.sample(false,now+d/2,false,d).0,mid);
        assert_eq!(m.sample(false,now+d*2,false,d),(0.,false));
        assert_eq!(m.sample(true,now+d*2,true,d),(1.,false));
    }
}
