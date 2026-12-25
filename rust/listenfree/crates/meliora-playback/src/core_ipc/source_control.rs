//! The independent core receives only source-bound catalog identity and safe
//! display fields. It does not receive script code, account cookies, signed
//! media URLs, arbitrary network origins or local source paths.
//! Actual playback/prefetch still uses the existing Windows SourceHost LPAC,
//! exact selection generation and approved HTTPS broker on every resolve.
use crate::queue::{OnlineIdentity, QueueItemData};
use anyhow::{Result, ensure};
use meliora_core::{online_sources::lx_resolver::AuthorizedLxTrack, source_store::SourceSelection};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorizedCoreQueue {
    pub track: AuthorizedLxTrack,
    pub name: Option<String>,
    pub artist: Option<String>,
    pub duration_s: Option<i64>,
    /// Public catalog artwork, validated again by QueueItemData's existing
    /// provider-specific allowlist; never a signed transport/media URL.
    pub catalog_cover: Option<String>,
}

fn bounded(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.len() <= 4096 && !v.contains('\0'))
}

impl AuthorizedCoreQueue {
    pub fn from_item(item: &QueueItemData) -> Result<Option<Self>> {
        let Some(identity) = item.online_identity() else {
            return Ok(None);
        };
        let OnlineIdentity::AuthorizedLx(track) = identity else {
            anyhow::bail!("online identity is not an authorized LX catalog track");
        };
        ensure!(
            item.get_path() == &track.queue_marker(),
            "invalid source queue marker"
        );
        let (name, artist, duration, _) = item.persisted_display().unwrap_or_default();
        let display = Self {
            track: track.clone(),
            name,
            artist,
            duration_s: item.known_duration().or(duration),
            catalog_cover: item.catalog_cover().map(str::to_owned),
        };
        display.validate()?;
        Ok(Some(display))
    }

    pub(super) fn validate(&self) -> Result<()> {
        let id = self.track.track_id();
        let digest = self.track.selection().digest();
        ensure!(
            !id.is_empty() && id.len() <= 64
                && id.bytes().all(|v| v.is_ascii_digit())
                && id.bytes().any(|v| v != b'0')
                && self.track.album().chars().count() <= 512
                && !self.track.album().chars().any(char::is_control)
                && digest.len() == 64
                && digest.bytes().all(|v| v.is_ascii_hexdigit()),
            "invalid source catalog identity"
        );
        ensure!(
            bounded(self.name.as_deref()) && bounded(self.artist.as_deref()),
            "invalid catalog display metadata"
        );
        ensure!(
            self.duration_s
                .is_none_or(|v| (0..=i64::MAX / 1000).contains(&v)),
            "invalid catalog duration"
        );
        ensure!(
            self.catalog_cover.as_ref().is_none_or(|v| v.len() <= 4096),
            "invalid catalog artwork"
        );
        Ok(())
    }

    /// For a new core queue mutation, the selected, approved generation read
    /// from its own portable profile MUST match. This check is not a reusable
    /// media grant; the actual decoder and every prefetch still revalidate.
    pub(super) fn resolve(self, selection: Option<&SourceSelection>) -> Result<QueueItemData> {
        ensure!(
            selection == Some(self.track.selection()),
            "source approval/selection changed"
        );
        self.restore_display()
    }

    /// GUI queue projection and persisted metadata reconstruction. No source
    /// execution or URL acquisition; a revoked occurrence remains displayable
    /// while the actual core refuses to play it.
    pub(super) fn restore_display(self) -> Result<QueueItemData> {
        self.validate()?;
        let display = (self.name, self.artist, self.duration_s, None);
        let mut catalog = self.track.catalog_from_display(&display);
        catalog.artwork = self.catalog_cover;
        let item = QueueItemData::from_authorized_catalog(self.track, &catalog)
            .map_err(|_| anyhow::anyhow!("invalid authorized catalog track"))?;
        ensure!(item.get_path().to_str().is_some(), "invalid source marker");
        Ok(item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meliora_core::{
        online_sources::{
            catalog_search::{CatalogCategory, CatalogItem, CatalogProvider},
            lx_resolver::LxQuality,
        },
        source_store::{PendingSource, approve_origins, current_selection, select_source},
    };
    use meliora_test_support::TestDir;
    #[test]
    fn wire_identity_preserves_only_approved_catalog_selection_and_rejects_stale_generation() {
        let root = TestDir::new("lf-core-authorized-wire");
        let path = root.path().join("fixture.js");
        std::fs::write(&path, "lx.send('inited',{sources:{}});").unwrap();
        let store = root.path().join("store");
        let row = PendingSource::inspect(&path)
            .unwrap()
            .import(&store)
            .unwrap();
        approve_origins(&store, &row.digest, &["https://example.com".into()]).unwrap();
        select_source(&store, &row.digest).unwrap();
        let selected = current_selection(&store).unwrap().unwrap();
        let catalog = CatalogItem {
            provider: CatalogProvider::Netease,
            category: CatalogCategory::Songs,
            id: "123".into(),
            title: "Synthetic title".into(),
            artist: "Synthetic artist".into(),
            album: "Diagnostic album".into(),
            album_id: None,
            duration_ms: Some(6000),
            count: None,
            artwork: Some("https://p1.music.126.net/synthetic.jpg".into()),
        };
        let track =
            AuthorizedLxTrack::from_catalog(selected.clone(), &catalog, LxQuality::Lossless)
                .unwrap();
        let item = QueueItemData::from_authorized_catalog(track.clone(), &catalog).unwrap();
        let payload = AuthorizedCoreQueue::from_item(&item).unwrap().unwrap();
        // Deserializing an IPC identity bypasses from_catalog's constructor.
        let mut invalid = serde_json::to_value(&payload).unwrap();
        invalid["track"]["track_id"] = serde_json::json!("not-a-catalog-id");
        let invalid: AuthorizedCoreQueue = serde_json::from_value(invalid).unwrap();
        assert!(invalid.restore_display().is_err());

        // A plain local daemon must refuse the exact same wire occurrence,
        // even if the client bypasses the GUI's capability check.
        let local_item = super::super::local_control::LocalItem::from_queue(item.clone()).unwrap();
        assert!(
            super::super::local_control::LocalControl::Enqueue {
                items: vec![local_item]
            }
            .resolve(false)
            .is_err()
        );
        assert!(
            super::super::local_control::LocalControl::SourceAuthorizationChanged
                .resolve(false)
                .is_err()
        );

        // Actual GUI mirror uses a safe typed occurrence with a non-playable
        // marker; no script execution or media URL is involved in projection.
        use super::super::{QueueEntry, Snapshot, mirror::LocalMirror};
        use crate::thread::PlaybackState;
        use meliora_settings::playback::PlaybackMode;
        use std::sync::{Arc, RwLock};
        let queue = Arc::new(RwLock::new(Arc::new(Vec::new())));
        let mut mirror = LocalMirror::new(queue.clone());
        let entry = QueueEntry {
            uid: 10,
            path: track.queue_marker(),
            db_id: None,
            album_id: None,
            duration_s: Some(6),
            authorized: Some(payload.clone()),
        };
        let mut snapshot = Snapshot {
            version: 1,
            instance: [1; 16],
            cursor: 1,
            queue_revision: 1,
            queue: Some(vec![entry]),
            queue_position: Some(0),
            current_uid: None,
            current_path: None,
            state: PlaybackState::Stopped,
            position_ms: 0,
            duration_ms: None,
            volume: 0.5,
            mode: PlaybackMode::LoopAll,
            sample_rate: 0,
            position_broadcast_active: false,
            spectrum_active: false,
            authorized_source_profile: None,
            metadata: None,
            last_error: None,
            failure: None,
        };
        assert!(mirror.ingest(snapshot.clone()).is_err());
        snapshot.authorized_source_profile = Some([2; 32]);
        mirror.ingest(snapshot).unwrap();
        assert!(matches!(
            queue.read().unwrap()[0].online_identity(),
            Some(OnlineIdentity::AuthorizedLx(_))
        ));

        assert_eq!(
            payload.clone().resolve(Some(&selected)).unwrap().get_path(),
            &track.queue_marker()
        );
        assert!(payload.clone().resolve(None).is_err());
        select_source(&store, &row.digest).unwrap();
        let new_selection = current_selection(&store).unwrap().unwrap();
        assert_ne!(selected, new_selection);
        assert!(payload.clone().resolve(Some(&new_selection)).is_err());
        let preserved = payload.restore_display().unwrap();
        assert_eq!(preserved.get_path(), &track.queue_marker());
        assert!(matches!(
            preserved.online_identity(),
            Some(OnlineIdentity::AuthorizedLx(_))
        ));
    }
}
