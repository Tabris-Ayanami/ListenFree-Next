//! Cross-process playback opt-in. The independent playback process must not
//! rely on the UI's in-memory account epoch, nor on a previously issued URL.
use super::{AccountError, AccountStore, Provider};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MARKER: &str = "bilibili-playback.v1";
const MAX_PROFILE: u64 = 1024 * 1024;
const MAX_CREDENTIAL: u64 = 64 * 1024;

fn is_plain(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !meta.file_type().is_symlink()
}
fn bounded(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !is_plain(&meta) || !meta.is_file() || meta.len() == 0 || meta.len() > limit {
        return None;
    }
    let mut data = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_end(&mut data)
        .ok()?;
    (data.len() as u64 <= limit).then_some(data)
}
fn valid_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && is_plain(&m))
}
fn enabled(root: &Path) -> bool {
    let Some(profile) = root.parent() else {
        return false;
    };
    if !valid_dir(profile) || !valid_dir(root) {
        return false;
    }
    bounded(&profile.join("settings.json"), MAX_PROFILE)
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| {
            v.pointer("/interface/bilibili_source_enabled")
                .and_then(|v| v.as_bool())
        })
        == Some(true)
}
fn fingerprint(root: &Path, credential: &Path) -> Option<String> {
    if !enabled(root) {
        return None;
    }
    Some(
        Sha256::digest(bounded(credential, MAX_CREDENTIAL)?)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    )
}
fn valid_hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct BiliGrant {
    root: PathBuf,
    credential: PathBuf,
    revision: String,
}
impl std::fmt::Debug for BiliGrant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BiliGrant(<redacted>)")
    }
}
impl BiliGrant {
    fn read(root: &Path, credential: &Path) -> Option<Self> {
        let fingerprint = fingerprint(root, credential)?;
        let bytes = bounded(&root.join(MARKER), 129)?;
        let (revision, stored) = std::str::from_utf8(&bytes).ok()?.split_once('\n')?;
        if !valid_hex(revision) || stored != fingerprint {
            return None;
        }
        Some(Self {
            root: root.to_owned(),
            credential: credential.to_owned(),
            revision: revision.into(),
        })
    }

    // Only a deliberately initiated play action can create this marker; loading
    // a persisted queue or opening a catalog never creates new authorization.
    // create_new prevents replacing a grant concurrently. A partial or stale
    // marker is denied rather than treated as consent.
    pub(super) fn issue(root: &Path, credential: &Path) -> Result<Self, AccountError> {
        if let Some(g) = Self::read(root, credential) {
            return Ok(g);
        }
        let fingerprint = fingerprint(root, credential).ok_or(AccountError::Unverified)?;
        let revision = format!(
            "{:032x}{:032x}",
            rand::random::<u128>(),
            rand::random::<u128>()
        );
        let path = root.join(MARKER);
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .map_err(|_| AccountError::Storage)?;
        file.write_all(format!("{revision}\n{fingerprint}").as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|_| AccountError::Storage)?;
        drop(file);
        let grant = Self {
            root: root.to_owned(),
            credential: credential.to_owned(),
            revision,
        };
        grant
            .current()
            .then_some(grant)
            .ok_or(AccountError::Unverified)
    }
    pub(crate) fn revision(&self) -> &str {
        &self.revision
    }
    pub(crate) fn current(&self) -> bool {
        Self::read(&self.root, &self.credential).as_ref() == Some(self)
    }
}
pub(super) fn revoke(root: &Path) -> Result<(), AccountError> {
    if !root.exists() {
        return Ok(());
    }
    if !valid_dir(root) || !root.parent().is_some_and(valid_dir) {
        return Err(AccountError::Storage);
    }
    let path = root.join(MARKER);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Ok(m) if m.is_file() && is_plain(&m) => {
            fs::remove_file(path).map_err(|_| AccountError::Storage)
        }
        _ => Err(AccountError::Storage),
    }
}
impl AccountStore {
    pub(crate) fn capture_bili_grant(&self, revision: &str) -> Option<BiliGrant> {
        if !cfg!(windows) {
            return None;
        }
        let grant = BiliGrant::read(&self.root, &self.file(Provider::Bilibili))?;
        (grant.revision() == revision).then_some(grant)
    }
    /// Called by the explicit local play action, not from a render path.
    pub(crate) fn issue_bili_grant(&self) -> Result<BiliGrant, AccountError> {
        let ep = super::epoch(Provider::Bilibili);
        let _lock = ep.lock.lock().map_err(|_| AccountError::Storage)?;
        let file = self.file(Provider::Bilibili);
        if super::platform_load(&self.root, &file, Provider::Bilibili)?.is_none() {
            return Err(AccountError::Unverified);
        }
        BiliGrant::issue(&self.root, &file)
    }
    /// Immediate durable revocation for the original source-disable setting.
    pub fn revoke_bili_playback(&self) -> Result<(), AccountError> {
        let ep = super::epoch(Provider::Bilibili);
        let _lock = ep.lock.lock().map_err(|_| AccountError::Storage)?;
        let result = revoke(&self.root);
        ep.revoke();
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use meliora_test_support::TestDir;
    #[test]
    fn cross_process_generation_fails_closed_and_reenable_never_revives_old_grant() {
        let profile = TestDir::new("bili-grant");
        let root = profile.path().join("provider-accounts");
        fs::create_dir(&root).unwrap();
        let credential = root.join("bilibili.dpapi");
        let settings = profile.path().join("settings.json");
        let enable = |on| {
            fs::write(
                &settings,
                serde_json::json!({"interface":{"bilibili_source_enabled":on}}).to_string(),
            )
            .unwrap()
        };
        fs::write(&credential, b"synthetic ciphertext A").unwrap();
        enable(false);
        assert!(BiliGrant::issue(&root, &credential).is_err());
        enable(true);
        let a = BiliGrant::issue(&root, &credential).unwrap();
        assert_eq!(BiliGrant::read(&root, &credential).unwrap(), a);
        assert!(a.current());
        revoke(&root).unwrap();
        enable(false);
        assert!(!a.current());
        enable(true);
        let b = BiliGrant::issue(&root, &credential).unwrap();
        assert_ne!(a, b);
        assert!(!a.current());
        fs::write(&credential, b"synthetic ciphertext B").unwrap();
        assert!(!b.current());
        assert!(BiliGrant::issue(&root, &credential).is_err());
        revoke(&root).unwrap();
        let c = BiliGrant::issue(&root, &credential).unwrap();
        assert_ne!(b, c);
        fs::write(&settings, b"corrupt").unwrap();
        assert!(!c.current());
    }
}
