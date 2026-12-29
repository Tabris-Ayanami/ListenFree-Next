use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::equalizer::EqualizerSettings;
use super::replaygain::ReplayGainSettings;
use super::spatial::SpatialAudioSettings;

fn default_keep_current_on_queue_clear() -> bool {
    // ListenFree 的清空列表默认移除全部曲目并停止播放。
    false
}

fn default_prevent_idle() -> bool {
    true
}
fn default_audio_cache_enabled() -> bool {
    true
}

/// 酷狗在线播放的格式/码率。更高的档位一般需要 VIP。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum OnlineQuality {
    #[default]
    Standard,
    High,
    Lossless,
    HiRes,
}

impl OnlineQuality {
    /// 传给酷狗播放地址接口的 `quality` 值。
    #[cfg(feature = "kugou")]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "128",
            Self::High => "320",
            Self::Lossless => "flac",
            Self::HiRes => "high",
        }
    }
}

/// Original SettingsPage.qml streaming quality, separate from upstream KuGou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LxStreamingQuality {
    #[default]
    #[serde(rename = "flac")]
    Lossless,
    #[serde(rename = "320k")]
    High,
    #[serde(rename = "128k")]
    Standard,
}
impl LxStreamingQuality {
    pub const fn as_setting_value(self) -> &'static str {
        match self { Self::Lossless => "flac", Self::High => "320k", Self::Standard => "128k" }
    }
    pub fn from_setting_value(value: &str) -> Option<Self> {
        match value { "flac" => Some(Self::Lossless), "320k" => Some(Self::High), "128k" => Some(Self::Standard), _ => None }
    }
}

/// Original SettingsPage.qml:784. Affects song activation only, not Play All.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PlayActionBehavior {
    #[default]
    AppendToQueue,
    ReplaceCurrentList,
}

impl PlayActionBehavior {
    pub const fn as_setting_value(self) -> &'static str {
        match self {
            Self::AppendToQueue => "AppendToQueue",
            Self::ReplaceCurrentList => "ReplaceCurrentList",
        }
    }
}

/// Exact original SettingsPage.qml playback.defaultMode values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PlaybackMode {
    #[default]
    LoopAll,
    Shuffle,
    LoopOne,
    Endless,
    StopAfterCurrent,
}
impl PlaybackMode {
    pub const fn as_setting_value(self) -> &'static str {
        match self {
            Self::LoopAll => "LoopAll",
            Self::Shuffle => "Shuffle",
            Self::LoopOne => "LoopOne",
            Self::Endless => "Endless",
            Self::StopAfterCurrent => "StopAfterCurrent",
        }
    }
    pub const fn cycle(self) -> Self {
        match self {
            Self::LoopAll => Self::LoopOne,
            Self::LoopOne => Self::Shuffle,
            Self::Shuffle => Self::StopAfterCurrent,
            Self::StopAfterCurrent | Self::Endless => Self::LoopAll,
        }
    }
    pub const fn toggle_endless(self) -> Self {
        if matches!(self, Self::Endless) { Self::LoopAll } else { Self::Endless }
    }
}

/// 用户设置的播放选项，会传给播放线程。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlaybackSettings {
    /// 播放线程是否应允许"关闭循环"。
    ///
    /// 如果该选项为 false（默认），把 RepeatState 设为 NotRepeating 的请求会正常
    /// 处理。如果设为 true，播放线程会把所有"关闭循环"的请求变成"开启循环"。
    /// 实际效果是循环模式选择按钮从 Repeating -> RepeatingOne 之间循环，而不是
    /// NotRepeating -> Repeating -> RepeatingOne。
    ///
    /// 默认为 false。
    #[serde(default)]
    pub always_repeat: bool,

    /// 决定播放线程处理"上一曲"请求时，是否在当前曲目已播放超过 5 秒后改为跳到
    /// 本曲开头。
    ///
    /// 如果为 false，"上一曲"请求总是播放队列里的上一首。如果为 true，"上一曲"
    /// 请求按上面描述的行为处理。
    ///
    /// 目前默认 false——未来可能会变，因为这个行为看来颇有争议（问到我的人里正好
    /// 一半一半，各半是否喜欢这个行为）
    #[serde(default)]
    pub prev_track_jump_first: bool,

    /// 决定清空队列时是否保留正在播放的曲目。
    ///
    /// 如果为 false，清空队列会移除全部曲目并停止播放。如果为 true，清空时队列里
    /// 会保留当前播放的曲目。
    ///
    /// ListenFree 默认 false；显式用户设置 true 仍保留当前曲目。
    #[serde(default = "default_keep_current_on_queue_clear")]
    pub keep_current_on_queue_clear: bool,

    /// ReplayGain 设置。
    #[serde(default)]
    pub replaygain: ReplayGainSettings,

    /// 参数化均衡器设置。
    #[serde(default)]
    pub equalizer: EqualizerSettings,

    /// 空间音效与声场设置。
    #[serde(default)]
    pub spatial: SpatialAudioSettings,

    /// Original audio.outputDeviceId; the literal default follows the OS.
    #[serde(default = "default_output_device_id", deserialize_with = "crate::deserialize_lenient")]
    pub output_device_id: String,
    /// Original audio.pauseOnDeviceRemoval, only for an explicitly chosen endpoint.
    #[serde(default = "default_pause_on_device_removal")]
    pub pause_on_device_removal: bool,

    /// 播放时是否阻止系统屏保与睡眠。
    #[serde(default = "default_prevent_idle")]
    pub prevent_idle: bool,
    #[serde(default)]
    pub auto_play_on_launch: bool,
    /// Original playback.restorePosition, independent from autoplay.
    #[serde(default = "default_restore_position")]
    pub restore_position: bool,
    #[serde(default, deserialize_with = "crate::deserialize_lenient")]
    pub play_action_behavior: PlayActionBehavior,
    /// Original playback.clearShuffleHistory: reshuffle at the end of a cycle.
    #[serde(default = "default_clear_shuffle_history")]
    pub clear_shuffle_history: bool,
    #[serde(default, deserialize_with = "crate::deserialize_lenient")]
    pub default_mode: Option<PlaybackMode>,
    /// Original playback.skipOnError: retry the next queue entry, bounded to five failures.
    #[serde(default = "default_skip_on_error")]
    pub skip_on_error: bool,
    /// Original playback.transition.smart, explicit opt-in (default off).
    #[serde(default)]
    pub smart_transition:bool,

    /// 启用后，当前曲目播放完毕即从队列移除。
    ///
    /// 默认为 false。
    #[serde(default)]
    pub consume: bool,

    /// 是否把在线曲目整曲缓存到磁盘（默认 true，保持既有行为）。
    /// 关闭后不再命中已有缓存，也不启动新的后台下载；已落盘文件由设置页手动清除。
    #[serde(default = "default_audio_cache_enabled")]
    pub audio_cache_enabled: bool,

    /// 酷狗在线播放音质。默认标准 128 kbps。
    #[serde(default, deserialize_with = "crate::deserialize_lenient")]
    pub online_quality: OnlineQuality,
    #[serde(default, deserialize_with = "crate::deserialize_lenient")]
    pub lx_streaming_quality: LxStreamingQuality,

    /// 在线（酷狗）下载写入的目录。`None` 表示用平台的默认 Downloads 文件夹。
    #[serde(default)]
    pub download_dir: Option<String>,
}

impl PlaybackSettings {
    /// 已配置的下载目录；未设置时用平台默认目录。
    #[cfg_attr(not(feature = "online_sources"), allow(dead_code))]
    pub fn effective_download_dir(&self) -> PathBuf {
        self.download_dir
            .as_deref()
            .filter(|p| !p.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(default_download_dir)
    }
}

/// 平台的默认 Downloads 文件夹（所有桌面系统都是 `~/Downloads`）。
#[cfg_attr(not(feature = "online_sources"), allow(dead_code))]
pub fn default_download_dir() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join("Downloads")
}

fn default_restore_position() -> bool { true }
fn default_output_device_id() -> String { "default".to_owned() }
fn default_pause_on_device_removal() -> bool { true }
fn default_clear_shuffle_history() -> bool { true }
fn default_skip_on_error() -> bool { true }

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            always_repeat: false,
            prev_track_jump_first: false,
            keep_current_on_queue_clear: default_keep_current_on_queue_clear(),
            replaygain: ReplayGainSettings::default(),
            equalizer: EqualizerSettings::default(),
            spatial: SpatialAudioSettings::default(),
            output_device_id: default_output_device_id(),
            pause_on_device_removal: default_pause_on_device_removal(),
            prevent_idle: default_prevent_idle(),
            auto_play_on_launch: false,
            restore_position: default_restore_position(),
            play_action_behavior: PlayActionBehavior::default(),
            clear_shuffle_history: default_clear_shuffle_history(),
            default_mode: None,
            skip_on_error: default_skip_on_error(),
            smart_transition:false,
            consume: false,
            audio_cache_enabled: true,
            online_quality: OnlineQuality::default(),
            lx_streaming_quality: LxStreamingQuality::default(),
            download_dir: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PlaybackSettings, PlayActionBehavior};

    #[test]
    fn original_streaming_quality_default_and_roundtrip() {
        use super::LxStreamingQuality;
        let mut settings: PlaybackSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.lx_streaming_quality, LxStreamingQuality::Lossless);
        for key in ["flac", "320k", "128k"] {
            settings.lx_streaming_quality = LxStreamingQuality::from_setting_value(key).unwrap();
            let restored: PlaybackSettings = serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
            assert_eq!(restored.lx_streaming_quality.as_setting_value(), key);
        }
        assert!(LxStreamingQuality::from_setting_value("HiRes").is_none());
    }

    #[test]
    fn original_modes_default_serialization_and_cycle() {
        use super::PlaybackMode::*;
        let missing: PlaybackSettings=serde_json::from_str("{}").unwrap();
        assert_eq!(missing.default_mode.unwrap_or_default(),LoopAll);
        let mut mode=LoopAll;
        for expected in [LoopOne,Shuffle,StopAfterCurrent,LoopAll] {
            mode=mode.cycle();assert_eq!(mode,expected);
        }
        assert_eq!(Shuffle.toggle_endless(),Endless);
        assert_eq!(Endless.toggle_endless(),LoopAll);
        assert_eq!(Endless.cycle(),LoopAll);
        for mode in [LoopAll,LoopOne,Shuffle,Endless,StopAfterCurrent] {
            let mut settings=PlaybackSettings::default();settings.default_mode=Some(mode);
            let json=serde_json::to_string(&settings).unwrap();
            let parsed:PlaybackSettings=serde_json::from_str(&json).unwrap();
            assert_eq!(parsed.default_mode,Some(mode));
        }
    }
    #[test]
    fn original_play_action_behavior_default_and_persistence() {
        let missing: PlaybackSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(missing.play_action_behavior, PlayActionBehavior::AppendToQueue);
        let chosen: PlaybackSettings = serde_json::from_str(r#"{"play_action_behavior":"ReplaceCurrentList"}"#).unwrap();
        let restored: PlaybackSettings = serde_json::from_str(&serde_json::to_string(&chosen).unwrap()).unwrap();
        assert_eq!(restored.play_action_behavior, PlayActionBehavior::ReplaceCurrentList);
        let unknown: PlaybackSettings = serde_json::from_str(r#"{"play_action_behavior":"unknown","restore_position":false}"#).unwrap();
        assert_eq!(unknown.play_action_behavior, PlayActionBehavior::AppendToQueue);
        assert!(!unknown.restore_position);
    }

    #[test]
    fn original_shuffle_history_default_and_persistence() {
        let missing: PlaybackSettings = serde_json::from_str("{}").unwrap();
        assert!(missing.clear_shuffle_history);
        let disabled: PlaybackSettings = serde_json::from_str(r#"{"clear_shuffle_history":false}"#).unwrap();
        let restored: PlaybackSettings = serde_json::from_str(&serde_json::to_string(&disabled).unwrap()).unwrap();
        assert!(!restored.clear_shuffle_history);
    }

    #[test]
    fn original_skip_on_error_defaults_on_and_persists_off() {
        let default: PlaybackSettings = serde_json::from_str("{}").unwrap();
        assert!(default.skip_on_error);
        let disabled: PlaybackSettings = serde_json::from_str(r#"{"skip_on_error":false}"#).unwrap();
        let restored: PlaybackSettings = serde_json::from_str(&serde_json::to_string(&disabled).unwrap()).unwrap();
        assert!(!restored.skip_on_error);
    }

    #[test]
    fn original_restore_position_default_is_independent_from_autoplay() {
        let missing: PlaybackSettings = serde_json::from_str("{}").unwrap();
        assert!(missing.restore_position);
        assert!(!missing.auto_play_on_launch);
        let disabled: PlaybackSettings = serde_json::from_str(r#"{"restore_position":false,"auto_play_on_launch":true}"#).unwrap();
        assert!(!disabled.restore_position);
        assert!(disabled.auto_play_on_launch);
    }

    #[test]
    fn listenfree_clear_queue_defaults_to_remove_all() {
        assert!(!PlaybackSettings::default().keep_current_on_queue_clear);
        let missing: PlaybackSettings = serde_json::from_str("{}").unwrap();
        assert!(!missing.keep_current_on_queue_clear);
    }

    #[test]
    fn explicit_keep_current_preference_survives_round_trip() {
        let chosen: PlaybackSettings =
            serde_json::from_str(r#"{"keep_current_on_queue_clear":true}"#).unwrap();
        assert!(chosen.keep_current_on_queue_clear);
        let encoded = serde_json::to_string(&chosen).unwrap();
        let restored: PlaybackSettings = serde_json::from_str(&encoded).unwrap();
        assert!(restored.keep_current_on_queue_clear);
    }
}
