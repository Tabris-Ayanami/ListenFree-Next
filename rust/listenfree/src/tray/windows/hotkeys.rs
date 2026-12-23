//! Register only explicit user-enabled global shortcuts on the existing
//! message-only tray receiver. Reuse registered identities and stage new
//! registrations before releasing old ones: a conflict never silently changes
//! the working group. All calls run on the application's UI message thread.
use crate::ui::settings::shortcut_capture::model::{CanonicalShortcut, OemKey, PhysicalKey};
use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};
use windows::Win32::{
    Foundation::HWND,
    UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NativeKey {
    modifiers: u32,
    vk: u32,
}

fn native(key: CanonicalShortcut) -> NativeKey {
    let m = key.modifiers;
    let vk = match key.key {
        PhysicalKey::Letter(c) => c.to_ascii_uppercase() as u32,
        PhysicalKey::Digit(d) => 0x30 + u32::from(d),
        PhysicalKey::NumpadDigit(d) => 0x60 + u32::from(d),
        PhysicalKey::Function(n) => 0x70 + u32::from(n) - 1,
        PhysicalKey::Left => 0x25,
        PhysicalKey::Up => 0x26,
        PhysicalKey::Right => 0x27,
        PhysicalKey::Down => 0x28,
        PhysicalKey::Home => 0x24,
        PhysicalKey::End => 0x23,
        PhysicalKey::PageUp => 0x21,
        PhysicalKey::PageDown => 0x22,
        PhysicalKey::Insert => 0x2d,
        PhysicalKey::Delete => 0x2e,
        PhysicalKey::Space => 0x20,
        PhysicalKey::Tab => 0x09,
        PhysicalKey::Backspace => 0x08,
        PhysicalKey::Enter => 0x0d,
        PhysicalKey::Esc => 0x1b,
        PhysicalKey::MediaPlayPause => 0xb3,
        PhysicalKey::MediaNext => 0xb0,
        PhysicalKey::MediaPrevious => 0xb1,
        PhysicalKey::MediaStop => 0xb2,
        PhysicalKey::VolumeUp => 0xaf,
        PhysicalKey::VolumeDown => 0xae,
        PhysicalKey::VolumeMute => 0xad,
        PhysicalKey::Oem(oem) => match oem {
            OemKey::Equal => 0xbb,
            OemKey::Minus => 0xbd,
            OemKey::LeftBracket => 0xdb,
            OemKey::RightBracket => 0xdd,
            OemKey::Backslash => 0xdc,
            OemKey::Semicolon => 0xba,
            OemKey::Apostrophe => 0xde,
            OemKey::Comma => 0xbc,
            OemKey::Period => 0xbe,
            OemKey::Slash => 0xbf,
            OemKey::Backquote => 0xc0,
        },
    };
    NativeKey {
        modifiers: (m.alt as u32)
            | ((m.ctrl as u32) << 1)
            | ((m.shift as u32) << 2)
            | ((m.meta as u32) << 3),
        vk,
    }
}

#[derive(Clone, Copy)]
struct Registered {
    key: NativeKey,
    canonical: CanonicalShortcut,
    id: i32,
    slot: usize,
}
struct State {
    entries: Vec<Registered>,
    next_id: i32,
    generation: u64,
    enabled: bool,
    error: Option<String>,
}
static RECEIVER: AtomicUsize = AtomicUsize::new(0);
static STATE: Mutex<State> = Mutex::new(State {
    entries: Vec::new(),
    next_id: 0x4000,
    generation: 0,
    enabled: false,
    error: None,
});

pub(super) fn set_receiver(hwnd: HWND) {
    RECEIVER.store(hwnd.0 as usize, Ordering::Release);
}
pub(super) fn clear_receiver(hwnd: HWND) {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    for entry in state.entries.drain(..) {
        let _ = unsafe { UnregisterHotKey(Some(hwnd), entry.id) };
    }
    state.enabled = false;
    state.generation = state.generation.wrapping_add(1);
    RECEIVER.store(0, Ordering::Release);
}
pub(crate) fn global_hotkeys_available() -> bool {
    RECEIVER.load(Ordering::Acquire) != 0
}
pub(crate) fn global_hotkeys_enabled() -> bool {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).enabled
}
pub(crate) fn global_hotkey_error() -> Option<String> {
    STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .error
        .clone()
}
pub(super) fn event(id: i32) -> Option<(usize, u64)> {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state
        .entries
        .iter()
        .find(|e| e.id == id)
        .map(|e| (e.slot, state.generation))
}
pub(crate) fn global_hotkey_event_current(
    slot: usize,
    generation: u64,
) -> Option<CanonicalShortcut> {
    let s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if !s.enabled || s.generation != generation {
        return None;
    }
    s.entries
        .iter()
        .find(|r| r.slot == slot)
        .map(|r| r.canonical)
}
pub(crate) fn global_hotkeys_bindings() -> [Option<CanonicalShortcut>; 5] {
    let s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    std::array::from_fn(|i| s.entries.iter().find(|r| r.slot == i).map(|r| r.canonical))
}
fn register(hwnd: HWND, id: i32, key: NativeKey) -> windows::core::Result<()> {
    unsafe {
        RegisterHotKey(
            Some(hwnd),
            id,
            HOT_KEY_MODIFIERS(key.modifiers) | MOD_NOREPEAT,
            key.vk,
        )
    }
}

pub(crate) fn replace_global_hotkeys(
    enabled: bool,
    keys: [Option<CanonicalShortcut>; 5],
) -> Result<(), String> {
    let raw = RECEIVER.load(Ordering::Acquire);
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if raw == 0 {
        return Err("Windows hotkey receiver unavailable".into());
    }
    let hwnd = HWND(raw as *mut _);
    let mut next = Vec::<Registered>::new();
    let old = s.entries.clone();
    let fail = |s: &mut State, next: &[Registered], message: String| {
        for r in next.iter().filter(|r| !old.iter().any(|o| o.id == r.id)) {
            let _ = unsafe { UnregisterHotKey(Some(hwnd), r.id) };
        }
        s.error = Some(message.clone());
        Err(message)
    };
    if enabled {
        for (slot, key) in keys.into_iter().enumerate() {
            let Some(canonical) = key else { continue };
            let key = native(canonical);
            if next.iter().any(|r| r.key == key) {
                return fail(&mut s, &next, "Duplicate native key".into());
            }
            if let Some(existing) = old.iter().find(|r| r.key == key) {
                next.push(Registered {
                    slot,
                    canonical,
                    ..*existing
                });
            } else {
                // IDs are never reused during ordinary sessions; reserve the
                // application ID interval and refuse after exhaustion.
                if s.next_id > 0xbfff {
                    return fail(
                        &mut s,
                        &next,
                        "Hotkey ID space exhausted; restart required".into(),
                    );
                }
                let id = s.next_id;
                s.next_id += 1;
                if let Err(e) = register(hwnd, id, key) {
                    return fail(
                        &mut s,
                        &next,
                        format!(
                            "RegisterHotKey failed for shortcut {} (0x{:08x})",
                            slot + 1,
                            e.code().0 as u32
                        ),
                    );
                }
                next.push(Registered {
                    key,
                    canonical,
                    id,
                    slot,
                });
            }
        }
    }
    let mut removed = Vec::new();
    for r in old.iter().filter(|r| !next.iter().any(|n| n.id == r.id)) {
        if let Err(e) = unsafe { UnregisterHotKey(Some(hwnd), r.id) } {
            // Attempt exact rollback; don't claim old bindings still work if the
            // OS lost the receiver. Clear all entries on an incomplete rollback.
            let mut rollback_failed = false;
            for r in &removed {
                let r: &Registered = r;
                rollback_failed |= register(hwnd, r.id, r.key).is_err();
            }
            if rollback_failed {
                for r in old.iter().chain(next.iter()) {
                    let _ = unsafe { UnregisterHotKey(Some(hwnd), r.id) };
                }
                s.entries.clear();
                s.enabled = false;
                s.generation = s.generation.wrapping_add(1);
            }
            return fail(
                &mut s,
                &next,
                format!("UnregisterHotKey failed (0x{:08x})", e.code().0 as u32),
            );
        }
        removed.push(*r);
    }
    s.entries = next;
    s.enabled = enabled;
    s.generation = s.generation.wrapping_add(1);
    s.error = None;
    Ok(())
}
