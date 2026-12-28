mod about;
pub mod corrupt_settings_dialog;
mod debounced_save;
mod duplicate_analysis;
mod equalizer;
mod interface;
#[cfg(feature = "kugou")]
mod kugou;
mod library;
mod launch_at_login;
mod listenfree_shell;
mod listenfree_shell_layout;
#[cfg(feature = "kugou")]
mod online_common;
mod original_rows;
mod original_licenses;
mod original_settings;
mod original_slider;
mod original_toggle;
mod original_motion_panel;
mod original_color_picker;
mod original_transfer_dialog;
mod transfer_backend;
mod playback;
mod source_review;
pub(crate) mod shortcut_capture;
pub(crate) mod shortcut_host;
pub(crate) mod sources;
pub(crate) mod source_update_dialog;
mod listenfree_source_manager;
#[allow(dead_code, unused_imports)] // Shared controlled modal; secure host enables inputs only on Windows.
mod listenfree_account_cookie;
mod stats;

use std::collections::HashMap;

use cntp_i18n::tr;
use gpui::{
    Action, App, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations,
    WindowHandle, WindowKind, WindowOptions, div, linear_color_stop, linear_gradient, point,
    prelude::FluentBuilder, px, rgb, rgba,
};

use crate::ui::{
    components::{
        button::{ButtonIntent, ButtonStyle, button},
        icons::{SEARCH, icon},
        input::TextInput,
        label::{Label, label as base_label},
        scrollbar::{ScrollableHandle, floating_scrollbar},
        window_chrome::window_chrome,
        window_header::header,
    },
    settings::{
        about::AboutSettings,
        equalizer::EqualizerSettings,
        interface::{InterfaceGroup, InterfaceSettings},
        library::LibrarySettings,
        listenfree_shell as shell,
        listenfree_shell_layout::{
            self as shell_layout, EMPTY_FRAME_INDEX, SettingsCategory, SettingsShellPalette,
        },
        playback::PlaybackSettings,
        sources::SourceSettings,
        stats::StatsSettings,
    },
    theme::Theme,
};
use meliora_settings::{Settings, SettingsGlobal, save_settings};

#[cfg(feature = "kugou")]
use crate::ui::settings::kugou::KugouSettings;

pub fn open_settings_window(cx: &mut App) {
    open_or_focus_settings_window(cx, None);
}

fn find_settings_window(cx: &App) -> Option<WindowHandle<SettingsWindow>> {
    cx.windows()
        .into_iter()
        .find_map(|window| window.downcast::<SettingsWindow>())
}

#[cfg(windows)]
pub(crate) fn is_settings_window(handle: gpui::AnyWindowHandle) -> bool {
    handle.downcast::<SettingsWindow>().is_some()
}
#[cfg(windows)]
pub(crate) fn capture_registered_hotkey(key: shortcut_capture::CanonicalShortcut,cx:&mut App)->bool{
    let Some(handle)=find_settings_window(cx) else{return false};
    handle.update(cx,|this,window,cx|{
        if !window.is_window_active(){return false}
        if let Some(SettingsSection::Shortcuts(view))=&this.active {
            view.update(cx,|view,cx|view.handle_registered_key(key,window,cx))
        }else{false}
    }).unwrap_or(false)
}

pub fn open_settings_window_with_section(cx: &mut App, section: SettingsSectionKind) {
    open_or_focus_settings_window(cx, Some(section));
}

fn open_or_focus_settings_window(cx: &mut App, section: Option<SettingsSectionKind>) {
    if let Some(window) = find_settings_window(cx) {
        cx.activate(true);
        cx.defer(move |cx| {
            let _ = window.update(cx, |settings, window, cx| {
                if let Some(section) = section {
                    settings.switch_section(section, cx);
                }
                window.activate_window();
            });
        });
        return;
    }

    let section = section.unwrap_or(SettingsSectionKind::Interface);
    let bounds = WindowBounds::Windowed(gpui::Bounds::centered(
        None,
        gpui::size(px(900.0), px(600.0)),
        cx,
    ));

    let handle = cx
        .open_window(
            WindowOptions {
                window_bounds: Some(bounds),
                window_background: WindowBackgroundAppearance::Opaque,
                window_decorations: Some(WindowDecorations::Client),
                window_min_size: Some(gpui::size(px(640.0), px(420.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some(SharedString::from(tr!("SETTINGS", "Settings"))),
                    appears_transparent: true,
                    traffic_light_position: Some(gpui::Point {
                        x: px(12.0),
                        y: px(11.0),
                    }),
                }),
                kind: WindowKind::Normal,
                ..Default::default()
            },
            move |window, cx| {
                window.set_window_title(tr!("SETTINGS").to_string().as_str());
                SettingsWindow::new(section, cx)
            },
        )
        // 失败不向调用方上抛（全局动作 / 侧栏 / 托盘「设置…」都没有失败通道），
        // 但至少留一行错误日志——口径同 desktop-lyrics 悬浮窗的开窗失败。
        .map_err(|error| tracing::error!(?error, "settings: failed to open window"))
        .ok();
    // 登记 `[frame]` 探针的按窗口归因标签。均衡器与统计页都在这扇窗里，而它此前只能以
    // `win-<id>` 出现（2026-10-17 真机实测：该窗 frames 186-214/30s、draw_p50 5235µs、
    // p99 24.8ms，比主窗的 2.5-3.2ms 贵近一倍），帧成本无法与主窗分开判读。
    // 同标签重开会覆盖，与 desktop-lyrics 同一套约定。
    if let Some(handle) = handle {
        crate::register_frame_window_label(handle.into(), "settings");
    }
}

pub(super) fn close_orphaned_settings_windows(cx: &mut App) {
    if super::app::has_main_window(cx) {
        return;
    }

    let settings_windows = cx
        .windows()
        .into_iter()
        .filter_map(|window| window.downcast::<SettingsWindow>())
        .collect::<Vec<_>>();

    for licenses in cx.windows().into_iter().filter_map(|window| window.downcast::<original_licenses::LicenseWindow>()).collect::<Vec<_>>() {
        cx.update_window(*licenses, |_, window, _| window.remove_window()).ok();
    }

    for settings_window in settings_windows {
        cx.update_window(*settings_window, |_, window, _| {
            window.remove_window();
        })
        .ok();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsSectionKind {
    Interface,
    Library,
    Playback,
    Equalizer,
    Stats,
    Sources,
    #[cfg(feature = "kugou")]
    Kugou,
    About,
}

impl From<SettingsSectionKind> for SettingsCategory {
    fn from(section: SettingsSectionKind) -> Self {
        match section {
            SettingsSectionKind::Interface => Self::General,
            SettingsSectionKind::Library => Self::Library,
            SettingsSectionKind::Playback => Self::Playback,
            SettingsSectionKind::Equalizer => Self::Equalizer,
            SettingsSectionKind::Stats => Self::Stats,
            SettingsSectionKind::Sources => Self::Sources,
            #[cfg(feature = "kugou")]
            SettingsSectionKind::Kugou => Self::Kugou,
            SettingsSectionKind::About => Self::About,
        }
    }
}

#[derive(Clone, PartialEq)]
enum SettingsSection {
    Shortcuts(Entity<shortcut_capture::ShortcutSettingsSection>),
    Original(Entity<original_settings::OriginalSettings>),
    Interface(Entity<InterfaceSettings>),
    Library(Entity<LibrarySettings>),
    Playback(Entity<PlaybackSettings>),
    Equalizer(Entity<EqualizerSettings>),
    Stats(Entity<StatsSettings>),
    Sources(Entity<SourceSettings>),
    #[cfg(feature = "kugou")]
    Kugou(Entity<KugouSettings>),
    About(Entity<AboutSettings>),
    Unavailable(SettingsCategory),
}

/// 当前激活的设置分区序号：`[frame] periodic win=settings` 行 `section=`
/// 字段的数据源。设置窗一次只渲染一个分区，窗口级 draw 成本落在哪个分区
/// 上靠这个字段归因（2026-11-11 分页帧归因探针）。多窗并存时以后开/后切
/// 者为准；窗关闭后值保持，但该窗不再产帧、不会被读到。
static SETTINGS_ACTIVE_SECTION_INDEX: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(0);

/// 供 main.rs 的 `[frame]` 探针读取：当前激活分区的稳定 id（沿用既有
/// interface / library / playback / equalizer / stats / kugou / about / sources，
/// 并覆盖新增 QML 分类 appearance / downloads / accounts / shortcuts / backup / other / empty）。
// 唯一调用点在 main.rs log_frame_aggregate 的 `win == "settings"` 分支里，而该
// 函数整体 cfg(not(test))——测试构建报的死代码是 test 趟伪影，release 趟支撑
// `[frame] periodic win=settings section=` 分页帧归因，不能删。
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn settings_active_section_label() -> &'static str {
    let index = SETTINGS_ACTIVE_SECTION_INDEX.load(std::sync::atomic::Ordering::Relaxed);
    shell_layout::frame_label_for_index(index)
}

impl SettingsSection {
    fn new(category: SettingsCategory, cx: &mut App) -> Self {
        if category == SettingsCategory::Shortcuts {
            return Self::Shortcuts(shortcut_host::new_section(cx));
        }
        if category.is_qml_primary() {
            return Self::Original(original_settings::OriginalSettings::new(category, cx));
        }
        match category {
            SettingsCategory::General => Self::Interface(InterfaceSettings::new_with_group(
                InterfaceGroup::General,
                cx,
            )),
            SettingsCategory::Appearance => Self::Interface(InterfaceSettings::new_with_group(
                InterfaceGroup::Appearance,
                cx,
            )),
            SettingsCategory::Other => {
                Self::Interface(InterfaceSettings::new_with_group(InterfaceGroup::Other, cx))
            }
            SettingsCategory::Library => Self::Library(LibrarySettings::new(cx)),
            SettingsCategory::Playback => Self::Playback(PlaybackSettings::new(cx)),
            SettingsCategory::Equalizer => Self::Equalizer(EqualizerSettings::new(cx)),
            SettingsCategory::Stats => Self::Stats(StatsSettings::new(cx)),
            SettingsCategory::Sources => Self::Sources(SourceSettings::new(cx)),
            #[cfg(feature = "kugou")]
            SettingsCategory::Kugou => Self::Kugou(KugouSettings::new(cx)),
            #[cfg(not(feature = "kugou"))]
            SettingsCategory::Kugou => Self::Unavailable(SettingsCategory::Kugou),
            SettingsCategory::About => Self::About(AboutSettings::new(cx)),
            SettingsCategory::Downloads
            | SettingsCategory::Accounts
            | SettingsCategory::Shortcuts
            | SettingsCategory::Backup => Self::Unavailable(category),
        }
    }

    fn set_original_filter(&self, filter: String, cx: &mut App) {
        if let Self::Shortcuts(view) = self {
            view.update(cx, |view,cx| view.set_filter_text(filter.clone(), cx));
        }
        if let Self::Original(view) = self {
            view.update(cx, |view, cx| view.set_filter(filter, cx));
        }
    }
    fn element(&self, palette: SettingsShellPalette) -> gpui::AnyElement {
        match self {
            Self::Original(view) => view.clone().into_any_element(),
            Self::Shortcuts(view) => view.clone().into_any_element(),
            Self::Interface(interface) => {
                shell::render_group_card(palette, interface.clone().into_any_element())
            }
            Self::Library(library) => {
                shell::render_group_card(palette, library.clone().into_any_element())
            }
            Self::Playback(playback) => {
                shell::render_group_card(palette, playback.clone().into_any_element())
            }
            Self::Equalizer(equalizer) => equalizer.clone().into_any_element(),
            // StatsSettings already renders its own inner cards and needs full
            // body width so the 53-week heatmap stays as wide as possible.
            Self::Stats(stats) => stats.clone().into_any_element(),
            Self::Sources(sources) => {
                shell::render_group_card(palette, sources.clone().into_any_element())
            }
            #[cfg(feature = "kugou")]
            Self::Kugou(kugou) => {
                shell::render_group_card(palette, kugou.clone().into_any_element())
            }
            Self::About(about) => {
                shell::render_group_card(palette, about.clone().into_any_element())
            }
            Self::Unavailable(category) => shell::render_unavailable_card(*category, palette),
        }
    }
}

fn store_active_frame_index(category: Option<SettingsCategory>) {
    let index = category.map_or(EMPTY_FRAME_INDEX, SettingsCategory::frame_index);
    SETTINGS_ACTIVE_SECTION_INDEX.store(index, std::sync::atomic::Ordering::Relaxed);
}

struct SettingsWindow {
    active_category: Option<SettingsCategory>,
    active: Option<SettingsSection>,
    /// 已创建过的真实分区实体（键 = [`SettingsCategory`]）。切走的分区不再
    /// 随渲染销毁：扫码轮询、未提交输入、防抖保存及统计页 30s 刷新循环必须
    /// 跨切换存活；基本/外观/其他各有独立 `InterfaceSettings` 实体以免冲突。
    /// 均衡器与不可用占位页不入缓存，见 [`SettingsCategory::cacheable`]。
    cache: HashMap<SettingsCategory, SettingsSection>,
    /// Live filter state matching `SettingsPage.qml` `filterText`.
    filter_text: String,
    filter_input: Entity<TextInput>,
    sidebar_scroll_handle: ScrollHandle,
    scroll_handle: ScrollHandle,
    focus_handle: FocusHandle,
    pending_sidebar_reveal: Option<SettingsCategory>,
    sidebar_reveal_attempts: u8,
    first_render: bool,
    title_locale: Option<String>,
    redraw: bool,
}

impl SettingsWindow {
    fn new(initial_section: SettingsSectionKind, cx: &mut App) -> gpui::Entity<Self> {
        let initial_category = SettingsCategory::from(initial_section);
        let focus_handle = cx.focus_handle();
        let active = SettingsSection::new(initial_category, cx);
        let mut cache = HashMap::new();
        if initial_category.cacheable() {
            cache.insert(initial_category, active.clone());
        }
        store_active_frame_index(Some(initial_category));
        cx.new(|cx| {
            let filter_focus = cx.focus_handle();
            let zh = cx
                .global::<SettingsGlobal>()
                .model
                .read(cx)
                .interface
                .language
                .starts_with("zh");
            let placeholder: SharedString = if zh { "搜索设置" } else { "Search settings" }.into();
            let filter_input = TextInput::new(cx, filter_focus, None, Some(placeholder), None);
            cx.subscribe(&filter_input, |this: &mut Self, _, text: &SharedString, cx| {
                this.set_filter_text(text.to_string(), cx);
            })
            .detach();
            Self {
                active_category: Some(initial_category),
                active: Some(active),
                cache,
                filter_text: String::new(),
                filter_input,
                sidebar_scroll_handle: ScrollHandle::new(),
                scroll_handle: ScrollHandle::new(),
                focus_handle,
                pending_sidebar_reveal: Some(initial_category),
                sidebar_reveal_attempts: 0,
                first_render: true,
                title_locale: None,
                redraw: false,
            }
        })
    }

    /// 取分区实体：缓存命中直接复用，未命中才创建并入缓存。
    fn cached_section(
        &mut self,
        category: SettingsCategory,
        cx: &mut Context<Self>,
    ) -> SettingsSection {
        if !category.cacheable() {
            let section=SettingsSection::new(category,cx);
            if let SettingsSection::Shortcuts(view)=&section {
                view.update(cx,|view,_|view.set_scroll_handle(self.scroll_handle.clone()));
            }
            return section;
        }
        self.cache
            .entry(category)
            .or_insert_with(|| SettingsSection::new(category, cx))
            .clone()
    }

    fn reset_content_scroll(&self) {
        self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
        self.scroll_handle.scroll_to_top_of_item(0);
    }

    fn switch_section(&mut self, section: SettingsSectionKind, cx: &mut Context<Self>) {
        self.switch_category(SettingsCategory::from(section), cx);
    }

    fn switch_category(&mut self, category: SettingsCategory, cx: &mut Context<Self>) {
        if self.active_category == Some(category) {
            return;
        }

        let from = self
            .active_category
            .map_or("empty", SettingsCategory::stable_id);
        self.active_category = Some(category);
        self.active = Some(self.cached_section(category, cx));
        if let Some(active) = &self.active {
            active.set_original_filter(self.filter_text.clone(), cx);
        }
        store_active_frame_index(Some(category));
        // 分页帧归因的关联锚点：30s 聚合窗若跨了切换，靠这行把每段 draw
        // 成本对回当时的分区。
        tracing::info!(from, to = category.stable_id(), "settings section switch");
        self.reset_content_scroll();
        self.pending_sidebar_reveal = Some(category);
        self.sidebar_reveal_attempts = 0;
        cx.notify();

        // 强制重绘，确保滚动条与内边距被正确更新。
        self.redraw = true;
    }

    /// Applies `SettingsPage.qml` `matchingCategories` + `selectMatchingCategory`
    /// semantics and resets content scroll whenever the active category changes.
    pub(super) fn set_filter_text(
        &mut self,
        filter_text: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        let next_filter = filter_text.into();
        if self.filter_text == next_filter {
            return;
        }
        self.filter_text = next_filter;
        let entries = shell::category_search_entries(cfg!(feature = "kugou"));
        let matching = shell_layout::matching_categories(&self.filter_text, &entries);
        let next_category =
            shell_layout::resolve_selected_category(self.active_category, &matching);
        if next_category != self.active_category {
            self.active_category = next_category;
            self.active = next_category.map(|cat| self.cached_section(cat, cx));
            store_active_frame_index(next_category);
            self.pending_sidebar_reveal = next_category;
            self.sidebar_reveal_attempts = 0;
        }
        if let Some(active) = &self.active {
            active.set_original_filter(self.filter_text.clone(), cx);
        }
        self.reset_content_scroll();
        cx.notify();
        self.redraw = true;
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        cx.global::<crate::ui::components::modal::ModalActive>()
            .clear(window.window_handle().window_id());
        let language = &cx.global::<SettingsGlobal>().model.read(cx).interface.language;
        if self.title_locale.as_ref() != Some(language) {
            self.title_locale = Some(language.clone());
            window.set_window_title(tr!("SETTINGS").to_string().as_str());
        }
        if self.first_render {
            self.first_render = false;
            self.focus_handle.focus(window, cx);
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() && let Some(SettingsSection::Original(view)) = &this.active {
                    view.update(cx, |view,cx| view.refresh_startup_registration(cx));
                }
                if !window.is_window_active() { shortcut_host::clear_pressed(cx); }
                if !window.is_window_active() && let Some(SettingsSection::Shortcuts(view)) = &this.active {
                    view.update(cx, |view,cx| view.on_window_deactivated(window,cx));
                }
            }).detach();
        }

        if self.redraw {
            self.redraw = false;
            window.request_animation_frame();
        }

        let theme = cx.global::<Theme>();
        let palette = SettingsShellPalette::for_theme(shell::is_dark_theme(theme));
        let scroll_handle = self.scroll_handle.clone();
        let sidebar_scroll_handle = self.sidebar_scroll_handle.clone();
        let matching_owned: Vec<SettingsCategory>;
        let matching: &[SettingsCategory] = if self.filter_text.trim().is_empty() {
            SettingsCategory::visible_categories(cfg!(feature = "kugou"))
        } else {
            let entries = shell::category_search_entries(cfg!(feature = "kugou"));
            matching_owned = shell_layout::matching_categories(&self.filter_text, &entries);
            &matching_owned
        };
        let (primary_categories, extra_categories) = shell_layout::partition_categories(matching);

        // Reveal the active category (e.g. Equalizer/KuGou opened directly in a
        // 640×420 window) once GPUI has measured the sidebar viewport height.
        if let Some(category) = self.pending_sidebar_reveal {
            let viewport_h = f32::from(sidebar_scroll_handle.bounds().size.height);
            if viewport_h > 0.0 {
                self.pending_sidebar_reveal = None;
                self.sidebar_reveal_attempts = 0;
                let sidebar_layout = shell_layout::compute_sidebar_layout(viewport_h, matching);
                let current_scroll_y = (-f32::from(sidebar_scroll_handle.offset().y)).max(0.0);
                let target_y = sidebar_layout.scroll_to_reveal(category, current_scroll_y);
                if (target_y - current_scroll_y).abs() > 0.5 {
                    sidebar_scroll_handle.set_offset(point(px(0.0), px(-target_y)));
                    window.request_animation_frame();
                }
            } else if self.sidebar_reveal_attempts < 2 {
                self.sidebar_reveal_attempts += 1;
                window.request_animation_frame();
            } else {
                self.pending_sidebar_reveal = None;
                self.sidebar_reveal_attempts = 0;
            }
        }

        let scrollbar_always_visible = {
            let settings = cx.global::<SettingsGlobal>();
            let scroll_handle: ScrollableHandle = scroll_handle.clone().into();

            // 首次绘制时 total_content_height 返回 0。这种情况下我们永远要画出
            // 内边距，以防出现明显的抖动。
            settings.model.read(cx).interface.always_show_scrollbars
                && (scroll_handle.total_content_height() <= 0.0
                    || scroll_handle.should_draw_vertical_scrollbar())
        };

        let fills_height = self
            .active_category
            .is_some_and(SettingsCategory::fills_height);

        let body = if fills_height {
            let content = self
                .active
                .as_ref()
                .map(|section| section.element(palette))
                .unwrap_or_else(|| div().into_any_element());
            // Equalizer keeps its own compact header and needs full pane height
            // (graph min_h 160px) even at 640×420; do not stack a second header.
            div()
                .size_full()
                .overflow_hidden()
                .child(content)
                .into_any_element()
        } else {
            let pad_right = shell_layout::BODY_PAD_X
                + if scrollbar_always_visible {
                    shell_layout::SCROLLBAR_ALWAYS_VISIBLE_GUTTER
                } else {
                    0.0
                };
            let mut body_column = div()
                .w_full()
                .pl(px(shell_layout::BODY_PAD_X))
                .pr(px(pad_right))
                .pt(px(shell_layout::BODY_PAD_TOP))
                .pb(px(shell_layout::BODY_BOTTOM_PAD))
                .flex()
                .flex_col()
                .gap(px(shell_layout::BODY_SPACING));

            match (self.active_category, self.active.as_ref()) {
                (Some(category), Some(section)) => {
                    body_column = body_column
                        .child(shell::render_page_header(
                            shell::category_label(category),
                            shell::category_description(category),
                            palette,
                        ))
                        .child(section.element(palette));
                }
                _ => {
                    body_column = body_column.child(shell::render_empty_search_header(palette));
                }
            }

            div()
                .id("settings-content-scroll")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&scroll_handle)
                .overflow_x_hidden()
                .child(body_column)
                .into_any_element()
        };

        let search_bg = rgba(if palette.is_dark { 0x35414b_cc } else { 0xffffff_d8 });
        let search_border = rgba(if palette.is_dark { 0x59656e_aa } else { 0xd5d9dd_ff });
        let mut sidebar_items = div()
            .w_full()
            .px(px(shell_layout::CATEGORY_PANE_PAD_X))
            .pt(px(shell_layout::CATEGORY_PANE_PAD_TOP))
            .pb(px(shell_layout::CATEGORY_PANE_PAD_BOTTOM))
            .flex()
            .flex_col()
            .gap(px(shell_layout::CATEGORY_ITEM_SPACING))
            .child(shell::render_sidebar_title(palette))
            .child(
                div()
                    .w_full()
                    .h(px(30.0))
                    .mb(px(6.0))
                    .px(px(8.0))
                    .rounded(px(9.0))
                    .bg(search_bg)
                    .border_1()
                    .border_color(search_border)
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .flex_shrink_0()
                    .child(
                        icon(SEARCH)
                            .size(px(13.0))
                            .flex_shrink_0()
                            .text_color(rgb(palette.canvas_secondary_rgb)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(12.0))
                            .text_color(rgb(palette.canvas_text_rgb))
                            .child(self.filter_input.clone()),
                    ),
            );

        for category in &primary_categories {
            let cat = *category;
            let selected = self.active_category == Some(cat);
            let weak_self = cx.weak_entity();
            sidebar_items = sidebar_items.child(shell::render_category_item(
                cat,
                selected,
                palette,
                window,
                cx,
                move |cx| {
                    if let Some(this) = weak_self.upgrade() {
                        this.update(cx, |this, cx| this.switch_category(cat, cx));
                    }
                },
            ));
        }

        if !primary_categories.is_empty() && !extra_categories.is_empty() {
            sidebar_items = sidebar_items.child(shell::render_extra_divider(palette));
        }

        for category in &extra_categories {
            let cat = *category;
            let selected = self.active_category == Some(cat);
            let weak_self = cx.weak_entity();
            sidebar_items = sidebar_items.child(shell::render_category_item(
                cat,
                selected,
                palette,
                window,
                cx,
                move |cx| {
                    if let Some(this) = weak_self.upgrade() {
                        this.update(cx, |this, cx| this.switch_category(cat, cx));
                    }
                },
            ));
        }

        sidebar_items = sidebar_items
            .child(
                div()
                    .h(px(shell_layout::CATEGORY_RETURN_SPACER_HEIGHT))
                    .flex_shrink_0(),
            )
            .child(shell::render_return_button(palette));

        let category_pane = div()
            .relative()
            .w(px(shell_layout::CATEGORY_PANE_WIDTH))
            .h_full()
            .flex_shrink_0()
            .overflow_hidden()
            .bg(linear_gradient(
                180.0,
                linear_color_stop(rgb(palette.sidebar_start_rgb), 0.0),
                linear_color_stop(rgb(palette.sidebar_end_rgb), 1.0),
            ))
            .child(
                div()
                    .id("settings-category-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .overflow_x_hidden()
                    .track_scroll(&sidebar_scroll_handle)
                    .child(sidebar_items),
            )
            .child(
                floating_scrollbar("settings-sidebar-scrollbar", sidebar_scroll_handle)
                    .right(px(2.0)),
            );

        window_chrome(
            div()
                .id("settings-window")
                .track_focus(&self.focus_handle)
                .role(gpui::Role::Region)
                .key_context("SettingsWindow")
                .capture_key_up(shortcut_host::release)
                .size_full()
                .flex()
                .flex_col()
                .child(header())
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_shrink(1.0)
                        .flex_grow(1.0)
                        .min_h(px(0.0))
                        .bg(rgb(palette.surface_rgb))
                        .child(category_pane)
                        .child(
                            div()
                                .relative()
                                .flex()
                                .flex_grow(1.0)
                                .flex_shrink(1.0)
                                .min_w(px(0.0))
                                .min_h(px(0.0))
                                .overflow_hidden()
                                .child(body)
                                .when(!fills_height, |this| {
                                    this.child(
                                        floating_scrollbar("settings-scrollbar", scroll_handle)
                                            .right(px(4.0)),
                                    )
                                }),
                        ),
                ),
        )
    }
}

/// 播放与酷狗设置页共用：改动 `settings.playback`、持久化并重绘。
pub(crate) fn update_playback_settings(
    settings: &Entity<Settings>,
    cx: &mut App,
    update: impl FnOnce(&mut meliora_settings::playback::PlaybackSettings),
) {
    settings.update(cx, move |settings, cx| {
        update(&mut settings.playback);
        save_settings(cx, settings);
        cx.notify();
    });
}

// At 640px the 223px category rail and exact QML margins leave roughly
// 320px for a card. A fixed 250px selector beside text made descriptions
// unreadable; stack only settings rows below 760px, not global labels.
fn label(id: impl Into<gpui::ElementId>, text: impl Into<SharedString>) -> Label {
    base_label(id, text).stack_below(760.0)
}

/// 设置页共用的一行动作：标题 + 副文本，加一个整宽的次级按钮，点击时分发 `action`
/// （延迟执行，好让它跑在点击处理之外）。泛型过视图类型，因此 about 与 library
/// 两页共用同一份——此前 about 页私有一份，library 页又手写了三遍同形展开。
pub(crate) fn action_row<V: 'static, A: Action + Clone>(
    cx: &Context<V>,
    label_id: &'static str,
    title: impl Into<SharedString>,
    subtext: impl Into<SharedString>,
    button_id: &'static str,
    button_label: impl Into<SharedString>,
    action: A,
) -> Label {
    label(label_id, title).subtext(subtext).w_full().child(
        button()
            .style(ButtonStyle::Regular)
            .intent(ButtonIntent::Secondary)
            .child(Into::<SharedString>::into(button_label))
            .id(button_id)
            .on_click(cx.listener(move |_, _, _, cx| {
                let action = action.clone();
                cx.defer(move |cx| cx.dispatch_action(&action));
            })),
    )
}
