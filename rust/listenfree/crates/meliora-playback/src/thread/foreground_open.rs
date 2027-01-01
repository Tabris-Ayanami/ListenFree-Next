//! Resolve/open an uncached authorized online selection outside the command
//! pump. The pump owns the only receiver and installs only its current result.
use super::{
    audio_engine::OnlineRefresh,
    media_controller::{MediaController, OpenPurpose, PreparedMedia},
    prepared_head::PreparedHead,
};
use meliora_core::media::{errors::PlaybackStartError, http_source::MediaAccess};
use std::{
    path::PathBuf,
    sync::{
        Arc, mpsc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

const OPEN_DEADLINE: Duration = Duration::from_secs(60);
// A cancelled network/decoder call can take time to unwind. Bound concurrent
// detached work even if the user clicks many tracks in rapid succession.
const MAX_OPEN_WORKERS: usize = 3;

pub(super) struct PendingOnlineOpen {
    pub uid: u64,
    pub path: PathBuf,
    pub access: MediaAccess,
    pub seek: Option<f64>,
    pub restore_offset: Option<(u64, u64)>,
    deadline: Instant,
    cancel: Arc<AtomicBool>,
    cancel_on_drop: bool,
    rx: mpsc::Receiver<Result<PreparedMedia, PlaybackStartError>>,
}

fn failed(message: &str) -> PlaybackStartError {
    PlaybackStartError::MediaError(message.into())
}

struct WorkerSlot(Arc<AtomicUsize>);
impl Drop for WorkerSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl PendingOnlineOpen {
    pub fn spawn(
        uid: u64,
        path: PathBuf,
        hook: OnlineRefresh,
        cancel: Arc<AtomicBool>,
        workers: &Arc<AtomicUsize>,
    ) -> Result<Self, PlaybackStartError> {
        if !hook.access.can_resolve_queue_marker() {
            return Err(failed("media access denied"));
        }
        let mut active = workers.load(Ordering::Acquire);
        loop {
            if active >= MAX_OPEN_WORKERS {
                return Err(failed("previous online open requests are still unwinding"));
            }
            match workers.compare_exchange_weak(active, active + 1, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => break,
                Err(actual) => active = actual,
            }
        }
        let slot = WorkerSlot(workers.clone());
        let deadline = Instant::now() + OPEN_DEADLINE;
        let worker_cancel = cancel.clone();
        let worker_path = path.clone();
        let access = hook.access.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new().name("media-foreground-open".into()).spawn(move || {
            let _slot = slot;
            let cancelled = || worker_cancel.load(Ordering::Acquire) || Instant::now() >= deadline;
            let result = (|| {
                if cancelled() { return Err(failed("online open cancelled")); }
                if !hook.access.can_resolve_queue_marker() {
                    return Err(failed("media access denied"));
                }
                let transport = (hook.retry)().ok_or_else(|| {
                    if hook.access.can_resolve_queue_marker() {
                        failed("online stream resolution failed")
                    } else { failed("media access denied") }
                })?;
                if cancelled() { return Err(failed("online open cancelled")); }
                if !hook.access.validate_path(&transport) {
                    return Err(failed("media access denied"));
                }
                let ((mut stream, duration_ms, lease), renewed) =
                    MediaController::open_stream_with_transport(
                        &transport, Some(hook.retry.clone()), OpenPurpose::Playback,
                        hook.access.clone(), Some(&worker_cancel),
                    )?;
                if cancelled() { return Err(failed("online open cancelled")); }
                // Prime a small, lossless PCM prefix off the pump. Preserve
                // decoded frames instead of seeking/re-opening a signed URL.
                let strict_prefix = matches!(&hook.access, MediaAccess::Approved { .. });
                #[cfg(feature = "listenfree_source_smoke")]
                let strict_prefix = strict_prefix || matches!(&hook.access, MediaAccess::Fixture { .. });
                let head = if strict_prefix {
                    PreparedHead::collect_for_open(stream.as_mut(), 100, &worker_cancel)?
                } else {
                    // Live radio and other provider-specific decoders may
                    // not expose a seekable, zero-based PCM prefix.
                    None
                };
                if cancelled() { return Err(failed("online open cancelled")); }
                Ok(PreparedMedia {
                    path: worker_path,
                    transport_path: renewed.unwrap_or(transport),
                    stream,
                    duration_ms,
                    access: hook.access,
                    lease,
                    head,
                    consumed_head: 0,
                })
            })();
            if !cancelled() { let _ = tx.send(result); }
        }).map_err(|_| failed("could not start online open worker"))?;
        Ok(Self { uid, path, access, seek: None, restore_offset: None, deadline, cancel, cancel_on_drop: true, rx })
    }

    // The attached decoder retains the same refresh closure. Its midstream
    // renewal must remain live after this foreground request commits.
    pub fn keep_refresh_alive(&mut self) {
        self.cancel_on_drop = false;
    }

    pub fn poll(&self) -> Option<Result<PreparedMedia, PlaybackStartError>> {
        if Instant::now() >= self.deadline {
            return Some(Err(failed("online stream open timed out")));
        }
        match self.rx.try_recv() {
            Ok(value) => Some(value),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(failed("online open worker exited"))),
        }
    }
}

impl Drop for PendingOnlineOpen {
    fn drop(&mut self) {
        if self.cancel_on_drop { self.cancel.store(true, Ordering::Release); }
    }
}
