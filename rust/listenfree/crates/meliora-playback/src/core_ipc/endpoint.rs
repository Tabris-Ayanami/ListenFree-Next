//! Per-user rendezvous. No credentials in argv, environment or transport.
//! Endpoint authentication does not rely on TCP isolation alone.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use zeroize::{Zeroize, Zeroizing};

const MAX_DESCRIPTOR: usize = 16 * 1024;
// Relative controls require a matching GUI and independent core.
pub const ENDPOINT_VERSION: u32 = 3;
const ENDPOINT_NAME: &str = "endpoint-v1.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Descriptor {
    version: u32,
    port: u16,
    instance: [u8; 16],
    protected_key: Vec<u8>,
}
pub struct Endpoint {
    pub port: u16,
    pub instance: [u8; 16],
    pub(crate) key: Zeroizing<[u8; 32]>,
}
fn regular(meta: &Metadata) -> bool {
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
#[cfg(unix)]
fn same_user_private(meta: &Metadata) -> bool {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    meta.uid() == unsafe { libc::geteuid() } && meta.permissions().mode() & 0o077 == 0
}
#[cfg(not(unix))]
fn same_user_private(_: &Metadata) -> bool {
    true
}
fn verify_private(path: &Path, directory: bool) -> Result<()> {
    let meta = fs::symlink_metadata(path).context("private core endpoint is unavailable")?;
    ensure!(
        regular(&meta)
            && same_user_private(&meta)
            && if directory {
                meta.is_dir()
            } else {
                meta.is_file()
            },
        "unsafe core endpoint path"
    );
    Ok(())
}
pub fn state_directory(profile: &Path, create: bool) -> Result<PathBuf> {
    ensure!(
        profile.is_absolute(),
        "core profile must be an absolute local directory"
    );
    let profile = profile
        .canonicalize()
        .context("core profile does not exist")?;
    ensure!(profile.is_dir(), "core profile must be a directory");
    let dir = profile.join("listenfree-core");
    if create && !dir.exists() {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    verify_private(&dir, true)?;
    Ok(dir)
}
fn private_new(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    Ok(options.open(path)?)
}
fn private_open(path: &Path) -> Result<File> {
    verify_private(path, false)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let f = options.open(path)?;
    let meta = f.metadata()?;
    ensure!(
        regular(&meta) && meta.is_file() && same_user_private(&meta),
        "unsafe core descriptor file"
    );
    Ok(f)
}
/// Try the existing private per-profile lock without conflating an unsafe
/// path or I/O failure with a lock held by another live process.
pub(super) fn try_profile_lock(dir: &Path, name: &str) -> Result<Option<File>> {
    ensure!(matches!(name, "host.lock" | "launch.lock"), "invalid core lock name");
    let path = dir.join(name);
    let f = match private_new(&path) {
        Ok(f) => f,
        Err(_) => {
            verify_private(&path, false)?;
            let mut options = OpenOptions::new();
            options.read(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.custom_flags(libc::O_NOFOLLOW);
            }
            options.open(&path)?
        }
    };
    let meta = f.metadata()?;
    ensure!(
        regular(&meta) && meta.is_file() && same_user_private(&meta),
        "unsafe core lock file"
    );
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
    }
}
/// Hold the host lock for the entire server lifetime. A crashed host's file can
/// remain, but no second host starts while the first retains its lock.
pub fn acquire_host_lock(dir: &Path) -> Result<File> {
    try_profile_lock(dir, "host.lock")?
        .context("playback core is already running for this profile")
}
impl Endpoint {
    pub fn new(port: u16) -> Self {
        Self {
            port,
            instance: rand::random(),
            key: Zeroizing::new(rand::random()),
        }
    }
    pub fn publish(&self, dir: &Path) -> Result<()> {
        verify_private(dir, true)?;
        let protected_key = protect(dir, &self.key[..], true)?;
        let mut descriptor = Descriptor {
            version: ENDPOINT_VERSION,
            port: self.port,
            instance: self.instance,
            protected_key: protected_key.to_vec(),
        };
        let encoded = serde_json::to_vec(&descriptor);
        descriptor.protected_key.zeroize();
        let data = Zeroizing::new(encoded?);
        ensure!(
            data.len() <= MAX_DESCRIPTOR,
            "core endpoint descriptor too large"
        );
        let path = dir.join(ENDPOINT_NAME);
        if fs::symlink_metadata(&path).is_ok() {
            verify_private(&path, false)?;
        }
        let tmp = dir.join(format!("endpoint-{}.tmp", rand::random::<u64>()));
        let mut f = private_new(&tmp)?;
        let result = (|| -> Result<()> {
            f.write_all(&data)?;
            f.sync_all()?;
            drop(f);
            fs::rename(&tmp, &path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }
    pub fn load(dir: &Path) -> Result<Self> {
        verify_private(dir, true)?;
        let file = private_open(&dir.join(ENDPOINT_NAME))?;
        ensure!(
            file.metadata()?.len() <= MAX_DESCRIPTOR as u64,
            "core endpoint descriptor too large"
        );
        let mut bytes = Zeroizing::new(Vec::new());
        file.take((MAX_DESCRIPTOR + 1) as u64)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() <= MAX_DESCRIPTOR,
            "core endpoint descriptor too large"
        );
        let mut d: Descriptor = serde_json::from_slice(&bytes)?;
        ensure!(
            d.version == ENDPOINT_VERSION && d.port != 0,
            "unsupported core endpoint version"
        );
        let encrypted = Zeroizing::new(std::mem::take(&mut d.protected_key));
        let raw = protect(dir, &encrypted, false)?;
        let key: [u8; 32] = raw
            .as_slice()
            .try_into()
            .map_err(|_| anyhow::anyhow!("invalid core credential"))?;
        Ok(Self {
            port: d.port,
            instance: d.instance,
            key: Zeroizing::new(key),
        })
    }
    pub fn remove_own(&self, dir: &Path) {
        if Endpoint::load(dir).is_ok_and(|e| e.instance == self.instance) {
            let _ = fs::remove_file(dir.join(ENDPOINT_NAME));
        }
    }
}
#[cfg(unix)]
fn protect(_: &Path, bytes: &[u8], _: bool) -> Result<Zeroizing<Vec<u8>>> {
    // Only inside a verified owner-only 0700 directory / 0600 file.
    Ok(Zeroizing::new(bytes.to_vec()))
}
#[cfg(windows)]
fn protect(dir: &Path, bytes: &[u8], encrypt: bool) -> Result<Zeroizing<Vec<u8>>> {
    use sha2::{Digest, Sha256};
    use std::ptr;
    #[repr(C)]
    struct Blob {
        len: u32,
        data: *mut u8,
    }
    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            input: *const Blob,
            description: *const u16,
            entropy: *const Blob,
            reserved: *const core::ffi::c_void,
            prompt: *const core::ffi::c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
        fn CryptUnprotectData(
            input: *const Blob,
            description: *mut *mut u16,
            entropy: *const Blob,
            reserved: *const core::ffi::c_void,
            prompt: *const core::ffi::c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(memory: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }
    let mut entropy = Zeroizing::new(<[u8; 32]>::from(
        Sha256::new()
            .chain_update(b"ListenFreeNext/PlaybackCore/v1\0")
            .chain_update(dir.to_string_lossy().as_bytes())
            .finalize(),
    ));
    let entropy_blob = Blob {
        len: 32,
        data: entropy.as_mut_ptr(),
    };
    let input = Blob {
        len: u32::try_from(bytes.len())?,
        data: bytes.as_ptr() as *mut u8,
    };
    let mut out = Blob {
        len: 0,
        data: ptr::null_mut(),
    };
    // Current-user DPAPI, CRYPTPROTECT_UI_FORBIDDEN. No machine-wide or plaintext fallback.
    let ok = unsafe {
        if encrypt {
            CryptProtectData(
                &input,
                ptr::null(),
                &entropy_blob,
                ptr::null(),
                ptr::null(),
                1,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                &entropy_blob,
                ptr::null(),
                ptr::null(),
                1,
                &mut out,
            )
        }
    };
    if ok == 0 || out.data.is_null() {
        if !out.data.is_null() {
            unsafe {
                LocalFree(out.data.cast());
            }
        }
        bail!("core credential protection failed");
    }
    let n = out.len as usize;
    let result = if n > 0 && n <= MAX_DESCRIPTOR {
        Ok(Zeroizing::new(
            unsafe { std::slice::from_raw_parts(out.data, n) }.to_vec(),
        ))
    } else {
        Err(anyhow::anyhow!("invalid protected core credential"))
    };
    unsafe {
        if !encrypt {
            for i in 0..n {
                ptr::write_volatile(out.data.add(i), 0);
            }
        }
        LocalFree(out.data.cast());
    }
    result
}
#[cfg(not(any(unix, windows)))]
fn protect(_: &Path, _: &[u8], _: bool) -> Result<Zeroizing<Vec<u8>>> {
    bail!("protected core endpoints unsupported on this platform")
}
