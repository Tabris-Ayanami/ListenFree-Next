//! 系统托盘：Windows（Shell_NotifyIcon + message-only 窗口）与 macOS
//! （NSStatusItem + NSMenu）。Linux 刻意不做——GNOME 默认不显示托盘图标
//! （3.26 起移除系统托盘），该平台用户以 MPRIS 驱动播放
//! （`controllers::mpris` 已覆盖），且单人开发无法验证 KDE/GNOME/XFCE ×
//! Wayland/X11 的矩阵。
//!
//! # 设计
//!
//! - **平台壳与窗口显隐分离**：平台模块只拥有"图标 + 菜单 + tooltip"的壳
//!   资源；主窗口显隐由本模块经 gpui 窗口句柄取原生句柄完成
//!   （raw-window-handle 模式同 `ui::desktop_lyrics::disable_os_window_chrome`，
//!   **无需给 gpui 打补丁**）。
//! - **关闭拦截**：主窗口安装 gpui 的 `on_window_should_close`，回调永远返回
//!   false——关闭语义由本模块按"关闭到托盘"设置决定（隐藏或退出），✕ /
//!   Alt+F4 / 托盘菜单退出全部收敛到同一条决策路径。
//! - **命令编组**：壳回调（Win32 WndProc / NSMenu action）拿不到
//!   `&mut App`，统一经 std mpsc 推给 GPUI drain 任务（100ms 轮询，菜单
//!   点击无体感延迟；WndProc 与 menu action 本就运行在主线程，轮询只为
//!   拿到 cx）。
//! - **壳创建失败只降级不 panic**：release 是 panic=abort，不能为一个增强
//!   功能带走播放；失败时 `TRAY_AVAILABLE` 保持 false，关闭决策退化为退出。

use std::{
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Sender, channel},
    },
    time::Duration,
};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::{global_hotkeys_enabled, replace_global_hotkeys, global_hotkey_event_current, global_hotkey_error, global_hotkeys_bindings};
#[cfg(windows)]
pub(crate) fn global_hotkeys_available()->bool {
    !hotkey_handoff_busy()&&windows::global_hotkeys_available()
}

use cntp_i18n::tr;
use gpui::{AnyWindowHandle, App, Entity, Window};

use crate::ui::models::{CurrentTrack, Models, PlaybackInfo};
use meliora_core::media::metadata::Metadata;
use meliora_playback::{interface::PlaybackInterface};
use meliora_settings::SettingsGlobal;

/// 平台壳（图标/菜单/tooltip）事件 → 应用侧命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    /// 左键单击托盘图标 / 菜单的显隐项。
    ToggleWindow,
    /// 第二次启动实例发来的唤回请求（Windows）。
    ShowWindow,
    /// 打开设置窗口（托盘是窗口隐藏后的唯一入口，菜单里必须能到达设置）。
    OpenSettings,
    Quit,
    PlayPause,
    Next,
    Previous,
    #[cfg(windows)]
    GlobalHotkey { slot: usize, generation: u64 },
}

/// 两平台共用的菜单标签。集中在此保证 i18n 生成器的"单一定义点"约束
/// （同一 tr! 键只允许在一个源码位置定义）；平台专属标签
/// （TRAY_SHOW/TRAY_HIDE、TRAY_TOGGLE）留在各自平台模块。
pub(crate) fn play_pause_label() -> String {
    tr!("TRAY_PLAY_PAUSE", "Play/Pause").to_string()
}

pub(crate) fn previous_label() -> String {
    tr!("TRAY_PREVIOUS", "Previous").to_string()
}

pub(crate) fn next_label() -> String {
    tr!("TRAY_NEXT", "Next").to_string()
}

pub(crate) fn quit_label() -> String {
    tr!("TRAY_QUIT", "Quit").to_string()
}

pub(crate) fn settings_label() -> String {
    tr!("TRAY_SETTINGS", "Settings…").to_string()
}

pub(crate) fn app_name_label() -> String {
    tr!("APP_NAME").to_string()
}

/// 平台壳资源。`None` = 壳创建失败或平台不支持。
enum PlatformTray {
    #[cfg(windows)]
    Windows(windows::WindowsTray),
    #[cfg(target_os = "macos")]
    MacOs(macos::MacOsTray),
    None,
}

impl PlatformTray {
    fn set_tooltip(&self, text: &str) {
        match self {
            #[cfg(windows)]
            Self::Windows(tray) => tray.set_tooltip(text),
            #[cfg(target_os = "macos")]
            Self::MacOs(tray) => tray.set_tooltip(text),
            Self::None => {}
        }
    }

    /// 壳侧自愈（重注册退避 + 心跳探针）。Windows 独有，其余平台空实现。
    fn service_shell_recovery(&self) {
        match self {
            #[cfg(windows)]
            Self::Windows(tray) => tray.service_shell_recovery(),
            #[cfg(target_os = "macos")]
            Self::MacOs(_) => {}
            Self::None => {}
        }
    }

    /// 记录主窗口句柄（Windows 菜单标签的显隐判断用；macOS 无此需求）。
    fn note_window(&self, window: &Window) {
        match self {
            #[cfg(windows)]
            Self::Windows(_) => windows::note_main_window(window),
            #[cfg(target_os = "macos")]
            Self::MacOs(_) => {}
            Self::None => {}
        }
    }
}

/// 托盘壳是否可用（init 成功置位）。关闭决策以此为前置：壳不在时
/// "关闭到托盘"必须退化为退出，否则用户将失去唤回窗口的入口。
static TRAY_AVAILABLE: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
static TRAY_HOST_AVAILABLE: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
pub(crate) fn tray_settings_available() -> bool {
    TRAY_HOST_AVAILABLE.load(Ordering::Acquire)
}

pub(crate) fn tray_available() -> bool {
    TRAY_AVAILABLE.load(Ordering::Relaxed)
}

fn close_to_tray(cx: &App) -> bool {
    let settings=&cx.global::<SettingsGlobal>().model.read(cx).interface;
    meliora_playback::effective_close_to_tray(settings.tray_enabled, tray_available(), settings.close_to_tray)
}

/// 创建托盘并接线。调用点：`ui::app::run` 主窗口建起之后（需要 `Models` /
/// `PlaybackInterface` 全局就位）。`start_minimized` 设置开启时直接以隐藏
/// 状态启动（创建后即藏，不产生可见闪烁帧之外的中间态成本）。
pub fn init(cx: &mut App) {
    let (tx, rx) = channel();
    let platform = Rc::new(platform_init(tx, cx));
    if matches!(platform.as_ref(), PlatformTray::None) {
        tracing::warn!("tray: shell unavailable, running without tray icon");
        return;
    }
    #[cfg(not(windows))]
    TRAY_AVAILABLE.store(true, Ordering::Relaxed);
    #[cfg(windows)]
    TRAY_HOST_AVAILABLE.store(true, Ordering::Release);
    #[cfg(windows)]
    crate::ui::settings::shortcut_host::register_saved_global(cx);

    // 登记主窗口句柄（Windows 菜单标签的显隐判断用）。
    if let Some(handle) = crate::ui::app::find_main_window(cx) {
        let platform = Rc::clone(&platform);
        let _ = handle.update(cx, |_, window, _| platform.note_window(window));
    }

    // The core's own icon can restore the interface even when start-minimized
    // unloads it. A deliberate tray relaunch must not immediately hide again.
    #[cfg(windows)]
    let startup_action = cx.global::<PlaybackInterface>().remote_tray_profile().and_then(|_|
        std::env::var(meliora_playback::windows_tray_service::GUI_START_ENV).ok())
        .filter(|action| action == "show" || action == "settings");
    #[cfg(not(windows))]
    let startup_action: Option<String> = None;

    #[cfg(windows)]
    install_windows_preference_sync(platform.clone(), startup_action.clone(), cx);
    #[cfg(not(windows))]
    if startup_action.is_none() && close_to_tray(cx)
        && cx.global::<SettingsGlobal>().model.read(cx).interface.start_minimized
    {
        hide_main_window(cx);
    }

    // tooltip：曲目或元数据变化时刷新为「曲名 — 艺术家」，无曲目时回落应用
    // 名。两个实体都观察——播放桥先推 current_track 再推 metadata，只观察
    // 一个会漏中间态（切歌瞬间显示上一首）。
    if cx.global::<PlaybackInterface>().remote_tray_profile().is_none() {
        let metadata = cx.global::<Models>().metadata.clone();
        let current_track = cx.global::<PlaybackInfo>().current_track.clone();
        // 观察目标用独立 clone：refresh 闭包会移动原实体。
        let metadata_observer = metadata.clone();
        let current_track_observer = current_track.clone();
        let refresh = {
            let platform = Rc::clone(&platform);
            // 内容守卫：metadata 与 current_track 两个观察者会在同一次切歌里连着
            // 触发，播放桥的 MetadataUpdate 也没有相等守卫，实测 86 分钟会话里
            // 133 行日志（占全日志 16%）+ 等量 NIM_MODIFY IPC 中有相当部分是
            // 同文本重放。文本没变就既不刷壳也不记日志。
            let last_text = std::cell::RefCell::new(String::new());
            Rc::new(move |cx: &mut App| {
                let text = tray_tooltip(cx, &metadata, &current_track);
                if text == *last_text.borrow() {
                    return;
                }
                *last_text.borrow_mut() = text.clone();
                // 诊断：tooltip 不显示时区分"文本就是空"与"API 调用失败"
                // （后者在 tray/windows.rs 的 notify() 里有 GetLastError 日志）。
                tracing::info!(target: "tray", text_len = text.len(), "tray tooltip refresh");
                platform.set_tooltip(&text);
            })
        };
        {
            let refresh = Rc::clone(&refresh);
            cx.observe(&metadata_observer, move |_, cx| refresh(cx))
                .detach();
        }
        {
            let refresh = Rc::clone(&refresh);
            cx.observe(&current_track_observer, move |_, cx| refresh(cx))
                .detach();
        }
        refresh(cx);
    }

    #[cfg(not(windows))]
    if startup_action.as_deref() == Some("settings") {
        crate::ui::settings::open_settings_window(cx);
        // The old detached/minimized entry opened settings without displaying
        // the main window. Keep the same behavior, and never unload it while
        // that secondary window is still open.
        if cx.windows().len() > 1 {
            hide_main_window(cx);
        }
    }

    // drain：壳事件 → 需要 cx 的处理。100ms 轮询；不能阻塞 recv——主线程
    // 卡住就是掉帧。
    //
    // 同一 tick 顺带驱动托盘壳自愈：退避阶梯最细到 200ms 一档，所以按 tick
    // 粒度调用而不是攒到 30s 一次（未到点的调用只是一次无竞争加锁 + 两个
    // Instant 比较）。它必须跑在主线程——`Shell_NotifyIconW` 与 `set_tooltip`
    // 同线程，两者才谈得上先后。
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            platform.service_shell_recovery();
            while let Ok(command) = rx.try_recv() {
                cx.update(|cx| handle_command(command, cx));
            }
        }
    })
    .detach();
}

#[cfg(windows)]
fn install_windows_preference_sync(platform: Rc<PlatformTray>, startup_action: Option<String>, cx: &mut App) {
    use meliora_settings::interface::TrayIconStyle;
    use std::cell::RefCell;
    #[derive(Clone, PartialEq, Eq)]
    struct TrayPref {
        generation: u64,
        enabled: bool,
        style: TrayIconStyle,
        language: String,
        icon_changed: bool,
    }
    let settings = cx.global::<SettingsGlobal>().model.clone();
    let remote = cx.global::<PlaybackInterface>().remote_tray_profile().is_some();
    let latest = Rc::new(RefCell::new(None::<TrayPref>));
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<TrayPref>();
    // Serial worker: several rapid preference edits cannot arrive out of
    // order at the core, nor can an old acknowledgement make hiding safe.
    let current = latest.clone();
    cx.spawn(async move |cx| {
        while let Some(mut request) = rx.recv().await {
            while let Ok(newer) = rx.try_recv() {
                let icon_changed = request.icon_changed || newer.icon_changed;
                request = newer;
                request.icon_changed = icon_changed;
            }
            let generation = request.generation;
            let enabled = request.enabled;
            let style = request.style;
            let icon_changed = request.icon_changed;
            let language = request.language.clone();
            let result = if remote {
                let ticket = cx.update(|cx| {
                    cx.global::<PlaybackInterface>()
                        .remote_tray_request(enabled, style)
                        .map(|opt| {
                            opt.map(|req| {
                                let req = req.with_language(&language);
                                if icon_changed { req } else { req.labels_only() }
                            })
                        })
                });
                match ticket {
                    Ok(Some(ticket)) => cx.background_executor().spawn(async move { ticket.execute() }).await,
                    _ => Err(anyhow::anyhow!("core tray request unavailable")),
                }
            } else if icon_changed {
                cx.update(|_| match platform.as_ref() {
                    PlatformTray::Windows(tray) => tray.configure(enabled, style),
                    _ => Err(anyhow::anyhow!("native tray unavailable")),
                })
            } else {
                Ok(())
            };
            cx.update(|cx| {
                if current.borrow().as_ref().map(|p| p.generation) != Some(generation) {
                    return;
                }
                if icon_changed {
                    TRAY_AVAILABLE.store(enabled && result.is_ok(), Ordering::Release);
                    if let Err(error) = result {
                        tracing::warn!(%error, "notification area preference not confirmed");
                        meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::warning(
                            tr!("LF_TRAY_PREFERENCE_FAILED", "Could not update the system tray. The window will remain available.")));
                        show_main_window(cx);
                    }
                    if generation == 0 {
                        if startup_action.as_deref() == Some("settings") {
                            crate::ui::settings::open_settings_window(cx);
                            if tray_available() && cx.windows().len() > 1 {
                                hide_main_window(cx);
                            }
                        } else if startup_action.is_none()
                            && close_to_tray(cx)
                            && cx.global::<SettingsGlobal>().model.read(cx).interface.start_minimized
                        {
                            hide_main_window(cx);
                        }
                    }
                    cx.refresh_windows();
                } else if let Err(error) = result {
                    tracing::debug!(%error, "core tray language sync skipped");
                }
            });
        }
    })
    .detach();
    let apply = move |cx: &mut App| {
        let interface = &settings.read(cx).interface;
        let (enabled, style, language) = (
            interface.tray_enabled,
            interface.tray_icon_style,
            interface.language.clone(),
        );
        let old = latest.borrow().clone();
        if old.as_ref().is_some_and(|prev| {
            prev.enabled == enabled && prev.style == style && prev.language == language
        }) {
            return;
        }
        let icon_changed = old
            .as_ref()
            .is_none_or(|prev| prev.enabled != enabled || prev.style != style);
        let generation = old.as_ref().map_or(0, |prev| prev.generation.wrapping_add(1));
        let request = TrayPref {
            generation,
            enabled,
            style,
            language,
            icon_changed,
        };
        *latest.borrow_mut() = Some(request.clone());
        if icon_changed {
            TRAY_AVAILABLE.store(false, Ordering::Release);
            // Original PlatformSettings::updateTray restores a hidden main
            // window before removing its last reopen path. Keep settings open.
            if !enabled && old.is_some() {
                let visible = crate::ui::app::find_main_window(cx).is_some_and(|handle| {
                    handle
                        .update(cx, |_, window, _| platform_window_visible(window))
                        .unwrap_or(false)
                });
                if !visible {
                    show_main_window(cx);
                }
            }
        }
        let _ = tx.send(request);
    };
    apply(cx);
    let observed = cx.global::<SettingsGlobal>().model.clone();
    cx.observe(&observed, move |_, cx| apply(cx)).detach();
}

/// 键盘关闭入口：主窗收敛到 [`handle_close_request`] 同一决策（隐藏到托盘或
/// 退出），与 ✕ / Alt+F4 同路径；次级窗无拦截语义直接移除。原先 Ctrl+W 直接
/// `remove_window` 会绕过托盘决策真销毁主窗（close_to_tray 开启时）。
pub fn close_for_shortcut(window: &mut Window, cx: &mut App) {
    let is_main = crate::ui::app::find_main_window(cx).is_some_and(|handle| {
        AnyWindowHandle::from(handle).window_id() == window.window_handle().window_id()
    });
    if is_main {
        handle_close_request(window, cx);
    } else {
        window.remove_window();
    }
}

#[cfg(windows)]
use crate::ui::close_request::HiddenIntent;
#[cfg(windows)]
fn note_hidden_intent(cx:&mut App,hidden:bool){
    let mut intent=cx.try_global::<HiddenIntent>().copied().unwrap_or_default();
    intent.set(hidden);cx.set_global(intent);
}

/// A transfer or secondary settings window can temporarily keep a hidden
/// interface alive. When that blocker disappears, reconsider the ordinary
/// core-owned tray detach exactly once, with the same existing safeguards.
/// No polling timer and no loss of desktop lyrics/global shortcut features.
pub(crate) fn reconsider_hidden_interface(cx:&mut App){
    #[cfg(windows)]
    {
        let Some(token)=cx.try_global::<HiddenIntent>().copied().and_then(HiddenIntent::token)else{return;};
        cx.spawn(async move|cx|{
            // ShowWindowAsync can still be pending at the first tick. Allow
            // one bounded follow-up, never poll a visible or reopened GUI.
            for delay in [50,100] {
                cx.background_executor().timer(Duration::from_millis(delay)).await;
                let retry=cx.update(|cx|{
                    if !cx.try_global::<HiddenIntent>().is_some_and(|intent|intent.matches(token)){return false;}
                    let Some(handle)=crate::ui::app::find_main_window(cx)else{return false;};
                    let id=AnyWindowHandle::from(handle).window_id();
                    // Do not infer invisibility from a failed native handle lookup.
                    match handle.update(cx,|_,window,_|platform_window_visible(window)).ok() {
                        Some(false)=>{let _=try_detach_to_core(cx,id);false}
                        Some(true)=>true,
                        None=>false,
                    }
                });
                if !retry {break;}
            }
        }).detach();
    }
    #[cfg(not(windows))]
    let _=cx;
}

#[cfg(windows)]
static HOTKEY_HANDOFF_BUSY:AtomicBool=AtomicBool::new(false);

#[cfg(windows)]
pub(crate) fn hotkey_handoff_busy()->bool {
    HOTKEY_HANDOFF_BUSY.load(Ordering::Acquire)
}

#[cfg(windows)]
fn handoff_chinese(cx:&App)->bool {
    let language=&cx.global::<SettingsGlobal>().model.read(cx).interface.language;
    language.is_empty()||language.starts_with("zh")
}

#[cfg(windows)]
fn hotkey_handoff_finished(cx:&mut App,release_confirmed:bool)->bool {
    let zh=handoff_chinese(cx);
    if release_confirmed {
        HOTKEY_HANDOFF_BUSY.store(false,Ordering::Release);
        let restored=crate::ui::settings::shortcut_host::restore_saved_global(cx);
        if !restored {
            meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::error(
                if zh {"全局快捷键恢复失败，界面已保留，请检查快捷键设置。"} else {
                    "Global shortcuts could not be restored. The interface remains available."
                }.into()));
        }
        restored
    } else {
        // Never register a second, possibly different set while the core
        // might still own the previous lease. Keep the interface available
        // and do not pretend global shortcut settings are usable.
        meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::error(
            if zh {"后台快捷键交接未确认，请退出播放器后重新打开。"} else {
                "Background shortcut handback could not be confirmed. Quit and reopen the player."
            }.into()));
        cx.global::<SettingsGlobal>().model.clone().update(cx,|_,cx|cx.notify());
        cx.refresh_windows();
        false
    }
}

#[cfg(windows)]
async fn confirmed_hotkey_release(request:meliora_playback::core_ipc::CoreBackgroundHotkeyRequest)->bool {
    // Release is idempotent and scoped to the same host instance/lease.
    // A bounded retry can resolve a timeout without guessing ownership.
    for _ in 0..2 {
        let ticket=request.clone();
        if matches!(meliora_core::RUNTIME.spawn_blocking(move||ticket.execute()).await,Ok(Ok(()))) {
            return true;
        }
    }
    false
}

#[cfg(windows)]
pub(crate) fn begin_startup_hotkey_handback(cx:&mut App)->bool {
    use meliora_playback::core_ipc::CoreBackgroundHotkeyAction;
    let request=cx.global::<PlaybackInterface>().remote_background_hotkey_request(
        CoreBackgroundHotkeyAction::Release{lease:None});
    let request=match request {
        Ok(None)=>return false, // in-process or older compatible core
        Ok(Some(request))=>request,
        Err(_)=>{
            HOTKEY_HANDOFF_BUSY.store(true,Ordering::Release);
            hotkey_handoff_finished(cx,false);return true;
        }
    };
    if HOTKEY_HANDOFF_BUSY.swap(true,Ordering::AcqRel) { return true; }
    cx.spawn(async move|cx|{
        let confirmed=confirmed_hotkey_release(request).await;
        cx.update(|cx|{
            hotkey_handoff_finished(cx,confirmed);
            if confirmed { reconsider_hidden_interface(cx); }
        });
    }).detach();
    true
}

#[cfg(windows)]
fn begin_background_hotkey_handoff(cx:&mut App,main_id:gpui::WindowId) {
    use meliora_playback::core_ipc::CoreBackgroundHotkeyAction;
    use meliora_settings::shortcuts::{CanonicalShortcut,validated_global_group};
    let Some(hidden_token)=cx.try_global::<HiddenIntent>().copied().and_then(HiddenIntent::token)else{return};
    if hotkey_handoff_busy(){return;}
    // Only this actual, explicitly enabled GUI group can be transferred.
    let setting=&cx.global::<SettingsGlobal>().model.read(cx).interface;
    if !setting.global_shortcuts_enabled || setting.desktop_lyrics || !setting.tray_enabled {return;}
    let Ok(keys)=validated_global_group(&setting.global_shortcuts)else{return};
    if !global_hotkeys_enabled()||global_hotkeys_bindings()!=keys{return;}
    let bindings=keys.map(|key|key.map(CanonicalShortcut::format_portable).unwrap_or_default());
    if !cx.global::<PlaybackInterface>().remote_background_hotkeys_supported(){return;}
    let lease=rand::random::<[u8;16]>();
    if lease==[0;16]{return;}
    let player=cx.global::<PlaybackInterface>();
    let Ok(Some(claim))=player.remote_background_hotkey_request(
        CoreBackgroundHotkeyAction::Claim {lease,bindings:bindings.clone()})else{return};
    let Ok(Some(release))=player.remote_background_hotkey_request(
        CoreBackgroundHotkeyAction::Release {lease:Some(lease)})else{return};
    let expected_instance=claim.instance();
    if release.instance()!=expected_instance{return;}
    // The core re-reads the exact persisted opt-in and canonical bindings.
    meliora_settings::flush_pending_settings();
    if HOTKEY_HANDOFF_BUSY.swap(true,Ordering::AcqRel){return;}
    if replace_global_hotkeys(false,[None;5]).is_err() {
        hotkey_handoff_finished(cx,true);
        return;
    }
    cx.spawn(async move|cx|{
        let claimed=matches!(meliora_core::RUNTIME.spawn_blocking(move||claim.execute()).await,Ok(Ok(())));
        let detach=cx.update(|cx|{
            if !claimed || !cx.try_global::<HiddenIntent>().is_some_and(|intent|intent.matches(hidden_token)){return false;}
            let Some(handle)=crate::ui::app::find_main_window(cx)else{return false};
            if AnyWindowHandle::from(handle).window_id()!=main_id
                || handle.update(cx,|_,window,_|platform_window_visible(window)).ok()!=Some(false){return false;}
            let s=&cx.global::<SettingsGlobal>().model.read(cx).interface;
            let still_current=s.global_shortcuts_enabled && validated_global_group(&s.global_shortcuts).ok()==Some(keys);
            let player=cx.global::<PlaybackInterface>();
            let same_instance=player.remote_background_hotkey_request(CoreBackgroundHotkeyAction::Release{lease:Some(lease)})
                .ok().flatten().is_some_and(|ticket|ticket.instance()==expected_instance);
            let core_owns=same_instance&&tray_available() && player.remote_tray_profile().is_some()
                && player.remote_system_media_owned();
            let secondary=cx.windows().iter().any(|window|window.window_id()!=main_id);
            #[cfg(feature="online_sources")]
            let secondary=secondary||crate::ui::downloads::busy(cx);
            if still_current&&meliora_playback::can_unload_interface(core_owns&&s.tray_enabled,false,s.desktop_lyrics,
                secondary,crate::ui::close_request::pending(cx)) {
                cx.quit(); // successful lease belongs to the surviving core
                true
            }else{false}
        });
        if detach{return;}
        let released=confirmed_hotkey_release(release).await;
        cx.update(|cx|{
            let restored=hotkey_handoff_finished(cx,released);
            if restored && !claimed && cx.try_global::<HiddenIntent>().is_some_and(|intent|intent.matches(hidden_token)) {
                meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
                    if handoff_chinese(cx) {"后台快捷键接管未成功，已恢复原快捷键并保留隐藏界面。"} else {
                        "Background hotkey handoff was not accepted; shortcuts were restored and the interface remains hidden."
                    }.into()));
            }
        });
    }).detach();
}

/// Core tray is a genuine reopen entry point, so release all GUI/GPU
/// resources when doing so cannot remove a still-active original UI feature.
/// The core may take the exact user-enabled shortcut group after a confirmed
/// hidden handoff. Desktop lyrics and secondary windows still retain UI.
fn try_detach_to_core(cx: &mut App, main_id: gpui::WindowId) -> bool {
    #[cfg(windows)]
    {
        let player = cx.global::<PlaybackInterface>();
        let core_owns = tray_available() && player.remote_tray_profile().is_some()
            && player.remote_system_media_owned();
        let settings = cx.global::<SettingsGlobal>().model.read(cx);
        let global_keys = settings.interface.global_shortcuts_enabled || global_hotkeys_enabled() || hotkey_handoff_busy();
        let desktop_lyrics = settings.interface.desktop_lyrics;
        let secondary_window = cx.windows().iter().any(|window| window.window_id() != main_id);
        #[cfg(feature="online_sources")]
        let secondary_window=secondary_window||crate::ui::downloads::busy(cx); // preserve active user downloads on UI hide
        let eligible=meliora_playback::can_unload_interface(core_owns&&settings.interface.tray_enabled,false,desktop_lyrics,
            secondary_window,crate::ui::close_request::pending(cx));
        if eligible {
            if !global_keys {
                cx.quit(); // normal UI exit, not explicit whole-player quit
                return true;
            }
            // This starts only once the real hidden-window intent exists.
            // If keys cannot be transferred the hidden GUI keeps them.
            begin_background_hotkey_handoff(cx,main_id);
        }
    }
    #[cfg(not(windows))]
    let _ = (cx, main_id);
    false
}

/// `window` 是触发关闭的那个窗口，**必须直接用它显隐**：关闭流程进行中
/// 再去 `find_main_window` + `entity.update` 不可靠（窗口可能已被平台移出
/// `cx.windows()`，查找返回 None → 隐藏静默失效，表现为"点关闭没反应"）。
pub fn handle_close_request(window: &mut Window, cx: &mut App) -> bool {
    if crate::ui::close_request::pending(cx) { return false; }
    #[cfg(any(windows, target_os = "macos"))]
    if tray_available() && close_to_tray(cx) {
        if try_detach_to_core(cx, window.window_handle().window_id()) { return false; }
        #[cfg(windows)]
        note_hidden_intent(cx,true);
        platform_hide_window(window);
        note_platform_window(window);
        #[cfg(windows)]
        reconsider_hidden_interface(cx);
        // 主窗口完全隐藏到托盘：UI 不可见，主动排空活动封面瓦片与大图背景，
        // 推进回收漏斗（封面 5s / 大图 1s 年龄门），为后台播放常驻省出 40~60MB 显存与堆提交。
        crate::ui::components::managed_image::render_cache_shrink(0);
        crate::ui::components::managed_image::backdrop_cache_shrink(0);
        return false;
    }
    crate::ui::close_request::request_quit(window, cx)
}

/// ✕ 按钮路径（不经过 OS WM_CLOSE）：与 [`handle_close_request`] 同一决策。
pub fn request_close(window: &mut Window, cx: &mut App) {
    handle_close_request(window, cx);
}

/// 第二次启动时唤回已在运行的实例。返回 false = 没找到/发送失败（调用方
/// 保留原提示）。仅 Windows 实现（单实例守护本身也是 Windows-only）。
pub fn activate_existing_instance() -> bool {
    #[cfg(windows)]
    {
        windows::activate_existing_instance()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn handle_command(command: TrayCommand, cx: &mut App) {
    match command {
        #[cfg(any(windows, target_os = "macos"))]
        TrayCommand::ToggleWindow => if tray_available() {toggle_main_window(cx)} else {show_main_window(cx)},
        #[cfg(any(windows, target_os = "macos"))]
        TrayCommand::ShowWindow => show_main_window(cx),
        TrayCommand::Quit => crate::ui::close_request::quit_player(cx),
        TrayCommand::OpenSettings => crate::ui::settings::open_settings_window(cx),
        TrayCommand::PlayPause => cx.global::<PlaybackInterface>().toggle_play_pause(),
        TrayCommand::Next => cx.global::<PlaybackInterface>().next(),
        TrayCommand::Previous => cx.global::<PlaybackInterface>().previous(),
        #[cfg(windows)]
        TrayCommand::GlobalHotkey { slot, generation } => crate::ui::settings::shortcut_host::dispatch_global(slot, generation, cx),
    }
}

fn tray_tooltip(
    cx: &App,
    metadata: &Entity<Metadata>,
    current_track: &Entity<Option<CurrentTrack>>,
) -> String {
    let app_name = tr!("APP_NAME").to_string();
    if current_track.read(cx).is_none() {
        return app_name;
    }
    let metadata = metadata.read(cx);
    let title = metadata.name.as_deref().unwrap_or_default();
    let artist = metadata.artist.as_deref().unwrap_or_default();
    match (title.is_empty(), artist.is_empty()) {
        (false, false) => format!("{title} — {artist}"),
        (false, true) => title.to_string(),
        (true, false) => artist.to_string(),
        (true, true) => app_name,
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn toggle_main_window(cx: &mut App) {
    let visible = crate::ui::app::find_main_window(cx).is_some_and(|handle| {
        handle
            .update(cx, |_, window, _| platform_window_visible(window))
            .unwrap_or(false)
    });
    if visible {
        hide_main_window(cx);
    } else {
        show_main_window(cx);
    }
}

#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn show_main_window(cx: &mut App) {
    #[cfg(windows)]
    note_hidden_intent(cx,false);
    let Some(handle) = crate::ui::app::find_main_window(cx) else {
        // 极端路径：窗口已销毁（正常托盘流程只显隐不销毁）。经 host 全局重建。
        crate::ui::app::restore_main_window(cx);
        return;
    };
    // 显示本身是异步投递的（tray/windows.rs 的 ShowWindowAsync），这里只是
    // 把请求交给壳，不会同步派发消息，因此不会在 App 借用期内重入 gpui。
    let _ = handle.update(cx, |_, window, _| platform_show_window(window));
    // 拿前台推迟到下一拍：此刻窗口还没真的可见（显示请求只是被投递），立刻
    // 设前台是无效操作。前台任务体由 gpui 在消息循环里轮询
    // （WM_GPUI_TASK_DISPATCHED_ON_MAIN_THREAD），**不在任何 App 借用期内**，
    // 所以那时直调 `SetForegroundWindow` 是安全的：它同步派发进来的
    // WM_ACTIVATE 会被 gpui 正常处理，而不是像在 `cx.update` 里那样被丢弃。
    // 50ms 足够让消息循环处理完投递的 show 请求（空闲时一个消息就到了）。
    #[cfg(windows)]
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
        platform_focus_main_window();
    })
    .detach();
    // macOS 没有同步重入本进程窗口过程的问题（NSApp activate 由系统异步
    // 投递），保持 gpui 自己的路径。
    #[cfg(target_os = "macos")]
    let _ = handle.update(cx, |_, window, _| window.activate_window());
}

#[cfg(any(windows, target_os = "macos"))]
fn hide_main_window(cx: &mut App) {
    if !tray_available() {return;}
    if let Some(handle) = crate::ui::app::find_main_window(cx) {
        if try_detach_to_core(cx, AnyWindowHandle::from(handle).window_id()) { return; }
        #[cfg(windows)]
        note_hidden_intent(cx,true);
        let _ = handle.update(cx, |_, window, _| platform_hide_window(window));
        #[cfg(windows)]
        reconsider_hidden_interface(cx);
        crate::ui::components::managed_image::render_cache_shrink(0);
        crate::ui::components::managed_image::backdrop_cache_shrink(0);
    }
}

#[cfg(windows)]
fn platform_show_window(window: &mut Window) {
    windows::show_window(window)
}

/// 把主窗口拿到前台。只在没有 App 借用的主线程上下文调用（托盘显隐的下一拍
/// 前台任务）。见 `show_main_window` 里的说明。
#[cfg(windows)]
fn platform_focus_main_window() {
    windows::focus_main_window()
}

/// 把触发关闭的窗口登记进平台壳（Windows 菜单标签的显隐判断依赖
/// `MAIN_HWND`；关闭路径不走 `find_main_window`，故在此补登记）。
#[cfg(windows)]
fn note_platform_window(window: &Window) {
    windows::note_main_window(window);
}

#[cfg(target_os = "macos")]
fn note_platform_window(_window: &Window) {}

#[cfg(target_os = "macos")]
fn platform_show_window(window: &mut Window) {
    macos::show_window(window)
}

#[cfg(windows)]
fn platform_hide_window(window: &mut Window) {
    windows::hide_window(window)
}

#[cfg(target_os = "macos")]
fn platform_hide_window(window: &mut Window) {
    macos::hide_window(window)
}

#[cfg(windows)]
fn platform_window_visible(window: &mut Window) -> bool {
    windows::window_visible(window)
}

#[cfg(target_os = "macos")]
fn platform_window_visible(window: &mut Window) -> bool {
    macos::window_visible(window)
}

fn platform_init(tx: Sender<TrayCommand>, cx: &App) -> PlatformTray {
    #[cfg(not(windows))]
    let _ = cx;
    #[cfg(windows)]
    return match windows::init(tx, cx.global::<PlaybackInterface>().remote_tray_profile().as_deref()) {
        Some(tray) => PlatformTray::Windows(tray),
        None => PlatformTray::None,
    };
    #[cfg(target_os = "macos")]
    return match macos::init(tx) {
        Some(tray) => PlatformTray::MacOs(tray),
        None => PlatformTray::None,
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        drop(tx);
        PlatformTray::None
    }
}

