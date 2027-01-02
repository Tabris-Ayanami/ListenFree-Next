//! Independent Windows SMTC owner. Hidden non-rendering HWND, one message
//! pump, latest authoritative state, and no GPUI/GPU or PCM in the service.
use crate::{
    core_ipc::{CatalogBinding, is_local_path},
    events::{PlaybackCommand, PlaybackEvent},
    media_session_state::{Snapshot, same_art},
    windows_media::WindowsMediaController,
};
use std::{
    ffi::c_void,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use tokio::sync::mpsc::UnboundedSender;
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, WAIT_OBJECT_0},
        System::{
            Threading::{CreateEventW, INFINITE, SetEvent},
            WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, MWMO_INPUTAVAILABLE,
            MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, QS_ALLINPUT, TranslateMessage,
            WM_QUIT, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
        },
    },
    core::{PCWSTR, w},
};

struct Wake(usize);
impl Wake {
    fn new() -> anyhow::Result<Self> {
        Ok(Self(
            unsafe { CreateEventW(None, false, false, PCWSTR::null())? }.0 as usize,
        ))
    }
    fn handle(&self) -> HANDLE {
        HANDLE(self.0 as *mut c_void)
    }
    fn notify(&self) {
        let _ = unsafe { SetEvent(self.handle()) };
    }
}
impl Drop for Wake {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.handle()) };
    }
}

struct Shared {
    snapshot: Mutex<Snapshot>,
    catalog: CatalogBinding,
    io: Arc<tokio::sync::Semaphore>,
    artwork_task: Mutex<Option<tokio::task::AbortHandle>>,
    wake: Wake,
    stop: AtomicBool,
}
#[derive(Clone)]
pub(crate) struct MediaEvents(Arc<Shared>);
enum StaticSource {
    Local(std::path::PathBuf),
    #[cfg(feature = "online_sources")]
    Catalog(String),
}
impl Shared {
    fn cancel_artwork(&self) {
        if let Some(task) = self.artwork_task.lock().unwrap_or_else(|p| p.into_inner()).take() {
            task.abort();
        }
    }
}
impl MediaEvents {
    pub(crate) fn publish(&self, event: &PlaybackEvent) {
        if self.0.stop.load(Ordering::Acquire) {
            return;
        }
        let mut s = self.0.snapshot.lock().unwrap_or_else(|p| p.into_inner());
        let changed = s.ingest(event);
        let epoch = s.track_epoch;
        let source = match event {
            PlaybackEvent::SongChanged(path) if is_local_path(path) =>
                Some(StaticSource::Local(path.clone())),
            #[cfg(feature = "online_sources")]
            PlaybackEvent::SystemMediaTrackDetails { cover: Some(url), .. } if s.path.is_some() =>
                Some(StaticSource::Catalog(url.clone())),
            _ => None
        };
        drop(s);
        if matches!(event, PlaybackEvent::SongChanged(_) | PlaybackEvent::StateChanged(crate::thread::PlaybackState::Stopped)) {
            self.0.cancel_artwork();
        }
        if changed {
            self.0.wake.notify();
        }
        if let Some(source) = source {
            self.request_artwork(epoch, source);
        }
    }

    fn request_artwork(&self, epoch: u64, source: StaticSource) {
        // Only one request for the current identity. Do not put network,
        // database, image decoding, or any shell call on the audio/IPC pump.
        self.0.cancel_artwork();
        let shared = Arc::downgrade(&self.0);
        let catalog = self.0.catalog.clone();
        let io = self.0.io.clone();
        let task = meliora_core::RUNTIME.spawn(async move {
            let fetch = async move {
                match source {
                    StaticSource::Local(path) => catalog.static_thumbnail(&path, io).await.ok().flatten(),
                    #[cfg(feature = "online_sources")]
                    StaticSource::Catalog(url) =>
                        meliora_core::online_sources::catalog_search::fetch_catalog_cover_cached(&url)
                            .await.ok().flatten().map(|bytes| bytes.to_vec()),
                }
            };
            let Ok(Some(bytes)) = tokio::time::timeout(Duration::from_secs(15), fetch).await else { return; };
            let Some(shared) = shared.upgrade() else { return; };
            if shared.stop.load(Ordering::Acquire) { return; }
            let mut snapshot = shared.snapshot.lock().unwrap_or_else(|p| p.into_inner());
            let changed = snapshot.accept_fallback(epoch, Arc::from(bytes));
            drop(snapshot);
            if changed { shared.wake.notify(); }
        });
        *self.0.artwork_task.lock().unwrap_or_else(|p| p.into_inner()) = Some(task.abort_handle());
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}
struct HiddenWindow(HWND);
impl Drop for HiddenWindow {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

pub(crate) struct CoreMediaService {
    shared: Arc<Shared>,
    done: mpsc::Receiver<()>,
}
impl CoreMediaService {
    pub(crate) fn start(sender: UnboundedSender<PlaybackCommand>, catalog: CatalogBinding) -> anyhow::Result<Self> {
        let shared = Arc::new(Shared {
            snapshot: Mutex::new(Snapshot::default()),
            catalog,
            io: Arc::new(tokio::sync::Semaphore::new(1)),
            artwork_task: Mutex::new(None),
            wake: Wake::new()?,
            stop: AtomicBool::new(false),
        });
        let state = shared.clone();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let (done_tx, done) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("lf-core-smtc".into())
            .spawn(move || {
                let result = run(state, sender, ready_tx);
                if let Err(e) = result {
                    tracing::warn!("independent SMTC unavailable: {e}");
                }
                let _ = done_tx.send(());
            })?;
        let service = Self { shared, done };
        // If initialization is slow or fails, Drop cancels any late owner and
        // the visible GUI is free to use its original session.
        ready_rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| anyhow::anyhow!("SMTC initialization unavailable"))?;
        Ok(service)
    }
    pub(crate) fn events(&self) -> MediaEvents {
        MediaEvents(self.shared.clone())
    }
    pub(crate) fn finish(self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.cancel_artwork();
        self.shared.wake.notify();
        let _ = self.done.recv_timeout(Duration::from_secs(2));
    }
}
impl Drop for CoreMediaService {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.cancel_artwork();
        self.shared.wake.notify();
    }
}

fn run(
    shared: Arc<Shared>,
    sender: UnboundedSender<PlaybackCommand>,
    ready: mpsc::SyncSender<()>,
) -> anyhow::Result<()> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;
    // Built-in top-level STATIC class, never ShowWindow. A message-only
    // window is not a window suitable for the SMTC interop contract.
    let hwnd = HiddenWindow(unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("ListenFree Next"),
            WS_OVERLAPPED,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )?
    });
    let mut controller = WindowsMediaController::create(sender, hwnd.0)?;
    if shared.stop.load(Ordering::Acquire) || ready.send(()).is_err() {
        controller.deactivate();
        return Ok(());
    }
    let mut previous = Snapshot::default();
    let handles = [shared.wake.handle()];
    while !shared.stop.load(Ordering::Acquire) {
        // Handle the actual Win32 queue or the coalesced playback wake,
        // whichever arrives first. No idle timer samples the playback clock.
        let result = unsafe {
            MsgWaitForMultipleObjectsEx(Some(&handles), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
        };
        if shared.stop.load(Ordering::Acquire) {
            break;
        }
        if result == WAIT_OBJECT_0 {
            let next = shared
                .snapshot
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            futures::executor::block_on(apply(&mut controller, &previous, &next));
            previous = next;
        } else if result.0 == WAIT_OBJECT_0.0 + 1 {
            let mut message = MSG::default();
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                if message.message == WM_QUIT {
                    shared.stop.store(true, Ordering::Release);
                    break;
                }
                unsafe {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        } else {
            break;
        }
    }
    let _ = controller.clear();
    controller.deactivate();
    Ok(())
}

// Individual shell operations may fail independently. In particular,
 // an unsupported cover must never prevent pause/seek/next status updates.
fn report(result: anyhow::Result<()>, field: &str) {
    if let Err(error) = result {
        tracing::warn!(%error, field, "independent SMTC update failed");
    }
}

async fn apply(controller: &mut WindowsMediaController, old: &Snapshot, new: &Snapshot) {
    let reset = old.track_epoch != new.track_epoch;
    // New track retires all previous presentation, then send transport first.
    if reset {
        if let Some(path) = &new.path {
            let online = !is_local_path(path);
            let path = if online { std::path::Path::new("Online track") } else { path.as_path() };
            report(controller.new_file(path).await, "track");
        } else {
            report(controller.clear(), "clear");
        }
    }
    if reset || old.state != new.state {
        report(controller.playback_state_changed(new.state).await, "state");
    }
    if reset || old.position != new.position || old.duration != new.duration {
        report(controller.timeline_changed(new.duration, new.position).await, "timeline");
    }
    if reset || old.repeat != new.repeat {
        report(controller.repeat_state_changed(new.repeat).await, "repeat");
    }
    if reset || old.shuffle != new.shuffle {
        report(controller.shuffle_state_changed(new.shuffle).await, "shuffle");
    }
    if reset || old.metadata != new.metadata {
        if let Some(meta) = &new.metadata {
            report(controller.metadata_changed(meta).await, "metadata");
        }
    }
    if reset || !same_art(old.effective_art(), new.effective_art())
        || (!controller.has_artwork() && !same_art(&old.fallback_art, &new.fallback_art)) {
        if let Some(cover) = new.effective_art() {
            let result = controller.album_art_changed(cover).await;
            // If a corrupt embedded picture fails and the bound static
            // catalog/library still is available, prefer the usable still.
            if result.is_err() && new.art.is_some()
                && let Some(fallback) = &new.fallback_art
                && !Arc::ptr_eq(cover, fallback) {
                report(controller.album_art_changed(fallback).await, "fallback artwork");
            } else {
                report(result, "artwork");
            }
        } else if old.effective_art().is_some() && !reset {
            report(controller.clear_artwork(), "clear artwork");
        }
    }
}
