//! Independent Windows SMTC owner. Hidden non-rendering HWND, one message
//! pump, latest authoritative state, and no GPUI/GPU or PCM in the service.
use crate::{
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
    wake: Wake,
    stop: AtomicBool,
}
#[derive(Clone)]
pub(crate) struct MediaEvents(Arc<Shared>);
impl MediaEvents {
    pub(crate) fn publish(&self, event: &PlaybackEvent) {
        if self.0.stop.load(Ordering::Acquire) {
            return;
        }
        let mut s = self.0.snapshot.lock().unwrap_or_else(|p| p.into_inner());
        let changed = s.ingest(event);
        drop(s);
        if changed {
            self.0.wake.notify();
        }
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
    pub(crate) fn start(sender: UnboundedSender<PlaybackCommand>) -> anyhow::Result<Self> {
        let shared = Arc::new(Shared {
            snapshot: Mutex::new(Snapshot::default()),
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
        self.shared.wake.notify();
        let _ = self.done.recv_timeout(Duration::from_secs(2));
    }
}
impl Drop for CoreMediaService {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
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
            if let Err(error) =
                futures::executor::block_on(apply(&mut controller, &previous, &next))
            {
                tracing::warn!("independent SMTC state update failed: {error}");
            } else {
                previous = next;
            }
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

async fn apply(
    controller: &mut WindowsMediaController,
    old: &Snapshot,
    new: &Snapshot,
) -> anyhow::Result<()> {
    let reset = old.track_epoch != new.track_epoch || (old.art.is_some() && new.art.is_none());
    if reset {
        if let Some(path) = &new.path {
            let path = if meliora_core::media::is_http_path(path) {
                std::path::Path::new("Online track")
            } else {
                path.as_path()
            };
            controller.new_file(path).await?;
        } else {
            controller.clear()?;
        }
    }
    if reset || old.metadata != new.metadata {
        if let Some(meta) = &new.metadata {
            controller.metadata_changed(meta).await?;
        }
    }
    if reset || !same_art(&old.art, &new.art) {
        if let Some(cover) = &new.art {
            controller.album_art_changed(cover).await?;
        }
    }
    if reset || old.duration != new.duration {
        controller.duration_changed(new.duration).await?;
    }
    if reset || old.position != new.position || old.duration != new.duration {
        controller.position_changed(new.position).await?;
    }
    if reset || old.repeat != new.repeat {
        controller.repeat_state_changed(new.repeat).await?;
    }
    if reset || old.shuffle != new.shuffle {
        controller.shuffle_state_changed(new.shuffle).await?;
    }
    if reset || old.state != new.state {
        controller.playback_state_changed(new.state).await?;
    }
    Ok(())
}
