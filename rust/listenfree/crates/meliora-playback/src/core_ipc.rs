//! Versioned local playback-core transport. The audio engine and authoritative
//! queue live in the host process; no PCM is copied to a client. Reconnecting
//! clients obtain a playback-thread snapshot and optionally wait on event
//! cursors. Indexed mutations are guarded at execution, not at dispatch.
pub(crate) mod broker;
pub mod client_session;
mod catalog;
pub use catalog::catalog_profile_identity;
pub(crate) use catalog::CatalogBinding;
use catalog::CatalogWorker;
mod history;
use history::HistoryWriter;
mod endpoint;
mod launch;
pub use launch::{CoreLaunchMode, CoreShutdownRequest, ensure_core_running, resolve_gui_target};
pub mod local_control;
pub mod mirror;
#[cfg(feature = "online_sources")]
pub mod source_control;
mod spectrum_service;
use crate::{
    core_control::{CoreReply, CoreRequest},
    events::{LocalEditReleaseReply, LocalEditReleaseToken, PlaybackCommand, PlaybackEvent},
    queue::QueueItemData,
    session_storage::{PlaybackSessionData, PlaybackSessionStorageWorker},
    thread::{PlaybackState, PlaybackThread},
};
use anyhow::{Context, Result, bail, ensure};
use endpoint::{ENDPOINT_VERSION, Endpoint};
use hmac::{Hmac, KeyInit, Mac};
use local_control::LocalControl;
use meliora_core::sync::RecoveredMutex;
use meliora_settings::playback::{PlaybackMode, PlaybackSettings};
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::Sha256;
pub use spectrum_service::SpectrumFrame;
use spectrum_service::SpectrumService;
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, RwLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};
use zeroize::Zeroizing;

const HANDSHAKE_MAX: usize = 4096;
const FRAME_MAX: usize = 64 * 1024 * 1024;
const CLIENT_LIMIT: usize = 8;
const MAX_ENTRIES: usize = 100_000;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(18);
const WAIT_MAX_MS: u64 = 5_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrayLabels {
    pub name: String,
    pub play: String,
    pub previous: String,
    pub next: String,
    pub show: String,
    pub hide: String,
    pub settings: String,
    pub quit: String,
}
impl TrayLabels {
    pub fn validate(&self) -> Result<()> {
        for field in [
            &self.name,
            &self.play,
            &self.previous,
            &self.next,
            &self.show,
            &self.hide,
            &self.settings,
            &self.quit,
        ] {
            ensure!(
                !field.is_empty() && field.len() <= 256,
                "invalid core tray label"
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Snapshot,
    Wait { after: u64, timeout_ms: u64 },
    Enqueue { paths: Vec<PathBuf> },
    Replace { paths: Vec<PathBuf>, index: usize },
    Play,
    Pause,
    TogglePlayPause,
    Stop,
    Next,
    Previous,
    Clear,
    Jump { index: usize },
    Remove { index: usize },
    Move { from: usize, to: usize },
    Seek { position_ms: u64 },
    Volume { value: f64 },
    AdjustVolume { delta: f64 },
    Mode { mode: PlaybackMode },
    Local { control: LocalControl },
    /// Reconcile only durable DB redirects in the bound library. Paths are
    /// never supplied on the wire.
    ReconcileDuplicates { source_ids: Vec<i64> },
    /// Release any open decoder, preload, or tail probe holding `path` so the
    /// local tag editor can atomically replace the file.
    ReleaseLocalMediaForEdit { path: PathBuf },
    /// Resume playback of `path` after a local tag edit completes or fails if
    /// the host is still stopped on the same queue entry.
    ResumeLocalMediaAfterEdit {
        path: PathBuf,
        expected_uid: Option<u64>,
        position_ms: u64,
        paused: bool,
    },
    Spectrum { active: bool, after: Option<u64> },
    ConfigureTray { enabled: bool, style: meliora_settings::interface::TrayIconStyle },
    ConfigureTrayLabels { labels: TrayLabels },
    ClaimBackgroundHotkeys { lease:[u8;16], bindings:[String;5] },
    ReleaseBackgroundHotkeys { lease:Option<[u8;16]> },
    Shutdown,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub action: Action,
    #[serde(default)]
    pub known_revision: Option<u64>,
    /// Snapshots and mutations are scoped to a particular host lifetime.
    #[serde(default)]
    pub expected_instance: Option<[u8; 16]>,
    #[serde(default)]
    pub expected_revision: Option<u64>,
    #[serde(default)]
    pub expected_uid: Option<u64>,
}
impl Request {
    pub fn snapshot(known_revision: Option<u64>) -> Self {
        Self {
            action: Action::Snapshot,
            known_revision,
            expected_instance: None,
            expected_revision: None,
            expected_uid: None,
        }
    }
    /// Request the next authoritative state without retransmitting unchanged
    /// queue rows, but only for the same verified host instance.
    pub fn snapshot_since(previous: &Snapshot) -> Self {
        Self {
            action: Action::Snapshot,
            known_revision: Some(previous.queue_revision),
            expected_instance: Some(previous.instance),
            expected_revision: None,
            expected_uid: None,
        }
    }
    pub fn wait_after(previous: &Snapshot, timeout_ms: u64) -> Self {
        Self {
            action: Action::Wait {
                after: previous.cursor,
                timeout_ms,
            },
            ..Self::snapshot_since(previous)
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueueEntry {
    pub uid: u64,
    pub path: PathBuf,
    pub db_id: Option<i64>,
    pub album_id: Option<i64>,
    pub duration_s: Option<i64>,
    #[cfg(feature = "online_sources")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorized: Option<source_control::AuthorizedCoreQueue>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorePlaybackFailure {
    pub cursor: u64,
    pub consecutive: u8,
    pub device: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayMetadata {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub version: u32,
    /// Used only to match a GUI-launched child after authentication. A
    /// legacy host has no PID and cannot opt into automatic crash recovery.
    #[serde(default)]
    pub process_id: u32,
    pub instance: [u8; 16],
    pub cursor: u64,
    pub queue_revision: u64,
    /// When known_revision matches, omission means no queue content changed.
    pub queue: Option<Vec<QueueEntry>>,
    pub queue_position: Option<usize>,
    pub current_uid: Option<u64>,
    pub current_path: Option<PathBuf>,
    pub state: PlaybackState,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub volume: f64,
    pub mode: PlaybackMode,
    pub sample_rate: u32,
    #[serde(default)]
    pub mixing: bool,
    /// Active GUI subscription lease; goes false when the last viewer disconnects.
    #[serde(default)]
    pub position_broadcast_active: bool,
    #[serde(default)]
    pub spectrum_active: bool,
    /// Hash of the explicitly bound portable GUI data profile; no path or credential is sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorized_source_profile: Option<[u8; 32]>,
    /// Read-only GUI catalog capability, independently authenticated from online sources.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_profile: Option<[u8; 32]>,
    /// Additive capability; older hosts must not be used for a confirmed
    /// duplicate merge until restarted, because they cannot reconcile it.
    #[serde(default)]
    pub duplicate_reconcile_supported:bool,
    /// Ownership capabilities, not whether a native request is active.
    #[serde(default)]
    pub idle_power_owned: bool,
    #[serde(default)]
    pub history_owned: bool,
    #[serde(default)]
    pub system_media_owned: bool,
    #[serde(default)]
    pub tray_owned: bool,
    /// Additive v3 capability. Older hosts keep the GUI's hotkeys and hidden UI.
    #[serde(default)]
    pub background_hotkeys_supported: bool,
    /// Additive capability: core supports synchronous local-edit release/resume handoff.
    #[serde(default)]
    pub local_edit_handoff_supported: bool,
    pub metadata: Option<DisplayMetadata>,
    pub last_error: Option<String>,
    #[serde(default)]
    pub failure: Option<CorePlaybackFailure>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub accepted: bool,
    pub message: Option<String>,
    pub snapshot: Option<Snapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spectrum: Option<SpectrumFrame>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_edit_release: Option<LocalEditReleaseToken>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hello {
    version: u32,
    nonce: [u8; 32],
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ServerProof {
    instance: [u8; 16],
    nonce: [u8; 32],
    proof: [u8; 32],
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClientProof {
    proof: [u8; 32],
}
fn mac(
    key: &[u8],
    role: &[u8],
    instance: &[u8; 16],
    client: &[u8; 32],
    server: &[u8; 32],
) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("32-byte key");
    mac.update(b"ListenFreeNext/core-ipc/v1\0");
    mac.update(role);
    mac.update(instance);
    mac.update(client);
    mac.update(server);
    mac
}
fn proof(
    key: &[u8],
    role: &[u8],
    instance: &[u8; 16],
    client: &[u8; 32],
    server: &[u8; 32],
) -> [u8; 32] {
    mac(key, role, instance, client, server)
        .finalize()
        .into_bytes()
        .into()
}
fn write_frame<T: Serialize>(io: &mut TcpStream, data: &T, limit: usize) -> Result<()> {
    let bytes = serde_json::to_vec(data)?;
    ensure!(
        !bytes.is_empty() && bytes.len() <= limit,
        "core message exceeds frame limit"
    );
    io.write_all(&(bytes.len() as u32).to_le_bytes())?;
    io.write_all(&bytes)?;
    io.flush()?;
    Ok(())
}
fn read_frame<T: DeserializeOwned>(io: &mut TcpStream, limit: usize) -> Result<Option<T>> {
    let mut header = [0; 4];
    if io.read(&mut header[..1])? == 0 {
        return Ok(None);
    }
    io.read_exact(&mut header[1..])?;
    let n = u32::from_le_bytes(header) as usize;
    ensure!(n > 0 && n <= limit, "invalid core message length");
    let mut data = vec![0; n];
    io.read_exact(&mut data)?;
    Ok(Some(serde_json::from_slice(&data)?))
}
/// Transport ciphertext is authenticated for every post-handshake frame.
/// Mutual proof alone would permit a local relay to tamper with or inspect
/// commands. Independent direction keys and counters prevent nonce reuse.
struct SecureStream {
    io: TcpStream,
    send: LessSafeKey,
    recv: LessSafeKey,
    tx: u64,
    rx: u64,
}
impl SecureStream {
    fn new(
        io: TcpStream,
        endpoint: &Endpoint,
        client_nonce: &[u8; 32],
        server_nonce: &[u8; 32],
        client: bool,
    ) -> Result<Self> {
        let c2s = Zeroizing::new(proof(
            &endpoint.key[..],
            b"channel c2s",
            &endpoint.instance,
            client_nonce,
            server_nonce,
        ));
        let s2c = Zeroizing::new(proof(
            &endpoint.key[..],
            b"channel s2c",
            &endpoint.instance,
            client_nonce,
            server_nonce,
        ));
        let (send, recv) = if client {
            (&c2s[..], &s2c[..])
        } else {
            (&s2c[..], &c2s[..])
        };
        let key = |bytes: &[u8]| -> Result<LessSafeKey> {
            Ok(LessSafeKey::new(
                UnboundKey::new(&CHACHA20_POLY1305, bytes)
                    .map_err(|_| anyhow::anyhow!("core channel key invalid"))?,
            ))
        };
        Ok(Self {
            io,
            send: key(send)?,
            recv: key(recv)?,
            tx: 0,
            rx: 0,
        })
    }
    fn nonce(seq: u64) -> Nonce {
        let mut bytes = [0u8; 12];
        bytes[4..].copy_from_slice(&seq.to_be_bytes());
        Nonce::assume_unique_for_key(bytes)
    }
    fn write<T: Serialize>(&mut self, data: &T) -> Result<()> {
        let mut bytes = Zeroizing::new(serde_json::to_vec(data)?);
        ensure!(
            !bytes.is_empty() && bytes.len() <= FRAME_MAX,
            "core message exceeds frame limit"
        );
        let seq = self.tx;
        self.tx = self
            .tx
            .checked_add(1)
            .context("core channel counter exhausted")?;
        self.send
            .seal_in_place_append_tag(Self::nonce(seq), Aad::from(seq.to_be_bytes()), &mut *bytes)
            .map_err(|_| anyhow::anyhow!("core channel encryption failed"))?;
        self.io.write_all(&(bytes.len() as u32).to_le_bytes())?;
        self.io.write_all(&bytes)?;
        self.io.flush()?;
        Ok(())
    }
    fn read<T: DeserializeOwned>(&mut self) -> Result<Option<T>> {
        let mut header = [0u8; 4];
        if self.io.read(&mut header[..1])? == 0 {
            return Ok(None);
        }
        self.io.read_exact(&mut header[1..])?;
        let n = u32::from_le_bytes(header) as usize;
        let tag = CHACHA20_POLY1305.tag_len();
        ensure!(
            n > tag && n <= FRAME_MAX + tag,
            "invalid encrypted core frame length"
        );
        let mut bytes = Zeroizing::new(vec![0u8; n]);
        self.io.read_exact(&mut bytes)?;
        let seq = self.rx;
        self.rx = self
            .rx
            .checked_add(1)
            .context("core channel counter exhausted")?;
        let clear = self
            .recv
            .open_in_place(Self::nonce(seq), Aad::from(seq.to_be_bytes()), &mut bytes)
            .map_err(|_| anyhow::anyhow!("core channel authentication failed"))?;
        Ok(Some(serde_json::from_slice(clear)?))
    }
}

fn configure(io: &TcpStream, handshake: bool) -> Result<()> {
    io.set_nodelay(true)?;
    io.set_read_timeout(Some(if handshake {
        Duration::from_secs(3)
    } else {
        Duration::from_secs(24)
    }))?;
    io.set_write_timeout(Some(Duration::from_secs(5)))?;
    Ok(())
}
fn server_auth(mut io: TcpStream, endpoint: &Endpoint) -> Result<SecureStream> {
    configure(&io, true)?;
    let hello: Hello = read_frame(&mut io, HANDSHAKE_MAX)?.context("missing core handshake")?;
    ensure!(
        hello.version == ENDPOINT_VERSION,
        "unsupported core protocol"
    );
    let nonce = rand::random::<[u8; 32]>();
    let server = ServerProof {
        instance: endpoint.instance,
        nonce,
        proof: proof(
            &endpoint.key[..],
            b"server",
            &endpoint.instance,
            &hello.nonce,
            &nonce,
        ),
    };
    write_frame(&mut io, &server, HANDSHAKE_MAX)?;
    let client: ClientProof =
        read_frame(&mut io, HANDSHAKE_MAX)?.context("missing core credential proof")?;
    mac(
        &endpoint.key[..],
        b"client",
        &endpoint.instance,
        &hello.nonce,
        &nonce,
    )
    .verify_slice(&client.proof)
    .map_err(|_| anyhow::anyhow!("core authentication refused"))?;
    configure(&io, false)?;
    SecureStream::new(io, endpoint, &hello.nonce, &nonce, false)
}
fn client_auth(mut io: TcpStream, endpoint: &Endpoint) -> Result<SecureStream> {
    configure(&io, true)?;
    let hello = Hello {
        version: ENDPOINT_VERSION,
        nonce: rand::random(),
    };
    write_frame(&mut io, &hello, HANDSHAKE_MAX)?;
    let server: ServerProof =
        read_frame(&mut io, HANDSHAKE_MAX)?.context("missing core server proof")?;
    ensure!(
        server.instance == endpoint.instance,
        "core instance replaced"
    );
    mac(
        &endpoint.key[..],
        b"server",
        &endpoint.instance,
        &hello.nonce,
        &server.nonce,
    )
    .verify_slice(&server.proof)
    .map_err(|_| anyhow::anyhow!("unverified core endpoint"))?;
    // Never prove the client key to an unverified server.
    write_frame(
        &mut io,
        &ClientProof {
            proof: proof(
                &endpoint.key[..],
                b"client",
                &endpoint.instance,
                &hello.nonce,
                &server.nonce,
            ),
        },
        HANDSHAKE_MAX,
    )?;
    configure(&io, false)?;
    SecureStream::new(io, endpoint, &hello.nonce, &server.nonce, true)
}
pub struct CoreClient {
    io: SecureStream,
    instance: [u8; 16],
}
impl CoreClient {
    pub fn connect(profile: &Path) -> Result<Self> {
        let dir = endpoint::state_directory(profile, false)?;
        let ep = Endpoint::load(&dir)?;
        let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, ep.port);
        let io = TcpStream::connect_timeout(&addr.into(), Duration::from_secs(3))
            .context("playback core is not reachable")?;
        let io = client_auth(io, &ep)?;
        Ok(Self {
            io,
            instance: ep.instance,
        })
    }
    pub fn request(&mut self, request: &Request) -> Result<Response> {
        self.io.write(request)?;
        let answer: Response = self.io.read()?.context("core disconnected")?;
        if let Some(snapshot) = &answer.snapshot {
            ensure!(
                snapshot.version == ENDPOINT_VERSION && snapshot.instance == self.instance,
                "stale or incompatible playback core"
            );
        }
        Ok(answer)
    }
    /// Dedicated EQ viewer connection. Only display curves leave the core.
    pub fn spectrum(&mut self, active: bool, after: Option<u64>) -> Result<Option<SpectrumFrame>> {
        let response = self.request(&Request {
            action: Action::Spectrum { active, after },
            known_revision: None,
            expected_instance: Some(self.instance),
            expected_revision: None,
            expected_uid: None,
        })?;
        ensure!(response.accepted, "core spectrum unavailable");
        ensure!(
            response.spectrum.as_ref().is_none_or(SpectrumFrame::valid),
            "invalid core spectrum frame"
        );
        Ok(response.spectrum)
    }
}

#[derive(Clone)]
pub struct CoreDuplicateReconcileRequest {
    pub(crate) profile:PathBuf,pub(crate) instance:[u8;16],pub(crate) source_ids:Vec<i64>,
}
impl CoreDuplicateReconcileRequest {
    pub fn with_source_ids(mut self,ids:Vec<i64>)->Self{self.source_ids=ids;self}
    pub fn execute(self)->Result<()>{
        let mut client=CoreClient::connect(&self.profile)?;
        ensure!(client.instance==self.instance,"playback core instance changed");
        let response=client.request(&Request{action:Action::ReconcileDuplicates{source_ids:self.source_ids},
            known_revision:None,expected_instance:Some(self.instance),expected_revision:None,expected_uid:None})?;
        ensure!(response.accepted,"duplicate queue reconciliation was not accepted: {}",response.message.unwrap_or_default());
        Ok(())
    }
}

/// Exact-instance synchronous handoff for releasing and resuming a local audio
/// file held by the independent playback core around atomic tag replacement.
#[derive(Clone)]
pub struct CoreLocalEditHandoff {
    pub(crate) profile: PathBuf,
    pub(crate) instance: [u8; 16],
}
impl CoreLocalEditHandoff {
    pub fn release(&self, path: PathBuf) -> Result<LocalEditReleaseToken> {
        let mut client = CoreClient::connect(&self.profile)?;
        ensure!(client.instance == self.instance, "playback core instance changed");
        let response = client.request(&Request {
            action: Action::ReleaseLocalMediaForEdit { path },
            known_revision: None,
            expected_instance: Some(self.instance),
            expected_revision: None,
            expected_uid: None,
        })?;
        ensure!(
            response.accepted,
            "local media edit release was not accepted: {}",
            response.message.unwrap_or_default()
        );
        response
            .local_edit_release
            .context("core did not return a local media edit release token")
    }

    pub fn resume(
        &self,
        path: PathBuf,
        expected_uid: Option<u64>,
        position_ms: u64,
        paused: bool,
    ) -> Result<()> {
        let mut client = CoreClient::connect(&self.profile)?;
        ensure!(client.instance == self.instance, "playback core instance changed");
        let response = client.request(&Request {
            action: Action::ResumeLocalMediaAfterEdit {
                path,
                expected_uid,
                position_ms,
                paused,
            },
            known_revision: None,
            expected_instance: Some(self.instance),
            expected_revision: None,
            expected_uid: None,
        })?;
        ensure!(
            response.accepted,
            "local media edit resume was not accepted: {}",
            response.message.unwrap_or_default()
        );
        Ok(())
    }
}

/// Authenticated, exact-instance tray preference; executed off the GPUI
/// thread and never routed through the audio thread or queue revision gate.
#[cfg(windows)]
pub struct CoreTrayRequest {
    pub(crate) profile: PathBuf,
    pub(crate) instance: [u8; 16],
    pub(crate) enabled: bool,
    pub(crate) style: meliora_settings::interface::TrayIconStyle,
    pub(crate) labels: Option<TrayLabels>,
    pub(crate) labels_only: bool,
}
#[cfg(windows)]
impl CoreTrayRequest {
    pub fn with_labels(mut self, labels: TrayLabels) -> Self {
        self.labels = Some(labels);
        self
    }
    pub fn with_language(mut self, language: &str) -> Self {
        self.labels = Some(TrayLabels::from_language(language));
        self
    }
    pub fn labels_only(mut self) -> Self {
        self.labels_only = true;
        self
    }
    pub fn execute(self) -> Result<()> {
        let mut client=CoreClient::connect(&self.profile)?;
        ensure!(client.instance==self.instance, "playback core instance changed");
        if !self.labels_only {
            let reply=client.request(&Request { action: Action::ConfigureTray { enabled: self.enabled, style: self.style },
                known_revision: None, expected_instance: Some(self.instance), expected_revision: None, expected_uid: None })?;
            ensure!(reply.accepted, "notification area preference was not accepted: {}", reply.message.unwrap_or_default());
        }
        if let Some(labels) = self.labels {
            let reply = client.request(&Request {
                action: Action::ConfigureTrayLabels { labels },
                known_revision: None,
                expected_instance: Some(self.instance),
                expected_revision: None,
                expected_uid: None,
            });
            if self.labels_only {
                let reply = reply?;
                ensure!(reply.accepted, "notification area labels were not accepted: {}", reply.message.unwrap_or_default());
            } else if let Err(error) = reply {
                tracing::debug!(%error, "live tray label update not supported by running core");
            } else if let Ok(reply) = reply && !reply.accepted {
                tracing::debug!(message = ?reply.message, "live tray label update skipped by running core");
            }
        }
        Ok(())
    }
}

/// Exact-instance handoff, independent of queue or position state.
#[cfg(windows)]
#[derive(Clone,Debug)]
pub enum CoreBackgroundHotkeyAction {
    Claim { lease:[u8;16],bindings:[String;5] },
    Release { lease:Option<[u8;16]> },
}
#[cfg(windows)]
#[derive(Clone)]
pub struct CoreBackgroundHotkeyRequest {
    pub(crate) profile: PathBuf,
    pub(crate) instance:[u8;16],
    pub(crate) action:CoreBackgroundHotkeyAction,
}
#[cfg(windows)]
impl CoreBackgroundHotkeyRequest {
    pub fn instance(&self)->[u8;16]{self.instance}
    pub fn execute(self)->Result<()> {
        let mut client=CoreClient::connect(&self.profile)?;
        ensure!(client.instance==self.instance,"playback core instance changed");
        let action=match self.action {
            CoreBackgroundHotkeyAction::Claim{lease,bindings}=>Action::ClaimBackgroundHotkeys{lease,bindings},
            CoreBackgroundHotkeyAction::Release{lease}=>Action::ReleaseBackgroundHotkeys{lease},
        };
        let reply=client.request(&Request{action,known_revision:None,expected_instance:Some(self.instance),
            expected_revision:None,expected_uid:None})?;
        ensure!(reply.accepted,"background hotkey handoff not accepted: {}",reply.message.unwrap_or_default());
        Ok(())
    }
}

#[derive(Default)]
struct EventState {
    cursor: u64,
    sample_rate: u32,
    current_path: Option<PathBuf>,
    metadata: Option<DisplayMetadata>,
    last_error: Option<String>,
    failure: Option<CorePlaybackFailure>,
}
struct Host {
    sender: tokio::sync::mpsc::UnboundedSender<PlaybackCommand>,
    sequence: Arc<(Mutex<EventState>, Condvar)>,
    gate: Mutex<()>,
    running: AtomicBool,
    active_viewers: AtomicUsize,
    spectrum: SpectrumService,
    authorized_source_profile: Option<[u8; 32]>,
    catalog_profile: Option<[u8; 32]>,
    catalog_binding:Option<CatalogBinding>,
    idle_power_owned: bool,
    history_owned: bool,
    system_media_owned: bool,
    tray_owned: bool,
    background_hotkeys_supported: bool,
    #[cfg(windows)]
    background_hotkey_settings: Option<PathBuf>,
    #[cfg(windows)]
    tray_control: Option<crate::windows_tray_service::TrayEvents>,
    endpoint: Endpoint,
    state_dir: PathBuf,
    address: SocketAddrV4,
}
impl Host {
    fn reply(
        &self,
        expected_revision: Option<u64>,
        expected_uid: Option<u64>,
        action: Option<PlaybackCommand>,
    ) -> Result<CoreReply> {
        let (request, rx) = CoreRequest::new(expected_revision, expected_uid, action);
        self.sender
            .send(PlaybackCommand::CoreRequest(request))
            .map_err(|_| anyhow::anyhow!("core playback thread unavailable"))?;
        rx.recv_timeout(REQUEST_TIMEOUT)
            .context("core playback request timed out")
    }
    fn snapshot(&self, known: Option<u64>, reply: CoreReply) -> Snapshot {
        let events = self.sequence.0.lock_recovered();
        // Keep metadata tagged to the same actual song; late updates cannot
        // be projected onto a new selection.
        let metadata = if events.current_path == reply.current_path {
            events.metadata.clone()
        } else {
            None
        };
        let (cursor, sample_rate, last_error, failure) = (
            events.cursor,
            events.sample_rate,
            events.last_error.clone(),
            events.failure.clone(),
        );
        drop(events);
        let queue = (known != Some(reply.queue_revision)).then(|| {
            reply
                .queue
                .iter()
                .map(|row| QueueEntry {
                    uid: row.uid(),
                    path: row.get_path().clone(),
                    db_id: row.get_db_id(),
                    album_id: row.get_db_album_id(),
                    duration_s: row.known_duration(),
                    #[cfg(feature = "online_sources")]
                    authorized: source_control::AuthorizedCoreQueue::from_item(row)
                        .ok()
                        .flatten(),
                })
                .collect()
        });
        Snapshot {
            version: ENDPOINT_VERSION,
            process_id: std::process::id(),
            instance: self.endpoint.instance,
            cursor,
            queue_revision: reply.queue_revision,
            queue,
            queue_position: reply.position,
            current_uid: reply.current_uid,
            current_path: reply.current_path,
            state: reply.playback_state,
            position_ms: reply.position_ms,
            duration_ms: reply.duration_ms,
            volume: reply.volume,
            mode: reply.mode,
            mixing: reply.mixing,
            sample_rate,
            position_broadcast_active: self.active_viewers.load(Ordering::Acquire) > 0,
            spectrum_active: self.spectrum.active(),
            authorized_source_profile: self.authorized_source_profile,
            catalog_profile: self.catalog_profile,
            duplicate_reconcile_supported:self.catalog_binding.is_some(),
            idle_power_owned: self.idle_power_owned,
            history_owned: self.history_owned,
            system_media_owned: self.system_media_owned,
            tray_owned: self.tray_owned,
            background_hotkeys_supported:self.background_hotkeys_supported,
            local_edit_handoff_supported: true,
            metadata,
            last_error,
            failure,
        }
    }
    fn request(
        &self,
        request: Request,
        viewer: &mut bool,
        spectrum_viewer: &mut bool,
    ) -> Result<Response> {
        let same_instance = request.expected_instance == Some(self.endpoint.instance);
        // Spectrum computation has its own lock and never holds the command
        // gate or touches the playback thread. No reads of raw PCM over IPC.
        if let Action::Spectrum { active, after } = &request.action {
            ensure!(
                same_instance
                    && self.running.load(Ordering::Acquire)
                    && request.expected_revision.is_none()
                    && request.expected_uid.is_none(),
                "invalid core spectrum subscription"
            );
            let rate = self.sequence.0.lock_recovered().sample_rate;
            let spectrum = self.spectrum.query(spectrum_viewer, *active, *after, rate);
            return Ok(Response {
                accepted: true,
                message: None,
                snapshot: None,
                spectrum,
                local_edit_release: None,
            });
        }
        if let Action::ConfigureTray { enabled, style } = &request.action {
            ensure!(same_instance && self.running.load(Ordering::Acquire)
                && request.expected_revision.is_none() && request.expected_uid.is_none(),
                "invalid core tray request");
            #[cfg(windows)]
            {
                let tray = self.tray_control.as_ref().context("core tray unavailable")?;
                tray.configure(*enabled,*style)?;
                return Ok(Response { accepted: true, message: None, snapshot: None, spectrum: None, local_edit_release: None });
            }
            #[cfg(not(windows))]
            { let _ = (enabled, style); bail!("native core tray only supported on Windows"); }
        }
        if let Action::ConfigureTrayLabels { labels } = &request.action {
            ensure!(same_instance && self.running.load(Ordering::Acquire)
                && request.expected_revision.is_none() && request.expected_uid.is_none(),
                "invalid core tray labels request");
            labels.validate()?;
            #[cfg(windows)]
            {
                let tray = self.tray_control.as_ref().context("core tray unavailable")?;
                tray.update_labels(labels.clone())?;
                return Ok(Response { accepted: true, message: None, snapshot: None, spectrum: None, local_edit_release: None });
            }
            #[cfg(not(windows))]
            { let _ = labels; bail!("native core tray only supported on Windows"); }
        }
        if matches!(&request.action,Action::ClaimBackgroundHotkeys{..}|Action::ReleaseBackgroundHotkeys{..}) {
            ensure!(same_instance && self.running.load(Ordering::Acquire)
                && request.expected_revision.is_none() && request.expected_uid.is_none(),
                "invalid background hotkey request");
            #[cfg(windows)]
            {
                let tray=self.tray_control.as_ref().context("core tray unavailable")?;
                match &request.action {
                    Action::ClaimBackgroundHotkeys{lease,bindings}=>{
                        ensure!(self.background_hotkeys_supported,"core hotkey handoff unavailable");
                        let path=self.background_hotkey_settings.as_ref().context("bound settings unavailable")?;
                        let keys=read_approved_global_hotkeys(path,bindings)?;
                        tray.claim_hotkeys(*lease,keys)?;
                    }
                    Action::ReleaseBackgroundHotkeys{lease}=>tray.release_hotkeys(*lease)?,
                    _=>unreachable!(),
                }
                return Ok(Response{accepted:true,message:None,snapshot:None,spectrum:None,local_edit_release:None});
            }
            #[cfg(not(windows))]
            bail!("native background shortcuts only supported on Windows");
        }
        let known = if same_instance {
            request.known_revision
        } else {
            None
        };
        if let Action::Wait { after, timeout_ms } = &request.action
            && same_instance
        {
            let events = self.sequence.0.lock_recovered();
            if events.cursor == *after && self.running.load(Ordering::Acquire) {
                drop(
                    self.sequence
                        .1
                        .wait_timeout_while(
                            events,
                            Duration::from_millis((*timeout_ms).min(WAIT_MAX_MS)),
                            |v| v.cursor == *after && self.running.load(Ordering::Acquire),
                        )
                        .unwrap_or_else(|e| e.into_inner()),
                );
            }
        }
        let _gate = self.gate.lock_recovered();
        ensure!(
            self.running.load(Ordering::Acquire),
            "playback core is shutting down"
        );
        let needs_rev = matches!(
            &request.action,
            Action::Replace { .. }
                | Action::Clear
                | Action::Jump { .. }
                | Action::Remove { .. }
                | Action::Move { .. }
        ) || matches!(&request.action, Action::Local { control } if control.requires_revision());
        let seeks = matches!(&request.action, Action::Seek { .. });
        let local_control = matches!(
            &request.action,
            Action::Local { .. }
                | Action::ReconcileDuplicates { .. }
                | Action::ReleaseLocalMediaForEdit { .. }
                | Action::ResumeLocalMediaAfterEdit { .. }
        );
        let stale_explicit = request.expected_instance.is_some()
            && !same_instance
            && !matches!(&request.action, Action::Snapshot | Action::Wait { .. });
        if (needs_rev
            || seeks
            || local_control
            || stale_explicit
            || request.expected_revision.is_some()
            || request.expected_uid.is_some())
            && !same_instance
        {
            return Ok(Response {
                accepted: false,
                message: Some("host instance changed or missing; refresh snapshot".into()),
                snapshot: Some(self.snapshot(None, self.reply(None, None, None)?)),
                spectrum: None,
                local_edit_release: None,
            });
        }
        if needs_rev && request.expected_revision.is_none() {
            return Ok(Response {
                accepted: false,
                message: Some("queue revision required".into()),
                snapshot: Some(self.snapshot(known, self.reply(None, None, None)?)),
                spectrum: None,
                local_edit_release: None,
            });
        }
        if seeks && request.expected_uid.is_none() {
            return Ok(Response {
                accepted: false,
                message: Some("current queue item identity required".into()),
                snapshot: Some(self.snapshot(known, self.reply(None, None, None)?)),
                spectrum: None,
                local_edit_release: None,
            });
        }
        let shutdown = matches!(&request.action, Action::Shutdown);
        let wake_waiters = matches!(
            &request.action,
            Action::Local {
                control: LocalControl::PositionBroadcast { .. }
            }
        );
        let mut release_rx = None;
        let command = match request.action {
            Action::Snapshot | Action::Wait { .. } => None,
            Action::Enqueue { paths } => Some(PlaybackCommand::QueueList(local_queue(paths)?)),
            Action::Replace { paths, index } => {
                let items = local_queue(paths)?;
                ensure!(index < items.len(), "invalid replacement queue index");
                Some(PlaybackCommand::ReplaceQueueWithIndex(items, index))
            }
            Action::Play => Some(PlaybackCommand::Play),
            Action::Pause => Some(PlaybackCommand::Pause),
            Action::TogglePlayPause => Some(PlaybackCommand::TogglePlayPause),
            Action::Stop => {
                #[cfg(any(windows, target_os = "linux"))]
                {
                    Some(PlaybackCommand::Stop)
                }
                #[cfg(not(any(windows, target_os = "linux")))]
                {
                    Some(PlaybackCommand::Pause)
                }
            }
            Action::Next => Some(PlaybackCommand::Next),
            Action::Previous => Some(PlaybackCommand::Previous),
            Action::Clear => Some(PlaybackCommand::ClearQueue),
            Action::Jump { index } => Some(PlaybackCommand::Jump(index)),
            Action::Remove { index } => Some(PlaybackCommand::RemoveItem(index)),
            Action::Move { from, to } => Some(PlaybackCommand::MoveItem { from, to }),
            Action::Seek { position_ms } => {
                Some(PlaybackCommand::Seek(position_ms as f64 / 1000.0))
            }
            Action::Volume { value } => {
                ensure!(
                    value.is_finite() && (0.0..=1.0).contains(&value),
                    "invalid playback volume"
                );
                Some(PlaybackCommand::SetVolume(value))
            }
            Action::AdjustVolume { delta } => {
                ensure!(delta.is_finite() && (-1.0..=1.0).contains(&delta), "invalid volume adjustment");
                Some(PlaybackCommand::AdjustVolume(delta))
            }
            Action::Mode { mode } => {
                ensure!(
                    mode != PlaybackMode::Endless || self.catalog_profile.is_some(),
                    "endless mode requires core-owned catalog service"
                );
                Some(PlaybackCommand::SetPlaybackMode(mode))
            }
            Action::Local {
                control: LocalControl::PositionBroadcast { active },
            } => {
                // This is a connection lease, not a persistent core setting.
                // _gate serializes aggregate changes with connection teardown.
                ensure!(
                    request.expected_revision.is_none() && request.expected_uid.is_none(),
                    "position subscription cannot be scoped to a queue item"
                );
                if active != *viewer {
                    if active {
                        self.active_viewers.fetch_add(1, Ordering::AcqRel);
                    } else {
                        self.active_viewers.fetch_sub(1, Ordering::AcqRel);
                    }
                    *viewer = active;
                }
                Some(PlaybackCommand::SetPositionBroadcastActive(
                    self.active_viewers.load(Ordering::Acquire) > 0,
                ))
            }
            Action::ReconcileDuplicates{source_ids}=>{
                ensure!(!source_ids.is_empty()&&source_ids.len()<=MAX_ENTRIES&&source_ids.iter().all(|id|*id>0),"invalid duplicate identity set");
                let binding=self.catalog_binding.as_ref().context("duplicate reconciliation requires a bound GUI catalog")?;
                let filter=meliora_core::duplicate_identity::RedirectFilter::from_ids(source_ids);
                let redirects=meliora_core::RUNTIME.block_on(binding.duplicate_redirects(filter.clone()))?;
                ensure!(redirects.len()==filter.ids.len(),"missing exact duplicate redirect or keeper unavailable");
                Some(PlaybackCommand::ReconcileLocalDuplicates(redirects))
            }
            Action::ReleaseLocalMediaForEdit { path } => {
                ensure!(
                    is_local_path(&path),
                    "local edit handoff requires an absolute local audio path"
                );
                let (tx, rx) = LocalEditReleaseReply::channel();
                release_rx = Some(rx);
                Some(PlaybackCommand::ReleaseLocalMediaForEdit { path, reply: tx })
            }
            Action::ResumeLocalMediaAfterEdit {
                path,
                expected_uid,
                position_ms,
                paused,
            } => {
                ensure!(
                    is_local_path(&path),
                    "local edit handoff requires an absolute local audio path"
                );
                Some(PlaybackCommand::ResumeLocalMediaAfterEdit {
                    path,
                    expected_uid,
                    position_ms,
                    paused,
                })
            }
            Action::Local { control } => {
                ensure!(!matches!(&control, LocalControl::ToggleEndless) || self.catalog_profile.is_some(),
                    "endless mode requires core-owned catalog service");
                Some(control.resolve(self.authorized_source_profile.is_some())?)
            }

            Action::Spectrum { .. } | Action::ConfigureTray { .. } | Action::ConfigureTrayLabels { .. } |
            Action::ClaimBackgroundHotkeys { .. } | Action::ReleaseBackgroundHotkeys { .. } =>
                unreachable!("shell/spectrum handled before command gate"),
            Action::Shutdown => Some(PlaybackCommand::Pause),
        };
        let reply = self.reply(request.expected_revision, request.expected_uid, command)?;
        let local_edit_release = release_rx.and_then(|rx| rx.try_recv().ok());
        let accepted = reply.accepted;
        if wake_waiters && accepted {
            let mut events = self.sequence.0.lock_recovered();
            events.cursor = events.cursor.wrapping_add(1);
            self.sequence.1.notify_all();
        }
        let response = Response {
            accepted,
            message: (!accepted).then(|| {
                "stale queue revision, track identity or invalid command; refresh snapshot".into()
            }),
            snapshot: Some(self.snapshot(known, reply)),
            spectrum: None,
            local_edit_release,
        };
        if shutdown && accepted {
            // Retire the crash-recovery rendezvous before acknowledging
            // Quit, even if a later history or session flush fails. The
            // host still owns host.lock until teardown has completed.
            self.endpoint.remove_own(&self.state_dir);
            self.running.store(false, Ordering::Release);
            self.sequence.1.notify_all();
        }
        Ok(response)
    }
    fn release_viewer(&self, viewer: bool) {
        if !viewer {
            return;
        }
        let _gate = self.gate.lock_recovered();
        self.active_viewers.fetch_sub(1, Ordering::AcqRel);
        if self.running.load(Ordering::Acquire) {
            let _ = self
                .sender
                .send(PlaybackCommand::SetPositionBroadcastActive(
                    self.active_viewers.load(Ordering::Acquire) > 0,
                ));
        }
    }
}
fn local_queue(paths: Vec<PathBuf>) -> Result<Vec<QueueItemData>> {
    ensure!(
        !paths.is_empty() && paths.len() <= MAX_ENTRIES,
        "invalid local queue length"
    );
    paths
        .into_iter()
        .map(|path| {
            ensure!(
                is_local_path(&path) && path.is_file(),
                "local core requires an existing local audio file"
            );
            Ok(QueueItemData::new(path, None, None))
        })
        .collect()
}
pub(crate) fn is_local_path(path: &Path) -> bool {
    if !path.is_absolute() || path.to_str().is_none() || meliora_core::media::is_http_path(path) {
        return false;
    }
    #[cfg(feature = "online_sources")]
    if meliora_core::online_sources::is_reserved_queue_path(path) {
        return false;
    }
    true
}
fn connection(io: TcpStream, host: Arc<Host>) {
    if !io.peer_addr().is_ok_and(|addr| addr.ip().is_loopback()) {
        return;
    }
    let Ok(mut io) = server_auth(io, &host.endpoint) else {
        return;
    };
    let mut viewer = false;
    let mut spectrum_viewer = false;
    while host.running.load(Ordering::Acquire) {
        let request = match io.read() {
            Ok(Some(request)) => request,
            _ => break,
        };
        let reply = host
            .request(request, &mut viewer, &mut spectrum_viewer)
            .unwrap_or_else(|e| Response {
                accepted: false,
                message: Some(format!("{e:#}")),
                snapshot: None,
                spectrum: None,
                local_edit_release: None,
            });
        if io.write(&reply).is_err() {
            break;
        }
    }
    host.spectrum.release(&mut spectrum_viewer);
    host.release_viewer(viewer);
    if !host.running.load(Ordering::Acquire) {
        let _ = TcpStream::connect(host.address);
    }
}

fn state_file(path: &Path, max: u64) -> Result<Option<fs::File>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        !meta.file_type().is_symlink() && meta.is_file() && meta.len() <= max,
        "invalid private core state file"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "redirected private core state file"
        );
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    Ok(Some(options.open(path)?))
}
#[cfg(any(windows,test))]
fn read_approved_global_hotkeys(path:&Path,expected:&[String;5])->Result<[Option<meliora_settings::shortcuts::NativeShortcut>;5]> {
    use meliora_settings::shortcuts::{ShortcutAction,validated_global_group,native_windows_shortcut};
    fn default_tray_enabled()->bool { true }
    fn default_global_shortcuts()->[String;5] {
        ShortcutAction::GLOBAL_ACTIONS.map(|action|action.default_binding().to_string())
    }
    #[derive(Deserialize)]
    struct Document {
        #[serde(default)]
        interface:Approval,
    }
    #[derive(Deserialize)]
    struct Approval {
        #[serde(default)]
        global_shortcuts_enabled:bool,
        #[serde(default="default_global_shortcuts")]
        global_shortcuts:[String;5],
        #[serde(default="default_tray_enabled")]
        tray_enabled:bool,
        #[serde(default)]
        desktop_lyrics:bool,
    }
    impl Default for Approval {
        fn default()->Self {
            Self {
                global_shortcuts_enabled:false,
                global_shortcuts:default_global_shortcuts(),
                tray_enabled:default_tray_enabled(),
                desktop_lyrics:false,
            }
        }
    }
    ensure!(expected.iter().all(|s|s.len()<=128),"invalid requested shortcuts");
    const MAX:u64=2*1024*1024;
    let file=state_file(path,MAX)?.context("shortcut approval settings missing")?;
    let mut raw=Vec::new();file.take(MAX+1).read_to_end(&mut raw)?;
    ensure!(raw.len() as u64<=MAX,"shortcut approval settings too large");
    let approval:Document=serde_json::from_slice(&raw).context("shortcut approval settings invalid")?;
    let approval=approval.interface;
    ensure!(approval.global_shortcuts_enabled&&approval.tray_enabled&&!approval.desktop_lyrics,
        "background shortcuts are not currently enabled for interface unload");
    ensure!(approval.global_shortcuts.iter().all(|s|s.len()<=128),"invalid stored shortcuts");
    let saved=validated_global_group(&approval.global_shortcuts).map_err(|_|anyhow::anyhow!("invalid stored shortcut group"))?;
    let requested=validated_global_group(expected).map_err(|_|anyhow::anyhow!("invalid requested shortcut group"))?;
    ensure!(saved==requested,"stored shortcut approval changed");
    Ok(saved.map(|key|key.map(native_windows_shortcut)))
}

fn load_session(path: &Path, allow_authorized: bool) -> Result<PlaybackSessionData> {
    let Some(file) = state_file(path, FRAME_MAX as u64)? else {
        return Ok(PlaybackSessionData::default());
    };
    let session: PlaybackSessionData =
        serde_json::from_reader(std::io::BufReader::new(file.take(FRAME_MAX as u64 + 1)))
            .context("core session is invalid; preserved without overwriting")?;
    ensure!(
        session
            .queue
            .iter()
            .chain(session.original_queue.iter())
            .all(|row| {
                #[cfg(feature = "online_sources")]
                if row.online_identity().is_some() {
                    return allow_authorized
                        && source_control::AuthorizedCoreQueue::from_item(row)
                            .is_ok_and(|value| value.is_some());
                }
                is_local_path(row.get_path())
            }),
        "core session contains an online entry outside its explicitly authorized profile"
    );
    Ok(session)
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct LastPlayback {
    volume: f64,
    position_ms: u64,
    position_index: Option<usize>,
    #[serde(default)]
    duration_ms: Option<u64>,
    #[serde(default)]
    track_path: Option<PathBuf>,
    #[serde(default)]
    mode: Option<PlaybackMode>,
}
impl Default for LastPlayback {
    fn default() -> Self {
        Self {
            volume: 0.8,
            position_ms: 0,
            position_index: None,
            duration_ms: None,
            track_path: None,
            mode: None,
        }
    }
}
fn last_playback(path: &Path) -> LastPlayback {
    state_file(path, 64 * 1024)
        .ok()
        .flatten()
        .and_then(|file| serde_json::from_reader::<_, LastPlayback>(file.take(65537)).ok())
        .filter(|x| x.volume.is_finite() && (0.0..=1.0).contains(&x.volume))
        .unwrap_or_default()
}
fn atomic_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let data = serde_json::to_vec(value)?;
    let tmp = path.with_extension(format!("{}.tmp", rand::random::<u64>()));
    let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    f.write_all(&data)?;
    f.sync_all()?;
    drop(f);
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// Run a real playback core for an explicitly chosen local profile. The process
/// keeps the decoder, device, queue and persistence alive on client disconnect.
/// This local milestone does not yet replace the normal GUI playback endpoint.
pub fn source_profile_identity(data_dir: &Path) -> Result<[u8; 32]> {
    use sha2::Digest;
    let canonical = data_dir
        .canonicalize()
        .context("source profile unavailable")?;
    ensure!(canonical.is_dir(), "source profile must be a directory");
    Ok(Sha256::new()
        .chain_update(b"ListenFreeNext/CoreSourceProfile/v1\0")
        .chain_update(canonical.to_string_lossy().as_bytes())
        .finalize()
        .into())
}

pub fn serve(profile: &Path) -> Result<()> {
    serve_bound(profile, None, None)
}

/// Serve the actual sibling GUI's isolated library read-only. The core session
/// directory is separate and no arbitrary database path can arrive over IPC.
pub fn serve_library(profile: &Path) -> Result<()> {
    meliora_core::paths::initialize_preview_paths(&std::env::current_exe()?)?;
    let data_dir = meliora_core::paths::data_dir().canonicalize()?;
    let profile = profile.canonicalize()?;
    ensure!(profile != data_dir && !profile.starts_with(&data_dir),
        "core session profile must be distinct from the GUI catalog profile");
    serve_bound(&profile, None, Some(CatalogBinding::new(&data_dir)?))
}

/// The user's explicit opt-in: access only the existing approved LX store in
/// the *same portable bundle's* validated GUI profile. Windows LPAC is mandatory.
/// No alternate sandbox, source script, URL or credential is received over IPC.
pub fn serve_authorized(profile: &Path) -> Result<()> {
    #[cfg(all(windows, feature = "online_sources"))]
    {
        let executable = std::env::current_exe()?;
        use std::os::windows::fs::MetadataExt;
        let sourcehost = executable.with_file_name("listenfree-sourcehost.exe");
        let metadata = std::fs::symlink_metadata(&sourcehost)
            .context("trusted sibling SourceHost is missing")?;
        ensure!(
            metadata.is_file()
                && !metadata.file_type().is_symlink()
                && metadata.file_attributes() & 0x400 == 0,
            "trusted sibling SourceHost is redirected or invalid"
        );
        meliora_core::paths::initialize_preview_paths(&executable)?;
        ensure!(
            meliora_core::paths::portable_preview_root().is_some(),
            "authorized mode requires the same verified portable GUI bundle"
        );
        let data_dir = meliora_core::paths::data_dir();
        let canonical = data_dir.canonicalize()?;
        let core_profile = profile.canonicalize()?;
        ensure!(
            core_profile != canonical && !core_profile.starts_with(&canonical),
            "core session profile must be distinct from the GUI source profile"
        );
        serve_bound(&core_profile, Some(source_profile_identity(&canonical)?), Some(CatalogBinding::new(&canonical)?))
    }
    #[cfg(not(all(windows, feature = "online_sources")))]
    {
        let _ = profile;
        bail!(
            "authorized LX core mode requires Windows SourceHost isolation; no unsandboxed fallback"
        )
    }
}

fn serve_bound(profile: &Path, authorized_source_profile: Option<[u8; 32]>, catalog: Option<CatalogBinding>) -> Result<()> {
    let dir = endpoint::state_directory(profile, true)?;
    let _lock = endpoint::acquire_host_lock(&dir)?;
    let session_path = dir.join("playback-session.json");
    let last_path = dir.join("last-playback.json");
    let mut session = load_session(&session_path, authorized_source_profile.is_some())?;
    let mut last = last_playback(&last_path);
    let former_path=session.queue_position.and_then(|index|session.queue.get(index)).map(|item|item.get_path().clone());
    if let Some(binding)=&catalog{
        let filter=crate::queue::duplicate_session_filter(&session);
        if !filter.is_empty(){
            match meliora_core::RUNTIME.block_on(binding.duplicate_redirects(filter)){
                Ok(redirects)=>{crate::queue::redirect_session_duplicates(&mut session,&redirects);}
                Err(err)=>tracing::warn!(%err,"could not reconcile duplicate session redirects"),
            }
        }
    }
    // Restore a saved offset only when the exact selected old occurrence
    // mapped to the byte-identical keeper.
    let resolved_path=session.queue_position.and_then(|index|session.queue.get(index)).map(|item|item.get_path().clone());
    if last.track_path==former_path&&former_path!=resolved_path&&last.position_index==session.queue_position{last.track_path=resolved_path;}

    let initial_position = session.queue_position;
    let initial_path = initial_position
        .and_then(|index| session.queue.get(index))
        .map(|item| item.get_path().clone());
    #[cfg(windows)]
    let mut tray_language = String::new();
    #[cfg(windows)]
    let mut tray_enabled = true;
    #[cfg(windows)]
    let mut tray_style = meliora_settings::interface::TrayIconStyle::Auto;
    let mut settings = if let Some(catalog) = &catalog {
        // Honor the already persisted playback policy and quality in the
        // bound profile before any online preparation/restore. Never write
        // the GUI's settings or adopt defaults on corrupt approval profile.
        let settings_path = catalog.settings_path();
        let _ = state_file(&settings_path, 2 * 1024 * 1024)?;
        match meliora_settings::create_settings(&settings_path) {
            meliora_settings::SettingsLoadOutcome::Loaded(settings) => {
                #[cfg(windows)]
                { tray_language = settings.interface.language.clone(); tray_enabled=settings.interface.tray_enabled; tray_style=settings.interface.tray_icon_style; }
                settings.playback
            },
            meliora_settings::SettingsLoadOutcome::Corrupt { .. } => {
                bail!("bound GUI playback settings require recovery")
            }
        }
    } else {
        PlaybackSettings::default()
    };
    if authorized_source_profile.is_none() {
        settings.audio_cache_enabled = false;
    }
    settings.download_dir = None;
    settings.default_mode = last
        .mode
        .or(settings.default_mode)
        .filter(|mode| *mode != PlaybackMode::Endless || catalog.is_some());
    let restore_position = settings.restore_position;
    let queue = Arc::new(RwLock::new(session.queue.clone()));
    let (storage_tx, storage_rx) = tokio::sync::watch::channel(session.clone());
    let storage_final = storage_rx.clone();
    let worker = meliora_core::RUNTIME
        .spawn(PlaybackSessionStorageWorker::new(session_path.clone(), storage_rx).run());
    use meliora_core::media::{
        lofty::LoftyProvider, lookup_table::register_providers, symphonia::SymphoniaProvider,
    };
    register_providers(vec![Box::new(LoftyProvider), Box::new(SymphoniaProvider)]);
    let (history_writer, history_recorder) = match catalog.clone() {
        Some(binding) => {
            let (writer, recorder) = HistoryWriter::start(binding);
            (Some(writer), Some(recorder))
        }
        None => (None, None),
    };
    #[cfg(windows)]
    let (power_worker, power_control) = if catalog.is_some() {
        match crate::idle_power::CorePowerService::start(settings.prevent_idle) {
            Ok((worker, control)) => (Some(worker), Some(control)),
            Err(error) => {
                tracing::warn!("independent power worker could not start: {error}");
                (None, None)
            }
        }
    } else { (None, None) };
    #[cfg(not(windows))]
    let (power_worker, power_control): (Option<crate::idle_power::CorePowerService>, Option<crate::idle_power::CorePowerControl>) = (None, None);
    let initial_mode = settings.default_mode.or(last.mode);
    let mut interface = PlaybackThread::start_with_services(
        queue, settings, last.volume, session, storage_tx, history_recorder, power_control,
    );
    interface.set_position_broadcast_active(false);
    let sender = interface.get_sender();
    let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))?;
    let socket_addr = listener.local_addr()?;
    let std::net::SocketAddr::V4(address) = socket_addr else {
        bail!("core must bind IPv4 loopback");
    };
    let endpoint = Endpoint::new(address.port());
    #[cfg(windows)]
    let tray_service = if catalog.is_some() {
        match crate::windows_tray_service::CoreTrayService::start(
            sender.clone(), profile, endpoint.instance, authorized_source_profile.is_some(), &tray_language, tray_enabled, tray_style,
        ) {
            Ok(service) => service,
            Err(error) => { tracing::warn!(%error, "core tray unavailable; GUI fallback"); None }
        }
    } else { None };
    #[cfg(windows)]
    let tray_events = tray_service.as_ref().map(|service| service.events());
    #[cfg(windows)]
    let media_service = if let Some(binding) = catalog.as_ref() {
        match crate::windows_media_service::CoreMediaService::start(sender.clone(), binding.clone()) {
            Ok(service) => Some(service),
            Err(error) => {tracing::warn!("core SMTC remains unavailable; GUI fallback: {error}");None}
        }
    } else {None};
    #[cfg(windows)]
    let media_events = media_service.as_ref().map(|service| service.events());
    let mut events = interface
        .take_events_rx()
        .context("core event receiver unavailable")?;
    // Retain the real engine tap, but allocate no analyzer and produce no
    // samples until an authenticated EQ viewer opens its graph.
    let spectrum = SpectrumService::new(
        interface
            .take_spectrum_tap()
            .context("core spectrum tap unavailable")?,
    );
    drop(interface);
    let sequence = Arc::new((Mutex::new(EventState::default()), Condvar::new()));
    let seq = sequence.clone();
    let catalog_profile = catalog.as_ref().map(|binding| binding.identity);
    #[cfg(windows)]
    let background_hotkey_settings=if tray_service.is_some(){catalog.as_ref().map(|binding|binding.settings_path())}else{None};

    let catalog_binding=catalog.clone();
    let mut catalog_worker = CatalogWorker::new(catalog, sender.clone());
    #[derive(Clone)]
    struct CheckpointUpdate {
        snapshot: LastPlayback,
        urgent: bool,
    }
    const CHECKPOINT_DEBOUNCE: Duration = Duration::from_millis(500);
    const CHECKPOINT_PLAYING_INTERVAL: Duration = Duration::from_secs(10);
    let mut checkpoint_state = LastPlayback {
        volume: last.volume,
        position_ms: last.position_ms,
        position_index: initial_position,
        duration_ms: last.duration_ms,
        track_path: initial_path.clone(),
        mode: initial_mode,
    };
    let (checkpoint_tx, mut checkpoint_rx) = tokio::sync::watch::channel(CheckpointUpdate {
        snapshot: checkpoint_state.clone(),
        urgent: false,
    });
    let (checkpoint_stop_tx, mut checkpoint_stop_rx) = tokio::sync::watch::channel(false);
    let checkpoint_worker = {
        let checkpoint_path = last_path.clone();
        meliora_core::RUNTIME.spawn(async move {
            let mut last_written: Option<LastPlayback> = None;
            loop {
                if *checkpoint_stop_rx.borrow() {
                    break;
                }
                tokio::select! {
                    changed = checkpoint_stop_rx.changed() => {
                        if changed.is_err() || *checkpoint_stop_rx.borrow() { break; }
                    }
                    changed = checkpoint_rx.changed() => {
                        if changed.is_err() { break; }
                    }
                }
                if *checkpoint_stop_rx.borrow() { break; }
                let first = checkpoint_rx.borrow_and_update().clone();
                if first.urgent {
                    let deadline = tokio::time::Instant::now() + CHECKPOINT_DEBOUNCE;
                    loop {
                        tokio::select! {
                            changed = checkpoint_stop_rx.changed() => {
                                if changed.is_err() || *checkpoint_stop_rx.borrow() { return; }
                            }
                            _ = tokio::time::sleep_until(deadline) => break,
                            changed = checkpoint_rx.changed() => {
                                if changed.is_err() { break; }
                                let _ = checkpoint_rx.borrow_and_update();
                            }
                        }
                    }
                }
                if *checkpoint_stop_rx.borrow() { break; }
                let snapshot = checkpoint_rx.borrow_and_update().snapshot.clone();
                if last_written.as_ref() == Some(&snapshot) {
                    continue;
                }
                let write_path = checkpoint_path.clone();
                let to_write = snapshot.clone();
                match tokio::task::spawn_blocking(move || atomic_json(&write_path, &to_write)).await {
                    Ok(Ok(())) => {
                        last_written = Some(snapshot);
                    }
                    Ok(Err(error)) => {
                        tracing::warn!(%error, "core playback checkpoint write failed");
                    }
                    Err(error) => {
                        tracing::warn!(%error, "core playback checkpoint task failed");
                    }
                }
            }
        })
    };
    std::thread::Builder::new()
        .name("lf-core-events".into())
        .spawn(move || {
            let mut checkpoint_playing = false;
            let mut last_tick_sent: Option<std::time::Instant> = None;
            while let Some(event) = events.blocking_recv() {
                #[cfg(windows)]
                if let Some(media) = &media_events {media.publish(&event);}
                #[cfg(windows)]
                if let Some(tray) = &tray_events { tray.publish(&event); }
                // Track meaningful transitions and throttled ~10s playing ticks
                // so unexpected core exits retain recent volume/position/mode.
                let mut urgent_checkpoint = false;
                let mut periodic_checkpoint = false;
                match &event {
                    PlaybackEvent::SongChanged(path) => {
                        checkpoint_state.track_path = Some(path.clone());
                        checkpoint_state.position_ms = 0;
                        checkpoint_state.duration_ms = None;
                        urgent_checkpoint = true;
                    }
                    PlaybackEvent::QueuePositionChanged(idx) => {
                        checkpoint_state.position_index = Some(*idx);
                        urgent_checkpoint = true;
                    }
                    PlaybackEvent::DurationChanged(ms) => {
                        checkpoint_state.duration_ms = (*ms > 0).then_some(*ms);
                        urgent_checkpoint = true;
                    }
                    PlaybackEvent::VolumeChanged(volume)
                        if volume.is_finite() && (0.0..=1.0).contains(volume) =>
                    {
                        checkpoint_state.volume = *volume;
                        urgent_checkpoint = true;
                    }
                    PlaybackEvent::PlaybackModeChanged(mode) => {
                        checkpoint_state.mode = Some(*mode);
                        urgent_checkpoint = true;
                    }
                    PlaybackEvent::StateChanged(state) => {
                        checkpoint_playing = *state == PlaybackState::Playing;
                        if *state == PlaybackState::Stopped {
                            checkpoint_state.track_path = None;
                            checkpoint_state.position_ms = 0;
                            checkpoint_state.duration_ms = None;
                        }
                        if !checkpoint_playing {
                            urgent_checkpoint = true;
                        }
                    }
                    PlaybackEvent::PositionChanged(ms) => {
                        let jumped = ms.abs_diff(checkpoint_state.position_ms) >= 1500;
                        checkpoint_state.position_ms = *ms;
                        if jumped {
                            urgent_checkpoint = true;
                        } else if checkpoint_playing
                            && last_tick_sent
                                .is_none_or(|at| at.elapsed() >= CHECKPOINT_PLAYING_INTERVAL)
                        {
                            periodic_checkpoint = true;
                        }
                    }
                    _ => {}
                }
                if urgent_checkpoint || periodic_checkpoint {
                    last_tick_sent = Some(std::time::Instant::now());
                    let _ = checkpoint_tx.send(CheckpointUpdate {
                        snapshot: checkpoint_state.clone(),
                        urgent: urgent_checkpoint,
                    });
                }
                // Real disk catalog I/O is scheduled on the existing data
                // runtime, not the audio pump or the IPC sequence lock.
                match &event {
                    PlaybackEvent::EndlessCandidateRequested { ticket, current } =>
                        catalog_worker.request(*ticket, current.clone()),
                    PlaybackEvent::EndlessCandidateCancelled(ticket) => catalog_worker.cancel(*ticket),
                    _ => {}
                }
                let mut state = seq.0.lock_recovered();
                match event {
                    PlaybackEvent::SongChanged(path) => {
                        state.current_path = Some(path);
                        state.metadata = None;
                        state.last_error = None;
                    }
                    PlaybackEvent::MetadataUpdate(v) => {
                        state.metadata = Some(DisplayMetadata {
                            title: v.name,
                            artist: v.artist,
                            album: v.album,
                        })
                    }
                    PlaybackEvent::StateChanged(PlaybackState::Stopped) => {
                        state.current_path = None;
                        state.metadata = None;
                    }
                    PlaybackEvent::SampleRateChanged(rate) => state.sample_rate = rate,
                    PlaybackEvent::PlaybackFailed {
                        consecutive,
                        device,
                    } => {
                        state.failure = Some(CorePlaybackFailure {
                            cursor: state.cursor.wrapping_add(1),
                            consecutive,
                            device,
                        });
                        state.last_error = Some(if device {
                            "audio output unavailable".into()
                        } else {
                            format!("playback failure ({consecutive})")
                        })
                    }
                    // The headless process owns no textures and never transports PCM.
                    PlaybackEvent::AlbumArtUpdate(_) => continue,
                    #[cfg(windows)]
                    PlaybackEvent::SystemMediaTrackDetails { .. } => continue,
                    _ => {}
                }
                state.cursor = state.cursor.wrapping_add(1);
                seq.1.notify_all();
            }
        })?;
    let host = Arc::new(Host {
        sender,
        sequence,
        gate: Mutex::new(()),
        running: AtomicBool::new(true),
        active_viewers: AtomicUsize::new(0),
        spectrum,
        authorized_source_profile,
        catalog_profile,
        catalog_binding,
        idle_power_owned: power_worker.is_some(),
        history_owned: history_writer.is_some(),
        #[cfg(windows)]
        system_media_owned: media_service.is_some(),
        #[cfg(not(windows))]
        system_media_owned: false,
        #[cfg(windows)]
        tray_owned: tray_service.is_some(),
        #[cfg(windows)]
        tray_control: tray_service.as_ref().map(|service| service.events()),
        #[cfg(windows)]
        background_hotkeys_supported:background_hotkey_settings.is_some(),
        #[cfg(windows)]
        background_hotkey_settings,
        #[cfg(not(windows))]
        background_hotkeys_supported:false,
        #[cfg(not(windows))]
        tray_owned: false,
        endpoint,
        state_dir: dir.clone(),
        address,
    });
    if let Some(index) = initial_position {
        let offset = if restore_position
            && last.position_index == Some(index)
            && last.track_path == initial_path
        {
            last.duration_ms
                .filter(|duration| last.position_ms <= *duration)
                .map(|duration| (last.position_ms, duration))
        } else {
            None
        };
        // Keep the original restore semantics: no autoplay merely on server restart.
        let _ = host.reply(
            None,
            None,
            Some(PlaybackCommand::RestoreSession {
                index,
                offset,
                autoplay: false,
            }),
        )?;
    }
    host.endpoint.publish(&dir)?;
    #[cfg(windows)]
    if let Some(tray) = &tray_service { tray.activate(); }
    let clients = Arc::new(AtomicUsize::new(0));
    while host.running.load(Ordering::Acquire) {
        let (io, _) = match listener.accept() {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        };
        if !host.running.load(Ordering::Acquire) {
            break;
        }
        let n = clients.fetch_add(1, Ordering::AcqRel);
        if n >= CLIENT_LIMIT {
            clients.fetch_sub(1, Ordering::AcqRel);
            continue;
        }
        let host = host.clone();
        let worker_clients = clients.clone();
        if std::thread::Builder::new()
            .name("lf-core-client".into())
            .spawn(move || {
                struct Count(Arc<AtomicUsize>);
                impl Drop for Count {
                    fn drop(&mut self) {
                        self.0.fetch_sub(1, Ordering::AcqRel);
                    }
                }
                let _count = Count(worker_clients);
                connection(io, host);
            })
            .is_err()
        {
            clients.fetch_sub(1, Ordering::AcqRel);
        }
    }
    // Shutdown is explicit and authenticated; the UI disconnect is not exit.
    #[cfg(windows)]
    if let Some(tray) = tray_service { tray.finish(); }
    #[cfg(windows)]
    if let Some(media) = media_service {media.finish();}
    if let Some(power) = power_worker { power.finish(); }
    if let Some(writer) = &history_writer
        && let Err(error) = writer.finish()
    {
        tracing::warn!("core listen history shutdown flush failed: {error}");
    }
    let reply = host.reply(None, None, None)?;
    worker.abort();
    let _ = meliora_core::RUNTIME.block_on(worker);
    let _ = checkpoint_stop_tx.send(true);
    let _ = meliora_core::RUNTIME.block_on(checkpoint_worker);
    atomic_json(&session_path, &*storage_final.borrow())?;
    atomic_json(
        &last_path,
        &LastPlayback {
            volume: reply.volume,
            position_ms: reply.position_ms,
            position_index: reply.position,
            duration_ms: reply.duration_ms,
            track_path: reply.current_path.clone(),
            mode: Some(reply.mode),
        },
    )?;
    host.endpoint.remove_own(&dir);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use meliora_test_support::TestDir;
    #[test]
    fn background_hotkey_claim_tolerates_partial_migrated_settings() {
        use meliora_settings::shortcuts::ShortcutAction;
        let dir = meliora_test_support::TestDir::new("lf-background-shortcut-partial");
        let path = dir.join("settings.json");
        let defaults = ShortcutAction::GLOBAL_ACTIONS.map(|action| action.default_binding().to_string());

        // Partial settings omitting tray_enabled, desktop_lyrics, and global_shortcuts
        // must deserialize with InterfaceSettings defaults (tray_enabled=true, desktop_lyrics=false).
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "interface": { "global_shortcuts_enabled": true }
            }))
            .unwrap(),
        )
        .unwrap();
        assert!(read_approved_global_hotkeys(&path, &defaults).is_ok());

        // Partial settings with explicit custom bindings but omitted tray_enabled/desktop_lyrics.
        let mut custom = defaults.clone();
        custom[0] = "Ctrl+Alt+F6".into();
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "interface": {
                    "global_shortcuts_enabled": true,
                    "global_shortcuts": custom,
                }
            }))
            .unwrap(),
        )
        .unwrap();
        assert!(read_approved_global_hotkeys(&path, &custom).is_ok());

        // Empty settings document fails closed because global_shortcuts_enabled defaults to false.
        fs::write(&path, b"{}").unwrap();
        assert!(read_approved_global_hotkeys(&path, &defaults).is_err());
    }

    #[test]
    fn tray_labels_validation_and_action_wire_compatibility() {
        let labels = TrayLabels {
            name: "ListenFree Next".into(),
            play: "Play/Pause".into(),
            previous: "Previous".into(),
            next: "Next".into(),
            show: "Show Window".into(),
            hide: "Hide Window".into(),
            settings: "Settings…".into(),
            quit: "Quit".into(),
        };
        assert!(labels.validate().is_ok());
        let mut empty = labels.clone();
        empty.quit.clear();
        assert!(empty.validate().is_err());

        // Existing ConfigureTray wire payload continues to deserialize cleanly.
        let legacy: Action = serde_json::from_value(serde_json::json!({
            "op": "configure_tray",
            "enabled": true,
            "style": "Auto"
        }))
        .unwrap();
        assert!(matches!(legacy, Action::ConfigureTray { enabled: true, .. }));

        let labels_wire = serde_json::to_vec(&Action::ConfigureTrayLabels {
            labels: labels.clone(),
        })
        .unwrap();
        let roundtrip: Action = serde_json::from_slice(&labels_wire).unwrap();
        assert!(matches!(roundtrip, Action::ConfigureTrayLabels { labels: parsed } if parsed == labels));
    }

    #[test]
    fn spatial_and_local_edit_handoff_wire_actions_round_trip() {
        let path = std::env::temp_dir().join("edited-track.flac");
        let release = Action::ReleaseLocalMediaForEdit { path: path.clone() };
        let release_wire = serde_json::to_vec(&release).unwrap();
        let release_rt: Action = serde_json::from_slice(&release_wire).unwrap();
        assert!(matches!(release_rt, Action::ReleaseLocalMediaForEdit { path: p } if p == path));

        let resume = Action::ResumeLocalMediaAfterEdit {
            path: path.clone(),
            expected_uid: Some(99),
            position_ms: 12_345,
            paused: true,
        };
        let resume_wire = serde_json::to_vec(&resume).unwrap();
        let resume_rt: Action = serde_json::from_slice(&resume_wire).unwrap();
        assert!(matches!(
            resume_rt,
            Action::ResumeLocalMediaAfterEdit {
                path: p,
                expected_uid: Some(99),
                position_ms: 12_345,
                paused: true
            } if p == path
        ));

        let spatial = meliora_settings::spatial::SpatialPreset::ConcertHall.values();
        let spatial_action = Action::Local {
            control: LocalControl::SpatialAudio { settings: spatial },
        };
        let spatial_wire = serde_json::to_vec(&spatial_action).unwrap();
        let spatial_rt: Action = serde_json::from_slice(&spatial_wire).unwrap();
        assert!(matches!(
            spatial_rt,
            Action::Local {
                control: LocalControl::SpatialAudio { settings }
            } if settings == spatial
        ));

        // Legacy Response omitting `local_edit_release` deserializes cleanly.
        let legacy_resp: Response = serde_json::from_value(serde_json::json!({
            "accepted": true,
            "message": null,
            "snapshot": null
        }))
        .unwrap();
        assert!(legacy_resp.accepted);
        assert!(legacy_resp.local_edit_release.is_none());
    }

    #[test]
    fn background_hotkey_claim_requires_exact_enabled_bound_settings() {
        use meliora_settings::shortcuts::ShortcutAction;
        let dir=meliora_test_support::TestDir::new("lf-background-shortcut-approval");
        let path=dir.join("settings.json");
        let expected=ShortcutAction::GLOBAL_ACTIONS.map(|action|action.default_binding().to_string());
        let mut doc=serde_json::json!({"interface":{"global_shortcuts_enabled":true,
            "global_shortcuts":expected,"tray_enabled":true,"desktop_lyrics":false}});
        let save=|doc:&serde_json::Value|fs::write(&path,serde_json::to_vec(doc).unwrap()).unwrap();
        save(&doc);
        assert!(read_approved_global_hotkeys(&path,&expected).is_ok());
        let mut stale=expected.clone();
        stale[0]="Ctrl+Alt+F6".into();
        assert!(read_approved_global_hotkeys(&path,&stale).is_err());
        doc["interface"]["desktop_lyrics"]=serde_json::json!(true);save(&doc);
        assert!(read_approved_global_hotkeys(&path,&expected).is_err());
        doc["interface"]["desktop_lyrics"]=serde_json::json!(false);
        doc["interface"]["global_shortcuts_enabled"]=serde_json::json!(false);save(&doc);
        assert!(read_approved_global_hotkeys(&path,&expected).is_err());
        doc["interface"]["global_shortcuts_enabled"]=serde_json::json!(true);
        doc["interface"]["global_shortcuts"][1]=serde_json::json!(expected[0]);save(&doc);
        assert!(read_approved_global_hotkeys(&path,&expected).is_err());
    }

    #[test]
    fn private_endpoint_roundtrip_and_single_host_lock() {
        let profile = TestDir::new("lf-core-ipc");
        let dir = endpoint::state_directory(profile.path(), true).unwrap();
        let lock = endpoint::acquire_host_lock(&dir).unwrap();
        assert!(endpoint::acquire_host_lock(&dir).is_err());
        let ep = Endpoint::new(12345);
        ep.publish(&dir).unwrap();
        let loaded = Endpoint::load(&dir).unwrap();
        assert_eq!(loaded.port, ep.port);
        assert_eq!(loaded.instance, ep.instance);
        assert_eq!(&loaded.key[..], &ep.key[..]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.join("endpoint-v1.json");
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(Endpoint::load(&dir).is_err());
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        }
        ep.remove_own(&dir);
        assert!(Endpoint::load(&dir).is_err());
        drop(lock);
        assert!(endpoint::acquire_host_lock(&dir).is_ok());
    }
    #[test]
    fn mutual_authentication_and_encrypted_frames() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let ep = Arc::new(Endpoint::new(address.port()));
        let server_ep = ep.clone();
        let server = std::thread::spawn(move || {
            let (io, _) = listener.accept().unwrap();
            let mut stream = server_auth(io, &server_ep).unwrap();
            let request = stream.read::<Request>().unwrap().unwrap();
            assert!(matches!(request.action, Action::Snapshot));
            stream
                .write(&Response {
                    accepted: true,
                    message: None,
                    snapshot: None,
                    spectrum: None,
                    local_edit_release: None,
                })
                .unwrap();
        });
        let mut client = client_auth(TcpStream::connect(address).unwrap(), &ep).unwrap();
        client.write(&Request::snapshot(None)).unwrap();
        assert!(client.read::<Response>().unwrap().unwrap().accepted);
        server.join().unwrap();
    }
    #[test]
    fn wrong_secret_and_replayed_ciphertext_fail_closed() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let ep = Arc::new(Endpoint::new(address.port()));
        let mut wrong = Endpoint::new(address.port());
        wrong.instance = ep.instance;
        let server_ep = ep.clone();
        let server = std::thread::spawn(move || {
            let (io, _) = listener.accept().unwrap();
            assert!(server_auth(io, &server_ep).is_err());
            let (io, _) = listener.accept().unwrap();
            let mut stream = server_auth(io, &server_ep).unwrap();
            assert!(stream.read::<Request>().unwrap().is_some());
            assert!(
                stream.read::<Request>().is_err(),
                "replayed encrypted frame must be rejected"
            );
        });
        assert!(client_auth(TcpStream::connect(address).unwrap(), &wrong).is_err());
        let mut client = client_auth(TcpStream::connect(address).unwrap(), &ep).unwrap();
        let mut bytes = serde_json::to_vec(&Request::snapshot(None)).unwrap();
        client
            .send
            .seal_in_place_append_tag(
                SecureStream::nonce(0),
                Aad::from(0u64.to_be_bytes()),
                &mut bytes,
            )
            .unwrap();
        for _ in 0..2 {
            client
                .io
                .write_all(&(bytes.len() as u32).to_le_bytes())
                .unwrap();
            client.io.write_all(&bytes).unwrap();
        }
        server.join().unwrap();
    }
}
