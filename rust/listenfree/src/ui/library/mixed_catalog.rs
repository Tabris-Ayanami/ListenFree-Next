//! Local playlist persistence and catalog authorization are separate:
//! saving a song's metadata does not authorize any network or playback.
use crate::ui::models::{LIKED_SONGS_PLAYLIST_ID, Models, PlaylistEvent};
use gpui::{App, AppContext, Context, Entity, Global};
use meliora_core::online_sources::catalog_search::{
    CatalogCategory, CatalogItem, CatalogProvider, catalog_cover_url,
};
use meliora_core::online_sources::lx_resolver::{self, AuthorizedLxTrack, LxQuality};
use meliora_library::{
    Pool,
    mixed_playlist::{self, MixedPlaylistRow, OnlineTrackRef},
    playlist::announce_playlist_update,
};
use meliora_playback::queue::QueueItemData;
use meliora_settings::SettingsGlobal;
use std::collections::HashSet;

pub(crate) fn to_catalog(track: &OnlineTrackRef) -> Option<CatalogItem> {
    let provider = match track.provider.as_str() {
        "kw" => CatalogProvider::Kuwo,
        "kg"=>CatalogProvider::Kugou,
        "mg"=>CatalogProvider::Migu,
        "tx" => CatalogProvider::Tencent,
        "wy" => CatalogProvider::Netease,
        "bili" => CatalogProvider::Bilibili,
        _ => return None,
    };
    Some(CatalogItem {source_fields:track.source_fields.clone(),
        provider,
        category: CatalogCategory::Songs,
        id: track.catalog_id.clone(),
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        album_id: track.album_id.clone(),
        duration_ms: track.duration_ms.and_then(|n| u64::try_from(n).ok()),
        count: None,
        artwork: track
            .artwork
            .as_deref()
            .and_then(catalog_cover_url)
            .map(|u| u.to_string()),
    })
}
pub(crate) fn from_catalog(item: &CatalogItem) -> Option<OnlineTrackRef> {
    if item.category != CatalogCategory::Songs {
        return None;
    }
    OnlineTrackRef {source_fields:item.source_fields.clone(),
        provider: item.provider.id().into(),
        catalog_id: item.id.clone(),
        title: item.title.clone(),
        artist: item.artist.clone(),
        album: item.album.clone(),
        album_id: item.album_id.clone(),
        duration_ms: item.duration_ms.and_then(|n| i64::try_from(n).ok()),
        artwork: item
            .artwork
            .as_deref()
            .and_then(catalog_cover_url)
            .map(|u| u.to_string()),
    }
    .validated()
    .ok()
}
fn zh(cx: &App) -> bool {
    cx.global::<SettingsGlobal>()
        .model
        .read(cx)
        .interface
        .language
        .starts_with("zh")
}
pub(crate) fn toast(cx: &App, chinese: &str, english: &str) {
    meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
        (if zh(cx) { chinese } else { english }).to_owned().into(),
    ));
}
/// Render-only capability hint. Never decrypt credentials, create grants,
/// dispatch provider requests or construct a playable queue item here.
pub(crate) fn playback_available(provider:CatalogProvider,cx:&App)->bool {
    if provider==CatalogProvider::Bilibili {
        return cfg!(windows) && cx.global::<SettingsGlobal>().model.read(cx).interface.bilibili_source_enabled;
    }
    lx_resolver::probe_supports(provider)
}
pub(crate) fn playback_available_id(provider:&str,cx:&App)->bool {
    match provider {
        "kw"=>playback_available(CatalogProvider::Kuwo,cx),
        "kg"=>playback_available(CatalogProvider::Kugou,cx),
        "mg"=>playback_available(CatalogProvider::Migu,cx),
        "tx" => playback_available(CatalogProvider::Tencent,cx),
        "wy"=>playback_available(CatalogProvider::Netease,cx),
        "bili"=>playback_available(CatalogProvider::Bilibili,cx),
        _=>false,
    }
}
pub(crate) fn is_current_catalog_key(provider:&str,id:&str,cx:&App)->bool {
    use meliora_core::{sync::RecoveredRwLock,online_sources::OnlineIdentity};
    let Some(current)=cx.global::<crate::ui::models::PlaybackInfo>().current_track.read(cx).as_ref() else{return false;};
    let queue=cx.global::<Models>().queue.read(cx);
    let data=queue.data.read_recovered();
    let Some(item)=data.get(queue.position).filter(|i|i.get_path()==current.get_path()) else{return false;};
    match item.online_identity() {
        Some(OnlineIdentity::AuthorizedLx(track))=>track.platform().id()==provider && track.track_id()==id,
        Some(OnlineIdentity::AuthorizedBili(track))=>provider=="bili" && track.key().catalog_id()==id,
        _=>false,
    }
}
pub(crate) enum CatalogPlaybackAuthority {
    Bili(meliora_core::online_sources::bilibili_playback::BiliAuthorization),
    Lx(meliora_core::source_store::SourceSelection,LxQuality),
}
impl CatalogPlaybackAuthority {
    pub(crate) fn for_play(provider:CatalogProvider,cx:&App)->Option<Self> {
        let settings=cx.global::<SettingsGlobal>().model.read(cx);
        if provider==CatalogProvider::Bilibili {
            if !settings.interface.bilibili_source_enabled {return None;}
            return Some(Self::Bili(meliora_core::online_sources::bilibili_playback::BiliAuthorization::for_play()?));
        }
        Some(Self::Lx(lx_resolver::selection_for_play(provider)?,
            LxQuality::from_setting_value(settings.playback.lx_streaming_quality.as_setting_value())))
    }
    pub(crate) fn queue_item(&self,item:&CatalogItem)->Option<QueueItemData> {
        match self {
            Self::Bili(authorization)=>QueueItemData::from_authorized_bili(authorization.track(item)?,item),
            Self::Lx(selection,quality)=>QueueItemData::from_authorized_catalog(
                AuthorizedLxTrack::from_catalog(selection.clone(),item,*quality).ok()?,item).ok(),
        }
    }
}
pub(crate) fn catalog_queue_item(item: &CatalogItem, cx: &App) -> Option<QueueItemData> {
    CatalogPlaybackAuthority::for_play(item.provider,cx)?.queue_item(item)
}
pub(crate) fn queue_item(row: &MixedPlaylistRow, cx: &App) -> Option<QueueItemData> {
    match row {
        MixedPlaylistRow::Local { row, .. } => Some(QueueItemData::new(
            row.location.clone().into(),
            Some(row.track_id),
            (row.album_id > 0).then_some(row.album_id),
        )),
        MixedPlaylistRow::Catalog(row) => catalog_queue_item(&to_catalog(&row.track)?, cx),
    }
}
/// Recover only metadata from a typed authorized queue entry, never its URI or grant.
pub(crate) fn catalog_from_queue(item: &QueueItemData) -> Option<CatalogItem> {
    use meliora_core::online_sources::OnlineIdentity;
    let display=item.persisted_display()?;
    let mut catalog=match item.online_identity()? {
        OnlineIdentity::AuthorizedLx(key)=>key.catalog_from_display(&display),
        OnlineIdentity::AuthorizedBili(key)=>key.catalog_from_display(&display),
        _=>return None,
    };
    catalog.artwork = item.catalog_cover().map(str::to_owned);
    from_catalog(&catalog)?;
    Some(catalog)
}
/// Only the exact currently playing authorized identity may be favorited.
pub(crate) fn current_catalog(cx: &App) -> Option<CatalogItem> {
    use meliora_core::sync::RecoveredRwLock;
    let current = cx
        .global::<crate::ui::models::PlaybackInfo>()
        .current_track
        .read(cx)
        .as_ref()?;
    let queue = cx.global::<Models>().queue.read(cx);
    let data = queue.data.read_recovered();
    let item = data.get(queue.position)?;
    if item.get_path() != current.get_path() {
        return None;
    }
    catalog_from_queue(item)
}
pub(crate) type Key = (String, String);
#[derive(Clone)]
struct LikesGlobal(Entity<CatalogLikes>);
impl Global for LikesGlobal {}
pub(crate) struct CatalogLikes {
    rows: HashSet<Key>,
    pending: HashSet<Key>,
    generation: u64,
    ready: bool,
}
pub(crate) fn likes_host(cx: &mut App) -> Entity<CatalogLikes> {
    if let Some(g) = cx.try_global::<LikesGlobal>() {
        return g.0.clone();
    }
    let tracker = cx.global::<Models>().playlist_tracker.clone();
    let entity = cx.new(|cx| {
        cx.subscribe(
            &tracker,
            |this: &mut CatalogLikes, _, ev: &PlaylistEvent, cx| {
                if matches!(ev,PlaylistEvent::PlaylistUpdated(LIKED_SONGS_PLAYLIST_ID)|PlaylistEvent::SavedCollectionsCleared) {
                    this.reload(cx);
                }
            },
        )
        .detach();
        CatalogLikes {
            rows: HashSet::new(),
            pending: HashSet::new(),
            generation: 0,
            ready: false,
        }
    });
    cx.set_global(LikesGlobal(entity.clone()));
    entity.update(cx, |this, cx| this.reload(cx));
    entity
}
pub(crate) fn collection_mutation_busy(cx:&App)->bool{
    cx.try_global::<LikesGlobal>().is_some_and(|g|!g.0.read(cx).pending.is_empty())
}
pub(crate) fn is_liked(provider: &str, id: &str, cx: &App) -> bool {
    cx.try_global::<LikesGlobal>().is_some_and(|g| {
        g.0.read(cx)
            .rows
            .contains(&(provider.to_owned(), id.to_owned()))
    })
}
impl CatalogLikes {
    pub(crate) fn snapshot(&self) -> HashSet<Key> {
        self.rows.clone()
    }
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let pool = cx.global::<Pool>().0.clone();
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn(async move {
                    sqlx::query_as::<_, Key>(
                        "SELECT provider,catalog_id FROM online_playlist_item WHERE playlist_id=?",
                    )
                    .bind(LIKED_SONGS_PLAYLIST_ID)
                    .fetch_all(&pool)
                    .await
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(Ok(rows)) => {
                        this.rows = rows.into_iter().collect();
                        this.ready = true;
                    }
                    _ => {
                        this.ready = false;
                        toast(
                            cx,
                            "在线收藏读取失败，请重试。",
                            "Failed to load online favorites. Please retry.",
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn toggle(&mut self, item: CatalogItem, cx: &mut Context<Self>) {
        let Some(track) = from_catalog(&item) else {
            toast(
                cx,
                "曲目身份无效，未收藏。",
                "Invalid catalog track identity.",
            );
            return;
        };
        let key = (track.provider.clone(), track.catalog_id.clone());
        if !self.pending.insert(key.clone()) {
            return;
        }
        let pool = cx.global::<Pool>().0.clone();
        let tracker = cx.global::<Models>().playlist_tracker.clone();
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn(async move {
                    mixed_playlist::toggle(&pool, LIKED_SONGS_PLAYLIST_ID, track).await
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.pending.remove(&key);
                match result {
                    Ok(Ok(present)) => {
                        this.generation = this.generation.wrapping_add(1);
                        if present {
                            this.rows.insert(key);
                        } else {
                            this.rows.remove(&key);
                        }
                        announce_playlist_update(&tracker, cx, LIKED_SONGS_PLAYLIST_ID);
                        toast(
                            cx,
                            if present {
                                "已收藏歌曲"
                            } else {
                                "已取消收藏"
                            },
                            if present {
                                "Song added to favorites"
                            } else {
                                "Song removed from favorites"
                            },
                        );
                    }
                    _ => toast(
                        cx,
                        "收藏操作失败，未更改列表。",
                        "Could not update favorites; the list was not changed.",
                    ),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
pub(crate) fn toggle_like(item: CatalogItem, cx: &mut App) {
    likes_host(cx).update(cx, |this, cx| this.toggle(item, cx));
}
