//! Trusted parent side of the ListenFree SourceHost v1 protocol.
//! This is intentionally not registered as an online provider yet. An approved,
//! sandboxed child and a separately enforced media-fetch policy must precede
//! enabling third-party scripts in the application.
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    process::Stdio,
    time::Duration,
};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    task::{AbortHandle, JoinSet},
    time::{Instant, timeout_at},
};
#[cfg(any(test, feature = "listenfree_source_smoke"))]
use url::Url;
#[cfg(any(test, feature = "listenfree_source_smoke"))]
use zed_reqwest::{
    Client, Method,
    header::{HeaderName, HeaderValue},
};

const MAX_FRAME: usize = 2 * 1024 * 1024;
#[cfg(any(test, feature = "listenfree_source_smoke"))]
const MAX_REPLY: usize = 512 * 1024;
const MAX_EVENTS: usize = 512;
const MAX_PENDING: usize = 16;
const TOTAL_TIMEOUT: Duration = Duration::from_secs(20);
// LX sources often start their asynchronous version check immediately after
// inited. Keep that *probe's* child alive for one bounded background tail;
// the successful probe returns before that maintenance work finishes.
const PROBE_UPDATE_TIMEOUT: Duration = Duration::from_secs(6);
// A fresh resolver child may need asynchronous startup state prepared by
// its own script after inited. Give its initial HTTP callbacks a short
// head start, but never wait for arbitrary maintenance timers or for every
// background request to reach its (longer) individual deadline.
const RESOLVER_STARTUP_WAIT: Duration = Duration::from_secs(2);
const MAX_STARTUP_PENDING: usize = MAX_PENDING / 2;
static HOST_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
static LAST_INIT_FAILED_MESSAGE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn clear_last_init_message() {
    if let Ok(mut slot) = LAST_INIT_FAILED_MESSAGE.lock() {
        *slot = None;
    }
}

fn record_last_init_message(raw: &str) {
    let clean: String = raw
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(
                    c,
                    '\u{061c}'
                        | '\u{200e}'
                        | '\u{200f}'
                        | '\u{202a}'..='\u{202e}'
                        | '\u{2066}'..='\u{2069}'
                )
        })
        .take(256)
        .collect::<String>()
        .trim()
        .to_owned();
    if !clean.is_empty()
        && let Ok(mut slot) = LAST_INIT_FAILED_MESSAGE.lock()
    {
        *slot = Some(clean);
    }
}

pub(crate) fn take_last_init_message() -> Option<String> {
    LAST_INIT_FAILED_MESSAGE
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
}

fn is_supported_quality(q: &str) -> bool {
    matches!(
        q,
        "128k" | "192k" | "320k" | "flac" | "flac24bit" | "hires" | "atmos" | "master"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostError {
    Launch,
    Protocol,
    Limit,
    Timeout,
    Rejected,
    NetworkPolicy,
}

pub type Result<T> = std::result::Result<T, HostError>;

/// A transport implementation is trusted parent code. It must reject
/// unapproved origins, addresses, redirects and headers, enforce resource
/// budgets, and validate returned URLs independently. No production script
/// loader or provider registers this interface until its OS isolation and
/// media-fetch policy are implemented.
#[async_trait::async_trait]
pub trait SourceHostTransport: Send + Sync {
    fn check_authorization(&self) -> Result<()> {
        Ok(())
    }
    async fn request(&self, packet: Value) -> Result<Value>;
    fn validate_result_url(&self, url: &str) -> Result<()>;
    /// An authenticated and currently authorized child may present its
    /// inert alert even when initialization or a media request fails.
    fn update_alert(&self, _alert: crate::source_store::SourceUpdateAlert) {}
}

/// Exact fixture-only endpoint. Do not turn this into a general localhost
/// allow-list. Real script transport requires approval, DNS pinning, and a
/// policy that also protects the separate media and image clients.
#[cfg(any(test, feature = "listenfree_source_smoke"))]
#[derive(Clone)]
pub(crate) struct FixtureBroker {
    client: Client,
    origin: Url,
}

#[cfg(any(test, feature = "listenfree_source_smoke"))]
impl FixtureBroker {
    pub(crate) fn new(origin: &str) -> Result<Self> {
        let origin = Url::parse(origin).map_err(|_| HostError::NetworkPolicy)?;
        if origin.scheme() != "http"
            || origin.host_str() != Some("127.0.0.1")
            || origin.port().is_none()
            || origin.path() != "/"
            || origin.query().is_some()
            || origin.fragment().is_some()
            || !origin.username().is_empty()
            || origin.password().is_some()
        {
            return Err(HostError::NetworkPolicy);
        }
        let client = Client::builder()
            .no_proxy()
            .redirect_policy(zed_reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(4))
            .build()
            .map_err(|_| HostError::NetworkPolicy)?;
        Ok(Self { client, origin })
    }

    fn url(&self, raw: &str) -> Result<Url> {
        if raw.len() > 8192 || raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(HostError::NetworkPolicy);
        }
        let url = Url::parse(raw).map_err(|_| HostError::NetworkPolicy)?;
        if url.origin() != self.origin.origin()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err(HostError::NetworkPolicy);
        }
        Ok(url)
    }
}
#[cfg(any(test, feature = "listenfree_source_smoke"))]
#[async_trait::async_trait]
impl SourceHostTransport for FixtureBroker {
    fn validate_result_url(&self, url: &str) -> Result<()> {
        self.url(url).map(|_| ())
    }
    async fn request(&self, packet: Value) -> Result<Value> {
        let url = self.url(packet["url"].as_str().ok_or(HostError::Protocol)?)?;
        let opts = packet["options"].as_object().ok_or(HostError::Protocol)?;
        // The first actual broker supports GET only. Reject unsupported options
        // rather than silently sending a semantically different request.
        if opts
            .keys()
            .any(|k| !matches!(k.as_str(), "method" | "headers"))
            || opts
                .get("method")
                .is_some_and(|m| m.as_str() != Some("GET"))
        {
            return Err(HostError::NetworkPolicy);
        }
        let mut req = self.client.request(Method::GET, url);
        if let Some(headers) = opts.get("headers") {
            let headers = headers.as_object().ok_or(HostError::Protocol)?;
            if headers.len() > 16 {
                return Err(HostError::Limit);
            }
            for (k, v) in headers {
                let key =
                    HeaderName::from_bytes(k.as_bytes()).map_err(|_| HostError::NetworkPolicy)?;
                // No cookies, auth, Host override, proxy/forwarding, or credentials.
                if !matches!(key.as_str(), "accept" | "x-lf-test") {
                    return Err(HostError::NetworkPolicy);
                }
                let value = v
                    .as_str()
                    .filter(|s| s.len() <= 1024)
                    .ok_or(HostError::Limit)?;
                req = req.header(
                    key,
                    HeaderValue::from_str(value).map_err(|_| HostError::NetworkPolicy)?,
                );
            }
        }
        let mut response = req.send().await.map_err(|_| HostError::Rejected)?;
        if response.status().is_redirection() {
            return Err(HostError::NetworkPolicy);
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_REPLY as u64)
        {
            return Err(HostError::Limit);
        }
        let status = response.status();
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| HostError::Rejected)? {
            if bytes.len().saturating_add(chunk.len()) > MAX_REPLY {
                return Err(HostError::Limit);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(super::lx_https::response_packet(status, response.headers(), &bytes))
    }
}

/// The Windows wrapper normally removes its own zero-capability profile.
/// The trusted parent owns the random name as well so cancellation/timeout
/// can reap the exact profile after the wrapper has actually exited.
struct HostChild {
    child: Option<Child>,
    #[cfg(windows)]
    nonce: String,
}
impl HostChild {
    async fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
        self.child.as_mut().expect("live child").wait().await
    }
}
#[cfg(windows)]
fn delete_profile(nonce: &str) {
    use windows::{Win32::Security::Isolation::DeleteAppContainerProfile, core::PCWSTR};
    let name: Vec<u16> = format!("ListenFreeNext.SourceHost.{nonce}")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    // Normal wrapper shutdown already removed the profile. Retrying the exact
    // random profile name is safe; never enumerate or delete unrelated names.
    let _ = unsafe { DeleteAppContainerProfile(PCWSTR(name.as_ptr())) };
}
impl Drop for HostChild {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        #[cfg(windows)]
        {
            // start_kill is nonblocking. Wait for actual exit before deletion:
            // the wrapper owns the job, so its termination also kills worker.
            let _ = child.start_kill();
            let nonce = self.nonce.clone();
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                runtime.spawn(async move {
                    if matches!(
                        tokio::time::timeout(Duration::from_secs(3), child.wait()).await,
                        Ok(Ok(_))
                    ) {
                        delete_profile(&nonce);
                    }
                });
            }
            // Runtime/process teardown can abort a reaper. The wrapper's own
            // cleanup covers clean exits; abrupt process death remains a
            // Windows acceptance and recovery concern, not claimed solved.
        }
        #[cfg(not(windows))]
        {
            let _ = child.start_kill();
        }
    }
}

/// Owned single-operation child: a timed-out, cancelled, or failed operation
/// can never reuse an old JS context. Dropping the future kills the child and
/// aborts every pending broker task. stderr is never captured or logged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclaredSource {
    pub platform: String,
    pub actions: Vec<String>,
    pub qualities: Vec<String>,
}
fn parse_declarations(value: &Value) -> Result<Vec<DeclaredSource>> {
    let rows = value["sources"].as_object().ok_or(HostError::Protocol)?;
    if rows.is_empty() || rows.len() > 32 {
        return Err(HostError::Protocol);
    }
    let mut out = Vec::new();
    for (key, v) in rows {
        if !matches!(key.as_str(), "kw" | "kg" | "tx" | "wy" | "mg" | "local") {
            continue;
        }
        let Some(obj) = v.as_object() else {
            continue;
        };
        if let Some(kind) = obj.get("type").filter(|v| !v.is_null())
            && kind.as_str() != Some("music")
        {
            continue;
        }
        let Some(actions_raw) = obj.get("actions").and_then(Value::as_array) else {
            continue;
        };
        if actions_raw.len() > 32 {
            return Err(HostError::Limit);
        }
        let mut actions: Vec<_> = actions_raw
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| matches!(*s, "musicUrl" | "pic" | "lyric"))
            .map(str::to_owned)
            .collect();
        let has_music_url = actions.iter().any(|a| a == "musicUrl");
        let qualities_raw = match obj.get("qualitys").filter(|v| !v.is_null()) {
            Some(q) => match q.as_array() {
                Some(arr) => arr.as_slice(),
                None => continue,
            },
            None if key == "local" || !has_music_url => &[],
            None => continue,
        };
        if qualities_raw.len() > 32 {
            return Err(HostError::Limit);
        }
        let mut qualities: Vec<_> = qualities_raw
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| is_supported_quality(s))
            .map(str::to_owned)
            .collect();
        // QML SourceController::resolve selects the first declared quality
        // when preferred and 320k are both unavailable. Preserve that order
        // while discarding duplicates and unsupported declarations.
        let mut seen_actions = HashSet::new();
        actions.retain(|action| seen_actions.insert(action.clone()));
        let mut seen_qualities = HashSet::new();
        qualities.retain(|quality| seen_qualities.insert(quality.clone()));
        out.push(DeclaredSource {
            platform: key.clone(),
            actions,
            qualities,
        });
    }
    if out.is_empty() {
        return Err(HostError::Protocol);
    }
    Ok(out)
}
/// Structural validation before a child is even launched. The returned action
/// is static so later moving the owned event into IPC cannot leave a dangling
/// borrow. Capability validation follows using the same child's declaration.
fn validate_event_shape(event: &Value) -> Result<(&str, &'static str)> {
    let source = event["source"].as_str().ok_or(HostError::Protocol)?;
    if !matches!(source, "kw" | "kg" | "tx" | "wy" | "mg" | "local") {
        return Err(HostError::Protocol);
    }
    let action = match event["action"].as_str() {
        Some("musicUrl") => "musicUrl",
        Some("pic") => "pic",
        Some("lyric") => "lyric",
        _ => return Err(HostError::Protocol),
    };
    let info = event["info"].as_object().ok_or(HostError::Protocol)?;
    let music = info
        .get("musicInfo")
        .and_then(Value::as_object)
        .ok_or(HostError::Protocol)?;
    if music.is_empty()
        || music
            .get("source")
            .is_some_and(|value| value.as_str() != Some(source))
    {
        return Err(HostError::Protocol);
    }
    if action == "musicUrl"
        && !info
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(is_supported_quality)
    {
        return Err(HostError::Protocol);
    }
    Ok((source, action))
}

fn supported_song_qualities(
    initialized: &Value,
    event: &Value,
) -> Result<(Vec<String>, Option<HashSet<String>>)> {
    let (source, action) = validate_event_shape(event)?;
    let declared = parse_declarations(initialized)?;
    let provider = declared
        .iter()
        .find(|d| d.platform == source)
        .ok_or(HostError::Rejected)?;
    if !provider.actions.iter().any(|a| a == action) {
        return Err(HostError::Rejected);
    }
    if action != "musicUrl" {
        return Ok((Vec::new(), None));
    }
    let available = if source == "kg"
        && event
            .pointer("/info/musicInfo/hash")
            .and_then(Value::as_str)
            .is_some_and(crate::catalog_fields::kugou_hash)
    {
        Some(
            event
                .pointer("/info/musicInfo/types")
                .and_then(Value::as_array)
                .ok_or(HostError::Protocol)?
                .iter()
                .filter_map(|v| {
                    let name = v["type"].as_str()?;
                    let hash = v["hash"].as_str()?;
                    crate::catalog_fields::kugou_hash(hash).then_some(name.to_owned())
                })
                .collect::<HashSet<_>>(),
        )
    } else if source == "tx" {
        let types = event
            .pointer("/info/musicInfo/types")
            .and_then(Value::as_array)
            .ok_or(HostError::Protocol)?;
        Some(
            types
                .iter()
                .filter_map(|v| {
                    let name = v["type"].as_str()?;
                    (v["size"].as_u64()? > 0).then_some(name.to_owned())
                })
                .collect::<HashSet<_>>(),
        )
    } else {
        None
    };
    Ok((provider.qualities.clone(), available))
}

fn ordered_fallback_qualities(
    initialized: &Value,
    event: &Value,
    preferred: &[&str],
) -> Result<Vec<String>> {
    let (declared_qualities, available) = supported_song_qualities(initialized, event)?;
    let supported = |q: &str| {
        declared_qualities.iter().any(|d| d == q)
            && available.as_ref().is_none_or(|a| a.contains(q))
    };
    let mut out = Vec::new();
    for &q in preferred {
        if supported(q) && !out.iter().any(|x: &String| x == q) {
            out.push(q.to_owned());
        }
    }
    for q in &declared_qualities {
        if available.as_ref().is_none_or(|a| a.contains(q.as_str()))
            && !out.iter().any(|x| x == q)
        {
            out.push(q.clone());
        }
    }
    if out.is_empty() {
        return Err(HostError::Rejected);
    }
    Ok(out)
}

/// The exact initialized session must advertise the requested platform and
/// action. Match the original SourceController::resolve quality fallback:
/// selected preference, then 320k, then first supported declared quality.
#[cfg(test)]
fn gate_declared_event(initialized: &Value, event: Value) -> Result<Value> {
    gate_declared_event_mode(initialized, event, false)
}
fn gate_declared_event_mode(initialized: &Value, mut event: Value, exact_quality: bool) -> Result<Value> {
    let (source, action) = validate_event_shape(&event)?;
    let declared = parse_declarations(initialized)?;
    let provider = declared
        .iter()
        .find(|d| d.platform == source)
        .ok_or(HostError::Rejected)?;
    if !provider.actions.iter().any(|a| a == action) {
        return Err(HostError::Rejected);
    }
    let kind = if action == "musicUrl" {
        let requested = event["info"]["type"].as_str().ok_or(HostError::Protocol)?;
        // Real Kugou metadata contains exact per-song quality hashes. Do not
        // dispatch a declared quality that the typed song metadata lacks.
        let available=if source=="kg"&&event.pointer("/info/musicInfo/hash").and_then(Value::as_str).is_some_and(crate::catalog_fields::kugou_hash){
            Some(event.pointer("/info/musicInfo/types").and_then(Value::as_array).ok_or(HostError::Protocol)?.iter().filter_map(|v|{
                let name=v["type"].as_str()?;let hash=v["hash"].as_str()?;
                crate::catalog_fields::kugou_hash(hash).then_some(name)
            }).collect::<HashSet<_>>())
        } else if source == "tx" {
            // The public QQ catalog supplies actual nonzero file sizes per quality.
            let types = event.pointer("/info/musicInfo/types").and_then(Value::as_array)
                .ok_or(HostError::Protocol)?;
            Some(types.iter().filter_map(|v| {
                let name = v["type"].as_str()?;
                (v["size"].as_u64()? > 0).then_some(name)
            }).collect::<HashSet<_>>())
        } else { None };
        let supported=|q:&String|available.as_ref().is_none_or(|a|a.contains(q.as_str()));
        provider
            .qualities
            .iter().filter(|q|supported(q))
            .find(|q| q.as_str() == requested)
            .or_else(|| (!exact_quality).then(|| provider.qualities.iter().filter(|q|supported(q)).find(|q| q.as_str() == "320k")).flatten())
            .or_else(|| (!exact_quality).then(|| provider.qualities.iter().find(|q|supported(q))).flatten())
            .ok_or(HostError::Rejected)?
            .clone()
    } else {
        action.to_owned()
    };
    event["info"]["type"] = Value::String(kind);
    Ok(event)
}

pub struct ApprovedResult {
    pub value: Value,
    pub broker: std::sync::Arc<super::lx_https::ApprovedHttpsBroker>,
}

pub struct Session {
    _child: HostChild,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    broker: std::sync::Arc<dyn SourceHostTransport>,
    deadline: Instant,
    jobs: JoinSet<(String, Value)>,
    live: HashMap<String, AbortHandle>,
    live_http: HashSet<String>,
    events: usize,
    seen: HashSet<String>,
    update_received: bool,
}

impl Session {
    async fn next(&mut self) -> Result<Value> {
        let mut frame = Vec::new();
        let n = timeout_at(
            self.deadline,
            (&mut self.output)
                .take((MAX_FRAME + 1) as u64)
                .read_until(b'\n', &mut frame),
        )
        .await
        .map_err(|_| HostError::Timeout)?
        .map_err(|_| HostError::Protocol)?;
        if n == 0 || n > MAX_FRAME || frame.last() != Some(&b'\n') {
            return Err(HostError::Protocol);
        }
        self.events += 1;
        if self.events > MAX_EVENTS {
            return Err(HostError::Limit);
        }
        serde_json::from_slice(&frame).map_err(|_| HostError::Protocol)
    }

    async fn send(&mut self, packet: Value) -> Result<()> {
        let mut bytes = serde_json::to_vec(&packet).map_err(|_| HostError::Protocol)?;
        if bytes.len() >= MAX_FRAME {
            return Err(HostError::Limit);
        }
        bytes.push(b'\n');
        timeout_at(self.deadline, self.input.write_all(&bytes))
            .await
            .map_err(|_| HostError::Timeout)?
            .map_err(|_| HostError::Protocol)
    }

    #[cfg(any(test, feature = "listenfree_source_smoke"))]
    pub async fn run_trusted_fixture(
        exe: &Path,
        broker: std::sync::Arc<dyn SourceHostTransport>,
        script: &str,
        event: Value,
    ) -> Result<Value> {
        Self::run_session(exe, broker, script, Some(event), false).await
    }

    /// Capture the user's explicitly selected script and exact current
    /// grant; launch only through the verified Windows LPAC Job wrapper.
    /// The executable is the app's packaged sibling, not a selected path
    /// or an environment-variable override. No Linux unsandboxed fallback.
    pub async fn run_approved(
        store: &Path,
        selection: &crate::source_store::SourceSelection,
        event: Value,
    ) -> Result<ApprovedResult> {
        Self::run_approved_session(store, selection, Some(event), false, None).await
    }
    /// Hot single-child runtime quality degradation: initializes the Windows LPAC
    /// child once and tries each supported quality in `qualities` order until one
    /// returns a validated public media URL.
    pub(crate) async fn run_approved_qualities(
        store: &Path,
        selection: &crate::source_store::SourceSelection,
        base_event: Value,
        qualities: &[&str],
    ) -> Result<ApprovedResult> {
        Self::run_approved_session(store, selection, Some(base_event), false, Some(qualities)).await
    }
    /// Explicit download specification must match the same isolated child's
    /// initialized declaration. Unlike playback, never silently replace a
    /// user's requested lossless or bitrate selection with another quality.
    pub(crate) async fn run_approved_exact(
        store: &Path,
        selection: &crate::source_store::SourceSelection,
        event: Value,
    ) -> Result<ApprovedResult> {
        Self::run_approved_session(store, selection, Some(event), true, None).await
    }
    /// The original source-manager reconnect action initializes a selected
    /// source but does not resolve, play or download a track.
    pub async fn probe_approved(
        store: &Path,
        selection: &crate::source_store::SourceSelection,
    ) -> Result<Vec<DeclaredSource>> {
        let result = Self::run_approved_session(store, selection, None, false, None).await?;
        parse_declarations(&result.value)
    }
    async fn run_approved_session(
        store: &Path,
        selection: &crate::source_store::SourceSelection,
        event: Option<Value>,
        exact_quality: bool,
        quality_chain: Option<&[&str]>,
    ) -> Result<ApprovedResult> {
        #[cfg(not(windows))]
        {
            let _ = (store, selection, event, exact_quality, quality_chain);
            Err(HostError::Launch)
        }
        #[cfg(windows)]
        {
            use super::lx_https::ApprovedHttpsBroker;
            use crate::source_store::ApprovedSource;
            let approved = ApprovedSource::capture_for_selection(store, selection)
                .map_err(|_| HostError::NetworkPolicy)?;
            let exe = std::env::current_exe()
                .map_err(|_| HostError::Launch)?
                .with_file_name("listenfree-sourcehost.exe");
            let md = std::fs::symlink_metadata(&exe).map_err(|_| HostError::Launch)?;
            use std::os::windows::fs::MetadataExt;
            if !md.is_file() || md.file_type().is_symlink() || md.file_attributes() & 0x400 != 0 {
                return Err(HostError::Launch);
            }
            let broker =
                std::sync::Arc::new(ApprovedHttpsBroker::from_grant(approved.grant().clone())?);
            let probe_updates = event.is_none()
                && crate::source_store::update_prompt_enabled(store, selection.digest())
                    .unwrap_or(false);
            let result = Self::run_session_inner(
                &exe,
                broker.clone(),
                approved.script(),
                event,
                exact_quality,
                quality_chain,
                probe_updates,
            )
            .await?;
            if !approved.grant().is_current() {
                return Err(HostError::NetworkPolicy);
            }
            Ok(ApprovedResult {
                value: result,
                broker,
            })
        }
    }

    #[cfg(any(test, feature = "listenfree_source_smoke"))]
    async fn run_session(
        exe: &Path,
        broker: std::sync::Arc<dyn SourceHostTransport>,
        script: &str,
        event: Option<Value>,
        exact_quality: bool,
    ) -> Result<Value> {
        let probe_updates = event.is_none();
        Self::run_session_inner(exe, broker, script, event, exact_quality, None, probe_updates).await
    }

    async fn run_session_inner(
        exe: &Path,
        broker: std::sync::Arc<dyn SourceHostTransport>,
        script: &str,
        event: Option<Value>,
        exact_quality: bool,
        quality_chain: Option<&[&str]>,
        probe_updates: bool,
    ) -> Result<Value> {
        if !exe.is_absolute() || script.len() > 1024 * 1024 {
            return Err(HostError::Limit);
        }
        clear_last_init_message();
        let action = event
            .as_ref()
            .map(validate_event_shape)
            .transpose()?
            .map(|(_, action)| action);
        broker.check_authorization()?;
        let deadline = Instant::now() + TOTAL_TIMEOUT;
        let permit = timeout_at(deadline, HOST_SLOTS.acquire())
            .await
            .map_err(|_| HostError::Timeout)?
            .map_err(|_| HostError::Launch)?;
        let mut command = Command::new(exe);
        // Suppress console window flash when launching the console-subsystem
        // listenfree-sourcehost.exe helper from the GUI app on Windows.
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        // Windows developer fixture goes through the real fail-closed wrapper.
        // Linux still runs only the trusted fixture; no real script is enabled.
        #[cfg(windows)]
        let nonce = {
            use rand::TryRngCore;
            let mut bytes = [0u8; 16];
            rand::rngs::OsRng
                .try_fill_bytes(&mut bytes)
                .map_err(|_| HostError::Launch)?;
            let nonce: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            command.arg("--sandboxed").arg(&nonce);
            nonce
        };
        let child = command
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| HostError::Launch)?;
        let mut owner = HostChild {
            child: Some(child),
            #[cfg(windows)]
            nonce,
        };
        let child = owner.child.as_mut().ok_or(HostError::Launch)?;
        let input = child.stdin.take().ok_or(HostError::Launch)?;
        let output = BufReader::new(child.stdout.take().ok_or(HostError::Launch)?);
        let mut s = Self {
            _child: owner,
            input,
            output,
            broker,
            deadline,
            jobs: JoinSet::new(),
            live: HashMap::new(),
            live_http: HashSet::new(),
            events: 0,
            seen: HashSet::new(),
            update_received: false,
        };
        let hello = s.next().await?;
        if hello["type"] != "hello" || hello["protocol"] != 1 {
            return Err(HostError::Protocol);
        }
        // An older worker accepting unknown CLI args is not proof of isolation.
        #[cfg(windows)]
        if hello["isolation"] != "windows-lpac-job" {
            return Err(HostError::Launch);
        }
        s.broker.check_authorization()?;
        s.send(json!({"type":"load","script":script})).await?;
        let initialized = s.drive(true, None, probe_updates || event.is_some()).await?;
        s.broker.check_authorization()?;
        if probe_updates && event.is_none() && !s.update_received && !s.live.is_empty() {
            // Publish the initialized declarations immediately. The same
            // authenticated child and slot, not a second unchecked process,
            // can finish its startup HTTP/timer callbacks in the background.
            // A nonresponding version server must not make a valid source
            // appear disconnected or delay the next song.
            tokio::spawn(async move {
                let _permit = permit;
                s.finish_probe_updates().await;
            });
            return Ok(initialized);
        }
        let _permit = permit;
        let result = if let Some(event) = event {
            s.prepare_resolver_startup().await?;
            if action == Some("musicUrl")
                && let Some(chain) = quality_chain
            {
                let qualities = ordered_fallback_qualities(&initialized, &event, chain)?;
                let mut resolved = None;
                let mut last_err = HostError::Rejected;
                for (idx, quality) in qualities.into_iter().enumerate() {
                    let mut attempt = event.clone();
                    attempt["info"]["type"] = Value::String(quality);
                    let call_id = format!("resolve-{}", idx + 1);
                    s.broker.check_authorization()?;
                    s.send(json!({"type":"call","id":call_id,"event":attempt}))
                        .await?;
                    match s.drive(false, Some(&call_id), false).await {
                        Ok(value) => {
                            s.broker.check_authorization()?;
                            match value
                                .as_str()
                                .ok_or(HostError::Protocol)
                                .and_then(|url| s.broker.validate_result_url(url))
                            {
                                Ok(()) => {
                                    resolved = Some(value);
                                    break;
                                }
                                Err(err) => {
                                    last_err = err;
                                    if matches!(err, HostError::NetworkPolicy) {
                                        break;
                                    }
                                }
                            }
                        }
                        Err(HostError::Rejected) => {
                            last_err = HostError::Rejected;
                        }
                        Err(err) => {
                            last_err = err;
                            break;
                        }
                    }
                }
                resolved.ok_or(last_err)?
            } else {
                let event = gate_declared_event_mode(&initialized, event, exact_quality)?;
                s.broker.check_authorization()?;
                s.send(json!({"type":"call","id":"resolve-1","event":event}))
                    .await?;
                let result = s.drive(false, Some("resolve-1"), false).await?;
                s.broker.check_authorization()?;
                match action {
                    Some("musicUrl" | "pic") => s
                        .broker
                        .validate_result_url(result.as_str().ok_or(HostError::Protocol)?)?,
                    Some("lyric") if result["lyric"].is_string() => {}
                    _ => return Err(HostError::Protocol),
                }
                result
            }
        } else {
            initialized
        };
        s.shutdown().await?;
        s.broker.check_authorization()?;
        Ok(result)
    }

    async fn shutdown(&mut self) -> Result<()> {
        self.jobs.abort_all();
        self.live.clear();
        self.live_http.clear();
        self.send(json!({"type":"shutdown"})).await?;
        let status = timeout_at(self.deadline, self._child.wait())
            .await
            .map_err(|_| HostError::Timeout)?
            .map_err(|_| HostError::Protocol)?;
        if !status.success() {
            return Err(HostError::Protocol);
        }
        Ok(())
    }

    async fn finish_probe_updates(&mut self) {
        // All work is still subject to the original whole-session deadline,
        // event/pending-job limits, and the grant check at every boundary.
        // Expiry or an error here is best effort, not a new init failure.
        let original_deadline = self.deadline;
        self.deadline = original_deadline.min(Instant::now() + PROBE_UPDATE_TIMEOUT);
        while !self.live.is_empty() && !self.update_received {
            if !matches!(self.reply_to_next_job_before(self.deadline).await, Ok(true))
                || self.drive(false, None, true).await.is_err()
            {
                break;
            }
        }
        // Allow a short clean shutdown even when the update tail consumed
        // its budget, without extending the original session deadline.
        self.deadline = original_deadline.min(Instant::now() + Duration::from_secs(1));
        let _ = self.shutdown().await;
    }

    async fn prepare_resolver_startup(&mut self) -> Result<()> {
        let wait_deadline = self.deadline.min(Instant::now() + RESOLVER_STARTUP_WAIT);
        while !self.live_http.is_empty() {
            if !self.reply_to_next_job_before(wait_deadline).await? {
                break;
            }
            // Consume the entire callback turn to idle, including any
            // chained requests. A soft wait expiry never interrupts an IPC
            // frame; the usual hard session deadline still applies there.
            self.drive(false, None, true).await?;
            if Instant::now() >= wait_deadline {
                break;
            }
        }
        Ok(())
    }

    async fn reply_to_next_job_before(&mut self, wait_deadline: Instant) -> Result<bool> {
        // Await a real HTTP/timer completion, ignoring canceled jobs.
        // false means no reply was sent before this *wait* deadline;
        // the caller can safely start a media call without desyncing IPC.
        loop {
            if self.live.is_empty() || Instant::now() >= wait_deadline {
                return Ok(false);
            }
            let done = match timeout_at(wait_deadline, self.jobs.join_next()).await {
                Ok(Some(done)) => done,
                Ok(None) => return Err(HostError::Rejected),
                Err(_) => return Ok(false),
            };
            if let Ok((id, response)) = done
                && self.live.remove(&id).is_some()
            {
                self.live_http.remove(&id);
                self.broker.check_authorization()?;
                self.send(response).await?;
                return Ok(true);
            }
        }
    }

    async fn drive(
        &mut self,
        initializing: bool,
        expected_call_id: Option<&str>,
        allow_startup_tail: bool,
    ) -> Result<Value> {
        let startup_turn = !initializing && expected_call_id.is_none();
        let mut terminal: Option<Result<Value>> = None;
        loop {
            let packet = self.next().await?;
            match packet["type"].as_str() {
                Some("idle") => {
                    if let Some(result) = terminal.take() {
                        return result;
                    }
                    if startup_turn {
                        return Ok(Value::Null);
                    }
                    // At idle the child awaits a parent response.
                    if self.live.is_empty() {
                        return Err(HostError::Rejected);
                    }
                    if !self.reply_to_next_job_before(self.deadline).await? {
                        return Err(HostError::Timeout);
                    }
                }
                Some("initialized") if initializing && terminal.is_none() => {
                    terminal = Some(Ok(packet["data"].clone()))
                }
                Some("init_failed") if initializing => {
                    if let Some(msg) = packet["message"].as_str() {
                        record_last_init_message(msg);
                    }
                    return Err(HostError::Rejected);
                }
                Some("result")
                    if !initializing
                        && expected_call_id.is_some_and(|id| packet["id"] == id)
                        && terminal.is_none() =>
                {
                    terminal = Some(Ok(packet["value"].clone()))
                }
                Some("error")
                    if !initializing
                        && expected_call_id.is_some_and(|id| packet["id"] == id)
                        && terminal.is_none() =>
                {
                    // Drain pending background jobs and wait for the trailing `idle`
                    // frame so the caller can issue a fallback quality on the same child.
                    self.jobs.abort_all();
                    self.live.clear();
                    self.live_http.clear();
                    terminal = Some(Err(HostError::Rejected));
                }
                Some("error" | "fatal") => return Err(HostError::Rejected),
                Some("update_available") => {
                    if !self.update_received {
                        self.update_received = true;
                        if let Some(log) = packet["log"].as_str()
                            && let Some(alert) = crate::source_store::SourceUpdateAlert::new(log, packet["updateUrl"].as_str())
                        {
                            // The handshake/approved bytes already precede
                            // drive(). Original updateAlert can be the reason
                            // a broken source cannot even finish inited.
                            self.broker.check_authorization()?;
                            self.broker.update_alert(alert);
                        }
                    }
                }
                Some("http_cancel" | "timer_cancel") => {
                    let id = packet["id"].as_str().ok_or(HostError::Protocol)?;
                    if let Some(job) = self.live.remove(id) {
                        self.live_http.remove(id);
                        job.abort();
                    }
                }
                Some("http_request" | "timer_set") => {
                    // Only the initialization tail may start new work
                    // after a terminal event. Media result/error still
                    // cuts off any subsequent unrelated requests.
                    if terminal.is_some() && !(initializing && allow_startup_tail) {
                        continue;
                    }
                    let optional_startup = startup_turn || (initializing && terminal.is_some());
                    // Preserve room for actual resolver work; a host that
                    // starts many optional jobs after inited cannot consume
                    // all the per-session pending slots or reject a valid init.
                    if optional_startup && self.live.len() >= MAX_STARTUP_PENDING {
                        continue;
                    }
                    if self.live.len() >= MAX_PENDING {
                        return Err(HostError::Limit);
                    }
                    let id = packet["id"]
                        .as_str()
                        .filter(|s| {
                            !s.is_empty()
                                && s.len() <= 128
                                && s.bytes().all(|b| b.is_ascii_alphanumeric())
                        })
                        .ok_or(HostError::Protocol)?
                        .to_owned();
                    if !self.seen.insert(id.clone()) {
                        return Err(HostError::Protocol);
                    }
                    if packet["type"] == "http_request" {
                        self.live_http.insert(id.clone());
                    }
                    let job_id = id.clone();
                    let broker = self.broker.clone();
                    let task = self.jobs.spawn(async move {
                        let reply = if packet["type"] == "timer_set" {
                            let millis = packet["delay_ms"].as_u64().unwrap_or(60_000).min(60_000);
                            tokio::time::sleep(Duration::from_millis(millis)).await;
                            json!({"type":"timer_fire","id":job_id})
                        } else {
                            match broker.request(packet).await {
                                Ok(packet) => {
                                    json!({"type":"http_response","id":job_id,"packet":packet})
                                }
                                Err(_) => json!({"type":"http_response","id":job_id,"error":true}),
                            }
                        };
                        (job_id, reply)
                    });
                    self.live.insert(id, task);
                }
                _ => return Err(HostError::Protocol),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn endpoint_policy_uses_exact_loopback_origin() {
        let broker = FixtureBroker::new("http://127.0.0.1:34117/").unwrap();
        assert!(broker.url("http://127.0.0.1:34117/resolve").is_ok());
        for bad in [
            "https://127.0.0.1:34117/a",
            "http://127.0.0.1:34118/a",
            "http://user@127.0.0.1:34117/a",
            "http://localhost:34117/a",
            "file:///etc/passwd",
            "http://127.0.0.1:34117/a#fragment",
        ] {
            assert_eq!(broker.url(bad), Err(HostError::NetworkPolicy));
        }
    }

    /// Actual QuickJS child, only a synthetic local fixture; no external network
    /// or execution of a user script. The permission is persisted just as the UI
    /// would persist it, and the broker verifies it on every results boundary.
    #[tokio::test]
    async fn actual_child_uses_exact_granted_script_and_rejects_retired_generation() {
        use crate::online_sources::lx_https::ApprovedHttpsBroker;
        use crate::source_store::{ApprovedSource, PendingSource, approve_origins, revoke_origins};
        use std::sync::Arc;
        let exe = std::fs::canonicalize(
            std::env::var_os("LISTENFREE_TEST_SOURCEHOST").expect("build the pinned child first"),
        )
        .unwrap();
        let path = std::env::temp_dir().join(format!(
            "lf-approved-runtime-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        std::fs::create_dir(&path).unwrap();
        let fixture = path.join("synthetic.js");
        let store = path.join("store");
        let script = r#"lx.on('request', e => e.action === 'lyric'
            ? Promise.resolve({lyric:'[00:00.00]Synthetic authorized'})
            : Promise.resolve('https://example.com/synthetic.flac'));
            lx.send('inited',{sources:{kw:{name:'Synthetic',type:'music',actions:['musicUrl','lyric'],qualitys:['flac']}}});"#;
        std::fs::write(&fixture, script).unwrap();
        let record = PendingSource::inspect(&fixture)
            .unwrap()
            .import(&store)
            .unwrap();
        let origins = vec!["https://example.com".to_owned()];
        approve_origins(&store, &record.digest, &origins).unwrap();
        let approved = ApprovedSource::capture_with_origins(&store, &record.digest).unwrap();
        let broker = Arc::new(ApprovedHttpsBroker::from_grant(approved.grant().clone()).unwrap());
        let event = json!({"action":"musicUrl","source":"kw","info":{"type":"flac","musicInfo":{"id":"synthetic"}}});
        let result =
            Session::run_trusted_fixture(&exe, broker.clone(), approved.script(), event.clone())
                .await
                .unwrap();
        assert_eq!(result.as_str(), Some("https://example.com/synthetic.flac"));
        revoke_origins(&store, &record.digest).unwrap();
        approve_origins(&store, &record.digest, &origins).unwrap();
        assert_eq!(
            Session::run_trusted_fixture(&exe, broker, approved.script(), event).await,
            Err(HostError::NetworkPolicy)
        );
        std::fs::remove_dir_all(path).unwrap();
    }

    /// Actual synthetic child updateAlert -> trusted broker -> same-profile
    /// mailbox, no external HTTP requests or execution of user content.
    #[tokio::test]
    async fn actual_child_source_update_alert_is_not_an_automatic_request() {
        use crate::online_sources::lx_https::ApprovedHttpsBroker;
        use crate::source_store::{ApprovedSource, PendingSource, approve_origins, select_source,
            current_selection, pending_update_notice, acknowledge_update_notice, set_update_prompt};
        use std::sync::Arc;
        let exe = std::fs::canonicalize(std::env::var_os("LISTENFREE_TEST_SOURCEHOST").expect("build the pinned child first")).unwrap();
        let path = std::env::temp_dir().join(format!("lf-source-alert-{}-{}", std::process::id(), rand::random::<u64>()));
        std::fs::create_dir(&path).unwrap();
        let fixture = path.join("synthetic.js");
        let store = path.join("store");
        let script = r#"/** @name Fixture */
            lx.on('request', e => Promise.resolve({lyric:'[00:00.00]Synthetic'}));
            lx.send(lx.EVENT_NAMES.updateAlert,{log:'Synthetic update',updateUrl:'https://example.com/release'});
            lx.send('inited',{sources:{kw:{name:'Synthetic',type:'music',actions:['lyric'],qualitys:['flac']}}});"#;
        std::fs::write(&fixture, script).unwrap();
        let digest = PendingSource::inspect(&fixture).unwrap().import(&store).unwrap().digest;
        approve_origins(&store, &digest, &["https://example.com".into()]).unwrap();
        select_source(&store, &digest).unwrap();
        let token = current_selection(&store).unwrap().unwrap();
        let approved = ApprovedSource::capture_for_selection(&store, &token).unwrap();
        let broker = Arc::new(ApprovedHttpsBroker::from_grant(approved.grant().clone()).unwrap());
        let event = json!({"action":"lyric","source":"kw","info":{"type":"lyric","musicInfo":{"id":"synthetic"}}});
        set_update_prompt(&store, &digest, false).unwrap();
        Session::run_trusted_fixture(&exe, broker.clone(), approved.script(), event.clone()).await.unwrap();
        assert!(pending_update_notice(&store).unwrap().is_none());
        set_update_prompt(&store, &digest, true).unwrap();
        let undeclared = json!({"action":"musicUrl","source":"kw","info":{"type":"flac","musicInfo":{"id":"synthetic"}}});
        // The initialized source announces an update but lacks this media
        // action: the original popup must still be delivered.
        assert!(Session::run_trusted_fixture(&exe, broker.clone(), approved.script(), undeclared).await.is_err());
        let notice = pending_update_notice(&store).unwrap().unwrap();
        assert_eq!(notice.log, "Synthetic update");
        assert_eq!(notice.url.as_deref(), Some("https://example.com/release"));
        assert_eq!(acknowledge_update_notice(&store, &notice.id, false).unwrap(), None);
        Session::run_trusted_fixture(&exe, broker, approved.script(), event).await.unwrap();
        assert!(pending_update_notice(&store).unwrap().is_none());
        // A second synthetic source announces that it needs an update
        // instead of completing inited. The owner still needs the notice.
        std::fs::write(&fixture, r#"lx.send('updateAlert',{log:'Upgrade required',updateUrl:'https://example.com/release'});"#).unwrap();
        let broken = PendingSource::inspect(&fixture).unwrap().import(&store).unwrap();
        approve_origins(&store, &broken.digest, &["https://example.com".into()]).unwrap();
        select_source(&store, &broken.digest).unwrap();
        let token = current_selection(&store).unwrap().unwrap();
        let approved = ApprovedSource::capture_for_selection(&store, &token).unwrap();
        let broker = Arc::new(ApprovedHttpsBroker::from_grant(approved.grant().clone()).unwrap());
        let event = json!({"action":"lyric","source":"kw","info":{"type":"lyric","musicInfo":{"id":"synthetic"}}});
        assert!(Session::run_trusted_fixture(&exe, broker, approved.script(), event).await.is_err());
        let notice = pending_update_notice(&store).unwrap().unwrap();
        assert_eq!(notice.log, "Upgrade required");
        std::fs::remove_dir_all(path).unwrap();
    }

    // A selected source may return inited before fetching a version document.
    // This broker simulates network completion, but its authorization and
    // mailbox output use the production broker and real selection generation.
    struct StartupBroker {
        authorized: super::super::lx_https::ApprovedHttpsBroker,
        release_version: tokio::sync::Notify,
        requested_version: tokio::sync::Notify,
    }
    #[async_trait::async_trait]
    impl SourceHostTransport for StartupBroker {
        fn check_authorization(&self) -> Result<()> {
            self.authorized.check_authorization()
        }
        fn validate_result_url(&self, url: &str) -> Result<()> {
            self.authorized.validate_result_url(url)
        }
        fn update_alert(&self, alert: crate::source_store::SourceUpdateAlert) {
            self.authorized.update_alert(alert);
        }
        async fn request(&self, packet: Value) -> Result<Value> {
            self.check_authorization()?;
            let url = packet["url"].as_str().ok_or(HostError::Protocol)?;
            self.validate_result_url(url)?;
            match url {
                "https://example.com/offline" => Err(HostError::Rejected),
                "https://example.com/version" => {
                    self.requested_version.notify_one();
                    self.release_version.notified().await;
                    self.check_authorization()?;
                    Ok(json!({"response":{"statusCode":200},
                        "body":{"log":"Synthetic newer version","url":"https://example.com/release"}}))
                }
                "https://example.com/state" => {
                    tokio::time::sleep(Duration::from_millis(30)).await;
                    self.check_authorization()?;
                    Ok(json!({"response":{"statusCode":200},"body":{"ready":true}}))
                }
                "https://example.com/maintenance" => std::future::pending().await,
                _ => Err(HostError::NetworkPolicy),
            }
        }
    }

    fn startup_broker(grant: crate::source_store::SourceGrant) -> std::sync::Arc<StartupBroker> {
        std::sync::Arc::new(StartupBroker {
            authorized: super::super::lx_https::ApprovedHttpsBroker::from_grant(grant).unwrap(),
            release_version: tokio::sync::Notify::new(),
            requested_version: tokio::sync::Notify::new(),
        })
    }

    #[tokio::test]
    async fn probe_returns_declarations_before_async_update_and_delivers_notice() {
        use crate::source_store::{ApprovedSource, PendingSource, acknowledge_update_notice,
            current_selection, pending_update_notice, select_source};
        let exe = std::fs::canonicalize(std::env::var_os("LISTENFREE_TEST_SOURCEHOST")
            .expect("build the pinned child first")).unwrap();
        let temp = meliora_test_support::TestDir::new("lf-async-update");
        let fixture = temp.path().join("synthetic.js");
        let store = temp.path().join("store");
        let script = r#"/* @name Synthetic */
            lx.on('request',()=>{throw Error('probe must never request a track')});
            lx.send('inited',{sources:{wy:{type:'music',actions:['lyric'],qualitys:[]}}});
            const get = url => new Promise((resolve,reject) =>
                lx.request(url,(error,response,body) => error ? reject(error) : resolve(body)));
            Promise.any([get('https://example.com/offline'),get('https://example.com/version')])
                .then(body => setTimeout(() => lx.send('updateAlert',{
                    log:body.log,updateUrl:body.url}),10));
            setInterval(()=>{},60000);"#;
        std::fs::write(&fixture, script).unwrap();
        let digest = PendingSource::inspect(&fixture).unwrap().import(&store).unwrap().digest;
        select_source(&store, &digest).unwrap();
        let token = current_selection(&store).unwrap().unwrap();
        let approved = ApprovedSource::capture_for_selection(&store, &token).unwrap();
        let broker = startup_broker(approved.grant().clone());
        // The version response is deliberately withheld until AFTER probe
        // returns, so successful initialization cannot be conditional on it.
        let initialized = Session::run_session(&exe, broker.clone(), approved.script(), None, false)
            .await.unwrap();
        assert_eq!(parse_declarations(&initialized).unwrap()[0].platform, "wy");
        assert!(pending_update_notice(&store).unwrap().is_none());
        tokio::time::timeout(Duration::from_secs(2), broker.requested_version.notified())
            .await.unwrap();
        broker.release_version.notify_one();
        let notice = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                if let Some(notice) = pending_update_notice(&store).unwrap() { break notice; }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await.unwrap();
        assert_eq!(notice.log, "Synthetic newer version");
        assert_eq!(notice.url.as_deref(), Some("https://example.com/release"));
        assert_eq!(acknowledge_update_notice(&store, &notice.id, true).unwrap(),
            Some("https://example.com/release".into()));
        assert!(pending_update_notice(&store).unwrap().is_none());

        // Reconnecting a disabled source must not run an optional update tail.
        crate::source_store::set_update_prompt(&store, &digest, false).unwrap();
        let disabled = startup_broker(approved.grant().clone());
        Session::run_session_inner(&exe, disabled.clone(), approved.script(), None, false, None, false)
            .await.unwrap();
        assert!(tokio::time::timeout(Duration::from_millis(100), disabled.requested_version.notified())
            .await.is_err());
        assert!(pending_update_notice(&store).unwrap().is_none());
    }

    #[tokio::test]
    async fn fresh_resolver_services_startup_http_without_waiting_on_maintenance() {
        use crate::source_store::{ApprovedSource, PendingSource, current_selection, select_source};
        let exe = std::fs::canonicalize(std::env::var_os("LISTENFREE_TEST_SOURCEHOST")
            .expect("build the pinned child first")).unwrap();
        let temp = meliora_test_support::TestDir::new("lf-resolver-startup");
        let fixture = temp.path().join("synthetic.js");
        let store = temp.path().join("store");
        let script = r#"let ready=false;
            lx.on('request',()=> {
                if(!ready) throw Error('startup HTTP state missing');
                return {lyric:'Synthetic text'};
            });
            lx.send('inited',{sources:{wy:{type:'music',actions:['lyric'],qualitys:[]}}});
            lx.request('https://example.com/state',(error,response,body)=>{
                if(!error && body.ready) ready=true;
            });
            lx.request('https://example.com/maintenance',()=>{});
            setInterval(()=>{},60000);"#;
        std::fs::write(&fixture, script).unwrap();
        let digest = PendingSource::inspect(&fixture).unwrap().import(&store).unwrap().digest;
        select_source(&store, &digest).unwrap();
        let token = current_selection(&store).unwrap().unwrap();
        let approved = ApprovedSource::capture_for_selection(&store, &token).unwrap();
        let broker = startup_broker(approved.grant().clone());
        let event = json!({"action":"lyric","source":"wy","info":{"type":"lyric","musicInfo":{"id":"synthetic"}}});
        // Maintenance never responds. The resolver must still get its
        // required startup state and finish within the existing host deadline.
        assert_eq!(Session::run_trusted_fixture(&exe, broker, approved.script(), event)
            .await.unwrap(), json!({"lyric":"Synthetic text"}));
    }

    #[tokio::test]
    async fn actual_child_resolves_real_http_and_rejects_other_origins() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            sync::{
                Arc,
                atomic::{AtomicBool, AtomicUsize, Ordering},
            },
            thread,
        };
        let exe =
            std::env::var_os("LISTENFREE_TEST_SOURCEHOST").expect("build the pinned child first");
        let exe = std::fs::canonicalize(exe).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let hits = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let server = {
            let (hits, stop, base) = (hits.clone(), stop.clone(), base.clone());
            thread::spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((mut c, _)) => {
                            // Winsock inherits the nonblocking listener mode. Do not
                            // mistake a not-yet-arrived request for a redirect.
                            c.set_nonblocking(false).unwrap();
                            c.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
                            c.set_write_timeout(Some(Duration::from_secs(1))).unwrap();
                            let mut head = Vec::new();
                            let mut tmp = [0; 512];
                            while !head.ends_with(b"\r\n\r\n") && head.len() < 8192 {
                                let n = c.read(&mut tmp).unwrap_or(0);
                                if n == 0 {
                                    break;
                                }
                                head.extend_from_slice(&tmp[..n]);
                            }
                            let text = String::from_utf8_lossy(&head);
                            if text.starts_with("GET /resolve ") {
                                hits.fetch_add(1, Ordering::AcqRel);
                                let body = json!({"url":format!("{base}/track.flac")}).to_string();
                                let _ = write!(
                                    c,
                                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                    body.len()
                                );
                            } else {
                                let _ = write!(
                                    c,
                                    "HTTP/1.1 302 Found\r\nLocation: {base}/resolve\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                                );
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(2))
                        }
                        Err(_) => break,
                    }
                }
            })
        };
        struct Guard(Arc<AtomicBool>, Option<thread::JoinHandle<()>>);
        impl Drop for Guard {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
                self.1.take().unwrap().join().unwrap();
            }
        }
        let _guard = Guard(stop, Some(server));
        let broker = FixtureBroker::new(&format!("{base}/")).unwrap();
        let event = json!({"source":"kw","action":"musicUrl","info":{"type":"flac","musicInfo":{"id":"synthetic-1"}}});
        let script = |path: &str| {
            format!(
                r#"lx.on('request',()=>new Promise((resolve,reject)=>{{setTimeout(()=>lx.request({},{{headers:{{'X-LF-Test':'flac'}}}},(e,r,b)=>{{if(e)reject(e);else if(r.statusCode!==200||!Buffer.isBuffer(r.raw))reject(Error('bad response'));else resolve(b.url)}}),4)}}));lx.send('inited',{{sources:{{kw:{{name:'Synthetic',type:'music',actions:['musicUrl'],qualitys:['flac']}}}}}});"#,
                json!(format!("{base}{path}"))
            )
        };
        assert_eq!(
            Session::run_trusted_fixture(
                &exe,
                std::sync::Arc::new(broker.clone()),
                &script("/resolve"),
                event.clone()
            )
            .await
            .unwrap(),
            json!(format!("{base}/track.flac"))
        );
        assert_eq!(
            Session::run_trusted_fixture(
                &exe,
                std::sync::Arc::new(broker.clone()),
                &script("/redirect"),
                event.clone()
            )
            .await,
            Err(HostError::Rejected)
        );
        let denied = script("/resolve").replace(&base, "http://127.0.0.1:1");
        assert_eq!(
            Session::run_trusted_fixture(&exe, std::sync::Arc::new(broker), &denied, event).await,
            Err(HostError::Rejected)
        );
        assert_eq!(hits.load(Ordering::Acquire), 1);
    }
}

#[cfg(all(test, not(windows)))]
#[tokio::test]
async fn real_sources_never_launch_on_unsandboxed_linux() {
    let selection: crate::source_store::SourceSelection =
        serde_json::from_value(serde_json::json!({"digest":"fixture","activation":"fixture"}))
            .unwrap();
    let result = Session::run_approved(
        std::path::Path::new("/nonexistent"),
        &selection,
        serde_json::json!({"action":"musicUrl"}),
    )
    .await;
    assert!(matches!(result, Err(HostError::Launch)));
}

#[cfg(test)]
#[test]
fn declaration_allowlist_discards_untrusted_metadata() {
    let v = json!({"sources":{"kw":{"type":"music","name":"private","actions":["musicUrl","unknown"],"qualitys":["flac","token"]}}});
    assert_eq!(
        parse_declarations(&v).unwrap(),
        vec![DeclaredSource {
            platform: "kw".into(),
            actions: vec!["musicUrl".into()],
            qualities: vec!["flac".into()]
        }]
    );
    assert!(
        parse_declarations(
            &json!({"sources":{"evil":{"type":"music","actions":[],"qualitys":[]}}})
        )
        .is_err()
    );
    // Real LX scripts often include auxiliary/extra platform keys and `local` without `qualitys`.
    let real_world = json!({"sources":{
        "kw":{"type":"music","name":"Kuwo","actions":["musicUrl"],"qualitys":["flac","320k"]},
        "local":{"type":"music","name":"Local","actions":["musicUrl","lyric"]},
        "extra_platform":{"type":"music","name":"Other","actions":["musicUrl"],"qualitys":["128k"]}
    }});
    let parsed = parse_declarations(&real_world).unwrap();
    assert_eq!(parsed.len(), 2);
    assert!(parsed.iter().any(|d| d.platform == "kw" && d.qualities == vec!["flac", "320k"]));
    assert!(parsed.iter().any(|d| d.platform == "local" && d.qualities.is_empty()));
}

#[cfg(test)]
#[tokio::test]
async fn real_child_tolerates_post_init_update_check_extra_platforms_late_error_and_gz() {
    use std::sync::Arc;
    let exe = std::fs::canonicalize(
        std::env::var_os("LISTENFREE_TEST_SOURCEHOST").expect("build the pinned child first"),
    )
    .unwrap();
    let broker = Arc::new(FixtureBroker::new("http://127.0.0.1:34119/").unwrap());
    // 1. Extra platform key + `local` without `qualitys` + post-inited http_request/timer + late throw.
    let script = r#"/*
 * @name RealWorldCompat
 * @version 1.0
 */
lx.on('request', () => Promise.resolve('http://127.0.0.1:34119/track.flac'));
lx.send('inited', {
    status: true,
    sources: {
        kw: { type: 'music', actions: ['musicUrl'], qualitys: ['flac'] },
        local: { type: 'music', actions: ['musicUrl', 'lyric'] },
        bd: { type: 'music', actions: ['musicUrl'], qualitys: ['128k'] }
    }
});
// Background check-update & timer after inited, plus a non-fatal late exception:
lx.request('http://127.0.0.1:34119/check-update', () => {});
setTimeout(() => {}, 5000);
throw new Error('late non-fatal error after inited');"#;
    let init = Session::run_session(&exe, broker.clone(), script, None, false)
        .await
        .unwrap();
    let declared = parse_declarations(&init).unwrap();
    assert!(declared.iter().any(|d| d.platform == "kw"));
    assert!(declared.iter().any(|d| d.platform == "local"));
    assert!(!declared.iter().any(|d| d.platform == "bd"));

    let event = json!({"source":"kw","action":"musicUrl","info":{"type":"flac","musicInfo":{"id":"1","source":"kw"}}});
    let resolved = Session::run_session(&exe, broker, script, Some(event), false)
        .await
        .unwrap();
    assert_eq!(resolved, json!("http://127.0.0.1:34119/track.flac"));
}
#[cfg(all(test, not(windows)))]
#[tokio::test]
async fn trusted_child_initialization_declares_capabilities_without_track_request() {
    let Some(exe) = std::env::var_os("LISTENFREE_TEST_SOURCEHOST") else {
        return;
    };
    let exe = std::path::PathBuf::from(exe);
    let broker = std::sync::Arc::new(FixtureBroker::new("http://127.0.0.1:12345").unwrap());
    let script = r#"lx.on('request',()=>{throw new Error('track request forbidden in probe')});lx.send('inited',{sources:{kw:{name:'Synthetic',type:'music',actions:['musicUrl'],qualitys:['flac']}}});"#;
    let value = Session::run_session(&exe, broker, script, None, false)
        .await
        .unwrap();
    let declared = parse_declarations(&value).unwrap();
    assert_eq!(declared[0].platform, "kw");
    assert_eq!(declared[0].qualities, vec!["flac"]);
}

#[cfg(test)]
#[test]
fn declared_action_and_quality_match_original_controller() {
    let init = json!({"sources":{"kw":{"type":"music","actions":["musicUrl","lyric","musicUrl"],"qualitys":["flac24bit","128k","320k","128k","opaque"]}}});
    let event = |source: &str, action: &str, quality: &str| json!({"source":source,"action":action,"info":{"type":quality,"musicInfo":{"id":"123","source":source}}});
    assert_eq!(
        gate_declared_event(&init, event("kw", "musicUrl", "128k")).unwrap()["info"]["type"],
        "128k"
    );
    assert_eq!(
        gate_declared_event(&init, event("kw", "musicUrl", "flac")).unwrap()["info"]["type"],
        "320k"
    );
    let first = json!({"sources":{"kw":{"type":"music","actions":["musicUrl"],"qualitys":["flac24bit","128k"]}}});
    assert_eq!(
        gate_declared_event(&first, event("kw", "musicUrl", "flac")).unwrap()["info"]["type"],
        "flac24bit"
    );
    assert_eq!(
        gate_declared_event(&init, event("kw", "lyric", "128k")).unwrap()["info"]["type"],
        "lyric"
    );
    assert_eq!(
        gate_declared_event(&init, event("wy", "musicUrl", "flac")).unwrap_err(),
        HostError::Rejected
    );
    assert_eq!(
        gate_declared_event(&init, event("kw", "pic", "pic")).unwrap_err(),
        HostError::Rejected
    );
    assert_eq!(
        gate_declared_event(&init, event("kw", "musicUrl", "opaque")).unwrap_err(),
        HostError::Protocol
    );
    let mut mismatch = event("kw", "musicUrl", "flac");
    mismatch["info"]["musicInfo"]["source"] = json!("wy");
    assert_eq!(
        gate_declared_event(&init, mismatch).unwrap_err(),
        HostError::Protocol
    );
    let empty = json!({"sources":{"kw":{"type":"music","actions":["musicUrl"],"qualitys":[]}}});
    assert_eq!(
        gate_declared_event(&empty, event("kw", "musicUrl", "flac")).unwrap_err(),
        HostError::Rejected
    );
}

#[cfg(all(test, not(windows)))]
#[tokio::test]
async fn actual_child_receives_only_declared_action_and_fallback_quality() {
    let Some(exe) = std::env::var_os("LISTENFREE_TEST_SOURCEHOST") else {
        return;
    };
    // No network requests: result is a synthetic loopback reference, not media.
    let broker = std::sync::Arc::new(FixtureBroker::new("http://127.0.0.1:12345").unwrap());
    let script = r#"lx.on('request',e=>{if(e.source!=='kw'||e.action!=='musicUrl'||e.info.type!=='320k')throw Error('wrong declared request');return 'http://127.0.0.1:12345/synthetic.flac'});lx.send('inited',{sources:{kw:{type:'music',name:'Synthetic',actions:['musicUrl'],qualitys:['128k','320k']}}});"#;
    let event = json!({"source":"kw","action":"musicUrl","info":{"type":"flac","musicInfo":{"id":"123","source":"kw"}}});
    let result = Session::run_session(
        std::path::Path::new(&exe),
        broker.clone(),
        script,
        Some(event.clone()),
        false,
    )
    .await
    .unwrap();
    assert_eq!(
        result.as_str(),
        Some("http://127.0.0.1:12345/synthetic.flac")
    );
    let mut denied = event;
    denied["source"] = json!("wy");
    denied["info"]["musicInfo"]["source"] = json!("wy");
    assert_eq!(
        Session::run_session(std::path::Path::new(&exe), broker, script, Some(denied), false)
            .await
            .unwrap_err(),
        HostError::Rejected
    );
}


#[cfg(test)]
#[test]
fn download_quality_requires_exact_initialized_declaration() {
    let init = json!({"sources":{"kw":{"type":"music","actions":["musicUrl"],"qualitys":["192k","320k"]}}});
    let event = |quality: &str| json!({"source":"kw","action":"musicUrl","info":{"type":quality,"musicInfo":{"source":"kw","id":"123"}}});
    assert_eq!(gate_declared_event_mode(&init, event("192k"), true).unwrap()["info"]["type"], "192k");
    assert!(gate_declared_event_mode(&init, event("flac"), true).is_err());
    assert_eq!(gate_declared_event(&init,event("flac")).unwrap()["info"]["type"], "320k");
}

#[cfg(test)]
#[test]
fn kugou_declared_quality_is_intersected_with_real_track_hashes(){
    let init=json!({"sources":{"kg":{"type":"music","actions":["musicUrl"],"qualitys":["flac","320k","128k"]}}});let hash="0123456789abcdef0123456789abcdef";
    let event=json!({"source":"kg","action":"musicUrl","info":{"type":"flac","musicInfo":{"source":"kg","hash":hash,"types":[{"type":"128k","hash":hash},{"type":"320k","hash":hash}]}}});
    assert_eq!(gate_declared_event(&init,event.clone()).unwrap()["info"]["type"],"320k");assert!(gate_declared_event_mode(&init,event,true).is_err());
}
#[cfg(all(test,not(windows)))]
#[tokio::test]
async fn actual_kugou_child_receives_typed_hashes_and_valid_quality(){
    let Some(exe)=std::env::var_os("LISTENFREE_TEST_SOURCEHOST")else{return;};
    let broker=std::sync::Arc::new(FixtureBroker::new("http://127.0.0.1:12345").unwrap());
    let script=r#"lx.on('request',e=>{if(e.source!=='kg'||e.action!=='musicUrl'||e.info.type!=='320k'||e.info.musicInfo.hash!=='0123456789abcdef0123456789abcdef'||e.info.musicInfo.albumAudioId!=='81'||e.info.musicInfo.types.length!==2)throw Error('wrong typed catalog request');return 'http://127.0.0.1:12345/synthetic.flac'});lx.send('inited',{sources:{kg:{type:'music',name:'Synthetic',actions:['musicUrl'],qualitys:['flac','320k','128k']}}});"#;
    let hash="0123456789abcdef0123456789abcdef";let event=json!({"source":"kg","action":"musicUrl","info":{"type":"flac","musicInfo":{"source":"kg","id":"42","hash":hash,"albumAudioId":"81","types":[{"type":"128k","hash":hash},{"type":"320k","hash":hash}]}}});
    let value=Session::run_session(std::path::Path::new(&exe),broker,script,Some(event),false).await.unwrap();assert_eq!(value.as_str(),Some("http://127.0.0.1:12345/synthetic.flac"));
}

#[cfg(test)]
#[test]
fn qq_declared_quality_is_intersected_with_positive_catalog_sizes() {
    let init = json!({"sources":{"tx":{"type":"music","actions":["musicUrl"],"qualitys":["flac","320k","128k"]}}});
    let event = json!({"source":"tx","action":"musicUrl","info":{"type":"flac","musicInfo":{
        "source":"tx","songmid":"SongMid","strMediaMid":"MediaMid",
        "types":[{"type":"flac","size":0},{"type":"320k","size":200}]}}});
    assert_eq!(gate_declared_event(&init,event.clone()).unwrap()["info"]["type"],"320k");
    assert!(gate_declared_event_mode(&init,event,true).is_err());
}
