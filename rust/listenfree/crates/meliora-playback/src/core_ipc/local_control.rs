//! The existing GUI command contract projected onto the authenticated local
//! service. Queue entries carry library identity, not decoder/session secrets.
//! Source authorization and autonomous online/Endless ownership are deliberately
//! not represented here until those services live in the core.
use super::{Action, MAX_ENTRIES, Request, Snapshot, is_local_path};
use crate::{
    events::{PlaybackCommand, RepeatState},
    queue::QueueItemData,
    thread::PlaybackState,
};
use anyhow::{Result, bail, ensure};
use meliora_settings::{
    equalizer::EqualizerSettings,
    playback::{PlaybackMode, PlaybackSettings},
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalItem {
    pub path: PathBuf,
    pub db_id: Option<i64>,
    pub album_id: Option<i64>,
    pub duration_s: Option<i64>,
}
impl LocalItem {
    pub fn from_queue(item: QueueItemData) -> Result<Self> {
        #[cfg(feature = "online_sources")]
        ensure!(
            item.online_identity().is_none(),
            "online queue requires core source authorization"
        );
        ensure!(is_local_path(item.get_path()), "non-local queue item");
        Ok(Self {
            path: item.get_path().clone(),
            db_id: item.get_db_id(),
            album_id: item.get_db_album_id(),
            duration_s: item.known_duration(),
        })
    }
    fn resolve(self) -> Result<QueueItemData> {
        ensure!(
            is_local_path(&self.path) && self.path.is_file(),
            "local audio file unavailable"
        );
        ensure!(
            self.db_id.is_none_or(|v| v > 0) && self.album_id.is_none_or(|v| v > 0),
            "invalid library identity"
        );
        ensure!(
            self.duration_s
                .is_none_or(|v| (0..=i64::MAX / 1000).contains(&v)),
            "invalid duration"
        );
        let item = QueueItemData::new(self.path, self.db_id, self.album_id);
        item.set_known_duration(self.duration_s);
        Ok(item)
    }
}
fn encode_items(items: Vec<QueueItemData>) -> Result<Vec<LocalItem>> {
    ensure!(items.len() <= MAX_ENTRIES, "local queue too large");
    items.into_iter().map(LocalItem::from_queue).collect()
}
fn resolve_items(items: Vec<LocalItem>) -> Result<Vec<QueueItemData>> {
    ensure!(items.len() <= MAX_ENTRIES, "local queue too large");
    items.into_iter().map(LocalItem::resolve).collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum LocalControl {
    Activate {
        item: LocalItem,
        replacement: Option<Vec<LocalItem>>,
    },
    Enqueue {
        items: Vec<LocalItem>,
    },
    Insert {
        items: Vec<LocalItem>,
        index: usize,
    },
    Replace {
        items: Vec<LocalItem>,
        index: Option<usize>,
    },
    RemoveMany {
        indices: Vec<usize>,
    },
    MoveMany {
        indices: Vec<usize>,
        to: usize,
    },
    Undo,
    Repeat {
        state: RepeatState,
    },
    Shuffle {
        enabled: Option<bool>,
    },
    CycleMode,
    StopAfterCurrent,
    Settings {
        settings: PlaybackSettings,
    },
    Equalizer {
        settings: EqualizerSettings,
    },
    PositionBroadcast {
        active: bool,
    },
}
impl LocalControl {
    pub(super) fn requires_revision(&self) -> bool {
        matches!(
            self,
            Self::Activate { .. }
                | Self::Insert { .. }
                | Self::Replace { .. }
                | Self::RemoveMany { .. }
                | Self::MoveMany { .. }
                | Self::Undo
        )
    }
    pub(super) fn resolve(self) -> Result<PlaybackCommand> {
        Ok(match self {
            Self::Activate { item, replacement } => PlaybackCommand::ActivateTrack {
                item: item.resolve()?,
                replacement: replacement.map(resolve_items).transpose()?,
            },
            Self::Enqueue { items } => PlaybackCommand::QueueList(resolve_items(items)?),
            Self::Insert { items, index } => PlaybackCommand::InsertListAt {
                items: resolve_items(items)?,
                position: index,
            },
            Self::Replace { items, index } => {
                let items = resolve_items(items)?;
                if let Some(index) = index {
                    ensure!(index < items.len(), "invalid replacement index");
                    PlaybackCommand::ReplaceQueueWithIndex(items, index)
                } else {
                    PlaybackCommand::ReplaceQueue(items)
                }
            }
            Self::RemoveMany { indices } => {
                ensure!(
                    !indices.is_empty() && indices.len() <= MAX_ENTRIES,
                    "invalid queue indices"
                );
                PlaybackCommand::RemoveItems(indices)
            }
            Self::MoveMany { indices, to } => {
                ensure!(
                    !indices.is_empty() && indices.len() <= MAX_ENTRIES,
                    "invalid queue indices"
                );
                ensure!(
                    indices.windows(2).all(|pair| pair[0] < pair[1]),
                    "move indices must be unique and ordered"
                );
                PlaybackCommand::MoveItems { indices, to }
            }
            Self::Undo => PlaybackCommand::Undo,
            Self::Repeat { state } => PlaybackCommand::SetRepeat(state),
            Self::Shuffle { enabled } => match enabled {
                Some(v) => PlaybackCommand::SetShuffle(v),
                None => PlaybackCommand::ToggleShuffle,
            },
            Self::CycleMode => PlaybackCommand::CyclePlaybackMode,
            Self::StopAfterCurrent => PlaybackCommand::StopAfterCurrent,
            Self::Settings { mut settings } => {
                // Host retains its own actual playback mode and has no authority
                // to access the GUI's download directory or online cache.
                settings.default_mode = None;
                settings.download_dir = None;
                settings.audio_cache_enabled = false;
                settings.equalizer.sanitize();
                PlaybackCommand::SettingsChanged(settings)
            }
            Self::Equalizer { mut settings } => {
                settings.sanitize();
                PlaybackCommand::SetEqualizer(settings)
            }
            Self::PositionBroadcast { active } => {
                PlaybackCommand::SetPositionBroadcastActive(active)
            }
        })
    }
}

impl Request {
    /// Convert an existing PlaybackInterface command into the local core wire
    /// contract. Every command is scoped to a concrete authenticated lifetime;
    /// indexed edits and seeking additionally use the authoritative snapshot.
    pub fn from_local_command(command: PlaybackCommand, snapshot: &Snapshot) -> Result<Self> {
        use PlaybackCommand as P;
        let action = match command {
            P::Play => Action::Play,
            P::Pause => Action::Pause,
            #[cfg(any(windows, target_os = "linux"))]
            P::Stop => Action::Stop,
            #[cfg(not(windows))]
            P::TogglePlayPause => {
                if snapshot.state == PlaybackState::Playing {
                    Action::Pause
                } else {
                    Action::Play
                }
            }
            P::Next => Action::Next,
            P::Previous => Action::Previous,
            P::ClearQueue => Action::Clear,
            P::Jump(index) => Action::Jump { index },
            P::RemoveItem(index) => Action::Remove { index },
            P::MoveItem { from, to } => Action::Move { from, to },
            P::Seek(v) => {
                ensure!(
                    v.is_finite() && v >= 0. && v <= u64::MAX as f64 / 1000.,
                    "invalid seek"
                );
                ensure!(snapshot.current_uid.is_some(), "no active track");
                Action::Seek {
                    position_ms: (v * 1000.).round() as u64,
                }
            }
            P::SetVolume(value) => Action::Volume { value },
            P::SetPlaybackMode(mode) => {
                ensure!(
                    mode != PlaybackMode::Endless,
                    "endless requires core catalog"
                );
                Action::Mode { mode }
            }
            P::ActivateTrack { item, replacement } => Action::Local {
                control: LocalControl::Activate {
                    item: LocalItem::from_queue(item)?,
                    replacement: replacement.map(encode_items).transpose()?,
                },
            },
            P::Queue(item) => Action::Local {
                control: LocalControl::Enqueue {
                    items: vec![LocalItem::from_queue(item)?],
                },
            },
            P::QueueList(items) => Action::Local {
                control: LocalControl::Enqueue {
                    items: encode_items(items)?,
                },
            },
            P::InsertAt { item, position } => Action::Local {
                control: LocalControl::Insert {
                    items: vec![LocalItem::from_queue(item)?],
                    index: position,
                },
            },
            P::InsertListAt { items, position } => Action::Local {
                control: LocalControl::Insert {
                    items: encode_items(items)?,
                    index: position,
                },
            },
            P::ReplaceQueue(items) => Action::Local {
                control: LocalControl::Replace {
                    items: encode_items(items)?,
                    index: None,
                },
            },
            P::ReplaceQueueWithIndex(items, index) => Action::Local {
                control: LocalControl::Replace {
                    items: encode_items(items)?,
                    index: Some(index),
                },
            },
            P::RemoveItems(indices) => Action::Local {
                control: LocalControl::RemoveMany { indices },
            },
            P::MoveItems { indices, to } => Action::Local {
                control: LocalControl::MoveMany { indices, to },
            },
            P::Undo => Action::Local {
                control: LocalControl::Undo,
            },
            P::SetRepeat(state) => Action::Local {
                control: LocalControl::Repeat { state },
            },
            P::SetShuffle(v) => Action::Local {
                control: LocalControl::Shuffle { enabled: Some(v) },
            },
            P::ToggleShuffle => Action::Local {
                control: LocalControl::Shuffle { enabled: None },
            },
            P::CyclePlaybackMode => Action::Local {
                control: LocalControl::CycleMode,
            },
            P::StopAfterCurrent => Action::Local {
                control: LocalControl::StopAfterCurrent,
            },
            P::SettingsChanged(mut settings) => {
                settings.download_dir = None;
                settings.audio_cache_enabled = false;
                Action::Local {
                    control: LocalControl::Settings { settings },
                }
            }
            P::SetEqualizer(settings) => Action::Local {
                control: LocalControl::Equalizer { settings },
            },
            P::SetPositionBroadcastActive(active) => Action::Local {
                control: LocalControl::PositionBroadcast { active },
            },
            _ => bail!("command requires core-owned session/catalog/source integration"),
        };
        let expected_revision = match &action {
            Action::Replace { .. }
            | Action::Clear
            | Action::Jump { .. }
            | Action::Remove { .. }
            | Action::Move { .. } => Some(snapshot.queue_revision),
            Action::Local { control } if control.requires_revision() => {
                Some(snapshot.queue_revision)
            }
            _ => None,
        };
        let expected_uid = matches!(action, Action::Seek { .. })
            .then_some(snapshot.current_uid)
            .flatten();
        Ok(Self {
            action,
            known_revision: Some(snapshot.queue_revision),
            expected_instance: Some(snapshot.instance),
            expected_revision,
            expected_uid,
        })
    }
}
