//! Ordered playlist entries for verified catalog tracks. No local Track,
//! signed media URL, source selection, cookie, or playback authority is stored.
use crate::db::{PlaylistTrackRow, PlaylistTrackSortMethod};
use sqlx::{SqliteConnection, SqlitePool};
use meliora_core::catalog_fields::CatalogSourceFields;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OnlineTrackRef {
    pub provider: String,
    pub catalog_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: Option<String>,
    pub duration_ms: Option<i64>,
    pub artwork: Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub source_fields:Option<CatalogSourceFields>,
}

fn positive_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|b| b.is_ascii_digit())
        && id.bytes().any(|b| b != b'0')
}

fn valid_identity(provider: &str, id: &str) -> bool {
    match provider {
        "kw" | "wy" | "mg" => positive_id(id),
        "tx" => meliora_core::catalog_fields::qq_mid(id),
        "kg"=>positive_id(id)||meliora_core::catalog_fields::kugou_hash(id),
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
        "y.gtimg.cn" if meliora_core::catalog_fields::qq_cover_path(path) => {},
        "d.musicapp.migu.cn" if meliora_core::catalog_fields::migu_cover_path(path)=>{},
        host @ ("imge.kugou.com"|"c1.kgimg.com") if meliora_core::catalog_fields::kugou_cover_path(host,path)=>{},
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
        if self.source_fields.as_ref().is_some_and(|fields|!fields.valid_for(&self.provider,&self.catalog_id)){return Err(sqlx::Error::Protocol("invalid typed catalog fields".into()));}
        self.title = display(&self.title);
        if self.title.is_empty() {
            return Err(sqlx::Error::Protocol("empty catalog title".into()));
        }
        self.artist = display(&self.artist);
        self.album = display(&self.album);
        self.album_id = self.album_id.filter(|v| {
            if self.provider == "tx" { meliora_core::catalog_fields::qq_mid(v) } else { positive_id(v) }
        });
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
    let source_fields=track.source_fields.as_ref().map(serde_json::to_string).transpose().map_err(|_|sqlx::Error::Protocol("invalid catalog fields".into()))?;
    let result=sqlx::query("INSERT INTO online_playlist_item (playlist_id,provider,catalog_id,title,artist,album,album_id,duration_ms,artwork,source_fields,position)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,MAX(
        COALESCE((SELECT MAX(position) FROM playlist_item WHERE playlist_id=?1),0),
        COALESCE((SELECT MAX(position) FROM online_playlist_item WHERE playlist_id=?1),0))+1)
        ON CONFLICT(playlist_id,provider,catalog_id) DO NOTHING")
        .bind(playlist_id).bind(&track.provider).bind(&track.catalog_id).bind(&track.title).bind(&track.artist)
        .bind(&track.album).bind(&track.album_id).bind(track.duration_ms).bind(&track.artwork).bind(source_fields).execute(conn).await?;
    Ok(result.rows_affected() == 1)
}
/// Add-only Now Playing favorite choice, bound to the same playlist snapshot
/// the user saw. Revalidate within the append transaction, including rowid reuse.
pub async fn add_favorite(pool:&SqlitePool,expected:&crate::types::Playlist,track:OnlineTrackRef)->sqlx::Result<bool>{
    let track=track.validated()?;let mut tx=pool.begin().await?;
    let id=crate::db::verify_favorite_playlist(&mut tx,expected).await?;
    let inserted=append(&mut tx,id,&track).await?;tx.commit().await?;Ok(inserted)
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
    source_fields:Option<String>,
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
          NULL AS duration_ms,NULL AS artwork,NULL AS source_fields,t.title_sortable AS title_sort,al.artist_sort AS artist_sort,
          al.title_sortable AS album_sort,t.disc_number AS disc,t.track_number AS track_no,
          t.duration AS sort_duration,p.created_at
       FROM playlist_item p JOIN track t ON t.id=p.track_id LEFT JOIN album al ON al.id=t.album_id WHERE p.playlist_id=?1
       UNION ALL
       SELECT 1 AS kind,p.id,p.position,NULL,NULL,NULL,p.provider,p.catalog_id,p.title,p.artist,p.album,p.album_id,p.duration_ms,p.artwork,p.source_fields,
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
                let source_fields=r.source_fields.as_deref().map(|raw|{
                    if raw.len()>1024{return Err(err());}serde_json::from_str::<CatalogSourceFields>(raw).map_err(|_|err())
                }).transpose()?;
                let track = OnlineTrackRef {source_fields,
                    provider: r.provider.ok_or_else(err)?,
                    catalog_id: r.catalog_id.ok_or_else(err)?,
                    title: r.title.ok_or_else(err)?,
                    artist: r.artist.unwrap_or_default(),
                    album: r.album.unwrap_or_default(),
                    album_id: r.catalog_album_id,
                    duration_ms: r.duration_ms,
                    artwork: r.artwork,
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


/// Narrow snapshot of actual searchable fields, keyed by stable playlist entry
/// (local positive, catalog negative). No file paths, artwork or media requests.
pub async fn filter_fields(
    pool: &SqlitePool,
    playlist_id: i64,
) -> sqlx::Result<Vec<(i64, String, String, String)>> {
    sqlx::query_as(
        "SELECT pi.id,t.title,COALESCE(NULLIF(TRIM(t.artist_names),''),a.artist_display_override,''),COALESCE(a.title,'')
         FROM playlist_item pi JOIN track t ON t.id=pi.track_id
         LEFT JOIN album a ON a.id=t.album_id WHERE pi.playlist_id=?1
         UNION ALL SELECT -id,title,COALESCE(artist,''),COALESCE(album,'')
         FROM online_playlist_item WHERE playlist_id=?1",
    )
    .bind(playlist_id)
    .fetch_all(pool)
    .await
}

/// Reorder a stable entry relative to another stable entry in the complete
/// playlist, not relative to the currently filtered indices. Both positions
/// are read in the same transaction; hidden entries retain relative order.
pub async fn move_relative(
    pool: &SqlitePool,
    playlist_id: i64,
    source: i64,
    anchor: i64,
    after: bool,
) -> sqlx::Result<bool> {
    if source == anchor || source == 0 || anchor == 0 {
        return Ok(false);
    }
    async fn position(
        conn: &mut SqliteConnection,
        playlist_id: i64,
        key: i64,
    ) -> sqlx::Result<Option<i64>> {
        let id = key.checked_abs().ok_or_else(|| sqlx::Error::Protocol("invalid playlist key".into()))?;
        let stmt = if key > 0 {
            "SELECT position FROM playlist_item WHERE playlist_id=? AND id=?"
        } else {
            "SELECT position FROM online_playlist_item WHERE playlist_id=? AND id=?"
        };
        sqlx::query_scalar(stmt).bind(playlist_id).bind(id).fetch_optional(conn).await
    }
    let mut tx = pool.begin().await?;
    let Some(old) = position(&mut tx, playlist_id, source).await? else {return Ok(false)};
    let Some(anchor) = position(&mut tx, playlist_id, anchor).await? else {return Ok(false)};
    // Move directly adjacent to the actual anchor, adjusted for removal.
    let target = anchor.saturating_add(i64::from(after)).saturating_sub(i64::from(old < anchor));
    if old == target {return Ok(false)}
    let (lo, hi, delta) = if target < old {(target,old-1,1)} else {(old+1,target,-1)};
    for stmt in [
        "UPDATE playlist_item SET position=position+? WHERE playlist_id=? AND position BETWEEN ? AND ?",
        "UPDATE online_playlist_item SET position=position+? WHERE playlist_id=? AND position BETWEEN ? AND ?",
    ] {
        sqlx::query(stmt).bind(delta).bind(playlist_id).bind(lo).bind(hi).execute(&mut *tx).await?;
    }
    let stmt=if source>0 {
        "UPDATE playlist_item SET position=? WHERE playlist_id=? AND id=?"
    }else{
        "UPDATE online_playlist_item SET position=? WHERE playlist_id=? AND id=?"
    };
    sqlx::query(stmt).bind(target).bind(playlist_id).bind(source.abs()).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(true)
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
        OnlineTrackRef {source_fields:None,
            provider: "kw".into(),
            catalog_id: id.into(),
            title: title.into(),
            artist: "Synthetic".into(),
            album: "Fixture".into(),
            album_id: Some("6".into()),
            duration_ms: Some(2000),
            artwork: None,
        }
    }
    #[tokio::test]
    async fn kugou_public_fields_roundtrip_in_actual_playlist_database(){
        use meliora_core::catalog_fields::{CatalogSourceFields,KugouFields};
        let(_dir,pool)=create_test_pool("kg-catalog-fields").await;let mut row=track("42","Synthetic KG");row.provider="kg".into();
        row.source_fields=Some(CatalogSourceFields::Kugou(KugouFields::new("0123456789abcdef0123456789abcdef".into(),Some("42".into()),Some("81".into()),None,None,None).unwrap()));
        let id=create_with_online(&pool,"Synthetic KG playlist",row.clone()).await.unwrap();let rows=list(&pool,id,PlaylistTrackSortMethod::Custom).await.unwrap();
        let MixedPlaylistRow::Catalog(got)=&rows[0] else{panic!("expected catalog track")};assert_eq!(got.track,row);
        let mut invalid=row.clone();invalid.catalog_id="43".into();assert!(invalid.validated().is_err());let mut wrong=row;wrong.provider="wy".into();assert!(wrong.validated().is_err());
    }
    #[tokio::test]
    async fn migu_public_fields_roundtrip_in_actual_playlist_database(){
        use meliora_core::catalog_fields::{CatalogSourceFields,MiguFields};
        let(_dir,pool)=create_test_pool("mg-catalog-fields").await;let mut row=track("1234567890","Synthetic MG");row.provider="mg".into();
        row.source_fields=Some(CatalogSourceFields::Migu(MiguFields::new(row.catalog_id.clone(),"123456ABCD1".into()).unwrap()));
        row.artwork=Some("https://d.musicapp.migu.cn/data/oss/resource/cover.png".into());
        let id=create_with_online(&pool,"Synthetic MG playlist",row.clone()).await.unwrap();let rows=list(&pool,id,PlaylistTrackSortMethod::Custom).await.unwrap();
        let MixedPlaylistRow::Catalog(got)=&rows[0]else{panic!("expected catalog track")};assert_eq!(got.track,row);
        let mut invalid=row.clone();invalid.catalog_id="43".into();assert!(invalid.validated().is_err());let mut wrong=row;wrong.provider="wy".into();assert!(wrong.validated().is_err());
    }
    #[tokio::test]
    async fn qq_typed_metadata_roundtrips_in_mixed_playlist() {
        use meliora_core::catalog_fields::QqFields;
        let (_dir, pool) = create_test_pool("qq-catalog-fields").await;
        let mut row = track("SongMid", "Synthetic QQ");
        row.provider = "tx".into();
        row.album_id = Some("AlbumMid".into());
        row.artwork = Some("https://y.gtimg.cn/music/photo_new/T002R500x500M000AlbumMid.jpg".into());
        row.source_fields = Some(CatalogSourceFields::Qq(QqFields {
            song_mid: row.catalog_id.clone(), song_id: 456, media_mid: "MediaMid".into(),
            quality_sizes: [100, 0, 300, 0],
        }));
        let id = create_with_online(&pool, "Synthetic QQ", row.clone()).await.unwrap();
        let rows = list(&pool, id, PlaylistTrackSortMethod::Custom).await.unwrap();
        let MixedPlaylistRow::Catalog(stored) = &rows[0] else { panic!("expected QQ track") };
        assert_eq!(stored.track, row);
        let mut wrong_id = row.clone();
        wrong_id.catalog_id = "DifferentMid".into();
        assert!(wrong_id.validated().is_err());
        row.provider = "kg".into();
        assert!(row.validated().is_err());
    }
    #[tokio::test]
    async fn provider_schema_upgrade_preserves_existing_ids_and_highwater(){
        use sqlx::Connection;let mut conn=SqliteConnection::connect("sqlite::memory:").await.unwrap();
        for query in ["PRAGMA foreign_keys=ON","CREATE TABLE playlist(id INTEGER PRIMARY KEY)","INSERT INTO playlist VALUES(1)"]{sqlx::query(query).execute(&mut conn).await.unwrap();}
        for migration in [include_str!("../../../migrations/20261226000000_saved_catalog_collection.sql"),include_str!("../../../migrations/20261226000100_online_playlist_item.sql")]{sqlx::raw_sql(migration).execute(&mut conn).await.unwrap();}
        for i in 1..=5i64{sqlx::query("INSERT INTO online_playlist_item(playlist_id,provider,catalog_id,title,position) VALUES(1,'wy',?,'test',?)").bind(i.to_string()).bind(i).execute(&mut conn).await.unwrap();sqlx::query("INSERT INTO saved_catalog_collection(provider,category,catalog_id,title,position) VALUES('kw','album',?,'test',?)").bind(i.to_string()).bind(i).execute(&mut conn).await.unwrap();}
        sqlx::query("DELETE FROM online_playlist_item WHERE id>2").execute(&mut conn).await.unwrap();sqlx::query("DELETE FROM saved_catalog_collection").execute(&mut conn).await.unwrap();
        sqlx::raw_sql(include_str!("../../../migrations/20261227000002_kugou_catalog.sql")).execute(&mut conn).await.unwrap();
        let row:Vec<(i64,i64)>=sqlx::query_as("SELECT id,position FROM online_playlist_item ORDER BY id").fetch_all(&mut conn).await.unwrap();assert_eq!(row,vec![(1,1),(2,2)]);
        let a=sqlx::query("INSERT INTO online_playlist_item(playlist_id,provider,catalog_id,title,position) VALUES(1,'kg','42','test',3)").execute(&mut conn).await.unwrap();assert_eq!(a.last_insert_rowid(),6);
        let b=sqlx::query("INSERT INTO saved_catalog_collection(provider,category,catalog_id,title,position) VALUES('kg','album','42','test',3)").execute(&mut conn).await.unwrap();assert_eq!(b.last_insert_rowid(),6);
        sqlx::query("UPDATE online_playlist_item SET source_fields='synthetic-preserved' WHERE id=6").execute(&mut conn).await.unwrap();
        sqlx::raw_sql(include_str!("../../../migrations/20261227000003_migu_catalog.sql")).execute(&mut conn).await.unwrap();
        let fields:Option<String>=sqlx::query_scalar("SELECT source_fields FROM online_playlist_item WHERE id=6").fetch_one(&mut conn).await.unwrap();assert_eq!(fields.as_deref(),Some("synthetic-preserved"));
        let mg=sqlx::query("INSERT INTO online_playlist_item(playlist_id,provider,catalog_id,title,position) VALUES(1,'mg','123','test',4)").execute(&mut conn).await.unwrap();assert_eq!(mg.last_insert_rowid(),7);
        let mg=sqlx::query("INSERT INTO saved_catalog_collection(provider,category,catalog_id,title,position) VALUES('mg','album','123','test',4)").execute(&mut conn).await.unwrap();assert_eq!(mg.last_insert_rowid(),7);
        sqlx::query("UPDATE online_playlist_item SET source_fields='mg-preserved' WHERE id=7").execute(&mut conn).await.unwrap();
        sqlx::query("UPDATE sqlite_sequence SET seq=20 WHERE name IN ('online_playlist_item','saved_catalog_collection')").execute(&mut conn).await.unwrap();
        sqlx::raw_sql(include_str!("../../../migrations/20261227000004_qq_catalog.sql")).execute(&mut conn).await.unwrap();
        let rows: Vec<(i64, i64, String)> = sqlx::query_as("SELECT id,position,source_fields FROM online_playlist_item WHERE id>=6 ORDER BY id").fetch_all(&mut conn).await.unwrap();
        assert_eq!(rows, vec![(6,3,"synthetic-preserved".into()), (7,4,"mg-preserved".into())]);
        let qq = sqlx::query("INSERT INTO online_playlist_item(playlist_id,provider,catalog_id,title,position) VALUES(1,'tx','SongMid','test',5)").execute(&mut conn).await.unwrap();
        assert_eq!(qq.last_insert_rowid(),21);
        let qq = sqlx::query("INSERT INTO saved_catalog_collection(provider,category,catalog_id,title,position) VALUES('tx','album','AlbumMid','test',5)").execute(&mut conn).await.unwrap();
        assert_eq!(qq.last_insert_rowid(),21);
        sqlx::query("DELETE FROM playlist WHERE id=1").execute(&mut conn).await.unwrap();let n:i64=sqlx::query_scalar("SELECT COUNT(*) FROM online_playlist_item").fetch_one(&mut conn).await.unwrap();assert_eq!(n,0);assert!(sqlx::query("PRAGMA foreign_key_check").fetch_all(&mut conn).await.unwrap().is_empty());
    }
    #[tokio::test]
    async fn now_playing_online_favorite_is_add_only_and_refuses_stale_playlist() {
        let (_dir,pool)=create_test_pool("now-playing-online-favorite").await;
        let id=create_with_online(&pool,"Synthetic online favorites",track("61","one")).await.unwrap();
        let snapshot=db::get_playlist(&pool,id).await.unwrap();
        assert!(!add_favorite(&pool,&snapshot,track("61","one")).await.unwrap());
        assert!(contains(&pool,id,"kw","61").await.unwrap());
        sqlx::query("UPDATE playlist SET name='Renamed online' WHERE id=?").bind(id).execute(&pool).await.unwrap();
        assert!(add_favorite(&pool,&snapshot,track("62","two")).await.is_err());
        let current=db::get_playlist(&pool,id).await.unwrap();
        assert!(add_favorite(&pool,&current,track("62","two")).await.unwrap());
        assert_eq!(list(&pool,id,PlaylistTrackSortMethod::Custom).await.unwrap().len(),2);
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

    #[tokio::test]
    async fn filtered_relative_moves_preserve_hidden_entries_and_same_title_identity() {
        let (_dir,pool)=create_test_pool("filtered-playlist-relative").await;
        seed_library(&pool,1,5,1).await;
        let pl=1;
        let a=db::add_playlist_item(&pool,pl,1).await.unwrap();
        assert!(add(&pool,pl,track("61","Hidden catalog")).await.unwrap());
        let b=db::add_playlist_item(&pool,pl,2).await.unwrap();
        // Current product deduplicates the exact same track ID; the fixture
        // exercises same-title *different* local files with distinct entries.
        sqlx::query("UPDATE track SET title=(SELECT title FROM track WHERE id=1) WHERE id=3").execute(&pool).await.unwrap();
        let dup=db::add_playlist_item(&pool,pl,3).await.unwrap();
        assert!(add(&pool,pl,track("62","Visible catalog")).await.unwrap());
        let rows=list(&pool,pl,PlaylistTrackSortMethod::Custom).await.unwrap();
        let hidden=rows[1].selection_key();
        let visible=rows[4].selection_key();
        assert_ne!(a,dup);
        let fields=filter_fields(&pool,pl).await.unwrap();
        assert_eq!(fields.len(),5);
        assert_eq!(fields.iter().find(|x|x.0==hidden).unwrap().1,"Hidden catalog");
        assert_eq!(fields.iter().find(|x|x.0==a).unwrap().1,fields.iter().find(|x|x.0==dup).unwrap().1);
        assert!(move_relative(&pool,pl,dup,a,false).await.unwrap());
        let keys=|rows:Vec<MixedPlaylistRow>| {
            assert_eq!(rows.iter().map(MixedPlaylistRow::position).collect::<Vec<_>>(),vec![1,2,3,4,5]);
            rows.iter().map(MixedPlaylistRow::selection_key).collect::<Vec<_>>()
        };
        assert_eq!(keys(list(&pool,pl,PlaylistTrackSortMethod::Custom).await.unwrap()),vec![dup,a,hidden,b,visible]);
        assert!(move_relative(&pool,pl,a,visible,true).await.unwrap());
        assert_eq!(keys(list(&pool,pl,PlaylistTrackSortMethod::Custom).await.unwrap()),vec![dup,hidden,b,visible,a]);
        assert!(move_relative(&pool,pl,visible,dup,false).await.unwrap());
        assert_eq!(keys(list(&pool,pl,PlaylistTrackSortMethod::Custom).await.unwrap()),vec![visible,dup,hidden,b,a]);
        assert!(!move_relative(&pool,pl,visible,dup,false).await.unwrap());
        assert!(!move_relative(&pool,pl,a,-99999,false).await.unwrap());
        assert!(!move_relative(&pool,pl,99999,a,true).await.unwrap());
        assert_eq!(keys(list(&pool,pl,PlaylistTrackSortMethod::Custom).await.unwrap()),vec![visible,dup,hidden,b,a]);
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
