//! One local-only favorite collection authority shared by the artist and album
//! detail controls. Original favorites are editable snapshots in My Lists.
use gpui::{App,AppContext,Context,Entity,Global};
use meliora_library::{Pool,local_collection::{self,LocalCollectionKey},playlist::announce_playlist_update};
use std::collections::HashMap;
use crate::ui::models::{Models,PlaylistEvent};
use super::ViewSwitchMessage;

#[derive(Clone)]
struct GlobalFavorites(Entity<LocalFavorites>);
impl Global for GlobalFavorites{}
pub(crate) struct LocalFavorites{
    rows:HashMap<LocalCollectionKey,i64>,
    ready:bool,
    failed:bool,
    loading:bool,
    busy:bool,
    reload_queued:bool,
}
fn chinese(cx:&App)->bool{
    let lang=&cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.language;
    lang.is_empty()||lang.starts_with("zh")
}
pub(crate) fn collection_mutation_busy(cx:&App)->bool{
    cx.try_global::<GlobalFavorites>().is_some_and(|g|g.0.read(cx).busy)
}
pub(crate) fn host(cx:&mut App)->Entity<LocalFavorites>{
    if let Some(host)=cx.try_global::<GlobalFavorites>().map(|h|h.0.clone()){
        if host.read(cx).failed&&!host.read(cx).loading&&!host.read(cx).busy{
            host.update(cx,|this,cx|this.reload(cx));
        }
        return host;
    }
    let entity=cx.new(|cx|{
        let tracker=cx.global::<Models>().playlist_tracker.clone();
        cx.subscribe(&tracker,|this:&mut LocalFavorites,_,event:&PlaylistEvent,cx|{
            match event{
                PlaylistEvent::PlaylistDeleted(id)=>{
                    this.rows.retain(|_,playlist|*playlist!=*id);
                    this.reload(cx);cx.notify();
                },
                PlaylistEvent::SavedCollectionsCleared=>{
                    this.rows.clear();this.reload(cx);cx.notify();
                },
                _=>{}
            }
        }).detach();
        let scan=cx.global::<Models>().scan_state.clone();
        cx.observe(&scan,|this:&mut LocalFavorites,scan,cx|{
            if scan.read(cx).is_complete_with_changes(){this.reload(cx);}
        }).detach();
        LocalFavorites{rows:HashMap::new(),ready:false,failed:false,loading:false,busy:false,reload_queued:false}
    });
    cx.set_global(GlobalFavorites(entity.clone()));
    entity.update(cx,|this,cx|this.reload(cx));
    entity
}
impl LocalFavorites{
    pub(crate) fn saved(&self,key:LocalCollectionKey)->bool{self.rows.contains_key(&key)}
    pub(crate) fn can_mutate(&self)->bool{self.ready&&!self.failed&&!self.loading&&!self.busy}
    fn reload(&mut self,cx:&mut Context<Self>){
        if self.busy||self.loading{self.reload_queued=true;return;}
        self.loading=true;cx.notify();
        let pool=cx.global::<Pool>().0.clone();
        cx.spawn(async move|owner,cx|{
            let result=meliora_core::RUNTIME.spawn(async move{local_collection::list_saved(&pool).await}).await;
            let _=owner.update(cx,|this,cx|{
                this.loading=false;
                match result{
                    Ok(Ok(rows))=>{this.rows=rows;this.ready=true;this.failed=false;}
                    other=>{tracing::warn!(?other,"could not load local collection favorites");this.failed=true;}
                }
                if std::mem::take(&mut this.reload_queued){this.reload(cx);}
                cx.notify();
            });
        }).detach();
    }
    pub(crate) fn toggle(&mut self,key:LocalCollectionKey,tracks:Vec<i64>,cx:&mut Context<Self>){
        if !self.can_mutate(){return;}
        let desired=!self.saved(key);
        let cn=chinese(cx);
        let (fallback,kind)=match (key,cn){
            (LocalCollectionKey::Artist(_),true)=>("未知艺术家","艺术家"),
            (LocalCollectionKey::Artist(_),false)=>("Unknown Artist","Artist"),
            (LocalCollectionKey::Album(_),true)=>("未知专辑","专辑"),
            (LocalCollectionKey::Album(_),false)=>("Unknown Album","Album"),
        };
        self.busy=true;cx.notify();
        let pool=cx.global::<Pool>().0.clone();
        cx.spawn(async move|owner,cx|{
            let result=meliora_core::RUNTIME.spawn(async move{
                local_collection::set_saved(&pool,key,desired,&tracks,fallback,kind).await
            }).await;
            let _=owner.update(cx,|this,cx|{
                this.busy=false;
                match result{
                    Ok(Ok(outcome))=>{
                        if let Some(id)=outcome.playlist_id{this.rows.insert(key,id);}
                        else{this.rows.remove(&key);}
                        if let Some(id)=outcome.created{
                            cx.defer(move|cx|{
                                let tracker=cx.global::<Models>().playlist_tracker.clone();
                                announce_playlist_update(&tracker,cx,id);
                            });
                        }
                        if let Some(id)=outcome.removed{
                            cx.defer(move|cx|{
                                let tracker=cx.global::<Models>().playlist_tracker.clone();
                                tracker.update(cx,|_,cx|cx.emit(PlaylistEvent::PlaylistDeleted(id)));
                                let methods=cx.global::<Models>().playlist_sort_methods.clone();
                                methods.update(cx,|m,_|{m.remove(&id);});
                                let nav=cx.global::<Models>().switcher_model.clone();
                                nav.update(cx,|history,cx|{
                                    let was_current=history.current()==ViewSwitchMessage::Playlist(id);
                                    history.retain(|v|*v!=ViewSwitchMessage::Playlist(id));
                                    if was_current{cx.emit(ViewSwitchMessage::Refresh);}
                                    cx.notify();
                                });
                            });
                        }
                    }
                    other=>{
                        tracing::warn!(?other,"local collection favorite transaction failed");
                        meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
                            (if cn{"收藏操作失败，原歌单未更改"}else{"Favorite could not be changed; original playlists preserved"}).into()));
                        this.reload_queued=true;
                    }
                }
                if std::mem::take(&mut this.reload_queued){this.reload(cx);}
                cx.notify();
            });
        }).detach();
    }
}
