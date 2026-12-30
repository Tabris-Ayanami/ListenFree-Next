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
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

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
    pub const fn fallback_chain(self) -> &'static [&'static str] {
        match self {
            Self::Lossless => &["flac", "320k", "128k", "flac24bit", "192k"],
            Self::High => &["320k", "128k", "flac", "192k"],
            Self::Standard => &["128k", "320k", "192k"],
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
                "types":[],"_types":{},"typeUrl":{},
                "meta":{
                    "songId":self.track_id,
                    "albumName":album,
                    "picUrl":"",
                    "qualitys":[],
                    "_qualitys":{}
                }
            }}});
        if let Some(CatalogSourceFields::Kugou(fields))=&self.source_fields{
            let info=&mut event["info"]["musicInfo"];
            info["hash"]=json!(fields.hash);if let Some(id)=&fields.album_audio_id{info["albumAudioId"]=json!(id);}
            let types=fields.qualities();
            let types_arr=json!(types.iter().map(|(q,h)|json!({"type":q,"hash":h})).collect::<Vec<_>>());
            let types_map=Value::Object(types.into_iter().map(|(q,h)|(q.to_owned(),json!({"hash":h}))).collect());
            info["types"]=types_arr.clone();
            info["_types"]=types_map.clone();
            info["meta"]["hash"]=json!(fields.hash);
            info["meta"]["albumId"]=json!(album_id);
            info["meta"]["qualitys"]=types_arr;
            info["meta"]["_qualitys"]=types_map;
        }
        if let Some(CatalogSourceFields::Migu(fields))=&self.source_fields {
            let info=&mut event["info"]["musicInfo"];
            info["copyrightId"]=json!(fields.copyright_id);
            info["meta"]["copyrightId"]=json!(fields.copyright_id);
            info["meta"]["lrcUrl"]=json!("");
        }
        if let Some(CatalogSourceFields::Qq(fields)) = &self.source_fields {
            let music = &mut event["info"]["musicInfo"];
            music["strMediaMid"] = json!(fields.media_mid);
            music["songId"] = json!(fields.song_id);
            music["albumMid"] = json!(album_id);
            let types_arr = Value::Array(fields.qualities()
                .map(|(kind, size)| json!({"type":kind,"size":size})).collect());
            let types_map = Value::Object(fields.qualities()
                .map(|(kind, size)| (kind.to_owned(), json!({"size":size}))).collect());
            music["types"] = types_arr.clone();
            music["_types"] = types_map.clone();
            music["meta"]["strMediaMid"] = json!(fields.media_mid);
            music["meta"]["albumMid"] = json!(album_id);
            music["meta"]["qualitys"] = types_arr;
            music["meta"]["_qualitys"] = types_map;
        }
        if self.source_fields.is_none() || matches!(self.source_fields, Some(CatalogSourceFields::Migu(_))) {
            // Provide default `_types` and `meta._qualitys` buckets so LX v2 scripts
            // checking `musicInfo._types[type]` or `musicInfo.meta._qualitys` never
            // hit `TypeError: cannot read property of undefined`, without inventing
            // per-song entries inside `types`.
            let default_map = json!({"128k":{},"192k":{},"320k":{},"flac":{},"flac24bit":{}});
            let info = &mut event["info"]["musicInfo"];
            info["_types"] = default_map.clone();
            info["meta"]["_qualitys"] = default_map;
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

    pub fn pic_event(&self, item: &CatalogItem) -> Result<Value, HostError> {
        let mut event = self.music_event(item)?;
        event["action"] = json!("pic");
        event["info"]["type"] = json!("pic");
        Ok(event)
    }

    /// Resolve an artwork URL via an active LX script that explicitly declares
    /// the `"pic"` action for this platform.
    pub async fn resolve_pic(
        &self,
        store: &Path,
        item: &CatalogItem,
    ) -> Result<String, HostError> {
        if !probe_supports_pic(self) {
            return Err(HostError::Rejected);
        }
        let event = self.pic_event(item)?;
        let result = Session::run_approved(store, &self.selection, event).await?;
        if !result.broker.bound_to_selection(&self.selection) || !result.broker.is_current() {
            return Err(HostError::NetworkPolicy);
        }
        let url = result.value.as_str().ok_or(HostError::Protocol)?;
        result.broker.validate_media_url(url)?;
        Ok(url.to_owned())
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
            if let Ok(result) = Session::run_approved(store, &self.selection, event).await
                && let Ok(resolved) = self.finish_lyrics(result)
            {
                return Ok(resolved);
            }
            if !has_builtin_lyric_fallback(self.platform) {
                return Err(HostError::Rejected);
            }
        } else if !has_builtin_lyric_fallback(self.platform) || !probe_matches_play(self) {
            return Err(HostError::Rejected);
        }
        let broker = self.active_lyric_broker(store)?;
        let lyrics = match self.platform {
            LxCatalogPlatform::Netease => {
                let url = self.netease_lyric_url()?;
                let body =
                    fetch_public_lyric_json(&url, "https://music.163.com/", &broker).await?;
                LxLyrics::from_netease(&body)?
            }
            LxCatalogPlatform::Tencent => {
                let url = self.qq_lyric_url()?;
                let body = fetch_public_lyric_json(&url, "https://y.qq.com/", &broker).await?;
                LxLyrics::from_qq(&body)?
            }
            LxCatalogPlatform::Kugou => {
                let search_url = self.kugou_lyric_search_url(item)?;
                let search_body =
                    fetch_public_lyric_json(&search_url, "https://www.kugou.com/", &broker).await?;
                let (id, accesskey) = kugou_pick_candidate(&search_body)?;
                let dl_url = kugou_lyric_download_url(&id, &accesskey)?;
                let dl_body =
                    fetch_public_lyric_json(&dl_url, "https://www.kugou.com/", &broker).await?;
                LxLyrics::from_kugou_download(&dl_body)?
            }
            LxCatalogPlatform::Kuwo => {
                let url = self.kuwo_lyric_url()?;
                let body = fetch_public_lyric_json(&url, "https://m.kuwo.cn/", &broker).await?;
                LxLyrics::from_kuwo(&body)?
            }
            LxCatalogPlatform::Migu => {
                let url = self.migu_lyric_url()?;
                let body =
                    fetch_public_lyric_json(&url, "https://music.migu.cn/", &broker).await?;
                LxLyrics::from_migu(&body)?
            }
        };
        if !broker.is_current() {
            return Err(HostError::NetworkPolicy);
        }
        Ok(ResolvedLxLyrics { lyrics, broker })
    }
    fn active_lyric_broker(
        &self,
        store: &Path,
    ) -> Result<std::sync::Arc<super::lx_https::ApprovedHttpsBroker>, HostError> {
        let approved =
            crate::source_store::ApprovedSource::capture_for_selection(store, &self.selection)
                .map_err(|_| HostError::NetworkPolicy)?;
        Ok(std::sync::Arc::new(
            super::lx_https::ApprovedHttpsBroker::from_grant(approved.grant().clone())?,
        ))
    }
    #[cfg(test)]
    fn lyric_broker(
        &self,
        store: &Path,
    ) -> Result<std::sync::Arc<super::lx_https::ApprovedHttpsBroker>, HostError> {
        let broker = self.active_lyric_broker(store)?;
        // No network operation until exact origin authorization was checked.
        broker.validate_media_url(self.netease_lyric_url()?.as_str())?;
        Ok(broker)
    }
    fn netease_lyric_url(&self) -> Result<url::Url, HostError> {
        if self.platform != LxCatalogPlatform::Netease {
            return Err(HostError::Protocol);
        }
        netease_lyric_url_for(&self.track_id)
    }
    fn qq_lyric_url(&self) -> Result<url::Url, HostError> {
        if self.platform != LxCatalogPlatform::Tencent {
            return Err(HostError::Protocol);
        }
        qq_lyric_url_for(&self.track_id)
    }
    fn kugou_lyric_search_url(&self, item: &CatalogItem) -> Result<url::Url, HostError> {
        if self.platform != LxCatalogPlatform::Kugou {
            return Err(HostError::Protocol);
        }
        let Some(CatalogSourceFields::Kugou(fields)) = &self.source_fields else {
            return Err(HostError::Protocol);
        };
        kugou_lyric_search_url_for(&fields.hash, item)
    }
    fn kuwo_lyric_url(&self) -> Result<url::Url, HostError> {
        if self.platform != LxCatalogPlatform::Kuwo {
            return Err(HostError::Protocol);
        }
        kuwo_lyric_url_for(&self.track_id)
    }
    fn migu_lyric_url(&self) -> Result<url::Url, HostError> {
        if self.platform != LxCatalogPlatform::Migu {
            return Err(HostError::Protocol);
        }
        let Some(CatalogSourceFields::Migu(fields)) = &self.source_fields else {
            return Err(HostError::Protocol);
        };
        if !fields.valid() {
            return Err(HostError::Protocol);
        }
        migu_lyric_url_for(&fields.copyright_id)
    }
    fn finish_lyrics(&self, result: ApprovedResult) -> Result<ResolvedLxLyrics, HostError> {
        if !result.broker.bound_to_selection(&self.selection) || !result.broker.is_current() {
            return Err(HostError::NetworkPolicy);
        }
        let lyrics = LxLyrics::from_value(&result.value)?;
        Ok(ResolvedLxLyrics { lyrics, broker: result.broker })
    }

    fn url_cache_key(&self) -> UrlCacheKey {
        UrlCacheKey {
            digest: self.selection.digest().to_owned(),
            activation: format!("{:?}", self.queue_marker()),
            platform: self.platform,
            track_id: self.track_id.clone(),
            quality: self.quality,
        }
    }

    fn lookup_cached_url(&self, store: &Path) -> Option<ResolvedLxMedia> {
        let key = self.url_cache_key();
        let cached_path = {
            let mut guard = URL_CACHE.lock().ok()?;
            let now = std::time::Instant::now();
            guard.retain(|entry| now.duration_since(entry.stored_at) < URL_CACHE_TTL);
            guard
                .iter()
                .find(|entry| entry.key == key)
                .map(|entry| entry.url.clone())
        }?;
        let access = self.capture_access(store);
        if !access.is_authorized() || !access.validate_path(&cached_path) {
            invalidate_url_cache(self);
            return None;
        }
        Some(ResolvedLxMedia {
            path: cached_path,
            access,
        })
    }

    fn store_cached_url(&self, path: &Path) {
        let key = self.url_cache_key();
        if let Ok(mut guard) = URL_CACHE.lock() {
            let now = std::time::Instant::now();
            guard.retain(|entry| {
                entry.key != key && now.duration_since(entry.stored_at) < URL_CACHE_TTL
            });
            if guard.len() >= URL_CACHE_MAX {
                guard.remove(0);
            }
            guard.push(CachedResolvedUrl {
                key,
                url: path.to_path_buf(),
                stored_at: now,
            });
        }
    }

    /// Actual production resolver, never a Linux unsandboxed fallback.
    /// Includes: (1) bounded in-memory URL cache (revalidated against active grant),
    /// (2) hot single-child runtime quality degradation, and (3) cross-platform
    /// auto-fallback (`findMusic` 换源) on the same explicitly selected source.
    pub async fn resolve(
        &self,
        store: &Path,
        item: &CatalogItem,
    ) -> Result<ResolvedLxMedia, HostError> {
        self.resolve_with_alternate(store, item, true).await
    }

    pub async fn resolve_with_alternate(
        &self,
        store: &Path,
        item: &CatalogItem,
        allow_alternate: bool,
    ) -> Result<ResolvedLxMedia, HostError> {
        if let Some(cached) = self.lookup_cached_url(store) {
            return Ok(cached);
        }
        let event = self.music_event(item)?;
        match Session::run_approved_qualities(
            store,
            &self.selection,
            event,
            self.quality.fallback_chain(),
        )
        .await
        {
            Ok(result) => {
                let media = self.finish(result)?;
                self.store_cached_url(&media.path);
                return Ok(media);
            }
            Err(err @ (HostError::NetworkPolicy | HostError::Launch)) => return Err(err),
            Err(primary_err) => {
                if !allow_alternate || item.title.trim().is_empty() {
                    return Err(primary_err);
                }
                if let Ok(media) = self.resolve_alternate(store, item, None).await {
                    self.store_cached_url(&media.path);
                    return Ok(media);
                }
                Err(primary_err)
            }
        }
    }

    async fn resolve_alternate(
        &self,
        store: &Path,
        item: &CatalogItem,
        exact_quality: Option<&str>,
    ) -> Result<ResolvedLxMedia, HostError> {
        let query = format!("{} {}", bounded_text(&item.title), bounded_text(&item.artist))
            .trim()
            .to_owned();
        if query.is_empty() {
            return Err(HostError::Rejected);
        }
        let alt_providers = alternate_providers_for(&self.selection, self.platform);
        if alt_providers.is_empty() {
            return Err(HostError::Rejected);
        }
        let mut set = tokio::task::JoinSet::new();
        for provider in alt_providers {
            let q = query.clone();
            set.spawn(async move {
                tokio::time::timeout(
                    Duration::from_secs(6),
                    super::catalog_search::search(provider, CatalogCategory::Songs, &q, 1),
                )
                .await
                .ok()
                .and_then(|res| res.ok())
            });
        }
        let seed = super::metadata_catalog::Seed {
            title: item.title.clone(),
            artist: item.artist.clone(),
            album: item.album.clone(),
            duration_ms: item.duration_ms,
        };
        let mut candidates: Vec<(u8, CatalogItem)> = Vec::new();
        while let Some(joined) = set.join_next().await {
            let Ok(Some(page)) = joined else { continue };
            for row in page.rows {
                if !catalog_identity_available(&row) {
                    continue;
                }
                if let Some(q) = exact_quality
                    && !catalog_quality_available(&row, q)
                {
                    continue;
                }
                if let (Some(a), Some(b)) = (item.duration_ms.filter(|&d| d > 0), row.duration_ms.filter(|&d| d > 0))
                    && a.abs_diff(b) > 10_000
                {
                    continue;
                }
                let song = super::metadata_catalog::Song {
                    provider: super::metadata_catalog::Provider::All,
                    id: row.id.clone(),
                    title: row.title.clone(),
                    artist: row.artist.clone(),
                    album: row.album.clone(),
                    duration_ms: row.duration_ms,
                    cover: None,
                    year: None,
                    track_number: None,
                    disc_number: None,
                    genre: None,
                    album_artist: None,
                };
                let score = super::metadata_catalog::score(&seed, &song);
                if score >= 72 {
                    candidates.push((score, row));
                }
            }
        }
        candidates.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        for (score, candidate) in candidates.into_iter().take(2) {
            let Ok(alt_key) =
                AuthorizedLxTrack::from_catalog(self.selection.clone(), &candidate, self.quality)
            else {
                continue;
            };
            let Ok(mut alt_event) = alt_key.music_event(&candidate) else {
                continue;
            };
            let result = if let Some(q) = exact_quality {
                alt_event["info"]["type"] = json!(q);
                Session::run_approved_exact(store, &self.selection, alt_event).await
            } else {
                Session::run_approved_qualities(
                    store,
                    &self.selection,
                    alt_event,
                    self.quality.fallback_chain(),
                )
                .await
            };
            if let Ok(approved) = result
                && let Ok(media) = self.finish(approved)
            {
                tracing::info!(
                    from = self.platform.id(),
                    to = candidate.provider.id(),
                    score,
                    "LX auto-fallback resolved track from alternate platform"
                );
                return Ok(media);
            }
        }
        Err(HostError::Rejected)
    }

    /// Revalidate the requested specification in the exact newly initialized
    /// child. No alternate source or implicit quality fallback is allowed.
    pub async fn resolve_download(
        &self, store: &Path, item: &CatalogItem, quality: &str,
    ) -> Result<ResolvedLxMedia, HostError> {
        self.resolve_download_with_alternate(store, item, quality, false).await
    }

    /// Download resolver honoring the `download.try_alternate_source` setting:
    /// always enforces the exact requested quality (never silently downgrades
    /// FLAC to lossy), optionally trying a matched alternate platform within
    /// the same explicitly selected LX source.
    pub async fn resolve_download_with_alternate(
        &self,
        store: &Path,
        item: &CatalogItem,
        quality: &str,
        allow_alternate: bool,
    ) -> Result<ResolvedLxMedia, HostError> {
        if !matches!(quality, "128k" | "192k" | "320k" | "flac") {
            return Err(HostError::Rejected);
        }
        if catalog_quality_available(item, quality) {
            let mut event = self.music_event(item)?;
            event["info"]["type"] = json!(quality);
            match Session::run_approved_exact(store, &self.selection, event).await {
                Ok(result) => return self.finish(result),
                Err(err @ (HostError::NetworkPolicy | HostError::Launch)) => return Err(err),
                Err(_) if allow_alternate && !item.title.trim().is_empty() => {}
                Err(err) => return Err(err),
            }
        } else if !allow_alternate || item.title.trim().is_empty() {
            return Err(HostError::Rejected);
        }
        self.resolve_alternate(store, item, Some(quality)).await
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

// Bounded in-memory resolved media URL cache (cleared on source change/error).
#[derive(Clone, PartialEq, Eq, Hash)]
struct UrlCacheKey {
    digest: String,
    activation: String,
    platform: LxCatalogPlatform,
    track_id: String,
    quality: LxQuality,
}
struct CachedResolvedUrl {
    key: UrlCacheKey,
    url: PathBuf,
    stored_at: std::time::Instant,
}
const URL_CACHE_MAX: usize = 64;
const URL_CACHE_TTL: Duration = Duration::from_secs(10 * 60);
static URL_CACHE: std::sync::Mutex<Vec<CachedResolvedUrl>> = std::sync::Mutex::new(Vec::new());

pub fn clear_url_cache() {
    if let Ok(mut guard) = URL_CACHE.lock() {
        guard.clear();
    }
}

pub fn invalidate_url_cache(track: &AuthorizedLxTrack) {
    if let Ok(mut guard) = URL_CACHE.lock() {
        guard.retain(|entry| {
            !(entry.key.digest == track.selection.digest()
                && entry.key.platform == track.platform
                && entry.key.track_id == track.track_id)
        });
    }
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
static LAST_PROBE_MESSAGE: std::sync::Mutex<Option<(String, String)>> =
    std::sync::Mutex::new(None);

pub fn forget_probe() {
    clear_url_cache();
    if let Ok(mut probe) = PROBE.lock() {
        *probe = None;
    }
    if let Ok(mut err) = LAST_PROBE_ERROR.lock() {
        *err = None;
    }
    if let Ok(mut msg) = LAST_PROBE_MESSAGE.lock() {
        *msg = None;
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
    if let Ok(mut msg) = LAST_PROBE_MESSAGE.lock() {
        *msg = None;
    }
    true
}
/// Record only the bounded `HostError` variant (and optional sanitized
/// `init_failed` reason from `lx.send('inited', { status: false, message })`)
/// for the attempted digest so Settings can explain why connect failed without
/// exposing any script text, URLs, or credentials.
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
        *last = Some((digest.clone(), error));
    }
    let init_msg = super::lx_host::take_last_init_message();
    if let Ok(mut slot) = LAST_PROBE_MESSAGE.lock() {
        *slot = init_msg.map(|m| (digest, m));
    }
}
pub fn probe_init_message_for_digest(digest: &str) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let guard = LAST_PROBE_MESSAGE.lock().ok()?;
    let (failed_digest, message) = guard.as_ref()?;
    (failed_digest == digest).then(|| message.clone())
}
fn alternate_providers_for(
    selection: &SourceSelection,
    exclude: LxCatalogPlatform,
) -> Vec<CatalogProvider> {
    const PRIORITY: [CatalogProvider; 5] = [
        CatalogProvider::Netease,
        CatalogProvider::Tencent,
        CatalogProvider::Kuwo,
        CatalogProvider::Kugou,
        CatalogProvider::Migu,
    ];
    let Ok(guard) = PROBE.lock() else {
        return Vec::new();
    };
    let Some(probe) = guard.as_ref().filter(|p| &p.selection == selection) else {
        return Vec::new();
    };
    PRIORITY
        .into_iter()
        .filter(|&provider| {
            LxCatalogPlatform::from_catalog(provider) != Some(exclude)
                && supports(&probe.declarations, provider)
        })
        .take(3)
        .collect()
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
        && source.qualities.iter().any(|quality| matches!(quality.as_str(), "flac" | "320k" | "192k" | "128k" | "flac24bit" | "hires" | "atmos" | "master")))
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
pub fn probe_supports_pic(key: &AuthorizedLxTrack) -> bool {
    cfg!(windows) && PROBE.lock().ok().and_then(|p| p.as_ref().map(|p|
        &p.selection == key.selection() &&
        p.declarations.iter().any(|d| d.platform == key.platform().id()
            && d.actions.iter().any(|action| action == "pic"))
    )).unwrap_or(false)
}
fn probe_matches_play(key: &AuthorizedLxTrack) -> bool {
    let provider = key.platform().catalog_provider();
    cfg!(windows) && PROBE.lock().ok().and_then(|p| p.as_ref().map(|p|
        &p.selection == key.selection() && supports(&p.declarations, provider)
    )).unwrap_or(false)
}
const fn has_builtin_lyric_fallback(platform: LxCatalogPlatform) -> bool {
    matches!(
        platform,
        LxCatalogPlatform::Netease
            | LxCatalogPlatform::Tencent
            | LxCatalogPlatform::Kugou
            | LxCatalogPlatform::Kuwo
            | LxCatalogPlatform::Migu
    )
}
pub fn can_request_lyrics(key: &AuthorizedLxTrack) -> bool {
    probe_supports_lyrics(key)
        || (has_builtin_lyric_fallback(key.platform()) && probe_matches_play(key))
}
/// Display-only availability for the original cross-provider match dialog.
/// Never authorizes a network request; click must capture exact selection.
pub fn lyric_match_probe_available() -> bool {
    cfg!(windows)
        && PROBE
            .lock()
            .ok()
            .and_then(|p| {
                p.as_ref().map(|p| {
                    p.declarations.iter().any(|d| {
                        matches!(d.platform.as_str(), "kw" | "wy" | "kg" | "mg" | "tx")
                            && d.actions.iter().any(|a| a == "lyric")
                    }) || [
                        CatalogProvider::Netease,
                        CatalogProvider::Tencent,
                        CatalogProvider::Kugou,
                        CatalogProvider::Kuwo,
                        CatalogProvider::Migu,
                    ]
                    .into_iter()
                    .any(|provider| supports(&p.declarations, provider))
                })
            })
            .unwrap_or(false)
}
/// Capture only a freshly verified selected session that may resolve lyrics.
/// This is read-only and does not perform a media or lyric request.
pub fn selection_for_lyrics(provider: CatalogProvider) -> Option<SourceSelection> {
    let platform = LxCatalogPlatform::from_catalog(provider)?;
    if !cfg!(windows) {
        return None;
    }
    let selection = {
        let guard = PROBE.lock().ok()?;
        let probe = guard.as_ref()?;
        let declared = probe.declarations.iter().any(|source| {
            source.platform == provider.id() && source.actions.iter().any(|action| action == "lyric")
        });
        let fallback =
            has_builtin_lyric_fallback(platform) && supports(&probe.declarations, provider);
        if !declared && !fallback {
            return None;
        }
        probe.selection.clone()
    };
    (crate::source_store::current_selection(&crate::source_store::profile_store())
        .ok()
        .flatten()
        .as_ref()
        == Some(&selection))
    .then_some(selection)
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
    /// when authentic YRC exists, otherwise prefer ordinary LRC variants and
    /// fall back to `ytlrc`/`yromalrc` when `tlyric`/`romalrc` are absent.
    fn from_netease(value: &Value) -> Result<Self, HostError> {
        if value["code"] != 200 {
            return Err(HostError::Rejected);
        }
        let track = |key: &str| {
            value[key]["lyric"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };
        let raw_yrc = value["yrc"]["lyric"]
            .as_str()
            .map(|s| s.trim_matches(['\r', '\n']))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("");
        if raw_yrc.len() > 256 * 1024 {
            return Err(HostError::Limit);
        }
        let words = netease_words_to_lx(raw_yrc);
        let has_words = words.is_some();
        let aux = |timed: &str, ordinary: &str| {
            if has_words {
                track(timed).or_else(|| track(ordinary))
            } else {
                track(ordinary).or_else(|| track(timed))
            }
        };
        Self::from_value(&json!({
            "lyric": track("lrc").unwrap_or(""),
            "lxlyric": words,
            "tlyric": aux("ytlrc", "tlyric"),
            "rlyric": aux("yromalrc", "romalrc")
        }))
    }

    fn from_qq(value: &Value) -> Result<Self, HostError> {
        if value
            .get("code")
            .and_then(Value::as_i64)
            .is_some_and(|c| c != 0)
            || value
                .get("retcode")
                .and_then(Value::as_i64)
                .is_some_and(|c| c != 0)
        {
            return Err(HostError::Rejected);
        }
        let lyric = value["lyric"]
            .as_str()
            .and_then(decode_qq_lyric_field)
            .ok_or(HostError::Rejected)?;
        let trans = value["trans"]
            .as_str()
            .and_then(decode_qq_lyric_field)
            .and_then(|s| strip_qq_placeholder_trans(&s));
        Self::from_value(&json!({
            "lyric": lyric,
            "tlyric": trans,
        }))
    }

    fn from_kugou_download(value: &Value) -> Result<Self, HostError> {
        let encoded = value["content"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(HostError::Rejected)?;
        if encoded.len() > 700 * 1024 {
            return Err(HostError::Limit);
        }
        use base64::{Engine, engine::general_purpose::STANDARD};
        let bytes = STANDARD.decode(encoded).map_err(|_| HostError::Rejected)?;
        if let Some(plain) = crate::media::text::decrypt_krc_bytes(&bytes) {
            return krc_to_lx_lyrics(&plain);
        }
        if !bytes.contains(&0)
            && let Ok(text) = std::str::from_utf8(&bytes)
        {
            let clean = text.trim_start_matches('\u{feff}');
            if !clean.trim().is_empty() {
                return Self::from_value(&json!({ "lyric": clean }));
            }
        }
        Err(HostError::Rejected)
    }

    fn from_kuwo(value: &Value) -> Result<Self, HostError> {
        use std::fmt::Write;
        if value
            .get("status")
            .and_then(Value::as_i64)
            .is_some_and(|s| s != 200)
        {
            return Err(HostError::Rejected);
        }
        let list = value
            .pointer("/data/lrclist")
            .and_then(Value::as_array)
            .ok_or(HostError::Rejected)?;
        if list.is_empty() {
            return Err(HostError::Rejected);
        }
        if list.len() > 4096 {
            return Err(HostError::Limit);
        }
        let mut out = String::new();
        for entry in list {
            let secs = entry["time"].as_f64().or_else(|| {
                entry["time"]
                    .as_str()
                    .and_then(|s| s.trim().parse::<f64>().ok())
            });
            let Some(secs) = secs.filter(|s| s.is_finite() && *s >= 0.0 && *s < 86_400.0) else {
                continue;
            };
            let ms = (secs * 1000.0).round() as u64;
            let raw_text = entry["lineLyric"].as_str().unwrap_or("");
            let decoded = decode_html_entities(raw_text);
            let single_line = decoded.replace(['\r', '\n'], " ");
            let _ = writeln!(
                &mut out,
                "[{:02}:{:02}.{:03}]{}",
                ms / 60_000,
                ms / 1000 % 60,
                ms % 1000,
                single_line.trim()
            );
            if out.len() > 256 * 1024 {
                return Err(HostError::Limit);
            }
        }
        if out.is_empty() {
            return Err(HostError::Rejected);
        }
        Self::from_value(&json!({ "lyric": out }))
    }

    fn from_migu(value: &Value) -> Result<Self, HostError> {
        if let Some(code) = value.get("returnCode").and_then(Value::as_str)
            && code != "000000"
        {
            return Err(HostError::Rejected);
        }
        let lyric = value["lyric"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(HostError::Rejected)?;
        let translated = value["translatedLyric"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        Self::from_value(&json!({
            "lyric": lyric,
            "tlyric": translated,
        }))
    }
}

const MAX_LYRIC_HTTP_BYTES: usize = 1024 * 1024;
const LYRIC_HTTP_TIMEOUT: Duration = Duration::from_secs(10);

fn netease_lyric_url_for(track_id: &str) -> Result<url::Url, HostError> {
    if !valid_id(track_id) {
        return Err(HostError::Protocol);
    }
    let mut url =
        url::Url::parse("https://music.163.com/api/song/lyric").expect("fixed HTTPS URL");
    url.query_pairs_mut()
        .append_pair("os", "pc")
        .append_pair("id", track_id)
        .append_pair("lv", "-1")
        .append_pair("tv", "-1")
        .append_pair("rv", "-1")
        .append_pair("yv", "-1")
        .append_pair("ytv", "-1")
        .append_pair("yrv", "-1");
    Ok(url)
}

fn qq_lyric_url_for(track_id: &str) -> Result<url::Url, HostError> {
    if !crate::catalog_fields::qq_mid(track_id) {
        return Err(HostError::Protocol);
    }
    let mut url = url::Url::parse("https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg")
        .expect("fixed HTTPS URL");
    url.query_pairs_mut()
        .append_pair("songmid", track_id)
        .append_pair("format", "json")
        .append_pair("nobase64", "1")
        .append_pair("g_tk", "5381");
    Ok(url)
}

fn kugou_lyric_search_url_for(hash: &str, item: &CatalogItem) -> Result<url::Url, HostError> {
    if !crate::catalog_fields::kugou_hash(hash) {
        return Err(HostError::Protocol);
    }
    let mut url = url::Url::parse("https://krcs.kugou.com/search").expect("fixed HTTPS URL");
    url.query_pairs_mut()
        .append_pair("ver", "1")
        .append_pair("man", "yes")
        .append_pair("client", "mobi")
        .append_pair("hash", hash);
    if let Some(dur) = item.duration_ms.filter(|&d| d > 0) {
        url.query_pairs_mut()
            .append_pair("duration", &dur.to_string());
    }
    let keyword = format!("{} - {}", bounded_text(&item.artist), bounded_text(&item.title));
    let keyword = keyword.trim().trim_matches('-').trim();
    if !keyword.is_empty() {
        url.query_pairs_mut().append_pair("keyword", keyword);
    }
    Ok(url)
}

fn kuwo_lyric_url_for(track_id: &str) -> Result<url::Url, HostError> {
    if !valid_id(track_id) {
        return Err(HostError::Protocol);
    }
    let mut url = url::Url::parse("https://m.kuwo.cn/newh5/singles/songinfoandlrc")
        .expect("fixed HTTPS URL");
    url.query_pairs_mut()
        .append_pair("musicId", track_id)
        .append_pair("httpsStatus", "1");
    Ok(url)
}

fn migu_lyric_url_for(copyright_id: &str) -> Result<url::Url, HostError> {
    if !(6..=32).contains(&copyright_id.len())
        || !copyright_id.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Err(HostError::Protocol);
    }
    let mut url = url::Url::parse("https://music.migu.cn/v3/api/music/audioPlayer/getLyric")
        .expect("fixed HTTPS URL");
    url.query_pairs_mut()
        .append_pair("copyrightId", copyright_id);
    Ok(url)
}

fn parse_lyric_json_bytes(raw: &[u8]) -> Result<Value, HostError> {
    let trimmed = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw);
    let text = std::str::from_utf8(trimmed)
        .map_err(|_| HostError::Rejected)?
        .trim();
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        return Ok(value);
    }
    // Defensive unwrap if a QQ endpoint returns JSONP callback wrapping.
    if let Some(inner) = text
        .strip_prefix("MusicJsonCallback(")
        .and_then(|s| s.strip_suffix(");").or_else(|| s.strip_suffix(')')))
    {
        return serde_json::from_str::<Value>(inner.trim()).map_err(|_| HostError::Rejected);
    }
    Err(HostError::Rejected)
}

async fn fetch_public_catalog_lyric_json(url: &url::Url, referer: &str) -> Result<Value, HostError> {
    let client = super::catalog_search::client().map_err(|_| HostError::Rejected)?;
    tokio::time::timeout(LYRIC_HTTP_TIMEOUT, async {
        let mut response = client
            .get(url.clone())
            .header("Referer", referer)
            .header("Accept", "application/json")
            .header(
                "User-Agent",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            )
            .send()
            .await
            .map_err(|_| HostError::Rejected)?;
        if !response.status().is_success() {
            return Err(HostError::Rejected);
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_LYRIC_HTTP_BYTES as u64)
        {
            return Err(HostError::Limit);
        }
        let mut raw = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| HostError::Rejected)? {
            if raw.len().saturating_add(chunk.len()) > MAX_LYRIC_HTTP_BYTES {
                return Err(HostError::Limit);
            }
            raw.extend_from_slice(&chunk);
        }
        parse_lyric_json_bytes(&raw)
    })
    .await
    .map_err(|_| HostError::Timeout)?
}

/// Public lyric lookup for the metadata/lyric matching dialogs (MusicTag-style)
/// without requiring an active LX playback script. Queries only compiled-in
/// public HTTPS lyric endpoints using the catalog client (no media URLs, no
/// cookies, no user scripts).
pub async fn fetch_public_lyrics(item: &CatalogItem) -> Result<LxLyrics, HostError> {
    if item.category != CatalogCategory::Songs {
        return Err(HostError::Protocol);
    }
    match item.provider {
        CatalogProvider::Netease => {
            let url = netease_lyric_url_for(&item.id)?;
            let body = fetch_public_catalog_lyric_json(&url, "https://music.163.com/").await?;
            LxLyrics::from_netease(&body)
        }
        CatalogProvider::Tencent => {
            let url = qq_lyric_url_for(&item.id)?;
            let body = fetch_public_catalog_lyric_json(&url, "https://y.qq.com/").await?;
            LxLyrics::from_qq(&body)
        }
        CatalogProvider::Kugou => {
            let Some(CatalogSourceFields::Kugou(fields)) = &item.source_fields else {
                return Err(HostError::Protocol);
            };
            let search_url = kugou_lyric_search_url_for(&fields.hash, item)?;
            let search_body =
                fetch_public_catalog_lyric_json(&search_url, "https://www.kugou.com/").await?;
            let (id, accesskey) = kugou_pick_candidate(&search_body)?;
            let dl_url = kugou_lyric_download_url(&id, &accesskey)?;
            let dl_body =
                fetch_public_catalog_lyric_json(&dl_url, "https://www.kugou.com/").await?;
            LxLyrics::from_kugou_download(&dl_body)
        }
        CatalogProvider::Kuwo => {
            let url = kuwo_lyric_url_for(&item.id)?;
            let body = fetch_public_catalog_lyric_json(&url, "https://m.kuwo.cn/").await?;
            LxLyrics::from_kuwo(&body)
        }
        CatalogProvider::Migu => {
            let Some(CatalogSourceFields::Migu(fields)) = &item.source_fields else {
                return Err(HostError::Protocol);
            };
            let url = migu_lyric_url_for(&fields.copyright_id)?;
            let body = fetch_public_catalog_lyric_json(&url, "https://music.migu.cn/").await?;
            LxLyrics::from_migu(&body)
        }
        CatalogProvider::Bilibili => Err(HostError::Rejected),
    }
}

/// Bounded, DNS-pinned public HTTPS GET for built-in provider lyric fallbacks.
/// Enforces active source grant + broker origin/SSRF policy before and after
/// the network request and never logs URLs, headers, or response bodies.
async fn fetch_public_lyric_json(
    url: &url::Url,
    referer: &str,
    broker: &super::lx_https::ApprovedHttpsBroker,
) -> Result<Value, HostError> {
    broker.validate_media_url(url.as_str())?;
    tokio::time::timeout(LYRIC_HTTP_TIMEOUT, async {
        let client = super::lx_https::pinned_public_http(url, Some(LYRIC_HTTP_TIMEOUT)).await?;
        if !broker.is_current() {
            return Err(HostError::NetworkPolicy);
        }
        let mut response = client
            .get(url.clone())
            .header("Referer", referer)
            .header("Accept", "application/json")
            .header(
                "User-Agent",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            )
            .send()
            .await
            .map_err(|_| HostError::Rejected)?;
        if !response.status().is_success() {
            return Err(HostError::Rejected);
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_LYRIC_HTTP_BYTES as u64)
        {
            return Err(HostError::Limit);
        }
        let mut raw = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| HostError::Rejected)? {
            if raw.len().saturating_add(chunk.len()) > MAX_LYRIC_HTTP_BYTES {
                return Err(HostError::Limit);
            }
            raw.extend_from_slice(&chunk);
        }
        if !broker.is_current() {
            return Err(HostError::NetworkPolicy);
        }
        parse_lyric_json_bytes(&raw)
    })
    .await
    .map_err(|_| HostError::Timeout)?
}

fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let Some(semi) = after.find(';').filter(|&i| i <= 16) else {
            out.push('&');
            rest = after;
            continue;
        };
        let entity = &after[..semi];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => entity.strip_prefix('#').and_then(|num| {
                let code = if let Some(hex) =
                    num.strip_prefix('x').or_else(|| num.strip_prefix('X'))
                {
                    u32::from_str_radix(hex, 16).ok()?
                } else {
                    num.parse::<u32>().ok()?
                };
                char::from_u32(code)
            }),
        };
        if let Some(ch) = decoded {
            out.push(ch);
            rest = &after[semi + 1..];
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn decode_qq_lyric_field(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 512 * 1024 {
        return None;
    }
    let decoded_base64;
    let source = if !trimmed.contains('[') && !trimmed.contains('\n') {
        use base64::{Engine, engine::general_purpose::STANDARD};
        if let Ok(bytes) = STANDARD.decode(trimmed)
            && let Ok(text) = String::from_utf8(bytes)
            && text.contains('[')
        {
            decoded_base64 = text;
            decoded_base64.as_str()
        } else {
            trimmed
        }
    } else {
        trimmed
    };
    let text = decode_html_entities(source);
    (!text.trim().is_empty()).then_some(text)
}

fn strip_qq_placeholder_trans(trans: &str) -> Option<String> {
    let mut out = String::with_capacity(trans.len());
    for line in trans.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((_, body)) = trimmed.strip_prefix('[').and_then(|s| s.split_once(']'))
            && body.trim() == "//"
        {
            continue;
        }
        out.push_str(trimmed);
        out.push('\n');
    }
    (!out.is_empty()).then_some(out)
}

fn kugou_pick_candidate(search_body: &Value) -> Result<(String, String), HostError> {
    let candidates = search_body["candidates"]
        .as_array()
        .ok_or(HostError::Rejected)?;
    let mut best: Option<((bool, i64), String, String)> = None;
    for candidate in candidates.iter().take(32) {
        let id = candidate["id"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| candidate["id"].as_u64().map(|n| n.to_string()));
        let accesskey = candidate["accesskey"].as_str().map(str::to_owned);
        let (Some(id), Some(accesskey)) = (id, accesskey) else {
            continue;
        };
        if id.is_empty()
            || id.len() > 64
            || !id.bytes().all(|b| b.is_ascii_alphanumeric())
            || accesskey.is_empty()
            || accesskey.len() > 128
            || !accesskey.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            continue;
        }
        let is_krc = candidate["krctype"].as_i64() == Some(2);
        let score = candidate["score"].as_i64().unwrap_or(0);
        let rank = (is_krc, score);
        if best.as_ref().is_none_or(|(best_rank, _, _)| rank > *best_rank) {
            best = Some((rank, id, accesskey));
        }
    }
    best.map(|(_, id, accesskey)| (id, accesskey))
        .ok_or(HostError::Rejected)
}

fn kugou_lyric_download_url(id: &str, accesskey: &str) -> Result<url::Url, HostError> {
    if id.is_empty()
        || id.len() > 64
        || !id.bytes().all(|b| b.is_ascii_alphanumeric())
        || accesskey.is_empty()
        || accesskey.len() > 128
        || !accesskey.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Err(HostError::Protocol);
    }
    let mut url = url::Url::parse("https://lyrics.kugou.com/download").expect("fixed HTTPS URL");
    url.query_pairs_mut()
        .append_pair("ver", "1")
        .append_pair("client", "pc")
        .append_pair("id", id)
        .append_pair("accesskey", accesskey)
        .append_pair("fmt", "krc")
        .append_pair("charset", "utf8");
    Ok(url)
}

fn parse_krc_word_tag(s: &str) -> Option<(u64, u64, usize)> {
    let after_lt = s.strip_prefix('<')?;
    let close = after_lt.find('>')?;
    let inside = &after_lt[..close];
    let mut parts = inside.split(',');
    let offset: i64 = parts.next()?.trim().parse().ok()?;
    let dur: i64 = parts.next()?.trim().parse().ok()?;
    let _third: i64 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((offset.max(0) as u64, dur.max(0) as u64, close + 2))
}

fn find_next_krc_word_tag(s: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find('<') {
        let pos = offset + rel;
        if parse_krc_word_tag(&s[pos..]).is_some() {
            return Some(pos);
        }
        offset = pos + 1;
    }
    None
}

fn decode_krc_language(encoded: &str) -> (Option<Vec<String>>, Option<Vec<String>>) {
    use base64::{Engine, engine::general_purpose::STANDARD};
    #[derive(Deserialize)]
    struct KrcLang {
        content: Vec<KrcLangSection>,
    }
    #[derive(Deserialize)]
    struct KrcLangSection {
        #[serde(rename = "type")]
        kind: i32,
        #[serde(rename = "lyricContent")]
        lyric_content: Vec<Vec<String>>,
    }
    let Ok(bytes) = STANDARD.decode(encoded.trim()) else {
        return (None, None);
    };
    let Ok(parsed) = serde_json::from_slice::<KrcLang>(&bytes) else {
        return (None, None);
    };
    let (mut translations, mut romanizations) = (None, None);
    for section in parsed.content {
        let joined: Vec<String> = section
            .lyric_content
            .into_iter()
            .map(|parts| parts.concat())
            .collect();
        match section.kind {
            1 => translations = Some(joined),
            0 => romanizations = Some(joined),
            _ => {}
        }
    }
    (translations, romanizations)
}

/// Converts decrypted KuGou KRC plaintext (`[start,dur]<offset,dur,0>word` +
/// optional `[language:...]` block) into bounded `LxLyrics` (`lxlyric`, `lyric`,
/// `tlyric`, `rlyric`).
fn krc_to_lx_lyrics(plain: &str) -> Result<LxLyrics, HostError> {
    use std::fmt::Write;
    let plain = plain.strip_prefix('\u{feff}').unwrap_or(plain);
    if plain.lines().count() > 4096 {
        return Err(HostError::Limit);
    }
    let (mut translations, mut romanizations) = (None, None);
    for raw_line in plain.lines() {
        let trimmed = raw_line.trim();
        if let Some(encoded) = trimmed
            .strip_prefix("[language:")
            .and_then(|s| s.strip_suffix(']'))
        {
            let (t, r) = decode_krc_language(encoded);
            if t.is_some() {
                translations = t;
            }
            if r.is_some() {
                romanizations = r;
            }
        }
    }

    let mut lyric = String::new();
    let mut lxlyric = String::new();
    let mut tlyric = String::new();
    let mut rlyric = String::new();
    let mut line_index = 0usize;
    let mut has_words = false;

    for raw_line in plain.lines() {
        let line = raw_line.trim_end_matches(['\r', '\n']).trim_start();
        let Some((head, body)) = line.strip_prefix('[').and_then(|s| s.split_once(']')) else {
            continue;
        };
        let Some((start_str, dur_str)) = head.split_once(',') else {
            continue;
        };
        let (Ok(start_i64), Ok(_dur_i64)) = (
            start_str.trim().parse::<i64>(),
            dur_str.trim().parse::<i64>(),
        ) else {
            continue;
        };
        let start = start_i64.max(0) as u64;
        let stamp = format!(
            "[{:02}:{:02}.{:03}]",
            start / 60_000,
            start / 1000 % 60,
            start % 1000
        );

        let mut plain_line = String::with_capacity(body.len());
        let mut lx_line = String::with_capacity(body.len());
        let mut line_has_words = false;
        let mut prev_offset = 0u64;
        let mut rest = body;
        while let Some(pos) = find_next_krc_word_tag(rest) {
            let prefix = &rest[..pos];
            if !prefix.is_empty() {
                plain_line.push_str(prefix);
                let _ = write!(&mut lx_line, "<{prev_offset},0>{prefix}");
            }
            let (raw_offset, dur, consumed) =
                parse_krc_word_tag(&rest[pos..]).expect("validated KRC tag");
            let tail = &rest[pos + consumed..];
            let end = find_next_krc_word_tag(tail).unwrap_or(tail.len());
            let word = &tail[..end];
            rest = &tail[end..];
            if word.is_empty() {
                continue;
            }
            let offset = raw_offset.max(prev_offset);
            plain_line.push_str(word);
            let _ = write!(&mut lx_line, "<{offset},{dur}>{word}");
            prev_offset = offset;
            line_has_words = true;
        }
        if !rest.is_empty() {
            plain_line.push_str(rest);
        }
        has_words |= line_has_words;

        lyric.push_str(&stamp);
        lyric.push_str(plain_line.trim());
        lyric.push('\n');

        lxlyric.push_str(&stamp);
        if line_has_words {
            lxlyric.push_str(&lx_line);
        } else {
            lxlyric.push_str(plain_line.trim());
        }
        lxlyric.push('\n');

        if let Some(trans) = translations
            .as_ref()
            .and_then(|list| list.get(line_index))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            tlyric.push_str(&stamp);
            tlyric.push_str(trans);
            tlyric.push('\n');
        }
        if let Some(roma) = romanizations
            .as_ref()
            .and_then(|list| list.get(line_index))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            rlyric.push_str(&stamp);
            rlyric.push_str(roma);
            rlyric.push('\n');
        }
        line_index += 1;
        if lyric.len() + lxlyric.len() + tlyric.len() + rlyric.len() > 256 * 1024 {
            return Err(HostError::Limit);
        }
    }

    if line_index == 0 {
        return Err(HostError::Rejected);
    }
    LxLyrics::from_value(&json!({
        "lyric": lyric,
        "lxlyric": has_words.then_some(lxlyric),
        "tlyric": (!tlyric.is_empty()).then_some(tlyric),
        "rlyric": (!rlyric.is_empty()).then_some(rlyric),
    }))
}

// Exact absolute-to-line-relative adapter, following original
// neteaseWordLyrics. Accepts signed YRC tuples (such as `-1` in the 3rd field
// or negative offsets) safely without leaking raw tuple text.
fn netease_words_to_lx(raw: &str) -> Option<String> {
    use std::fmt::Write;
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut out = String::new();
    let mut timed = false;
    if raw.lines().count() > 4096 {
        return None;
    }
    for raw_line in raw.lines() {
        let line = raw_line.trim_end_matches('\r');
        let Some((head, body)) = line
            .trim_start()
            .strip_prefix('[')
            .and_then(|s| s.split_once(']'))
        else {
            continue;
        };
        let Some((start_str, duration_str)) = head.split_once(',') else {
            continue;
        };
        let (Ok(start_i64), Ok(_duration_i64)) = (
            start_str.trim().parse::<i64>(),
            duration_str.trim().parse::<i64>(),
        ) else {
            continue;
        };
        let start = start_i64.max(0) as u64;
        write!(
            &mut out,
            "[{:02}:{:02}.{:03}]",
            start / 60000,
            start / 1000 % 60,
            start % 1000
        )
        .ok()?;
        let mut rest = body;
        while let Some((before, after)) = rest.split_once('(') {
            out.push_str(before);
            let Some((tag, tail)) = after.split_once(')') else {
                out.push('(');
                out.push_str(after);
                rest = "";
                break;
            };
            let mut parts = tag.split(',');
            let parsed = (
                parts.next().and_then(|x| x.trim().parse::<i64>().ok()),
                parts.next().and_then(|x| x.trim().parse::<i64>().ok()),
                parts.next().and_then(|x| x.trim().parse::<i64>().ok()),
                parts.next(),
            );
            if let (Some(absolute), Some(length), Some(_), None) = parsed {
                let rel = absolute.saturating_sub(start_i64).max(0) as u64;
                let dur = length.max(0) as u64;
                write!(&mut out, "<{rel},{dur}>").ok()?;
                timed = true;
                rest = tail;
            } else if tag.contains('(') {
                // An unclosed literal `(` precedes a real tuple later on the line.
                out.push('(');
                rest = after;
            } else {
                out.push('(');
                out.push_str(tag);
                out.push(')');
                rest = tail;
            }
            if out.len() > 256 * 1024 {
                return None;
            }
        }
        out.push_str(rest);
        out.push('\n');
        if out.len() > 256 * 1024 {
            return None;
        }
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
        assert_eq!(url.query_pairs().find(|(k,_)| k=="os").unwrap().1, "pc");
        assert_eq!(url.query_pairs().find(|(k,_)| k=="id").unwrap().1, item.id);
        assert_eq!(url.query_pairs().find(|(k,_)| k=="ytv").unwrap().1, "-1");
        assert_eq!(url.query_pairs().find(|(k,_)| k=="yrv").unwrap().1, "-1");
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
        // Falls back to ytlrc/yromalrc when ordinary tlyric/romalrc are absent.
        let aux_fallback = LxLyrics::from_netease(&json!({
            "code": 200,
            "lrc": {"lyric": "[00:01.000]A"},
            "ytlrc": {"lyric": "[00:01.000]yt-only"},
            "yromalrc": {"lyric": "[00:01.000]yr-only"}
        }))
        .unwrap();
        assert_eq!(aux_fallback.translation.as_deref(), Some("[00:01.000]yt-only"));
        assert_eq!(aux_fallback.romanization.as_deref(), Some("[00:01.000]yr-only"));
        assert!(LxLyrics::from_netease(&json!({"code":403})).is_err());
    }

    #[test]
    fn netease_yrc_handles_negative_tuples_trailing_spaces_and_literal_parens() {
        let raw = "\u{feff}{\"t\":0,\"c\":[{\"tx\":\"作词: X\"}]}\n\
[1000,600](1000,120,-1)Hello (note) (980,-5,-1)a (b(1200,80,-1)world(1280,40,0) \n";
        let lx = netease_words_to_lx(raw).unwrap();
        assert_eq!(
            lx,
            "[00:01.000]<0,120>Hello (note) <0,0>a (b<200,80>world<280,40> \n"
        );
    }

    #[test]
    fn builtin_qq_kugou_kuwo_migu_lyric_urls_and_parsers() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let (_root, selection) = selected();

        // QQ (tx)
        let mut qq_item = track(CatalogProvider::Tencent);
        qq_item.id = "0039MnYb0qxYhV".into();
        qq_item.source_fields = Some(CatalogSourceFields::Qq(crate::catalog_fields::QqFields {
            song_mid: qq_item.id.clone(),
            song_id: 97773,
            media_mid: "0039MnYb0qxYhV".into(),
            quality_sizes: [100, 200, 300, 0],
        }));
        let qq_key = AuthorizedLxTrack::from_catalog(selection.clone(), &qq_item, LxQuality::Lossless).unwrap();
        let qq_url = qq_key.qq_lyric_url().unwrap();
        assert_eq!(qq_url.host_str(), Some("c.y.qq.com"));
        assert_eq!(qq_url.query_pairs().find(|(k, _)| k == "songmid").unwrap().1, "0039MnYb0qxYhV");
        let qq_parsed = LxLyrics::from_qq(&json!({
            "retcode": 0,
            "code": 0,
            "lyric": "[00:01.00]I&apos;m &amp; you&#10;[00:02.00]Don&#x27;t go",
            "trans": "[00:01.00]//&#10;[00:02.00]别走"
        }))
        .unwrap();
        assert_eq!(qq_parsed.lyric, "[00:01.00]I'm & you\n[00:02.00]Don't go");
        assert_eq!(qq_parsed.translation.as_deref(), Some("[00:02.00]别走\n"));
        // Base64 fallback if QQ omits nobase64 handling
        let qq_b64 = LxLyrics::from_qq(&json!({
            "code": 0,
            "lyric": STANDARD.encode("[00:01.00]Base64 &amp; OK")
        }))
        .unwrap();
        assert_eq!(qq_b64.lyric, "[00:01.00]Base64 & OK");
        assert!(LxLyrics::from_qq(&json!({"code": -1901, "lyric": ""})).is_err());

        // KuGou (kg): search URL, candidate selection, download URL, krc1 decrypt + word timing + [language:]
        let mut kg_item = track(CatalogProvider::Kugou);
        let hash = "0123456789abcdef0123456789abcdef";
        kg_item.source_fields = Some(CatalogSourceFields::Kugou(
            crate::catalog_fields::KugouFields::new(
                hash.into(),
                Some("123".into()),
                None,
                None,
                None,
                None,
            )
            .unwrap(),
        ));
        let kg_key = AuthorizedLxTrack::from_catalog(selection.clone(), &kg_item, LxQuality::Lossless).unwrap();
        let kg_search = kg_key.kugou_lyric_search_url(&kg_item).unwrap();
        assert_eq!(kg_search.host_str(), Some("krcs.kugou.com"));
        assert_eq!(kg_search.query_pairs().find(|(k, _)| k == "hash").unwrap().1, hash);
        let (cand_id, cand_key) = kugou_pick_candidate(&json!({
            "candidates": [
                {"id": "111", "accesskey": "AAA111", "score": 50, "krctype": 1},
                {"id": "222", "accesskey": "BBB222", "score": 60, "krctype": 2}
            ]
        }))
        .unwrap();
        assert_eq!((cand_id.as_str(), cand_key.as_str()), ("222", "BBB222"));
        let kg_dl = kugou_lyric_download_url(&cand_id, &cand_key).unwrap();
        assert_eq!(kg_dl.host_str(), Some("lyrics.kugou.com"));
        assert_eq!(kg_dl.query_pairs().find(|(k, _)| k == "fmt").unwrap().1, "krc");

        // Build a real encrypted krc1 payload (zlib stored block + KuGou XOR key)
        let lang_json = r#"{"content":[{"type":1,"lyricContent":[["你好世界"]]},{"type":0,"lyricContent":[["ni ","hao "]]}]}"#;
        let krc_plain = format!(
            "[language:{}]\n[1000,2000]<0,500,0>Hello <500,1500,0>world\n",
            STANDARD.encode(lang_json)
        );
        let krc_bytes = krc_plain.as_bytes();
        let mut zlib = vec![0x78u8, 0x01u8, 0x01u8];
        let len = krc_bytes.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(krc_bytes);
        let (mut s1, mut s2) = (1u32, 0u32);
        for &b in krc_bytes {
            s1 = (s1 + u32::from(b)) % 65521;
            s2 = (s2 + s1) % 65521;
        }
        zlib.extend_from_slice(&((s2 << 16) | s1).to_be_bytes());
        let key: [u8; 16] = [
            64, 71, 97, 119, 94, 50, 116, 71, 81, 54, 49, 45, 206, 210, 110, 105,
        ];
        let mut krc1 = b"krc1".to_vec();
        for (i, b) in zlib.into_iter().enumerate() {
            krc1.push(b ^ key[i % key.len()]);
        }
        let kg_parsed = LxLyrics::from_kugou_download(&json!({
            "status": 200,
            "fmt": "krc",
            "content": STANDARD.encode(krc1)
        }))
        .unwrap();
        assert_eq!(kg_parsed.lyric, "[00:01.000]Hello world\n");
        assert_eq!(
            kg_parsed.word_timing.as_deref(),
            Some("[00:01.000]<0,500>Hello <500,1500>world\n")
        );
        assert_eq!(kg_parsed.translation.as_deref(), Some("[00:01.000]你好世界\n"));
        assert_eq!(kg_parsed.romanization.as_deref(), Some("[00:01.000]ni hao\n"));

        // KuWo (kw)
        let kw_item = track(CatalogProvider::Kuwo);
        let kw_key = AuthorizedLxTrack::from_catalog(selection.clone(), &kw_item, LxQuality::Lossless).unwrap();
        let kw_url = kw_key.kuwo_lyric_url().unwrap();
        assert_eq!(kw_url.host_str(), Some("m.kuwo.cn"));
        assert_eq!(kw_url.query_pairs().find(|(k, _)| k == "musicId").unwrap().1, "123");
        let kw_parsed = LxLyrics::from_kuwo(&json!({
            "status": 200,
            "data": {
                "lrclist": [
                    {"time": "1.25", "lineLyric": "First &amp; line"},
                    {"time": 65.5, "lineLyric": "Second line"}
                ]
            }
        }))
        .unwrap();
        assert_eq!(
            kw_parsed.lyric,
            "[00:01.250]First & line\n[01:05.500]Second line\n"
        );
        assert!(LxLyrics::from_kuwo(&json!({"status": 200, "data": {"lrclist": []}})).is_err());

        // Migu (mg)
        let mut mg_item = track(CatalogProvider::Migu);
        mg_item.source_fields = Some(CatalogSourceFields::Migu(
            crate::catalog_fields::MiguFields::new(mg_item.id.clone(), "60054701923".into())
                .unwrap(),
        ));
        let mg_key = AuthorizedLxTrack::from_catalog(selection, &mg_item, LxQuality::Lossless).unwrap();
        let mg_url = mg_key.migu_lyric_url().unwrap();
        assert_eq!(mg_url.host_str(), Some("music.migu.cn"));
        assert_eq!(mg_url.query_pairs().find(|(k, _)| k == "copyrightId").unwrap().1, "60054701923");
        let mg_parsed = LxLyrics::from_migu(&json!({
            "returnCode": "000000",
            "lyric": "[00:01.00]Migu line",
            "translatedLyric": "[00:01.00]咪咕翻译"
        }))
        .unwrap();
        assert_eq!(mg_parsed.lyric, "[00:01.00]Migu line");
        assert_eq!(mg_parsed.translation.as_deref(), Some("[00:01.00]咪咕翻译"));
        assert!(LxLyrics::from_migu(&json!({"returnCode": "999999", "lyric": "[00:01.00]x"})).is_err());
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
