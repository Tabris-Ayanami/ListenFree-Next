//! The existing GUI command contract projected onto the authenticated local
//! service. Queue entries carry library identity, not decoder/session secrets.
//! Authorized LX occurrences are represented only by stable catalog identity
//! when the host explicitly binds the matching portable GUI source profile.
//! Other providers and autonomous Endless remain distinct integration work.
#[cfg(feature = "online_sources")]
use super::source_control::AuthorizedCoreQueue;
use super::{Action, MAX_ENTRIES, Request, Snapshot, is_local_path};
use crate::{
    events::{PlaybackCommand, RepeatState},
    queue::QueueItemData,
};
use anyhow::{Result, bail, ensure};
use meliora_core::source_store::SourceSelection;
use meliora_settings::{
    equalizer::EqualizerSettings,
    playback::{PlaybackMode, PlaybackSettings},
    spatial::SpatialAudioSettings,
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
    #[cfg(feature = "online_sources")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorized: Option<AuthorizedCoreQueue>,
}
impl LocalItem {
    pub fn from_queue(item: QueueItemData) -> Result<Self> {
        #[cfg(feature = "online_sources")]
        if let Some(authorized) = AuthorizedCoreQueue::from_item(&item)? {
            return Ok(Self {
                path: item.get_path().clone(),
                db_id: None,
                album_id: None,
                duration_s: item.known_duration(),
                authorized: Some(authorized),
            });
        }
        ensure!(is_local_path(item.get_path()), "non-local queue item");
        Ok(Self {
            path: item.get_path().clone(),
            db_id: item.get_db_id(),
            album_id: item.get_db_album_id(),
            duration_s: item.known_duration(),
            #[cfg(feature = "online_sources")]
            authorized: None,
        })
    }
    fn is_authorized(&self) -> bool {
        #[cfg(feature = "online_sources")]
        {
            self.authorized.is_some()
        }
        #[cfg(not(feature = "online_sources"))]
        {
            false
        }
    }
    fn resolve(self, selection: Option<&SourceSelection>) -> Result<QueueItemData> {
        #[cfg(feature = "online_sources")]
        if let Some(authorized) = self.authorized {
            ensure!(
                self.db_id.is_none()
                    && self.album_id.is_none()
                    && self.path == authorized.track.queue_marker(),
                "source occurrence supplied unrelated path or library identity"
            );
            return authorized.resolve(selection);
        }
        #[cfg(not(feature = "online_sources"))]
        let _ = selection;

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
fn resolve_items(
    items: Vec<LocalItem>,
    selection: Option<&SourceSelection>,
) -> Result<Vec<QueueItemData>> {
    ensure!(items.len() <= MAX_ENTRIES, "local queue too large");
    items
        .into_iter()
        .map(|item| item.resolve(selection))
        .collect()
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
    ToggleEndless,
    StopAfterCurrent,
    Settings {
        settings: PlaybackSettings,
    },
    Equalizer {
        settings: EqualizerSettings,
    },
    SpatialAudio {
        settings: SpatialAudioSettings,
    },
    PositionBroadcast {
        active: bool,
    },
    #[cfg(feature = "online_sources")]
    SourceAuthorizationChanged,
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
    fn contains_authorized(&self) -> bool {
        match self {
            Self::Activate { item, replacement } => {
                item.is_authorized()
                    || replacement
                        .as_ref()
                        .is_some_and(|entries| entries.iter().any(LocalItem::is_authorized))
            }
            Self::Enqueue { items } | Self::Insert { items, .. } | Self::Replace { items, .. } => {
                items.iter().any(LocalItem::is_authorized)
            }
            _ => false,
        }
    }
    pub(super) fn resolve(self, allow_sources: bool) -> Result<PlaybackCommand> {
        // A mixed batch validates the existing disk-backed approval once;
        // every actual decoder open and online prefetch revalidates it again.
        let selection = if self.contains_authorized() {
            ensure!(
                allow_sources,
                "independent core is not bound to an approved source profile"
            );
            let selected = meliora_core::source_store::current_selection(
                &meliora_core::source_store::profile_store(),
            )
            .ok().flatten();
            // A Bilibili occurrence has its own disk-backed account grant; LX
            // occurrences still fail closed when the selection is absent.
            selected
        } else {
            None
        };
        let selection = selection.as_ref();
        Ok(match self {
            Self::Activate { item, replacement } => PlaybackCommand::ActivateTrack {
                item: item.resolve(selection)?,
                replacement: replacement
                    .map(|items| resolve_items(items, selection))
                    .transpose()?,
            },
            Self::Enqueue { items } => PlaybackCommand::QueueList(resolve_items(items, selection)?),
            Self::Insert { items, index } => PlaybackCommand::InsertListAt {
                items: resolve_items(items, selection)?,
                position: index,
            },
            Self::Replace { items, index } => {
                let items = resolve_items(items, selection)?;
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
            Self::ToggleEndless => PlaybackCommand::ToggleEndless,
            Self::StopAfterCurrent => PlaybackCommand::StopAfterCurrent,
            Self::Settings { mut settings } => {
                // Host retains its actual mode. Download remains a GUI
                // operation. Cache is only allowed in the explicitly bound
                // source profile and follows its existing playback setting.
                settings.default_mode = None;
                settings.download_dir = None;
                if !allow_sources {
                    settings.audio_cache_enabled = false;
                }
                settings.equalizer.sanitize();
                settings.spatial.sanitize();
                use meliora_settings::equalizer::clamp_finite;
                settings.replaygain.preamp_db =
                    clamp_finite(settings.replaygain.preamp_db, -6.0, 6.0, 0.0);
                settings.replaygain.fallback_preamp_db =
                    clamp_finite(settings.replaygain.fallback_preamp_db, -6.0, 6.0, 0.0);
                PlaybackCommand::SettingsChanged(settings)
            }
            Self::Equalizer { mut settings } => {
                settings.sanitize();
                PlaybackCommand::SetEqualizer(settings)
            }
            Self::SpatialAudio { mut settings } => {
                settings.sanitize();
                PlaybackCommand::SetSpatialAudio(settings)
            }
            Self::PositionBroadcast { active } => {
                PlaybackCommand::SetPositionBroadcastActive(active)
            }
            #[cfg(feature = "online_sources")]
            Self::SourceAuthorizationChanged => {
                ensure!(
                    allow_sources,
                    "source notifications require a bound profile"
                );
                PlaybackCommand::SourceAuthorizationChanged
            }
        })
    }
}

/// True when a GUI command is an intentional no-op for the connected core's
/// capability profile (for instance, online source authorization notifications
/// when attached to a non-authorized Library core).
pub(crate) fn is_noop_for_snapshot(command: &PlaybackCommand, snapshot: &Snapshot) -> bool {
    #[cfg(feature = "online_sources")]
    if matches!(command, PlaybackCommand::SourceAuthorizationChanged)
        && snapshot.authorized_source_profile.is_none()
    {
        return true;
    }
    let _ = (command, snapshot);
    false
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
            P::TogglePlayPause => Action::TogglePlayPause,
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
            P::AdjustVolume(delta) => {
                ensure!(delta.is_finite() && (-1.0..=1.0).contains(&delta), "invalid volume adjustment");
                Action::AdjustVolume { delta }
            },
            P::SetPlaybackMode(mode) => {
                ensure!(
                    mode != PlaybackMode::Endless || snapshot.catalog_profile.is_some(),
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
            P::ToggleEndless => {
                ensure!(snapshot.catalog_profile.is_some(), "endless requires core catalog");
                Action::Local { control: LocalControl::ToggleEndless }
            },
            P::StopAfterCurrent => Action::Local {
                control: LocalControl::StopAfterCurrent,
            },
            P::SettingsChanged(mut settings) => {
                settings.download_dir = None;
                Action::Local {
                    control: LocalControl::Settings { settings },
                }
            }
            P::SetEqualizer(settings) => Action::Local {
                control: LocalControl::Equalizer { settings },
            },
            P::SetSpatialAudio(settings) => Action::Local {
                control: LocalControl::SpatialAudio { settings },
            },
            P::ResumeLocalMediaAfterEdit {
                path,
                expected_uid,
                position_ms,
                paused,
            } => {
                ensure!(is_local_path(&path), "non-local edit resume path");
                Action::ResumeLocalMediaAfterEdit {
                    path,
                    expected_uid,
                    position_ms,
                    paused,
                }
            }
            P::SetPositionBroadcastActive(active) => Action::Local {
                control: LocalControl::PositionBroadcast { active },
            },
            #[cfg(feature = "online_sources")]
            P::SourceAuthorizationChanged => {
                if snapshot.authorized_source_profile.is_none() {
                    // Non-authorized Library/Local cores have no online source
                    // host to notify; treat as a clean no-op rather than
                    // triggering a spurious LF_CORE_COMMAND_UNAVAILABLE toast.
                    Action::Snapshot
                } else {
                    Action::Local {
                        control: LocalControl::SourceAuthorizationChanged,
                    }
                }
            }
            _ => bail!("command requires core-owned session/catalog/source integration"),
        };
        if let Action::Local { control } = &action {
            ensure!(
                !control.contains_authorized() || snapshot.authorized_source_profile.is_some(),
                "authorized online track requires a core bound to the current GUI source profile"
            );
        }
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
