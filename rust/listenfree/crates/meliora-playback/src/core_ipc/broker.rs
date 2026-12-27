//! Actual GUI-side connection for the independently running local core.
//! A long-poll subscription owns the queue mirror; a separate authenticated
//! command connection wakes immediately on user input. The audio core never
//! waits for UI, and the UI never waits for decoder, metadata or IPC I/O.
//!
//! This is opt-in for local integration acceptance. The ordinary in-process
//! route remains unchanged while online authorization/stats/spectrum are
//! moved into the core.
use super::{
    CoreClient, Request, Snapshot,
    client_session::{ClientUpdate, LocalClientSession},
};
use crate::{
    events::{PlaybackCommand, PlaybackEvent},
    queue::QueueItemData,
    thread::PlaybackState,
};
use anyhow::Result;
use cntp_i18n::tr;
use meliora_core::{
    media::{lookup_table::try_open_media, metadata::Metadata, traits::MediaProviderFeatures},
    sync::RecoveredMutex,
    toasts::{Toast, emit_toast},
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

type Queue = Arc<RwLock<Arc<Vec<QueueItemData>>>>;
type Events = UnboundedSender<PlaybackEvent>;

#[derive(Default)]
struct Published {
    snapshot: Option<Snapshot>,
    generation: u64,
    hydrated: bool,
    // Retain identity, never playback state, while disconnected. Quit can
    // still confirm a dead host without sending commands to its successor.
    last_instance: Option<[u8; 16]>,
    quit_instance: Option<[u8; 16]>,
}

struct CapturedCommand {
    command: PlaybackCommand,
    snapshot: Snapshot,
}
struct Hydration {
    path: PathBuf,
    generation: u64,
}

pub(crate) struct RemoteControl {
    tx: UnboundedSender<CapturedCommand>,
    state: Arc<Mutex<Published>>,
    stop: Arc<AtomicBool>,
    desired_active: Arc<AtomicBool>,
    profile: PathBuf,
    idle_power_owned: bool,
    history_owned: bool,
    system_media_owned: bool,
    tray_owned: bool,
    #[cfg_attr(not(windows),allow(dead_code))]
    background_hotkeys_supported:bool,
}
impl Drop for RemoteControl {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
impl RemoteControl {
    pub(crate) fn profile(&self) -> &Path {
        &self.profile
    }
    pub(crate) fn idle_power_owned(&self) -> bool { self.idle_power_owned }
    pub(crate) fn history_owned(&self) -> bool { self.history_owned }
    pub(crate) fn system_media_owned(&self) -> bool {self.system_media_owned}
    pub(crate) fn tray_owned(&self) -> bool {
        // A cached tray capability cannot safely reopen a detached GUI
        // while the core is down or its replacement is still authenticating.
        self.tray_owned && self.state.lock_recovered().snapshot.is_some()
    }
    #[cfg(windows)]
    pub(crate) fn background_hotkeys_supported(&self)->bool{self.background_hotkeys_supported}
    #[cfg(windows)]
    pub(crate) fn background_hotkey_request(&self,action:super::CoreBackgroundHotkeyAction)->Result<super::CoreBackgroundHotkeyRequest>{
        let state=self.state.lock_recovered();
        let snapshot=state.snapshot.as_ref().ok_or_else(||anyhow::anyhow!("core snapshot unavailable"))?;
        anyhow::ensure!(self.background_hotkeys_supported&&snapshot.background_hotkeys_supported,"core hotkey handoff unavailable");
        Ok(super::CoreBackgroundHotkeyRequest{profile:self.profile.clone(),instance:snapshot.instance,action})
    }
    #[cfg(windows)]
    pub(crate) fn tray_request(&self, enabled: bool, style: meliora_settings::interface::TrayIconStyle) -> Result<super::CoreTrayRequest> {
        let state=self.state.lock_recovered();
        let snapshot=state.snapshot.as_ref().ok_or_else(|| anyhow::anyhow!("playback core snapshot unavailable"))?;
        anyhow::ensure!(self.tray_owned, "core tray unavailable");
        Ok(super::CoreTrayRequest { profile:self.profile.clone(), instance:snapshot.instance, enabled, style })
    }
    pub(crate) fn duplicate_reconcile_request(&self,source_ids:Vec<i64>)->Result<super::CoreDuplicateReconcileRequest>{
        let state=self.state.lock_recovered();
        let snapshot=state.snapshot.as_ref().ok_or_else(||anyhow::anyhow!("core snapshot unavailable"))?;
        anyhow::ensure!(snapshot.catalog_profile.is_some()&&snapshot.duplicate_reconcile_supported,"restart the independent core before merging duplicates");
        Ok(super::CoreDuplicateReconcileRequest{profile:self.profile.clone(),instance:snapshot.instance,source_ids})
    }
    pub(crate) fn shutdown_request(&self) -> Result<super::CoreShutdownRequest> {
        let mut state = self.state.lock_recovered();
        let instance = state.last_instance
            .ok_or_else(|| anyhow::anyhow!("playback core instance unavailable"))?;
        state.quit_instance = Some(instance);
        Ok(super::CoreShutdownRequest::new(
            self.profile.clone(), instance, state.snapshot.as_ref().map(|s| s.queue_revision),
        ))
    }
    /// Freeze the visible snapshot at command enqueue, not after a slow
    /// network request or another queue mutation. Never silently retry edits.
    pub(crate) fn submit(&self, command: PlaybackCommand) -> bool {
        if let PlaybackCommand::SetPositionBroadcastActive(active) = &command {
            self.desired_active.store(*active, Ordering::Release);
            return true;
        }
        let snapshot = self.state.lock_recovered().snapshot.clone();
        snapshot.is_some_and(|snapshot| self.tx.send(CapturedCommand { command, snapshot }).is_ok())
    }
}
pub(crate) struct Attached {
    pub control: RemoteControl,
    pub commands: UnboundedSender<PlaybackCommand>,
    pub events: UnboundedReceiver<PlaybackEvent>,
}

fn identity(snapshot: &Snapshot) -> ([u8; 16], Option<u64>, Option<&Path>) {
    (
        snapshot.instance,
        snapshot.current_uid,
        snapshot.current_path.as_deref(),
    )
}

fn publish(
    update: ClientUpdate,
    snapshot: &Snapshot,
    state: &Arc<Mutex<Published>>,
    events: &Events,
    meta: &mpsc::Sender<Hydration>,
) -> bool {
    let mut p = state.lock_recovered();
    let changed = p.snapshot.as_ref().is_none_or(|old| {
        identity(old) != identity(snapshot)
            || (old.state == PlaybackState::Stopped) != (snapshot.state == PlaybackState::Stopped)
    });
    if changed {
        p.generation = p.generation.wrapping_add(1);
        p.hydrated = false;
    }
    p.last_instance = Some(snapshot.instance);
    p.snapshot = Some(snapshot.clone());
    // A hydrated local result includes the original embedded lyrics and tags.
    // Subsequent three-field wire metadata must not overwrite it.
    for event in update.events {
        if !changed && p.hydrated && matches!(event, PlaybackEvent::MetadataUpdate(_)) {
            continue;
        }
        if events.send(event).is_err() {
            return false;
        }
    }
    if changed {
        if let Some(path) = snapshot
            .current_path
            .clone()
            .filter(|path| snapshot.state != PlaybackState::Stopped && super::is_local_path(path))
        {
            let _ = meta.send(Hydration {
                path,
                generation: p.generation,
            });
        } else {
            let _ = events.send(PlaybackEvent::AlbumArtUpdate(None));
        }
    }
    true
}

fn read_local_details(path: &Path) -> Result<(Metadata, Option<Arc<[u8]>>)> {
    anyhow::ensure!(super::is_local_path(path), "not a local media path");
    let mut stream = try_open_media(path, MediaProviderFeatures::PROVIDES_METADATA)?
        .ok_or_else(|| anyhow::anyhow!("no metadata provider"))?;
    stream.start_playback()?;
    let mut metadata = stream.read_metadata()?;
    metadata.fill_from_filename(path);
    let image = stream.read_image().ok().flatten().map(Arc::from);
    stream.stop_playback();
    stream.close();
    Ok((metadata, image))
}

fn hydrate_loop(rx: mpsc::Receiver<Hydration>, state: Arc<Mutex<Published>>, events: Events) {
    while let Ok(mut job) = rx.recv() {
        // Only one metadata read in flight; discard queued old tracks.
        while let Ok(newer) = rx.try_recv() {
            job = newer;
        }
        if state.lock_recovered().generation != job.generation {
            continue;
        }
        let Ok((metadata, image)) = read_local_details(&job.path) else {
            continue;
        };
        let mut p = state.lock_recovered();
        if p.generation != job.generation
            || p.snapshot
                .as_ref()
                .is_none_or(|s| s.current_path.as_ref() != Some(&job.path))
        {
            continue;
        }
        // Same lock spans event emission and track generation changes. Old
        // artwork cannot be posted after a newer SongChanged event.
        p.hydrated = true;
        if events
            .send(PlaybackEvent::MetadataUpdate(Box::new(metadata)))
            .is_err()
        {
            break;
        }
        if events.send(PlaybackEvent::AlbumArtUpdate(image)).is_err() {
            break;
        }
    }
}

fn command_problem(last: &mut Option<Instant>) {
    if last.is_none_or(|v| v.elapsed() >= Duration::from_secs(3)) {
        *last = Some(Instant::now());
        emit_toast(Toast::warning(tr!(
            "LF_CORE_COMMAND_UNAVAILABLE",
            "The independent playback core could not apply that command. Check the connection and try again."
        )));
    }
}

fn command_loop(
    profile: PathBuf,
    mut client: Option<CoreClient>,
    mut captured: UnboundedReceiver<CapturedCommand>,
    mut raw: UnboundedReceiver<PlaybackCommand>,
    state: Arc<Mutex<Published>>,
    stop: Arc<AtomicBool>,
) {
    let mut last_problem = None;
    let mut last_request = Instant::now();
    while !stop.load(Ordering::Acquire) {
        enum Input {
            Captured(Option<CapturedCommand>),
            Raw(Option<PlaybackCommand>),
        }
        if captured.is_closed() && captured.is_empty() && raw.is_closed() && raw.is_empty() {
            break;
        }
        let input = meliora_core::RUNTIME.block_on(async {
            tokio::select! {
                v = captured.recv(), if !captured.is_closed() || !captured.is_empty() => Input::Captured(v),
                v = raw.recv(), if !raw.is_closed() || !raw.is_empty() => Input::Raw(v),
                else => Input::Captured(None),
            }
        });
        let job = match input {
            Input::Captured(Some(job)) => job,
            Input::Raw(Some(command)) => {
                let Some(snapshot) = state.lock_recovered().snapshot.clone() else {
                    command_problem(&mut last_problem);
                    continue;
                };
                CapturedCommand { command, snapshot }
            }
            _ => continue,
        };
        // Preserve the enqueue-time revision/UID instead of relabeling a
        // stale indexed edit with the newest server revision.
        if state
            .lock_recovered()
            .snapshot
            .as_ref()
            .is_none_or(|s| s.instance != job.snapshot.instance)
        {
            command_problem(&mut last_problem);
            continue;
        }
        let Ok(request) = Request::from_local_command(job.command, &job.snapshot) else {
            command_problem(&mut last_problem);
            continue;
        };
        // Server expires an idle authenticated command connection after 20s.
        // Reconnect *before* sending any mutation after idle or a host change,
        // never by replaying a possibly committed command.
        if last_request.elapsed() >= Duration::from_secs(15)
            || client
                .as_ref()
                .is_some_and(|v| v.instance != job.snapshot.instance)
        {
            client = None;
        }
        if client.is_none() {
            client = CoreClient::connect(&profile).ok();
        }
        let Some(active) = &mut client else {
            command_problem(&mut last_problem);
            continue;
        };
        last_request = Instant::now();
        match active.request(&request) {
            Ok(response) if response.accepted => {}
            Ok(_) => command_problem(&mut last_problem),
            Err(_) => {
                client = None;
                // The command may have been committed before the connection
                // broke. Do not replay it on a new connection.
                command_problem(&mut last_problem);
            }
        }
    }
}

pub(crate) fn attach(profile: &Path, queue: Queue) -> Result<Attached> {
    // The explicit opt-in startup fails closed if no verified core is
    // available. Never start another decoder/device as a silent fallback.
    let (mut subscription, initial) = LocalClientSession::connect(profile, queue)?;
    let expected_source_profile = subscription.snapshot().authorized_source_profile;
    if let Some(bound) = expected_source_profile {
        anyhow::ensure!(
            bound == super::source_profile_identity(&meliora_core::paths::data_dir())?,
            "authorized playback core belongs to a different GUI source profile"
        );
    }
    let expected_catalog_profile = subscription.snapshot().catalog_profile;
    if let Some(bound) = expected_catalog_profile {
        anyhow::ensure!(
            bound == super::catalog_profile_identity(&meliora_core::paths::data_dir())?,
            "independent core belongs to a different library profile"
        );
    }
    let command_client = CoreClient::connect(profile)?;
    let state = Arc::new(Mutex::new(Published::default()));
    let stop = Arc::new(AtomicBool::new(false));
    let desired_active = Arc::new(AtomicBool::new(true));
    let (events_tx, events_rx) = unbounded_channel();
    let (meta_tx, meta_rx) = mpsc::channel();
    let (captured_tx, captured_rx) = unbounded_channel();
    let (raw_tx, raw_rx) = unbounded_channel();
    // Create the drop guard before spawning. Partial initialization failure
    // also stops any thread already started.
    let control = RemoteControl {
        tx: captured_tx,
        state: state.clone(),
        stop: stop.clone(),
        desired_active: desired_active.clone(),
        profile: profile.to_owned(),
        idle_power_owned: subscription.snapshot().idle_power_owned,
        history_owned: subscription.snapshot().history_owned,
        system_media_owned: subscription.snapshot().system_media_owned,
        tray_owned: subscription.snapshot().tray_owned,
        background_hotkeys_supported:subscription.snapshot().background_hotkeys_supported,
    };
    let _ = publish(
        initial,
        subscription.snapshot(),
        &state,
        &events_tx,
        &meta_tx,
    );
    {
        let state = state.clone();
        let events = events_tx.clone();
        thread::Builder::new()
            .name("lf-core-ui-metadata".into())
            .spawn(move || hydrate_loop(meta_rx, state, events))?;
    }
    {
        let state = state.clone();
        let stop = stop.clone();
        let profile = profile.to_owned();
        let desired_active = desired_active.clone();
        thread::Builder::new().name("lf-core-ui-subscription".into()).spawn(move || {
            let mut lease = false;
            let mut recovery = super::launch::Recovery::default();
            let mut connected = Instant::now();
            while !stop.load(Ordering::Acquire) {
                let desired = desired_active.load(Ordering::Acquire);
                if desired != lease {
                    if let Ok(update) = subscription.execute(PlaybackCommand::SetPositionBroadcastActive(desired)) {
                        if update.accepted {
                            lease = desired;
                            if !publish(update, subscription.snapshot(), &state, &events_tx, &meta_tx) { return; }
                        }
                    }
                }
                // Long-poll the actual playback event cursor. Idle clients do
                // not issue one round-trip every UI frame.
                match subscription.wait(1000) {
                    Ok(update) if update.accepted => {
                        if !publish(update, subscription.snapshot(), &state, &events_tx, &meta_tx) { break; }
                    },
                    _ => {
                        {
                            let mut p = state.lock_recovered(); p.snapshot = None;
                            p.generation = p.generation.wrapping_add(1);
                        }
                        emit_toast(Toast::warning(tr!("LF_CORE_CONNECTION_LOST",
                            "The playback core connection was lost. Playback may continue independently.")));
                        recovery.disconnected(connected.elapsed());
                        let mut failures = 0u32;
                        let previous = subscription.snapshot().instance;
                        while !stop.load(Ordering::Acquire) {
                            thread::sleep(super::launch::Recovery::delay(failures));
                            if stop.load(Ordering::Acquire) { return; }
                            failures = failures.saturating_add(1);
                            // Only reaper-confirmed child failures may launch.
                            // Never replay a command, restore an old UI queue,
                            // or autoplay. Reconnect always reads a full snapshot.
                            if let Err(error) = recovery.restart(&profile, subscription.snapshot(), || {
                                stop.load(Ordering::Acquire)
                                    || state.lock_recovered().quit_instance == Some(previous)
                            }) {
                                tracing::warn!(%error, "playback core crash recovery failed");
                            }
                            if let Ok(update) = subscription.reconnect(&profile) {
                                lease = false;
                                if subscription.snapshot().authorized_source_profile != expected_source_profile
                                    || subscription.snapshot().catalog_profile != expected_catalog_profile {
                                    // The newly started host belongs to a
                                    // different capability/profile. Do not
                                    // silently change source authorization.
                                    continue;
                                }
                                if !publish(update, subscription.snapshot(), &state, &events_tx, &meta_tx) { return; }
                                connected = Instant::now();
                                break;
                            }
                        }
                    }
                }
            }
        })?;
    }
    {
        let state = state.clone();
        let stop = stop.clone();
        let profile = profile.to_owned();
        thread::Builder::new()
            .name("lf-core-ui-commands".into())
            .spawn(move || {
                command_loop(
                    profile,
                    Some(command_client),
                    captured_rx,
                    raw_rx,
                    state,
                    stop,
                )
            })?;
    }
    Ok(Attached {
        control,
        commands: raw_tx,
        events: events_rx,
    })
}
