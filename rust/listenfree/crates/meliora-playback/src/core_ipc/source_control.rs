//! The independent core receives only source-bound catalog identity and safe
//! display fields. It does not receive script code, account cookies, signed
//! media URLs, arbitrary network origins or local source paths.
//! Actual playback/prefetch still uses the existing Windows SourceHost LPAC,
//! exact selection generation and approved HTTPS broker on every resolve.
use crate::queue::{OnlineIdentity, QueueItemData};
use anyhow::{Result, ensure};
use meliora_core::{
    online_sources::{
        bilibili_playback::AuthorizedBiliTrack, lx_resolver::AuthorizedLxTrack,
        radio_playback::AuthorizedRadioTrack,
    },
    source_store::SourceSelection,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AuthorizedCoreTrack {
    Lx(AuthorizedLxTrack),
    Bili(AuthorizedBiliTrack),
    Radio(AuthorizedRadioTrack),
}
impl AuthorizedCoreTrack {
    pub fn queue_marker(&self)->std::path::PathBuf {
        match self {
            Self::Lx(track)=>track.queue_marker(),
            Self::Bili(track)=>track.queue_marker(),
            Self::Radio(track)=>track.queue_marker(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorizedCoreQueue {
    pub track: AuthorizedCoreTrack,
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
        let track=match identity{
            OnlineIdentity::AuthorizedLx(track)=>AuthorizedCoreTrack::Lx(track.clone()),
            OnlineIdentity::AuthorizedBili(track)=>AuthorizedCoreTrack::Bili(track.clone()),
            OnlineIdentity::AuthorizedRadio(track)=>AuthorizedCoreTrack::Radio(track.clone()),
            _=>anyhow::bail!("online identity is not an authorized catalog track"),
        };
        ensure!(
            item.get_path() == &track.queue_marker(),
            "invalid source queue marker"
        );
        let (name, artist, duration, _) = item.persisted_display().unwrap_or_default();
        let display = Self {
            track,
            name,
            artist,
            duration_s: item.known_duration().or(duration),
            catalog_cover: item.catalog_cover().map(str::to_owned),
        };
        display.validate()?;
        Ok(Some(display))
    }

    pub(super) fn validate(&self) -> Result<()> {
        match &self.track {
            AuthorizedCoreTrack::Lx(track) => {
                let digest=track.selection().digest();
                ensure!(track.valid_catalog_identity() && track.album().chars().count()<=512
                    && !track.album().chars().any(char::is_control) && digest.len()==64
                    && digest.bytes().all(|v|v.is_ascii_hexdigit()),"invalid LX catalog identity");
            }
            AuthorizedCoreTrack::Bili(track)=>ensure!(track.valid(),"invalid Bilibili catalog identity"),
            AuthorizedCoreTrack::Radio(track)=>ensure!(track.valid(),"invalid radio identity"),
        }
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
        match &self.track {
            AuthorizedCoreTrack::Lx(track)=>ensure!(selection==Some(track.selection()),"source approval/selection changed"),
            AuthorizedCoreTrack::Bili(track)=>ensure!(track.current(),"Bilibili account grant revoked"),
            AuthorizedCoreTrack::Radio(track)=>ensure!(track.valid(),"invalid radio identity"),
        }
        self.restore_display()
    }

    /// GUI queue projection and persisted metadata reconstruction. No source
    /// execution or URL acquisition; a revoked occurrence remains displayable
    /// while the actual core refuses to play it.
    pub(super) fn restore_display(self) -> Result<QueueItemData> {
        self.validate()?;
        let display = (self.name, self.artist, self.duration_s, None);
        let item=match self.track {
            AuthorizedCoreTrack::Lx(track)=>{
                let mut catalog=track.catalog_from_display(&display);catalog.artwork=self.catalog_cover;
                QueueItemData::from_authorized_catalog(track,&catalog).map_err(|_|anyhow::anyhow!("invalid authorized LX catalog track"))?
            }
            AuthorizedCoreTrack::Bili(track)=>{
                let mut catalog=track.catalog_from_display(&display);catalog.artwork=self.catalog_cover;
                QueueItemData::from_authorized_bili(track,&catalog).ok_or_else(||anyhow::anyhow!("invalid authorized Bilibili catalog track"))?
            }
            AuthorizedCoreTrack::Radio(track)=>{
                let title = display.0.unwrap_or_default();
                let artist = display.1.unwrap_or_default();
                let duration_ms = display.2.and_then(|s| u64::try_from(s).ok()).and_then(|s| s.checked_mul(1000));
                QueueItemData::from_authorized_radio(track, title, artist, duration_ms, self.catalog_cover.as_deref())
                    .ok_or_else(|| anyhow::anyhow!("invalid authorized radio track"))?
            }
        };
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
    fn bili_queue_wire_has_no_url_and_stale_entries_remain_displayable_not_playable() {
        let track:AuthorizedBiliTrack=serde_json::from_value(serde_json::json!({
            "key":{"bvid":"BV1abcdefgh0","cid":42},"grant_revision":"a".repeat(64)
        })).unwrap();
        let mut catalog=track.catalog_from_display(&(Some("Synthetic Bili".into()),Some("Diagnostic".into()),Some(6),None));
        catalog.artwork=Some("https://i0.hdslb.com/bfs/archive/0123456789abcdef0123456789abcdef.jpg".into());
        let item=QueueItemData::from_authorized_bili(track.clone(),&catalog).unwrap();
        let payload=AuthorizedCoreQueue::from_item(&item).unwrap().unwrap();
        assert_eq!(payload.track.queue_marker(),track.queue_marker());
        let wire=serde_json::to_string(&payload).unwrap();
        assert!(!wire.contains("bilivideo")&&!wire.contains("SESSDATA"));
        assert_eq!(payload.clone().restore_display().unwrap().get_path(),&track.queue_marker());
        assert!(payload.resolve(None).is_err());
        let mut restored:QueueItemData=serde_json::from_str(&serde_json::to_string(&item).unwrap()).unwrap();
        restored.replace_path("https://fixture.bilivideo.com/private.m4s".into());
        assert_eq!(restored.get_path(),&track.queue_marker());
        assert_eq!(restored.catalog_cover(),catalog.artwork.as_deref());
        let mut wrong=super::super::local_control::LocalItem::from_queue(restored).unwrap();
        wrong.path="https://fixture.bilivideo.com/private.m4s".into();
        assert!(super::super::local_control::LocalControl::Enqueue{items:vec![wrong]}.resolve(true).is_err());
    }
    #[test]
    fn qq_core_wire_accepts_alphanumeric_mids_but_rejects_swapped_identity() {
        use meliora_core::catalog_fields::{CatalogSourceFields, QqFields};
        let selection: SourceSelection = serde_json::from_value(serde_json::json!({
            "digest": "a".repeat(64), "activation": "b".repeat(32)
        })).unwrap();
        let catalog = CatalogItem {
            provider: CatalogProvider::Tencent, category: CatalogCategory::Songs,
            id: "SongMid".into(), title: "QQ".into(), artist: String::new(),
            album: String::new(), album_id: Some("AlbumMid".into()), duration_ms: Some(6000),
            count: None, artwork: Some("https://y.gtimg.cn/music/photo_new/T002R500x500M000AlbumMid.jpg".into()),
            source_fields: Some(CatalogSourceFields::Qq(QqFields {
                song_mid: "SongMid".into(), song_id: 456, media_mid: "MediaMid".into(),
                quality_sizes: [100, 0, 300, 0],
            })),
        };
        let key = AuthorizedLxTrack::from_catalog(selection.clone(), &catalog, LxQuality::Lossless).unwrap();
        let item = QueueItemData::from_authorized_catalog(key, &catalog).unwrap();
        let payload = AuthorizedCoreQueue::from_item(&item).unwrap().unwrap();
        assert!(payload.clone().resolve(None).is_err());
        let restored = payload.clone().resolve(Some(&selection)).unwrap();
        assert_eq!(restored.get_path(), item.get_path());
        assert_eq!(restored.catalog_cover(), catalog.artwork.as_deref());
        let mut wrong = serde_json::to_value(&payload).unwrap();
        wrong["track"]["track_id"] = serde_json::json!("AnotherMid");
        let wrong: AuthorizedCoreQueue = serde_json::from_value(wrong).unwrap();
        assert!(wrong.validate().is_err());
    }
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
        let catalog = CatalogItem {source_fields:None,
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
            version: super::super::endpoint::ENDPOINT_VERSION,
            process_id: 0,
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

    #[test]
    fn radio_queue_wire_roundtrip_and_validation() {
        use meliora_core::online_sources::radio_catalog::{Identity, Kind, Provider};
        let track = AuthorizedRadioTrack::new(
            Identity {
                provider: Provider::Netease,
                kind: Kind::Program,
                id: "123456".into(),
                podcast: Some("789".into()),
            },
            None,
        )
        .unwrap();
        let item = QueueItemData::from_authorized_radio(
            track.clone(),
            "Evening Talk".into(),
            "Host".into(),
            Some(125_000),
            Some("https://p2.music.126.net/abc/123.jpg"),
        )
        .unwrap();
        let payload = AuthorizedCoreQueue::from_item(&item).unwrap().unwrap();
        assert_eq!(payload.track.queue_marker(), track.queue_marker());
        let wire = serde_json::to_string(&payload).unwrap();
        let decoded: AuthorizedCoreQueue = serde_json::from_str(&wire).unwrap();
        let resolved = decoded.resolve(None).unwrap();
        assert_eq!(resolved.get_path(), &track.queue_marker());
        assert_eq!(resolved.known_duration(), Some(125));
        assert_eq!(
            resolved.catalog_cover(),
            Some("https://p2.music.126.net/abc/123.jpg")
        );
        // Live station keeps unknown duration and rejects private stream hints.
        let bad_hint = AuthorizedRadioTrack {
            identity: Identity {
                provider: Provider::Browser,
                kind: Kind::Station,
                id: "abc-123".into(),
                podcast: None,
            },
            stream_hint: Some("http://127.0.0.1:8080/live.mp3".into()),
        };
        assert!(!bad_hint.valid());
    }
}
