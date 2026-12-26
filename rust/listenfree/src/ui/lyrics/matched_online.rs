//! Explicitly selected lyrics for an authorized track; not an automatic
//! network response cache. Exact marker includes provider, track and source
//! activation; a revoked/reactivated selection cannot find the old record.
use meliora_core::online_sources::lx_resolver::AuthorizedLxTrack;
use sqlx::SqlitePool;

const MAX_RAW: usize = 8 * 1024 * 1024;
pub(crate) async fn save(
    pool: &SqlitePool,
    key: &AuthorizedLxTrack,
    raw: &str,
) -> sqlx::Result<()> {
    if raw.trim().is_empty() || raw.len() > MAX_RAW {
        return Err(sqlx::Error::Protocol("Invalid matched lyric size".into()));
    }
    sqlx::query("INSERT INTO matched_online_lyrics(marker, raw) VALUES (?, ?) ON CONFLICT(marker) DO UPDATE SET raw=excluded.raw")
        .bind(key.queue_marker().to_string_lossy().as_ref())
        .bind(raw).execute(pool).await?;
    Ok(())
}
pub(super) async fn load(
    pool: &SqlitePool,
    key: &AuthorizedLxTrack,
) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar("SELECT raw FROM matched_online_lyrics WHERE marker = ?")
        .bind(key.queue_marker().to_string_lossy().as_ref())
        .fetch_optional(pool)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use meliora_core::{
        online_sources::{
            catalog_search::{CatalogCategory, CatalogItem, CatalogProvider},
            lx_resolver::LxQuality,
        },
        source_store::{
            PendingSource, approve_origins, clear_selection_if, current_selection, select_source,
        },
    };
    fn item(id: &str) -> CatalogItem {
        CatalogItem {
            provider: CatalogProvider::Netease,
            category: CatalogCategory::Songs,
            id: id.into(),
            title: "Synthetic".into(),
            artist: "Test".into(),
            album: String::new(),
            album_id: None,
            duration_ms: Some(1000),
            count: None,
            artwork: None,
        }
    }
    #[tokio::test]
    async fn explicit_match_survives_restart_but_not_identity_or_source_activation_change() {
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let dir = Scratch(std::env::temp_dir().join(format!(
            "lf-matched-online-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        )));
        std::fs::create_dir(&dir.0).unwrap();
        let fixture = dir.0.join("fixture.js");
        let store = dir.0.join("store");
        std::fs::write(&fixture,"lx.send('inited',{sources:{wy:{name:'Synthetic',type:'music',actions:['lyric'],qualitys:['flac']}}});").unwrap();
        let row = PendingSource::inspect(&fixture)
            .unwrap()
            .import(&store)
            .unwrap();
        approve_origins(&store, &row.digest, &["https://example.com".into()]).unwrap();
        select_source(&store, &row.digest).unwrap();
        let selection = current_selection(&store).unwrap().unwrap();
        let key =
            AuthorizedLxTrack::from_catalog(selection.clone(), &item("123"), LxQuality::Lossless)
                .unwrap();
        let other =
            AuthorizedLxTrack::from_catalog(selection, &item("124"), LxQuality::Lossless).unwrap();
        let db = dir.0.join("lib.sqlite");
        let pool = meliora_library::db::create_pool(&db).await.unwrap();
        assert!(load(&pool, &key).await.unwrap().is_none());
        assert!(save(&pool, &key, " ").await.is_err());
        save(&pool, &key, "[00:01.00]Synthetic").await.unwrap();
        assert!(load(&pool, &other).await.unwrap().is_none());
        pool.close().await;
        let pool = meliora_library::db::create_pool(&db).await.unwrap();
        assert_eq!(
            load(&pool, &key).await.unwrap().as_deref(),
            Some("[00:01.00]Synthetic")
        );
        save(&pool, &key, "[00:01.00]Changed").await.unwrap();
        assert_eq!(
            load(&pool, &key).await.unwrap().as_deref(),
            Some("[00:01.00]Changed")
        );
        clear_selection_if(&store, &row.digest).unwrap();
        select_source(&store, &row.digest).unwrap();
        let selection = current_selection(&store).unwrap().unwrap();
        let new =
            AuthorizedLxTrack::from_catalog(selection, &item("123"), LxQuality::Lossless).unwrap();
        assert_ne!(new.queue_marker(), key.queue_marker());
        assert!(load(&pool, &new).await.unwrap().is_none());
    }
}
