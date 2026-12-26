//! Main-window close semantics from original platform_settings.cpp:320-341.
//! Tray minimization is decided first by the platform tray. The explicit tray
//! Quit command remains an explicit exit (original sets quitting_=true).
//! A real close-to-quit request uses the original localized question, default
//! No. A core-owned native tray preserves the original close-to-tray versus
//! close-to-quit preference. The legacy opt-in GUI-only tray keeps the
//! previous detach-on-close acceptance route until the native icon is ready.
use gpui::{AnyWindowHandle, App, AppContext, Global, PromptButton, PromptLevel, Window, WindowId};
use meliora_settings::SettingsGlobal;
use meliora_playback::interface::PlaybackInterface;
use meliora_core::toasts::{Toast, emit_toast};
use cntp_i18n::tr;

struct PromptPending(Option<WindowId>);
impl Global for PromptPending {}
struct PlayerQuitPending(bool);
impl Global for PlayerQuitPending {}

pub(crate) fn pending(cx: &App) -> bool {
    cx.try_global::<PromptPending>().is_some_and(|state| state.0.is_some())
        || cx.try_global::<PlayerQuitPending>().is_some_and(|state| state.0)
}

/// Explicit whole-player Quit (tray or menu/shortcut), distinct from closing
/// or restarting just the GUI in independent-core acceptance mode. The host
/// must confirm shutdown off the UI thread before the window is destroyed.
pub(crate) fn quit_player(cx: &mut App) {
    if pending(cx) { return; }
    #[cfg(feature="online_sources")]
    if let Some(mut idle)=crate::ui::downloads::pause_for_quit(cx){
        cx.set_global(PlayerQuitPending(true));
        cx.spawn(async move|cx|{
            let done=meliora_core::RUNTIME.spawn(async move{
                tokio::time::timeout(std::time::Duration::from_secs(30),async{
                    loop{
                        if *idle.borrow_and_update(){break true;}
                        if idle.changed().await.is_err(){break false;}
                    }
                }).await.unwrap_or(false)
            }).await.unwrap_or(false);
            let _=cx.update(|cx|{
                cx.set_global(PlayerQuitPending(false));
                if done{quit_player(cx);}else{emit_toast(Toast::warning("下载任务仍在安全保存，请稍后重试退出 / Downloads are still safely finalizing; retry exit.".into()));}
            });
        }).detach();
        return;
    }
    let ticket = match cx.try_global::<PlaybackInterface>()
        .map(|playback| playback.remote_shutdown_request()).transpose() {
        Ok(ticket) => ticket.flatten(),
        Err(error) => {
            report_quit_failure(&error, cx);
            return;
        }
    };
    let Some(ticket) = ticket else {
        cx.quit();
        return;
    };
    cx.set_global(PlayerQuitPending(true));
    let shutdown = cx.background_executor().spawn(async move { ticket.execute() });
    cx.spawn(async move |cx| {
        let result = shutdown.await;
        let _ = cx.update(|cx| {
            cx.set_global(PlayerQuitPending(false));
            match result {
                Ok(()) => cx.quit(),
                Err(error) => report_quit_failure(&error, cx),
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
pub(crate) fn request_quit(window: &mut Window, cx: &mut App) -> bool {
    if pending(cx) || window.has_active_prompt() {
        return false;
    }
    let (ask, chinese, tray_enabled) = cx.try_global::<SettingsGlobal>().map(|global| {
        let settings=global.model.read(cx);
        (settings.interface.ask_before_closing,
         settings.interface.language.is_empty() || settings.interface.language.starts_with("zh"), settings.interface.tray_enabled)
    }).unwrap_or((true,true,true));
    let core_tray = cx.try_global::<PlaybackInterface>()
        .is_some_and(|interface| interface.remote_tray_profile().is_some());
    let remote = cx.try_global::<PlaybackInterface>().is_some_and(PlaybackInterface::is_remote)
        && !core_tray && tray_enabled;
    let quit_core = core_tray || !tray_enabled;
    if !ask {
        if quit_core { quit_player(cx); } else { cx.quit(); }
        return false;
    }

    let window_id = window.window_handle().window_id();
    cx.set_global(PromptPending(Some(window_id)));
    // The original Windows question is a native QMessageBox, not the custom
    // QML AlertDialog. Use the platform's native prompt where available.
    // Cancel/No is first/default; dismissal or any error is never affirmative.
    let reply = window.prompt(PromptLevel::Info,
        match (remote, chinese) {
            (true, true) => "关闭 ListenFree 界面",
            (true, false) => "Close ListenFree window",
            (false, true) => "退出 ListenFree",
            (false, false) => "Quit ListenFree",
        },
        Some(match (remote, chinese) {
            (true, true) => "确定关闭界面？后台播放将继续。",
            (true, false) => "Close the interface? Playback will continue in the background.",
            (false, true) => "确定退出播放器？",
            (false, false) => "Quit the player?",
        }),
        &[PromptButton::cancel(if chinese {"否"} else {"No"}), PromptButton::new(if chinese {"是"} else {"Yes"})], cx);
    cx.spawn(async move |cx| {
        let accepted = matches!(reply.await, Ok(1));
        let _ = cx.update(|cx| {
            let matches = cx.try_global::<PromptPending>().is_some_and(|p| p.0 == Some(window_id));
            if !matches { return; }
            cx.set_global(PromptPending(None));
            // The answer cannot close a new/recreated window after the one
            // that asked for confirmation has been destroyed.
            if accepted && crate::ui::app::find_main_window(cx).is_some_and(|main|
                AnyWindowHandle::from(main).window_id() == window_id) {
                if quit_core { quit_player(cx); } else { cx.quit(); }
            }
        });
    }).detach();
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
