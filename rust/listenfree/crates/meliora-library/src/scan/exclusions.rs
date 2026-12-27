//! User-confirmed, non-destructive library removal. The scanner is the sole
//! writer, so the database and in-memory scan record are reconciled together.
use anyhow::{Result, ensure};
use camino::{Utf8Path, Utf8PathBuf};
use rustc_hash::FxHashSet;
use sqlx::SqlitePool;
use std::sync::Arc;

use super::{artist_match::ArtistMatcher, database::recompute_album_artists,
    fs_case::fold_path, record::ScanRecord};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryRemovalResult {
    Removed,
    Busy,
    Failed,
}

pub(super) async fn remove(pool: &SqlitePool, id: i64, path: &Utf8Path) -> Result<Vec<i64>> {
    ensure!(id > 0 && path.is_absolute(), "invalid local identity");
    let mut tx = pool.begin().await?;
    let row = sqlx::query_as::<_, (Option<i64>,)>(
        "SELECT album_id FROM track WHERE id=? AND location=?")
        .bind(id).bind(path.as_str()).fetch_optional(&mut *tx).await?;
    let Some((album_id,)) = row else { anyhow::bail!("stale local identity") };
    let playlists = sqlx::query_scalar::<_,i64>(
        "SELECT DISTINCT playlist_id FROM playlist_item WHERE track_id=?")
        .bind(id).fetch_all(&mut *tx).await?;
    sqlx::query("INSERT OR IGNORE INTO library_exclusion(path) VALUES (?)")
        .bind(path.as_str()).execute(&mut *tx).await?;
    let deleted = sqlx::query("DELETE FROM track WHERE id=? AND location=?")
        .bind(id).bind(path.as_str()).execute(&mut *tx).await?.rows_affected();
    ensure!(deleted == 1, "local identity changed");
    if let Some(album_id) = album_id {
        recompute_album_artists(&mut tx, &mut ArtistMatcher::new(), album_id).await?;
    }
    // A removed row can leave unused artwork or artist links. The same
    // orphan queries used after scanning run within the transaction.
    sqlx::query(include_str!("../../../../queries/scan/delete_orphan_artwork.sql"))
        .execute(&mut *tx).await?;
    sqlx::query(include_str!("../../../../queries/scan/delete_orphan_artists.sql"))
        .execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(playlists)
}

async fn paths(pool: &SqlitePool) -> Result<Vec<Utf8PathBuf>> {
    let rows = sqlx::query_scalar::<_,String>("SELECT path FROM library_exclusion")
        .fetch_all(pool).await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

pub(super) async fn load(pool: &SqlitePool, record: &mut ScanRecord) -> Result<()> {
    let mut rows = paths(pool).await?;
    let (aliases, evict) = super::duplicates::alias_paths(pool).await?;
    for path in evict { record.records.remove(&path); }
    rows.extend(aliases);
    // Exact stored spellings are removed cheaply on every load. Restoration
    // also removes case aliases from the record before its explicit rescan.
    for path in &rows { record.records.remove(path); }
    let folded = tokio::task::spawn_blocking(move ||
        rows.iter().map(|path| fold_path(path)).collect::<FxHashSet<_>>()).await?;
    record.excluded_paths = Arc::new(folded);
    Ok(())
}

pub(super) async fn restore(pool: &SqlitePool, roots: &[Utf8PathBuf], record: &mut ScanRecord) -> Result<()> {
    let rows = paths(pool).await?;
    let roots = roots.to_vec();
    let selected = tokio::task::spawn_blocking(move || {
        let roots: Vec<_> = roots.iter().map(|root| fold_path(&root.canonicalize_utf8().unwrap_or_else(|_| root.clone()))).collect();
        rows.into_iter().filter_map(|path| {
            let folded = fold_path(&path);
            roots.iter().any(|root| folded.starts_with(root)).then_some((path, folded))
        }).collect::<Vec<_>>()
    }).await?;
    let mut tx = pool.begin().await?;
    for (path, _) in &selected {
        sqlx::query("DELETE FROM library_exclusion WHERE path=?")
            .bind(path.as_str()).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    let restored: FxHashSet<_> = selected.into_iter().map(|(_, folded)| folded).collect();
    if !restored.is_empty() {
        record.records.retain(|path, _| !restored.contains(&fold_path(path)));
    }
    load(pool, record).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn removes_only_exact_identity_preserves_file_and_restores_only_selected_root() {
        let (dir, pool) = crate::testing::create_test_pool("library-explicit-exclusion").await;
        let root = dir.utf8_path().join("music");
        let other = dir.utf8_path().join("music-other");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let a = root.join("one.flac");
        let b = other.join("two.flac");
        std::fs::write(&a, b"synthetic track one").unwrap();
        std::fs::write(&b, b"synthetic track two").unwrap();
        for (id, path) in [(11_i64, &a), (12, &b)] {
            sqlx::query("INSERT INTO track(id,title,title_sortable,duration,location) VALUES(?,'synthetic','synthetic',0,?)")
                .bind(id).bind(path.as_str()).execute(&pool).await.unwrap();
        }
        let saved = crate::db::create_playlist(&pool,"synthetic playlist").await.unwrap();
        crate::db::add_playlist_item(&pool, saved, 11).await.unwrap();
        crate::db::add_playlist_item(&pool, saved, 12).await.unwrap();
        let mut record = ScanRecord::new_current();
        record.records.insert(a.clone(),std::time::SystemTime::UNIX_EPOCH);
        record.records.insert(b.clone(),std::time::SystemTime::UNIX_EPOCH);
        assert!(remove(&pool, 11, &b).await.is_err());
        assert_eq!(remove(&pool, 11, &a).await.unwrap(), vec![saved]);
        assert_eq!(remove(&pool, 12, &b).await.unwrap(), vec![saved]);
        assert!(remove(&pool, 11, &a).await.is_err());
        assert_eq!(std::fs::read(&a).unwrap(),b"synthetic track one");
        assert_eq!(std::fs::read(&b).unwrap(),b"synthetic track two");
        assert_eq!(crate::db::list_playlist_tracks(&pool,saved).await.unwrap().len(),0);
        load(&pool,&mut record).await.unwrap();
        assert!(record.excluded_paths.contains(&fold_path(&a)));
        assert!(record.excluded_paths.contains(&fold_path(&b)));
        assert!(record.records.is_empty());
        restore(&pool,&[root],&mut record).await.unwrap();
        assert!(!record.excluded_paths.contains(&fold_path(&a)));
        assert!(record.excluded_paths.contains(&fold_path(&b)));
        assert_eq!(paths(&pool).await.unwrap(),vec![b]);
    }
}
