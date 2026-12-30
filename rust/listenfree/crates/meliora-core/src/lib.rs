//! 基础域 member（Phase 0 spike，见根 README 工作区拆分路线图）：路径、同步
//! 原语、会话 IO、mimalloc 统计、toast 队列、媒体解码/音频设备、酷狗协议、
//! 在线源共享逻辑。`RUNTIME` 也住这里——全仓 spawn/spawn_blocking 的公共锚点。
//!
//! 边界契约（沿用 AGENTS.md 架构契约 1/3 的方向纪律）：本 member 对上层模块
//! （bin 的 ui/library/playback/settings）零引用；上层单向依赖本层。

use std::sync::LazyLock;

pub static RUNTIME: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(2)
        // 所有 spawn_blocking 共用这个上限：扫描管线最多 15 个元数据读取
        // （normal_worker_count = cores-1，每个文件一次短 spawn_blocking）加最多
        // 8 个封面解码/缩放（cores/2，另有它自己的信号量守护）——本机峰值 23 个
        // 并发阻塞项。若设为 16，多出的提交会排在该池无界 FIFO 的队尾，于是同样
        // 需要这个池的交互工作（背景 sharp-fill、封面解码、行元数据、设置/会话
        // 写入、QR）要为剩余扫描等上最多一次封面缩放（~0.5s）。32 在扫描自身的
        // 并发上限之上留余量，又不抬高扫描并发（扫描自带封顶）。空闲阻塞线程只预留栈——
        // 不产生已提交页——所以这不会和内存上限互相拉扯。
        .max_blocking_threads(32)
        .build()
        .unwrap()
});

pub mod devices;
pub mod duplicate_identity;
pub mod catalog_fields;
pub mod media;
pub mod paths;
pub mod render_tally;
pub mod sync;
pub mod toasts;

#[cfg(not(test))]
pub mod mimalloc_stats;

#[cfg(feature = "kugou")]
pub mod kugou;
#[cfg(feature = "kugou")]
pub mod session_io;

#[cfg(feature = "online_sources")]
pub mod online_sources;

pub mod source_origin_policy;
pub mod source_store;

/// Private commit is the charge against the commit limit. The working set
/// includes shared pages. Only private_working_set measures private residency.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessMemoryMb {
    pub private_commit: u64,
    pub working_set: u64,
    pub private_working_set: Option<u64>,
}

pub fn process_memory_mb() -> (u64, u64) {
    let sample = process_memory_snapshot_mb();
    (sample.private_commit, sample.working_set)
}

#[cfg(windows)]
pub fn process_memory_snapshot_mb() -> ProcessMemoryMb {
    use windows::Win32::System::{
        ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX, PROCESS_MEMORY_COUNTERS_EX2,
        },
        Threading::GetCurrentProcess,
    };

    const MIB: usize = 1024 * 1024;
    // Some older systems accept the larger buffer but only fill the EX prefix.
    let mut counters = PROCESS_MEMORY_COUNTERS_EX2 {
        PrivateWorkingSetSize: usize::MAX,
        ..Default::default()
    };
    for size in [
        size_of::<PROCESS_MEMORY_COUNTERS_EX2>(),
        size_of::<PROCESS_MEMORY_COUNTERS_EX>(),
    ] {
        counters.cb = size as u32;
        // SAFETY: Both supported layouts are prefixes of our EX2 allocation.
        // The current-process pseudo handle remains valid throughout the call.
        let ok = unsafe {
            K32GetProcessMemoryInfo(
                GetCurrentProcess(),
                std::ptr::from_mut(&mut counters).cast(),
                size as u32,
            )
        };
        if ok.as_bool() {
            let resident = counters.PrivateWorkingSetSize;
            return ProcessMemoryMb {
                private_commit: (counters.PrivateUsage / MIB) as u64,
                working_set: (counters.WorkingSetSize / MIB) as u64,
                private_working_set: (size == size_of::<PROCESS_MEMORY_COUNTERS_EX2>()
                    && resident <= counters.WorkingSetSize)
                    .then_some((resident / MIB) as u64),
            };
        }
    }
    ProcessMemoryMb::default()
}

#[cfg(not(windows))]
pub fn process_memory_snapshot_mb() -> ProcessMemoryMb {
    use sysinfo::ProcessesToUpdate;

    let pid = sysinfo::Pid::from_u32(std::process::id());
    let mut sys = sysinfo::System::new_with_specifics(sysinfo::RefreshKind::default());
    sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), false);
    sys.process(pid)
        .map_or_else(ProcessMemoryMb::default, |process| ProcessMemoryMb {
            private_commit: process.memory() / (1024 * 1024),
            working_set: process.virtual_memory() / (1024 * 1024),
            private_working_set: None,
        })
}

#[cfg(all(windows, test))]
#[test]
fn process_memory_reports_commit_and_residency_separately() {
    let sample = process_memory_snapshot_mb();
    assert!(sample.private_commit > 0 && sample.working_set > 0);
    if let Some(private) = sample.private_working_set {
        assert!(private > 0 && private <= sample.working_set);
    }
}
