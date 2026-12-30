use serde::{Deserialize, Serialize};

pub const DEFAULT_GRID_MIN_ITEM_WIDTH: f32 = 192.0;
pub const MIN_GRID_MIN_ITEM_WIDTH: f32 = 128.0;
pub const MAX_GRID_MIN_ITEM_WIDTH: f32 = 384.0;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum StartupLibraryView {
    #[default]
    Albums,
    Artists,
    Tracks,
    LikedSongs,
    Files,
}

/// ListenFree SettingsPage.qml appearance.albumLayout (Flow is the original default).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum AlbumLayout {
    #[default]
    Flow,
    Grid,
    Mosaic,
}
impl AlbumLayout {
    pub fn setting_value(self) -> &'static str {
        match self { Self::Flow => "Flow", Self::Grid => "Grid", Self::Mosaic => "Mosaic" }
    }
}

/// Original AppTheme.qml:82–86 and SettingsPage.qml 657–658.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiMotionStyle {
    #[default]
    Elegant,
    Bright,
}
impl UiMotionStyle {
    pub const fn is_bright(self) -> bool { matches!(self, Self::Bright) }
    pub const fn scale(self) -> f32 { if self.is_bright() { 0.72 } else { 1.0 } }
    pub fn duration_ms(self, base: u64) -> u64 {
        // Exact positive Math.round(base * AppTheme.motionScale).
        if self.is_bright() { ((u128::from(base) * 72 + 50) / 100) as u64 } else { base }
    }
    pub const fn setting_value(self) -> &'static str {
        match self { Self::Elegant => "Elegant", Self::Bright => "Bright" }
    }
    pub fn from_setting(value: &str) -> Option<Self> {
        match value { "Elegant" => Some(Self::Elegant), "Bright" => Some(Self::Bright), _ => None }
    }
}

/// Original ui.refreshRateLimit plus the owner-approved Unlimited setting.
/// This is an animation-only software limit, not the monitor's display mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiAnimationRate {
    #[default]
    #[serde(rename = "60")]
    Hz60,
    #[serde(rename = "90")]
    Hz90,
    #[serde(rename = "120")]
    Hz120,
    #[serde(rename = "Unlimited")]
    Unlimited,
}
impl UiAnimationRate {
    /// None removes only the application's animation cadence limit.
    pub const fn limit_hz(self) -> Option<u16> {
        match self { Self::Hz60 => Some(60), Self::Hz90 => Some(90), Self::Hz120 => Some(120), Self::Unlimited => None }
    }
    pub const fn from_hz(hz: u32) -> Option<Self> {
        match hz { 60=>Some(Self::Hz60),90=>Some(Self::Hz90),120=>Some(Self::Hz120),_=>None }
    }
    pub const fn setting_value(self) -> &'static str {
        match self { Self::Hz60=>"60",Self::Hz90=>"90",Self::Hz120=>"120",Self::Unlimited=>"Unlimited" }
    }
    pub fn from_setting_str(value:&str)->Option<Self> {
        match value {
            "60"=>Some(Self::Hz60),"90"=>Some(Self::Hz90),"120"=>Some(Self::Hz120),
            "Unlimited"=>Some(Self::Unlimited),_=>None
        }
    }
}

/// Original lyrics.chineseConversion; applies only to displayed lyric text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LyricChineseConversion {
    #[default]
    Off,
    Simplified,
    Traditional,
}
impl LyricChineseConversion {
    pub const fn setting_value(self) -> &'static str {
        match self { Self::Off => "Off", Self::Simplified => "Simplified", Self::Traditional => "Traditional" }
    }
    pub fn from_setting(value: &str) -> Option<Self> {
        match value { "Off" => Some(Self::Off), "Simplified" => Some(Self::Simplified), "Traditional" => Some(Self::Traditional), _ => None }
    }
}

/// Original settings_schema.h nowPlaying.backgroundStyle (default SolidMaterial).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NowPlayingBackgroundStyle {
    #[default] SolidMaterial,
    BlurredArtwork,
    DynamicFlow,
}
impl NowPlayingBackgroundStyle {
    pub const fn setting_value(self) -> &'static str { match self { Self::SolidMaterial => "SolidMaterial", Self::BlurredArtwork => "BlurredArtwork", Self::DynamicFlow => "DynamicFlow" } }
    pub fn parse(value: &str) -> Self { match value { "BlurredArtwork" => Self::BlurredArtwork, "DynamicFlow" => Self::DynamicFlow, _ => Self::SolidMaterial } }
}

/// Original NowPlayingPage.qml player style plus Vinyl record stage,
/// independent of the immersive full-screen stages and the retained background preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NowPlayingPlayerStyle {
    #[default]
    Classic,
    Overflow,
    Vinyl,
}
impl NowPlayingPlayerStyle {
    pub const fn setting_value(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Overflow => "Overflow",
            Self::Vinyl => "Vinyl",
        }
    }
    pub fn parse(value: &str) -> Self {
        match value {
            "Overflow" => Self::Overflow,
            "Vinyl" => Self::Vinyl,
            _ => Self::Classic,
        }
    }
}

/// Lyric highlight (text + karaoke glow) color mode: monochrome or album-cover theme accent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LyricGlowStyle {
    #[default]
    Monochrome,
    ThemeAccent,
}
impl LyricGlowStyle {
    pub const fn setting_value(self) -> &'static str {
        match self {
            Self::Monochrome => "Monochrome",
            Self::ThemeAccent => "ThemeAccent",
        }
    }
    pub fn from_setting(value: &str) -> Option<Self> {
        match value {
            "Monochrome" => Some(Self::Monochrome),
            "ThemeAccent" => Some(Self::ThemeAccent),
            _ => None,
        }
    }
}

/// Interactive control accent mode (play/pause button, progress bars, volume bars, toggles):
/// monochrome black/white or cover/background theme color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlAccentStyle {
    Monochrome,
    #[default]
    ThemeAccent,
}
impl ControlAccentStyle {
    pub const fn setting_value(self) -> &'static str {
        match self {
            Self::Monochrome => "Monochrome",
            Self::ThemeAccent => "ThemeAccent",
        }
    }
    pub fn from_setting(value: &str) -> Option<Self> {
        match value {
            "Monochrome" => Some(Self::Monochrome),
            "ThemeAccent" => Some(Self::ThemeAccent),
            _ => None,
        }
    }
}

/// Five original background types; unsupported media types remain representable
/// for portable profiles but are not exposed as active features until implemented.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum BackgroundMode {
    #[default] AutoCover,
    Image,
    Color,
    Video,
    Wallpaper,
}
impl BackgroundMode {
    pub const fn setting_value(self) -> &'static str {
        match self { Self::AutoCover => "AutoCover", Self::Image => "Image", Self::Color => "Color", Self::Video => "Video", Self::Wallpaper => "Wallpaper" }
    }
}
fn default_background_color() -> u32 { 0xc8bad9ff }
fn default_background_blur() -> u16 { 56 }

fn default_ui_font_family() -> String { "SystemDefault".to_owned() }

fn default_language() -> String {
    "zh-CN".to_owned()
}

fn default_grid_min_item_width() -> f32 {
    DEFAULT_GRID_MIN_ITEM_WIDTH
}

fn default_slim_scrollbars() -> bool {
    true
}

fn default_queue_select_on_click() -> bool {
    true
}

fn default_close_to_tray() -> bool {
    false
}

pub fn clamp_grid_min_item_width(value: f32) -> f32 {
    if !value.is_finite() {
        return DEFAULT_GRID_MIN_ITEM_WIDTH;
    }

    value.clamp(MIN_GRID_MIN_ITEM_WIDTH, MAX_GRID_MIN_ITEM_WIDTH)
}

/// Original tray.iconStyle: Auto keeps the application icon, Light/Dark
/// use the original contrasting play-button glyph.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrayIconStyle {
    #[default]
    Auto,
    Light,
    Dark,
}
impl TrayIconStyle {
    pub fn setting_value(self) -> &'static str {
        match self { Self::Auto => "Auto", Self::Light => "Light", Self::Dark => "Dark" }
    }
    pub fn from_setting(value: &str) -> Option<Self> {
        match value { "Auto" => Some(Self::Auto), "Light" => Some(Self::Light),
            "Dark" => Some(Self::Dark), _ => None }
    }
}

/// Original ImmersiveStage.qml / settings_schema.h, separate from NowPlaying.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImmersivePreferences {
    pub background: String,
    pub lyric_style: String,
    pub visualization: String,
    pub visual_height: u16,
    pub hide_delay: u8,
}
impl Default for ImmersivePreferences {
    fn default()->Self {Self{background:"aura".into(),lyric_style:"fume".into(),visualization:"none".into(),visual_height:112,hide_delay:3}}
}
impl ImmersivePreferences {
    pub fn height(&self)->u16 {self.visual_height.clamp(40,240)}
    pub fn delay(&self)->u8 {self.hide_delay.clamp(1,10)}
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InterfaceSettings {
    #[serde(default = "default_language")]
    pub language: String,
    /// Original ui.fontFamily: SystemDefault or a real local font family.
    #[serde(default = "default_ui_font_family")]
    pub font_family: String,
    #[serde(default)]
    pub start_in_full_screen: bool,
    /// Original ListenFree window.showTaskbarProgress, default enabled.
    #[serde(default = "default_enabled")]
    pub show_taskbar_progress: bool,
    #[serde(default)]
    pub theme: Option<String>,
    #[serde(default)]
    pub full_width_library: bool,
    #[serde(default)]
    pub two_column_library: bool,
    #[serde(default, deserialize_with = "crate::deserialize_lenient")]
    pub startup_library_view: StartupLibraryView,
    #[serde(default = "default_grid_min_item_width")]
    pub grid_min_item_width: f32,
    #[serde(default, deserialize_with = "crate::deserialize_lenient")]
    pub album_layout: AlbumLayout,
    /// Original appearance.dynamicArtworkEnabled, default enabled.
    #[serde(default = "default_enabled")]
    pub dynamic_artwork_enabled: bool,
    #[serde(default, deserialize_with = "crate::deserialize_lenient")]
    pub now_playing_background: NowPlayingBackgroundStyle,
    #[serde(default, deserialize_with = "crate::deserialize_lenient")]
    pub now_playing_player_style: NowPlayingPlayerStyle,
    #[serde(default)]
    pub immersive: ImmersivePreferences,
    #[serde(default, deserialize_with = "crate::deserialize_lenient")]
    pub background_mode: BackgroundMode,
    /// Original QColor, packed RRGGBBAA (preserves non-percent alpha bytes).
    #[serde(default = "default_background_color")]
    pub background_color_rgba: u32,
    /// Original background.autoBlurPx: absent uses round(main window width * 0.03).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_auto_blur_px: Option<u16>,
    /// Original background.image; local-only, not included in portable settings backups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_image_path: Option<std::path::PathBuf>,
    /// Original background.video; stays in the local settings profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_video_path: Option<std::path::PathBuf>,
    /// Original local Wallpaper Engine project and manually selected library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_wallpaper_path: Option<std::path::PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_wallpaper_folder: Option<std::path::PathBuf>,
    /// Original background.blur for non-AutoCover image/video/wallpaper.
    #[serde(default = "default_background_blur")]
    pub background_blur_px: u16,
    #[serde(default)]
    pub background_mask: u8,
    #[serde(default)]
    pub reduced_motion: bool,
    /// Original two-option global motion rhythm (not media timing).
    #[serde(default, deserialize_with = "crate::deserialize_lenient")]
    pub motion_style: UiMotionStyle,
    /// Original 60/90/120 Hz and owner-approved unlimited animation cadence.
    #[serde(default, deserialize_with = "crate::deserialize_lenient")]
    pub animation_refresh_rate: UiAnimationRate,
    /// Original source.nameStyle: Alias by default; only changes labels.
    #[serde(default)]
    pub source_original_names: bool,
    /// Original account.bilibili.sourceEnabled (opt-in; no credentials here).
    #[serde(default)]
    pub bilibili_source_enabled: bool,
    // Original SettingsPage.qml / LyricsPanel.qml defaults.
    #[serde(default = "default_lyric_text_size")]
    pub lyrics_text_size: u32,
    #[serde(default = "default_lyric_center")]
    pub lyrics_alignment: String,
    #[serde(default = "default_lyric_center")]
    pub lyrics_current_line_anchor: String,
    #[serde(default = "default_enabled")]
    pub lyrics_current_line_scale: bool,
    #[serde(default = "default_enabled")]
    pub lyrics_inactive_blur: bool,
    /// Percent of the original LyricsPanel radius. Independent of the on/off switch.
    #[serde(default = "default_lyric_blur_strength")]
    pub lyrics_inactive_blur_strength: u32,
    #[serde(default = "default_enabled")]
    pub lyrics_spring_scrolling: bool,
    #[serde(default = "default_enabled")]
    pub lyrics_show_translation: bool,
    #[serde(default)]
    pub lyrics_show_romanization: bool,
    #[serde(default)]
    pub lyrics_romanization_first: bool,
    #[serde(default = "default_enabled")]
    pub lyrics_word_timing: bool,
    #[serde(default = "default_enabled")]
    pub lyrics_karaoke: bool,
    #[serde(default, deserialize_with = "crate::deserialize_lenient")]
    pub lyrics_glow_style: LyricGlowStyle,
    #[serde(default, deserialize_with = "crate::deserialize_lenient")]
    pub control_accent_style: ControlAccentStyle,
    #[serde(default, deserialize_with = "crate::deserialize_lenient")]
    pub lyrics_chinese_conversion: LyricChineseConversion,
    #[serde(default = "default_enabled")]
    pub application_shortcuts_enabled: bool,
    #[serde(
        default = "default_application_shortcuts",
        deserialize_with = "deserialize_application_shortcuts"
    )]
    pub application_shortcuts: [String; crate::shortcuts::ShortcutAction::APP_COUNT],
    #[serde(default)]
    pub global_shortcuts_enabled: bool,
    #[serde(default = "default_global_shortcuts")]
    pub global_shortcuts: [String; crate::shortcuts::ShortcutAction::GLOBAL_COUNT],
    #[serde(default)]
    pub focus_search_on_launch: bool,
    #[serde(default = "default_remember_scroll_position")]
    pub remember_scroll_position: bool,
    #[serde(default)]
    pub always_show_scrollbars: bool,
    #[serde(default = "default_slim_scrollbars")]
    pub slim_scrollbars: bool,
    #[serde(default = "default_queue_select_on_click")]
    pub queue_select_on_click: bool,
    #[serde(default)]
    pub desktop_lyrics: bool,
    /// 桌面歌词窗口拖动后的屏幕坐标（逻辑 px）；None = 默认主屏底部居中。
    #[serde(default)]
    pub desktop_lyrics_pos: Option<[f64; 2]>,
    /// 关闭主窗口时隐藏到托盘而不是退出（需托盘壳可用；Linux 无托盘，
    /// 该设置在那里无效）。
    #[serde(default = "default_close_to_tray")]
    pub close_to_tray: bool,
    /// Original tray.enabled, default on. Disabling the icon must never
    /// permit hiding the last GUI entry point.
    #[serde(default = "default_enabled")]
    pub tray_enabled: bool,
    #[serde(default)]
    pub tray_icon_style: TrayIconStyle,
    /// Legacy window.askBeforeClosing; retained for backward-compatible
    /// deserialization of existing settings.json, defaults off (direct close).
    #[serde(default)]
    pub ask_before_closing: bool,
    /// 启动时直接以托盘隐藏状态启动。
    #[serde(default)]
    pub start_minimized: bool,
    /// Original settingsBackup.includeDevicePaths (default false).
    #[serde(default)]
    pub backup_include_device_paths: bool,
    /// Original settingsBackup.devicePathHandling ("Ignore" | "Create", default "Ignore").
    #[serde(default = "default_backup_device_path_handling")]
    pub backup_device_path_handling: String,
}

fn default_backup_device_path_handling() -> String {
    "Ignore".to_owned()
}

fn default_enabled() -> bool { true }

pub fn default_global_shortcuts() -> [String; crate::shortcuts::ShortcutAction::GLOBAL_COUNT] {
    ["Ctrl+Alt+F5", "Ctrl+Alt+Left", "Ctrl+Alt+Right", "Ctrl+Alt+Up", "Ctrl+Alt+Down"].map(str::to_owned)
}

pub fn default_application_shortcuts() -> [String; crate::shortcuts::ShortcutAction::APP_COUNT] {
    [
        "Ctrl+F5",
        "Ctrl+Left",
        "Ctrl+Right",
        "F1",
        "Esc",
        "Ctrl+Up",
        "Ctrl+Down",
    ]
    .map(str::to_owned)
}

fn deserialize_application_shortcuts<'de, D>(
    deserializer: D,
) -> Result<[String; crate::shortcuts::ShortcutAction::APP_COUNT], D::Error>
where
    D: serde::Deserializer<'de>,
{
    let values = Vec::<String>::deserialize(deserializer)?;
    let mut out = default_application_shortcuts();
    for (slot, val) in out.iter_mut().zip(values) {
        *slot = val;
    }
    Ok(out)
}

fn default_remember_scroll_position() -> bool {
    true
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct LyricDisplayOptions {
    pub text_size_px: u32,
    pub alignment: &'static str,
    pub anchor: &'static str,
    pub scale_enabled: bool,
    pub inactive_blur: bool,
    pub inactive_blur_strength: u32,
    pub spring_scrolling: bool,
    pub translation: bool,
    pub romanization: bool,
    pub romanization_first: bool,
    pub word_timing: bool,
    pub karaoke: bool,
    pub glow_style: LyricGlowStyle,
    pub chinese_conversion: LyricChineseConversion,
}
fn default_lyric_text_size() -> u32 { 28 }
fn default_lyric_blur_strength() -> u32 { 100 }
fn default_lyric_center() -> String { "Center".to_owned() }

impl LyricDisplayOptions {
    /// Dragging a blur control or switching glow color only changes paint filters, never text metrics or scroll targets.
    pub fn same_except_blur(self, other: Self) -> bool {
        Self {
            inactive_blur: other.inactive_blur,
            inactive_blur_strength: other.inactive_blur_strength,
            glow_style: other.glow_style,
            ..self
        } == other
    }

    pub fn primary_size(self) -> f32 { self.text_size_px as f32 }
    // Original LyricsPanel.qml:662. Secondary text has a 12px floor.
    pub fn secondary_size(self) -> f32 { (self.primary_size() * 0.54).round().max(12.) }
    pub fn primary_inactive_size(self) -> f32 { self.primary_size() * if self.scale_enabled { 0.97 } else { 1.0 } }
    pub fn secondary_lines<'a, T>(&self, translation: Option<&'a T>, romanization: Option<&'a T>) -> [Option<&'a T>; 2] {
        let translation = translation.filter(|_| self.translation);
        let romanization = romanization.filter(|_| self.romanization);
        if self.romanization_first { [romanization, translation] } else { [translation, romanization] }
    }
}

impl InterfaceSettings {
    pub fn auto_background_blur_px(&self, main_width: f32) -> u16 {
        self.background_auto_blur_px.map(|v| v.min(192)).unwrap_or_else(|| {
            let width = if main_width.is_finite() && main_width > 0.0 { main_width } else { 1066.0 };
            (width * 0.03).round().clamp(0.0, 192.0) as u16
        })
    }

    pub fn lyric_display_options(&self) -> LyricDisplayOptions {
        LyricDisplayOptions {
            text_size_px: self.lyrics_text_size.clamp(16, 48),
            alignment: match self.lyrics_alignment.as_str() {
                "Left" => "Left",
                "Right" => "Right",
                _ => "Center",
            },
            anchor: match self.lyrics_current_line_anchor.as_str() {
                "Upper" => "Upper",
                "Lower" => "Lower",
                _ => "Center",
            },
            scale_enabled: self.lyrics_current_line_scale,
            inactive_blur: self.lyrics_inactive_blur,
            inactive_blur_strength: self.lyrics_inactive_blur_strength.min(200),
            spring_scrolling: self.lyrics_spring_scrolling,
            translation: self.lyrics_show_translation,
            romanization: self.lyrics_show_romanization,
            romanization_first: self.lyrics_romanization_first,
            word_timing: self.lyrics_word_timing,
            karaoke: self.lyrics_karaoke,
            glow_style: self.lyrics_glow_style,
            chinese_conversion: self.lyrics_chinese_conversion,
        }
    }
    pub fn lyric_fill_enabled(&self) -> bool {
        self.lyrics_word_timing && self.lyrics_karaoke
    }

    pub fn normalized_grid_min_item_width(&self) -> f32 {
        clamp_grid_min_item_width(self.grid_min_item_width)
    }

    pub fn effective_full_width(&self) -> bool {
        self.full_width_library || self.two_column_library
    }
}

impl Default for InterfaceSettings {
    fn default() -> Self {
        Self {
            language: default_language(),
            font_family: default_ui_font_family(),
            start_in_full_screen: false,
            show_taskbar_progress: true,
            theme: None,
            full_width_library: false,
            two_column_library: false,
            startup_library_view: StartupLibraryView::default(),
            grid_min_item_width: default_grid_min_item_width(),
            album_layout: AlbumLayout::default(),
            dynamic_artwork_enabled: true,
            now_playing_background: NowPlayingBackgroundStyle::default(),
            now_playing_player_style: NowPlayingPlayerStyle::default(),
            immersive: ImmersivePreferences::default(),
            background_mode: BackgroundMode::AutoCover,
            background_color_rgba: default_background_color(),
            background_auto_blur_px: None,
            background_image_path: None,
            background_video_path: None,
            background_wallpaper_path: None,
            background_wallpaper_folder: None,
            background_blur_px: default_background_blur(),
            background_mask: 0,
            reduced_motion: false,
            motion_style: UiMotionStyle::Elegant,
            animation_refresh_rate: UiAnimationRate::Hz60,
            source_original_names: false,
            bilibili_source_enabled: false,
            lyrics_text_size: default_lyric_text_size(),
            lyrics_alignment: default_lyric_center(),
            lyrics_current_line_anchor: default_lyric_center(),
            lyrics_current_line_scale: true,
            lyrics_inactive_blur: true,
            lyrics_inactive_blur_strength: default_lyric_blur_strength(),
            lyrics_spring_scrolling: true,
            lyrics_show_translation: true,
            lyrics_show_romanization: false,
            lyrics_romanization_first: false,
            lyrics_word_timing: true,
            lyrics_karaoke: true,
            lyrics_glow_style: LyricGlowStyle::default(),
            control_accent_style: ControlAccentStyle::default(),
            lyrics_chinese_conversion: LyricChineseConversion::Off,
            application_shortcuts_enabled: true,
            application_shortcuts: default_application_shortcuts(),
            global_shortcuts_enabled: false,
            global_shortcuts: default_global_shortcuts(),
            focus_search_on_launch:false,
            remember_scroll_position: true,
            always_show_scrollbars: false,
            slim_scrollbars: true,
            queue_select_on_click: true,
            desktop_lyrics: false,
            desktop_lyrics_pos: None,
            close_to_tray: default_close_to_tray(),
            tray_enabled: true,
            tray_icon_style: TrayIconStyle::Auto,
            ask_before_closing: false,
            start_minimized: false,
            backup_include_device_paths: false,
            backup_device_path_handling: default_backup_device_path_handling(),
        }
    }
}

#[cfg(test)]
mod original_defaults {
    use super::*;
    #[test]
    fn original_focus_on_launch_is_disabled_and_persists(){
        let mut default:InterfaceSettings=serde_json::from_str("{}").unwrap();
        assert!(!default.focus_search_on_launch);
        default.focus_search_on_launch=true;
        let again:InterfaceSettings=serde_json::from_str(&serde_json::to_string(&default).unwrap()).unwrap();
        assert!(again.focus_search_on_launch);
    }
    #[test]
    fn original_now_playing_player_style_persists_with_classic_default() {
        assert_eq!(InterfaceSettings::default().now_playing_player_style, NowPlayingPlayerStyle::Classic);
        let mut setting=InterfaceSettings::default();
        setting.now_playing_player_style=NowPlayingPlayerStyle::Overflow;
        let restored:InterfaceSettings=serde_json::from_value(serde_json::to_value(&setting).unwrap()).unwrap();
        assert_eq!(restored.now_playing_player_style,NowPlayingPlayerStyle::Overflow);
        setting.now_playing_player_style=NowPlayingPlayerStyle::Vinyl;
        let restored:InterfaceSettings=serde_json::from_value(serde_json::to_value(&setting).unwrap()).unwrap();
        assert_eq!(restored.now_playing_player_style,NowPlayingPlayerStyle::Vinyl);
        assert_eq!(NowPlayingPlayerStyle::parse("Vinyl"),NowPlayingPlayerStyle::Vinyl);
        assert_eq!(NowPlayingPlayerStyle::parse("unknown"),NowPlayingPlayerStyle::Classic);
        assert_eq!(LyricGlowStyle::from_setting("ThemeAccent"), Some(LyricGlowStyle::ThemeAccent));
        assert_eq!(LyricGlowStyle::from_setting("Monochrome"), Some(LyricGlowStyle::Monochrome));
    }
    #[test]
    fn legacy_five_slot_application_shortcuts_upgrade_with_volume_defaults() {
        let json = r#"{"application_shortcuts":["F8","Ctrl+Left","Ctrl+Right","F2","Esc"]}"#;
        let parsed: InterfaceSettings = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.application_shortcuts[0], "F8");
        assert_eq!(parsed.application_shortcuts[3], "F2");
        assert_eq!(parsed.application_shortcuts[5], "Ctrl+Up");
        assert_eq!(parsed.application_shortcuts[6], "Ctrl+Down");
    }
    #[test]
    fn original_now_playing_background_values_and_defaults() {
        let default: InterfaceSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(default.now_playing_background, NowPlayingBackgroundStyle::SolidMaterial);
        for style in [NowPlayingBackgroundStyle::SolidMaterial,
            NowPlayingBackgroundStyle::BlurredArtwork, NowPlayingBackgroundStyle::DynamicFlow] {
            let value = style.setting_value();
            assert_eq!(NowPlayingBackgroundStyle::parse(value), style);
            let mut setting = InterfaceSettings::default();
            setting.now_playing_background = style;
            let restored: InterfaceSettings = serde_json::from_str(&serde_json::to_string(&setting).unwrap()).unwrap();
            assert_eq!(restored.now_playing_background, style);
        }
    }
    #[test]
    fn original_background_defaults_and_exact_rgba_roundtrip() {
        let default: InterfaceSettings=serde_json::from_str("{}").unwrap();
        assert_eq!(default.background_mode,BackgroundMode::AutoCover);
        assert_eq!(default.auto_background_blur_px(1066.0),32);
        assert_eq!(default.auto_background_blur_px(1600.0),48);
        assert_eq!(default.auto_background_blur_px(f32::NAN),32);
        let configured:InterfaceSettings=serde_json::from_str(r#"{"background_auto_blur_px":0}"#).unwrap();
        assert_eq!(configured.auto_background_blur_px(1600.0),0);
        let clamped:InterfaceSettings=serde_json::from_str(r#"{"background_auto_blur_px":999}"#).unwrap();
        assert_eq!(clamped.auto_background_blur_px(1600.0),192);
        assert_eq!(default.background_color_rgba,0xc8bad9ff);
        assert_eq!(default.background_mask,0);
        assert_eq!(default.background_blur_px,56);
        assert_eq!(default.background_image_path,None);
        assert_eq!(default.background_video_path,None);
        assert_eq!(default.background_wallpaper_path,None);
        assert_eq!(default.background_wallpaper_folder,None);
        let s:InterfaceSettings=serde_json::from_str(r#"{"background_mode":"Color","background_color_rgba":270545023,"background_mask":40}"#).unwrap();
        assert_eq!(s.background_mode,BackgroundMode::Color);
        let restored:InterfaceSettings=serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(restored.background_color_rgba,s.background_color_rgba);
        assert_eq!(restored.background_mask,40);
    }
    #[test]
    fn original_ui_font_family_default_and_persistence() {
        let default: InterfaceSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(default.font_family, "SystemDefault");
        assert_eq!(InterfaceSettings::default().font_family, "SystemDefault");
        let chosen: InterfaceSettings = serde_json::from_str(r#"{"font_family":"Noto Sans CJK SC"}"#).unwrap();
        let restored: InterfaceSettings = serde_json::from_str(&serde_json::to_string(&chosen).unwrap()).unwrap();
        assert_eq!(restored.font_family, "Noto Sans CJK SC");
    }
    #[test]
    fn original_taskbar_progress_default_and_persistence() {
        let default: InterfaceSettings = serde_json::from_str("{}").unwrap();
        assert!(default.show_taskbar_progress);
        assert!(InterfaceSettings::default().show_taskbar_progress);
        let disabled: InterfaceSettings = serde_json::from_str(r#"{"show_taskbar_progress":false}"#).unwrap();
        let restored: InterfaceSettings = serde_json::from_str(&serde_json::to_string(&disabled).unwrap()).unwrap();
        assert!(!restored.show_taskbar_progress);
    }
    #[test]
    fn original_ask_before_closing_defaults_on_and_round_trips() {
        let missing: InterfaceSettings = serde_json::from_str("{}").unwrap();
        assert!(!missing.ask_before_closing);
        assert!(!InterfaceSettings::default().ask_before_closing);
        let legacy_on: InterfaceSettings = serde_json::from_str(r#"{"ask_before_closing":true}"#).unwrap();
        let restored_on: InterfaceSettings = serde_json::from_str(&serde_json::to_string(&legacy_on).unwrap()).unwrap();
        assert!(restored_on.ask_before_closing);
        let disabled: InterfaceSettings = serde_json::from_str(r#"{"ask_before_closing":false}"#).unwrap();
        let restored: InterfaceSettings = serde_json::from_str(&serde_json::to_string(&disabled).unwrap()).unwrap();
        assert!(!restored.ask_before_closing);
    }
    #[test]
    fn original_tray_defaults_and_style_roundtrip() {
        let default: InterfaceSettings = serde_json::from_str("{}").unwrap();
        assert!(default.tray_enabled);
        assert_eq!(default.tray_icon_style, TrayIconStyle::Auto);
        for style in [TrayIconStyle::Auto, TrayIconStyle::Light, TrayIconStyle::Dark] {
            let mut settings = default.clone();
            settings.tray_enabled = false;
            settings.tray_icon_style = style;
            settings.close_to_tray = true; // preference preserved, effective action is Quit
            let restored: InterfaceSettings = serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
            assert_eq!(restored, settings);
            assert_eq!(TrayIconStyle::from_setting(style.setting_value()), Some(style));
        }
    }
    #[test]
    fn original_close_action_and_language_are_consistent() {
        let missing: InterfaceSettings = serde_json::from_str("{}").unwrap();
        let cold = InterfaceSettings::default();
        assert_eq!(missing.close_to_tray, cold.close_to_tray);
        assert!(!cold.close_to_tray);
        assert_eq!(missing.language, cold.language);
        assert_eq!(cold.language, "zh-CN");
        assert_eq!(missing.album_layout, AlbumLayout::Flow);
        let loaded: InterfaceSettings = serde_json::from_str(r#"{"album_layout":"Mosaic"}"#).unwrap();
        assert_eq!(loaded.album_layout, AlbumLayout::Mosaic);
        let invalid: InterfaceSettings = serde_json::from_str(r#"{"album_layout":"bad"}"#).unwrap();
        assert_eq!(invalid.album_layout, AlbumLayout::Flow);
        assert_eq!(missing.control_accent_style, ControlAccentStyle::ThemeAccent);
        let mono: InterfaceSettings = serde_json::from_str(r#"{"control_accent_style":"Monochrome"}"#).unwrap();
        assert_eq!(mono.control_accent_style, ControlAccentStyle::Monochrome);
        assert_eq!(ControlAccentStyle::from_setting("Monochrome"), Some(ControlAccentStyle::Monochrome));
        assert_eq!(ControlAccentStyle::from_setting("ThemeAccent"), Some(ControlAccentStyle::ThemeAccent));
    }
}

#[cfg(test)]
mod lyric_option_tests {
    use super::*;
    #[test]
    fn blur_strength_survives_legacy_settings_and_disable_enable() {
        let mut options: InterfaceSettings = serde_json::from_str("{}").unwrap();
        let original = options.lyric_display_options();
        assert_eq!(original.inactive_blur_strength, 100);
        options.lyrics_inactive_blur = false;
        options.lyrics_inactive_blur_strength = 165;
        let mut restored: InterfaceSettings = serde_json::from_str(&serde_json::to_string(&options).unwrap()).unwrap();
        assert!(!restored.lyric_display_options().inactive_blur);
        restored.lyrics_inactive_blur = true;
        assert_eq!(restored.lyric_display_options().inactive_blur_strength, 165);
        assert!(original.same_except_blur(restored.lyric_display_options()));
        restored.lyrics_text_size = 32;
        assert!(!original.same_except_blur(restored.lyric_display_options()));
        restored.lyrics_inactive_blur_strength = u32::MAX;
        assert_eq!(restored.lyric_display_options().inactive_blur_strength, 200);
    }

    #[test]
    fn original_lyric_motion_defaults_on_and_round_trips() {
        let default: InterfaceSettings = serde_json::from_str("{}").unwrap();
        assert!(default.lyric_display_options().inactive_blur);
        assert!(default.lyric_display_options().spring_scrolling);
        let disabled: InterfaceSettings = serde_json::from_str(
            r#"{"lyrics_inactive_blur":false,"lyrics_spring_scrolling":false}"#).unwrap();
        let restored: InterfaceSettings = serde_json::from_str(&serde_json::to_string(&disabled).unwrap()).unwrap();
        assert!(!restored.lyric_display_options().inactive_blur);
        assert!(!restored.lyric_display_options().spring_scrolling);
        assert!(restored.lyric_display_options().scale_enabled);
    }
    #[test]
    fn original_lyric_preferences_default_and_round_trip() {
        let mut s: InterfaceSettings = serde_json::from_str("{}").unwrap();
        assert!(s.lyric_display_options().translation);
        assert_eq!(s.lyric_display_options().alignment, "Center");
        assert_eq!(s.lyric_display_options().anchor, "Center");
        assert!(s.lyric_display_options().scale_enabled);
        s.lyrics_alignment = "Right".into();
        s.lyrics_current_line_anchor = "Upper".into();
        s.lyrics_current_line_scale = false;
        assert_eq!(s.lyric_display_options().alignment, "Right");
        assert_eq!(s.lyric_display_options().anchor, "Upper");
        assert_eq!(s.lyric_display_options().primary_inactive_size(), 28.);
        assert_eq!(s.lyric_display_options().primary_size(), 28.);
        assert_eq!(s.lyric_display_options().secondary_size(), 15.);
        s.lyrics_text_size = 16;
        assert_eq!(s.lyric_display_options().secondary_size(), 12.);
        s.lyrics_text_size = 99;
        assert_eq!(s.lyric_display_options().primary_size(), 48.);
        assert!(!s.lyric_display_options().romanization);
        assert!(s.lyric_display_options().word_timing && s.lyric_display_options().karaoke);
        s.lyrics_show_translation = false;
        s.lyrics_word_timing = false;
        let json = serde_json::to_string(&s).unwrap();
        let restored: InterfaceSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.lyric_display_options(), s.lyric_display_options());
        assert_eq!(restored.lyric_display_options().secondary_lines(Some(&"translation"), Some(&"romanization")), [None, None]);
        s.lyrics_show_translation = true; s.lyrics_show_romanization = true; s.lyrics_romanization_first = true;
        assert_eq!(s.lyric_display_options().secondary_lines(Some(&"translation"), Some(&"romanization")), [Some(&"romanization"), Some(&"translation")]);
        assert!(!restored.lyric_fill_enabled());
    }
}


#[cfg(test)]
mod motion_style_tests {
    use super::*;
    #[test]
    fn original_bright_uses_rounded_72_percent_and_defaults_to_elegant() {
        assert_eq!(InterfaceSettings::default().motion_style, UiMotionStyle::Elegant);
        let style=UiMotionStyle::Bright;
        assert_eq!([100,120,150,170,220,280,720].map(|v|style.duration_ms(v)),[72,86,108,122,158,202,518]);
        assert_eq!(UiMotionStyle::from_setting("Bright"),Some(style));
        assert_eq!(UiMotionStyle::from_setting("bright"),None);
        let serialized=serde_json::to_value(InterfaceSettings::default()).unwrap();
        assert_eq!(serialized["motion_style"],"Elegant");
        let mut fields=serialized.as_object().unwrap().clone();
        fields.remove("motion_style");
        let prior:InterfaceSettings=serde_json::from_value(serde_json::Value::Object(fields)).unwrap();
        assert_eq!(prior.motion_style,UiMotionStyle::Elegant);
    }
}

#[cfg(test)]
mod animation_rate_tests {
    use super::*;
    #[test]
    fn unlimited_has_no_software_limit_and_round_trips() {
        let mut settings=InterfaceSettings::default();
        assert_eq!(settings.animation_refresh_rate.limit_hz(),Some(60));
        settings.animation_refresh_rate=UiAnimationRate::Unlimited;
        assert_eq!(settings.animation_refresh_rate.limit_hz(),None);
        assert_eq!(UiAnimationRate::from_hz(0),None);
        let json=serde_json::to_value(&settings).unwrap();
        assert_eq!(json["animation_refresh_rate"],"Unlimited");
        let decoded:InterfaceSettings=serde_json::from_value(json).unwrap();
        assert_eq!(decoded.animation_refresh_rate,UiAnimationRate::Unlimited);
        assert_eq!(UiAnimationRate::from_setting_str("165"),None);
    }
}

#[cfg(test)]
#[test]
fn original_chinese_conversion_roundtrip_and_default() {
    let mut s = InterfaceSettings::default();
    assert_eq!(s.lyric_display_options().chinese_conversion, LyricChineseConversion::Off);
    s.lyrics_chinese_conversion = LyricChineseConversion::Traditional;
    let serialized = serde_json::to_value(&s).unwrap();
    let restored: InterfaceSettings = serde_json::from_value(serialized.clone()).unwrap();
    assert_eq!(restored.lyrics_chinese_conversion, LyricChineseConversion::Traditional);
    let mut legacy = serialized;
    legacy.as_object_mut().unwrap().remove("lyrics_chinese_conversion");
    assert_eq!(serde_json::from_value::<InterfaceSettings>(legacy).unwrap().lyrics_chinese_conversion, LyricChineseConversion::Off);
}
