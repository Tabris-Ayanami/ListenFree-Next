//! Ordered playlist entries for verified catalog tracks. No local Track,
//! signed media URL, source selection, cookie, or playback authority is stored.
use crate::db::{PlaylistTrackRow, PlaylistTrackSortMethod};
use sqlx::{SqliteConnection, SqlitePool};
use meliora_core::catalog_identity::{qq_mid,QqTrackMetadata};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlineTrackRef {
    pub provider: String,
    pub catalog_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: Option<String>,
    pub duration_ms: Option<i64>,
    pub artwork: Option<String>,
    pub qq: Option<QqTrackMetadata>,
}

fn positive_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|b| b.is_ascii_digit())
        && id.bytes().any(|b| b != b'0')
}

fn valid_identity(provider: &str, id: &str) -> bool {
    match provider {
        "kw" | "wy" => positive_id(id),
        "tx" => qq_mid(id),
        "bili" => id.split_once('_').is_some_and(|(bv, cid)| {
            bv.len() == 12
                && bv.starts_with("BV")
                && bv.as_bytes()[2..].iter().all(u8::is_ascii_alphanumeric)
                && positive_id(cid)
                && cid.parse::<u64>().is_ok()
        }),
        _ => false,
    }
}

fn display(s: &str) -> String {
    s.trim()
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(512)
        .collect()
}

// Persistent artwork is display-only and revalidated with catalog_cover_url
// by its consumer. Reject arbitrary origins and any signed/query URLs here too.
fn artwork_ref(value: &str) -> Option<String> {
    if value.len() > 2048 {
        return None;
    }
    let (host, path) = value.strip_prefix("https://")?.split_once('/')?;
    if !path
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"/_-.=".contains(&b))
        || ![".jpg", ".jpeg", ".png", ".webp"]
            .iter()
            .any(|e| path.to_ascii_lowercase().ends_with(e))
    {
        return None;
    }
    match host {
        "p1.music.126.net" | "p2.music.126.net" if path.split('/').count() == 2 => {}
        "img1.kuwo.cn" | "img2.kuwo.cn" | "img3.kuwo.cn" | "img4.kuwo.cn"
            if path.starts_with("star/albumcover/") || path.starts_with("star/userpl2015/") => {}
        "y.gtimg.cn" => {
            let mid=path.strip_prefix("music/photo_new/T002R500x500M000")?.strip_suffix(".jpg")?;
            if !qq_mid(mid){return None;}
        }
        "i0.hdslb.com" | "i1.hdslb.com" | "i2.hdslb.com" | "i3.hdslb.com" => {
            let (hash, _) = path.strip_prefix("bfs/archive/")?.rsplit_once('.')?;
            if !(32..=64).contains(&hash.len()) || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
        }
        _ => return None,
    }
    Some(value.to_owned())
}
impl OnlineTrackRef {
    pub fn validated(mut self) -> Result<Self, sqlx::Error> {
        if !valid_identity(&self.provider, &self.catalog_id) {
            return Err(sqlx::Error::Protocol(
                "invalid catalog song identity".into(),
            ));
        }
        self.title = display(&self.title);
        if self.title.is_empty() {
            return Err(sqlx::Error::Protocol("empty catalog title".into()));
        }
        self.artist = display(&self.artist);
        self.album = display(&self.album);
        self.album_id = self.album_id.filter(|v| if self.provider=="tx"{qq_mid(v)}else{positive_id(v)});
        self.qq=if self.provider=="tx"{self.qq.filter(|x|x.valid())}else{None};
        self.duration_ms = self.duration_ms.filter(|v| *v >= 0);
        self.artwork = self.artwork.as_deref().and_then(artwork_ref);
        Ok(self)
    }
}
#[derive(Clone, Debug)]
pub struct OnlinePlaylistEntry {
    pub id: i64,
    pub position: i64,
    pub track: OnlineTrackRef,
}

#[derive(Clone, Debug)]
pub enum MixedPlaylistRow {
    Local {
        row: PlaylistTrackRow,
        position: i64,
    },
    Catalog(OnlinePlaylistEntry),
}
impl MixedPlaylistRow {
    /// Namespaced UI selection only; never pass the signed value to local SQL.
    pub fn selection_key(&self) -> i64 {
        match self {
            Self::Local { row, .. } => row.playlist_item_id,
            Self::Catalog(row) => -row.id,
        }
    }
    pub fn position(&self) -> i64 {
        match self {
            Self::Local { position, .. } => *position,
            Self::Catalog(row) => row.position,
        }
    }
    pub fn local(&self) -> Option<&PlaylistTrackRow> {
        match self {
            Self::Local { row, .. } => Some(row),
            _ => None,
        }
    }
}

pub async fn has_online_items(conn: &mut SqliteConnection, playlist_id: i64) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM online_playlist_item WHERE playlist_id=?)")
        .bind(playlist_id)
        .fetch_one(conn)
        .await
}
pub async fn online_count(pool: &SqlitePool, playlist_id: i64) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM online_playlist_item WHERE playlist_id=?")
        .bind(playlist_id)
        .fetch_one(pool)
        .await
}
pub async fn playlist_ids(pool: &SqlitePool, provider: &str, id: &str) -> sqlx::Result<Vec<i64>> {
    if !valid_identity(provider, id) {
        return Ok(Vec::new());
    }
    sqlx::query_scalar(
        "SELECT playlist_id FROM online_playlist_item WHERE provider=? AND catalog_id=?",
    )
    .bind(provider)
    .bind(id)
    .fetch_all(pool)
    .await
}
pub async fn create_with_online(
    pool: &SqlitePool,
    name: &str,
    track: OnlineTrackRef,
) -> sqlx::Result<i64> {
    let track = track.validated()?;
    let mut tx = pool.begin().await?;
    let id = sqlx::query(include_str!(
        "../../../queries/playlist/create_playlist.sql"
    ))
    .bind(name)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    append(&mut tx, id, &track).await?;
    tx.commit().await?;
    Ok(id)
}
pub async fn contains(
    pool: &SqlitePool,
    playlist_id: i64,
    provider: &str,
    id: &str,
) -> sqlx::Result<bool> {
    if !valid_identity(provider, id) {
        return Ok(false);
    }
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM online_playlist_item WHERE playlist_id=? AND provider=? AND catalog_id=?)")
        .bind(playlist_id).bind(provider).bind(id).fetch_one(pool).await
}
async fn append(
    conn: &mut SqliteConnection,
    playlist_id: i64,
    track: &OnlineTrackRef,
) -> sqlx::Result<bool> {
    let result=sqlx::query("INSERT INTO online_playlist_item (playlist_id,provider,catalog_id,title,artist,album,album_id,duration_ms,artwork,qq_context,position)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,MAX(
        COALESCE((SELECT MAX(position) FROM playlist_item WHERE playlist_id=?1),0),
        COALESCE((SELECT MAX(position) FROM online_playlist_item WHERE playlist_id=?1),0))+1)
        ON CONFLICT(playlist_id,provider,catalog_id) DO NOTHING")
        .bind(playlist_id).bind(&track.provider).bind(&track.catalog_id).bind(&track.title).bind(&track.artist)
        .bind(&track.album).bind(&track.album_id).bind(track.duration_ms).bind(&track.artwork)
        .bind(track.qq.as_ref().and_then(|v|serde_json::to_string(v).ok())).execute(&mut *conn).await?;
    let inserted=result.rows_affected()==1;
    if !inserted && track.provider=="tx" && let Some(qq)=track.qq.as_ref() {
        // A second explicit Add can hydrate a prior metadata-only row without
        // changing its ordering or creating a duplicate. Never overwrite a
        // complete identity with a later partial provider response.
        let data=serde_json::to_string(qq).map_err(|_|sqlx::Error::Protocol("invalid QQ metadata".into()))?;
        // SQLite statement above consumed the mutable reborrow, so use a
        // fresh reborrow below (the surrounding transaction stays atomic).
        sqlx::query("UPDATE online_playlist_item SET qq_context=? WHERE playlist_id=? AND provider='tx' AND catalog_id=? AND qq_context IS NULL")
            .bind(data).bind(playlist_id).bind(&track.catalog_id).execute(&mut *conn).await?;
    }
    Ok(inserted)
}
pub async fn add(pool: &SqlitePool, playlist_id: i64, track: OnlineTrackRef) -> sqlx::Result<bool> {
    add_at(pool, playlist_id, track, None).await
}
/// Append, or insert into the shared local/catalog custom order atomically.
pub async fn add_at(
    pool: &SqlitePool,
    playlist_id: i64,
    track: OnlineTrackRef,
    target: Option<i64>,
) -> sqlx::Result<bool> {
    let track = track.validated()?;
    let mut tx = pool.begin().await?;
    let inserted = append(&mut tx, playlist_id, &track).await?;
    if inserted && let Some(target) = target {
        let id:i64=sqlx::query_scalar("SELECT id FROM online_playlist_item WHERE playlist_id=? AND provider=? AND catalog_id=?")
            .bind(playlist_id).bind(&track.provider).bind(&track.catalog_id).fetch_one(&mut *tx).await?;
        move_online_inner(&mut tx, playlist_id, id, target).await?;
    }
    tx.commit().await?;
    Ok(inserted)
}
async fn remove_entry(
    conn: &mut SqliteConnection,
    playlist_id: i64,
    id: i64,
    position: i64,
) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM online_playlist_item WHERE playlist_id=? AND id=?")
        .bind(playlist_id)
        .bind(id)
        .execute(&mut *conn)
        .await?;
    sqlx::query("UPDATE playlist_item SET position=position-1 WHERE playlist_id=? AND position>?")
        .bind(playlist_id)
        .bind(position)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "UPDATE online_playlist_item SET position=position-1 WHERE playlist_id=? AND position>?",
    )
    .bind(playlist_id)
    .bind(position)
    .execute(conn)
    .await?;
    Ok(())
}

/// Read and mutate the same identity in a single transaction. Return true if
/// now present, false if removed. Nothing invokes playback/source APIs.
pub async fn toggle(
    pool: &SqlitePool,
    playlist_id: i64,
    track: OnlineTrackRef,
) -> sqlx::Result<bool> {
    let track = track.validated()?;
    let mut tx = pool.begin().await?;
    let existing:Option<(i64,i64)>=sqlx::query_as("SELECT id,position FROM online_playlist_item WHERE playlist_id=? AND provider=? AND catalog_id=?")
        .bind(playlist_id).bind(&track.provider).bind(&track.catalog_id).fetch_optional(&mut *tx).await?;
    let present = if let Some((id, position)) = existing {
        remove_entry(&mut tx, playlist_id, id, position).await?;
        false
    } else {
        append(&mut tx, playlist_id, &track).await?;
        true
    };
    tx.commit().await?;
    Ok(present)
}
pub async fn remove(pool: &SqlitePool, playlist_id: i64, id: i64) -> sqlx::Result<bool> {
    let mut tx = pool.begin().await?;
    let position: Option<i64> = sqlx::query_scalar(
        "SELECT position FROM online_playlist_item WHERE id=? AND playlist_id=?",
    )
    .bind(id)
    .bind(playlist_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(position) = position {
        remove_entry(&mut tx, playlist_id, id, position).await?;
    }
    tx.commit().await?;
    Ok(position.is_some())
}

pub async fn move_online(
    pool: &SqlitePool,
    playlist_id: i64,
    id: i64,
    new_position: i64,
) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    move_online_inner(&mut tx, playlist_id, id, new_position).await?;
    tx.commit().await?;
    Ok(())
}
async fn move_online_inner(
    conn: &mut SqliteConnection,
    playlist_id: i64,
    id: i64,
    new_position: i64,
) -> sqlx::Result<()> {
    let old: i64 = sqlx::query_scalar(
        "SELECT position FROM online_playlist_item WHERE id=? AND playlist_id=?",
    )
    .bind(id)
    .bind(playlist_id)
    .fetch_one(&mut *conn)
    .await?;
    let last:i64=sqlx::query_scalar("SELECT MAX(COALESCE((SELECT MAX(position) FROM playlist_item WHERE playlist_id=?1),0), COALESCE((SELECT MAX(position) FROM online_playlist_item WHERE playlist_id=?1),0))")
        .bind(playlist_id).fetch_one(&mut *conn).await?;
    let target = new_position.clamp(1, last.max(1));
    if old != target {
        let (lo, hi, delta) = if target < old {
            (target, old - 1, 1)
        } else {
            (old + 1, target, -1)
        };
        sqlx::query("UPDATE playlist_item SET position=position+? WHERE playlist_id=? AND position BETWEEN ? AND ?")
            .bind(delta).bind(playlist_id).bind(lo).bind(hi).execute(&mut *conn).await?;
        sqlx::query("UPDATE online_playlist_item SET position=position+? WHERE playlist_id=? AND position BETWEEN ? AND ?")
            .bind(delta).bind(playlist_id).bind(lo).bind(hi).execute(&mut *conn).await?;
        sqlx::query("UPDATE online_playlist_item SET position=? WHERE playlist_id=? AND id=?")
            .bind(target)
            .bind(playlist_id)
            .bind(id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// Batch local removal can leave gaps shared with catalog items. Snapshot the
/// combined identity order once, then update only positions that changed.
pub(crate) async fn renumber(conn: &mut SqliteConnection, playlist_id: i64) -> sqlx::Result<()> {
    let rows: Vec<(i64, i64, i64)> = sqlx::query_as(
        "SELECT 0 AS kind,id,position FROM playlist_item WHERE playlist_id=?1
         UNION ALL SELECT 1 AS kind,id,position FROM online_playlist_item WHERE playlist_id=?1
         ORDER BY position,kind,id",
    )
    .bind(playlist_id)
    .fetch_all(&mut *conn)
    .await?;
    for (index, (kind, id, old)) in rows.into_iter().enumerate() {
        let pos = index as i64 + 1;
        if old != pos {
            let sql = if kind == 0 {
                "UPDATE playlist_item SET position=? WHERE playlist_id=? AND id=?"
            } else {
                "UPDATE online_playlist_item SET position=? WHERE playlist_id=? AND id=?"
            };
            sqlx::query(sql)
                .bind(pos)
                .bind(playlist_id)
                .bind(id)
                .execute(&mut *conn)
                .await?;
        }
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Raw {
    kind: i64,
    id: i64,
    position: i64,
    track_id: Option<i64>,
    local_album_id: Option<i64>,
    location: Option<String>,
    provider: Option<String>,
    catalog_id: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    catalog_album_id: Option<String>,
    duration_ms: Option<i64>,
    artwork: Option<String>,
    qq_context: Option<String>,
}
/// One combined sort, with the existing local sort keys and stable item IDs.
pub async fn list(
    pool: &SqlitePool,
    playlist_id: i64,
    sort: PlaylistTrackSortMethod,
) -> sqlx::Result<Vec<MixedPlaylistRow>> {
    let order = match sort {
        PlaylistTrackSortMethod::Custom => "position,kind,id",
        PlaylistTrackSortMethod::TitleAsc => "title_sort COLLATE NOCASE ASC,kind,id",
        PlaylistTrackSortMethod::TitleDesc => "title_sort COLLATE NOCASE DESC,kind,id",
        PlaylistTrackSortMethod::ArtistAsc => {
            "artist_sort COLLATE NOCASE ASC,album_sort COLLATE NOCASE ASC,disc,track_no,kind,id"
        }
        PlaylistTrackSortMethod::ArtistDesc => {
            "artist_sort COLLATE NOCASE DESC,album_sort COLLATE NOCASE DESC,disc DESC,track_no DESC,kind,id"
        }
        PlaylistTrackSortMethod::AlbumAsc => "album_sort COLLATE NOCASE ASC,disc,track_no,kind,id",
        PlaylistTrackSortMethod::AlbumDesc => {
            "album_sort COLLATE NOCASE DESC,disc DESC,track_no DESC,kind,id"
        }
        PlaylistTrackSortMethod::DurationAsc => {
            "sort_duration ASC,title_sort COLLATE NOCASE ASC,kind,id"
        }
        PlaylistTrackSortMethod::DurationDesc => {
            "sort_duration DESC,title_sort COLLATE NOCASE ASC,kind,id"
        }
        PlaylistTrackSortMethod::RecentlyAdded => "created_at DESC,position,kind,id",
        PlaylistTrackSortMethod::RecentlyAddedAsc => "created_at ASC,position,kind,id",
    };
    let sql=format!("SELECT * FROM (
       SELECT 0 AS kind,p.id,p.position,t.id AS track_id,t.album_id AS local_album_id,t.location,
          NULL AS provider,NULL AS catalog_id,NULL AS title,NULL AS artist,NULL AS album,NULL AS catalog_album_id,
          NULL AS duration_ms,NULL AS artwork,NULL AS qq_context,t.title_sortable AS title_sort,al.artist_sort AS artist_sort,
          al.title_sortable AS album_sort,t.disc_number AS disc,t.track_number AS track_no,
          t.duration AS sort_duration,p.created_at
       FROM playlist_item p JOIN track t ON t.id=p.track_id LEFT JOIN album al ON al.id=t.album_id WHERE p.playlist_id=?1
       UNION ALL
       SELECT 1 AS kind,p.id,p.position,NULL,NULL,NULL,p.provider,p.catalog_id,p.title,p.artist,p.album,p.album_id,p.duration_ms,p.artwork,p.qq_context,
          p.title,p.artist,p.album,0,0,COALESCE(p.duration_ms/1000,0),p.created_at
       FROM online_playlist_item p WHERE p.playlist_id=?1
       ) ORDER BY {order}");
    let raw = sqlx::query_as::<_, Raw>(sqlx::AssertSqlSafe(sql))
        .bind(playlist_id)
        .fetch_all(pool)
        .await?;
    raw.into_iter()
        .map(|r| {
            let err = || sqlx::Error::Protocol("invalid mixed playlist row".into());
            if r.id <= 0 {
                return Err(err());
            }
            if r.kind == 0 {
                Ok(MixedPlaylistRow::Local {
                    row: PlaylistTrackRow {
                        playlist_item_id: r.id,
                        track_id: r.track_id.ok_or_else(err)?,
                        album_id: r.local_album_id.unwrap_or_default(),
                        location: r.location.ok_or_else(err)?,
                    },
                    position: r.position,
                })
            } else {
                let track = OnlineTrackRef {
                    provider: r.provider.ok_or_else(err)?,
                    catalog_id: r.catalog_id.ok_or_else(err)?,
                    title: r.title.ok_or_else(err)?,
                    artist: r.artist.unwrap_or_default(),
                    album: r.album.unwrap_or_default(),
                    album_id: r.catalog_album_id,
                    duration_ms: r.duration_ms,
                    artwork: r.artwork,
                    qq:r.qq_context.as_deref().and_then(QqTrackMetadata::parse_json),
                }
                .validated()?;
                Ok(MixedPlaylistRow::Catalog(OnlinePlaylistEntry {
                    id: r.id,
                    position: r.position,
                    track,
                }))
            }
        })
        .collect()
}

/// Local-only playlists retain their existing indexed query and prefetch path.
pub async fn list_for_view(
    pool: &SqlitePool,
    playlist_id: i64,
    sort: PlaylistTrackSortMethod,
) -> sqlx::Result<std::sync::Arc<Vec<MixedPlaylistRow>>> {
    if online_count(pool, playlist_id).await? == 0 {
        let local = crate::db::list_playlist_tracks_sorted(pool, playlist_id, sort).await?;
        return Ok(std::sync::Arc::new(
            local
                .iter()
                .cloned()
                .map(|row| MixedPlaylistRow::Local { row, position: 0 })
                .collect(),
        ));
    }
    list(pool, playlist_id, sort).await.map(std::sync::Arc::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        db,
        testing::{create_test_pool, seed_library},
    };
    fn track(id: &str, title: &str) -> OnlineTrackRef {
        OnlineTrackRef {
            provider: "kw".into(),
            catalog_id: id.into(),
            title: title.into(),
            artist: "Synthetic".into(),
            album: "Fixture".into(),
            album_id: Some("6".into()),
            duration_ms: Some(2000),
            artwork: None,
            qq:None,
        }
    }
    #[tokio::test]
    async fn qq_schema_upgrade_keeps_existing_ids_positions_and_deleted_high_water() {
        use sqlx::Connection;
        let mut db=SqliteConnection::connect("sqlite::memory:").await.unwrap();
        sqlx::raw_sql("PRAGMA foreign_keys=ON; CREATE TABLE playlist(id INTEGER PRIMARY KEY); INSERT INTO playlist VALUES(1);")
            .execute(&mut db).await.unwrap();
        for sql in [include_str!("../../../migrations/20261226000000_saved_catalog_collection.sql"),
                    include_str!("../../../migrations/20261226000100_online_playlist_item.sql")] {
            sqlx::raw_sql(sql).execute(&mut db).await.unwrap();
        }
        sqlx::raw_sql("INSERT INTO online_playlist_item(id,playlist_id,provider,catalog_id,title,position) VALUES(10,1,'kw','1','old',7),(44,1,'wy','2','gone',8);
            DELETE FROM online_playlist_item WHERE id=44;
            INSERT INTO saved_catalog_collection(id,provider,category,catalog_id,title,position) VALUES(8,'wy','album','1','old',3),(30,'kw','album','2','gone',4);
            DELETE FROM saved_catalog_collection WHERE id=30;")
            .execute(&mut db).await.unwrap();
        sqlx::raw_sql(include_str!("../../../migrations/20261226000300_qq_catalog_identity.sql"))
            .execute(&mut db).await.unwrap();
        let old=sqlx::query_as::<_,(i64,String,i64,Option<String>)>("SELECT id,title,position,qq_context FROM online_playlist_item")
            .fetch_one(&mut db).await.unwrap();
        assert_eq!(old,(10,"old".to_owned(),7,None));
        let saved=sqlx::query_as::<_,(i64,String,i64)>("SELECT id,title,position FROM saved_catalog_collection")
            .fetch_one(&mut db).await.unwrap();
        assert_eq!(saved,(8,"old".to_owned(),3));
        let q=sqlx::query("INSERT INTO online_playlist_item(playlist_id,provider,catalog_id,title,position) VALUES(1,'tx','SongMid','qq',9)")
            .execute(&mut db).await.unwrap();
        assert_eq!(q.last_insert_rowid(),45);
        let q=sqlx::query("INSERT INTO saved_catalog_collection(provider,category,catalog_id,title,position) VALUES('tx','album','AlbumMid','qq',10)")
            .execute(&mut db).await.unwrap();
        assert_eq!(q.last_insert_rowid(),31);
        let foreign_errors=sqlx::query("PRAGMA foreign_key_check").fetch_all(&mut db).await.unwrap();
        assert!(foreign_errors.is_empty());
        sqlx::query("DELETE FROM playlist WHERE id=1").execute(&mut db).await.unwrap();
        assert_eq!(sqlx::query_scalar::<_,i64>("SELECT COUNT(*) FROM online_playlist_item")
            .fetch_one(&mut db).await.unwrap(),0);
    }

    #[tokio::test]
    async fn qq_typed_metadata_survives_real_mixed_playlist_without_media_url() {
        let (_dir,pool)=create_test_pool("qq-mixed-playlist").await;
        seed_library(&pool,1,5,1).await;
        let mut item=track("SongMidQq","fixture");
        item.provider="tx".into();item.album_id=Some("AlbumMid".into());
        item.artwork=Some("https://y.gtimg.cn/music/photo_new/T002R500x500M000AlbumMid.jpg".into());
        item.qq=Some(QqTrackMetadata{song_id:123,media_mid:"MediaMid".into(),quality_sizes:[100,200,400,0]});
        assert!(add(&pool,1,item.clone()).await.unwrap());
        let rows=list(&pool,1,PlaylistTrackSortMethod::Custom).await.unwrap();
        assert!(rows.iter().any(|row|matches!(row,MixedPlaylistRow::Catalog(r) if r.track==item)));
        assert_eq!(playlist_ids(&pool,"tx","SongMidQq").await.unwrap(),vec![1]);
        let stored:String=sqlx::query_scalar("SELECT qq_context FROM online_playlist_item WHERE provider='tx'").fetch_one(&pool).await.unwrap();
        assert!(!stored.contains("https")&&!stored.contains("cookie"));
        assert!(QqTrackMetadata::parse_json(r#"{"song_id":1,"media_mid":"https://evil.invalid","quality_sizes":[0,0,0,0]}"#).is_none());
        let mut incomplete=item.clone(); incomplete.catalog_id="SongMidQq2".into();incomplete.qq=None;
        assert!(add(&pool,1,incomplete.clone()).await.unwrap());
        incomplete.qq=item.qq.clone();
        assert!(!add(&pool,1,incomplete.clone()).await.unwrap());
        assert!(list(&pool,1,PlaylistTrackSortMethod::Custom).await.unwrap().iter()
            .any(|row|matches!(row,MixedPlaylistRow::Catalog(r) if r.track==incomplete)));
    }

    #[tokio::test]
    async fn mixed_order_and_identity_survive_local_insert_move_remove_and_rename() {
        let (_dir, pool) = create_test_pool("mixed-playlist").await;
        seed_library(&pool, 1, 5, 1).await;
        let playlist = 1;
        let l0 = db::add_playlist_item(&pool, playlist, 1).await.unwrap();
        assert!(toggle(&pool, playlist, track("61", "one")).await.unwrap());
        let l1 = db::add_playlist_item(&pool, playlist, 2).await.unwrap();
        assert!(add(&pool, playlist, track("62", "two")).await.unwrap());
        assert!(!add(&pool, playlist, track("62", "other")).await.unwrap());
        let rows = list(&pool, playlist, PlaylistTrackSortMethod::Custom)
            .await
            .unwrap();
        assert_eq!(
            rows.iter().map(|r| r.position()).collect::<Vec<_>>(),
            vec![1, 2, 3, 4]
        );
        let r1 = match &rows[1] {
            MixedPlaylistRow::Catalog(x) => x.id,
            _ => panic!(),
        };
        assert_eq!(rows[0].selection_key(), l0);
        assert_eq!(rows[2].selection_key(), l1);
        assert_eq!(
            db::get_playlist(&pool, playlist).await.unwrap().track_count,
            4
        );
        move_online(&pool, playlist, r1, 4).await.unwrap();
        db::move_playlist_item(&pool, l1, 1).await.unwrap();
        let rows = list(&pool, playlist, PlaylistTrackSortMethod::Custom)
            .await
            .unwrap();
        assert_eq!(rows[0].selection_key(), l1);
        assert_eq!(rows[3].selection_key(), -r1);
        db::remove_tracks_from_playlist(&pool, playlist, &[1])
            .await
            .unwrap();
        assert_eq!(
            list(&pool, playlist, PlaylistTrackSortMethod::Custom)
                .await
                .unwrap()
                .iter()
                .map(|r| r.position())
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert!(!toggle(&pool, playlist, track("61", "one")).await.unwrap());
        assert!(!contains(&pool, playlist, "kw", "61").await.unwrap());
        assert_eq!(
            db::get_playlist(&pool, playlist).await.unwrap().track_count,
            2
        );
        assert!(
            add_at(&pool, playlist, track("63", "A first"), Some(1))
                .await
                .unwrap()
        );
        assert!(
            !add_at(&pool, playlist, track("63", "duplicate"), Some(3))
                .await
                .unwrap()
        );
        let rows = list(&pool, playlist, PlaylistTrackSortMethod::Custom)
            .await
            .unwrap();
        assert!(matches!(&rows[0],MixedPlaylistRow::Catalog(row) if row.track.catalog_id=="63"));
        assert_eq!(
            rows.iter().map(|r| r.position()).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        sqlx::query("UPDATE track SET album_id=NULL WHERE id=2")
            .execute(&pool)
            .await
            .unwrap();
        let rows = list(&pool, playlist, PlaylistTrackSortMethod::TitleAsc)
            .await
            .unwrap();
        assert!(rows.iter().any(|row| {
            row.local()
                .is_some_and(|l| l.track_id == 2 && l.album_id == 0)
        }));
        let copy = create_with_online(&pool, "Mixed copy", track("64", "Copy"))
            .await
            .unwrap();
        assert!(contains(&pool, copy, "kw", "64").await.unwrap());
        db::delete_playlist(&pool, copy).await.unwrap();
        assert_eq!(online_count(&pool, copy).await.unwrap(), 0);
    }
    #[test]
    fn identity_and_artwork_are_not_media_authority() {
        assert!(
            track("https://fake.invalid/media", "bad")
                .validated()
                .is_err()
        );
        let mut x = track("1", "\u{202e}title");
        x.artwork = Some("https://img1.kuwo.cn/star/albumcover/a.jpg?signature=secret".into());
        let x = x.validated().unwrap();
        assert_eq!(x.title, "title");
        assert!(x.artwork.is_none());
        assert!(valid_identity("bili", "BV1abcdefgh0_44"));
        assert!(!valid_identity("bili", "BV1abcdefgh0_0"));
    }
}
