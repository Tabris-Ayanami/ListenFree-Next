//! Exact-content duplicate merge with durable occurrence redirection. The
//! scanner maintenance permit must remain held throughout verification and
//! transaction, and the caller must reconcile the core queue before recycle.
//! Old IDs and paths remain a tombstone for interrupted session persistence.
use anyhow::{Result,ensure,Context};
use camino::{Utf8Path,Utf8PathBuf};
use sqlx::SqlitePool;
use sha2::{Sha256,Digest};
use std::{fs::File,io::{self,Read},sync::atomic::{AtomicBool,Ordering}};
use super::{artist_match::ArtistMatcher,database::recompute_album_artists};
use crate::mixed_playlist;

pub use meliora_core::duplicate_identity::{LocalRedirect,signature_string};
use meliora_core::duplicate_identity::{open_regular,file_signature,RedirectFilter,RedirectRow,REDIRECT_QUERY};
#[derive(Clone,Debug)]
pub struct MergePair {
    pub source_id:i64,pub source_path:Utf8PathBuf,pub keeper_id:i64,pub keeper_path:Utf8PathBuf,
    pub expected_hash:[u8;32],
    // Proof from the user's displayed read-only report; if any file was
    // replaced, moved or changed after confirmation, even if identical, skip.
    pub source_signature:String,pub keeper_signature:String,
}
struct VerifiedFile { canonical:Utf8PathBuf, signature:String, file:File }
pub struct VerifiedPair {pair:MergePair,source:VerifiedFile,keeper:VerifiedFile}
#[derive(Debug)]
pub struct MergeResult {pub redirect:LocalRedirect,pub playlists:Vec<i64>}

fn verified_file(path:&Utf8Path,expected:&str,hash:&[u8;32],cancel:&AtomicBool,buffer:&mut[u8])->Result<VerifiedFile>{
    ensure!(path.is_absolute(),"not an absolute local path");
    let mut file=open_regular(path.as_std_path())?;
    let signature=file_signature(&file)?;
    ensure!(signature==expected,"different file since analysis");
    let canonical=path.canonicalize_utf8().context("cannot canonicalize local file")?;
    ensure!(file_signature(&open_regular(canonical.as_std_path())?)?==signature,"canonical identity changed");
    let mut h=Sha256::new();
    loop{
        ensure!(!cancel.load(Ordering::Acquire),"cancelled");
        let n=file.read(buffer)?;if n==0{break;}h.update(&buffer[..n]);
    }
    let actual:[u8;32]=h.finalize().into();
    ensure!(&actual==hash&&file_signature(&file)?==signature,"content changed since analysis");
    // Confirm the actual names still point to the same held identities.
    ensure!(file_signature(&open_regular(path.as_std_path())?)?==signature,"file name replaced");
    Ok(VerifiedFile{canonical,signature,file})
}
/// Must execute on a blocking worker while the scanner permit is retained.
/// The two open proof handles survive through the index transaction.
pub fn verify_pair(pair:MergePair,cancel:&AtomicBool)->Result<VerifiedPair>{
    ensure!(pair.source_id>0&&pair.keeper_id>0&&pair.source_id!=pair.keeper_id,"invalid track identity");
    let mut buffer=vec![0u8;1024*1024];
    let keeper=verified_file(&pair.keeper_path,&pair.keeper_signature,&pair.expected_hash,cancel,&mut buffer)?;
    let source=verified_file(&pair.source_path,&pair.source_signature,&pair.expected_hash,cancel,&mut buffer)?;
    ensure!(keeper.canonical!=source.canonical,"same canonical file");
    Ok(VerifiedPair{pair,source,keeper})
}
impl VerifiedPair{
    fn recheck(&self)->Result<()>{
        for(path,proof)in [(&self.pair.source_path,&self.source),(&self.pair.keeper_path,&self.keeper)]{
            ensure!(file_signature(&proof.file)?==proof.signature,"verified file changed");
            ensure!(path.canonicalize_utf8()?==proof.canonical,"file path redirected");
            ensure!(file_signature(&open_regular(path.as_std_path())?)?==proof.signature,"verified path changed");
        }
        Ok(())
    }
    fn redirect(&self)->LocalRedirect{LocalRedirect{source_id:self.pair.source_id,source_path:self.pair.source_path.to_string(),source_canonical:self.source.canonical.to_string(),keeper_id:self.pair.keeper_id,keeper_path:self.pair.keeper_path.to_string(),keeper_canonical:self.keeper.canonical.to_string(),keeper_album_id:None,raw_match:true}}
}
/// Commit a verified pair without deleting a byte of music. The caller can
/// request the separate recycle step only after durable redirect and decoder
/// release; if recycling fails, a valid index-only alias retains the file.
pub async fn merge_index(pool:&SqlitePool,proof:VerifiedPair,cancel:&AtomicBool)->Result<MergeResult>{
    ensure!(!cancel.load(Ordering::Acquire),"cancelled");
    proof.recheck()?;
    let mut r=proof.redirect();let mut tx=pool.begin().await?;
    // Exact ID/path pair check prevents stale row IDs and accidental removal
    // after concurrent catalog changes. Track identities are never reused.
    let old=sqlx::query_as::<_,(Option<i64>,)>("SELECT album_id FROM track WHERE id=? AND location=?")
        .bind(r.source_id).bind(r.source_path.as_str()).fetch_optional(&mut *tx).await?;
    let Some((old_album,))=old else{anyhow::bail!("duplicate identity changed");};
    let keep=sqlx::query_as::<_,(Option<i64>,)>("SELECT album_id FROM track WHERE id=? AND location=?")
        .bind(r.keeper_id).bind(r.keeper_path.as_str()).fetch_optional(&mut *tx).await?;
    let Some((keeper_album_id,))=keep else{anyhow::bail!("keeper identity changed");};r.keeper_album_id=keeper_album_id;
    // A pending embedded-tag job is an explicit user edit. Never discard it
    // or merge a file that may be changing through a different writer.
    let jobs:i64=sqlx::query_scalar("SELECT COUNT(*) FROM pending_embedded_lyrics WHERE track_id IN (?,?) OR path IN (?,?,?,?)")
        .bind(r.source_id).bind(r.keeper_id).bind(r.source_path.as_str()).bind(r.keeper_path.as_str()).bind(r.source_canonical.as_str()).bind(r.keeper_canonical.as_str()).fetch_one(&mut *tx).await?;
    ensure!(jobs==0,"pending lyric write");
    // Byte-identical media can still have independently matched sidecar/UI
    // lyrics. Preserve a unique lyric when keeper lacks one; refuse a
    // genuinely conflicting user edit rather than silently discard either.
    let old_lyric:Option<String>=sqlx::query_scalar("SELECT content FROM lyrics WHERE track_id=?").bind(r.source_id).fetch_optional(&mut *tx).await?;
    let new_lyric:Option<String>=sqlx::query_scalar("SELECT content FROM lyrics WHERE track_id=?").bind(r.keeper_id).fetch_optional(&mut *tx).await?;
    if let Some(old)=old_lyric.as_ref(){
        ensure!(new_lyric.as_ref().is_none_or(|new|new==old),"conflicting matched lyrics");
        if new_lyric.is_none(){sqlx::query("UPDATE lyrics SET track_id=? WHERE track_id=?").bind(r.keeper_id).bind(r.source_id).execute(&mut *tx).await?;}
    }
    let playlists=sqlx::query_scalar::<_,i64>("SELECT DISTINCT playlist_id FROM playlist_item WHERE track_id=?")
        .bind(r.source_id).fetch_all(&mut *tx).await?;
    for playlist in &playlists{
        let old:(i64,i64)=sqlx::query_as("SELECT id,position FROM playlist_item WHERE playlist_id=? AND track_id=?").bind(playlist).bind(r.source_id).fetch_one(&mut *tx).await?;
        let keep:Option<(i64,i64)>=sqlx::query_as("SELECT id,position FROM playlist_item WHERE playlist_id=? AND track_id=?").bind(playlist).bind(r.keeper_id).fetch_optional(&mut *tx).await?;
        match keep{
            Some((_keep_id,keep_pos)) if keep_pos<=old.1=>{
                sqlx::query("DELETE FROM playlist_item WHERE id=?").bind(old.0).execute(&mut *tx).await?;
            }
            Some((keep_id,_))=>{
                sqlx::query("DELETE FROM playlist_item WHERE id=?").bind(keep_id).execute(&mut *tx).await?;
                sqlx::query("UPDATE playlist_item SET track_id=? WHERE id=?").bind(r.keeper_id).bind(old.0).execute(&mut *tx).await?;
            }
            None=>{sqlx::query("UPDATE playlist_item SET track_id=? WHERE id=?").bind(r.keeper_id).bind(old.0).execute(&mut *tx).await?;}
        }
        mixed_playlist::renumber(&mut tx,*playlist).await?;
    }
    // Full listen history is preserved, including original durations. Both
    // exact DB and canonical spellings may have appeared in session history.
    let new_key=format!("local:{}",r.keeper_path);
    for old in [&r.source_path,&r.source_canonical]{
        let old_key=format!("local:{old}");if old_key==new_key{continue;}
        sqlx::query("INSERT OR IGNORE INTO listen_track_meta(track_key,title,artist,album) SELECT ?,title,artist,album FROM listen_track_meta WHERE track_key=?").bind(&new_key).bind(&old_key).execute(&mut *tx).await?;
        sqlx::query("UPDATE listen_event SET track_key=? WHERE track_key=?").bind(&new_key).bind(&old_key).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM listen_track_meta WHERE track_key=?").bind(&old_key).execute(&mut *tx).await?;
    }
    // Any earlier alias to the now-merged keeper follows the new keeper, but
    // only the exact old ID/path pair. Both proofs are for the same SHA-256.
    sqlx::query("UPDATE duplicate_redirect SET keeper_id=?,keeper_path=?,keeper_canonical=?,keeper_signature=? WHERE keeper_id=? AND keeper_path=? AND hash=?")
        .bind(r.keeper_id).bind(r.keeper_path.as_str()).bind(r.keeper_canonical.as_str()).bind(&proof.keeper.signature)
        .bind(r.source_id).bind(r.source_path.as_str()).bind(proof.pair.expected_hash.as_slice()).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO duplicate_redirect(source_id,source_path,source_canonical,keeper_id,keeper_path,keeper_canonical,hash,source_signature,keeper_signature,alias_active) VALUES(?,?,?,?,?,?,?,?,?,1)")
        .bind(r.source_id).bind(r.source_path.as_str()).bind(r.source_canonical.as_str()).bind(r.keeper_id).bind(r.keeper_path.as_str()).bind(r.keeper_canonical.as_str())
        .bind(proof.pair.expected_hash.as_slice()).bind(&proof.source.signature).bind(&proof.keeper.signature).execute(&mut *tx).await?;
    let deleted=sqlx::query("DELETE FROM track WHERE id=? AND location=?").bind(r.source_id).bind(r.source_path.as_str()).execute(&mut *tx).await?.rows_affected();
    ensure!(deleted==1,"duplicate row drift");
    if let Some(album)=old_album{recompute_album_artists(&mut tx,&mut ArtistMatcher::new(),album).await?;}
    sqlx::query(include_str!("../../../../queries/scan/delete_orphan_artwork.sql")).execute(&mut *tx).await?;
    sqlx::query(include_str!("../../../../queries/scan/delete_orphan_artists.sql")).execute(&mut *tx).await?;
    ensure!(!cancel.load(Ordering::Acquire),"cancelled");proof.recheck()?;
    tx.commit().await?;Ok(MergeResult{redirect:r,playlists})
}
#[derive(sqlx::FromRow)]
struct AliasRow{
    source_id:i64,source_path:String,source_canonical:String,source_signature:String,
    keeper_path:String,keeper_canonical:String,keeper_signature:String,keeper_exists:i64,
}
/// Alias suppression is conditional, unlike explicit "remove from library".
/// Existing record spellings are always evicted so a changed file can acquire
/// a new immutable track ID. Only proven unchanged pairs remain excluded.
pub(super) async fn alias_paths(pool:&SqlitePool)->Result<(Vec<Utf8PathBuf>,Vec<Utf8PathBuf>)>{
    let rows=sqlx::query_as::<_,AliasRow>(
        "SELECT d.source_id,d.source_path,d.source_canonical,d.source_signature,d.keeper_path,d.keeper_canonical,d.keeper_signature,
         CASE WHEN t.id IS NULL THEN 0 ELSE 1 END AS keeper_exists
         FROM duplicate_redirect d LEFT JOIN track t ON t.id=d.keeper_id AND t.location=d.keeper_path
         WHERE d.alias_active=1").fetch_all(pool).await?;
    let (valid,invalid,evict)=tokio::task::spawn_blocking(move||{
        let mut valid=vec![];let mut invalid=vec![];let mut evict=vec![];
        let check=|path:&str,canonical:&str,sig:&str|->Option<bool>{
            let path=Utf8Path::new(path);
            match path.canonicalize_utf8(){
                Ok(p) if p.as_str()!=canonical=>return Some(false),
                Ok(_)=>{},
                Err(e) if e.kind()==io::ErrorKind::NotFound=>return Some(false),
                Err(_)=>return None,
            }
            match open_regular(path.as_std_path()).and_then(|f|file_signature(&f)){
                Ok(s)=>Some(s==sig),
                Err(e) if e.kind()==io::ErrorKind::NotFound=>Some(false),
                Err(_)=>None,
            }
        };
        for row in rows{
            evict.push(Utf8PathBuf::from(&row.source_path));
            if row.source_canonical!=row.source_path{evict.push(Utf8PathBuf::from(&row.source_canonical));}
            let a=check(&row.source_path,&row.source_canonical,&row.source_signature);
            let b=check(&row.keeper_path,&row.keeper_canonical,&row.keeper_signature);
            // Transient unreadability is not evidence that two files differ.
            // Keep the old alias suppressed rather than silently reindex.
            if row.keeper_exists==0||a==Some(false)||b==Some(false){
                invalid.push(row.source_id);
            }else{
                if row.source_canonical!=row.source_path{valid.push(Utf8PathBuf::from(row.source_canonical));}
                valid.push(Utf8PathBuf::from(row.source_path));
            }
        }
        (valid,invalid,evict)
    }).await?;
    let mut tx=pool.begin().await?;
    for id in invalid{sqlx::query("UPDATE duplicate_redirect SET alias_active=0 WHERE source_id=?").bind(id).execute(&mut *tx).await?;}
    tx.commit().await?;Ok((valid,evict))
}
/// The independent playback core uses a read-only connection to recover
/// session snapshots after interrupted UI/DB handoff. Never apply a redirect
/// if its keeper is no longer the exact indexed occurrence.
pub async fn redirects(pool:&SqlitePool)->Result<Vec<LocalRedirect>>{redirects_filtered(pool,None).await}
pub async fn redirects_filtered(pool:&SqlitePool,filter:Option<RedirectFilter>)->Result<Vec<LocalRedirect>>{
    if filter.as_ref().is_some_and(RedirectFilter::is_empty){return Ok(vec![]);}
    let rows=sqlx::query_as::<_,RedirectRow>(REDIRECT_QUERY).fetch_all(pool).await?;
    Ok(tokio::task::spawn_blocking(move||rows.into_iter().filter(|r|filter.as_ref().is_none_or(|filter|filter.matches(r))).filter_map(LocalRedirect::from_row).collect()).await?)
}
#[cfg(test)]
mod tests{
    use super::*;
    use std::fs;
    const PAYLOAD:&[u8]=b"synthetic byte-identical diagnostic data";
    async fn fixture()->(meliora_test_support::TestDir,SqlitePool,Vec<Utf8PathBuf>){
        let(dir,pool)=crate::testing::create_test_pool("lf-duplicate-merge").await;
        let mut paths=vec![];
        for i in 0..3{let path=dir.utf8_path().join(format!("candidate-{i}.wav"));fs::write(&path,PAYLOAD).unwrap();
            sqlx::query("INSERT INTO track(id,title,title_sortable,duration,location) VALUES(?,'synthetic','synthetic',4,?)")
                .bind(i+11).bind(path.as_str()).execute(&pool).await.unwrap();paths.push(path);}
        (dir,pool,paths)
    }
    fn pair(source:i64,keeper:i64,paths:&[Utf8PathBuf])->MergePair{
        let source_path=paths[(source-11)as usize].clone();let keeper_path=paths[(keeper-11)as usize].clone();
        let source_signature=file_signature(&open_regular(source_path.as_std_path()).unwrap()).unwrap();
        let keeper_signature=file_signature(&open_regular(keeper_path.as_std_path()).unwrap()).unwrap();
        MergePair{source_id:source,source_path,keeper_id:keeper,keeper_path,expected_hash:Sha256::digest(PAYLOAD).into(),source_signature,keeper_signature}
    }
    #[tokio::test]
    async fn duplicate_merge_preserves_playlist_position_history_lyrics_and_file(){
        let(_dir,pool,p)=fixture().await;let playlist=crate::db::create_playlist(&pool,"synthetic mixed").await.unwrap();
        crate::db::add_playlist_item(&pool,playlist,11).await.unwrap();crate::db::add_playlist_item(&pool,playlist,12).await.unwrap();crate::db::add_playlist_item(&pool,playlist,13).await.unwrap();
        sqlx::query("UPDATE playlist_item SET position=position+1 WHERE playlist_id=? AND track_id<>11").bind(playlist).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO online_playlist_item(playlist_id,provider,catalog_id,title,position) VALUES(?,'wy','123','synthetic online',2)").bind(playlist).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO lyrics(track_id,content) VALUES(11,'[00:00.00]Synthetic timing')").execute(&pool).await.unwrap();
        for id in [11,12]{let key=format!("local:{}",p[(id-11)as usize]);
            sqlx::query("INSERT INTO listen_event(ts,track_key,seconds) VALUES(1,?,?)").bind(&key).bind(id).execute(&pool).await.unwrap();
            sqlx::query("INSERT INTO listen_track_meta(track_key,title) VALUES(?,'synthetic')").bind(key).execute(&pool).await.unwrap();}
        let cancel=AtomicBool::new(false);let verified=verify_pair(pair(11,12,&p),&cancel).unwrap();let result=merge_index(&pool,verified,&cancel).await.unwrap();
        assert_eq!(result.playlists,vec![playlist]);assert_eq!(result.redirect.source_id,11);assert_eq!(result.redirect.keeper_id,12);
        let actual:Vec<(i64,i64)>=sqlx::query_as("SELECT track_id,position FROM playlist_item WHERE playlist_id=? ORDER BY position").bind(playlist).fetch_all(&pool).await.unwrap();
        assert_eq!(actual,vec![(12,1),(13,3)]);
        assert_eq!(sqlx::query_scalar::<_,i64>("SELECT position FROM online_playlist_item WHERE playlist_id=?").bind(playlist).fetch_one(&pool).await.unwrap(),2);
        assert_eq!(sqlx::query_scalar::<_,String>("SELECT content FROM lyrics WHERE track_id=12").fetch_one(&pool).await.unwrap(),"[00:00.00]Synthetic timing");
        assert_eq!(sqlx::query_scalar::<_,i64>("SELECT SUM(seconds) FROM listen_event WHERE track_key=?").bind(format!("local:{}",p[1])).fetch_one(&pool).await.unwrap(),23);
        for path in &p{assert_eq!(fs::read(path).unwrap(),PAYLOAD);}
        let active=alias_paths(&pool).await.unwrap().0;assert!(active.contains(&p[0]));assert!(active.contains(&p[0].canonicalize_utf8().unwrap()));
        let saved=redirects(&pool).await.unwrap();assert_eq!(saved.len(),1);assert!(saved[0].raw_match);
        fs::write(&p[0],b"changed file with new content").unwrap();
        assert!(alias_paths(&pool).await.unwrap().0.is_empty());assert!(!redirects(&pool).await.unwrap()[0].raw_match);
        assert_eq!(fs::read(&p[0]).unwrap(),b"changed file with new content");
    }
    #[tokio::test]
    async fn duplicate_merge_refuses_changed_content_and_conflicting_user_lyrics(){
        let(_dir,pool,p)=fixture().await;let cancel=AtomicBool::new(false);
        let stale=pair(11,12,&p);fs::write(&p[0],b"changed").unwrap();assert!(verify_pair(stale,&cancel).is_err());fs::write(&p[0],PAYLOAD).unwrap();
        sqlx::query("INSERT INTO lyrics(track_id,content) VALUES(11,'A'),(12,'B')").execute(&pool).await.unwrap();
        let proof=verify_pair(pair(11,12,&p),&cancel).unwrap();
        assert!(merge_index(&pool,proof,&cancel).await.is_err());
        assert_eq!(sqlx::query_scalar::<_,i64>("SELECT COUNT(*) FROM track").fetch_one(&pool).await.unwrap(),3);
        assert_eq!(sqlx::query_scalar::<_,i64>("SELECT COUNT(*) FROM duplicate_redirect").fetch_one(&pool).await.unwrap(),0);
        assert_eq!(fs::read(&p[0]).unwrap(),PAYLOAD);
    }
    #[tokio::test]
    async fn duplicate_merge_redirect_chain_repoints_exact_old_keeper(){
        let(_dir,pool,p)=fixture().await;let cancel=AtomicBool::new(false);
        merge_index(&pool,verify_pair(pair(11,12,&p),&cancel).unwrap(),&cancel).await.unwrap();
        merge_index(&pool,verify_pair(pair(12,13,&p),&cancel).unwrap(),&cancel).await.unwrap();
        let r=redirects(&pool).await.unwrap();assert_eq!(r.iter().map(|r|(r.source_id,r.keeper_id)).collect::<Vec<_>>(),vec![(11,13),(12,13)]);
        let aliases=alias_paths(&pool).await.unwrap().0;assert!(aliases.contains(&p[0])&&aliases.contains(&p[1]));assert!(p.iter().all(|p|p.exists()));
    }
}
