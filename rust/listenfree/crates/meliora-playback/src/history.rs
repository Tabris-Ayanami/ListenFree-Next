//! Playback history uses one accumulator and the actual library's existing tables
//! in both embedded and independent modes. Display clients never own history
//! when attached to the independent core.
mod recorder;
pub use recorder::{ListenRow, StatsRecorder};

use crate::{queue::QueueItemData, thread::PlaybackState};
use sqlx::{Row, SqlitePool};
use std::path::Path;
use tokio::sync::{mpsc, oneshot};

/// Display metadata does not contain transport URLs or credentials.
#[derive(Clone, Debug, Default)]
pub struct TrackMeta {
    pub title: String,
    pub artist: String,
    pub album: String,
}

pub fn song_info(path: &Path, item: Option<&QueueItemData>) -> (String, Option<TrackMeta>) {
    #[cfg(feature = "online_sources")]
    {
        use meliora_core::online_sources::{OnlineIdentity, identify_path};
        let identity = item.and_then(QueueItemData::online_identity);
        // Authorized queue markers and historical stream identities keep the
        // same keys regardless of URL refresh, CDN, quality or GUI attachment.
        let key = match identity {
            Some(OnlineIdentity::Kugou { mix_song_id, .. }) => Some(format!("kugou:{mix_song_id}")),
            Some(OnlineIdentity::AuthorizedBili(track)) => {
                Some(format!("bili:{}", track.key().catalog_id()))
            }
            Some(OnlineIdentity::AuthorizedRadio(track)) => {
                use meliora_core::online_sources::radio_catalog::{Kind, Provider};
                let p = match track.identity.provider {
                    Provider::Icecast => "icecast",
                    Provider::Browser => "browser",
                    Provider::Netease => "netease",
                };
                let k = match track.identity.kind {
                    Kind::Station => "station",
                    Kind::Podcast => "podcast",
                    Kind::Program => "program",
                };
                Some(format!("radio:{p}:{k}:{}", track.identity.id))
            }
            Some(OnlineIdentity::AuthorizedLx(track)) => Some(format!(
                "lx:{}:{}:{}",
                track.selection().digest().len(),
                track.selection().digest(),
                serde_json::json!([track.platform().id(), track.track_id()])
            )),
            Some(OnlineIdentity::ListenFreeSource {
                script_id,
                source,
                track_id,
                ..
            }) => Some(format!(
                "lx:{}:{}:{}",
                script_id.len(),
                script_id,
                serde_json::json!([source, track_id])
            )),
            None => None,
        };
        if let Some(key) = key {
            let meta = identify_path(path)
                .map(|m| TrackMeta {
                    title: m.title,
                    artist: m.artist,
                    album: m.album,
                })
                .or_else(|| {
                    item.and_then(QueueItemData::persisted_display)
                        .map(|(title, artist, _, _)| TrackMeta {
                            title: title.unwrap_or_default(),
                            artist: artist.unwrap_or_default(),
                            album: String::new(),
                        })
                });
            let mut meta = meta;
            if let Some(OnlineIdentity::AuthorizedLx(track)) = identity
                && !track.album().is_empty()
            {
                let value = meta.get_or_insert_with(TrackMeta::default);
                if value.album.is_empty() {
                    value.album = track.album().to_owned();
                }
            }
            return (key, meta);
        }
    }
    #[cfg(not(feature = "online_sources"))]
    let _ = item;
    if !meliora_core::media::is_http_path(path) {
        return (format!("local:{}", path.to_string_lossy()), None);
    }
    // The original anonymous stream format stores a hash, never a raw URL.
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    (format!("hash:{:016x}", hasher.finish()), None)
}

// Both modes use the same original SQL and one atomic transaction. A failed
// batch cannot leave a half-written listen row which a retry might duplicate.
pub async fn write_rows(pool: &SqlitePool, rows: &[ListenRow]) -> sqlx::Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    // Reserve the SQLite writer before metadata reads so concurrent GUI
    // library writes cannot cause a deferred transaction upgrade race.
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let redirects:i64=sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='duplicate_redirect'").fetch_one(&mut *tx).await?;
    for row in rows {
        // A buffered listen interval may complete after the UI's duplicate
        // transaction. Only redirect pre-merge intervals; a later different
        // file at the same name must keep its own listening history.
        let redirected=if redirects!=0 {
            if let Some(path)=row.track_key.strip_prefix("local:"){
                sqlx::query_scalar::<_,String>("SELECT d.keeper_path FROM duplicate_redirect d JOIN track t ON t.id=d.keeper_id AND t.location=d.keeper_path
                    WHERE (d.source_path=? OR d.source_canonical=?) AND d.merged_at>=? ORDER BY d.merged_at DESC,d.source_id DESC LIMIT 1")
                    .bind(path).bind(path).bind(row.ts).fetch_optional(&mut *tx).await?.map(|path|format!("local:{path}"))
            }else{None}
        }else{None};
        let track_key=redirected.as_deref().unwrap_or(&row.track_key);
        let owned;
        let meta = if let Some(meta) = &row.meta {
            Some(meta)
        } else {
            owned = resolve_local_meta(&mut tx, track_key).await?;
            owned.as_ref()
        };
        if let Some(meta) = meta
            && !meta.title.is_empty()
        {
            sqlx::query(include_str!("../../../queries/stats/upsert_meta.sql"))
                .bind(track_key)
                .bind(&meta.title)
                .bind(&meta.artist)
                .bind(&meta.album)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query(include_str!("../../../queries/stats/insert_event.sql"))
            .bind(row.ts)
            .bind(track_key)
            .bind(row.seconds)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

async fn resolve_local_meta(
    tx: &mut sqlx::SqliteConnection,
    track_key: &str,
) -> sqlx::Result<Option<TrackMeta>> {
    let Some(path) = track_key.strip_prefix("local:") else {
        return Ok(None);
    };
    let row = sqlx::query(include_str!(
        "../../../queries/stats/resolve_local_meta.sql"
    ))
    .bind(path)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let mut title: String = row.try_get("title").unwrap_or_default();
    if title.is_empty() {
        title = Path::new(path)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
    }
    Ok(Some(TrackMeta {
        title,
        artist: row.try_get("artist").unwrap_or_default(),
        album: row.try_get("album").unwrap_or_default(),
    }))
}

/// Bounded writer messages; the decoder thread never waits for SQLite.
pub(crate) enum WriteMessage {
    Rows(Vec<ListenRow>),
    Flush(oneshot::Sender<()>),
}

/// Only instantiated in a GUI-profile-bound core. Position/state/song events
/// are observed directly where they are produced, not replayed by viewers.
pub(crate) struct CoreRecorder {
    stats: StatsRecorder,
    sender: mpsc::Sender<WriteMessage>,
}
impl CoreRecorder {
    pub(crate) fn new(sender: mpsc::Sender<WriteMessage>) -> Self {
        Self {
            stats: StatsRecorder::new(),
            sender,
        }
    }
    pub(crate) fn state(&mut self, state: PlaybackState) {
        self.stats.on_state(state);
        self.drain();
    }
    pub(crate) fn position(&mut self, pos: u64) {
        self.stats.on_position(pos);
        self.drain();
    }
    pub(crate) fn song(&mut self, path: &Path, item: Option<&QueueItemData>) {
        let (key, meta) = song_info(path, item);
        self.stats.on_song_changed(key, meta);
        self.drain();
    }
    pub(crate) fn metadata(&mut self, meta: &meliora_core::media::metadata::Metadata) {
        self.stats.update_metadata(
            meta.name.as_deref().unwrap_or_default(),
            meta.artist.as_deref().unwrap_or_default(),
            meta.album.as_deref().unwrap_or_default(),
        );
    }
    fn drain(&mut self) {
        let rows = self.stats.take_pending();
        if !rows.is_empty() && self.sender.try_send(WriteMessage::Rows(rows)).is_err() {
            tracing::warn!("listen history writer backlog full or unavailable");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_and_anonymous_stream_keys_preserve_existing_format() {
        let local = Path::new("synthetic.wav");
        assert_eq!(song_info(local, None).0, "local:synthetic.wav");
        let url = Path::new("https://example.invalid/synthetic?signature=diagnostic");
        let key = song_info(url, None).0;
        assert!(key.starts_with("hash:") && key.len() == 21);
        assert!(!key.contains("diagnostic"));
    }

    #[cfg(feature = "online_sources")]
    #[test]
    fn online_key_is_stable_across_stream_refresh_and_quality() {
        use crate::queue::OnlineIdentity;
        let item = |script: &str, url: &str, quality: &str| {
            QueueItemData::new(Path::new(url).to_owned(), None, None).with_online_identity(
                OnlineIdentity::ListenFreeSource {
                    script_id: script.into(),
                    source: "wy".into(),
                    track_id: "42".into(),
                    quality: quality.into(),
                },
            )
        };
        let first = item("synthetic", "https://example.invalid/a?token=A", "128k");
        let second = item("synthetic", "https://example.invalid/b?token=B", "flac");
        let other = item("different", "https://example.invalid/b?token=B", "flac");
        let key = song_info(first.get_path(), Some(&first)).0;
        assert_eq!(key, song_info(second.get_path(), Some(&second)).0);
        assert_ne!(key, song_info(other.get_path(), Some(&other)).0);
        assert_eq!(key, "lx:9:synthetic:[\"wy\",\"42\"]");
    }
}
