//! Explicitly selected lyrics for an authorized track; not an automatic
//! network response cache. Exact marker includes provider, track and source
//! activation; a revoked/reactivated selection cannot find the old record.
use meliora_core::{
    online_sources::{bilibili_playback::AuthorizedBiliTrack, lx_resolver::AuthorizedLxTrack},
    source_store::SourceSelection,
};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

#[derive(Clone)]
pub(crate) enum MatchedTarget {
    Lx(AuthorizedLxTrack),
    Bili {
        track: AuthorizedBiliTrack,
        lyric_source: SourceSelection,
    },
}
impl MatchedTarget {
    pub(crate) fn queue_marker(&self) -> std::path::PathBuf {
        match self {
            Self::Lx(k) => k.queue_marker(),
            Self::Bili { track, .. } => track.queue_marker(),
        }
    }
    pub(crate) fn source_selection(&self) -> &SourceSelection {
        match self {
            Self::Lx(k) => k.selection(),
            Self::Bili { lyric_source, .. } => lyric_source,
        }
    }
    /// Bilibili account authorization AND matching lyric source activation are
    /// independent; neither author's cached result authorizes the other.
    fn storage_marker(&self) -> String {
        match self {
            Self::Lx(k) => k.queue_marker().to_string_lossy().into_owned(),
            Self::Bili {
                track,
                lyric_source,
            } => {
                let mut hash = Sha256::new();
                hash.update(b"ListenFree/MatchedBiliLyrics/v1\0");
                hash.update(track.queue_marker().to_string_lossy().as_bytes());
                hash.update(b"\0");
                hash.update(serde_json::to_vec(lyric_source).expect("fixed source identity"));
                format!(
                    "https://listenfree.invalid/lyrics-bili-v1/{}",
                    hash.finalize()
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect::<String>()
                )
            }
        }
    }
    pub(crate) fn playback_authorized(&self) -> bool {
        match self {
            Self::Lx(_) => true,
            Self::Bili { track, .. } => track.current(),
        }
    }
}

const MAX_RAW: usize = 8 * 1024 * 1024;
pub(crate) async fn save(pool: &SqlitePool, key: &MatchedTarget, raw: &str) -> sqlx::Result<()> {
    if raw.trim().is_empty() || raw.len() > MAX_RAW {
        return Err(sqlx::Error::Protocol("Invalid matched lyric size".into()));
    }
    sqlx::query("INSERT INTO matched_online_lyrics(marker, raw) VALUES (?, ?) ON CONFLICT(marker) DO UPDATE SET raw=excluded.raw")
        .bind(key.storage_marker())
        .bind(raw).execute(pool).await?;
    Ok(())
}
pub(super) async fn load(pool: &SqlitePool, key: &MatchedTarget) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar("SELECT raw FROM matched_online_lyrics WHERE marker = ?")
        .bind(key.storage_marker())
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
        CatalogItem {source_fields:None,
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
        let key = MatchedTarget::Lx(
            AuthorizedLxTrack::from_catalog(selection.clone(), &item("123"), LxQuality::Lossless)
                .unwrap(),
        );
        let other = MatchedTarget::Lx(
            AuthorizedLxTrack::from_catalog(selection.clone(), &item("124"), LxQuality::Lossless)
                .unwrap(),
        );
        let db = dir.0.join("lib.sqlite");
        let pool = meliora_library::db::create_pool(&db).await.unwrap();
        assert!(load(&pool, &key).await.unwrap().is_none());
        assert!(save(&pool, &key, " ").await.is_err());
        save(&pool, &key, "[00:01.00]Synthetic").await.unwrap();
        assert!(load(&pool, &other).await.unwrap().is_none());
        fn bili(rev: char, cid: u64) -> AuthorizedBiliTrack {
            serde_json::from_value(serde_json::json!({"key":{"bvid":"BV1234567890","cid":cid},"grant_revision":rev.to_string().repeat(64)})).unwrap()
        }
        let source = key.source_selection().clone();
        let b = MatchedTarget::Bili {
            track: bili('a', 123),
            lyric_source: source.clone(),
        };
        let b_other = MatchedTarget::Bili {
            track: bili('a', 124),
            lyric_source: source.clone(),
        };
        let other_account = MatchedTarget::Bili {
            track: bili('b', 123),
            lyric_source: source.clone(),
        };
        save(&pool, &b, "[00:00.00]Bili synthetic").await.unwrap();
        assert!(load(&pool, &b_other).await.unwrap().is_none());
        assert!(load(&pool, &other_account).await.unwrap().is_none());
        assert_ne!(b.storage_marker(), key.storage_marker());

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
        let new = MatchedTarget::Lx(
            AuthorizedLxTrack::from_catalog(selection.clone(), &item("123"), LxQuality::Lossless)
                .unwrap(),
        );
        assert_ne!(new.queue_marker(), key.queue_marker());
        assert!(load(&pool, &new).await.unwrap().is_none());
        let b_new = MatchedTarget::Bili {
            track: bili('a', 123),
            lyric_source: selection,
        };
        assert!(load(&pool, &b_new).await.unwrap().is_none());
        assert_eq!(
            load(&pool, &b).await.unwrap().as_deref(),
            Some("[00:00.00]Bili synthetic")
        );
    }
}
