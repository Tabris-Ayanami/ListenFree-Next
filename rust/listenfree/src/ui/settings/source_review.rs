//! User-initiated local LX script import. Never evaluates code or makes requests.
//! Imported scripts remain inactive. Explicit per-digest/origin consent is
//! stored separately and never starts script execution.
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

const MAX_SCRIPT: u64 = 1024 * 1024;
const MAX_HEADER: usize = 8192;
const MAX_SOURCES: usize = 128;
const MAX_GRANT: u64 = 32 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SourceRecord {
    pub digest: String,
    pub name: String,
    pub version: String,
    pub size: usize,
    pub approved_origins: Vec<String>,
    pub grant_unreadable: bool,
}

// Do not derive Debug on this type: the script may contain private credentials.
pub(crate) struct PendingSource {
    record: SourceRecord,
    bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImportError {
    Invalid,
    TooLarge,
    Io,
    Limit,
    Conflict,
}

type Result<T> = std::result::Result<T, ImportError>;

fn bounded_file(path: &Path) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path).map_err(|_| ImportError::Io)?;
    if !meta.file_type().is_file() {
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

fn metadata(bytes: &[u8]) -> Result<SourceRecord> {
    let text = std::str::from_utf8(bytes).map_err(|_| ImportError::Invalid)?;
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() || text.contains('\0') {
        return Err(ImportError::Invalid);
    }
    let mut name = String::new();
    let mut version = String::new();
    // LX header metadata: only the leading block comment, never scan JS strings.
    if let Some(header) = text
        .trim_start()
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
        approved_origins: Vec::new(),
        grant_unreadable: false,
    })
}

impl PendingSource {
    // Capture exact bytes at the user's selection; no re-open after confirmation.
    pub fn inspect(path: &Path) -> Result<Self> {
        if !path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("js"))
        {
            return Err(ImportError::Invalid);
        }
        let bytes = bounded_file(path)?;
        let record = metadata(&bytes)?;
        Ok(Self { record, bytes })
    }
    pub fn record(&self) -> &SourceRecord {
        &self.record
    }
    pub fn import(self, store: &Path) -> Result<SourceRecord> {
        fs::create_dir_all(store).map_err(|_| ImportError::Io)?;
        if !fs::symlink_metadata(store)
            .map_err(|_| ImportError::Io)?
            .file_type()
            .is_dir()
        {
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
                !entry
                    .as_ref()
                    .is_ok_and(|e| e.file_name() == "approved-origins")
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

pub(crate) fn list(store: &Path) -> Result<Vec<SourceRecord>> {
    if !store.exists() {
        return Ok(Vec::new());
    }
    if !fs::symlink_metadata(store)
        .map_err(|_| ImportError::Io)?
        .file_type()
        .is_dir()
    {
        return Err(ImportError::Invalid);
    }
    let mut output = Vec::new();
    for entry in fs::read_dir(store)
        .map_err(|_| ImportError::Io)?
        .filter(|entry| {
            !entry
                .as_ref()
                .is_ok_and(|e| e.file_name() == "approved-origins")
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
            match read_origins(store, digest) {
                Ok(origins) => record.approved_origins = origins,
                Err(_) => record.grant_unreadable = true,
            }
            output.push(record);
        }
    }
    output.sort_by(|a, b| a.digest.cmp(&b.digest));
    Ok(output)
}

pub(crate) fn remove(store: &Path, digest: &str) -> Result<()> {
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(ImportError::Invalid);
    }
    if !fs::symlink_metadata(store)
        .map_err(|_| ImportError::Io)?
        .file_type()
        .is_dir()
    {
        return Err(ImportError::Invalid);
    }
    let path = store.join(format!("{digest}.js"));
    if metadata(&bounded_file(&path)?)?.digest != digest {
        return Err(ImportError::Conflict);
    }
    revoke_origins(store, digest)?;
    fs::remove_file(path).map_err(|_| ImportError::Io)
}

fn valid_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn grant_dir(store: &Path) -> std::path::PathBuf {
    store.join("approved-origins")
}

fn verified_script(store: &Path, digest: &str) -> Result<Vec<u8>> {
    if !valid_digest(digest)
        || !fs::symlink_metadata(store)
            .map_err(|_| ImportError::Io)?
            .file_type()
            .is_dir()
    {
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
pub(crate) fn approve_origins(store: &Path, digest: &str, origins: &[String]) -> Result<()> {
    verified_script(store, digest)?;
    let canonical = meliora_core::source_origin_policy::canonical_approved_origins(origins)
        .ok_or(ImportError::Invalid)?;
    if canonical != origins {
        return Err(ImportError::Invalid);
    }
    let dir = grant_dir(store);
    fs::create_dir_all(&dir).map_err(|_| ImportError::Io)?;
    if !fs::symlink_metadata(&dir)
        .map_err(|_| ImportError::Io)?
        .file_type()
        .is_dir()
    {
        return Err(ImportError::Invalid);
    }
    let bytes = serde_json::to_vec(&canonical).map_err(|_| ImportError::Invalid)?;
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

pub(crate) fn read_origins(store: &Path, digest: &str) -> Result<Vec<String>> {
    verified_script(store, digest)?;
    let dir = grant_dir(store);
    if !dir.exists() {
        return Ok(Vec::new());
    }
    if !fs::symlink_metadata(&dir)
        .map_err(|_| ImportError::Io)?
        .file_type()
        .is_dir()
    {
        return Err(ImportError::Invalid);
    }
    let path = dir.join(format!("{digest}.json"));
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(ImportError::Io),
    };
    if !meta.file_type().is_file() || meta.len() > MAX_GRANT {
        return Err(ImportError::Invalid);
    }
    let mut f = fs::File::open(&path).map_err(|_| ImportError::Io)?;
    let mut bytes = Vec::new();
    (&mut f)
        .take(MAX_GRANT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ImportError::Io)?;
    if bytes.len() as u64 > MAX_GRANT {
        return Err(ImportError::TooLarge);
    }
    let origins: Vec<String> = serde_json::from_slice(&bytes).map_err(|_| ImportError::Invalid)?;
    let canonical = meliora_core::source_origin_policy::canonical_approved_origins(&origins)
        .ok_or(ImportError::Invalid)?;
    if canonical != origins {
        return Err(ImportError::Invalid);
    }
    Ok(canonical)
}

pub(crate) fn revoke_origins(store: &Path, digest: &str) -> Result<()> {
    if !valid_digest(digest)
        || !fs::symlink_metadata(store)
            .map_err(|_| ImportError::Io)?
            .file_type()
            .is_dir()
    {
        return Err(ImportError::Invalid);
    }
    let dir = grant_dir(store);
    if !dir.exists() {
        return Ok(());
    }
    if !fs::symlink_metadata(&dir)
        .map_err(|_| ImportError::Io)?
        .file_type()
        .is_dir()
    {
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
}
