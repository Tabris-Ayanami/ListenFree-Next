//! Read-only saved online collection references (original CollectionService::toggleSaved).
//! Saving directory metadata never grants media authorization and never persists
//! resolved URLs, script data, account cookies, or old remote track snapshots.
use anyhow::{Result, ensure};
use gpui::{App, AppContext, Context, Entity, Global};
use meliora_core::online_sources::catalog_search::{CatalogCategory, CatalogItem, CatalogProvider, catalog_cover_url};
use meliora_library::Pool;
use sqlx::SqlitePool;
use std::sync::Arc;

const LIMIT: usize = 5000;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct SavedKey {
    pub provider: CatalogProvider,
    pub category: CatalogCategory,
    pub id: String,
}
impl SavedKey {
    pub fn from_item(item: &CatalogItem) -> Option<Self> {
        let id = item.id.as_str();
        let category_ok = matches!(item.category, CatalogCategory::Playlists | CatalogCategory::Albums);
        let valid = match item.provider {
            CatalogProvider::Tencent if item.category == CatalogCategory::Albums => meliora_core::catalog_fields::qq_mid(id),
            CatalogProvider::Bilibili => item.category == CatalogCategory::Playlists
                && id.len() == 12 && id.starts_with("BV")
                && id.as_bytes()[2..].iter().all(u8::is_ascii_alphanumeric),
            _ => category_ok && !id.is_empty() && id.len() <= 64
                && id.bytes().all(|b| b.is_ascii_digit()) && id.bytes().any(|b| b != b'0'),
        };
        valid.then(|| Self { provider:item.provider, category:item.category, id:item.id.clone() })
    }
    fn category_tag(&self) -> &'static str {
        match self.category {
            CatalogCategory::Playlists => "playlist",
            CatalogCategory::Albums => "album",
            CatalogCategory::Songs => unreachable!("validated collection kind"),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SavedReference {
    pub id: i64,
    pub position: i64,
    pub item: CatalogItem,
}
impl SavedReference {
    pub fn key(&self) -> SavedKey {
        SavedKey::from_item(&self.item).expect("validated persisted reference")
    }
}
fn clean_display(s: &str) -> String {
    s.trim().chars().filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .take(512).collect()
}
fn normalize(item: &CatalogItem) -> Result<CatalogItem> {
    ensure!(SavedKey::from_item(item).is_some(), "invalid online collection identity");
    let title = clean_display(&item.title);
    ensure!(!title.is_empty(), "collection title is empty");
    let artwork = item.artwork.as_deref().and_then(catalog_cover_url).map(|url| url.to_string());
    Ok(CatalogItem {source_fields:None,
        provider:item.provider, category:item.category, id:item.id.clone(),
        title, artist:clean_display(&item.artist), album:String::new(),
        album_id:None, duration_ms:None, count:item.count.filter(|n| *n <= i64::MAX as u64), artwork,
    })
}
#[derive(sqlx::FromRow)]
struct Stored {
    id:i64, position:i64, provider:String, category:String, catalog_id:String,
    title:String, artist:String, artwork:Option<String>, track_count:Option<i64>,
}
impl Stored {
    fn into_reference(self) -> Result<SavedReference> {
        let provider = match self.provider.as_str() {
            "tx" => CatalogProvider::Tencent,
            "kw" => CatalogProvider::Kuwo, "kg"=>CatalogProvider::Kugou, "mg"=>CatalogProvider::Migu, "wy" => CatalogProvider::Netease, "bili" => CatalogProvider::Bilibili,
            _ => anyhow::bail!("invalid saved collection provider"),
        };
        let category = match self.category.as_str() {
            "playlist" => CatalogCategory::Playlists, "album" => CatalogCategory::Albums,
            _ => anyhow::bail!("invalid saved collection category"),
        };
        let item=CatalogItem {source_fields:None, provider, category, id:self.catalog_id, title:self.title, artist:self.artist,
            album:String::new(), album_id:None, duration_ms:None,
            count:self.track_count.and_then(|n|u64::try_from(n).ok()), artwork:self.artwork };
        let item=normalize(&item)?;
        ensure!(self.id>0 && self.position>=0,"invalid saved collection order");
        Ok(SavedReference {id:self.id,position:self.position,item})
    }
}
async fn load_rows(pool:&SqlitePool) -> Result<Vec<SavedReference>> {
    let rows=sqlx::query_as::<_,Stored>("SELECT id,position,provider,category,catalog_id,title,artist,artwork,track_count FROM saved_catalog_collection ORDER BY position,id LIMIT 5001").fetch_all(pool).await?;
    ensure!(rows.len()<=LIMIT,"saved collection store exceeds limit");
    rows.into_iter().map(Stored::into_reference).collect()
}
enum Mutation {
    Save(CatalogItem),
    Remove(SavedKey),
    Rename(i64,String),
    Refresh(CatalogItem),
}
async fn mutate(pool:&SqlitePool, action:Mutation) -> Result<()> {
    match action {
        Mutation::Save(item) => {
            let item=normalize(&item)?;
            let key=SavedKey::from_item(&item).unwrap();
            // INSERT ... SELECT performs membership, capacity, and append order
            // in a single SQLite write statement, with no read/insert race.
            let result=sqlx::query("INSERT INTO saved_catalog_collection(provider,category,catalog_id,title,artist,artwork,track_count,position)
                SELECT $1,$2,$3,$4,$5,$6,$7,
                    MAX(COALESCE((SELECT MAX(position) FROM playlist),0),
                        COALESCE((SELECT MAX(position) FROM saved_catalog_collection),0))+1
                WHERE (SELECT COUNT(*) FROM saved_catalog_collection) < 5000
                ON CONFLICT(provider,category,catalog_id) DO NOTHING")
                .bind(key.provider.id()).bind(key.category_tag()).bind(&key.id).bind(&item.title).bind(&item.artist)
                .bind(&item.artwork).bind(item.count.map(|n| n as i64)).execute(pool).await?;
            if result.rows_affected()==0 {
                let present:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM saved_catalog_collection WHERE provider=? AND category=? AND catalog_id=?)")
                    .bind(key.provider.id()).bind(key.category_tag()).bind(&key.id).fetch_one(pool).await?;
                ensure!(present,"saved collection limit reached");
            }
        }
        Mutation::Remove(key) => {
            sqlx::query("DELETE FROM saved_catalog_collection WHERE provider=? AND category=? AND catalog_id=?")
                .bind(key.provider.id()).bind(key.category_tag()).bind(&key.id).execute(pool).await?;
        }
        Mutation::Refresh(item) => {
            // Only an explicit My Lists action requests public collection metadata.
            // The saved alias stays local; discard fetched tracks and never resolve media.
            let key=SavedKey::from_item(&item).ok_or_else(||anyhow::anyhow!("invalid saved identity"))?;
            let detail=meliora_core::online_sources::catalog_search::collection_detail(&item).await
                .map_err(|_|anyhow::anyhow!("collection metadata unavailable"))?;
            let fresh=normalize(&detail.collection)?;
            ensure!(SavedKey::from_item(&fresh)==Some(key.clone()),"remote collection identity changed");
            let count=detail.total.or(fresh.count).filter(|n|*n<=i64::MAX as u64).map(|n|n as i64);
            let r=sqlx::query("UPDATE saved_catalog_collection SET artist=?,artwork=?,track_count=? WHERE provider=? AND category=? AND catalog_id=?")
                .bind(&fresh.artist).bind(&fresh.artwork).bind(count).bind(key.provider.id()).bind(key.category_tag()).bind(&key.id).execute(pool).await?;
            ensure!(r.rows_affected()==1,"saved collection no longer exists");
        }
        Mutation::Rename(id,name) => {
            let title=clean_display(&name);
            ensure!(!title.is_empty(),"collection name cannot be empty");
            let r=sqlx::query("UPDATE saved_catalog_collection SET title=? WHERE id=?")
                .bind(title).bind(id).execute(pool).await?;
            ensure!(r.rows_affected()==1,"saved collection no longer exists");
        }
    }
    Ok(())
}
#[derive(Clone)]
struct GlobalSaved(Entity<SavedCatalog>);
impl Global for GlobalSaved {}
pub(crate) fn collection_mutation_busy(cx:&App)->bool{
    cx.try_global::<GlobalSaved>().is_some_and(|g|g.0.read(cx).busy)
}
pub(crate) fn host(cx:&mut App)->Entity<SavedCatalog> {
    if let Some(g)=cx.try_global::<GlobalSaved>() { return g.0.clone(); }
    let e=cx.new(|cx| {
        let tracker=cx.global::<crate::ui::models::Models>().playlist_tracker.clone();
        cx.subscribe(&tracker, |this: &mut SavedCatalog,_,_:&crate::ui::models::PlaylistEvent,cx| {
            if !this.rows.is_empty() || this.busy {
                this.reload(cx);
            }
        }).detach();
        SavedCatalog { rows:Arc::new(Vec::new()), ready:false, busy:false, failed:false, reload_queued:false }
    });
    cx.set_global(GlobalSaved(e.clone()));
    e.update(cx, |this,cx|this.reload(cx));
    e
}
pub(crate) struct SavedCatalog {
    rows:Arc<Vec<SavedReference>>,
    ready:bool,
    busy:bool,
    failed:bool,
    reload_queued:bool,
}
impl SavedCatalog {
    pub fn snapshot(&self)->(Arc<Vec<SavedReference>>,bool,bool) {
        (self.rows.clone(),self.ready,self.failed)
    }
    pub fn can_mutate(&self)->bool { self.ready && !self.busy }
    pub fn item(&self, key:&SavedKey)->Option<CatalogItem> {
        if !self.ready { return None; }
        self.rows.iter().find(|r| r.item.provider == key.provider && r.item.category == key.category && r.item.id == key.id).map(|r|r.item.clone())
    }
    pub fn contains(&self,key:&SavedKey)->bool {
        self.rows.iter().any(|r|r.item.provider==key.provider
            && r.item.category==key.category && r.item.id==key.id)
    }
    fn reload(&mut self,cx:&mut Context<Self>) {
        if self.busy{self.reload_queued=true;return}
        self.busy=true;cx.notify();
        let pool=cx.global::<Pool>().0.clone();
        cx.spawn(async move |this,cx| {
            let result=meliora_core::RUNTIME.spawn(async move {load_rows(&pool).await}).await;
            let _=this.update(cx,|this,cx| {
                this.busy=false;
                match result {
                    Ok(Ok(rows))=>{this.rows=Arc::new(rows);this.ready=true;this.failed=false;}
                    _=>{
                        if !this.failed {
                            let zh=cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.language.starts_with("zh");
                            meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
                                if zh { "在线收藏读取失败，请刷新重试" } else { "Saved online collections could not be read; refresh to retry" }.into()));
                        }
                        this.ready=false;this.failed=true;
                    }
                }
                cx.notify();
                if std::mem::take(&mut this.reload_queued) { this.reload(cx); }
            });
        }).detach();
    }
    pub fn toggle(&mut self,item:CatalogItem,cx:&mut Context<Self>)->bool {
        let Some(key)=SavedKey::from_item(&item) else{return false};
        let action=if self.contains(&key){Mutation::Remove(key)}else{Mutation::Save(item)};
        self.perform(action,None,cx)
    }
    pub fn remove(&mut self,key:SavedKey,cx:&mut Context<Self>)->bool {
        if !self.contains(&key){return false}
        self.perform(Mutation::Remove(key),None,cx)
    }
    pub fn refresh_reference(&mut self,key:SavedKey,cx:&mut Context<Self>)->bool {
        let Some(item)=self.rows.iter().find(|r|r.key()==key).map(|r|r.item.clone()) else{return false};
        self.perform(Mutation::Refresh(item),None,cx)
    }
    pub fn rename(&mut self,id:i64,name:String,done:Box<dyn FnOnce(bool,&mut App)>,cx:&mut Context<Self>)->bool {
        if !self.rows.iter().any(|r|r.id==id){return false}
        self.perform(Mutation::Rename(id,name),Some(done),cx)
    }
    fn perform(&mut self,action:Mutation,done:Option<Box<dyn FnOnce(bool,&mut App)>>,cx:&mut Context<Self>)->bool {
        if !self.can_mutate(){return false}
        let is_refresh=matches!(&action, Mutation::Refresh(_));
        self.busy=true;cx.notify();
        let pool=cx.global::<Pool>().0.clone();
        cx.spawn(async move |this,cx| {
            let result=meliora_core::RUNTIME.spawn(async move {
                let mutation=mutate(&pool,action).await;
                let rows=load_rows(&pool).await;
                (mutation,rows)
            }).await;
            let _=this.update(cx,|this,cx| {
                this.busy=false;
                let mut ok=false;
                match result {
                    Ok((mutation,Ok(rows)))=>{
                        this.rows=Arc::new(rows);this.ready=true;this.failed=false;ok=mutation.is_ok();
                    }
                    // Don't claim failure to persist when only the post-write
                    // refresh failed; invalidate snapshot and let user retry read.
                    Ok((mutation,Err(_)))=>{ok=mutation.is_ok();this.ready=false;this.failed=true}
                    Err(_)=>{this.ready=false;this.failed=true}
                }
                if !ok || this.failed {
                    let zh=cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.language.starts_with("zh");
                    let message=if ok { if zh {"收藏已保存，列表刷新失败"} else {"Collection saved; refresh failed"} }
                        else {if zh {"收藏操作失败，未显示成功"} else {"Collection operation failed"}};
                    meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(message.into()));
                }
                if ok && !this.failed && is_refresh {
                    let zh=cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.language.starts_with("zh");
                    meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
                        if zh { "网络歌单已更新" } else { "Online collection updated" }.into()));
                }
                cx.notify();
                if let Some(done)=done {
                    cx.defer(move |cx| done(ok,cx));
                }
                if std::mem::take(&mut this.reload_queued) { this.reload(cx); }
            });
        }).detach();
        true
    }
    pub fn retry_read(&mut self,cx:&mut Context<Self>) {
        if self.failed && !self.busy { self.reload(cx); }
    }
}

#[cfg(test)]
mod tests {
 use super::*;
 fn sample(provider:CatalogProvider,category:CatalogCategory,id:&str)->CatalogItem{
   CatalogItem{source_fields:None,provider,category,id:id.into(),title:"Synthetic collection".into(),artist:"Diagnostic artist".into(),
    album:String::new(),album_id:None,duration_ms:None,count:Some(3),artwork:Some("https://p1.music.126.net/synthetic.jpg".into())}
 }
 #[tokio::test]
 async fn real_saved_reference_db_identity_order_alias_and_remove(){
   let (_dir,pool)=meliora_library::testing::create_test_pool("saved-catalog-refs").await;
   let a=meliora_library::db::create_playlist(&pool,"Local first").await.unwrap();
   let item=sample(CatalogProvider::Netease,CatalogCategory::Playlists,"123");
   mutate(&pool,Mutation::Save(item.clone())).await.unwrap();
   mutate(&pool,Mutation::Save(item.clone())).await.unwrap();
   let mut rows=load_rows(&pool).await.unwrap();assert_eq!(rows.len(),1);let saved=rows.remove(0);
   let b=meliora_library::db::create_playlist(&pool,"Local last").await.unwrap();
   let a_pos=meliora_library::db::get_playlist(&pool,a).await.unwrap().position;
   let b_pos=meliora_library::db::get_playlist(&pool,b).await.unwrap().position;
   assert!(a_pos<saved.position && saved.position<b_pos);
   meliora_library::db::reorder_playlist(&pool,b,a_pos).await.unwrap();
   let shifted=load_rows(&pool).await.unwrap().remove(0);
   assert_eq!(shifted.position,saved.position+1);
   mutate(&pool,Mutation::Rename(saved.id,"Renamed reference".into())).await.unwrap();
   let new=load_rows(&pool).await.unwrap().remove(0);
   assert_eq!(new.item.title,"Renamed reference");assert_eq!(new.key(),saved.key());
   mutate(&pool,Mutation::Remove(saved.key())).await.unwrap();
   assert!(load_rows(&pool).await.unwrap().is_empty());
   assert!(meliora_library::db::get_playlist(&pool,a).await.is_ok());
 }
 #[tokio::test]
 async fn qq_album_and_playlist_stable_ids_survive_persistence(){
   let (_dir,pool)=meliora_library::testing::create_test_pool("saved-qq").await;
   let album=sample(CatalogProvider::Tencent,CatalogCategory::Albums,"AlbumMidX");
   let playlist=sample(CatalogProvider::Tencent,CatalogCategory::Playlists,"123456");
   mutate(&pool,Mutation::Save(album.clone())).await.unwrap();
   mutate(&pool,Mutation::Save(playlist.clone())).await.unwrap();
   let rows=load_rows(&pool).await.unwrap();assert_eq!(rows.len(),2);
   assert_eq!(rows[0].key(),SavedKey::from_item(&album).unwrap());
   assert_eq!(rows[1].key(),SavedKey::from_item(&playlist).unwrap());
   assert!(SavedKey::from_item(&sample(CatalogProvider::Tencent,CatalogCategory::Playlists,"AlbumMidX")).is_none());
 }
 #[test]
 fn reference_identity_is_not_a_media_url_or_collection_song(){
   assert!(SavedKey::from_item(&sample(CatalogProvider::Bilibili,CatalogCategory::Playlists,"BV1234567890")).is_some());
   assert!(SavedKey::from_item(&sample(CatalogProvider::Netease,CatalogCategory::Playlists,"https://example.org/x")).is_none());
   assert!(SavedKey::from_item(&sample(CatalogProvider::Netease,CatalogCategory::Songs,"123")).is_none());
   let mut x=sample(CatalogProvider::Netease,CatalogCategory::Albums,"123");
   x.artwork=Some("https://evil.example/track.mp3?token=secret".into());
   assert!(normalize(&x).unwrap().artwork.is_none());
 }
}
