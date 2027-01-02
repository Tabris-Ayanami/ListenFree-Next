//! Core-owned read-only access to the same actual GUI local library database.
//! The binding is derived from the sibling application's isolated profile, not
//! a client-supplied path. A bare standalone core remains catalog-free.

use crate::{endless_catalog::select_endless_candidate, events::PlaybackCommand};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

pub fn catalog_profile_identity(data_dir: &Path) -> Result<[u8; 32]> {
    let root = data_dir
        .canonicalize()
        .context("GUI catalog profile unavailable")?;
    ensure!(root.is_dir(), "GUI catalog profile must be a directory");
    Ok(Sha256::new()
        .chain_update(b"ListenFreeNext/CoreCatalogProfile/v1\0")
        .chain_update(root.as_os_str().as_encoded_bytes())
        .finalize()
        .into())
}

#[derive(Clone)]
pub(crate) struct CatalogBinding {
    root: PathBuf,
    pub identity: [u8; 32],
}

impl CatalogBinding {
    pub(super) fn new(data_dir: &Path) -> Result<Self> {
        let root = data_dir
            .canonicalize()
            .context("GUI catalog profile unavailable")?;
        let identity = catalog_profile_identity(&root)?;
        Ok(Self { root, identity })
    }

    pub(super) fn settings_path(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    // SQLite opens a live (possibly WAL-backed) library, not an immutable copy.
    // Reject redirected database/sidecar entries, never create a database or
    // run migrations here. Same-user filesystem and app's profile remain the
    // existing trust boundary.
    fn existing_regular(path: &Path) -> Result<bool> {
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        ensure!(
            meta.is_file() && !meta.file_type().is_symlink(),
            "redirected GUI catalog entry"
        );
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                meta.file_attributes() & 0x400 == 0,
                "redirected GUI catalog entry"
            );
        }
        Ok(true)
    }

    pub(super) async fn checked_database_path(&self, io: Arc<tokio::sync::Semaphore>) -> Result<Option<PathBuf>> {
        let root = self.root.clone();
        let permit = io.acquire_owned().await?;
        tokio::task::spawn_blocking(move || -> Result<Option<PathBuf>> {
            let _permit = permit;
            ensure!(root.canonicalize()? == root, "GUI catalog profile changed");
            let database = root.join("library.db");
            if !Self::existing_regular(&database)? {
                // GUI may still be creating its first empty library.
                return Ok(None);
            }
            for sidecar in ["library.db-wal", "library.db-shm", "library.db-journal"] {
                let _ = Self::existing_regular(&root.join(sidecar))?;
            }
            Ok(Some(database))
        })
        .await?
    }

    async fn open(&self, io: Arc<tokio::sync::Semaphore>) -> Result<Option<sqlx::SqlitePool>> {
        let Some(path) = self.checked_database_path(io).await? else {
            return Ok(None);
        };
        let options = SqliteConnectOptions::new()
            .filename(path)
            .read_only(true)
            .create_if_missing(false)
            .busy_timeout(Duration::from_millis(350))
            .pragma("query_only", "ON");
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .min_connections(0)
            .acquire_timeout(Duration::from_secs(2))
            .connect_with(options)
            .await
            .context("open read-only GUI catalog")?;
        Ok(Some(pool))
    }
    /// The native media session can use an indexed local still if the
    /// decoder has no embedded cover. Match the exact track location and
    /// fetch the existing small thumbnail, not the full image or video.
    #[cfg(windows)]
    pub(crate) async fn static_thumbnail(&self, path: &Path, io: Arc<tokio::sync::Semaphore>) -> Result<Option<Vec<u8>>> {
        if !super::is_local_path(path) { return Ok(None); }
        let Some(pool) = self.open(io).await? else { return Ok(None); };
        let thumb = sqlx::query_scalar::<_, Vec<u8>>(
            "SELECT w.thumb FROM track t LEFT JOIN album a ON a.id=t.album_id
             JOIN artwork w ON w.id=COALESCE(t.artwork_id,a.artwork_id)
             WHERE t.location=? AND length(w.thumb) BETWEEN 1 AND 4194304 LIMIT 1")
            .bind(path.to_string_lossy().as_ref()).fetch_optional(&pool).await;
        pool.close().await;
        Ok(thumb?)
    }
    /// Read-only resolution against the bound GUI profile. No client path or
    /// unverified destination ever enters the core command stream.
    pub(super) async fn duplicate_redirects(&self,filter:meliora_core::duplicate_identity::RedirectFilter)->Result<Vec<meliora_core::duplicate_identity::LocalRedirect>>{
        use meliora_core::duplicate_identity::{LocalRedirect,RedirectRow,REDIRECT_QUERY};
        if filter.is_empty(){return Ok(vec![]);}
        let Some(pool)=self.open(Arc::new(tokio::sync::Semaphore::new(1))).await?else{return Ok(vec![]);};
        let exists:i64=sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='duplicate_redirect'").fetch_one(&pool).await?;
        if exists==0{return Ok(vec![]);} // a newer GUI may not yet migrate its library
        let rows=sqlx::query_as::<_,RedirectRow>(REDIRECT_QUERY).fetch_all(&pool).await?;
        let matched=rows.into_iter().filter(|row|filter.matches(row)).collect::<Vec<_>>();
        Ok(tokio::task::spawn_blocking(move||matched.into_iter().filter_map(LocalRedirect::from_row).collect()).await?)
    }

}

/// One independently cancellable request and at most one blocking file-stat
/// batch. Ticket validation also remains at actual playback-thread execution.
pub(super) struct CatalogWorker {
    binding: Option<CatalogBinding>,
    sender: tokio::sync::mpsc::WeakUnboundedSender<PlaybackCommand>,
    io: Arc<tokio::sync::Semaphore>,
    active: Option<(u64, tokio::task::AbortHandle, Arc<AtomicBool>)>,
}

impl CatalogWorker {
    pub(super) fn new(
        binding: Option<CatalogBinding>,
        sender: tokio::sync::mpsc::UnboundedSender<PlaybackCommand>,
    ) -> Self {
        Self {
            binding,
            // The event-receiver thread must not keep its own audio command
            // producer alive after every owner has disconnected/shut down.
            sender: sender.downgrade(),
            io: Arc::new(tokio::sync::Semaphore::new(1)),
            active: None,
        }
    }
    fn cancel_active(&mut self) {
        if let Some((_, abort, cancelled)) = self.active.take() {
            cancelled.store(true, Ordering::Release);
            abort.abort();
        }
    }
    pub(super) fn cancel(&mut self, ticket: u64) {
        if self
            .active
            .as_ref()
            .is_some_and(|(active, _, _)| *active == ticket)
        {
            self.cancel_active();
        }
    }
    pub(super) fn request(&mut self, ticket: u64, current: Option<PathBuf>) {
        self.cancel_active();
        let Some(binding) = self.binding.clone() else {
            // No catalog mode should reach this branch, but never leave the
            // audio thread waiting on a nonexistent provider.
            if let Some(sender) = self.sender.upgrade() {
                let _ = sender.send(PlaybackCommand::EndlessCandidate { ticket, item: None });
            }
            return;
        };
        let sender = self.sender.clone();
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancelled.clone();
        let io = self.io.clone();
        let task = meliora_core::RUNTIME.spawn(async move {
            let selection = async {
                let pool = binding.open(io.clone()).await.ok().flatten()?;
                let value =
                    select_endless_candidate(pool.clone(), current, worker_cancel.clone(), io)
                        .await;
                pool.close().await;
                value
            };
            let outcome = tokio::time::timeout(Duration::from_secs(5), selection).await;
            if !worker_cancel.swap(true, Ordering::AcqRel)
                && let Some(sender) = sender.upgrade()
            {
                let _ = sender.send(PlaybackCommand::EndlessCandidate {
                    ticket,
                    item: outcome.ok().flatten(),
                });
            }
        });
        self.active = Some((ticket, task.abort_handle(), cancelled));
    }
}
impl Drop for CatalogWorker {
    fn drop(&mut self) {
        self.cancel_active();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meliora_test_support::TestDir;

    #[tokio::test]
    async fn duplicate_merge_bound_catalog_exposes_only_exact_selected_redirects(){
        let dir=TestDir::new("lf-core-duplicate-bound");let binding=CatalogBinding::new(dir.path()).unwrap();
        let filter=meliora_core::duplicate_identity::RedirectFilter::from_ids(vec![11]);
        assert!(binding.duplicate_redirects(filter.clone()).await.unwrap().is_empty());
        assert!(!dir.join("library.db").exists());
        let writer=meliora_library::db::create_pool(dir.join("library.db")).await.unwrap();
        let a=dir.join("old.wav");let b=dir.join("keeper.wav");
        fs::write(&a,b"synthetic").unwrap();fs::copy(&a,&b).unwrap();
        for(id,path)in [(11,&a),(12,&b)]{
            sqlx::query("INSERT INTO track(id,title,title_sortable,duration,location) VALUES(?,'synthetic','synthetic',4,?)").bind(id).bind(path.to_string_lossy().as_ref()).execute(&writer).await.unwrap();
        }
        use meliora_library::scan::duplicates::{MergePair,verify_pair,merge_index};
        use meliora_core::duplicate_identity::{file_signature,open_regular};
        let pair=MergePair{source_id:11,source_path:a.to_str().unwrap().into(),keeper_id:12,keeper_path:b.to_str().unwrap().into(),expected_hash:Sha256::digest(b"synthetic").into(),
            source_signature:file_signature(&open_regular(&a).unwrap()).unwrap(),keeper_signature:file_signature(&open_regular(&b).unwrap()).unwrap()};
        let cancelled=AtomicBool::new(false);
        merge_index(&writer,verify_pair(pair,&cancelled).unwrap(),&cancelled).await.unwrap();
        let r=binding.duplicate_redirects(filter).await.unwrap();assert_eq!(r.len(),1);assert_eq!((r[0].source_id,r[0].keeper_id),(11,12));assert!(r[0].raw_match);
        assert!(binding.duplicate_redirects(meliora_core::duplicate_identity::RedirectFilter::from_ids(vec![999])).await.unwrap().is_empty());
        // A completed pre-merge history row can arrive from the other
        // process after the catalog transaction. It must not resurrect the
        // old local history key or drop a second of actual listening.
        crate::history::write_rows(&writer,&[crate::history::ListenRow{ts:1,track_key:format!("local:{}",a.display()),seconds:7,meta:None}]).await.unwrap();
        assert_eq!(sqlx::query_scalar::<_,i64>("SELECT seconds FROM listen_event WHERE track_key=?").bind(format!("local:{}",b.display())).fetch_one(&writer).await.unwrap(),7);
        assert!(a.exists()&&b.exists());
    }

    #[tokio::test]
    async fn bound_catalog_is_live_read_only_and_missing_file_is_not_created() {
        let dir = TestDir::new("lf-core-catalog-readonly");
        let binding = CatalogBinding::new(dir.path()).unwrap();
        let io = Arc::new(tokio::sync::Semaphore::new(1));
        assert!(binding.open(io.clone()).await.unwrap().is_none());
        assert!(!dir.join("library.db").exists());

        // Real library migration and seed functions, rather than a parallel
        // catalog schema invented by the playback process.
        let writer = meliora_library::db::create_pool(dir.join("library.db"))
            .await
            .unwrap();
        meliora_library::testing::seed_library(&writer, 1, 3, 1).await;
        let current = dir.join("current.wav");
        let other = dir.join("other.wav");
        let absent = dir.join("absent.wav");
        fs::write(&current, b"file identity").unwrap();
        fs::write(&other, b"file identity").unwrap();
        for (id, path) in [(0, &current), (1, &absent), (2, &other)] {
            sqlx::query("UPDATE track SET location=? WHERE id=?")
                .bind(path.to_string_lossy().to_string())
                .bind(id)
                .execute(&writer)
                .await
                .unwrap();
        }
        let reader = binding.open(io.clone()).await.unwrap().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let item =
            select_endless_candidate(reader.clone(), Some(current.clone()), cancel, io.clone())
                .await
                .unwrap();
        assert_eq!(item.get_path(), &other);
        assert_eq!(item.get_db_id(), Some(2));
        assert!(
            sqlx::query("DELETE FROM track")
                .execute(&reader)
                .await
                .is_err()
        );
        reader.close().await;
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM track")
            .fetch_one(&writer)
            .await
            .unwrap();
        assert_eq!(count, 3);
        // A later catalog update is visible without restarting the core.
        fs::remove_file(other).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut worker = CatalogWorker::new(Some(binding), tx.clone());
        worker.request(7, Some(current.clone()));
        let command = tokio::time::timeout(Duration::from_secs(8), rx.recv())
            .await
            .unwrap()
            .unwrap();
        match command {
            PlaybackCommand::EndlessCandidate {
                ticket,
                item: Some(item),
            } => {
                assert_eq!(ticket, 7);
                assert_eq!(item.get_path(), &current);
            }
            _ => panic!("expected actual core catalog reply"),
        }
        writer.close().await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn redirected_catalog_database_and_sidecar_are_rejected() {
        let dir = TestDir::new("lf-core-catalog-links");
        let other = TestDir::new("lf-core-catalog-other");
        let binding = CatalogBinding::new(dir.path()).unwrap();
        let io = Arc::new(tokio::sync::Semaphore::new(1));
        let target = other.join("not-library.db");
        fs::write(&target, b"unrelated").unwrap();
        std::os::unix::fs::symlink(&target, dir.join("library.db")).unwrap();
        assert!(binding.open(io.clone()).await.is_err());
        fs::remove_file(dir.join("library.db")).unwrap();
        fs::write(dir.join("library.db"), b"test fixture").unwrap();
        std::os::unix::fs::symlink(&target, dir.join("library.db-wal")).unwrap();
        assert!(binding.open(io).await.is_err());
        assert_eq!(fs::read(&target).unwrap(), b"unrelated");
    }
}
