//! Local source manager (SettingsPage.qml's 音源 section). Selection and import
//! are real local file operations. Imported scripts remain inert until the
//! separate Windows sandbox + explicit digest/origin permission gate exists.
use super::label;
use super::source_review::{self, PendingSource, SourceRecord};
use crate::ui::{
    components::{
        button::{ButtonIntent, ButtonStyle, button},
        section_header::section_header,
        textbox::Textbox,
    },
    theme::Theme,
};
use cntp_i18n::tr;
use gpui::{
    App, AppContext, Context, Entity, IntoElement, ParentElement, PathPromptOptions, Render,
    SharedString, Styled, Window, div, prelude::FluentBuilder, px,
};
use meliora_core::source_store::{select_source, selected_digest};

fn store() -> std::path::PathBuf {
    meliora_core::paths::data_dir().join("pending-lx-sources")
}

fn load_sources(
    path: &std::path::Path,
) -> Result<(Vec<SourceRecord>, Option<String>, bool), meliora_core::source_store::ImportError> {
    let rows = source_review::list(path)?;
    let result = selected_digest(path);
    let invalid = result.is_err();
    Ok((rows, result.ok().flatten(), invalid))
}

pub struct SourceSettings {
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
            let manual_path = Textbox::new_with_submit(cx, Default::default(), move |cx| {
                if let Some(view) = weak.upgrade() {
                    view.update(cx, |this: &mut Self, cx| this.inspect_manual(cx));
                }
            });
            let origin_entry = Textbox::new_with_submit(cx, Default::default(), |_| {});
            let mut this = Self {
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
    /// Summary for the original SettingsPage source row. Selection is not
    /// equivalent to executing or playing through a source.
    pub(super) fn selection_summary(&self, zh: bool) -> SharedString {
        if self.selection_invalid {
            return if zh { "当前音源 · 选择记录无效" } else { "Current source · invalid selection" }.into();
        }
        if let Some(record) = self.sources.iter().find(|r| self.selected.as_deref() == Some(r.digest.as_str())) {
            let name = if record.name.is_empty() {
                if zh { "未命名音源" } else { "Unnamed source" }
            } else { &record.name };
            let suffix = if cfg!(windows) {
                if zh { "播放待接入" } else { "playback pending" }
            } else {
                if zh { "Linux 禁止执行" } else { "execution disabled on Linux" }
            };
            return format!("{} · {} · {}", if zh { "当前音源" } else { "Current source" }, name, suffix).into();
        }
        if self.busy && self.sources.is_empty() {
            return if zh { "当前音源 · 读取中" } else { "Current source · loading" }.into();
        }
        if zh { "当前音源 · 未选择" } else { "Current source · none selected" }.into()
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
                match result {
                    Ok(Ok((rows, selected, invalid))) => {
                        view.sources = rows;
                        view.selected = selected;
                        view.selection_invalid = invalid;
                    }
                    _ => view.permission_failed = true,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn reconnect(&mut self, cx: &mut Context<Self>) {
        if self.busy || !cfg!(windows) || self.selection_invalid {
            return;
        }
        let Some(expected) = self.selected.clone() else {
            return;
        };
        self.busy = true;
        self.probe_status = None;
        cx.notify();
        let path = store();
        let zh = cx
            .global::<meliora_settings::SettingsGlobal>()
            .model
            .read(cx)
            .interface
            .language
            .starts_with("zh");
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn(async move {
                    let selection = meliora_core::source_store::current_selection(&path)
                        .ok()
                        .flatten()?;
                    if selection.digest() != expected {
                        return None;
                    }
                    meliora_core::online_sources::lx_host::Session::probe_approved(
                        &path, &selection,
                    )
                    .await
                    .ok()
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
}

impl Render for SourceSettings {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>().clone();
        let busy = self.busy;
        let pending = self.pending.as_ref().map(|s| s.record().clone());
        let rows = self.sources.clone();
        let selected = self.selected.clone();
        let selection_invalid = self.selection_invalid;
        let host_available = cfg!(windows)
            && std::env::current_exe()
                .ok()
                .is_some_and(|p| p.with_file_name("listenfree-sourcehost.exe").is_file());
        let probe_status = self.probe_status.clone();
        let zh = cx
            .global::<meliora_settings::SettingsGlobal>()
            .model
            .read(cx)
            .interface
            .language
            .starts_with("zh");
        let remove_confirm = self.remove_confirm.clone();
        let editing_grant = self.editing_grant.clone();
        let reviewed_grant = self.reviewed_grant.clone();
        let record_name = |record: &SourceRecord| -> SharedString {
            if record.name.is_empty() {
                tr!("LF_SOURCE_UNNAMED", "Unnamed source").into()
            } else {
                record.name.clone().into()
            }
        };
        div().w_full().flex().flex_col().gap(px(10.0))
            .child(section_header(tr!("LF_SOURCE_MANAGER","Source selection and management")))
            .child(label("lf-source-active", tr!("LF_SOURCE_ACTIVE","Current source"))
                .subtext(if selection_invalid {SharedString::from(if zh {"音源选择记录损坏；未启用任何音源，仍可移除或撤销授权。"}else{"Source selection record invalid; no source is enabled. Removal and revocation remain available."})} else if let Some(record)=rows.iter().find(|r|selected.as_deref()==Some(r.digest.as_str())) {SharedString::from(format!("{} · {}",record_name(record),if cfg!(windows){if zh {"已选择，播放接线待完成"}else{"Selected; playback connection pending"}}else{if zh {"已选择，Linux 禁止执行"}else{"Selected; execution disabled on Linux"}}))} else {SharedString::from(if zh {"未选择音源；导入和授权不会自动执行脚本。"}else{"No source selected; import and approval do not execute scripts."})}))
            .when(host_available,|d|d.child(button().id("lf-source-reconnect").intent(ButtonIntent::Secondary)
                .child(if zh {"重新连接"}else{"Reconnect"})
                .when(busy||selected.is_none()||selection_invalid,|b|b.opacity(0.38).cursor_default())
                .when(!busy&&selected.is_some()&&!selection_invalid,|b|b.on_click(cx.listener(|v,_,_,cx|v.reconnect(cx))))))
            .when_some(probe_status,|d,status|d.child(div().text_sm().text_color(theme.text_secondary).child(status)))
            .child(label("lf-source-import", tr!("LF_SOURCE_IMPORT","Import local LX source"))
                .subtext(tr!("LF_SOURCE_IMPORT_HELP","Read a selected JS file locally, review its metadata and SHA-256, then save it without executing it."))
                .child(button().id("lf-source-browse").style(ButtonStyle::Regular)
                    .intent(ButtonIntent::Secondary)
                    .child(tr!("LF_SOURCE_BROWSE","Choose .js"))
                    .when(busy, |b| b.opacity(0.38).cursor_default())
                    .when(!busy, |b| b.on_click(cx.listener(|view,_,_,cx| view.choose(cx))))))
            .child(label("lf-source-manual", tr!("LF_SOURCE_MANUAL", "Or enter an absolute .js path"))
                .subtext(tr!("LF_SOURCE_MANUAL_HELP", "Use this only if the native file chooser is unavailable."))
                .child(div().flex().flex_wrap().items_center().gap(px(6.0))
                    .child(div().w(px(250.)).max_w_full().child(self.manual_path.clone()))
                    .child(button().id("lf-source-inspect-path").child(tr!("LF_SOURCE_INSPECT","Review"))
                     .when(!busy, |b| b.on_click(cx.listener(|view,_,_,cx| view.inspect_manual(cx)))))))
            .when(self.failed, |d| d.child(div().text_color(theme.text_secondary)
                .text_sm().child(tr!("LF_SOURCE_IMPORT_FAILED","Could not read or save the source. Only regular UTF-8 .js files up to 1 MiB are accepted."))))
            .when_some(pending, |d, record| {
                d.child(label("lf-source-review", record_name(&record))
                    .subtext(SharedString::from(format!("{} · {} B",record.version,record.size)))
                    .child(div().flex().items_center().gap(px(6.0))
                        .child(button().id("lf-source-import-confirm").child(tr!("LF_SOURCE_SAVE_PENDING","Import as inactive"))
                            .on_click(cx.listener(|view,_,_,cx| view.confirm_import(cx))))
                        .child(button().id("lf-source-cancel").intent(ButtonIntent::Secondary)
                            .child(tr!("CANCEL"))
                            .on_click(cx.listener(|view,_,_,cx| {view.pending=None;cx.notify();})))))
                    .child(div().text_xs().text_color(theme.text_secondary).child(record.digest))
            })
            .child(section_header(if zh {"已导入音源"}else{"Imported sources"}))
            .when(rows.is_empty() && !busy, |d| d.child(div().text_sm().text_color(theme.text_secondary)
                .child(tr!("LF_SOURCE_EMPTY","No imported sources."))))
            .when(self.permission_failed, |d| d.child(div().text_sm().text_color(theme.text_secondary).child(
                tr!("LF_SOURCE_GRANT_ERROR","Could not save or revoke permission. Enter exact HTTPS origins separated by spaces; no paths, wildcards, credentials or nonstandard ports."))))
            .children(rows.into_iter().enumerate().map(|(index, record)| {
                let confirm = remove_confirm.as_deref() == Some(record.digest.as_str());
                let digest = record.digest.clone();
                let name = record_name(&record);
                let details = format!("{} · {} B · {}",record.version,record.size,record.digest);
                let selection_digest=digest.clone();
                let active=selected.as_deref()==Some(digest.as_str());
                let selectable=!selection_invalid&&!active&&!record.approved_origins.is_empty()&&!record.grant_unreadable&&!record.grant_needs_reapproval;
                let permission_digest = digest.clone();
                let grant_digest = digest.clone();
                let editing = editing_grant.as_deref() == Some(record.digest.as_str());
                let reviewed = reviewed_grant.as_ref().filter(|(d,_)| d == &record.digest);
                let has_grant = !record.approved_origins.is_empty() || record.grant_unreadable;
                div().flex().flex_col().gap(px(5.))
                    .child(label(("lf-source-entry",index as u64),name).subtext(SharedString::from(details))
                        .child(div().flex().gap(px(6.))
                            .child(button().id(("lf-source-select",index as u64)).intent(ButtonIntent::Secondary)
                                .child(if active {if zh {"已选择"}else{"Selected"}}else{if zh {"选择"}else{"Select"}})
                                .when(busy||!selectable,|b|b.opacity(0.38).cursor_default())
                                .when(!busy&&selectable,|b|b.on_click(cx.listener(move|view,_,_,cx|view.choose_active(selection_digest.clone(),cx)))))
                            .child(button().id(("lf-source-grant", index as u64)).intent(ButtonIntent::Secondary)
                                .child(if has_grant {
                                    tr!("LF_SOURCE_REVOKE_GRANT","Revoke permission")
                                } else { tr!("LF_SOURCE_SET_GRANT","Set allowed origins") })
                                .when(!busy, |b| b.on_click(cx.listener(move |view,_,_,cx| {
                                    if has_grant { view.change_grant(permission_digest.clone(),None,cx); }
                                    else { view.begin_grant(permission_digest.clone(),cx); }
                                }))))
                            .child(button().id(("lf-source-remove",index as u64)).intent(ButtonIntent::Secondary)
                                .child(if confirm { tr!("LF_SOURCE_REMOVE_CONFIRM","Confirm remove") } else { tr!("LF_SOURCE_REMOVE","Remove") })
                                .when(busy, |b| b.opacity(0.38).cursor_default())
                                .when(!busy, |b| b.on_click(cx.listener(move |view,_,_,cx| view.remove(digest.clone(),cx)))))))
                    .when(record.grant_unreadable, |d| d.child(div().text_xs().text_color(theme.text_secondary).child(tr!("LF_SOURCE_GRANT_INVALID","Permission data is invalid and cannot be used. Revoke it before entering new origins."))))
                    .when(record.grant_needs_reapproval, |d| d.child(div().text_xs().text_color(theme.text_secondary).child(
                        tr!("LF_SOURCE_GRANT_RECONFIRM","Older permission record: revoke and explicitly confirm the origins again before use."))))
                    .when(!record.approved_origins.is_empty(), |d| d.child(div().text_xs().text_color(theme.text_secondary)
                        .child(if active {if zh {"已选择此授权音源；播放链路尚待接入"}else{"Selected authorized source; playback not connected yet"}}else{if zh {"授权已保存，音源未选择"}else{"Permission saved; source not selected"}})
                        .children(record.approved_origins.iter().cloned().map(|o| div().child(SharedString::from(o))))))
                    .when(editing && !busy, |d| d
                        .child(div().text_sm().child(tr!("LF_SOURCE_GRANT_HELP","Enter exact HTTPS origins separated by spaces. Imported scripts cannot choose their own permissions.")))
                        .child(div().flex().flex_wrap().items_center().gap(px(6.))
                            .child(div().w(px(280.)).max_w_full().child(self.origin_entry.clone()))
                            .child(button().id(("lf-source-grant-review",index as u64))
                                .child(tr!("LF_SOURCE_REVIEW_GRANT","Review origins"))
                                .on_click(cx.listener(|view,_,_,cx| view.review_grant(cx))))
                            .child(button().id(("lf-source-grant-cancel",index as u64)).intent(ButtonIntent::Secondary)
                                .child(tr!("CANCEL")).on_click(cx.listener(|view,_,_,cx| {
                                    view.editing_grant=None; view.reviewed_grant=None;cx.notify();
                                }))))
                        .when_some(reviewed, |d, (_, origins)| {
                            let origins=origins.clone();
                            let to_save=origins.clone();
                            d.child(div().text_sm().child(tr!("LF_SOURCE_GRANT_CONFIRM_HELP","Confirm these exact origins for this script SHA-256. Saving permission does not enable execution.")))
                                .children(origins.into_iter().map(|o| div().text_sm().child(SharedString::from(o))))
                                .child(button().id(("lf-source-grant-confirm",index as u64))
                                    .child(tr!("LF_SOURCE_CONFIRM_GRANT","Save permission (inactive)"))
                                    .on_click(cx.listener(move |view,_,_,cx| view.change_grant(grant_digest.clone(),Some(to_save.clone()),cx))))
                        }))

            }))
    }
}
