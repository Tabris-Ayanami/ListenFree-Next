//! Original DuplicateService::analyzeFiles and AlertDialog from
//! ListenFree-desktop@09e69cfe. Analysis is read-only. An explicit original
//! merge confirmation verifies every pair again, commits durable catalog/queue
//! redirection, and only then attempts the selected Recycle Bin operation.
use gpui::{App,AppContext,ColorExt,Context,Entity,Render,Window,IntoElement,InteractiveElement,
    ParentElement,Styled,FontWeight,StatefulInteractiveElement,div,px,prelude::FluentBuilder};
use meliora_core::sync::RecoveredRwLock;
use meliora_library::{Pool,scan::{ScanEvent,ScanInterface,duplicates::{MergePair,MergeResult,verify_pair,merge_index}}};
use meliora_core::duplicate_identity::LocalRedirect;
use meliora_playback::{interface::PlaybackInterface,events::PlaybackCommand,core_control::CoreRequest};
use meliora_settings::SettingsGlobal;
use sha2::{Digest,Sha256};
use std::{collections::{BTreeMap,HashMap,HashSet},fs::{self,File,OpenOptions},
    io::{self,Read},path::{Path,PathBuf},sync::{Arc,atomic::{AtomicBool,Ordering}},time::Duration};
use crate::ui::{components::{button::{button,ButtonStyle,ButtonIntent},modal::modal},library::track_editor::LyricsTextArea,models::Models,theme::Theme};
use super::{listenfree_shell::is_dark_theme,listenfree_shell_layout::SettingsShellPalette};

#[derive(Clone,Debug)]
struct Track {id:i64,path:PathBuf,references:usize}
#[derive(Clone,Debug,PartialEq,Eq)]
struct Signature{size:u64,modified:std::time::SystemTime,identity:(u64,u64)}
#[derive(Clone,Debug)]
struct Candidate{track:Track,path:PathBuf,signature:Signature}
#[derive(Debug)]
struct Group{keeper:Candidate,duplicates:Vec<Candidate>,hash:[u8;32]}
#[derive(Debug,Default)]
struct Report{groups:Vec<Group>,skipped:Vec<PathBuf>}
#[derive(Debug)]
enum Error{Cancelled,Database}
fn ordinary(m:&fs::Metadata)->bool{
    if !m.is_file()||m.file_type().is_symlink(){return false;}
    #[cfg(windows)]{
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes()&0x400!=0{return false;}
    }true
}
fn open_regular(path:&Path)->io::Result<File>{
    let before=fs::symlink_metadata(path)?;
    if !ordinary(&before){return Err(io::Error::other("not a regular audio file"));}
    let mut options=OpenOptions::new();options.read(true);
    #[cfg(windows)]{use std::os::windows::fs::OpenOptionsExt;options.custom_flags(0x00200000);}
    #[cfg(target_os="linux")]{use std::os::unix::fs::OpenOptionsExt;options.custom_flags(0x20000);}
    #[cfg(target_os="macos")]{use std::os::unix::fs::OpenOptionsExt;options.custom_flags(0x100);}
    let f=options.open(path)?;
    let meta=f.metadata()?;
    if !ordinary(&meta)||meta.len()!=before.len(){return Err(io::Error::other("file changed"));}
    #[cfg(unix)]{use std::os::unix::fs::MetadataExt;if before.dev()!=meta.dev()||before.ino()!=meta.ino(){return Err(io::Error::other("file replaced"));}}
    Ok(f)
}
fn signature(f:&File)->io::Result<Signature>{
    let m=f.metadata()?;
    if !ordinary(&m){return Err(io::Error::other("unsafe file"));}
    #[cfg(windows)]
    let identity={
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::{Foundation::HANDLE,Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION,GetFileInformationByHandle}};
        let mut info=BY_HANDLE_FILE_INFORMATION::default();
        unsafe{GetFileInformationByHandle(HANDLE(f.as_raw_handle()),&mut info)}.map_err(|_|io::Error::other("file identity unavailable"))?;
        (info.dwVolumeSerialNumber as u64,(info.nFileIndexHigh as u64)<<32|info.nFileIndexLow as u64)
    };
    #[cfg(unix)]
    let identity={use std::os::unix::fs::MetadataExt;(m.dev(),m.ino())};
    #[cfg(not(any(windows,unix)))]
    let identity=(0,0);
    Ok(Signature{size:m.len(),modified:m.modified()?,identity})
}
fn check_cancel(cancel:&AtomicBool)->Result<(),Error>{
    if cancel.load(Ordering::Acquire){Err(Error::Cancelled)}else{Ok(())}
}
fn digest(candidate:&Candidate,cancel:&AtomicBool,buffer:&mut[u8])->Result<Option<[u8;32]>,Error>{
    check_cancel(cancel)?;
    let Ok(mut file)=open_regular(&candidate.path)else{return Ok(None);};
    if signature(&file).ok().as_ref()!=Some(&candidate.signature){return Ok(None);}
    let mut hash=Sha256::new();let mut size=0u64;
    loop {
        check_cancel(cancel)?;
        let Ok(n)=file.read(buffer)else{return Ok(None);};
        if n==0{break;}
        size=size.saturating_add(n as u64);
        if size>candidate.signature.size{return Ok(None);}
        hash.update(&buffer[..n]);
    }
    if size!=candidate.signature.size||signature(&file).ok().as_ref()!=Some(&candidate.signature)
        || open_regular(&candidate.path).and_then(|f|signature(&f)).ok().as_ref()!=Some(&candidate.signature){
        return Ok(None);
    }
    Ok(Some(hash.finalize().into()))
}
fn analyze(tracks:Vec<Track>,queue:Vec<PathBuf>,cancel:&AtomicBool)->Result<Report,Error>{
    let mut sizes:BTreeMap<u64,Vec<Candidate>>=BTreeMap::new();
    let mut report=Report::default();
    let mut canonical_paths=HashSet::new();
    let mut queue_paths:HashMap<PathBuf,usize>=HashMap::new();
    for path in queue{
        check_cancel(cancel)?;
        // Queue DB IDs are only hints; compare actual local file paths to
        // avoid counting a stale identifier after a scanner update.
        if path.is_absolute()&&!meliora_core::media::is_http_path(&path)&&let Ok(path)=path.canonicalize(){*queue_paths.entry(path).or_default()+=1;}
    }
    for mut track in tracks {
        check_cancel(cancel)?;
        if !track.path.is_absolute(){continue;}
        let Ok(file)=open_regular(&track.path)else{report.skipped.push(track.path);continue;};
        let Ok(path)=track.path.canonicalize()else{report.skipped.push(track.path);continue;};
        let Ok(signature)=signature(&file)else{report.skipped.push(track.path);continue;};
        if open_regular(&path).and_then(|f| self_signature(&f)).ok().as_ref()!=Some(&signature){report.skipped.push(track.path);continue;}
        // Keep distinct hard-linked names in the duplicate report, but do
        // not count two aliases of the very same canonical path as two files.
        if !canonical_paths.insert(path.clone()){continue;}
        track.references+=queue_paths.get(&path).copied().unwrap_or_default();
        sizes.entry(signature.size).or_default().push(Candidate{track,path,signature});
    }
    let mut buffer=vec![0u8;1024*1024]; // reused; never retain full song bytes
    for (_,candidates) in sizes{
        if candidates.len()<2{continue;}
        let mut hashes:BTreeMap<[u8;32],Vec<Candidate>>=BTreeMap::new();
        for candidate in candidates{
            if let Some(hash)=digest(&candidate,cancel,&mut buffer)?{hashes.entry(hash).or_default().push(candidate);}
            else{report.skipped.push(candidate.path);}
        }
        for (hash,mut items) in hashes{
            if items.len()<2{continue;}
            // Same deterministic keeper rule as the Qt implementation:
            // shortest canonical UTF-16 path, then case-sensitive lexical.
            items.sort_by(|a,b|{
                let x=a.path.to_string_lossy();let y=b.path.to_string_lossy();
                x.encode_utf16().count().cmp(&y.encode_utf16().count()).then_with(||x.cmp(&y))
            });
            let keeper=items.remove(0);
            report.groups.push(Group{keeper,duplicates:items,hash});
        }
    }
    check_cancel(cancel)?;Ok(report)
}
// Avoid shadowing the signature() helper with the candidate variable.
fn self_signature(file:&File)->io::Result<Signature>{signature(file)}
async fn load_and_analyze(pool:sqlx::SqlitePool,queue:Vec<PathBuf>,cancel:Arc<AtomicBool>,maintenance:tokio::sync::OwnedMutexGuard<()>)->Result<Report,Error>{
    let rows=sqlx::query_as::<_,(i64,String,i64)>(
        "SELECT t.id, t.location, COALESCE(p.references_count,0) FROM track t LEFT JOIN (SELECT track_id,COUNT(*) AS references_count FROM playlist_item GROUP BY track_id) p ON p.track_id=t.id ORDER BY t.location"
    ).fetch_all(&pool).await.map_err(|_|Error::Database)?;
    let tracks=rows.into_iter().map(|(id,path,references)|Track{id,path:path.into(),references:references.max(0) as usize}).collect();
    // Keep exclusive ownership in the blocking task itself, even if the
    // dialog closes or the async wrapper is dropped before hashing finishes.
    tokio::task::spawn_blocking(move||{
        let _maintenance=maintenance;
        analyze(tracks,queue,&cancel)
    }).await.map_err(|_|Error::Database)?
}
impl Report{
    fn counts(&self)->(usize,u64,usize){
        self.groups.iter().flat_map(|g|g.duplicates.iter()).fold((0,0u64,0usize),|(n,b,r),c|(n+1,b.saturating_add(c.signature.size),r.saturating_add(c.track.references)))
    }
    fn text(&self,zh:bool)->String{
        use std::fmt::Write;
        let (count,bytes,references)=self.counts();
        let mut out=if zh{format!("发现 {} 组、{} 个重复文件，重复内容共 {:.2} MiB。\n当前队列与歌单中受影响的引用：{}\n\n",self.groups.len(),count,bytes as f64/1048576.,references)}
            else{format!("{} groups, {} duplicate files, {:.2} MiB of duplicate content.\nAffected queue and playlist references: {}\n\n",self.groups.len(),count,bytes as f64/1048576.,references)};
        // Keep report text bounded for huge libraries. Counts are for the
        // entire actual analysis, not merely the displayed path preview.
        let mut truncated=false;
        for group in &self.groups{
            if out.len()>512*1024{truncated=true;break;}
            let _=writeln!(out,"{}{}",if zh{"保留："}else{"Keep: "},group.keeper.path.display());
            let _=writeln!(out,"SHA-256: {}",group.hash.iter().map(|b|format!("{b:02x}")).collect::<String>());
            for duplicate in &group.duplicates{
                if out.len()>512*1024{truncated=true;break;}
                let _=writeln!(out,"{}{}",if zh{"重复："}else{"Duplicate: "},duplicate.path.display());
            }
        }
        if !self.skipped.is_empty(){
            let _=writeln!(out,"\n{} {}",if zh{"无法读取或已变化，跳过："}else{"Skipped unreadable or changed files:"},self.skipped.len());
            for path in self.skipped.iter().take(100){
                if out.len()>512*1024{truncated=true;break;}let _=writeln!(out,"{}",path.display());
            }
            if self.skipped.len()>100{truncated=true;}
        }
        if truncated{out.push_str(if zh{"\n详细路径预览已截断，汇总仍包含全部结果。"}else{"\nDetailed path preview is truncated; totals still include all results."});}
        out
    }
}
fn merge_pair_for(group:&Group,duplicate:&Candidate)->Option<MergePair>{
    use meliora_library::scan::duplicates::signature_string;
    let signature=|c:&Candidate|signature_string(c.signature.size,c.signature.modified,c.signature.identity);
    Some(MergePair{source_id:duplicate.track.id,source_path:camino::Utf8PathBuf::from_path_buf(duplicate.track.path.clone()).ok()?,
        keeper_id:group.keeper.track.id,keeper_path:camino::Utf8PathBuf::from_path_buf(group.keeper.track.path.clone()).ok()?,
        expected_hash:group.hash,source_signature:signature(duplicate),keeper_signature:signature(&group.keeper)})
}
enum Reconcile{
    Local(tokio::sync::mpsc::UnboundedSender<PlaybackCommand>),
    Remote(meliora_playback::core_ipc::CoreDuplicateReconcileRequest),
}
impl Reconcile{
    async fn execute(self,redirects:Vec<LocalRedirect>)->bool{
        match self{
            Self::Remote(remote)=>{
                let ids=redirects.iter().map(|r|r.source_id).collect();
                meliora_core::RUNTIME.spawn_blocking(move||remote.with_source_ids(ids).execute().is_ok()).await.unwrap_or(false)
            }
            Self::Local(sender)=>{
                meliora_core::RUNTIME.spawn_blocking(move||{
                    let(request,rx)=CoreRequest::new(None,None,Some(PlaybackCommand::ReconcileLocalDuplicates(redirects)));
                    sender.send(PlaybackCommand::CoreRequest(request)).is_ok()&&rx.recv_timeout(Duration::from_secs(10)).is_ok_and(|reply|reply.accepted)
                }).await.unwrap_or(false)
            }
        }
    }
}
#[derive(Default)]
struct MergedReport{merged:usize,recycled:usize,playlists:Vec<i64>,errors:Vec<String>,cancelled:bool,reconciled:bool,recycle:bool}
impl MergedReport{
    fn text(&self,z:bool)->String{
        use std::fmt::Write;
        let mut s=if z{format!("已合并 {} 个索引。",self.merged)}else{format!("Merged {} index entries.",self.merged)};
        if self.recycle{let _=writeln!(s," {}",if z{format!("已移入回收站 {} 个文件；其余文件保留。",self.recycled)}else{format!("Recycled {} files; remaining files retained.",self.recycled)});}
        else{let _=writeln!(s," {}",l(z,"所有原文件保留。","All original files retained."));}
        if self.merged>0&&!self.reconciled{let _=writeln!(s,"{}",l(z,"队列尚未确认更新；所有待回收文件均保留，重新启动后可恢复引用。","Queue reconciliation was not confirmed; files retained, references recover on restart."));}
        if self.cancelled{let _=writeln!(s,"{}",l(z,"已取消，已完成的处理保留。","Cancelled; completed operations retained."));}
        for err in self.errors.iter().take(100){let _=writeln!(s,"{err}");}
        if self.errors.len()>100{let _=writeln!(s,"... {}",self.errors.len());}
        s
    }
}
async fn merge_report(pool:sqlx::SqlitePool,report:Report,recycle:bool,cancel:Arc<AtomicBool>,_permit:tokio::sync::OwnedMutexGuard<()>,reconcile:Reconcile)->MergedReport{
    let mut result=MergedReport{recycle,..Default::default()};let mut completed:Vec<(MergePair,MergeResult)>=Vec::new();
    'groups:for group in &report.groups{
        for source in &group.duplicates{
            if cancel.load(Ordering::Acquire){break 'groups;}
            let Some(pair)=merge_pair_for(group,source)else{result.errors.push(format!("Invalid local path: {}",source.path.display()));continue;};
            let path=pair.source_path.clone();let attempt=pair.clone();let flag=cancel.clone();
            let verified=meliora_core::RUNTIME.spawn_blocking(move||verify_pair(attempt,&flag)).await;
            let proof=match verified{
                Ok(Ok(proof))=>proof,
                _=>{result.errors.push(format!("File changed, unreadable or cancelled: {path}"));continue;}
            };
            match merge_index(&pool,proof,&cancel).await{
                Ok(merged)=>{result.merged+=1;result.playlists.extend_from_slice(&merged.playlists);completed.push((pair,merged));}
                Err(error)=>result.errors.push(format!("Index merge skipped: {path} ({error})")),
            }
        }
    }
    // Do not leave already committed catalog references behind even if the
    // user cancels the remaining pairs. The core reads durable redirects
    // itself on its authenticated bound profile.
    if !completed.is_empty(){
        let filter=meliora_core::duplicate_identity::RedirectFilter::from_ids(completed.iter().map(|(_,m)|m.redirect.source_id).collect());
        if let Ok(current)=meliora_library::scan::duplicates::redirects_filtered(&pool,Some(filter)).await{
            if current.len()==completed.len(){result.reconciled=reconcile.execute(current).await;}
        }
    }
    if recycle&&result.reconciled{
        for (pair,_)in completed{
            if cancel.load(Ordering::Acquire){break;}
            let path=pair.source_path.clone();let flag=cancel.clone();
            let removed=meliora_core::RUNTIME.spawn_blocking(move||recycle_verified(pair,&flag)).await.unwrap_or(false);
            if removed{result.recycled+=1;}else{result.errors.push(format!("Recycle not completed; file retained: {path}"));}
        }
    }
    result.cancelled=cancel.load(Ordering::Acquire);
    result.playlists.sort_unstable();result.playlists.dedup();result
}
#[cfg(windows)]
fn recycle_verified(pair:MergePair,cancel:&AtomicBool)->bool{
    if cancel.load(Ordering::Acquire){return false;}
    let path=pair.source_path.as_std_path().to_owned();
    // Both decoder and independent predecoder share this cross-process
    // lease. Never bypass a busy file: retain its alias and report failure.
    let Ok(_lease)=meliora_core::media::local_write_lease::try_writer(&path)else{return false;};
    let Ok(proof)=verify_pair(pair.clone(),cancel)else{return false;};
    drop(proof); // deny-delete proof handles must close before Shell operation
    if cancel.load(Ordering::Acquire){return false;}
    let expected=pair.source_signature;
    if meliora_core::duplicate_identity::open_regular(&path).and_then(|f|meliora_core::duplicate_identity::file_signature(&f)).ok().as_ref()!=Some(&expected){return false;}
    use std::os::windows::ffi::OsStrExt;
    use windows::{core::PCWSTR,Win32::{System::Com::{CoCreateInstance,CoInitializeEx,CoUninitialize,CLSCTX_INPROC_SERVER,COINIT_APARTMENTTHREADED},
        UI::Shell::{FileOperation,IFileOperation,IShellItem,SHCreateItemFromParsingName,FOFX_RECYCLEONDELETE,FOF_ALLOWUNDO,FOF_NOERRORUI,FOF_SILENT}}};
    // Existing download manager's Recycle Bin-only contract. Never call
    // remove_file, permanent delete, or recycle a network/UNC path.
    unsafe{
        if CoInitializeEx(None,COINIT_APARTMENTTHREADED).is_err(){return false;}
        let ok=(||->windows::core::Result<bool>{
            let operation:IFileOperation=CoCreateInstance(&FileOperation,None,CLSCTX_INPROC_SERVER)?;
            operation.SetOperationFlags(FOFX_RECYCLEONDELETE|FOF_ALLOWUNDO|FOF_NOERRORUI|FOF_SILENT)?;
            let raw=path.to_string_lossy();let regular=raw.strip_prefix(r"\\?\").unwrap_or(&raw);
            if regular.starts_with("UNC\\")||regular.starts_with(r"\\")||regular.as_bytes().get(1)!=Some(&b':'){return Ok(false);}
            let wide=std::ffi::OsStr::new(regular).encode_wide().chain(Some(0)).collect::<Vec<_>>();
            let item:IShellItem=SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()),None)?;
            operation.DeleteItem(&item,None)?;operation.PerformOperations()?;
            Ok(!operation.GetAnyOperationsAborted()?.as_bool()&&!path.exists())
        })().unwrap_or(false);
        CoUninitialize();ok
    }
}
#[cfg(not(windows))]
fn recycle_verified(_pair:MergePair,_cancel:&AtomicBool)->bool{false}

fn scanning(event:&ScanEvent)->bool{
    matches!(event,ScanEvent::Cleaning|ScanEvent::ScanProgress{..}|ScanEvent::WaitingForMissingFolderDecision{..})
}

pub(super) struct DuplicateAnalysis{
    open:bool,busy:bool,cancel:Arc<AtomicBool>,report:Entity<LyricsTextArea>,groups:usize,focus_pending:bool,analysis:Option<Report>,recycle:bool,merging:bool,
}
impl Drop for DuplicateAnalysis{fn drop(&mut self){self.cancel.store(true,Ordering::Release);}}
impl DuplicateAnalysis{
    pub(super) fn new(cx:&mut App)->Entity<Self>{
        let z=chinese(cx);let scan=cx.global::<Models>().scan_state.clone();
        let permit=if scanning(scan.read(cx)){None}else{cx.global::<ScanInterface>().try_begin_maintenance()};
        let active=permit.is_none();let pool=cx.global::<Pool>().0.clone();
        let queue={
            let q=cx.global::<Models>().queue.read(cx);
            let data=q.data.read_recovered();
            data.iter().map(|item|item.get_path().clone()).collect::<Vec<_>>()
        };
        let cancel=Arc::new(AtomicBool::new(false));
        let initial=if active{if z{"请先结束资料库扫描，再检查重复文件。"}else{"Finish the library scan before checking duplicates."}}
            else{if z{"正在按大小和完整哈希分析…"}else{"Analyzing file sizes and full hashes…"}};
        let focus=cx.focus_handle();
        let report=LyricsTextArea::new(cx,focus,initial.to_owned(),true,false,16.);
        cx.new(|cx|{
            cx.observe(&scan,|this:&mut Self,scan,cx|{
                if this.busy&&scanning(scan.read(cx)){
                    this.cancel.store(true,Ordering::Release);cx.notify();
                }
            }).detach();
            if let Some(permit)=permit{
                let flag=cancel.clone();
                cx.spawn(async move|owner,cx|{
                    let result=meliora_core::RUNTIME.spawn(load_and_analyze(pool,queue,flag.clone(),permit)).await.unwrap_or(Err(Error::Database));
                    let _=owner.update(cx,|this,cx|{
                        this.busy=false;
                        let z=chinese(cx);
                        let text=if flag.load(Ordering::Acquire){if z{"分析已取消。"}else{"Analysis cancelled."}.to_owned()}
                            else{match result{
                                Ok(report)=>{this.groups=report.groups.len();let text=report.text(z);this.analysis=Some(report);text}
                                Err(Error::Cancelled)=>if z{"分析已取消。"}else{"Analysis cancelled."}.to_owned(),
                                Err(Error::Database)=>if z{"无法读取资料库。"}else{"Could not read the music library."}.to_owned(),
                            }};
                        this.report.update(cx,|report,cx|report.set_value(text,cx));cx.notify();
                    });
                }).detach();
            }
            Self{open:true,busy:!active,cancel,report,groups:0,focus_pending:true,analysis:None,recycle:false,merging:false}
        })
    }
    fn begin_merge(&mut self,cx:&mut Context<Self>){
        if self.busy||self.groups==0{return;}
        let Some(analysis)=self.analysis.take()else{return;};
        let z=chinese(cx);
        let permit=cx.global::<ScanInterface>().try_begin_maintenance();
        let Some(permit)=permit else{
            self.analysis=Some(analysis);self.report.update(cx,|report,cx|report.set_value(l(z,"请先结束资料库扫描，再合并。","Finish the library scan before merging.").into(),cx));cx.notify();return;
        };
        let pool=cx.global::<Pool>().0.clone();
        let playback=cx.global::<PlaybackInterface>();
        let reconcile=match playback.remote_duplicate_reconcile_request(Vec::new()){
            Ok(Some(remote))=>Reconcile::Remote(remote),
            Ok(None)=>Reconcile::Local(playback.get_sender()),
            Err(_)=>{self.analysis=Some(analysis);self.report.update(cx,|report,cx|report.set_value(l(z,"请先连接或重新启动独立播放核心，暂未合并。","Connect or restart the independent playback core; nothing merged.").into(),cx));cx.notify();return;}
        };
        self.cancel=Arc::new(AtomicBool::new(false));let cancel=self.cancel.clone();
        let recycle=self.recycle&&cfg!(windows);
        self.busy=true;self.merging=true;
        self.report.update(cx,|report,cx|report.set_value(l(z,"正在验证并合并重复文件…","Verifying and merging duplicate files…").into(),cx));cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=meliora_core::RUNTIME.spawn(merge_report(pool,analysis,recycle,cancel,permit,reconcile)).await;
            if let Ok(result)=result{
                // Publish even if the user closes the modal during the work.
                if result.merged>0 {let _=cx.update(|cx|cx.global::<ScanInterface>().publish_index_merge(result.playlists.clone()));}
                let _=owner.update(cx,|this,cx|{
                    this.busy=false;this.merging=false;this.groups=0;
                    let text=result.text(chinese(cx));this.report.update(cx,|report,cx|report.set_value(text,cx));cx.notify();
                });
            }else{
                let _=owner.update(cx,|this,cx|{
                    this.busy=false;this.merging=false;this.groups=0;
                    this.report.update(cx,|report,cx|report.set_value("合并操作未完成；请重新检查资料库。 / Merge did not finish; check the library again.".into(),cx));cx.notify();
                });
            }
        }).detach();
    }
    pub(super) fn is_open(&self)->bool{self.open}
    fn dismiss(&mut self,cx:&mut Context<Self>){self.cancel.store(true,Ordering::Release);self.open=false;cx.notify();}
}
fn chinese(cx:&App)->bool{let s=cx.global::<SettingsGlobal>().model.read(cx);s.interface.language.is_empty()||s.interface.language.starts_with("zh")}
fn l(z:bool,a:&'static str,b:&'static str)->&'static str{if z{a}else{b}}
impl Render for DuplicateAnalysis{
    fn render(&mut self,window:&mut Window,cx:&mut Context<Self>)->impl IntoElement{
        if !self.open{return div().into_any_element();}
        let z=chinese(cx);let theme=meliora_ui_core::canvas_background::accent_theme(cx).clone();let dark=is_dark_theme(&theme);let p=SettingsShellPalette::for_theme(dark);
        self.report.update(cx,|report,_|report.set_style_colors(p.canvas_selected_rgba,Some(palette::IntoColor::into_color(gpui::rgb(p.canvas_text_rgb)))));
        if self.focus_pending{self.focus_pending=false;self.report.read(cx).focus_handle().focus(window,cx);}
        let weak=cx.weak_entity();
        let options=!self.busy&&self.groups>0;
        let report_height=(window.viewport_size().height.as_f32()-if options{332.}else{245.}).clamp(80.,200.);
        modal().alert().on_exit(move|_,cx|{let _=weak.update(cx,|this,cx|this.dismiss(cx));})
            .child(div().id("duplicateAnalysisDialog").w(px(460.)).max_w_full().p(px(24.)).flex().flex_col().gap(px(12.))
                .child(div().w_full().flex().justify_center().child(meliora_ui_core::components::alert::badge(crate::ui::components::icons::DISC,meliora_ui_core::components::alert::blue(dark),dark,44.0)))
                .child(div().text_center().text_size(px(19.)).font_weight(FontWeight::SEMIBOLD).child(l(z,"重复歌曲分析","Duplicate track analysis")))
                .child(div().text_center().text_size(px(13.)).line_height(px(19.0)).text_color(theme.text_secondary).child(if self.busy{l(z,"正在处理，请稍候…","Processing, please wait…")}else{l(z,"完整内容一致的文件才会列入结果。删除操作将重复文件移入回收站。","Only byte-identical files are listed. Deletion moves duplicates to the Recycle Bin.")}))
                .when(options,|d|d.child(div().flex().flex_col().gap(px(8.)).children([false,true].into_iter().map(|recycle|{
                    let selected=self.recycle==recycle;let enabled=!recycle||cfg!(windows);let accent=meliora_ui_core::components::alert::blue(dark);
                    div().id(if recycle{"duplicate-recycle-option"}else{"duplicate-index-option"}).w_full().h(px(42.)).rounded(px(14.)).border_1()
                        .border_color(if selected{accent.opacity(0.85)}else{if dark{gpui::rgba(0xffffff_1e)}else{gpui::rgba(0x1c2630_14)}})
                        .bg(if selected{accent.opacity(if dark{0.20}else{0.14})}else{if dark{gpui::rgba(0xffffff_0e)}else{gpui::rgba(0xffffff_66)}})
                        .flex().items_center().gap(px(10.)).px(px(12.)).text_size(px(12.))
                        .font_weight(if selected{FontWeight::SEMIBOLD}else{FontWeight::MEDIUM})
                        .text_color(gpui::rgb(if enabled{p.canvas_text_rgb}else{p.canvas_secondary_rgb}))
                        .child(div().size(px(18.)).rounded_full().border(px(1.5)).border_color(if selected{accent}else{gpui::rgb(0xaab3b9)})
                            .flex().items_center().justify_center().when(selected,|d|d.child(div().size(px(9.)).rounded_full().bg(accent))))
                        .child(if recycle{l(z,"移入回收站并合并","Move to Recycle Bin and merge")}else{l(z,"仅合并索引，保留文件","Merge index only; keep files")})
                        .when(enabled,|d|d.cursor_pointer().hover(move|d|d.bg(if dark{gpui::rgba(0xffffff_18)}else{gpui::rgba(0xffffff_92)})).on_click(cx.listener(move|this,_,_,cx|{this.recycle=recycle;cx.notify();})))
                }))))
                .child(div().w_full().h(px(report_height)).border_1().rounded(px(14.)).border_color(if dark{gpui::rgba(0xffffff_1a)}else{gpui::rgba(0x1c2630_14)}).bg(if dark{gpui::rgba(0x10161e_54)}else{gpui::rgba(0xffffff_68)}).p(px(10.)).text_size(px(12.)).child(self.report.clone()))
                .child(div().flex().justify_center().gap(px(10.))
                    .child(meliora_ui_core::components::alert::button_style(div().id("duplicate-cancel").flex_1(),dark,meliora_ui_core::components::alert::ButtonTone::Neutral,false).cursor_pointer().child(l(z,"取消","Cancel"))
                        .on_click(cx.listener(|this,_,_,cx|this.dismiss(cx))))
                    .child(meliora_ui_core::components::alert::button_style(div().id("duplicate-complete").flex_1(),dark,if options&&self.recycle {meliora_ui_core::components::alert::ButtonTone::Danger}else{meliora_ui_core::components::alert::ButtonTone::Primary},false).cursor_pointer()
                        .child(if self.busy{if self.cancel.load(Ordering::Acquire){l(z,"正在取消…","Cancelling…")}else{l(z,"取消处理","Cancel processing")}}else if options{l(z,"合并","Merge")}else{l(z,"完成","Done")})
                        .on_click(cx.listener(|this,_,_,cx|{if this.busy{this.cancel.store(true,Ordering::Release);cx.notify();}else if this.groups>0{this.begin_merge(cx);}else{this.dismiss(cx);}})))))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn full_hash_finds_equal_files_not_same_size_and_is_read_only(){
        let dir=meliora_test_support::TestDir::new("duplicate-analysis");
        let keeper=dir.join("a.wav");let duplicate=dir.join("longer-copy.wav");let different=dir.join("different.wav");
        fs::write(&keeper,b"synthetic audio bytes").unwrap();fs::write(&duplicate,b"synthetic audio bytes").unwrap();
        fs::write(&different,b"different audio data!").unwrap();
        assert_eq!(fs::metadata(&keeper).unwrap().len(),fs::metadata(&different).unwrap().len());
        let rows=vec![Track{id:1,path:keeper.clone(),references:2},Track{id:2,path:duplicate.clone(),references:3},Track{id:3,path:different.clone(),references:5}];
        let report=analyze(rows,vec![duplicate.clone(),duplicate.clone()],&AtomicBool::new(false)).unwrap();
        assert_eq!(report.groups.len(),1);assert_eq!(report.groups[0].keeper.track.id,1);
        assert_eq!(report.counts(),(1,b"synthetic audio bytes".len() as u64,5));assert_eq!(fs::read(&duplicate).unwrap(),b"synthetic audio bytes");
        assert_eq!(fs::read(&different).unwrap(),b"different audio data!");
    }
    #[tokio::test]
    async fn sqlite_snapshot_counts_real_playlist_refs_without_mutation(){
        let dir=meliora_test_support::TestDir::new("duplicate-analysis-sqlite");
        let a=dir.join("a.wav");let b=dir.join("copy.wav");
        fs::write(&a,b"synthetic exact bytes").unwrap();fs::write(&b,b"synthetic exact bytes").unwrap();
        let pool=sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::query("CREATE TABLE track(id INTEGER PRIMARY KEY, location TEXT NOT NULL);").execute(&pool).await.unwrap();
        sqlx::query("CREATE TABLE playlist_item(id INTEGER PRIMARY KEY, track_id INTEGER NOT NULL);").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO track VALUES(1,?),(2,?)").bind(a.to_string_lossy().as_ref()).bind(b.to_string_lossy().as_ref()).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO playlist_item VALUES(1,2),(2,2),(3,1)").execute(&pool).await.unwrap();
        let gate=Arc::new(tokio::sync::Mutex::new(()));
        let report=load_and_analyze(pool.clone(),vec![b.clone()],Arc::new(AtomicBool::new(false)),gate.clone().lock_owned().await).await.unwrap();
        assert!(gate.try_lock().is_ok());
        assert_eq!(report.groups.len(),1);assert_eq!(report.counts().2,3);
        let count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM playlist_item").fetch_one(&pool).await.unwrap();
        assert_eq!(count,3);assert!(a.exists()&&b.exists());
    }
    #[test]
    fn cancelled_analysis_never_returns_partial_groups(){
        let report=analyze(vec![],vec![],&AtomicBool::new(true));
        assert!(matches!(report,Err(Error::Cancelled)));
    }
}
