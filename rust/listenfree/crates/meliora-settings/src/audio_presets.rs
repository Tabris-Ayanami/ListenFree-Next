//! Editable audio preset libraries. Defaults only seed a missing library;
//! an explicitly empty library remains empty after a restart. Presets never
//! contain unrelated playback/device/volume settings and use stable IDs.
use crate::{
    equalizer::{EqBandKind, EqBandSettings, EqualizerSettings, MAX_EQ_BANDS},
    spatial::{SpatialAudioSettings, SpatialPreset},
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub type EqCurve = Vec<EqBandSettings>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AudioPreset<T> {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub english_name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub english_description: Option<String>,
    pub value: T,
}

impl<T> AudioPreset<T> {
    pub fn label(&self, chinese: bool) -> &str {
        if chinese {
            &self.name
        } else {
            self.english_name.as_deref().unwrap_or(&self.name)
        }
    }

    pub fn description(&self, chinese: bool) -> Option<&str> {
        if chinese {
            self.description.as_deref()
        } else {
            self.english_description.as_deref().or(self.description.as_deref())
        }
    }
}

/// One model for all presets, including preinstalled ones. No protected
/// "system preset" flag: rename/delete/change apply identically.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PresetLibrary<T> {
    pub presets: Vec<AudioPreset<T>>,
    #[serde(default)]
    pub selected: Option<u64>,
    #[serde(default = "one")]
    next_id: u64,
    #[serde(default = "one")]
    next_custom: u64,
}

const fn one() -> u64 { 1 }

impl<T> PresetLibrary<T> {
    fn empty() -> Self {
        Self { presets: Vec::new(), selected: None, next_id: 1, next_custom: 1 }
    }

    fn fresh_id(&mut self) -> u64 {
        let mut id = self.next_id.max(1);
        while self.presets.iter().any(|preset| preset.id == id) {
            id = id.checked_add(1).unwrap_or(1);
        }
        self.next_id = id.checked_add(1).unwrap_or(1);
        id
    }

    fn insert(&mut self, name: String, english_name: Option<String>, description: Option<String>,
              english_description: Option<String>, value: T) -> u64 {
        let id = self.fresh_id();
        self.presets.push(AudioPreset {
            id, name, english_name, description, english_description, value,
        });
        id
    }

    /// Make a snapshot of the current sound, not a reset. Selection belongs to
    /// the newly created object and deleting that object never changes playback.
    pub fn add(&mut self, value: T) -> u64 {
        let mut n = self.next_custom.max(1);
        let (zh, en) = loop {
            let zh = format!("自定义{n}");
            let en = format!("Custom {n}");
            if !self.presets.iter().any(|p| {
                p.name == zh || p.name == en ||
                    p.english_name.as_deref() == Some(zh.as_str()) ||
                    p.english_name.as_deref() == Some(en.as_str())
            }) {
                break (zh, en);
            }
            n = n.checked_add(1).unwrap_or(1);
        };
        self.next_custom = n.checked_add(1).unwrap_or(1);
        let id = self.insert(zh, Some(en), None, None, value);
        self.selected = Some(id);
        id
    }

    pub fn get(&self, id: u64) -> Option<&AudioPreset<T>> {
        self.presets.iter().find(|p| p.id == id)
    }

    pub fn rename(&mut self, id: u64, name: &str, chinese: bool) -> bool {
        let name: String = name.trim().chars().take(64).collect();
        if name.is_empty() { return false; }
        if let Some(preset) = self.presets.iter_mut().find(|p| p.id == id) {
            if preset.label(chinese) == name.as_str() { return false; }
            // Explicitly renamed presets use the user's name in every language.
            preset.name = name;
            preset.english_name = None;
            true
        } else {
            false
        }
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let len = self.presets.len();
        self.presets.retain(|p| p.id != id);
        if self.selected == Some(id) { self.selected = None; }
        self.presets.len() != len
    }

    pub fn select(&mut self, id: u64) -> Option<T> where T: Clone {
        let value = self.get(id)?.value.clone();
        self.selected = Some(id);
        Some(value)
    }

    pub fn matching_id(&self, matches: impl Fn(&T) -> bool) -> Option<u64> {
        self.selected.and_then(|id| {
            self.get(id).filter(|p| matches(&p.value)).map(|p| p.id)
        }).or_else(|| self.presets.iter().find(|p| matches(&p.value)).map(|p| p.id))
    }

    /// Only called for explicit parameter changes made with the editing target
    /// set. Free-mode tuning never overwrites the saved curve.
    pub fn update(&mut self, id: u64, value: T) -> bool where T: PartialEq {
        if let Some(preset) = self.presets.iter_mut().find(|p| p.id == id) {
            if preset.value == value { return false; }
            preset.value = value;
            // A tuned scene is no longer necessarily the original acoustic
            // recipe; avoid retaining a misleading factory description.
            preset.description = None;
            preset.english_description = None;
            true
        } else { false }
    }

    fn sanitize(&mut self, sanitize_value: impl Fn(&mut T)) {
        // Settings can be edited outside the program. Repair invalid identity
        // keys rather than allowing two rendered rows to address one record.
        let mut seen = HashSet::new();
        let mut reserved: HashSet<u64> = self.presets.iter().map(|p| p.id).collect();
        let mut next = self.presets.iter().map(|p| p.id).max().unwrap_or(0)
            .checked_add(1).unwrap_or(1).max(self.next_id).max(1);
        for preset in &mut self.presets {
            if preset.id == 0 || !seen.insert(preset.id) {
                while reserved.contains(&next) || next == 0 {
                    next = next.checked_add(1).unwrap_or(1);
                }
                preset.id = next;
                reserved.insert(next);
                seen.insert(next);
                next = next.checked_add(1).unwrap_or(1);
            }
            preset.name = preset.name.trim().chars().take(64).collect();
            if preset.name.is_empty() { preset.name = format!("自定义{}", preset.id); }
            if let Some(english) = &mut preset.english_name {
                *english = english.trim().chars().take(64).collect();
                if english.is_empty() { preset.english_name = None; }
            }
            sanitize_value(&mut preset.value);
        }
        self.next_id = next;
        self.next_custom = self.next_custom.max(1);
        if self.selected.is_some_and(|id| !seen.contains(&id)) { self.selected = None; }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AudioPresets {
    pub equalizer: PresetLibrary<EqCurve>,
    pub spatial: PresetLibrary<SpatialAudioSettings>,
}

impl Default for AudioPresets {
    fn default() -> Self {
        let mut equalizer = PresetLibrary::empty();
        for preset in EQ_PRESETS {
            let bands = preset.bands.iter().map(|&(frequency, gain_db, q)| EqBandSettings {
                kind: EqBandKind::Bell, frequency, gain_db, q, enabled: true,
            }).collect();
            equalizer.insert(preset.label_zh.to_owned(), Some(preset.label_en.to_owned()), None, None, bands);
        }
        let mut spatial = PresetLibrary::empty();
        for preset in SpatialPreset::SCENES {
            let (zh, zh_desc) = spatial_scene_meta(preset, true);
            let (en, en_desc) = spatial_scene_meta(preset, false);
            spatial.insert(zh.to_owned(), Some(en.to_owned()), Some(zh_desc.to_owned()),
                Some(en_desc.to_owned()), preset.values());
        }
        Self { equalizer, spatial }
    }
}

impl AudioPresets {
    pub(crate) fn sanitize(&mut self) {
        self.equalizer.sanitize(|bands| {
            bands.truncate(MAX_EQ_BANDS);
            let mut eq = EqualizerSettings { bands: std::mem::take(bands), ..Default::default() };
            eq.sanitize();
            *bands = eq.bands;
        });
        self.spatial.sanitize(SpatialAudioSettings::sanitize);
    }
}

/// Match the old Flat behavior and near-equality tolerances, extended to all
/// saved filter types (including high-pass, notch and disabled bands).
pub fn eq_curve_matches(current: &[EqBandSettings], saved: &[EqBandSettings]) -> bool {
    if saved.is_empty() {
        return current.iter().all(|b| !b.enabled || (b.kind == EqBandKind::Bell && b.gain_db.abs() < 0.05));
    }
    current.len() == saved.len() && current.iter().zip(saved).all(|(a,b)|
        a.kind == b.kind && a.enabled == b.enabled &&
        (a.frequency - b.frequency).abs() < 1.0 &&
        (a.gain_db - b.gain_db).abs() < 0.05 &&
        (a.q - b.q).abs() < 0.05)
}

/// Scene enums describe the live DSP origin, not the identity of a library
/// record. Compare actual acoustic parameters; bypass remains a real preset.
pub fn spatial_matches(current: SpatialAudioSettings, saved: SpatialAudioSettings) -> bool {
    // Off has always represented bit-exact bypass, even when the global
    // switch was turned off while retaining previous acoustic parameters.
    if !current.enabled && !saved.enabled && saved.preset == SpatialPreset::Off {
        return true;
    }
    current.enabled == saved.enabled &&
        (current.stereo_width - saved.stereo_width).abs() < 0.0001 &&
        (current.room_size - saved.room_size).abs() < 0.0001 &&
        (current.room_mix - saved.room_mix).abs() < 0.0001 &&
        (current.crossfeed - saved.crossfeed).abs() < 0.0001 &&
        (current.bass_boost_db - saved.bass_boost_db).abs() < 0.0001 &&
        (current.vocal_clarity_db - saved.vocal_clarity_db).abs() < 0.0001
}

struct EqPreset {
    label_zh: &'static str,
    label_en: &'static str,
    bands: &'static [(f64, f64, f64)],
}

const EQ_PRESETS: &[EqPreset] = &[
    EqPreset {
        label_zh: "平坦",
        label_en: "Flat",
        bands: &[],
    },
    EqPreset {
        label_zh: "流行",
        label_en: "Pop",
        bands: &[
            (60.0, 2.5, 1.0),
            (250.0, -1.0, 1.2),
            (1_000.0, 1.5, 1.0),
            (3_500.0, 3.0, 1.2),
            (10_000.0, 2.0, 0.9),
        ],
    },
    EqPreset {
        label_zh: "摇滚",
        label_en: "Rock",
        bands: &[
            (60.0, 4.0, 0.9),
            (180.0, 2.0, 1.1),
            (750.0, -2.0, 1.2),
            (3_000.0, 3.5, 1.1),
            (8_000.0, 4.0, 0.9),
        ],
    },
    EqPreset {
        label_zh: "人声",
        label_en: "Vocal",
        bands: &[
            (100.0, -2.0, 0.9),
            (400.0, -1.0, 1.2),
            (1_500.0, 3.0, 1.0),
            (3_500.0, 4.0, 1.1),
            (10_000.0, 1.0, 0.8),
        ],
    },
    EqPreset {
        label_zh: "重低音",
        label_en: "Bass Boost",
        bands: &[
            (45.0, 5.5, 0.8),
            (100.0, 4.5, 0.9),
            (250.0, 1.5, 1.1),
            (1_000.0, -0.5, 1.0),
            (8_000.0, 1.0, 0.9),
        ],
    },
    EqPreset {
        label_zh: "古典",
        label_en: "Classical",
        bands: &[
            (60.0, 2.0, 0.8),
            (250.0, 1.0, 1.0),
            (1_200.0, -1.0, 1.2),
            (4_000.0, 2.0, 1.0),
            (12_000.0, 3.5, 0.8),
        ],
    },
    EqPreset {
        label_zh: "电子",
        label_en: "Electronic",
        bands: &[
            (50.0, 5.0, 0.85),
            (140.0, 3.0, 1.0),
            (600.0, -2.5, 1.2),
            (2_800.0, 2.5, 1.1),
            (10_000.0, 4.5, 0.9),
        ],
    },
];

pub fn spatial_scene_meta(preset: SpatialPreset, zh: bool) -> (&'static str, &'static str) {
    match preset {
        SpatialPreset::Off => {
            if zh {
                ("关闭", "原声直通")
            } else {
                ("Off", "Bit-exact bypass")
            }
        }
        SpatialPreset::ConcertHall => {
            if zh {
                ("音乐厅", "宽广厅堂混响")
            } else {
                ("Concert Hall", "Expansive hall")
            }
        }
        SpatialPreset::Theater => {
            if zh {
                ("剧场", "临场立体人声")
            } else {
                ("Theater", "Rich stage presence")
            }
        }
        SpatialPreset::Club => {
            if zh {
                ("俱乐部", "澎湃低频律动")
            } else {
                ("Club", "Deep punchy bass")
            }
        }
        SpatialPreset::Studio => {
            if zh {
                ("录音室", "精准近场监听")
            } else {
                ("Studio", "Tight near-field")
            }
        }
        SpatialPreset::Surround3D => {
            if zh {
                ("3D 环绕", "全景声场延展")
            } else {
                ("3D Surround", "Panoramic wrap")
            }
        }
        SpatialPreset::HeadphoneNatural => {
            if zh {
                ("耳机自然声场", "自然串扰减疲劳")
            } else {
                ("Headphone Natural", "Meier crossfeed")
            }
        }
        SpatialPreset::Custom => {
            if zh {
                ("自定义声场", "精细声学调校")
            } else {
                ("Custom", "Tuned acoustic stage")
            }
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_normal_mutable_records_and_empty_survives_round_trip() {
        let mut bank = AudioPresets::default();
        assert_eq!(bank.equalizer.presets.len(), 7);
        assert_eq!(bank.spatial.presets.len(), 7);
        let id = bank.equalizer.presets[0].id;
        assert!(bank.equalizer.rename(id, "我的平坦", true));
        assert_eq!(bank.equalizer.get(id).unwrap().label(false), "我的平坦");
        for id in bank.equalizer.presets.iter().map(|p| p.id).collect::<Vec<_>>() {
            assert!(bank.equalizer.remove(id));
        }
        for id in bank.spatial.presets.iter().map(|p| p.id).collect::<Vec<_>>() {
            assert!(bank.spatial.remove(id));
        }
        let json = serde_json::to_string(&bank).unwrap();
        let restored: AudioPresets = serde_json::from_str(&json).unwrap();
        assert!(restored.equalizer.presets.is_empty());
        assert!(restored.spatial.presets.is_empty());
    }

    #[test]
    fn add_select_rename_update_and_delete_do_not_touch_playback() {
        let mut settings = crate::Settings::default();
        let before = settings.playback.clone();
        let id = settings.audio_presets.equalizer.add(vec![EqBandSettings::default()]);
        assert_eq!(settings.audio_presets.equalizer.get(id).unwrap().label(true), "自定义1");
        assert_eq!(settings.audio_presets.equalizer.selected, Some(id));
        let mut curve = settings.audio_presets.equalizer.select(id).unwrap();
        curve[0].gain_db = 5.0;
        assert!(settings.audio_presets.equalizer.update(id, curve.clone()));
        assert_eq!(settings.audio_presets.equalizer.select(id), Some(curve));
        assert!(settings.audio_presets.equalizer.remove(id));
        assert_eq!(settings.audio_presets.equalizer.selected, None);
        assert_eq!(settings.playback, before);
        let next = settings.audio_presets.equalizer.add(vec![]);
        assert_ne!(next, id);
        assert_eq!(settings.audio_presets.equalizer.get(next).unwrap().label(true), "自定义2");
    }

    #[test]
    fn custom_spatial_records_are_mutable_and_numbering_survives_reload() {
        let mut bank = AudioPresets::default();
        let id = bank.spatial.add(SpatialPreset::Studio.values());
        assert_eq!(bank.spatial.get(id).unwrap().label(false), "Custom 1");
        let mut tuned = bank.spatial.select(id).unwrap();
        tuned.room_mix = 0.42;
        tuned.preset = SpatialPreset::Custom;
        assert!(bank.spatial.update(id, tuned));
        assert!(bank.spatial.rename(id, "Bedroom", false));
        let json = serde_json::to_string(&bank).unwrap();
        let mut restored: AudioPresets = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.spatial.get(id).unwrap().label(true), "Bedroom");
        assert_eq!(restored.spatial.select(id), Some(tuned));
        assert!(restored.spatial.remove(id));
        let next = restored.spatial.add(tuned);
        assert_ne!(next, id);
        assert_eq!(restored.spatial.get(next).unwrap().label(true), "自定义2");
    }

    #[test]
    fn matches_use_actual_parameters_and_selected_identity() {
        let mut library = AudioPresets::default();
        let curve = library.equalizer.presets[1].value.clone();
        let id = library.equalizer.add(curve.clone());
        assert_eq!(library.equalizer.matching_id(|v| eq_curve_matches(&curve, v)), Some(id));
        let mut free = curve.clone();
        free[0].gain_db += 2.0;
        assert!(!eq_curve_matches(&free, &curve));
        let mut spatial = SpatialPreset::Studio.values();
        spatial.preset = SpatialPreset::Custom;
        assert!(spatial_matches(spatial, SpatialPreset::Studio.values()));
        spatial.room_mix += 0.1;
        assert!(!spatial_matches(spatial, SpatialPreset::Studio.values()));
    }

    #[test]
    fn missing_section_migrates_without_changing_live_audio() {
        let settings = crate::settings_from_value(&serde_json::json!({
            "playback": {"equalizer": {"enabled": true, "volume_compensation": true,
                          "bands": [{"frequency": 500.0,"gain_db":2.0}]}}
        })).unwrap();
        assert_eq!(settings.audio_presets.equalizer.presets.len(), 7);
        assert_eq!(settings.playback.equalizer.bands[0].frequency, 500.0);
        assert!(settings.playback.equalizer.enabled && settings.playback.equalizer.volume_compensation);
        let mut value = serde_json::to_value(&settings).unwrap();
        value["audio_presets"]["equalizer"]["presets"] = serde_json::json!([]);
        let restored = crate::settings_from_value(&value).unwrap();
        assert!(restored.audio_presets.equalizer.presets.is_empty());
        assert_eq!(restored.playback, settings.playback);
    }
}
