//! Built-in, metadata-only catalog search. No script execution, media URLs,
//! credentials, lyrics, or implicit permission to play. Routes correspond to
//! the read-only ListenFree-desktop platform_catalog.cpp @ 09e69cfe.
//! Query terms leave the device only in an explicit user search.
use serde_json::Value;
use std::{collections::HashSet, time::Duration};
use url::Url;

const MAX_RESPONSE: usize = 8 * 1024 * 1024;
const MAX_QUERY_CHARS: usize = 200;
pub const PAGE_SIZE: u32 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CatalogProvider {
    Kuwo,
    Netease,
}
impl CatalogProvider {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Kuwo => "kw",
            Self::Netease => "wy",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CatalogCategory {
    Songs,
    Playlists,
    Albums,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogItem {
    pub provider: CatalogProvider,
    pub category: CatalogCategory,
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: Option<String>,
    pub duration_ms: Option<u64>,
    pub count: Option<u64>,
    /// Display-only reference. Never fetch this with the metadata client.
    pub artwork: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogPage {
    pub rows: Vec<CatalogItem>,
    pub total: Option<u64>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CatalogError {
    #[error("invalid search query or page")]
    InvalidQuery,
    #[error("catalog network unavailable")]
    Network,
    #[error("catalog HTTP error")]
    Http,
    #[error("response exceeded limit")]
    Limit,
    #[error("catalog response is not supported")]
    UnsupportedResponse,
    #[error("catalog service rejected request")]
    Service,
}

fn endpoint(
    provider: CatalogProvider,
    category: CatalogCategory,
    query: &str,
    page: u32,
) -> Result<Url, CatalogError> {
    let query = query.trim();
    if query.is_empty()
        || query.chars().count() > MAX_QUERY_CHARS
        || query.chars().any(char::is_control)
        || page == 0
        || page > 10_000
    {
        return Err(CatalogError::InvalidQuery);
    }
    let offset = (page - 1) * PAGE_SIZE;
    let mut url = match provider {
        CatalogProvider::Kuwo => Url::parse("https://search.kuwo.cn/r.s"),
        CatalogProvider::Netease => Url::parse("https://music.163.com/api/search/get/web"),
    }
    .expect("static catalog endpoint");
    match provider {
        CatalogProvider::Kuwo => {
            let kind = match category {
                CatalogCategory::Songs => "music",
                CatalogCategory::Playlists => "playlist",
                CatalogCategory::Albums => "album",
            };
            url.query_pairs_mut()
                .append_pair("all", query)
                .append_pair("pn", &(page - 1).to_string())
                .append_pair("rn", &PAGE_SIZE.to_string())
                .append_pair("ft", kind)
                .append_pair("rformat", "json")
                .append_pair("encoding", "utf8")
                .append_pair("client", "kt");
        }
        CatalogProvider::Netease => {
            let kind = match category {
                CatalogCategory::Songs => "1",
                CatalogCategory::Playlists => "1000",
                CatalogCategory::Albums => "10",
            };
            url.query_pairs_mut()
                .append_pair("s", query)
                .append_pair("type", kind)
                .append_pair("limit", &PAGE_SIZE.to_string())
                .append_pair("offset", &offset.to_string());
        }
    }
    Ok(url)
}

/// Honor a platform-configured TLS CA bundle (e.g. an organization proxy).
/// This adds only trust roots explicitly configured by the environment; it
/// never disables hostname/certificate validation or changes proxy settings.
/// No private CA file, credentials, or certificate content is logged/stored.
fn client() -> Result<&'static zed_reqwest::Client, CatalogError> {
    use std::{io::Read, sync::OnceLock};
    static CLIENT: OnceLock<Result<zed_reqwest::Client, CatalogError>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            let mut builder = zed_reqwest::Client::builder()
                .https_only(true)
                .redirect_policy(zed_reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(6))
                .timeout(Duration::from_secs(15));
            if let Some(path) = std::env::var_os("SSL_CERT_FILE").filter(|p| !p.is_empty()) {
                const MAX_CA_BYTES: u64 = 1024 * 1024;
                let file = std::fs::File::open(path).map_err(|_| CatalogError::Network)?;
                let mut pem = Vec::new();
                file.take(MAX_CA_BYTES + 1)
                    .read_to_end(&mut pem)
                    .map_err(|_| CatalogError::Network)?;
                if pem.len() as u64 > MAX_CA_BYTES {
                    return Err(CatalogError::Limit);
                }
                let certs = zed_reqwest::Certificate::from_pem_bundle(&pem)
                    .map_err(|_| CatalogError::Network)?;
                if certs.is_empty() {
                    return Err(CatalogError::Network);
                }
                for cert in certs {
                    builder = builder.add_root_certificate(cert);
                }
            }
            builder.build().map_err(|_| CatalogError::Network)
        })
        .as_ref()
        .map_err(|e| *e)
}

pub async fn search(
    provider: CatalogProvider,
    category: CatalogCategory,
    query: &str,
    page: u32,
) -> Result<CatalogPage, CatalogError> {
    let url = endpoint(provider, category, query, page)?;
    // Only compiled-in HTTPS endpoints are used, no redirects or arbitrary
    // provider-returned URLs. Retain the OS's configured networking (including
    // a configured proxy) for these public metadata requests.
    let client = client()?;
    let request = client.get(url).header("User-Agent", "ListenFree Next");
    let request = if provider == CatalogProvider::Netease {
        request.header("Referer", "https://music.163.com/")
    } else {
        request
    };
    let mut response = request.send().await.map_err(|_| CatalogError::Network)?;
    if !response.status().is_success() {
        return Err(CatalogError::Http);
    }
    if response
        .content_length()
        .is_some_and(|len| len > MAX_RESPONSE as u64)
    {
        return Err(CatalogError::Limit);
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| CatalogError::Network)? {
        if chunk.len() > MAX_RESPONSE.saturating_sub(data.len()) {
            return Err(CatalogError::Limit);
        }
        data.extend_from_slice(&chunk);
    }
    parse_response(provider, category, &data)
}

/// Convert only quoted-string syntax of the legacy Kuwo JSON dialect.
/// No evaluation, no unquoted keys, no JavaScript expressions. The result
/// must still pass serde_json's strict grammar and recursion limit.
fn normalize_single_quotes(raw: &str) -> Result<String, CatalogError> {
    let mut output = String::with_capacity(raw.len());
    let mut quote = None;
    let mut input = raw.chars();
    while let Some(ch) = input.next() {
        match quote {
            None if ch == '\'' || ch == '"' => {
                quote = Some(ch);
                output.push('"');
            }
            None => output.push(ch),
            Some(q) if ch == q => {
                quote = None;
                output.push('"');
            }
            Some(q) if ch == '\\' => {
                let next = input.next().ok_or(CatalogError::UnsupportedResponse)?;
                match next {
                    '\'' if q == '\'' => output.push('\''),
                    '"' => output.push_str("\\\""),
                    '\\' | '/' | 'b' | 'f' | 'n' | 'r' | 't' | 'u' => {
                        output.push('\\');
                        output.push(next);
                    }
                    _ => return Err(CatalogError::UnsupportedResponse),
                }
            }
            Some('\'') if ch == '"' => output.push_str("\\\""),
            Some(_) => output.push(ch),
        }
    }
    if quote.is_some() || output.len() > MAX_RESPONSE * 2 {
        return Err(CatalogError::UnsupportedResponse);
    }
    Ok(output)
}

fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}
fn id(value: &Value) -> Option<String> {
    let id = value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_u64().map(|id| id.to_string()))?;
    let id = id.strip_prefix("MUSIC_").unwrap_or(&id);
    (!id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|c| c.is_ascii_digit())
        && id.bytes().any(|c| c != b'0'))
    .then(|| id.to_owned())
}
/// Legacy platform_catalog.cpp decodes extra Kuwo Unicode escapes and HTML
/// entities before displaying text. Do so without evaluating the response or
/// handing any markup to GPUI. Limit both intermediate work and output.
fn text(value: &Value) -> String {
    let Some(s) = value.as_str() else {
        return String::new();
    };
    let input: Vec<char> = s.chars().take(4096).collect();
    let mut decoded = String::new();
    let mut i = 0;
    while i < input.len() {
        if input[i] == '\\' {
            let start = i;
            while i < input.len() && input[i] == '\\' {
                i += 1;
            }
            if input.get(i) == Some(&'u') && i + 5 <= input.len() {
                let n = input[i + 1..i + 5]
                    .iter()
                    .try_fold(0u32, |n, c| c.to_digit(16).map(|d| n * 16 + d));
                if let Some(ch) = n.and_then(char::from_u32) {
                    decoded.push(ch);
                    i += 5;
                    continue;
                }
            }
            for _ in start..i {
                decoded.push('\\');
            }
            continue;
        }
        decoded.push(input[i]);
        i += 1;
    }
    let mut result = String::new();
    let mut rest = decoded.as_str();
    let mut count = 0;
    while !rest.is_empty() && count < 512 {
        if let Some(after) = rest.strip_prefix('&') {
            if let Some(end) = after.find(';').filter(|n| *n <= 12) {
                let entity = &after[..end];
                let mapped = match entity {
                    "nbsp" => Some(' '),
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => entity
                        .strip_prefix("#x")
                        .or_else(|| entity.strip_prefix("#X"))
                        .and_then(|s| u32::from_str_radix(s, 16).ok())
                        .or_else(|| entity.strip_prefix('#').and_then(|s| s.parse().ok()))
                        .and_then(char::from_u32),
                };
                if let Some(ch) = mapped {
                    result.push(if ch.is_control() { ' ' } else { ch });
                    count += 1;
                    rest = &after[end + 1..];
                    continue;
                }
            }
        }
        if let Some(after) = rest.strip_prefix('<') {
            if let Some(end) = after.find('>').filter(|n| *n <= 128) {
                let tag = after[..end]
                    .trim_start_matches('/')
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_end_matches('/');
                if ["b", "em", "span", "strong", "i", "br"]
                    .iter()
                    .any(|name| tag.eq_ignore_ascii_case(name))
                {
                    if tag.eq_ignore_ascii_case("br") {
                        result.push(' ');
                        count += 1;
                    }
                    rest = &after[end + 1..];
                    continue;
                }
            }
        }
        let ch = rest.chars().next().expect("nonempty");
        result.push(if ch.is_control() { ' ' } else { ch });
        count += 1;
        rest = &rest[ch.len_utf8()..];
    }
    result.trim().to_owned()
}
fn names(v: &Value) -> String {
    v.as_array()
        .into_iter()
        .flatten()
        .take(20)
        .map(|a| text(&a["name"]))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("、")
}
fn artwork(v: &Value) -> Option<String> {
    let raw = v.as_str()?;
    if raw.len() > 2048 {
        return None;
    }
    // Merely a display reference; a separate host must authorize and pin
    // an artwork request. Never pass this to a player.
    let url = Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some()
        && url.port_or_known_default() == Some(443))
    .then(|| url.to_string())
}

fn item(provider: CatalogProvider, category: CatalogCategory, v: &Value) -> Option<CatalogItem> {
    use CatalogCategory::*;
    let mut r = CatalogItem {
        provider,
        category,
        id: String::new(),
        title: String::new(),
        artist: String::new(),
        album: String::new(),
        album_id: None,
        duration_ms: None,
        count: None,
        artwork: None,
    };
    match (provider, category) {
        (CatalogProvider::Kuwo, Songs) => {
            r.id = id(&v["MUSICRID"])?;
            r.title = text(v.get("SONGNAME").unwrap_or(&v["NAME"]));
            r.artist = text(&v["ARTIST"]);
            r.album = text(&v["ALBUM"]);
            r.album_id = id(&v["ALBUMID"]);
            r.duration_ms = number(&v["DURATION"]).and_then(|s| s.checked_mul(1000));
        }
        (CatalogProvider::Kuwo, Albums) => {
            r.id = id(&v["albumid"])?;
            r.title = text(&v["name"]);
            r.artist = text(&v["artist"]);
            r.count = number(&v["musiccnt"]);
            r.artwork = artwork(&v["img"]);
        }
        (CatalogProvider::Kuwo, Playlists) => {
            r.id = id(&v["playlistid"])?;
            r.title = text(&v["name"]);
            r.artist = text(&v["nickname"]);
            r.count = number(&v["songnum"]);
            r.artwork = artwork(&v["pic"]);
        }
        (CatalogProvider::Netease, Songs) => {
            let v = v.get("baseInfo").unwrap_or(v);
            let a = v.get("al").unwrap_or(&v["album"]);
            r.id = id(&v["id"])?;
            r.title = text(&v["name"]);
            r.artist = names(v.get("ar").unwrap_or(&v["artists"]));
            r.album = text(&a["name"]);
            r.album_id = id(&a["id"]);
            r.artwork = artwork(&a["picUrl"]);
            r.duration_ms = number(v.get("dt").unwrap_or(&v["duration"]));
        }
        (CatalogProvider::Netease, Albums) => {
            r.id = id(&v["id"])?;
            r.title = text(&v["name"]);
            r.artist = text(&v["artist"]["name"]);
            r.count = number(&v["size"]);
            r.artwork = artwork(&v["picUrl"]);
        }
        (CatalogProvider::Netease, Playlists) => {
            r.id = id(&v["id"])?;
            r.title = text(&v["name"]);
            r.artist = text(&v["creator"]["nickname"]);
            r.count = number(&v["trackCount"]);
            r.artwork = artwork(&v["coverImgUrl"]);
        }
    }
    (!r.title.is_empty()).then_some(r)
}

fn parse_response(
    provider: CatalogProvider,
    category: CatalogCategory,
    data: &[u8],
) -> Result<CatalogPage, CatalogError> {
    use CatalogCategory::*;
    if data.len() > MAX_RESPONSE {
        return Err(CatalogError::Limit);
    }
    let raw = std::str::from_utf8(data).map_err(|_| CatalogError::UnsupportedResponse)?;
    let v: Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(_) if provider == CatalogProvider::Kuwo => {
            serde_json::from_str(&normalize_single_quotes(raw)?)
                .map_err(|_| CatalogError::UnsupportedResponse)?
        }
        Err(_) => return Err(CatalogError::UnsupportedResponse),
    };
    let (parent, rows_key, total_key) = match provider {
        CatalogProvider::Kuwo => (
            &v,
            if category == Albums {
                "albumlist"
            } else {
                "abslist"
            },
            if category == Albums { "total" } else { "TOTAL" },
        ),
        CatalogProvider::Netease => {
            if number(&v["code"]) != Some(200) {
                return Err(CatalogError::Service);
            }
            // An opaque/string result (including the provider's overseas
            // response) is NOT an empty result; do not decrypt/bypass it.
            if !v["result"].is_object() {
                return Err(CatalogError::UnsupportedResponse);
            }
            (
                &v["result"],
                match category {
                    Songs => "songs",
                    Playlists => "playlists",
                    Albums => "albums",
                },
                match category {
                    Songs => "songCount",
                    Playlists => "playlistCount",
                    Albums => "albumCount",
                },
            )
        }
    };
    let total = number(&parent[total_key]);
    let values = match parent.get(rows_key) {
        Some(Value::Array(rows)) => rows,
        None if total == Some(0) => {
            return Ok(CatalogPage {
                rows: Vec::new(),
                total,
            });
        }
        _ => return Err(CatalogError::UnsupportedResponse),
    };
    // Bound UI work even if a service ignores the page-size parameter.
    if values.len() > 1000 {
        return Err(CatalogError::Limit);
    }
    let mut seen = HashSet::new();
    let rows: Vec<_> = values
        .iter()
        .filter_map(|v| item(provider, category, v))
        .filter(|r| seen.insert(r.id.clone()))
        .collect();
    if !values.is_empty() && rows.is_empty() {
        return Err(CatalogError::UnsupportedResponse);
    }
    Ok(CatalogPage { rows, total })
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Explicit developer-only public metadata probe. The regular test suite
    /// does not initiate any third-party request or download media.
    #[tokio::test]
    #[ignore = "requires explicit network acceptance; queries public metadata only"]
    async fn live_public_catalog_probe() {
        for provider in [CatalogProvider::Kuwo, CatalogProvider::Netease] {
            for category in [
                CatalogCategory::Songs,
                CatalogCategory::Playlists,
                CatalogCategory::Albums,
            ] {
                match search(provider, category, "Beethoven", 1).await {
                    Ok(p) => println!(
                        "{provider:?} {category:?}: rows={}, total={:?}",
                        p.rows.len(),
                        p.total
                    ),
                    Err(error) => println!("{provider:?} {category:?}: {error}"),
                }
            }
        }
    }
    #[test]
    fn legacy_metadata_text_decoding_without_markup() {
        assert_eq!(
            text(&Value::String(
                r#"Alice&nbsp;Sara\\u0026<em>Bob</em> &amp; C"#.into()
            )),
            "Alice Sara&Bob & C"
        );
        assert_eq!(text(&Value::String("a&#x41;&#65;<br>b".into())), "aAA b");
        assert_eq!(text(&Value::String("a\n\tb".into())), "a  b");
    }
    #[test]
    fn queries_encoded_and_paging_bounded() {
        let u = endpoint(
            CatalogProvider::Kuwo,
            CatalogCategory::Albums,
            " 测试&ft=music ",
            2,
        )
        .unwrap();
        assert_eq!(u.host_str(), Some("search.kuwo.cn"));
        assert_eq!(
            u.query_pairs().find(|p| p.0 == "all").unwrap().1,
            "测试&ft=music"
        );
        assert_eq!(u.query_pairs().find(|p| p.0 == "ft").unwrap().1, "album");
        assert_eq!(u.query_pairs().find(|p| p.0 == "pn").unwrap().1, "1");
        assert!(endpoint(CatalogProvider::Netease, CatalogCategory::Songs, "x", 0).is_err());
        assert!(endpoint(CatalogProvider::Netease, CatalogCategory::Songs, "x", 10001).is_err());
    }
    #[test]
    fn legacy_single_quotes_strict_and_id_dedup() {
        let data=br#"{'albumlist':[{'albumid':'12','name':'It\'s "nice"','artist':'A','musiccnt':'5'},{'albumid':'12','name':'Duplicate'},{'albumid':'13','name':'It\'s "nice"'}],'total':'40'}"#;
        let p = parse_response(CatalogProvider::Kuwo, CatalogCategory::Albums, data).unwrap();
        assert_eq!(p.total, Some(40));
        assert_eq!(p.rows.len(), 2);
        assert_eq!(p.rows[0].title, "It's \"nice\"");
        assert_eq!(p.rows[0].count, Some(5));
        for malformed in [
            b"{'total':someCall()}".as_slice(),
            b"{unquoted:'x'}",
            b"{'total':'x\\q'}",
        ] {
            assert!(
                parse_response(CatalogProvider::Kuwo, CatalogCategory::Albums, malformed).is_err()
            );
        }
    }
    #[test]
    fn song_normalization_and_opaque_error() {
        let p=parse_response(CatalogProvider::Netease,CatalogCategory::Songs,br#"{"code":200,"result":{"songCount":1,"songs":[{"baseInfo":{"id":7,"name":"Title","ar":[{"name":"A"},{"name":"B"}],"al":{"id":8,"name":"Album","picUrl":"file:///x"},"dt":1234}}]}}"#).unwrap();
        assert_eq!(p.rows[0].id, "7");
        assert_eq!(p.rows[0].artist, "A、B");
        assert_eq!(p.rows[0].album_id.as_deref(), Some("8"));
        assert_eq!(p.rows[0].duration_ms, Some(1234));
        assert_eq!(p.rows[0].artwork, None);
        assert_eq!(
            parse_response(
                CatalogProvider::Netease,
                CatalogCategory::Songs,
                br#"{"code":200,"result":"opaque","abroad":true}"#
            ),
            Err(CatalogError::UnsupportedResponse)
        );
        assert!(
            parse_response(
                CatalogProvider::Netease,
                CatalogCategory::Songs,
                br#"{"code":200,"result":{"songCount":0}}"#
            )
            .unwrap()
            .rows
            .is_empty()
        );
    }
}
