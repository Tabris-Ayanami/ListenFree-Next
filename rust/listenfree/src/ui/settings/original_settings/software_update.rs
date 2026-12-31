//! One app-wide transaction survives settings navigation. The existing Check row
//! becomes an explicit Update & restart action only for a verified newer release.
use super::L;
use crate::release_check::{self, Failure, Outcome, Package};
use gpui::{App, Global, PromptButton, PromptLevel, Window};
use meliora_core::toasts::{Toast, emit_toast};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    time::Duration,
};

#[derive(Default)]
pub(super) enum Status {
    #[default]
    Idle,
    Checking,
    Authorizing,
    Ready(Package),
    Current(String),
    Failed(Failure),
    Downloading(u8),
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
            Self::Authorizing => (L("授权中…", "Authorizing…"), false),
            Self::Failed(
                Failure::AccessRequired | Failure::Cancelled | Failure::CredentialStore,
            ) => (L("授权", "Authorize"), true),
            Self::Ready(_) => (L("更新并重启", "Update & restart"), true),
            Self::Downloading(_) => (L("下载中…", "Downloading…"), false),
            Self::Installing => (L("安装中…", "Installing…"), false),
            _ => (L("检查", "Check"), true),
        };
        (label.get(zh), enabled)
    }

    pub(super) fn detail(&self, zh: bool) -> Option<String> {
        let message = match self {
            Self::Idle => return None,
            Self::Checking => L("正在检查 GitHub 最新版本…", "Checking GitHub for updates…"),
            Self::Authorizing => L("等待私有仓库授权…", "Waiting for authorization…"),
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
            Self::Downloading(100) => L("下载完成，正在校验 SHA-256…", "Verifying SHA-256…"),
            Self::Downloading(n) => {
                return Some(if zh {
                    format!("正在下载安装包… {n}%")
                } else {
                    format!("Downloading update… {n}%")
                });
            }
            Self::Installing => L(
                "校验通过，正在保存进度并准备重启…",
                "Verified. Saving progress and preparing to restart…",
            ),
            Self::Failed(failure) => match failure {
                Failure::AccessRequired | Failure::Cancelled => L(
                    "私有仓库需要授权。请使用有访问权的账号，令牌只需此仓库的 Contents 读取权限。",
                    "Private release. Authorize with a fine-grained token for this repository (Contents read-only).",
                ),
                Failure::CredentialStore => L(
                    "无法使用 Windows 凭据管理器，请检查后重试。",
                    "Windows Credential Manager is unavailable. Check it and retry.",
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
            Status::Failed(Failure::Cancelled) => {}
            Status::Failed(_) => emit_toast(Toast::warning(text.into())),
            _ => emit_toast(Toast::info(text.into())),
        }
    }
    cx.set_global(result);
}

pub(super) fn activate(zh: bool, window: &mut Window, cx: &mut App) {
    if !status(cx).button(zh).1 {
        return;
    }
    if let Status::Ready(pkg) = status(cx) {
        download(pkg.clone(), zh, cx);
        return;
    }
    let prompt = if matches!(
        status(cx),
        Status::Failed(Failure::AccessRequired | Failure::Cancelled | Failure::CredentialStore)
    ) {
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return;
        };
        let hwnd = raw.hwnd.get();
        let reply = window.prompt(
            PromptLevel::Info,
            L("授权读取私有更新","Authorize private updates").get(zh),
            Some(L("选择 Only select repositories → ListenFree-Next，权限设为 Contents 只读。创建后回到这里点「授权」→「输入令牌」。验证通过后保存至本机 Windows 凭据管理器，可在那里删除。无需安装 GitHub CLI。",
                "Choose Only select repositories → ListenFree-Next with Contents read-only. Return to Authorize → Enter token. Verified tokens are saved in Windows Credential Manager on this PC, where you can remove them.").get(zh)),
            &[
                PromptButton::cancel(L("取消","Cancel").get(zh)),
                PromptButton::new(L("创建令牌","Create token").get(zh)),
                PromptButton::new(L("输入令牌","Enter token").get(zh)),
            ],cx);
        Some((reply, hwnd))
    } else {
        None
    };
    cx.set_global(if prompt.is_some() {
        Status::Authorizing
    } else {
        Status::Checking
    });
    cx.spawn(async move |cx| {
        let job = if let Some((reply, hwnd)) = prompt {
            let choice = reply.await.ok();
            if choice != Some(2) {
                cx.update(|cx| {
                    if choice == Some(1) {
                        cx.open_url(release_check::TOKEN_PAGE);
                    }
                    cx.set_global(Status::Failed(Failure::Cancelled));
                });
                return;
            }
            meliora_core::RUNTIME.spawn(release_check::authorize(hwnd, zh))
        } else {
            meliora_core::RUNTIME.spawn(release_check::check())
        };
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
    cx.set_global(Status::Downloading(0));
    let progress = Arc::new(AtomicU8::new(0));
    let job = meliora_core::RUNTIME.spawn(release_check::stage(pkg, progress.clone()));
    cx.spawn(async move |cx| {
        let mut last = 0;
        while !job.is_finished() {
            cx.background_executor()
                .timer(Duration::from_millis(160))
                .await;
            let value = progress.load(Ordering::Relaxed);
            if value != last {
                last = value;
                cx.update(|cx| cx.set_global(Status::Downloading(value)));
            }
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
