//! Shared local LX source store. Never evaluates code or makes requests.
//! Imported scripts remain inactive. Explicit per-digest/origin consent is
//! stored separately and never starts script execution.
use rand::TryRngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

pub(crate) const MAX_SCRIPT: u64 = 1024 * 1024;
const MAX_HEADER: usize = 8192;
const MAX_SOURCES: usize = 128;
const MAX_GRANT: u64 = 32 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceRecord {
    pub digest: String,
    pub name: String,
    pub version: String,
    pub size: usize,
    pub update_prompt: bool,
    pub approved_origins: Vec<String>,
    pub grant_unreadable: bool,
    pub grant_needs_reapproval: bool,
}

// Do not derive Debug on this type: the script may contain private credentials.
pub struct PendingSource {
    record: SourceRecord,
    bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportError {
    Invalid,
    TooLarge,
    Io,
    Limit,
    Conflict,
}

type Result<T> = std::result::Result<T, ImportError>;

fn unredirected(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    true
}
fn regular_dir(path: &Path) -> Result<bool> {
    let meta = fs::symlink_metadata(path).map_err(|_| ImportError::Io)?;
    Ok(meta.is_dir() && unredirected(&meta))
}

fn bounded_file(path: &Path) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path).map_err(|_| ImportError::Io)?;
    if !meta.is_file() || !unredirected(&meta) {
        return Err(ImportError::Invalid);
    }
    if meta.len() > MAX_SCRIPT {
        return Err(ImportError::TooLarge);
    }
    let mut file = fs::File::open(path).map_err(|_| ImportError::Io)?;
    if !file.metadata().map_err(|_| ImportError::Io)?.is_file() {
        return Err(ImportError::Invalid);
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    (&mut file)
        .take(MAX_SCRIPT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ImportError::Io)?;
    if bytes.len() as u64 > MAX_SCRIPT {
        return Err(ImportError::TooLarge);
    }
    Ok(bytes)
}

fn visible_field(text: &str, max: usize) -> String {
    // Reject control/bidi formatting in visible untrusted metadata, bound length.
    text.chars().filter(|c| !c.is_control() && !matches!(c, '\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .take(max).collect::<String>().trim().to_owned()
}

fn decode_gz_script_text(trimmed: &str) -> Result<Option<String>> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let Some(rest) = trimmed.strip_prefix("gz_") else {
        return Ok(None);
    };
    let clean: Vec<u8> = rest.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.is_empty() || clean.len() % 4 != 0 || (clean.len() / 4) * 3 > MAX_SCRIPT as usize + 3 {
        return Err(ImportError::Invalid);
    }
    let compressed = STANDARD.decode(&clean).map_err(|_| ImportError::Invalid)?;
    if compressed.len() as u64 > MAX_SCRIPT {
        return Err(ImportError::TooLarge);
    }
    let mut out = vec![0u8; MAX_SCRIPT as usize + 1];
    let mut decoder = flate2::Decompress::new(true);
    let status = decoder
        .decompress(&compressed, &mut out, flate2::FlushDecompress::Finish)
        .map_err(|_| ImportError::Invalid)?;
    let written = decoder.total_out() as usize;
    if status != flate2::Status::StreamEnd || written == 0 || written as u64 > MAX_SCRIPT {
        return Err(ImportError::Invalid);
    }
    out.truncate(written);
    let decoded = String::from_utf8(out).map_err(|_| ImportError::Invalid)?;
    if decoded.contains('\0') {
        return Err(ImportError::Invalid);
    }
    Ok(Some(decoded))
}

fn skip_leading_line_comments(mut text: &str) -> &str {
    for _ in 0..16 {
        text = text.trim_start();
        if let Some(rest) = text.strip_prefix("//") {
            match rest.find('\n') {
                Some(idx) => text = &rest[idx + 1..],
                None => return "",
            }
        } else {
            break;
        }
    }
    text.trim_start()
}

pub(crate) fn inspect_review_header(bytes: &[u8]) -> Result<(bool, bool)> {
    let text = std::str::from_utf8(bytes).map_err(|_| ImportError::Invalid)?;
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    let decoded = decode_gz_script_text(trimmed)?;
    let body = decoded
        .as_deref()
        .map(|s| s.trim_start_matches('\u{feff}').trim_start())
        .unwrap_or(trimmed);
    let looks_html = body.starts_with('<');
    let has_lx_name = skip_leading_line_comments(body)
        .strip_prefix("/*")
        .and_then(|s| s.split_once("*/"))
        .is_some_and(|(header, _)| header.len() <= MAX_HEADER && header.contains("@name"));
    Ok((looks_html, has_lx_name))
}

fn metadata(bytes: &[u8]) -> Result<SourceRecord> {
    let text = std::str::from_utf8(bytes).map_err(|_| ImportError::Invalid)?;
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() || text.contains('\0') {
        return Err(ImportError::Invalid);
    }
    let decoded = decode_gz_script_text(text.trim_start())?;
    let header_source = decoded
        .as_deref()
        .map(|s| s.trim_start_matches('\u{feff}'))
        .unwrap_or(text);
    let mut name = String::new();
    let mut version = String::new();
    // LX header metadata: only the leading block comment (after optional `//` lines),
    // never scan JS strings.
    if let Some(header) = skip_leading_line_comments(header_source)
        .strip_prefix("/*")
        .and_then(|s| s.split_once("*/").map(|(head, _)| head))
    {
        if header.len() <= MAX_HEADER {
            for line in header.lines() {
                let line = line.trim().trim_start_matches('*').trim();
                if name.is_empty() {
                    if let Some(field) = line
                        .strip_prefix("@name")
                        .filter(|s| s.starts_with(char::is_whitespace))
                    {
                        name = visible_field(field, 64);
                    }
                }
                if version.is_empty() {
                    if let Some(field) = line
                        .strip_prefix("@version")
                        .filter(|s| s.starts_with(char::is_whitespace))
                    {
                        version = visible_field(field, 32);
                    }
                }
            }
        }
    }
    let mut digest = String::with_capacity(64);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for byte in Sha256::digest(bytes) {
        digest.push(HEX[(byte >> 4) as usize] as char);
        digest.push(HEX[(byte & 15) as usize] as char);
    }
    Ok(SourceRecord {
        digest,
        name,
        version,
        size: bytes.len(),
        update_prompt: true,
        approved_origins: Vec::new(),
        grant_unreadable: false,
        grant_needs_reapproval: false,
    })
}

impl PendingSource {
    // Capture exact bytes at the user's selection; no re-open after confirmation.
    pub fn inspect(path: &Path) -> Result<Self> {
        if !path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("js") || s.eq_ignore_ascii_case("mjs"))
        {
            return Err(ImportError::Invalid);
        }
        let bytes = bounded_file(path)?;
        Self::review_bytes(bytes)
    }
    /// Capture exact bounded response bytes as data, without evaluating code.
    pub(crate) fn review_bytes(bytes: Vec<u8>) -> Result<Self> {
        if bytes.len() as u64 > MAX_SCRIPT { return Err(ImportError::TooLarge); }
        let record = metadata(&bytes)?;
        Ok(Self { record, bytes })
    }
    pub fn record(&self) -> &SourceRecord {
        &self.record
    }
    pub fn import(self, store: &Path) -> Result<SourceRecord> {
        fs::create_dir_all(store).map_err(|_| ImportError::Io)?;
        if !regular_dir(store)? {
            return Err(ImportError::Invalid);
        }
        let path = store.join(format!("{}.js", self.record.digest));
        if path.exists() {
            let found = metadata(&bounded_file(&path)?)?;
            return if found.digest == self.record.digest {
                Ok(found)
            } else {
                Err(ImportError::Conflict)
            };
        }
        if fs::read_dir(store)
            .map_err(|_| ImportError::Io)?
            .filter(|entry| {
                entry
                    .as_ref()
                    .is_ok_and(|e| e.path().extension().is_some_and(|v| v == "js"))
            })
            .take(MAX_SOURCES)
            .count()
            >= MAX_SOURCES
        {
            return Err(ImportError::Limit);
        }
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&path).map_err(|_| ImportError::Io)?;
        if file
            .write_all(&self.bytes)
            .and_then(|_| file.sync_all())
            .is_err()
        {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err(ImportError::Io);
        }
        Ok(self.record)
    }
}

pub fn list(store: &Path) -> Result<Vec<SourceRecord>> {
    if !store.exists() {
        return Ok(Vec::new());
    }
    if !regular_dir(store)? {
        return Err(ImportError::Invalid);
    }
    let mut output = Vec::new();
    for entry in fs::read_dir(store)
        .map_err(|_| ImportError::Io)?
        .filter(|entry| {
            entry.as_ref().is_err() || entry.as_ref().is_ok_and(|e|
                e.path().extension().is_some_and(|v| v == "js"))
        })
        .take(MAX_SOURCES)
    {
        let entry = entry.map_err(|_| ImportError::Io)?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("js") {
            continue;
        }
        let Some(digest) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if digest.len() != 64
            || !digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            continue;
        }
        if let Ok(record) = bounded_file(&path).and_then(|b| metadata(&b))
            && record.digest == digest
        {
            let mut record = record;
            record.update_prompt = update_prompt_enabled(store, digest).unwrap_or(false);
            match read_grant(store, digest) {
                Ok(Some(grant)) => {
                    record.grant_needs_reapproval = grant.revision.is_empty();
                    record.approved_origins = grant.origins;
                }
                Ok(None) => {}
                Err(_) => record.grant_unreadable = true,
            }
            output.push(record);
        }
    }
    output.sort_by(|a, b| a.digest.cmp(&b.digest));
    Ok(output)
}

pub fn remove(store: &Path, digest: &str) -> Result<()> {
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(ImportError::Invalid);
    }
    if !regular_dir(store)? {
        return Err(ImportError::Invalid);
    }
    let path = store.join(format!("{digest}.js"));
    if metadata(&bounded_file(&path)?)?.digest != digest {
        return Err(ImportError::Conflict);
    }
    revoke_origins(store, digest)?;
    // A malformed app-owned preference must not prevent source removal.
    // Never follow or erase a redirected marker.
    let marker = update_prompt_marker(store, digest);
    if fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && unredirected(&m)) {
        let _ = fs::remove_file(marker);
    }
    fs::remove_file(path).map_err(|_| ImportError::Io)?;
    let _ = clear_selection_if(store, digest);
    // The private mailbox is application-owned; removing a source should
    // not retain a provider's old changelog if it can be cleaned safely.
    if let Ok(_lock) = lock_update_mailbox(store) {
        if read_update_notice(store).is_ok_and(|notice| notice.is_some_and(|n| n.selection.digest() == digest)) {
            let _ = fs::remove_file(store.join(UPDATE_NOTICE_FILE));
        }
    }
    Ok(())
}

fn valid_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

// Original per-source "allow update popups": absence is the original true
// default. This preference is deliberately separate from network approval.
fn update_prompt_marker(store: &Path, digest: &str) -> std::path::PathBuf {
    store.join(format!("{digest}.update-prompt-disabled"))
}
pub fn update_prompt_enabled(store: &Path, digest: &str) -> Result<bool> {
    if !valid_digest(digest) || !regular_dir(store)? {
        return Err(ImportError::Invalid);
    }
    let marker = update_prompt_marker(store, digest);
    match fs::symlink_metadata(marker) {
        Ok(meta) if meta.is_file() && unredirected(&meta) && meta.len() == 0 => Ok(false),
        Ok(_) => Err(ImportError::Invalid),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(_) => Err(ImportError::Io),
    }
}
pub fn set_update_prompt(store: &Path, digest: &str, enabled: bool) -> Result<()> {
    verified_script(store, digest)?;
    if update_prompt_enabled(store, digest)? == enabled { return Ok(()); }
    let path = update_prompt_marker(store, digest);
    if enabled {
        return match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(ImportError::Io),
        };
    }
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
    match options.open(&path) {
        Ok(file) => file.sync_all().map_err(|_| ImportError::Io),
        Err(_) if update_prompt_enabled(store, digest) == Ok(false) => Ok(()),
        Err(_) => Err(ImportError::Io),
    }
}

pub const UPDATE_NOTICE_FILE: &str = "source-update-notice.v1.json";
const UPDATE_ACK_FILE: &str = "source-update-ack.v1.json";
const MAX_NOTICE: u64 = 16 * 1024;

// Inert presentation data, never logged; the URL is for a later explicit
// user click only, and cannot authorize an origin or a new script digest.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceUpdateNotice {
    pub id: String,
    selection: SourceSelection,
    pub name: String,
    pub log: String,
    pub url: Option<String>,
}
#[derive(Clone)]
pub struct SourceUpdateAlert {
    log: String,
    url: Option<String>,
}
fn update_log(raw: &str) -> String {
    raw.chars().filter(|c| (*c == '\n' || *c == '\t' || !c.is_control())
        && !matches!(c, '\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .take(2048).collect::<String>().trim().to_owned()
}
fn update_url(raw: &str) -> Option<String> {
    if raw.len() > 2048 || raw.contains('\\') { return None; }
    let url = crate::source_origin_policy::checked_https(raw)?;
    Some(url.to_string())
}
impl SourceUpdateAlert {
    pub(crate) fn new(log: &str, url: Option<&str>) -> Option<Self> {
        let log = update_log(log);
        let url = url.and_then(update_url);
        if log.is_empty() && url.is_none() { return None; }
        Some(Self { log, url })
    }
}
fn update_id(notice: &SourceUpdateNotice) -> Result<String> {
    let bytes = serde_json::to_vec(&(&notice.selection, &notice.name, &notice.log, &notice.url))
        .map_err(|_| ImportError::Invalid)?;
    Ok(Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect())
}
fn read_update_bytes(store: &Path, name: &str) -> Result<Option<Vec<u8>>> {
    if !store.exists() { return Ok(None); }
    if !regular_dir(store)? { return Err(ImportError::Invalid); }
    let path = store.join(name);
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(ImportError::Io),
    };
    if !meta.is_file() || !unredirected(&meta) || meta.len() > MAX_NOTICE {
        return Err(ImportError::Invalid);
    }
    let file = fs::File::open(path).map_err(|_| ImportError::Io)?;
    let mut bytes = Vec::new();
    file.take(MAX_NOTICE + 1).read_to_end(&mut bytes).map_err(|_| ImportError::Io)?;
    if bytes.len() as u64 > MAX_NOTICE { return Err(ImportError::TooLarge); }
    Ok(Some(bytes))
}
fn write_update_bytes(store: &Path, name: &str, bytes: &[u8], current: impl FnOnce() -> bool) -> Result<()> {
    if !regular_dir(store)? || bytes.len() as u64 > MAX_NOTICE { return Err(ImportError::Invalid); }
    let _ = read_update_bytes(store, name)?; // fail closed on redirected paths
    let temp = store.join(format!(".update-notice-{}.tmp", fresh_revision()?));
    let result = (|| {
        let mut opts = fs::OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        { use std::os::unix::fs::OpenOptionsExt; opts.mode(0o600); }
        let mut file = opts.open(&temp).map_err(|_| ImportError::Io)?;
        file.write_all(bytes).and_then(|_| file.sync_all()).map_err(|_| ImportError::Io)?;
        drop(file);
        if !current() { return Err(ImportError::Conflict); }
        fs::rename(&temp, store.join(name)).map_err(|_| ImportError::Io)
    })();
    if result.is_err() { let _ = fs::remove_file(temp); }
    result
}
// The core and UI can write simultaneously. Hold a nonblocking OS lock
// through publish/acknowledge; a stuck or competing process must not delay
// playback. One immutable acknowledged hash suppresses repeated child alerts.
// On Unix flock is associated with an open file description: a concurrently
// forked source-host child can momentarily inherit the descriptor before
// close-on-exec. Explicitly unlock when the transaction ends, rather than
// relying on the last inherited/duplicated descriptor being closed. This
// does not weaken mutual exclusion or wait on another process.
struct UpdateMailboxLock(fs::File);
impl Drop for UpdateMailboxLock {
    fn drop(&mut self) { let _=self.0.unlock(); }
}
fn lock_update_mailbox(store: &Path) -> Result<UpdateMailboxLock> {
    if !regular_dir(store)? { return Err(ImportError::Invalid); }
    let path = store.join("source-update.lock");
    let mut opts = fs::OpenOptions::new();
    opts.create_new(true).write(true).read(true);
    #[cfg(unix)]
    { use std::os::unix::fs::OpenOptionsExt; opts.mode(0o600); }
    let file = match opts.open(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let meta = fs::symlink_metadata(&path).map_err(|_| ImportError::Io)?;
            if !unredirected(&meta) || !meta.is_file() || meta.len() != 0 { return Err(ImportError::Invalid); }
            fs::OpenOptions::new().read(true).write(true).open(&path).map_err(|_| ImportError::Io)?
        }
        Err(_) => return Err(ImportError::Io),
    };
    let meta = file.metadata().map_err(|_| ImportError::Io)?;
    if !unredirected(&meta) || !meta.is_file() || meta.len() != 0 { return Err(ImportError::Invalid); }
    file.try_lock().map_err(|_| ImportError::Conflict)?;
    Ok(UpdateMailboxLock(file))
}
fn acknowledged_update(store: &Path, id: &str) -> Result<bool> {
    Ok(read_update_bytes(store, UPDATE_ACK_FILE)?.is_some_and(|b|
        serde_json::from_slice::<String>(&b).is_ok_and(|ack| ack == id)))
}
fn read_update_notice(store: &Path) -> Result<Option<SourceUpdateNotice>> {
    let Some(bytes) = read_update_bytes(store, UPDATE_NOTICE_FILE)? else { return Ok(None); };
    let notice: SourceUpdateNotice = serde_json::from_slice(&bytes).map_err(|_| ImportError::Invalid)?;
    if !valid_digest(&notice.selection.digest) || !valid_revision(&notice.selection.activation)
        || notice.name != visible_field(&notice.name, 64) || notice.log != update_log(&notice.log)
        || notice.url.as_ref().is_some_and(|url| update_url(url).as_ref() != Some(url))
        || notice.id != update_id(&notice)?
    { return Err(ImportError::Invalid); }
    Ok(Some(notice))
}
/// The mailbox is confined to the private per-profile source store so the
/// independent core and reattached GUI can communicate without polling audio
/// state. It holds at most a single sanitized notice and its acknowledged ID.
pub fn pending_update_notice(store: &Path) -> Result<Option<SourceUpdateNotice>> {
    let Some(notice) = read_update_notice(store)? else { return Ok(None); };
    if current_selection(store)?.as_ref() != Some(&notice.selection)
        || !update_prompt_enabled(store, notice.selection.digest())?
    { return Ok(None); }
    if acknowledged_update(store, &notice.id)? { return Ok(None); }
    Ok(Some(notice))
}
/// A button click may dismiss or return the exact displayed, safe external
/// URL. Recheck the selected digest and permission before any URL is returned.
pub fn acknowledge_update_notice(store: &Path, id: &str, open: bool) -> Result<Option<String>> {
    let _lock = lock_update_mailbox(store)?;
    let notice = pending_update_notice(store)?.filter(|n| n.id == id).ok_or(ImportError::Conflict)?;
    let encoded = serde_json::to_vec(id).map_err(|_| ImportError::Invalid)?;
    write_update_bytes(store, UPDATE_ACK_FILE, &encoded, ||
        pending_update_notice(store).is_ok_and(|n| n.is_some_and(|n| n.id == id)))?;
    // Ack retains only the hash, not provider-authored contents. If deleting
    // fails the same current notice is still acknowledged and never replayed.
    if read_update_notice(store).is_ok_and(|n| n.is_some_and(|n| n.id == id)) {
        let _ = fs::remove_file(store.join(UPDATE_NOTICE_FILE));
    }
    if open && current_selection(store)?.as_ref() == Some(&notice.selection)
        && update_prompt_enabled(store, notice.selection.digest())?
    { Ok(notice.url) } else { Ok(None) }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GrantRecord {
    revision: String,
    origins: Vec<String>,
}
fn fresh_revision() -> Result<String> {
    let mut bytes = [0u8; 16];
    rand::rngs::OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| ImportError::Io)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
fn valid_revision(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn grant_dir(store: &Path) -> std::path::PathBuf {
    store.join("approved-origins")
}

fn verified_script(store: &Path, digest: &str) -> Result<Vec<u8>> {
    if !valid_digest(digest) || !regular_dir(store)? {
        return Err(ImportError::Invalid);
    }
    let bytes = bounded_file(&store.join(format!("{digest}.js")))?;
    if metadata(&bytes)?.digest != digest {
        return Err(ImportError::Conflict);
    }
    Ok(bytes)
}

/// User must review the canonical exact origins and the digest before calling
/// this. A script cannot supply permission through its own metadata.
pub fn approve_origins(store: &Path, digest: &str, origins: &[String]) -> Result<()> {
    verified_script(store, digest)?;
    let canonical = crate::source_origin_policy::canonical_approved_origins(origins)
        .ok_or(ImportError::Invalid)?;
    if canonical != origins {
        return Err(ImportError::Invalid);
    }
    let dir = grant_dir(store);
    fs::create_dir_all(&dir).map_err(|_| ImportError::Io)?;
    if !regular_dir(&dir)? {
        return Err(ImportError::Invalid);
    }
    let grant = GrantRecord {
        revision: fresh_revision()?,
        origins: canonical,
    };
    let bytes = serde_json::to_vec(&grant).map_err(|_| ImportError::Invalid)?;
    if bytes.len() as u64 > MAX_GRANT {
        return Err(ImportError::TooLarge);
    }
    let path = dir.join(format!("{digest}.json"));
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path).map_err(|_| ImportError::Conflict)?;
    if file
        .write_all(&bytes)
        .and_then(|_| file.sync_all())
        .is_err()
    {
        drop(file);
        let _ = fs::remove_file(&path);
        return Err(ImportError::Io);
    }
    Ok(())
}

pub fn read_origins(store: &Path, digest: &str) -> Result<Vec<String>> {
    verified_script(store, digest)?;
    Ok(read_grant(store, digest)?
        .map(|g| g.origins)
        .unwrap_or_default())
}

// Accept previous array records only for display; they lack an unambiguous
// approval generation. Execution needs a fresh explicit confirmation.
fn read_grant(store: &Path, digest: &str) -> Result<Option<GrantRecord>> {
    let dir = grant_dir(store);
    if !dir.exists() {
        return Ok(None);
    }
    if !regular_dir(&dir)? {
        return Err(ImportError::Invalid);
    }
    let path = dir.join(format!("{digest}.json"));
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(ImportError::Io),
    };
    if !meta.is_file() || !unredirected(&meta) || meta.len() > MAX_GRANT {
        return Err(ImportError::Invalid);
    }
    let mut f = fs::File::open(&path).map_err(|_| ImportError::Io)?;
    if !f.metadata().map_err(|_| ImportError::Io)?.is_file() {
        return Err(ImportError::Invalid);
    }
    let mut bytes = Vec::new();
    (&mut f)
        .take(MAX_GRANT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ImportError::Io)?;
    if bytes.len() as u64 > MAX_GRANT {
        return Err(ImportError::TooLarge);
    }
    let grant = if let Ok(legacy) = serde_json::from_slice::<Vec<String>>(&bytes) {
        GrantRecord {
            revision: String::new(),
            origins: legacy,
        }
    } else {
        let record: GrantRecord =
            serde_json::from_slice(&bytes).map_err(|_| ImportError::Invalid)?;
        if !valid_revision(&record.revision) {
            return Err(ImportError::Invalid);
        }
        record
    };
    let canonical = crate::source_origin_policy::canonical_approved_origins(&grant.origins)
        .ok_or(ImportError::Invalid)?;
    if canonical != grant.origins {
        return Err(ImportError::Invalid);
    }
    Ok(Some(grant))
}

/// An exact active selection generation, independent of the JS child's lifetime.
/// On switching, re-selecting, clearing, or removing the source, the old
/// generation never authorizes new requests. Do not expose this or the
/// associated script to the child.
#[derive(Clone, PartialEq, Eq)]
pub struct SourceGrant {
    store: std::path::PathBuf,
    digest: String,
    revision: String,
    origins: Option<Vec<String>>,
    active_revision: Option<String>,
}
impl std::fmt::Debug for SourceGrant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SourceGrant(<private>)")
    }
}
impl SourceGrant {
    /// Exact activation binding for the production catalog resolver. A
    /// grant captured before switching/reselection cannot be paired with a
    /// different queue identity even when the script digest matches.
    pub(crate) fn matches_selection(&self, selection: &SourceSelection) -> bool {
        self.digest == selection.digest
            && self.active_revision.as_deref() == Some(selection.activation.as_str())
            && self.is_current()
    }
    pub(crate) fn record_update_alert(&self, alert: SourceUpdateAlert) -> Result<bool> {
        let Some(activation) = self.active_revision.as_ref() else { return Ok(false); };
        if !self.is_current() || !update_prompt_enabled(&self.store, &self.digest)? { return Ok(false); }
        let _lock = lock_update_mailbox(&self.store)?;
        let name = metadata(&verified_script(&self.store, &self.digest)?)?.name;
        let mut notice = SourceUpdateNotice {
            id: String::new(), selection: SourceSelection { digest: self.digest.clone(), activation: activation.clone() },
            name, log: alert.log, url: alert.url,
        };
        notice.id = update_id(&notice)?;
        if acknowledged_update(&self.store, &notice.id)?
            || read_update_notice(&self.store).is_ok_and(|old| old.is_some_and(|old| old.id == notice.id))
        { return Ok(false); }
        let bytes = serde_json::to_vec(&notice).map_err(|_| ImportError::Invalid)?;
        write_update_bytes(&self.store, UPDATE_NOTICE_FILE, &bytes, ||
            self.is_current() && update_prompt_enabled(&self.store, &self.digest) == Ok(true))?;
        Ok(true)
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    /// `None` in standard original-UX mode (public internet allowed, private/loopback
    /// SSRF still blocked). `Some(&[...])` only when an explicit narrow origin
    /// restriction was captured.
    pub fn origins(&self) -> Option<&[String]> {
        self.origins.as_deref()
    }
    /// Validate fresh durable state, including the actual script bytes. This is
    /// called at trust boundaries (not audio/render hot paths).
    pub fn is_current(&self) -> bool {
        let active_ok = self.active_revision.as_ref().is_none_or(|revision| {
            read_active(&self.store).is_ok_and(|r| {
                r.is_some_and(|r| {
                    r.digest == self.digest
                        && r.active_revision == *revision
                        && (self.origins.is_none()
                            || r.grant_revision.as_deref() == Some(self.revision.as_str()))
                })
            })
        });
        let origin_grant_ok = match &self.origins {
            None => true,
            Some(origins) => read_grant(&self.store, &self.digest).is_ok_and(|g| {
                g.is_some_and(|g| g.revision == self.revision && g.origins == *origins)
            }),
        };
        active_ok && origin_grant_ok && verified_script(&self.store, &self.digest).is_ok()
    }
}

/// Captures exact verified bytes and the exact current selection grant as one
/// value. There is deliberately no Debug implementation and no path reopening
/// to obtain code for execution. Actual launch still requires the OS sandbox.
pub struct ApprovedSource {
    script: String,
    grant: SourceGrant,
}
impl ApprovedSource {
    /// Capture any verified imported script in `store` without requiring a
    /// manual origin allowlist (matches original ListenFree source UX while
    /// preserving Windows LPAC sandbox and public-IP SSRF checks).
    pub fn capture(store: &Path, digest: &str) -> Result<Self> {
        if !store.is_absolute() {
            return Err(ImportError::Invalid);
        }
        let bytes = verified_script(store, digest)?;
        let grant = SourceGrant {
            store: store.to_owned(),
            digest: digest.to_owned(),
            revision: String::new(),
            origins: None,
            active_revision: None,
        };
        let script = String::from_utf8(bytes).map_err(|_| ImportError::Invalid)?;
        Ok(Self { script, grant })
    }
    /// Explicit origin-restricted capture retained for narrow-origin policy tests.
    #[cfg(test)]
    pub fn capture_with_origins(store: &Path, digest: &str) -> Result<Self> {
        if !store.is_absolute() {
            return Err(ImportError::Invalid);
        }
        let bytes = verified_script(store, digest)?;
        let record = read_grant(store, digest)?.ok_or(ImportError::Invalid)?;
        if !valid_revision(&record.revision) {
            return Err(ImportError::Invalid);
        }
        let grant = SourceGrant {
            store: store.to_owned(),
            digest: digest.to_owned(),
            revision: record.revision,
            origins: Some(record.origins),
            active_revision: None,
        };
        if !grant.is_current() {
            return Err(ImportError::Conflict);
        }
        let script = String::from_utf8(bytes).map_err(|_| ImportError::Invalid)?;
        Ok(Self { script, grant })
    }
    /// Production capture requires an explicit single active source selection
    /// tied to the exact activation generation.
    pub fn capture_active(store: &Path, digest: &str) -> Result<Self> {
        let active = read_active(store)?.ok_or(ImportError::Invalid)?;
        if active.digest != digest {
            return Err(ImportError::Invalid);
        }
        let mut approved = Self::capture(store, digest)?;
        approved.grant.active_revision = Some(active.active_revision);
        if !approved.grant.is_current() {
            return Err(ImportError::Conflict);
        }
        Ok(approved)
    }
    pub fn capture_for_selection(store: &Path, selection: &SourceSelection) -> Result<Self> {
        let approved = Self::capture_active(store, &selection.digest)?;
        if approved.grant.active_revision.as_deref() != Some(selection.activation.as_str()) {
            return Err(ImportError::Conflict);
        }
        Ok(approved)
    }
    pub fn script(&self) -> &str {
        &self.script
    }
    pub fn grant(&self) -> &SourceGrant {
        &self.grant
    }
}

// Original SettingsPage's single selected source. `grant_revision` is retained
// as optional for backwards compatibility with older active-source.v1.json files.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ActiveRecord {
    digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grant_revision: Option<String>,
    active_revision: String,
}
fn active_path(store: &Path) -> std::path::PathBuf {
    store.join("active-source.v1.json")
}
fn read_active(store: &Path) -> Result<Option<ActiveRecord>> {
    if !store.is_absolute() {
        return Err(ImportError::Invalid);
    }
    if !store.exists() {
        return Ok(None);
    }
    if !regular_dir(store)? {
        return Err(ImportError::Invalid);
    }
    let path = active_path(store);
    let md = match fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(ImportError::Io),
    };
    if !md.is_file() || !unredirected(&md) || md.len() > 1024 {
        return Err(ImportError::Invalid);
    }
    let file = fs::File::open(&path).map_err(|_| ImportError::Io)?;
    let mut b = Vec::new();
    file.take(1025)
        .read_to_end(&mut b)
        .map_err(|_| ImportError::Io)?;
    if b.len() > 1024 {
        return Err(ImportError::Limit);
    }
    let r: ActiveRecord = serde_json::from_slice(&b).map_err(|_| ImportError::Invalid)?;
    if !valid_digest(&r.digest)
        || r.grant_revision.as_deref().is_some_and(|rev| !valid_revision(rev))
        || !valid_revision(&r.active_revision)
    {
        return Err(ImportError::Invalid);
    }
    Ok(Some(r))
}
/// Exact selected source generation. This contains no script bytes, URL,
/// account, or credential. A queue/session may keep it only until revoked.
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceSelection {
    digest: String,
    activation: String,
}
impl std::fmt::Debug for SourceSelection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SourceSelection(<private>)")
    }
}
impl SourceSelection {
    pub fn digest(&self) -> &str {
        &self.digest
    }
}
pub fn profile_store() -> std::path::PathBuf {
    crate::paths::data_dir().join("pending-lx-sources")
}
pub fn current_selection(store: &Path) -> Result<Option<SourceSelection>> {
    let Some(r) = read_active(store)? else {
        return Ok(None);
    };
    let approved = match ApprovedSource::capture_active(store, &r.digest) {
        Ok(a) => a,
        Err(_) => return Ok(None),
    };
    if approved.grant.active_revision.as_deref() != Some(r.active_revision.as_str()) {
        return Ok(None);
    }
    Ok(Some(SourceSelection {
        digest: r.digest,
        activation: r.active_revision,
    }))
}
pub fn selected_digest(store: &Path) -> Result<Option<String>> {
    Ok(current_selection(store)?.map(|r| r.digest))
}
/// Call only after explicit user selection/import in source manager.
/// Does not execute script or request media by itself.
static ACTIVE_MUTATION: std::sync::Mutex<()> = std::sync::Mutex::new(());
pub fn select_source(store: &Path, digest: &str) -> Result<()> {
    let _guard = ACTIVE_MUTATION.lock().map_err(|_| ImportError::Io)?;
    let approved = ApprovedSource::capture(store, digest)?;
    let _ = read_active(store)?; // malformed / redirected existing marker is preserved
    let record = ActiveRecord {
        digest: digest.to_owned(),
        grant_revision: None,
        active_revision: fresh_revision()?,
    };
    let b = serde_json::to_vec(&record).map_err(|_| ImportError::Invalid)?;
    let temp = store.join(format!(".active-source-{}.tmp", fresh_revision()?));
    let result = (|| {
        let mut opts = fs::OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&temp).map_err(|_| ImportError::Io)?;
        f.write_all(&b)
            .and_then(|_| f.sync_all())
            .map_err(|_| ImportError::Io)?;
        drop(f);
        if !approved.grant.is_current() {
            return Err(ImportError::Conflict);
        }
        fs::rename(&temp, active_path(store)).map_err(|_| ImportError::Io)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
pub fn clear_selection_if(store: &Path, digest: &str) -> Result<()> {
    let _guard = ACTIVE_MUTATION.lock().map_err(|_| ImportError::Io)?;
    let Some(active) = read_active(store)? else {
        return Ok(());
    };
    if active.digest != digest {
        return Err(ImportError::Conflict);
    }
    fs::remove_file(active_path(store)).map_err(|_| ImportError::Io)
}
pub fn revoke_origins(store: &Path, digest: &str) -> Result<()> {
    if !valid_digest(digest) || !regular_dir(store)? {
        return Err(ImportError::Invalid);
    }
    let dir = grant_dir(store);
    if !dir.exists() {
        return Ok(());
    }
    if !regular_dir(&dir)? {
        return Err(ImportError::Invalid);
    }
    match fs::remove_file(dir.join(format!("{digest}.json"))) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ImportError::Io),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "lf-source-review-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn update_mailbox_releases_transaction_even_with_duplicated_descriptor(){
        let scratch=Scratch::new();
        let store=scratch.0.join("store");
        fs::create_dir(&store).unwrap();
        let guard=lock_update_mailbox(&store).unwrap();
        // Equivalent to a transient inherited descriptor during another
        // worker's fork/exec. It must not extend the completed transaction.
        let inherited=guard.0.try_clone().unwrap();
        assert!(matches!(lock_update_mailbox(&store),Err(ImportError::Conflict)));
        drop(guard);
        let next=lock_update_mailbox(&store).unwrap();
        drop(next);
        drop(inherited);
    }

    #[test]
    fn update_prompt_is_persisted_per_digest_and_notice_is_bound_to_activation() {
        let scratch = Scratch::new();
        let path = scratch.0.join("fixture.js");
        let store = scratch.0.join("store");
        fs::write(&path, b"/*\n@name Synthetic source\n@version 1.0\n*/\n/* fixture */").unwrap();
        let record = PendingSource::inspect(&path).unwrap().import(&store).unwrap();
        let digest = record.digest;
        assert!(update_prompt_enabled(&store, &digest).unwrap());
        set_update_prompt(&store, &digest, false).unwrap();
        assert!(!list(&store).unwrap()[0].update_prompt);
        let origins = vec!["https://example.com".to_owned()];
        approve_origins(&store, &digest, &origins).unwrap();
        select_source(&store, &digest).unwrap();
        let token = current_selection(&store).unwrap().unwrap();
        let source = ApprovedSource::capture_for_selection(&store, &token).unwrap();
        let alert = || SourceUpdateAlert::new("First update\n\u{202e}Literal notice", Some("https://example.com/releases/2")).unwrap();
        assert!(!source.grant().record_update_alert(alert()).unwrap());
        assert!(pending_update_notice(&store).unwrap().is_none());
        set_update_prompt(&store, &digest, true).unwrap();
        assert!(list(&store).unwrap()[0].update_prompt);
        assert!(source.grant().record_update_alert(alert()).unwrap());
        let notice = pending_update_notice(&store).unwrap().unwrap();
        assert_eq!(notice.name, "Synthetic source");
        assert_eq!(notice.log, "First update\nLiteral notice");
        assert_eq!(notice.url.as_deref(), Some("https://example.com/releases/2"));
        assert_eq!(acknowledge_update_notice(&store, &notice.id, true).unwrap(), notice.url);
        assert!(pending_update_notice(&store).unwrap().is_none());
        assert!(!source.grant().record_update_alert(alert()).unwrap()); // duplicate child cannot nag
        let different = SourceUpdateAlert::new("New update", Some("https://evil.local/update")).unwrap();
        assert!(source.grant().record_update_alert(different).unwrap());
        let notice = pending_update_notice(&store).unwrap().unwrap();
        assert!(notice.url.is_none());
        select_source(&store, &digest).unwrap(); // old activation is retired
        assert!(pending_update_notice(&store).unwrap().is_none());
        assert!(acknowledge_update_notice(&store, &notice.id, true).is_err());
        assert!(!source.grant().record_update_alert(alert()).unwrap());
        set_update_prompt(&store, &digest, false).unwrap();
        remove(&store, &digest).unwrap();
        let reimported = PendingSource::inspect(&path).unwrap().import(&store).unwrap();
        assert!(update_prompt_enabled(&store, &reimported.digest).unwrap());
    }

    #[test]
    fn notice_never_converts_unsafe_update_url_into_an_action() {
        for raw in ["file:///local", "javascript:alert(1)", "http://example.com",
            "https://127.0.0.1/update", "https://user:secret@example.com", "https://example.local/update",
            "https://example.com\\@evil.example/update", "https://example.com/#fragment"]
        {
            let alert = SourceUpdateAlert::new("Literal", Some(raw)).unwrap();
            assert!(alert.url.is_none(), "{raw}");
        }
        assert_eq!(SourceUpdateAlert::new("note", Some("https://EXAMPLE.com/releases")).unwrap().url.as_deref(),
            Some("https://example.com/releases"));
    }

    #[test]
    fn user_review_exact_bytes_import_duplicate_and_remove() {
        let tmp = Scratch::new();
        let chosen = tmp.0.join("fixture.js");
        let store = tmp.0.join("store");
        let bytes=b"/**\n * @name Synthetic fixture\n * @version 1.2\n */\nthrow new Error('must never run');";
        fs::write(&chosen, bytes).unwrap();
        let pending = PendingSource::inspect(&chosen).unwrap();
        assert_eq!(pending.record().name, "Synthetic fixture");
        assert_eq!(pending.record().version, "1.2");
        let digest = pending.record().digest.clone();
        fs::write(&chosen, b"changed after selection").unwrap();
        let saved = pending.import(&store).unwrap();
        assert_eq!(fs::read(store.join(format!("{digest}.js"))).unwrap(), bytes);
        fs::write(&chosen, bytes).unwrap();
        assert_eq!(
            PendingSource::inspect(&chosen)
                .unwrap()
                .import(&store)
                .unwrap(),
            saved
        );
        assert_eq!(list(&store).unwrap(), vec![saved.clone()]);
        assert!(remove(&store, "../../private").is_err());
        remove(&store, &saved.digest).unwrap();
        assert!(list(&store).unwrap().is_empty());
        assert_eq!(fs::read(&chosen).unwrap(), bytes);
    }
    #[test]
    fn consent_bound_to_exact_digest_and_revocable() {
        let tmp = Scratch::new();
        let source = tmp.0.join("s.js");
        let store = tmp.0.join("store");
        fs::write(&source, b"/* synthetic never run */").unwrap();
        let a = PendingSource::inspect(&source)
            .unwrap()
            .import(&store)
            .unwrap();
        let origins = vec!["https://example.com".to_owned()];
        assert!(read_origins(&store, &a.digest).unwrap().is_empty());
        approve_origins(&store, &a.digest, &origins).unwrap();
        assert_eq!(list(&store).unwrap()[0].approved_origins, origins);
        assert!(approve_origins(&store, &a.digest, &origins).is_err());
        fs::write(&source, b"/* different revision */").unwrap();
        let b = PendingSource::inspect(&source)
            .unwrap()
            .import(&store)
            .unwrap();
        assert!(read_origins(&store, &b.digest).unwrap().is_empty());
        revoke_origins(&store, &a.digest).unwrap();
        assert!(read_origins(&store, &a.digest).unwrap().is_empty());
        approve_origins(&store, &a.digest, &origins).unwrap();
        let grant = grant_dir(&store).join(format!("{}.json", a.digest));
        fs::write(&grant, b"not a grant").unwrap();
        assert!(read_origins(&store, &a.digest).is_err());
        let records = list(&store).unwrap();
        let corrupted = records.iter().find(|r| r.digest == a.digest).unwrap();
        assert!(corrupted.grant_unreadable && corrupted.approved_origins.is_empty());
        revoke_origins(&store, &a.digest).unwrap();
        approve_origins(&store, &a.digest, &origins).unwrap();
        remove(&store, &a.digest).unwrap();
        assert!(
            !grant_dir(&store)
                .join(format!("{}.json", a.digest))
                .exists()
        );
        assert!(read_origins(&store, &a.digest).is_err());
    }
    #[test]
    fn exact_generation_and_script_are_revoked_even_after_identical_reapproval() {
        let tmp = Scratch::new();
        let source = tmp.0.join("s.js");
        let store = tmp.0.join("store");
        let script = "/* authorized synthetic never run */";
        fs::write(&source, script).unwrap();
        let record = PendingSource::inspect(&source)
            .unwrap()
            .import(&store)
            .unwrap();
        let digest = &record.digest;
        // Standard capture succeeds immediately without manual origin allowlist.
        let standard = ApprovedSource::capture(&store, digest).unwrap();
        assert_eq!(standard.script(), script);
        assert!(standard.grant().origins().is_none());
        assert!(standard.grant().is_current());
        // Explicit origin-restricted capture still enforces exact grant generations.
        assert!(ApprovedSource::capture_with_origins(&store, digest).is_err());
        let origins = vec!["https://example.com".to_owned()];
        approve_origins(&store, digest, &origins).unwrap();
        let approved = ApprovedSource::capture_with_origins(&store, digest).unwrap();
        assert_eq!(approved.script(), script);
        assert_eq!(approved.grant().origins(), Some(origins.as_slice()));
        assert!(approved.grant().is_current());
        revoke_origins(&store, digest).unwrap();
        assert!(!approved.grant().is_current());
        approve_origins(&store, digest, &origins).unwrap();
        assert!(!approved.grant().is_current());
        let updated = ApprovedSource::capture_with_origins(&store, digest).unwrap();
        assert!(updated.grant().is_current());
        fs::write(store.join(format!("{digest}.js")), "changed").unwrap();
        assert!(!updated.grant().is_current());
        assert!(!standard.grant().is_current());
        assert_eq!(updated.script(), script);
        assert!(ApprovedSource::capture(&store, digest).is_err());
        assert!(ApprovedSource::capture_with_origins(&store, digest).is_err());
    }

    #[test]
    fn legacy_grant_readable_but_not_executable_without_reconfirmation() {
        let tmp = Scratch::new();
        let source = tmp.0.join("s.js");
        let store = tmp.0.join("store");
        fs::write(&source, "/* legacy synthetic */").unwrap();
        let record = PendingSource::inspect(&source)
            .unwrap()
            .import(&store)
            .unwrap();
        let digest = &record.digest;
        fs::create_dir(grant_dir(&store)).unwrap();
        fs::write(
            grant_dir(&store).join(format!("{digest}.json")),
            br#"["https://example.com"]"#,
        )
        .unwrap();
        assert_eq!(
            read_origins(&store, digest).unwrap(),
            vec!["https://example.com"]
        );
        assert!(ApprovedSource::capture_with_origins(&store, digest).is_err());
        assert!(list(&store).unwrap()[0].grant_needs_reapproval);
        revoke_origins(&store, digest).unwrap();
        approve_origins(&store, digest, &["https://example.com".to_owned()]).unwrap();
        assert!(ApprovedSource::capture_with_origins(&store, digest).is_ok());
    }
    #[test]
    fn malformed_overlarge_and_tampered_not_trusted() {
        assert_eq!(
            metadata(b"abc").unwrap().digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let tmp = Scratch::new();
        let source = tmp.0.join("bad.js");
        let store = tmp.0.join("store");
        fs::write(&source, [0xff]).unwrap();
        assert!(matches!(
            PendingSource::inspect(&source),
            Err(ImportError::Invalid)
        ));
        fs::write(&source, vec![b'a'; MAX_SCRIPT as usize + 1]).unwrap();
        assert!(matches!(
            PendingSource::inspect(&source),
            Err(ImportError::TooLarge)
        ));
        fs::write(&source, b"/* @name safe */\n// no execution").unwrap();
        let saved = PendingSource::inspect(&source)
            .unwrap()
            .import(&store)
            .unwrap();
        fs::write(store.join(format!("{}.js", saved.digest)), b"changed").unwrap();
        assert!(list(&store).unwrap().is_empty());
        assert_eq!(remove(&store, &saved.digest), Err(ImportError::Conflict));
    }
    #[test]
    fn single_active_source_switch_revocation_and_stale_generation() {
        let tmp = Scratch::new();
        let store = tmp.0.join("store");
        let source = tmp.0.join("synthetic.js");
        let import = |bytes: &[u8]| {
            fs::write(&source, bytes).unwrap();
            PendingSource::inspect(&source)
                .unwrap()
                .import(&store)
                .unwrap()
        };
        let a = import(b"/* synthetic A */");
        let b = import(b"/* synthetic B */");
        assert!(ApprovedSource::capture_active(&store, &a.digest).is_err());
        select_source(&store, &a.digest).unwrap();
        let a_token = current_selection(&store).unwrap().unwrap();
        let a1 = ApprovedSource::capture_for_selection(&store, &a_token).unwrap();
        assert!(a1.grant().is_current());
        assert_eq!(selected_digest(&store).unwrap(), Some(a.digest.clone()));
        select_source(&store, &b.digest).unwrap();
        assert!(!a1.grant().is_current());
        assert!(ApprovedSource::capture_active(&store, &a.digest).is_err());
        let b1 = ApprovedSource::capture_active(&store, &b.digest).unwrap();
        select_source(&store, &a.digest).unwrap();
        assert!(!b1.grant().is_current());
        assert!(!a1.grant().is_current());
        assert!(ApprovedSource::capture_for_selection(&store, &a_token).is_err());
        let a2 = ApprovedSource::capture_active(&store, &a.digest).unwrap();
        assert!(clear_selection_if(&store, &b.digest).is_err());
        clear_selection_if(&store, &a.digest).unwrap();
        assert!(!a2.grant().is_current());
        assert!(selected_digest(&store).unwrap().is_none());
        // Removing the active source also clears selection and invalidates its grant.
        select_source(&store, &a.digest).unwrap();
        let a3 = ApprovedSource::capture_active(&store, &a.digest).unwrap();
        remove(&store, &a.digest).unwrap();
        assert!(!a3.grant().is_current());
        assert!(selected_digest(&store).unwrap().is_none());
        fs::write(active_path(&store), b"corrupt").unwrap();
        assert!(select_source(&store, &b.digest).is_err());
        assert_eq!(fs::read(active_path(&store)).unwrap(), b"corrupt");
    }

    #[test]
    fn metadata_decodes_gz_scripts_and_skips_leading_line_comments() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let commented = b"// banner line\n/*\n * @name Commented Source\n * @version 2.4.1\n */\n";
        let rec = metadata(commented).unwrap();
        assert_eq!(rec.name, "Commented Source");
        assert_eq!(rec.version, "2.4.1");

        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(commented).unwrap();
        let gz_payload = format!("gz_{}", STANDARD.encode(enc.finish().unwrap()));
        let gz_rec = metadata(gz_payload.as_bytes()).unwrap();
        assert_eq!(gz_rec.name, "Commented Source");
        assert_eq!(gz_rec.version, "2.4.1");
        assert_eq!(inspect_review_header(gz_payload.as_bytes()).unwrap(), (false, true));
        assert!(metadata(b"gz_!!!invalid!!!").is_err());
    }
}
