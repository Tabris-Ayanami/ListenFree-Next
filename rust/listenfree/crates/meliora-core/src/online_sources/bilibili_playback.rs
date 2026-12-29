//! Stable built-in Bilibili playback identity and restricted DASH response.
//! Formal provider integration in progress. This module does not issue media
//! requests or authorize a queue entry by itself. The account/enable grant and
//! independent-core validation are separate required steps.
use super::catalog_search::{CatalogCategory, CatalogItem, CatalogProvider};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use url::Url;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BiliCatalogKey {
    bvid: String,
    cid: u64,
}
impl BiliCatalogKey {
    pub fn parse(id: &str) -> Option<Self> {
        let (bvid, cid) = id.split_once('_')?;
        if bvid.len() != 12
            || !bvid.starts_with("BV")
            || !bvid.as_bytes()[2..].iter().all(u8::is_ascii_alphanumeric)
            || cid.is_empty()
            || !cid.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let cid: u64 = cid.parse().ok()?;
        (cid > 0).then(|| Self {
            bvid: bvid.into(),
            cid,
        })
    }
    pub fn from_catalog(item: &CatalogItem) -> Option<Self> {
        if item.provider != CatalogProvider::Bilibili || item.category != CatalogCategory::Songs {
            return None;
        }
        Self::parse(&item.id)
    }
    pub fn bvid(&self) -> &str {
        &self.bvid
    }
    pub fn cid(&self) -> u64 {
        self.cid
    }
    pub fn valid(&self) -> bool {
        Self::parse(&self.catalog_id()).as_ref() == Some(self)
    }
    pub fn catalog_id(&self) -> String {
        format!("{}_{}", self.bvid, self.cid)
    }
}

/// Persistent opaque authorization revision is not the credential itself.
/// Media URL is never part of this identity or its debug/serialized form.
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorizedBiliTrack {
    key: BiliCatalogKey,
    grant_revision: String,
}
impl std::fmt::Debug for AuthorizedBiliTrack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthorizedBiliTrack")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}
impl AuthorizedBiliTrack {
    pub(crate) fn new(key: BiliCatalogKey, grant_revision: String) -> Option<Self> {
        let track = Self {
            key,
            grant_revision,
        };
        track.valid().then_some(track)
    }
    pub fn valid(&self) -> bool {
        self.key.valid()
            && self.grant_revision.len() == 64
            && self.grant_revision.bytes().all(|b| b.is_ascii_hexdigit())
    }
    pub fn key(&self) -> &BiliCatalogKey {
        &self.key
    }
    pub(crate) fn grant_revision(&self) -> &str {
        &self.grant_revision
    }
    pub fn queue_marker(&self) -> PathBuf {
        let mut hash = Sha256::new();
        hash.update(b"ListenFree/BiliQueue/v1\0");
        hash.update(self.key.catalog_id().as_bytes());
        hash.update(b"\0");
        hash.update(self.grant_revision.as_bytes());
        PathBuf::from(format!(
            "https://listenfree.invalid/bili-v1/{}",
            hash.finalize()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        ))
    }
}

/// Only genuine Bilibili CDN DNS names, TLS, default HTTPS port and the
/// expected DASH segment container. The future transport must additionally
/// validate and pin public DNS and bind the exact grant on every request.
pub(crate) fn media_url(raw: &str) -> Option<Url> {
    let u = crate::source_origin_policy::checked_https(raw)?;
    let host = u.host_str()?;
    if !(host.ends_with(".bilivideo.com")
        || host.ends_with(".bilivideo.cn")
        || host.ends_with(".akamaized.net"))
        || !(u.path().ends_with(".m4s") || u.path().ends_with(".mp4") || u.path().ends_with(".m4a"))
    {
        return None;
    }
    Some(u)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BiliQuality {
    Lossless,
    High,
    Standard,
}
/// Intentionally no Debug/Serialize. The signed URL only lives in the decoder
/// transport and may be replaced by another provider-authorized response.
pub(crate) struct ResolvedBiliAudio {
    url: Url,
    bandwidth: u64,
    lossless: bool,
}
impl ResolvedBiliAudio {
    pub(crate) fn url(&self) -> &Url {
        &self.url
    }
    pub(crate) fn bandwidth(&self) -> u64 {
        self.bandwidth
    }
    pub(crate) fn lossless(&self) -> bool {
        self.lossless
    }
}
fn candidate(row: &Value, lossless: bool) -> Option<ResolvedBiliAudio> {
    let mime = row
        .get("mimeType")
        .or_else(|| row.get("mime_type"))?
        .as_str()?;
    if mime != "audio/mp4" && mime != "audio/flac" {
        return None;
    }
    let url = media_url(
        row.get("baseUrl")
            .or_else(|| row.get("base_url"))?
            .as_str()?,
    )?;
    let bandwidth = row
        .get("bandwidth")?
        .as_u64()
        .filter(|v| *v > 0 && *v <= 100_000_000)?;
    Some(ResolvedBiliAudio {
        url,
        bandwidth,
        lossless,
    })
}
/// Parses only provider-returned available audio. Never retry alternate sites,
/// fabricate playback IDs, bypass region/payment gates, or extract video.
pub(crate) fn select_audio(root: &Value, quality: BiliQuality) -> Option<ResolvedBiliAudio> {
    if root.get("code")?.as_i64() != Some(0) {
        return None;
    }
    let data = root.get("data")?;
    for key in ["is_preview", "isPreview"] {
        if let Some(flag) = data.get(key) {
            if !(flag.as_bool() == Some(false) || flag.as_i64() == Some(0)) {
                return None;
            }
        }
    }
    let dash = data.get("dash")?;
    if quality == BiliQuality::Lossless {
        if let Some(flac) = dash
            .pointer("/flac/audio")
            .and_then(|row| candidate(row, true))
        {
            return Some(flac);
        }
    }
    let audio = dash.get("audio")?.as_array()?;
    let target = match quality {
        BiliQuality::Standard => 160_000,
        BiliQuality::High => 350_000,
        BiliQuality::Lossless => 100_000_000,
    };
    audio
        .iter()
        .take(32)
        .filter_map(|row| candidate(row, false))
        .max_by_key(|row| {
            if row.bandwidth <= target {
                (true, row.bandwidth)
            } else {
                (false, u64::MAX - row.bandwidth)
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn exact_media_identity_and_cdn_scope() {
        let key = BiliCatalogKey::parse("BV1abcdefgh0_42").unwrap();
        assert_eq!(key.cid(), 42);
        for bad in [
            "BV1abcdefgh0_0",
            "BV1abcdefgh0_42-x",
            "https://example.invalid",
            "AV1abcdefgh0_42",
        ] {
            assert!(BiliCatalogKey::parse(bad).is_none());
        }
        let track = AuthorizedBiliTrack::new(key, "a".repeat(64)).unwrap();
        assert!(
            track
                .queue_marker()
                .to_str()
                .unwrap()
                .starts_with("https://listenfree.invalid/bili-v1/")
        );
        assert!(media_url("https://fixture.bilivideo.com/synthetic.m4s?token=fixture").is_some());
        assert!(media_url("https://upos-hz-mirrorakam.akamaized.net/synthetic.m4s?e=1").is_some());
        for bad in [
            "https://fixture.bilivideo.com.evil.invalid/a.m4s",
            "https://user@fixture.bilivideo.com/a.m4s",
            "http://fixture.bilivideo.com/a.m4s",
            "https://127.0.0.1/a.m4s",
            "https://fixture.bilivideo.com/v.exe",
        ] {
            assert!(media_url(bad).is_none());
        }
    }
    #[test]
    fn exact_broker_url_is_private_and_revoked_on_setting_change() {
        use crate::media::http_source::MediaAccess;
        use std::{
            fs,
            path::Path,
            sync::{Arc, Mutex},
        };
        let dir = meliora_test_support::TestDir::new("bili-exact-broker");
        let root = dir.path().join("provider-accounts");
        fs::create_dir(&root).unwrap();
        let credential = root.join("bilibili.dpapi");
        fs::write(&credential, b"synthetic ciphertext").unwrap();
        let config = dir.path().join("settings.json");
        fs::write(
            &config,
            b"{\"interface\":{\"bilibili_source_enabled\":true}}",
        )
        .unwrap();
        let grant = super::super::account::synthetic_bili_grant(&root, &credential);
        let track = AuthorizedBiliTrack::new(
            BiliCatalogKey::parse("BV1abcdefgh0_42").unwrap(),
            grant.revision().into(),
        )
        .unwrap();
        let raw = "https://fixture.bilivideo.com/diagnostic.m4s?token=synthetic";
        let broker = Arc::new(BiliMediaBroker {
            track: track.clone(),
            grant,
            authorized: Mutex::new(None),
        });
        let access = MediaAccess::Bilibili {
            broker: broker.clone(),
        };
        assert!(access.can_resolve_queue_marker());
        assert!(!access.validate_path(Path::new(raw)));
        *broker.authorized.lock().unwrap() = media_url(raw);
        assert!(access.validate_path(Path::new(raw)));
        assert!(!access.validate_path(Path::new("https://fixture.bilivideo.com/other.m4s")));
        assert!(!access.validate_path(Path::new(
            "https://fixture.bilivideo.com/diagnostic.m4s?token=other"
        )));
        // Safe public HTTPS redirects are permitted once authorized, while HTTP
        // downgrades and private/loopback/local hosts remain strictly blocked.
        assert!(broker.validates_redirect(
            &Url::parse("https://cn-edge.bilivideo.com/upgcxcode/seg.m4s?deadline=1").unwrap()
        ));
        assert!(broker.validates_redirect(
            &Url::parse("https://upos-hz-mirrorakam.akamaized.net/seg.m4s").unwrap()
        ));
        for bad_redirect in [
            "http://cn-edge.bilivideo.com/seg.m4s",
            "https://127.0.0.1/seg.m4s",
            "https://192.168.1.1/seg.m4s",
            "https://198.18.0.5/seg.m4s",
            "https://localhost/seg.m4s",
            "https://edge.local/seg.m4s",
        ] {
            assert!(
                !broker.validates_redirect(&Url::parse(bad_redirect).unwrap()),
                "{bad_redirect}"
            );
        }
        assert!(!access.allows_shared_cache());
        assert!(!format!("{access:?}").contains("token"));
        assert!(!serde_json::to_string(&track).unwrap().contains(raw));
        fs::write(
            config,
            b"{\"interface\":{\"bilibili_source_enabled\":false}}",
        )
        .unwrap();
        assert!(!access.is_authorized());
        assert!(!access.validate_path(Path::new(raw)));
        assert!(!broker.validates_redirect(
            &Url::parse("https://cn-edge.bilivideo.com/upgcxcode/seg.m4s").unwrap()
        ));
    }
    #[test]
    fn playback_endpoint_carries_only_canonical_catalog_key_and_advertised_format() {
        let key = BiliCatalogKey::parse("BV1abcdefgh0_42").unwrap();
        let nav = json!({"code":0,"data":{"wbi_img":{
            "img_url":"https://i0.hdslb.com/bfs/wbi/0123456789abcdef0123456789abcdef.png",
            "sub_url":"https://i1.hdslb.com/bfs/wbi/fedcba9876543210fedcba9876543210.png"
        }}});
        let url = playback_endpoint(&key, &nav).unwrap();
        assert_eq!(url.host_str(), Some("api.bilibili.com"));
        assert_eq!(url.path(), "/x/player/wbi/playurl");
        let query: std::collections::BTreeMap<_, _> = url.query_pairs().collect();
        assert_eq!(query["bvid"], "BV1abcdefgh0");
        assert_eq!(query["cid"], "42");
        assert_eq!(query["fnval"], "1040");
        assert_eq!(query["w_rid"].len(), 32);
        assert_eq!(query.len(), 7);
        let mut refused = nav;
        refused["data"]["wbi_img"]["img_url"] = json!("https://evil.invalid/a.png");
        assert!(playback_endpoint(&key, &refused).is_none());
    }
    #[test]
    fn selects_available_quality_only_and_rejects_previews() {
        let row = |rate, id| json!({"mimeType":"audio/mp4","bandwidth":rate,"baseUrl":format!("https://fixture.bilivideo.com/a{id}.m4s?fixture=1")});
        let root = json!({"code":0,"data":{"is_preview":0,"dash":{"audio":[row(64000,1),row(128000,2),row(192000,3)],"flac":{"audio":row(800000,4)}}}});
        assert_eq!(
            select_audio(&root, BiliQuality::Standard)
                .unwrap()
                .bandwidth(),
            128000
        );
        assert!(
            select_audio(&root, BiliQuality::Lossless)
                .unwrap()
                .lossless()
        );
        let mut denied = root.clone();
        denied["data"]["is_preview"] = json!(1);
        assert!(select_audio(&denied, BiliQuality::High).is_none());
        denied["code"] = json!(-403);
        assert!(select_audio(&denied, BiliQuality::High).is_none());
    }
}

/// Explicit play/queue action snapshot. A complete catalog batch captures
/// one protected generation rather than repeatedly decrypting the credential.
pub struct BiliAuthorization(super::account::BiliGrant);
impl BiliAuthorization {
    pub fn for_play() -> Option<Self> {
        Some(Self(
            super::account::AccountStore::profile()
                .issue_bili_grant()
                .ok()?,
        ))
    }
    pub fn track(&self, item: &CatalogItem) -> Option<AuthorizedBiliTrack> {
        // A batch uses one captured local grant. The independent decoder
        // rechecks the durable revision on every resolve, request and resume;
        // a revoked batch cannot become playable, even if queued meanwhile.
        let key = BiliCatalogKey::from_catalog(item)?;
        AuthorizedBiliTrack::new(key, self.0.revision().to_owned())
    }
}
/// Playback API endpoint, constructed exclusively from a canonical catalog
/// key and a validated 32-char WBI mixin key. No caller-defined request
/// URL, arbitrary query parameter, or alternate endpoint is accepted.
pub(super) fn playback_endpoint_with_mixin(key: &BiliCatalogKey, mixin: &str) -> Option<Url> {
    if !key.valid() || mixin.len() != 32 || !mixin.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let wts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    let params = std::collections::BTreeMap::from([
        ("bvid", key.bvid().to_owned()),
        ("cid", key.cid().to_string()),
        ("qn", "80".to_owned()),
        // DASH + advertised FLAC capability; original player asks for 4048,
        // but we only consume audio and never request the other video flags.
        ("fnval", "1040".to_owned()),
        ("fnver", "0".to_owned()),
        ("wts", wts.to_string()),
    ]);
    Some(super::bilibili_catalog::sign_query(
        "/x/player/wbi/playurl",
        params,
        mixin,
    ))
}

#[cfg(test)]
pub(super) fn playback_endpoint(key: &BiliCatalogKey, nav: &Value) -> Option<Url> {
    let mixin = super::bilibili_catalog::mixin(nav)?;
    playback_endpoint_with_mixin(key, &mixin)
}

/// One decoder/prefetch's exact provider-issued URL capability. Equality is
/// deliberately by stable track/grant so an already prepared decoder remains
/// eligible for the same queue occurrence; the URL itself is never compared
/// or serialized across processes.
pub struct BiliMediaBroker {
    track: AuthorizedBiliTrack,
    grant: super::account::BiliGrant,
    authorized: std::sync::Mutex<Option<Url>>,
}
impl std::fmt::Debug for BiliMediaBroker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BiliMediaBroker")
            .field("track", &self.track)
            .finish_non_exhaustive()
    }
}
impl PartialEq for BiliMediaBroker {
    fn eq(&self, other: &Self) -> bool {
        self.track == other.track && self.grant == other.grant
    }
}
impl Eq for BiliMediaBroker {}
impl BiliMediaBroker {
    #[cfg(test)]
    pub(crate) fn for_test(
        track: AuthorizedBiliTrack,
        grant: super::account::BiliGrant,
        authorized_url: Option<&str>,
    ) -> Self {
        Self {
            track,
            grant,
            authorized: std::sync::Mutex::new(authorized_url.and_then(media_url)),
        }
    }
    pub(crate) fn capture(track: &AuthorizedBiliTrack) -> Option<Self> {
        if !track.valid() {
            return None;
        }
        Some(Self {
            track: track.clone(),
            grant: super::account::AccountStore::profile()
                .capture_bili_grant(track.grant_revision())?,
            authorized: std::sync::Mutex::new(None),
        })
    }
    pub(crate) fn is_current(&self) -> bool {
        self.grant.current()
    }
    pub(crate) fn validates(&self, raw: &str) -> bool {
        let Some(url) = media_url(raw) else {
            return false;
        };
        self.is_current()
            && self
                .authorized
                .lock()
                .is_ok_and(|slot| slot.as_ref() == Some(&url))
    }
    pub(crate) fn validates_redirect(&self, url: &Url) -> bool {
        if !self.is_current()
            || !self.authorized.lock().is_ok_and(|slot| slot.is_some())
        {
            return false;
        }
        crate::source_origin_policy::checked_public_url(url.as_str())
            .is_some_and(|u| u.scheme() == "https")
    }
    pub(crate) fn referer(&self) -> String {
        format!("https://www.bilibili.com/video/{}", self.track.key().bvid())
    }
    pub(crate) async fn client(&self, url: &Url) -> Option<zed_reqwest::Client> {
        if !self.validates(url.as_str()) {
            return None;
        }
        let client = super::lx_https::pinned_public_https(url, None).await.ok()?;
        self.validates(url.as_str()).then_some(client)
    }
    pub(crate) async fn redirect_client(&self, url: &Url) -> Option<zed_reqwest::Client> {
        if !self.validates_redirect(url) {
            return None;
        }
        let client = super::lx_https::pinned_public_http(url, None).await.ok()?;
        self.validates_redirect(url).then_some(client)
    }
    pub async fn resolve(&self, quality: BiliQuality) -> Option<PathBuf> {
        if !self.is_current() {
            return None;
        }
        let session = super::account::BiliPlaybackSession::new(&self.track).ok()?;
        let audio = session.resolve(self.track.key(), quality).await.ok()?;
        if !self.is_current() {
            return None;
        }
        let path = PathBuf::from(audio.url().as_str());
        *self.authorized.lock().ok()? = Some(audio.url().clone());
        self.validates(path.to_str()?).then_some(path)
    }
}
impl AuthorizedBiliTrack {
    pub fn current(&self) -> bool {
        BiliMediaBroker::capture(self).is_some()
    }
    pub fn catalog_from_display(&self, display: &super::OnlineDisplay) -> CatalogItem {
        CatalogItem {source_fields:None,
            provider: CatalogProvider::Bilibili,
            category: CatalogCategory::Songs,
            id: self.key.catalog_id(),
            title: display.0.clone().unwrap_or_default(),
            artist: display.1.clone().unwrap_or_default(),
            album: String::new(),
            album_id: None,
            duration_ms: display
                .2
                .and_then(|s| u64::try_from(s).ok())
                .and_then(|s| s.checked_mul(1000)),
            count: None,
            artwork: None,
        }
    }
}
impl From<super::lx_resolver::LxQuality> for BiliQuality {
    fn from(value: super::lx_resolver::LxQuality) -> Self {
        use super::lx_resolver::LxQuality;
        match value {
            LxQuality::Lossless => Self::Lossless,
            LxQuality::High => Self::High,
            LxQuality::Standard => Self::Standard,
        }
    }
}
