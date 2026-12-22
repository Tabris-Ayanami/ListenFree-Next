use std::{
    ffi::OsStr,
    fs::{self, Metadata, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
};

use directories::ProjectDirs;

static PROJECT_DIRS: OnceLock<ProjectDirs> = OnceLock::new();

// The optional marker is shipped beside a private portable executable. An
// ordinary installation without this marker retains its isolated platform path.
pub const PORTABLE_MARKER_FILE: &str = "ListenFreeNext.portable";
pub const PORTABLE_MARKER_CONTENT: &[u8] = b"ListenFree Next Preview portable v1\n";
const PORTABLE_PROFILE_DIR: &str = "ListenFreeNextPreview-data";
const PROFILE_MARKER_FILE: &str = ".listenfree-next-preview-profile";
const PROFILE_MARKER_CONTENT: &[u8] = b"ListenFree Next Preview profile v1\n";
static PORTABLE_ROOT: OnceLock<PathBuf> = OnceLock::new();

fn regular_path(meta: &Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Directory junctions and other reparse points may not report symlink.
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    true
}

fn invalid_profile(path: &Path, reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("{}: {reason}", path.display()))
}

fn marker_matches(path: &Path, expected: &[u8]) -> io::Result<bool> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    if !regular_path(&meta) || !meta.is_file() || meta.len() != expected.len() as u64 {
        return Err(invalid_profile(path, "invalid or redirected preview marker"));
    }
    if fs::read(path)? != expected {
        return Err(invalid_profile(path, "unexpected preview marker contents"));
    }
    Ok(true)
}

/// Create only a dedicated directory; never follow a symlink/junction or adopt
/// an unrelated existing profile. A failed or crashed initialization remains
/// recognizable as invalid and is never silently erased or migrated.
fn checked_directory(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if regular_path(&meta) && meta.is_dir() => Ok(()),
        Ok(_) => Err(invalid_profile(path, "expected a non-redirected directory")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir(path),
        Err(e) => Err(e),
    }
}

fn prepare_portable_profile(exe: &Path) -> io::Result<Option<PathBuf>> {
    if !exe.is_absolute() {
        return Err(invalid_profile(exe, "expected absolute executable path"));
    }
    let parent = exe.parent().ok_or_else(|| invalid_profile(exe, "missing executable directory"))?;
    let launch_marker = parent.join(PORTABLE_MARKER_FILE);
    if !marker_matches(&launch_marker, PORTABLE_MARKER_CONTENT)? {
        return Ok(None);
    }
    let root = parent.join(PORTABLE_PROFILE_DIR);
    let profile_marker = root.join(PROFILE_MARKER_FILE);
    match fs::symlink_metadata(&root) {
        Ok(meta) if regular_path(&meta) && meta.is_dir() => {
            if !marker_matches(&profile_marker, PROFILE_MARKER_CONTENT)? {
                return Err(invalid_profile(&root, "existing directory is not a ListenFree preview profile"));
            }
        }
        Ok(_) => return Err(invalid_profile(&root, "portable profile directory is redirected or not a directory")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            fs::create_dir(&root)?;
            let mut marker = OpenOptions::new().write(true).create_new(true).open(&profile_marker)?;
            marker.write_all(PROFILE_MARKER_CONTENT)?;
            marker.sync_all()?;
        }
        Err(e) => return Err(e),
    }
    // Reject redirected immediate inputs (settings, database, log files and
    // cache directory roots) without a recursive scan of a potentially large cache.
    for dir in [root.join("data"), root.join("logs")] {
        checked_directory(&dir)?;
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if !regular_path(&fs::symlink_metadata(&path)?) {
                return Err(invalid_profile(&path, "redirected portable profile entry"));
            }
        }
    }
    Ok(Some(root))
}

/// Called once after the preview's Windows single-instance guard, before
/// logging, settings, database, and cache access. Marker-less startup is unchanged.
/// Internal and OS-triggered restarts see the same marker beside the executable.
pub fn initialize_preview_paths(exe: &Path) -> io::Result<()> {
    if let Some(root) = prepare_portable_profile(exe)? {
        PORTABLE_ROOT.set(root).map_err(|_| io::Error::other("preview paths are already initialized"))?;
    }
    Ok(())
}

pub fn portable_preview_root() -> Option<&'static Path> {
    PORTABLE_ROOT.get().map(PathBuf::as_path)
}


fn dirs_for(org: &str, app: &str) -> ProjectDirs {
    ProjectDirs::from("org", org, app).expect("couldn't generate project dirs")
}

pub fn project_dirs() -> &'static ProjectDirs {
    PROJECT_DIRS.get_or_init(|| dirs_for("", "ListenFreeNextPreview"))
}

pub fn data_dir() -> PathBuf {
    portable_preview_root()
        .map(|root| root.join("data"))
        .unwrap_or_else(|| project_dirs().data_dir().to_path_buf())
}

pub fn log_dir() -> PathBuf {
    // Portable profile takes precedence over the diagnostic environment override,
    // so the bundled application cannot accidentally write logs outside its folder.
    if let Some(root) = portable_preview_root() {
        return root.join("logs");
    }
    log_dir_in(
        project_dirs(),
        std::env::var_os("LISTENFREE_PREVIEW_LOG_DIR").as_deref(),
    )
}

/// 把旧 `li-ming1/meliora` 命名遗留的数据目录与日志目录迁到当前 `meliora`
/// 名下。新目录已存在时重跑即空操作；任一源目录缺失则整段搬迁跳过。
/// 每棵搬迁失败的目录树各返回一条记录，供 `main` 在 logger 起来后统一
/// 打日志（本函数运行在 `logging::init` 之前）。
pub fn migrate_legacy_li_ming1_dirs() -> Vec<std::io::Error> {
    migrate_legacy_dirs_from("li-ming1", "meliora")
}

/// 把旧 `mailliw/hummingbird` 命名遗留的数据目录与日志目录迁到当前
/// `meliora` 名下。新目录已存在时重跑即空操作；任一源目录缺失则整段搬迁跳过。
/// 每棵搬迁失败的目录树各返回一条记录，供 `main` 在 logger 起来后统一
/// 打日志（本函数运行在 `logging::init` 之前）。
pub fn migrate_legacy_dirs() -> Vec<std::io::Error> {
    migrate_legacy_dirs_from("mailliw", "hummingbird")
}

/// 两个旧目录迁移共用的实现：把 `org/app` 的数据目录与本地数据目录搬到当前
/// `meliora` 名下。两棵树都会尝试，各自的失败分别返回。
fn migrate_legacy_dirs_from(org: &str, app: &str) -> Vec<std::io::Error> {
    let legacy = dirs_for(org, app);
    let mut failures = Vec::new();
    if let Err(err) = migrate_tree(legacy.data_dir(), &data_dir()) {
        failures.push(err);
    }
    if let Err(err) = migrate_tree(legacy.data_local_dir(), &log_dir_for_current()) {
        failures.push(err);
    }
    failures
}

fn log_dir_for_current() -> PathBuf {
    log_dir_in(project_dirs(), None)
}

fn migrate_tree(old: &Path, new: &Path) -> std::io::Result<()> {
    if !old.is_dir() || new.exists() {
        return Ok(());
    }
    if let Some(parent) = new.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::rename(old, new).is_err() {
        // 跨卷搬迁时回退到"先复制再删除"
        if let Err(err) = copy_recursive(old, new) {
            // 复制中途失败会留下半成品 `new`；删掉它，下次启动才会重试而非
            // 永久跳过搬迁。整体删除是安全的：上面的 `new.exists()` 门槛保证
            // 此处没有任何既有内容。
            let _ = std::fs::remove_dir_all(new);
            return Err(err);
        }
        let _ = std::fs::remove_dir_all(old);
    }
    Ok(())
}

fn copy_recursive(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_recursive(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn log_dir_in(dirs: &ProjectDirs, override_dir: Option<&OsStr>) -> PathBuf {
    override_dir
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| default_log_dir(dirs))
}

fn default_log_dir(dirs: &ProjectDirs) -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        dirs.state_dir()
            .unwrap_or_else(|| dirs.data_local_dir())
            .to_path_buf()
    }

    #[cfg(not(target_os = "linux"))]
    {
        dirs.data_local_dir().to_path_buf()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_log_dir_uses_platform_default() {
        let dirs = dirs_for("", "meliora");

        #[cfg(target_os = "linux")]
        assert_eq!(
            default_log_dir(&dirs),
            dirs.state_dir().unwrap().to_path_buf()
        );

        #[cfg(not(target_os = "linux"))]
        assert_eq!(default_log_dir(&dirs), dirs.data_local_dir().to_path_buf());
    }

    #[test]
    fn log_dir_prefers_environment_override() {
        let dirs = dirs_for("", "meliora");
        let override_dir = std::env::temp_dir().join("meliora-log-override");

        assert_eq!(
            log_dir_in(&dirs, Some(override_dir.as_os_str())),
            override_dir,
        );
    }

    #[test]
    fn empty_log_dir_override_is_ignored() {
        let dirs = dirs_for("", "meliora");

        assert_eq!(
            log_dir_in(&dirs, Some(OsStr::new(""))),
            default_log_dir(&dirs),
        );
    }

    #[test]
    fn markerless_preview_does_not_create_portable_directory() {
        let dir = meliora_test_support::TestDir::new("listenfree-portable-unmarked");
        assert_eq!(prepare_portable_profile(&dir.join("player.exe")).unwrap(), None);
        assert!(!dir.join(PORTABLE_PROFILE_DIR).exists());
    }

    #[test]
    fn valid_portable_marker_creates_isolated_profile_and_preserves_settings() {
        let dir = meliora_test_support::TestDir::new("listenfree-portable-valid");
        fs::write(dir.join(PORTABLE_MARKER_FILE), PORTABLE_MARKER_CONTENT).unwrap();
        let exe = dir.join("player.exe");
        let root = prepare_portable_profile(&exe).unwrap().unwrap();
        assert_eq!(root, dir.join(PORTABLE_PROFILE_DIR));
        assert_eq!(fs::read(root.join(PROFILE_MARKER_FILE)).unwrap(), PROFILE_MARKER_CONTENT);
        assert!(root.join("data").is_dir());
        assert!(root.join("logs").is_dir());
        let sentinel = root.join("data/settings.json");
        fs::write(&sentinel, b"KEEP").unwrap();
        assert_eq!(prepare_portable_profile(&exe).unwrap(), Some(root));
        assert_eq!(fs::read(sentinel).unwrap(), b"KEEP");
    }

    #[test]
    fn invalid_launch_marker_fails_closed() {
        let dir = meliora_test_support::TestDir::new("listenfree-portable-invalid-marker");
        fs::write(dir.join(PORTABLE_MARKER_FILE), b"invalid").unwrap();
        assert!(prepare_portable_profile(&dir.join("player.exe")).is_err());
        assert!(!dir.join(PORTABLE_PROFILE_DIR).exists());
    }

    #[test]
    fn existing_unmarked_profile_is_not_adopted_or_overwritten() {
        let dir = meliora_test_support::TestDir::new("listenfree-portable-unowned");
        fs::write(dir.join(PORTABLE_MARKER_FILE), PORTABLE_MARKER_CONTENT).unwrap();
        let root = dir.join(PORTABLE_PROFILE_DIR);
        fs::create_dir(&root).unwrap();
        fs::write(root.join("sentinel"), b"KEEP").unwrap();
        assert!(prepare_portable_profile(&dir.join("player.exe")).is_err());
        assert_eq!(fs::read(root.join("sentinel")).unwrap(), b"KEEP");
        assert!(!root.join(PROFILE_MARKER_FILE).exists());
        assert!(!root.join("data").exists());
    }

    #[cfg(unix)]
    #[test]
    fn portable_roots_and_markers_do_not_follow_symlinks() {
        use std::os::unix::fs::symlink;
        let dir = meliora_test_support::TestDir::new("listenfree-portable-links");
        let outside = dir.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("sentinel"), b"KEEP").unwrap();
        fs::write(outside.join("marker"), PORTABLE_MARKER_CONTENT).unwrap();
        let launch = dir.join(PORTABLE_MARKER_FILE);
        symlink(outside.join("marker"), &launch).unwrap();
        let exe = dir.join("player.exe");
        assert!(prepare_portable_profile(&exe).is_err());
        fs::remove_file(launch).unwrap();
        fs::write(dir.join(PORTABLE_MARKER_FILE), PORTABLE_MARKER_CONTENT).unwrap();
        let root = dir.join(PORTABLE_PROFILE_DIR);
        symlink(&outside, &root).unwrap();
        assert!(prepare_portable_profile(&exe).is_err());
        fs::remove_file(&root).unwrap();
        let created = prepare_portable_profile(&exe).unwrap().unwrap();
        fs::remove_dir(created.join("data")).unwrap();
        symlink(&outside, created.join("data")).unwrap();
        assert!(prepare_portable_profile(&exe).is_err());
        fs::remove_file(created.join("data")).unwrap();
        fs::create_dir(created.join("data")).unwrap();
        symlink(outside.join("sentinel"), created.join("data/settings.json")).unwrap();
        assert!(prepare_portable_profile(&exe).is_err());
        assert_eq!(fs::read(outside.join("sentinel")).unwrap(), b"KEEP");
    }

    #[cfg(windows)]
    #[test]
    fn copy_fallback_failure_removes_partial_destination() {
        use std::os::windows::fs::OpenOptionsExt;

        let base = std::env::temp_dir().join("meliora-mig-test-partial");
        let old = base.join("old");
        let new = base.join("new");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(old.join("nested")).unwrap();
        std::fs::write(old.join("a.txt"), b"a").unwrap();
        let locked = old.join("nested").join("locked.bin");
        std::fs::write(&locked, b"locked").unwrap();

        // 以无共享标志打开并持有该文件，既拒绝 `old` 的改名（其下有打开的子孙），
        // 也拒绝该文件自身的复制，从而把 migrate_tree 逼进一次中途失败的
        // "先复制再删除"尝试
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&locked)
            .unwrap();

        let err = migrate_tree(&old, &new).expect_err("mid-copy failure should propagate");
        drop(lock);
        assert!(
            !new.exists(),
            "half-built destination must be removed so the next start can \
             retry (copy error: {err})"
        );
        assert!(old.is_dir());

        // 锁释放后，下一次启动即可完成搬迁
        migrate_tree(&old, &new).unwrap();
        assert!(new.join("a.txt").exists());
        assert!(new.join("nested").join("locked.bin").exists());
        assert!(!old.exists());

        let _ = std::fs::remove_dir_all(&base);
    }
}
