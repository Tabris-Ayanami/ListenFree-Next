//! UI host for the original metadata match dialog. One target and search per
//! dialog generation, separately cancellable preview. Fill only edits draft.
use super::{metadata_artwork::StagedArtwork,metadata_match::{ListenFreeMetadataMatchDialog,MetadataArtworkSlot,model::*},
    track_editor::{TrackEditorDialog,model::{EditorArtworkRef,EditorDraft,MetadataFill}},track_editor_io::Snapshot};
use crate::ui::components::managed_image::{managed_image,ManagedImageKey};
use gpui::{App,AppContext,Context,Entity,IntoElement,ObjectFit,Styled,StyledImage,WeakEntity,img};
use meliora_core::online_sources::metadata_catalog::{self as catalog,Song};
use meliora_settings::SettingsGlobal;
use std::{cell::RefCell,collections::HashMap,path::{Path,PathBuf},rc::Rc,sync::Arc};
pub(super) type SelectedCover=Rc<RefCell<Option<Arc<StagedArtwork>>>>;

struct Host {
    snapshot:MetadataMatchSnapshot,
    editor:WeakEntity<TrackEditorDialog>,
    editor_generation:u64,
    track_path:String,
    track_id:i64,
    seed:catalog::Seed,
    current_cover:Option<EditorArtworkRef>,
    rows:HashMap<String,Song>,
    search_epoch:u64, preview_epoch:u64,
    search_abort:Option<tokio::task::AbortHandle>,
    preview_abort:Option<tokio::task::AbortHandle>,
    preview:Option<Arc<StagedArtwork>>,
    selected_cover:SelectedCover,
}
impl Drop for Host {fn drop(&mut self){self.cancel_search();self.cancel_preview(MetadataArtworkGeneration(0));}}
impl Host {
    fn cancel_search(&mut self){if let Some(h)=self.search_abort.take(){h.abort();}self.search_epoch=self.search_epoch.wrapping_add(1);}
    fn cancel_preview(&mut self, floor: MetadataArtworkGeneration){
        if let Some(h)=self.preview_abort.take(){h.abort();}
        self.preview_epoch=self.preview_epoch.saturating_add(1).max(floor.0);
        self.preview=None;
        self.snapshot.artwork=MetadataArtworkState{generation:MetadataArtworkGeneration(self.preview_epoch),..Default::default()};
    }
    fn current(&self,cx:&App)->bool{
        self.editor.upgrade().is_some_and(|e|{
            let session=e.read(cx).session();session.is_open()&&!session.is_saving()&&session.session_generation()==self.editor_generation
                &&session.draft().is_some_and(|d|d.matches_identity(self.track_id,&self.track_path))
        })
    }
    fn matches(&self,target:&MetadataTarget,generation:MetadataMatchGeneration,cx:&App)->bool{
        self.snapshot.open&&self.snapshot.generation==generation&&self.snapshot.target.as_ref()==Some(target)&&self.current(cx)
    }
    fn message(&self,zh:&str,en:&str)->String{
        if self.snapshot.locale==MetadataMatchLocale::ZhCn{zh.into()}else{en.into()}
    }
}
type Shared=Rc<RefCell<Host>>;
fn sync(dialog:&mut ListenFreeMetadataMatchDialog,state:&Shared,cx:&mut Context<ListenFreeMetadataMatchDialog>){
    let snapshot=Arc::new(state.borrow().snapshot.clone());
    dialog.sync_snapshot(snapshot,cx);
}
fn provider(source:MetadataSource)->catalog::Provider{
    match source{
        MetadataSource::All=>catalog::Provider::All,
        MetadataSource::NetEase=>catalog::Provider::NetEase,
        MetadataSource::QqMusic=>catalog::Provider::Qq,
        MetadataSource::Kugou=>catalog::Provider::Kugou,
        MetadataSource::Kuwo=>catalog::Provider::Kuwo,
        MetadataSource::Migu=>catalog::Provider::Migu,
        MetadataSource::Itunes=>catalog::Provider::Itunes,
    }
}
fn source_from_provider(p: catalog::Provider) -> MetadataSource {
    match p {
        catalog::Provider::All => MetadataSource::All,
        catalog::Provider::NetEase => MetadataSource::NetEase,
        catalog::Provider::Qq => MetadataSource::QqMusic,
        catalog::Provider::Kugou => MetadataSource::Kugou,
        catalog::Provider::Kuwo => MetadataSource::Kuwo,
        catalog::Provider::Migu => MetadataSource::Migu,
        catalog::Provider::Itunes => MetadataSource::Itunes,
    }
}
fn candidate(row:&Song,seed:&catalog::Seed,active_query:&str)->MetadataCandidate{
    let text=|s:&str|sanitize_single_line(s,MAX_TEXT_CHARS);
    MetadataCandidate{
        key:row.key(),
        source:Some(source_from_provider(row.provider)),
        title:text(&row.title),
        artist:text(&row.artist),
        album:text(&row.album),
        year:row.year.as_deref().map(text).unwrap_or_default(),
        track:row.track_number.map(|n|n.to_string()).unwrap_or_default(),
        genre:row.genre.as_deref().map(text).unwrap_or_default(),
        album_artist:row.album_artist.as_deref().map(text).unwrap_or_default(),
        duration:row.duration_ms.map(super::track_editor::model::format_duration_ms).unwrap_or_default(),
        score:catalog::score_with_query(seed,active_query,row),
    }
}
fn start_search(dialog:&mut ListenFreeMetadataMatchDialog,state:&Shared,source:MetadataSource,query:String,cx:&mut Context<ListenFreeMetadataMatchDialog>){
    let floor = dialog.next_host_artwork_generation();
    let epoch;
    {
        let mut h=state.borrow_mut();if !h.snapshot.open||!h.current(cx){return;}
        h.cancel_search();h.cancel_preview(floor);h.rows.clear();
        h.snapshot.source=source;h.snapshot.candidates.clear();h.snapshot.error=None;h.snapshot.busy=true;
        epoch=h.search_epoch;
    }
    sync(dialog,state,cx);
    let query_for_rank = query.clone();
    let job=meliora_core::RUNTIME.spawn(async move{catalog::search(provider(source),&query).await});
    state.borrow_mut().search_abort=Some(job.abort_handle());
    let state=state.clone();
    cx.spawn(async move |this,cx|{
        let result=job.await;
        let _=this.update(cx,|dialog,cx|{
            {
                let mut h=state.borrow_mut();
                if !h.snapshot.open||h.search_epoch!=epoch||!h.current(cx){return;}
                h.search_abort=None;h.snapshot.busy=false;
                match result {
                    Ok(Ok(rows))=>{
                        let mut ranked=rows.into_iter().map(|row|{
                            let c=candidate(&row,&h.seed,&query_for_rank);(c,row)
                        }).collect::<Vec<_>>();
                        ranked.sort_by(|a,b|b.0.score.cmp(&a.0.score));
                        for (c,r) in ranked {h.rows.insert(c.key.clone(),r);h.snapshot.candidates.push(c);}
                        if h.snapshot.candidates.is_empty(){h.snapshot.error=Some(h.message("没有找到结果，可简化关键词或切换来源","No results. Simplify the query or switch source."));}
                    }
                    Ok(Err(err))=>{
                        tracing::warn!(provider=provider(source).id(),reason=?err,"metadata catalog query failed");
                        use meliora_core::online_sources::catalog_search::CatalogError;
                        h.snapshot.error=Some(match err{
                            CatalogError::UnsupportedResponse|CatalogError::Service=>h.message("当前来源未提供可用目录响应，请切换来源或稍后重试","The service did not return supported catalog data."),
                            CatalogError::OverseasCatalog=>h.message("网易云返回海外地区的不可解析目录格式，未绕过该限制，可切换其他来源或稍后重试","NetEase returned an opaque overseas catalog response; this limit was not bypassed."),
                            CatalogError::InvalidQuery=>h.message("请输入歌曲或艺术家名称，请勿发送文件路径","Enter song or artist names, not local file paths."),
                            _=>h.message("搜索失败，请重试或切换来源","Search failed. Retry or switch source.")
                        });
                    }
                    Err(_)=>{h.snapshot.error=Some(h.message("搜索已取消或失败","Search cancelled or failed."));}
                }
            }
            sync(dialog,&state,cx);
        });
    }).detach();
}
fn start_preview(dialog:&mut ListenFreeMetadataMatchDialog,state:&Shared,key:String,cx:&mut Context<ListenFreeMetadataMatchDialog>){
    let floor = dialog.next_host_artwork_generation();
    let (song,epoch)={
        let mut h=state.borrow_mut();let Some(song)=h.rows.get(&key).cloned()else{return;};
        h.cancel_preview(floor);h.snapshot.artwork.candidate_key=Some(key.clone());h.snapshot.artwork.busy=true;
        (song,h.preview_epoch)
    };
    sync(dialog,state,cx);
    let job=meliora_core::RUNTIME.spawn(async move{
        let enriched=catalog::enrich_song_detail(&song).await;
        let cover_res=async {
            let bytes=catalog::preview_cover(&enriched).await.map_err(anyhow::Error::from)?;
            match bytes {
                Some(bytes)=>{
                    static DECODE:std::sync::LazyLock<Arc<tokio::sync::Semaphore>>=std::sync::LazyLock::new(||Arc::new(tokio::sync::Semaphore::new(2)));
                    let permit=DECODE.clone().acquire_owned().await?;
                    // The blocking decoder owns the permit even if the async
                    // request is cancelled, preventing decode-pileup on fast clicks.
                    let result=tokio::task::spawn_blocking(move||{let _permit=permit;StagedArtwork::stage(&bytes)}).await?;
                    result.map(Some)
                }
                None=>Ok(None),
            }
        }.await;
        (enriched,cover_res)
    });
    state.borrow_mut().preview_abort=Some(job.abort_handle());
    let state=state.clone();
    cx.spawn(async move |this,cx|{
        let result=job.await;
        let _=this.update(cx,|dialog,cx|{
            {
                let mut h=state.borrow_mut();
                if !h.snapshot.open||h.preview_epoch!=epoch||h.snapshot.artwork.candidate_key.as_deref()!=Some(&key)||!h.rows.contains_key(&key)||!h.current(cx){return;}
                h.preview_abort=None;h.snapshot.artwork.busy=false;
                match result{
                    Ok((enriched,cover_res))=>{
                        // Merge any enriched detail fields (year/track/genre/album_artist) back into the candidate row.
                        if let Some(cand)=h.snapshot.candidates.iter_mut().find(|c|c.key==key) {
                            if cand.year.is_empty() && let Some(y)=&enriched.year { cand.year=sanitize_single_line(y,32); }
                            if cand.track.is_empty() && let Some(t)=enriched.track_number { cand.track=t.to_string(); }
                            if cand.genre.is_empty() && let Some(g)=&enriched.genre { cand.genre=sanitize_single_line(g,MAX_TEXT_CHARS); }
                            if cand.album_artist.is_empty() && let Some(aa)=&enriched.album_artist { cand.album_artist=sanitize_single_line(aa,MAX_TEXT_CHARS); }
                        }
                        h.rows.insert(key.clone(),enriched);
                        match cover_res {
                            Ok(Some(cover))=>{
                                h.snapshot.artwork.token=ArtworkToken::parse(&format!("preview-{:032x}",rand::random::<u128>()));
                                h.snapshot.artwork.width=cover.width;h.snapshot.artwork.height=cover.height;h.preview=Some(cover);
                            }
                            _=>h.snapshot.artwork.error=Some(h.message("此版本没有可用封面，保留当前封面","No verified artwork; retain current artwork.")),
                        }
                    }
                    Err(_)=>h.snapshot.artwork.error=Some(h.message("此版本没有可用封面，保留当前封面","No verified artwork; retain current artwork.")),
                }
            }
            sync(dialog,&state,cx);
        });
    }).detach();
}
fn dismiss(dialog:&mut ListenFreeMetadataMatchDialog,state:&Shared,cx:&mut Context<ListenFreeMetadataMatchDialog>){
    let floor = dialog.next_host_artwork_generation();
    {let mut h=state.borrow_mut();h.cancel_search();h.cancel_preview(floor);h.snapshot.open=false;h.snapshot.busy=false;h.rows.clear();}
    sync(dialog,state,cx);
}
fn event(dialog:&mut ListenFreeMetadataMatchDialog,state:&Shared,event:MetadataMatchEvent,cx:&mut Context<ListenFreeMetadataMatchDialog>){
    match event{
        MetadataMatchEvent::Search{target,source,query,generation}=>{
            if state.borrow().matches(&target,generation,cx){start_search(dialog,state,source,query,cx);}
        }
        MetadataMatchEvent::PreviewArtwork{target,candidate_key,generation}=>{
            if state.borrow().matches(&target,generation,cx){start_preview(dialog,state,candidate_key,cx);}
        }
        MetadataMatchEvent::Dismiss{generation}=>{
            if state.borrow().snapshot.generation==generation {dismiss(dialog,state,cx);}
        }
        MetadataMatchEvent::FillSelected{target,generation,candidate_key,fields,values,artwork_token,artwork_generation}=>{
            let (editor,id,path,session,fill,selected)={
                let h=state.borrow();
                if !h.matches(&target,generation,cx)||h.snapshot.busy||!h.rows.contains_key(&candidate_key){return;}
                let Some(c)=h.snapshot.candidates.iter().find(|c|c.key==candidate_key)else{return;};
                let expect=|flag:bool,v:&str|if flag&&!v.trim().is_empty(){Some(v.trim().to_owned())}else{None};
                let (title,artist,album,year,track,genre,album_artist)=(
                    expect(fields.title,&c.title),
                    expect(fields.artist,&c.artist),
                    expect(fields.album,&c.album),
                    expect(fields.year,&c.year),
                    expect(fields.track,&c.track),
                    expect(fields.genre,&c.genre),
                    expect(fields.album_artist,&c.album_artist),
                );
                if values.title!=title
                    || values.artist!=artist
                    || values.album!=album
                    || values.year!=year
                    || values.track!=track
                    || values.genre!=genre
                    || values.album_artist!=album_artist
                {return;}
                let selected=if fields.artwork {
                    if h.snapshot.artwork.busy||h.snapshot.artwork.candidate_key.as_deref()!=Some(&candidate_key)
                        ||h.snapshot.artwork.token!=artwork_token||artwork_generation!=Some(h.snapshot.artwork.generation){return;}
                    let Some(art)=h.preview.clone()else{return;};Some(art)
                }else{if artwork_token.is_some()||artwork_generation.is_some(){return;}None};
                if title.is_none()&&artist.is_none()&&album.is_none()&&year.is_none()&&track.is_none()&&genre.is_none()&&album_artist.is_none()&&selected.is_none(){return;}
                let artwork=selected.as_ref().and_then(|a|a.path.to_str().map(|p|EditorArtworkRef::ImagePath(p.to_owned())));
                if selected.is_some()&&artwork.is_none(){return;}
                let Some(editor)=h.editor.upgrade()else{return;};
                (editor,h.track_id,h.track_path.clone(),h.editor_generation,MetadataFill{title,artist,album,year,track,genre,album_artist,artwork},selected)
            };
            if editor.update(cx,|e,cx|e.apply_metadata_fill(id,&path,session,fill,cx)){
                if let Some(selected)=selected { *state.borrow().selected_cover.borrow_mut()=Some(selected); }
                dismiss(dialog,state,cx);
            }
        }
    }
}

pub(super) fn open(editor:&Entity<TrackEditorDialog>,data:&Snapshot,draft:EditorDraft,selected_cover:SelectedCover,cx:&mut App)->Entity<ListenFreeMetadataMatchDialog>{
    let session=editor.read(cx).session().session_generation();
    let current_cover=draft.effective_artwork().cloned();
    let clean_tag = |raw: &str| {
        if catalog::is_placeholder_tag(raw) {
            String::new()
        } else {
            raw.to_owned()
        }
    };
    let seed=MetadataMatchSeed{
        filename_stem:Path::new(&draft.track_path).file_name().and_then(|x|x.to_str()).unwrap_or("").to_owned(),
        title:draft.fields.title.clone(),
        artist:draft.fields.artist.clone(),
        album:draft.fields.album.clone(),
        year:draft.fields.year.clone(),
        track:draft.fields.track.clone(),
        genre:draft.fields.genre.clone(),
        album_artist:draft.fields.album_artist.clone(),
        current_artwork:current_cover.as_ref().and_then(|_|ArtworkToken::parse("current-cover")),
    };
    let dark=meliora_ui_core::canvas_background::is_dark_theme(cx);
    let s=cx.global::<SettingsGlobal>().model.read(cx);
    let locale=if s.interface.language.starts_with("zh")||s.interface.language.is_empty(){MetadataMatchLocale::ZhCn}else{MetadataMatchLocale::EnUs};
    let snapshot=MetadataMatchSnapshot{
        open:true,generation:MetadataMatchGeneration(1),target:MetadataTarget::new(draft.track_id,format!("target-{:032x}",rand::random::<u128>())),
        source:MetadataSource::All,
        seed:seed.clone(),capabilities:MetadataMatchCapabilities{search:true,preview_artwork:true,fill:true},
        locale,theme:if dark{MetadataMatchTheme::Dark}else{MetadataMatchTheme::Light},motion_enabled:!crate::ui::util::reduced_motion_enabled(cx),
        motion_style:if s.interface.motion_style.is_bright(){MetadataMatchMotionStyle::Bright}else{MetadataMatchMotionStyle::Elegant},
        ..Default::default()
    };
    let state=Rc::new(RefCell::new(Host{snapshot:snapshot.clone(),editor:editor.downgrade(),editor_generation:session,track_id:draft.track_id,track_path:draft.track_path,
        seed:catalog::Seed{title:clean_tag(&seed.title),artist:clean_tag(&seed.artist),album:clean_tag(&seed.album),duration_ms:Some(data.duration_ms)},current_cover,
        rows:HashMap::new(),search_epoch:0,preview_epoch:0,search_abort:None,preview_abort:None,preview:None,selected_cover}));
    let return_focus=editor.read(cx).metadata_return_focus();
    let dialog=cx.new(|cx|{
        let mut d=ListenFreeMetadataMatchDialog::new(Arc::new(snapshot),cx);
        d.set_return_focus(Some(return_focus));
        let state_event=state.clone();let weak=cx.entity().downgrade();
        d.set_on_event(Rc::new(move |ev,_,cx|{
            let _=weak.update(cx,|d,cx|event(d,&state_event,ev,cx));
        }));
        let state_render=state.clone();
        d.set_artwork_renderer(Some(Rc::new(move |token,slot,_,_cx|{
            let h=state_render.borrow();
            match slot{
                MetadataArtworkSlot::CurrentTrack if token.as_str()=="current-cover" => match h.current_cover.as_ref()?{
                    EditorArtworkRef::EmbeddedTrack(path)=>Some(managed_image("metadata-current-cover",ManagedImageKey::track_file(Path::new(path)))
                        .thumb_max(260).uncached().size_full().object_fit(ObjectFit::Cover).into_any_element()),
                    EditorArtworkRef::ImagePath(path)=>Some(img(PathBuf::from(path)).size_full().object_fit(ObjectFit::Cover).into_any_element()),
                    EditorArtworkRef::InternalUri(_)=>None,
                },
                MetadataArtworkSlot::MatchedPreview if h.snapshot.artwork.token.as_ref()==Some(token)=>{
                    let art=h.preview.as_ref()?;
                    Some(img(art.path.clone()).size_full().object_fit(ObjectFit::Cover).into_any_element())
                }
                _=>None
            }
        })));
        d
    });
    // Opening from the explicit original "搜索基本信息" action is the original
    // QML match()/search() authorization; only the filename component is sent.
    let query=seed.default_query();
    if !query.is_empty(){dialog.update(cx,|d,cx|start_search(d,&state,MetadataSource::All,query,cx));}
    dialog
}
