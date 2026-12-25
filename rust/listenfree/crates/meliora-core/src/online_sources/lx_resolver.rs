//! Authorized, typed handoff from the real built-in catalog to SourceHost.
//! No media request or URL is inferred from catalog metadata. The exact
//! selected source generation is rechecked in the existing Windows LPAC
//! parent/child and HTTPS broker; this module never fetches media itself.
use super::{
    catalog_search::{CatalogCategory, CatalogItem, CatalogProvider},
    lx_host::{ApprovedResult, HostError, Session},
};
use crate::{media::http_source::MediaAccess, source_store::SourceSelection};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Only the original SettingsPage playback.quality choices. A source's
/// actual declaration decides fallback before the JS request is dispatched.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LxQuality {
    #[default]
    Lossless,
    High,
    Standard,
}
impl LxQuality {
    pub fn from_setting_value(value: &str) -> Self {
        match value { "320k" => Self::High, "128k" => Self::Standard, _ => Self::Lossless }
    }
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lossless => "flac",
            Self::High => "320k",
            Self::Standard => "128k",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LxCatalogPlatform {
    Kuwo,
    Netease,
}
impl LxCatalogPlatform {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Kuwo => "kw",
            Self::Netease => "wy",
        }
    }
    fn from_catalog(provider: CatalogProvider) -> Self {
        match provider {
            CatalogProvider::Kuwo => Self::Kuwo,
            CatalogProvider::Netease => Self::Netease,
        }
    }
}

/// Stable, persistable identity. Contains no URL, script body, credential,
/// or account. An old token is intentionally invalid after source change,
/// even when the same digest is subsequently selected again.
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorizedLxTrack {
    selection: SourceSelection,
    platform: LxCatalogPlatform,
    track_id: String,
    quality: LxQuality,
    #[serde(default)]
    album: String,
    #[serde(default)]
    album_id: Option<String>,
}
impl std::fmt::Debug for AuthorizedLxTrack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthorizedLxTrack")
            .field("platform", &self.platform)
            .field("quality", &self.quality)
            .finish_non_exhaustive()
    }
}
impl AuthorizedLxTrack {
    pub fn from_catalog(
        selection: SourceSelection,
        item: &CatalogItem,
        quality: LxQuality,
    ) -> Result<Self, HostError> {
        // No collection ID, arbitrary URL or file path can become a song.
        if item.category != CatalogCategory::Songs || !valid_id(&item.id) {
            return Err(HostError::Protocol);
        }
        Ok(Self {
            selection,
            platform: LxCatalogPlatform::from_catalog(item.provider),
            track_id: item.id.clone(),
            quality,
            album: bounded_text(&item.album),
            album_id: item.album_id.as_ref().filter(|s| valid_id(s)).cloned(),
        })
    }
    pub fn selection(&self) -> &SourceSelection {
        &self.selection
    }
    pub fn platform(&self) -> LxCatalogPlatform {
        self.platform
    }
    pub fn track_id(&self) -> &str {
        &self.track_id
    }
    pub fn quality(&self) -> LxQuality {
        self.quality
    }
    pub fn album(&self) -> &str { &self.album }
    pub fn with_quality(mut self, quality: LxQuality) -> Self {
        self.quality = quality;
        self
    }

    /// Stable queue key only; cannot be used for a network or local file open.
    pub fn queue_marker(&self) -> PathBuf {
        use sha2::{Digest, Sha256};
        let key = serde_json::to_vec(&(&self.selection, self.platform, &self.track_id))
            .expect("serializing fixed identity");
        let hash = Sha256::digest(key).iter().map(|b| format!("{b:02x}")).collect::<String>();
        PathBuf::from(format!("https://listenfree.invalid/lx-v1/{hash}"))
    }

    pub fn catalog_from_display(&self, display: &super::OnlineDisplay) -> CatalogItem {
        CatalogItem {
            provider: match self.platform {
                LxCatalogPlatform::Kuwo => CatalogProvider::Kuwo,
                LxCatalogPlatform::Netease => CatalogProvider::Netease,
            },
            category: CatalogCategory::Songs,
            id: self.track_id.clone(),
            title: display.0.clone().unwrap_or_default(),
            artist: display.1.clone().unwrap_or_default(),
            album: self.album.clone(),
            album_id: self.album_id.clone(),
            duration_ms: display.2.and_then(|secs| u64::try_from(secs).ok())
                .map(|secs| secs.saturating_mul(1000)),
            count: None,
            artwork: None, // Media authority must never come from artwork.
        }
    }

    pub fn capture_access(&self, store: &Path) -> MediaAccess {
        let Ok(approved) = crate::source_store::ApprovedSource::capture_for_selection(store, &self.selection) else {
            return MediaAccess::Denied;
        };
        let Ok(broker) = super::lx_https::ApprovedHttpsBroker::from_grant(approved.grant().clone()) else {
            return MediaAccess::Denied;
        };
        MediaAccess::Approved {
            script_id: self.selection.digest().to_owned(),
            broker: std::sync::Arc::new(broker),
        }
    }

    /// Original platform_catalog.cpp sourceMusicInfo mapping. Display fields
    /// are bounded and not authority: only source + exact numeric ID identify
    /// the selected song. Unknown per-song qualities remain empty, never
    /// fabricated; the resolver's initialized declarations are checked instead.
    pub fn music_event(&self, item: &CatalogItem) -> Result<Value, HostError> {
        if item.category != CatalogCategory::Songs
            || self.platform != LxCatalogPlatform::from_catalog(item.provider)
            || self.track_id != item.id
            || !valid_id(&self.track_id)
        {
            return Err(HostError::Protocol);
        }
        let source = self.platform.id();
        let name = bounded_text(&item.title);
        let singer = bounded_text(&item.artist);
        let album = bounded_text(&item.album);
        let duration_ms = item.duration_ms.unwrap_or(0);
        let album_id = item
            .album_id
            .as_deref()
            .filter(|id| valid_id(id))
            .unwrap_or("");
        let duration = format!("{:02}:{:02}", duration_ms / 60_000, duration_ms / 1000 % 60);
        // Catalog artwork is a display-only verified provider reference.
        // Do not copy arbitrary URL strings, IDs or extra response fields
        // into the resolver request.
        Ok(
            json!({"source":source,"action":"musicUrl","info":{"type":self.quality.as_str(),"musicInfo":{
                "source":source,"trackId":format!("{source}:{}",self.track_id),
                "songmid":self.track_id,"rid":self.track_id,"id":self.track_id,
                "title":name,"name":name,"artist":singer,"singer":singer,
                "album":album,"albumName":album,"albumId":album_id,"durationMs":duration_ms,"duration":duration,"interval":duration,
                "artwork":"","img":"",
                "types":[],"typeUrl":{}
            }}}),
        )
    }

    /// Actual production resolver, never a Linux unsandboxed fallback.
    /// Return media authority paired with the URL, not a naked string.
    /// The caller must keep the transient URL in memory and use this exact
    /// restricted access on every decoder open, seek and prefetch.
    pub async fn resolve(
        &self,
        store: &Path,
        item: &CatalogItem,
    ) -> Result<ResolvedLxMedia, HostError> {
        let event = self.music_event(item)?;
        let result = Session::run_approved(store, &self.selection, event).await?;
        self.finish(result)
    }
    fn finish(&self, result: ApprovedResult) -> Result<ResolvedLxMedia, HostError> {
        if !result.broker.bound_to_selection(&self.selection) {
            return Err(HostError::NetworkPolicy);
        }
        let url = result.value.as_str().ok_or(HostError::Protocol)?;
        let access = MediaAccess::Approved {
            script_id: self.selection.digest().to_owned(),
            broker: result.broker,
        };
        let path = PathBuf::from(url);
        if !access.validate_path(&path) {
            return Err(HostError::NetworkPolicy);
        }
        Ok(ResolvedLxMedia { path, access })
    }
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|b| b.is_ascii_digit())
        && id.bytes().any(|b| b != b'0')
}
fn bounded_text(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .take(512)
        .collect()
}

// A successful explicit Settings reconnect is session-only evidence of
// actual sandbox initialization, not a persistent grant and never media data.
struct Probe {
    selection: SourceSelection,
    declarations: Vec<super::lx_host::DeclaredSource>,
}
static PROBE: std::sync::Mutex<Option<Probe>> = std::sync::Mutex::new(None);

pub fn forget_probe() {
    if let Ok(mut probe) = PROBE.lock() { *probe = None; }
}
pub fn remember_probe(selection: SourceSelection, declarations: Vec<super::lx_host::DeclaredSource>) -> bool {
    if !cfg!(windows) { return false; }
    if crate::source_store::current_selection(&crate::source_store::profile_store())
        .ok().flatten().as_ref() != Some(&selection) { return false; }
    let Ok(mut probe) = PROBE.lock() else { return false; };
    *probe = Some(Probe { selection, declarations });
    true
}
fn supports(declarations: &[super::lx_host::DeclaredSource], provider: CatalogProvider) -> bool {
    declarations.iter().any(|source| source.platform == provider.id()
        && source.actions.iter().any(|action| action == "musicUrl")
        && source.qualities.iter().any(|quality| matches!(quality.as_str(), "flac" | "320k" | "128k" | "flac24bit")))
}
/// Cheap display capability; this is not authority and can never execute a script.
pub fn probe_supports(provider: CatalogProvider) -> bool {
    cfg!(windows) && PROBE.lock().ok().and_then(|p| p.as_ref().map(|p| supports(&p.declarations, provider))).unwrap_or(false)
}
/// Click-time revalidation. Every actual resolve and transport open still
/// verifies the current generation and exact declaration independently.
pub fn selection_for_play(provider: CatalogProvider) -> Option<SourceSelection> {
    if !cfg!(windows) { return None; }
    let selection = {
        let guard = PROBE.lock().ok()?;
        let probe = guard.as_ref()?;
        if !supports(&probe.declarations, provider) { return None; }
        probe.selection.clone()
    };
    (crate::source_store::current_selection(&crate::source_store::profile_store())
        .ok().flatten().as_ref() == Some(&selection)).then_some(selection)
}

/// Deliberately neither Debug nor serde: signed media URLs are ephemeral.
/// The decoder integration consumes URL and its inseparable authorization.
pub struct ResolvedLxMedia {
    path: PathBuf,
    access: MediaAccess,
}
impl ResolvedLxMedia {
    pub fn into_transport(self) -> (PathBuf, MediaAccess) {
        (self.path, self.access)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source_store::{PendingSource, approve_origins, current_selection, select_source};
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn marker_and_grant_are_bound_to_selection_not_transient_url() {
        let (root, selection) = selected();
        let store = root.0.join("store");
        let item = track(CatalogProvider::Netease);
        let old = AuthorizedLxTrack::from_catalog(selection.clone(), &item, LxQuality::Lossless).unwrap();
        let access = old.capture_access(&store);
        assert!(access.is_authorized());
        let marker = old.queue_marker();
        assert!(crate::online_sources::is_reserved_queue_path(&marker));
        assert_eq!(marker, old.clone().with_quality(LxQuality::High).queue_marker());
        assert!(!access.validate_path(&marker));
        assert!(!MediaAccess::Legacy.validate_path(&marker));
        assert!(crate::media::audio_cache::audio_cache_key_for_path(&marker).is_none());
        assert!(crate::media::http_source::open_http_media(&marker, None).is_err());
        select_source(&store, selection.digest()).unwrap();
        let next = current_selection(&store).unwrap().unwrap();
        let new = AuthorizedLxTrack::from_catalog(next, &item, LxQuality::Lossless).unwrap();
        assert_ne!(marker, new.queue_marker());
        assert_eq!(old.capture_access(&store), MediaAccess::Denied);
        assert!(!access.is_authorized());
        assert!(new.capture_access(&store).is_authorized());
    }
    #[test]
    fn playback_capability_requires_declared_platform_action_and_quality() {
        use super::super::lx_host::DeclaredSource;
        let declaration = DeclaredSource { platform: "wy".into(), actions: vec!["musicUrl".into()], qualities: vec!["flac24bit".into()] };
        assert!(supports(&[declaration.clone()], CatalogProvider::Netease));
        assert!(!supports(&[declaration.clone()], CatalogProvider::Kuwo));
        assert!(!supports(&[DeclaredSource { actions: vec!["lyric".into()], ..declaration.clone() }], CatalogProvider::Netease));
        assert!(!supports(&[DeclaredSource { qualities: vec!["unknown".into()], ..declaration }], CatalogProvider::Netease));
    }
    fn selected() -> (Scratch, SourceSelection) {
        let root = Scratch(std::env::temp_dir().join(format!(
            "lf-lx-key-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        )));
        std::fs::create_dir(&root.0).unwrap();
        let js = root.0.join("synthetic.js");
        std::fs::write(
            &js,
            "/** @name Synthetic */\nthrow Error('must remain inert');",
        )
        .unwrap();
        let store = root.0.join("store");
        let row = PendingSource::inspect(&js).unwrap().import(&store).unwrap();
        approve_origins(&store, &row.digest, &["https://example.com".into()]).unwrap();
        select_source(&store, &row.digest).unwrap();
        let token = current_selection(&store).unwrap().unwrap();
        (root, token)
    }
    fn track(provider: CatalogProvider) -> CatalogItem {
        CatalogItem {
            provider,
            category: CatalogCategory::Songs,
            id: "123".into(),
            title: "Synthetic fixture".into(),
            artist: "Synthetic artist".into(),
            album: "Synthetic album".into(),
            album_id: None,
            duration_ms: Some(95_000),
            count: None,
            artwork: None,
        }
    }
    #[test]
    fn stable_catalog_selection_key_and_original_music_info() {
        let (_root, token) = selected();
        let a = track(CatalogProvider::Kuwo);
        let key = AuthorizedLxTrack::from_catalog(token.clone(), &a, LxQuality::default()).unwrap();
        let event = key.music_event(&a).unwrap();
        assert_eq!(event["source"], "kw");
        assert_eq!(event["info"]["type"], "flac");
        let info = &event["info"]["musicInfo"];
        assert_eq!(info["songmid"], "123");
        assert_eq!(info["rid"], "123");
        assert_eq!(info["trackId"], "kw:123");
        assert_eq!(info["duration"], "01:35");
        assert_eq!(info["types"], json!([]));
        assert_eq!(info["typeUrl"], json!({}));
        assert_eq!(info["name"], info["title"]);
        assert!(key.music_event(&track(CatalogProvider::Netease)).is_err());
        let serialized = serde_json::to_string(&key).unwrap();
        assert!(!serialized.contains("http"));
        assert!(!serialized.contains("Synthetic fixture"));
        assert_eq!(
            serde_json::from_str::<AuthorizedLxTrack>(&serialized).unwrap(),
            key
        );
        let mut bad = a.clone();
        bad.id = "https://example.com/private".into();
        assert!(AuthorizedLxTrack::from_catalog(token.clone(), &bad, LxQuality::High).is_err());
        bad = a;
        bad.category = CatalogCategory::Albums;
        assert!(AuthorizedLxTrack::from_catalog(token, &bad, LxQuality::Standard).is_err());
    }
    #[cfg(not(windows))]
    #[tokio::test]
    async fn typed_capture_never_executes_arbitrary_source_on_linux() {
        let (root, token) = selected();
        let a = track(CatalogProvider::Netease);
        let identity = AuthorizedLxTrack::from_catalog(token, &a, LxQuality::High).unwrap();
        assert!(matches!(
            identity.resolve(&root.0.join("store"), &a).await,
            Err(HostError::Launch)
        ));
    }
    #[test]
    fn transport_is_bound_to_exact_activation_and_rejects_other_origin() {
        use super::super::lx_https::ApprovedHttpsBroker;
        use crate::source_store::ApprovedSource;
        let (root, token) = selected();
        let store = root.0.join("store");
        let a = track(CatalogProvider::Kuwo);
        let key = AuthorizedLxTrack::from_catalog(token.clone(), &a, LxQuality::Lossless).unwrap();
        let broker = std::sync::Arc::new(
            ApprovedHttpsBroker::from_grant(
                ApprovedSource::capture_for_selection(&store, &token)
                    .unwrap()
                    .grant()
                    .clone(),
            )
            .unwrap(),
        );
        let allowed = ApprovedResult {
            value: json!("https://example.com/synthetic-not-fetched"),
            broker: broker.clone(),
        };
        let media = key.finish(allowed).unwrap();
        let (path, access) = media.into_transport();
        assert!(access.validate_path(&path));
        assert!(!access.allows_shared_cache());
        let denied = ApprovedResult {
            value: json!("https://example.org/synthetic-not-fetched"),
            broker,
        };
        assert!(matches!(key.finish(denied), Err(HostError::NetworkPolicy)));
        select_source(&store, token.digest()).unwrap();
        // Old key cannot bind a fresh broker for the same digest.
        assert!(!access.validate_path(&path));
        let new_token = current_selection(&store).unwrap().unwrap();
        let fresh = std::sync::Arc::new(
            ApprovedHttpsBroker::from_grant(
                ApprovedSource::capture_for_selection(&store, &new_token)
                    .unwrap()
                    .grant()
                    .clone(),
            )
            .unwrap(),
        );
        let result = ApprovedResult {
            value: json!("https://example.com/synthetic-not-fetched"),
            broker: fresh,
        };
        assert!(matches!(key.finish(result), Err(HostError::NetworkPolicy)));
    }

    #[cfg(not(windows))]
    #[tokio::test]
    async fn typed_catalog_event_reaches_real_trusted_fixture_child() {
        let Some(exe) = std::env::var_os("LISTENFREE_TEST_SOURCEHOST") else {
            return;
        };
        let (_root, token) = selected();
        let a = track(CatalogProvider::Kuwo);
        let key = AuthorizedLxTrack::from_catalog(token, &a, LxQuality::Lossless).unwrap();
        let broker = std::sync::Arc::new(
            super::super::lx_host::FixtureBroker::new("http://127.0.0.1:12345").unwrap(),
        );
        // Synthetic loopback reference only; returns a string, never requests or plays media.
        let script = r#"lx.on('request',e=>{let m=e.info.musicInfo;if(e.source!=='kw'||e.info.type!=='320k'||m.songmid!=='123'||m.rid!=='123'||m.name!==m.title||m.duration!=='01:35')throw Error('contract mismatch');return 'http://127.0.0.1:12345/synthetic-not-fetched'});lx.send('inited',{sources:{kw:{name:'Synthetic',type:'music',actions:['musicUrl'],qualitys:['128k','320k']}}});"#;
        let value = Session::run_trusted_fixture(
            Path::new(&exe),
            broker,
            script,
            key.music_event(&a).unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(
            value.as_str(),
            Some("http://127.0.0.1:12345/synthetic-not-fetched")
        );
    }
}
