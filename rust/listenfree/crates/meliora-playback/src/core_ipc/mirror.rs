//! A reconnectable GUI-side mirror for the local core. Remote queue identity
//! is instance-scoped; local QueueItemData UIDs remain stable across reorder
//! so existing GPUI queue metadata entities can be reused. The mirror never
//! owns the decoder or device, and unchanged queue revisions copy no rows.
//! Full event history, album art and embedded lyric hydration are still needed
//! before swapping the normal GUI's in-process endpoint.
use super::{Snapshot, is_local_path};
use crate::{
    events::{PlaybackEvent, RepeatState},
    queue::QueueItemData,
    thread::PlaybackState,
};
use anyhow::{Result, ensure};
use meliora_core::{media::metadata::Metadata, sync::RecoveredRwLock};
use meliora_settings::playback::PlaybackMode;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, RwLock},
};

pub struct LocalMirror {
    queue: Arc<RwLock<Arc<Vec<QueueItemData>>>>,
    rows: HashMap<u64, QueueItemData>,
    order: Vec<u64>,
    last: Option<Snapshot>,
}
impl LocalMirror {
    pub fn new(queue: Arc<RwLock<Arc<Vec<QueueItemData>>>>) -> Self {
        Self {
            queue,
            rows: HashMap::new(),
            order: Vec::new(),
            last: None,
        }
    }
    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.last.as_ref()
    }
    pub fn ingest(&mut self, mut current: Snapshot) -> Result<Vec<PlaybackEvent>> {
        if let Some(last) = &self.last {
            ensure!(last.authorized_source_profile == current.authorized_source_profile,
                "core source profile changed");
            ensure!(last.catalog_profile == current.catalog_profile, "core library profile changed");
            ensure!(last.idle_power_owned == current.idle_power_owned && last.history_owned == current.history_owned && last.system_media_owned == current.system_media_owned && last.tray_owned == current.tray_owned && last.background_hotkeys_supported == current.background_hotkeys_supported,
                "core background ownership changed; reopen the GUI");
        }
        let same_host = self
            .last
            .as_ref()
            .is_some_and(|old| old.instance == current.instance);
        if let Some(old) = self.last.as_ref().filter(|_| same_host) {
            ensure!(current.process_id == old.process_id, "core PID changed within one instance");
            ensure!(
                current.cursor >= old.cursor && current.queue_revision >= old.queue_revision,
                "stale core snapshot"
            );
        }
        let queue_changed = !same_host
            || self
                .last
                .as_ref()
                .is_none_or(|old| old.queue_revision != current.queue_revision);
        let mut events = Vec::new();
        if queue_changed {
            let entries = current
                .queue
                .take()
                .ok_or_else(|| anyhow::anyhow!("changed core queue missing snapshot"))?;
            // Validate the whole revision before touching any shared row duration.
            ensure!(entries.len() <= super::MAX_ENTRIES, "oversized core queue");
            let mut ids = HashSet::with_capacity(entries.len());
            for entry in &entries {
                #[cfg(feature = "online_sources")]
                if let Some(authorized) = &entry.authorized {
                    ensure!(
                        current.authorized_source_profile.is_some()
                            && entry.db_id.is_none()
                            && entry.album_id.is_none()
                            && entry.path == authorized.track.queue_marker(),
                        "unbound source identity in core queue"
                    );
                    authorized.validate()?;
                    ensure!(ids.insert(entry.uid), "duplicate remote queue identity");
                    continue;
                }
                ensure!(
                    is_local_path(&entry.path),
                    "unexpected non-local mirrored item"
                );
                ensure!(ids.insert(entry.uid), "duplicate remote queue identity");
            }
            ensure!(
                current.queue_position.is_none_or(|i| i < entries.len()),
                "invalid core queue position"
            );
            if current.state != PlaybackState::Stopped {
                let row = current
                    .queue_position
                    .and_then(|i| entries.get(i))
                    .ok_or_else(|| anyhow::anyhow!("active core queue position missing"))?;
                ensure!(
                    current.current_uid == Some(row.uid)
                        && current.current_path.as_ref() == Some(&row.path),
                    "invalid active core identity"
                );
            }
            let mut new_rows = HashMap::with_capacity(entries.len());
            let mut new_queue = Vec::with_capacity(entries.len());
            let mut new_order = Vec::with_capacity(entries.len());
            for entry in entries {
                let item = if same_host {
                    self.rows
                        .get(&entry.uid)
                        .filter(|v| {
                            v.get_path() == &entry.path
                                && v.get_db_id() == entry.db_id
                                && v.get_db_album_id() == entry.album_id
                        })
                        .cloned()
                } else {
                    None
                };
                let item = match item {
                    Some(item) => item,
                    None => {
                        #[cfg(feature = "online_sources")]
                        if let Some(authorized) = entry.authorized {
                            authorized.restore_display()?
                        } else {
                            QueueItemData::new(entry.path, entry.db_id, entry.album_id)
                        }
                        #[cfg(not(feature = "online_sources"))]
                        QueueItemData::new(entry.path, entry.db_id, entry.album_id)
                    }
                };
                item.set_known_duration(entry.duration_s);
                new_order.push(entry.uid);
                new_rows.insert(entry.uid, item.clone());
                new_queue.push(item);
            }
            ensure!(
                current.queue_position.is_none_or(|i| i < new_queue.len()),
                "invalid core queue position"
            );
            self.rows = new_rows;
            self.order = new_order;
            *self.queue.write_recovered() = Arc::new(new_queue);
            events.push(PlaybackEvent::QueueUpdated);
        } else {
            // The host may send a complete identical revision on forced refresh.
            current.queue = None;
            ensure!(
                current.queue_position.is_none_or(|i| i < self.order.len()),
                "invalid core queue position"
            );
            if current.state != PlaybackState::Stopped {
                let uid = current
                    .queue_position
                    .and_then(|i| self.order.get(i))
                    .copied()
                    .ok_or_else(|| anyhow::anyhow!("active core queue position missing"))?;
                let item = self
                    .rows
                    .get(&uid)
                    .ok_or_else(|| anyhow::anyhow!("active core queue item missing"))?;
                ensure!(
                    current.current_uid == Some(uid)
                        && current.current_path.as_ref() == Some(item.get_path()),
                    "invalid active core identity"
                );
            }
        }
        let old = self.last.as_ref().filter(|_| same_host);
        let track_changed = old.is_none_or(|v| {
            v.current_uid != current.current_uid || v.current_path != current.current_path
        });
        if queue_changed || old.is_none_or(|v| v.queue_position != current.queue_position) {
            if let Some(position) = current.queue_position {
                events.push(PlaybackEvent::QueuePositionChanged(position));
            }
        }
        if track_changed {
            if let Some(path) = current.current_path.clone() {
                events.push(PlaybackEvent::SongChanged(path));
                // No stale old album art may survive a core track change. An
                // independent local metadata/artwork loader will hydrate the UI.
                events.push(PlaybackEvent::AlbumArtUpdate(None));
            }
        }
        if track_changed || old.is_none_or(|v| v.metadata != current.metadata) {
            if let Some(meta) = &current.metadata {
                events.push(PlaybackEvent::MetadataUpdate(Box::new(Metadata {
                    name: meta.title.clone(),
                    artist: meta.artist.clone(),
                    album: meta.album.clone(),
                    ..Metadata::default()
                })));
            } else if track_changed {
                events.push(PlaybackEvent::MetadataUpdate(Box::default()));
            }
        }
        if track_changed || old.is_none_or(|v| v.duration_ms != current.duration_ms) {
            events.push(PlaybackEvent::DurationChanged(
                current.duration_ms.unwrap_or(0),
            ));
        }
        if track_changed || old.is_none_or(|v| v.position_ms != current.position_ms) {
            events.push(PlaybackEvent::PositionChanged(current.position_ms));
        }
        if old.is_none_or(|v| v.volume != current.volume) {
            events.push(PlaybackEvent::VolumeChanged(current.volume));
        }
        if old.is_none_or(|v| v.mixing != current.mixing) {
            events.push(PlaybackEvent::MixingChanged(current.mixing));
        }
        if old.is_none_or(|v| v.sample_rate != current.sample_rate) {
            events.push(PlaybackEvent::SampleRateChanged(current.sample_rate));
        }
        if old.is_none_or(|v| v.mode != current.mode) {
            events.push(PlaybackEvent::ShuffleToggled(
                current.mode == PlaybackMode::Shuffle,
            ));
            events.push(PlaybackEvent::RepeatChanged(match current.mode {
                PlaybackMode::LoopOne => RepeatState::RepeatingOne,
                PlaybackMode::LoopAll | PlaybackMode::Shuffle => RepeatState::Repeating,
                _ => RepeatState::NotRepeating,
            }));
            events.push(PlaybackEvent::StopAfterCurrentChanged(
                current.mode == PlaybackMode::StopAfterCurrent,
            ));
            events.push(PlaybackEvent::PlaybackModeChanged(current.mode));
        }
        if let Some(failure) = &current.failure {
            // A reconnect to a different host does not replay historical
            // warnings when that host is already playing successfully.
            let unseen = old.map_or(current.last_error.is_some(), |previous| {
                previous
                    .failure
                    .as_ref()
                    .is_none_or(|v| v.cursor != failure.cursor)
            });
            if unseen {
                events.push(PlaybackEvent::PlaybackFailed {
                    consecutive: failure.consecutive,
                    device: failure.device,
                });
            }
        }
        if old.is_none_or(|v| v.state != current.state) {
            events.push(PlaybackEvent::StateChanged(current.state));
        }
        self.last = Some(current);
        Ok(events)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_ipc::{DisplayMetadata, QueueEntry};
    use std::path::PathBuf;
    fn snapshot(
        instance: u8,
        revision: u64,
        cursor: u64,
        entries: Option<Vec<QueueEntry>>,
    ) -> Snapshot {
        Snapshot {
            version: super::super::endpoint::ENDPOINT_VERSION,
            process_id: 0,
            instance: [instance; 16],
            cursor,
            queue_revision: revision,
            queue: entries,
            queue_position: Some(0),
            current_uid: Some(10),
            current_path: Some(std::env::temp_dir().join("local-a.wav")),
            state: PlaybackState::Playing,
            position_ms: 100,
            duration_ms: Some(5000),
            volume: 0.8,
            mode: PlaybackMode::LoopAll,
            sample_rate: 48000,
            mixing: false,
            position_broadcast_active: false,
            spectrum_active: false,
            authorized_source_profile: None,
            catalog_profile: None,
            duplicate_reconcile_supported:false,
            local_edit_handoff_supported:false,
            idle_power_owned: false,
            history_owned: false,
            system_media_owned: false,
            tray_owned: false,
            background_hotkeys_supported:false,
            metadata: Some(DisplayMetadata {
                title: Some("diagnostic".into()),
                artist: None,
                album: None,
            }),
            last_error: None,
            failure: None,
        }
    }
    fn entry(uid: u64, name: &str) -> QueueEntry {
        QueueEntry {
            uid,
            path: PathBuf::from(std::env::temp_dir()).join(name),
            db_id: Some(uid as i64 + 1),
            album_id: Some(1),
            duration_s: Some(5),
            #[cfg(feature = "online_sources")]
            authorized: None,
        }
    }
    #[test]
    fn legacy_host_reconnect_does_not_inherit_process_ownership() {
        let mut mirror = LocalMirror::new(Arc::new(RwLock::new(Arc::new(Vec::new()))));
        let first = snapshot(1, 2, 5, Some(vec![entry(10, "local-a.wav")]));
        let mut wire = serde_json::to_value(first).unwrap();
        wire.as_object_mut().unwrap().remove("process_id");
        let old: Snapshot = serde_json::from_value(wire).unwrap();
        assert_eq!(old.process_id, 0);
        mirror.ingest(old).unwrap();
        let mut changed = snapshot(1, 2, 6, None);
        changed.process_id = 123;
        assert!(mirror.ingest(changed).is_err());
        assert_eq!(mirror.snapshot().unwrap().process_id, 0);
        let mut next = snapshot(2, 1, 1, Some(vec![entry(10, "local-a.wav")]));
        next.process_id = 123;
        mirror.ingest(next).unwrap();
        assert_eq!(mirror.snapshot().unwrap().process_id, 123);
    }

    #[test]
    fn smart_mix_state_crosses_snapshot_boundary_without_stale_animation() {
        let queue = Arc::new(RwLock::new(Arc::new(Vec::new())));
        let mut mirror = LocalMirror::new(queue);
        let first = snapshot(1, 2, 5, Some(vec![entry(10,"local-a.wav")]));
        let mut wire=serde_json::to_value(&first).unwrap();
        wire.as_object_mut().unwrap().remove("mixing");
        let old:Snapshot=serde_json::from_value(wire).unwrap();
        assert!(!old.mixing);
        assert!(mirror.ingest(old).unwrap().contains(&PlaybackEvent::MixingChanged(false)));
        let mut mixed=snapshot(1,2,6,None);
        mixed.mixing=true;
        assert!(mirror.ingest(mixed.clone()).unwrap().contains(&PlaybackEvent::MixingChanged(true)));
        assert!(!mirror.ingest(mixed).unwrap().iter().any(|event|matches!(event,PlaybackEvent::MixingChanged(_))));
        assert!(mirror.ingest(snapshot(1,2,7,None)).unwrap().contains(&PlaybackEvent::MixingChanged(false)));
        let mut reconnect=snapshot(2,1,1,Some(vec![entry(10,"local-a.wav")]));
        reconnect.mixing=true;
        assert!(mirror.ingest(reconnect).unwrap().contains(&PlaybackEvent::MixingChanged(true)));
    }
    #[test]
    fn interactive_relative_controls_do_not_resolve_against_a_stale_gui_snapshot() {
        use crate::{core_ipc::{Action, Request}, events::PlaybackCommand};
        let stale = snapshot(1, 2, 5, Some(vec![entry(10,"local-a.wav")]));
        for _ in 0..3 {
            let request = Request::from_local_command(PlaybackCommand::TogglePlayPause,&stale).unwrap();
            assert!(matches!(request.action,Action::TogglePlayPause));
            assert_eq!(request.expected_instance,Some(stale.instance));
            assert!(request.expected_revision.is_none() && request.expected_uid.is_none());
            let request = Request::from_local_command(PlaybackCommand::AdjustVolume(0.05),&stale).unwrap();
            assert!(matches!(request.action,Action::AdjustVolume { delta } if delta==0.05));
            assert!(request.expected_revision.is_none() && request.expected_uid.is_none());
        }
        assert!(Request::from_local_command(PlaybackCommand::AdjustVolume(f64::NAN),&stale).is_err());
        assert!(Request::from_local_command(PlaybackCommand::AdjustVolume(1.1),&stale).is_err());
    }

    #[test]
    fn catalog_binding_cannot_change_on_reconnect_and_endless_requires_binding() {
        use crate::core_ipc::Request;
        use crate::events::PlaybackCommand;
        let queue = Arc::new(RwLock::new(Arc::new(Vec::new())));
        let mut mirror = LocalMirror::new(queue.clone());
        let mut original = snapshot(1, 2, 5, Some(vec![entry(10, "local-a.wav")]));
        assert!(Request::from_local_command(PlaybackCommand::ToggleEndless, &original).is_err());
        original.catalog_profile = Some([1; 32]);
        assert!(Request::from_local_command(PlaybackCommand::ToggleEndless, &original).is_ok());
        mirror.ingest(original).unwrap();
        let mut wrong = snapshot(2, 1, 1, Some(vec![entry(10, "local-a.wav")]));
        wrong.catalog_profile = Some([2; 32]);
        assert!(mirror.ingest(wrong).is_err());
        assert_eq!(queue.read().unwrap().len(), 1);
        assert_eq!(mirror.snapshot().unwrap().catalog_profile, Some([1; 32]));
    }

    #[test]
    fn writer_capabilities_are_backward_compatible_and_cannot_flip_behind_gui() {
        let old=snapshot(1,2,5,Some(vec![entry(10,"local-a.wav")]));
        let mut wire=serde_json::to_value(&old).unwrap();
        wire.as_object_mut().unwrap().remove("idle_power_owned");
        wire.as_object_mut().unwrap().remove("history_owned");
        wire.as_object_mut().unwrap().remove("tray_owned");
        wire.as_object_mut().unwrap().remove("background_hotkeys_supported");
        let legacy:Snapshot=serde_json::from_value(wire).unwrap();
        assert!(!legacy.idle_power_owned && !legacy.history_owned && !legacy.tray_owned && !legacy.background_hotkeys_supported);
        let queue=Arc::new(RwLock::new(Arc::new(Vec::new())));
        let mut mirror=LocalMirror::new(queue.clone());
        mirror.ingest(legacy).unwrap();
        let mut new=snapshot(2,1,1,Some(vec![entry(20,"local-b.wav")]));
        new.idle_power_owned=true;
        new.history_owned=true;
        assert!(mirror.ingest(new).is_err());
        assert_eq!(queue.read().unwrap()[0].get_path(),&std::env::temp_dir().join("local-a.wav"));
        assert!(!mirror.snapshot().unwrap().history_owned);
    }

    #[test]
    fn tray_owner_cannot_change_during_core_reconnect() {
        let queue = Arc::new(RwLock::new(Arc::new(Vec::new())));
        let mut mirror = LocalMirror::new(queue.clone());
        let old = snapshot(1, 2, 5, Some(vec![entry(10, "local-a.wav")]));
        mirror.ingest(old).unwrap();
        let mut changed = snapshot(2, 1, 1, Some(vec![entry(20, "local-b.wav")]));
        changed.tray_owned = true;
        assert!(mirror.ingest(changed).is_err());
        assert_eq!(queue.read().unwrap()[0].get_path(), &std::env::temp_dir().join("local-a.wav"));
        assert!(!mirror.snapshot().unwrap().tray_owned);
    }

    #[test]
    fn reconnect_and_reorder_preserve_local_uid_until_host_changes() {
        let queue = Arc::new(RwLock::new(Arc::new(Vec::new())));
        let mut mirror = LocalMirror::new(queue.clone());
        let entries = vec![entry(10, "local-a.wav"), entry(11, "local-b.wav")];
        let first = mirror
            .ingest(snapshot(1, 2, 5, Some(entries.clone())))
            .unwrap();
        assert!(first.contains(&PlaybackEvent::QueueUpdated));
        let a_uid = queue.read().unwrap()[0].uid();
        let mut reversed = entries.clone();
        reversed.reverse();
        let mut reordered = snapshot(1, 3, 6, Some(reversed));
        reordered.queue_position = Some(1);
        let events = mirror.ingest(reordered).unwrap();
        assert!(events.contains(&PlaybackEvent::QueueUpdated));
        assert_eq!(queue.read().unwrap()[1].uid(), a_uid);
        let mut unchanged = snapshot(1, 3, 7, None);
        unchanged.queue_position = Some(1);
        unchanged.position_ms = 200;
        let events = mirror.ingest(unchanged).unwrap();
        assert!(!events.contains(&PlaybackEvent::QueueUpdated));
        assert!(events.contains(&PlaybackEvent::PositionChanged(200)));
        assert!(mirror.ingest(snapshot(1, 4, 8, None)).is_err());
        assert!(mirror.ingest(snapshot(1, 3, 4, None)).is_err());
        mirror.ingest(snapshot(2, 1, 1, Some(entries))).unwrap();
        assert_ne!(queue.read().unwrap()[0].uid(), a_uid);
    }
}
