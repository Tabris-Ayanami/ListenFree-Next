//! Windows-only taskbar progress, not part of SMTC and not coupled to audio.
//! All potentially blocking Shell calls and the COM apartment live on one
//! dedicated worker; producers only publish a bounded latest-value snapshot.
use super::taskbar_model::{Phase, Progress, progress};
use crate::ui::models::PlaybackInfo;
use gpui::{App, Global, Subscription, Window};
use meliora_playback::thread::PlaybackState;
use meliora_settings::SettingsGlobal;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    ffi::c_void,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::{oneshot, watch};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    UI::{
        Shell::{
            DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass,
            TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED, TaskbarList,
        },
        WindowsAndMessaging::{IsWindow, RegisterWindowMessageW, WM_NCDESTROY},
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Snapshot {
    progress: Progress,
    refresh: u64,
}

struct TaskbarProgress {
    alive: Arc<AtomicBool>,
    ready: bool,
    tx: watch::Sender<Snapshot>,
    _subscriptions: Vec<Subscription>,
}
impl Global for TaskbarProgress {}
impl Drop for TaskbarProgress {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
        // Wake the worker even when a registered Shell hook still holds a sender.
        force_refresh(&self.tx);
    }
}

pub(crate) fn available(cx: &App) -> bool {
    cx.try_global::<TaskbarProgress>()
        .is_some_and(|state| state.ready && !state.tx.is_closed())
}

/// Shell may discard a taskbar button while the window is hidden or Explorer
/// is restarted. Reapply a full snapshot on reactivation, also when paused.
pub(crate) fn refresh(cx: &App) {
    if let Some(state) = cx.try_global::<TaskbarProgress>() {
        force_refresh(&state.tx);
    }
}

fn force_refresh(tx: &watch::Sender<Snapshot>) {
    tx.send_modify(|last| last.refresh = last.refresh.wrapping_add(1));
}

/// The Shell sends this message on first creation and after Explorer rebuilds
/// the button. The callback only publishes a snapshot; no Shell RPC on GUI thread.
struct ShellHook {
    message: u32,
    tx: watch::Sender<Snapshot>,
    alive: Arc<AtomicBool>,
}
fn install_shell_hook(hwnd: HWND, tx: watch::Sender<Snapshot>, alive: Arc<AtomicBool>) {
    let message = unsafe { RegisterWindowMessageW(windows::core::w!("TaskbarButtonCreated")) };
    if message == 0 {
        return;
    }
    let data = Box::into_raw(Box::new(ShellHook { message, tx, alive }));
    // UI thread owns the HWND; each registration has a unique data/id pair.
    if !unsafe { SetWindowSubclass(hwnd, Some(shell_proc), data as usize, data as usize).as_bool() }
    {
        unsafe {
            drop(Box::from_raw(data));
        }
        tracing::debug!("TaskbarButtonCreated hook unavailable; activation refresh remains active");
    }
}
unsafe extern "system" fn shell_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    // SetWindowSubclass supplies this exact registered, UI-thread-owned box.
    let hook = unsafe { &*(data as *const ShellHook) };
    if msg == hook.message {
        force_refresh(&hook.tx);
    }
    if msg == WM_NCDESTROY {
        hook.alive.store(false, Ordering::Release);
        force_refresh(&hook.tx);
        // Remove before freeing; preserve the default GPUI/Win32 procedure.
        let removed = unsafe { RemoveWindowSubclass(hwnd, Some(shell_proc), id).as_bool() };
        let result = unsafe { DefSubclassProc(hwnd, msg, w, l) };
        if removed {
            unsafe {
                drop(Box::from_raw(data as *mut ShellHook));
            }
        }
        return result;
    }
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

pub(crate) fn retire(cx: &mut App) {
    if cx.has_global::<TaskbarProgress>() {
        drop(cx.remove_global::<TaskbarProgress>());
    }
}

fn snapshot(cx: &App) -> Progress {
    let playback = cx.global::<PlaybackInfo>();
    let phase = match playback.playback_state.read(cx) {
        PlaybackState::Playing => Phase::Playing,
        PlaybackState::Paused => Phase::Paused,
        PlaybackState::Stopped => Phase::Stopped,
    };
    progress(
        cx.global::<SettingsGlobal>()
            .model
            .read(cx)
            .interface
            .show_taskbar_progress,
        phase,
        *playback.position.read(cx),
        *playback.duration.read(cx),
    )
}

pub(crate) fn init(cx: &mut App, window: &Window) {
    retire(cx);
    let Ok(raw) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = raw.as_raw() else {
        return;
    };
    // Send the numeric identity, not a COM object or UI window across threads.
    let hwnd = handle.hwnd.get();
    let (tx, rx) = watch::channel(Snapshot {
        progress: snapshot(cx),
        refresh: 0,
    });
    let (ready_tx, ready_rx) = oneshot::channel();
    let alive = Arc::new(AtomicBool::new(true));
    let worker_alive = alive.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("listenfree-taskbar".into())
        .spawn(move || {
            worker(hwnd, worker_alive, rx, ready_tx);
        })
    {
        tracing::warn!(%error, "Taskbar progress worker could not start");
        return;
    }
    let publish = {
        let tx = tx.clone();
        move |cx: &mut App| {
            let next = snapshot(cx);
            tx.send_if_modified(|last| {
                if last.progress == next {
                    false
                } else {
                    last.progress = next;
                    true
                }
            });
        }
    };
    let playback = cx.global::<PlaybackInfo>().clone();
    let settings = cx.global::<SettingsGlobal>().model.clone();
    let subscriptions = vec![
        cx.observe(&settings, {
            let publish = publish.clone();
            move |_, cx| publish(cx)
        }),
        cx.observe(&playback.position, {
            let publish = publish.clone();
            move |_, cx| publish(cx)
        }),
        cx.observe(&playback.duration, {
            let publish = publish.clone();
            move |_, cx| publish(cx)
        }),
        cx.observe(&playback.playback_state, move |_, cx| publish(cx)),
    ];
    install_shell_hook(HWND(hwnd as *mut c_void), tx.clone(), alive.clone());
    cx.set_global(TaskbarProgress {
        alive: alive.clone(),
        ready: false,
        tx,
        _subscriptions: subscriptions,
    });
    cx.spawn(async move |cx| {
        let ready = ready_rx.await.unwrap_or(false);
        let _ = cx.update(|cx| {
            if cx
                .try_global::<TaskbarProgress>()
                .is_some_and(|s| Arc::ptr_eq(&alive, &s.alive))
            {
                cx.global_mut::<TaskbarProgress>().ready = ready;
                cx.refresh_windows();
            }
        });
    })
    .detach();
}

struct ComApartment;
impl ComApartment {
    fn init() -> windows::core::Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        }
        Ok(Self)
    }
}
impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn worker(
    raw_hwnd: isize,
    alive: Arc<AtomicBool>,
    mut rx: watch::Receiver<Snapshot>,
    ready: oneshot::Sender<bool>,
) {
    // Guard is declared before the interface so the COM pointer drops first.
    let apartment = ComApartment::init();
    let Ok(_apartment) = apartment else {
        let _ = ready.send(false);
        tracing::warn!("Taskbar COM initialization failed");
        return;
    };
    let list: windows::core::Result<ITaskbarList3> =
        unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) };
    let Ok(list) = list else {
        let _ = ready.send(false);
        tracing::warn!("TaskbarList activation failed");
        return;
    };
    if let Err(error) = unsafe { list.HrInit() } {
        let _ = ready.send(false);
        tracing::warn!(%error, "TaskbarList HrInit failed");
        return;
    }
    let hwnd = HWND(raw_hwnd as *mut c_void);
    if !alive.load(Ordering::Acquire) || !unsafe { IsWindow(Some(hwnd)).as_bool() } {
        let _ = ready.send(false);
        return;
    }
    let _ = ready.send(true);
    let mut previous = None;
    let mut refresh = 0;
    loop {
        if !alive.load(Ordering::Acquire) || !unsafe { IsWindow(Some(hwnd)).as_bool() } {
            break;
        }
        let snapshot = *rx.borrow_and_update();
        if refresh != snapshot.refresh {
            previous = None;
            refresh = snapshot.refresh;
        }
        let next = snapshot.progress;
        if previous != Some(next) {
            match apply(&list, hwnd, previous, next) {
                Ok(()) => previous = Some(next),
                Err(error) => {
                    tracing::debug!(%error, "Taskbar progress update failed");
                    previous = None;
                }
            }
        }
        if futures::executor::block_on(rx.changed()).is_err() {
            break;
        }
    }
}

fn apply(
    list: &ITaskbarList3,
    hwnd: HWND,
    previous: Option<Progress>,
    next: Progress,
) -> windows::core::Result<()> {
    let (flag, value) = match next {
        Progress::Hidden => (TBPF_NOPROGRESS, None),
        Progress::Playing {
            position_ms,
            duration_ms,
        } => (TBPF_NORMAL, Some((position_ms, duration_ms))),
        Progress::Paused {
            position_ms,
            duration_ms,
        } => (TBPF_PAUSED, Some((position_ms, duration_ms))),
    };
    // Only switch flag when necessary; the ordinary position update is one RPC.
    if previous.is_none_or(|old| std::mem::discriminant(&old) != std::mem::discriminant(&next)) {
        unsafe {
            list.SetProgressState(hwnd, flag)?;
        }
    }
    if let Some((position, duration)) = value {
        unsafe {
            list.SetProgressValue(hwnd, position, duration)?;
        }
    }
    Ok(())
}
