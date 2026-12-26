//! Local source manager (SettingsPage.qml's 音源 section). Selection and import
//! are real local file operations. Imported scripts remain inert until the
//! separate Windows sandbox + explicit digest/origin permission gate exists.
use super::label;
use super::listenfree_source_manager::{
    ListenFreeSourceManager,
    model::{
        SourceAuthorizationState, SourceDigestId, SourceManagerCapabilities, SourceManagerEntry,
        SourceManagerEvent, SourceManagerGeneration, SourceManagerLocale, SourceManagerMotionStyle, SourceManagerSnapshot,
        SourceManagerTheme,
    },
};
use super::source_review::{self, PendingSource, SourceRecord};
use crate::ui::{
    components::{
        button::{ButtonIntent, ButtonStyle, button},
        modal::{CloseModal, modal},
        textbox::Textbox,
    },
    theme::Theme,
};
use cntp_i18n::tr;
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    PathPromptOptions, Render, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use meliora_core::source_store::{select_source, selected_digest};
use std::{rc::Rc, sync::Arc};

fn store() -> std::path::PathBuf {
    meliora_core::source_store::profile_store()
}

fn load_sources(
    path: &std::path::Path,
) -> Result<(Vec<SourceRecord>, Option<String>, bool), meliora_core::source_store::ImportError> {
    let rows = source_review::list(path)?;
    let result = selected_digest(path);
    let invalid = result.is_err();
    Ok((rows, result.ok().flatten(), invalid))
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SecurityPanel {
    Import,
    OnlineImport(String),
    Grant(String),
    Revoke(String),
    Remove(String),
}

pub struct SourceSettings {
    manager: Entity<ListenFreeSourceManager>,
    opened: bool,
    host_available: bool,
    generation: SourceManagerGeneration,
    manage_focus: FocusHandle,
    security_focus: FocusHandle,
    security: Option<SecurityPanel>,
    sources: Vec<SourceRecord>,
    selected: Option<String>,
    selection_invalid: bool,
    probe_status: Option<SharedString>,
    pending: Option<PendingSource>,
    manual_path: Entity<Textbox>,
    remove_confirm: Option<String>,
    origin_entry: Entity<Textbox>,
    editing_grant: Option<String>,
    reviewed_grant: Option<(String, Vec<String>)>,
    permission_failed: bool,
    busy: bool,
    failed: bool,
}

impl SourceSettings {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let weak = cx.entity().downgrade();
            let manual_weak = weak.clone();
            let manual_path = Textbox::new_with_submit(cx, Default::default(), move |cx| {
                if let Some(view) = manual_weak.upgrade() {
                    view.update(cx, |this: &mut Self, cx| this.inspect_manual(cx));
                }
            });
            let origin_entry = Textbox::new_with_submit(cx, Default::default(), |_| {});
            let manage_focus = cx.focus_handle();
            let security_focus = cx.focus_handle();
            let event_host = weak.clone();
            let manager = cx.new(|cx| {
                let mut view =
                    ListenFreeSourceManager::new(Arc::new(SourceManagerSnapshot::default()), cx);
                view.set_return_focus(Some(manage_focus.clone()));
                view.set_on_event(Rc::new(move |event, window, cx| {
                    let _ =
                        event_host.update(cx, |host, cx| host.on_manager_event(event, window, cx));
                }));
                view
            });
            let mut this = Self {
                manager,
                opened: false,
                host_available: false,
                generation: SourceManagerGeneration(0),
                manage_focus,
                security_focus,
                security: None,
                sources: Vec::new(),
                selected: None,
                selection_invalid: false,
                probe_status: None,
                pending: None,
                manual_path,
                remove_confirm: None,
                origin_entry,
                editing_grant: None,
                reviewed_grant: None,
                permission_failed: false,
                busy: false,
                failed: false,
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
        self.host_available = cfg!(all(windows, feature = "online_sources"))
            && std::env::current_exe()
                .ok()
                .is_some_and(|p| p.with_file_name("listenfree-sourcehost.exe").is_file());
        self.manage_focus.focus(window, cx);
        if !self.busy {
            self.refresh(cx);
        }
        cx.notify();
    }
    fn reset_security(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.security = None;
        self.pending = None;
        self.remove_confirm = None;
        self.editing_grant = None;
        self.reviewed_grant = None;
        self.failed = false;
        self.permission_failed = false;
        self.manual_path.update(cx, |input, cx| input.reset(cx));
        self.origin_entry.update(cx, |input, cx| input.reset(cx));
        cx.notify();
    }

    // Snapshot generation is a presentation revision, not the independent
    // cryptographic activation revision maintained by source_store.
    fn on_manager_event(
        &mut self,
        event: SourceManagerEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.opened || self.security.is_some() || event.generation() != self.generation {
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
                if !self.selection_invalid
                    && entry(&id).is_some_and(|r| {
                        !r.approved_origins.is_empty()
                            && !r.grant_unreadable
                            && !r.grant_needs_reapproval
                    })
                {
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
                self.reset_security(cx);
                self.security = Some(SecurityPanel::Import);
                self.security_focus.focus(window, cx);
                // Native chooser is the original action. The secure review panel
                // also provides the previously supported manual-path fallback.
                self.choose(cx);
            }
            SourceManagerEvent::RequestReviewAuthorization { id, .. } => {
                if entry(&id).is_some_and(|r| {
                    r.approved_origins.is_empty()
                        && !r.grant_unreadable
                        && !r.grant_needs_reapproval
                }) {
                    self.reset_security(cx);
                    self.security = Some(SecurityPanel::Grant(id.as_str().into()));
                    self.begin_grant(id.as_str().into(), cx);
                    self.security_focus.focus(window, cx);
                }
            }
            SourceManagerEvent::RequestRevokeAuthorization { id, .. } => {
                if entry(&id).is_some_and(|r| {
                    !r.approved_origins.is_empty() || r.grant_unreadable || r.grant_needs_reapproval
                }) {
                    self.reset_security(cx);
                    self.security = Some(SecurityPanel::Revoke(id.as_str().into()));
                    self.security_focus.focus(window, cx);
                    cx.notify();
                }
            }
            SourceManagerEvent::RemoveSource { id, .. } => {
                if entry(&id).is_some() {
                    self.reset_security(cx);
                    self.security = Some(SecurityPanel::Remove(id.as_str().into()));
                    self.remove(id.as_str().into(), cx);
                    self.security_focus.focus(window, cx);
                }
            }
            SourceManagerEvent::RequestOnlineImport { url, .. } => {
                #[cfg(feature = "online_sources")]
                self.begin_online_import(url, window, cx);
                #[cfg(not(feature = "online_sources"))]
                let _=url;
            }
            SourceManagerEvent::ToggleUpdatePrompt { id, enabled, .. } => {
                if entry(&id).is_some_and(|record| record.update_prompt != enabled) {
                    self.set_update_prompt(id.as_str().into(), enabled, cx);
                }
            }
            SourceManagerEvent::CloseRequested { .. } => {}
        }
    }

    fn manager_snapshot(&self, window: &Window, cx: &App) -> SourceManagerSnapshot {
        let settings = cx
            .global::<meliora_settings::SettingsGlobal>()
            .model
            .read(cx);
        let zh = settings.interface.language.is_empty() || settings.interface.language.starts_with("zh");
        let host_available = self.host_available;
        let entries = self
            .sources
            .iter()
            .filter_map(|r| {
                let id = SourceDigestId::parse(&r.digest)?;
                let authorization = if r.grant_unreadable {
                    SourceAuthorizationState::InvalidGrant
                } else if r.grant_needs_reapproval {
                    SourceAuthorizationState::NeedsReapproval
                } else if r.approved_origins.is_empty() {
                    SourceAuthorizationState::Unapproved
                } else {
                    SourceAuthorizationState::Approved {
                        origin_count: r.approved_origins.len(),
                    }
                };
                let active = self.selected.as_deref() == Some(id.as_str());
                let status = if active && cfg!(windows) {
                    if zh {
                        "已选择 · 已授权"
                    } else {
                        "Selected · authorized"
                    }
                } else if active {
                    if zh {
                        "已选择 · Linux 禁止执行"
                    } else {
                        "Selected · execution disabled on Linux"
                    }
                } else if authorization.is_approved() {
                    if zh {
                        "已授权 · 未选择"
                    } else {
                        "Authorized · not selected"
                    }
                } else {
                    if zh { "未选择" } else { "Not selected" }
                };
                Some(SourceManagerEntry {
                    id,
                    name: r.name.clone(),
                    version: r.version.clone(),
                    status: status.into(),
                    update_prompt: r.update_prompt,
                    removable: true,
                    selectable: !self.selection_invalid && authorization.is_approved(),
                    authorization,
                })
            })
            .collect();
        SourceManagerSnapshot {
            open: self.opened && self.security.is_none(),
            generation: self.generation,
            selection_generation: None, // physical revocation is independently enforced in source_store
            entries,
            active_id: self.selected.as_deref().and_then(SourceDigestId::parse),
            selection_invalid: self.selection_invalid,
            busy: self.busy,
            capabilities: SourceManagerCapabilities {
                select_source: true, toggle_update_prompt: true, remove_source: true,
                local_import: true, online_import: cfg!(feature="online_sources"), host_available,
                reconnect_host: host_available && self.selected.is_some() && !self.selection_invalid,
                review_authorization: true, revoke_authorization: true,
            },
            status_message: self.probe_status.as_ref().map(|s| s.to_string()).unwrap_or_else(||
                if zh { "音源更新只提示，不会自动下载或执行；新脚本须重新审阅和授权。" } else { "Source updates only notify. New scripts require fresh review and permission; no automatic download or execution." }.into()),
            error_message: if self.failed { if zh { "音源读取或保存失败" } else { "Could not read or save sources" }.into() }
                else if self.permission_failed { if zh { "音源授权或选择失败" } else { "Source permission or selection failed" }.into() } else { String::new() },
            locale: SourceManagerLocale::from_is_chinese(zh),
            theme: SourceManagerTheme::from_dark_mode(super::listenfree_shell::is_dark_theme(cx.global::<Theme>())),
            reduced_motion: settings.interface.reduced_motion,
            motion_style: if settings.interface.motion_style.is_bright(){SourceManagerMotionStyle::Bright}else{SourceManagerMotionStyle::Elegant},
            overlay_corner_radius: if window.is_maximized() { 0. } else { 32. },
            ..Default::default()
        }.sanitized()
    }
    /// Summary for the original SettingsPage source row. Selection is not
    /// equivalent to executing or playing through a source.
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
                if zh {
                    "未命名音源"
                } else {
                    "Unnamed source"
                }
            } else {
                &record.name
            };
            let suffix = if cfg!(windows) {
                if zh {
                    "已授权"
                } else {
                    "authorized"
                }
            } else {
                if zh {
                    "Linux 禁止执行"
                } else {
                    "execution disabled on Linux"
                }
            };
            return format!(
                "{} · {} · {}",
                if zh { "当前音源" } else { "Current source" },
                name,
                suffix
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
        self.failed = false;
        let path = store();
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME.spawn_blocking(move ||
                meliora_core::source_store::set_update_prompt(&path, &digest, enabled)).await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                if matches!(result, Ok(Ok(()))) {
                    view.refresh(cx);
                } else {
                    view.failed = true;
                    cx.notify();
                }
            });
        }).detach();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        self.failed = false;
        let path = store();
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
                    }
                    _ => view.failed = true,
                }
                cx.notify();
            });
        })
        .detach();
    }
    #[cfg(feature="online_sources")]
    fn begin_online_import(&mut self, url:String, window:&mut Window, cx:&mut Context<Self>) {
        use meliora_core::online_sources::lx_https::{source_review_origin,download_source_for_review};
        if self.busy { return; }
        self.reset_security(cx);
        let origin=source_review_origin(&url);
        self.security=Some(SecurityPanel::OnlineImport(origin.clone().unwrap_or_default()));
        self.security_focus.focus(window,cx);
        if origin.is_none() {
            self.failed=true;
            cx.notify();
            return;
        }
        self.busy=true;
        cx.notify();
        cx.spawn(async move |this,cx| {
            let result=meliora_core::RUNTIME.spawn(async move {download_source_for_review(&url).await}).await;
            let _=this.update(cx, |view,cx| {
                view.busy=false;
                match result {
                    Ok(Ok(pending))=>view.pending=Some(pending),
                    _=>view.failed=true,
                }
                cx.notify();
            });
        }).detach();
    }
    fn choose(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let future = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr!("LF_SOURCE_CHOOSE", "Select an LX JavaScript source").into()),
        });
        self.busy = true;
        self.pending = None;
        self.failed = false;
        self.remove_confirm = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let path = match future.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let result = if let Some(path) = path {
                Some(
                    meliora_core::RUNTIME
                        .spawn_blocking(move || PendingSource::inspect(&path))
                        .await,
                )
            } else {
                None
            };
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                match result {
                    Some(Ok(Ok(pending))) => view.pending = Some(pending),
                    Some(_) => view.failed = true,
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn inspect_manual(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let value = self.manual_path.read(cx).value(cx);
        let path = std::path::PathBuf::from(value.as_ref().trim());
        self.pending = None;
        self.remove_confirm = None;
        self.failed = !path.is_absolute();
        if self.failed {
            cx.notify();
            return;
        }
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn_blocking(move || PendingSource::inspect(&path))
                .await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                match result {
                    Ok(Ok(pending)) => {
                        view.pending = Some(pending);
                        view.manual_path.update(cx, |input, cx| input.reset(cx));
                    }
                    _ => view.failed = true,
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn confirm_import(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(pending) = self.pending.take() else {
            return;
        };
        self.busy = true;
        self.failed = false;
        cx.notify();
        let path = store();
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn_blocking(move || {
                    pending.import(&path)?;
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
                        view.security = None;
                    }
                    _ => view.failed = true,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn begin_grant(&mut self, digest: String, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.origin_entry.update(cx, |input, cx| input.reset(cx));
        self.editing_grant = Some(digest);
        self.reviewed_grant = None;
        self.permission_failed = false;
        cx.notify();
    }

    fn review_grant(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(digest) = self.editing_grant.clone() else {
            return;
        };
        let value = self.origin_entry.read(cx).value(cx);
        let raw: Vec<String> = value.split_ascii_whitespace().map(str::to_owned).collect();
        let origins = meliora_core::source_origin_policy::canonical_approved_origins(&raw);
        self.permission_failed = origins.is_none();
        self.reviewed_grant = origins.map(|origins| (digest, origins));
        cx.notify();
    }

    fn change_grant(
        &mut self,
        digest: String,
        origins: Option<Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        self.probe_status = None;
        if self.busy {
            return;
        }
        self.busy = true;
        self.permission_failed = false;
        self.editing_grant = None;
        self.reviewed_grant = None;
        self.origin_entry.update(cx, |input, cx| input.reset(cx));
        cx.notify();
        let path = store();
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn_blocking(move || {
                    match origins {
                        Some(origins) => source_review::approve_origins(&path, &digest, &origins)?,
                        None => source_review::revoke_origins(&path, &digest)?,
                    }
                    load_sources(&path)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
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
                match result {
                    Ok(Ok((rows, selected, invalid))) => {
                        view.sources = rows;
                        view.selected = selected;
                        view.selection_invalid = invalid;
                        view.security = None;
                    }
                    _ => view.permission_failed = true,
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
        self.busy = true;
        self.probe_status = None;
        meliora_core::online_sources::lx_resolver::forget_probe();
                    crate::ui::search::online_catalog::refresh_source_capabilities(cx);
                    crate::ui::lyrics::source_capability_changed(cx);
        cx.notify();
        let path = store();
        let language = &cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.language;
        let zh = language.is_empty() || language.starts_with("zh");
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn(async move {
                    let selection = meliora_core::source_store::current_selection(&path)
                        .ok()
                        .flatten()?;
                    if selection.digest() != expected {
                        return None;
                    }
                    let sources = meliora_core::online_sources::lx_host::Session::probe_approved(
                        &path, &selection,
                    ).await.ok()?;
                    meliora_core::online_sources::lx_resolver::remember_probe(selection, sources.clone())
                        .then_some(sources)
                })
                .await
                .ok()
                .flatten();
            let _ = this.update(cx, |v, cx| {
                v.busy = false;
                v.probe_status = Some(match result {
                    Some(sources) => SharedString::from(format!(
                        "{}: {}",
                        if zh {
                            "已初始化，音源声明支持（不代表播放验证）"
                        } else {
                            "Initialized; declared sources (not playback verification)"
                        },
                        sources
                            .iter()
                            .map(|s| s.platform.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )),
                    None => SharedString::from(if zh {
                        "重新连接失败；请核对音源授权及 Windows 隔离环境。"
                    } else {
                        "Reconnect failed; verify source authorization and Windows isolation."
                    }),
                });
                crate::ui::search::online_catalog::refresh_source_capabilities(cx);
                crate::ui::lyrics::source_capability_changed(cx);
                cx.refresh_windows();
                cx.notify();
            });
        })
        .detach();
    }
    fn choose_active(&mut self, digest: String, cx: &mut Context<Self>) {
        self.probe_status = None;
        if self.busy || self.selection_invalid || self.selected.as_deref() == Some(digest.as_str())
        {
            return;
        }
        self.busy = true;
        self.permission_failed = false;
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
                match result {
                    Ok(Ok((rows, selected, invalid))) => {
                        v.sources = rows;
                        v.selected = selected;
                        v.selection_invalid = invalid
                    }
                    _ => v.permission_failed = true,
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }

    fn remove(&mut self, digest: String, cx: &mut Context<Self>) {
        self.probe_status = None;
        if self.busy {
            return;
        }
        if self.remove_confirm.as_deref() != Some(digest.as_str()) {
            self.remove_confirm = Some(digest);
            cx.notify();
            return;
        }
        self.remove_confirm = None;
        self.editing_grant = None;
        self.reviewed_grant = None;
        self.busy = true;
        self.failed = false;
        cx.notify();
        let path = store();
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn_blocking(move || {
                    source_review::remove(&path, &digest)?;
                    load_sources(&path)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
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
                match result {
                    Ok(Ok((sources, selected, invalid))) => {
                        view.sources = sources;
                        view.selected = selected;
                        view.selection_invalid = invalid;
                        view.security = None;
                    }
                    _ => view.failed = true,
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
            let focus = if self.security.is_some() {
                None
            } else {
                Some(self.manage_focus.clone())
            };
            self.manager.update(cx, |view, cx| {
                view.set_return_focus(focus);
                view.sync_snapshot(Arc::new(snap), cx)
            });
        }
        let mut root = div()
            .absolute()
            .w(px(0.))
            .h(px(0.))
            .child(self.manager.clone());
        let Some(panel) = self.security.clone() else {
            return root.into_any_element();
        };
        let theme = cx.global::<Theme>().clone();
        let language = &cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.language;
        let zh = language.is_empty() || language.starts_with("zh");
        let busy = self.busy;
        let title = match panel {
            SecurityPanel::Import | SecurityPanel::OnlineImport(_) => {
                if zh {
                    "导入音源"
                } else {
                    "Import source"
                }
            }
            SecurityPanel::Grant(_) => {
                if zh {
                    "审阅音源授权"
                } else {
                    "Review source authorization"
                }
            }
            SecurityPanel::Revoke(_) => {
                if zh {
                    "撤销音源授权"
                } else {
                    "Revoke source authorization"
                }
            }
            SecurityPanel::Remove(_) => {
                if zh {
                    "确认移除音源"
                } else {
                    "Confirm source removal"
                }
            }
        };
        let mut body = div()
            .id("lf-security-body")
            .flex()
            .flex_col()
            .gap(px(10.))
            .overflow_y_scroll()
            .flex_1()
            .min_h(px(0.));
        match panel {
            SecurityPanel::Import => {
                body=body.child(label("lf-source-import",tr!("LF_SOURCE_IMPORT","Import local LX source"))
                    .subtext(tr!("LF_SOURCE_IMPORT_HELP","Read a selected JS file locally, review its metadata and SHA-256, then save it without executing it."))
                    .child(button().id("lf-source-browse").intent(ButtonIntent::Secondary).child(tr!("LF_SOURCE_BROWSE","Choose .js"))
                        .when(!busy,|b|b.on_click(cx.listener(|v,_,_,cx|v.choose(cx))))))
                    .child(label("lf-source-manual",tr!("LF_SOURCE_MANUAL","Or enter an absolute .js path"))
                    .subtext(tr!("LF_SOURCE_MANUAL_HELP","Use this only if the native file chooser is unavailable."))
                    .child(div().flex().flex_wrap().items_center().gap(px(6.))
                        .child(div().w(px(250.)).max_w_full().child(self.manual_path.clone()))
                        .child(button().id("lf-source-inspect-path").child(tr!("LF_SOURCE_INSPECT","Review"))
                            .when(!busy,|b|b.on_click(cx.listener(|v,_,_,cx|v.inspect_manual(cx)))))));
                if let Some(pending) = self.pending.as_ref() {
                    let r = pending.record();
                    body = body
                        .child(div().text_sm().child(r.name.clone()))
                        .child(
                            div()
                                .text_xs()
                                .child(format!("{} · {} B", r.version, r.size)),
                        )
                        .child(div().text_xs().child(r.digest.clone()))
                        .child(
                            button()
                                .id("lf-source-import-confirm")
                                .child(tr!("LF_SOURCE_SAVE_PENDING", "Import as inactive"))
                                .when(!busy, |b| {
                                    b.on_click(cx.listener(|v, _, _, cx| v.confirm_import(cx)))
                                }),
                        );
                }
            }
            SecurityPanel::OnlineImport(origin) => {
                body=body.child(div().text_sm().child(if zh {"在线导入 · 只下载数据，不执行脚本"} else {"Online import · Download data only, never execute"}))
                    .child(div().text_xs().text_color(theme.text_secondary).child(if zh {"仅通过你输入的 HTTPS 直链读取；不跟随跳转，也不附带账号凭据。"} else {"Reads only the HTTPS URL you entered; no redirects or account credentials."}))
                    .when(!origin.is_empty(), |d|d.child(div().text_sm().child(origin)))
                    .when(busy, |d|d.child(div().text_sm().child(if zh {"正在读取音源…"} else {"Downloading source…"})));
                if let Some(pending)=self.pending.as_ref() {
                    let r=pending.record();
                    body=body.child(div().text_sm().child(r.name.clone()))
                        .child(div().text_xs().child(format!("{} · {} B",r.version,r.size)))
                        .child(div().text_xs().child(r.digest.clone()))
                        .child(div().text_xs().text_color(theme.text_secondary).child(if zh {"保存为未授权音源；需单独授权与连接后才能使用。"} else {"Save an inactive source; separate authorization and connection are required."}))
                        .child(button().id("lf-remote-source-confirm").child(if zh {"导入为未授权音源"} else {"Import as inactive"})
                            .when(!busy,|b|b.on_click(cx.listener(|v,_,_,cx|v.confirm_import(cx)))));
                }
            }
            SecurityPanel::Grant(digest)
            | SecurityPanel::Revoke(digest)
            | SecurityPanel::Remove(digest) => {
                if let Some(r) = self.sources.iter().find(|r| r.digest == digest) {
                    body = body
                        .child(div().text_sm().child(r.name.clone()))
                        .child(
                            div()
                                .text_xs()
                                .child(format!("{} · {} B", r.version, r.size)),
                        )
                        .child(div().text_xs().child(digest.clone()));
                    for o in &r.approved_origins {
                        body = body.child(div().text_xs().child(o.clone()));
                    }
                    if r.grant_unreadable {
                        body=body.child(div().text_sm().child(tr!("LF_SOURCE_GRANT_INVALID","Permission data is invalid and cannot be used. Revoke it before entering new origins.")));
                    }
                    if r.grant_needs_reapproval {
                        body=body.child(div().text_sm().child(tr!("LF_SOURCE_GRANT_RECONFIRM","Older permission record: revoke and explicitly confirm the origins again before use.")));
                    }
                }
                match self.security.as_ref() {
                    Some(SecurityPanel::Grant(_)) => {
                        body=body.child(div().text_sm().child(tr!("LF_SOURCE_GRANT_HELP","Enter exact HTTPS origins separated by spaces. Imported scripts cannot choose their own permissions.")))
                        .child(div().flex().items_center().gap(px(6.))
                            .child(div().flex_1().child(self.origin_entry.clone()))
                            .child(button().id("lf-source-grant-review").child(tr!("LF_SOURCE_REVIEW_GRANT","Review origins"))
                            .when(!busy,|b|b.on_click(cx.listener(|v,_,_,cx| v.review_grant(cx))))));
                        if let Some((reviewed, origins)) =
                            self.reviewed_grant.as_ref().filter(|(id, _)| id == &digest)
                        {
                            let reviewed = reviewed.clone();
                            let origins = origins.clone();
                            body=body.child(div().text_sm().child(tr!("LF_SOURCE_GRANT_CONFIRM_HELP","Confirm these exact origins for this script SHA-256. Saving permission does not enable execution.")))
                            .children(origins.iter().map(|o|div().text_xs().child(o.clone())))
                            .child(button().id("lf-source-grant-confirm").child(tr!("LF_SOURCE_CONFIRM_GRANT","Save permission (inactive)"))
                                .when(!busy,|b|b.on_click(cx.listener(move|v,_,_,cx|v.change_grant(reviewed.clone(),Some(origins.clone()),cx)))));
                        }
                    }
                    Some(SecurityPanel::Revoke(_)) => {
                        body = body.child(
                            button()
                                .id("lf-source-revoke-confirm")
                                .child(tr!("LF_SOURCE_REVOKE_GRANT", "Revoke permission"))
                                .when(!busy, |b| {
                                    b.on_click(cx.listener(move |v, _, _, cx| {
                                        v.change_grant(digest.clone(), None, cx)
                                    }))
                                }),
                        );
                    }
                    Some(SecurityPanel::Remove(_)) => {
                        body =
                            body.child(
                                button()
                                    .id("lf-source-remove-confirm")
                                    .child(tr!("LF_SOURCE_REMOVE_CONFIRM", "Confirm remove"))
                                    .when(!busy, |b| {
                                        b.on_click(cx.listener(move |v, _, _, cx| {
                                            v.remove(digest.clone(), cx)
                                        }))
                                    }),
                            );
                    }
                    _ => {}
                }
            }
        }
        if self.failed {
            let remote=matches!(self.security,Some(SecurityPanel::OnlineImport(_)));
            let message:SharedString=if remote {
                if zh {"未能读取或保存音源。请使用公网 HTTPS 直链、UTF-8 JS、最大 1 MiB；不允许跳转、内网地址或登录页面。"}
                else {"Source not read or saved. Use a public HTTPS direct link and UTF-8 JS up to 1 MiB; redirects, private addresses and login pages are blocked."}.into()
            }else{tr!("LF_SOURCE_IMPORT_FAILED","Could not read or save the source. Only regular UTF-8 .js files up to 1 MiB are accepted.").into()};
            body=body.child(div().text_sm().text_color(theme.text_secondary).child(message));
        }
        if self.permission_failed {
            body=body.child(div().text_sm().text_color(theme.text_secondary).child(tr!("LF_SOURCE_GRANT_ERROR","Could not save or revoke permission. Enter exact HTTPS origins separated by spaces; no paths, wildcards, credentials or nonstandard ports.")));
        }
        let w = (f32::from(window.viewport_size().width) - 80.)
            .max(240.)
            .min(660.);
        let h = (f32::from(window.viewport_size().height) - 60.)
            .max(180.)
            .min(450.);
        root = root.child(
            modal().child(
                div()
                    .id("lf-source-security-review")
                    .track_focus(&self.security_focus)
                    .on_action(cx.listener(|v, _: &CloseModal, _, cx| v.reset_security(cx)))
                    .on_action(cx.listener(
                        |v, _: &crate::ui::global_actions::CloseWindow, _, cx| v.reset_security(cx),
                    ))
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(22.))
                    .p(px(24.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(div().text_size(px(21.)).child(title))
                            .child(
                                button()
                                    .id("lf-source-security-back")
                                    .style(ButtonStyle::Minimal)
                                    .child("×")
                                    .when(!busy, |b| {
                                        b.on_click(cx.listener(|v, _, _, cx| v.reset_security(cx)))
                                    }),
                            ),
                    )
                    .child(body),
            ),
        );
        root.into_any_element()
    }
}
