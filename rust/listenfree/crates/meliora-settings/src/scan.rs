use camino::Utf8PathBuf;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MissingFolderPolicy {
    #[default]
    Ask,
    KeepInLibrary,
    DeleteFromLibrary,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ScanSettings {
    // An absent or incomplete config must not index a user's Music folders.
    #[serde(default)]
    pub paths: Vec<Utf8PathBuf>,
    #[serde(default, deserialize_with = "crate::deserialize_lenient")]
    pub missing_folder_policy: MissingFolderPolicy,
    #[serde(default)]
    pub slow_disk_mode: bool,
    #[serde(default)]
    pub watch_for_changes: bool,
}

impl Default for ScanSettings {
    fn default() -> Self {
        Self {
            paths: Vec::new(),
            missing_folder_policy: MissingFolderPolicy::default(),
            slow_disk_mode: false,
            watch_for_changes: false,
        }
    }
}

#[cfg(test)]
mod preview_tests {
    use super::*;

    #[test]
    fn absent_or_partial_settings_do_not_select_music() {
        let defaults = ScanSettings::default();
        assert!(defaults.paths.is_empty());
        assert!(!defaults.watch_for_changes);
        for json in ["{}", r#"{"paths":[]}"#, r#"{"slow_disk_mode":true}"#] {
            let scan: ScanSettings = serde_json::from_str(json).unwrap();
            assert!(scan.paths.is_empty());
            assert!(!scan.watch_for_changes);
        }
    }

    #[test]
    fn selected_paths_and_watching_are_preserved() {
        let scan: ScanSettings = serde_json::from_str(
            r#"{"paths":["C:/synthetic/library"],"watch_for_changes":true}"#,
        )
        .unwrap();
        assert_eq!(scan.paths, [Utf8PathBuf::from("C:/synthetic/library")]);
        assert!(scan.watch_for_changes);
    }
}
