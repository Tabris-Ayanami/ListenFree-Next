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
    AnyElement, AppContext, Context, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ObjectFit, ParentElement, RenderImage, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, anchored, deferred, div, img, point,
    prelude::FluentBuilder, px, rgb, rgba,
};
use meliora_core::{
    RUNTIME,
    online_sources::account::{
        AccountError, AccountProfile, AccountStore, CookieSecret, Provider, QrPollState,
        VerifiedAccount, qr_create, qr_poll, validate,
    },
};
use meliora_ui_core::glass::{self, Material};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QrUiPhase {
    Loading,
    Waiting,
    Scanned,
    Expired,
    Failed(AccountError),
}

struct QrModalState {
    provider: AccountCookieProvider,
    generation: u64,
    phase: QrUiPhase,
    image: Option<Arc<RenderImage>>,
    task: Option<AbortHandle>,
}

impl Drop for QrModalState {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

fn build_qr_render_image(url: &str) -> Option<Arc<RenderImage>> {
    let code = qrcode::QrCode::new(url.as_bytes()).ok()?;
    let mut image: image::RgbaImage = code
        .render::<image::Rgba<u8>>()
        .quiet_zone(true)
        .min_dimensions(260, 260)
        .build();
    crate::ui::components::managed_image::rgb_to_bgr(&mut image);
    let mut frames: smallvec::SmallVec<[_; 1]> = smallvec::SmallVec::new();
    frames.push(image::Frame::new(image));
    Some(Arc::new(RenderImage::new(frames)))
}

fn provider_web_url(provider: AccountCookieProvider) -> &'static str {
    match provider {
        AccountCookieProvider::Netease => "https://music.163.com/",
        AccountCookieProvider::Bilibili => "https://www.bilibili.com/",
    }
}

pub(super) struct AccountHost {
    slots: [Slot; 2],
    buttons: [FocusHandle; 2],
    qr_focus: FocusHandle,
    snapshot: AccountCookieSnapshot,
    dialog: Option<Entity<ListenFreeAccountCookieDialog>>,
    qr_modal: Option<QrModalState>,
    qr_generation: u64,
    notice: Option<SharedString>,
    notice_generation: u64,
}

impl AccountHost {
    pub(super) fn new(cx: &mut Context<OriginalSettings>) -> Option<Self> {
        // Never expose a pretend login where Windows DPAPI is absent.
        cfg!(windows).then(|| Self {
            slots: Default::default(),
            buttons: [cx.focus_handle(), cx.focus_handle()],
            qr_focus: cx.focus_handle(),
            snapshot: AccountCookieSnapshot::closed_default(),
            dialog: None,
            qr_modal: None,
            qr_generation: 0,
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
        let modal_open = host.snapshot.open || host.qr_modal.is_some();
        let enabled = !slot.busy && !modal_open;
        let is_dark = is_dark_theme(cx.global::<crate::ui::theme::Theme>());
        let focus = host.buttons[index(provider)].clone();

        if slot.busy || slot.stored || slot.profile.is_some() {
            let label = if slot.busy {
                copy(chinese, "验证中…", "Verifying…")
            } else {
                copy(chinese, "登出", "Log out")
            };
            let btn = action_pill(provider.setting_key(), label, is_dark, enabled);
            let btn = if enabled {
                btn.on_click(
                    cx.listener(move |this, _, window, cx| this.account_action(provider, window, cx)),
                )
            } else {
                btn
            };
            return Some(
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
            );
        }

        // Logged out: offer effortless 1-scan QR login right alongside forgiving Cookie paste & quick web launch.
        let qr_btn = action_pill(
            SharedString::from(format!("{}-qr", provider.setting_key())),
            copy(chinese, "扫码登录", "QR Login"),
            is_dark,
            enabled,
        )
        .when(enabled, |b| {
            b.on_click(
                cx.listener(move |this, _, window, cx| this.start_qr_login(provider, Some(window), cx)),
            )
        });

        let cookie_btn = action_pill(
            provider.setting_key(),
            copy(chinese, "Cookie 登录", "Cookie"),
            is_dark,
            enabled,
        )
        .when(enabled, |b| {
            b.on_click(
                cx.listener(move |this, _, window, cx| this.account_action(provider, window, cx)),
            )
        });

        let web_url = provider_web_url(provider);
        let web_btn = action_pill(
            SharedString::from(format!("{}-web", provider.setting_key())),
            copy(chinese, "打开网页", "Web"),
            is_dark,
            enabled,
        )
        .when(enabled, |b| {
            b.on_click(move |_, _, cx| {
                cx.open_url(web_url);
            })
        });

        Some(
            div()
                .id(format!("{}-focus", provider.setting_key()))
                .track_focus(&focus)
                .flex()
                .items_center()
                .gap(px(8.0))
                .on_key_down(
                    cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                        if enabled
                            && (event.keystroke.key.eq_ignore_ascii_case("enter")
                                || event.keystroke.key == "space")
                        {
                            cx.stop_propagation();
                            this.start_qr_login(provider, Some(window), cx);
                        }
                    }),
                )
                .child(qr_btn)
                .child(cookie_btn)
                .child(web_btn)
                .into_any_element(),
        )
    }

    fn close_qr_modal(&mut self, cx: &mut Context<Self>) {
        if let Some(host) = self.account_host.as_mut()
            && host.qr_modal.take().is_some()
        {
            host.qr_generation = host.qr_generation.wrapping_add(1);
            cx.notify();
        }
    }

    fn start_qr_login(
        &mut self,
        provider: AccountCookieProvider,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self.account_host.as_mut() else {
            return;
        };
        if host.slot(provider).busy {
            return;
        }
        host.snapshot.open = false;
        host.notice = None;
        host.qr_generation = host.qr_generation.wrapping_add(1);
        let generation = host.qr_generation;
        if let Some(window) = window {
            host.qr_focus.focus(window, cx);
        }

        let core_prov = core_provider(provider);
        let create_task = RUNTIME.spawn(async move { qr_create(core_prov).await });
        let create_abort = create_task.abort_handle();
        host.qr_modal = Some(QrModalState {
            provider,
            generation,
            phase: QrUiPhase::Loading,
            image: None,
            task: Some(create_abort),
        });
        cx.notify();

        cx.spawn(async move |owner, cx| {
            let session = match create_task.await {
                Ok(Ok(session)) => session,
                Ok(Err(err)) => {
                    let _ = owner.update(cx, |this, cx| {
                        if let Some(host) = this.account_host.as_mut()
                            && let Some(modal) = host.qr_modal.as_mut()
                            && modal.generation == generation
                        {
                            modal.phase = QrUiPhase::Failed(err);
                            modal.task = None;
                            cx.notify();
                        }
                    });
                    return;
                }
                Err(_) => return,
            };

            let qr_image = build_qr_render_image(&session.qr_url);
            let still_open = owner
                .update(cx, |this, cx| {
                    let Some(host) = this.account_host.as_mut() else {
                        return false;
                    };
                    let Some(modal) = host.qr_modal.as_mut() else {
                        return false;
                    };
                    if modal.generation != generation {
                        return false;
                    }
                    modal.image = qr_image;
                    modal.phase = if modal.image.is_some() {
                        QrUiPhase::Waiting
                    } else {
                        QrUiPhase::Failed(AccountError::Protocol)
                    };
                    cx.notify();
                    modal.image.is_some()
                })
                .unwrap_or(false);
            if !still_open {
                return;
            }

            let key = session.key;
            let mut consecutive_errors = 0u32;
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let active = owner
                    .read_with(cx, |this, _| {
                        this.account_host
                            .as_ref()
                            .and_then(|h| h.qr_modal.as_ref())
                            .is_some_and(|m| m.generation == generation)
                    })
                    .unwrap_or(false);
                if !active {
                    return;
                }

                let poll_key = key.clone();
                let poll_task = RUNTIME.spawn(async move { qr_poll(core_prov, &poll_key).await });
                let poll_abort = poll_task.abort_handle();
                let _ = owner.update(cx, |this, _| {
                    if let Some(host) = this.account_host.as_mut()
                        && let Some(modal) = host.qr_modal.as_mut()
                        && modal.generation == generation
                    {
                        modal.task = Some(poll_abort);
                    }
                });

                match poll_task.await {
                    Ok(Ok(QrPollState::Waiting)) => {
                        consecutive_errors = 0;
                        let _ = owner.update(cx, |this, cx| {
                            if let Some(host) = this.account_host.as_mut()
                                && let Some(modal) = host.qr_modal.as_mut()
                                && modal.generation == generation
                                && modal.phase != QrUiPhase::Waiting
                            {
                                modal.phase = QrUiPhase::Waiting;
                                cx.notify();
                            }
                        });
                    }
                    Ok(Ok(QrPollState::Scanned)) => {
                        consecutive_errors = 0;
                        let _ = owner.update(cx, |this, cx| {
                            if let Some(host) = this.account_host.as_mut()
                                && let Some(modal) = host.qr_modal.as_mut()
                                && modal.generation == generation
                                && modal.phase != QrUiPhase::Scanned
                            {
                                modal.phase = QrUiPhase::Scanned;
                                cx.notify();
                            }
                        });
                    }
                    Ok(Ok(QrPollState::Expired)) => {
                        let _ = owner.update(cx, |this, cx| {
                            if let Some(host) = this.account_host.as_mut()
                                && let Some(modal) = host.qr_modal.as_mut()
                                && modal.generation == generation
                            {
                                modal.phase = QrUiPhase::Expired;
                                modal.task = None;
                                cx.notify();
                            }
                        });
                        return;
                    }
                    Ok(Ok(QrPollState::Confirmed(account))) => {
                        let _ = owner.update(cx, |this, cx| {
                            let Some(host) = this.account_host.as_mut() else {
                                return;
                            };
                            if !host
                                .qr_modal
                                .as_ref()
                                .is_some_and(|m| m.generation == generation)
                            {
                                return;
                            }
                            host.qr_modal = None;
                            let saved = AccountStore::profile()
                                .save_verified(&account)
                                .map(|()| account.profile().clone());
                            let chinese = zh(this.settings.read(cx));
                            match saved {
                                Ok(profile) => {
                                    let slot = host.slot_mut(provider);
                                    slot.profile = Some(profile);
                                    slot.stored = true;
                                    slot.busy = false;
                                    cx.defer(move |cx| {
                                        crate::ui::search::online_catalog::invalidate_account_catalog(
                                            core_prov, cx,
                                        );
                                    });
                                    this.account_notice(
                                        copy(chinese, "账号已登录。", "Signed in."),
                                        cx,
                                    );
                                }
                                Err(err) => {
                                    this.account_notice(error_copy(err, chinese), cx);
                                }
                            }
                        });
                        return;
                    }
                    Ok(Err(err)) => {
                        consecutive_errors += 1;
                        if consecutive_errors >= 4 {
                            let _ = owner.update(cx, |this, cx| {
                                if let Some(host) = this.account_host.as_mut()
                                    && let Some(modal) = host.qr_modal.as_mut()
                                    && modal.generation == generation
                                {
                                    modal.phase = QrUiPhase::Failed(err);
                                    modal.task = None;
                                    cx.notify();
                                }
                            });
                            return;
                        }
                    }
                    Err(_) => return,
                }
            }
        })
        .detach();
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
            CookieSecret::from_user_paste(core_provider(provider), text)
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
        if let Some((qr_focus, provider, phase, qr_image)) = self.account_host.as_ref().and_then(|h| {
            h.qr_modal
                .as_ref()
                .map(|qr| (h.qr_focus.clone(), qr.provider, qr.phase, qr.image.clone()))
        }) {
            if let Some(active) = cx.try_global::<crate::ui::components::modal::ModalActive>() {
                active.mark(window.window_handle().window_id());
            }
            let title = match (provider, chinese) {
                (AccountCookieProvider::Netease, true) => "网易云音乐扫码登录",
                (AccountCookieProvider::Netease, false) => "NetEase Cloud Music QR Login",
                (AccountCookieProvider::Bilibili, true) => "哔哩哔哩扫码登录",
                (AccountCookieProvider::Bilibili, false) => "Bilibili QR Login",
            };
            let status_text: SharedString = match phase {
                QrUiPhase::Loading => copy(chinese, "正在获取二维码…", "Generating QR code…").into(),
                QrUiPhase::Waiting => match provider {
                    AccountCookieProvider::Netease => copy(
                        chinese,
                        "请使用网易云音乐 App 扫码登录",
                        "Scan with the NetEase Cloud Music app",
                    )
                    .into(),
                    AccountCookieProvider::Bilibili => copy(
                        chinese,
                        "请使用哔哩哔哩 App 扫码登录",
                        "Scan with the Bilibili app",
                    )
                    .into(),
                },
                QrUiPhase::Scanned => copy(
                    chinese,
                    "已扫码，请在手机上确认登录",
                    "Scanned — please confirm on your phone",
                )
                .into(),
                QrUiPhase::Expired => copy(
                    chinese,
                    "二维码已过期，请点击刷新",
                    "QR code expired — click refresh",
                )
                .into(),
                QrUiPhase::Failed(err) => error_copy(err, chinese).into(),
            };
            let primary_text = rgb(if dark { 0xf5f8fb } else { 0x18222c });
            let secondary_text = rgb(if dark { 0xbcc7d4 } else { 0x52606d });
            let card_bg = Material::Sheet.tint(if dark { 0x1d242eff } else { 0xf7f9fcff });

            let refresh_btn = action_pill(
                "account-qr-refresh",
                copy(chinese, "刷新二维码", "Refresh"),
                dark,
                !matches!(phase, QrUiPhase::Loading),
            )
            .when(!matches!(phase, QrUiPhase::Loading), |b| {
                b.on_click(
                    cx.listener(move |this, _, window, cx| this.start_qr_login(provider, Some(window), cx)),
                )
            });

            let switch_cookie_btn = action_pill(
                "account-qr-switch-cookie",
                copy(chinese, "改用 Cookie 登录", "Use Cookie"),
                dark,
                true,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.close_qr_modal(cx);
                this.account_action(provider, window, cx);
            }));

            let close_btn = action_pill(
                "account-qr-close",
                copy(chinese, "关闭", "Close"),
                dark,
                true,
            )
            .on_click(cx.listener(|this, _, _, cx| this.close_qr_modal(cx)));

            let vw = f32::from(window.viewport_size().width);
            let vh = f32::from(window.viewport_size().height);
            result.push(
                anchored()
                    .position(point(px(0.0), px(0.0)))
                    .child(deferred(
                        div()
                            .id("account-qr-backdrop")
                            .track_focus(&qr_focus)
                            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| {
                                if ev.keystroke.key.eq_ignore_ascii_case("escape") {
                                    cx.stop_propagation();
                                    this.close_qr_modal(cx);
                                }
                            }))
                            .on_action(cx.listener(
                                |this, _: &crate::ui::components::modal::CloseModal, _, cx| {
                                    cx.stop_propagation();
                                    this.close_qr_modal(cx);
                                },
                            ))
                            .w(px(vw))
                            .h(px(vh))
                            .occlude()
                            .bg(rgba(if dark { 0x060a1088 } else { 0x10182048 }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| this.close_qr_modal(cx)),
                            )
                            .child(
                                div()
                                    .id("account-qr-card")
                                    .w(px(360.0))
                                    .rounded(px(24.0))
                                    .backdrop_filter(Material::Sheet.filters())
                                    .bg(card_bg)
                                    .border_1()
                                    .border_color(glass::rim_border(dark))
                                    .shadow(vec![glass::contact_shadow(dark)])
                                    .p(px(24.0))
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap(px(16.0))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .child(
                                        div()
                                            .text_size(px(17.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(primary_text)
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .id("account-qr-box")
                                            .relative()
                                            .size(px(212.0))
                                            .rounded(px(18.0))
                                            .bg(rgb(0xffffff))
                                            .border_1()
                                            .border_color(rgba(0x00000018))
                                            .shadow_sm()
                                            .p(px(10.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .overflow_hidden()
                                            .when_some(qr_image, |box_el, frame| {
                                                box_el.child(
                                                    img(frame)
                                                        .size_full()
                                                        .object_fit(ObjectFit::Contain),
                                                )
                                            })
                                            .when(
                                                matches!(
                                                    phase,
                                                    QrUiPhase::Loading
                                                        | QrUiPhase::Expired
                                                        | QrUiPhase::Failed(_)
                                                ),
                                                |box_el| {
                                                    let can_retry =
                                                        !matches!(phase, QrUiPhase::Loading);
                                                    box_el.child(
                                                        div()
                                                            .id("account-qr-overlay")
                                                            .absolute()
                                                            .inset_0()
                                                            .bg(rgba(0xffffffe2))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .when(can_retry, |d| {
                                                                d.cursor_pointer().on_click(
                                                                    cx.listener(move |this, _, window, cx| {
                                                                        this.start_qr_login(
                                                                            provider,
                                                                            Some(window),
                                                                            cx,
                                                                        );
                                                                    }),
                                                                )
                                                            })
                                                            .child(
                                                                div()
                                                                    .px(px(14.0))
                                                                    .py(px(7.0))
                                                                    .rounded_full()
                                                                    .bg(rgb(0x1f2732))
                                                                    .text_size(px(12.0))
                                                                    .font_weight(FontWeight::MEDIUM)
                                                                    .text_color(rgb(0xffffff))
                                                                    .child(if can_retry {
                                                                        copy(
                                                                            chinese,
                                                                            "点击刷新",
                                                                            "Refresh",
                                                                        )
                                                                    } else {
                                                                        copy(
                                                                            chinese,
                                                                            "加载中…",
                                                                            "Loading…",
                                                                        )
                                                                    }),
                                                            ),
                                                    )
                                                },
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .text_center()
                                            .text_color(secondary_text)
                                            .child(status_text),
                                    )
                                    .child(
                                        div()
                                            .pt(px(4.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .gap(px(8.0))
                                            .child(refresh_btn)
                                            .child(switch_cookie_btn)
                                            .child(close_btn),
                                    ),
                            ),
                    ))
                    .into_any_element(),
            );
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
