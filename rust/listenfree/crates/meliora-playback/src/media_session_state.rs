//! Device-independent reduction used directly by the native SMTC worker.
use crate::{
    events::{PlaybackEvent, RepeatState},
    thread::PlaybackState,
};
use meliora_core::media::metadata::Metadata;
use std::{path::PathBuf, sync::Arc};

#[derive(Clone)]
pub(crate) struct Snapshot {
    pub(crate) track_epoch: u64,
    pub(crate) path: Option<PathBuf>,
    pub(crate) metadata: Option<Box<Metadata>>,
    pub(crate) art: Option<Arc<[u8]>>,
    pub(crate) fallback_art: Option<Arc<[u8]>>,
    pub(crate) state: PlaybackState,
    pub(crate) position: u64,
    pub(crate) duration: u64,
    pub(crate) repeat: RepeatState,
    pub(crate) shuffle: bool,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            track_epoch: 0,
            path: None,
            metadata: None,
            art: None,
            fallback_art: None,
            state: PlaybackState::Stopped,
            position: 0,
            duration: 0,
            repeat: RepeatState::NotRepeating,
            shuffle: false,
        }
    }
}
pub(crate) fn same_art(a: &Option<Arc<[u8]>>, b: &Option<Arc<[u8]>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

impl Snapshot {
    pub(crate) fn effective_art(&self) -> &Option<Arc<[u8]>> {
        if self.art.as_ref().is_some_and(|v| !v.is_empty()) { &self.art } else { &self.fallback_art }
    }
    /// Ignore slow network/DB completions for previous queue occurrences.
    pub(crate) fn accept_fallback(&mut self, epoch: u64, art: Arc<[u8]>) -> bool {
        if self.track_epoch != epoch || self.path.is_none() || art.is_empty() {
            return false;
        }
        self.fallback_art = Some(art);
        true
    }
    /// Returns true only when the shell has a new authoritative value to apply.
    pub(crate) fn ingest(&mut self, event: &PlaybackEvent) -> bool {
        match event {
            PlaybackEvent::SongChanged(path) => {
                self.track_epoch = self.track_epoch.wrapping_add(1);
                self.path = Some(path.clone());
                self.metadata = None;
                self.art = None;
                self.fallback_art = None;
                self.position = 0;
                self.duration = 0;
                true
            }
            PlaybackEvent::StateChanged(v) => {
                if *v == PlaybackState::Stopped {
                    self.path = None;
                    self.metadata = None;
                    self.art = None;
                    self.fallback_art = None;
                    self.position = 0;
                    self.duration = 0;
                    self.track_epoch = self.track_epoch.wrapping_add(1);
                }
                let changed = self.state != *v || *v == PlaybackState::Stopped;
                self.state = *v;
                changed
            }
            #[cfg(windows)]
            PlaybackEvent::SystemMediaTrackDetails { metadata, .. } if self.path.is_some() && self.metadata.is_none() => {
                self.metadata = Some(metadata.clone());
                true
            }
            PlaybackEvent::MetadataUpdate(v) if self.path.is_some() => {
                if self.metadata.as_ref() != Some(v) {
                    self.metadata = Some(v.clone());
                    true
                } else {
                    false
                }
            }
            PlaybackEvent::AlbumArtUpdate(v) if self.path.is_some() => {
                if same_art(&self.art, v) {
                    false
                } else {
                    self.art = v.clone();
                    true
                }
            }
            PlaybackEvent::DurationChanged(ms) if self.path.is_some() => {
                let v = *ms / 1000;
                let changed = self.duration != v;
                self.duration = v;
                changed
            }
            PlaybackEvent::PositionChanged(ms) if self.path.is_some() => {
                let v = *ms / 1000;
                let changed = self.position != v;
                self.position = v;
                changed
            }
            PlaybackEvent::RepeatChanged(v) => {
                let changed = self.repeat != *v;
                self.repeat = *v;
                changed
            }
            PlaybackEvent::ShuffleToggled(v) => {
                let changed = self.shuffle != *v;
                self.shuffle = *v;
                changed
            }
            _ => false,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn system_artwork_fallback_survives_missing_embedded_and_rejects_old_tracks() {
        let mut s = Snapshot::default();
        s.ingest(&PlaybackEvent::SongChanged("a".into()));
        let a = s.track_epoch;
        let still: Arc<[u8]> = Arc::from([1u8,2,3]);
        assert!(s.accept_fallback(a, still.clone()));
        assert!(same_art(s.effective_art(), &Some(still.clone())));
        s.ingest(&PlaybackEvent::AlbumArtUpdate(None));
        assert!(same_art(s.effective_art(), &Some(still.clone())));
        let embedded: Arc<[u8]> = Arc::from([9u8]);
        s.ingest(&PlaybackEvent::AlbumArtUpdate(Some(embedded.clone())));
        assert!(same_art(s.effective_art(), &Some(embedded)));
        s.ingest(&PlaybackEvent::SongChanged("a".into())); // same path, new occurrence
        assert!(s.effective_art().is_none());
        assert!(!s.accept_fallback(a, still.clone()));
        let b = s.track_epoch;
        s.ingest(&PlaybackEvent::StateChanged(PlaybackState::Stopped));
        assert!(!s.accept_fallback(b, still));
    }

    #[test]
    fn shell_reduction_coalesces_position_and_retires_artwork_on_song_and_stop() {
        let mut s = Snapshot::default();
        assert!(!s.ingest(&PlaybackEvent::PositionChanged(9000)));
        assert!(s.ingest(&PlaybackEvent::SongChanged("synthetic-a.wav".into())));
        assert!(s.ingest(&PlaybackEvent::StateChanged(PlaybackState::Playing)));
        let art: Arc<[u8]> = Arc::from([1u8, 2, 3]);
        assert!(s.ingest(&PlaybackEvent::AlbumArtUpdate(Some(art.clone()))));
        assert!(!s.ingest(&PlaybackEvent::AlbumArtUpdate(Some(art))));
        assert!(s.ingest(&PlaybackEvent::MetadataUpdate(Box::new(Metadata {
            name: Some("Diagnostic A".into()),
            ..Default::default()
        }))));
        assert!(s.ingest(&PlaybackEvent::PositionChanged(1000)));
        assert!(!s.ingest(&PlaybackEvent::PositionChanged(1400)));
        assert!(s.ingest(&PlaybackEvent::PositionChanged(2000)));
        assert!(s.ingest(&PlaybackEvent::SongChanged("synthetic-b.wav".into())));
        assert!(s.metadata.is_none() && s.art.is_none());
        assert_eq!(s.position, 0);
        assert!(s.ingest(&PlaybackEvent::StateChanged(PlaybackState::Stopped)));
        assert!(!s.ingest(&PlaybackEvent::MetadataUpdate(
            Box::new(Metadata::default())
        )));
        assert!(!s.ingest(&PlaybackEvent::AlbumArtUpdate(Some(Arc::from([1u8])))));
        assert!(s.path.is_none() && s.art.is_none() && s.metadata.is_none());
    }
}
