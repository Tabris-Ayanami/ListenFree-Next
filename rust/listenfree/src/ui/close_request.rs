//! Main-window close semantics from original platform_settings.cpp:320-341.
//! Tray minimization is decided first by the platform tray. The explicit tray
//! Quit command remains an explicit exit (original sets quitting_=true).
//! A real close-to-quit request uses the original localized question, default
//! No, and does not stop playback until affirmative completion.
use gpui::{AnyWindowHandle, App, AppContext, Global, PromptButton, PromptLevel, Window, WindowId};
use meliora_settings::SettingsGlobal;

struct PromptPending(Option<WindowId>);
impl Global for PromptPending {}

pub(crate) fn pending(cx: &App) -> bool {
    cx.try_global::<PromptPending>().is_some_and(|state| state.0.is_some())
}

/// Returns false for the OS close hook, even when quit is scheduled.
pub(crate) fn request_quit(window: &mut Window, cx: &mut App) -> bool {
    if pending(cx) || window.has_active_prompt() {
        return false;
    }
    let (ask, chinese) = cx.try_global::<SettingsGlobal>().map(|global| {
        let settings=global.model.read(cx);
        (settings.interface.ask_before_closing,
         settings.interface.language.is_empty() || settings.interface.language.starts_with("zh"))
    }).unwrap_or((true,true));
    if !ask {
        cx.quit();
        return false;
    }

    let window_id = window.window_handle().window_id();
    cx.set_global(PromptPending(Some(window_id)));
    // The original Windows question is a native QMessageBox, not the custom
    // QML AlertDialog. Use the platform's native prompt where available.
    // Cancel/No is first/default; dismissal or any error is never affirmative.
    let reply = window.prompt(PromptLevel::Info,
        if chinese {"退出 ListenFree"} else {"Quit ListenFree"},
        Some(if chinese {"确定退出播放器？"} else {"Quit the player?"}),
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
                cx.quit();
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
