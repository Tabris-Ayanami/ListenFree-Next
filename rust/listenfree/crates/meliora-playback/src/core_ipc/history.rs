//! The same GUI-profile library owns listening history. No idle connection,
//! migrations, schema creation, downloaded content or extra history database.
use super::CatalogBinding;
use crate::history::{CoreRecorder, ListenRow, WriteMessage, write_rows};
use anyhow::{Context, Result};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::{sync::Arc, time::Duration};
use tokio::sync::{Semaphore, mpsc, oneshot};

const MAX_PENDING_ROWS: usize = 512;

pub(super) struct HistoryWriter {
    tx: mpsc::Sender<WriteMessage>,
}
impl HistoryWriter {
    pub(super) fn start(binding: CatalogBinding) -> (Self, CoreRecorder) {
        let (tx, mut rx) = mpsc::channel(128);
        let recorder = CoreRecorder::new(tx.clone());
        meliora_core::RUNTIME.spawn(async move {
            let io = Arc::new(Semaphore::new(1));
            let mut pending = Vec::new();
            while let Some(message) = rx.recv().await {
                let flush = match message {
                    WriteMessage::Rows(rows) => {
                        pending.extend(rows);
                        if pending.len() > MAX_PENDING_ROWS {
                            let excess = pending.len() - MAX_PENDING_ROWS;
                            pending.drain(..excess);
                            tracing::warn!("listen history backlog limit reached");
                        }
                        None
                    }
                    WriteMessage::Flush(done) => Some(done),
                };
                if !pending.is_empty() {
                    // One retry on a later real batch or explicit shutdown,
                    // not a periodic wakeup while the player is idle.
                    match persist(&binding, io.clone(), &pending).await {
                        Ok(true) => pending.clear(),
                        Ok(false) => {}
                        Err(error) => tracing::warn!("core listen history write failed: {error}"),
                    }
                }
                if let Some(done) = flush {
                    if !pending.is_empty() {
                        tracing::warn!(
                            "listen history unavailable on core shutdown; rows not saved"
                        );
                    }
                    let _ = done.send(());
                }
            }
        });
        (Self { tx }, recorder)
    }

    /// Called only after the authenticated Pause command has completed on the
    /// engine thread. Its finalized batch is already queued before this barrier.
    pub(super) fn finish(&self) -> Result<()> {
        meliora_core::RUNTIME.block_on(async {
            tokio::time::timeout(Duration::from_secs(3), async {
                let (done, complete) = oneshot::channel();
                self.tx
                    .send(WriteMessage::Flush(done))
                    .await
                    .context("history writer unavailable")?;
                complete.await.context("history flush unavailable")
            })
            .await
            .context("history flush timed out")?
        })
    }
}

async fn persist(binding: &CatalogBinding, io: Arc<Semaphore>, rows: &[ListenRow]) -> Result<bool> {
    let Some(path) = binding.checked_database_path(io).await? else {
        return Ok(false);
    };
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(false)
        .busy_timeout(Duration::from_millis(350));
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .min_connections(0)
        .acquire_timeout(Duration::from_secs(1))
        .connect_with(options)
        .await?;
    // A profile may be newly created but not yet migrated by the GUI. Do not
    // create any tables or change the database on behalf of that process.
    let tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('listen_event','listen_track_meta')"
    ).fetch_one(&pool).await?;
    let result = if tables == 2 {
        write_rows(&pool, rows).await.map(|_| true)
    } else {
        Ok(false)
    };
    pool.close().await;
    Ok(result?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use meliora_test_support::TestDir;

    fn row(seconds: i64) -> ListenRow {
        ListenRow {
            ts: 1786000000,
            track_key: "hash:synthetic".into(),
            seconds,
            meta: Some(crate::history::TrackMeta {
                title: "Diagnostic".into(),
                artist: "Synthetic".into(),
                album: "Synthetic".into(),
            }),
        }
    }

    #[tokio::test]
    async fn writes_only_existing_profile_and_rolls_back_failed_batches() {
        let dir = TestDir::new("lf-history-existing-profile");
        let binding = CatalogBinding::new(dir.path()).unwrap();
        let io = Arc::new(Semaphore::new(1));
        assert!(!persist(&binding, io.clone(), &[row(2)]).await.unwrap());
        assert!(!dir.join("library.db").exists());

        let db = meliora_library::db::create_pool(dir.join("library.db"))
            .await
            .unwrap();
        // A CHECK violation in the second row rolls back both the first event
        // and its meta. A subsequent real batch may be retried exactly once.
        assert!(
            persist(&binding, io.clone(), &[row(2), row(0)])
                .await
                .is_err()
        );
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM listen_event")
            .fetch_one(&db)
            .await
            .unwrap();
        let meta_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM listen_track_meta")
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!((count, meta_count), (0, 0));
        assert!(
            persist(&binding, io.clone(), &[row(2), row(3)])
                .await
                .unwrap()
        );
        let seconds: i64 = sqlx::query_scalar("SELECT SUM(seconds) FROM listen_event")
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(seconds, 5);
    }
}
