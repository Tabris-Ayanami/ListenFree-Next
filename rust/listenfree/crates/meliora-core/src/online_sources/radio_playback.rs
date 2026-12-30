//! Stable radio playback identity and live/podcast stream URL resolver for
//! Icecast, Radio Browser, NetEase Broadcast FM, and NetEase Podcast programs.
use std::{
    net::IpAddr,
    path::PathBuf,
    sync::LazyLock,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use url::Url;

use super::{
    catalog_search as catalog,
    radio_catalog::{self, Identity, Kind, Provider, RADIO_BROWSER_MIRRORS},
};

const PLAYLIST_BODY_LIMIT: usize = 64 * 1024;
const RADIO_RESOLVE_TIMEOUT: Duration = Duration::from_secs(10);

fn is_non_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0xc0) == 64)
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

/// Validates a public HTTP/HTTPS radio stream URL (no loopback/private IPs,
/// no embedded credentials, no control characters).
pub fn valid_public_radio_url(raw: &str) -> bool {
    parse_public_radio_url(raw).is_some()
}

pub fn parse_public_radio_url(raw: &str) -> Option<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 2048
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    let url = Url::parse(trimmed).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    if lower.is_empty()
        || lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
        || lower == "listenfree.invalid"
    {
        return None;
    }
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>()
        && is_non_public_ip(ip)
    {
        return None;
    }
    Some(url)
}

/// Stable radio queue identity carried across `listenfree-core` IPC.
///
/// For NetEase Broadcast, NetEase Podcast, and Radio Browser stations the
/// identity alone suffices to resolve a fresh stream URL on the playback core;
/// `stream_hint` provides fast zero-roundtrip playback for live stations and
/// Icecast stations whose SHA-256 ID cannot be looked up by UUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorizedRadioTrack {
    pub identity: Identity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_hint: Option<String>,
}

impl AuthorizedRadioTrack {
    pub fn new(identity: Identity, stream_hint: Option<String>) -> Option<Self> {
        let hint = stream_hint.and_then(|u| parse_public_radio_url(&u).map(|p| p.to_string()));
        let track = Self {
            identity,
            stream_hint: hint,
        };
        track.valid().then_some(track)
    }

    pub fn valid(&self) -> bool {
        let i = &self.identity;
        let id_ok = match i.provider {
            Provider::Icecast => {
                i.kind == Kind::Station
                    && i.id.len() == 64
                    && i.id.bytes().all(|c| c.is_ascii_hexdigit())
                    && i.podcast.is_none()
            }
            Provider::Browser => {
                i.kind == Kind::Station
                    && !i.id.is_empty()
                    && i.id.len() <= 64
                    && i.id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
                    && i.podcast.is_none()
            }
            Provider::Netease => {
                let numeric = |s: &str| {
                    !s.is_empty() && s.len() <= 64 && s.bytes().all(|c| c.is_ascii_digit())
                };
                numeric(&i.id)
                    && match i.kind {
                        Kind::Station => i.podcast.is_none(),
                        Kind::Program => i.podcast.as_deref().is_some_and(numeric),
                        Kind::Podcast => false,
                    }
            }
        };
        id_ok && self.stream_hint.as_deref().is_none_or(valid_public_radio_url)
    }

    /// True for continuous live FM / internet radio stations (unknown duration,
    /// non-seekable); false for finite NetEase podcast episodes.
    pub fn is_live(&self) -> bool {
        self.identity.kind == Kind::Station
    }

    pub fn queue_marker(&self) -> PathBuf {
        let mut hasher = Sha256::new();
        hasher.update(b"ListenFree/RadioQueue/v1\0");
        let provider_tag = match self.identity.provider {
            Provider::Icecast => "icecast",
            Provider::Browser => "browser",
            Provider::Netease => "netease",
        };
        let kind_tag = match self.identity.kind {
            Kind::Station => "station",
            Kind::Podcast => "podcast",
            Kind::Program => "program",
        };
        hasher.update(provider_tag.as_bytes());
        hasher.update(b":");
        hasher.update(kind_tag.as_bytes());
        hasher.update(b":");
        hasher.update(self.identity.id.as_bytes());
        if let Some(pod) = &self.identity.podcast {
            hasher.update(b":");
            hasher.update(pod.as_bytes());
        }
        PathBuf::from(format!(
            "https://listenfree.invalid/radio-v1/{}",
            hasher
                .finalize()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        ))
    }

    /// Resolves a playable public HTTP(S) audio URL for this radio station or
    /// podcast episode. Never falls back to local paths or private addresses.
    pub async fn resolve_stream_url(&self, bypass_hint: bool) -> Result<Url, String> {
        if !self.valid() {
            return Err("invalid radio track identity".into());
        }
        let raw_url = match (self.identity.provider, self.identity.kind) {
            (Provider::Netease, Kind::Program) => resolve_netease_program(&self.identity.id).await?,
            (Provider::Netease, Kind::Station) => {
                resolve_netease_broadcast(&self.identity.id).await?
            }
            (Provider::Browser, Kind::Station) => {
                if !bypass_hint && let Some(hint) = self.stream_hint.as_deref() {
                    parse_public_radio_url(hint)
                        .ok_or_else(|| "invalid radio browser stream hint".to_owned())?
                } else {
                    resolve_radio_browser_uuid(&self.identity.id).await?
                }
            }
            (Provider::Icecast, Kind::Station) => {
                if !bypass_hint && let Some(hint) = self.stream_hint.as_deref() {
                    parse_public_radio_url(hint)
                        .ok_or_else(|| "invalid icecast stream hint".to_owned())?
                } else {
                    resolve_icecast_by_id(&self.identity.id).await?
                }
            }
            _ => return Err("radio podcasts must be opened to play individual episodes".into()),
        };

        unwrap_playlist_url_if_needed(raw_url).await
    }
}

fn radio_api_client() -> Result<zed_reqwest::Client, String> {
    catalog::client()
        .cloned()
        .map_err(|e| format!("radio HTTP client unavailable: {e:?}"))
}

async fn resolve_netease_program(main_track_id: &str) -> Result<Url, String> {
    let url = format!(
        "https://music.163.com/api/song/enhance/player/url?ids=[{main_track_id}]&br=320000"
    );
    let resp = radio_api_client()?
        .get(&url)
        .header("User-Agent", "ListenFree Next")
        .header("Referer", "https://music.163.com/")
        .timeout(RADIO_RESOLVE_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("NetEase podcast request failed: {}", e.without_url()))?;
    if !resp.status().is_success() {
        return Err(format!("NetEase podcast returned HTTP {}", resp.status()));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|_| "NetEase podcast response invalid JSON".to_owned())?;
    let raw = body["data"]
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|item| item["url"].as_str())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "NetEase podcast episode has no playable audio URL".to_owned())?;
    parse_public_radio_url(raw).ok_or_else(|| "NetEase podcast URL rejected".to_owned())
}

async fn resolve_netease_broadcast(channel_id: &str) -> Result<Url, String> {
    let url = format!(
        "https://music.163.com/api/voice/broadcast/channel/currentinfo?channelId={channel_id}"
    );
    let resp = radio_api_client()?
        .get(&url)
        .header("User-Agent", "ListenFree Next")
        .header("Referer", "https://music.163.com/")
        .timeout(RADIO_RESOLVE_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("NetEase broadcast request failed: {}", e.without_url()))?;
    if !resp.status().is_success() {
        return Err(format!("NetEase broadcast returned HTTP {}", resp.status()));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|_| "NetEase broadcast response invalid JSON".to_owned())?;
    let raw = body["data"]["playUrl"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "NetEase broadcast channel returned no playUrl".to_owned())?;
    parse_public_radio_url(raw).ok_or_else(|| "NetEase broadcast URL rejected".to_owned())
}

async fn resolve_radio_browser_uuid(uuid: &str) -> Result<Url, String> {
    let client = radio_api_client()?;
    let mut last_err = "Radio Browser station lookup failed".to_owned();
    for search_url in RADIO_BROWSER_MIRRORS {
        let base = search_url.replace("/stations/search", "/stations/byuuid");
        let Ok(mut url) = Url::parse(&base) else {
            continue;
        };
        url.query_pairs_mut().append_pair("uuids", uuid);
        let Ok(resp) = client
            .get(url)
            .header("User-Agent", "ListenFree Next")
            .timeout(RADIO_RESOLVE_TIMEOUT)
            .send()
            .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            last_err = format!("Radio Browser returned HTTP {}", resp.status());
            continue;
        }
        let Ok(Value::Array(items)) = resp.json::<Value>().await else {
            continue;
        };
        if let Some(raw) = items.first().and_then(|x| {
            x.get("url_resolved")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| x.get("url").and_then(Value::as_str))
        }) {
            if let Some(parsed) = parse_public_radio_url(raw) {
                return Ok(parsed);
            }
        }
    }
    Err(last_err)
}

static ICECAST_RESOLVE_DIR: LazyLock<radio_catalog::Directory> =
    LazyLock::new(radio_catalog::Directory::default);

async fn resolve_icecast_by_id(sha256_id: &str) -> Result<Url, String> {
    let dir = &*ICECAST_RESOLVE_DIR;
    let id = Identity {
        provider: Provider::Icecast,
        kind: Kind::Station,
        id: sha256_id.to_owned(),
        podcast: None,
    };
    if let Some(raw) = dir.stream_url(&id)
        && let Some(parsed) = parse_public_radio_url(&raw)
    {
        return Ok(parsed);
    }
    let req = radio_catalog::Request {
        provider: Provider::Icecast,
        podcast_mode: false,
        podcast: None,
        query: String::new(),
        category: String::new(),
        page: 1,
        refresh: false,
    };
    let _ = dir.load(&req).await;
    let raw = dir
        .stream_url(&id)
        .ok_or_else(|| "Icecast station stream URL not found in directory".to_owned())?;
    parse_public_radio_url(&raw).ok_or_else(|| "Icecast stream URL rejected".to_owned())
}

/// Parses `.pls` or simple non-HLS `.m3u` playlist text into the first valid
/// public HTTP(S) audio stream URL. Returns `None` for HLS playlists (`#EXT-X-`).
pub fn extract_playlist_stream_url(body: &str, base: &Url) -> Option<Url> {
    let is_hls = body.lines().any(|l| {
        let t = l.trim();
        t.starts_with("#EXT-X-TARGETDURATION")
            || t.starts_with("#EXT-X-STREAM-INF")
            || t.starts_with("#EXT-X-MEDIA-SEQUENCE")
            || t.starts_with("#EXTINF:")
    });
    if is_hls {
        return None;
    }
    // `.pls` format: `File1=https://...`
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some((key, val)) = trimmed.split_once('=') {
            if key.trim().to_ascii_lowercase().starts_with("file") {
                let candidate = base
                    .join(val.trim())
                    .ok()
                    .and_then(|u| parse_public_radio_url(u.as_str()));
                if candidate.is_some() {
                    return candidate;
                }
            }
        }
    }
    // Simple `.m3u` format: first non-comment URL line
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let candidate = base
            .join(trimmed)
            .ok()
            .and_then(|u| parse_public_radio_url(u.as_str()));
        if candidate.is_some() {
            return candidate;
        }
    }
    None
}

async fn unwrap_playlist_url_if_needed(url: Url) -> Result<Url, String> {
    let lower_path = url.path().to_ascii_lowercase();
    if !(lower_path.ends_with(".pls") || lower_path.ends_with(".m3u")) {
        return Ok(url);
    }
    let client = zed_reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(RADIO_RESOLVE_TIMEOUT)
        .user_agent("ListenFree Next")
        .build()
        .map_err(|_| "radio playlist client unavailable".to_owned())?;
    let Ok(mut resp) = client.get(url.clone()).send().await else {
        return Ok(url);
    };
    if !resp.status().is_success() {
        return Ok(url);
    }
    let mut bytes = Vec::new();
    while let Ok(Some(chunk)) = resp.chunk().await {
        if bytes.len() + chunk.len() > PLAYLIST_BODY_LIMIT {
            return Ok(url);
        }
        bytes.extend_from_slice(&chunk);
    }
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return Ok(url);
    };
    Ok(extract_playlist_stream_url(text, &url).unwrap_or(url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_radio_url_blocks_private_loopback_and_credentials() {
        assert!(valid_public_radio_url("https://stream.example.com/live.mp3"));
        assert!(valid_public_radio_url("http://radio.example.org:8000/stream"));
        assert!(!valid_public_radio_url("http://127.0.0.1:8000/live"));
        assert!(!valid_public_radio_url("http://192.168.1.5/live"));
        assert!(!valid_public_radio_url("http://localhost/live"));
        assert!(!valid_public_radio_url("https://user:pass@example.com/live"));
        assert!(!valid_public_radio_url("file:///etc/passwd"));
        assert!(!valid_public_radio_url("https://listenfree.invalid/radio-v1/abc"));
    }

    #[test]
    fn playlist_unwrapper_handles_pls_and_m3u_but_preserves_hls() {
        let base = Url::parse("https://radio.example.com/dir/list.pls").unwrap();
        let pls = "[playlist]\nNumberOfEntries=1\nFile1=https://cdn.example.com/stream.aac\n";
        assert_eq!(
            extract_playlist_stream_url(pls, &base).unwrap().as_str(),
            "https://cdn.example.com/stream.aac"
        );
        let m3u = "#EXTM3U\nhttps://cdn.example.com/live.mp3\n";
        assert_eq!(
            extract_playlist_stream_url(m3u, &base).unwrap().as_str(),
            "https://cdn.example.com/live.mp3"
        );
        let hls = "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:8\n#EXTINF:7.04,\n//ls-hw-ot.qtfm.cn/seg1.ts\n";
        assert!(extract_playlist_stream_url(hls, &base).is_none());
    }

    #[test]
    fn radio_track_validation_and_deterministic_marker() {
        let ne_station = AuthorizedRadioTrack::new(
            Identity {
                provider: Provider::Netease,
                kind: Kind::Station,
                id: "919".into(),
                podcast: None,
            },
            None,
        )
        .unwrap();
        assert!(ne_station.is_live());
        assert!(crate::online_sources::is_reserved_queue_path(
            &ne_station.queue_marker()
        ));

        let ne_prog = AuthorizedRadioTrack::new(
            Identity {
                provider: Provider::Netease,
                kind: Kind::Program,
                id: "1442398087".into(),
                podcast: Some("792662535".into()),
            },
            None,
        )
        .unwrap();
        assert!(!ne_prog.is_live());

        // Podcast container itself is not directly playable as an audio track.
        assert!(
            AuthorizedRadioTrack::new(
                Identity {
                    provider: Provider::Netease,
                    kind: Kind::Podcast,
                    id: "792662535".into(),
                    podcast: None,
                },
                None
            )
            .is_none()
        );
    }
}
