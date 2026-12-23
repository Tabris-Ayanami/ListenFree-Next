//! GPUI rendering helpers for the ListenFree-style `SettingsWindow` shell.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml` (`categoryPane`, `scroll`,
//!   `body`, `UnavailableCard`, return pill)
//! - `music_player_desktop/components/SettingsGroup.qml` (rounded group card)
//! - `music_player_desktop/components/AppTheme.qml` (static surface tokens)
//!
//! Explicit boundaries & honest differences:
//! - **Static surface (NOT final Liquid Glass)**: live blurred artwork backdrop
//!   and glass refraction belong to Dot's shared interface. This shell paints
//!   the exact `AppTheme.qml` / `SettingsPage.qml` surface palette without
//!   fabricating fake glass or blur.
//! - **Typography delta**: GPUI CE `Div` does not expose `.letter_spacing(...)`,
//!   so QML's `font.letterSpacing: -0.4` on the 28px page title is omitted.
//! - **No fake settings**: `Downloads`, `Accounts`, `Shortcuts`, and `Backup`
//!   render honest `UnavailableCard` notices until backend support lands.
//! - **Scrollable `categoryPane`**: unlike QML's fixed `Column`, the 223px
//!   sidebar scrolls vertically when window height cannot fit every category
//!   and the return pill (for example `640×420` and `900×600`).
//! - **Reused translation key**: `About` reuses existing `ABOUT_SECTION`
//!   ("关于与帮助") instead of introducing a duplicate key for QML's "关于".

use std::time::Instant;

use cntp_i18n::tr;
use gpui::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, rgb, rgba,
};

use crate::ui::{
    components::icons::{LISTENFREE_CHEVRON_LEFT, icon},
    theme::Theme,
    util::reduced_motion_enabled,
};

use super::listenfree_shell_layout::{
    self as layout, CategoryColorMotion, CategorySearchEntry, SettingsCategory,
    SettingsShellPalette,
};

/// Luminance heuristic matching `playlist_view/listenfree_header.rs`.
pub(super) fn is_dark_theme(theme: &Theme) -> bool {
    let bg = theme.background_primary;
    0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
}

pub(super) fn category_label(category: SettingsCategory) -> SharedString {
    match category {
        SettingsCategory::General => tr!("LF_SETTINGS_CAT_GENERAL", "General").into(),
        SettingsCategory::Library => tr!("LIBRARY", "Library").into(),
        SettingsCategory::Playback => tr!("PLAYBACK", "Playback").into(),
        SettingsCategory::Appearance => tr!("LF_SETTINGS_CAT_APPEARANCE", "Appearance").into(),
        SettingsCategory::Downloads => tr!("LF_SETTINGS_CAT_DOWNLOADS", "Downloads").into(),
        SettingsCategory::Sources => tr!("LF_SOURCE_SECTION", "Sources").into(),
        SettingsCategory::Accounts => tr!("LF_SETTINGS_CAT_ACCOUNTS", "Accounts").into(),
        SettingsCategory::Shortcuts => tr!("LF_SETTINGS_CAT_SHORTCUTS", "Shortcuts").into(),
        SettingsCategory::Backup => tr!("LF_SETTINGS_CAT_BACKUP", "Backup & Restore").into(),
        SettingsCategory::Other => tr!("LF_SETTINGS_CAT_OTHER", "Other").into(),
        SettingsCategory::About => tr!("ABOUT_SECTION", "About and Help").into(),
        SettingsCategory::Equalizer => tr!("EQUALIZER", "Equalizer").into(),
        SettingsCategory::Stats => tr!("STATS_SECTION", "Listening Stats").into(),
        SettingsCategory::Kugou => tr!("KUGOU_SECTION", "KuGou Music").into(),
    }
}

pub(super) fn category_description(category: SettingsCategory) -> SharedString {
    match category {
        SettingsCategory::General => tr!(
            "LF_SETTINGS_DESC_GENERAL",
            "Language, startup view, and UI motion."
        )
        .into(),
        SettingsCategory::Library => tr!(
            "LF_SETTINGS_DESC_LIBRARY",
            "Manage local music folders, library scanning, and playlists."
        )
        .into(),
        SettingsCategory::Playback => tr!(
            "LF_SETTINGS_DESC_PLAYBACK",
            "Configure queue behavior, audio output, and track transitions."
        )
        .into(),
        SettingsCategory::Appearance => tr!(
            "LF_SETTINGS_DESC_APPEARANCE",
            "Adjust theme, library layout, grid sizing, and scrollbars."
        )
        .into(),
        SettingsCategory::Downloads => tr!(
            "LF_SETTINGS_DESC_DOWNLOADS",
            "Manage downloads, concurrency, and lyric files."
        )
        .into(),
        SettingsCategory::Sources => tr!(
            "LF_SETTINGS_DESC_SOURCES",
            "Import and review local LX source scripts."
        )
        .into(),
        SettingsCategory::Accounts => tr!(
            "LF_SETTINGS_DESC_ACCOUNTS",
            "Manage NetEase Cloud Music and Bilibili account sign-in."
        )
        .into(),
        SettingsCategory::Shortcuts => tr!(
            "LF_SETTINGS_DESC_SHORTCUTS",
            "Manage in-app and global keyboard shortcuts."
        )
        .into(),
        SettingsCategory::Backup => tr!(
            "LF_SETTINGS_DESC_BACKUP",
            "Export, import, or reset public settings."
        )
        .into(),
        SettingsCategory::Other => tr!(
            "LF_SETTINGS_DESC_OTHER",
            "Manage window tray behavior, list state, and command palette."
        )
        .into(),
        SettingsCategory::About => tr!(
            "LF_SETTINGS_DESC_ABOUT",
            "View version, diagnostics, logs, and open-source licenses."
        )
        .into(),
        SettingsCategory::Equalizer => tr!(
            "LF_SETTINGS_DESC_EQUALIZER",
            "Parametric equalizer and live output spectrum."
        )
        .into(),
        SettingsCategory::Stats => tr!(
            "LF_SETTINGS_DESC_STATS",
            "Review local listening activity, heatmap, and rankings."
        )
        .into(),
        SettingsCategory::Kugou => tr!(
            "LF_SETTINGS_DESC_KUGOU",
            "Configure KuGou Music sign-in and online playback options."
        )
        .into(),
    }
}

/// Builds searchable entries for `filter_text` linkage (reserved for #36).
pub(super) fn category_search_entries(include_kugou: bool) -> Vec<CategorySearchEntry> {
    SettingsCategory::visible_categories(include_kugou)
        .iter()
        .map(|&category| {
            let label = category_label(category);
            let desc = category_description(category);
            let extra = match category {
                SettingsCategory::General => "general basic language startup motion",
                SettingsCategory::Library => "library folder scan rescan playlist shuffle",
                SettingsCategory::Playback => "playback queue repeat replaygain idle audio",
                SettingsCategory::Appearance => {
                    "appearance theme full width two column grid scrollbar"
                }
                SettingsCategory::Downloads => "download offline lyrics concurrency",
                SettingsCategory::Sources => "source lx script sha256 origin",
                SettingsCategory::Accounts => "account login cookie netease bilibili",
                SettingsCategory::Shortcuts => "shortcut hotkey keybind global",
                SettingsCategory::Backup => "backup restore export import reset",
                SettingsCategory::Other => "other tray minimize scroll position command palette",
                SettingsCategory::About => "about help version license log diagnostics update",
                SettingsCategory::Equalizer => "equalizer eq spectrum band audio effect",
                SettingsCategory::Stats => "stats listening history heatmap ranking",
                SettingsCategory::Kugou => "kugou online account qr",
            };
            CategorySearchEntry::new(category, format!("{label} {desc} {extra}"))
        })
        .collect()
}

pub(super) fn unavailable_card_copy(category: SettingsCategory) -> (SharedString, SharedString) {
    match category {
        SettingsCategory::Downloads => (
            tr!(
                "LF_SETTINGS_UNAVAILABLE_DOWNLOADS_TITLE",
                "Downloads Not Yet Wired"
            )
            .into(),
            tr!(
                "LF_SETTINGS_UNAVAILABLE_DOWNLOADS_DESC",
                "Online track download scheduling and lyric file export are not connected in this build yet."
            )
            .into(),
        ),
        SettingsCategory::Accounts => (
            tr!(
                "LF_SETTINGS_UNAVAILABLE_ACCOUNTS_TITLE",
                "Accounts Not Yet Wired"
            )
            .into(),
            tr!(
                "LF_SETTINGS_UNAVAILABLE_ACCOUNTS_DESC",
                "NetEase Cloud Music and Bilibili Cookie sign-in are not available in this build yet. If KuGou support is enabled, use the KuGou section below."
            )
            .into(),
        ),
        SettingsCategory::Shortcuts => (
            tr!(
                "LF_SETTINGS_UNAVAILABLE_SHORTCUTS_TITLE",
                "Shortcut Editor Not Yet Wired"
            )
            .into(),
            tr!(
                "LF_SETTINGS_UNAVAILABLE_SHORTCUTS_DESC",
                "Custom shortcut capture and global hotkey editing are not connected in this build yet. Default keybindings remain active."
            )
            .into(),
        ),
        SettingsCategory::Backup => (
            tr!(
                "LF_SETTINGS_UNAVAILABLE_BACKUP_TITLE",
                "Backup & Restore Not Yet Wired"
            )
            .into(),
            tr!(
                "LF_SETTINGS_UNAVAILABLE_BACKUP_DESC",
                "Settings export, import, and selective reset are not connected in this build yet."
            )
            .into(),
        ),
        _ => (
            tr!("LF_SETTINGS_UNAVAILABLE_GENERIC_TITLE", "Not Available").into(),
            tr!(
                "LF_SETTINGS_UNAVAILABLE_GENERIC_DESC",
                "This section is not wired in this build yet."
            )
            .into(),
        ),
    }
}

struct CategoryItemState {
    hovered: bool,
    motion: CategoryColorMotion,
    origin: Instant,
}

impl CategoryItemState {
    fn new(initial_rgba: u32) -> Self {
        Self {
            hovered: false,
            motion: CategoryColorMotion::new(initial_rgba),
            origin: Instant::now(),
        }
    }

    fn now_ms(&self) -> f32 {
        self.origin.elapsed().as_secs_f32() * 1000.0
    }
}

pub(super) fn render_sidebar_title(palette: SettingsShellPalette) -> impl IntoElement {
    div()
        .w_full()
        .text_size(px(layout::CATEGORY_TITLE_FONT_SIZE))
        .line_height(px(layout::CATEGORY_TITLE_LINE_HEIGHT))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(palette.canvas_text_rgb))
        .pb(px(layout::CATEGORY_TITLE_BOTTOM_PAD))
        .when(cfg!(target_os = "windows"), |this| {
            this.font_family("Microsoft YaHei UI")
        })
        .child(tr!("SETTINGS", "Settings"))
}

pub(super) fn render_category_item(
    category: SettingsCategory,
    selected: bool,
    palette: SettingsShellPalette,
    window: &mut Window,
    cx: &mut App,
    on_select: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let initial = palette.category_bg_rgba(selected, false);
    let state = window.use_keyed_state(
        ("lf-settings-cat-motion", category.frame_index() as u64),
        cx,
        |_, _| CategoryItemState::new(initial),
    );
    let reduced = reduced_motion_enabled(cx);
    let (bg_rgba, animating) = state.update(cx, |s, _| {
        let now_ms = s.now_ms();
        let target = palette.category_bg_rgba(selected, s.hovered);
        s.motion.retarget(target, now_ms, reduced);
        let animating = s.motion.advance(now_ms, reduced);
        (s.motion.current_rgba, animating)
    });
    if animating {
        window.request_animation_frame();
    }

    let hover_state = state.clone();
    div()
        .id(category.element_id())
        .w_full()
        .h(px(layout::CATEGORY_ITEM_HEIGHT))
        .flex_shrink_0()
        .rounded(px(layout::CATEGORY_ITEM_RADIUS))
        .pl(px(layout::CATEGORY_ITEM_TEXT_LEFT))
        .pr(px(10.0))
        .flex()
        .items_center()
        .bg(rgba(bg_rgba))
        .cursor_pointer()
        .on_hover(move |hovered, _, cx| {
            let reduced = reduced_motion_enabled(cx);
            hover_state.update(cx, |s, cx| {
                if s.hovered != *hovered {
                    s.hovered = *hovered;
                    let target = palette.category_bg_rgba(selected, s.hovered);
                    s.motion.retarget(target, s.now_ms(), reduced);
                    cx.notify();
                }
            });
        })
        .on_click(move |_, _, cx| on_select(cx))
        .child(
            div()
                .w_full()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(layout::CATEGORY_ITEM_FONT_SIZE))
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(rgb(palette.canvas_text_rgb))
                .when(cfg!(target_os = "windows"), |this| {
                    this.font_family("Microsoft YaHei UI")
                })
                .child(category_label(category)),
        )
}

pub(super) fn render_extra_divider(palette: SettingsShellPalette) -> impl IntoElement {
    div()
        .w_full()
        .h(px(layout::CATEGORY_EXTRA_DIVIDER_HEIGHT))
        .flex_shrink_0()
        .mt(px(layout::CATEGORY_EXTRA_DIVIDER_MARGIN_Y))
        .mb(px(layout::CATEGORY_EXTRA_DIVIDER_MARGIN_Y))
        .bg(rgba(palette.divider_rgba))
}

pub(super) fn render_return_button(palette: SettingsShellPalette) -> impl IntoElement {
    let hover_bg = rgba(palette.return_hover_bg_rgba);
    div()
        .id("settings-return-to-player")
        .w(px(layout::RETURN_BUTTON_WIDTH))
        .h(px(layout::RETURN_BUTTON_HEIGHT))
        .flex_shrink_0()
        .rounded(px(layout::RETURN_BUTTON_RADIUS))
        .bg(rgba(palette.return_bg_rgba))
        .border_1()
        .border_color(rgb(palette.return_border_rgb))
        .hover(move |style| style.bg(hover_bg))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(layout::RETURN_ICON_GAP))
        .cursor_pointer()
        .on_click(|_, window, cx| {
            if let Some(main_window) = crate::ui::app::find_main_window(cx) {
                cx.activate(true);
                cx.defer(move |cx| {
                    let _ = main_window.update(cx, |_, main, _| {
                        main.activate_window();
                    });
                });
            }
            window.remove_window();
        })
        .child(
            icon(LISTENFREE_CHEVRON_LEFT)
                .size(px(layout::RETURN_ICON_SIZE))
                .text_color(rgb(palette.canvas_text_rgb)),
        )
        .child(
            div()
                .text_size(px(layout::RETURN_BUTTON_FONT_SIZE))
                .text_color(rgb(palette.canvas_text_rgb))
                .whitespace_nowrap()
                .when(cfg!(target_os = "windows"), |this| {
                    this.font_family("Microsoft YaHei UI")
                })
                .child(tr!("LF_SETTINGS_RETURN_TO_PLAYER", "Back to Player")),
        )
}

pub(super) fn render_page_header(
    title: SharedString,
    description: SharedString,
    palette: SettingsShellPalette,
) -> impl IntoElement {
    // Note: QML title sets `font.letterSpacing: -0.4`; GPUI CE `Div` does not
    // expose `.letter_spacing(...)`, so default tracking is kept here.
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(layout::BODY_SPACING))
        .child(
            div()
                .w_full()
                .text_size(px(layout::PAGE_TITLE_FONT_SIZE))
                .line_height(px(layout::PAGE_TITLE_LINE_HEIGHT))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.canvas_text_rgb))
                .when(cfg!(target_os = "windows"), |this| {
                    this.font_family("Microsoft YaHei UI")
                })
                .child(title),
        )
        .child(
            div()
                .w_full()
                .pb(px(layout::PAGE_DESC_BOTTOM_PAD))
                .text_size(px(layout::PAGE_DESC_FONT_SIZE))
                .line_height(px(layout::PAGE_DESC_LINE_HEIGHT))
                .text_color(rgb(palette.canvas_secondary_rgb))
                .when(cfg!(target_os = "windows"), |this| {
                    this.font_family("Microsoft YaHei UI")
                })
                .child(description),
        )
}

pub(super) fn render_group_card(palette: SettingsShellPalette, content: AnyElement) -> AnyElement {
    div()
        .w_full()
        .rounded(px(layout::GROUP_CARD_RADIUS))
        .bg(rgba(palette.panel_rgba))
        .border_1()
        .border_color(rgba(palette.card_border_rgba))
        .p(px(layout::GROUP_CARD_PAD))
        .child(content)
        .into_any_element()
}

pub(super) fn render_unavailable_card(
    category: SettingsCategory,
    palette: SettingsShellPalette,
) -> AnyElement {
    let (title, description) = unavailable_card_copy(category);
    div()
        .w_full()
        .min_h(px(layout::UNAVAILABLE_CARD_MIN_HEIGHT))
        .rounded(px(layout::GROUP_CARD_RADIUS))
        .bg(rgba(palette.panel_rgba))
        .border_1()
        .border_color(rgb(palette.unavailable_border_rgb))
        .px(px(layout::UNAVAILABLE_CARD_PAD_X))
        .py(px(layout::UNAVAILABLE_CARD_PAD_Y))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(layout::UNAVAILABLE_CARD_GAP))
        .child(
            div()
                .text_size(px(layout::UNAVAILABLE_TITLE_FONT_SIZE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.unavailable_title_rgb))
                .text_center()
                .when(cfg!(target_os = "windows"), |this| {
                    this.font_family("Microsoft YaHei UI")
                })
                .child(title),
        )
        .child(
            div()
                .w_full()
                .text_size(px(layout::UNAVAILABLE_DESC_FONT_SIZE))
                .text_color(rgb(palette.unavailable_desc_rgb))
                .text_center()
                .when(cfg!(target_os = "windows"), |this| {
                    this.font_family("Microsoft YaHei UI")
                })
                .child(description),
        )
        .into_any_element()
}

pub(super) fn render_empty_search_header(palette: SettingsShellPalette) -> impl IntoElement {
    render_page_header(
        tr!("LF_SETTINGS_NO_MATCH_TITLE", "No matching settings").into(),
        tr!(
            "LF_SETTINGS_NO_MATCH_DESC",
            "Try a different keyword, or clear the search to show all settings."
        )
        .into(),
        palette,
    )
}
