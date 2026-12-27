//! Crash recovery is narrower than startup. A failed TCP request alone never
//! grants permission to start a process. Only the GUI that owns the failed
//! Child handle may restart it, in its original mode, with its old binding.
use super::{CoreLaunchMode, endpoint, start_under_launch_lock};
use crate::core_ipc::{Snapshot, catalog_profile_identity, source_profile_identity};
use anyhow::Result;
use meliora_core::sync::RecoveredMutex;
use std::{
    path::{Path, PathBuf},
    process::Child,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Clone)]
pub(super) struct ChildIdentity {
    dir: PathBuf,
    mode: CoreLaunchMode,
    instance: [u8; 16],
    pid: u32,
}

// One playback profile per GUI. Keep at most one failure notice, in memory
// only. A second GUI or a tray relaunch never inherits process ownership.
static FAILED_CHILD: Mutex<Option<ChildIdentity>> = Mutex::new(None);

impl ChildIdentity {
    pub(super) fn capture(child: &mut Child, dir: &Path, mode: CoreLaunchMode) -> Option<Self> {
        if mode == CoreLaunchMode::Local || child.try_wait().ok()?.is_some() {
            return None;
        }
        Some(Self {
            dir: dir.to_owned(),
            mode,
            instance: endpoint::Endpoint::load(dir).ok()?.instance,
            pid: child.id(),
        })
    }

    pub(super) fn exited(self, successful: bool) {
        if !successful {
            *FAILED_CHILD.lock_recovered() = Some(self);
        }
    }

    fn owns(&self, instance: [u8; 16], pid: u32) -> bool {
        pid != 0 && self.instance == instance && self.pid == pid
    }

    fn binding_matches(
        &self,
        data: &Path,
        catalog: Option<[u8; 32]>,
        source: Option<[u8; 32]>,
    ) -> Result<bool> {
        if catalog != Some(catalog_profile_identity(data)?) {
            return Ok(false);
        }
        Ok(match self.mode {
            CoreLaunchMode::Local => false,
            CoreLaunchMode::Library => source.is_none(),
            CoreLaunchMode::Authorized => {
                cfg!(all(windows, feature = "online_sources"))
                    && source == Some(source_profile_identity(data)?)
            }
        })
    }
}

#[derive(Default)]
pub(in crate::core_ipc) struct Recovery {
    launches: u8,
}

impl Recovery {
    pub(in crate::core_ipc) fn delay(failures: u32) -> Duration {
        Duration::from_millis(500 << failures.min(4))
    }

    pub(in crate::core_ipc) fn disconnected(&mut self, uptime: Duration) {
        // A successful handshake immediately followed by another crash
        // must not grant a fresh restart budget.
        if uptime >= Duration::from_secs(60) {
            self.launches = 0;
        }
    }

    pub(in crate::core_ipc) fn restart(
        &mut self,
        profile: &Path,
        previous: &Snapshot,
        cancelled: impl Fn() -> bool,
    ) -> Result<bool> {
        if self.launches >= 2 || cancelled() {
            return Ok(false);
        }
        let Some(child) = FAILED_CHILD
            .lock_recovered()
            .as_ref()
            .filter(|c| c.owns(previous.instance, previous.process_id))
            .cloned()
        else {
            return Ok(false);
        };
        if !child.binding_matches(
            &meliora_core::paths::data_dir(),
            previous.catalog_profile,
            previous.authorized_source_profile,
        )? {
            return Ok(false);
        }
        self.restart_if_stale(profile, &child, cancelled, |dir, probe| {
            start_under_launch_lock(
                profile,
                child.mode,
                dir,
                Instant::now() + Duration::from_secs(8),
                Some(probe),
            )
        })
    }

    fn restart_if_stale(
        &mut self,
        profile: &Path,
        child: &ChildIdentity,
        cancelled: impl Fn() -> bool,
        start: impl FnOnce(&Path, std::fs::File) -> Result<()>,
    ) -> Result<bool> {
        let dir = endpoint::state_directory(profile, false)?;
        if dir != child.dir || self.launches >= 2 {
            return Ok(false);
        }
        let Some(_launcher) = endpoint::try_profile_lock(&dir, "launch.lock")? else {
            return Ok(false);
        };
        let Some(probe) = endpoint::try_profile_lock(&dir, "host.lock")? else {
            return Ok(false);
        };
        // Quit retires the endpoint. A different descriptor means another
        // host has taken over, even if that host also subsequently exited.
        if !endpoint::Endpoint::load(&dir).is_ok_and(|ep| ep.instance == child.instance)
            || cancelled()
        {
            return Ok(false);
        }
        self.launches += 1;
        start(&dir, probe)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meliora_test_support::TestDir;

    fn fixture() -> (TestDir, ChildIdentity, endpoint::Endpoint) {
        let profile = TestDir::new("lf-core-recovery");
        let dir = endpoint::state_directory(profile.path(), true).unwrap();
        let ep = endpoint::Endpoint::new(12345);
        ep.publish(&dir).unwrap();
        let child = ChildIdentity {
            dir,
            instance: ep.instance,
            mode: CoreLaunchMode::Library,
            pid: 1357,
        };
        (profile, child, ep)
    }

    #[test]
    fn only_a_failed_child_exit_grants_a_recovery_notice() {
        let (_profile, child, ep) = fixture();
        let matches = || {
            FAILED_CHILD
                .lock_recovered()
                .as_ref()
                .is_some_and(|failed| failed.owns(ep.instance, child.pid))
        };
        assert!(!matches());
        child.clone().exited(true);
        assert!(!matches());
        child.clone().exited(false);
        assert!(matches());
        *FAILED_CHILD.lock_recovered() = None;
    }

    #[test]
    fn recovery_is_bound_to_gui_child_and_original_authority() {
        let (profile, mut child, ep) = fixture();
        assert!(child.owns(ep.instance, child.pid));
        assert!(!child.owns(ep.instance, 0));
        assert!(!child.owns(ep.instance, child.pid + 1));
        let mut changed = ep.instance;
        changed[0] ^= 1;
        assert!(!child.owns(changed, child.pid));
        let root = profile.path();
        let catalog = Some(catalog_profile_identity(root).unwrap());
        let source = Some(source_profile_identity(root).unwrap());
        assert!(child.binding_matches(root, catalog, None).unwrap());
        assert!(!child.binding_matches(root, None, None).unwrap());
        assert!(!child.binding_matches(root, catalog, source).unwrap());
        assert!(!child.binding_matches(&child.dir, catalog, None).unwrap());
        child.mode = CoreLaunchMode::Local;
        assert!(!child.binding_matches(root, catalog, None).unwrap());
        child.mode = CoreLaunchMode::Authorized;
        assert!(!child.binding_matches(root, catalog, None).unwrap());
        assert_eq!(
            child.binding_matches(root, catalog, source).unwrap(),
            cfg!(all(windows, feature = "online_sources"))
        );
    }

    #[test]
    fn quit_cancel_replacement_and_live_host_veto_relaunch() {
        let (profile, child, ep) = fixture();
        let mut recovery = Recovery::default();
        let mut denied = |cancelled| {
            assert!(
                !recovery
                    .restart_if_stale(
                        profile.path(),
                        &child,
                        || cancelled,
                        |_, _| panic!("unexpected relaunch")
                    )
                    .unwrap()
            );
        };
        let launching = endpoint::try_profile_lock(&child.dir, "launch.lock")
            .unwrap()
            .unwrap();
        denied(false);
        drop(launching);
        let running = endpoint::acquire_host_lock(&child.dir).unwrap();
        denied(false);
        drop(running);
        denied(true);
        ep.remove_own(&child.dir);
        denied(false);
        endpoint::Endpoint::new(12346).publish(&child.dir).unwrap();
        denied(false);
        assert_eq!(recovery.launches, 0);
    }

    #[test]
    fn failed_launch_counts_and_rapid_restarts_do_not_reset_budget() {
        let (profile, child, _ep) = fixture();
        let mut recovery = Recovery::default();
        assert!(
            recovery
                .restart_if_stale(
                    profile.path(),
                    &child,
                    || false,
                    |dir, _probe| {
                        assert!(endpoint::try_profile_lock(dir, "launch.lock")?.is_none());
                        assert!(endpoint::try_profile_lock(dir, "host.lock")?.is_none());
                        anyhow::bail!("simulated launch failure")
                    }
                )
                .is_err()
        );
        assert!(
            recovery
                .restart_if_stale(profile.path(), &child, || false, |_, _| Ok(()))
                .unwrap()
        );
        recovery.disconnected(Duration::from_secs(59));
        assert!(
            !recovery
                .restart_if_stale(
                    profile.path(),
                    &child,
                    || false,
                    |_, _| panic!("restart storm")
                )
                .unwrap()
        );
        recovery.disconnected(Duration::from_secs(60));
        assert!(
            recovery
                .restart_if_stale(profile.path(), &child, || false, |_, _| Ok(()))
                .unwrap()
        );
        assert_eq!(Recovery::delay(0), Duration::from_millis(500));
        assert_eq!(Recovery::delay(2), Duration::from_secs(2));
        assert_eq!(Recovery::delay(u32::MAX), Duration::from_secs(8));
    }
}
