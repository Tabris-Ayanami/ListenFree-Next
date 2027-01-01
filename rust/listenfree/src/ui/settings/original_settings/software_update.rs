//! One app-wide transaction survives settings navigation. The existing Check row
//! becomes an explicit Update & restart action only for a verified newer release.
use super::L;
use crate::release_check::{self, Failure, Outcome, Package};
use gpui::{App, Global};
use meliora_core::toasts::{Toast, emit_toast};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) enum Status {
    #[default]
    Idle,
    Checking,
    Ready(Package),
    Current(String),
    Failed(Failure),
    Downloading { received: u64, total: u64, bytes_per_second: u64 },
    Installing,
}
impl Global for Status {}

pub(super) fn status(cx: &App) -> &Status {
    cx.try_global::<Status>().unwrap_or(&Status::Idle)
}

impl Status {
    pub(super) fn button(&self, zh: bool) -> (&'static str, bool) {
        let (label, enabled) = match self {
            Self::Checking => (L("检查中…", "Checking…"), false),
            Self::Ready(_) => (L("更新并重启", "Update & restart"), true),
            Self::Downloading { .. } => (L("下载中…", "Downloading…"), false),
            Self::Installing => (L("安装中…", "Installing…"), false),
            _ => (L("检查", "Check"), true),
        };
        (label.get(zh), enabled)
    }

    pub(super) fn detail(&self, zh: bool) -> Option<String> {
        let message = match self {
            Self::Idle => return None,
            Self::Checking => L("正在检查 GitHub 最新版本…", "Checking GitHub for updates…"),
            Self::Ready(pkg) => {
                return Some(if zh {
                    format!(
                        "发现 {}（当前 {}）。更新将保存下载进度、停止播放并重启。",
                        pkg.tag,
                        crate::VERSION_STRING
                    )
                } else {
                    format!(
                        "{} available (current {}). Updating saves downloads, stops playback and restarts the app.",
                        pkg.tag,
                        crate::VERSION_STRING
                    )
                });
            }
            Self::Current(tag) => {
                return Some(if zh {
                    format!(
                        "已是最新版本（当前 {}，最新 {tag}）。",
                        crate::VERSION_STRING
                    )
                } else {
                    format!(
                        "Up to date (current {}, latest {tag}).",
                        crate::VERSION_STRING
                    )
                });
            }
            Self::Downloading { received, total, .. } if received == total =>
                L("下载完成，正在校验 SHA-256…", "Verifying SHA-256…"),
            Self::Downloading { received, total, bytes_per_second } => {
                let percent = received.saturating_mul(100) / (*total).max(1);
                let speed = *bytes_per_second;
                let rate = if speed >= 1024 * 1024 {
                    format!("{:.1} MiB/s", speed as f64 / (1024.0 * 1024.0))
                } else { format!("{:.0} KiB/s", speed as f64 / 1024.0) };
                let eta = if speed > 0 {
                    let seconds = total.saturating_sub(*received).div_ceil(speed);
                    let time = format!("{}:{:02}", seconds / 60, seconds % 60);
                    if zh { format!(" · 剩余约 {time}") } else { format!(" · ~{time} left") }
                } else { String::new() };
                return Some(if zh {
                    format!("正在下载安装包… {percent}% · {rate}{eta}")
                } else {
                    format!("Downloading update… {percent}% · {rate}{eta}")
                });
            }
            Self::Installing => L(
                "校验通过，正在保存进度并准备重启…",
                "Verified. Saving progress and preparing to restart…",
            ),
            Self::Failed(failure) => match failure {
                Failure::RateLimited => L(
                    "GitHub 请求次数已达上限，请稍后重试或打开下载页面。",
                    "GitHub rate limit reached. Retry later or open the download page.",
                ),
                Failure::MissingPackage => L(
                    "未找到带 SHA-256 的稳定版 Windows x64 安装包。",
                    "No stable Windows x64 installer with a SHA-256 digest was found.",
                ),
                Failure::Network => L(
                    "无法完成 GitHub 请求，请检查网络后重试。",
                    "Could not reach GitHub. Check the connection and retry.",
                ),
                Failure::Http(code) => {
                    return Some(if zh {
                        format!("GitHub 返回 HTTP {code}，请稍后重试。")
                    } else {
                        format!("GitHub returned HTTP {code}. Please try again later.")
                    });
                }
                Failure::Integrity => L(
                    "安装包校验失败，已中止更新。",
                    "Installer verification failed. Update stopped.",
                ),
                Failure::Storage => L(
                    "无法写入更新缓存，请检查磁盘空间和文件权限。",
                    "Check free space and permissions for the update cache.",
                ),
                Failure::UnsupportedInstall => L(
                    "请从完整的 ListenFree Next 安装目录运行更新。",
                    "Run the update from a complete ListenFree Next installation.",
                ),
                Failure::Launch => L(
                    "安装程序未能启动，请重试或使用下载页面。",
                    "Could not launch the installer. Retry or use the download page.",
                ),
                Failure::Shutdown => L(
                    "无法确认播放核心和下载任务已安全退出，未安装更新。",
                    "Could not confirm a clean shutdown. The update was not installed.",
                ),
            },
        };
        Some(message.get(zh).to_string())
    }
}

fn report(cx: &mut App, result: Status, zh: bool) {
    if let Some(text) = result.detail(zh) {
        match result {
            Status::Failed(_) => emit_toast(Toast::warning(text.into())),
            _ => emit_toast(Toast::info(text.into())),
        }
    }
    cx.set_global(result);
}

pub(super) fn activate(zh: bool, cx: &mut App) {
    if !status(cx).button(zh).1 {
        return;
    }
    if let Status::Ready(pkg) = status(cx) {
        download(pkg.clone(), zh, cx);
        return;
    }
    cx.set_global(Status::Checking);
    cx.spawn(async move |cx| {
        let job = meliora_core::RUNTIME.spawn(release_check::check());
        let result = match job.await.unwrap_or(Err(Failure::Network)) {
            Ok(Outcome::Available(pkg)) => Status::Ready(pkg),
            Ok(Outcome::UpToDate(tag)) => Status::Current(tag),
            Err(f) => Status::Failed(f),
        };
        cx.update(|cx| report(cx, result, zh));
    })
    .detach();
}

fn download(pkg: Package, zh: bool, cx: &mut App) {
    let total = pkg.size;
    cx.set_global(Status::Downloading { received: 0, total, bytes_per_second: 0 });
    let progress = Arc::new(AtomicU64::new(0));
    let job = meliora_core::RUNTIME.spawn(release_check::stage(pkg, progress.clone()));
    cx.spawn(async move |cx| {
        let mut last = 0;
        let mut last_sample = Instant::now();
        let mut last_speed = 0;
        while !job.is_finished() {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let value = progress.load(Ordering::Relaxed);
            let now = Instant::now();
            let elapsed = now.duration_since(last_sample).as_secs_f64().max(0.001);
            let speed = (value.saturating_sub(last) as f64 / elapsed) as u64;
            if value != last || speed != last_speed {
                cx.update(|cx| cx.set_global(Status::Downloading {
                    received: value, total, bytes_per_second: speed,
                }));
            }
            last = value;
            last_speed = speed;
            last_sample = now;
        }
        let result = job.await.unwrap_or(Err(Failure::Network));
        cx.update(|cx| {
            let staged = match result {
                Err(f) => return report(cx, Status::Failed(f), zh),
                Ok(staged) => staged,
            };
            cx.set_global(Status::Installing);
            crate::ui::close_request::prepare_to_quit(
                cx,
                Box::new(move |ready, cx| {
                    if !ready {
                        return report(cx, Status::Failed(Failure::Shutdown), zh);
                    }
                    match staged.launch() {
                        Ok(()) => cx.quit(),
                        Err(f) => report(cx, Status::Failed(f), zh),
                    }
                }),
            );
        });
    })
    .detach();
}
