//! SettingsPage.qml account rows and modal, backed by the protected core store.
//! A section/window can be destroyed while validation is running. Abort and
//! discard stale results; no credential save occurs off the live UI generation.
use super::{OriginalSettings, action_pill, zh};
use crate::ui::settings::{
    listenfree_account_cookie::{
        AccountCookieCapabilities, AccountCookieGeneration, AccountCookieLocale,
        AccountCookieMotionStyle, AccountCookieProvider, AccountCookieSnapshot,
        AccountCookieSubmission, AccountCookieTheme, AccountCookieUiEvent,
        ListenFreeAccountCookieDialog,
    },
    listenfree_shell::is_dark_theme,
};
use gpui::{
    AnyElement, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, anchored, deferred,
    div, point, px, rgb, rgba,
};
use meliora_core::{
    RUNTIME,
    online_sources::account::{
        AccountError, AccountProfile, AccountStore, CookieSecret, Provider, VerifiedAccount,
        validate,
    },
};
use std::{rc::Rc, sync::Arc, time::Duration};
use tokio::task::AbortHandle;

fn core_provider(provider: AccountCookieProvider) -> Provider {
    match provider {
        AccountCookieProvider::Bilibili => Provider::Bilibili,
        AccountCookieProvider::Netease => Provider::Netease,
    }
}
fn index(provider: AccountCookieProvider) -> usize {
    match provider {
        AccountCookieProvider::Netease => 0,
        AccountCookieProvider::Bilibili => 1,
    }
}
const PROVIDERS: [AccountCookieProvider; 2] = [
    AccountCookieProvider::Netease,
    AccountCookieProvider::Bilibili,
];

#[derive(Default)]
struct Slot {
    generation: u64,
    busy: bool,
    stored: bool,
    profile: Option<AccountProfile>,
    task: Option<AbortHandle>,
}
impl Slot {
    fn begin(&mut self) -> u64 {
        self.invalidate();
        self.busy = true;
        self.generation
    }
    fn invalidate(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.generation = self
            .generation
            .checked_add(1)
            .expect("account generation exhausted");
        self.busy = false;
    }
    fn accept(&mut self, generation: u64) -> bool {
        if !self.busy || self.generation != generation {
            return false;
        }
        self.busy = false;
        self.task = None;
        true
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

pub(super) struct AccountHost {
    slots: [Slot; 2],
    buttons: [FocusHandle; 2],
    snapshot: AccountCookieSnapshot,
    dialog: Option<Entity<ListenFreeAccountCookieDialog>>,
    notice: Option<SharedString>,
    notice_generation: u64,
}

impl AccountHost {
    pub(super) fn new(cx: &mut Context<OriginalSettings>) -> Option<Self> {
        // Never expose a pretend login where Windows DPAPI is absent.
        cfg!(windows).then(|| Self {
            slots: Default::default(),
            buttons: [cx.focus_handle(), cx.focus_handle()],
            snapshot: AccountCookieSnapshot::closed_default(),
            dialog: None,
            notice: None,
            notice_generation: 0,
        })
    }

    fn slot(&self, provider: AccountCookieProvider) -> &Slot {
        &self.slots[index(provider)]
    }
    fn slot_mut(&mut self, provider: AccountCookieProvider) -> &mut Slot {
        &mut self.slots[index(provider)]
    }
}

fn copy(chinese: bool, zh: &'static str, en: &'static str) -> &'static str {
    if chinese { zh } else { en }
}
fn error_copy(error: AccountError, chinese: bool) -> &'static str {
    match error {
        AccountError::Invalid => copy(chinese, "Cookie 格式无效。", "Invalid Cookie format."),
        AccountError::Missing => copy(
            chinese,
            "Cookie 缺少必要登录字段。",
            "Required login Cookie is missing.",
        ),
        AccountError::Network => copy(
            chinese,
            "账号验证请求失败，请稍后重试。",
            "Account verification failed. Try again later.",
        ),
        AccountError::Protocol => copy(
            chinese,
            "无法准备账号验证请求。",
            "Could not prepare account verification.",
        ),
        AccountError::Unverified => copy(
            chinese,
            "Cookie 已失效或无法获取账号资料。",
            "Cookie expired or account could not be verified.",
        ),
        AccountError::Platform => copy(
            chinese,
            "此平台暂不支持安全凭据存储。",
            "Secure credential storage is unavailable on this platform.",
        ),
        AccountError::Storage => copy(
            chinese,
            "无法操作 Windows 安全凭据，请重试。",
            "Protected Windows credential operation failed.",
        ),
    }
}

impl OriginalSettings {
    pub(super) fn restore_accounts(&mut self, cx: &mut Context<Self>) {
        let Some(host) = &mut self.account_host else {
            return;
        };
        for provider in PROVIDERS {
            let slot = host.slot_mut(provider);
            let generation = slot.begin();
            let task = RUNTIME.spawn(async move {
                match AccountStore::profile().load(core_provider(provider)) {
                    Ok(Some(secret)) => (
                        true,
                        validate(core_provider(provider), secret).await.map(Some),
                    ),
                    Ok(None) => (false, Ok(None)),
                    Err(error) => (true, Err(error)), // remove an unreadable stored credential explicitly
                }
            });
            slot.task = Some(task.abort_handle());
            cx.spawn(async move |owner, cx| {
                let result = task.await.unwrap_or((false, Err(AccountError::Network)));
                let _ = owner.update(cx, |this, cx| {
                    let Some(host) = this.account_host.as_mut() else {
                        return;
                    };
                    let slot = host.slot_mut(provider);
                    if !slot.accept(generation) {
                        return;
                    }
                    slot.stored = result.0;
                    match result.1 {
                        Ok(Some(account)) => slot.profile = Some(account.profile().clone()),
                        Ok(None) => slot.profile = None,
                        Err(error) => {
                            slot.profile = None;
                            this.account_notice(error_copy(error, zh(this.settings.read(cx))), cx);
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(super) fn account_title(
        &self,
        provider: AccountCookieProvider,
        chinese: bool,
    ) -> SharedString {
        let Some(host) = self.account_host.as_ref() else {
            return copy(chinese, "当前账号：未登录", "Current account: signed out").into();
        };
        let slot = host.slot(provider);
        let name = if let Some(profile) = &slot.profile {
            profile.name.as_str()
        } else if slot.busy {
            copy(chinese, "验证中…", "Verifying…")
        } else if slot.stored {
            copy(
                chinese,
                "未验证（本地仍有凭据）",
                "Unverified (credential stored)",
            )
        } else {
            copy(chinese, "未登录", "Signed out")
        };
        format!(
            "{}{}",
            copy(chinese, "当前账号：", "Current account: "),
            name
        )
        .into()
    }

    pub(super) fn account_control(
        &self,
        provider: AccountCookieProvider,
        chinese: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let host = self.account_host.as_ref()?;
        let slot = host.slot(provider);
        let enabled = !slot.busy && !host.snapshot.open;
        let label = if slot.busy {
            copy(chinese, "验证中…", "Verifying…")
        } else if slot.stored || slot.profile.is_some() {
            copy(chinese, "登出", "Log out")
        } else {
            copy(chinese, "登录", "Log in")
        };
        let focus = host.buttons[index(provider)].clone();
        let is_dark = is_dark_theme(cx.global::<crate::ui::theme::Theme>());
        let btn = action_pill(provider.setting_key(), label, is_dark, enabled);
        let btn = if enabled {
            btn.on_click(
                cx.listener(move |this, _, window, cx| this.account_action(provider, window, cx)),
            )
        } else {
            btn
        };
        Some(
            div()
                .id(format!("{}-focus", provider.setting_key()))
                .track_focus(&focus)
                .on_key_down(
                    cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                        if enabled
                            && (event.keystroke.key.eq_ignore_ascii_case("enter")
                                || event.keystroke.key == "space")
                        {
                            cx.stop_propagation();
                            this.account_action(provider, window, cx);
                        }
                    }),
                )
                .child(btn)
                .into_any_element(),
        )
    }

    fn account_action(
        &mut self,
        provider: AccountCookieProvider,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chinese = zh(self.settings.read(cx));
        let Some(host) = self.account_host.as_mut() else {
            return;
        };
        if host.snapshot.open || host.slot(provider).busy {
            return;
        }
        host.notice = None;
        if host.slot(provider).stored || host.slot(provider).profile.is_some() {
            host.slot_mut(provider).invalidate();
            let result = AccountStore::profile().logout(core_provider(provider));
            // Core revokes even if deletion encounters an I/O error. Clear
            // already displayed metadata and any in-flight catalog accordingly.
            cx.defer(move |cx| crate::ui::search::online_catalog::invalidate_account_catalog(core_provider(provider), cx));
            if result.is_ok() {
                let slot = host.slot_mut(provider);
                slot.profile = None;
                slot.stored = false;
            }
            self.account_notice(
                match result {
                    Ok(()) => copy(
                        chinese,
                        "已登出并删除本地凭据。",
                        "Signed out. Local credential deleted.",
                    ),
                    Err(error) => error_copy(error, chinese),
                },
                cx,
            );
            return;
        }
        host.buttons[index(provider)].focus(window, cx);
        host.snapshot.generation = AccountCookieGeneration(
            host.snapshot
                .generation
                .0
                .checked_add(1)
                .expect("dialog generation exhausted"),
        );
        host.snapshot.open = true;
        host.snapshot.provider = Some(provider);
        host.snapshot.busy = false;
        host.snapshot.cancelable = true;
        host.snapshot.capabilities = AccountCookieCapabilities {
            netease_save: true,
            bilibili_save: true,
            explicit_paste: true,
        };
        cx.notify();
    }

    fn account_submit(&mut self, submission: AccountCookieSubmission, cx: &mut Context<Self>) {
        let provider = submission.provider();
        let Some(host) = self.account_host.as_mut() else {
            return;
        };
        if !host.snapshot.open
            || host.snapshot.provider != Some(provider)
            || host.snapshot.generation != submission.generation()
            || host.slot(provider).busy
        {
            return;
        }
        host.snapshot.open = false;
        // The component's one-shot capsule clears its owned text. Core receives
        // only a provider-bound, validated secret, never a raw String.
        let secret = submission.consume(|provider, _, text, _| {
            CookieSecret::from_input(core_provider(provider), text)
        });
        let secret = match secret {
            Ok(secret) => secret,
            Err(error) => {
                self.account_notice(error_copy(error, zh(self.settings.read(cx))), cx);
                return;
            }
        };
        let slot = host.slot_mut(provider);
        let generation = slot.begin();
        let task = RUNTIME.spawn(validate(core_provider(provider), secret));
        slot.task = Some(task.abort_handle());
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = task.await.unwrap_or(Err(AccountError::Network));
            let _ = owner.update(cx, |this, cx| {
                if let Some(host) = this.account_host.as_mut() {
                    let slot = host.slot_mut(provider);
                    if !slot.accept(generation) {
                        return;
                    }
                    // Commit synchronously only after generation recheck. Do not
                    // start a detached file-write that could race logout or close.
                    let result = result.and_then(|account: VerifiedAccount| {
                        AccountStore::profile().save_verified(&account)?;
                        Ok(account.profile().clone())
                    });
                    let chinese = zh(this.settings.read(cx));
                    let notice = match result {
                        Ok(profile) => {
                            slot.profile = Some(profile);
                            slot.stored = true;
                            cx.defer(move |cx| crate::ui::search::online_catalog::invalidate_account_catalog(core_provider(provider), cx));
                            copy(chinese, "账号已登录。", "Signed in.")
                        }
                        Err(error) => error_copy(error, chinese),
                    };
                    this.account_notice(notice, cx);
                }
            });
        })
        .detach();
    }

    fn account_event(&mut self, event: AccountCookieUiEvent, cx: &mut Context<Self>) {
        let Some(host) = self.account_host.as_mut() else {
            return;
        };
        if let AccountCookieUiEvent::Dismissed {
            provider,
            generation,
        } = event
        {
            if host.snapshot.provider == provider && host.snapshot.generation == generation {
                host.snapshot.open = false;
                cx.notify();
            }
        }
        // Validation input notices are shown in the modal by its own model.
    }

    fn account_notice(&mut self, notice: &'static str, cx: &mut Context<Self>) {
        let Some(host) = self.account_host.as_mut() else {
            return;
        };
        host.notice = Some(notice.into());
        host.notice_generation = host
            .notice_generation
            .checked_add(1)
            .expect("notice generation exhausted");
        let generation = host.notice_generation;
        cx.notify();
        cx.spawn(async move |owner, cx| {
            cx.background_executor().timer(Duration::from_millis(2400)).await;
            let _ = owner.update(cx, |this, cx| {
                if let Some(host) = this.account_host.as_mut()
                    && host.notice_generation == generation
                {
                    host.notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn account_overlays(
        &mut self,
        dark: bool,
        chinese: bool,
        reduced_motion: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(host) = self.account_host.as_mut() else {
            return Vec::new();
        };
        let mut result = Vec::new();
        if let Some(notice) = host.notice.clone() {
            let vw = f32::from(window.viewport_size().width);
            let vh = f32::from(window.viewport_size().height);
            let width = (vw - 40.).clamp(0., 420.);
            result.push(
                anchored()
                    .position(point(px((vw - width) / 2.), px((vh - 62.).max(0.))))
                    .child(deferred(
                        div()
                            .w(px(width))
                            .h(px(42.))
                            .rounded_full()
                            .backdrop_filter(meliora_ui_core::glass::Material::Popover.filters())
                            .bg(meliora_ui_core::glass::Material::Popover.tint(if dark { 0x222a34ff } else { 0xf9fbfcff }))
                            .border_1()
                            .border_color(meliora_ui_core::glass::rim_border(dark))
                            .shadow_lg()
                            .text_color(rgb(if dark { 0xffffff } else { 0x16232d }))
                            .text_size(px(12.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(notice),
                    ))
                    .into_any_element(),
            );
        }
        if host.snapshot.open || host.dialog.is_some() {
            host.snapshot.locale = AccountCookieLocale::from_is_chinese(chinese);
            host.snapshot.theme = AccountCookieTheme::from_dark_mode(dark);
            host.snapshot.reduced_motion = reduced_motion;
            host.snapshot.motion_style = if crate::ui::util::bright_motion_style(cx){AccountCookieMotionStyle::Bright}else{AccountCookieMotionStyle::Elegant};
            host.snapshot.overlay_corner_radius = if window.is_maximized() { 0. } else { 32. };
            let snapshot = Arc::new(host.snapshot.clone());
            let focus = host
                .snapshot
                .provider
                .map(|provider| host.buttons[index(provider)].clone());
            let view = if let Some(view) = &host.dialog {
                if view.read(cx).snapshot() != snapshot.as_ref() {
                    view.update(cx, |view, cx| view.sync_snapshot(snapshot, cx));
                }
                view.clone()
            } else {
                let owner = cx.entity().downgrade();
                let event_owner = owner.clone();
                let view = cx.new(|cx| {
                    let mut view = ListenFreeAccountCookieDialog::new(snapshot, cx);
                    view.set_on_submit(Rc::new(move |submission, _, cx| {
                        let _ = owner.update(cx, |this, cx| this.account_submit(submission, cx));
                    }));
                    view.set_on_event(Rc::new(move |event, _, cx| {
                        let _ = event_owner.update(cx, |this, cx| this.account_event(event, cx));
                    }));
                    view
                });
                host.dialog = Some(view.clone());
                view
            };
            view.update(cx, |view, _| view.set_return_focus(focus));
            result.push(view.into_any_element());
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retired_or_completed_operation_never_accepts_a_stale_result() {
        let mut slot = Slot::default();
        let old = slot.begin();
        let current = slot.begin();
        assert!(!slot.accept(old));
        assert!(slot.accept(current));
        assert!(!slot.accept(current));
        let canceled = slot.begin();
        slot.invalidate();
        assert!(!slot.accept(canceled));
    }
}
