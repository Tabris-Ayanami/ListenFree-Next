//! Main-window close semantics:
//! Tray minimization is decided first by the platform tray. The explicit tray
//! Quit command remains an explicit exit. Close-to-quit exits directly without
//! a blocking confirmation dialog, while close-to-tray hides to the system tray.
use gpui::{App, AppContext, Global, Window};
use meliora_settings::SettingsGlobal;
use meliora_playback::interface::PlaybackInterface;
use meliora_core::toasts::{Toast, emit_toast};
use cntp_i18n::tr;

struct PlayerQuitPending(bool);
impl Global for PlayerQuitPending {}

pub(crate) fn pending(cx: &App) -> bool {
    cx.try_global::<PlayerQuitPending>().is_some_and(|state| state.0)
}

/// Explicit whole-player Quit (tray or menu/shortcut), distinct from closing
/// or restarting just the GUI in independent-core acceptance mode. The host
/// must confirm shutdown off the UI thread before the window is destroyed.
pub(crate) fn quit_player(cx: &mut App) {
    prepare_to_quit(cx, Box::new(|ready, cx| {
        if ready { cx.quit(); }
    }));
}

/// Share the explicit Quit barrier with installation. Neither a download
/// timeout nor a failed core acknowledgement may start the installer.
pub(crate) fn prepare_to_quit(cx: &mut App, done: Box<dyn FnOnce(bool, &mut App)>) {
    if pending(cx) { done(false, cx); return; }
    #[cfg(feature="online_sources")]
    if let Some(mut idle)=crate::ui::downloads::pause_for_quit(cx){
        cx.set_global(PlayerQuitPending(true));
        cx.spawn(async move|cx|{
            let saved=meliora_core::RUNTIME.spawn(async move{
                tokio::time::timeout(std::time::Duration::from_secs(30),async{
                    loop{
                        if *idle.borrow_and_update(){break true;}
                        if idle.changed().await.is_err(){break false;}
                    }
                }).await.unwrap_or(false)
            }).await.unwrap_or(false);
            let _=cx.update(|cx|{
                cx.set_global(PlayerQuitPending(false));
                if saved {
                    prepare_to_quit(cx, done);
                } else {
                    emit_toast(Toast::warning("下载任务仍在安全保存，请稍后重试退出 / Downloads are still safely finalizing; retry exit.".into()));
                    done(false, cx);
                }
            });
        }).detach();
        return;
    }
    let ticket = match cx.try_global::<PlaybackInterface>()
        .map(|playback| playback.remote_shutdown_request()).transpose() {
        Ok(ticket) => ticket.flatten(),
        Err(error) => {
            report_quit_failure(&error, cx);
            done(false, cx);
            return;
        }
    };
    let Some(ticket) = ticket else {
        done(true, cx);
        return;
    };
    cx.set_global(PlayerQuitPending(true));
    let shutdown = cx.background_executor().spawn(async move { ticket.execute() });
    cx.spawn(async move |cx| {
        let result = shutdown.await;
        let _ = cx.update(|cx| {
            cx.set_global(PlayerQuitPending(false));
            match result {
                Ok(()) => done(true, cx),
                Err(error) => {
                    report_quit_failure(&error, cx);
                    done(false, cx);
                }
            }
        });
    }).detach();
}

fn report_quit_failure(error: &anyhow::Error, cx: &mut App) {
    // A tray request can originate while the main window is hidden. A
    // failed shutdown must be visible instead of disappearing into a toast.
    #[cfg(any(windows, target_os = "macos"))]
    crate::tray::show_main_window(cx);
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = cx;
    tracing::warn!(%error, "explicit player shutdown was not confirmed");
    emit_toast(Toast::warning(tr!("LF_CORE_QUIT_UNCONFIRMED",
        "Could not confirm that the playback core has exited. Reconnect or try again.")));
}

/// Returns false for the OS close hook, even when quit is scheduled.
/// Always quits directly without a confirmation dialog.
pub(crate) fn request_quit(_window: &mut Window, cx: &mut App) -> bool {
    if pending(cx) {
        return false;
    }
    let tray_enabled = cx
        .try_global::<SettingsGlobal>()
        .map(|global| global.model.read(cx).interface.tray_enabled)
        .unwrap_or(true);
    let core_tray = cx
        .try_global::<PlaybackInterface>()
        .is_some_and(|interface| interface.remote_tray_profile().is_some());
    let quit_core = core_tray || !tray_enabled;
    if quit_core {
        quit_player(cx);
    } else {
        cx.quit();
    }
    false
}

pub(crate) fn request_close(window: &mut Window, cx: &mut App) {
    #[cfg(any(windows,target_os="macos"))]
    crate::tray::request_close(window,cx);
    #[cfg(not(any(windows,target_os="macos")))]
    request_quit(window,cx);
}

// Explicit tray hide intent, separate from asynchronous OS visibility. A
// later show request invalidates a pending deferred detach even before Win32
// processes ShowWindowAsync. Never unload an ordinarily minimized window.
#[cfg(any(windows,test))]
#[derive(Clone,Copy,Default)]
pub(crate) struct HiddenIntent{generation:u64,hidden:bool}
#[cfg(any(windows,test))]
impl HiddenIntent{
    pub(crate) fn set(&mut self,hidden:bool){self.generation=self.generation.wrapping_add(1);self.hidden=hidden;}
    pub(crate) fn token(self)->Option<u64>{self.hidden.then_some(self.generation)}
    pub(crate) fn matches(self,token:u64)->bool{self.hidden&&self.generation==token}
}
#[cfg(windows)]
impl gpui::Global for HiddenIntent{}


#[cfg(test)]
#[test]
fn hidden_tray_intent_rejects_stale_detach_after_reopen(){
    let mut intent=HiddenIntent::default();
    assert!(intent.token().is_none());
    intent.set(true);let first=intent.token().unwrap();
    assert!(intent.matches(first));
    intent.set(false);assert!(!intent.matches(first));
    intent.set(true);let second=intent.token().unwrap();
    assert_ne!(first,second);assert!(!intent.matches(first));assert!(intent.matches(second));
}
