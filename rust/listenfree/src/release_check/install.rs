//! The complete Inno package replaces GUI, playback core and source host as
//! one unit. Only enter the shutdown sequence after verification succeeds.
use super::{Failure, Package, transport};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::Duration,
};
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;

static CLEANING: AtomicBool = AtomicBool::new(false);

fn setup_path() -> Result<PathBuf, Failure> {
    let dirs = directories::BaseDirs::new().ok_or(Failure::Storage)?;
    Ok(dirs
        .cache_dir()
        .join("ListenFreeNext")
        .join("updates")
        .join("windows-x64-setup.exe"))
}

pub(crate) fn clean_previous() {
    // Run only after obtaining the single-instance mutex. The Inno loader may
    // still hold its own image open briefly when it restarts the application.
    if let Ok(path) = setup_path()
        && path.is_file()
    {
        CLEANING.store(true, Ordering::Release);
        if std::thread::Builder::new()
            .name("update-cleanup".into())
            .spawn(move || {
                for _ in 0..12 {
                    match fs::remove_file(&path) {
                        Ok(()) => break,
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                        Err(_) => std::thread::sleep(Duration::from_millis(250)),
                    }
                }
                CLEANING.store(false, Ordering::Release);
            })
            .is_err()
        {
            CLEANING.store(false, Ordering::Release);
        }
    }
}

fn target(main: &Path) -> Result<PathBuf, Failure> {
    let dir = main.parent().ok_or(Failure::UnsupportedInstall)?;
    if !main.is_absolute()
        || main
            .file_name()
            .is_none_or(|s| !s.eq_ignore_ascii_case("ListenFreeNext.exe"))
        || !main.is_file()
        || !dir.join("listenfree-core.exe").is_file()
        || !dir.join("listenfree-sourcehost.exe").is_file()
        || fs::read(dir.join("ListenFreeNext.portable"))
            .ok()
            .as_deref()
            != Some(b"ListenFree Next Preview portable v1\n")
    {
        return Err(Failure::UnsupportedInstall);
    }
    Ok(dir.to_owned())
}

struct PartialFile(PathBuf);
impl Drop for PartialFile {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.0);
        }
    }
}

pub(crate) struct Staged {
    // Deny concurrent writes and renames from verification through CreateProcess.
    _lock: File,
    setup: PartialFile,
    dir: PathBuf,
}

fn verify(path: &Path, pkg: &Package) -> Result<File, Failure> {
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(path)
        .map_err(|_| Failure::Storage)?;
    if file.metadata().map_err(|_| Failure::Storage)?.len() != pkg.size {
        return Err(Failure::Integrity);
    }
    let mut sha = Sha256::new();
    let mut buf = vec![0u8; 128 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|_| Failure::Storage)?;
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
    }
    let actual: String = sha.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if actual != pkg.sha256 {
        return Err(Failure::Integrity);
    }
    Ok(file)
}

pub(crate) async fn stage(pkg: Package, progress: Arc<AtomicU8>) -> Result<Staged, Failure> {
    while CLEANING.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let main = std::env::current_exe().map_err(|_| Failure::UnsupportedInstall)?;
    stage_at(pkg, progress, &main, setup_path()?).await
}

async fn stage_at(
    pkg: Package,
    progress: Arc<AtomicU8>,
    main: &Path,
    path: PathBuf,
) -> Result<Staged, Failure> {
    let dir = target(main)?;
    fs::create_dir_all(path.parent().ok_or(Failure::Storage)?).map_err(|_| Failure::Storage)?;
    let file = tokio::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .await
        .map_err(|_| Failure::Storage)?;
    let setup = PartialFile(path);
    transport::download(&pkg, file, &progress).await?;
    tokio::task::spawn_blocking(move || {
        let lock = verify(&setup.0, &pkg)?;
        Ok(Staged {
            _lock: lock,
            setup,
            dir,
        })
    })
    .await
    .map_err(|_| Failure::Storage)?
}

impl Staged {
    pub(crate) fn launch(mut self) -> Result<(), Failure> {
        let mut dir_arg = std::ffi::OsString::from("/DIR=");
        dir_arg.push(&self.dir);
        let mut cmd = Command::new(&self.setup.0);
        cmd.current_dir(&self.dir)
            .args(["/SP-", "/SILENT", "/NOCANCEL", "/NORESTART", "/LFUPDATE=1"])
            .arg(dir_arg);
        // Portable upgrades must not claim the registered installation or
        // create shortcuts. Inno uses uninsNNN.dat for its uninstall log.
        let installed = fs::read_dir(&self.dir)
            .map_err(|_| Failure::Storage)?
            .filter_map(Result::ok)
            .any(|entry| {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                name.strip_prefix("unins")
                    .and_then(|n| n.strip_suffix(".dat"))
                    .is_some_and(|n| n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit()))
                    && entry.path().with_extension("exe").is_file()
            });
        if !installed {
            cmd.arg("/LFPORTABLE=1");
        }
        cmd.spawn().map_err(|_| Failure::Launch)?;
        // The loader reopens its own file for unpacking. Transfer cleanup
        // to the next startup only after CreateProcess succeeded.
        self.setup.0.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::release_check::{Outcome, Source, classify};

    #[test]
    fn verify_real_file_deny_overwrite_and_reject_mismatch() {
        let path =
            std::env::temp_dir().join(format!("lf-verify-{:016x}.tmp", rand::random::<u64>()));
        File::create_new(&path).unwrap();
        let guard = PartialFile(path);
        fs::write(&guard.0, b"abc").unwrap();
        let mut pkg = Package {
            tag: "v1.1.0".into(),
            id: 42,
            size: 3,
            source: Source::Anonymous,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        };
        let lock = verify(&guard.0, &pkg).unwrap();
        assert!(fs::write(&guard.0, b"bcd").is_err());
        drop(lock);
        pkg.size = 4;
        assert!(matches!(verify(&guard.0, &pkg), Err(Failure::Integrity)));
        pkg.size = 3;
        fs::write(&guard.0, b"bcd").unwrap();
        assert!(matches!(verify(&guard.0, &pkg), Err(Failure::Integrity)));
        assert_eq!(target(&guard.0), Err(Failure::UnsupportedInstall));
    }

    #[tokio::test]
    #[ignore = "downloads and verifies the real latest private asset, never executes it"]
    async fn download_latest_installer() {
        let data = transport::metadata(Source::Cli, None).await.unwrap();
        let Outcome::Available(pkg) = classify(&data, "0.0.0", Source::Cli).unwrap() else {
            panic!()
        };
        let path =
            std::env::temp_dir().join(format!("lf-download-{:016x}.tmp", rand::random::<u64>()));
        let f = tokio::fs::File::create_new(&path).await.unwrap();
        let guard = PartialFile(path);
        let progress = AtomicU8::new(0);
        transport::download(&pkg, f, &progress).await.unwrap();
        assert_eq!(progress.load(std::sync::atomic::Ordering::Relaxed), 100);
        verify(&guard.0, &pkg).unwrap();
    }
}
