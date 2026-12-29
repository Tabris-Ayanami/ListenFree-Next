//! Explicit independent-core startup and reconnect. No installation, startup
//! registration, global services, PATH lookup or in-process audio fallback.
mod recovery;
pub(super) use recovery::Recovery;
use super::{Action, CoreClient, Request, catalog_profile_identity, endpoint, source_profile_identity};
use anyhow::{Context, Result, ensure};
use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreLaunchMode {
    Local,
    Library,
    Authorized,
    InProcess,
}

impl CoreLaunchMode {
    pub fn from_env(value: Option<&std::ffi::OsStr>) -> Result<Self> {
        match value {
            None => Ok(Self::Local),
            Some(value) if value == "local" => Ok(Self::Local),
            Some(value)
                if value.to_str().is_some_and(|text| {
                    matches!(
                        text.to_ascii_lowercase().as_str(),
                        "inprocess" | "off" | "disabled"
                    )
                }) =>
            {
                Ok(Self::InProcess)
            }
            Some(value) if value == "authorized" => {
                ensure!(
                    cfg!(all(windows, feature = "online_sources")),
                    "authorized core requires Windows SourceHost isolation"
                );
                Ok(Self::Authorized)
            }
            _ => anyhow::bail!("invalid LISTENFREE_CORE_MODE; use local, authorized, or inprocess"),
        }
    }

    /// GUI's existing independent local mode uses a read-only bound library.
    /// Standalone CLI diagnostics keep their separate catalog-free endpoint.
    pub fn for_gui(self) -> Self {
        match self {
            Self::Local => Self::Library,
            other => other,
        }
    }

    fn verb(self) -> Result<&'static str> {
        Ok(match self {
            Self::Local => "serve",
            Self::Library => "serve-library",
            Self::Authorized => "serve-authorized",
            Self::InProcess => anyhow::bail!("inprocess mode does not launch an independent core"),
        })
    }
}

#[cfg(windows)]
fn has_trusted_sibling(executable: &Path, filename: &str) -> bool {
    use std::os::windows::fs::MetadataExt;
    let candidate = executable.with_file_name(filename);
    let Ok(meta) = std::fs::symlink_metadata(&candidate) else {
        return false;
    };
    meta.is_file() && !meta.file_type().is_symlink() && meta.file_attributes() & 0x400 == 0
}

#[cfg(windows)]
fn ensure_core_profile_dir(path: &Path) -> Result<PathBuf> {
    use std::os::windows::fs::MetadataExt;
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(
                meta.is_dir()
                    && !meta.file_type().is_symlink()
                    && meta.file_attributes() & 0x400 == 0,
                "portable core profile directory is redirected or not a directory"
            );
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir(path).context("could not create portable core profile directory")?;
        }
        Err(error) => return Err(error.into()),
    }
    path.canonicalize()
        .context("portable core profile is unavailable")
}

/// Resolve the GUI's independent-core target profile and launch mode.
/// - `LISTENFREE_CORE_MODE=inprocess|off|disabled` explicitly opts out to in-process playback.
/// - Explicit `LISTENFREE_CORE_PROFILE` preserves the exact isolated test & tray relaunch contract.
/// - On Windows portable builds with a trusted sibling `listenfree-core.exe`,
///   automatically activates Independent Core using `<portable_root>/core`
///   in `Authorized` mode (when `online_sources` and `listenfree-sourcehost.exe`
///   are present, otherwise `Library`).
pub fn resolve_gui_target(
    explicit_profile: Option<&Path>,
    mode_env: Option<&std::ffi::OsStr>,
    portable_root: Option<&Path>,
    current_exe: &Path,
    data_dir: &Path,
) -> Result<Option<(PathBuf, CoreLaunchMode)>> {
    let explicit_mode = match mode_env {
        None => None,
        Some(value) => Some(CoreLaunchMode::from_env(Some(value))?),
    };
    if explicit_mode == Some(CoreLaunchMode::InProcess) {
        return Ok(None);
    }
    if let Some(profile) = explicit_profile {
        let profile = profile
            .canonicalize()
            .map_err(|_| anyhow::anyhow!("independent core profile is unavailable"))?;
        let gui_data = data_dir.canonicalize()?;
        ensure!(
            profile != gui_data && !profile.starts_with(&gui_data),
            "use a separate independent-core test profile"
        );
        let mode = explicit_mode.unwrap_or(CoreLaunchMode::Local).for_gui();
        return Ok(Some((profile, mode)));
    }
    #[cfg(windows)]
    if let Some(root) = portable_root
        && has_trusted_sibling(current_exe, "listenfree-core.exe")
    {
        let default_mode = if cfg!(feature = "online_sources")
            && has_trusted_sibling(current_exe, "listenfree-sourcehost.exe")
        {
            CoreLaunchMode::Authorized
        } else {
            CoreLaunchMode::Library
        };
        let mode = explicit_mode.unwrap_or(default_mode).for_gui();
        let profile = ensure_core_profile_dir(&root.join("core"))?;
        let gui_data = data_dir.canonicalize()?;
        ensure!(
            profile != gui_data && !profile.starts_with(&gui_data),
            "portable core profile must be separate from GUI data directory"
        );
        return Ok(Some((profile, mode)));
    }
    #[cfg(not(windows))]
    let _ = (portable_root, current_exe, data_dir);
    Ok(None)
}

fn sibling(executable: &Path) -> Result<PathBuf> {
    let core = executable.with_file_name(if cfg!(windows) {
        "listenfree-core.exe"
    } else {
        "listenfree-core"
    });
    let meta =
        std::fs::symlink_metadata(&core).context("sibling playback core executable is missing")?;
    ensure!(
        meta.is_file() && !meta.file_type().is_symlink(),
        "sibling playback core executable is redirected or invalid"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "sibling playback core executable is a reparse point"
        );
    }
    Ok(core)
}

#[cfg(windows)]
fn exclude_parent_stdio() -> Result<()> {
    use std::{io, os::windows::io::AsRawHandle};
    use windows::Win32::Foundation::{
        GetHandleInformation, HANDLE, HANDLE_FLAGS, HANDLE_FLAG_INHERIT, SetHandleInformation,
    };
    // Stdio::null supplies new standard handles but CreateProcess can still
    // inherit the original handles as unrelated objects. A resident host must
    // not keep the launcher's output pipes alive after 'ensure' exits.
    for raw in [
        io::stdin().as_raw_handle(),
        io::stdout().as_raw_handle(),
        io::stderr().as_raw_handle(),
    ] {
        let handle = HANDLE(raw);
        let mut flags = 0;
        // GUI processes can have absent or detached console handles.
        if handle.is_invalid() || unsafe { GetHandleInformation(handle, &mut flags) }.is_err() {
            continue;
        }
        if flags & HANDLE_FLAG_INHERIT.0 != 0 {
            // Only change inheritance in this process. The handle remains open
            // and usable, and Command duplicates explicitly requested stdio.
            unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) }
                .context("could not isolate playback core stdio")?;
        }
    }
    Ok(())
}

fn launch(core: &Path, profile: &Path, mode: CoreLaunchMode) -> Result<Child> {
    let mut command = Command::new(core);
    command
        .arg(mode.verb()?)
        .arg(profile)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        exclude_parent_stdio()?;
        crate::windows_tray_service::set_gui_launch_env(
            &mut command, &std::env::current_exe()?, mode != CoreLaunchMode::Local,
        );
        use std::os::windows::process::CommandExt;
        // Avoid a console window and do not put the audio host in the UI's
        // Ctrl+C group. Exiting the UI does not explicitly terminate it.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }
    command
        .spawn()
        .context("could not start the sibling playback core")
}

/// Verify an existing authenticated server before considering a launch. An
/// authorized server from the existing manual workflow can be reattached in
/// Local mode; the actual GUI broker separately checks its portable binding.
/// An explicit Authorized startup never silently accepts a local-only core.
fn ready(profile: &Path, mode: CoreLaunchMode) -> Result<bool> {
    let Ok(mut client) = CoreClient::connect(profile) else {
        return Ok(false);
    };
    if mode != CoreLaunchMode::Local {
        let root = meliora_core::paths::data_dir();
        let expected = catalog_profile_identity(&root)?;
        let reply = client.request(&Request::snapshot(None))?;
        let snapshot = reply
            .snapshot
            .context("running core did not return a snapshot")?;
        ensure!(
            reply.accepted && snapshot.catalog_profile == Some(expected),
            "running core is not bound to this GUI library; stop the older standalone core first"
        );
        if mode == CoreLaunchMode::Authorized {
            ensure!(
                snapshot.authorized_source_profile == Some(source_profile_identity(&root)?),
                "running playback core is not authorized for this portable profile; stop it before changing core mode"
            );
        }
    }
    Ok(true)
}

fn reap(child: Option<Child>, dir: &Path, mode: CoreLaunchMode, ready: bool) {
    if let Some(mut child) = child {
        // Only reap a child launched by this invocation. We never stop a
        // previously running host or kill a host on UI disconnect.
        let watch = if ready {
            recovery::ChildIdentity::capture(&mut child, dir, mode)
        } else {
            None
        };
        let _ = thread::Builder::new()
            .name("lf-core-child-reaper".into())
            .spawn(move || {
                if let (Some(identity), Ok(status)) = (watch, child.wait()) {
                    identity.exited(status.success());
                }
            });
    }
}

/// Attach to the actual running per-profile core, or start the private sibling
/// once if no core holds the OS host lock. Return only after authenticated
/// readiness. The launch lock serializes two concurrent GUI startups; the
/// authoritative host lock also excludes independently started manual hosts.
pub fn ensure_core_running(profile: &Path, mode: CoreLaunchMode) -> Result<()> {
    ensure!(
        mode != CoreLaunchMode::InProcess,
        "inprocess mode does not launch an independent core"
    );
    ensure!(
        mode != CoreLaunchMode::Authorized || cfg!(all(windows, feature = "online_sources")),
        "authorized core requires Windows SourceHost isolation"
    );
    if ready(profile, mode)? {
        return Ok(());
    }
    let dir = endpoint::state_directory(profile, true)?;
    let deadline = Instant::now() + Duration::from_secs(8);
    // Hold a second private OS lock around the start/check sequence. A stale
    // lock file is harmless. Never delete or replace endpoint/lock files here.
    let _launcher = loop {
        if ready(profile, mode)? {
            return Ok(());
        }
        if let Some(lock) = endpoint::try_profile_lock(&dir, "launch.lock")? {
            break lock;
        }
        ensure!(
            Instant::now() < deadline,
            "another playback core start is still pending"
        );
        thread::sleep(Duration::from_millis(80));
    };
    if ready(profile, mode)? {
        return Ok(());
    }

    let probe = endpoint::try_profile_lock(&dir, "host.lock")?;
    start_under_launch_lock(profile, mode, &dir, deadline, probe)
}

/// Caller holds launch.lock until the child authenticates. Passing the
/// already-held host lock keeps recovery checks adjacent to the spawn.
fn start_under_launch_lock(
    profile: &Path,
    mode: CoreLaunchMode,
    dir: &Path,
    deadline: Instant,
    probe: Option<std::fs::File>,
) -> Result<()> {
    let mut child = None;
    let result = (|| -> Result<()> {
        // Never start a second process if the old host holds its lock but
        // isn't ready (including incompatible or failed authentication).
        // A concurrently starting manual host may win after releasing this
        // probe; the child itself still takes the exclusive host lock.
        if let Some(probe) = probe {
            let core = sibling(&std::env::current_exe()?)?;
            drop(probe);
            child = Some(launch(&core, profile, mode)?);
        }
        loop {
            if ready(profile, mode)? {
                return Ok(());
            }
            if let Some(process) = &mut child
                && let Some(status) = process.try_wait()?
            {
                // If a manual host won the race, wait for its endpoint rather
                // than assuming the losing child failure means no core exists.
                if endpoint::try_profile_lock(dir, "host.lock")?.is_some() {
                    // Recheck readiness after observing the lock, in case the
                    // other launch just completed instead of failing.
                    if ready(profile, mode)? {
                        return Ok(());
                    }
                    anyhow::bail!("sibling playback core exited before authentication ({status})");
                }
            }
            ensure!(
                Instant::now() < deadline,
                "playback core did not authenticate; check for an existing incompatible core or start failure"
            );
            thread::sleep(Duration::from_millis(80));
        }
    })();
    reap(child, dir, mode, result.is_ok());
    result
}

/// Explicit whole-player exit, bound to the exact host observed at the moment
/// of the user's command. A normal UI disconnect, restart or crash never
/// creates this ticket. It may be executed on a background worker only.
#[derive(Debug)]
pub struct CoreShutdownRequest {
    profile: PathBuf,
    instance: [u8; 16],
    known_revision: Option<u64>,
}

impl CoreShutdownRequest {
    pub(super) fn new(profile: PathBuf, instance: [u8; 16], known_revision: Option<u64>) -> Self {
        Self { profile, instance, known_revision }
    }

    pub fn execute(self) -> Result<()> {
        let dir = endpoint::state_directory(&self.profile, false)?;
        // Serialize with recovery. A launch between dropping the host probe
        // and the child acquiring it must never be reported as a clean quit.
        let _launcher = endpoint::try_profile_lock(&dir, "launch.lock")?
            .context("playback core startup in progress; reconnect before exiting")?;
        // No live core is already the desired result. Do not restart it, and
        // do not delete endpoint files or terminate an arbitrary process.
        if endpoint::try_profile_lock(&dir, "host.lock")?.is_some() {
            return Ok(());
        }
        let mut client = match CoreClient::connect(&self.profile) {
            Ok(client) => client,
            Err(error) => {
                if endpoint::try_profile_lock(&dir, "host.lock")?.is_some() {
                    return Ok(());
                }
                return Err(error);
            }
        };
        ensure!(client.instance == self.instance,
            "playback core instance changed; reopen or reconnect before exiting");
        let request = Request {
            action: Action::Shutdown,
            known_revision: self.known_revision,
            expected_instance: Some(self.instance),
            expected_revision: None,
            expected_uid: None,
        };
        let response = client.request(&request);
        // Finish teardown after the core has flushed its queue, position,
        // history and native system leases. Never retry the mutation, even if
        // the reply was lost after the server accepted it.
        drop(client);
        if let Ok(reply) = &response {
            ensure!(reply.accepted, "playback core refused shutdown");
        }
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            if endpoint::try_profile_lock(&dir, "host.lock")?.is_some() {
                return Ok(());
            }
            if let Ok(current) = endpoint::Endpoint::load(&dir) {
                ensure!(current.instance == self.instance,
                    "another playback core started during shutdown");
            }
            if Instant::now() >= deadline {
                response.context("playback core shutdown was not confirmed")?;
                anyhow::bail!("playback core did not finish shutdown");
            }
            thread::sleep(Duration::from_millis(80));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_quit_does_not_confirm_an_incomplete_startup() {
        let profile = meliora_test_support::TestDir::new("lf-quit-during-recovery");
        let dir = endpoint::state_directory(profile.path(), true).unwrap();
        let _launch = endpoint::try_profile_lock(&dir, "launch.lock").unwrap().unwrap();
        let ticket = CoreShutdownRequest::new(profile.path().to_owned(), [1; 16], None);
        assert!(ticket.execute().is_err());
    }

    #[test]
    fn explicit_quit_does_not_send_to_replacement_host() {
        use meliora_test_support::TestDir;
        use std::net::TcpListener;
        let profile = TestDir::new("lf-quit-stale");
        let dir = endpoint::state_directory(profile.path(), true).unwrap();
        let lock = endpoint::acquire_host_lock(&dir).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let ep = endpoint::Endpoint::new(listener.local_addr().unwrap().port());
        ep.publish(&dir).unwrap();
        let mut old = ep.instance;
        old[0] ^= 1;
        let server = thread::spawn(move || {
            let (io, _) = listener.accept().unwrap();
            let mut io = super::super::server_auth(io, &ep).unwrap();
            // Authenticated transport was opened, but no mutation may follow.
            assert!(matches!(io.read::<Request>(), Ok(None) | Err(_)));
            ep.remove_own(&dir);
            drop(lock);
        });
        let ticket = CoreShutdownRequest::new(profile.path().to_owned(), old, None);
        assert!(ticket.execute().is_err());
        server.join().unwrap();
    }

    #[test]
    fn explicit_quit_sends_once_and_waits_for_host_release() {
        use meliora_test_support::TestDir;
        use std::net::TcpListener;
        let profile = TestDir::new("lf-quit-exact");
        let dir = endpoint::state_directory(profile.path(), true).unwrap();
        let lock = endpoint::acquire_host_lock(&dir).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let ep = endpoint::Endpoint::new(listener.local_addr().unwrap().port());
        ep.publish(&dir).unwrap();
        let instance = ep.instance;
        let server = thread::spawn(move || {
            let (io, _) = listener.accept().unwrap();
            let mut io = super::super::server_auth(io, &ep).unwrap();
            let request: Request = io.read().unwrap().unwrap();
            assert!(matches!(request.action, Action::Shutdown));
            assert_eq!(request.expected_instance, Some(instance));
            assert_eq!(request.known_revision, Some(7));
            assert!(request.expected_revision.is_none());
            io.write(&super::super::Response {
                accepted: true, message: None, snapshot: None, spectrum: None, local_edit_release: None,
            }).unwrap();
            // Model the real host's delayed persistence/lease release.
            thread::sleep(Duration::from_millis(200));
            ep.remove_own(&dir);
            drop(lock);
        });
        let started = Instant::now();
        let ticket = CoreShutdownRequest::new(profile.path().to_owned(), instance, Some(7));
        ticket.execute().unwrap();
        assert!(started.elapsed() >= Duration::from_millis(200));
        server.join().unwrap();
        // Already exited: this cannot spawn a host or replay a mutation.
        CoreShutdownRequest::new(profile.path().to_owned(), instance, Some(7)).execute().unwrap();
    }

    #[test]
    fn explicit_quit_with_lost_reply_never_replays() {
        use meliora_test_support::TestDir;
        use std::net::TcpListener;
        let profile = TestDir::new("lf-quit-lost-reply");
        let dir = endpoint::state_directory(profile.path(), true).unwrap();
        let lock = endpoint::acquire_host_lock(&dir).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let ep = endpoint::Endpoint::new(listener.local_addr().unwrap().port());
        ep.publish(&dir).unwrap();
        let instance = ep.instance;
        let server = thread::spawn(move || {
            let (io, _) = listener.accept().unwrap();
            let mut io = super::super::server_auth(io, &ep).unwrap();
            let request: Request = io.read().unwrap().unwrap();
            assert!(matches!(request.action, Action::Shutdown));
            drop(io);
            thread::sleep(Duration::from_millis(100));
            ep.remove_own(&dir);
            drop(lock);
            listener.set_nonblocking(true).unwrap();
            assert!(listener.accept().is_err(), "shutdown was replayed");
        });
        CoreShutdownRequest::new(profile.path().to_owned(), instance, Some(7)).execute().unwrap();
        server.join().unwrap();
    }

    #[test]
    fn explicit_quit_refusal_remains_an_error() {
        use meliora_test_support::TestDir;
        use std::net::TcpListener;
        let profile = TestDir::new("lf-quit-refused");
        let dir = endpoint::state_directory(profile.path(), true).unwrap();
        let _lock = endpoint::acquire_host_lock(&dir).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let ep = endpoint::Endpoint::new(listener.local_addr().unwrap().port());
        ep.publish(&dir).unwrap();
        let instance = ep.instance;
        let server = thread::spawn(move || {
            let (io, _) = listener.accept().unwrap();
            let mut io = super::super::server_auth(io, &ep).unwrap();
            let request: Request = io.read().unwrap().unwrap();
            assert_eq!(request.expected_instance, Some(instance));
            io.write(&super::super::Response {
                accepted: false, message: Some("refused".into()), snapshot: None, spectrum: None, local_edit_release: None,
            }).unwrap();
        });
        assert!(CoreShutdownRequest::new(profile.path().to_owned(), instance, Some(7)).execute().is_err());
        server.join().unwrap();
        assert!(endpoint::try_profile_lock(&dir, "host.lock").unwrap().is_none());
        assert!(endpoint::Endpoint::load(&dir).is_ok());
    }

    #[test]
    fn launch_mode_is_explicit_and_no_unsandboxed_sourcehost() {
        use std::ffi::OsStr;
        assert_eq!(
            CoreLaunchMode::from_env(None).unwrap(),
            CoreLaunchMode::Local
        );
        assert_eq!(
            CoreLaunchMode::from_env(Some(OsStr::new("local"))).unwrap(),
            CoreLaunchMode::Local
        );
        assert_eq!(
            CoreLaunchMode::from_env(Some(OsStr::new("inprocess"))).unwrap(),
            CoreLaunchMode::InProcess
        );
        assert_eq!(
            CoreLaunchMode::from_env(Some(OsStr::new("off"))).unwrap(),
            CoreLaunchMode::InProcess
        );
        assert_eq!(
            CoreLaunchMode::from_env(Some(OsStr::new("disabled"))).unwrap(),
            CoreLaunchMode::InProcess
        );
        assert!(CoreLaunchMode::from_env(Some(OsStr::new("native-dev"))).is_err());
        #[cfg(not(all(windows, feature = "online_sources")))]
        assert!(CoreLaunchMode::from_env(Some(OsStr::new("authorized"))).is_err());
    }

    #[test]
    fn gui_target_resolution_respects_portable_default_explicit_profile_and_opt_out() {
        use meliora_test_support::TestDir;
        use std::ffi::OsStr;
        let root = TestDir::new("lf-core-default-resolve");
        let bundle = root.join("bundle");
        let portable = bundle.join("ListenFreeNextPreview-data");
        let data = portable.join("data");
        let explicit = root.join("isolated-core");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&explicit).unwrap();
        let exe = bundle.join("ListenFreeNext.exe");
        std::fs::write(&exe, b"gui").unwrap();

        // Explicit opt-out always selects in-process playback.
        for opt_out in ["inprocess", "off", "disabled"] {
            assert_eq!(
                resolve_gui_target(None, Some(OsStr::new(opt_out)), Some(&portable), &exe, &data)
                    .unwrap(),
                None
            );
            assert_eq!(
                resolve_gui_target(
                    Some(&explicit),
                    Some(OsStr::new(opt_out)),
                    Some(&portable),
                    &exe,
                    &data
                )
                .unwrap(),
                None
            );
        }

        // Explicit profile without LISTENFREE_CORE_MODE stays Library for GUI.
        let (resolved_profile, resolved_mode) =
            resolve_gui_target(Some(&explicit), None, Some(&portable), &exe, &data)
                .unwrap()
                .unwrap();
        assert_eq!(resolved_profile, explicit.canonicalize().unwrap());
        assert_eq!(resolved_mode, CoreLaunchMode::Library);

        // Profile inside data_dir is rejected.
        let nested = data.join("core-inside-data");
        std::fs::create_dir_all(&nested).unwrap();
        assert!(resolve_gui_target(Some(&nested), None, Some(&portable), &exe, &data).is_err());

        // Without sibling listenfree-core.exe, portable default stays in-process.
        assert_eq!(
            resolve_gui_target(None, None, Some(&portable), &exe, &data).unwrap(),
            None
        );

        #[cfg(windows)]
        {
            std::fs::write(bundle.join("listenfree-core.exe"), b"core").unwrap();
            let (profile, mode) =
                resolve_gui_target(None, None, Some(&portable), &exe, &data)
                    .unwrap()
                    .unwrap();
            assert_eq!(profile, portable.join("core").canonicalize().unwrap());
            assert_eq!(mode, CoreLaunchMode::Library);

            std::fs::write(bundle.join("listenfree-sourcehost.exe"), b"host").unwrap();
            let (profile, mode) =
                resolve_gui_target(None, None, Some(&portable), &exe, &data)
                    .unwrap()
                    .unwrap();
            assert_eq!(profile, portable.join("core").canonicalize().unwrap());
            let expected = if cfg!(feature = "online_sources") {
                CoreLaunchMode::Authorized
            } else {
                CoreLaunchMode::Library
            };
            assert_eq!(mode, expected);

            // Non-portable startup without explicit profile stays in-process.
            assert_eq!(
                resolve_gui_target(None, None, None, &exe, &data).unwrap(),
                None
            );
        }
    }
}
