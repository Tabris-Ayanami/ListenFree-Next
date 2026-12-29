//! UI 基础设施 member（Phase B4 安全集 + B4b-d + B5 增量迁入）。

pub mod assets;
pub mod availability;
pub mod caching;
pub mod canvas_background;
pub mod components;
pub mod constants;
pub mod design;
pub mod glass;
pub mod keymap;
pub mod library_access;
pub mod models;
pub mod navigation;
pub mod route_filter;
pub mod queue_metadata;
pub mod scroll_follow;
pub mod selection;
pub mod storage_data;
pub mod theme;
pub mod ui_font;
pub mod util;

#[cfg(test)]
#[global_allocator]
static COUNTING_ALLOCATOR: meliora_test_support::alloc_guard::CountingAllocator =
    meliora_test_support::alloc_guard::CountingAllocator;

/// 托盘关闭决策的注册钩子（B5 反转：窗口关闭按钮在 member，托盘决策在 bin）。
/// bin 启动期注册原版统一关闭控制；Windows/macOS 支持托盘隐藏，
/// 未注册的独立组件宿主才回退为直接退出。
pub struct TrayCloseHook(pub Option<fn(&mut gpui::Window, &mut gpui::App)>);

impl gpui::Global for TrayCloseHook {}

/// 主窗 ✕ 按钮的统一入口：有钩子走钩子（托盘隐藏/退出决策），无钩子退出。
pub fn request_tray_close(window: &mut gpui::Window, cx: &mut gpui::App) {
    match cx.try_global::<TrayCloseHook>().and_then(|h| h.0) {
        Some(f) => f(window, cx),
        None => cx.quit(),
    }
}
