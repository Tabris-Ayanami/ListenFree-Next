/// member 测试目标的分配计数器：thread.rs collapse_bench 的 paired 基准依赖
/// 它（根 bin 的同名安装只作用 bin 测试目标；COUNTING 默认关闭，非守卫测试
/// 零行为影响）。
#[cfg(test)]
#[global_allocator]
static COUNTING_ALLOCATOR: meliora_test_support::alloc_guard::CountingAllocator =
    meliora_test_support::alloc_guard::CountingAllocator;

// The Windows test harness uses CountingAllocator, not MiMalloc, but
// dependencies may reference the existing native memory-statistics symbols.
#[cfg(all(windows, test))]
extern crate mimalloc as _;

pub mod core_control;
pub mod core_ipc;
pub mod endless_catalog;
pub mod history;
pub mod idle_power;
#[cfg(windows)]
pub mod windows_media;
#[cfg(windows)]
mod windows_media_service;
#[cfg(windows)]
pub mod windows_tray_service;
#[cfg(any(windows,test))]
#[cfg(any(windows,test))]
mod background_hotkeys;
mod tray_session_state;
#[cfg(windows)]
pub use tray_session_state::{write_tray_tip, can_unload_interface, effective_close_to_tray};
#[cfg(any(windows,test))]
mod media_session_state;
pub mod dsp;
pub mod events;
pub mod interface;
pub mod queue;
pub mod session_storage;
#[cfg(test)]
mod tests;
pub mod thread;
