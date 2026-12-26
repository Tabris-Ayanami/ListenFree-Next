//! Shared bounded local-catalog continuation for the original Endless mode.
use crate::queue::QueueItemData;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Original PortableSession::appendEndlessTrack: random starting song, skip
/// absent files, prefer a different local path and only reuse current as fallback.
/// SQL and file metadata are on the data runtime, never on the playback pump.
pub async fn select_endless_candidate(
    pool: sqlx::SqlitePool,
    current: Option<std::path::PathBuf>,
    cancelled: Arc<AtomicBool>,
    io: Arc<tokio::sync::Semaphore>,
) -> Option<QueueItemData> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM track")
        .fetch_one(&pool)
        .await
        .ok()?;
    if count <= 0 {
        return None;
    }
    let offset = rand::random_range(0..count);
    let start: i64 = sqlx::query_scalar("SELECT id FROM track ORDER BY id LIMIT 1 OFFSET ?")
        .bind(offset)
        .fetch_one(&pool)
        .await
        .ok()?;
    let mut fallback = None;
    for wrapped in [false, true] {
        let mut cursor = if wrapped { i64::MIN } else { start };
        loop {
            if cancelled.load(Ordering::Acquire) {
                return None;
            }
            // Positive DB IDs; >= initial ID, > previous ID after first page.
            let rows: Vec<(i64,String,Option<i64>,i64)> = sqlx::query_as(
                "SELECT id,location,album_id,duration FROM track WHERE id>=? AND (?=0 OR id<?) ORDER BY id LIMIT 64"
            ).bind(cursor).bind(i64::from(wrapped)).bind(start).fetch_all(&pool).await.ok()?;
            if rows.is_empty() {
                break;
            }
            let last = rows.last()?.0;
            let current = current.clone();
            let cancel = cancelled.clone();
            let permit = io.clone().acquire_owned().await.ok()?;
            let (other, same) = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                let mut same = None;
                for (id, path, album, duration) in rows {
                    if cancel.load(Ordering::Acquire) {
                        return (None, None);
                    }

                    let path = std::path::PathBuf::from(path);
                    if !crate::core_ipc::is_local_path(&path) || !path.is_file() {
                        continue;
                    }
                    let is_current = current.as_ref() == Some(&path);
                    let item = QueueItemData::new(path, Some(id), album);
                    item.set_known_duration(Some(duration));
                    if !is_current {
                        return (Some(item), same);
                    }
                    if same.is_none() {
                        same = Some(item);
                    }
                }
                (None, same)
            })
            .await
            .ok()?;
            if cancelled.load(Ordering::Acquire) {
                return None;
            }
            if let Some(other) = other {
                return Some(other);
            }
            if fallback.is_none() {
                fallback = same;
            }
            let Some(next) = last.checked_add(1) else {
                break;
            };
            cursor = next;
        }
    }
    fallback
}
