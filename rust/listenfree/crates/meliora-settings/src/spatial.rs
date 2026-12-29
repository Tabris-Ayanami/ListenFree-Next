use serde::{Deserialize, Deserializer, Serialize};

pub const MIN_STEREO_WIDTH: f32 = 0.0;
pub const MAX_STEREO_WIDTH: f32 = 2.0;
pub const DEFAULT_STEREO_WIDTH: f32 = 1.0;

pub const MIN_ROOM_SIZE: f32 = 0.0;
pub const MAX_ROOM_SIZE: f32 = 1.0;
pub const DEFAULT_ROOM_SIZE: f32 = 0.35;

pub const MIN_ROOM_MIX: f32 = 0.0;
pub const MAX_ROOM_MIX: f32 = 1.0;
pub const DEFAULT_ROOM_MIX: f32 = 0.0;

pub const MIN_CROSSFEED: f32 = 0.0;
pub const MAX_CROSSFEED: f32 = 1.0;
pub const DEFAULT_CROSSFEED: f32 = 0.0;

pub const MIN_BASS_BOOST_DB: f32 = 0.0;
pub const MAX_BASS_BOOST_DB: f32 = 12.0;
pub const DEFAULT_BASS_BOOST_DB: f32 = 0.0;

pub const MIN_VOCAL_CLARITY_DB: f32 = 0.0;
pub const MAX_VOCAL_CLARITY_DB: f32 = 6.0;
pub const DEFAULT_VOCAL_CLARITY_DB: f32 = 0.0;

#[inline]
fn clamp_finite_f32(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

/// 空间音效与声场预设场景。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpatialPreset {
    #[default]
    Off,
    ConcertHall,
    Theater,
    Club,
    Studio,
    #[serde(alias = "surround_3d")]
    Surround3D,
    HeadphoneNatural,
    Custom,
}

impl SpatialPreset {
    /// UI 声场卡片展示的内置场景顺序。
    pub const SCENES: [Self; 7] = [
        Self::Off,
        Self::ConcertHall,
        Self::Theater,
        Self::Club,
        Self::Studio,
        Self::Surround3D,
        Self::HeadphoneNatural,
    ];

    /// 各场景经音乐声学调校的参数集。
    pub const fn values(self) -> SpatialAudioSettings {
        match self {
            Self::Off => SpatialAudioSettings {
                enabled: false,
                preset: Self::Off,
                stereo_width: DEFAULT_STEREO_WIDTH,
                room_size: DEFAULT_ROOM_SIZE,
                room_mix: DEFAULT_ROOM_MIX,
                crossfeed: DEFAULT_CROSSFEED,
                bass_boost_db: DEFAULT_BASS_BOOST_DB,
                vocal_clarity_db: DEFAULT_VOCAL_CLARITY_DB,
            },
            Self::ConcertHall => SpatialAudioSettings {
                enabled: true,
                preset: Self::ConcertHall,
                stereo_width: 1.32,
                room_size: 0.82,
                room_mix: 0.34,
                crossfeed: 0.12,
                bass_boost_db: 1.5,
                vocal_clarity_db: 1.0,
            },
            Self::Theater => SpatialAudioSettings {
                enabled: true,
                preset: Self::Theater,
                stereo_width: 1.24,
                room_size: 0.62,
                room_mix: 0.24,
                crossfeed: 0.10,
                bass_boost_db: 2.5,
                vocal_clarity_db: 2.2,
            },
            Self::Club => SpatialAudioSettings {
                enabled: true,
                preset: Self::Club,
                stereo_width: 1.18,
                room_size: 0.48,
                room_mix: 0.22,
                crossfeed: 0.05,
                bass_boost_db: 5.5,
                vocal_clarity_db: 1.2,
            },
            Self::Studio => SpatialAudioSettings {
                enabled: true,
                preset: Self::Studio,
                stereo_width: 1.04,
                room_size: 0.22,
                room_mix: 0.08,
                crossfeed: 0.18,
                bass_boost_db: 0.0,
                vocal_clarity_db: 1.5,
            },
            Self::Surround3D => SpatialAudioSettings {
                enabled: true,
                preset: Self::Surround3D,
                stereo_width: 1.65,
                room_size: 0.72,
                room_mix: 0.28,
                crossfeed: 0.0,
                bass_boost_db: 3.0,
                vocal_clarity_db: 2.0,
            },
            Self::HeadphoneNatural => SpatialAudioSettings {
                enabled: true,
                preset: Self::HeadphoneNatural,
                stereo_width: 0.92,
                room_size: 0.28,
                room_mix: 0.10,
                crossfeed: 0.62,
                bass_boost_db: 1.0,
                vocal_clarity_db: 0.8,
            },
            Self::Custom => SpatialAudioSettings {
                enabled: true,
                preset: Self::Custom,
                stereo_width: DEFAULT_STEREO_WIDTH,
                room_size: DEFAULT_ROOM_SIZE,
                room_mix: DEFAULT_ROOM_MIX,
                crossfeed: DEFAULT_CROSSFEED,
                bass_boost_db: DEFAULT_BASS_BOOST_DB,
                vocal_clarity_db: DEFAULT_VOCAL_CLARITY_DB,
            },
        }
    }
}

/// 空间音效与声场参数设置。既是 DSP 线格式，也是持久化配置。
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct SpatialAudioSettings {
    /// 全局空间音效开关。
    pub enabled: bool,
    /// 当前场景预设。
    pub preset: SpatialPreset,
    /// Mid-Side 声场宽度（0.0 = 单声道，1.0 = 原声，2.0 = 极致宽广）。
    pub stereo_width: f32,
    /// 虚拟空间规模（0.0..=1.0），控制混响反馈与高频阻尼。
    pub room_size: f32,
    /// 空间混响干湿比（0.0..=1.0）。
    pub room_mix: f32,
    /// 耳机自然串扰（Meier crossfeed，0.0..=1.0）。
    pub crossfeed: f32,
    /// 80 Hz 低频搁架增强（0.0..=12.0 dB）。
    pub bass_boost_db: f32,
    /// 3.0 kHz 人声临场感搁架（0.0..=6.0 dB）。
    pub vocal_clarity_db: f32,
}

impl Default for SpatialAudioSettings {
    fn default() -> Self {
        SpatialPreset::Off.values()
    }
}

impl SpatialAudioSettings {
    /// 将所有浮点参数钳位到有限合法区间。
    pub fn sanitize(&mut self) {
        self.stereo_width = clamp_finite_f32(
            self.stereo_width,
            MIN_STEREO_WIDTH,
            MAX_STEREO_WIDTH,
            DEFAULT_STEREO_WIDTH,
        );
        self.room_size = clamp_finite_f32(
            self.room_size,
            MIN_ROOM_SIZE,
            MAX_ROOM_SIZE,
            DEFAULT_ROOM_SIZE,
        );
        self.room_mix = clamp_finite_f32(
            self.room_mix,
            MIN_ROOM_MIX,
            MAX_ROOM_MIX,
            DEFAULT_ROOM_MIX,
        );
        self.crossfeed = clamp_finite_f32(
            self.crossfeed,
            MIN_CROSSFEED,
            MAX_CROSSFEED,
            DEFAULT_CROSSFEED,
        );
        self.bass_boost_db = clamp_finite_f32(
            self.bass_boost_db,
            MIN_BASS_BOOST_DB,
            MAX_BASS_BOOST_DB,
            DEFAULT_BASS_BOOST_DB,
        );
        self.vocal_clarity_db = clamp_finite_f32(
            self.vocal_clarity_db,
            MIN_VOCAL_CLARITY_DB,
            MAX_VOCAL_CLARITY_DB,
            DEFAULT_VOCAL_CLARITY_DB,
        );
    }

    /// 应用场景预设参数。
    pub fn apply_preset(&mut self, preset: SpatialPreset) {
        *self = preset.values();
    }
}

fn default_stereo_width() -> f32 {
    DEFAULT_STEREO_WIDTH
}
fn default_room_size() -> f32 {
    DEFAULT_ROOM_SIZE
}

impl<'de> Deserialize<'de> for SpatialAudioSettings {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(default)]
        struct Raw {
            enabled: bool,
            #[serde(deserialize_with = "crate::deserialize_lenient")]
            preset: SpatialPreset,
            #[serde(default = "default_stereo_width")]
            stereo_width: f32,
            #[serde(default = "default_room_size")]
            room_size: f32,
            room_mix: f32,
            crossfeed: f32,
            bass_boost_db: f32,
            vocal_clarity_db: f32,
        }
        impl Default for Raw {
            fn default() -> Self {
                Self {
                    enabled: false,
                    preset: SpatialPreset::Off,
                    stereo_width: DEFAULT_STEREO_WIDTH,
                    room_size: DEFAULT_ROOM_SIZE,
                    room_mix: DEFAULT_ROOM_MIX,
                    crossfeed: DEFAULT_CROSSFEED,
                    bass_boost_db: DEFAULT_BASS_BOOST_DB,
                    vocal_clarity_db: DEFAULT_VOCAL_CLARITY_DB,
                }
            }
        }
        let raw = Raw::deserialize(deserializer)?;
        let mut settings = Self {
            enabled: raw.enabled,
            preset: raw.preset,
            stereo_width: raw.stereo_width,
            room_size: raw.room_size,
            room_mix: raw.room_mix,
            crossfeed: raw.crossfeed,
            bass_boost_db: raw.bass_boost_db,
            vocal_clarity_db: raw.vocal_clarity_db,
        };
        settings.sanitize();
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_empty_json_match() {
        let def = SpatialAudioSettings::default();
        assert!(!def.enabled);
        assert_eq!(def.preset, SpatialPreset::Off);
        assert_eq!(def.stereo_width, 1.0);
        assert_eq!(def.room_size, 0.35);
        assert_eq!(def.room_mix, 0.0);
        assert_eq!(def.crossfeed, 0.0);
        assert_eq!(def.bass_boost_db, 0.0);
        assert_eq!(def.vocal_clarity_db, 0.0);

        let parsed: SpatialAudioSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(parsed, def);
    }

    #[test]
    fn sanitize_clamps_out_of_range_and_non_finite() {
        let mut s = SpatialAudioSettings {
            enabled: true,
            preset: SpatialPreset::Custom,
            stereo_width: 9.0,
            room_size: -2.0,
            room_mix: f32::NAN,
            crossfeed: f32::INFINITY,
            bass_boost_db: 42.0,
            vocal_clarity_db: f32::NEG_INFINITY,
        };
        s.sanitize();
        assert_eq!(s.stereo_width, MAX_STEREO_WIDTH);
        assert_eq!(s.room_size, MIN_ROOM_SIZE);
        assert_eq!(s.room_mix, DEFAULT_ROOM_MIX);
        assert_eq!(s.crossfeed, DEFAULT_CROSSFEED);
        assert_eq!(s.bass_boost_db, MAX_BASS_BOOST_DB);
        assert_eq!(s.vocal_clarity_db, DEFAULT_VOCAL_CLARITY_DB);
    }

    #[test]
    fn presets_are_valid_and_round_trip() {
        for preset in [
            SpatialPreset::Off,
            SpatialPreset::ConcertHall,
            SpatialPreset::Theater,
            SpatialPreset::Club,
            SpatialPreset::Studio,
            SpatialPreset::Surround3D,
            SpatialPreset::HeadphoneNatural,
            SpatialPreset::Custom,
        ] {
            let mut val = preset.values();
            let before = val;
            val.sanitize();
            assert_eq!(val, before, "preset {preset:?} must be within bounds");
            let encoded = serde_json::to_string(&val).unwrap();
            let decoded: SpatialAudioSettings = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded, val);
        }

        // Unknown future preset string falls back gracefully without corrupting settings.
        let unknown: SpatialAudioSettings =
            serde_json::from_str(r#"{"enabled":true,"preset":"future_dome","stereo_width":1.5}"#)
                .unwrap();
        assert!(unknown.enabled);
        assert_eq!(unknown.preset, SpatialPreset::Off);
        assert_eq!(unknown.stereo_width, 1.5);
    }
}
