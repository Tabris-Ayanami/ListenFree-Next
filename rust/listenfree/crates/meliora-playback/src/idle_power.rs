//! Playback-owned, low-frequency idle inhibition. The real audio event and
//! original setting are authoritative; OS calls never run on the decoder.
use crate::thread::PlaybackState;
use std::{sync::mpsc, time::Duration};
use tokio::sync::watch;

// --- Windows：Win32 PowerRequest（DisplayRequired + SystemRequired）---

#[cfg(target_os = "windows")]
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::{
            Power::{
                PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired,
                PowerRequestSystemRequired, PowerSetRequest,
            },
            SystemServices::POWER_REQUEST_CONTEXT_VERSION,
            Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0},
        },
    },
    core::{PWSTR, w},
};

#[cfg(target_os = "windows")]
pub struct WindowsIdleRequest {
    handle: Option<HANDLE>,
}

#[cfg(target_os = "windows")]
impl WindowsIdleRequest {
    pub fn new() -> Self {
        Self { handle: None }
    }

    pub fn inhibit(&mut self) {
        // 与 macOS 分支对齐的重入门：重复 inhibit 会覆盖旧 POWER_REQUEST
        // 句柄，旧句柄从此再无 CloseHandle 机会。
        if self.handle.is_some() {
            return;
        }
        let reason = w!("Playing music");

        unsafe {
            let context = REASON_CONTEXT {
                Version: POWER_REQUEST_CONTEXT_VERSION,
                Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
                Reason: REASON_CONTEXT_0 {
                    // 真"妙"：字符串从不被修改，接口却硬要一个 mut 指针——Windows API 的风格。
                    SimpleReasonString: PWSTR(reason.as_ptr().cast_mut()),
                },
            };

            let Ok(handle) = PowerCreateRequest(&context) else {
                tracing::error!("Failed to create power request handle, not inhibiting");
                return;
            };

            // DisplayRequired 挡屏保与显示关闭,SystemRequired 挡空闲休眠
            // (DisplayRequired 不覆盖休眠),两个请求叠加在同一句柄上。
            let display = PowerSetRequest(handle, PowerRequestDisplayRequired);
            let system = PowerSetRequest(handle, PowerRequestSystemRequired);

            if let Err(e) = &display {
                tracing::error!("Failed to set display power request: {:?}", e)
            }
            if let Err(e) = &system {
                tracing::error!("Failed to set system power request: {:?}", e)
            }

            if display.is_ok() && system.is_ok() {
                self.handle = Some(handle);
            } else {
                // 任一请求失败立即释放句柄并保持 handle 为 None；本次抑制就此
                // 缺席，不会自动重试——上游 set_state/set_prevent_idle 对未变化
                // 的状态早退，只有播放/抑制状态真正翻转（暂停后再播放、设置
                // 开关往返）才会再次进入 inhibit()。
                // Explicitly clear a successfully acquired request before
                // closing the partially initialized handle.
                if display.is_ok() {
                    let _ = PowerClearRequest(handle, PowerRequestDisplayRequired);
                }
                if system.is_ok() {
                    let _ = PowerClearRequest(handle, PowerRequestSystemRequired);
                }
                if let Err(e) = CloseHandle(handle) {
                    tracing::error!("Failed to close power request handle: {:?}", e)
                }
            }
        }
    }

    pub fn uninhibit(&mut self) {
        unsafe {
            if let Some(handle) = self.handle.take() {
                for request_type in [PowerRequestDisplayRequired, PowerRequestSystemRequired] {
                    if let Err(e) = PowerClearRequest(handle, request_type) {
                        tracing::error!("Failed to clear power request: {:?}", e)
                    }
                }

                if let Err(e) = CloseHandle(handle) {
                    tracing::error!("Failed to close power request handle: {:?}", e)
                }
            }
        }
    }
}

#[cfg(windows)]
impl Drop for WindowsIdleRequest {
    fn drop(&mut self) {
        self.uninhibit();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Desired {
    Idle,
    Required,
    Shutdown,
}

/// Decoder-side state, no operating-system call or polling.
pub(crate) struct CorePowerControl {
    enabled: bool,
    playing: bool,
    tx: watch::Sender<Desired>,
}
impl CorePowerControl {
    fn publish(&self) {
        let next = if self.enabled && self.playing {
            Desired::Required
        } else {
            Desired::Idle
        };
        self.tx.send_if_modified(|value| {
            if *value == Desired::Shutdown || *value == next {
                false
            } else {
                *value = next;
                true
            }
        });
    }
    pub(crate) fn state(&mut self, value: PlaybackState) {
        self.playing = value == PlaybackState::Playing;
        self.publish();
    }
    pub(crate) fn enabled(&mut self, value: bool) {
        self.enabled = value;
        self.publish();
    }
}

trait Backend {
    fn inhibit(&mut self);
    fn release(&mut self);
}
#[cfg(windows)]
impl Backend for WindowsIdleRequest {
    fn inhibit(&mut self) {
        WindowsIdleRequest::inhibit(self);
    }
    fn release(&mut self) {
        self.uninhibit();
    }
}

/// Explicit owner lifetime. Only instantiated for the bound Windows GUI core.
/// A watch cell coalesces rapid transitions; the worker sleeps between events.
pub(crate) struct CorePowerService {
    tx: watch::Sender<Desired>,
    done: mpsc::Receiver<()>,
}
impl CorePowerService {
    #[cfg(windows)]
    pub(crate) fn start(enabled: bool) -> std::io::Result<(Self, CorePowerControl)> {
        Self::start_with(enabled, WindowsIdleRequest::new)
    }
    fn start_with<B: Backend>(
        enabled: bool,
        create: impl FnOnce() -> B + Send + 'static,
    ) -> std::io::Result<(Self, CorePowerControl)> {
        let (tx, mut rx) = watch::channel(Desired::Idle);
        let (complete, done) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("lf-core-power".into())
            .spawn(move || {
                // Construct and own the actual native handle on this worker.
                let mut backend = create();
                let mut applied = false;
                loop {
                    let next = *rx.borrow_and_update();
                    if next == Desired::Shutdown {
                        break;
                    }
                    let required = next == Desired::Required;
                    if applied != required {
                        if required {
                            backend.inhibit();
                        } else {
                            backend.release();
                        }
                        applied = required;
                    }
                    if meliora_core::RUNTIME.block_on(rx.changed()).is_err() {
                        break;
                    }
                }
                if applied {
                    backend.release();
                }
                let _ = complete.send(());
            })?;
        Ok((
            Self {
                tx: tx.clone(),
                done,
            },
            CorePowerControl {
                enabled,
                playing: false,
                tx,
            },
        ))
    }
    /// Ordered explicit shutdown. If an OS call stalls, process shutdown remains
    /// bounded and Windows also closes the process's own request handle.
    pub(crate) fn finish(self) {
        self.tx.send_replace(Desired::Shutdown);
        if self.done.recv_timeout(Duration::from_secs(2)).is_err() {
            tracing::warn!("independent power request cleanup timed out");
        }
    }
}
impl Drop for CorePowerService {
    fn drop(&mut self) {
        self.tx.send_replace(Desired::Shutdown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fake(mpsc::Sender<bool>);
    impl Backend for Fake {
        fn inhibit(&mut self) {
            let _ = self.0.send(true);
        }
        fn release(&mut self) {
            let _ = self.0.send(false);
        }
    }
    #[test]
    fn bound_worker_applies_only_playing_setting_edges_and_releases_on_shutdown() {
        let (tx, rx) = mpsc::channel();
        let (service, mut control) = CorePowerService::start_with(true, move || Fake(tx)).unwrap();
        let edge = || rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(20)).is_err());
        control.state(PlaybackState::Playing);
        assert!(edge());
        control.state(PlaybackState::Playing);
        control.enabled(true);
        assert!(rx.recv_timeout(Duration::from_millis(20)).is_err());
        control.enabled(false);
        assert!(!edge());
        control.state(PlaybackState::Paused);
        control.enabled(true);
        assert!(rx.recv_timeout(Duration::from_millis(20)).is_err());
        control.state(PlaybackState::Playing);
        assert!(edge());
        control.state(PlaybackState::Stopped);
        assert!(!edge());
        control.state(PlaybackState::Playing);
        assert!(edge());
        service.finish();
        assert!(!edge());
        // A late playback event cannot undo the terminal state.
        control.state(PlaybackState::Paused);
        control.state(PlaybackState::Playing);
        assert_eq!(*control.tx.borrow(), Desired::Shutdown);
    }
}
