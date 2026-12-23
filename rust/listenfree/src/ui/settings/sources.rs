//! Local source manager (SettingsPage.qml's 音源 section). Selection and import
//! are real local file operations. Imported scripts remain inert until the
//! separate Windows sandbox + explicit digest/origin permission gate exists.
use super::source_review::{self, PendingSource, SourceRecord};
use crate::ui::{
    components::{
        button::{ButtonIntent, ButtonStyle, button},
        label::label,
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

fn store() -> std::path::PathBuf {
    meliora_core::paths::data_dir().join("pending-lx-sources")
}

pub struct SourceSettings {
    sources: Vec<SourceRecord>,
    pending: Option<PendingSource>,
    manual_path: Entity<Textbox>,
    remove_confirm: Option<String>,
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
            let mut this = Self {
                sources: Vec::new(),
                pending: None,
                manual_path,
                remove_confirm: None,
                busy: false,
                failed: false,
            };
            this.refresh(cx);
            this
        })
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        self.failed = false;
        let path = store();
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn_blocking(move || source_review::list(&path))
                .await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                match result {
                    Ok(Ok(sources)) => view.sources = sources,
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
                    source_review::list(&path)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                match result {
                    Ok(Ok(sources)) => view.sources = sources,
                    _ => view.failed = true,
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn remove(&mut self, digest: String, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.remove_confirm.as_deref() != Some(digest.as_str()) {
            self.remove_confirm = Some(digest);
            cx.notify();
            return;
        }
        self.remove_confirm = None;
        self.busy = true;
        self.failed = false;
        cx.notify();
        let path = store();
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn_blocking(move || {
                    source_review::remove(&path, &digest)?;
                    source_review::list(&path)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                match result {
                    Ok(Ok(sources)) => view.sources = sources,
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
        let remove_confirm = self.remove_confirm.clone();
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
                .subtext(tr!("LF_SOURCE_NO_ACTIVE","No enabled local script. Imported scripts remain inactive until isolation and network approval are ready.")))
            .child(label("lf-source-import", tr!("LF_SOURCE_IMPORT","Import local LX source"))
                .subtext(tr!("LF_SOURCE_IMPORT_HELP","Read a selected JS file locally, review its metadata and SHA-256, then save it without executing it."))
                .child(button().id("lf-source-browse").style(ButtonStyle::Regular)
                    .intent(ButtonIntent::Secondary)
                    .child(tr!("LF_SOURCE_BROWSE","Choose .js"))
                    .when(busy, |b| b.opacity(0.38).cursor_default())
                    .when(!busy, |b| b.on_click(cx.listener(|view,_,_,cx| view.choose(cx))))))
            .child(label("lf-source-manual", tr!("LF_SOURCE_MANUAL", "Or enter an absolute .js path"))
                .subtext(tr!("LF_SOURCE_MANUAL_HELP", "Use this only if the native file chooser is unavailable."))
                .child(div().flex().items_center().gap(px(6.0))
                    .child(div().w(px(250.)).child(self.manual_path.clone()))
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
            .child(section_header(tr!("LF_SOURCE_IMPORTED","Imported sources (inactive)")))
            .when(rows.is_empty() && !busy, |d| d.child(div().text_sm().text_color(theme.text_secondary)
                .child(tr!("LF_SOURCE_EMPTY","No imported sources."))))
            .children(rows.into_iter().enumerate().map(|(index, record)| {
                let confirm = remove_confirm.as_deref() == Some(record.digest.as_str());
                let digest = record.digest.clone();
                let name = record_name(&record);
                let details = format!("{} · {} B · {}",record.version,record.size,record.digest);
                label(("lf-source-entry",index as u64),name).subtext(SharedString::from(details))
                    .child(button().id(("lf-source-remove",index as u64)).intent(ButtonIntent::Secondary)
                        .child(if confirm { tr!("LF_SOURCE_REMOVE_CONFIRM","Confirm remove") } else { tr!("LF_SOURCE_REMOVE","Remove") })
                        .when(busy, |b| b.opacity(0.38).cursor_default())
                        .when(!busy, |b| b.on_click(cx.listener(move |view,_,_,cx| view.remove(digest.clone(),cx)))))
            }))
    }
}
