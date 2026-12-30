//! Original SettingsPage.qml Source Manager host.
//!
//! Aligns 1:1 with original ListenFree (`SettingsPage.qml` & `source_controller.cpp`):
//! - Local `.js`/`.mjs` import or HTTPS URL import immediately saves, selects,
//!   and connects the source in the Windows LPAC SourceHost sandbox.
//! - Clicking a row immediately switches and connects that source.
//! - Clicking trash removes the source and falls back to the first remaining
//!   source if it was active.
//! - Underlying OS LPAC + Job Object sandbox and public-IP SSRF protection stay
//!   enforced transparently without requiring manual domain whitelists.
use super::listenfree_source_manager::{
    ListenFreeSourceManager,
    model::{
        SourceAuthorizationState, SourceDigestId, SourceManagerCapabilities, SourceManagerEntry,
        SourceManagerEvent, SourceManagerGeneration, SourceManagerLocale, SourceManagerMotionStyle,
        SourceManagerSnapshot, SourceManagerTheme,
    },
};
use super::source_review::{self, PendingSource, SourceRecord};
use cntp_i18n::tr;
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, IntoElement, ParentElement, PathPromptOptions,
    Render, SharedString, Styled, Window, div, px,
};
use meliora_core::source_store::{select_source, selected_digest};
use std::{rc::Rc, sync::Arc};

fn store() -> std::path::PathBuf {
    meliora_core::source_store::profile_store()
}

fn sourcehost_available() -> bool {
    cfg!(all(windows, feature = "online_sources"))
        && std::env::current_exe()
            .ok()
            .is_some_and(|p| p.with_file_name("listenfree-sourcehost.exe").is_file())
}

fn load_sources(
    path: &std::path::Path,
) -> Result<(Vec<SourceRecord>, Option<String>, bool), meliora_core::source_store::ImportError> {
    let rows = source_review::list(path)?;
    let result = selected_digest(path);
    let invalid = result.is_err();
    Ok((rows, result.ok().flatten(), invalid))
}

fn is_chinese(cx: &App) -> bool {
    let lang = &cx
        .global::<meliora_settings::SettingsGlobal>()
        .model
        .read(cx)
        .interface
        .language;
    lang.is_empty() || lang.starts_with("zh")
}

fn notify_source_changed(cx: &mut App) {
    #[cfg(feature = "online_sources")]
    {
        meliora_core::online_sources::lx_resolver::forget_probe();
        crate::ui::search::online_catalog::refresh_source_capabilities(cx);
        crate::ui::lyrics::source_capability_changed(cx);
        if let Some(playback) = cx.try_global::<meliora_playback::interface::PlaybackInterface>() {
            playback.source_authorization_changed();
        }
    }
    cx.refresh_windows();
}

#[cfg(feature = "online_sources")]
fn host_error_message(error: meliora_core::online_sources::lx_host::HostError, zh: bool) -> &'static str {
    use meliora_core::online_sources::lx_host::HostError;
    match error {
        HostError::Launch => {
            if zh {
                "音源宿主启动失败，请确认 listenfree-sourcehost.exe 完整且未被拦截"
            } else {
                "Could not start SourceHost; verify listenfree-sourcehost.exe is intact"
            }
        }
        HostError::Timeout => {
            if zh {
                "音源初始化超时，请检查网络连接或稍后重试"
            } else {
                "Source initialization timed out; check network and retry"
            }
        }
        HostError::Protocol => {
            if zh {
                "音源脚本未声明可用音乐平台或格式不兼容"
            } else {
                "Source script did not declare a supported platform or format is incompatible"
            }
        }
        HostError::Limit => {
            if zh {
                "音源脚本超出大小或资源限制"
            } else {
                "Source script exceeded size or runtime resource limits"
            }
        }
        HostError::NetworkPolicy => {
            if zh {
                "音源网络请求被安全策略拦截（仅允许公网地址，不支持局域网/回环地址）"
            } else {
                "Source network request blocked by safety policy (public destinations only)"
            }
        }
        HostError::Rejected => {
            if zh {
                "音源脚本初始化执行失败或主动拒绝，请检查脚本兼容性"
            } else {
                "Source script failed during initialization; check script compatibility"
            }
        }
    }
}

#[cfg(feature = "online_sources")]
fn host_error_detail(
    digest: &str,
    error: meliora_core::online_sources::lx_host::HostError,
    zh: bool,
) -> SharedString {
    let base = host_error_message(error, zh);
    if let Some(reason) =
        meliora_core::online_sources::lx_resolver::probe_init_message_for_digest(digest)
    {
        let sep = if zh { "：" } else { ": " };
        SharedString::from(format!("{base}{sep}{reason}"))
    } else {
        SharedString::from(base)
    }
}

/// Automatically initializes the previously selected source in the background
/// on Windows GUI startup so online tracks work immediately after restart
/// without opening Settings -> Sources.
#[cfg(all(windows, feature = "online_sources"))]
pub(crate) fn auto_connect_saved_source(cx: &mut App) {
    if !sourcehost_available() {
        return;
    }
    let path = store();
    cx.spawn(async move |cx| {
        let ran = meliora_core::RUNTIME
            .spawn(async move {
                let selection = meliora_core::source_store::current_selection(&path)
                    .ok()
                    .flatten()?;
                let digest = selection.digest().to_owned();
                match meliora_core::online_sources::lx_host::Session::probe_approved(
                    &path, &selection,
                )
                .await
                {
                    Ok(sources) => {
                        meliora_core::online_sources::lx_resolver::remember_probe(
                            selection, sources,
                        );
                    }
                    Err(error) => {
                        meliora_core::online_sources::lx_resolver::record_probe_error(
                            digest, error,
                        );
                    }
                }
                Some(())
            })
            .await
            .ok()
            .flatten()
            .is_some();
        if ran {
            cx.update(|cx| {
                crate::ui::search::online_catalog::refresh_source_capabilities(cx);
                crate::ui::lyrics::source_capability_changed(cx);
                cx.refresh_windows();
            });
        }
    })
    .detach();
}

pub struct SourceSettings {
    manager: Entity<ListenFreeSourceManager>,
    opened: bool,
    host_available: bool,
    generation: SourceManagerGeneration,
    manage_focus: FocusHandle,
    sources: Vec<SourceRecord>,
    selected: Option<String>,
    selection_invalid: bool,
    status_message: Option<SharedString>,
    error_message: Option<SharedString>,
    busy: bool,
}

impl SourceSettings {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            meliora_ui_core::canvas_background::observe_palette(cx, |_, cx| cx.notify()).detach();
            let weak = cx.entity().downgrade();
            let manage_focus = cx.focus_handle();
            let manager = cx.new(|cx| {
                let mut view =
                    ListenFreeSourceManager::new(Arc::new(SourceManagerSnapshot::default()), cx);
                view.set_return_focus(Some(manage_focus.clone()));
                view.set_on_event(Rc::new(move |event, window, cx| {
                    let _ = weak.update(cx, |host: &mut Self, cx| {
                        host.on_manager_event(event, window, cx)
                    });
                }));
                view
            });
            let mut this = Self {
                manager,
                opened: false,
                host_available: sourcehost_available(),
                generation: SourceManagerGeneration(0),
                manage_focus,
                sources: Vec::new(),
                selected: None,
                selection_invalid: false,
                status_message: None,
                error_message: None,
                busy: false,
            };
            this.refresh(cx);
            this
        })
    }

    pub(super) fn manage_focus(&self) -> FocusHandle {
        self.manage_focus.clone()
    }

    pub(super) fn open_manager(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.opened = true;
        self.host_available = sourcehost_available();
        self.error_message = None;
        self.manage_focus.focus(window, cx);
        if !self.busy {
            self.refresh_and_connect(cx);
        }
        cx.notify();
    }

    fn on_manager_event(
        &mut self,
        event: SourceManagerEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.opened || event.generation() != self.generation {
            return;
        }
        if matches!(event, SourceManagerEvent::CloseRequested { .. }) {
            self.opened = false;
            cx.notify();
            return;
        }
        if self.busy {
            return;
        }
        let entry = |id: &SourceDigestId| self.sources.iter().find(|r| r.digest == id.as_str());
        match event {
            SourceManagerEvent::SelectSource { id, .. } => {
                if !self.selection_invalid && entry(&id).is_some() {
                    self.choose_active(id.as_str().into(), cx);
                }
            }
            SourceManagerEvent::RequestReconnect {
                expected_active, ..
            } => {
                if self.host_available
                    && expected_active.as_ref().map(SourceDigestId::as_str)
                        == self.selected.as_deref()
                {
                    self.reconnect(cx);
                }
            }
            SourceManagerEvent::RequestLocalImport { .. } => {
                self.import_local(cx);
            }
            SourceManagerEvent::RequestOnlineImport { url, .. } => {
                #[cfg(feature = "online_sources")]
                self.import_online(url, cx);
                #[cfg(not(feature = "online_sources"))]
                let _ = url;
            }
            SourceManagerEvent::RemoveSource { id, .. } => {
                if entry(&id).is_some() {
                    self.remove_source(id.as_str().into(), cx);
                }
            }
            SourceManagerEvent::ToggleUpdatePrompt { id, enabled, .. } => {
                if entry(&id).is_some_and(|record| record.update_prompt != enabled) {
                    self.set_update_prompt(id.as_str().into(), enabled, cx);
                }
            }
            SourceManagerEvent::RequestReviewAuthorization { .. }
            | SourceManagerEvent::RequestRevokeAuthorization { .. }
            | SourceManagerEvent::CloseRequested { .. } => {}
        }
    }

    fn manager_snapshot(&self, window: &Window, cx: &App) -> SourceManagerSnapshot {
        let settings = cx
            .global::<meliora_settings::SettingsGlobal>()
            .model
            .read(cx);
        let zh = settings.interface.language.is_empty() || settings.interface.language.starts_with("zh");
        let host_available = self.host_available;
        let active_connected_platforms: Option<Vec<String>> = {
            #[cfg(feature = "online_sources")]
            {
                self.selected.as_deref().and_then(|digest| {
                    meliora_core::online_sources::lx_resolver::probe_platforms_for_digest(digest)
                })
            }
            #[cfg(not(feature = "online_sources"))]
            {
                None
            }
        };
        let active_probe_error: Option<SharedString> = {
            #[cfg(feature = "online_sources")]
            {
                self.selected.as_deref().and_then(|digest| {
                    meliora_core::online_sources::lx_resolver::probe_error_for_digest(digest)
                        .map(|err| host_error_detail(digest, err, zh))
                })
            }
            #[cfg(not(feature = "online_sources"))]
            {
                None
            }
        };
        let entries = self
            .sources
            .iter()
            .filter_map(|r| {
                let id = SourceDigestId::parse(&r.digest)?;
                let active = self.selected.as_deref() == Some(id.as_str());
                let status = if active && cfg!(windows) {
                    if self.busy {
                        if zh { "连接中…" } else { "Connecting…" }
                    } else if active_connected_platforms.is_some() {
                        if zh { "已启用 · 已连接" } else { "Enabled · Connected" }
                    } else if self.error_message.is_some() || active_probe_error.is_some() {
                        if zh { "已启用 · 连接失败" } else { "Enabled · Failed" }
                    } else if zh {
                        "已启用"
                    } else {
                        "Enabled"
                    }
                } else if active {
                    if zh {
                        "已选择 · 仅支持 Windows 执行"
                    } else {
                        "Selected · Windows only"
                    }
                } else if zh {
                    "未启用"
                } else {
                    "Inactive"
                };
                Some(SourceManagerEntry {
                    id,
                    name: r.name.clone(),
                    version: r.version.clone(),
                    status: status.into(),
                    update_prompt: r.update_prompt,
                    removable: true,
                    selectable: !self.selection_invalid,
                    authorization: SourceAuthorizationState::Standard,
                })
            })
            .collect();
        let status_message = self
            .status_message
            .as_ref()
            .map(|s| s.to_string())
            .or_else(|| {
                active_connected_platforms.as_ref().map(|platforms| {
                    format!(
                        "{}: {}",
                        if zh {
                            "已连接 · 支持平台"
                        } else {
                            "Connected · platforms"
                        },
                        platforms.join(", ")
                    )
                })
            })
            .unwrap_or_default();
        let error_message = self
            .error_message
            .as_ref()
            .or(active_probe_error.as_ref())
            .map(|s| s.to_string())
            .unwrap_or_default();
        SourceManagerSnapshot {
            open: self.opened,
            generation: self.generation,
            selection_generation: None,
            entries,
            active_id: self.selected.as_deref().and_then(SourceDigestId::parse),
            selection_invalid: self.selection_invalid,
            busy: self.busy,
            capabilities: SourceManagerCapabilities {
                select_source: true,
                toggle_update_prompt: true,
                remove_source: true,
                local_import: true,
                online_import: cfg!(feature = "online_sources"),
                host_available,
                reconnect_host: host_available && self.selected.is_some() && !self.selection_invalid,
                review_authorization: false,
                revoke_authorization: false,
            },
            status_message,
            error_message,
            locale: SourceManagerLocale::from_is_chinese(zh),
            theme: SourceManagerTheme::from_dark_mode(
                meliora_ui_core::canvas_background::is_dark_theme(cx),
            ),
            reduced_motion: settings.interface.reduced_motion,
            motion_style: if settings.interface.motion_style.is_bright() {
                SourceManagerMotionStyle::Bright
            } else {
                SourceManagerMotionStyle::Elegant
            },
            overlay_corner_radius: if window.is_maximized() { 0. } else { 32. },
            ..Default::default()
        }
        .sanitized()
    }

    /// Summary for the original SettingsPage source row (`SettingsPage.qml:995`).
    pub(super) fn selection_summary(&self, zh: bool) -> SharedString {
        if self.selection_invalid {
            return if zh {
                "当前音源 · 选择记录无效"
            } else {
                "Current source · invalid selection"
            }
            .into();
        }
        if let Some(record) = self
            .sources
            .iter()
            .find(|r| self.selected.as_deref() == Some(r.digest.as_str()))
        {
            let name = if record.name.is_empty() {
                if zh { "未命名音源" } else { "Unnamed source" }
            } else {
                &record.name
            };
            return format!(
                "{} · {}",
                if zh { "当前音源" } else { "Current source" },
                name
            )
            .into();
        }
        if self.busy && self.sources.is_empty() {
            return if zh {
                "当前音源 · 读取中"
            } else {
                "Current source · loading"
            }
            .into();
        }
        if zh {
            "当前音源 · 无"
        } else {
            "Current source · None"
        }
        .into()
    }

    fn set_update_prompt(&mut self, digest: String, enabled: bool, cx: &mut Context<Self>) {
        self.busy = true;
        self.error_message = None;
        let path = store();
        let zh = is_chinese(cx);
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn_blocking(move || {
                    meliora_core::source_store::set_update_prompt(&path, &digest, enabled)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                if matches!(result, Ok(Ok(()))) {
                    view.refresh(cx);
                } else {
                    view.error_message = Some(
                        if zh {
                            "保存更新弹窗设置失败"
                        } else {
                            "Could not update prompt preference"
                        }
                        .into(),
                    );
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.refresh_inner(false, cx);
    }

    fn refresh_and_connect(&mut self, cx: &mut Context<Self>) {
        self.refresh_inner(true, cx);
    }

    fn refresh_inner(&mut self, auto_connect_if_unprobed: bool, cx: &mut Context<Self>) {
        self.busy = true;
        self.error_message = None;
        let path = store();
        let zh = is_chinese(cx);
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn_blocking(move || load_sources(&path))
                .await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                match result {
                    Ok(Ok((sources, selected, invalid))) => {
                        view.sources = sources;
                        view.selected = selected;
                        view.selection_invalid = invalid;
                        #[cfg(feature = "online_sources")]
                        if auto_connect_if_unprobed
                            && view.host_available
                            && !view.selection_invalid
                            && let Some(digest) = view.selected.as_deref()
                            && meliora_core::online_sources::lx_resolver::probe_platforms_for_digest(
                                digest,
                            )
                            .is_none()
                            && meliora_core::online_sources::lx_resolver::probe_error_for_digest(
                                digest,
                            )
                            .is_none()
                        {
                            view.reconnect(cx);
                        }
                    }
                    _ => {
                        view.error_message = Some(
                            if zh {
                                "音源读取失败"
                            } else {
                                "Could not read sources"
                            }
                            .into(),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn import_local(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let zh = is_chinese(cx);
        let future = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr!("LF_SOURCE_CHOOSE", "Select an LX JavaScript source").into()),
        });
        self.busy = true;
        self.error_message = None;
        self.status_message = None;
        cx.notify();
        let path = store();
        cx.spawn(async move |this, cx| {
            let picked = match future.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(file_path) = picked else {
                let _ = this.update(cx, |view, cx| {
                    view.busy = false;
                    cx.notify();
                });
                return;
            };
            let result = meliora_core::RUNTIME
                .spawn_blocking(move || {
                    let pending = PendingSource::inspect(&file_path)?;
                    let record = pending.import(&path)?;
                    select_source(&path, &record.digest)?;
                    load_sources(&path)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                match result {
                    Ok(Ok((sources, selected, invalid))) => {
                        view.sources = sources;
                        view.selected = selected;
                        view.selection_invalid = invalid;
                        view.error_message = None;
                        view.status_message = Some(
                            if zh {
                                "已导入并切换到本地音源"
                            } else {
                                "Imported and switched to local source"
                            }
                            .into(),
                        );
                        notify_source_changed(cx);
                        if view.host_available && view.selected.is_some() && !view.selection_invalid
                        {
                            view.reconnect(cx);
                        }
                    }
                    _ => {
                        view.error_message = Some(
                            if zh {
                                "音源导入失败：仅支持 1 MiB 以内的 UTF-8 .js / .mjs 文件"
                            } else {
                                "Import failed: only UTF-8 .js / .mjs files up to 1 MiB are supported"
                            }
                            .into(),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    #[cfg(feature = "online_sources")]
    fn import_online(&mut self, url: String, cx: &mut Context<Self>) {
        use meliora_core::online_sources::lx_https::{
            download_source_for_review, source_review_origin,
        };
        if self.busy {
            return;
        }
        let zh = is_chinese(cx);
        let trimmed = url.trim().to_owned();
        if source_review_origin(&trimmed).is_none() {
            self.error_message = Some(
                if zh {
                    "音源地址必须是公网 HTTPS 链接"
                } else {
                    "Source URL must be a public HTTPS link"
                }
                .into(),
            );
            cx.notify();
            return;
        }
        self.busy = true;
        self.error_message = None;
        self.status_message = Some(
            if zh {
                "正在下载音源…"
            } else {
                "Downloading source…"
            }
            .into(),
        );
        cx.notify();
        let path = store();
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn(async move {
                    let pending = download_source_for_review(&trimmed)
                        .await
                        .map_err(|_| ())?;
                    let record = pending.import(&path).map_err(|_| ())?;
                    select_source(&path, &record.digest).map_err(|_| ())?;
                    load_sources(&path).map_err(|_| ())
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                match result {
                    Ok(Ok((sources, selected, invalid))) => {
                        view.sources = sources;
                        view.selected = selected;
                        view.selection_invalid = invalid;
                        view.error_message = None;
                        view.status_message = Some(
                            if zh {
                                "已导入并切换到远程音源"
                            } else {
                                "Imported and switched to remote source"
                            }
                            .into(),
                        );
                        notify_source_changed(cx);
                        if view.host_available && view.selected.is_some() && !view.selection_invalid
                        {
                            view.reconnect(cx);
                        }
                    }
                    _ => {
                        view.status_message = None;
                        view.error_message = Some(
                            if zh {
                                "下载或导入音源失败（需公网 HTTPS 且文件不超过 1 MiB）"
                            } else {
                                "Could not download or import source (public HTTPS, max 1 MiB)"
                            }
                            .into(),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    #[cfg(not(feature = "online_sources"))]
    fn reconnect(&mut self, _cx: &mut Context<Self>) {}

    #[cfg(feature = "online_sources")]
    fn reconnect(&mut self, cx: &mut Context<Self>) {
        if self.busy || !cfg!(windows) || self.selection_invalid {
            return;
        }
        let Some(expected) = self.selected.clone() else {
            return;
        };
        let zh = is_chinese(cx);
        self.busy = true;
        self.error_message = None;
        self.status_message = Some(
            if zh {
                "正在连接音源…"
            } else {
                "Connecting source…"
            }
            .into(),
        );
        meliora_core::online_sources::lx_resolver::forget_probe();
        crate::ui::search::online_catalog::refresh_source_capabilities(cx);
        crate::ui::lyrics::source_capability_changed(cx);
        cx.notify();
        let path = store();
        cx.spawn(async move |this, cx| {
            let expected_for_err = expected.clone();
            let result = meliora_core::RUNTIME
                .spawn(async move {
                    let selection = meliora_core::source_store::current_selection(&path)
                        .map_err(|_| meliora_core::online_sources::lx_host::HostError::Protocol)?
                        .ok_or(meliora_core::online_sources::lx_host::HostError::Rejected)?;
                    if selection.digest() != expected {
                        return Err(meliora_core::online_sources::lx_host::HostError::Rejected);
                    }
                    let sources = meliora_core::online_sources::lx_host::Session::probe_approved(
                        &path, &selection,
                    )
                    .await?;
                    if meliora_core::online_sources::lx_resolver::remember_probe(
                        selection,
                        sources.clone(),
                    ) {
                        Ok(sources)
                    } else {
                        Err(meliora_core::online_sources::lx_host::HostError::Rejected)
                    }
                })
                .await
                .unwrap_or(Err(meliora_core::online_sources::lx_host::HostError::Launch));
            let _ = this.update(cx, |v, cx| {
                v.busy = false;
                match result {
                    Ok(sources) => {
                        v.error_message = None;
                        v.status_message = Some(SharedString::from(format!(
                            "{}: {}",
                            if zh {
                                "已连接 · 支持平台"
                            } else {
                                "Connected · platforms"
                            },
                            sources
                                .iter()
                                .map(|s| s.platform.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )));
                    }
                    Err(error) => {
                        meliora_core::online_sources::lx_resolver::record_probe_error(
                            expected_for_err.clone(),
                            error,
                        );
                        v.status_message = None;
                        v.error_message = Some(host_error_detail(&expected_for_err, error, zh));
                    }
                }
                crate::ui::search::online_catalog::refresh_source_capabilities(cx);
                crate::ui::lyrics::source_capability_changed(cx);
                cx.refresh_windows();
                cx.notify();
            });
        })
        .detach();
    }

    fn choose_active(&mut self, digest: String, cx: &mut Context<Self>) {
        if self.busy || self.selection_invalid {
            return;
        }
        if self.selected.as_deref() == Some(digest.as_str()) {
            if self.host_available {
                self.reconnect(cx);
            }
            return;
        }
        let zh = is_chinese(cx);
        self.busy = true;
        self.error_message = None;
        self.status_message = None;
        let path = store();
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn_blocking(move || {
                    select_source(&path, &digest)?;
                    load_sources(&path)
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.busy = false;
                notify_source_changed(cx);
                match result {
                    Ok(Ok((rows, selected, invalid))) => {
                        v.sources = rows;
                        v.selected = selected;
                        v.selection_invalid = invalid;
                        if v.host_available && v.selected.is_some() && !v.selection_invalid {
                            v.reconnect(cx);
                        }
                    }
                    _ => {
                        v.error_message = Some(
                            if zh {
                                "切换音源失败"
                            } else {
                                "Could not switch source"
                            }
                            .into(),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn remove_source(&mut self, digest: String, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let zh = is_chinese(cx);
        let was_active = self.selected.as_deref() == Some(digest.as_str());
        self.busy = true;
        self.error_message = None;
        self.status_message = None;
        cx.notify();
        let path = store();
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn_blocking(move || {
                    source_review::remove(&path, &digest)?;
                    let (rows, selected, invalid) = load_sources(&path)?;
                    if was_active && selected.is_none() && !invalid {
                        if let Some(first) = rows.first() {
                            let _ = select_source(&path, &first.digest);
                            return load_sources(&path);
                        }
                    }
                    Ok((rows, selected, invalid))
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                notify_source_changed(cx);
                match result {
                    Ok(Ok((sources, selected, invalid))) => {
                        view.sources = sources;
                        view.selected = selected;
                        view.selection_invalid = invalid;
                        if was_active
                            && view.host_available
                            && view.selected.is_some()
                            && !view.selection_invalid
                        {
                            view.reconnect(cx);
                        }
                    }
                    _ => {
                        view.error_message = Some(
                            if zh {
                                "移除音源失败"
                            } else {
                                "Could not remove source"
                            }
                            .into(),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for SourceSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut snap = self.manager_snapshot(window, cx);
        if self.manager.read(cx).snapshot() != &snap {
            self.generation = self.generation.next();
            snap.generation = self.generation;
            self.manager.update(cx, |view, cx| {
                view.set_return_focus(Some(self.manage_focus.clone()));
                view.sync_snapshot(Arc::new(snap), cx)
            });
        }
        div()
            .absolute()
            .w(px(0.))
            .h(px(0.))
            .child(self.manager.clone())
            .into_any_element()
    }
}
