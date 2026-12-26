//! Original CollectionService::toggleSaved local collection snapshot.
//! A favorite artist/album is a normal editable playlist with a private
//! stable source identity. Never modify the liked-songs playlist.
use sqlx::{SqlitePool,SqliteConnection,Sqlite,QueryBuilder};
use std::collections::{HashMap,HashSet};

#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub enum LocalCollectionKey{Artist(i64),Album(i64)}
impl LocalCollectionKey{
    fn id(self)->i64{match self{Self::Artist(id)|Self::Album(id)=>id}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct SaveOutcome{
    pub playlist_id:Option<i64>,
    pub created:Option<i64>,
    pub removed:Option<i64>,
}
pub async fn list_saved(pool:&SqlitePool)->sqlx::Result<HashMap<LocalCollectionKey,i64>>{
    let rows:Vec<(i64,Option<i64>,Option<i64>)>=sqlx::query_as(
        "SELECT playlist_id,artist_id,album_id FROM saved_local_collection"
    ).fetch_all(pool).await?;
    rows.into_iter().map(|(playlist_id,artist,album)|{
        let key=match (artist,album){
            (Some(id),None) if id>0=>LocalCollectionKey::Artist(id),
            (None,Some(id)) if id>0=>LocalCollectionKey::Album(id),
            _=>return Err(sqlx::Error::Protocol("invalid saved local collection".into())),
        };
        Ok((key,playlist_id))
    }).collect()
}
async fn saved(conn:&mut SqliteConnection,key:LocalCollectionKey)->sqlx::Result<Option<i64>>{
    let sql=match key{
        LocalCollectionKey::Artist(_)=>"SELECT playlist_id FROM saved_local_collection WHERE artist_id=?",
        LocalCollectionKey::Album(_)=>"SELECT playlist_id FROM saved_local_collection WHERE album_id=?",
    };
    sqlx::query_scalar(sql).bind(key.id()).fetch_optional(conn).await
}
/// Idempotent explicit state, keyed by actual local artist/album id, not name.
/// Existing manually created playlists or liked songs cannot be overwritten.
/// On a name collision, use a human-labeled disambiguation suffix only.
pub async fn set_saved(pool:&SqlitePool,key:LocalCollectionKey,desired:bool,tracks:&[i64],
    fallback_title:&str,kind_label:&str)->sqlx::Result<SaveOutcome>{
    if key.id()<=0{return Err(sqlx::Error::Protocol("invalid local collection id".into()));}
    let mut tx=pool.begin().await?;
    let existing=saved(&mut tx,key).await?;
    if desired&&existing.is_some(){return Ok(SaveOutcome{playlist_id:existing,created:None,removed:None});}
    if !desired{
        if let Some(id)=existing{
            // Delete only the mapped ordinary playlist. No source media,
            // individual liked tracks, or unrelated list is removed.
            let removed=sqlx::query("DELETE FROM playlist WHERE id=? AND type=0")
                .bind(id).execute(&mut *tx).await?.rows_affected();
            if removed!=1{return Err(sqlx::Error::Protocol("saved collection is not an editable playlist".into()));}
            tx.commit().await?;
        }
        return Ok(SaveOutcome{playlist_id:None,created:None,removed:existing});
    }
    let name: String=sqlx::query_scalar(match key{
        LocalCollectionKey::Artist(_)=>"SELECT name FROM artist WHERE id=?",
        LocalCollectionKey::Album(_)=>"SELECT title FROM album WHERE id=?",
    }).bind(key.id()).fetch_one(&mut *tx).await?;
    let title=if name.trim().is_empty(){fallback_title.trim()}else{name.trim()};
    if title.is_empty()||kind_label.trim().is_empty(){return Err(sqlx::Error::Protocol("invalid local collection title".into()));}
    let mut pid=None;
    for ordinal in 0..1000u32{
        let candidate=match ordinal{
            0=>title.to_owned(),
            1=>format!("{title} · {kind_label}"),
            n=>format!("{title} · {kind_label} {n}"),
        };
        let created:Option<i64>=sqlx::query_scalar(
            "INSERT INTO playlist(name,position,type)
             VALUES(?1,MAX(COALESCE((SELECT MAX(position) FROM playlist),0),
                           COALESCE((SELECT MAX(position) FROM saved_catalog_collection),0))+1,0)
             ON CONFLICT(name) DO NOTHING RETURNING id"
        ).bind(candidate).fetch_optional(&mut *tx).await?;
        if created.is_some(){pid=created;break;}
    }
    let id=pid.ok_or_else(||sqlx::Error::Protocol("could not allocate distinct favorite playlist name".into()))?;
    let mut seen=HashSet::new();
    let mut ordered=Vec::with_capacity(tracks.len());
    for &track in tracks{
        if track<=0{return Err(sqlx::Error::Protocol("invalid local track id".into()));}
        if seen.insert(track){ordered.push((track,ordered.len() as i64+1));}
    }
    // One transaction with bounded bind batches, not one UI/background
    // round-trip per song. All positions and the favorite mapping commit together.
    for chunk in ordered.chunks(256){
        let mut insert=QueryBuilder::<Sqlite>::new("INSERT INTO playlist_item(playlist_id,track_id,position) ");
        insert.push_values(chunk,|mut q,(track,position)|{q.push_bind(id).push_bind(*track).push_bind(*position);});
        insert.build().execute(&mut *tx).await?;
    }
    let query=match key{
        LocalCollectionKey::Artist(_)=>"INSERT INTO saved_local_collection(playlist_id,artist_id) VALUES(?,?)",
        LocalCollectionKey::Album(_)=>"INSERT INTO saved_local_collection(playlist_id,album_id) VALUES(?,?)",
    };
    sqlx::query(query).bind(id).bind(key.id()).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(SaveOutcome{playlist_id:Some(id),created:Some(id),removed:None})
}
#[cfg(test)]
mod tests{
    use super::{LocalCollectionKey, list_saved,set_saved};
    use crate::{db,testing::{create_test_pool,seed_library}};
    #[tokio::test]
    async fn distinct_local_favorite_snapshots_keep_edits_and_song_likes(){
        let (_dir,pool)=create_test_pool("local-collection-favorite").await;
        seed_library(&pool,2,5,2).await;
        use LocalCollectionKey::{Artist,Album};
        let artist: String=sqlx::query_scalar("SELECT name FROM artist WHERE id=1").fetch_one(&pool).await.unwrap();
        let manual=db::create_playlist(&pool,&artist).await.unwrap();
        let a=set_saved(&pool,Artist(1),true,&[7,5,6,5],"Unknown Artist","Artist").await.unwrap().playlist_id.unwrap();
        assert_ne!(manual,a);assert_ne!(a,1);
        assert_eq!(db::get_playlist(&pool,a).await.unwrap().name.0.as_ref(),format!("{artist} · Artist"));
        let track_ids=|rows: std::sync::Arc<Vec<db::PlaylistTrackRow>>|rows.iter().map(|r|r.track_id).collect::<Vec<_>>();
        assert_eq!(track_ids(db::list_playlist_tracks(&pool,a).await.unwrap()),vec![7,5,6]);
        let b=set_saved(&pool,Album(1),true,&[6,5],"Unknown Album","Album").await.unwrap().playlist_id.unwrap();
        assert_ne!(a,b);
        let all=list_saved(&pool).await.unwrap();assert_eq!(all.get(&Artist(1)),Some(&a));assert_eq!(all.get(&Album(1)),Some(&b));
        db::rename_playlist(&pool,a,"Renamed artist favorite").await.unwrap();
        db::add_playlist_item(&pool,a,8).await.unwrap();
        let again=set_saved(&pool,Artist(1),true,&[9],"Unknown Artist","Artist").await.unwrap();
        assert_eq!(again.playlist_id,Some(a));assert!(again.created.is_none());
        assert_eq!(track_ids(db::list_playlist_tracks(&pool,a).await.unwrap()),vec![7,5,6,8]);
        let removed=set_saved(&pool,Artist(1),false,&[],"Unknown Artist","Artist").await.unwrap();
        assert_eq!(removed.removed,Some(a));assert!(db::get_playlist(&pool,a).await.is_err());
        assert!(db::get_playlist(&pool,manual).await.is_ok());assert!(db::get_playlist(&pool,b).await.is_ok());
        assert_eq!(db::get_playlist(&pool,1).await.unwrap().track_count,0);
        db::delete_playlist(&pool,b).await.unwrap();assert!(list_saved(&pool).await.unwrap().is_empty());
        let count=sqlx::query_scalar::<_,i64>("SELECT COUNT(*) FROM playlist").fetch_one(&pool).await.unwrap();
        assert!(set_saved(&pool,Artist(1),true,&[999999],"Unknown Artist","Artist").await.is_err());
        assert_eq!(sqlx::query_scalar::<_,i64>("SELECT COUNT(*) FROM playlist").fetch_one(&pool).await.unwrap(),count);
        assert!(list_saved(&pool).await.unwrap().is_empty());
    }
}
