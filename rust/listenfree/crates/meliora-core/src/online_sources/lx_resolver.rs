//! Authorized, typed handoff from the real built-in catalog to SourceHost.
//! No media request or URL is inferred from catalog metadata. The exact
//! selected source generation is rechecked in the existing Windows LPAC
//! parent/child and HTTPS broker; this module never fetches media itself.
use super::{
    catalog_search::{CatalogCategory, CatalogItem, CatalogProvider},
    lx_host::{ApprovedResult, HostError, Session},
};
use crate::{catalog_fields::CatalogSourceFields,media::http_source::MediaAccess, source_store::SourceSelection};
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
    Kugou,
    Migu,
    Tencent,
    Netease,
}
impl LxCatalogPlatform {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Kuwo => "kw",
            Self::Kugou => "kg",
            Self::Migu => "mg",
            Self::Tencent => "tx",
            Self::Netease => "wy",
        }
    }
    fn catalog_provider(self) -> CatalogProvider {
        match self {
            Self::Kuwo => CatalogProvider::Kuwo,
            Self::Kugou => CatalogProvider::Kugou,
            Self::Migu => CatalogProvider::Migu,
            Self::Tencent => CatalogProvider::Tencent,
            Self::Netease => CatalogProvider::Netease,
        }
    }
    fn from_catalog(provider: CatalogProvider) -> Option<Self> {
        match provider {
            CatalogProvider::Kuwo => Some(Self::Kuwo),
            CatalogProvider::Kugou=>Some(Self::Kugou),
            CatalogProvider::Migu=>Some(Self::Migu),
            CatalogProvider::Tencent => Some(Self::Tencent),
            CatalogProvider::Netease => Some(Self::Netease),
            CatalogProvider::Bilibili => None,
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
    #[serde(default,skip_serializing_if="Option::is_none")]
    source_fields:Option<CatalogSourceFields>,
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
        if item.category != CatalogCategory::Songs || !valid_catalog_identity(item.provider,&item.id,item.source_fields.as_ref()) {
            return Err(HostError::Protocol);
        }
        Ok(Self {
            selection,
            platform: LxCatalogPlatform::from_catalog(item.provider).ok_or(HostError::Protocol)?,
            track_id: item.id.clone(),
            quality,
            album: bounded_text(&item.album),
            album_id: item.album_id.as_ref().filter(|s| valid_album_id(item.provider, s)).cloned(),
            source_fields:item.source_fields.clone(),
        })
    }
    /// Persisted queue and IPC payloads bypass from_catalog. Check the complete
    /// provider-specific identity before accepting a deserialized occurrence.
    pub fn valid_catalog_identity(&self) -> bool {
        let provider = self.platform.catalog_provider();
        valid_catalog_identity(provider, &self.track_id, self.source_fields.as_ref())
            && self.album_id.as_deref().is_none_or(|id| valid_album_id(provider, id))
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
        CatalogItem {source_fields:self.source_fields.clone(),
            provider: self.platform.catalog_provider(),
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
    /// are bounded and not authority: only the source and its typed identifiers
    /// identify the selected song. Unknown per-song qualities remain empty, never
    /// fabricated; the resolver's initialized declarations are checked instead.
    pub fn music_event(&self, item: &CatalogItem) -> Result<Value, HostError> {
        if item.category != CatalogCategory::Songs
            || Some(self.platform) != LxCatalogPlatform::from_catalog(item.provider)
            || self.track_id != item.id
            || self.source_fields!=item.source_fields
            || !valid_catalog_identity(item.provider,&self.track_id,self.source_fields.as_ref())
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
            .filter(|id| valid_album_id(item.provider, id))
            .unwrap_or("");
        let duration = format!("{:02}:{:02}", duration_ms / 60_000, duration_ms / 1000 % 60);
        // Catalog artwork is a display-only verified provider reference.
        // Do not copy arbitrary URL strings, IDs or extra response fields
        // into the resolver request.
        let mut event=json!({"source":source,"action":"musicUrl","info":{"type":self.quality.as_str(),"musicInfo":{
                "source":source,"trackId":format!("{source}:{}",self.track_id),
                "songmid":self.track_id,"rid":self.track_id,"id":self.track_id,
                "title":name,"name":name,"artist":singer,"singer":singer,
                "album":album,"albumName":album,"albumId":album_id,"durationMs":duration_ms,"duration":duration,"interval":duration,
                "artwork":"","img":"",
                "types":[],"typeUrl":{}
            }}});
        if let Some(CatalogSourceFields::Kugou(fields))=&self.source_fields{
            let info=&mut event["info"]["musicInfo"];
            info["hash"]=json!(fields.hash);if let Some(id)=&fields.album_audio_id{info["albumAudioId"]=json!(id);}
            let types=fields.qualities();info["types"]=json!(types.iter().map(|(q,h)|json!({"type":q,"hash":h})).collect::<Vec<_>>());
            info["_types"]=Value::Object(types.into_iter().map(|(q,h)|(q.to_owned(),json!({"hash":h}))).collect());
        }
        if let Some(CatalogSourceFields::Migu(fields))=&self.source_fields {event["info"]["musicInfo"]["copyrightId"]=json!(fields.copyright_id);}
        if let Some(CatalogSourceFields::Qq(fields)) = &self.source_fields {
            let music = &mut event["info"]["musicInfo"];
            music["strMediaMid"] = json!(fields.media_mid);
            music["songId"] = json!(fields.song_id);
            music["albumMid"] = json!(album_id);
            music["types"] = Value::Array(fields.qualities()
                .map(|(kind, size)| json!({"type":kind,"size":size})).collect());
            music["_types"] = Value::Object(fields.qualities()
                .map(|(kind, size)| (kind.to_owned(), json!({"size":size}))).collect());
        }
        Ok(event)
    }

    /// Same source identity and metadata as musicUrl; lyrics have their
    /// own declared action, not a quality or media URL request.
    pub fn lyric_event(&self, item: &CatalogItem) -> Result<Value, HostError> {
        let mut event = self.music_event(item)?;
        event["action"] = json!("lyric");
        event["info"]["type"] = json!("lyric");
        Ok(event)
    }

    /// Same isolated worker and exact selection/grant checks as playback.
    /// Neither URLs nor arbitrary response fields cross the typed boundary.
    pub async fn resolve_lyrics(
        &self,
        store: &Path,
        item: &CatalogItem,
    ) -> Result<ResolvedLxLyrics, HostError> {
        let event = self.lyric_event(item)?;
        if probe_supports_lyrics(self) {
            let result = Session::run_approved(store, &self.selection, event).await?;
            return self.finish_lyrics(result);
        }
        // Standard online LX scripts usually expose only musicUrl. Preserve
        // ListenFree's native WY lyric API, but require the same explicit
        // selection AND approval for music.163.com; no ambient HTTP fallback.
        if self.platform != LxCatalogPlatform::Netease || !probe_matches_play(self) {
            return Err(HostError::Rejected);
        }
        let broker = self.lyric_broker(store)?;
        let url = self.netease_lyric_url()?;
        use super::lx_host::SourceHostTransport;
        let packet = json!({"url":url.as_str(),"options":{"method":"GET","headers":{
            "Referer":"https://music.163.com/",
            "Accept":"application/json"
        }}});
        let reply = broker.request(packet).await?;
        if reply["response"]["statusCode"] != 200 || !broker.is_current() {
            return Err(HostError::Rejected);
        }
        let lyrics = LxLyrics::from_netease(&reply["body"])?;
        Ok(ResolvedLxLyrics { lyrics, broker })
    }
    fn lyric_broker(&self, store: &Path) -> Result<std::sync::Arc<super::lx_https::ApprovedHttpsBroker>, HostError> {
        let approved = crate::source_store::ApprovedSource::capture_for_selection(store, &self.selection)
            .map_err(|_| HostError::NetworkPolicy)?;
        let broker = std::sync::Arc::new(super::lx_https::ApprovedHttpsBroker::from_grant(approved.grant().clone())?);
        // No network operation until exact origin authorization was checked.
        broker.validate_media_url(self.netease_lyric_url()?.as_str())?;
        Ok(broker)
    }
    fn netease_lyric_url(&self) -> Result<url::Url, HostError> {
        if self.platform != LxCatalogPlatform::Netease || !valid_id(&self.track_id) {
            return Err(HostError::Protocol);
        }
        let mut url = url::Url::parse("https://music.163.com/api/song/lyric").expect("fixed HTTPS URL");
        url.query_pairs_mut().append_pair("id",&self.track_id).append_pair("lv","-1")
            .append_pair("tv","-1").append_pair("rv","-1").append_pair("yv","-1");
        Ok(url)
    }
    fn finish_lyrics(&self, result: ApprovedResult) -> Result<ResolvedLxLyrics, HostError> {
        if !result.broker.bound_to_selection(&self.selection) || !result.broker.is_current() {
            return Err(HostError::NetworkPolicy);
        }
        let lyrics = LxLyrics::from_value(&result.value)?;
        Ok(ResolvedLxLyrics { lyrics, broker: result.broker })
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
    /// Revalidate the requested specification in the exact newly initialized
    /// child. No alternate source or implicit quality fallback is allowed.
    pub async fn resolve_download(
        &self, store: &Path, item: &CatalogItem, quality: &str,
    ) -> Result<ResolvedLxMedia, HostError> {
        if !matches!(quality, "128k" | "192k" | "320k" | "flac") || !catalog_quality_available(item,quality) {
            return Err(HostError::Rejected);
        }
        let mut event = self.music_event(item)?;
        event["info"]["type"] = json!(quality);
        let result = Session::run_approved_exact(store, &self.selection, event).await?;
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
fn valid_album_id(provider: CatalogProvider, id: &str) -> bool {
    if provider == CatalogProvider::Tencent { crate::catalog_fields::qq_mid(id) } else { valid_id(id) }
}
fn valid_catalog_identity(provider:CatalogProvider,id:&str,fields:Option<&CatalogSourceFields>)->bool{
    if matches!(provider,CatalogProvider::Kugou|CatalogProvider::Migu|CatalogProvider::Tencent){fields.is_some_and(|x|x.valid_for(provider.id(),id))}else{valid_id(id)&&fields.is_none()}
}
pub fn catalog_identity_available(item:&CatalogItem)->bool{item.category==CatalogCategory::Songs&&valid_catalog_identity(item.provider,&item.id,item.source_fields.as_ref())}
pub fn catalog_quality_available(item:&CatalogItem,quality:&str)->bool{
    if item.provider == CatalogProvider::Tencent {
        return matches!(item.source_fields.as_ref(), Some(CatalogSourceFields::Qq(fields))
            if fields.valid() && fields.song_mid == item.id && fields.qualities().any(|(q, _)| q == quality));
    }
    if item.provider!=CatalogProvider::Kugou{return true;}
    matches!(item.source_fields.as_ref(),Some(CatalogSourceFields::Kugou(fields))if fields.valid()&&fields.catalog_id()==item.id&&fields.has_quality(quality))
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
static LAST_PROBE_ERROR: std::sync::Mutex<Option<(String, HostError)>> =
    std::sync::Mutex::new(None);

pub fn forget_probe() {
    if let Ok(mut probe) = PROBE.lock() {
        *probe = None;
    }
    if let Ok(mut err) = LAST_PROBE_ERROR.lock() {
        *err = None;
    }
}
pub fn remember_probe(
    selection: SourceSelection,
    declarations: Vec<super::lx_host::DeclaredSource>,
) -> bool {
    if !cfg!(windows) {
        return false;
    }
    if crate::source_store::current_selection(&crate::source_store::profile_store())
        .ok()
        .flatten()
        .as_ref()
        != Some(&selection)
    {
        return false;
    }
    let Ok(mut probe) = PROBE.lock() else {
        return false;
    };
    *probe = Some(Probe {
        selection,
        declarations,
    });
    if let Ok(mut err) = LAST_PROBE_ERROR.lock() {
        *err = None;
    }
    true
}
/// Record only the bounded `HostError` variant for the attempted digest so
/// Settings can explain why startup or manual connect failed without exposing
/// any script text, URLs, or credentials.
pub fn record_probe_error(digest: String, error: HostError) {
    if !cfg!(windows) {
        return;
    }
    if let Ok(mut probe) = PROBE.lock()
        && probe
            .as_ref()
            .is_some_and(|p| p.selection.digest() == digest)
    {
        *probe = None;
    }
    if let Ok(mut last) = LAST_PROBE_ERROR.lock() {
        *last = Some((digest, error));
    }
}
pub fn probe_platforms_for_digest(digest: &str) -> Option<Vec<String>> {
    if !cfg!(windows) {
        return None;
    }
    let guard = PROBE.lock().ok()?;
    let probe = guard.as_ref()?;
    if probe.selection.digest() != digest {
        return None;
    }
    Some(
        probe
            .declarations
            .iter()
            .map(|source| source.platform.clone())
            .collect(),
    )
}
pub fn probe_error_for_digest(digest: &str) -> Option<HostError> {
    if !cfg!(windows) {
        return None;
    }
    let guard = LAST_PROBE_ERROR.lock().ok()?;
    let (failed_digest, error) = guard.as_ref()?;
    (failed_digest == digest).then_some(*error)
}
fn supports(declarations: &[super::lx_host::DeclaredSource], provider: CatalogProvider) -> bool {
    LxCatalogPlatform::from_catalog(provider).is_some() && declarations.iter().any(|source| source.platform == provider.id()
        && source.actions.iter().any(|action| action == "musicUrl")
        && source.qualities.iter().any(|quality| matches!(quality.as_str(), "flac" | "320k" | "192k" | "128k" | "flac24bit")))
}
/// Cheap display capability; this is not authority and can never execute a script.
pub fn probe_supports(provider: CatalogProvider) -> bool {
    cfg!(windows) && PROBE.lock().ok().and_then(|p| p.as_ref().map(|p| supports(&p.declarations, provider))).unwrap_or(false)
}
/// Only a verified, explicitly reconnected source advertising this
/// optional action may run a lyric request in the product. Ordinary LX
/// online sources typically declare musicUrl only; never guess support.
pub fn probe_supports_lyrics(key: &AuthorizedLxTrack) -> bool {
    cfg!(windows) && PROBE.lock().ok().and_then(|p| p.as_ref().map(|p|
        &p.selection == key.selection() &&
        p.declarations.iter().any(|d| d.platform == key.platform().id()
            && d.actions.iter().any(|action| action == "lyric"))
    )).unwrap_or(false)
}
fn probe_matches_play(key: &AuthorizedLxTrack) -> bool {
    let provider = key.platform().catalog_provider();
    cfg!(windows) && PROBE.lock().ok().and_then(|p| p.as_ref().map(|p|
        &p.selection == key.selection() && supports(&p.declarations, provider)
    )).unwrap_or(false)
}
pub fn can_request_lyrics(key: &AuthorizedLxTrack) -> bool {
    probe_supports_lyrics(key) || (key.platform() == LxCatalogPlatform::Netease && probe_matches_play(key))
}
/// Display-only availability for the original cross-provider match dialog.
/// Never authorizes a network request; click must capture exact selection.
pub fn lyric_match_probe_available() -> bool {
    cfg!(windows) && PROBE.lock().ok().and_then(|p|p.as_ref().map(|p|
        p.declarations.iter().any(|d|
            matches!(d.platform.as_str(),"kw"|"wy"|"kg"|"mg"|"tx") && d.actions.iter().any(|a|a=="lyric"))
            || supports(&p.declarations,CatalogProvider::Netease)
    )).unwrap_or(false)
}
/// Capture only a freshly verified selected session that may resolve lyrics.
/// This is read-only and does not perform a media or lyric request.
pub fn selection_for_lyrics(provider: CatalogProvider) -> Option<SourceSelection> {
    if !cfg!(windows) || LxCatalogPlatform::from_catalog(provider).is_none() { return None; }
    let selection = {
        let guard = PROBE.lock().ok()?;
        let probe = guard.as_ref()?;
        let declared = probe.declarations.iter().any(|source|
            source.platform == provider.id() && source.actions.iter().any(|action| action == "lyric"));
        if !declared && !(provider == CatalogProvider::Netease && supports(&probe.declarations, provider)) {
            return None;
        }
        probe.selection.clone()
    };
    (crate::source_store::current_selection(&crate::source_store::profile_store())
        .ok().flatten().as_ref() == Some(&selection)).then_some(selection)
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

/// Display-only download specification projection, revalidated after the
/// picker and by the exact child. Preserve original 128/192/320/FLAC order.
pub fn download_qualities(provider: CatalogProvider) -> Vec<&'static str> {
    if !cfg!(windows) || LxCatalogPlatform::from_catalog(provider).is_none() { return vec![]; }
    let Ok(guard)=PROBE.lock() else { return vec![]; };
    let Some(probe)=guard.as_ref() else { return vec![]; };
    let Some(declaration)=probe.declarations.iter().find(|d|d.platform==provider.id() && d.actions.iter().any(|a|a=="musicUrl")) else { return vec![]; };
    ["128k","192k","320k","flac"].into_iter().filter(|q|declaration.qualities.iter().any(|x|x==q)).collect()
}

/// A bounded, typed response from the documented LX lyric API. No URL,
/// account, arbitrary object fields or invented word timing are retained.
pub struct LxLyrics {
    pub lyric: String,
    pub translation: Option<String>,
    pub romanization: Option<String>,
    pub word_timing: Option<String>,
}
impl LxLyrics {
    pub(crate) fn from_value(value: &Value) -> Result<Self, HostError> {
        const MAX_TOTAL: usize = 256 * 1024;
        const MAX_LINES: usize = 4096;
        let mut remaining = MAX_TOTAL;
        let mut read = |key: &str| -> Result<Option<String>, HostError> {
            let Some(v) = value.get(key) else { return Ok(None) };
            if v.is_null() { return Ok(None); }
            let text = v.as_str().ok_or(HostError::Protocol)?;
            remaining = remaining.checked_sub(text.len()).ok_or(HostError::Limit)?;
            if text.lines().count() > MAX_LINES { return Err(HostError::Limit); }
            Ok(Some(text.to_owned()))
        };
        let lyric = read("lyric")?.ok_or(HostError::Protocol)?;
        let translation = read("tlyric")?;
        let romanization = read("rlyric")?;
        let word_timing = read("lxlyric")?;
        Ok(Self { lyric, translation, romanization, word_timing })
    }
    /// Original matchedLyricBundle contract (legacy lyric_matching.h 41–46).
    /// Keep only typed lyric strings, prefer matching word-timed auxiliaries
    /// when authentic YRC exists, otherwise use the ordinary LRC variants.
    fn from_netease(value: &Value) -> Result<Self, HostError> {
        if value["code"] != 200 { return Err(HostError::Rejected); }
        let track = |key: &str| value[key]["lyric"].as_str().map(str::trim).filter(|s| !s.is_empty());
        let raw = track("yrc").unwrap_or("");
        if raw.len() > 256 * 1024 { return Err(HostError::Limit); }
        let words = netease_words_to_lx(raw);
        let has_words = words.is_some();
        let aux = |timed: &str, ordinary: &str| {
            if has_words { track(timed).or_else(|| track(ordinary)) }
            else { track(ordinary) }
        };
        Self::from_value(&json!({
            "lyric": track("lrc").unwrap_or(""),
            "lxlyric": words,
            "tlyric": aux("ytlrc","tlyric"),
            "rlyric": aux("yromalrc","romalrc")
        }))
    }

}
// Exact absolute-to-line-relative adapter, following original
// neteaseWordLyrics. No inferred timings if the provider omits word tuples.
fn netease_words_to_lx(raw: &str) -> Option<String> {
    use std::fmt::Write;
    let mut out = String::new();
    let mut timed = false;
    if raw.lines().count() > 4096 { return None; }
    for line in raw.lines() {
        let Some((head, body)) = line.strip_prefix('[').and_then(|s| s.split_once(']')) else { continue };
        let Some((start, duration)) = head.split_once(',') else { continue };
        let (Ok(start), Ok(_duration)) = (start.parse::<u64>(), duration.parse::<u64>()) else { continue };
        write!(&mut out,"[{:02}:{:02}.{:03}]",start/60000,start/1000%60,start%1000).ok()?;
        let mut rest = body;
        while let Some((before, after)) = rest.split_once('(') {
            out.push_str(before);
            let Some((tag, tail)) = after.split_once(')') else {
                out.push('('); out.push_str(after); rest = ""; break;
            };
            let mut parts = tag.split(',');
            let parsed = (parts.next().and_then(|x|x.parse::<u64>().ok()),
                parts.next().and_then(|x|x.parse::<u64>().ok()),
                parts.next().and_then(|x|x.parse::<u64>().ok()),parts.next());
            if let (Some(absolute),Some(length),Some(_),None) = parsed {
                write!(&mut out,"<{},{}>", absolute.saturating_sub(start), length).ok()?;
                timed = true;
            } else {
                out.push('('); out.push_str(tag); out.push(')');
            }
            rest = tail;
            if out.len() > 256 * 1024 { return None; }
        }
        out.push_str(rest); out.push('\n');
        if out.len() > 256 * 1024 { return None; }
    }
    timed.then_some(out)
}

pub struct ResolvedLxLyrics {
    pub lyrics: LxLyrics,
    broker: std::sync::Arc<super::lx_https::ApprovedHttpsBroker>,
}
impl ResolvedLxLyrics {
    /// Recheck the still-current authorization at the consumer boundary.
    pub fn is_current(&self, key: &AuthorizedLxTrack) -> bool {
        self.broker.bound_to_selection(key.selection()) && self.broker.is_current()
    }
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
    fn qq_authorized_identity_survives_queue_and_binds_the_source_payload() {
        let (_root, selection) = selected();
        let mut song = track(CatalogProvider::Tencent);
        song.id = "SongMid".into();
        song.album_id = Some("AlbumMid".into());
        assert!(AuthorizedLxTrack::from_catalog(selection.clone(), &song, LxQuality::Lossless).is_err());
        song.source_fields = Some(CatalogSourceFields::Qq(crate::catalog_fields::QqFields {
            song_mid: song.id.clone(), song_id: 456, media_mid: "MediaMid".into(),
            quality_sizes: [100, 0, 300, 0],
        }));
        let key = AuthorizedLxTrack::from_catalog(selection, &song, LxQuality::Lossless).unwrap();
        let restored: AuthorizedLxTrack = serde_json::from_slice(&serde_json::to_vec(&key).unwrap()).unwrap();
        assert_eq!(key.queue_marker(), restored.queue_marker());
        let row = restored.catalog_from_display(&(Some(song.title.clone()), None, Some(95), None));
        let event = restored.music_event(&row).unwrap();
        let info = &event["info"]["musicInfo"];
        assert_eq!(event["source"], "tx");
        assert_eq!(info["songmid"], "SongMid");
        assert_eq!(info["songId"], 456);
        assert_eq!(info["strMediaMid"], "MediaMid");
        assert_eq!(info["albumMid"], "AlbumMid");
        assert_eq!(info["albumId"], "AlbumMid");
        assert_eq!(info["_types"]["flac"]["size"], 300);
        assert!(info["_types"].get("320k").is_none());
        assert_eq!(restored.lyric_event(&row).unwrap()["action"], "lyric");
        assert!(catalog_quality_available(&song, "flac"));
        assert!(!catalog_quality_available(&song, "320k"));
        song.id = "OtherSong".into();
        assert!(!catalog_identity_available(&song));
        assert!(restored.music_event(&song).is_err());
    }
    #[test]
    fn authorized_lyric_request_and_bounded_payload() {
        let (_root, selection) = selected();
        let song = track(CatalogProvider::Netease);
        let key = AuthorizedLxTrack::from_catalog(selection, &song, LxQuality::Lossless).unwrap();
        let event = key.lyric_event(&song).unwrap();
        assert_eq!(event["action"], "lyric");
        assert_eq!(event["info"]["type"], "lyric");
        assert_eq!(event["info"]["musicInfo"]["id"], song.id);
        assert!(key.lyric_event(&track(CatalogProvider::Kuwo)).is_err());
        let data = LxLyrics::from_value(&json!({
            "lyric":"[00:01.00]Synthetic A","tlyric":"[00:01.00]合成",
            "rlyric":null,"lxlyric":"[00:01.00]<0,100>A",
            "url":"https://example.invalid/ignored"
        })).unwrap();
        assert_eq!(data.translation.as_deref(), Some("[00:01.00]合成"));
        assert!(data.romanization.is_none());
        assert!(data.word_timing.is_some());
        assert!(LxLyrics::from_value(&json!({"lyric":42})).is_err());
        assert!(LxLyrics::from_value(&json!({"lyric":"x".repeat(256*1024),"rlyric":"x"})).is_err());
        assert!(LxLyrics::from_value(&json!({"lyric":"a\n".repeat(4097)})).is_err());
    }
    #[test]
    fn original_netease_lyrics_route_word_and_secondary_selection() {
        let (root, selection) = selected();
        let item = track(CatalogProvider::Netease);
        let key = AuthorizedLxTrack::from_catalog(selection, &item, LxQuality::Lossless).unwrap();
        let url = key.netease_lyric_url().unwrap();
        assert_eq!(url.host_str(), Some("music.163.com"));
        assert_eq!(url.path(), "/api/song/lyric");
        assert_eq!(url.query_pairs().find(|(k,_)| k=="id").unwrap().1, item.id);
        // Active source allows public Netease lyric route and fails closed
        // as soon as the source selection changes or is cleared.
        assert!(key.lyric_broker(&root.0.join("store")).is_ok());
        crate::source_store::clear_selection_if(&root.0.join("store"), key.selection().digest())
            .unwrap();
        assert!(key.lyric_broker(&root.0.join("store")).is_err());
        let response = json!({"code":200,
            "lrc":{"lyric":"[00:01.000]AB"},
            "yrc":{"lyric":"[1000,500](1000,80,0)A(1080,120,0)B"},
            "tlyric":{"lyric":"[00:01.000]ordinary"},
            "ytlrc":{"lyric":"[00:01.000]timed"},
            "romalrc":{"lyric":"[00:01.000]reading"}
        });
        let result = LxLyrics::from_netease(&response).unwrap();
        assert_eq!(result.word_timing.as_deref(),Some("[00:01.000]<0,80>A<80,120>B\n"));
        assert_eq!(result.translation.as_deref(),Some("[00:01.000]timed"));
        assert_eq!(result.romanization.as_deref(),Some("[00:01.000]reading"));
        let mut invalid = response;
        invalid["yrc"]["lyric"] = json!("invalid");
        let result = LxLyrics::from_netease(&invalid).unwrap();
        assert!(result.word_timing.is_none());
        assert_eq!(result.translation.as_deref(),Some("[00:01.000]ordinary"));
        assert!(LxLyrics::from_netease(&json!({"code":403})).is_err());
    }
    #[tokio::test]
    async fn trusted_child_lyric_result_cannot_survive_source_generation_change() {
        use crate::source_store::ApprovedSource;
        use super::super::lx_https::ApprovedHttpsBroker;
        use std::sync::Arc;
        let exe = std::fs::canonicalize(std::env::var_os("LISTENFREE_TEST_SOURCEHOST")
            .expect("build the pinned independent SourceHost first")).unwrap();
        let root = Scratch(std::env::temp_dir().join(format!(
            "lf-lx-lyric-{}-{}", std::process::id(), rand::random::<u64>()
        )));
        std::fs::create_dir(&root.0).unwrap();
        let fixture = root.0.join("synthetic.js");
        let store = root.0.join("store");
        std::fs::write(&fixture, r#"lx.on('request',e=>{
            if(e.source!=='wy'||e.action!=='lyric'||e.info.type!=='lyric')throw Error('unexpected event');
            return {lyric:'[00:01.00]Synthetic',tlyric:'[00:01.00]合成',rlyric:null,lxlyric:'[00:01.00]<0,40>S'};
        });lx.send('inited',{sources:{wy:{name:'Synthetic',type:'music',actions:['musicUrl','lyric'],qualitys:['flac']}}});"#).unwrap();
        let row = PendingSource::inspect(&fixture).unwrap().import(&store).unwrap();
        approve_origins(&store, &row.digest, &["https://example.com".into()]).unwrap();
        select_source(&store, &row.digest).unwrap();
        let selection = current_selection(&store).unwrap().unwrap();
        let approved = ApprovedSource::capture_for_selection(&store, &selection).unwrap();
        let broker = Arc::new(ApprovedHttpsBroker::from_grant(approved.grant().clone()).unwrap());
        let item = track(CatalogProvider::Netease);
        let key = AuthorizedLxTrack::from_catalog(selection, &item, LxQuality::Lossless).unwrap();
        let event = key.lyric_event(&item).unwrap();
        let value = Session::run_trusted_fixture(&exe, broker.clone(), approved.script(), event.clone()).await.unwrap();
        let resolved = key.finish_lyrics(ApprovedResult { value: value.clone(), broker: broker.clone() }).unwrap();
        assert!(resolved.is_current(&key));
        assert_eq!(resolved.lyrics.translation.as_deref(), Some("[00:01.00]合成"));
        select_source(&store, &row.digest).unwrap();
        assert!(!resolved.is_current(&key));
        assert!(key.finish_lyrics(ApprovedResult { value, broker: broker.clone() }).is_err());
        assert_eq!(Session::run_trusted_fixture(&exe, broker, approved.script(), event).await,
            Err(HostError::NetworkPolicy));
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
        CatalogItem {source_fields:None,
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
    #[test]
    fn kugou_identity_keeps_exact_public_quality_hashes_and_rejects_changed_metadata(){
        use crate::catalog_fields::{CatalogSourceFields,KugouFields};
        let(_root,token)=selected();let mut item=track(CatalogProvider::Kugou);let hash="0123456789abcdef0123456789abcdef";
        let fields=KugouFields::new(hash.into(),Some("123".into()),Some("81".into()),Some("fedcba9876543210fedcba9876543210".into()),None,None).unwrap();
        item.source_fields=Some(CatalogSourceFields::Kugou(fields));let key=AuthorizedLxTrack::from_catalog(token.clone(),&item,LxQuality::Lossless).unwrap();let event=key.music_event(&item).unwrap();
        assert_eq!(event["source"],"kg");assert_eq!(event["info"]["musicInfo"]["hash"],hash);assert_eq!(event["info"]["musicInfo"]["albumAudioId"],"81");assert_eq!(event["info"]["musicInfo"]["types"].as_array().unwrap().len(),2);
        assert!(catalog_quality_available(&item,"320k")&&!catalog_quality_available(&item,"flac"));
        let saved=serde_json::to_string(&key).unwrap();let restored:AuthorizedLxTrack=serde_json::from_str(&saved).unwrap();assert_eq!(restored,key);assert!(!saved.contains("http"));
        let mut altered=item.clone();altered.source_fields=None;assert!(key.music_event(&altered).is_err());assert!(AuthorizedLxTrack::from_catalog(token,&altered,LxQuality::High).is_err());
    }
    #[test]
    fn migu_identity_copyright_id_is_exact_and_revalidated(){
        use crate::catalog_fields::{CatalogSourceFields,MiguFields};
        let(_root,token)=selected();let mut item=track(CatalogProvider::Migu);
        assert!(AuthorizedLxTrack::from_catalog(token.clone(),&item,LxQuality::High).is_err());
        item.source_fields=Some(CatalogSourceFields::Migu(MiguFields::new(item.id.clone(),"123456ABCD1".into()).unwrap()));
        let key=AuthorizedLxTrack::from_catalog(token.clone(),&item,LxQuality::High).unwrap();
        let e=key.music_event(&item).unwrap();assert_eq!(e["source"],"mg");assert_eq!(e["info"]["musicInfo"]["copyrightId"],"123456ABCD1");assert!(e["info"]["musicInfo"]["artwork"].as_str().unwrap().is_empty());
        let saved=serde_json::to_string(&key).unwrap();assert_eq!(serde_json::from_str::<AuthorizedLxTrack>(&saved).unwrap(),key);
        let mut altered=item.clone();altered.source_fields=Some(CatalogSourceFields::Migu(MiguFields::new(item.id.clone(),"123456ABCD2".into()).unwrap()));
        assert!(key.music_event(&altered).is_err());
    }
    #[tokio::test]
    async fn migu_typed_event_reaches_fixture_child(){
        let Some(exe)=std::env::var_os("LISTENFREE_TEST_SOURCEHOST") else{return;};
        let(_root,token)=selected();let mut item=track(CatalogProvider::Migu);
        item.source_fields=Some(CatalogSourceFields::Migu(crate::catalog_fields::MiguFields::new(item.id.clone(),"123456ABCD1".into()).unwrap()));
        let key=AuthorizedLxTrack::from_catalog(token,&item,LxQuality::Lossless).unwrap();
        let broker=std::sync::Arc::new(super::super::lx_host::FixtureBroker::new("http://127.0.0.1:12345").unwrap());
        let script=r#"lx.on('request',e=>{let m=e.info.musicInfo;if(e.source!=='mg'||e.info.type!=='320k'||m.copyrightId!=='123456ABCD1'||m.songmid!=='123')throw Error('contract mismatch');return 'http://127.0.0.1:12345/synthetic-not-fetched'});lx.send('inited',{sources:{mg:{name:'Synthetic',type:'music',actions:['musicUrl'],qualitys:['128k','320k']}}});"#;
        let result=Session::run_trusted_fixture(Path::new(&exe),broker,script,key.music_event(&item).unwrap()).await.unwrap();
        assert_eq!(result.as_str(),Some("http://127.0.0.1:12345/synthetic-not-fetched"));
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
        // Public CDN hosts are allowed, while private/loopback SSRF targets are rejected.
        let public_cdn = ApprovedResult {
            value: json!("https://cdn.example.org/synthetic-not-fetched"),
            broker: broker.clone(),
        };
        assert!(key.finish(public_cdn).is_ok());
        let denied = ApprovedResult {
            value: json!("http://127.0.0.1/synthetic-not-fetched"),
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
