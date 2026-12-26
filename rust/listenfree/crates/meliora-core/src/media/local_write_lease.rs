//! Cross-process read/write lease for local audio tag replacement. The actual
//! decoder and *prepared* decoder hold shared leases for their lifetime.
//! Writers only take an exclusive lease around the atomic replacement.
//! No per-frame or PCM-path work. Stripes bound the number of zero-byte files;
//! an unlikely unrelated collision delays the write, never bypasses it.
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
};

#[derive(Debug, thiserror::Error)]
pub enum WriteLeaseError {
    #[error("Audio file is currently decoded or preloaded")]
    Busy,
    #[error("Cannot establish safe media write lease: {0}")]
    Io(#[from] io::Error),
}
pub struct MediaLease(#[allow(dead_code)] File);
const STRIPES: usize = 1024;

fn plain(meta: &fs::Metadata) -> bool {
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
fn root() -> io::Result<PathBuf> {
    // UI and independent core inherit the same user's temporary directory.
    // Do not store paths, media contents, credentials or logs in lease files.
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .ok_or_else(|| io::Error::other("No user profile for media lease"))?;
    let home = fs::canonicalize(home)?;
    let digest = Sha256::digest(home.as_os_str().as_encoded_bytes());
    let name = digest[..12]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let root = std::env::temp_dir().join(format!("listenfree-media-lease-v1-{name}"));
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(&root) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = fs::symlink_metadata(&root)?;
    if !plain(&meta) || !meta.is_dir() {
        return Err(io::Error::other("Unsafe media lease directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.uid() != fs::metadata(home)?.uid() || meta.mode() & 0o077 != 0 {
            return Err(io::Error::other("Media lease directory is not private"));
        }
    }
    Ok(root)
}
fn lock_path(root: &Path, path: &Path) -> io::Result<PathBuf> {
    let canonical = fs::canonicalize(path)?;
    #[cfg(windows)]
    let digest = Sha256::digest(canonical.to_string_lossy().to_lowercase().as_bytes());
    #[cfg(not(windows))]
    let digest = Sha256::digest(canonical.as_os_str().as_encoded_bytes());
    let stripe = u16::from_le_bytes([digest[0], digest[1]]) as usize % STRIPES;
    Ok(root.join(format!("{stripe:04}.lock")))
}
fn open_lock(root: &Path, path: &Path) -> io::Result<File> {
    let lock = lock_path(root, path)?;
    match fs::symlink_metadata(&lock) {
        Ok(meta) if plain(&meta) && meta.is_file() => {}
        Ok(_) => return Err(io::Error::other("Unsafe media lease file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock)?;
    let meta = file.metadata()?;
    if !meta.is_file() || !plain(&fs::symlink_metadata(&lock)?) {
        return Err(io::Error::other("Unsafe media lease file"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(io::Error::other("Media lease file is linked"));
        }
    }
    Ok(file)
}
fn reader_at(root: &Path, path: &Path) -> io::Result<MediaLease> {
    let file = open_lock(root, path)?;
    // A writer never waits while holding this lock, and only holds it around
    // replacement. Opening local media is already outside the PCM callback.
    // This lets a racing manual selection play the newly replaced file rather
    // than be mistaken for a bad track and automatically skipped.
    file.lock_shared()?;
    Ok(MediaLease(file))
}
fn writer_at(root: &Path, path: &Path) -> Result<MediaLease, WriteLeaseError> {
    let file = open_lock(root, path)?;
    match file.try_lock() {
        Ok(()) => Ok(MediaLease(file)),
        Err(fs::TryLockError::WouldBlock) => Err(WriteLeaseError::Busy),
        Err(fs::TryLockError::Error(e)) => Err(e.into()),
    }
}
pub fn reader(path: &Path) -> io::Result<Option<MediaLease>> {
    if super::is_http_path(path) {
        return Ok(None);
    }
    reader_at(&root()?, path).map(Some)
}
pub fn try_writer(path: &Path) -> Result<MediaLease, WriteLeaseError> {
    if super::is_http_path(path) {
        return Err(io::Error::other("Remote media cannot be tagged").into());
    }
    writer_at(&root()?, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_readers_and_exclusive_replace_serialize() {
        let dir = meliora_test_support::TestDir::new("media-file-lease");
        let audio = dir.join("fixture.wav");
        fs::write(&audio, b"synthetic").unwrap();
        let locks = dir.join("locks");
        fs::create_dir(&locks).unwrap();
        let a = reader_at(&locks, &audio).unwrap();
        let b = reader_at(&locks, &audio).unwrap();
        assert!(matches!(
            writer_at(&locks, &audio),
            Err(WriteLeaseError::Busy)
        ));
        drop(a);
        assert!(matches!(
            writer_at(&locks, &audio),
            Err(WriteLeaseError::Busy)
        ));
        drop(b);
        let writer = writer_at(&locks, &audio).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let _guard = reader_at(&locks, &audio).unwrap();
            tx.send(()).unwrap();
        });
        assert!(
            rx.recv_timeout(std::time::Duration::from_millis(30))
                .is_err()
        );
        drop(writer);
        rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        thread.join().unwrap();
    }
}
