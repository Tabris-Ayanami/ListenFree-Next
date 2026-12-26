use gpui::{AppContext, Entity, Global};

use meliora_playback::thread::PlaybackState;

// Windows embedded and independent modes reuse the same real Win32 handle.
#[cfg(target_os = "windows")]
use meliora_playback::idle_power::WindowsIdleRequest as PlatformPower;

// --- macOS：NSProcessInfo beginActivity/endActivity ---

#[cfg(target_os = "macos")]
use objc2::rc::Retained;
#[cfg(target_os = "macos")]
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
#[cfg(target_os = "macos")]
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

#[cfg(target_os = "macos")]
struct PlatformPower {
    activity: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

#[cfg(target_os = "macos")]
impl PlatformPower {
    fn new() -> Self {
        Self { activity: None }
    }

    fn inhibit(&mut self) {
        if self.activity.is_some() {
            return;
        }
        let process_info = NSProcessInfo::processInfo();
        let reason = NSString::from_str("Meliora is playing media");
        self.activity =
            Some(process_info.beginActivityWithOptions_reason(
                NSActivityOptions::IdleDisplaySleepDisabled,
                &reason,
            ));
    }

    fn uninhibit(&mut self) {
        let Some(activity) = self.activity.take() else {
            return;
        };
        unsafe { NSProcessInfo::processInfo().endActivity(&activity) };
    }
}

// --- Linux：经 zbus 调用 org.freedesktop.ScreenSaver ---

#[cfg(target_os = "linux")]
use std::sync::OnceLock;

#[cfg(target_os = "linux")]
use tokio::sync::Mutex;
#[cfg(target_os = "linux")]
use zbus::Connection;

#[cfg(target_os = "linux")]
const SERVICE: &str = "org.freedesktop.ScreenSaver";
#[cfg(target_os = "linux")]
const PATH: &str = "/org/freedesktop/ScreenSaver";

#[cfg(target_os = "linux")]
struct State {
    connection: Option<Connection>,
    cookie: Option<u32>,
}

#[cfg(target_os = "linux")]
static STATE: OnceLock<Mutex<State>> = OnceLock::new();

#[cfg(target_os = "linux")]
fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| {
        Mutex::new(State {
            connection: None,
            cookie: None,
        })
    })
}

#[cfg(target_os = "linux")]
async fn connection(state: &mut State) -> Option<Connection> {
    if state.connection.is_none() {
        match Connection::session().await {
            Ok(conn) => state.connection = Some(conn),
            Err(e) => {
                tracing::warn!("failed to connect to session bus: {e}");
                return None;
            }
        }
    }
    state.connection.clone()
}

#[cfg(target_os = "linux")]
struct PlatformPower;

#[cfg(target_os = "linux")]
impl PlatformPower {
    fn new() -> Self {
        Self
    }

    fn inhibit(&mut self) {
        meliora_core::RUNTIME.spawn(async {
            let mut state = state().lock().await;
            if state.cookie.is_some() {
                return;
            }
            let Some(conn) = connection(&mut state).await else {
                return;
            };
            let result: Result<u32, _> = conn
                .call_method(
                    Some(SERVICE),
                    PATH,
                    Some(SERVICE),
                    "Inhibit",
                    &("Meliora", "Playing media"),
                )
                .await
                .and_then(|r| r.body().deserialize());

            match result {
                Ok(cookie) => state.cookie = Some(cookie),
                Err(e) => tracing::warn!("failed to inhibit screen saver: {e}"),
            }
        });
    }

    fn uninhibit(&mut self) {
        meliora_core::RUNTIME.spawn(async {
            let mut state = state().lock().await;
            let Some(cookie) = state.cookie.take() else {
                return;
            };
            let Some(conn) = connection(&mut state).await else {
                return;
            };
            if let Err(e) = conn
                .call_method(Some(SERVICE), PATH, Some(SERVICE), "UnInhibit", &(cookie))
                .await
            {
                tracing::warn!("failed to uninhibit screen saver: {e}");
            }
        });
    }
}

// --- 不支持的平台：空实现桩 ---

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
struct PlatformPower;

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
impl PlatformPower {
    fn new() -> Self {
        Self
    }

    fn inhibit(&mut self) {}

    fn uninhibit(&mut self) {}
}

struct PowerManagerInner {
    platform: PlatformPower,
    playing: bool,
    prevent_idle: bool,
    delegated: bool,
}

impl PowerManagerInner {
    fn new(prevent_idle: bool, delegated: bool) -> Self {
        Self {
            platform: PlatformPower::new(),
            playing: false,
            prevent_idle,
            delegated,
        }
    }

    fn set_state(&mut self, state: PlaybackState) {
        let playing = state == PlaybackState::Playing;
        if self.playing == playing {
            return;
        }
        self.playing = playing;
        self.update();
    }

    fn set_prevent_idle(&mut self, prevent_idle: bool) {
        if self.prevent_idle == prevent_idle {
            return;
        }
        self.prevent_idle = prevent_idle;
        self.update();
    }

    fn update(&mut self) {
        if self.playing && self.prevent_idle && !self.delegated {
            self.platform.inhibit();
        } else {
            self.platform.uninhibit();
        }
    }
}

#[derive(Clone)]
pub struct PowerManager(Entity<PowerManagerInner>);

impl Global for PowerManager {}

impl PowerManager {
    pub fn new(cx: &mut gpui::App, prevent_idle: bool, delegated: bool) -> Self {
        Self(cx.new(|_| PowerManagerInner::new(prevent_idle, delegated)))
    }

    pub fn set_state<C: AppContext>(&self, cx: &mut C, state: PlaybackState) {
        self.0.update(cx, |inner, _| inner.set_state(state));
    }

    pub fn set_prevent_idle<C: AppContext>(&self, cx: &mut C, prevent_idle: bool) {
        self.0
            .update(cx, |inner, _| inner.set_prevent_idle(prevent_idle));
    }
}
