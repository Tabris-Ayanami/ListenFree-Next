//! Original AppShell.qml sourceUpdateDialog (274–298) and AlertDialog.qml.
//! A literal, profile-scoped notice from the approved source host. Its only
//! external action is an explicit user-clicked, revalidated HTTPS link.
use super::original_transfer_dialog::{ButtonVisualState, TransferMotionStyle, layout::{self, DialogMotion, TransferPalette}};
use crate::ui::{
    components::modal::{CloseModal, ModalActive},
    global_actions::{CloseWindow, PlayPause},
    theme::Theme,
    util::{motion_style, reduced_motion_enabled},
};
use gpui::{
    AnyElement, App, AppContext, ColorExt, Context, Entity, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Render, Role,
    StatefulInteractiveElement, Styled, Window, anchored, deferred, div, point,
    prelude::FluentBuilder, px, rgb, rgba,
};
use meliora_core::source_store::{self, SourceUpdateNotice};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::{path::{Path, PathBuf}, time::Instant};

fn regular_directory(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| {
        if !meta.is_dir() || meta.file_type().is_symlink() { return false; }
        #[cfg(windows)] {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 { return false; }
        }
        true
    })
}

fn relevant(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return false; };
    matches!(name, source_store::UPDATE_NOTICE_FILE | "source-update-ack.v1.json" | "active-source.v1.json" | "approved-origins")
        || name.ends_with(".update-prompt-disabled")
        || name.ends_with(".js")
        || path.parent().and_then(Path::file_name).is_some_and(|n| n == "approved-origins")
}

fn relevant_event(event: Event) -> bool {
    // Reads can be reported as Access on inotify; never turn reading the
    // mailbox into another wake or a render feedback loop.
    matches!(event.kind, notify::EventKind::Any | notify::EventKind::Create(_)
        | notify::EventKind::Modify(_) | notify::EventKind::Remove(_))
        && event.paths.iter().any(|path| relevant(path))
}

fn install_watch(store: &Path, tx: tokio::sync::mpsc::Sender<()>) -> Option<RecommendedWatcher> {
    std::fs::create_dir_all(store).ok()?;
    if !regular_directory(store) { return None; }
    // Only the source directory and its known permission directory: never
    // recursively watch arbitrary user file trees or follow a junction.
    let grants = store.join("approved-origins");
    let _ = std::fs::create_dir_all(&grants);
    let mut watcher = notify::recommended_watcher(move |result: notify::Result<Event>| {
        if result.is_ok_and(relevant_event) {
            let _ = tx.try_send(());
        }
    }).ok()?;
    watcher.watch(store, RecursiveMode::NonRecursive).ok()?;
    if regular_directory(&grants) {
        let _ = watcher.watch(&grants, RecursiveMode::NonRecursive);
    }
    Some(watcher)
}

pub(crate) struct SourceUpdateDialog {
    store: PathBuf,
    // Dropping the view drops the watcher and closes its bounded channel.
    watcher: Option<RecommendedWatcher>,
    notice: Option<SourceUpdateNotice>,
    visual: Option<SourceUpdateNotice>,
    deferred_notice: Option<Option<SourceUpdateNotice>>,
    dialog_focus: FocusHandle,
    primary_button: ButtonVisualState,
    secondary_button: ButtonVisualState,
    return_focus: Option<FocusHandle>,
    need_focus: bool,
    need_return: bool,
    busy: bool,
    failed: bool,
    started: Instant,
    motion: DialogMotion,
}
impl SourceUpdateDialog {
    pub(crate) fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let store = source_store::profile_store();
            let path = store.clone();
            let (tx, mut rx) = tokio::sync::mpsc::channel(1);
            let _ = tx.try_send(()); // recover any notice published while UI was unloaded
            cx.spawn(async move |this, cx| {
                let watch_path = path.clone();
                let watcher = meliora_core::RUNTIME.spawn_blocking(move ||
                    install_watch(&watch_path, tx)).await.ok().flatten();
                if this.update(cx, |view: &mut Self, _| view.watcher = watcher).is_err() { return; }
                while rx.recv().await.is_some() {
                    let path = path.clone();
                    let pending = meliora_core::RUNTIME.spawn_blocking(move ||
                        source_store::pending_update_notice(&path).ok().flatten()).await.ok().flatten();
                    if this.update(cx, |view: &mut Self, cx| {
                        if view.busy {
                            view.deferred_notice = Some(pending);
                        } else {
                            view.set_notice(pending, cx);
                        }
                    }).is_err() { break; }
                }
            }).detach();
            let palette = TransferPalette::for_theme(super::listenfree_shell::is_dark_theme(cx.global::<Theme>()));
            Self {
                store, watcher: None, notice: None, visual: None, deferred_notice: None,
                dialog_focus: cx.focus_handle(),
                primary_button: ButtonVisualState::new(cx.focus_handle(), palette),
                secondary_button: ButtonVisualState::new(cx.focus_handle(), palette),
                return_focus: None, need_focus: false, need_return: false, busy: false,
                failed: false, started: Instant::now(), motion: DialogMotion::new_closed(),
            }
        })
    }
    fn set_notice(&mut self, value: Option<SourceUpdateNotice>, cx: &mut Context<Self>) {
        if self.notice.as_ref().map(|n| &n.id) == value.as_ref().map(|n| &n.id) { return; }
        if let Some(notice) = &value {
            self.visual = Some(notice.clone());
            if self.notice.is_none() { self.need_focus = true; }
            self.need_return = false;
        } else if self.notice.is_some() {
            self.need_return = true;
            self.need_focus = false;
        }
        self.notice = value;
        self.failed = false;
        cx.notify();
    }
    fn finish(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.busy { return; }
        let Some(id) = self.notice.as_ref().map(|n| n.id.clone()) else { return; };
        let store = self.store.clone();
        self.busy = true;
        self.failed = false;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let requested = id.clone();
            let result = meliora_core::RUNTIME.spawn_blocking(move || {
                let ack = source_store::acknowledge_update_notice(&store, &requested, open);
                (ack, source_store::pending_update_notice(&store).ok().flatten())
            }).await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                let deferred = view.deferred_notice.take();
                match result {
                    Ok((Ok(url), pending)) => {
                        let next = deferred.filter(|n| n.as_ref().is_some_and(|n| n.id != id)).unwrap_or(pending);
                        let replaced = next.as_ref().is_some_and(|n| n.id != id);
                        view.set_notice(next, cx);
                        // Never launch a link from an outdated replacement
                        // notice or from a denied/invalid source selection.
                        if open && !replaced && let Some(url) = url { cx.open_url(&url); }
                    }
                    Ok((Err(_), pending)) => {
                        let next = deferred.unwrap_or(pending);
                        if next.as_ref().is_some_and(|n| n.id == id) {
                            view.failed = true;
                        } else {
                            view.set_notice(next, cx);
                        }
                    }
                    Err(_) => view.failed = true,
                }
                cx.notify();
            });
        }).detach();
    }
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = &event.keystroke.modifiers;
        let plain = !modifiers.control && !modifiers.alt && !modifiers.platform;
        match event.keystroke.key.as_str() {
            "escape" if plain => self.finish(false, cx),
            "tab" if plain => {
                if self.secondary_button.focus.is_focused(window) {
                    self.primary_button.focus.focus(window, cx);
                } else { self.secondary_button.focus.focus(window, cx); }
            }
            // An alert appearing during playback must never turn the user's
            // Space key into an external link click. Only a focused button
            // can be deliberately activated by keyboard.
            "enter" | "space" if plain && !modifiers.shift => {
                if self.primary_button.focus.is_focused(window) { self.finish(true, cx); }
                else if self.secondary_button.focus.is_focused(window) { self.finish(false, cx); }
            }
            _ => {}
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}
impl Render for SourceUpdateDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.notice.is_some();
        let now = self.started.elapsed().as_secs_f64() * 1000.0;
        let reduced = reduced_motion_enabled(cx);
        let style = if motion_style(cx).is_bright() { TransferMotionStyle::Bright } else { TransferMotionStyle::Elegant };
        self.motion.set_open(open, now, reduced, style);
        let frame = self.motion.advance(now, reduced, style);
        if frame.animating { window.request_animation_frame(); }
        if open {
            cx.global::<ModalActive>().mark(window.window_handle().window_id());
            if std::mem::take(&mut self.need_focus) {
                self.return_focus = window.focused(cx);
                let focus = self.dialog_focus.clone();
                let weak = cx.entity().downgrade();
                window.defer(cx, move |window, cx| {
                    if weak.update(cx, |view, _| view.notice.is_some()).unwrap_or(false) {
                        focus.focus(window, cx);
                    }
                });
            }
        } else if std::mem::take(&mut self.need_return) && let Some(focus) = self.return_focus.take() {
            let weak = cx.entity().downgrade();
            window.defer(cx, move |window, cx| {
                if weak.update(cx, |view, _| view.notice.is_none()).unwrap_or(false) { focus.focus(window, cx); }
            });
        }
        if !open && !frame.visible {
            self.visual = None;
            return div().into_any_element();
        }
        let Some(notice) = self.visual.as_ref() else { return div().into_any_element(); };
        let settings = cx.global::<meliora_settings::SettingsGlobal>().model.read(cx);
        let zh = settings.interface.language.is_empty() || settings.interface.language.starts_with("zh");
        let palette = TransferPalette::for_theme(super::listenfree_shell::is_dark_theme(cx.global::<Theme>()));
        let name = if notice.name.is_empty() {
            if zh { "未命名音源" } else { "Unnamed source" }
        } else { &notice.name };
        let title = format!("{name} · {}", if zh { "更新提示" } else { "Update available" });
        let primary = match (notice.url.is_some(), zh) {
            (true,true) => "查看更新", (true,false) => "View update",
            (false,true) => "知道了", (false,false) => "OK",
        };
        let secondary = if zh { "稍后" } else { "Later" };
        let vp = window.viewport_size();
        let vw = vp.width.as_f32();
        let vh = vp.height.as_f32();
        let width = layout::dialog_card_width(vw).min((vw - 8.0).max(180.0));
        let message = notice.log.clone();
        let url = notice.url.clone();
        let busy = self.busy || !open;
        let color_ms = layout::effective_duration_ms(layout::UI_BUTTON_COLOR_ANIM_MS, reduced, style);
        let scale_ms = layout::effective_duration_ms(layout::UI_BUTTON_SCALE_ANIM_MS, reduced, style);
        let (primary_bg, primary_scale, primary_moving) =
            self.primary_button.advance(!busy, palette, now, color_ms, scale_ms);
        let (secondary_bg, secondary_scale, secondary_moving) =
            self.secondary_button.advance(!busy, palette, now, color_ms, scale_ms);
        if primary_moving || secondary_moving { window.request_animation_frame(); }
        let dark = super::listenfree_shell::is_dark_theme(cx.global::<Theme>());
        let accent = cx.global::<Theme>().button_primary;
        let accent_text = cx.global::<Theme>().button_primary_text;
        let button = |id: &'static str, label: &'static str, primary: bool, focus: &FocusHandle,
            bg: u32, scale: f32, focused: bool, cx: &mut Context<Self>| {
            let _ = bg;
            div().id(id).min_w(px(layout::UI_BUTTON_MIN_WIDTH * scale)).h(px(layout::UI_BUTTON_HEIGHT * scale))
                .px(px(layout::UI_BUTTON_PAD_X + 4.0)).rounded_full()
                .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
                .shadow(vec![meliora_ui_core::glass::pill_shadow(dark)])
                .border(px(if focused { 2.0 } else { 1.0 }))
                .border_color(if focused { rgb(palette.accent_rgb).into() } else if primary { rgba(0xffffff_48) } else { meliora_ui_core::glass::rim_border(dark) })
                .bg(if primary { accent.opacity(if dark { 0.82 } else { 0.90 }) } else { meliora_ui_core::glass::pill_tint(dark, false) })
                .text_size(px(layout::UI_BUTTON_FONT_SIZE)).text_color(if primary { accent_text } else { rgb(palette.text_primary_rgb).into() })
                .when(primary, |d| d.font_weight(FontWeight::SEMIBOLD))
                .flex().items_center().justify_center()
                .when(busy, |d| d.opacity(layout::UI_BUTTON_DISABLED_OPACITY))
                .when(!busy, |d| d.track_focus(focus).cursor_pointer().tab_index(0)
                    .on_hover(cx.listener(move |view, yes: &bool, _, cx| {
                        let state = if primary { &mut view.primary_button } else { &mut view.secondary_button };
                        if state.hovered != *yes {
                            state.hovered = *yes;
                            if !*yes { state.pressed = false; }
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |view, _, _, cx| {
                        let state = if primary { &mut view.primary_button } else { &mut view.secondary_button };
                        state.pressed = true;
                        cx.notify();
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(move |view, _, _, cx| {
                        let state = if primary { &mut view.primary_button } else { &mut view.secondary_button };
                        state.pressed = false;
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |view, _, _, cx| view.finish(primary, cx))))
                .role(Role::Button).child(label)
        };
        let card = div().id("source-update-dialog-card")
            .w(px(width * frame.scale)).min_h(px(layout::DIALOG_CARD_MIN_HEIGHT * frame.scale))
            .m_auto().p(px(layout::DIALOG_CARD_INNER_PADDING)).flex_col().gap(px(layout::DIALOG_CONTENT_SPACING))
            .rounded(px(24.0)).border_1().border_color(meliora_ui_core::glass::rim_border(dark))
            .backdrop_filter(meliora_ui_core::glass::Material::Sheet.filters())
            .bg(meliora_ui_core::glass::Material::Sheet.tint(palette.card_bg_rgba))
            .shadow_lg().role(Role::Dialog)
            .when(open, |d| d.occlude().track_focus(&self.dialog_focus)
                .on_key_down(cx.listener(Self::key))
                .on_action(cx.listener(|view, _: &CloseModal, _, cx| { view.finish(false, cx); cx.stop_propagation(); }))
                .on_action(cx.listener(|view, _: &CloseWindow, _, cx| { view.finish(false, cx); cx.stop_propagation(); }))
                .on_action(cx.listener(|view, _: &PlayPause, window, cx| {
                    if view.primary_button.focus.is_focused(window) { view.finish(true, cx); }
                    else if view.secondary_button.focus.is_focused(window) { view.finish(false, cx); }
                    cx.stop_propagation();
                }))
                .on_any_mouse_down(|_,_,cx|cx.stop_propagation()))
            .child(div().w_full().text_center().font_weight(FontWeight::SEMIBOLD)
                .text_size(px(layout::TITLE_FONT_SIZE)).text_color(rgb(palette.text_primary_rgb)).child(title))
            .child(div().id("source-update-log").w_full().max_h(px((vh - 220.0).clamp(60.0, 300.0)))
                .rounded(px(14.0)).p(px(12.0))
                .bg(if dark { rgba(0x10161e_54) } else { rgba(0xffffff_6a) })
                .border_1().border_color(if dark { rgba(0xffffff_18) } else { rgba(0x1c2630_12) })
                .overflow_y_scroll().whitespace_normal().text_center()
                .text_size(px(layout::MESSAGE_FONT_SIZE)).line_height(px(layout::MESSAGE_LINE_HEIGHT))
                .text_color(rgb(palette.text_secondary_rgb)).child(message))
            // Exact destination is displayed as inert text, not a hyperlink.
            .when_some(url, |d, url| d.child(div().id("source-update-url")
                .w_full().h(px(24.0)).overflow_x_scroll().whitespace_nowrap()
                .text_size(px(12.0)).text_color(rgb(palette.text_secondary_rgb)).child(url)))
            .when(self.failed, |d| d.child(div().text_center().text_size(px(12.0))
                .text_color(rgb(palette.text_secondary_rgb)).child(if zh {
                    "无法确认更新提示，请重试。"
                } else { "Could not confirm the update notice. Try again." })))
            .child(div().h(px(layout::BUTTON_TOP_SPACER)))
            .child(div().w_full().flex().items_center().justify_center().gap(px(layout::BUTTON_SPACING))
                .child(button("source-update-later", secondary, false, &self.secondary_button.focus,
                    secondary_bg, secondary_scale, self.secondary_button.focus.is_focused(window) && window.last_input_was_keyboard(), cx))
                .child(button("source-update-view", primary, true, &self.primary_button.focus,
                    primary_bg, primary_scale, self.primary_button.focus.is_focused(window) && window.last_input_was_keyboard(), cx)));
        anchored().position(point(px(0.0),px(0.0))).child(deferred(
            div().id("source-update-dialog-overlay").w(vp.width).h(vp.height)
                .flex().bg(rgba(palette.scrim_rgba)).opacity(frame.opacity)
                .when(open, |d|d.occlude().on_any_mouse_down(cx.listener(|view,_,_,cx| view.finish(false,cx))))
                .child(card)
        )).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn watcher_ignores_unrelated_files_and_reacts_to_selection_and_preferences() {
        for path in ["source-update-notice.v1.json", "source-update-ack.v1.json",
            "active-source.v1.json", "x.update-prompt-disabled", "x.js", "approved-origins/x.json"] {
            assert!(relevant(Path::new(path)), "{path}");
        }
        assert!(!relevant(Path::new("random-cache.db")));
        assert!(!relevant(Path::new(".update-notice-temp.tmp")));
        let read = Event::new(notify::EventKind::Access(notify::event::AccessKind::Any))
            .add_path(PathBuf::from(source_store::UPDATE_NOTICE_FILE));
        assert!(!relevant_event(read));
    }

    #[test]
    fn real_notice_file_event_wakes_the_dormant_view() {
        let temp = meliora_test_support::TestDir::new("lf-source-update-watch");
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let _watcher = install_watch(temp.path(), tx).expect("native file watcher must initialize");
        let staged = temp.path().join(".update-notice-fixture.tmp");
        std::fs::write(&staged, b"{}").unwrap();
        std::fs::rename(staged, temp.path().join(source_store::UPDATE_NOTICE_FILE)).unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        loop {
            if rx.try_recv().is_ok() { break; }
            assert!(Instant::now() < deadline, "real update event did not arrive");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}
