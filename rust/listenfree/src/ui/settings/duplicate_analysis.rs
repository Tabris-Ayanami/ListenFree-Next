//! Original DuplicateService::analyzeFiles and AlertDialog from
//! ListenFree-desktop@09e69cfe. Read-only exact-content analysis; this phase
//! deliberately does not perform an index merge or recycle user files.
use gpui::{App,AppContext,Context,Entity,Render,Window,IntoElement,InteractiveElement,
    ParentElement,Styled,FontWeight,div,px,prelude::FluentBuilder};
use meliora_core::sync::RecoveredRwLock;
use meliora_library::{Pool,scan::{ScanEvent,ScanInterface}};
use meliora_settings::SettingsGlobal;
use sha2::{Digest,Sha256};
use std::{collections::{BTreeMap,HashMap,HashSet},fs::{self,File,OpenOptions},
    io::{self,Read},path::{Path,PathBuf},sync::{Arc,atomic::{AtomicBool,Ordering}}};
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
fn scanning(event:&ScanEvent)->bool{
    matches!(event,ScanEvent::Cleaning|ScanEvent::ScanProgress{..}|ScanEvent::WaitingForMissingFolderDecision{..})
}

pub(super) struct DuplicateAnalysis{
    open:bool,busy:bool,cancel:Arc<AtomicBool>,report:Entity<LyricsTextArea>,groups:usize,focus_pending:bool,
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
                                Ok(report)=>{this.groups=report.groups.len();report.text(z)}
                                Err(Error::Cancelled)=>if z{"分析已取消。"}else{"Analysis cancelled."}.to_owned(),
                                Err(Error::Database)=>if z{"无法读取资料库。"}else{"Could not read the music library."}.to_owned(),
                            }};
                        this.report.update(cx,|report,cx|report.set_value(text,cx));cx.notify();
                    });
                }).detach();
            }
            Self{open:true,busy:!active,cancel,report,groups:0,focus_pending:true}
        })
    }
    pub(super) fn is_open(&self)->bool{self.open}
    fn dismiss(&mut self,cx:&mut Context<Self>){self.cancel.store(true,Ordering::Release);self.open=false;cx.notify();}
}
fn chinese(cx:&App)->bool{let s=cx.global::<SettingsGlobal>().model.read(cx);s.interface.language.is_empty()||s.interface.language.starts_with("zh")}
fn l(z:bool,a:&'static str,b:&'static str)->&'static str{if z{a}else{b}}
impl Render for DuplicateAnalysis{
    fn render(&mut self,window:&mut Window,cx:&mut Context<Self>)->impl IntoElement{
        if !self.open{return div().into_any_element();}
        let z=chinese(cx);let p=SettingsShellPalette::for_theme(is_dark_theme(cx.global::<Theme>()));
        self.report.update(cx,|report,_|report.set_style_colors(p.canvas_selected_rgba,Some(palette::IntoColor::into_color(gpui::rgb(p.canvas_text_rgb)))));
        if self.focus_pending{self.focus_pending=false;self.report.read(cx).focus_handle().focus(window,cx);}
        let weak=cx.weak_entity();
        let report_height=(window.viewport_size().height.as_f32()-245.).clamp(80.,200.);
        modal().on_exit(move|_,cx|{let _=weak.update(cx,|this,cx|this.dismiss(cx));})
            .child(div().id("duplicateAnalysisDialog").w(px(460.)).max_w_full().p(px(24.)).flex().flex_col().gap(px(12.))
                .child(div().text_center().text_size(px(21.)).font_weight(FontWeight::SEMIBOLD).child(l(z,"重复歌曲分析","Duplicate track analysis")))
                .child(div().text_center().text_size(px(12.)).child(if self.busy{l(z,"正在处理，请稍候…","Processing, please wait…")}else{l(z,"完整内容一致的文件才会列入结果。此次检查不会更改索引或磁盘文件。","Only byte-identical files are listed. This analysis does not modify the index or files.")}))
                .when(!self.busy&&self.groups>0,|d|d.child(div().text_size(px(11.)).text_color(gpui::rgb(p.canvas_secondary_rgb))
                    .child(l(z,"仅合并索引 / 移入回收站并合并：待完成歌单与队列原子重定向后接入。","Merge index / recycle and merge: pending atomic playlist and queue reference redirection."))))
                .child(div().w_full().h(px(report_height)).border_1().rounded(px(9.)).border_color(gpui::rgba(p.divider_rgba)).p(px(8.)).text_size(px(12.)).child(self.report.clone()))
                .child(div().flex().justify_center().gap(px(10.))
                    .child(button().style(ButtonStyle::Regular).intent(ButtonIntent::Secondary).id("duplicate-cancel").child(l(z,"取消","Cancel"))
                        .on_click(cx.listener(|this,_,_,cx|this.dismiss(cx))))
                    .child(button().style(ButtonStyle::Regular).id("duplicate-complete")
                        .child(if self.busy{if self.cancel.load(Ordering::Acquire){l(z,"正在取消…","Cancelling…")}else{l(z,"取消处理","Cancel processing")}}else{l(z,"完成","Done")})
                        .on_click(cx.listener(|this,_,_,cx|{if this.busy{this.cancel.store(true,Ordering::Release);cx.notify();}else{this.dismiss(cx);}})))))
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
