//! Product worker: exact authorized resolve -> bounded audio stream ->
//! optional metadata staging -> atomic publication. All IO is off the GPUI
//! thread. Only stable catalog data and safe result states cross the channel.
use super::{CompletedFile, DownloadQuality, JobState, Notice};
use meliora_core::{
    media::authorized_download::{self as transport, AudioFormat, DownloadError, DownloadResult,
        DownloadProgress, ExistingPolicy, ResumeSlot, ResumeSnapshot},
    online_sources::{OnlineIdentity, media_access, catalog_search::{CatalogItem, fetch_catalog_cover},
        lx_resolver::LxLyrics, bilibili_playback::BiliQuality},
};
use meliora_settings::download::{DownloadSettings, ExistingFilePolicy, LyricEncoding};
use tokio::sync::{mpsc, watch, Semaphore, SemaphorePermit};

// LX host permits are deliberately scarce (two child sessions). When playback
// is embedded, even six downloads must not consume both slots and delay the
// current/next song. In independent-core mode the core has its own gate. This
// serializes only short resolving / optional lyric requests, not file IO.
static DOWNLOAD_RESOLVER: Semaphore = Semaphore::const_new(1);

pub(super) enum Event {
    State(JobState),
    Progress(DownloadProgress),
    Done(Result<(CompletedFile,Option<Notice>),DownloadError>,Option<ResumeSnapshot>),
}
async fn cancelled(cancel:&mut watch::Receiver<bool>){
    loop {
        if *cancel.borrow_and_update(){return;}
        if cancel.changed().await.is_err(){return;}
    }
}
async fn source_slot<'a>(gate:&'a Semaphore, cancel:&mut watch::Receiver<bool>)->Result<SemaphorePermit<'a>,DownloadError>{
    active(cancel)?;
    // The source host's request deadline begins only after this queue.
    // Cancellation must not wait for another resolver to finish.
    tokio::select!{
        biased;
        _=cancelled(cancel)=>Err(DownloadError::Cancelled),
        permit=gate.acquire()=>permit.map_err(|_|DownloadError::Denied),
    }
}
fn active(cancel:&watch::Receiver<bool>)->Result<(),DownloadError>{
    if *cancel.borrow(){Err(DownloadError::Cancelled)}else{Ok(())}
}
fn policy(v:ExistingFilePolicy)->ExistingPolicy{
    match v {ExistingFilePolicy::Skip=>ExistingPolicy::Skip,ExistingFilePolicy::AutoRename=>ExistingPolicy::AutoRename,ExistingFilePolicy::Overwrite=>ExistingPolicy::Overwrite}
}

/// The original LRC is flattened at centisecond precision while embedded
/// AWLRC preserves real word tuples and independent secondary tracks. No
/// guessed timing, fabricated translation, or rewritten source lyrics.
fn lyric_texts(data:&LxLyrics,settings:&DownloadSettings)->(String,String){
    use base64::{Engine,engine::general_purpose::STANDARD};
    use std::fmt::Write;
    let Some(lines)=crate::ui::lyrics::lrc::parse_authorized_lyrics(data)else{return (String::new(),String::new());};
    let mut side=String::new();let mut plain=String::new();let mut words=String::new();
    let mut translated=String::new();let mut romanized=String::new();
    for line in lines{
        let ms=line.time_ms;
        let stamp=format!("[{:02}:{:02}.{:02}]",ms/60000,ms/1000%60,ms%1000/10);
        let precise=format!("[{:02}:{:02}.{:03}]",ms/60000,ms/1000%60,ms%1000);
        if settings.lyric_original{
            let _=writeln!(side,"{stamp}{}",line.text);
            let _=writeln!(plain,"{precise}{}",line.text);
        }
        if settings.lyric_translation&&let Some(text)=line.translation.as_ref().filter(|t|!t.is_empty()){
            let _=writeln!(side,"{stamp}{text}");let _=writeln!(translated,"{precise}{text}");
        }
        if settings.lyric_romanization&&let Some(text)=line.romanization.as_ref().filter(|t|!t.is_empty()){
            let _=writeln!(side,"{stamp}{text}");let _=writeln!(romanized,"{precise}{text}");
        }
        if settings.lyric_word_timing&&!line.words.is_empty(){
            // The parser accepts line-relative tuples. Preserve exact time
            // and duration only when all supplied words can round-trip.
            if line.words.iter().all(|w|w.time_ms>=ms&&!w.text.contains('<')&&!w.text.contains('\n')){
                words.push_str(&precise);
                for word in line.words{
                    let _=write!(words,"<{},{}>{}",word.time_ms-ms,word.duration_ms,word.text);
                }
                words.push('\n');
            }
        }
    }
    let embedded=if words.is_empty(){side.clone()}else{
        format!("[awlrc:awlrc:{},lrc:{},tlrc:{},rlrc:{}]\n{}",STANDARD.encode(words),STANDARD.encode(plain),STANDARD.encode(translated),STANDARD.encode(romanized),side)
    };
    (side,embedded)
}

async fn run(
    identity:OnlineIdentity,item:CatalogItem,quality:DownloadQuality,prefs:DownloadSettings,
    mut cancel:watch::Receiver<bool>,resume:ResumeSlot,restored:Option<ResumeSnapshot>,tx:&mpsc::UnboundedSender<Event>,
)->Result<(CompletedFile,Option<Notice>),DownloadError>{
    active(&cancel)?;
    let folder=prefs.effective_folder().ok_or(DownloadError::File)?;
    let stem=prefs.file_name_template.stem(&item.title,&item.artist);
    // Do not request a provider's media URL at all when the user chose Skip
    // and a file of the exact selected audio format already exists.
    let expected=match quality{
        DownloadQuality::Flac=>Some(AudioFormat::Flac),
        DownloadQuality::Auto=>None,
        _=>Some(AudioFormat::Mp3),
    };
    if prefs.existing_file_policy==ExistingFilePolicy::Skip
        && let Some(format)=expected{
        let check_folder=folder.clone();let check_stem=stem.clone();
        let existing=tokio::task::spawn_blocking(move||transport::existing_download(&check_folder,&check_stem,format)).await.ok().flatten();
        active(&cancel)?;
        if let Some(path)=existing{
            resume.clear();
            if let Some(snapshot)=restored.as_ref().cloned(){tokio::task::spawn_blocking(move||{let _=snapshot.discard();}).await.ok();}
            return Ok((CompletedFile::from_result(DownloadResult::Skipped(path))?,Some(Notice::Skipped)));
        }
    }
    let store=meliora_core::source_store::profile_store();
    let permit=source_slot(&DOWNLOAD_RESOLVER,&mut cancel).await?;
    let resolve=async {
        match &identity{
            OnlineIdentity::AuthorizedLx(key)=>{
                if let Some(q)=quality.lx_value(){
                    key.resolve_download_with_alternate(&store,&item,q,prefs.try_alternate_source).await.ok().map(|m|m.into_transport())
                }else{None}
            }
            OnlineIdentity::AuthorizedBili(key) if quality==DownloadQuality::Auto=>{
                let access=media_access(&OnlineIdentity::AuthorizedBili(key.clone()));
                if let meliora_core::media::http_source::MediaAccess::Bilibili{broker}=&access{
                    broker.resolve(BiliQuality::Lossless).await.map(|url|(url,access.clone()))
                }else{None}
            }
            _=>None,
        }
    };
    let (url,access)=tokio::select!{
        biased;
        _=cancelled(&mut cancel)=>return Err(DownloadError::Cancelled),
        result=resolve=>result.ok_or(DownloadError::Denied)?,
    };
    drop(permit); // HTTP streaming is independently concurrent.
    run_resolved(identity,item,quality,prefs,folder,stem,url,access,cancel,resume,restored,tx).await
}
#[allow(clippy::too_many_arguments)]
async fn run_resolved(
    identity:OnlineIdentity,item:CatalogItem,quality:DownloadQuality,prefs:DownloadSettings,
    folder:std::path::PathBuf,stem:String,url:std::path::PathBuf,access:meliora_core::media::http_source::MediaAccess,
    mut cancel:watch::Receiver<bool>,resume:ResumeSlot,restored:Option<ResumeSnapshot>,tx:&mpsc::UnboundedSender<Event>,
)->Result<(CompletedFile,Option<Notice>),DownloadError>{
    let store=meliora_core::source_store::profile_store();
    active(&cancel)?;
    if let Some(snapshot)=restored&&resume.received()==0{
        let slot=resume.clone();let folder=folder.clone();let grant=access.clone();
        tokio::task::spawn_blocking(move||{
            if !slot.restore(&snapshot,&folder,&grant){let _=snapshot.discard();}
        }).await.map_err(|_|DownloadError::File)?;
    }
    active(&cancel)?;
    let _=tx.send(Event::State(JobState::Downloading));
    let mut media=transport::fetch_resumable(url,access.clone(),folder,cancel.clone(),|p|{let _=tx.send(Event::Progress(p));},&resume).await?;
    active(&cancel)?;
    if quality==DownloadQuality::Flac&&media.format()!=AudioFormat::Flac {
        return Err(DownloadError::InvalidAudio); // Never label a lossy file lossless.
    }
    let _=tx.send(Event::State(JobState::Finalizing));
    // A default Skip must not tag, fetch lyrics, or overwrite an existing song.
    if prefs.existing_file_policy==ExistingFilePolicy::Skip&&media.existing_regular(&stem){
        let result=media.commit(&stem,ExistingPolicy::Skip,&cancel)?;
        return Ok((CompletedFile::from_result(result)?,Some(Notice::Skipped)));
    }
    let wants_lyrics=(prefs.external_lyrics||prefs.embed_lyrics)&&(prefs.lyric_original||prefs.lyric_translation||prefs.lyric_romanization||prefs.lyric_word_timing);
    let mut lyric_cancel=cancel.clone();
    let lyrics=async {
        if !wants_lyrics{return None;}
        let OnlineIdentity::AuthorizedLx(key)=&identity else{return None;};
        let _permit=source_slot(&DOWNLOAD_RESOLVER,&mut lyric_cancel).await.ok()?;
        let resolved=key.resolve_lyrics(&store,&item).await.ok()?;
        resolved.is_current(key).then_some(resolved.lyrics)
    };
    let cover=async {
        if !prefs.embed_artwork||!access.is_authorized(){return None;}
        let url=item.artwork.as_deref()?;
        fetch_catalog_cover(url).await.ok().flatten()
    };
    // Both optional metadata requests share the same explicit download action.
    let (lyrics,cover)=tokio::select!{
        biased;
        _=cancelled(&mut cancel)=>return Err(DownloadError::Cancelled),
        result=async{tokio::join!(lyrics,cover)}=>result,
    };
    if !access.is_authorized(){return Err(DownloadError::Denied);}
    active(&cancel)?;
    let (side,embedded)=lyrics.as_ref().map(|l|lyric_texts(l,&prefs)).unwrap_or_default();
    let mut warning=if wants_lyrics&&side.is_empty()&&embedded.is_empty(){Some(Notice::LyricsUnavailable)}else{None};
    let cancel_copy=cancel.clone();let access_copy=access.clone();
    tokio::task::spawn_blocking(move||{
        if !media.authorized(){return Err(DownloadError::Denied);}
        active(&cancel_copy)?;
        let tags=media.try_embed(&item.title,prefs.embed_artist.then_some(item.artist.as_str()),
            prefs.embed_album.then_some(item.album.as_str()),(prefs.embed_lyrics&&!embedded.is_empty()).then_some(embedded.as_str()),cover.as_deref(),&cancel_copy);
        if let Err(error)=tags{
            if matches!(error,DownloadError::Denied|DownloadError::Cancelled){return Err(error);}
            warning=Some(Notice::TagsUnavailable);
        }
        let result=media.commit(&stem,policy(prefs.existing_file_policy),&cancel_copy)?;
        if let DownloadResult::Saved(path)=&result
            && prefs.external_lyrics&&!side.is_empty()
            && access_copy.is_authorized()&&!(*cancel_copy.borrow())
            && transport::write_lyric_sidecar(path,&side,prefs.lyric_encoding==LyricEncoding::Gbk,prefs.existing_file_policy==ExistingFilePolicy::Overwrite).is_err(){
            warning=Some(Notice::SidecarUnavailable);
        }
        if matches!(result,DownloadResult::Skipped(_)){warning=Some(Notice::Skipped);}
        Ok((CompletedFile::from_result(result)?,warning))
    }).await.map_err(|_|DownloadError::File)?
}
pub(super) async fn start(
    identity:OnlineIdentity,item:CatalogItem,quality:DownloadQuality,prefs:DownloadSettings,
    cancel:watch::Receiver<bool>,resume:ResumeSlot,restored:Option<ResumeSnapshot>,tx:mpsc::UnboundedSender<Event>,
){
    let result=run(identity,item,quality,prefs,cancel,resume.clone(),restored,&tx).await;
    let snapshot=if matches!(result,Err(DownloadError::Cancelled|DownloadError::Network))&&resume.received()>0{
        tokio::task::spawn_blocking(move||resume.snapshot()).await.ok().flatten()
    }else{None};
    let _=tx.send(Event::Done(result,snapshot));
}

#[cfg(test)]
mod tests{
    use super::*;
    #[tokio::test]
    async fn resolver_wait_is_limited_and_cancellable_without_holding_stream_slots(){
        let gate=Semaphore::new(1);
        let (_tx,mut first)=watch::channel(false);
        let held=source_slot(&gate,&mut first).await.unwrap();
        assert_eq!(gate.available_permits(),0);
        let (cancel_tx,mut cancel_rx)=watch::channel(false);
        let cancel_task=tokio::spawn(async move{tokio::time::sleep(std::time::Duration::from_millis(5)).await;cancel_tx.send(true).unwrap();});
        assert!(matches!(source_slot(&gate,&mut cancel_rx).await,Err(DownloadError::Cancelled)));
        cancel_task.await.unwrap();assert_eq!(gate.available_permits(),0);
        drop(held);assert_eq!(gate.available_permits(),1);
        let (_tx,mut next)=watch::channel(false);
        let permit=source_slot(&gate,&mut next).await.unwrap();drop(permit);
        assert_eq!(gate.available_permits(),1);
    }
    #[cfg(feature="listenfree_source_smoke")]
    #[tokio::test]
    async fn production_worker_saves_real_synthetic_pcm_and_finalizes_metadata(){
        use tokio::io::{AsyncReadExt,AsyncWriteExt};
        let dir=meliora_test_support::TestDir::new("download-worker-e2e");
        let folder=dir.join("downloads");
        let mut wav=b"RIFF".to_vec();let pcm=(0..1000i16).flat_map(|i|i.to_le_bytes()).collect::<Vec<_>>();
        wav.extend((36+pcm.len() as u32).to_le_bytes());wav.extend(b"WAVEfmt ");wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes());wav.extend(1u16.to_le_bytes());wav.extend(8000u32.to_le_bytes());
        wav.extend(16000u32.to_le_bytes());wav.extend(2u16.to_le_bytes());wav.extend(16u16.to_le_bytes());
        wav.extend(b"data");wav.extend((pcm.len() as u32).to_le_bytes());wav.extend(&pcm);
        let server=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin=format!("http://{}",server.local_addr().unwrap());
        let server_task=tokio::spawn(async move{
            let (mut conn,_)=server.accept().await.unwrap();
            let mut req=Vec::new();let mut b=[0];while !req.ends_with(b"\r\n\r\n"){conn.read_exact(&mut b).await.unwrap();req.push(b[0]);}
            conn.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",wav.len()).as_bytes()).await.unwrap();
            conn.write_all(&wav).await.unwrap();
        });
        use meliora_core::online_sources::catalog_search::{CatalogCategory,CatalogProvider};
        let item=CatalogItem{source_fields:None,provider:CatalogProvider::Kuwo,category:CatalogCategory::Songs,id:"123".into(),title:"Synthetic".into(),artist:"Fixture".into(),album:"Test".into(),album_id:None,duration_ms:None,count:None,artwork:None};
        let mut prefs=DownloadSettings::default();prefs.folder=Some(folder.clone());prefs.embed_lyrics=false;prefs.embed_artwork=false;prefs.embed_album=true;
        let identity=OnlineIdentity::ListenFreeSource{script_id:"fixture".into(),source:"kw".into(),track_id:"123".into(),quality:"128k".into()};
        let (events,mut rx)=mpsc::unbounded_channel();let (_cancel,watch)=watch::channel(false);
        let (file,notice)=run_resolved(identity,item,DownloadQuality::Standard,prefs,folder,"Synthetic - Fixture".into(),
            format!("{origin}/fresh.flac").into(),meliora_core::media::http_source::MediaAccess::Fixture{origin},watch,ResumeSlot::default(),None,&events).await.unwrap();
        server_task.await.unwrap();
        assert!(file.path.is_file()&&file.stamp.is_some());
        let raw=std::fs::read(&file.path).unwrap();
        // Parse RIFF chunks rather than compare file bytes (tag insertion is
        // expected to change metadata but never the PCM payload).
        let mut at=12usize;let mut found=None;
        while at+8<=raw.len(){
            let size=u32::from_le_bytes(raw[at+4..at+8].try_into().unwrap()) as usize;
            if at+8+size>raw.len(){break;}
            if &raw[at..at+4]==b"data"{found=Some(&raw[at+8..at+8+size]);break;}
            at+=8+size+(size%2);
        }
        assert_eq!(found,Some(pcm.as_slice()));
        let mut saw_download=false;let mut saw_final=false;
        while let Ok(event)=rx.try_recv(){match event{Event::State(JobState::Downloading)=>saw_download=true,Event::State(JobState::Finalizing)=>saw_final=true,_=>{}}}
        assert!(saw_download&&saw_final);
        // A tagger may reject some WAV tags, but never changes the audio.
        assert!(notice.is_none()||notice==Some(Notice::TagsUnavailable));
    }
    #[test]
    fn genuine_word_timing_and_original_content_flags_roundtrip(){
        let data=LxLyrics{lyric:"[00:01.000]Synthetic".into(),translation:Some("[00:01.000]合成".into()),romanization:Some("[00:01.000]reading".into()),word_timing:Some("[00:01.000]<0,200>Syn<200,300>thetic".into())};
        let mut settings=DownloadSettings::default();
        let (side,embedded)=lyric_texts(&data,&settings);
        assert!(side.contains("Synthetic")&&side.contains("合成")&&!side.contains("reading"));
        assert_eq!(side,embedded);
        settings.lyric_word_timing=true;settings.lyric_romanization=true;
        let (side,embedded)=lyric_texts(&data,&settings);
        assert!(side.contains("reading"));
        let lines=crate::ui::lyrics::lrc::parse_awlrc_bundle(&embedded).unwrap();
        assert_eq!(lines[0].words[1].time_ms,1200);
        assert_eq!(lines[0].words[1].duration_ms,300);
    }
}
