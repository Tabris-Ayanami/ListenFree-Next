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
    collections::VecDeque,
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
    // Cached settings/EQ/spatial so edits made right before or during disconnect
    // are restored immediately after reconnect.
    last_settings: Option<meliora_settings::playback::PlaybackSettings>,
    last_equalizer: Option<meliora_settings::equalizer::EqualizerSettings>,
    last_spatial: Option<meliora_settings::spatial::SpatialAudioSettings>,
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
        Ok(super::CoreTrayRequest {
            profile: self.profile.clone(),
            instance: snapshot.instance,
            enabled,
            style,
            labels: None,
            labels_only: false,
        })
    }
    pub(crate) fn duplicate_reconcile_request(&self,source_ids:Vec<i64>)->Result<super::CoreDuplicateReconcileRequest>{
        let state=self.state.lock_recovered();
        let snapshot=state.snapshot.as_ref().ok_or_else(||anyhow::anyhow!("core snapshot unavailable"))?;
        anyhow::ensure!(snapshot.catalog_profile.is_some()&&snapshot.duplicate_reconcile_supported,"restart the independent core before merging duplicates");
        Ok(super::CoreDuplicateReconcileRequest{profile:self.profile.clone(),instance:snapshot.instance,source_ids})
    }
    pub(crate) fn local_edit_handoff(&self) -> Result<super::CoreLocalEditHandoff> {
        let state = self.state.lock_recovered();
        let snapshot = state
            .snapshot
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("core snapshot unavailable"))?;
        anyhow::ensure!(
            snapshot.local_edit_handoff_supported,
            "restart the independent playback core to edit currently playing tracks"
        );
        Ok(super::CoreLocalEditHandoff {
            profile: self.profile.clone(),
            instance: snapshot.instance,
        })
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
            let previous = self.desired_active.swap(*active, Ordering::AcqRel);
            if previous != *active {
                // Wake the command/subscription threads promptly so focus or
                // desktop-lyrics changes take effect immediately instead of
                // waiting up to 1000ms on subscription.wait(1000).
                if let Some(snapshot) = self.state.lock_recovered().snapshot.clone() {
                    let _ = self.tx.send(CapturedCommand { command, snapshot });
                }
            }
            return true;
        }
        let snapshot = {
            let mut p = self.state.lock_recovered();
            match &command {
                PlaybackCommand::SettingsChanged(settings) => {
                    p.last_settings = Some(settings.clone());
                    p.last_equalizer = None;
                    p.last_spatial = None;
                }
                PlaybackCommand::SetEqualizer(eq) => {
                    p.last_equalizer = Some(eq.clone());
                }
                PlaybackCommand::SetSpatialAudio(spatial) => {
                    p.last_spatial = Some(*spatial);
                }
                _ => {}
            }
            p.snapshot.clone()
        };
        let Some(snapshot) = snapshot else {
            return false;
        };
        if super::local_control::is_noop_for_snapshot(&command, &snapshot) {
            return true;
        }
        self.tx.send(CapturedCommand { command, snapshot }).is_ok()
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

fn is_expected_shutdown(
    stopped: bool,
    quit_instance: Option<[u8; 16]>,
    instance: [u8; 16],
) -> bool {
    stopped || quit_instance == Some(instance)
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum CoalesceKind {
    Equalizer,
    SpatialAudio,
    Volume,
    Seek,
    PositionBroadcast,
}

fn coalesce_kind(command: &PlaybackCommand) -> Option<CoalesceKind> {
    match command {
        PlaybackCommand::SetEqualizer(_) => Some(CoalesceKind::Equalizer),
        PlaybackCommand::SetSpatialAudio(_) => Some(CoalesceKind::SpatialAudio),
        PlaybackCommand::SetVolume(_) => Some(CoalesceKind::Volume),
        PlaybackCommand::Seek(_) => Some(CoalesceKind::Seek),
        PlaybackCommand::SetPositionBroadcastActive(_) => Some(CoalesceKind::PositionBroadcast),
        _ => None,
    }
}

/// Pop the next command, coalescing consecutive queued high-frequency slider
/// updates (`SetEqualizer`, `SetVolume`, `Seek` for the same track) so 60Hz
/// drags never back up dozens of synchronous TCP round-trips.
fn pop_coalesced(queue: &mut VecDeque<CapturedCommand>) -> Option<CapturedCommand> {
    let mut current = queue.pop_front()?;
    let Some(kind) = coalesce_kind(&current.command) else {
        return Some(current);
    };
    while let Some(next) = queue.front() {
        let same_kind = coalesce_kind(&next.command) == Some(kind);
        let same_instance = next.snapshot.instance == current.snapshot.instance;
        let same_seek_target = kind != CoalesceKind::Seek
            || next.snapshot.current_uid == current.snapshot.current_uid;
        if same_kind && same_instance && same_seek_target {
            current = queue.pop_front().expect("checked front");
        } else {
            break;
        }
    }
    Some(current)
}

fn capture_raw_command(
    command: PlaybackCommand,
    state: &Arc<Mutex<Published>>,
    desired_active: &Arc<AtomicBool>,
    last_problem: &mut Option<Instant>,
) -> Option<CapturedCommand> {
    if let PlaybackCommand::SetPositionBroadcastActive(active) = &command {
        desired_active.store(*active, Ordering::Release);
    }
    let snapshot = {
        let mut p = state.lock_recovered();
        match &command {
            PlaybackCommand::SettingsChanged(settings) => {
                p.last_settings = Some(settings.clone());
                p.last_equalizer = None;
                p.last_spatial = None;
            }
            PlaybackCommand::SetEqualizer(eq) => {
                p.last_equalizer = Some(eq.clone());
            }
            PlaybackCommand::SetSpatialAudio(spatial) => {
                p.last_spatial = Some(*spatial);
            }
            _ => {}
        }
        p.snapshot.clone()
    };
    let Some(snapshot) = snapshot else {
        if !matches!(command, PlaybackCommand::SetPositionBroadcastActive(_))
            && state.lock_recovered().quit_instance.is_none()
        {
            command_problem(last_problem);
        }
        return None;
    };
    if super::local_control::is_noop_for_snapshot(&command, &snapshot) {
        return None;
    }
    Some(CapturedCommand { command, snapshot })
}

fn command_loop(
    profile: PathBuf,
    mut client: Option<CoreClient>,
    mut captured: UnboundedReceiver<CapturedCommand>,
    mut raw: UnboundedReceiver<PlaybackCommand>,
    state: Arc<Mutex<Published>>,
    desired_active: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    let mut last_problem = None;
    let mut last_request = Instant::now();
    let mut pending: VecDeque<CapturedCommand> = VecDeque::new();
    while !stop.load(Ordering::Acquire) {
        if pending.is_empty() {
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
            match input {
                Input::Captured(Some(job)) => pending.push_back(job),
                Input::Raw(Some(command)) => {
                    if let Some(job) =
                        capture_raw_command(command, &state, &desired_active, &mut last_problem)
                    {
                        pending.push_back(job);
                    }
                }
                _ => continue,
            }
        }
        while let Ok(job) = captured.try_recv() {
            pending.push_back(job);
        }
        while let Ok(command) = raw.try_recv() {
            if let Some(job) =
                capture_raw_command(command, &state, &desired_active, &mut last_problem)
            {
                pending.push_back(job);
            }
        }
        let Some(job) = pop_coalesced(&mut pending) else {
            continue;
        };
        if super::local_control::is_noop_for_snapshot(&job.command, &job.snapshot) {
            continue;
        }
        let silent_hint = matches!(job.command, PlaybackCommand::SetPositionBroadcastActive(_));
        // Preserve the enqueue-time revision/UID instead of relabeling a
        // stale indexed edit with the newest server revision.
        let (stale_instance, shutting_down) = {
            let p = state.lock_recovered();
            (
                p.snapshot
                    .as_ref()
                    .is_none_or(|s| s.instance != job.snapshot.instance),
                p.quit_instance == Some(job.snapshot.instance),
            )
        };
        if stale_instance {
            if !silent_hint && !shutting_down && !stop.load(Ordering::Acquire) {
                command_problem(&mut last_problem);
            }
            continue;
        }
        let Ok(request) = Request::from_local_command(job.command, &job.snapshot) else {
            if !silent_hint {
                command_problem(&mut last_problem);
            }
            continue;
        };
        // Server expires an idle authenticated command connection after 24s.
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
            let shutting_down = stop.load(Ordering::Acquire)
                || state.lock_recovered().quit_instance == Some(job.snapshot.instance);
            if !silent_hint && !shutting_down {
                command_problem(&mut last_problem);
            }
            continue;
        };
        last_request = Instant::now();
        match active.request(&request) {
            Ok(response) if response.accepted => {}
            Ok(_) => {
                let shutting_down = stop.load(Ordering::Acquire)
                    || state.lock_recovered().quit_instance == Some(job.snapshot.instance);
                if !silent_hint && !shutting_down {
                    command_problem(&mut last_problem);
                }
            }
            Err(_) => {
                client = None;
                // The command may have been committed before the connection
                // broke. Do not replay it on a new connection.
                let shutting_down = stop.load(Ordering::Acquire)
                    || state.lock_recovered().quit_instance == Some(job.snapshot.instance);
                if !silent_hint && !shutting_down {
                    command_problem(&mut last_problem);
                }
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
                        let previous = subscription.snapshot().instance;
                        let expected_shutdown = {
                            let mut p = state.lock_recovered();
                            p.snapshot = None;
                            p.generation = p.generation.wrapping_add(1);
                            is_expected_shutdown(stop.load(Ordering::Acquire), p.quit_instance, previous)
                        };
                        if expected_shutdown {
                            return;
                        }
                        emit_toast(Toast::warning(tr!("LF_CORE_CONNECTION_LOST",
                            "The playback core connection was lost. Playback may continue independently.")));
                        recovery.disconnected(connected.elapsed());
                        let mut failures = 0u32;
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
                                // Re-push cached PlaybackSettings / EqualizerSettings / SpatialAudioSettings
                                // so edits made right before or during disconnect are not lost.
                                let (cached_settings, cached_eq, cached_spatial) = {
                                    let p = state.lock_recovered();
                                    (p.last_settings.clone(), p.last_equalizer.clone(), p.last_spatial)
                                };
                                if let Some(settings) = cached_settings
                                    && let Ok(upd) = subscription.execute(PlaybackCommand::SettingsChanged(settings))
                                    && upd.accepted
                                    && !publish(upd, subscription.snapshot(), &state, &events_tx, &meta_tx)
                                {
                                    return;
                                }
                                if let Some(eq) = cached_eq
                                    && let Ok(upd) = subscription.execute(PlaybackCommand::SetEqualizer(eq))
                                    && upd.accepted
                                    && !publish(upd, subscription.snapshot(), &state, &events_tx, &meta_tx)
                                {
                                    return;
                                }
                                if let Some(spatial) = cached_spatial
                                    && let Ok(upd) = subscription.execute(PlaybackCommand::SetSpatialAudio(spatial))
                                    && upd.accepted
                                    && !publish(upd, subscription.snapshot(), &state, &events_tx, &meta_tx)
                                {
                                    return;
                                }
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
        let desired_active = desired_active.clone();
        thread::Builder::new()
            .name("lf-core-ui-commands".into())
            .spawn(move || {
                command_loop(
                    profile,
                    Some(command_client),
                    captured_rx,
                    raw_rx,
                    state,
                    desired_active,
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

#[cfg(test)]
mod tests {
    use super::*;
    use meliora_settings::{
        equalizer::{EqBandKind, EqBandSettings, EqualizerSettings},
        playback::PlaybackMode,
    };

    fn test_snapshot(instance: u8, current_uid: Option<u64>, authorized: bool) -> Snapshot {
        Snapshot {
            version: super::super::endpoint::ENDPOINT_VERSION,
            process_id: 42,
            instance: [instance; 16],
            cursor: 1,
            queue_revision: 1,
            queue: None,
            queue_position: Some(0),
            current_uid,
            current_path: Some(std::env::temp_dir().join("track.wav")),
            state: PlaybackState::Playing,
            position_ms: 0,
            duration_ms: Some(10_000),
            volume: 0.5,
            mode: PlaybackMode::LoopAll,
            sample_rate: 48_000,
            mixing: false,
            position_broadcast_active: true,
            spectrum_active: false,
            authorized_source_profile: authorized.then_some([9; 32]),
            catalog_profile: Some([1; 32]),
            duplicate_reconcile_supported: true,
            idle_power_owned: false,
            history_owned: false,
            system_media_owned: false,
            tray_owned: false,
            background_hotkeys_supported: false,
            local_edit_handoff_supported: true,
            metadata: None,
            last_error: None,
            failure: None,
        }
    }

    #[test]
    fn command_coalescing_collapses_slider_bursts_and_preserves_barriers() {
        let snap_a = test_snapshot(1, Some(10), false);
        let snap_b = test_snapshot(1, Some(11), false);
        let eq = |gain| EqualizerSettings {
            enabled: true,
            volume_compensation: false,
            bands: vec![EqBandSettings {
                kind: EqBandKind::Bell,
                frequency: 1000.0,
                gain_db: gain,
                q: 1.0,
                enabled: true,
            }],
        };
        let spatial = |width| meliora_settings::spatial::SpatialAudioSettings {
            enabled: true,
            preset: meliora_settings::spatial::SpatialPreset::Custom,
            stereo_width: width,
            ..Default::default()
        };
        let mut queue = VecDeque::from(vec![
            CapturedCommand { command: PlaybackCommand::SetVolume(0.1), snapshot: snap_a.clone() },
            CapturedCommand { command: PlaybackCommand::SetVolume(0.3), snapshot: snap_a.clone() },
            CapturedCommand { command: PlaybackCommand::SetVolume(0.7), snapshot: snap_a.clone() },
            CapturedCommand { command: PlaybackCommand::Pause, snapshot: snap_a.clone() },
            CapturedCommand { command: PlaybackCommand::SetEqualizer(eq(1.0)), snapshot: snap_a.clone() },
            CapturedCommand { command: PlaybackCommand::SetEqualizer(eq(3.5)), snapshot: snap_a.clone() },
            CapturedCommand { command: PlaybackCommand::SetSpatialAudio(spatial(1.2)), snapshot: snap_a.clone() },
            CapturedCommand { command: PlaybackCommand::SetSpatialAudio(spatial(1.6)), snapshot: snap_a.clone() },
            CapturedCommand { command: PlaybackCommand::Seek(1.0), snapshot: snap_a.clone() },
            CapturedCommand { command: PlaybackCommand::Seek(4.5), snapshot: snap_a.clone() },
            CapturedCommand { command: PlaybackCommand::Seek(2.0), snapshot: snap_b.clone() },
            CapturedCommand { command: PlaybackCommand::Next, snapshot: snap_b.clone() },
            CapturedCommand { command: PlaybackCommand::Next, snapshot: snap_b.clone() },
        ]);

        assert_eq!(pop_coalesced(&mut queue).unwrap().command, PlaybackCommand::SetVolume(0.7));
        assert_eq!(pop_coalesced(&mut queue).unwrap().command, PlaybackCommand::Pause);
        assert_eq!(pop_coalesced(&mut queue).unwrap().command, PlaybackCommand::SetEqualizer(eq(3.5)));
        assert_eq!(pop_coalesced(&mut queue).unwrap().command, PlaybackCommand::SetSpatialAudio(spatial(1.6)));
        assert_eq!(pop_coalesced(&mut queue).unwrap().command, PlaybackCommand::Seek(4.5));
        assert_eq!(pop_coalesced(&mut queue).unwrap().command, PlaybackCommand::Seek(2.0));
        assert_eq!(pop_coalesced(&mut queue).unwrap().command, PlaybackCommand::Next);
        assert_eq!(pop_coalesced(&mut queue).unwrap().command, PlaybackCommand::Next);
        assert!(pop_coalesced(&mut queue).is_none());
    }

    #[cfg(feature = "online_sources")]
    #[test]
    fn source_authorization_changed_is_clean_noop_in_library_mode() {
        let library_snap = test_snapshot(1, Some(10), false);
        let auth_snap = test_snapshot(1, Some(10), true);
        assert!(super::super::local_control::is_noop_for_snapshot(
            &PlaybackCommand::SourceAuthorizationChanged,
            &library_snap
        ));
        assert!(!super::super::local_control::is_noop_for_snapshot(
            &PlaybackCommand::SourceAuthorizationChanged,
            &auth_snap
        ));
        let noop_req = Request::from_local_command(
            PlaybackCommand::SourceAuthorizationChanged,
            &library_snap,
        )
        .unwrap();
        assert!(matches!(noop_req.action, super::super::Action::Snapshot));
    }

    #[test]
    fn expected_shutdown_suppresses_disconnect_warning_for_closing_instance_only() {
        let a = [1u8; 16];
        let b = [2u8; 16];
        assert!(is_expected_shutdown(true, None, a));
        assert!(is_expected_shutdown(false, Some(a), a));
        assert!(!is_expected_shutdown(false, None, a));
        assert!(!is_expected_shutdown(false, Some(b), a));
    }
}
