//! Original ListenFree SettingsPage.qml groups and SettingsRow.qml semantics.
//! The fixed row inventory is product code, not a general QML interpreter.
//! Unsupported controllers remain explicit at the original row; only real
//! backend actions are enabled.
use super::{
    listenfree_shell_layout::{SettingsCategory, SettingsShellPalette},
    original_rows::{GROUPS, Kind, L, RowSpec},
    original_motion_panel::{OriginalMotionPanel, model::{MotionPanelSnapshot,MotionPanelIntent,MotionPanelCapabilities,RefreshRateLimit,MotionStyle}},
    sources::SourceSettings,
    original_color_picker::{OriginalColorPicker, model::{ColorPickerSnapshot, ColorPickerIntent, ColorRgba}},
    debounced_save::DebouncedSave,
    launch_at_login::{self, Registration},
    original_transfer_dialog::{OriginalTransferDialog, TransferCategory, TransferLocale, TransferMotionStyle, TransferOperation, TransferTheme, model::{TransferSnapshot, TransferIntent}},
    transfer_backend as transfer,
    original_slider::{OriginalSlider, model::{BackgroundType, OriginalSliderKind, OriginalSliderSnapshot, OriginalSliderIntent}},
};
use crate::ui::{
    components::{
        button::{ButtonIntent, ButtonStyle, button},
        dropdown::dropdown,
        modal::{CloseModal, modal},
        tooltip::build_tooltip,
        textbox::Textbox,
    },
    models::Models,
};
#[cfg(feature = "online_sources")]
mod account_host;
#[cfg(feature = "online_sources")]
use super::listenfree_account_cookie::AccountCookieProvider;
use camino::Utf8PathBuf;
use gpui::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, ParentElement, PathPromptOptions, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, rgb, rgba,
};
use meliora_core::sync::RecoveredRwLock;
use meliora_library::{
    Pool,
    scan::{ScanEvent, ScanInterface},
};
use meliora_settings::{Settings, SettingsGlobal, save_settings, interface::BackgroundMode};
use meliora_ui_core::glass::{self, Material};

// Platform-only fallback when GPUI reports the native file chooser is unavailable.
// Not a new setting: the original import/export flow still requires the same
// explicit local selection and, for import, the same preview and confirmation.
#[derive(Clone)]
enum ManualTransfer {
    Import,
    Export(Vec<u8>),
}
struct ManualTransferPicker {
    request: ManualTransfer,
    input: Entity<Textbox>,
    focus_pending: bool,
    error: String,
}
pub(super) struct OriginalSettings {
    category: SettingsCategory,
    settings: Entity<Settings>,
    count: Option<i64>,
    count_failed: bool,
    filter: String,
    count_generation: u64,
    output_endpoints: Vec<meliora_core::devices::traits::OutputDeviceInfo>,
    output_loading: bool,
    output_failed: bool,
    source: Option<Entity<SourceSettings>>,
    modal_focus: FocusHandle,
    sliders: std::collections::HashMap<OriginalSliderKind, Entity<OriginalSlider>>,
    slider_save: DebouncedSave,
    motion_panel: Option<Entity<OriginalMotionPanel>>,
    color_picker: Option<Entity<OriginalColorPicker>>,
    color_picker_open: bool,
    color_button_focus: FocusHandle,
    dirty_canvas: bool,
    background_image_notice: String,
    background_video_notice: String,
    wallpaper_picker:Option<Entity<crate::ui::wallpaper_picker::WallpaperPicker>>,
    wallpaper_button_focus:FocusHandle,
    wallpaper_restore_focus:bool,
    background_picker_generation:u64,
    transfer_dialog: Option<Entity<OriginalTransferDialog>>,
    transfer_snapshot: TransferSnapshot,
    transfer_pending: Option<transfer::Pending>,
    transfer_notice: String,
    transfer_manual: Option<ManualTransferPicker>,
    startup_registration: Registration,
    startup_update_failed: bool,
    clear_collections_pending:bool,
    clear_index_pending: bool,
    update_check_busy: bool,
    update_check_notice: String,
    duplicate_analysis:Option<Entity<super::duplicate_analysis::DuplicateAnalysis>>,
    #[cfg(feature = "online_sources")]
    account_host: Option<account_host::AccountHost>,

}

fn zh(s: &Settings) -> bool {
    s.interface.language.is_empty() || s.interface.language.starts_with("zh")
}

/// Apple Liquid Glass pill action button (`min_w: 68, h: 30, rounded_full`).
pub(super) fn action_pill(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    is_dark: bool,
    enabled: bool,
) -> gpui::Stateful<gpui::Div> {
    let idle_text = rgb(if is_dark { 0xf2f5f7 } else { 0x161d26 });
    let hover_bg = glass::pill_hover_tint(is_dark, false);
    let active_bg = glass::pill_tint(is_dark, true);
    let rim = glass::rim_border(is_dark);
    div()
        .id(id)
        .role(gpui::Role::Button)
        .min_w(px(68.0))
        .h(px(30.0))
        .px(px(14.0))
        .rounded_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .backdrop_filter(Material::GlassControl.filters())
        .bg(glass::pill_tint(is_dark, false))
        .border_1()
        .border_color(rim)
        .shadow(vec![glass::pill_shadow(is_dark)])
        .text_color(idle_text)
        .text_size(px(11.0))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(move |s| s.bg(hover_bg).border_color(rim))
                .active(move |s| s.bg(active_bg))
        })
        .when(!enabled, |d| d.opacity(0.45))
        .child(label.into())
}

#[derive(Clone, Copy)]
struct ThemePillMotion {
    from: f32,
    to: f32,
    current: f32,
    started: Option<std::time::Instant>,
}

impl ThemePillMotion {
    fn new(initial: usize) -> Self {
        let v = initial as f32;
        Self {
            from: v,
            to: v,
            current: v,
            started: None,
        }
    }

    fn sample(&mut self, target: usize, now: std::time::Instant, duration_ms: u64) -> (f32, bool) {
        let goal = target as f32;
        if duration_ms == 0 {
            self.from = goal;
            self.to = goal;
            self.current = goal;
            self.started = None;
            return (goal, false);
        }
        if (self.to - goal).abs() > 0.001 {
            self.from = self.current;
            self.to = goal;
            self.started = Some(now);
        }
        let Some(started) = self.started else {
            self.current = goal;
            return (goal, false);
        };
        let elapsed_ms = now.saturating_duration_since(started).as_secs_f32() * 1000.0;
        let t = (elapsed_ms / duration_ms as f32).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        self.current = self.from + (self.to - self.from) * eased;
        if t >= 1.0 {
            self.current = goal;
            self.from = goal;
            self.started = None;
            (goal, false)
        } else {
            (self.current, true)
        }
    }
}

/// Antigravity-inspired 3-icon capsule theme switcher (`System` / `Light` / `Dark`)
/// with a smoothly gliding elevated circular thumb and radial Day/Night transition trigger.
fn render_theme_mode_switcher(
    current: &str,
    chinese: bool,
    is_dark: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    const SLOT_W: f32 = 36.0;
    const SLOT_H: f32 = 26.0;
    const PAD: f32 = 2.0;
    const TRACK_W: f32 = SLOT_W * 3.0 + PAD * 2.0 + 2.0; // +2 for 1px border on left/right
    const TRACK_H: f32 = SLOT_H + PAD * 2.0 + 2.0;

    let selected_idx: usize = match current {
        "Light" => 1,
        "Dark" => 2,
        _ => 0,
    };
    let reduced = meliora_ui_core::util::reduced_motion_enabled(cx);
    let dur_ms = if reduced {
        0
    } else {
        meliora_ui_core::util::motion_duration_ms(cx, 180)
    };
    let motion = window.use_keyed_state("appearance-mode-pill-motion", cx, |_, _| {
        ThemePillMotion::new(selected_idx)
    });
    let (thumb_pos, animating) =
        motion.update(cx, |m, _| m.sample(selected_idx, std::time::Instant::now(), dur_ms));
    if animating {
        window.request_animation_frame();
    }

    let track_bg = glass::pill_tint(is_dark, false);
    let track_border = if is_dark {
        glass::rim_border(true)
    } else {
        rgba(0x1c_26_30_20)
    };
    let thumb_bg = if is_dark {
        glass::pill_tint(true, true)
    } else {
        rgba(0xff_ff_ff_f5)
    };
    let thumb_border = if is_dark {
        rgba(0xff_ff_ff_52)
    } else {
        rgba(0x1c_26_30_18)
    };
    let thumb_shadow = if is_dark {
        glass::pill_shadow(true)
    } else {
        gpui::BoxShadow {
            color: gpui::hsla(0.0, 0.0, 0.0, 0.11),
            offset: gpui::point(px(0.0), px(1.5)),
            blur_radius: px(5.0),
            spread_radius: px(-0.5),
            inset: false,
        }
    };
    let icon_active = rgb(if is_dark { 0xf9fbff } else { 0x182028 });
    let icon_idle = if is_dark {
        rgba(0xd4_dc_e5_9c)
    } else {
        rgba(0x46_52_60_a8)
    };
    let icon_hover = rgb(if is_dark { 0xf9fbff } else { 0x182028 });

    let items: [(&'static str, &'static str, &'static str, &'static str, &'static str); 3] = [
        (
            "appearance-mode-system",
            "System",
            "!bundled:icons/listenfree-monitor.svg",
            "跟随系统",
            "Follow System",
        ),
        (
            "appearance-mode-light",
            "Light",
            "!bundled:icons/listenfree-sun.svg",
            "浅色模式",
            "Light Mode",
        ),
        (
            "appearance-mode-dark",
            "Dark",
            "!bundled:icons/listenfree-moon.svg",
            "深色模式",
            "Dark Mode",
        ),
    ];

    let mut row = div()
        .relative()
        .w(px(SLOT_W * 3.0))
        .h(px(SLOT_H))
        .flex()
        .items_center();

    for (idx, (id, value, icon_path, zh_tip, en_tip)) in items.into_iter().enumerate() {
        let active = idx == selected_idx;
        let tip = if chinese { zh_tip } else { en_tip };
        row = row.child(
            div()
                .id(id)
                .w(px(SLOT_W))
                .h(px(SLOT_H))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_color(if active { icon_active } else { icon_idle })
                .when(!active, |el| el.hover(move |s| s.text_color(icon_hover)))
                .tooltip(crate::ui::components::tooltip::build_tooltip(tip))
                .on_click(move |ev, _, cx| {
                    let appearance = cx.window_appearance();
                    let from_dark = meliora_ui_core::canvas_background::theme_setting_is_dark(
                        cx.global::<SettingsGlobal>()
                            .model
                            .read(cx)
                            .interface
                            .theme
                            .as_deref(),
                        appearance,
                    );
                    let next_setting = match value {
                        "System" => "system",
                        "Light" => "light",
                        _ => "dark",
                    };
                    let to_dark = meliora_ui_core::canvas_background::theme_setting_is_dark(
                        Some(next_setting),
                        appearance,
                    );
                    select("appearance.mode", value, cx);
                    meliora_ui_core::canvas_background::trigger_theme_transition(
                        cx,
                        ev.position(),
                        from_dark,
                        to_dark,
                    );
                })
                .child(crate::ui::components::icons::icon(icon_path).size(px(15.0))),
        );
    }

    div()
        .id("appearance-mode-switcher")
        .relative()
        .flex_shrink_0()
        .w(px(TRACK_W))
        .h(px(TRACK_H))
        .p(px(PAD))
        .rounded_full()
        .backdrop_filter(Material::GlassControl.filters())
        .bg(track_bg)
        .border_1()
        .border_color(track_border)
        .shadow(vec![glass::pill_shadow(is_dark)])
        .flex()
        .items_center()
        .child(
            div()
                .absolute()
                .left(px(PAD + thumb_pos * SLOT_W))
                .top(px(PAD))
                .w(px(SLOT_W))
                .h(px(SLOT_H))
                .rounded_full()
                .bg(thumb_bg)
                .border_1()
                .border_color(thumb_border)
                .shadow(vec![thumb_shadow]),
        )
        .child(row)
        .into_any_element()
}
fn scanning(event: &ScanEvent) -> bool {
    matches!(
        event,
        ScanEvent::Cleaning
            | ScanEvent::ScanProgress { .. }
            | ScanEvent::WaitingForMissingFolderDecision { .. }
    )
}
fn save(cx: &mut App, f: impl FnOnce(&mut Settings)) {
    let model = cx.global::<SettingsGlobal>().model.clone();
    model.update(cx, |s, cx| {
        f(s);
        save_settings(cx, s);
        cx.notify();
    });
}
fn bool_setting(key: &str, s: &Settings) -> Option<bool> {
    match key {
        "ui.motionEnabled" => Some(!s.interface.reduced_motion),
        "appearance.dynamicArtworkEnabled" => Some(s.interface.dynamic_artwork_enabled),
        "settingsBackup.includeDevicePaths" => Some(s.interface.backup_include_device_paths),
        #[cfg(feature="online_sources")]
        "download.enabled" => Some(s.download.enabled),
        #[cfg(feature="online_sources")]
        "download.lyrics.externalFile" => Some(s.download.external_lyrics),
        #[cfg(feature="online_sources")]
        "download.lyrics.content.Original" => Some(s.download.lyric_original),
        #[cfg(feature="online_sources")]
        "download.lyrics.content.Translation" => Some(s.download.lyric_translation),
        #[cfg(feature="online_sources")]
        "download.lyrics.content.Romanization" => Some(s.download.lyric_romanization),
        #[cfg(feature="online_sources")]
        "download.lyrics.content.WordTiming" => Some(s.download.lyric_word_timing),
        #[cfg(feature="online_sources")]
        "download.embedContent.Artwork" => Some(s.download.embed_artwork),
        #[cfg(feature="online_sources")]
        "download.embedContent.Lyrics" => Some(s.download.embed_lyrics),
        #[cfg(feature="online_sources")]
        "download.embedContent.Artist" => Some(s.download.embed_artist),
        #[cfg(feature="online_sources")]
        "download.embedContent.Album" => Some(s.download.embed_album),
        #[cfg(feature="online_sources")]
        "download.tryAlternateSource" => Some(s.download.try_alternate_source),

        #[cfg(feature = "online_sources")]
        "account.bilibili.sourceEnabled" => Some(s.interface.bilibili_source_enabled),
        "lyrics.currentLineScaleEnabled" => Some(s.interface.lyrics_current_line_scale),
        "lyrics.inactiveBlurEnabled" => Some(s.interface.lyrics_inactive_blur),
        "lyrics.springScrollingEnabled" => Some(s.interface.lyrics_spring_scrolling),
        "lyrics.showTranslation" => Some(s.interface.lyrics_show_translation),
        "lyrics.showRomanization" => Some(s.interface.lyrics_show_romanization),
        "lyrics.wordTimingEnabled" => Some(s.interface.lyrics_word_timing),
        "lyrics.karaokeEnabled" => Some(s.interface.lyrics_karaoke),
        "library.autoWatch" => Some(s.scanning.watch_for_changes),
        "playback.preventSystemSleep" => Some(s.playback.prevent_idle),
        "audio.pauseOnDeviceRemoval" => Some(s.playback.pause_on_device_removal),
        "search.focusOnLaunch" => Some(s.interface.focus_search_on_launch),
        "list.rememberScrollPosition" => Some(s.interface.remember_scroll_position),
        "playback.autoPlayOnLaunch" => Some(s.playback.auto_play_on_launch),
        "playback.restorePosition" => Some(s.playback.restore_position),
        "playback.skipOnError" => Some(s.playback.skip_on_error),
        "playback.transition.smart" => Some(s.playback.smart_transition),
        "playback.clearShuffleHistory" => Some(s.playback.clear_shuffle_history),
        "window.startInFullScreen" => Some(s.interface.start_in_full_screen),
        #[cfg(windows)]
        "tray.enabled" => Some(s.interface.tray_enabled),
        #[cfg(windows)]
        "window.showTaskbarProgress" => Some(s.interface.show_taskbar_progress),
        _ => None,
    }
}
fn toggle(key: &str, cx: &mut App) {
    #[cfg(windows)]
    if key=="tray.enabled" && !crate::tray::tray_settings_available() {return;}
    #[cfg(windows)]
    if key == "window.showTaskbarProgress" && !crate::controllers::taskbar::available(cx) { return; }
    let s = cx.global::<SettingsGlobal>().model.read(cx);
    let Some(old) = bool_setting(key, s) else {
        return;
    };
    #[cfg(all(windows,feature = "online_sources"))]
    if key == "account.bilibili.sourceEnabled" {
        // The independent core must see revocation before debounced settings
        // persistence. If the marker cannot be removed, save the disabled
        // setting synchronously as a second fail-closed boundary.
        if meliora_core::online_sources::account::AccountStore::profile().revoke_bili_playback().is_err() {
            tracing::warn!("Bilibili playback grant could not be removed");
            if !old { return; }
        }
    }
    save(cx, |s| match key {
        "ui.motionEnabled" => s.interface.reduced_motion = old,
        "appearance.dynamicArtworkEnabled" => s.interface.dynamic_artwork_enabled = !old,
        "settingsBackup.includeDevicePaths" => s.interface.backup_include_device_paths = !old,
        #[cfg(feature="online_sources")]
        "download.enabled" => s.download.enabled=!old,
        #[cfg(feature="online_sources")]
        "download.lyrics.externalFile" => s.download.external_lyrics=!old,
        #[cfg(feature="online_sources")]
        "download.lyrics.content.Original" => s.download.lyric_original=!old,
        #[cfg(feature="online_sources")]
        "download.lyrics.content.Translation" => s.download.lyric_translation=!old,
        #[cfg(feature="online_sources")]
        "download.lyrics.content.Romanization" => s.download.lyric_romanization=!old,
        #[cfg(feature="online_sources")]
        "download.lyrics.content.WordTiming" => s.download.lyric_word_timing=!old,
        #[cfg(feature="online_sources")]
        "download.embedContent.Artwork" => s.download.embed_artwork=!old,
        #[cfg(feature="online_sources")]
        "download.embedContent.Lyrics" => s.download.embed_lyrics=!old,
        #[cfg(feature="online_sources")]
        "download.embedContent.Artist" => s.download.embed_artist=!old,
        #[cfg(feature="online_sources")]
        "download.embedContent.Album" => s.download.embed_album=!old,
        #[cfg(feature="online_sources")]
        "download.tryAlternateSource" => s.download.try_alternate_source = !old,

        #[cfg(feature = "online_sources")]
        "account.bilibili.sourceEnabled" => s.interface.bilibili_source_enabled = !old,
        "lyrics.currentLineScaleEnabled" => s.interface.lyrics_current_line_scale = !old,
        "lyrics.inactiveBlurEnabled" => s.interface.lyrics_inactive_blur = !old,
        "lyrics.springScrollingEnabled" => s.interface.lyrics_spring_scrolling = !old,
        "lyrics.showTranslation" => s.interface.lyrics_show_translation = !old,
        "lyrics.showRomanization" => s.interface.lyrics_show_romanization = !old,
        "lyrics.wordTimingEnabled" => s.interface.lyrics_word_timing = !old,
        "lyrics.karaokeEnabled" => s.interface.lyrics_karaoke = !old,
        "library.autoWatch" => s.scanning.watch_for_changes = !old,
        "playback.preventSystemSleep" => s.playback.prevent_idle = !old,
        "audio.pauseOnDeviceRemoval" => s.playback.pause_on_device_removal = !old,
        "search.focusOnLaunch" => s.interface.focus_search_on_launch = !old,
        "list.rememberScrollPosition" => s.interface.remember_scroll_position = !old,
        "playback.autoPlayOnLaunch" => s.playback.auto_play_on_launch = !old,
        "playback.restorePosition" => s.playback.restore_position = !old,
        "playback.skipOnError" => s.playback.skip_on_error = !old,
        "playback.transition.smart" => s.playback.smart_transition = !old,
        "playback.clearShuffleHistory" => s.playback.clear_shuffle_history = !old,
        "window.startInFullScreen" => s.interface.start_in_full_screen = !old,
        #[cfg(windows)]
        "tray.enabled" => s.interface.tray_enabled = !old,
        #[cfg(windows)]
        "window.showTaskbarProgress" => s.interface.show_taskbar_progress = !old,
        _ => {}
    });
    #[cfg(all(windows,feature = "online_sources"))]
    if key == "account.bilibili.sourceEnabled" {
        meliora_settings::flush_pending_settings();
        if let Some(playback)=cx.try_global::<meliora_playback::interface::PlaybackInterface>() { playback.source_authorization_changed(); }
    }
    if key=="download.enabled"{cx.refresh_windows();}
    if key == "playback.preventSystemSleep" && cx.has_global::<crate::power::PowerManager>() {
        let power = cx.global::<crate::power::PowerManager>().clone();
        power.set_prevent_idle(cx, !old);
    }
}
fn select_value(key: &str, s: &Settings) -> Option<&'static str> {
    match key {
        "playback.defaultMode" => Some(s.playback.default_mode.unwrap_or_default().as_setting_value()),
        #[cfg(feature="online_sources")]
        "download.fileNameTemplate"=>Some(s.download.file_name_template.setting_value()),
        #[cfg(feature="online_sources")]
        "download.maxConcurrent"=>Some(s.download.limit_setting()),
        #[cfg(feature="online_sources")]
        "download.existingFilePolicy"=>Some(s.download.existing_file_policy.setting_value()),
        #[cfg(feature="online_sources")]
        "download.lyrics.encoding"=>Some(s.download.lyric_encoding.setting_value()),
        "playback.playActionBehavior" => Some(s.playback.play_action_behavior.as_setting_value()),
        #[cfg(all(windows, feature = "online_sources"))]
        "playback.quality" => Some(s.playback.lx_streaming_quality.as_setting_value()),
        "ui.language" => Some(if zh(s) { "ZhCn" } else { "EnUs" }),
        "source.nameStyle" => Some(if s.interface.source_original_names { "Original" } else { "Alias" }),
        "lyrics.chineseConversion" => Some(s.interface.lyrics_chinese_conversion.setting_value()),
        "lyrics.glowColor" => Some(s.interface.lyrics_glow_style.setting_value()),
        "appearance.controlAccentColor" => Some(s.interface.control_accent_style.setting_value()),
        "lyrics.alignment" => Some(s.interface.lyric_display_options().alignment),
        "lyrics.currentLineAnchor" => Some(s.interface.lyric_display_options().anchor),
        "lyrics.secondaryLineOrder" if s.interface.lyrics_show_translation && s.interface.lyrics_show_romanization =>
            Some(if s.interface.lyrics_romanization_first { "RomanizationFirst" } else { "TranslationFirst" }),
        "appearance.albumLayout" => Some(s.interface.album_layout.setting_value()),
        "nowPlaying.playerStyle" => Some(s.interface.now_playing_player_style.setting_value()),
        "nowPlaying.backgroundStyle" if s.interface.now_playing_player_style!=meliora_settings::interface::NowPlayingPlayerStyle::Overflow => Some(s.interface.now_playing_background.setting_value()),
        "background.type" => Some(s.interface.background_mode.setting_value()),
        "appearance.mode" => Some(match s.interface.theme.as_deref() {
            None | Some("system") => "System",
            Some("light") => "Light",
            _ => "Dark",
        }),
        "settingsBackup.devicePathHandling" => Some(
            if s.interface.backup_device_path_handling == "Create" {
                "Create"
            } else {
                "Ignore"
            },
        ),
        #[cfg(windows)]
        "window.closeAction" => Some(if s.interface.tray_enabled && s.interface.close_to_tray {
            "MinimizeToTray"
        } else {
            "Quit"
        }),
        #[cfg(windows)]
        "tray.iconStyle" => Some(s.interface.tray_icon_style.setting_value()),
        _ => None,
    }
}
fn select(key: &str, value: &str, cx: &mut App) {
    match (key, value) {
        #[cfg(feature="online_sources")]
        ("download.fileNameTemplate",value)=>{if let Some(v)=meliora_settings::download::FileNameTemplate::parse(value){save(cx,|s|s.download.file_name_template=v);}}
        #[cfg(feature="online_sources")]
        ("download.maxConcurrent",value)=>{if let Ok(v)=value.parse::<u8>()&& (1..=6).contains(&v){save(cx,|s|s.download.max_concurrent=v);}}
        #[cfg(feature="online_sources")]
        ("download.existingFilePolicy",value)=>{if let Some(v)=meliora_settings::download::ExistingFilePolicy::parse(value){save(cx,|s|s.download.existing_file_policy=v);}}
        #[cfg(feature="online_sources")]
        ("download.lyrics.encoding",value)=>{if let Some(v)=meliora_settings::download::LyricEncoding::parse(value){save(cx,|s|s.download.lyric_encoding=v);}}
        ("source.nameStyle", "Original" | "Alias") => {
            save(cx, |s|s.interface.source_original_names = value=="Original");
        }
        ("ui.language", "ZhCn" | "EnUs") => {
            let locale = if value == "ZhCn" { "zh-CN" } else { "en" };
            cntp_i18n::I18N_MANAGER.write_recovered().locale =
                cntp_i18n::Locale::new_from_locale_identifier(locale.to_string());
            cntp_i18n::I18N_MANAGER.clear_cache();
            save(cx, |s| s.interface.language = locale.to_string());
            cx.refresh_windows();
        }
        ("playback.defaultMode", value) => {
            use meliora_settings::playback::PlaybackMode;
            let mode = match value {
                "LoopAll" => PlaybackMode::LoopAll,
                "LoopOne" => PlaybackMode::LoopOne,
                "Shuffle" => PlaybackMode::Shuffle,
                "Endless" => PlaybackMode::Endless,
                "StopAfterCurrent" => PlaybackMode::StopAfterCurrent,
                _ => return,
            };
            cx.global::<meliora_playback::interface::PlaybackInterface>().set_playback_mode(mode);
        }
        #[cfg(all(windows, feature = "online_sources"))]
        ("playback.quality", value) => {
            if let Some(quality) = meliora_settings::playback::LxStreamingQuality::from_setting_value(value) {
                save(cx, |s| s.playback.lx_streaming_quality = quality);
            }
        }
        ("playback.playActionBehavior", "AppendToQueue" | "ReplaceCurrentList") => {
            use meliora_settings::playback::PlayActionBehavior;
            save(cx, |s| s.playback.play_action_behavior = if value == "ReplaceCurrentList" {
                PlayActionBehavior::ReplaceCurrentList
            } else {
                PlayActionBehavior::AppendToQueue
            });
        }
        ("lyrics.chineseConversion", value) => {
            if let Some(mode) = meliora_settings::interface::LyricChineseConversion::from_setting(value) {
                save(cx, |s| s.interface.lyrics_chinese_conversion = mode);
            }
        }
        ("lyrics.glowColor", value) => {
            if let Some(mode) = meliora_settings::interface::LyricGlowStyle::from_setting(value) {
                save(cx, |s| s.interface.lyrics_glow_style = mode);
            }
        }
        ("appearance.controlAccentColor", value) => {
            if let Some(mode) = meliora_settings::interface::ControlAccentStyle::from_setting(value) {
                save(cx, |s| s.interface.control_accent_style = mode);
            }
        }
        ("lyrics.alignment", "Left" | "Center" | "Right") => {
            save(cx, |s| s.interface.lyrics_alignment = value.to_owned());
        }
        ("lyrics.currentLineAnchor", "Center" | "Upper" | "Lower") => {
            save(cx, |s| s.interface.lyrics_current_line_anchor = value.to_owned());
        }
        ("lyrics.secondaryLineOrder", "RomanizationFirst" | "TranslationFirst") => {
            save(cx, |s| {
                if s.interface.lyrics_show_translation && s.interface.lyrics_show_romanization {
                    s.interface.lyrics_romanization_first = value == "RomanizationFirst";
                }
            });
        }
        ("appearance.albumLayout", "Flow" | "Grid" | "Mosaic") => {
            use meliora_settings::interface::AlbumLayout;
            save(cx, |s| s.interface.album_layout = match value {"Mosaic"=>AlbumLayout::Mosaic,"Flow"=>AlbumLayout::Flow,_=>AlbumLayout::Grid});
            cx.refresh_windows();
        }
        ("nowPlaying.playerStyle", "Classic" | "Overflow" | "Vinyl") => {
            use meliora_settings::interface::NowPlayingPlayerStyle;
            save(cx, |s| s.interface.now_playing_player_style = NowPlayingPlayerStyle::parse(value));
            cx.refresh_windows();
        }
        ("nowPlaying.backgroundStyle", "SolidMaterial" | "BlurredArtwork" | "DynamicFlow") => {
            use meliora_settings::interface::{NowPlayingBackgroundStyle,NowPlayingPlayerStyle};
            save(cx, |s| if s.interface.now_playing_player_style!=NowPlayingPlayerStyle::Overflow {
                s.interface.now_playing_background = NowPlayingBackgroundStyle::parse(value);
            });
            cx.refresh_windows();
        }
        ("background.type", "Color" | "AutoCover" | "Image" | "Video" | "Wallpaper") if !matches!(value,"Video"|"Wallpaper")||cfg!(windows) => {
            save(cx, |s| s.interface.background_mode = match value {"Color"=>BackgroundMode::Color,"Image"=>BackgroundMode::Image,"Video"=>BackgroundMode::Video,"Wallpaper"=>BackgroundMode::Wallpaper,_=>BackgroundMode::AutoCover});
            cx.refresh_windows();
        }
        ("appearance.mode", "System" | "Light" | "Dark") => {
            let theme = match value {
                "System" => "system",
                "Light" => "light",
                _ => "dark",
            };
            save(cx, |s| s.interface.theme = Some(theme.to_string()));
        }
        ("settingsBackup.devicePathHandling", "Ignore" | "Create") => {
            save(cx, |s| {
                s.interface.backup_device_path_handling = value.to_owned();
            });
        }
        #[cfg(windows)]
        ("window.closeAction", "Quit" | "MinimizeToTray") if crate::tray::tray_settings_available() => save(cx, |s| {
            if s.interface.tray_enabled {
                s.interface.close_to_tray = value == "MinimizeToTray";
            }
        }),
        #[cfg(windows)]
        ("tray.iconStyle", value) if crate::tray::tray_settings_available() => {
            if let Some(style)=meliora_settings::interface::TrayIconStyle::from_setting(value) {
                save(cx,|s|if s.interface.tray_enabled {s.interface.tray_icon_style=style;});
            }
        },
        _ => {}
    }
}

impl OriginalSettings {
    pub(super) fn new(category: SettingsCategory, cx: &mut App) -> Entity<Self> {
        let settings = cx.global::<SettingsGlobal>().model.clone();
        let scan = cx.global::<Models>().scan_state.clone();
        let modal_focus = cx.focus_handle();
        cx.new(|cx: &mut Context<Self>| {
            meliora_ui_core::canvas_background::observe_palette(cx, |_, cx| cx.notify()).detach();
            cx.observe(&settings, |_, _, cx| cx.notify()).detach();
            cx.observe(&scan, |this, event, cx| {
                if this.category == SettingsCategory::Library
                    && event.read(cx).is_complete_with_changes()
                {
                    this.reload_count(cx);
                }
                cx.notify();
            })
            .detach();
            let color_button_focus = cx.focus_handle();
            let mut this = Self {
                category,
                settings,
                count: None,
                count_failed: false,
                filter: String::new(),
                count_generation: 0,
                output_endpoints: Vec::new(),
                output_loading: false,
                output_failed: false,
                source: None,
                modal_focus,
                sliders: Default::default(),
                slider_save: DebouncedSave::new(),
                motion_panel: None,
                color_picker: None,
                color_picker_open: false,
                color_button_focus,
                dirty_canvas:false,
                background_image_notice:String::new(),
                background_video_notice:String::new(),
                wallpaper_picker:None,
                wallpaper_button_focus:cx.focus_handle(),
                wallpaper_restore_focus:false,
                background_picker_generation:0,
                transfer_dialog:None,
                transfer_snapshot:TransferSnapshot::default(),
                transfer_pending:None,
                transfer_notice:String::new(),
                transfer_manual:None,
                startup_registration: if category == SettingsCategory::General { launch_at_login::read() } else { Registration::Unavailable },
                startup_update_failed: false,
                clear_collections_pending:false,
                clear_index_pending: false,
                update_check_busy: false,
                update_check_notice: String::new(),
                duplicate_analysis:None,
                #[cfg(feature = "online_sources")]
                account_host: if category == SettingsCategory::Accounts {account_host::AccountHost::new(cx)} else {None},

            };
            cx.on_release(|this:&mut OriginalSettings,cx|{
                if this.dirty_canvas {let s=this.settings.read(cx).clone();save_settings(cx,&s);meliora_settings::flush_pending_settings();}
            }).detach();
            if category == SettingsCategory::Library {
                this.reload_count(cx);
            }
            if category == SettingsCategory::Playback { this.reload_output_endpoints(cx); }
            #[cfg(feature = "online_sources")]
            if category == SettingsCategory::Accounts {this.restore_accounts(cx);}
            this
        })
    }
    pub(super) fn set_filter(&mut self, text: String, cx: &mut Context<Self>) {
        self.refresh_startup_registration(cx);
        if self.filter != text {
            self.filter = text;
            cx.notify();
        }
    }
    pub(super) fn refresh_startup_registration(&mut self, cx: &mut Context<Self>) {
        if self.category == SettingsCategory::Playback {
            self.reload_output_endpoints(cx);
            return;
        }
        if self.category != SettingsCategory::General { return; }
        let state = launch_at_login::read();
        if self.startup_registration != state {
            self.startup_registration = state;
            self.startup_update_failed = false;
            cx.notify();
        }
    }

    fn startup_control(
        &self,
        r: &RowSpec,
        chinese: bool,
        p: SettingsShellPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = self.startup_registration;
        let enabled = matches!(state, Registration::Absent | Registration::Registered);
        let value = state == Registration::Registered;
        let key = r.key;
        let note = if self.startup_update_failed {
            L("无法更新登录启动项", "Could not update launch at sign-in.").get(chinese)
        } else if state == Registration::OtherInstallation {
            L("其他安装已注册", "Another installation is registered").get(chinese)
        } else if state == Registration::Unavailable {
            L("当前系统不可用", "Unavailable on this system").get(chinese)
        } else {
            ""
        };
        let tooltip = value.then_some(
            L(
                "已注册；实际启动由 Windows 启动应用设置控制。",
                "Registered; Windows startup app settings determine whether it runs.",
            )
            .get(chinese),
        );
        let owner = cx.entity().downgrade();
        let switch = super::original_toggle::liquid_switch_view(
            key,
            r.title.get(chinese),
            value,
            enabled,
            p.is_dark,
            tooltip,
            move |_, cx| {
                let _ = owner.update(cx, |this, cx| {
                    let result = launch_at_login::set_enabled(!value);
                    this.startup_update_failed = result.is_err();
                    this.startup_registration = result.unwrap_or_else(|state| state);
                    cx.notify();
                });
            },
            window,
            cx,
        );
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(switch)
            .when(!note.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(p.card_secondary_rgb))
                        .child(note),
                )
            })
            .into_any_element()
    }

    fn motion_panel(&mut self, s:&Settings, dark:bool, cx:&mut Context<Self>)->Entity<OriginalMotionPanel> {
        let snapshot=MotionPanelSnapshot {
            filter_text:self.filter.clone(),
            chinese:zh(s),
            dark_mode:dark,
            // The existing user switch is stored as inverse reduced_motion.
            // OS-level accessibility state is not a separately wired setting.
            motion_enabled:!s.interface.reduced_motion,
            motion_style:if s.interface.motion_style.is_bright(){MotionStyle::Bright}else{MotionStyle::Elegant},
            refresh_rate_limit:RefreshRateLimit::from_setting_str_or_default(s.interface.animation_refresh_rate.setting_value()),
            capabilities:MotionPanelCapabilities{refresh_rate_available:true,motion_style_available:true,..Default::default()},
            ..MotionPanelSnapshot::original_default()
        };
        if let Some(panel)=&self.motion_panel {
            if panel.read(cx).snapshot()!=&snapshot {
                panel.update(cx,|p,cx|p.sync_snapshot(snapshot,cx));
            }
            return panel.clone();
        }
        let panel=cx.new(|cx| {
            let mut panel=OriginalMotionPanel::new(snapshot,cx);
            panel.set_on_intent(std::rc::Rc::new(|intent,_window,cx| {
                match intent {
                    MotionPanelIntent::SetMotionEnabled(value) =>
                        save(cx,|s|s.interface.reduced_motion=!value),
                    MotionPanelIntent::SetRefreshLimit(value) => {
                        if let Some(rate)=meliora_settings::interface::UiAnimationRate::from_setting_str(value.as_setting_str()) {
                            save(cx,|s|s.interface.animation_refresh_rate=rate);
                        }
                    }
                    MotionPanelIntent::SetMotionStyle(value) =>
                        save(cx, |s| s.interface.motion_style=match value {
                            MotionStyle::Elegant=>meliora_settings::interface::UiMotionStyle::Elegant,
                            MotionStyle::Bright=>meliora_settings::interface::UiMotionStyle::Bright,
                        }),
                }
            }));
            panel
        });
        self.motion_panel=Some(panel.clone());
        panel
    }

    fn color_picker(&mut self, snapshot:ColorPickerSnapshot,cx:&mut Context<Self>)->Entity<OriginalColorPicker> {
        if let Some(picker)=&self.color_picker {
            if picker.read(cx).snapshot()!=&snapshot{picker.update(cx,|p,cx|p.sync_snapshot(snapshot,cx));}
            return picker.clone();
        }
        let owner=cx.entity().downgrade();
        let picker=cx.new(|cx| {
            let mut picker=OriginalColorPicker::new(snapshot,cx);
            let picker_weak=cx.entity().downgrade();
            picker.set_on_intent(std::rc::Rc::new(move |intent,window,cx| {
                let accepted=owner.update(cx,|this,cx| {
                    if !this.color_picker_open || this.settings.read(cx).interface.background_mode!=BackgroundMode::Color{return None;}
                    match intent {
                        ColorPickerIntent::ColorEdited(color)=>{
                            let value=color.to_gpui_rgba_u32();
                            let changed=this.settings.update(cx,|s,cx|{if s.interface.background_color_rgba==value{return false;}s.interface.background_color_rgba=value;cx.notify();true});
                            if changed{this.dirty_canvas=true;this.slider_save.schedule(&this.settings,cx);cx.notify();}
                            Some((true,color))
                        }
                        ColorPickerIntent::Close=>{
                            this.color_picker_open=false;
                            let s=this.settings.read(cx).clone();save_settings(cx,&s);this.dirty_canvas=false;
                            let [r,g,b,a]=s.interface.background_color_rgba.to_be_bytes();
                            this.color_button_focus.focus(window,cx);cx.notify();Some((false,ColorRgba::new(r,g,b,a)))
                        }
                    }
                }).ok().flatten();
                if let Some((open,color))=accepted {
                    // Acknowledge every ordered intent synchronously before
                    // the next batched edit, keeping the picker controlled.
                    let _=picker_weak.update(cx,|p,cx|{let next=ColorPickerSnapshot{open, selected_color:color, ..*p.snapshot()}; if p.snapshot()!=&next{p.sync_snapshot(next,cx);}});
                }
            }));
            picker
        });
        self.color_picker=Some(picker.clone());picker
    }

    /// Only enumerate while visiting the playback settings. CPAL discovery
    /// can block on host COM/audio services and must not run on the UI thread.
    fn reload_output_endpoints(&mut self, cx: &mut Context<Self>) {
        if self.output_loading { return; }
        self.output_loading = true;
        self.output_failed = false;
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME.spawn_blocking(|| {
                use meliora_core::devices::{
                    cpal::CpalProvider, dummy::DummyDeviceProvider, traits::DeviceProvider,
                };
                let provider: Box<dyn DeviceProvider> = if std::env::var("DEVICE_PROVIDER").as_deref() == Ok("dummy") {
                    Box::new(DummyDeviceProvider::new())
                } else { Box::new(CpalProvider::default()) };
                provider.output_devices()
            }).await;
            let _ = this.update(cx, |this, cx| {
                this.output_loading = false;
                match result {
                    Ok(Ok(mut endpoints)) => {
                        // Deterministic order: duplicate display names are
                        // legal and must not collapse distinct endpoint IDs.
                        endpoints.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
                        this.output_endpoints = endpoints;
                    }
                    _ => { this.output_endpoints.clear(); this.output_failed = true; }
                }
                cx.notify();
            });
        }).detach();
    }

    fn reload_count(&mut self, cx: &mut Context<Self>) {
        self.count_generation += 1;
        let generation = self.count_generation;
        let pool = cx.global::<Pool>().0.clone();
        cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn(async move {
                    sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM track")
                        .fetch_one(&pool)
                        .await
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.count_generation == generation {
                    this.count = result.ok().and_then(Result::ok);
                    this.count_failed = this.count.is_none();
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn add_folder(&mut self, cx: &mut Context<Self>) {
        let future = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择音乐目录 / Select music folder".into()),
        });
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(paths))) = future.await else {
                return;
            };
            let paths = meliora_core::RUNTIME
                .spawn_blocking(move || {
                    paths
                        .into_iter()
                        .filter_map(|p| p.canonicalize().ok())
                        .filter(|p| p.is_dir())
                        .filter_map(|p| Utf8PathBuf::try_from(p).ok())
                        .collect::<Vec<_>>()
                })
                .await
                .unwrap_or_default();
            let _ = cx.update(|cx| {
                let mut changed = false;
                let model = cx.global::<SettingsGlobal>().model.clone();
                model.update(cx, |s, cx| {
                    for p in paths {
                        if !s.scanning.paths.contains(&p) {
                            s.scanning.paths.push(p);
                            changed = true;
                        }
                    }
                    if changed {
                        save_settings(cx, s);
                        cx.notify();
                    }
                });
                if changed {
                    cx.global::<ScanInterface>().scan();
                }
            });
        })
        .detach();
    }
    fn show_transfer(&mut self, operation: TransferOperation, cx: &mut Context<Self>) {
        let s = self.settings.read(cx);
        let chinese = zh(s);
        let categories = transfer::CATEGORIES
            .iter()
            .filter(|(id, _, _)| {
                operation != TransferOperation::Reset || *id != transfer::CATEGORY_PLAYLISTS
            })
            .map(|(id, cn, en)| TransferCategory::new(*id, if chinese { *cn } else { *en }))
            .collect();
        if let Some(pending)=&mut self.transfer_pending {
            pending.retain_available_font(|name|name=="SystemDefault"||cx.try_global::<meliora_ui_core::ui_font::UiFontCatalog>().is_some_and(|catalog|catalog.is_choice(name)));
        }
        let preview = self
            .transfer_pending
            .as_ref()
            .map(|p| p.preview(chinese))
            .unwrap_or_default();
        self.transfer_snapshot = TransferSnapshot::for_begin(
            operation,
            categories,
            preview,
            true,
            TransferLocale::from_is_chinese(chinese),
            TransferTheme::from_dark_mode(meliora_ui_core::canvas_background::is_dark_theme(cx)),
            s.interface.reduced_motion,
            if s.interface.motion_style.is_bright(){TransferMotionStyle::Bright}else{TransferMotionStyle::Elegant},
        );
        cx.notify();
    }

    fn open_transfer(&mut self, operation: TransferOperation, cx: &mut Context<Self>) {
        if self.transfer_snapshot.busy
            || self.transfer_snapshot.open
            || self.transfer_manual.is_some()
        {
            return;
        }
        self.transfer_notice.clear();
        self.transfer_pending = None;
        if operation != TransferOperation::Import {
            self.show_transfer(operation, cx);
            return;
        }
        self.transfer_snapshot.busy = true;
        let future = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("导入 ListenFree 设置 / Import ListenFree settings".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = match future.await {
                Ok(Ok(Some(paths))) if paths.len() == 1 => {
                    let path = paths.into_iter().next().unwrap();
                    meliora_core::RUNTIME
                        .spawn_blocking(move || transfer::inspect_file(&path))
                        .await
                        .ok()
                        .or(Some(Err("backup I/O failed")))
                }
                Ok(Ok(_)) => None,
                _ => Some(Err("cannot open backup picker")),
            };
            let _ = this.update(cx, |this, cx| {
                this.transfer_snapshot.busy = false;
                match result {
                    Some(Ok(pending)) => {
                        this.transfer_pending = Some(pending);
                        this.show_transfer(operation, cx);
                    }
                    Some(Err("cannot open backup picker")) => {
                        this.begin_manual_transfer(ManualTransfer::Import, cx);
                    }
                    Some(Err(_)) => {
                        this.transfer_notice = L(
                            "无法读取有效的设置备份；未修改任何设置。",
                            "Cannot read a valid settings backup; no settings changed.",
                        )
                        .get(zh(this.settings.read(cx)))
                        .into()
                    }
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn begin_manual_transfer(&mut self, request: ManualTransfer, cx: &mut Context<Self>) {
        self.transfer_snapshot.open = false;
        self.transfer_snapshot.busy = false;
        let owner = cx.entity().downgrade();
        let input = Textbox::new_with_submit(cx, Default::default(), move |cx| {
            let _ = owner.update(cx, |this, cx| this.submit_manual_transfer(cx));
        });
        self.transfer_manual = Some(ManualTransferPicker {
            request,
            input,
            focus_pending: true,
            error: String::new(),
        });
        cx.notify();
    }
    fn close_manual_transfer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.transfer_snapshot.busy {
            return;
        }
        self.transfer_manual = None;
        self.modal_focus.focus(window, cx);
        cx.notify();
    }
    fn submit_manual_transfer(&mut self, cx: &mut Context<Self>) {
        if self.transfer_snapshot.busy {
            return;
        }
        let Some(manual) = &mut self.transfer_manual else {
            return;
        };
        let path = std::path::PathBuf::from(manual.input.read(cx).value(cx).as_ref().trim());
        let chinese = zh(self.settings.read(cx));
        if !path.is_absolute() {
            manual.error = L(
                "请输入本机文件的绝对路径。",
                "Enter an absolute local file path.",
            )
            .get(chinese)
            .into();
            cx.notify();
            return;
        }
        manual.error.clear();
        let request = manual.request.clone();
        let profile = cx.global::<SettingsGlobal>().path.clone();
        self.transfer_snapshot.busy = true;
        cx.notify();
        cx.spawn(async move |this,cx| {
            let result=meliora_core::RUNTIME.spawn_blocking(move||match request {
                ManualTransfer::Import=>transfer::inspect_file(&path).map(Some),
                ManualTransfer::Export(bytes)=>transfer::export_file_checked(&path,&bytes,&profile).map(|_|None),
            }).await.unwrap_or(Err("backup I/O failed"));
            let _=this.update(cx,|this,cx|{
                this.transfer_snapshot.busy=false;
                match result{
                    Ok(Some(pending))=>{
                        this.transfer_manual=None; this.transfer_pending=Some(pending);
                        this.show_transfer(TransferOperation::Import,cx);
                    }
                    Ok(None)=>{
                        this.transfer_manual=None;
                        this.transfer_notice=L("已导出所选分类中已接入的设置。","Exported implemented settings in selected categories.").get(zh(this.settings.read(cx))).into();
                    }
                    Err(_)=>{
                        if let Some(manual)=&mut this.transfer_manual{
                            manual.error=L("文件无效或无法保存；请检查路径，导出请选择尚不存在的 .json 文件。","Invalid file or save failed; check the path, and choose a new .json file when exporting.").get(zh(this.settings.read(cx))).into();
                        }
                    }
                }
                cx.notify();
            });
        }).detach();
    }
    fn manual_transfer_picker(
        &mut self,
        p: SettingsShellPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let manual = self.transfer_manual.as_mut()?;
        let chinese = zh(self.settings.read(cx));
        if manual.focus_pending {
            manual.focus_pending = false;
            let handle = manual.input.read(cx).focus_handle();
            window.defer(cx, move |window, cx| handle.focus(window, cx));
        }
        let title = if matches!(manual.request, ManualTransfer::Import) {
            L("导入 ListenFree 设置", "Import ListenFree settings")
        } else {
            L("导出 ListenFree 设置", "Export ListenFree settings")
        };
        let busy = self.transfer_snapshot.busy;
        let owner = cx.entity().downgrade();
        Some(modal().corner_radius(px(24.)).on_exit(move|window,cx|{let _=owner.update(cx,|this,cx|this.close_manual_transfer(window,cx));})
            .child(div().id("settings-path-fallback").w(px(460.)).max_w_full().p(px(24.))
              .flex().flex_col().gap(px(12.))
              .on_action(cx.listener(|this,_:&crate::ui::global_actions::CloseWindow,window,cx|this.close_manual_transfer(window,cx)))
              .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(title.get(chinese)))
              .child(div().text_size(px(13.)).text_color(rgb(p.card_secondary_rgb)).child(L("系统文件选择器不可用。请输入本机 JSON 文件的绝对路径。","The system file chooser is unavailable. Enter the absolute path of a local JSON file.").get(chinese)))
              .child(manual.input.clone())
              .when(!manual.error.is_empty(),|d|d.child(div().text_size(px(12.)).text_color(rgb(if p.is_dark { 0xff9a96 } else { 0xc74452 })).child(manual.error.clone())))
              .child(div().flex().justify_end().gap(px(10.))
                 .child(button().style(ButtonStyle::Regular).id("transfer-path-cancel")
                    .child(L("取消","Cancel").get(chinese)).when(!busy,|b|b.on_click(cx.listener(|this,_,window,cx|this.close_manual_transfer(window,cx)))))
                 .child(button().style(ButtonStyle::Regular).id("transfer-path-confirm")
                    .child(if busy {L("处理中…","Working…").get(chinese)}else{L("确定","OK").get(chinese)})
                    .when(!busy,|b|b.on_click(cx.listener(|this,_,_,cx|this.submit_manual_transfer(cx)))))))
            .into_any_element())
    }

    fn transfer_view(&mut self, cx: &mut Context<Self>) -> Entity<OriginalTransferDialog> {
        let snapshot = self.transfer_snapshot.clone();
        if let Some(view) = &self.transfer_dialog {
            if view.read(cx).snapshot() != &snapshot {
                view.update(cx, |view, cx| view.sync_snapshot(snapshot, cx));
            }
            return view.clone();
        }
        let owner = cx.entity().downgrade();
        let view = cx.new(|cx| {
            let mut view = OriginalTransferDialog::new(snapshot, cx);
            view.set_on_intent(std::rc::Rc::new(move |intent, window, cx| {
                let _ = owner.update(cx, |this, cx| this.transfer_intent(intent, window, cx));
            }));
            view
        });
        self.transfer_dialog = Some(view.clone());
        view
    }

    fn transfer_error(&mut self, error: &str, cx: &mut Context<Self>) {
        // Do not display potentially sensitive paths/values from an input file.
        self.transfer_snapshot.busy = false;
        self.transfer_snapshot.error = if zh(self.settings.read(cx)) {
            match error {
                "no implemented settings in selection" => "所选分类没有已接入的设置。",
                "conflicting shortcuts" => "快捷键冲突，未应用任何设置。",
                "choose a new .json file" => "请选择一个尚不存在的 .json 文件。",
                "Stop library scanning before applying settings" => "请先结束资料库扫描。",
                "Settings save failed; original settings retained" => {
                    "设置保存失败，原设置保持不变。"
                }
                _ => "设置操作失败；没有修改现有文件或设置。",
            }
            .to_owned()
        } else {
            error.to_owned()
        };
        if let Some(view) = &self.transfer_dialog {
            view.update(cx, |v, cx| {
                v.sync_snapshot(self.transfer_snapshot.clone(), cx);
                v.clear_submit_guard(cx);
            });
        }
        cx.notify();
    }

    fn transfer_intent(
        &mut self,
        intent: TransferIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.transfer_snapshot.open || self.transfer_snapshot.busy {
            return;
        }
        // Accept only the currently acknowledged category selection, never
        // a stale queued confirmation from an earlier component snapshot.
        if let TransferIntent::RequestExport(ids)
        | TransferIntent::RequestApplyImport(ids)
        | TransferIntent::RequestReset(ids) = &intent
            && ids != &self.transfer_snapshot.selected_ids
        {
            self.transfer_error("selection changed; confirm again", cx);
            return;
        }
        match intent {
            TransferIntent::ToggleCategory(id) => {
                if !self.transfer_snapshot.categories.iter().any(|c| c.id == id) {
                    return;
                }
                if self.transfer_snapshot.selected_ids.contains(&id) {
                    self.transfer_snapshot.selected_ids.retain(|s| s != &id);
                } else {
                    self.transfer_snapshot.selected_ids.push(id);
                }
                self.transfer_snapshot.selected_ids =
                    super::original_transfer_dialog::model::sanitize_selected_ids(
                        &self.transfer_snapshot.categories,
                        &self.transfer_snapshot.selected_ids,
                    );
                self.transfer_snapshot.error.clear();
            }
            TransferIntent::Cancel => {
                self.transfer_snapshot.open = false;
                self.transfer_pending = None;
                self.modal_focus.focus(window, cx);
            }
            TransferIntent::RequestExport(ids)
                if self.transfer_snapshot.operation == TransferOperation::Export =>
            {
                let settings_snapshot = self.settings.read(cx).clone();
                let font_available = settings_snapshot.interface.font_family == "SystemDefault"
                    || cx
                        .try_global::<meliora_ui_core::ui_font::UiFontCatalog>()
                        .is_some_and(|catalog| {
                            catalog.is_choice(&settings_snapshot.interface.font_family)
                        });
                let include_playlists = ids.iter().any(|id| id == transfer::CATEGORY_PLAYLISTS);
                let start = directories::UserDirs::new()
                    .map(|d| d.document_dir().unwrap_or(d.home_dir()).to_path_buf());
                let Some(start) = start else {
                    self.transfer_error("No document directory", cx);
                    return;
                };
                if !include_playlists {
                    let bytes = match transfer::export_bytes_with_playlists(
                        &settings_snapshot,
                        &ids,
                        font_available,
                        None,
                    ) {
                        Ok(b) => b,
                        Err(e) => {
                            self.transfer_error(e, cx);
                            return;
                        }
                    };
                    self.transfer_snapshot.busy = true;
                    let profile = cx.global::<SettingsGlobal>().path.clone();
                    let future = cx.prompt_for_new_path(&start, Some("ListenFree-settings.json"));
                    cx.spawn(async move |this, cx| {
                        let result = match future.await {
                            Ok(Ok(Some(path))) => meliora_core::RUNTIME
                                .spawn_blocking(move || {
                                    transfer::export_file_checked(&path, &bytes, &profile)
                                })
                                .await
                                .ok()
                                .or(Some(Err("backup I/O failed"))),
                            Ok(Ok(None)) => None,
                            _ => {
                                let _ = this.update(cx, |this, cx| {
                                    this.begin_manual_transfer(ManualTransfer::Export(bytes), cx)
                                });
                                return;
                            }
                        };
                        let _ = this.update(cx, |this, cx| {
                            this.transfer_snapshot.busy = false;
                            match result {
                                Some(Ok(())) => {
                                    this.transfer_snapshot.open = false;
                                    this.transfer_notice = L(
                                        "已导出所选分类中已接入的设置。",
                                        "Exported implemented settings in selected categories.",
                                    )
                                    .get(zh(this.settings.read(cx)))
                                    .into();
                                }
                                Some(Err(e)) => {
                                    this.transfer_error(e, cx);
                                    return;
                                }
                                None => {
                                    if let Some(view) = &this.transfer_dialog {
                                        view.update(cx, |v, cx| {
                                            v.sync_snapshot(this.transfer_snapshot.clone(), cx);
                                            v.clear_submit_guard(cx);
                                        });
                                    }
                                }
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                } else {
                    self.transfer_snapshot.busy = true;
                    let pool = cx.global::<Pool>().0.clone();
                    let profile = cx.global::<SettingsGlobal>().path.clone();
                    let future = cx.prompt_for_new_path(&start, Some("ListenFree-backup.json"));
                    cx.spawn(async move |this, cx| {
                        let playlists = match meliora_core::RUNTIME
                            .spawn(async move { transfer::collect_playlists(&pool).await })
                            .await
                        {
                            Ok(Ok(list)) => list,
                            _ => {
                                let _ = this.update(cx, |this, cx| {
                                    this.transfer_error("cannot read playlists", cx);
                                });
                                return;
                            }
                        };
                        let bytes = match transfer::export_bytes_with_playlists(
                            &settings_snapshot,
                            &ids,
                            font_available,
                            Some(&playlists),
                        ) {
                            Ok(b) => b,
                            Err(e) => {
                                let _ = this.update(cx, |this, cx| this.transfer_error(e, cx));
                                return;
                            }
                        };
                        let result = match future.await {
                            Ok(Ok(Some(path))) => meliora_core::RUNTIME
                                .spawn_blocking(move || {
                                    transfer::export_file_checked(&path, &bytes, &profile)
                                })
                                .await
                                .ok()
                                .or(Some(Err("backup I/O failed"))),
                            Ok(Ok(None)) => None,
                            _ => {
                                let _ = this.update(cx, |this, cx| {
                                    this.begin_manual_transfer(ManualTransfer::Export(bytes), cx)
                                });
                                return;
                            }
                        };
                        let _ = this.update(cx, |this, cx| {
                            this.transfer_snapshot.busy = false;
                            match result {
                                Some(Ok(())) => {
                                    this.transfer_snapshot.open = false;
                                    this.transfer_notice = L(
                                        "已导出所选分类（包含歌单）。",
                                        "Exported selected categories (including playlists).",
                                    )
                                    .get(zh(this.settings.read(cx)))
                                    .into();
                                }
                                Some(Err(e)) => {
                                    this.transfer_error(e, cx);
                                    return;
                                }
                                None => {
                                    if let Some(view) = &this.transfer_dialog {
                                        view.update(cx, |v, cx| {
                                            v.sync_snapshot(this.transfer_snapshot.clone(), cx);
                                            v.clear_submit_guard(cx);
                                        });
                                    }
                                }
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
            TransferIntent::RequestApplyImport(ids)
                if self.transfer_snapshot.operation == TransferOperation::Import =>
            {
                self.apply_transfer(true, ids, window, cx);
            }
            TransferIntent::RequestReset(ids)
                if self.transfer_snapshot.operation == TransferOperation::Reset =>
            {
                self.apply_transfer(false, ids, window, cx);
            }
            _ => return,
        }
        // Acknowledge each ordered intent before another queued input can see
        // stale model state (not only in the parent's next render).
        if let Some(view) = &self.transfer_dialog {
            view.update(cx, |v, cx| {
                v.sync_snapshot(self.transfer_snapshot.clone(), cx)
            });
        }
        cx.notify();
    }
    fn apply_transfer(
        &mut self,
        importing: bool,
        ids: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chinese = zh(self.settings.read(cx));
        if scanning(cx.global::<Models>().scan_state.read(cx)) {
            self.transfer_error("Stop library scanning before applying settings", cx);
            return;
        }
        let current = self.settings.read(cx).clone();
        if importing {
            let Some(pending) = self.transfer_pending.as_ref() else {
                self.transfer_error("no import preview", cx);
                return;
            };
            let create_device_paths = current.interface.backup_device_path_handling == "Create";
            let device_paths_to_restore = if create_device_paths {
                pending.device_paths_for(&ids)
            } else {
                None
            };
            let playlists_to_restore = pending.playlists_for(&ids);
            let has_settings = pending.has_settings_for(&ids);
            if !has_settings && playlists_to_restore.is_none() && device_paths_to_restore.is_none()
            {
                self.transfer_error("no implemented settings in selection", cx);
                return;
            }
            let base_next = if has_settings {
                match pending.apply(&current, &ids) {
                    Ok(next) => next,
                    Err(e) => {
                        self.transfer_error(e, cx);
                        return;
                    }
                }
            } else {
                current.clone()
            };
            if device_paths_to_restore.is_none() && playlists_to_restore.is_none() {
                if meliora_settings::replace_settings_confirmed(cx, base_next).is_err() {
                    self.transfer_error("Settings save failed; original settings retained", cx);
                    return;
                }
                self.transfer_snapshot.open = false;
                self.transfer_pending = None;
                self.transfer_notice = L(
                    "已应用所选分类中已接入的设置；其他设置未改动。",
                    "Applied implemented settings in selected categories; other settings unchanged.",
                )
                .get(chinese)
                .into();
                self.modal_focus.focus(window, cx);
                return;
            }
            self.transfer_snapshot.busy = true;
            let pool = cx.global::<Pool>().0.clone();
            let tracker = cx.global::<Models>().playlist_tracker.clone();
            let ids_for_dp = ids.clone();
            cx.spawn(async move |this, cx| {
                let mut next = base_next;
                let mut library_changed = false;
                let mut applied_device_paths = false;
                if let Some(dp) = device_paths_to_restore {
                    if let Ok((scan_paths, dl_dir)) = meliora_core::RUNTIME
                        .spawn_blocking(move || transfer::resolve_device_paths(&dp, &ids_for_dp, true))
                        .await
                    {
                        if !scan_paths.is_empty() || dl_dir.is_some() {
                            library_changed = transfer::apply_resolved_device_paths(
                                &mut next,
                                scan_paths,
                                dl_dir,
                            );
                            applied_device_paths = true;
                        }
                    }
                }
                if has_settings || applied_device_paths {
                    let saved = cx.update(|cx| {
                        let ok = meliora_settings::replace_settings_confirmed(cx, next).is_ok();
                        if ok && library_changed {
                            cx.global::<ScanInterface>().scan();
                        }
                        ok
                    });
                    if !saved {
                        let _ = this.update(cx, |this, cx| {
                            this.transfer_error(
                                "Settings save failed; original settings retained",
                                cx,
                            );
                        });
                        return;
                    }
                }
                if let Some(entries) = playlists_to_restore {
                    let result = meliora_core::RUNTIME
                        .spawn(async move { transfer::restore_playlists(&pool, &entries).await })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.transfer_snapshot.busy = false;
                        match result {
                            Ok(Ok(touched)) => {
                                this.transfer_snapshot.open = false;
                                this.transfer_pending = None;
                                this.transfer_notice = L(
                                    "已导入所选设置与歌单。",
                                    "Imported selected settings and playlists.",
                                )
                                .get(zh(this.settings.read(cx)))
                                .into();
                                if !touched.is_empty() {
                                    for id in touched {
                                        meliora_library::playlist::announce_playlist_update(
                                            &tracker, cx, id,
                                        );
                                    }
                                }
                            }
                            _ => {
                                this.transfer_error("cannot restore playlists", cx);
                                return;
                            }
                        }
                        cx.notify();
                    });
                    return;
                }
                let _ = this.update(cx, |this, cx| {
                    this.transfer_snapshot.busy = false;
                    this.transfer_snapshot.open = false;
                    this.transfer_pending = None;
                    this.transfer_notice = L(
                        "已导入所选设置与本机路径。",
                        "Imported selected settings and device paths.",
                    )
                    .get(zh(this.settings.read(cx)))
                    .into();
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        let next = if self.transfer_snapshot.operation == TransferOperation::Reset {
            transfer::reset(&current, &ids)
        } else {
            return;
        };
        match next {
            Ok(next) => match meliora_settings::replace_settings_confirmed(cx, next) {
                Ok(()) => {
                    self.transfer_snapshot.open = false;
                    self.transfer_pending = None;
                    self.transfer_notice=L("已应用所选分类中已接入的设置；其他设置未改动。","Applied implemented settings in selected categories; other settings unchanged.").get(chinese).into();
                    self.modal_focus.focus(window, cx);
                }
                Err(_) => {
                    self.transfer_error("Settings save failed; original settings retained", cx);
                    return;
                }
            },
            Err(e) => {
                self.transfer_error(e, cx);
                return;
            }
        }
    }

    fn choose_background_image(&mut self, cx: &mut Context<Self>) {
        self.background_picker_generation=self.background_picker_generation.wrapping_add(1);
        let generation=self.background_picker_generation;
        let prompt=L("选择图片","Choose image").get(zh(self.settings.read(cx)));
        let future=cx.prompt_for_paths(PathPromptOptions{files:true,directories:false,multiple:false,prompt:Some(prompt.into())});
        cx.spawn(async move |owner,cx| {
            let paths=match future.await {
                Ok(Ok(Some(paths)))=>paths,
                Ok(Ok(None))=>return,
                _=>{let _=owner.update(cx,|this,cx| {
                    if this.background_picker_generation!=generation{return;}
                    this.background_image_notice=L("当前系统无法打开图片选择器。","Unable to open the system image picker.").get(zh(this.settings.read(cx))).into();cx.notify();
                });return;}
            };
            let Some(path)=paths.into_iter().next() else{return;};
            let checked=meliora_core::RUNTIME.spawn_blocking(move|| {
                path.to_str()?;
                super::super::custom_background::decode_selected_image(&path).ok()?;
                Some(path)
            }).await.ok().flatten();
            let _=owner.update(cx,|this,cx|{
                if this.background_picker_generation!=generation{return;}
                let chinese=zh(this.settings.read(cx));
                let Some(path)=checked else {
                    this.background_image_notice=L("无法读取图片，请选择有效的 JPG、PNG、WebP 或 BMP 文件。","Unable to read image; select a valid JPG, PNG, WebP or BMP.").get(chinese).into();
                    cx.notify();return;
                };
                this.background_image_notice.clear();
                super::super::custom_background::invalidate_image();
                save(cx,|s| {s.interface.background_image_path=Some(path);s.interface.background_mode=BackgroundMode::Image;});
                cx.refresh_windows();cx.notify();
            });
        }).detach();
    }
    #[cfg(windows)]
    fn choose_background_video(&mut self,cx:&mut Context<Self>){
        self.background_picker_generation=self.background_picker_generation.wrapping_add(1);
        let generation=self.background_picker_generation;
        let prompt=L("选择背景视频","Choose background video").get(zh(self.settings.read(cx)));
        let future=cx.prompt_for_paths(PathPromptOptions{files:true,directories:false,multiple:false,prompt:Some(prompt.into())});
        cx.spawn(async move|owner,cx|{
            let paths=match future.await{Ok(Ok(Some(paths)))=>paths,Ok(Ok(None))=>return,_=>{
                let _=owner.update(cx,|this,cx|{if this.background_picker_generation==generation{this.background_video_notice=L("无法打开视频选择器。","Unable to open video picker.").get(zh(this.settings.read(cx))).into();cx.notify();}});return;
            }};let Some(path)=paths.into_iter().next()else{return;};
            let checked=meliora_core::RUNTIME.spawn_blocking(move||crate::ui::background_media::resolve_video(&path).map(|_|path)).await;
            let _=owner.update(cx,|this,cx|{
                if this.background_picker_generation!=generation||this.settings.read(cx).interface.background_mode!=BackgroundMode::Video{return;}
                match checked{Ok(Ok(path))=>{this.background_video_notice.clear();crate::ui::global_video::invalidate();save(cx,|s|s.interface.background_video_path=Some(path));cx.refresh_windows();},Ok(Err(error))=>this.background_video_notice=error,_=>this.background_video_notice=L("无法读取视频。","Unable to read video.").get(zh(this.settings.read(cx))).into()};cx.notify();
            });
        }).detach();
    }
    #[cfg(windows)]
    fn open_wallpaper_picker(&mut self,cx:&mut Context<Self>){
        use crate::ui::wallpaper_picker::{WallpaperPicker,Intent};
        if self.wallpaper_picker.is_some(){return;}
        let s=self.settings.read(cx);let selected=s.interface.background_wallpaper_path.clone();let folder=s.interface.background_wallpaper_folder.clone();let chinese=zh(s);
        let picker=cx.new(|cx|WallpaperPicker::new(selected,folder,chinese,cx));
        cx.subscribe(&picker,|this,_,intent:&Intent,cx|{match intent{
            Intent::Selected(project)=>{if this.settings.read(cx).interface.background_mode==BackgroundMode::Wallpaper{crate::ui::global_video::invalidate();crate::ui::custom_background::invalidate_image();save(cx,|s|s.interface.background_wallpaper_path=Some(project.clone()));cx.refresh_windows();}},
            Intent::Folder(path)=>{if this.settings.read(cx).interface.background_mode==BackgroundMode::Wallpaper{save(cx,|s|s.interface.background_wallpaper_folder=Some(path.clone()));}},
            Intent::Close=>{this.wallpaper_picker=None;this.wallpaper_restore_focus=true;},
        }cx.notify();}).detach();
        self.wallpaper_picker=Some(picker);cx.notify();
    }
    fn clear_saved_collections(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if self.clear_collections_pending{return;}
        let chinese=zh(self.settings.read(cx));
        self.clear_collections_pending=true;cx.notify();
        let title=L("清空歌单","Clear saved playlists").get(chinese);
        let detail=L("确定清空所有本地创建和收藏的歌单（包括喜欢的歌曲）？不会删除音乐文件、电台收藏、播放队列或远端歌单。",
            "Clear all locally created and saved playlists, including liked songs? Music files, radio favorites, the playback queue and remote playlists are preserved.").get(chinese);
        let reply=window.prompt(gpui::PromptLevel::Warning,title,Some(detail),&[
            gpui::PromptButton::cancel(L("取消","Cancel").get(chinese)),
            gpui::PromptButton::new(L("清空","Clear").get(chinese)),
        ],cx);
        cx.spawn(async move|owner,cx|{
            if !matches!(reply.await,Ok(1)){
                let _=owner.update(cx,|this,cx|{this.clear_collections_pending=false;cx.notify();});
                return;
            }
            let pool=cx.update(|cx|{
                let busy=crate::ui::library::local_favorites::collection_mutation_busy(cx);
                #[cfg(feature="online_sources")]
                let busy=busy||crate::ui::library::mixed_catalog::collection_mutation_busy(cx)
                    ||crate::ui::library::saved_catalog::collection_mutation_busy(cx);
                if busy {
                    meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
                        L("请先等当前收藏操作完成，再清空歌单。","Wait for the current collection operation to finish, then try again.").get(chinese).into()));
                    None
                } else{Some(cx.global::<Pool>().0.clone())}
            });
            if let Some(pool)=pool{
                let result=meliora_core::RUNTIME.spawn(async move{
                    meliora_library::db::clear_saved_collections(&pool).await
                }).await;
                cx.update(|cx|match result{
                    Ok(Ok(removed))=>{
                        let removed:std::collections::HashSet<_>=removed.into_iter().collect();
                        let models=cx.global::<Models>();
                        let navigation=models.switcher_model.clone();
                        let sorts=models.playlist_sort_methods.clone();
                        let tracker=models.playlist_tracker.clone();
                        sorts.update(cx,|sorts,_|sorts.retain(|id,_|!removed.contains(id)));
                        use crate::ui::library::ViewSwitchMessage;
                        navigation.update(cx,|nav,cx|{
                            let before=nav.current();
                            nav.retain(|route|!matches!(route,ViewSwitchMessage::Playlist(id) if removed.contains(id)));
                            if matches!(nav.current(),ViewSwitchMessage::Playlist(id) if removed.contains(&id)){
                                cx.emit(ViewSwitchMessage::MyLists);
                            }else if before!=nav.current(){cx.emit(ViewSwitchMessage::Refresh);}
                            cx.notify();
                        });
                        // A single database commit, a single notification:
                        // every view reloads the emptied collection snapshot.
                        tracker.update(cx,|_,cx|cx.emit(crate::ui::models::PlaylistEvent::SavedCollectionsCleared));
                        meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
                            L("歌单收藏已清空","Saved playlists cleared").get(chinese).into()));
                    },
                    other=>{
                        tracing::warn!(?other,"saved collection clear failed");
                        meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::warning(
                            L("未能清空歌单收藏，未完成的修改已回滚。","Could not clear saved playlists; incomplete changes were rolled back.").get(chinese).into()));
                    }
                });
            }
            let _=owner.update(cx,|this,cx|{this.clear_collections_pending=false;cx.notify();});
        }).detach();
    }

    fn clear_library_index(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.clear_index_pending {
            return;
        }
        let chinese = zh(self.settings.read(cx));
        if scanning(cx.global::<Models>().scan_state.read(cx)) {
            meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
                L(
                    "请先等待或停止资料库扫描，再清空索引。",
                    "Wait for or stop library scanning before clearing the index.",
                )
                .get(chinese)
                .into(),
            ));
            return;
        }
        self.clear_index_pending = true;
        cx.notify();
        let title = L("清空资料库索引", "Clear library index").get(chinese);
        let detail = L(
            "确定清空所有本地歌曲、专辑和艺术家索引？不会删除磁盘上的音乐文件或已配置的音乐目录，稍后可随时重新扫描。",
            "Clear all locally indexed tracks, albums and artists? Music files on disk and configured music folders are preserved, and you can rescan anytime.",
        )
        .get(chinese);
        let reply = window.prompt(
            gpui::PromptLevel::Warning,
            title,
            Some(detail),
            &[
                gpui::PromptButton::cancel(L("取消", "Cancel").get(chinese)),
                gpui::PromptButton::new(L("清空", "Clear").get(chinese)),
            ],
            cx,
        );
        cx.spawn(async move |owner, cx| {
            if !matches!(reply.await, Ok(1)) {
                let _ = owner.update(cx, |this, cx| {
                    this.clear_index_pending = false;
                    cx.notify();
                });
                return;
            }
            let acquired = cx.update(|cx| {
                let Some(permit) = cx.global::<ScanInterface>().try_begin_maintenance() else {
                    meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
                        L(
                            "资料库正在执行扫描或维护任务，请稍后再试。",
                            "A library scan or maintenance task is in progress; please try again shortly.",
                        )
                        .get(chinese)
                        .into(),
                    ));
                    return None;
                };
                Some((permit, cx.global::<Pool>().0.clone()))
            });
            if let Some((permit, pool)) = acquired {
                let result = meliora_core::RUNTIME
                    .spawn(async move {
                        let _permit = permit;
                        let res = meliora_library::db::clear_library_index(&pool).await;
                        if res.is_ok() {
                            let data_dir = meliora_core::paths::data_dir();
                            let _ = tokio::fs::remove_file(data_dir.join("scan_record.hsr")).await;
                            let _ = tokio::fs::remove_file(
                                data_dir.join("scan_record_checkpoint.hsr"),
                            )
                            .await;
                        }
                        res
                    })
                    .await;
                cx.update(|cx| match result {
                    Ok(Ok(())) => {
                        let models = cx.global::<Models>();
                        let album_cache = models.album_cache.clone();
                        let available_albums = models.available_albums.clone();
                        let available_artists = models.available_artists.clone();
                        let available_tracks = models.available_tracks.clone();
                        let navigation = models.switcher_model.clone();
                        album_cache.update(cx, |cache, cx| {
                            cache.clear();
                            cx.notify();
                        });
                        let empty = std::sync::Arc::new(rustc_hash::FxHashSet::default());
                        available_albums.update(cx, |slot, cx| {
                            *slot = Some(empty.clone());
                            cx.notify();
                        });
                        available_artists.update(cx, |slot, cx| {
                            *slot = Some(empty.clone());
                            cx.notify();
                        });
                        available_tracks.update(cx, |slot, cx| {
                            *slot = Some(empty);
                            cx.notify();
                        });
                        meliora_ui_core::assets::db::clear_shrunk_thumb_cache();
                        meliora_ui_core::components::managed_image::invalidate_local_artwork();
                        use crate::ui::library::ViewSwitchMessage;
                        navigation.update(cx, |nav, cx| {
                            let before = nav.current();
                            nav.retain(|route| {
                                !matches!(
                                    route,
                                    ViewSwitchMessage::Release(..) | ViewSwitchMessage::Artist(_)
                                )
                            });
                            if before != nav.current() {
                                cx.emit(ViewSwitchMessage::Refresh);
                            }
                            cx.notify();
                        });
                        cx.global::<ScanInterface>()
                            .publish_index_merge(vec![crate::ui::models::LIKED_SONGS_PLAYLIST_ID]);
                        cx.refresh_windows();
                        meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
                            L("资料库索引已清空", "Library index cleared")
                                .get(chinese)
                                .into(),
                        ));
                    }
                    other => {
                        tracing::warn!(?other, "library index clear failed");
                        meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::warning(
                            L(
                                "未能清空资料库索引，未完成的修改已回滚。",
                                "Could not clear library index; incomplete changes were rolled back.",
                            )
                            .get(chinese)
                            .into(),
                        ));
                    }
                });
            }
            let _ = owner.update(cx, |this, cx| {
                this.clear_index_pending = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        if self.update_check_busy {
            return;
        }
        let chinese = zh(self.settings.read(cx));
        #[cfg(not(any(feature = "online", feature = "online_sources")))]
        {
            let msg: String = L(
                "当前离线构建未启用联网检查，请打开下载页面查看最新版本。",
                "Network update checks are not enabled in this offline build; open the download page instead.",
            )
            .get(chinese)
            .into();
            self.update_check_notice = msg.clone();
            meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(msg.into()));
            cx.notify();
        }
        #[cfg(any(feature = "online", feature = "online_sources"))]
        {
            self.update_check_busy = true;
            self.update_check_notice =
                L("正在检查 GitHub 最新版本…", "Checking GitHub for updates…")
                    .get(chinese)
                    .into();
            cx.notify();

            enum UpdateCheckOutcome {
                Available { tag: String },
                UpToDate { tag: String },
                NoReleaseWithCommit { short_sha: String },
                NoRelease,
                HttpError(u16),
                NetworkError,
            }

            fn parse_semver_triple(raw: &str) -> Option<(u64, u64, u64)> {
                let trimmed = raw.trim().trim_start_matches(['v', 'V']);
                let core = trimmed.split(['-', '+', ' ']).next()?;
                let mut parts = core.split('.');
                let major = parts.next()?.parse().ok()?;
                let minor = parts.next()?.parse().ok()?;
                let patch = parts.next().unwrap_or("0").parse().ok()?;
                Some((major, minor, patch))
            }

            cx.spawn(async move |owner, cx| {
                let outcome = meliora_core::RUNTIME
                    .spawn(async move {
                        let Ok(client) = zed_reqwest::Client::builder()
                            .connect_timeout(std::time::Duration::from_secs(6))
                            .timeout(std::time::Duration::from_secs(10))
                            .user_agent(concat!("ListenFree-Next/", env!("CARGO_PKG_VERSION")))
                            .build()
                        else {
                            return UpdateCheckOutcome::NetworkError;
                        };
                        let current_ver = parse_semver_triple(env!("CARGO_PKG_VERSION"));
                        let release_url =
                            "https://api.github.com/repos/Tabris-Ayanami/ListenFree-Next/releases/latest";
                        let resp = match client
                            .get(release_url)
                            .header("Accept", "application/vnd.github+json")
                            .send()
                            .await
                        {
                            Ok(resp) => resp,
                            Err(_) => return UpdateCheckOutcome::NetworkError,
                        };
                        if resp.status().is_success() {
                            let Ok(json) = resp.json::<serde_json::Value>().await else {
                                return UpdateCheckOutcome::NetworkError;
                            };
                            let Some(tag) = json
                                .get("tag_name")
                                .and_then(serde_json::Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned)
                            else {
                                return UpdateCheckOutcome::NoRelease;
                            };
                            let is_newer = match (parse_semver_triple(&tag), current_ver) {
                                (Some(latest), Some(cur)) => latest > cur,
                                _ => tag.trim_start_matches(['v', 'V']) != env!("CARGO_PKG_VERSION"),
                            };
                            return if is_newer {
                                UpdateCheckOutcome::Available { tag }
                            } else {
                                UpdateCheckOutcome::UpToDate { tag }
                            };
                        }
                        if resp.status() != zed_reqwest::StatusCode::NOT_FOUND {
                            return UpdateCheckOutcome::HttpError(resp.status().as_u16());
                        }
                        // No formal Release published yet: try latest tag, then latest commit.
                        if let Ok(tags_resp) = client
                            .get("https://api.github.com/repos/Tabris-Ayanami/ListenFree-Next/tags?per_page=1")
                            .header("Accept", "application/vnd.github+json")
                            .send()
                            .await
                            && tags_resp.status().is_success()
                            && let Ok(serde_json::Value::Array(arr)) =
                                tags_resp.json::<serde_json::Value>().await
                            && let Some(tag) = arr
                                .first()
                                .and_then(|v| v.get("name"))
                                .and_then(serde_json::Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned)
                        {
                            let is_newer = match (parse_semver_triple(&tag), current_ver) {
                                (Some(latest), Some(cur)) => latest > cur,
                                _ => false,
                            };
                            return if is_newer {
                                UpdateCheckOutcome::Available { tag }
                            } else {
                                UpdateCheckOutcome::UpToDate { tag }
                            };
                        }
                        if let Ok(commits_resp) = client
                            .get("https://api.github.com/repos/Tabris-Ayanami/ListenFree-Next/commits?per_page=1")
                            .header("Accept", "application/vnd.github+json")
                            .send()
                            .await
                            && commits_resp.status().is_success()
                            && let Ok(serde_json::Value::Array(arr)) =
                                commits_resp.json::<serde_json::Value>().await
                            && let Some(sha) = arr
                                .first()
                                .and_then(|v| v.get("sha"))
                                .and_then(serde_json::Value::as_str)
                                .filter(|s| s.len() >= 7)
                        {
                            return UpdateCheckOutcome::NoReleaseWithCommit {
                                short_sha: sha[..7].to_owned(),
                            };
                        }
                        UpdateCheckOutcome::NoRelease
                    })
                    .await
                    .unwrap_or(UpdateCheckOutcome::NetworkError);

                let _ = owner.update(cx, |this, cx| {
                    this.update_check_busy = false;
                    let chinese = zh(this.settings.read(cx));
                    let (msg, is_warning) = match outcome {
                        UpdateCheckOutcome::Available { tag } => (
                            if chinese {
                                format!(
                                    "发现新版本 {tag}（当前 {}），可点击下方打开下载页面获取。",
                                    crate::VERSION_STRING
                                )
                            } else {
                                format!(
                                    "New version {tag} available (current {}); open the download page below.",
                                    crate::VERSION_STRING
                                )
                            },
                            false,
                        ),
                        UpdateCheckOutcome::UpToDate { tag } => (
                            if chinese {
                                format!("已是最新（当前 {}，最新 {tag}）。", crate::VERSION_STRING)
                            } else {
                                format!("Up to date (current {}, latest {tag}).", crate::VERSION_STRING)
                            },
                            false,
                        ),
                        UpdateCheckOutcome::NoReleaseWithCommit { short_sha } => {
                            let same_commit = crate::VERSION_STRING.contains(&short_sha);
                            (
                                if chinese {
                                    if same_commit {
                                        format!(
                                            "未发布正式 Release；当前已是最新提交 {short_sha}（{}）。",
                                            crate::VERSION_STRING
                                        )
                                    } else {
                                        format!(
                                            "未发布正式 Release；当前 {}，仓库最新提交 {short_sha}。",
                                            crate::VERSION_STRING
                                        )
                                    }
                                } else if same_commit {
                                    format!(
                                        "No formal release published; already on latest commit {short_sha} ({}).",
                                        crate::VERSION_STRING
                                    )
                                } else {
                                    format!(
                                        "No formal release published; current {}, latest commit {short_sha}.",
                                        crate::VERSION_STRING
                                    )
                                },
                                false,
                            )
                        }
                        UpdateCheckOutcome::NoRelease => (
                            if chinese {
                                format!("仓库暂未发布正式 Release（当前 {}）。", crate::VERSION_STRING)
                            } else {
                                format!("No formal release published yet (current {}).", crate::VERSION_STRING)
                            },
                            false,
                        ),
                        UpdateCheckOutcome::HttpError(code) => (
                            if chinese {
                                format!("检查更新失败（GitHub 返回 HTTP {code}），请稍后重试。")
                            } else {
                                format!("Update check failed (GitHub HTTP {code}); try again later.")
                            },
                            true,
                        ),
                        UpdateCheckOutcome::NetworkError => (
                            if chinese {
                                "检查更新失败：无法连接 GitHub，请检查网络后重试。".into()
                            } else {
                                "Update check failed: could not reach GitHub; check your network and retry.".into()
                            },
                            true,
                        ),
                    };
                    this.update_check_notice = msg.clone();
                    let toast = if is_warning {
                        meliora_core::toasts::Toast::warning(msg.into())
                    } else {
                        meliora_core::toasts::Toast::info(msg.into())
                    };
                    meliora_core::toasts::emit_toast(toast);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn action(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            #[cfg(feature="online_sources")]
            "download.folder"=>{
                let future=cx.prompt_for_paths(PathPromptOptions{files:false,directories:true,multiple:false,prompt:Some("选择下载目录 / Choose download folder".into())});
                cx.spawn(async move|_,cx|{
                    let Ok(Ok(Some(paths)))=future.await else{return;};
                    let Some(path)=paths.into_iter().next().filter(|p|p.is_absolute())else{return;};
                    let selected=meliora_core::RUNTIME.spawn_blocking(move||path.canonicalize().ok().filter(|p|p.is_dir())).await.ok().flatten();
                    if let Some(path)=selected{cx.update(|cx|save(cx,|s|s.download.folder=Some(path)));}
                }).detach();
            }
            "about.licenses" => super::original_licenses::open(zh(self.settings.read(cx)),cx),
            "cache.resources.clear" => {
                // Only re-creatable decoded UI resources and disk caches (MV,
                // dynamic covers, artist visuals). The existing reference/age
                // gate retires GPU tiles after they are no longer drawable,
                // not in the middle of a frame.
                crate::ui::components::managed_image::render_cache_shrink(0);
                crate::ui::components::managed_image::backdrop_cache_shrink(0);
                meliora_ui_core::assets::db::clear_shrunk_thumb_cache();
                let data_dir = meliora_core::paths::data_dir();
                let cache_dirs = [
                    data_dir.join("cache").join("mv"),
                    data_dir.join("cache").join("artist_visuals"),
                    data_dir.join("cache").join("dynamic_covers"),
                ];
                meliora_core::RUNTIME.spawn(async move {
                    for dir in cache_dirs {
                        if let Ok(mut entries) = tokio::fs::read_dir(&dir).await {
                            while let Ok(Some(entry)) = entries.next_entry().await {
                                let path = entry.path();
                                let is_dir = entry
                                    .file_type()
                                    .await
                                    .is_ok_and(|ft| ft.is_dir());
                                if is_dir {
                                    let _ = tokio::fs::remove_dir_all(&path).await;
                                } else {
                                    let _ = tokio::fs::remove_file(&path).await;
                                }
                            }
                        }
                    }
                });
                meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
                    L(
                        "已清理封面、MV、动态视觉与界面资源缓存",
                        "Cleared artwork, MV, visual and interface resource caches",
                    )
                    .get(zh(self.settings.read(cx)))
                    .into(),
                ));
            }
            "library.clearIndex" => self.clear_library_index(window, cx),
            "playlist.clearSavedLists"=>self.clear_saved_collections(window,cx),
            "settingsBackup.export"=>self.open_transfer(TransferOperation::Export,cx),
            "settingsBackup.import"=>self.open_transfer(TransferOperation::Import,cx),
            "settings.resetDefaults"=>self.open_transfer(TransferOperation::Reset,cx),
            "library.analyzeDuplicates"=>{
                if self.duplicate_analysis.as_ref().is_none_or(|view|!view.read(cx).is_open()){
                    self.duplicate_analysis=Some(super::duplicate_analysis::DuplicateAnalysis::new(cx));
                    cx.notify();
                }
            }
            "library.addFolder" => self.add_folder(cx),
            "library.rescan" => {
                let state = cx.global::<Models>().scan_state.read(cx);
                let scanner = cx.global::<ScanInterface>();
                if scanning(state) {
                    scanner.stop()
                } else {
                    scanner.restore_excluded_and_scan(true)
                }
            }
            "background.chooseImage" if self.settings.read(cx).interface.background_mode==BackgroundMode::Image => self.choose_background_image(cx),
            #[cfg(windows)]
            "background.chooseVideo" if self.settings.read(cx).interface.background_mode==BackgroundMode::Video => self.choose_background_video(cx),
            #[cfg(windows)]
            "background.chooseWallpaper" if self.settings.read(cx).interface.background_mode==BackgroundMode::Wallpaper => {self.wallpaper_button_focus.focus(window,cx);self.open_wallpaper_picker(cx);},
            "background.chooseColor" if self.settings.read(cx).interface.background_mode==BackgroundMode::Color => {
                self.color_button_focus.focus(window,cx);
                self.color_picker_open=true;cx.notify();
            }
            "source.manage" => {
                if self.source.is_none() {
                    let source = SourceSettings::new(cx);
                    cx.observe(&source, |_, _, cx| cx.notify()).detach();
                    self.source = Some(source);
                }
                if let Some(source)=self.source.as_ref() {
                    source.update(cx, |view,cx| view.open_manager(window,cx));
                }
                cx.notify();
            }
            "diagnostics.copy" => cx.defer(|cx| {
                cx.dispatch_action(&crate::ui::troubleshooting::CopyTroubleshootingInfo)
            }),
            "updates.checkManually" => self.check_for_updates(cx),
            "updates.openReleasePage" => {
                cx.open_url("https://github.com/Tabris-Ayanami/ListenFree-Next/releases")
            }
            _ => {}
        }
    }
    fn slider_control(
        &mut self, kind: OriginalSliderKind, s: &Settings, p: SettingsShellPalette,
        window: &mut Window, cx: &mut Context<Self>,
    ) -> AnyElement {
        let background = BackgroundType::from_setting_str(s.interface.background_mode.setting_value());
        let main_width = cx.global::<Models>().window_information.read(cx).as_ref()
            .map(|info| f32::from(info.size.width)).unwrap_or_else(|| f32::from(window.viewport_size().width));
        let mut snapshot = OriginalSliderSnapshot::original_default(
            kind, background, Some(f64::from(main_width)), p.is_dark,
        );
        snapshot.reduced_motion = s.interface.reduced_motion;
        snapshot.bright_motion_style = s.interface.motion_style.is_bright();
        if kind == OriginalSliderKind::LyricTextSize {
            snapshot.value = f64::from(s.interface.lyric_display_options().text_size_px);
        } else if kind == OriginalSliderKind::LyricBlurStrength {
            let display = s.interface.lyric_display_options();
            snapshot.value = f64::from(display.inactive_blur_strength);
            snapshot.host_enabled = display.inactive_blur;
        } else if kind == OriginalSliderKind::BackgroundMask {
            snapshot.value = f64::from(s.interface.background_mask.min(100));
            snapshot.host_enabled = matches!(background, BackgroundType::Color | BackgroundType::AutoCover | BackgroundType::Image)||(cfg!(windows)&&matches!(background,BackgroundType::Video|BackgroundType::Wallpaper));
            if !snapshot.host_enabled { snapshot.unavailable_reason = Some(L("全局背景待接入", "Global background not implemented").get(zh(s)).into()); }
        } else if kind == OriginalSliderKind::BackgroundBlur && background == BackgroundType::AutoCover {
            snapshot.value = f64::from(s.interface.auto_background_blur_px(main_width));
            snapshot.host_enabled = true;
        } else if kind==OriginalSliderKind::BackgroundBlur && (background==BackgroundType::Image||(cfg!(windows)&&matches!(background,BackgroundType::Video|BackgroundType::Wallpaper))) {
            snapshot.value=f64::from(s.interface.background_blur_px.min(192));snapshot.host_enabled=true;
        } else {
            snapshot.host_enabled = false;
            snapshot.unavailable_reason = Some(if background == BackgroundType::Color { L("纯色无需模糊", "No blur for solid color") } else { L("全局背景待接入", "Global background not implemented") }.get(zh(s)).into());
        }
        let is_live = snapshot.host_enabled;
        let slider = self.sliders.entry(kind).or_insert_with(|| {
            let owner = cx.entity().downgrade();
            cx.new(|cx| {
                let mut slider = OriginalSlider::new(snapshot.clone(), cx);
                {
                    let slider_weak = cx.entity().downgrade();
                    slider.set_on_intent(std::rc::Rc::new(move |intent, _, cx| {
                        if matches!(intent, OriginalSliderIntent::InteractionEnded { .. }) {
                            let _ = owner.update(cx, |this, cx| {
                                let snapshot = this.settings.read(cx).clone();
                                save_settings(cx, &snapshot);
                                if matches!(kind,OriginalSliderKind::BackgroundMask|OriginalSliderKind::BackgroundBlur) {this.dirty_canvas=false;}
                            });
                            return;
                        }
                        let OriginalSliderIntent::ValueChanged { key, value, .. } = intent else { return };
                        let Ok((spec, dragging)) = slider_weak.read_with(cx, |slider, _|
                            (slider.snapshot().spec, slider.is_dragging())
                        ) else { return };
                        if spec.kind != kind || key != spec.key || !(spec.min..=spec.max).contains(&value) { return; }
                        let value = value.round() as u32;
                        let applied = owner.update(cx, |this, cx| {
                            let mode = this.settings.read(cx).interface.background_mode;
                            if kind==OriginalSliderKind::BackgroundMask && !(matches!(mode,BackgroundMode::Color|BackgroundMode::AutoCover|BackgroundMode::Image)||(cfg!(windows)&&matches!(mode,BackgroundMode::Video|BackgroundMode::Wallpaper))) {return false;}
                            if kind==OriginalSliderKind::BackgroundBlur && !(matches!((mode,key),(BackgroundMode::AutoCover,"background.autoBlurPx")|(BackgroundMode::Image,"background.blur"))||(cfg!(windows)&&matches!(mode,BackgroundMode::Video|BackgroundMode::Wallpaper)&&key=="background.blur")) {return false;}
                            let changed = this.settings.update(cx, |s, cx| {
                                match kind {
                                    OriginalSliderKind::LyricTextSize => {if s.interface.lyrics_text_size==value{return false;} s.interface.lyrics_text_size=value;},
                                    OriginalSliderKind::LyricBlurStrength => {
                                        if !s.interface.lyrics_inactive_blur || s.interface.lyrics_inactive_blur_strength == value {
                                            return false;
                                        }
                                        s.interface.lyrics_inactive_blur_strength = value;
                                    }
                                    OriginalSliderKind::BackgroundMask => {if u32::from(s.interface.background_mask)==value{return false;} s.interface.background_mask=value as u8;},
                                    OriginalSliderKind::BackgroundBlur => {if matches!(mode,BackgroundMode::Image|BackgroundMode::Video|BackgroundMode::Wallpaper) {if s.interface.background_blur_px==value as u16{return false;}s.interface.background_blur_px=value as u16;}else{if s.interface.background_auto_blur_px==Some(value as u16){return false;}s.interface.background_auto_blur_px=Some(value as u16);}},
                                }
                                cx.notify();
                                true
                            });
                            if changed {
                                if matches!(kind,OriginalSliderKind::BackgroundMask|OriginalSliderKind::BackgroundBlur) {this.dirty_canvas=true;}
                                if dragging { this.slider_save.schedule(&this.settings, cx); }
                                else {
                                    let snapshot = this.settings.read(cx).clone();
                                    save_settings(cx, &snapshot);
                                    if matches!(kind,OriginalSliderKind::BackgroundMask|OriginalSliderKind::BackgroundBlur) {this.dirty_canvas=false;}
                                }
                            }
                            true
                        }).unwrap_or(false);
                        if applied {
                            // Acknowledge the actual host value synchronously, so a
                            // second wheel event before redraw does not reuse the old value.
                            let _ = slider_weak.update(cx, |slider, cx| {
                                let mut snapshot = slider.snapshot().clone();
                                snapshot.value = f64::from(value);
                                if slider.snapshot() != &snapshot { let _ = slider.sync_snapshot(snapshot, cx); }
                            });
                        }
                    }));
                }
                slider
            })
        }).clone();
        if slider.read(cx).snapshot() != &snapshot {
            slider.update(cx, |slider, cx| { let _ = slider.sync_snapshot(snapshot, cx); });
        }
        if is_live || kind == OriginalSliderKind::LyricBlurStrength {
            slider.into_any_element()
        } else {
            div().w_full().flex().flex_col().items_end().child(slider)
                .child(div().text_size(px(10.)).text_color(rgb(p.card_secondary_rgb))
                    .child(if kind==OriginalSliderKind::BackgroundBlur && background==BackgroundType::Color { L("纯色无需模糊", "No blur for solid color").get(zh(s)) } else {L("待接入", "Not implemented").get(zh(s))})).into_any_element()
        }
    }
    fn row_control(
        &mut self,
        r: &'static RowSpec,
        s: &Settings,
        p: SettingsShellPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(kind) = match r.key {
            "lyrics.textSize" => Some(OriginalSliderKind::LyricTextSize),
            "lyrics.inactiveBlurStrength" => Some(OriginalSliderKind::LyricBlurStrength),
            "background.autoBlurPx" => Some(OriginalSliderKind::BackgroundBlur),
            "background.mask" => Some(OriginalSliderKind::BackgroundMask),
            _ => None,
        } {
            return self.slider_control(kind, s, p, window, cx);
        }
        let chinese = zh(s);
        #[cfg(feature = "online_sources")]
        if let Some(provider)=AccountCookieProvider::from_setting_key(r.key) {
            if let Some(control)=self.account_control(provider,chinese,cx) {return control;}
        }

        if r.key == "app.launchAtLogin" {
            return self.startup_control(r, chinese, p, window, cx);
        }
        if r.key == "audio.outputDeviceId" {
            let requested = s.playback.output_device_id.as_str();
            let selected = if requested.is_empty() { "default" } else { requested };
            let mut picker = dropdown::<SharedString>(r.key)
                .original_settings_select()
                .w(px(206.))
                .selected(SharedString::from(selected.to_owned()))
                .option(SharedString::from("default"), L("系统默认", "System default").get(chinese));
            for endpoint in &self.output_endpoints {
                picker = picker.option(SharedString::from(endpoint.id.clone()), endpoint.name.clone());
            }
            if selected != "default" && !self.output_endpoints.iter().any(|endpoint| endpoint.id == selected) {
                picker = picker.disabled_option(SharedString::from(selected.to_owned()),
                    if self.output_loading { L("正在读取设备", "Checking devices").get(chinese) }
                    else { L("设备不可用（系统默认）", "Unavailable (system default)").get(chinese) });
            }
            let owner = cx.entity().downgrade();
            let picker = picker.on_change(move |value, _, cx| {
                // Never persist a display name, stale synthetic option, or
                // unrelated ID. The core independently revalidates a route.
                if owner.read_with(cx, |this, _| value.as_ref() == "default" ||
                    this.output_endpoints.iter().any(|endpoint| endpoint.id.as_str() == value.as_ref()))
                    .unwrap_or(false) {
                    save(cx, |s| s.playback.output_device_id = value.to_string());
                }
            });
            return div().flex().flex_col().items_end().child(picker)
                .when(self.output_failed, |d| d.child(
                    div().text_size(px(10.)).text_color(rgb(p.card_secondary_rgb))
                        .child(L("无法读取设备列表", "Could not read output devices").get(chinese))))
                .into_any_element();
        }
        if r.key == "ui.fontFamily" {
            use meliora_ui_core::ui_font::{UiFontCatalog, SYSTEM_DEFAULT};
            if let Some(catalog) = cx.try_global::<UiFontCatalog>() {
                let mut picker = dropdown::<SharedString>(r.key)
                    .original_settings_select()
                    .w(px(206.))
                    .selected(catalog.selected(&s.interface.font_family))
                    .option(SharedString::from(SYSTEM_DEFAULT), L("系统默认", "System default").get(chinese));
                for name in catalog.families() {
                    picker = picker.option(name.clone(), name.clone());
                }
                return picker.on_change(|value, _, cx| {
                    if !cx.try_global::<UiFontCatalog>().is_some_and(|catalog| catalog.is_choice(value.as_ref())) { return; }
                    save(cx, |s| s.interface.font_family = value.to_string());
                    cx.refresh_windows();
                }).into_any_element();
            }
        }
        #[cfg(windows)]
        if matches!(r.key,"window.closeAction"|"tray.iconStyle") && !s.interface.tray_enabled {
            let selected=select_value(r.key,s).unwrap_or("Quit");
            let label=r.options.iter().find(|o|o.value==selected).map(|o|o.label.get(chinese)).unwrap_or(r.initial.get(chinese));
            return div()
                .w(px(206.)).h(px(30.)).rounded_full().items_center().flex()
                .px(px(12.))
                .backdrop_filter(Material::GlassControl.filters())
                .bg(glass::pill_tint(p.is_dark, false))
                .border_1().border_color(glass::rim_border(p.is_dark))
                .text_size(px(11.)).text_color(rgb(p.card_text_rgb))
                .opacity(0.48)
                .child(label).into_any_element();
        }
        let toggle_value = bool_setting(r.key, s).filter(|_| {
            #[cfg(windows)]
            if r.key == "window.showTaskbarProgress" {
                return crate::controllers::taskbar::available(cx);
            }
            #[cfg(windows)]
            if r.key=="tray.enabled" {return crate::tray::tray_settings_available();}
            true
        });
        let select_value = select_value(r.key, s).filter(|_| {
            #[cfg(windows)]
            if matches!(r.key,"window.closeAction"|"tray.iconStyle") { return crate::tray::tray_settings_available(); }
            true
        });
        if let Some(value) = toggle_value {
            use super::original_toggle::{ToggleKind, toggle_control};
            let kind = if r.kind == Kind::Check { ToggleKind::Check } else { ToggleKind::Switch };
            return toggle_control(r.key, r.title.get(chinese), kind, value, p.is_dark, toggle, window, cx);
        }
        if r.key == "appearance.mode"
            && let Some(value) = select_value
        {
            return render_theme_mode_switcher(value, chinese, p.is_dark, window, cx);
        }
        if let Some(value) = select_value {
            let key = r.key;
            let mut d = dropdown::<&'static str>(key).original_settings_select().w(px(206.)).selected(value);
            for o in r.options {
                d = if key == "background.type" {
                    match o.value {
                        "Color" => d.option(o.value,o.label.get(chinese)),
                        "AutoCover" => d.option(o.value,o.label.get(chinese)),
                        "Image" => d.option(o.value,o.label.get(chinese)),
                        "Video" if cfg!(windows) => d.option(o.value,o.label.get(chinese)),
                        "Video" => d.disabled_option(o.value,L("本地视频（待接入）","Local video (pending)").get(chinese)),
                        "Wallpaper" if cfg!(windows)=>d.option(o.value,o.label.get(chinese)),
                        _ => d.disabled_option(o.value,L("Wallpaper Engine（待接入）","Wallpaper Engine (pending)").get(chinese)),
                    }
                } else { d.option(o.value, o.label.get(chinese)) };
            }
            return d
                .on_change(move |v, _, cx| select(key, v, cx))
                .into_any_element();
        }
        if cfg!(windows)&&r.key=="background.chooseWallpaper"&&s.interface.background_mode==BackgroundMode::Wallpaper {
            return div()
                .id("wallpaper-picker-action-focus")
                .track_focus(&self.wallpaper_button_focus)
                .child(
                    action_pill(r.key, r.initial.get(chinese), p.is_dark, true)
                        .on_click(cx.listener(|this,_,window,cx|this.action("background.chooseWallpaper",window,cx))),
                )
                .into_any_element();
        }
        if r.key=="background.chooseColor" && s.interface.background_mode==BackgroundMode::Color {
            return div()
                .id("color-picker-action-focus")
                .track_focus(&self.color_button_focus)
                .child(
                    action_pill(r.key, r.initial.get(chinese), p.is_dark, true)
                        .on_click(cx.listener(|this,_,window,cx|this.action("background.chooseColor",window,cx))),
                )
                .into_any_element();
        }
        let info = match r.key {
            "overview.tracks" => Some(self.count.map(|n| n.to_string()).unwrap_or_else(|| {
                if self.count_failed {
                    L("读取失败", "Read failed")
                } else {
                    L("读取中…", "Loading…")
                }
                .get(chinese)
                .into()
            })),
            "overview.folders" => Some(s.scanning.paths.len().to_string()),
            "overview.index" => Some(
                if scanning(cx.global::<Models>().scan_state.read(cx)) {
                    L("扫描中", "Scanning")
                } else {
                    L("已就绪", "Ready")
                }
                .get(chinese)
                .into(),
            ),
            "about.version" => Some(crate::VERSION_STRING.to_string()),
            _ => None,
        };
        if let Some(value) = info {
            return div()
                .text_size(px(12.))
                .text_color(rgb(p.card_secondary_rgb))
                .child(value)
                .into_any_element();
        }
        #[cfg(feature="online_sources")]
        if r.key=="download.folder"{
            return action_pill(r.key, r.initial.get(chinese), p.is_dark, true)
                .on_click(cx.listener(|this,_,window,cx|this.action("download.folder",window,cx)))
                .into_any_element();
        }
        if matches!(
            r.key,
            "library.addFolder"
                | "library.analyzeDuplicates"
                | "library.rescan"
                | "library.clearIndex"
                | "source.manage"
                | "background.chooseImage"
                | "diagnostics.copy"
                | "cache.resources.clear"
                | "playlist.clearSavedLists"
                | "about.licenses"
                | "updates.checkManually"
                | "updates.openReleasePage"
                | "settingsBackup.export" | "settingsBackup.import" | "settings.resetDefaults"
        ) || (cfg!(windows)&&r.key=="background.chooseVideo") {
            let key = r.key;
            if (key == "playlist.clearSavedLists" && self.clear_collections_pending)
                || (key == "library.clearIndex" && self.clear_index_pending)
            {
                return action_pill(key, L("处理中", "Working").get(chinese), p.is_dark, false)
                    .into_any_element();
            }
            if key == "updates.checkManually" && self.update_check_busy {
                return action_pill(key, L("检查中…", "Checking…").get(chinese), p.is_dark, false)
                    .into_any_element();
            }
            let label =
                if key == "library.rescan" && scanning(cx.global::<Models>().scan_state.read(cx)) {
                    L("取消", "Cancel").get(chinese)
                } else {
                    r.initial.get(chinese)
                };
            return action_pill(key, label, p.is_dark, true)
                .on_click(cx.listener(move |this, _, window, cx| this.action(key, window, cx)))
                .into_any_element();
        }
        if r.key == "nowPlaying.backgroundStyle" && s.interface.now_playing_player_style==meliora_settings::interface::NowPlayingPlayerStyle::Overflow {
            return div()
                .w(px(206.)).h(px(30.)).rounded_full().items_center().flex()
                .px(px(12.))
                .backdrop_filter(Material::GlassControl.filters())
                .bg(glass::pill_tint(p.is_dark, false))
                .border_1().border_color(glass::rim_border(p.is_dark))
                .text_size(px(11.)).text_color(rgb(p.card_text_rgb))
                .opacity(0.48)
                .child(L("模糊背景", "Blurred artwork").get(chinese)).into_any_element();
        }
        if r.key == "lyrics.secondaryLineOrder" {
            let label = if s.interface.lyrics_romanization_first { L("罗马音优先", "Romanization first") } else { L("翻译优先", "Translation first") };
            return div()
                .w(px(206.)).h(px(30.)).rounded_full().items_center().flex()
                .px(px(12.))
                .backdrop_filter(Material::GlassControl.filters())
                .bg(glass::pill_tint(p.is_dark, false))
                .border_1().border_color(glass::rim_border(p.is_dark))
                .text_size(px(11.)).text_color(rgb(p.card_text_rgb))
                .opacity(0.48)
                .child(label.get(chinese)).into_any_element();
        }
        // No write-only booleans, pseudo-logins, or invented values. The
        // original control/action is explicitly unavailable, with the
        // original code-derived initial value/choices retained in source.
        let initial = r.initial.get(chinese).to_owned();
        let mut hint = String::new();
        if !r.options.is_empty() {
            hint = r
                .options
                .iter()
                .map(|o| o.label.get(chinese))
                .collect::<Vec<_>>()
                .join(" / ");
        }
        let pending = if matches!(r.key, "account.netease.inputCookie" | "account.bilibili.inputCookie") {
            L("安全凭据服务仅支持 Windows 构建", "Protected credentials require the Windows build").get(chinese)
        } else if matches!(r.key, "window.showTaskbarProgress" | "window.closeAction" | "tray.enabled" | "tray.iconStyle") {
            L("当前系统不可用", "Unavailable on this system").get(chinese)
        } else { L("待接入", "Not implemented").get(chinese) };
        let disabled = match r.kind {
            Kind::Toggle => div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .w(px(48.))
                        .h(px(26.))
                        .rounded(px(13.))
                        .bg(rgb(if p.is_dark { 0x45505a } else { 0xd8dadd }))
                        .flex()
                        .items_center()
                        .px(px(2.))
                        .when(if r.key == "window.showTaskbarProgress" { s.interface.show_taskbar_progress } else if r.key=="tray.enabled" {s.interface.tray_enabled} else { r.initial.0 == "开启" }, |d| d.justify_end())
                        .opacity(0.48)
                        .child(div().size(px(22.)).rounded_full().bg(rgb(0xffffff))),
                )
                .child(pending)
                .into_any_element(),
            Kind::Check => div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .size(px(20.))
                        .rounded(px(5.))
                        .border_1()
                        .border_color(rgb(0xb7bbc0))
                        .bg(rgb(if p.is_dark { 0x46515a } else { 0xf7f7f8 }))
                        .opacity(0.48)
                        .flex()
                        .justify_center()
                        .items_center()
                        .child(if r.initial.0 == "开启" { "✓" } else { "" }),
                )
                .child(pending)
                .into_any_element(),
            Kind::Select | Kind::Shortcut | Kind::Action => div()
                .flex()
                .items_center()
                .gap(px(5.))
                .child(
                    div()
                        .max_w(px(135.))
                        .px(px(8.))
                        .py(px(6.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(rgba(if p.is_dark { 0xffffff_2e } else { 0x1c2630_24 }))
                        .opacity(0.65)
                        .child(if initial.is_empty() {
                            pending.to_owned()
                        } else {
                            initial
                        }),
                )
                .child(pending)
                .into_any_element(),
            _ => div()
                .child(if initial.is_empty() {
                    pending.to_owned()
                } else {
                    format!("{initial} · {pending}")
                })
                .into_any_element(),
        };
        div()
            .id(r.key)
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(11.))
            .text_color(rgb(p.card_secondary_rgb))
            .child(disabled)
            .when(!hint.is_empty(), |d| d.tooltip(build_tooltip(hint)))
            .into_any_element()
    }
    fn row(
        &self,
        title: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        control: AnyElement,
        p: SettingsShellPalette,
        compact: bool,
    ) -> AnyElement {
        div()
            .w_full()
            .min_h(px(50.))
            .flex()
            .when(compact, |d| d.flex_col().py(px(4.)))
            .gap(px(if compact { 3. } else { 18. }))
            .items_center()
            .child(
                div()
                    .flex_col()
                    .flex()
                    .flex_1()
                    .min_w(px(0.))
                    .when(compact, |d| d.w_full())
                    .gap(px(1.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.card_text_rgb))
                            .child(title.into()),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(rgb(p.card_secondary_rgb))
                            .child(detail.into()),
                    ),
            )
            .child(
                div()
                    .when(!compact, |d| d.w(px(206.)).flex_shrink_0())
                    .when(compact, |d| d.w_full())
                    .flex()
                    .justify_end()
                    .items_center()
                    .child(control),
            )
            .into_any_element()
    }
}
impl Render for OriginalSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = SettingsShellPalette::for_theme_and_canvas(
            meliora_ui_core::canvas_background::is_dark_theme(cx),
            meliora_ui_core::canvas_background::is_dark_canvas(cx),
        );
        let s = self.settings.read(cx).clone();
        let chinese = zh(&s);
        if self.category!=SettingsCategory::Appearance||s.interface.background_mode!=BackgroundMode::Wallpaper{
            if let Some(picker)=self.wallpaper_picker.take(){picker.update(cx,|view,cx|view.close(cx));}self.wallpaper_restore_focus=false;
        }else if self.wallpaper_restore_focus{self.wallpaper_restore_focus=false;self.wallpaper_button_focus.focus(window,cx);}
        let compact = f32::from(window.viewport_size().width) < 760.;
        let mut page = div().id("original-settings-page").when(self.category==SettingsCategory::Backup,|d|d.track_focus(&self.modal_focus)).w_full().flex().flex_col().gap(px(13.));
        let category = self.category;
        if category == SettingsCategory::Sources && self.source.is_none() {
            let source = SourceSettings::new(cx);
            cx.observe(&source, |_, _, cx| cx.notify()).detach();
            self.source = Some(source);
        }
        if category==SettingsCategory::Backup {
            page=page.child(div().text_size(px(12.)).text_color(rgb(p.canvas_secondary_rgb))
              .child(L("导出与导入支持已接入的可移植原版设置及歌单；开启“包含本机路径”后可随备份转移音乐目录与下载目录。恢复默认仅重置所选分类中已接入的设置。","Export and import transfer implemented portable settings and playlists; enable \"Include device paths\" to include music and download folders. Reset only affects implemented settings in chosen categories.").get(chinese)));
            if !self.transfer_notice.is_empty(){
                page=page.child(div().text_size(px(12.)).text_color(rgb(p.canvas_secondary_rgb)).child(self.transfer_notice.clone()));
            }
        }
        for g in GROUPS.iter().filter(|g| g.category == category) {
            // The original QML display settings are two custom cards, not
            // generic SettingsRows. Keep the inventory intact, render once.
            if category==SettingsCategory::General && g.rows.first().is_some_and(|r| r.key=="ui.motionEnabled") {
                let panel=self.motion_panel(&s,p.is_dark,cx);
                if panel.read(cx).visibility().section_visible { page=page.child(panel); }
                continue;
            }
            let mut card = div()
                .w_full()
                .px(px(16.))
                .py(px(2.))
                .rounded(px(18.))
                .backdrop_filter(Material::GlassCard.filters())
                .bg(Material::GlassCard.tint(p.card_panel_rgba))
                .border_1()
                .border_color(glass::rim_border(p.is_dark))
                .shadow(vec![glass::contact_shadow(p.is_dark)])
                .flex()
                .flex_col();
            let row_divider = rgba(if p.is_dark { 0xffffff_18 } else { 0x1c2630_12 });
            let mut n = 0;
            for r in g.rows {
                // Preserve the original per-type row visibility, including
                // missing backends in their original conditional positions.
                if !r.conditional.is_empty() && r.conditional != s.interface.background_mode.setting_value() {
                    continue;
                }
                if !self.filter.trim().is_empty() && r.key != "library.removeFolder" {
                    let category = super::listenfree_shell::category_label(self.category);
                    let mut text = format!(
                        "{} {} {} {} {}",
                        category,
                        g.title.get(chinese),
                        r.title.get(chinese),
                        r.detail.get(chinese),
                        r.initial.get(chinese)
                    );
                    for option in r.options {
                        text.push(' ');
                        text.push_str(option.label.get(chinese));
                    }
                    let text = text.to_lowercase();
                    if !self
                        .filter
                        .to_lowercase()
                        .split_whitespace()
                        .all(|word| text.contains(word))
                    {
                        continue;
                    }
                }
                if r.key == "library.removeFolder" {
                    for (idx, path) in s.scanning.paths.iter().enumerate() {
                        let location = path.clone();
                        if n > 0 {
                            card = card.child(div().h(px(1.)).bg(row_divider));
                        }
                        let btn = action_pill(
                            ("original-remove-root", idx as u64),
                            L("移除", "Remove").get(chinese),
                            p.is_dark,
                            true,
                        )
                        .on_click(move |_, _, cx| {
                            save(cx, |s| s.scanning.paths.retain(|v| v != &location));
                            cx.global::<ScanInterface>().scan();
                        });
                        card = card.child(self.row(
                            path.as_str().to_owned(),
                            r.detail.get(chinese),
                            btn.into_any_element(),
                            p,
                            compact,
                        ));
                        n += 1;
                    }
                    continue;
                }
                if n > 0 {
                    card = card.child(div().h(px(1.)).bg(row_divider));
                }
                if r.key == "source.manage" {
                    let (title,focus) = self.source.as_ref().map(|source| {
                        let source=source.read(cx); (source.selection_summary(chinese),source.manage_focus())
                    }).unwrap_or_else(|| (L("当前音源 · 读取中", "Current source · loading").get(chinese).into(),self.modal_focus.clone()));
                    let dark = p.is_dark;
                    let hover_bg = glass::pill_hover_tint(dark, false);
                    let active_bg = glass::pill_tint(dark, true);
                    let rim = glass::rim_border(dark);
                    card = div()
                        .w_full()
                        .h(px(66.))
                        .px(px(16.))
                        .rounded(px(18.))
                        .backdrop_filter(Material::GlassCard.filters())
                        .bg(Material::GlassCard.tint(p.card_panel_rgba))
                        .border_1()
                        .border_color(rim)
                        .shadow(vec![glass::contact_shadow(dark)])
                        .flex()
                        .flex_col()
                        .justify_center()
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .gap(px(18.))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(p.card_text_rgb))
                                                .truncate()
                                                .child(title),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.))
                                                .text_color(rgb(p.card_secondary_rgb))
                                                .truncate()
                                                .child(r.detail.get(chinese)),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("lf-source-manager-summary")
                                        .role(gpui::Role::Button)
                                        .track_focus(&focus)
                                        .tab_index(0)
                                        .min_w(px(94.))
                                        .h(px(32.))
                                        .px(px(14.))
                                        .flex_shrink_0()
                                        .rounded_full()
                                        .backdrop_filter(Material::GlassControl.filters())
                                        .bg(glass::pill_tint(dark, false))
                                        .border_1()
                                        .border_color(rim)
                                        .shadow(vec![glass::pill_shadow(dark)])
                                        .text_color(rgb(p.card_text_rgb))
                                        .hover(move |s| s.bg(hover_bg).border_color(rim))
                                        .active(move |s| s.bg(active_bg))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .whitespace_nowrap()
                                        .on_key_down(cx.listener(|this,ev:&gpui::KeyDownEvent,window,cx|{
                                            if ev.keystroke.key.eq_ignore_ascii_case("enter") {
                                                cx.stop_propagation();this.action("source.manage",window,cx);
                                            }
                                        }))
                                        .on_click(cx.listener(|this,_,window,cx|this.action("source.manage",window,cx)))
                                        .child(r.initial.get(chinese)),
                                ),
                        );
                    n+=1;continue;
                }
                let title: SharedString = r.title.get(chinese).into();
                #[cfg(feature = "online_sources")]
                let title=if let Some(provider)=AccountCookieProvider::from_setting_key(r.key) {self.account_title(provider,chinese)} else {title};
                let control = self.row_control(r, &s, p, window, cx);
                let detail:SharedString=if r.key=="background.chooseColor" {
                    let [r,g,b,a]=s.interface.background_color_rgba.to_be_bytes();
                    if a==255 {format!("#{r:02x}{g:02x}{b:02x}").into()}else{format!("#{a:02x}{r:02x}{g:02x}{b:02x}").into()}
                }else if r.key=="background.chooseImage"{
                    if !self.background_image_notice.is_empty(){self.background_image_notice.clone().into()}else if super::super::custom_background::selected_image_unavailable() && s.interface.background_image_path.is_some(){L("背景图片不可用，请重新选择。","Background image unavailable; choose it again.").get(chinese).into()}else{s.interface.background_image_path.as_ref().map(|p|p.to_string_lossy().into_owned().into()).unwrap_or_else(||r.detail.get(chinese).into())}
                }else if r.key=="background.chooseVideo"{
                    if !self.background_video_notice.is_empty(){self.background_video_notice.clone().into()}else{s.interface.background_video_path.as_ref().map(|p|p.to_string_lossy().into_owned().into()).unwrap_or_else(||r.detail.get(chinese).into())}
                }else if r.key=="background.chooseWallpaper"{s.interface.background_wallpaper_path.as_ref().map(|p|p.to_string_lossy().into_owned().into()).unwrap_or_else(||r.detail.get(chinese).into())
                }else if r.key=="download.folder" && cfg!(feature="online_sources"){
                    s.download.effective_folder().map(|path|path.to_string_lossy().into_owned().into()).unwrap_or_else(||r.detail.get(chinese).into())
                }else if r.key=="updates.checkManually" && !self.update_check_notice.is_empty(){
                    self.update_check_notice.clone().into()
                }else{r.detail.get(chinese).into()};
                card = card.child(self.row(title, detail, control, p, compact));
                n += 1;
            }
            if n == 0 {
                continue;
            }
            page = page.child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(7.))
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(rgb(p.canvas_secondary_rgb))
                            .child(g.title.get(chinese).to_uppercase()),
                    )
                    .child(card),
            );
        }
        #[cfg(feature = "online_sources")]
        if category==SettingsCategory::Accounts {
            for overlay in self.account_overlays(p.is_dark,chinese,s.interface.reduced_motion,window,cx) {page=page.child(overlay);}
        }
        if category==SettingsCategory::Backup && (self.transfer_snapshot.open || self.transfer_dialog.is_some()) {
            self.transfer_snapshot.theme=TransferTheme::from_dark_mode(p.is_dark);
            self.transfer_snapshot.locale=TransferLocale::from_is_chinese(chinese);
            self.transfer_snapshot.reduced_motion=s.interface.reduced_motion;
            self.transfer_snapshot.overlay_corner_radius=if window.is_maximized(){0.}else{32.};
            let view=self.transfer_view(cx);
            page=page.child(view);
        }
        if category==SettingsCategory::Backup && let Some(picker)=self.manual_transfer_picker(p,window,cx){page=page.child(picker);}
        // The picker owns its original overlay; mark this particular settings
        // window, never the independent player window, as modal.
        if category==SettingsCategory::Appearance && (self.color_picker_open || self.color_picker.is_some()) {
            let open=self.color_picker_open && s.interface.background_mode==BackgroundMode::Color;
            let [r,g,b,a]=s.interface.background_color_rgba.to_be_bytes();
            let picker=self.color_picker(ColorPickerSnapshot{open,selected_color:ColorRgba::new(r,g,b,a),dark_mode:p.is_dark,chinese,reduced_motion:s.interface.reduced_motion,motion_style_bright:s.interface.motion_style.is_bright(),overlay_corner_radius:if window.is_maximized(){0.}else{32.}},cx);
            if open{cx.global::<crate::ui::components::modal::ModalActive>().mark(window.window_handle().window_id());page=page.child(picker);}
        }
        if category==SettingsCategory::Appearance&&s.interface.background_mode==BackgroundMode::Wallpaper&&let Some(picker)=self.wallpaper_picker.clone(){cx.global::<crate::ui::components::modal::ModalActive>().mark(window.window_handle().window_id());page=page.child(picker);}
        if category==SettingsCategory::Library && let Some(analysis)=self.duplicate_analysis.clone(){
            page=page.child(analysis);
        }
        if category == SettingsCategory::Sources && let Some(manager) = self.source.clone() {
            page=page.child(manager);
        }
        page
    }
}
