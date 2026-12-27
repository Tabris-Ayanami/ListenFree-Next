use camino::Utf8PathBuf;
use gpui::{App, Entity, Global};
use std::sync::Arc;
use tokio::sync::{Mutex, OwnedMutexGuard};
use tokio::sync::mpsc::{Receiver, Sender, UnboundedReceiver, UnboundedSender};
use tracing::error;

use crate::playlist::{PlaylistEvent, PlaylistInfoTransfer};
use super::exclusions::LibraryRemovalResult;
use meliora_settings::scan::{MissingFolderPolicy, ScanSettings};

#[derive(Debug, PartialEq, Clone)]
pub enum ScanEvent {
    Cleaning,
    PlaylistsUpdated(Vec<i64>),
    /// A committed maintenance transaction outside the scanner. Consumed
    /// by the UI bridge, never installed as a scan-progress state.
    MaintenanceChanged(Vec<i64>),
    WaitingForMissingFolderDecision { paths: Vec<Utf8PathBuf> },
    ScanProgress { current: u64, total: u64 },
    ScanCompleteWatching { changed: bool },
    ScanCompleteIdle { changed: bool },
    TargetedRescanComplete { changed: bool },
}

impl ScanEvent {
    /// 扫描完成且数据库（曲目、搬迁、删轨或封面链接）确实发生过写入时为 true；
    /// 零变更完成时下游缓存与整库刷新可直接跳过。
    pub fn is_complete_with_changes(&self) -> bool {
        matches!(
            self,
            ScanEvent::ScanCompleteWatching { changed: true }
                | ScanEvent::ScanCompleteIdle { changed: true }
                | ScanEvent::TargetedRescanComplete { changed: true }
        )
    }
}

#[derive(Debug, Clone)]
pub(super) enum ScanCommand {
    Scan,
    RestoreExcludedAndScan { force: bool },
    RemoveFromLibrary { id: i64, path: Utf8PathBuf, result: UnboundedSender<LibraryRemovalResult> },
    /// 忽略扫描记录的全量重扫（schema 变更、SCAN_VERSION 变化）。
    ForceScan,
    /// 重扫指定路径；`respect_record=false`（record-blind）强制重读元数据，但
    /// classify 与纯大小写改名搬迁和尊重记录时同款；`respect_record=true` 会跳过
    /// 未变化的文件；`recursive` 会向下遍历子目录。
    RescanPaths {
        paths: Vec<Utf8PathBuf>,
        respect_record: bool,
        recursive: bool,
    },
    ResolveMissingFolders(MissingFolderDecision),
    UpdateSettings(ScanSettings),
    Stop,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum MissingFolderDecision {
    KeepInLibrary,
    DeleteFromLibrary,
}

#[derive(Debug, Clone)]
pub(super) enum ScanMode {
    Full {
        is_force: bool,
    },
    Targeted {
        paths: Vec<Utf8PathBuf>,
        respect_record: bool,
        recursive: bool,
    },
}

impl ScanMode {
    /// 强制全量扫描会把专辑从头重建。定向重扫不得清掉专辑封面。
    pub(super) fn force_albums(&self) -> bool {
        matches!(self, ScanMode::Full { is_force: true })
    }

    pub(super) fn completion_event(&self, watching: bool, changed: bool) -> ScanEvent {
        if watching {
            ScanEvent::ScanCompleteWatching { changed }
        } else if matches!(self, ScanMode::Targeted { .. }) {
            ScanEvent::TargetedRescanComplete { changed }
        } else {
            ScanEvent::ScanCompleteIdle { changed }
        }
    }
}

/// 向扫描器发送命令。命令都是幂等请求，所以通道满时直接丢弃（记日志），
/// 而不是在发送时阻塞 UI 线程。
pub struct ScanInterface {
    cmd_tx: Sender<ScanCommand>,
    maintenance: Arc<Mutex<()>>,
    event_tx:UnboundedSender<ScanEvent>,
}

impl ScanInterface {
    pub(super) fn new(cmd_tx: Sender<ScanCommand>, maintenance: Arc<Mutex<()>>,event_tx:UnboundedSender<ScanEvent>) -> Self {
        ScanInterface { cmd_tx, maintenance,event_tx }
    }

    /// Nonblocking ownership of the scanner maintenance boundary. A worker
    /// must retain this permit until its last DB/file read or write completes;
    /// merely seeing an idle UI event does not establish exclusive access.
    pub fn try_begin_maintenance(&self) -> Option<OwnedMutexGuard<()>> {
        self.maintenance.clone().try_lock_owned().ok()
    }

    /// 发送一条命令；通道满或已关闭时只记日志而不报错。
    fn try_send(&self, command: ScanCommand, label: &str) {
        if let Err(err) = self.cmd_tx.try_send(command) {
            error!("could not send {label}: {err}");
        }
    }

    pub fn publish_index_merge(&self,playlists:Vec<i64>){
        let _=self.event_tx.send(ScanEvent::MaintenanceChanged(playlists));
    }

    pub fn scan(&self) {
        self.try_send(ScanCommand::Scan, "scan start command");
    }

    /// Only an explicit user rescan restores deliberately excluded paths.
    /// Watcher, startup and folder-setting scans remain ordinary scans.
    pub fn restore_excluded_and_scan(&self, force: bool) {
        self.try_send(ScanCommand::RestoreExcludedAndScan { force }, "explicit library rescan");
    }

    /// Never queue a destructive filesystem operation: this removes only an
    /// exact local catalog identity, with a result for the confirmed UI action.
    pub fn remove_from_library(&self, id: i64, path: Utf8PathBuf) -> Result<UnboundedReceiver<LibraryRemovalResult>, LibraryRemovalResult> {
        let (result, receiver) = tokio::sync::mpsc::unbounded_channel();
        self.cmd_tx.try_send(ScanCommand::RemoveFromLibrary { id, path, result })
            .map_err(|_| LibraryRemovalResult::Busy)?;
        Ok(receiver)
    }

    pub fn force_scan(&self) {
        self.try_send(ScanCommand::ForceScan, "force re-scan start command");
    }

    /// record-blind 定向重扫（右键重扫 / watcher 封面批次）：强制重读元数据。
    /// 纯大小写改名仍会搬迁合并（rescan_discover 保证），不会给同一文件插出
    /// 新拼写行而留下双行。
    pub fn rescan_paths(&self, paths: Vec<Utf8PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.try_send(
            ScanCommand::RescanPaths {
                paths,
                respect_record: false,
                recursive: false,
            },
            "rescan-paths command",
        );
    }

    pub fn stop(&self) {
        self.try_send(ScanCommand::Stop, "scan stop command");
    }

    pub fn update_settings(&self, settings: ScanSettings) {
        self.try_send(
            ScanCommand::UpdateSettings(settings),
            "scan settings update command",
        );
    }

    pub fn resolve_missing_folders(&self, decision: MissingFolderDecision) {
        self.try_send(
            ScanCommand::ResolveMissingFolders(decision),
            "missing folder resolution",
        );
    }

    /// 启动扫描事件桥。镜像出去的 UI 实体（`scan_state`、`playlist_tracker`）由 UI
    /// 调用方传入，因此本模块保持对 `crate::ui` 零 import；循环体本身没有变化。
    pub fn start_broadcast(
        &self,
        mut events_rx: UnboundedReceiver<ScanEvent>,
        scan_state: Entity<ScanEvent>,
        playlist_tracker: Entity<PlaylistInfoTransfer>,
        cx: &mut App,
    ) {
        cx.spawn(async move |cx| {
            let mut maintenance_dirty=false;
            while let Some(mut event) = events_rx.recv().await {
                if matches!(event,ScanEvent::PlaylistsUpdated(_)|ScanEvent::MaintenanceChanged(_)){
                    let maintenance=matches!(event,ScanEvent::MaintenanceChanged(_));
                    let playlist_ids=match event{ScanEvent::PlaylistsUpdated(ids)|ScanEvent::MaintenanceChanged(ids)=>ids,_=>unreachable!()};
                    if !playlist_ids.is_empty(){
                        playlist_tracker.update(cx,|_,cx|{for id in playlist_ids{cx.emit(PlaylistEvent::PlaylistUpdated(id));}});
                    }
                    if maintenance{
                        // A scan may be queued while the maintenance permit
                        // is held. Do not fake an idle state while it is
                        // active; force a refresh on its real completion.
                        scan_state.update(cx,|m,cx|match m{
                            ScanEvent::ScanCompleteWatching{..}=>{*m=ScanEvent::ScanCompleteWatching{changed:true};cx.notify();}
                            ScanEvent::ScanCompleteIdle{..}|ScanEvent::TargetedRescanComplete{..}=>{*m=ScanEvent::TargetedRescanComplete{changed:true};cx.notify();}
                            _=>maintenance_dirty=true,
                        });
                    }
                    continue;
                }
                if maintenance_dirty{
                    match &mut event{
                        ScanEvent::ScanCompleteWatching{changed}|ScanEvent::ScanCompleteIdle{changed}|ScanEvent::TargetedRescanComplete{changed}=>{
                            *changed=true;maintenance_dirty=false;
                        }
                        _=>{}
                    }
                }
                scan_state.update(cx, |m, cx| {*m=event;cx.notify();});
            }
        })
        .detach();
    }
}

impl Global for ScanInterface {}

pub(super) struct PendingRescan {
    pub(super) paths: Vec<Utf8PathBuf>,
    pub(super) respect_record: bool,
    pub(super) recursive: bool,
}

pub(super) fn queue_pending_rescan(
    pending: &mut Option<PendingRescan>,
    paths: Vec<Utf8PathBuf>,
    respect_record: bool,
    recursive: bool,
) {
    if paths.is_empty() {
        return;
    }

    match pending {
        Some(merged) => {
            merged.paths.extend(paths);
            // 队列里只要有一次重扫忽略记录，整批都忽略
            merged.respect_record &= respect_record;
            merged.recursive |= recursive;
        }
        None => {
            *pending = Some(PendingRescan {
                paths,
                respect_record,
                recursive,
            })
        }
    }
}

pub(super) async fn resolve_missing_folder_action(
    command_rx: &mut Receiver<ScanCommand>,
    event_tx: &UnboundedSender<ScanEvent>,
    scan_settings: &mut ScanSettings,
    missing_paths: Vec<Utf8PathBuf>,
    pending_start: &mut Option<bool>,
    pending_restore: &mut bool,
    pending_rescan: &mut Option<PendingRescan>,
) -> MissingFolderPolicy {
    match scan_settings.missing_folder_policy {
        MissingFolderPolicy::Ask => {}
        already_decided => return already_decided,
    }

    let _ = event_tx.send(ScanEvent::WaitingForMissingFolderDecision {
        paths: missing_paths,
    });

    loop {
        match command_rx.recv().await {
            Some(ScanCommand::ResolveMissingFolders(decision)) => {
                break match decision {
                    MissingFolderDecision::KeepInLibrary => MissingFolderPolicy::KeepInLibrary,
                    MissingFolderDecision::DeleteFromLibrary => {
                        MissingFolderPolicy::DeleteFromLibrary
                    }
                };
            }
            Some(ScanCommand::UpdateSettings(s)) => {
                *scan_settings = s;
                match scan_settings.missing_folder_policy {
                    MissingFolderPolicy::Ask => {}
                    decided => break decided,
                }
            }
            Some(ScanCommand::RemoveFromLibrary { result, .. }) => {
                let _ = result.send(LibraryRemovalResult::Busy);
            }
            Some(ScanCommand::RestoreExcludedAndScan { force }) => {
                *pending_restore = true;
                if force { *pending_start = Some(true); } else { pending_start.get_or_insert(false); }
            }
            Some(ScanCommand::Stop) => break MissingFolderPolicy::KeepInLibrary,
            Some(ScanCommand::Scan) => {
                pending_start.get_or_insert(false);
            }
            Some(ScanCommand::ForceScan) => {
                *pending_start = Some(true);
            }
            Some(ScanCommand::RescanPaths {
                paths,
                respect_record,
                recursive,
            }) => {
                queue_pending_rescan(pending_rescan, paths, respect_record, recursive);
            }
            None => break MissingFolderPolicy::KeepInLibrary,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_event_reports_changes_accurately() {
        let full = ScanMode::Full { is_force: false };
        let targeted = ScanMode::Targeted {
            paths: Vec::new(),
            respect_record: true,
            recursive: false,
        };

        assert!(
            !full
                .completion_event(false, false)
                .is_complete_with_changes()
        );
        assert!(
            !full
                .completion_event(true, false)
                .is_complete_with_changes()
        );
        assert!(
            !targeted
                .completion_event(false, false)
                .is_complete_with_changes()
        );

        assert!(
            full.completion_event(false, true)
                .is_complete_with_changes()
        );
        assert!(full.completion_event(true, true).is_complete_with_changes());
        assert!(
            targeted
                .completion_event(false, true)
                .is_complete_with_changes()
        );
        assert!(
            targeted
                .completion_event(true, true)
                .is_complete_with_changes()
        );

        assert!(!ScanEvent::Cleaning.is_complete_with_changes());
        assert!(
            !ScanEvent::ScanProgress {
                current: 1,
                total: 2
            }
            .is_complete_with_changes()
        );
    }
}
