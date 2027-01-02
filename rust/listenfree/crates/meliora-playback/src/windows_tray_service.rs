//! Native notification-area owner for a GUI-launched, profile-bound core.
//! No GPUI window, renderer, PCM, or credentials are owned by this thread.
//! Its activation relay only targets the exact core profile's GUI endpoint.
use crate::{
    background_hotkeys::{BackgroundHotkeys, HotkeyLease},
    core_ipc::{Action, CoreClient, Request, TrayLabels},
    events::{PlaybackCommand, PlaybackEvent},
    tray_session_state::{TrayState, tray_transport_command, write_tray_tip, TRAY_PLAY_PAUSE, TRAY_PREVIOUS, TRAY_NEXT},
};
use anyhow::{Context as _, Result, ensure};
use sha2::{Digest, Sha256};
use meliora_settings::{interface::TrayIconStyle, shortcuts::NativeShortcut};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    os::windows::{ffi::{OsStrExt, OsStringExt}, fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    rc::Rc,
    sync::{Arc, Mutex, atomic::{AtomicBool, AtomicUsize, Ordering}, mpsc},
    time::{Duration, Instant},
};
use tokio::sync::mpsc::UnboundedSender;
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, Threading::{
            CreateEventW, SetEvent, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW, PROCESS_NAME_WIN32, WaitForSingleObject,
        }},
        UI::{
            Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey},
            Shell::{ExtractIconExW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                NOTIFYICONDATAW, NOTIFY_ICON_DATA_FLAGS, NOTIFY_ICON_MESSAGE, Shell_NotifyIconW},
            WindowsAndMessaging::{
                AllowSetForegroundWindow, AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW,
                DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW,
                FindWindowExW, GetCursorPos, GetPropW, GetWindowThreadProcessId, IsWindowVisible, HICON, HMENU, HWND_MESSAGE, IMAGE_FLAGS,
                MF_SEPARATOR, MF_STRING, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx,
                PM_REMOVE, PeekMessageW, PostMessageW, QS_ALLINPUT, RegisterClassW,
                RegisterWindowMessageW, SetForegroundWindow,
                TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_CANCELMODE,
                WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP, WM_MBUTTONUP, WM_NULL, WM_QUIT, WM_RBUTTONUP,
                WNDCLASSW, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
            },
        },
    },
    core::{PCWSTR, PWSTR, w},
};

pub const GUI_TRAY_CLASS: PCWSTR = w!("ListenFreeNextPreviewTrayHost");
pub const GUI_TOGGLE: u32 = 0x8000 + 31;
pub const GUI_SETTINGS: u32 = 0x8000 + 32;
pub const GUI_QUIT_PLAYER: u32 = 0x8000 + 33;
pub const GUI_VISIBLE: u32 = 0x8000 + 34;
/// Read-only presentation hint on the profile-scoped relay. Never used to authorize a GUI command.
pub const GUI_MAIN_WINDOW_PROPERTY: PCWSTR = w!("ListenFreeNextMainHwnd");
const SHELL_CLASS: PCWSTR = w!("ListenFreeNextCoreTrayHost");
const WM_TRAY_CALLBACK: u32 = 0x8000 + 1;
const TRAY_ID: u32 = 1;
const GUI_EXE_ENV: &str = "LISTENFREE_CORE_GUI_EXECUTABLE";
pub const GUI_START_ENV: &str = "LISTENFREE_CORE_TRAY_START";

fn wide(value: &str) -> Vec<u16> { value.encode_utf16().chain(Some(0)).collect() }
fn wide_path(value: &Path) -> Vec<u16> { value.as_os_str().encode_wide().chain(Some(0)).collect() }

/// Stable across a reconnect to a new host instance, distinct for another
/// canonical per-profile lock. No raw private path in a window title.
pub fn activation_title(profile: &Path) -> Result<Vec<u16>> {
    let canonical = profile.canonicalize()?;
    let mut digest = Sha256::new();
    for unit in canonical.as_os_str().encode_wide() { digest.update(unit.to_le_bytes()); }
    let mut title = String::from("ListenFreeNextCore:");
    for byte in digest.finalize() {
        use std::fmt::Write;
        let _ = write!(title, "{byte:02x}");
    }
    Ok(wide(&title))
}

fn is_gui_filename(path: &Path) -> bool {
    path.file_name().and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("ListenFreeNext.exe") || name.eq_ignore_ascii_case("meliora.exe"))
}

/// Only the existing GUI launcher may designate its own verified sibling.
/// Standalone serve/ensure diagnostics do not acquire an extra shell icon.
pub(crate) fn set_gui_launch_env(command: &mut Command, gui: &Path, bound: bool) {
    command.env_remove(GUI_EXE_ENV);
    if bound && is_gui_filename(gui) {
        command.env(GUI_EXE_ENV, gui);
    }
}
fn checked_gui(path: &Path, sibling_dir: &Path) -> Result<PathBuf> {
    ensure!(path.is_absolute() && is_gui_filename(path), "invalid GUI sibling name");
    let metadata = std::fs::symlink_metadata(path)?;
    ensure!(metadata.is_file() && !metadata.file_type().is_symlink() && metadata.file_attributes() & 0x400 == 0,
        "redirected GUI sibling");
    let canonical = path.canonicalize()?;
    ensure!(canonical.parent() == Some(sibling_dir) && is_gui_filename(&canonical),
        "GUI sibling is outside playback core directory");
    Ok(canonical)
}

struct GuiRelay {
    executable: PathBuf,
    profile: PathBuf,
    title: Vec<u16>,
    instance: [u8;16],
    mode: &'static str,
    child: RefCell<Option<Child>>,
    quitting: Arc<AtomicBool>,
}
impl GuiRelay {
    fn from_launch(profile: &Path, instance: [u8;16], authorized: bool) -> Result<Option<Self>> {
        let Some(gui) = std::env::var_os(GUI_EXE_ENV) else { return Ok(None); };
        let core = std::env::current_exe()?.canonicalize()?;
        let gui = checked_gui(Path::new(&gui), core.parent().context("core directory unavailable")?)?;
        let profile = profile.canonicalize()?;
        let title = activation_title(&profile)?;
        Ok(Some(Self { executable: gui, profile, title, instance,
            mode: if authorized { "authorized" } else { "local" }, child: RefCell::new(None),
            quitting: Arc::new(AtomicBool::new(false)) }))
    }
    fn window(&self) -> Option<(HWND, u32)> {
        let hwnd = unsafe { FindWindowExW(Some(HWND_MESSAGE), None, GUI_TRAY_CLASS, PCWSTR(self.title.as_ptr())) }.ok()?;
        // A window title alone is not an authorization boundary. Confirm
        // that the endpoint belongs to the exact approved portable sibling.
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)); }
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        let mut name = vec![0u16; 32768];
        let mut n = name.len() as u32;
        let image = unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut n) };
        let _ = unsafe { CloseHandle(process) };
        image.ok()?;
        let path = PathBuf::from(std::ffi::OsString::from_wide(&name[..n as usize])).canonicalize().ok()?;
        let mut still_pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut still_pid)); }
        (pid != 0 && pid == still_pid && path == self.executable).then_some((hwnd, pid))
    }
    fn visible(&self) -> bool {
        // A read-only label must not wait on a busy or hidden GPUI thread,
        // nor perform executable canonicalization on the interaction pump.
        // Actual commands still use window()/post() with the full approved
        // sibling and PID validation below.
        let Ok(relay)= (unsafe{FindWindowExW(Some(HWND_MESSAGE),None,GUI_TRAY_CLASS,PCWSTR(self.title.as_ptr()))}) else{return false;};
        let main=HWND(unsafe{GetPropW(relay,GUI_MAIN_WINDOW_PROPERTY)}.0);
        if main.0.is_null(){return false;}
        let (mut relay_pid,mut main_pid)=(0,0);
        unsafe{
            GetWindowThreadProcessId(relay,Some(&mut relay_pid));
            GetWindowThreadProcessId(main,Some(&mut main_pid));
            relay_pid!=0&&relay_pid==main_pid&&IsWindowVisible(main).as_bool()
        }
    }
    fn post(&self, message: u32) -> Result<bool> {
        let Some((hwnd, expected_pid)) = self.window() else { return Ok(false); };
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            ensure!(pid == expected_pid, "activation window changed");
            if pid != 0 { let _ = AllowSetForegroundWindow(pid); }
            PostMessageW(Some(hwnd), message, WPARAM(0), LPARAM(0))?;
        }
        Ok(true)
    }
    fn open(&self, settings: bool) -> Result<()> {
        if self.post(if settings { GUI_SETTINGS } else { GUI_TOGGLE })? { return Ok(()); }
        let mut child = self.child.borrow_mut();
        if let Some(process) = child.as_mut() && process.try_wait()?.is_none() {
            return Ok(()); // already launching; never start a duplicate GUI
        }
        let core = std::env::current_exe()?.canonicalize()?;
        let gui = checked_gui(&self.executable, core.parent().context("core directory unavailable")?)?;
        *child = Some(Command::new(gui)
            .env("LISTENFREE_CORE_PROFILE", &self.profile)
            .env("LISTENFREE_CORE_MODE", self.mode)
            .env(GUI_START_ENV, if settings { "settings" } else { "show" })
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW, including developer console builds
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?);
        Ok(())
    }
    fn quit(&self) {
        match self.post(GUI_QUIT_PLAYER) {
            Ok(true) => return,
            Err(error) => {
                tracing::warn!(%error, "could not deliver Quit to the attached GUI");
                return;
            }
            Ok(false) => {}
        }
        // No GUI can wait for the core's lock; the host itself already owns
        // that lock. Send one exact authenticated shutdown and let serve()
        // finish persistence and service teardown. Never wait for ourselves.
        if self.quitting.swap(true, Ordering::AcqRel) { return; }
        let profile = self.profile.clone();
        let instance = self.instance;
        let quitting = self.quitting.clone();
        if std::thread::Builder::new().name("lf-core-tray-quit".into()).spawn(move || {
            let result = (|| -> Result<()> {
                let mut client = CoreClient::connect(&profile)?;
                // Host validates this exact instance before any mutation, even
                // if the descriptor was replaced between discovery and connect.
                let reply = client.request(&Request { action: Action::Shutdown, known_revision: None,
                    expected_instance: Some(instance), expected_revision: None, expected_uid: None })?;
                ensure!(reply.accepted, "core refused tray shutdown");
                Ok(())
            })();
            if let Err(error) = result {
                quitting.store(false, Ordering::Release);
                tracing::warn!(%error, "native tray quit not confirmed");
            }
        }).is_err() {
            self.quitting.store(false, Ordering::Release);
        }
    }
}

impl TrayLabels {
    pub fn from_language(language: &str) -> Self {
        // These are the same existing UI dictionaries, not a second set
        // of translated labels. Only the selected dictionary is parsed.
        let language = language.split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase();
        let source = match language.as_str() {
            "" | "zh" => include_str!("../../../translations/zh-CN.json"),
            "cs" => include_str!("../../../translations/cs.json"),
            "de" => include_str!("../../../translations/de.json"),
            "es" => include_str!("../../../translations/es.json"),
            "fi" => include_str!("../../../translations/fi.json"),
            "ja" => include_str!("../../../translations/ja.json"),
            "sk" => include_str!("../../../translations/sk.json"),
            "vi" => include_str!("../../../translations/vi.json"),
            _ => include_str!("../../../translations/en.json"),
        };
        let json: serde_json::Value = serde_json::from_str(source).unwrap_or_default();
        let label = |key: &str, fallback: &str| json.get(key).and_then(|x| x.as_str())
            .filter(|x| !x.is_empty()).unwrap_or(fallback).to_owned();
        Self { name: label("APP_NAME", "ListenFree Next"), play: label("TRAY_PLAY_PAUSE", "Play/Pause"),
            previous: label("TRAY_PREVIOUS", "Previous"), next: label("TRAY_NEXT", "Next"),
            show: label("TRAY_SHOW", "Show Window"), hide: label("TRAY_HIDE", "Hide Window"),
            settings: label("TRAY_SETTINGS", "Settings…"), quit: label("TRAY_QUIT", "Quit") }
    }
}

struct Wake(usize);
impl Wake {
    fn new() -> Result<Self> {
        Ok(Self(unsafe { CreateEventW(None, false, false, PCWSTR::null())? }.0 as usize))
    }
    fn handle(&self) -> HANDLE { HANDLE(self.0 as *mut c_void) }
    fn notify(&self) { let _ = unsafe { SetEvent(self.handle()) }; }
}
impl Drop for Wake { fn drop(&mut self) { let _ = unsafe { CloseHandle(self.handle()) }; } }
enum Config {
    Icon { enabled:bool, style:TrayIconStyle, reply:mpsc::SyncSender<Result<()>> },
    Claim { token:HotkeyLease, keys:[Option<NativeShortcut>;5], deadline:Instant,
        cancelled:Arc<AtomicBool>, reply:mpsc::SyncSender<Result<()>> },
    Release { token:Option<HotkeyLease>, reply:mpsc::SyncSender<Result<()>> },
}
struct Shared {
    config: mpsc::SyncSender<Config>,
    enabled: AtomicBool,
    registered: AtomicBool,
    labels: Mutex<TrayLabels>,
    state: Mutex<TrayState>, wake: Wake, shell_wake: Wake,
    rebuild: AtomicBool, stop: AtomicBool, active: AtomicBool, hwnd: AtomicUsize,
}
#[derive(Clone)]
pub(crate) struct TrayEvents(Arc<Shared>);
impl TrayEvents {
    pub(crate) fn publish(&self, event: &PlaybackEvent) {
        if self.0.stop.load(Ordering::Acquire) { return; }
        if self.0.state.lock().unwrap_or_else(|p| p.into_inner()).ingest(event)
            && self.0.enabled.load(Ordering::Acquire) { self.0.shell_wake.notify(); }
    }
    pub(crate) fn configure(&self, enabled: bool, style: TrayIconStyle) -> Result<()> {
        ensure!(!self.0.stop.load(Ordering::Acquire), "core tray stopped");
        let (tx, rx) = mpsc::sync_channel(1);
        self.0.config.try_send(Config::Icon {enabled,style,reply:tx})
            .map_err(|_| anyhow::anyhow!("core tray request unavailable"))?;
        self.wake_config();
        rx.recv_timeout(Duration::from_secs(3)).context("notification area did not confirm the preference")?
    }
    pub(crate) fn update_labels(&self, labels: TrayLabels) -> Result<()> {
        ensure!(!self.0.stop.load(Ordering::Acquire), "core tray stopped");
        *self.0.labels.lock().unwrap_or_else(|p|p.into_inner()) = labels;
        self.0.shell_wake.notify();
        Ok(())
    }
    fn wake_config(&self) {
        self.0.wake.notify();
        // Never wait indefinitely for a nested native popup menu.
        let hwnd=self.0.hwnd.load(Ordering::Acquire);
        if hwnd!=0 { let _=unsafe{PostMessageW(Some(HWND(hwnd as *mut _)),WM_CANCELMODE,WPARAM(0),LPARAM(0))}; }
    }
    pub(crate) fn claim_hotkeys(&self,token:HotkeyLease,keys:[Option<NativeShortcut>;5])->Result<()> {
        ensure!(!self.0.stop.load(Ordering::Acquire),"core tray stopped");
        let (tx,rx)=mpsc::sync_channel(1);
        let cancelled=Arc::new(AtomicBool::new(false));
        let deadline=Instant::now()+Duration::from_secs(3);
        self.0.config.try_send(Config::Claim{token,keys,deadline,cancelled:cancelled.clone(),reply:tx})
            .map_err(|_|anyhow::anyhow!("background hotkey request unavailable"))?;
        self.wake_config();
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(result)=>result,
            Err(error)=>{
                cancelled.store(true,Ordering::Release);
                Err(anyhow::anyhow!("background hotkey claim not confirmed: {error}"))
            }
        }
    }
    pub(crate) fn release_hotkeys(&self,token:Option<HotkeyLease>)->Result<()> {
        ensure!(!self.0.stop.load(Ordering::Acquire),"core tray stopped");
        let (tx,rx)=mpsc::sync_channel(1);
        self.0.config.try_send(Config::Release{token,reply:tx})
            .map_err(|_|anyhow::anyhow!("background hotkey release unavailable"))?;
        self.wake_config();
        rx.recv_timeout(Duration::from_secs(3)).context("background hotkey handback not confirmed")?
    }
}
pub(crate) struct CoreTrayService { shared: Arc<Shared>, done: mpsc::Receiver<()> }
impl CoreTrayService {
    pub(crate) fn start(sender: UnboundedSender<PlaybackCommand>, profile: &Path,
        instance: [u8;16], authorized: bool, language: &str, enabled: bool, style: TrayIconStyle) -> Result<Option<Self>> {
        let Some(relay) = GuiRelay::from_launch(profile, instance, authorized)? else { return Ok(None); };
        let (config, configs) = mpsc::sync_channel(8);
        let shared = Arc::new(Shared { config, enabled: AtomicBool::new(enabled), registered: AtomicBool::new(false),
            labels: Mutex::new(TrayLabels::from_language(language)), state: Mutex::new(TrayState::default()),
            wake: Wake::new()?, shell_wake: Wake::new()?, rebuild: AtomicBool::new(false),
            stop: AtomicBool::new(false), active: AtomicBool::new(false), hwnd: AtomicUsize::new(0) });
        let state = shared.clone();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let (done_tx, done) = mpsc::sync_channel(1);
        std::thread::Builder::new().name("lf-core-tray".into()).spawn(move || {
            let result = run(state, sender, relay, ready_tx, configs, style);
            if let Err(error) = result { tracing::warn!(%error, "independent tray unavailable"); }
            let _ = done_tx.send(());
        })?;
        let service = Self { shared, done };
        ready_rx.recv_timeout(Duration::from_secs(2)).context("core tray initialization unavailable")?;
        Ok(Some(service))
    }
    pub(crate) fn events(&self) -> TrayEvents { TrayEvents(self.shared.clone()) }
    pub(crate) fn activate(&self) { self.shared.active.store(true, Ordering::Release); }
    fn stop(&self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.wake.notify();
        self.shared.shell_wake.notify();
        let hwnd = self.shared.hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            let _ = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), WM_CANCELMODE, WPARAM(0), LPARAM(0)) };
        }
    }
    pub(crate) fn finish(self) {
        self.stop();
        let _ = self.done.recv_timeout(Duration::from_secs(2));
    }
}
impl Drop for CoreTrayService { fn drop(&mut self) { self.stop(); } }

struct Context {
    shared: Arc<Shared>, sender: UnboundedSender<PlaybackCommand>, relay: GuiRelay,
    taskbar_created: u32, menu_open: Cell<bool>,
    hotkeys:RefCell<BackgroundHotkeys>,
}
thread_local! { static CONTEXT: RefCell<Option<Rc<Context>>> = const { RefCell::new(None) }; }
struct ClearContext;
impl Drop for ClearContext { fn drop(&mut self) { CONTEXT.with(|c| c.borrow_mut().take()); } }

/// One independently owned icon; never destroy a shared resource handle.
pub struct NativeTrayIcon(HICON);
impl NativeTrayIcon {
    pub fn load(executable: &Path, style: TrayIconStyle) -> Result<Self> {
        if let Some(resource) = crate::tray_session_state::styled_tray_icon_resource(style) {
            let icon = unsafe { CreateIconFromResourceEx(&resource, true, 0x0003_0000, 0, 0, IMAGE_FLAGS(0))? };
            return Ok(Self(icon));
        }
        let mut icon = HICON::default();
        let path = wide_path(executable);
        let count = unsafe { ExtractIconExW(PCWSTR(path.as_ptr()), 0, None, Some(&mut icon), 1) };
        ensure!(count == 1 && !icon.0.is_null(), "could not load existing application tray icon");
        Ok(Self(icon))
    }
    pub fn handle(&self) -> HICON { self.0 }
}
impl Drop for NativeTrayIcon { fn drop(&mut self) { let _ = unsafe { DestroyIcon(self.0) }; } }
struct ShellWindow(HWND, Arc<Shared>);
impl Drop for ShellWindow {
    fn drop(&mut self) {
        self.1.hwnd.store(0, Ordering::Release);
        let _ = unsafe { DestroyWindow(self.0) };
    }
}
fn notification(hwnd: HWND, icon: HICON, message: NOTIFY_ICON_MESSAGE, text: &str) -> bool {
    let mut data = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd, uID: TRAY_ID, uFlags: if message == NIM_DELETE { NOTIFY_ICON_DATA_FLAGS(0) }
            else { NIF_ICON | NIF_MESSAGE | NIF_TIP },
        uCallbackMessage: WM_TRAY_CALLBACK, hIcon: icon, ..Default::default() };
    write_tray_tip(&mut data.szTip, text);
    unsafe { Shell_NotifyIconW(message, &data).as_bool() }
}

// Shell_NotifyIconW can synchronously wait on Explorer for seconds (even for
// an otherwise harmless tooltip update). The notification worker owns the
// HICON and serializes all shell calls; the interaction pump never calls it.
// No playback sender, visibility relay, popup tracking or hotkey lease lives
// on the notification worker.
struct IconRequest { enabled:bool, style:TrayIconStyle, reply:mpsc::SyncSender<Result<()>> }

fn service_icon(shared:Arc<Shared>, hwnd_raw:usize, executable:PathBuf,
    mut style:TrayIconStyle, requests:mpsc::Receiver<IconRequest>, initialized:mpsc::SyncSender<()>) -> Result<()> {
    let hwnd=HWND(hwnd_raw as *mut _);
    let mut icon=NativeTrayIcon::load(&executable,style)?;
    if shared.stop.load(Ordering::Acquire)||initialized.send(()).is_err(){return Ok(());}
    let tooltip=|| {
        let app_name=shared.labels.lock().unwrap_or_else(|p|p.into_inner()).name.clone();
        shared.state.lock().unwrap_or_else(|p|p.into_inner()).tooltip(&app_name)
    };
    let mut last=tooltip();
    let mut registered=shared.enabled.load(Ordering::Acquire)
        && notification(hwnd,icon.0,NIM_ADD,&last);
    shared.registered.store(registered,Ordering::Release);
    let mut retry=u32::from(shared.enabled.load(Ordering::Acquire)&&!registered);
    let mut next_service=Instant::now()+if retry>0 {Duration::from_millis(200)} else {Duration::from_secs(30)};
    while !shared.stop.load(Ordering::Acquire) {
        let until=next_service.saturating_duration_since(Instant::now());
        let timeout=if !shared.enabled.load(Ordering::Acquire) {u32::MAX}
            else if until.is_zero(){0}else{(until.as_millis()+1).min(u32::MAX as u128)as u32};
        let result=unsafe{WaitForSingleObject(shared.shell_wake.handle(),timeout)};
        if result!=WAIT_OBJECT_0 && result!=WAIT_TIMEOUT {break;}
        if shared.stop.load(Ordering::Acquire){break;}
        let rebuild=shared.rebuild.swap(false,Ordering::AcqRel);
        let now=Instant::now();
        while let Ok(request)=requests.try_recv(){
            let tip=tooltip();
            let result=(||->Result<()>{
                if !request.enabled{
                    shared.enabled.store(false,Ordering::Release);
                    let removed=notification(hwnd,icon.0,NIM_DELETE,"");
                    registered=false;retry=0;
                    shared.registered.store(false,Ordering::Release);
                    ensure!(removed||!notification(hwnd,icon.0,NIM_MODIFY,&tip),"notification area did not remove core icon");
                    return Ok(());
                }
                if request.style!=style {
                    let next=NativeTrayIcon::load(&executable,request.style)?;
                    icon=next;style=request.style;
                }
                shared.enabled.store(true,Ordering::Release);
                registered=(registered&&notification(hwnd,icon.0,NIM_MODIFY,&tip))
                    ||notification(hwnd,icon.0,NIM_ADD,&tip)||notification(hwnd,icon.0,NIM_MODIFY,&tip);
                shared.registered.store(registered,Ordering::Release);
                retry=u32::from(!registered);
                next_service=now+if registered{Duration::from_secs(30)}else{Duration::from_millis(200)};
                last=tip;
                ensure!(registered,"notification area rejected core icon");
                Ok(())
            })();
            if request.reply.send(result).is_err(){
                // The caller's timeout is not proof of an icon registration.
                // A subsequent confirmed configuration/heartbeat is still required.
                tracing::warn!("notification-area preference confirmation expired");
            }
            if shared.stop.load(Ordering::Acquire){break;}
        }
        if shared.stop.load(Ordering::Acquire){break;}
        if !shared.enabled.load(Ordering::Acquire){continue;}
        let tip=tooltip();
        if rebuild||(retry!=0&&now>=next_service){
            registered=notification(hwnd,icon.0,NIM_ADD,&tip)||notification(hwnd,icon.0,NIM_MODIFY,&tip);
            if registered{retry=0;last=tip;next_service=now+Duration::from_secs(30);}
            else{retry=retry.saturating_add(1);next_service=now+if retry>60{Duration::from_secs(30)}
                else{(Duration::from_millis(200)*(1u32<<(retry-1).min(6))).min(Duration::from_secs(10))};}
        }else if retry==0&&(last!=tip||now>=next_service){
            registered=notification(hwnd,icon.0,NIM_MODIFY,&tip);
            if registered{last=tip;next_service=now+Duration::from_secs(30);}
            else{retry=1;next_service=now+Duration::from_millis(200);}
        }
        shared.registered.store(registered,Ordering::Release);
    }
    shared.registered.store(false,Ordering::Release);
    if shared.hwnd.load(Ordering::Acquire)==hwnd_raw {
        let _=notification(hwnd,icon.0,NIM_DELETE,"");
    }
    Ok(())
}

fn run(shared: Arc<Shared>, sender: UnboundedSender<PlaybackCommand>, relay: GuiRelay,
    ready: mpsc::SyncSender<()>, configs: mpsc::Receiver<Config>, style: TrayIconStyle) -> Result<()> {
    let hinstance = HINSTANCE(unsafe { GetModuleHandleW(PCWSTR::null())? }.0);
    let executable=relay.executable.clone();
    let context = Rc::new(Context { shared: shared.clone(), sender, relay,
        taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
        menu_open: Cell::new(false),hotkeys:RefCell::new(BackgroundHotkeys::default()) });
    CONTEXT.with(|c| *c.borrow_mut() = Some(context.clone()));
    let _clear = ClearContext;
    let wnd_class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinstance, lpszClassName: SHELL_CLASS,
        ..Default::default() };
    let _ = unsafe { RegisterClassW(&wnd_class) };
    // Hidden top-level, not HWND_MESSAGE: explorer broadcasts TaskbarCreated.
    let hwnd = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW, SHELL_CLASS, PCWSTR::null(), WS_OVERLAPPED,
        0, 0, 0, 0, None, None, Some(hinstance), None)? };
    let _shell=ShellWindow(hwnd,shared.clone());
    let raw=hwnd.0 as usize;
    shared.hwnd.store(raw,Ordering::Release);
    let (icon_tx,icon_rx)=mpsc::sync_channel::<IconRequest>(8);
    let (icon_done_tx,icon_done)=mpsc::sync_channel(1);
    let (icon_ready_tx,icon_ready)=mpsc::sync_channel(1);
    let worker=shared.clone();
    std::thread::Builder::new().name("lf-tray-icon".into()).spawn(move||{
        if let Err(error)=service_icon(worker.clone(),raw,executable,style,icon_rx,icon_ready_tx){
            worker.registered.store(false,Ordering::Release);
            tracing::warn!(%error,"notification-area icon worker stopped");
        }
        let _=icon_done_tx.send(());
    })?;
    if icon_ready.recv_timeout(Duration::from_secs(1)).is_err(){
        shared.stop.store(true,Ordering::Release);
        shared.shell_wake.notify();
        anyhow::bail!("notification-area icon worker initialization failed");
    }
    // Readiness is the live message pump, not a claim that Explorer has
    // registered the icon. Every explicit preference/hotkey request still
    // waits for confirmed shell state.
    if shared.stop.load(Ordering::Acquire)||ready.send(()).is_err(){
        shared.stop.store(true,Ordering::Release);
        shared.shell_wake.notify();
        let _=icon_done.recv_timeout(Duration::from_millis(500));
        return Ok(());
    }
    let handles=[shared.wake.handle()];
    while !shared.stop.load(Ordering::Acquire){
        let result=unsafe{MsgWaitForMultipleObjectsEx(Some(&handles),u32::MAX,QS_ALLINPUT,MWMO_INPUTAVAILABLE)};
        if result.0==WAIT_OBJECT_0.0+1{
            let mut message=MSG::default();
            while unsafe{PeekMessageW(&mut message,None,0,0,PM_REMOVE)}.as_bool(){
                if message.message==WM_QUIT{shared.stop.store(true,Ordering::Release);break;}
                unsafe{let _=TranslateMessage(&message);DispatchMessageW(&message);}
            }
        }else if result!=WAIT_OBJECT_0{break;}
        if shared.stop.load(Ordering::Acquire){break;}
        while let Ok(config)=configs.try_recv(){
            match config{
            Config::Claim{token,keys,deadline,cancelled,reply}=>{
                let result=(|| -> Result<()> {
                    ensure!(shared.registered.load(Ordering::Acquire) && shared.active.load(Ordering::Acquire)
                        && shared.enabled.load(Ordering::Acquire),"core tray reopen route unavailable");
                    ensure!(Instant::now()<deadline&&!cancelled.load(Ordering::Acquire),
                        "background hotkey claim expired");
                    let mut registry=context.hotkeys.borrow_mut();
                    registry.claim(token,keys,|id,key|register_hotkey(hwnd,id,key),|id|unregister_hotkey(hwnd,id))?;
                    if Instant::now()>=deadline||cancelled.load(Ordering::Acquire) {
                        registry.release(Some(token),|id|unregister_hotkey(hwnd,id))?;
                        anyhow::bail!("background hotkey claim expired");
                    }
                    Ok(())
                })();
                if reply.send(result).is_err() {
                    // A caller that did not receive the claim cannot rely on
                    // it. Only roll back that exact lease, never a newer one.
                    let _=context.hotkeys.borrow_mut().release(Some(token),|id|unregister_hotkey(hwnd,id));
                }
            }
            Config::Release{token,reply}=>{
                let result=context.hotkeys.borrow_mut().release(token,|id|unregister_hotkey(hwnd,id));
                let _=reply.send(result);
            }
            Config::Icon{enabled,style,reply}=>{
                if !enabled {
                    if let Err(error)=context.hotkeys.borrow_mut().release(None,|id|unregister_hotkey(hwnd,id)){
                        let _=reply.send(Err(error));continue;
                    }
                }
                match icon_tx.try_send(IconRequest{enabled,style,reply}){
                    Ok(())=>shared.shell_wake.notify(),
                    Err(mpsc::TrySendError::Full(request)|mpsc::TrySendError::Disconnected(request))=>{
                        let _=request.reply.send(Err(anyhow::anyhow!("notification-area worker unavailable")));
                    }
                }
            }
            }
        }
    }
    let _=context.hotkeys.borrow_mut().release(None,|id|unregister_hotkey(hwnd,id));
    shared.stop.store(true,Ordering::Release);
    shared.shell_wake.notify();
    let _=icon_done.recv_timeout(Duration::from_millis(500));
    Ok(())
}

fn register_hotkey(hwnd:HWND,id:i32,key:NativeShortcut)->Result<()> {
    unsafe{RegisterHotKey(Some(hwnd),id,HOT_KEY_MODIFIERS(key.modifiers)|MOD_NOREPEAT,key.vk)}?;
    Ok(())
}
fn unregister_hotkey(hwnd:HWND,id:i32)->Result<()> {
    unsafe{UnregisterHotKey(Some(hwnd),id)}?;
    Ok(())
}

unsafe extern "system" fn wndproc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let context = CONTEXT.with(|c| c.borrow().clone());
    if let Some(ctx) = context {
        if message == WM_HOTKEY {
            if ctx.shared.active.load(Ordering::Acquire) && !ctx.shared.stop.load(Ordering::Acquire) {
                let raw=lparam.0 as u32;
                let key=NativeShortcut{modifiers:raw&0x0f,vk:raw>>16};
                if let Some(command)=ctx.hotkeys.try_borrow().ok().and_then(|state|state.command(wparam.0 as i32,key)) {
                    let _=ctx.sender.send(command);
                }
            }
            return LRESULT(0);
        }
        if message == WM_TRAY_CALLBACK {
            if !ctx.shared.active.load(Ordering::Acquire) || !ctx.shared.enabled.load(Ordering::Acquire) || ctx.shared.stop.load(Ordering::Acquire) {
                return LRESULT(0);
            }
            match lparam.0 as u32 & 0xffff {
                WM_LBUTTONUP => { if let Err(e) = ctx.relay.open(false) { tracing::warn!(%e, "tray GUI reopen failed"); } }
                WM_MBUTTONUP => send_transport(&ctx, TRAY_PLAY_PAUSE),
                WM_RBUTTONUP => open_menu(hwnd, &ctx),
                _ => {}
            }
            return LRESULT(0);
        } else if ctx.taskbar_created != 0 && message == ctx.taskbar_created {
            ctx.shared.rebuild.store(true,Ordering::Release);
            ctx.shared.shell_wake.notify();
            return LRESULT(0);
        }
    }
    if message == WM_DESTROY { return LRESULT(0); }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn send_transport(ctx:&Context,id:usize) {
    if !ctx.shared.stop.load(Ordering::Acquire) && ctx.shared.active.load(Ordering::Acquire) {
        if let Some(command)=tray_transport_command(id) {
            if ctx.sender.send(command).is_err(){
                tracing::warn!(id,"tray transport could not reach playback thread");
            }
        }
    }
}

fn append(menu: HMENU, id: usize, label: &str) {
    let label = wide(label);
    let _ = unsafe { AppendMenuW(menu, MF_STRING, id, PCWSTR(label.as_ptr())) };
}
fn open_menu(hwnd: HWND, ctx: &Context) {
    if ctx.menu_open.replace(true) { return; }
    struct Reset<'a>(&'a Cell<bool>);
    impl Drop for Reset<'_> { fn drop(&mut self) { self.0.set(false); } }
    let _reset = Reset(&ctx.menu_open);
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else { return; };
    let labels = ctx.shared.labels.lock().unwrap_or_else(|p|p.into_inner()).clone();
    append(menu, TRAY_PLAY_PAUSE, &labels.play); append(menu, TRAY_PREVIOUS, &labels.previous); append(menu, TRAY_NEXT, &labels.next);
    let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()) };
    append(menu, 1004, if ctx.relay.visible() { &labels.hide } else { &labels.show });
    let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()) };
    append(menu, 1006, &labels.settings); append(menu, 1005, &labels.quit);
    let mut point = POINT::default();
    let _ = unsafe { GetCursorPos(&mut point) };
    let _ = unsafe { SetForegroundWindow(hwnd) };
    let chosen = unsafe { TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, point.x, point.y, None, hwnd, None) };
    let _ = unsafe { PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0)) };
    let _ = unsafe { DestroyMenu(menu) };
    if ctx.shared.stop.load(Ordering::Acquire)||!ctx.shared.enabled.load(Ordering::Acquire){return;}
    match chosen.0 as usize {
        id @ (TRAY_PLAY_PAUSE|TRAY_PREVIOUS|TRAY_NEXT) => send_transport(ctx,id),
        1004 | 1006 => { if let Err(error) = ctx.relay.open(chosen.0 as usize == 1006) { tracing::warn!(%error, "tray GUI reopen failed"); } }
        1005 => ctx.relay.quit(),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meliora_test_support::TestDir;
    #[test]
    fn relay_is_scoped_to_exact_local_sibling_and_profile() {
        let a = TestDir::new("lf-tray-a");
        let b = TestDir::new("lf-tray-b");
        let root = a.path().canonicalize().unwrap();
        let gui = root.join("ListenFreeNext.exe");
        std::fs::write(&gui, b"diagnostic fixture, not executable").unwrap();
        assert_eq!(checked_gui(&gui, &root).unwrap(), gui.canonicalize().unwrap());
        assert!(checked_gui(&gui, &b.path().canonicalize().unwrap()).is_err());
        let other = root.join("other.exe");
        std::fs::write(&other, b"diagnostic fixture").unwrap();
        assert!(checked_gui(&other, &root).is_err());
        let core = root.join("listenfree-core.exe");
        assert!(!is_gui_filename(&core));
        assert_eq!(activation_title(a.path()).unwrap(), activation_title(&root).unwrap());
        assert_ne!(activation_title(a.path()).unwrap(), activation_title(b.path()).unwrap());
    }

    #[test]
    fn core_shell_uses_original_localized_labels() {
        let labels = TrayLabels::from_language("zh-CN");
        assert_eq!(labels.name, "ListenFree Next");
        assert_eq!(labels.play, "播放/暂停");
        assert_eq!(labels.previous, "上一首");
        assert_eq!(labels.next, "下一首");
        assert_eq!(labels.show, "显示窗口");
        assert_eq!(labels.hide, "隐藏窗口");
        assert_eq!(labels.settings, "设置…");
        assert_eq!(labels.quit, "退出");
    }
}
