//! Real application shortcuts, translated from original SettingsPage.qml
//! and shortcut_service.cpp. Windows global hotkeys are registered on the
//! existing tray receiver; Linux shows honest unavailable global controls.
use super::shortcut_capture::{
    ShortcutSettingsSection,
    model::{
        self, CanonicalShortcut, ShortcutAction, ShortcutBindingStatus, ShortcutGroup,
        ShortcutHostSnapshot, ShortcutIntent, ShortcutKeyEvent, ShortcutModifiers,
    },
};
use crate::ui::{
    components::modal::{CloseModal, ModalActive},
    global_actions, library,
    models::Models,
};
use gpui::{App, AppContext, Entity, Global, KeyUpEvent, Window};
use meliora_settings::{Settings, SettingsGlobal, save_settings};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
};

fn chinese(s: &Settings) -> bool {
    s.interface.language.is_empty() || s.interface.language.starts_with("zh")
}

fn configured(s: &Settings) -> ShortcutHostSnapshot {
    let mut snap = ShortcutHostSnapshot::original_defaults();
    snap.application_enabled = s.interface.application_shortcuts_enabled;
    snap.global_enabled = s.interface.global_shortcuts_enabled;
    // A hand-edited configuration must never introduce invalid or ambiguous
    // physical keys. Display invalid values as unbound, reset is always possible.
    for binding in &mut snap.bindings {
        binding.clear();
    }
    for action in ShortcutAction::ALL {
        let i = action.index();
        let binding = if i < ShortcutAction::APP_COUNT {
            &s.interface.application_shortcuts[i]
        } else {
            &s.interface.global_shortcuts[i - ShortcutAction::APP_COUNT]
        };
        if let Ok(Some(key)) = model::validate_text(binding, action.group())
            && model::find_conflict(action, key, &snap.bindings).is_none()
        {
            snap.bindings[i] = key.format_portable();
        }
    }
    snap
}

fn snapshot(s: &Settings) -> ShortcutHostSnapshot {
    let mut snap = configured(s);
    #[cfg(windows)]
    {
        snap.group_available[1] = crate::tray::global_hotkeys_available();
        snap.global_enabled = crate::tray::global_hotkeys_enabled();
        snap.host_error = crate::tray::global_hotkey_error().map(|e| {
            if chinese(s) {
                format!("全局快捷键注册失败：{e}")
            } else {
                e
            }
        });
        if snap.global_enabled {
            let actual = crate::tray::global_hotkeys_bindings();
            for (i, binding) in actual.into_iter().enumerate() {
                snap.bindings[i + ShortcutAction::APP_COUNT] = binding
                    .map(CanonicalShortcut::format_portable)
                    .unwrap_or_default();
            }
        }
    }
    #[cfg(not(windows))]
    {
        snap.group_available[1] = false;
        snap.global_enabled = false;
    }
    if !snap.group_available[1] {
        let reason = if chinese(s) {
            "Windows 全局快捷键注册不可用"
        } else {
            "Windows global hotkey registration unavailable"
        }
        .to_owned();
        snap.group_unavailable_reason[1] = Some(reason.clone());
        for action in ShortcutAction::GLOBAL_ACTIONS {
            snap.row_status[action.index()] = ShortcutBindingStatus::Unavailable {
                reason: reason.clone(),
            };
        }
    }
    snap
}

#[cfg(windows)]
fn global_keys(snapshot: &ShortcutHostSnapshot) -> [Option<CanonicalShortcut>; ShortcutAction::GLOBAL_COUNT] {
    std::array::from_fn(|i| {
        model::validate_text(
            &snapshot.bindings[ShortcutAction::APP_COUNT + i],
            ShortcutGroup::Global,
        )
        .ok()
        .flatten()
    })
}
#[cfg(windows)]
pub(crate) fn restore_saved_global(cx: &mut App) -> bool {
    let settings = cx.global::<SettingsGlobal>().model.clone();
    let desired = configured(settings.read(cx));
    let restored=match crate::tray::replace_global_hotkeys(desired.global_enabled,global_keys(&desired)) {
        Ok(())=>true,
        Err(e)=>{tracing::warn!("global shortcuts: {e}");false}
    };
    settings.update(cx,|_,cx|cx.notify());
    cx.refresh_windows();
    restored
}
#[cfg(windows)]
pub(crate) fn register_saved_global(cx: &mut App) {
    let settings = cx.global::<SettingsGlobal>().model.clone();
    let desired = configured(settings.read(cx));
    // A newly opened GUI must first confirm release of the same core's
    // background lease. No registration race or silent partial bindings.
    if !crate::tray::begin_startup_hotkey_handback(cx) {
        restore_saved_global(cx);
    }
    // External settings edits, imports and reset must update registration too.
    let mut previous = (desired.global_enabled, global_keys(&desired));
    cx.observe(&settings, move |settings, cx| {
        let next = configured(settings.read(cx));
        let wanted = (next.global_enabled, global_keys(&next));
        if wanted == previous {
            return;
        }
        previous = wanted;
        if crate::tray::hotkey_handoff_busy() { return; }
        let actual = crate::tray::global_hotkeys_bindings();
        if wanted.0 == crate::tray::global_hotkeys_enabled() && (!wanted.0 || wanted.1 == actual) {
            return;
        }
        if let Err(e) = crate::tray::replace_global_hotkeys(wanted.0, wanted.1) {
            tracing::warn!("global shortcuts: {e}");
        }
        cx.refresh_windows();
    })
    .detach();
}

pub(super) fn new_section(cx: &mut App) -> Entity<ShortcutSettingsSection> {
    let settings = cx.global::<SettingsGlobal>().model.clone();
    let s = settings.read(cx);
    let initial = snapshot(s);
    let zh = chinese(s);
    let motion = !s.interface.reduced_motion;
    let bright = s.interface.motion_style.is_bright();
    cx.new(|cx| {
        let mut section = ShortcutSettingsSection::new(initial.clone(), zh, cx);
        section.sync_snapshot(initial, cx);
        section.set_motion_prefs(motion, bright, cx);
        section.set_on_intent(Box::new(move |intent, _, cx| apply_intent(intent, cx)));
        cx.observe(&settings, |view, settings, cx| {
            let s = settings.read(cx);
            let updated = snapshot(s);
            let zh = chinese(s);
            let motion = !s.interface.reduced_motion;
            let bright = s.interface.motion_style.is_bright();
            view.set_chinese(zh, cx);
            view.set_motion_prefs(motion, bright, cx);
            view.sync_snapshot(updated, cx);
        })
        .detach();
        section
    })
}

fn apply_intent(intent: ShortcutIntent, cx: &mut App) {
    let settings = cx.global::<SettingsGlobal>().model.clone();
    settings.update(cx, |s, cx| {
        let mut updated = snapshot(s);
        let group = match intent {
            ShortcutIntent::SetGroupEnabled { group, enabled } => {
                if group == ShortcutGroup::Application {
                    updated.application_enabled = enabled;
                } else {
                    updated.global_enabled = enabled;
                }
                group
            }
            ShortcutIntent::ProposeBinding { action, binding } => {
                if model::validate_binding(binding, action.group()).is_err()
                    || model::find_conflict(action, binding, &updated.bindings).is_some()
                {
                    return;
                }
                updated.bindings[action.index()] = binding.format_portable();
                action.group()
            }
            ShortcutIntent::ClearBinding { action } => {
                updated.bindings[action.index()].clear();
                action.group()
            }
            ShortcutIntent::ConfirmResetGroup { group } => {
                for action in group.actions() {
                    updated.bindings[action.index()] = action.default_binding().to_owned();
                }
                group
            }
            _ => return,
        };
        if !updated.group_available[group.index()] {
            return;
        }
        if group == ShortcutGroup::Global {
            #[cfg(windows)]
            {
                if let Err(e) = crate::tray::replace_global_hotkeys(
                    updated.global_enabled,
                    global_keys(&updated),
                ) {
                    tracing::warn!("global shortcuts: {e}");
                    cx.notify();
                    return;
                }
                s.interface.global_shortcuts_enabled = updated.global_enabled;
                s.interface.global_shortcuts =
                    std::array::from_fn(|i| updated.bindings[ShortcutAction::APP_COUNT + i].clone());
            }
            #[cfg(not(windows))]
            return;
        } else {
            s.interface.application_shortcuts_enabled = updated.application_enabled;
            s.interface.application_shortcuts =
                std::array::from_fn(|i| updated.bindings[i].clone());
        }
        save_settings(cx, s);
        cx.notify();
    });
}

#[cfg(any(windows, test))]
fn action_for(s: &ShortcutHostSnapshot, key: CanonicalShortcut) -> Option<ShortcutAction> {
    if !s.application_enabled {
        return None;
    }
    ShortcutAction::APP_ACTIONS.into_iter().find(|action| {
        model::validate_text(s.binding(*action), ShortcutGroup::Application)
            .ok()
            .flatten()
            .is_some_and(|b| b.identity() == key.identity())
    })
}

#[derive(Default)]
struct PressLatch(RefCell<HashSet<model::PhysicalKey>>);
impl Global for PressLatch {}
pub(crate) fn release(event: &KeyUpEvent, _: &mut Window, cx: &mut App) {
    if !cx.has_global::<PressLatch>() {
        return;
    }
    if let Ok(key) = key_from_gpui(&event.keystroke) {
        cx.global::<PressLatch>().0.borrow_mut().remove(&key.key);
    }
}
pub(crate) fn suppress_held_key(key: CanonicalShortcut, cx: &App) {
    if cx.has_global::<PressLatch>() {
        cx.global::<PressLatch>().0.borrow_mut().insert(key.key);
    }
}
pub(crate) fn clear_pressed(cx: &App) {
    if cx.has_global::<PressLatch>() {
        cx.global::<PressLatch>().0.borrow_mut().clear();
    }
}
fn key_from_gpui(
    keystroke: &gpui::Keystroke,
) -> Result<CanonicalShortcut, model::ShortcutValidationError> {
    let mods = &keystroke.modifiers;
    CanonicalShortcut::from_key_event(&ShortcutKeyEvent::new(
        keystroke.key.as_str(),
        ShortcutModifiers {
            ctrl: mods.control,
            alt: mods.alt,
            shift: mods.shift,
            meta: mods.platform,
        },
        false,
        false,
    ))
}
fn app_bindings(s: &Settings) -> (bool, [Option<CanonicalShortcut>; ShortcutAction::APP_COUNT]) {
    let snap = configured(s);
    (
        snap.application_enabled,
        std::array::from_fn(|i| {
            model::validate_text(&snap.bindings[i], ShortcutGroup::Application)
                .ok()
                .flatten()
        }),
    )
}

/// Keep the existing header's keycap truthful while the original AppShell
/// inline search (#36) is still being migrated.
pub(crate) fn search_hint(cx: &App) -> Option<String> {
    let s = cx.global::<SettingsGlobal>().model.read(cx);
    if !s.interface.application_shortcuts_enabled {
        return None;
    }
    let key = model::validate_text(
        &s.interface.application_shortcuts[3],
        ShortcutGroup::Application,
    )
    .ok()
    .flatten()?;
    if s.interface.application_shortcuts[..3].iter().any(|b| {
        model::validate_text(b, ShortcutGroup::Application)
            .ok()
            .flatten()
            .is_some_and(|b| b.identity() == key.identity())
    }) {
        return None;
    }
    Some(key.format_portable())
}

// GPUI keymap itself retains editing, widget cancellation, and unrelated
// commands. Interception is before action dispatch, so the original bindings
// replace Meliora's competing playback/search shortcuts, not add to them.
pub(crate) fn install(cx: &mut App) {
    let settings = cx.global::<SettingsGlobal>().model.clone();
    let bindings = Rc::new(Cell::new(app_bindings(settings.read(cx))));
    let refreshed = bindings.clone();
    cx.observe(&settings, move |settings, cx| {
        refreshed.set(app_bindings(settings.read(cx)))
    })
    .detach();
    cx.set_global(PressLatch::default());
    cx.intercept_keystrokes(move |event, window, cx| {
        let contains = |name: &str| event.context_stack.iter().any(|ctx| ctx.contains(name));
        if contains("ListenFreeShortcutCapture")
            || (!contains("app") && !contains("SettingsWindow"))
        {
            return;
        }
        let (enabled, keys) = bindings.get();
        if !enabled {
            return;
        }
        let Ok(key) = key_from_gpui(&event.keystroke) else {
            return;
        };
        let Some(index) = keys
            .iter()
            .position(|binding| binding.is_some_and(|b| b.identity() == key.identity()))
        else {
            return;
        };
        let action = ShortcutAction::APP_ACTIONS[index];
        // Don't hijack ordinary editing (Ctrl+Left/Right) or single-character
        // typing. Esc retains native widget/modal cancellation priority.
        let modal = contains("ListenFreeLyricContextMenu") || cx
            .global::<ModalActive>()
            .active_in(window.window_handle().window_id());
        if contains("TextInput") && action != ShortcutAction::AppBack {
            return;
        }
        if (modal || contains("Dropdown")) && action != ShortcutAction::AppBack {
            return;
        }
        if action == ShortcutAction::AppBack
            && key.key == model::PhysicalKey::Esc
            && key.modifiers.is_empty()
            && (modal || contains("Dropdown"))
        {
            return;
        }
        window.prevent_default();
        let first = cx.global::<PressLatch>().0.borrow_mut().insert(key.key);
        let allow_repeat = matches!(
            action,
            ShortcutAction::AppVolumeUp | ShortcutAction::AppVolumeDown
        );
        if first || allow_repeat {
            dispatch(action, window, cx, modal, contains("SettingsWindow"));
        }

        cx.stop_propagation();
    })
    .detach();
}

fn dispatch(
    action: ShortcutAction,
    window: &mut Window,
    cx: &mut App,
    modal: bool,
    settings_window: bool,
) {
    match action {
        ShortcutAction::AppPlayPause => {
            window.dispatch_action(Box::new(global_actions::PlayPause), cx)
        }
        ShortcutAction::AppPrevious => {
            window.dispatch_action(Box::new(global_actions::Previous), cx)
        }
        ShortcutAction::AppNext => window.dispatch_action(Box::new(global_actions::Next), cx),
        ShortcutAction::AppVolumeUp => {
            cx.global::<meliora_playback::interface::PlaybackInterface>()
                .adjust_volume(0.05);
        }
        ShortcutAction::AppVolumeDown => {
            cx.global::<meliora_playback::interface::PlaybackInterface>()
                .adjust_volume(-0.05);
        }
        ShortcutAction::AppFocusSearch => {
            if settings_window {
                cx.defer(|cx| {
                    #[cfg(any(windows, target_os = "macos"))]
                    crate::ui::app::restore_main_window(cx);
                    if let Some(main) = crate::ui::app::find_main_window(cx) {
                        let _ = main.update(cx, |main, window, cx| {
                            window.activate_window();
                            main.focus_route_search(window,cx);
                        });
                    }
                });
            } else if let Some(main)=crate::ui::app::find_main_window(cx) {
                // Defer the MainWindow reborrow out of the shortcut handler.
                cx.defer(move|cx|{
                    let _=main.update(cx,|main,window,cx|main.focus_route_search(window,cx));
                });
            } else {
                window.dispatch_action(Box::new(global_actions::Search), cx);
            }
        }
        ShortcutAction::AppBack => {
            if modal {
                window.dispatch_action(Box::new(CloseModal), cx);
            } else if settings_window {
                window.dispatch_action(Box::new(global_actions::CloseWindow), cx);
            } else if *cx.global::<Models>().immersive.read(cx) {
                if *cx.global::<Models>().detail_show_queue.read(cx) {
                    cx.global::<Models>().detail_show_queue.clone().write(cx, false);
                } else if let Some(main) = crate::ui::app::find_main_window(cx) {
                    cx.defer(move |cx| {
                        let handled = main
                            .update(cx, |main, _, cx| {
                                main.immersive_view
                                    .update(cx, |view, cx| view.handle_original_stage_escape(cx))
                            })
                            .unwrap_or(false);
                        if !handled {
                            crate::ui::immersive::set_immersive(false, cx);
                        }
                    });
                } else {
                    crate::ui::immersive::set_immersive(false, cx);
                }
            } else if *cx.global::<Models>().show_queue.read(cx) {
                cx.global::<Models>().show_queue.clone().write(cx, false);
            } else {
                window.dispatch_action(Box::new(library::EscapeBack), cx);
            }
        }
        _ => {}
    }
}

#[cfg(windows)]
pub(crate) fn dispatch_global(slot: usize, generation: u64, cx: &mut App) {
    let Some(key) = crate::tray::global_hotkey_event_current(slot, generation) else {
        return;
    };
    if super::capture_registered_hotkey(key, cx) {
        return;
    }
    let settings = cx.global::<SettingsGlobal>().model.read(cx);
    let config = configured(settings);
    // Windows consumes registered keys before GPUI receives them. If our app
    // is focused, mirror original app-scope precedence for identical keys.
    if let Some(handle) = cx.active_window() {
        let active = cx
            .update_window(handle, |_, window, _| window.is_window_active())
            .unwrap_or(false);
        if active && let Some(action) = action_for(&config, key) {
            let _ = cx.update_window(handle, |_, window, cx| {
                let modal = cx
                    .global::<ModalActive>()
                    .active_in(window.window_handle().window_id());
                let settings = super::is_settings_window(handle);
                dispatch(action, window, cx, modal, settings);
            });
            return;
        }
    }
    use meliora_playback::interface::PlaybackInterface;
    let action = ShortcutAction::GLOBAL_ACTIONS.get(slot).copied();
    let player = cx.global::<PlaybackInterface>();
    match action {
        Some(ShortcutAction::GlobalPlayPause) => player.toggle_play_pause(),
        Some(ShortcutAction::GlobalPrevious) => player.previous(),
        Some(ShortcutAction::GlobalNext) => player.next(),
        Some(ShortcutAction::GlobalVolumeUp | ShortcutAction::GlobalVolumeDown) => {
            // Original ShortcutService dispatch gains are 5%. Resolve the
            // relative gain on the same thread as the actual volume.
            let delta = if action == Some(ShortcutAction::GlobalVolumeUp) {
                0.05
            } else {
                -0.05
            };
            player.adjust_volume(delta);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_defaults_and_disable_are_real() {
        let mut s = Settings::default();
        let snap = snapshot(&s);
        for action in ShortcutAction::APP_ACTIONS {
            let key = CanonicalShortcut::parse(action.default_binding())
                .unwrap()
                .unwrap();
            assert_eq!(action_for(&snap, key), Some(action));
        }
        assert!(!snap.group_available[1]);
        s.interface.application_shortcuts_enabled = false;
        assert!(
            action_for(
                &snapshot(&s),
                CanonicalShortcut::parse("Ctrl+F5").unwrap().unwrap()
            )
            .is_none()
        );
        s.interface.application_shortcuts_enabled = true;
        s.interface.application_shortcuts[0] = "F8".to_owned();
        s.interface.application_shortcuts[1] = "F8".to_owned();
        let snap = snapshot(&s);
        assert_eq!(snap.binding(ShortcutAction::AppPrevious), "");
        assert_eq!(
            action_for(&snap, CanonicalShortcut::parse("F8").unwrap().unwrap()),
            Some(ShortcutAction::AppPlayPause)
        );
        assert!(action_for(&snap, CanonicalShortcut::parse("Ctrl+F5").unwrap().unwrap()).is_none());
    }
}
