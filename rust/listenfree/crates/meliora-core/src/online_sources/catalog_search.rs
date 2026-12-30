//! Built-in, metadata-only catalog search. No script execution, media URLs,
//! lyrics, or implicit permission to play. Optional provider accounts use a
//! separate revocable, origin-scoped transport. Routes correspond to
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
    Kugou,
    Migu,
    Tencent,
    Netease,
    Bilibili,
}
impl CatalogProvider {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Kuwo => "kw",
            Self::Kugou => "kg",
            Self::Migu => "mg",
            Self::Tencent => "tx",
            Self::Netease => "wy",
            Self::Bilibili => "bili",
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
    /// Verified provider-owned HTTPS cover reference; only the scoped cover downloader may consume it.
    pub artwork: Option<String>,
    pub source_fields:Option<crate::catalog_fields::CatalogSourceFields>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogPage {
    pub rows: Vec<CatalogItem>,
    pub total: Option<u64>,
    /// Provider-native page count when categories are filtered after search.
    pub page_count: Option<u32>,
    /// Some metadata detail requests failed; rows are still verified.
    pub partial: bool,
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
    #[error("provider returned an opaque overseas catalog response")]
    OverseasCatalog,
    #[error("catalog service rejected request")]
    Service,
    #[error("stored provider account invalid, revoked, or unavailable")]
    Account,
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
        // Use cloudsearch/pc so song results include `al.picUrl` album artwork
        // (legacy `/api/search/get/web` omits `picUrl` on songs).
        CatalogProvider::Netease => Url::parse("https://music.163.com/api/cloudsearch/pc"),
        CatalogProvider::Bilibili|CatalogProvider::Kugou|CatalogProvider::Migu|CatalogProvider::Tencent => return Err(CatalogError::UnsupportedResponse),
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
        CatalogProvider::Bilibili|CatalogProvider::Kugou|CatalogProvider::Migu|CatalogProvider::Tencent => return Err(CatalogError::UnsupportedResponse),
    }
    Ok(url)
}

/// Honor a platform-configured TLS CA bundle (e.g. an organization proxy).
/// This adds only trust roots explicitly configured by the environment; it
/// never disables hostname/certificate validation or changes proxy settings.
/// No private CA file, credentials, or certificate content is logged/stored.
pub(super) fn client() -> Result<&'static zed_reqwest::Client, CatalogError> {
    static CLIENT: std::sync::OnceLock<Result<zed_reqwest::Client, CatalogError>> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| build_client(false)).as_ref().map_err(|e| *e)
}

/// Use an HTTP/1.1-only profile for Migu. Retain the trust and redirect policy;
/// this does not change authentication, certificate validation or proxy settings.
pub(super) fn client_http1() -> Result<&'static zed_reqwest::Client, CatalogError> {
    static CLIENT: std::sync::OnceLock<Result<zed_reqwest::Client, CatalogError>> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| build_client(true)).as_ref().map_err(|e| *e)
}

fn build_client(http1: bool) -> Result<zed_reqwest::Client, CatalogError> {
    use std::io::Read;
    let mut builder = zed_reqwest::Client::builder()
        .https_only(true)
        .redirect_policy(zed_reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(15));
    if http1 {
        builder = builder.http1_only();
    }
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
}

pub async fn search(
    provider: CatalogProvider,
    category: CatalogCategory,
    query: &str,
    page: u32,
) -> Result<CatalogPage, CatalogError> {
    if looks_like_local_path(query.trim()) { return Err(CatalogError::InvalidQuery); }
    if provider == CatalogProvider::Tencent {
        return super::qq_catalog::search(category,query,page).await;
    }
    if provider == CatalogProvider::Bilibili {
        return super::bilibili_catalog::search(category, query, page).await;
    }
    if provider==CatalogProvider::Kugou{return super::kugou_catalog::search(category,query,page).await;}
    if provider==CatalogProvider::Migu{return super::migu_catalog::search(category,query,page).await;}
    let url = endpoint(provider, category, query, page)?;
    if provider == CatalogProvider::Netease {
        let session = super::account::NeteaseCatalogSession::new()?;
        let raw = session.get(url).await?;
        let result = parse_response(provider, category, &raw);
        // Parse can outlive the network await; don't return an older account's
        // rows even when the revocation raced with the JSON parser.
        return if session.current() { result } else { Err(CatalogError::Account) };
    }
    parse_response(provider, category, &request_metadata(provider, url).await?)
}

/// Never transmit an obvious local file or UNC path as a catalog search.
pub(super) fn looks_like_local_path(q:&str)->bool{
    q.starts_with('/') || q.starts_with('\\') ||
    q.get(..5).is_some_and(|p|p.eq_ignore_ascii_case("file:")) ||
    (q.as_bytes().get(1)==Some(&b':') && q.as_bytes().get(2).is_some_and(|b|matches!(b,b'/'|b'\\')))
}
/// Original platform_catalog.cpp suggest endpoints, display-only. The caller
/// invokes this on an actual focused draft after the original 180 ms debounce;
/// never send pasted links or attempt playback/metadata from a suggestion.
pub fn valid_suggestion_query(raw:&str)->bool{
    let q=raw.trim();
    !q.is_empty() && q.chars().count()<=MAX_QUERY_CHARS &&
        !q.chars().any(char::is_control) && !looks_like_local_path(q) &&
        !q.get(..4).is_some_and(|s|s.eq_ignore_ascii_case("http"))
        && !q.contains("://")
}
pub async fn suggestions(provider:CatalogProvider,raw:&str)->Result<Vec<String>,CatalogError>{
    if !valid_suggestion_query(raw){return Ok(Vec::new());}
    let q=raw.trim();
    if provider==CatalogProvider::Kugou{return super::kugou_catalog::suggestions(q).await;}
    if provider==CatalogProvider::Migu{return super::migu_catalog::suggestions(q).await;}
    if provider==CatalogProvider::Tencent{return super::qq_catalog::suggestions(q).await;}
    let body=match provider{
        CatalogProvider::Kuwo=>{
            let mut url=Url::parse("https://search.kuwo.cn/r.s").expect("fixed endpoint");
            url.query_pairs_mut().append_pair("all",q).append_pair("ft","music")
                .append_pair("client","kt").append_pair("pn","0").append_pair("rn","8")
                .append_pair("rformat","json").append_pair("encoding","utf8");
            request_metadata(provider,url).await?
        }
        CatalogProvider::Netease=>{
            let mut url=Url::parse("https://music.163.com/api/search/suggest/web").expect("fixed endpoint");
            url.query_pairs_mut().append_pair("s",q);
            let session=super::account::NeteaseCatalogSession::new()?;
            let body=session.get(url).await?;
            let result=parse_suggestions(provider,&body);
            return if session.current(){result}else{Err(CatalogError::Account)};
        }
        // Original Bilibili route has no suggest endpoint.
        CatalogProvider::Bilibili|CatalogProvider::Kugou|CatalogProvider::Migu|CatalogProvider::Tencent=>return Ok(Vec::new()),
    };
    parse_suggestions(provider,&body)
}
fn parse_suggestions(provider:CatalogProvider,data:&[u8])->Result<Vec<String>,CatalogError>{
    let root=parse_json(provider,data)?;
    let (list,key)=match provider{
        CatalogProvider::Kuwo=>(root.get("abslist"),"SONGNAME"),
        CatalogProvider::Netease=>(root.pointer("/result/songs"),"name"),
        CatalogProvider::Bilibili|CatalogProvider::Kugou|CatalogProvider::Migu|CatalogProvider::Tencent=>return Ok(Vec::new()),
    };
    let Some(items)=list.and_then(Value::as_array) else{return Ok(Vec::new())};
    let mut seen=HashSet::new();
    let mut rows=Vec::with_capacity(8);
    for item in items.iter().take(128){
        let Some(value)=item.get(key) else{continue;};
        let name=text(value);
        if valid_suggestion_query(&name) && seen.insert(name.clone()){
            rows.push(name);
            if rows.len()==8{break;}
        }
    }
    Ok(rows)
}
#[cfg(test)]
mod suggestion_tests {
    use super::{parse_suggestions,valid_suggestion_query,CatalogProvider};
    #[test]
    fn legacy_suggestion_shapes_are_bounded_and_deduplicated(){
        let raw=br#"{"abslist":[{"SONGNAME":"Alpha"},{"SONGNAME":"Alpha"},{"SONGNAME":"Beta"},{"SONGNAME":"https://example.invalid"}]}"#;
        assert_eq!(parse_suggestions(CatalogProvider::Kuwo,raw).unwrap(),vec!["Alpha","Beta"]);
        let raw=br#"{"code":200,"result":{"songs":[{"name":"One"},{"name":"Two"}]}}"#;
        assert_eq!(parse_suggestions(CatalogProvider::Netease,raw).unwrap(),vec!["One","Two"]);
        assert!(parse_suggestions(CatalogProvider::Netease,b"<html>").is_err());
        assert!(!valid_suggestion_query("https://example.invalid/private"));
        assert!(!valid_suggestion_query("  "));
    }
}

async fn request_metadata(provider: CatalogProvider, url: Url) -> Result<Vec<u8>, CatalogError> {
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
    Ok(data)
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

pub(super) fn number(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str()?.parse().ok())
        .or_else(|| {
            // NetEase's playCount field is sometimes encoded as an integral JSON
            // float. Accept only exact nonnegative integers in the safe range.
            let n = value.as_f64()?;
            (n.is_finite() && n >= 0.0 && n <= 9_007_199_254_740_991.0 && n.fract() == 0.0)
                .then(|| n as u64)
        })
}
pub(super) fn id(value: &Value) -> Option<String> {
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
pub(super) fn text(value: &Value) -> String {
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
/// Only provider-owned HTTPS artwork CDNs with known image path shapes.
/// Reject arbitrary hosts, credentials, redirects, query tokens, and HTTP.
pub fn catalog_cover_url(raw: &str) -> Option<Url> {
    if raw.len() > 2048 {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port_or_known_default() != Some(443)
        || url.fragment().is_some()
    {
        return None;
    }
    let path = url.path();
    // QQ's verified playlist image endpoint has no extension. Accept
    // only the explicit CDN image resource shape and fixed size parameter.
    if matches!(url.host_str(), Some("qpic.y.qq.com" | "p.qpic.cn")) {
        let parts: Vec<_> = path.split('/').collect();
        if parts.len() != 4
            || parts[0] != ""
            || parts[1] != "music_cover"
            || parts[2].len() < 8
            || parts[2].len() > 160
            || !parts[2].bytes().all(|b| b.is_ascii_alphanumeric())
            || !matches!(parts[3], "300" | "600")
            || !matches!(url.query(), None | Some("n=1"))
        {
            return None;
        }
        return Some(url);
    }
    if let Some(query) = url.query() {
        // Allow only NetEase's static dimension resize query (`param=300y300`);
        // reject all other queries and tokens.
        let valid_netease_resize = matches!(
            url.host_str(),
            Some(
                "p1.music.126.net"
                    | "p2.music.126.net"
                    | "p3.music.126.net"
                    | "p4.music.126.net"
                    | "p5.music.126.net"
                    | "p6.music.126.net"
                    | "p7.music.126.net"
                    | "p8.music.126.net"
            )
        ) && query.strip_prefix("param=").is_some_and(|dim| {
            dim.split_once('y').is_some_and(|(w, h)| {
                (2..=4).contains(&w.len())
                    && (2..=4).contains(&h.len())
                    && w.bytes().all(|b| b.is_ascii_digit())
                    && h.bytes().all(|b| b.is_ascii_digit())
            })
        });
        if !valid_netease_resize {
            return None;
        }
    }
    if !path
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"/_-.=".contains(&b))
        || ![".jpg", ".jpeg", ".png", ".webp"]
            .iter()
            .any(|ext| path.to_ascii_lowercase().ends_with(ext))
    {
        return None;
    }
    match url.host_str()? {
        "p1.music.126.net"
        | "p2.music.126.net"
        | "p3.music.126.net"
        | "p4.music.126.net"
        | "p5.music.126.net"
        | "p6.music.126.net"
        | "p7.music.126.net"
        | "p8.music.126.net" => {
            if path.split('/').filter(|s| !s.is_empty()).count() != 2 {
                return None;
            }
        }
        "img1.kuwo.cn"
        | "img2.kuwo.cn"
        | "img3.kuwo.cn"
        | "img4.kuwo.cn"
        | "kwcdn.kuwo.cn"
        | "star.kuwo.cn"
        | "artistpicserver.kuwo.cn" => {
            if !path.starts_with("/star/albumcover/")
                && !path.starts_with("/star/userpl2015/")
                && !path.starts_with("/star/starheads/")
                && !path.starts_with("/star/upload/")
                && !path.starts_with("/wmvpic/")
            {
                return None;
            }
        }
        "y.gtimg.cn" => {
            if !crate::catalog_fields::qq_cover_path(path) {
                return None;
            }
        }
        "i0.hdslb.com" | "i1.hdslb.com" | "i2.hdslb.com" | "i3.hdslb.com" => {
            let rest = path.strip_prefix("/bfs/")?;
            let (bucket, file) = rest.split_once('/')?;
            if !matches!(
                bucket,
                "archive" | "baselabs" | "new_dyn" | "face" | "album" | "bangumi"
            ) || file.contains('/')
            {
                return None;
            }
            let (hash, _) = file.rsplit_once('.')?;
            if !(8..=64).contains(&hash.len())
                || !hash.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return None;
            }
        }
        host @ ("imge.kugou.com" | "imgessl.kugou.com" | "c1.kgimg.com") => {
            if !crate::catalog_fields::kugou_cover_path(host, path) {
                return None;
            }
        }
        "d.musicapp.migu.cn" | "cdnmusic.migu.cn" => {
            if !crate::catalog_fields::migu_cover_path(path) {
                return None;
            }
        }
        "is1-ssl.mzstatic.com"
        | "is2-ssl.mzstatic.com"
        | "is3-ssl.mzstatic.com"
        | "is4-ssl.mzstatic.com"
        | "is5-ssl.mzstatic.com" => {
            if !path.starts_with("/image/thumb/")
                || path.split('/').any(|seg| seg == "." || seg == "..")
            {
                return None;
            }
        }
        _ => return None,
    }
    Some(url)
}
pub(super) fn artwork(v: &Value) -> Option<String> {
    let raw = v.as_str()?.trim();
    if raw.is_empty() || raw.len() > 2048 {
        return None;
    }
    let normalized = if raw.starts_with("//") {
        format!("https:{raw}")
    } else {
        raw.to_owned()
    };
    if let Some(url) = catalog_cover_url(&normalized) {
        return Some(url.to_string());
    }
    // Original NetEase, Kuwo, Kugou, QQ, Migu, and Bilibili metadata still emit
    // public CDN HTTP image references. Only rewrite the exact known public CDN
    // to HTTPS, and then validate the entire canonical image path again.
    // No request is made over HTTP, and no HTTP fallback exists.
    let mut url = Url::parse(&normalized).ok()?;
    if url.scheme() != "http"
        || !matches!(
            url.host_str(),
            Some(
                "p1.music.126.net"
                    | "p2.music.126.net"
                    | "p3.music.126.net"
                    | "p4.music.126.net"
                    | "p5.music.126.net"
                    | "p6.music.126.net"
                    | "p7.music.126.net"
                    | "p8.music.126.net"
                    | "img1.kuwo.cn"
                    | "img2.kuwo.cn"
                    | "img3.kuwo.cn"
                    | "img4.kuwo.cn"
                    | "kwcdn.kuwo.cn"
                    | "star.kuwo.cn"
                    | "artistpicserver.kuwo.cn"
                    | "qpic.y.qq.com"
                    | "p.qpic.cn"
                    | "y.gtimg.cn"
                    | "i0.hdslb.com"
                    | "i1.hdslb.com"
                    | "i2.hdslb.com"
                    | "i3.hdslb.com"
                    | "imge.kugou.com"
                    | "imgessl.kugou.com"
                    | "c1.kgimg.com"
                    | "d.musicapp.migu.cn"
                    | "cdnmusic.migu.cn"
            )
        )
        || url.port_or_known_default() != Some(80)
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.set_port(None).ok()?;
    url.set_scheme("https").ok()?;
    catalog_cover_url(url.as_str()).map(|u| u.to_string())
}

fn kuwo_short_cover(v: &Value, host: &str, prefix: &str) -> Option<String> {
    let raw = v.as_str()?.trim().trim_start_matches('/');
    if raw.is_empty() || raw.len() > 256 || raw.contains("..") {
        return None;
    }
    // Upgrade Kuwo's 120px song search thumbnails to 300px for crisp UI covers.
    let upgraded = if let Some(rest) = raw.strip_prefix("120/") {
        format!("300/{rest}")
    } else {
        raw.to_owned()
    };
    let candidate = format!("https://{host}{prefix}{upgraded}");
    catalog_cover_url(&candidate).map(|u| u.to_string())
}

fn cover_referer_for(url: &Url) -> Option<&'static str> {
    match url.host_str().unwrap_or("") {
        h if h.ends_with(".hdslb.com") => Some("https://www.bilibili.com/"),
        h if h.ends_with(".music.126.net") => Some("https://music.163.com/"),
        "y.gtimg.cn" | "qpic.y.qq.com" | "p.qpic.cn" => Some("https://y.qq.com/"),
        "imge.kugou.com" | "imgessl.kugou.com" | "c1.kgimg.com" => Some("https://www.kugou.com/"),
        "d.musicapp.migu.cn" | "cdnmusic.migu.cn" => Some("https://music.migu.cn/"),
        h if h.ends_with(".kuwo.cn") => Some("https://www.kuwo.cn/"),
        _ => None,
    }
}

async fn download_validated_cover(initial: Url) -> Result<Option<bytes::Bytes>, CatalogError> {
    let mut current = initial;
    for hop in 0..=3usize {
        let mut req = client()?
            .get(current.clone())
            .header(
                "User-Agent",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            );
        if let Some(referer) = cover_referer_for(&current) {
            req = req.header("Referer", referer);
        }
        let mut response = req.send().await.map_err(|_| CatalogError::Network)?;
        if response.status().is_redirection() {
            if hop == 3 {
                return Ok(None);
            }
            let Some(loc) = response
                .headers()
                .get(zed_reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
            else {
                return Ok(None);
            };
            let Ok(joined) = current.join(loc) else {
                return Ok(None);
            };
            let Some(validated) = catalog_cover_url(joined.as_str()) else {
                return Ok(None);
            };
            current = validated;
            continue;
        }
        if !response.status().is_success() {
            return Ok(None);
        }
        let image_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !image_type.trim().to_ascii_lowercase().starts_with("image/")
            || response
                .content_length()
                .is_some_and(|n| n > MAX_RESPONSE as u64)
        {
            return Ok(None);
        }
        let mut data = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| CatalogError::Network)? {
            if chunk.len() > MAX_RESPONSE.saturating_sub(data.len()) {
                return Err(CatalogError::Limit);
            }
            data.extend_from_slice(&chunk);
        }
        return Ok((!data.is_empty()).then(|| bytes::Bytes::from(data)));
    }
    Ok(None)
}

/// Scoped cover-only downloader used by the existing bounded image decoder
/// and renderer cache. Do not use the generic online media URL client.
pub async fn fetch_catalog_cover(raw: &str) -> Result<Option<bytes::Bytes>, CatalogError> {
    static GATE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let Some(url) = catalog_cover_url(raw) else {
        return Ok(None);
    };
    let _permit = GATE.acquire().await.map_err(|_| CatalogError::Network)?;
    if let Some(bytes) = download_validated_cover(url.clone()).await? {
        return Ok(Some(bytes));
    }
    // Kuwo's 120px -> 300px upgrade can occasionally 404 on older catalog entries;
    // retry the verified 120px path once before giving up.
    if url.host_str().is_some_and(|h| h.ends_with(".kuwo.cn"))
        && url.path().contains("/star/albumcover/300/")
    {
        let fallback_str = url.as_str().replace("/star/albumcover/300/", "/star/albumcover/120/");
        if let Some(fallback_url) = catalog_cover_url(&fallback_str) {
            return download_validated_cover(fallback_url).await;
        }
    }
    Ok(None)
}

/// Disk-cached + in-flight-coalesced variant of `fetch_catalog_cover` for UI
/// cover lists (`ManagedImageKey::CatalogCover`) so scrolling 30-row search
/// results does not re-download the same validated CDN artwork repeatedly.
pub async fn fetch_catalog_cover_cached(raw: &str) -> Result<Option<bytes::Bytes>, CatalogError> {
    let Some(url) = catalog_cover_url(raw) else {
        return Ok(None);
    };
    let canonical = url.to_string();
    let cache_key = format!("catalog:{canonical}");
    crate::media::http_source::fetch_or_cache_cover_bytes(&cache_key, || {
        fetch_catalog_cover(&canonical)
    })
    .await
}

fn item(provider: CatalogProvider, category: CatalogCategory, v: &Value) -> Option<CatalogItem> {
    use CatalogCategory::*;
    let mut r = CatalogItem {source_fields:None,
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
            r.artwork = kuwo_short_cover(&v["web_albumpic_short"], "img4.kuwo.cn", "/star/albumcover/")
                .or_else(|| artwork(&v["hts_albumpic"]))
                .or_else(|| artwork(&v["albumpic"]))
                .or_else(|| artwork(&v["hts_MVPIC"]))
                .or_else(|| kuwo_short_cover(&v["web_artistpic_short"], "img1.kuwo.cn", "/star/starheads/"));
        }
        (CatalogProvider::Kuwo, Albums) => {
            r.id = id(&v["albumid"])?;
            r.title = text(&v["name"]);
            r.artist = text(&v["artist"]);
            r.count = number(&v["musiccnt"]);
            r.artwork = artwork(&v["hts_img"]).or_else(|| artwork(&v["img"]));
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
        (CatalogProvider::Bilibili|CatalogProvider::Kugou|CatalogProvider::Migu|CatalogProvider::Tencent,_)=>return None,
    }
    (!r.title.is_empty()).then_some(r)
}

pub(super) fn parse_json(provider: CatalogProvider, data: &[u8]) -> Result<Value, CatalogError> {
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
    Ok(v)
}

/// Collection detail metadata, with strict collection identity. It does not
/// confer access to media, lyrics, or private collections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogDetail {
    pub collection: CatalogItem,
    pub tracks: Vec<CatalogItem>,
    pub total: Option<u64>,
    pub play_count: Option<u64>,
}

fn detail_endpoint(item: &CatalogItem) -> Result<Url, CatalogError> {
    if id(&Value::String(item.id.clone())).as_deref() != Some(item.id.as_str()) {
        return Err(CatalogError::InvalidQuery);
    }
    let url = match (item.provider, item.category) {
        (CatalogProvider::Kuwo, CatalogCategory::Albums) => {
            let mut url = Url::parse("https://search.kuwo.cn/r.s").expect("static URL");
            url.query_pairs_mut()
                .append_pair("stype", "albuminfo")
                .append_pair("albumid", &item.id)
                .append_pair("pn", "0")
                .append_pair("rn", "1000")
                .append_pair("rformat", "json")
                .append_pair("encoding", "utf8")
                .append_pair("vipver", "MUSIC_9.1.0");
            url
        }
        (CatalogProvider::Netease, CatalogCategory::Albums) => {
            let mut url = Url::parse("https://music.163.com/api/v1/album/").expect("static URL");
            url.path_segments_mut()
                .expect("hierarchical URL")
                .pop_if_empty()
                .push(&item.id);
            url
        }
        (CatalogProvider::Netease, CatalogCategory::Playlists) => {
            let mut url =
                Url::parse("https://music.163.com/api/v6/playlist/detail").expect("static URL");
            url.query_pairs_mut()
                .append_pair("n", "1000")
                .append_pair("s", "0")
                .append_pair("id", &item.id);
            url
        }
        // Original platform_catalog.cpp has no Kuwo playlist-detail endpoint.
        _ => return Err(CatalogError::UnsupportedResponse),
    };
    Ok(url)
}

pub async fn collection_detail(item: &CatalogItem) -> Result<CatalogDetail, CatalogError> {
    if item.provider == CatalogProvider::Bilibili {
        return super::bilibili_catalog::detail(item).await;
    }
    if item.provider==CatalogProvider::Kugou{return super::kugou_catalog::detail(item).await;}
    if item.provider==CatalogProvider::Migu{return super::migu_catalog::detail(item).await;}
    if item.provider==CatalogProvider::Tencent{return super::qq_catalog::detail(item).await;}
    if item.provider == CatalogProvider::Kuwo && item.category == CatalogCategory::Playlists {
        return kuwo_playlist_detail(item).await;
    }
    let url = detail_endpoint(item)?;
    let netease = if item.provider == CatalogProvider::Netease {
        Some(super::account::NeteaseCatalogSession::new()?)
    } else { None };
    let raw = match &netease {
        Some(session) => session.get(url).await?,
        None => request_metadata(item.provider, url).await?,
    };
    let mut detail = parse_detail(item, &raw)?;
    if let Some(session) = netease.as_ref().filter(|_| item.category == CatalogCategory::Playlists) {
        let v = parse_json(item.provider, &raw)?;
        let order = playlist_order(&v["playlist"]["trackIds"]);
        if !order.is_empty() {
            detail.total = Some(detail.total.unwrap_or(0).max(order.len() as u64));
            let mut ordered = detail
                .tracks
                .drain(..)
                .filter(|r| order.contains(&r.id))
                .map(|r| (r.id.clone(), r))
                .collect::<std::collections::HashMap<_, _>>();
            // Original CollectionService batches at most 100 declared metadata
            // IDs in playlist order, retaining one provider session. Never query
            // audio or hidden IDs; an account revocation discards the old result.
            for chunk in order.chunks(100) {
                let batch: Vec<_> = chunk
                    .iter()
                    .filter(|id| !ordered.contains_key(*id))
                    .cloned()
                    .collect();
                if batch.is_empty() {
                    continue;
                }
                let mut url =
                    Url::parse("https://music.163.com/api/song/detail/").expect("static URL");
                url.query_pairs_mut()
                    .append_pair("ids", &format!("[{}]", batch.join(",")));
                let data = match session.get(url).await {
                    Ok(data) => data,
                    Err(CatalogError::Account) => return Err(CatalogError::Account),
                    Err(_) => break,
                };
                let Ok(response) = parse_json(CatalogProvider::Netease, &data) else {
                    break;
                };
                let Ok(rows) = batch_tracks(&response, &batch) else {
                    break;
                };
                ordered.extend(rows.into_iter().map(|r| (r.id.clone(), r)));
            }
            detail.tracks = order.iter().filter_map(|id| ordered.remove(id)).collect();
        }
    }
    if netease.as_ref().is_some_and(|session| !session.current()) { return Err(CatalogError::Account); }
    Ok(detail)
}
// Original CollectionService::page; this endpoint returns public metadata only.
async fn kuwo_playlist_detail(item: &CatalogItem) -> Result<CatalogDetail, CatalogError> {
    if id(&Value::String(item.id.clone())).as_deref() != Some(item.id.as_str()) {
        return Err(CatalogError::InvalidQuery);
    }
    let mut collection = item.clone();
    let mut tracks = Vec::new();
    let mut seen = HashSet::new();
    let mut total = item.count;
    let mut play_count = None;
    for page in 0..50 {
        let mut url=Url::parse("https://nplserver.kuwo.cn/pl.svc?op=getlistinfo&encode=utf8&keyset=pl2012&identity=kuwo&pcmp4=1&vipver=MUSIC_9.0.5.0_W1&newver=1").expect("static");
        url.query_pairs_mut()
            .append_pair("pid", &item.id)
            .append_pair("pn", &page.to_string())
            .append_pair("rn", "100");
        let v = match request_metadata(CatalogProvider::Kuwo, url)
            .await
            .and_then(|b| parse_json(CatalogProvider::Kuwo, &b))
        {
            Ok(v) => v,
            Err(e) if page == 0 => return Err(e),
            Err(_) => break,
        };
        if v["result"].as_str() != Some("ok") || id(&v["id"]).as_deref() != Some(item.id.as_str()) {
            if page == 0 {
                return Err(CatalogError::UnsupportedResponse);
            } else {
                break;
            }
        }
        let Some(a) = v["musiclist"].as_array().filter(|a| a.len() <= 100) else {
            if page == 0 {
                return Err(CatalogError::UnsupportedResponse);
            } else {
                break;
            }
        };
        if page == 0 {
            let title = text(&v["title"]);
            if !title.is_empty() {
                collection.title = title
            }
            let author = text(&v["uname"]);
            if !author.is_empty() {
                collection.artist = author
            }
            collection.artwork = artwork(&v["pic"]).or(collection.artwork);
            total = number(&v["total"]).or(total);
            collection.count = total;
            play_count = number(&v["playnum"]);
        }
        let before = tracks.len();
        for r in a {
            let Some(track_id) = id(&r["id"]) else {
                continue;
            };
            let title = text(&r["name"]);
            if title.is_empty() || !seen.insert(track_id.clone()) {
                continue;
            }
            tracks.push(CatalogItem {source_fields:None,
                provider: CatalogProvider::Kuwo,
                category: CatalogCategory::Songs,
                id: track_id,
                title,
                artist: text(&r["artist"]),
                album: text(&r["album"]),
                album_id: id(&r["albumid"]),
                duration_ms: number(&r["duration"]).and_then(|s| s.checked_mul(1000)),
                count: None,
                artwork: artwork(&r["albumpic"])
                    .or_else(|| artwork(&r["hts_albumpic"]))
                    .or_else(|| kuwo_short_cover(&r["web_albumpic_short"], "img4.kuwo.cn", "/star/albumcover/")),
            });
        }
        if a.len() < 100
            || tracks.len() == before
            || total.is_some_and(|n| tracks.len() as u64 >= n)
        {
            break;
        }
    }
    Ok(CatalogDetail {
        collection,
        tracks,
        total,
        play_count,
    })
}
fn playlist_order(values: &Value) -> Vec<String> {
    let mut seen = HashSet::new();
    values
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| id(&r["id"]))
        .filter(|id| seen.insert(id.clone()))
        .take(5000)
        .collect()
}
fn batch_tracks(response: &Value, batch: &[String]) -> Result<Vec<CatalogItem>, CatalogError> {
    if number(&response["code"]) != Some(200) {
        return Err(CatalogError::Service);
    }
    let rows = response["songs"]
        .as_array()
        .ok_or(CatalogError::UnsupportedResponse)?;
    if rows.len() > 1000 {
        return Err(CatalogError::Limit);
    }
    let expected: HashSet<_> = batch.iter().collect();
    let mut seen = HashSet::new();
    Ok(rows
        .iter()
        .filter_map(|r| item(CatalogProvider::Netease, CatalogCategory::Songs, r))
        .filter(|r| expected.contains(&r.id) && seen.insert(r.id.clone()))
        .collect())
}

fn parse_detail(item: &CatalogItem, data: &[u8]) -> Result<CatalogDetail, CatalogError> {
    let v = parse_json(item.provider, data)?;
    let (parent, key, id_key, total_key) = match (item.provider, item.category) {
        (CatalogProvider::Kuwo, CatalogCategory::Albums) => (&v, "musiclist", "albumid", "songnum"),
        (CatalogProvider::Netease, category) => {
            if number(&v["code"]) != Some(200) {
                return Err(CatalogError::Service);
            }
            match category {
                CatalogCategory::Albums => (&v["album"], "songs", "id", "size"),
                CatalogCategory::Playlists => (&v["playlist"], "tracks", "id", "trackCount"),
                _ => return Err(CatalogError::UnsupportedResponse),
            }
        }
        _ => return Err(CatalogError::UnsupportedResponse),
    };
    if id(&parent[id_key]).as_deref() != Some(item.id.as_str()) {
        return Err(CatalogError::UnsupportedResponse);
    }
    let array =
        if item.provider == CatalogProvider::Netease && item.category == CatalogCategory::Albums {
            v.get(key).or_else(|| parent.get(key))
        } else {
            parent.get(key)
        }
        .and_then(Value::as_array)
        .ok_or(CatalogError::UnsupportedResponse)?;
    if array.len() > 1000 {
        return Err(CatalogError::Limit);
    }
    let mut collection = item.clone();
    let title = text(&parent["name"]);
    if !title.is_empty() {
        collection.title = title;
    }
    let artist = match (item.provider, item.category) {
        (CatalogProvider::Kuwo, _) => text(&parent["artist"]),
        (_, CatalogCategory::Albums) => text(&parent["artist"]["name"]),
        (_, _) => text(&parent["creator"]["nickname"]),
    };
    if !artist.is_empty() {
        collection.artist = artist;
    }
    let total = number(&parent[total_key]).or(item.count);
    collection.count = total;
    collection.artwork = match (item.provider, item.category) {
        (CatalogProvider::Kuwo, _) => artwork(&parent["hts_img"]).or_else(|| artwork(&parent["img"])),
        (_, CatalogCategory::Albums) => artwork(&parent["picUrl"]),
        (_, _) => artwork(&parent["coverImgUrl"]),
    }
    .or(collection.artwork);
    let mut seen = HashSet::new();
    let tracks: Vec<_> = array
        .iter()
        .filter_map(|row| {
            if item.provider != CatalogProvider::Kuwo {
                return self::item(item.provider, CatalogCategory::Songs, row);
            }
            let mut track = CatalogItem {source_fields:None,
                provider: item.provider,
                category: CatalogCategory::Songs,
                id: id(&row["id"])?,
                title: text(row.get("name").unwrap_or(&row["songname"])),
                artist: text(&row["artist"]),
                album: text(&row["album"]),
                album_id: Some(item.id.clone()),
                duration_ms: number(&row["duration"]).and_then(|v| v.checked_mul(1000)),
                count: None,
                artwork: artwork(&row["albumpic"])
                    .or_else(|| artwork(&row["hts_albumpic"]))
                    .or_else(|| kuwo_short_cover(&row["web_albumpic_short"], "img4.kuwo.cn", "/star/albumcover/"))
                    .or_else(|| collection.artwork.clone()),
            };
            if track.album.is_empty() {
                track.album = collection.title.clone();
            }
            if track.artist.is_empty() {
                track.artist = collection.artist.clone();
            }
            (!track.title.is_empty()).then_some(track)
        })
        .filter(|row| seen.insert(row.id.clone()))
        .collect();
    if !array.is_empty() && tracks.is_empty() {
        return Err(CatalogError::UnsupportedResponse);
    }
    Ok(CatalogDetail {
        collection,
        total,
        tracks,
        play_count: number(&parent["playCount"]),
    })
}

/// Original Discover metadata: public directories and previews, plus optional
/// account-scoped daily recommendations. No media.
#[derive(Debug, Clone)]
pub struct HomeCollection {
    pub item: CatalogItem,
    pub subtitle: String,
    pub play_count: Option<u64>,
}
#[derive(Debug)]
pub struct CatalogHome {
    pub recommendations: Result<Vec<HomeCollection>, CatalogError>,
    pub charts: Result<Vec<HomeCollection>, CatalogError>,
    pub previews: [Result<CatalogDetail, CatalogError>; 2],
    pub daily: Result<(Vec<CatalogItem>, bool), CatalogError>,
}

async fn wy_metadata(path: &'static str) -> Result<Value, CatalogError> {
    let url = Url::parse(&format!("https://music.163.com{path}")).expect("static URL");
    let v = parse_json(
        CatalogProvider::Netease,
        &request_metadata(CatalogProvider::Netease, url).await?,
    )?;
    if number(&v["code"]) != Some(200) {
        return Err(CatalogError::Service);
    }
    Ok(v)
}

fn home_collections(v: &Value, cap: usize) -> Result<Vec<HomeCollection>, CatalogError> {
    let rows = v.as_array().ok_or(CatalogError::UnsupportedResponse)?;
    if rows.len() > 1000 {
        return Err(CatalogError::Limit);
    }
    let mut seen = HashSet::new();
    let values: Vec<_> = rows
        .iter()
        .filter_map(|r| {
            let mut entry = item(CatalogProvider::Netease, CatalogCategory::Playlists, r)?;
            entry.artwork = artwork(r.get("coverImgUrl").unwrap_or(&r["picUrl"]));
            Some(HomeCollection {
                item: entry,
                subtitle: text(&r["updateFrequency"]),
                play_count: number(&r["playCount"]),
            })
        })
        .filter(|r| seen.insert(r.item.id.clone()))
        .take(cap)
        .collect();
    if !rows.is_empty() && values.is_empty() {
        return Err(CatalogError::UnsupportedResponse);
    }
    Ok(values)
}
async fn home_recommendations() -> Result<Vec<HomeCollection>, CatalogError> {
    let v = wy_metadata("/api/personalized/playlist?limit=12&total=true&n=1000").await?;
    home_collections(&v["result"], 12)
}
async fn home_charts() -> Result<Vec<HomeCollection>, CatalogError> {
    let v = wy_metadata("/api/toplist").await?;
    home_collections(&v["list"], 1000)
}
async fn home_preview(
    id: &'static str,
    title: &'static str,
    path: &'static str,
) -> Result<CatalogDetail, CatalogError> {
    let raw = request_metadata(
        CatalogProvider::Netease,
        Url::parse(&format!("https://music.163.com{path}")).expect("static URL"),
    )
    .await?;
    let initial = CatalogItem {source_fields:None,
        provider: CatalogProvider::Netease,
        category: CatalogCategory::Playlists,
        id: id.into(),
        title: title.into(),
        artist: String::new(),
        album: String::new(),
        album_id: None,
        duration_ms: None,
        count: None,
        artwork: None,
    };
    let mut result = parse_detail(&initial, &raw)?;
    result.tracks.truncate(5);
    Ok(result)
}
fn daily_rows(values: &Value, nested_song: bool) -> Result<Vec<CatalogItem>, CatalogError> {
    let rows = values.as_array().ok_or(CatalogError::UnsupportedResponse)?;
    if rows.len() > 1000 {
        return Err(CatalogError::Limit);
    }
    let mut seen = HashSet::new();
    let tracks: Vec<_> = rows
        .iter()
        .filter_map(|r| {
            item(
                CatalogProvider::Netease,
                CatalogCategory::Songs,
                if nested_song { &r["song"] } else { r },
            )
        })
        .filter(|r| seen.insert(r.id.clone()))
        .take(30)
        .collect();
    if tracks.is_empty() {
        return Err(CatalogError::UnsupportedResponse);
    }
    Ok(tracks)
}
async fn home_daily() -> Result<(Vec<CatalogItem>, bool), CatalogError> {
    let session = super::account::NeteaseCatalogSession::new()?;
    let url = Url::parse("https://music.163.com/api/v3/discovery/recommend/songs").expect("static daily endpoint");
    let personalized = async {
        let raw = session.get(url).await?;
        let v = parse_json(CatalogProvider::Netease, &raw)?;
        if number(&v["code"]) != Some(200) { return Err(CatalogError::Service); }
        daily_rows(&v["data"]["dailySongs"], false)
    }.await;
    if !session.current() { return Err(CatalogError::Account); }
    match personalized {
        Ok(rows) => return Ok((rows, false)),
        Err(error) if session.has_account() || error == CatalogError::Account => return Err(error),
        Err(_) => {}
    }
    // Preserve the existing explicitly labelled public fallback only for an
    // anonymous session. Don't mask an authenticated failure or revoke race.
    let v = wy_metadata("/api/personalized/newsong?limit=30&type=recommend").await?;
    let rows = daily_rows(&v["result"], true)?;
    if !session.current() { return Err(CatalogError::Account); }
    Ok((rows, true))
}
/// Mirrors the five original CollectionService refresh operations. Only the
/// explicit daily metadata endpoint can use a stored NetEase account; charts,
/// public recommendations and preview requests remain anonymous.
pub async fn discover_home() -> CatalogHome {
    let (recommendations, charts, new, hot, daily) = tokio::join!(
        home_recommendations(),
        home_charts(),
        home_preview(
            "3779629",
            "New songs",
            "/api/v6/playlist/detail?n=5&s=0&id=3779629"
        ),
        home_preview(
            "3778678",
            "Hot songs",
            "/api/v6/playlist/detail?n=5&s=0&id=3778678"
        ),
        home_daily()
    );
    CatalogHome {
        recommendations,
        charts,
        previews: [new, hot],
        daily,
    }
}

fn parse_response(
    provider: CatalogProvider,
    category: CatalogCategory,
    data: &[u8],
) -> Result<CatalogPage, CatalogError> {
    use CatalogCategory::*;
    let v = parse_json(provider, data)?;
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
                // Distinguish the observed provider flag from a generic
                // malformed payload; do not infer region from a status code,
                // decrypt the opaque body, or retry via a different network.
                return Err(if v["abroad"].as_bool() == Some(true) && v["result"].is_string() {
                    CatalogError::OverseasCatalog
                } else {
                    CatalogError::UnsupportedResponse
                });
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
        CatalogProvider::Bilibili|CatalogProvider::Kugou|CatalogProvider::Migu|CatalogProvider::Tencent=>return Err(CatalogError::UnsupportedResponse),
    };
    let total = number(&parent[total_key]);
    let values = match parent.get(rows_key) {
        Some(Value::Array(rows)) => rows,
        None if total == Some(0) => {
            return Ok(CatalogPage {
                rows: Vec::new(),
                total,
                page_count: None,
                partial: false,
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
    Ok(CatalogPage { rows, total, page_count: None, partial: false })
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
    #[tokio::test]
    #[ignore = "public metadata only, deliberate network probe"]
    async fn live_discover_and_collection_probe() {
        let home = discover_home().await;
        println!(
            "recommendations={:?}, charts={:?}, daily={:?}, previews={:?}",
            home.recommendations.as_ref().map(|r| r.len()),
            home.charts.as_ref().map(|r| r.len()),
            home.daily.as_ref().map(|(r, f)| (r.len(), *f)),
            home.previews
                .iter()
                .map(|r| r.as_ref().map(|d| d.tracks.len()))
                .collect::<Vec<_>>()
        );
        if let Ok(rows) = home.recommendations {
            if let Some(r) = rows.first() {
                println!(
                    "NetEase detail={:?}",
                    collection_detail(&r.item)
                        .await
                        .map(|r| (r.tracks.len(), r.total))
                );
            }
        }
        let found = search(
            CatalogProvider::Kuwo,
            CatalogCategory::Albums,
            "Beethoven",
            1,
        )
        .await
        .unwrap();
        let d = collection_detail(&found.rows[0]).await.unwrap();
        println!("Kuwo album tracks={}, total={:?}", d.tracks.len(), d.total);
    }
    #[test]
    fn catalog_cover_hosts_paths_and_transport() {
        assert!(catalog_cover_url("https://p2.music.126.net/abc==/123.jpg").is_some());
        assert!(catalog_cover_url("https://p4.music.126.net/abc==/123.jpg?param=300y300").is_some());
        assert!(catalog_cover_url("https://img4.kuwo.cn/star/albumcover/240/a/1.jpg").is_some());
        assert!(catalog_cover_url("https://img1.kuwo.cn/star/starheads/300/s4s88/15/602493211.jpg").is_some());
        assert!(catalog_cover_url("https://img3.kuwo.cn/wmvpic/324/17/5/1944931085.jpg").is_some());
        let kw_song = parse_response(
            CatalogProvider::Kuwo,
            CatalogCategory::Songs,
            br#"{'abslist':[{'MUSICRID':'MUSIC_123','SONGNAME':'Shape','ARTIST':'Ed','ALBUM':'Divide','ALBUMID':'9','DURATION':'200','web_albumpic_short':'120/69/77/2471616179.jpg'}],'TOTAL':'1'}"#,
        )
        .unwrap();
        assert_eq!(
            kw_song.rows[0].artwork.as_deref(),
            Some("https://img4.kuwo.cn/star/albumcover/300/69/77/2471616179.jpg")
        );
        assert!(
            catalog_cover_url("https://qpic.y.qq.com/music_cover/abcDEFGH012345/300?n=1").is_some()
        );
        assert!(
            artwork(&Value::String(
                "http://qpic.y.qq.com/music_cover/abcDEFGH012345/300?n=1".into()
            ))
            .is_some()
        );
        assert!(
            catalog_cover_url("https://img1.kuwo.cn/star/userpl2015/84/22/cover_500.jpg").is_some()
        );
        assert!(
            catalog_cover_url("https://d.musicapp.migu.cn/data/oss/service98/00/1w/os/cover.png")
                .is_some()
        );
        assert_eq!(
            artwork(&Value::String(
                "http://p1.music.126.net/abc==/123.jpg".into()
            ))
            .as_deref(),
            Some("https://p1.music.126.net/abc==/123.jpg")
        );
        assert!(
            artwork(&Value::String(
                "http://p1.music.126.net.evil/abc/123.jpg".into()
            ))
            .is_none()
        );
        assert!(
            artwork(&Value::String(
                "http://p1.music.126.net/abc/123.jpg?token=private".into()
            ))
            .is_none()
        );
        for bad in [
            "http://p2.music.126.net/a/b.jpg",
            "https://p2.music.126.net.evil/a/b.jpg",
            "https://user@p2.music.126.net/a/b.jpg",
            "https://p2.music.126.net:444/a/b.jpg",
            "https://p2.music.126.net/a/b.jpg?token=secret",
            "https://qpic.y.qq.com/music_cover/abcDEFGH012345/300?token=secret",
            "https://qpic.y.qq.com/music_cover/abcDEFGH012345/999?n=1",
            "https://img4.kuwo.cn/api/a.jpg",
            "https://d.musicapp.migu.cn/api/a.jpg",
            "https://d.musicapp.migu.cn/data/oss/service98/a.jpg?token=private",
            "https://p2.music.126.net/a/b.mp3",
            "https://127.0.0.1/a/b.jpg",
            "https://p2.music.126.net/a/b%2fsecret.jpg",
        ] {
            assert!(catalog_cover_url(bad).is_none(), "{bad}");
        }
    }
    #[test]
    fn home_parsers_preserve_identity_and_no_fake_empty() {
        let v = serde_json::json!([{"id":7,"name":"Same","picUrl":"https://example.test/a","playCount":3.0}, {"id":8,"name":"Same"}, {"id":7,"name":"dup"}]);
        let list = home_collections(&v, 12).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].play_count, Some(3));
        assert!(home_collections(&Value::String("opaque".into()), 12).is_err());
        let daily = serde_json::json!([{"song":{"id":1,"name":"Song","duration":1000,"artists":[{"name":"A"}]}}]);
        assert_eq!(daily_rows(&daily, true).unwrap()[0].duration_ms, Some(1000));
        assert!(daily_rows(&daily, false).is_err());
    }
    #[test]
    fn detail_identity_and_metadata_only() {
        let a = item(
            CatalogProvider::Kuwo,
            CatalogCategory::Albums,
            &serde_json::json!({"albumid":"12","name":"A"}),
        )
        .unwrap();
        let detail = parse_detail(&a, br"{'albumid':'12','name':'A&amp;B','songnum':'3','musiclist':[{'id':'34','name':'First','artist':'X','duration':'123'},{'id':'35','name':'First','duration':'45'},{'id':'34','name':'Duplicate'}]}").unwrap();
        assert_eq!(detail.collection.title, "A&B");
        assert_eq!(detail.total, Some(3));
        assert_eq!(detail.tracks.len(), 2);
        assert_eq!(detail.tracks[0].duration_ms, Some(123000));
        assert_eq!(detail.tracks[1].album_id.as_deref(), Some("12"));
        assert!(matches!(
            parse_detail(&a, br"{'albumid':'13','musiclist':[]}"),
            Err(CatalogError::UnsupportedResponse)
        ));
        let mut wrong = a.clone();
        wrong.id = "12&evil=1".into();
        assert!(detail_endpoint(&wrong).is_err());
        wrong = a.clone();
        wrong.category = CatalogCategory::Playlists;
        assert!(detail_endpoint(&wrong).is_err());
    }

    #[test]
    fn public_playlist_batches_only_declared_ids_and_order() {
        let declared = serde_json::json!([{"id":4},{"id":3},{"id":4},{"id":0},{"id":"bad"}]);
        let order = playlist_order(&declared);
        assert_eq!(order, vec!["4", "3"]);
        let response = serde_json::json!({"code":200,"songs":[{"id":3,"name":"Same"},{"id":999,"name":"Foreign"},{"id":4,"name":"Same"},{"id":3,"name":"dup"}]});
        let rows = batch_tracks(&response, &order).unwrap();
        assert_eq!(rows.len(), 2);
        let mut map = rows
            .into_iter()
            .map(|r| (r.id.clone(), r))
            .collect::<std::collections::HashMap<_, _>>();
        let ordered: Vec<_> = order.iter().filter_map(|id| map.remove(id)).collect();
        assert_eq!(ordered[0].id, "4");
        assert_eq!(ordered[1].id, "3");
    }

    #[test]
    fn netease_collection_identity_and_no_opaque_response() {
        let a = item(
            CatalogProvider::Netease,
            CatalogCategory::Playlists,
            &serde_json::json!({"id":10,"name":"List"}),
        )
        .unwrap();
        let valid = br#"{"code":200,"playlist":{"id":10,"name":"List","trackCount":2,"tracks":[{"id":3,"name":"Track","ar":[{"name":"Artist"}],"dt":1000}]}}"#;
        let d = parse_detail(&a, valid).unwrap();
        assert_eq!(d.total, Some(2));
        assert_eq!(d.tracks[0].artist, "Artist");
        assert!(parse_detail(&a, br#"{"code":200,"playlist":"opaque"}"#).is_err());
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
            Err(CatalogError::OverseasCatalog)
        );
        for response in [
            br#"{"code":200,"result":"opaque"}"#.as_slice(),
            br#"{"code":200,"result":"opaque","abroad":false}"#.as_slice(),
            br#"{"code":200,"result":null,"abroad":true}"#.as_slice(),
        ] {
            assert_eq!(parse_response(CatalogProvider::Netease, CatalogCategory::Songs, response),
                Err(CatalogError::UnsupportedResponse));
        }
        let readable = parse_response(CatalogProvider::Netease, CatalogCategory::Songs,
            br#"{"code":200,"abroad":true,"result":{"songCount":0,"songs":[]}}"#).unwrap();
        assert!(readable.rows.is_empty());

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

#[cfg(test)]
#[tokio::test]
#[ignore = "public NetEase playlist metadata and comments only; no account or media"]
async fn live_netease_public_comment_probe(){
    let entries=super::playlist_catalog::list(super::playlist_catalog::Provider::Netease,true,"").await.unwrap();
    let item=entries.iter().find_map(|entry|entry.detail()).expect("public playlist metadata");
    let raw=request_metadata(CatalogProvider::Netease,detail_endpoint(&item).unwrap()).await.unwrap();
    let detail=parse_detail(&item,&raw).unwrap();
    let song=detail.tracks.first().expect("public declared song metadata");
    let page=super::comments::fetch(CatalogProvider::Netease,&song.id,super::comments::Sort::Latest,0).await.unwrap();
    eprintln!("Public NetEase comment response accepted: {} rows, pagination={}",page.comments.len(),page.has_more);
}
