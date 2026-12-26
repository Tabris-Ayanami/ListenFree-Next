//! Durable user-accepted local lyric jobs (original PortableSession pending
//! embedded lyrics). The decoder/prepare lease is cross-process; a busy file
//! remains queued until a playback transition, without polling while idle.
use super::track_editor_io::{self, PendingProtection, Snapshot};
use gpui::{App, AppContext};
use meliora_core::{
    RUNTIME,
    media::local_write_lease::{self, WriteLeaseError},
    toasts::{Toast, emit_toast},
};
use meliora_library::scan::ScanInterface;
use sqlx::SqlitePool;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};

static ACTIVE: LazyLock<tokio::sync::Mutex<HashSet<String>>> =
    LazyLock::new(|| tokio::sync::Mutex::new(HashSet::new()));
static HAS_PENDING: AtomicBool = AtomicBool::new(true);
static RUNNING: AtomicBool = AtomicBool::new(false);
static REQUESTED: AtomicBool = AtomicBool::new(false);
const LIMIT: usize = 8 * 1024 * 1024;

pub(super) async fn enqueue(
    pool: &SqlitePool,
    snapshot: &Snapshot,
    raw: &str,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        snapshot.can_save && !raw.trim().is_empty() && raw.len() <= LIMIT,
        "不可保存歌词"
    );
    let path = &snapshot.data.path;
    let _active = ACTIVE.lock().await;
    anyhow::ensure!(!_active.contains(path), "上次歌词正在写入，请稍后重试");
    let protection = serde_json::to_string(&snapshot.protection())?;
    let token = format!("{:032x}", rand::random::<u128>());
    sqlx::query("INSERT INTO pending_embedded_lyrics(path,track_id,token,protection,raw,failed) VALUES(?,?,?,?,?,0) ON CONFLICT(path) DO UPDATE SET track_id=excluded.track_id,token=excluded.token,protection=excluded.protection,raw=excluded.raw,failed=0")
        .bind(path).bind(snapshot.data.id).bind(token).bind(protection).bind(raw).execute(pool).await?;
    HAS_PENDING.store(true, Ordering::Release);
    REQUESTED.store(true, Ordering::Release);
    Ok(())
}

pub(crate) async fn visible_pending(pool: &SqlitePool, path: &Path) -> Option<String> {
    if !HAS_PENDING.load(Ordering::Acquire) {
        return None;
    }
    let path = path.to_str()?;
    let (protection, raw): (String, String) = sqlx::query_as(
        "SELECT protection,raw FROM pending_embedded_lyrics WHERE path=? AND failed=0",
    )
    .bind(path)
    .fetch_optional(pool)
    .await
    .ok()??;
    if raw.len() > LIMIT {
        return None;
    }
    let protection: PendingProtection = serde_json::from_str(&protection).ok()?;
    let path = PathBuf::from(path);
    RUNTIME
        .spawn_blocking(move || {
            protection
                .fast_matches(&path)
                .unwrap_or(false)
                .then_some(raw)
        })
        .await
        .ok()
        .flatten()
}

type Row = (String, i64, String, String, String);
enum WriteResult {
    Saved,
    Busy,
    Failed,
}
fn is_busy(err: &anyhow::Error) -> bool {
    if err
        .downcast_ref::<WriteLeaseError>()
        .is_some_and(|e| matches!(e, WriteLeaseError::Busy))
    {
        return true;
    }
    #[cfg(windows)]
    {
        if err
            .downcast_ref::<windows::core::Error>()
            .is_some_and(|e| matches!(e.code().0 as u32, 0x80070020 | 0x80070021))
        {
            return true;
        }
    }
    err.downcast_ref::<std::io::Error>()
        .is_some_and(|e| cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)))
}
fn apply(row: &Row) -> WriteResult {
    let (path, id, _, protection, raw) = row;
    let path = Path::new(path);
    if raw.trim().is_empty() || raw.len() > LIMIT {
        return WriteResult::Failed;
    }
    let Ok(expected) = serde_json::from_str::<PendingProtection>(protection) else {
        return WriteResult::Failed;
    };
    // No hashing or staging copies of a current/preloaded file.
    match local_write_lease::try_writer(path) {
        Ok(guard) => drop(guard),
        Err(WriteLeaseError::Busy) => return WriteResult::Busy,
        Err(_) => return WriteResult::Failed,
    }
    let snapshot = match track_editor_io::read_track(*id, path) {
        Ok(s) => s,
        Err(err) => {
            return if is_busy(&err) {
                WriteResult::Busy
            } else {
                WriteResult::Failed
            };
        }
    };
    if snapshot.protection() != expected {
        // Recovery after an atomic replacement completed but DB commit did
        // not; never overwrite a different/newly edited file.
        if track_editor_io::already_matched(path, raw).unwrap_or(false) {
            return WriteResult::Saved;
        }
        return WriteResult::Failed;
    }
    match track_editor_io::save_matched_lyrics(&snapshot, raw.clone()) {
        Ok(_) => WriteResult::Saved,
        Err(err) if is_busy(&err) => WriteResult::Busy,
        Err(_) => WriteResult::Failed,
    }
}
struct Outcome {
    path: String,
    id: i64,
    saved: bool,
}
async fn process(pool: &SqlitePool) -> anyhow::Result<(Vec<Outcome>, bool)> {
    // Keep at most one bounded raw payload in memory, even after long use.
    let paths: Vec<String> = sqlx::query_scalar(
        "SELECT path FROM pending_embedded_lyrics WHERE failed=0 ORDER BY path LIMIT 128",
    )
    .fetch_all(pool)
    .await?;
    let mut out = Vec::new();
    for path in paths {
        let row = {
            let mut active = ACTIVE.lock().await;
            if active.contains(&path) {
                continue;
            }
            let row:Option<Row>=sqlx::query_as("SELECT path,track_id,token,protection,raw FROM pending_embedded_lyrics WHERE path=? AND failed=0")
                .bind(&path).fetch_optional(pool).await?;
            let Some(row) = row else {
                continue;
            };
            active.insert(path.clone());
            row
        };
        let (_, id, token, _, raw) = row.clone();
        let result = RUNTIME
            .spawn_blocking(move || apply(&row))
            .await
            .unwrap_or(WriteResult::Failed);
        let finish=async {
            match result {
                WriteResult::Saved=>{
                    let mut tx=pool.begin().await?;
                    // The DB reflects the verified file before removing the
                    // durable job, even if the UI crashes before rescan.
                    sqlx::query("INSERT INTO lyrics(track_id,content) SELECT id,? FROM track WHERE id=? AND location=? ON CONFLICT(track_id) DO UPDATE SET content=excluded.content")
                        .bind(raw).bind(id).bind(&path).execute(&mut *tx).await?;
                    let n=sqlx::query("DELETE FROM pending_embedded_lyrics WHERE path=? AND token=?")
                        .bind(&path).bind(&token).execute(&mut *tx).await?.rows_affected();
                    tx.commit().await?;
                    if n>0 {out.push(Outcome{path:path.clone(),id,saved:true});}
                }
                WriteResult::Failed=>{
                    let n=sqlx::query("UPDATE pending_embedded_lyrics SET failed=1 WHERE path=? AND token=?")
                        .bind(&path).bind(&token).execute(pool).await?.rows_affected();
                    if n>0 {out.push(Outcome{path:path.clone(),id,saved:false});}
                }
                WriteResult::Busy=>{},
            }
            Ok::<_,sqlx::Error>(())
        }.await;
        ACTIVE.lock().await.remove(&path);
        finish?;
    }
    let pending: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pending_embedded_lyrics WHERE failed=0)")
            .fetch_one(pool)
            .await?;
    Ok((out, pending))
}

pub(crate) fn pump(cx: &mut App) {
    if !HAS_PENDING.load(Ordering::Acquire) && !REQUESTED.load(Ordering::Acquire) {
        return;
    }
    REQUESTED.store(true, Ordering::Release);
    if RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    let pool = cx.global::<crate::ui::app::Pool>().0.clone();
    cx.spawn(async move|cx|{
        loop {
            REQUESTED.store(false,Ordering::Release);
            let pool=pool.clone();
            let result=RUNTIME.spawn(async move{process(&pool).await}).await;
            match result {
                Ok(Ok((out,pending)))=>{
                    HAS_PENDING.store(pending,Ordering::Release);
                    let repeat=pending&&!out.is_empty();
                    let _=cx.update(move|cx|{
                        for result in out {
                            let path=PathBuf::from(&result.path);
                            crate::ui::lyrics::refresh_matched_local(&path,cx);
                            if result.saved {
                                if result.id>0 {cx.global::<ScanInterface>().rescan_paths(vec![camino::Utf8PathBuf::from(result.path)]);}
                            }else{
                                emit_toast(Toast::warning(cntp_i18n::tr!("LF_MATCHED_LOCAL_WRITE_FAILED","A pending lyric could not be saved. The file may have changed; reopen its track information to retry.")));
                            }
                        }
                    });
                    if repeat{continue;}
                }
                _=>{tracing::warn!("Pending embedded lyrics database unavailable");}
            }
            if !REQUESTED.swap(false,Ordering::AcqRel){break;}
        }
        RUNNING.store(false,Ordering::Release);
        if REQUESTED.load(Ordering::Acquire){let _=cx.update(pump);}
    }).detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn durable_match_waits_for_decoder_then_updates_real_flac() {
        let dir = meliora_test_support::TestDir::new("pending-embedded-lyrics");
        let path = dir.join("fixture.flac");
        std::fs::write(
            &path,
            meliora_test_support::audio_fixtures::fixture("fixture.flac"),
        )
        .unwrap();
        let snapshot = track_editor_io::read_track(0, &path).unwrap();
        let db = dir.join("library.sqlite");
        let pool = meliora_library::db::create_pool(&db).await.unwrap();
        let lease = local_write_lease::reader(&path).unwrap().unwrap();
        let raw = "[00:00.00]Synthetic pending";
        enqueue(&pool, &snapshot, raw).await.unwrap();
        assert_eq!(visible_pending(&pool, &path).await.as_deref(), Some(raw));
        let (out, pending) = process(&pool).await.unwrap();
        assert!(out.is_empty() && pending);
        assert_ne!(track_editor_io::embedded_lyrics(&path).unwrap(), raw);
        pool.close().await;
        let pool = meliora_library::db::create_pool(&db).await.unwrap();
        assert_eq!(visible_pending(&pool, &path).await.as_deref(), Some(raw));
        drop(lease);
        let (out, pending) = process(&pool).await.unwrap();
        assert_eq!(out.len(), 1);
        assert!(out[0].saved && !pending);
        assert_eq!(track_editor_io::embedded_lyrics(&path).unwrap(), raw);
        assert!(visible_pending(&pool, &path).await.is_none());
    }
    #[tokio::test]
    async fn matched_sidecar_is_embedded_and_changed_identity_never_overwritten() {
        let dir = meliora_test_support::TestDir::new("pending-lyrics-stale");
        let path = dir.join("fixture.mp3");
        let raw = "[00:00.00]Synthetic match in sidecar";
        std::fs::write(
            &path,
            meliora_test_support::audio_fixtures::fixture("fixture.mp3"),
        )
        .unwrap();
        std::fs::write(path.with_extension("lrc"), raw).unwrap();
        let before = track_editor_io::read_track(0, &path).unwrap();
        let pool = meliora_library::db::create_pool(&dir.join("library.sqlite"))
            .await
            .unwrap();
        enqueue(&pool, &before, raw).await.unwrap();
        let (out, pending) = process(&pool).await.unwrap();
        assert_eq!(out.len(), 1);
        assert!(out[0].saved && !pending);
        assert_eq!(track_editor_io::embedded_lyrics(&path).unwrap(), raw);
        assert_eq!(
            std::fs::read_to_string(path.with_extension("lrc")).unwrap(),
            raw
        );

        let snapshot = track_editor_io::read_track(0, &path).unwrap();
        enqueue(&pool, &snapshot, "[00:00.00]Do not overwrite")
            .await
            .unwrap();
        // A new, unrelated audio file occupies the exact original path.
        let replacement = meliora_test_support::audio_fixtures::fixture("fixture.mp3");
        let different = dir.join("different.mp3");
        std::fs::write(&different, &replacement).unwrap();
        std::fs::remove_file(&path).unwrap();
        std::fs::rename(&different, &path).unwrap();
        let (out, pending) = process(&pool).await.unwrap();
        assert_eq!(out.len(), 1);
        assert!(!out[0].saved && !pending);
        assert_eq!(std::fs::read(&path).unwrap(), replacement);
        assert!(visible_pending(&pool, &path).await.is_none());
    }
}
