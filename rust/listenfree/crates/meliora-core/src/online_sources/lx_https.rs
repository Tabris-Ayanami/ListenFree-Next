//! Parent-controlled HTTPS transport for the LX child protocol.
//!
//! Runtime requests are grant-bound. A separate explicit review download
//! only captures inert bytes and never authorizes execution.
//! Callers must obtain an explicit per-origin user approval and enforce OS
//! process isolation before allowing actual third-party scripts. A returned
//! URL is only lexically checked here: the actual media/image client must
//! independently pin/validate its own connection before real use.
use super::lx_host::{HostError, Result, SourceHostTransport};
use crate::{
    source_origin_policy::{
        MAX_ORIGINS, canonical_approved_origins, checked_https, checked_public_url, public_address,
    },
    source_store::SourceGrant,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::Read,
    net::{IpAddr, SocketAddr},
    time::Duration,
};
use url::Url;
use zed_reqwest::{
    Client, Method, StatusCode,
    header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, LOCATION, USER_AGENT},
};

const MAX_BODY: usize = 256 * 1024;
const PUBLIC_MAX_BODY: usize = 1024 * 1024;
const MAX_REPLY: usize = 512 * 1024;
const PUBLIC_MAX_REPLY: usize = 2 * 1024 * 1024;
const MAX_DNS_ANSWERS: usize = 16;
const MAX_REQUEST: Duration = Duration::from_secs(4);
const HTTPS_CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const PUBLIC_DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);
const PUBLIC_MAX_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_PUBLIC_REDIRECTS: usize = 5;

fn is_tun_fake_ipv4(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v) if v.octets()[0] == 198 && matches!(v.octets()[1], 18 | 19))
}

#[cfg(test)]
fn validate_dns_answers_for_port(answers: &[SocketAddr], expected_port: u16) -> Result<()> {
    if answers.is_empty()
        || answers.len() > MAX_DNS_ANSWERS
        || answers
            .iter()
            .any(|a| !public_address(a.ip()) || a.port() != expected_port)
    {
        return Err(HostError::NetworkPolicy);
    }
    Ok(())
}

/// Public-mode DNS validation: blocks all loopback, RFC1918 private, link-local,
/// CGNAT, metadata, multicast, and unspecified ranges, while permitting TUN
/// Fake-IP (`198.18.0.0/15`) ONLY when resolving a validated public domain name
/// (never for literal IP URLs).
fn validate_dns_answers_for_public(
    answers: &[SocketAddr],
    expected_port: u16,
    is_domain: bool,
) -> Result<()> {
    if answers.is_empty()
        || answers.len() > MAX_DNS_ANSWERS
        || answers.iter().any(|a| {
            a.port() != expected_port
                || !(public_address(a.ip()) || (is_domain && is_tun_fake_ipv4(a.ip())))
        })
    {
        return Err(HostError::NetworkPolicy);
    }
    Ok(())
}

fn has_configured_proxy_env() -> bool {
    [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ]
    .iter()
    .any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()))
}

fn apply_env_root_certs(
    mut builder: zed_reqwest::ClientBuilder,
) -> Result<zed_reqwest::ClientBuilder> {
    if let Some(path) = std::env::var_os("SSL_CERT_FILE").filter(|p| !p.is_empty()) {
        const MAX_CA_BYTES: u64 = 1024 * 1024;
        let file = std::fs::File::open(path).map_err(|_| HostError::NetworkPolicy)?;
        let mut pem = Vec::new();
        file.take(MAX_CA_BYTES + 1)
            .read_to_end(&mut pem)
            .map_err(|_| HostError::NetworkPolicy)?;
        if pem.len() as u64 > MAX_CA_BYTES {
            return Err(HostError::Limit);
        }
        let certs =
            zed_reqwest::Certificate::from_pem_bundle(&pem).map_err(|_| HostError::NetworkPolicy)?;
        if certs.is_empty() {
            return Err(HostError::NetworkPolicy);
        }
        for cert in certs {
            builder = builder.add_root_certificate(cert);
        }
    }
    Ok(builder)
}

#[cfg(test)]
fn validate_dns_answers(answers: &[SocketAddr]) -> Result<()> {
    validate_dns_answers_for_port(answers, 443)
}

#[derive(Debug, PartialEq, Eq)]
pub struct ApprovedHttpsBroker {
    /// `None` in standard Option 1 mode: allows any public HTTP/HTTPS host
    /// with DNS-pinned public IP enforcement (private/loopback SSRF blocked).
    /// `Some(hosts)` enforces an explicit exact-origin HTTPS:443 allowlist.
    hosts: Option<HashSet<String>>,
    grant: Option<SourceGrant>,
}
impl ApprovedHttpsBroker {
    /// Explicit narrow origin allowlist mode (retained for strict-origin tests).
    pub(crate) fn new(approved_origins: &[String]) -> Result<Self> {
        if approved_origins.is_empty() || approved_origins.len() > MAX_ORIGINS {
            return Err(HostError::Limit);
        }
        let origins =
            canonical_approved_origins(approved_origins).ok_or(HostError::NetworkPolicy)?;
        let hosts = origins
            .iter()
            .map(|raw| checked_https(raw).and_then(|u| u.host_str().map(str::to_owned)))
            .collect::<Option<HashSet<_>>>()
            .ok_or(HostError::NetworkPolicy)?;
        Ok(Self {
            hosts: Some(hosts),
            grant: None,
        })
    }
    /// Production use binds the broker to the active source selection grant.
    /// When the grant has no explicit origin list (standard original UX),
    /// any public HTTP/HTTPS destination is allowed while private/loopback
    /// addresses remain blocked via DNS-pinned public IP validation.
    pub fn from_grant(grant: SourceGrant) -> Result<Self> {
        if !grant.is_current() {
            return Err(HostError::NetworkPolicy);
        }
        let mut broker = match grant.origins() {
            Some(origins) => Self::new(origins)?,
            None => Self {
                hosts: None,
                grant: None,
            },
        };
        broker.grant = Some(grant);
        Ok(broker)
    }
    pub(crate) fn is_origin_restricted(&self) -> bool {
        self.hosts.is_some()
    }
    pub(crate) fn is_current(&self) -> bool {
        self.grant.as_ref().is_some_and(|grant| grant.is_current())
    }
    fn check_grant(&self) -> Result<()> {
        if self.grant.as_ref().is_some_and(|grant| !grant.is_current()) {
            return Err(HostError::NetworkPolicy);
        }
        Ok(())
    }
    fn url(&self, raw: &str) -> Result<Url> {
        self.check_grant()?;
        match &self.hosts {
            Some(hosts) => {
                let u = checked_https(raw).ok_or(HostError::NetworkPolicy)?;
                if !hosts.contains(u.host_str().ok_or(HostError::NetworkPolicy)?) {
                    return Err(HostError::NetworkPolicy);
                }
                Ok(u)
            }
            None => checked_public_url(raw).ok_or(HostError::NetworkPolicy),
        }
    }
    async fn client(&self, u: &Url) -> Result<Client> {
        let timeout = if self.hosts.is_some() {
            Some(MAX_REQUEST)
        } else {
            Some(PUBLIC_MAX_TIMEOUT)
        };
        self.pinned_client(u, timeout).await
    }

    /// For streaming, bound DNS/connect and each read separately; no overall
    /// deadline that would cut off a song. Always validate the raw URL first.
    pub(crate) async fn media_client(&self, raw: &str) -> Result<Client> {
        let url = self.url(raw)?;
        self.pinned_client(&url, None).await
    }

    pub(crate) fn bound_to_selection(
        &self,
        selection: &crate::source_store::SourceSelection,
    ) -> bool {
        self.grant
            .as_ref()
            .is_some_and(|grant| grant.matches_selection(selection))
    }

    pub(crate) fn bound_to(&self, digest: &str) -> bool {
        self.grant
            .as_ref()
            .is_some_and(|grant| grant.digest() == digest)
    }

    pub(crate) fn validate_media_url(&self, raw: &str) -> Result<()> {
        self.url(raw).map(|_| ())
    }

    async fn pinned_client(&self, u: &Url, total_timeout: Option<Duration>) -> Result<Client> {
        let client = if self.hosts.is_some() {
            pinned_public_https(u, total_timeout).await?
        } else {
            pinned_public_http(u, total_timeout).await?
        };
        self.check_grant()?;
        Ok(client)
    }
}

/// Shared bounded public-DNS HTTP/HTTPS primitive. Blocks private/loopback/CGNAT
/// IP targets even if a domain resolves to them or an IP literal is supplied.
/// In standard public mode, honors explicit proxy env vars (after validating
/// the destination is a public domain/IP) and TUN Fake-IP (`198.18.0.0/15`)
/// for validated public domain names.
pub(crate) async fn pinned_public_http(u: &Url, total_timeout: Option<Duration>) -> Result<Client> {
    if !matches!(u.scheme(), "http" | "https")
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
    {
        return Err(HostError::NetworkPolicy);
    }
    checked_public_url(u.as_str()).ok_or(HostError::NetworkPolicy)?;
    let port = u
        .port_or_known_default()
        .filter(|&p| p != 0)
        .ok_or(HostError::NetworkPolicy)?;
    let host = u.host_str().ok_or(HostError::NetworkPolicy)?;
    let is_domain = matches!(u.host(), Some(url::Host::Domain(_)));
    let mut builder = Client::builder()
        .redirect_policy(zed_reqwest::redirect::Policy::none())
        .https_only(u.scheme() == "https")
        .connect_timeout(PUBLIC_DEFAULT_TIMEOUT);
    if !has_configured_proxy_env() {
        let answers =
            tokio::time::timeout(PUBLIC_DEFAULT_TIMEOUT, tokio::net::lookup_host((host, port)))
                .await
                .map_err(|_| HostError::Timeout)?
                .map_err(|_| HostError::NetworkPolicy)?;
        let answers: Vec<SocketAddr> = answers.take(MAX_DNS_ANSWERS + 1).collect();
        validate_dns_answers_for_public(&answers, port, is_domain)?;
        builder = builder.no_proxy();
        if is_domain {
            builder = builder.resolve_to_addrs(host, &answers);
        }
    }
    builder = apply_env_root_certs(builder)?;
    if let Some(timeout) = total_timeout {
        builder = builder.timeout(timeout);
    }
    builder.build().map_err(|_| HostError::NetworkPolicy)
}

/// Shared bounded public-DNS HTTPS:443 primitive. Callers separately validate
/// exact authority; honors configured proxy env vars (after validating the
/// destination is a public domain/IP) and domain-resolved TUN Fake-IP
/// (`198.18.0.0/15`) while blocking direct private/loopback/CGNAT IP SSRF.
pub(crate) async fn pinned_public_https(u: &Url, total_timeout: Option<Duration>) -> Result<Client> {
    if u.scheme() != "https"
        || u.port_or_known_default() != Some(443)
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
    {
        return Err(HostError::NetworkPolicy);
    }
    checked_public_url(u.as_str()).ok_or(HostError::NetworkPolicy)?;
    let host = u.host_str().ok_or(HostError::NetworkPolicy)?;
    let is_domain = matches!(u.host(), Some(url::Host::Domain(_)));
    let mut builder = Client::builder()
        .redirect_policy(zed_reqwest::redirect::Policy::none())
        .https_only(true)
        .connect_timeout(HTTPS_CONNECT_TIMEOUT);
    if !has_configured_proxy_env() {
        let answers =
            tokio::time::timeout(HTTPS_CONNECT_TIMEOUT, tokio::net::lookup_host((host, 443)))
                .await
                .map_err(|_| HostError::Timeout)?
                .map_err(|_| HostError::NetworkPolicy)?;
        let answers: Vec<SocketAddr> = answers.take(MAX_DNS_ANSWERS + 1).collect();
        validate_dns_answers_for_public(&answers, 443, is_domain)?;
        builder = builder.no_proxy();
        if is_domain {
            builder = builder.resolve_to_addrs(host, &answers);
        }
    }
    builder = apply_env_root_certs(builder)?;
    if let Some(timeout) = total_timeout {
        builder = builder.timeout(timeout);
    }
    builder.build().map_err(|_| HostError::NetworkPolicy)
}

/// Canonical origin for the explicit one-shot import; no DNS or HTTP here.
pub fn source_review_origin(raw: &str) -> Option<String> {
    Some(checked_https(raw)?.origin().ascii_serialization())
}
fn review_mime_allowed(mime: Option<&str>) -> bool {
    let Some(mime) = mime else { return true };
    matches!(mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase().as_str(),
        "text/plain" | "text/javascript" | "text/x-javascript" |
        "application/javascript" | "application/x-javascript" |
        "application/ecmascript" | "text/ecmascript" |
        "application/octet-stream" | "binary/octet-stream")
}
fn check_review_body(raw: Vec<u8>, js_path: bool, javascript_mime: bool) -> Result<crate::source_store::PendingSource> {
    let (looks_html, has_lx_name) = crate::source_store::inspect_review_header(&raw)
        .map_err(|e| match e {
            crate::source_store::ImportError::TooLarge => HostError::Limit,
            _ => HostError::Rejected,
        })?;
    // Block HTML/login documents even if mislabeled as plain text. A plain,
    // extensionless LX source must have leading metadata, not arbitrary text.
    if looks_html || (!js_path && !javascript_mime && !has_lx_name) {
        return Err(HostError::Rejected);
    }
    crate::source_store::PendingSource::review_bytes(raw).map_err(|e|match e {
        crate::source_store::ImportError::TooLarge=>HostError::Limit,
        _=>HostError::Rejected,
    })
}
/// Called only by the source manager's explicit online import action.
/// Follows up to 5 DNS-pinned public-HTTPS redirects (no private/loopback
/// targets, no HTTP downgrade, no account cookies, bounded to 1 MiB).
pub async fn download_source_for_review(raw: &str) -> Result<crate::source_store::PendingSource> {
    let mut current = checked_https(raw).ok_or(HostError::NetworkPolicy)?;
    tokio::time::timeout(PUBLIC_MAX_TIMEOUT, async move {
        for hop in 0..=MAX_PUBLIC_REDIRECTS {
            let js_path = {
                let p = current.path().to_ascii_lowercase();
                p.ends_with(".js") || p.ends_with(".mjs")
            };
            let client = pinned_public_http(&current, Some(PUBLIC_MAX_TIMEOUT)).await?;
            let response = client
                .get(current.clone())
                .send()
                .await
                .map_err(|_| HostError::Rejected)?;
            if response.status().is_redirection() {
                if hop == MAX_PUBLIC_REDIRECTS {
                    return Err(HostError::NetworkPolicy);
                }
                let loc = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or(HostError::NetworkPolicy)?;
                let joined = current.join(loc).map_err(|_| HostError::NetworkPolicy)?;
                current = checked_https(joined.as_str()).ok_or(HostError::NetworkPolicy)?;
                continue;
            }
            return read_review_response(response, js_path).await;
        }
        Err(HostError::NetworkPolicy)
    })
    .await
    .map_err(|_| HostError::Timeout)?
}

async fn read_review_response(mut response:zed_reqwest::Response, js_path:bool)->Result<crate::source_store::PendingSource> {
    if response.status().is_redirection(){return Err(HostError::NetworkPolicy)}
    if !response.status().is_success(){return Err(HostError::Rejected)}
    if response.content_length().is_some_and(|n|n>crate::source_store::MAX_SCRIPT){return Err(HostError::Limit)}
    let mime=response.headers().get(CONTENT_TYPE).map(|v|v.to_str().map_err(|_|HostError::Protocol)).transpose()?;
    if !review_mime_allowed(mime){return Err(HostError::Rejected)}
    let javascript_mime=mime.is_some_and(|s| {
        let mime=s.split(';').next().unwrap_or("").to_ascii_lowercase();
        mime.contains("javascript") || mime.contains("ecmascript")
    });
    let mut bytes=Vec::new();
    while let Some(chunk)=response.chunk().await.map_err(|_|HostError::Rejected)? {
        if bytes.len().saturating_add(chunk.len()) as u64 > crate::source_store::MAX_SCRIPT {
            return Err(HostError::Limit);
        }
        bytes.extend_from_slice(&chunk);
    }
    check_review_body(bytes,js_path,javascript_mime)
}

/// Only normalize the already approved methods; never enable new verbs.
fn approved_method(opts: &serde_json::Map<String, Value>, restricted: bool) -> Result<Method> {
    let Some(value) = opts.get("method") else { return Ok(Method::GET) };
    if !restricted && value.is_null() {
        return Ok(Method::GET);
    }
    let raw = value.as_str().ok_or(HostError::NetworkPolicy)?;
    let strict_methods = [Method::GET, Method::HEAD, Method::POST];
    let public_methods = [
        Method::GET,
        Method::HEAD,
        Method::POST,
        Method::PUT,
        Method::DELETE,
        Method::OPTIONS,
        Method::PATCH,
    ];
    let allowed: &[Method] = if restricted {
        &strict_methods
    } else {
        &public_methods
    };
    allowed
        .iter()
        .find(|method| raw.eq_ignore_ascii_case(method.as_str()))
        .cloned()
        .ok_or(HostError::NetworkPolicy)
}

fn decode_buffer_bounded(value: &Value, max_body: usize) -> Result<Option<Vec<u8>>> {
    let Some(marker) = value.get("__lf_base64") else { return Ok(None) };
    if value.as_object().is_none_or(|m| m.len() != 1) {
        return Err(HostError::Protocol);
    }
    let encoded = marker.as_str().ok_or(HostError::Protocol)?;
    if encoded.len() > max_body * 4 / 3 + 4 {
        return Err(HostError::Limit);
    }
    let bytes = STANDARD.decode(encoded).map_err(|_| HostError::Protocol)?;
    if bytes.len() > max_body {
        return Err(HostError::Limit);
    }
    Ok(Some(bytes))
}

fn append_bounded_limit(out: &mut Vec<u8>, bytes: &[u8], max_body: usize) -> Result<()> {
    if bytes.len() > max_body.saturating_sub(out.len()) {
        return Err(HostError::Limit);
    }
    out.extend_from_slice(bytes);
    Ok(())
}

/// Encode the original LX formData value contract without accepting file
/// paths or caller-controlled boundaries. The entire wire body is bounded,
/// including MIME framing. Binary values are only explicit in-memory Buffers.
fn encode_multipart_bounded(value: &Value, max_body: usize) -> Result<(Vec<u8>, String)> {
    let fields = value.as_object().ok_or(HostError::Protocol)?;
    if fields.len() > 64 {
        return Err(HostError::Limit);
    }
    let mut parts = Vec::with_capacity(fields.len());
    let mut value_bytes = 0usize;
    for (name, value) in fields {
        if name.is_empty() || name.len() > 256
            || name.chars().any(|c| c.is_control() || matches!(c, '"' | '\\'))
        {
            return Err(HostError::Protocol);
        }
        let bytes = if let Some(bytes) = decode_buffer_bounded(value, max_body)? {
            bytes
        } else {
            match value {
                Value::String(s) => s.as_bytes().to_vec(),
                Value::Bool(_) | Value::Number(_) => value.to_string().into_bytes(),
                _ => serde_json::to_vec(&json!({"value":value})).map_err(|_| HostError::Protocol)?,
            }
        };
        value_bytes = value_bytes.saturating_add(bytes.len());
        if value_bytes > max_body {
            return Err(HostError::Limit);
        }
        parts.push((name, bytes));
    }
    // The original Qt object iteration is key-ordered. Do not depend on
    // serde_json preserve_order being enabled by an unrelated dependency.
    parts.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
    // Reject even an accidental delimiter collision before sending bytes.
    let boundary = (0..4).find_map(|_| {
        let candidate = format!("ListenFree-{:032x}", rand::random::<u128>());
        (!parts.iter().any(|(name, bytes)| {
            name.contains(&candidate)
                || bytes.windows(candidate.len()).any(|w| w == candidate.as_bytes())
        })).then_some(candidate)
    }).ok_or(HostError::Limit)?;
    let mut out = Vec::new();
    for (name, bytes) in parts {
        let head = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n");
        append_bounded_limit(&mut out, head.as_bytes(), max_body)?;
        append_bounded_limit(&mut out, &bytes, max_body)?;
        append_bounded_limit(&mut out, b"\r\n", max_body)?;
    }
    append_bounded_limit(&mut out, format!("--{boundary}--\r\n").as_bytes(), max_body)?;
    Ok((out, format!("multipart/form-data; boundary={boundary}")))
}

#[cfg(test)]
fn encode_multipart(value: &Value) -> Result<(Vec<u8>, String)> {
    encode_multipart_bounded(value, MAX_BODY)
}

fn encode_body_bounded(
    opts: &serde_json::Map<String, Value>,
    max_body: usize,
    restricted: bool,
) -> Result<(Option<Vec<u8>>, Option<String>)> {
    let body = opts.get("body").filter(|v| !v.is_null());
    let form = opts.get("form").filter(|v| !v.is_null());
    let multipart = opts.get("formData").filter(|v| !v.is_null());
    if [body, form, multipart].into_iter().flatten().count() > 1 {
        return Err(HostError::NetworkPolicy);
    }
    if let Some(value) = multipart {
        let (data, mime) = encode_multipart_bounded(value, max_body)?;
        return Ok((Some(data), Some(mime)));
    }
    let json_flag = !restricted && opts.get("json").and_then(Value::as_bool) == Some(true);
    let (data, mime) = if let Some(v) = body {
        if let Some(s) = v.as_str() {
            (
                s.as_bytes().to_vec(),
                json_flag.then_some("application/json"),
            )
        } else if let Some(bytes) = decode_buffer_bounded(v, max_body)? {
            (bytes, Some("application/octet-stream"))
        } else {
            (
                serde_json::to_vec(v).map_err(|_| HostError::Protocol)?,
                Some("application/json"),
            )
        }
    } else if let Some(v) = form {
        let fields = v.as_object().ok_or(HostError::Protocol)?;
        if fields.len() > 128 {
            return Err(HostError::Limit);
        }
        let mut encoded = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in fields {
            let value = match v {
                Value::String(s) => s.clone(),
                Value::Number(_) | Value::Bool(_) => v.to_string(),
                Value::Null => String::new(),
                _ if !restricted => serde_json::to_string(v).map_err(|_| HostError::Protocol)?,
                _ => return Err(HostError::Protocol),
            };
            encoded.append_pair(k, &value);
        }
        (
            encoded.finish().into_bytes(),
            Some("application/x-www-form-urlencoded"),
        )
    } else {
        return Ok((None, None));
    };
    if data.len() > max_body {
        return Err(HostError::Limit);
    }
    Ok((Some(data), mime.map(str::to_owned)))
}

#[cfg(test)]
fn encode_body(
    opts: &serde_json::Map<String, Value>,
) -> Result<(Option<Vec<u8>>, Option<String>)> {
    encode_body_bounded(opts, MAX_BODY, true)
}

/// Match the legacy LX callback envelope while keeping the existing response
/// header allowlist for restricted-origin mode. HTTP status errors are still
/// ordinary responses; only malformed, denied, oversized or transport-failed
/// requests are errors.
pub(super) fn response_packet(status: StatusCode, headers: &HeaderMap, raw: &[u8]) -> Value {
    let mut exposed = serde_json::Map::new();
    for key in ["content-type", "content-length", "retry-after"] {
        if let Some(value) = headers.get(key).and_then(|v| v.to_str().ok()) {
            exposed.insert(key.into(), json!(value));
        }
    }
    let body = serde_json::from_slice::<Value>(raw)
        .unwrap_or_else(|_| json!(String::from_utf8_lossy(raw)));
    json!({"response": {
        "statusCode": status.as_u16(),
        "statusMessage": status.canonical_reason().unwrap_or_default(),
        "headers": exposed,
        "bytes": raw.len(),
        "rawBase64": STANDARD.encode(raw),
    }, "body": body})
}

/// Standard public-mode LX response envelope matching original
/// `plugin_runtime.cpp`: exposes all safe UTF-8 response headers (lowercased,
/// bounded to 64 headers / 32 KiB total) so real LX scripts that inspect
/// `set-cookie`, `etag`, or custom API response headers work cleanly.
pub(super) fn response_packet_public(status: StatusCode, headers: &HeaderMap, raw: &[u8]) -> Value {
    let mut exposed = serde_json::Map::new();
    let mut total_bytes = 0usize;
    let mut header_count = 0usize;
    for (name, value) in headers {
        if header_count >= 64 {
            break;
        }
        let Ok(val) = value.to_str() else {
            continue;
        };
        if val.chars().any(char::is_control) {
            continue;
        }
        let key = name.as_str();
        total_bytes = total_bytes.saturating_add(key.len()).saturating_add(val.len());
        if total_bytes > 32 * 1024 {
            break;
        }
        header_count += 1;
        if key == "set-cookie" {
            match exposed.get_mut(key) {
                Some(Value::Array(arr)) => arr.push(json!(val)),
                Some(existing) => {
                    let prev = std::mem::replace(existing, Value::Null);
                    *existing = Value::Array(vec![prev, json!(val)]);
                }
                None => {
                    exposed.insert(key.to_owned(), json!(val));
                }
            }
        } else if let Some(Value::String(existing)) = exposed.get_mut(key) {
            existing.push_str(", ");
            existing.push_str(val);
        } else {
            exposed.insert(key.to_owned(), json!(val));
        }
    }
    let body = serde_json::from_slice::<Value>(raw)
        .unwrap_or_else(|_| json!(String::from_utf8_lossy(raw)));
    json!({"response": {
        "statusCode": status.as_u16(),
        "statusMessage": status.canonical_reason().unwrap_or_default(),
        "headers": exposed,
        "bytes": raw.len(),
        "rawBase64": STANDARD.encode(raw),
    }, "body": body})
}

/// The original source API treats a non-positive timeout as the default.
/// The sandbox broker's existing hard upper/lower limits remain in force.
fn request_timeout_bounded(
    value: Option<&Value>,
    default_timeout: Duration,
    max_timeout: Duration,
) -> Result<Duration> {
    let Some(value) = value else { return Ok(default_timeout) };
    if value.as_i64().is_some_and(|ms| ms <= 0) {
        return Ok(default_timeout);
    }
    let ms = value.as_u64().ok_or(HostError::Protocol)?;
    Ok(Duration::from_millis(
        ms.clamp(100, max_timeout.as_millis() as u64),
    ))
}

/// Public-mode timeout parser matching Qt `options.value("timeout").toInt()`:
/// treats null, non-positive values, or non-numeric placeholders as default,
/// and accepts positive integer/float/numeric-string millisecond values.
fn request_timeout_public(value: Option<&Value>) -> Duration {
    let Some(value) = value else {
        return PUBLIC_DEFAULT_TIMEOUT;
    };
    let ms = if let Some(n) = value.as_i64() {
        (n > 0).then_some(n as u64)
    } else if let Some(n) = value.as_u64() {
        (n > 0).then_some(n)
    } else if let Some(f) = value.as_f64() {
        (f.is_finite() && f > 0.0).then_some(f.min(u64::MAX as f64) as u64)
    } else if let Some(s) = value.as_str() {
        s.trim()
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite() && *f > 0.0)
            .map(|f| f.min(u64::MAX as f64) as u64)
    } else {
        None
    };
    match ms {
        Some(ms) => Duration::from_millis(ms.clamp(100, PUBLIC_MAX_TIMEOUT.as_millis() as u64)),
        None => PUBLIC_DEFAULT_TIMEOUT,
    }
}

#[cfg(test)]
fn request_timeout(value: Option<&Value>) -> Result<Duration> {
    request_timeout_bounded(value, MAX_REQUEST, MAX_REQUEST)
}

fn is_forbidden_public_header(name: &str) -> bool {
    matches!(
        name,
        "host"
            | "connection"
            | "keep-alive"
            | "proxy-authorization"
            | "proxy-connection"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
            | "x-forwarded-for"
            | "x-forwarded-host"
            | "x-forwarded-proto"
            | "forwarded"
    )
}

fn follow_max_public(value: Option<&Value>) -> usize {
    let Some(value) = value else {
        return MAX_PUBLIC_REDIRECTS;
    };
    let parsed = if let Some(n) = value.as_i64() {
        Some(n)
    } else if let Some(n) = value.as_u64() {
        Some(n.min(MAX_PUBLIC_REDIRECTS as u64) as i64)
    } else if let Some(f) = value.as_f64() {
        f.is_finite().then_some(f.clamp(0.0, MAX_PUBLIC_REDIRECTS as f64) as i64)
    } else {
        None
    };
    match parsed {
        Some(n) if n <= 0 => 0,
        Some(n) => (n as usize).min(MAX_PUBLIC_REDIRECTS),
        None => MAX_PUBLIC_REDIRECTS,
    }
}

struct PreparedRequest {
    method: Method,
    body: Option<Vec<u8>>,
    headers: HeaderMap,
    timeout: Duration,
    follow_max: usize,
}

impl ApprovedHttpsBroker {
    fn prepare_request(&self, opts: &serde_json::Map<String, Value>) -> Result<PreparedRequest> {
        self.check_grant()?;
        let restricted = self.hosts.is_some();
        if restricted
            && opts.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "method" | "headers" | "body" | "form" | "formData" | "timeout"
                )
            })
        {
            return Err(HostError::Protocol);
        }
        let method = approved_method(opts, restricted)?;
        let max_body = if restricted { MAX_BODY } else { PUBLIC_MAX_BODY };
        let (mut body, mut mime) = encode_body_bounded(opts, max_body, restricted)?;
        if !restricted
            && matches!(method, Method::GET | Method::HEAD)
            && body.as_ref().is_some_and(Vec::is_empty)
        {
            body = None;
            mime = None;
        }
        if body.is_some()
            && !matches!(method, Method::POST | Method::PUT | Method::PATCH)
            && (restricted || method != Method::DELETE)
        {
            return Err(HostError::Protocol);
        }
        let timeout = if restricted {
            request_timeout_bounded(opts.get("timeout"), MAX_REQUEST, MAX_REQUEST)?
        } else {
            request_timeout_public(opts.get("timeout"))
        };
        let follow_max = if restricted {
            0
        } else {
            follow_max_public(opts.get("follow_max"))
        };
        let mut headers = HeaderMap::new();
        if let Some(v) = opts.get("headers").filter(|v| !v.is_null()) {
            let supplied = v.as_object().ok_or(HostError::Protocol)?;
            let max_headers = if restricted { 24 } else { 64 };
            if supplied.len() > max_headers {
                return Err(HostError::Limit);
            }
            let mut total_header_bytes = 0usize;
            for (k, v) in supplied {
                let owned_value: String;
                let value_str = if let Some(s) = v.as_str() {
                    s
                } else if restricted {
                    return Err(HostError::Limit);
                } else if v.is_number() || v.is_boolean() {
                    owned_value = v.to_string();
                    &owned_value
                } else {
                    continue;
                };
                let name = match HeaderName::from_bytes(k.as_bytes()) {
                    Ok(name) => name,
                    Err(_) if !restricted => continue,
                    Err(_) => return Err(HostError::NetworkPolicy),
                };
                if restricted {
                    if headers.contains_key(&name) {
                        return Err(HostError::NetworkPolicy);
                    }
                    if !matches!(
                        name.as_str(),
                        "accept"
                            | "accept-language"
                            | "content-type"
                            | "user-agent"
                            | "origin"
                            | "referer"
                    ) {
                        return Err(HostError::NetworkPolicy);
                    }
                    if value_str.len() > 4096 {
                        return Err(HostError::Limit);
                    }
                    if matches!(name.as_str(), "origin" | "referer") {
                        self.url(value_str)?;
                    }
                } else {
                    // Strip forbidden hop-by-hop/host/proxy/content-length headers
                    // instead of rejecting real LX scripts that include them.
                    if is_forbidden_public_header(name.as_str())
                        || name.as_str() == "content-length"
                    {
                        continue;
                    }
                    if value_str.len() > 8192 {
                        return Err(HostError::Limit);
                    }
                    total_header_bytes = total_header_bytes
                        .saturating_add(k.len())
                        .saturating_add(value_str.len());
                    if total_header_bytes > 32 * 1024 {
                        return Err(HostError::Limit);
                    }
                }
                let header_value = match HeaderValue::from_str(value_str) {
                    Ok(hv) => hv,
                    Err(_) if !restricted => continue,
                    Err(_) => return Err(HostError::NetworkPolicy),
                };
                headers.insert(name, header_value);
            }
        }
        if !restricted && !headers.contains_key(USER_AGENT) {
            headers.insert(
                USER_AGENT,
                HeaderValue::from_static(
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                ),
            );
        }
        if let Some(mime) = mime {
            // The broker owns multipart framing. A common bare type is OK,
            // but a conflicting or caller-supplied boundary is not.
            let multipart = opts.get("formData").is_some_and(|v| !v.is_null());
            if multipart && headers.get(CONTENT_TYPE).is_some_and(|v| {
                !v.to_str().is_ok_and(|s| s.eq_ignore_ascii_case("multipart/form-data"))
            }) {
                return Err(HostError::NetworkPolicy);
            }
            if multipart || !headers.contains_key(CONTENT_TYPE) {
                headers.insert(CONTENT_TYPE, HeaderValue::from_str(&mime).map_err(|_| HostError::Protocol)?);
            }
        }
        Ok(PreparedRequest { method, body, headers, timeout, follow_max })
    }
}

#[async_trait::async_trait]
impl SourceHostTransport for ApprovedHttpsBroker {
    fn check_authorization(&self) -> Result<()> {
        self.check_grant()
    }
    fn validate_result_url(&self, url: &str) -> Result<()> {
        self.url(url).map(|_| ())
    }
    fn update_alert(&self, alert: crate::source_store::SourceUpdateAlert) {
        if let Some(grant) = &self.grant && grant.record_update_alert(alert).is_err() {
            // Never log source-authored text, URL, or authorization details.
            tracing::debug!("source update notice could not be saved");
        }
    }
    async fn request(&self, packet: Value) -> Result<Value> {
        let initial_url = self.url(packet["url"].as_str().ok_or(HostError::Protocol)?)?;
        let opts = packet["options"].as_object().ok_or(HostError::Protocol)?;
        let PreparedRequest {
            mut method,
            mut body,
            mut headers,
            timeout,
            follow_max,
        } = self.prepare_request(opts)?;
        let max_reply = if self.hosts.is_some() {
            MAX_REPLY
        } else {
            PUBLIC_MAX_REPLY
        };
        let max_hops = follow_max;
        // One total request deadline including DNS, safe public redirects, and body chunks.
        tokio::time::timeout(timeout, async {
            let mut current = initial_url;
            for hop in 0..=max_hops {
                let client = self.client(&current).await?;
                let mut req = client.request(method.clone(), current.clone()).headers(headers.clone());
                if let Some(body_bytes) = body.clone() {
                    req = req.body(body_bytes);
                }
                self.check_grant()?;
                let mut resp = req.send().await.map_err(|_| HostError::Rejected)?;
                if resp.status().is_redirection() {
                    if self.hosts.is_some() {
                        return Err(HostError::NetworkPolicy);
                    }
                    if hop == max_hops {
                        // In public mode (especially `follow_max: 0`), return the 3xx
                        // status and `location` header cleanly to the LX script rather
                        // than failing or downloading the redirected media stream.
                        let status = resp.status();
                        let resp_headers = resp.headers().clone();
                        self.check_grant()?;
                        return Ok(response_packet_public(status, &resp_headers, &[]));
                    }
                    let loc = resp
                        .headers()
                        .get(LOCATION)
                        .and_then(|v| v.to_str().ok())
                        .ok_or(HostError::NetworkPolicy)?;
                    let joined = current.join(loc).map_err(|_| HostError::NetworkPolicy)?;
                    let next = self.url(joined.as_str())?;
                    if next.host_str() != current.host_str() || next.port_or_known_default() != current.port_or_known_default() {
                        headers.remove("authorization");
                        headers.remove("cookie");
                    }
                    let status = resp.status();
                    if status == StatusCode::SEE_OTHER
                        || (matches!(status, StatusCode::MOVED_PERMANENTLY | StatusCode::FOUND)
                            && method == Method::POST)
                    {
                        method = Method::GET;
                        body = None;
                        headers.remove(CONTENT_TYPE);
                    }
                    current = next;
                    continue;
                }
                let status = resp.status();
                if resp.content_length().is_some_and(|n| n > max_reply as u64) {
                    return Err(HostError::Limit);
                }
                let mut raw = Vec::new();
                while let Some(bytes) = resp.chunk().await.map_err(|_| HostError::Rejected)? {
                    if raw.len().saturating_add(bytes.len()) > max_reply {
                        return Err(HostError::Limit);
                    }
                    raw.extend_from_slice(&bytes);
                }
                self.check_grant()?;
                return Ok(if self.hosts.is_some() {
                    response_packet(status, resp.headers(), &raw)
                } else {
                    response_packet_public(status, resp.headers(), &raw)
                });
            }
            Err(HostError::NetworkPolicy)
        })
        .await
        .map_err(|_| HostError::Timeout)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_source_import_validates_exact_inert_bytes_and_mime() {
        assert_eq!(source_review_origin("https://example.org/a.js?x=1").as_deref(),Some("https://example.org"));
        for bad in ["http://example.org/a.js","https://127.0.0.1/a.js","https://a:b@example.org/a.js",
            "https://example.org:444/a.js","https://example.org/a.js#bad", "https://a.internal/a.js"] {
            assert!(source_review_origin(bad).is_none());
        }
        assert!(review_mime_allowed(Some("text/plain; charset=utf-8")));
        assert!(review_mime_allowed(Some("application/javascript")));
        assert!(!review_mime_allowed(Some("text/html")));
        let bytes=b"/*\n * @name Inert diagnostic source\n * @version 1.0\n */\nthrow new Error('never executed');".to_vec();
        let reviewed=check_review_body(bytes.clone(),true,false).unwrap();
        assert_eq!(reviewed.record().name,"Inert diagnostic source");
        assert_eq!(reviewed.record().version,"1.0");
        assert!(reviewed.record().approved_origins.is_empty());
        assert!(check_review_body(bytes,false,false).is_ok());
        assert!(check_review_body(b"<html>error</html>".to_vec(),true,false).is_err());
        assert!(check_review_body(b"not a javascript endpoint".to_vec(),false,false).is_err());
        assert!(check_review_body(vec![b'x';crate::source_store::MAX_SCRIPT as usize+1],true,true).is_err());
    }

    // The same response reader handles real socket bytes. Loopback is used
    // only in this test; the production entry still blocks it before HTTP.
    async fn fixture_review_response(status:&str, headers:&str, body:Vec<u8>)->zed_reqwest::Response {
        use tokio::io::{AsyncReadExt,AsyncWriteExt};
        let listener=tokio::net::TcpListener::bind(("127.0.0.1",0)).await.unwrap();
        let addr=listener.local_addr().unwrap();
        let head=format!("HTTP/1.1 {status}\r\nConnection: close\r\n{headers}\r\n");
        tokio::spawn(async move {
            let (mut socket,_)=listener.accept().await.unwrap();
            let mut request=vec![0;4096];
            let _=socket.read(&mut request).await;
            let _=socket.write_all(head.as_bytes()).await;
            let _=socket.write_all(&body).await;
        });
        Client::builder().no_proxy().redirect_policy(zed_reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(4)).build().unwrap()
            .get(format!("http://{addr}/fixture.js")).send().await.unwrap()
    }
    #[tokio::test]
    async fn remote_review_reads_bounded_socket_bytes_and_saves_disabled_exact_digest() {
        let bytes=b"/*\n * @name Diagnostic download\n * @version 1.0\n */\nthrow new Error('not executed');".to_vec();
        let resp=fixture_review_response("200 OK",&format!("Content-Type: text/plain\r\nContent-Length: {}\r\n",bytes.len()),bytes.clone()).await;
        let pending=read_review_response(resp,true).await.unwrap();
        assert_eq!(pending.record().name,"Diagnostic download");
        let digest=pending.record().digest.clone();
        let path=std::env::temp_dir().join(format!("lf-remote-review-{}-{}",std::process::id(),rand::random::<u64>()));
        let record=pending.import(&path).unwrap();
        assert_eq!(record.digest,digest);
        assert_eq!(std::fs::read(path.join(format!("{digest}.js"))).unwrap(),bytes);
        assert!(crate::source_store::list(&path).unwrap()[0].approved_origins.is_empty());
        assert_eq!(crate::source_store::selected_digest(&path).unwrap(),None);
        std::fs::remove_dir_all(path).unwrap();
        let resp=fixture_review_response("302 Found","Location: https://example.com/other.js\r\nContent-Length: 0\r\n",vec![]).await;
        assert!(matches!(read_review_response(resp,true).await,Err(HostError::NetworkPolicy)));
        let resp=fixture_review_response("200 OK","Content-Type: text/html\r\nContent-Length: 6\r\n",b"<html>".to_vec()).await;
        assert!(matches!(read_review_response(resp,true).await,Err(HostError::Rejected)));
        let oversized=crate::source_store::MAX_SCRIPT as usize+1;
        let mut chunk=format!("{oversized:x}\r\n").into_bytes();
        chunk.extend(std::iter::repeat_n(b'x',oversized));
        chunk.extend_from_slice(b"\r\n0\r\n\r\n");
        let resp=fixture_review_response("200 OK","Content-Type: text/plain\r\nTransfer-Encoding: chunked\r\n",chunk).await;
        assert!(matches!(read_review_response(resp,true).await,Err(HostError::Limit)));
    }
    #[tokio::test]
    async fn remote_review_rejects_non_public_before_http() {
        assert!(matches!(download_source_for_review("https://127.0.0.1/a.js").await,Err(HostError::NetworkPolicy)));
        assert!(matches!(download_source_for_review("http://example.org/a.js").await,Err(HostError::NetworkPolicy)));
    }

    #[tokio::test]
    async fn revoked_broker_denies_resolver_and_media_before_network() {
        use crate::source_store::{ApprovedSource, PendingSource, approve_origins, revoke_origins};
        let path = std::env::temp_dir().join(format!(
            "lf-guard-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        std::fs::create_dir(&path).unwrap();
        let source = path.join("s.js");
        let store = path.join("store");
        std::fs::write(&source, "/* synthetic */").unwrap();
        let record = PendingSource::inspect(&source)
            .unwrap()
            .import(&store)
            .unwrap();
        let origins = vec!["https://example.com".to_owned()];
        approve_origins(&store, &record.digest, &origins).unwrap();
        let grant = ApprovedSource::capture_with_origins(&store, &record.digest).unwrap();
        let broker = ApprovedHttpsBroker::from_grant(grant.grant().clone()).unwrap();
        let url = "https://example.com/fixture.flac";
        assert!(broker.validate_media_url(url).is_ok());
        revoke_origins(&store, &record.digest).unwrap();
        approve_origins(&store, &record.digest, &origins).unwrap();
        assert_eq!(
            broker.validate_result_url(url),
            Err(HostError::NetworkPolicy)
        );
        assert!(matches!(
            broker.media_client(url).await,
            Err(HostError::NetworkPolicy)
        ));
        assert_eq!(
            broker.request(json!({"url":url,"options":{}})).await,
            Err(HostError::NetworkPolicy)
        );
        std::fs::remove_dir_all(path).unwrap();
    }
    #[tokio::test]
    async fn switching_source_invalidates_exact_old_broker_before_network() {
        use crate::source_store::{
            ApprovedSource, PendingSource, approve_origins, current_selection, select_source,
        };
        let root = std::env::temp_dir().join(format!(
            "lf-active-guard-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        std::fs::create_dir(&root).unwrap();
        let store = root.join("store");
        let file = root.join("fixture.js");
        let make = |s: &str| {
            std::fs::write(&file, s).unwrap();
            let r = PendingSource::inspect(&file)
                .unwrap()
                .import(&store)
                .unwrap();
            approve_origins(&store, &r.digest, &["https://example.com".into()]).unwrap();
            r
        };
        let a = make("/* synthetic A */");
        let b = make("/* synthetic B */");
        select_source(&store, &a.digest).unwrap();
        let token = current_selection(&store).unwrap().unwrap();
        let grant = ApprovedSource::capture_for_selection(&store, &token).unwrap();
        let broker = ApprovedHttpsBroker::from_grant(grant.grant().clone()).unwrap();
        assert!(
            broker
                .validate_result_url("https://example.com/fixture")
                .is_ok()
        );
        select_source(&store, &b.digest).unwrap();
        assert_eq!(
            broker.validate_result_url("https://example.com/fixture"),
            Err(HostError::NetworkPolicy)
        );
        assert!(matches!(
            broker.media_client("https://example.com/fixture").await,
            Err(HostError::NetworkPolicy)
        ));
        select_source(&store, &a.digest).unwrap();
        assert!(ApprovedSource::capture_for_selection(&store, &token).is_err());
        assert_eq!(
            broker
                .request(json!({"url":"https://example.com/fixture","options":{}}))
                .await,
            Err(HostError::NetworkPolicy)
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn rejects_mixed_dns_results_instead_of_filtering_and_retrying() {
        let public: SocketAddr = "1.1.1.1:443".parse().unwrap();
        assert!(validate_dns_answers(&[public]).is_ok());
        for private in ["127.0.0.1:443", "10.1.2.3:443", "[::1]:443", "1.1.1.1:80"] {
            let private = private.parse().unwrap();
            assert_eq!(
                validate_dns_answers(&[public, private]),
                Err(HostError::NetworkPolicy)
            );
        }
        assert!(validate_dns_answers(&[]).is_err());
        assert!(validate_dns_answers(&[public; MAX_DNS_ANSWERS + 1]).is_err());
    }

    #[test]
    fn blocks_local_and_ambiguous_destinations() {
        let b = ApprovedHttpsBroker::new(&["https://example.com".into()]).unwrap();
        assert!(
            b.validate_result_url("https://example.com/resolve?q=1")
                .is_ok()
        );
        for url in [
            "http://example.com/",
            "https://example.com:444/",
            "https://evil.example.com/",
            "https://example.com.evil.test/",
            "https://user@example.com/",
            "https://example.com./",
            "https://example.com/#x",
            "https://127.0.0.1/",
            "https://2130706433/",
            "https://[::ffff:127.0.0.1]/",
            "file:///dev/null",
            "https://example.com/\n",
        ] {
            assert!(b.validate_result_url(url).is_err(), "{url}");
        }
        for origin in [
            "https://localhost/",
            "https://host.local/",
            "https://x.internal/",
            "https://x.home.arpa/",
            "https://example.com/path",
        ] {
            assert!(
                ApprovedHttpsBroker::new(&[origin.into()]).is_err(),
                "{origin}"
            );
        }
    }
    #[test]
    fn blocks_reserved_ip_space_and_transition_networks() {
        for ip in [
            "0.1.2.3",
            "127.0.0.1",
            "10.0.0.1",
            "100.64.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "192.168.0.1",
            "192.0.0.1",
            "198.18.1.1",
            "192.0.2.2",
            "224.0.0.1",
            "240.1.2.3",
            "::1",
            "::ffff:10.0.0.1",
            "fd00::1",
            "fe80::1",
            "64:ff9b::c000:201",
            "2001:db8::1",
            "2002:7f00:1::1",
            "3fff::1",
        ] {
            assert!(!public_address(ip.parse().unwrap()), "{ip}");
        }
        assert!(public_address("1.1.1.1".parse().unwrap()));
        assert!(public_address("2606:4700:4700::1111".parse().unwrap()));
    }

    #[tokio::test]
    async fn public_source_broker_allows_public_http_https_and_blocks_private_ssrf() {
        use crate::source_store::{ApprovedSource, PendingSource, current_selection, select_source};
        let root = std::env::temp_dir().join(format!(
            "lf-public-broker-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        std::fs::create_dir(&root).unwrap();
        let store = root.join("store");
        let file = root.join("source.js");
        std::fs::write(&file, "/* @name Public LX Source */\n").unwrap();
        let record = PendingSource::inspect(&file).unwrap().import(&store).unwrap();
        // Direct select without manual origin allowlist.
        select_source(&store, &record.digest).unwrap();
        let selection = current_selection(&store).unwrap().unwrap();
        let approved = ApprovedSource::capture_for_selection(&store, &selection).unwrap();
        let broker = ApprovedHttpsBroker::from_grant(approved.grant().clone()).unwrap();
        assert!(!broker.is_origin_restricted());
        // Public HTTP/HTTPS APIs and CDN URLs (including custom ports) are allowed.
        for ok_url in [
            "https://api.example.com/v1/url",
            "http://dl.stream.qqmusic.qq.com/C400.m4a",
            "https://cdn.example.net:8443/track.flac",
            "https://1.1.1.1/audio.mp3",
        ] {
            assert!(broker.validate_media_url(ok_url).is_ok(), "{ok_url}");
        }
        // Private/loopback/local SSRF destinations are always blocked.
        for bad_url in [
            "http://127.0.0.1/secret",
            "https://localhost/secret",
            "http://192.168.1.1/admin",
            "http://10.0.0.5:8080/internal",
            "http://169.254.169.254/latest/meta-data/",
            "https://service.local/api",
            "https://api.internal/v1",
            "http://[::1]/local",
            "file:///C:/Windows/win.ini",
        ] {
            assert!(broker.validate_media_url(bad_url).is_err(), "{bad_url}");
        }
        // Custom script headers (like X-Request-Key) are allowed; forbidden
        // hop-by-hop/host/proxy headers are stripped instead of failing real LX scripts.
        let ok_opts = json!({
            "method": "POST",
            "headers": {
                "X-Request-Key": "fixture-key",
                "X-Numeric-Ver": 2,
                "User-Agent": "ListenFree-Test/1.0",
                "user-agent": "ListenFree-Test/2.0",
                "Referer": "https://y.qq.com/",
                "Host": "127.0.0.1",
                "Connection": "keep-alive",
                "Content-Length": 999,
                "X-Forwarded-For": "127.0.0.1"
            },
            "timeout": 12000.0,
            "follow_max": 5,
            "body": {"id": "123"}
        });
        let prepared = broker.prepare_request(ok_opts.as_object().unwrap()).unwrap();
        assert_eq!(prepared.method, Method::POST);
        assert_eq!(prepared.timeout, Duration::from_secs(12));
        assert!(prepared.headers.contains_key("x-request-key"));
        assert_eq!(prepared.headers.get("x-numeric-ver").unwrap(), "2");
        assert!(!prepared.headers.contains_key("host"));
        assert!(!prepared.headers.contains_key("connection"));
        assert!(!prepared.headers.contains_key("content-length"));
        assert!(!prepared.headers.contains_key("x-forwarded-for"));

        // Default User-Agent, null method/timeout, and empty GET body work smoothly.
        let get_opts = json!({"method": null, "timeout": null, "body": ""});
        let get_prepared = broker.prepare_request(get_opts.as_object().unwrap()).unwrap();
        assert_eq!(get_prepared.method, Method::GET);
        assert!(get_prepared.body.is_none());
        assert_eq!(get_prepared.timeout, PUBLIC_DEFAULT_TIMEOUT);
        assert!(get_prepared.headers.contains_key(USER_AGENT));

        // TUN Fake-IP (198.18.0.0/15) is permitted ONLY for domain DNS resolution,
        // never for IP literal URLs, while loopback/private/metadata stay blocked.
        let fake_ip: SocketAddr = "198.18.0.5:443".parse().unwrap();
        assert!(validate_dns_answers_for_public(&[fake_ip], 443, true).is_ok());
        assert!(validate_dns_answers_for_public(&[fake_ip], 443, false).is_err());
        assert!(broker.validate_media_url("http://198.18.1.1/track.mp3").is_err());
        for blocked in ["127.0.0.1:443", "10.0.0.1:443", "192.168.1.1:443", "169.254.169.254:443", "[::1]:443"] {
            let addr: SocketAddr = blocked.parse().unwrap();
            assert!(validate_dns_answers_for_public(&[addr], 443, true).is_err(), "{blocked}");
        }

        // Public response packet exposes custom/set-cookie headers; strict packet hides them.
        let mut resp_headers = HeaderMap::new();
        resp_headers.insert("content-type", HeaderValue::from_static("application/json"));
        resp_headers.insert("set-cookie", HeaderValue::from_static("sid=abc"));
        resp_headers.insert("x-custom-token", HeaderValue::from_static("tok-1"));
        let pub_pkt = response_packet_public(StatusCode::OK, &resp_headers, b"{}");
        assert_eq!(pub_pkt["response"]["headers"]["set-cookie"], "sid=abc");
        assert_eq!(pub_pkt["response"]["headers"]["x-custom-token"], "tok-1");
        let strict_pkt = response_packet(StatusCode::OK, &resp_headers, b"{}");
        assert!(strict_pkt["response"]["headers"].get("set-cookie").is_none());
        assert!(strict_pkt["response"]["headers"].get("x-custom-token").is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn pinned_public_https_rejects_raw_private_loopback_and_fake_ip_ssrf() {
        for bad in [
            "http://api.bilibili.com/x/web-interface/nav",
            "https://api.bilibili.com:8443/x/web-interface/nav",
            "https://127.0.0.1/a.m4s",
            "https://10.0.0.1/a.m4s",
            "https://192.168.1.1/a.m4s",
            "https://169.254.169.254/latest/meta-data/",
            "https://198.18.0.5/a.m4s",
            "https://[::1]/a.m4s",
            "https://localhost/a.m4s",
            "https://edge.local/a.m4s",
            "https://user:pass@api.bilibili.com/x/web-interface/nav",
            "https://api.bilibili.com/x/web-interface/nav#frag",
        ] {
            let url = Url::parse(bad).unwrap();
            assert_eq!(
                pinned_public_https(&url, Some(Duration::from_secs(2)))
                    .await
                    .err(),
                Some(HostError::NetworkPolicy),
                "{bad}"
            );
        }
    }

    #[tokio::test]
    async fn denied_requests_fail_before_any_network() {
        let broker = ApprovedHttpsBroker::new(&["https://example.com/".into()]).unwrap();
        for opts in [
            json!({"headers":{"Cookie":"not-a-real-cookie"}}),
            json!({"headers":{"Authorization":"not-a-real-token"}}),
            json!({"headers":{"Host":"localhost"}}),
            json!({"headers":{"Referer":"https://other.example/"}}),
            json!({"method":"DELETE"}),
        ] {
            assert_eq!(
                broker
                    .request(json!({"url":"https://example.com/","options":opts}))
                    .await,
                Err(HostError::NetworkPolicy)
            );
        }
        assert_eq!(
            broker
                .request(json!({"url":"https://localhost/","options":{}}))
                .await,
            Err(HostError::NetworkPolicy)
        );
    }

    #[test]
    fn explicit_body_contract_is_bounded() {
        let j = json!({"form":{"a":"星 海","b":12}});
        let (body, mime) = encode_body(j.as_object().unwrap()).unwrap();
        assert_eq!(mime.as_deref(), Some("application/x-www-form-urlencoded"));
        assert_eq!(
            String::from_utf8(body.unwrap()).unwrap(),
            "a=%E6%98%9F+%E6%B5%B7&b=12"
        );
        let j = json!({"body":{"__lf_base64":"AAEC"}});
        assert_eq!(
            encode_body(j.as_object().unwrap()).unwrap().0.unwrap(),
            vec![0, 1, 2]
        );
        let j = json!({"body":"x","form":{"a":"1"}});
        assert!(encode_body(j.as_object().unwrap()).is_err());
        let j = json!({"formData":{"a":"b"},"body":"x"});
        assert!(encode_body(j.as_object().unwrap()).is_err());
        let j = json!({"body":"x".repeat(MAX_BODY+1)});
        assert_eq!(encode_body(j.as_object().unwrap()), Err(HostError::Limit));
    }

    #[test]
    fn existing_methods_normalize_without_expanding_permissions() {
        let broker = ApprovedHttpsBroker::new(&["https://example.com".into()]).unwrap();
        for (method, expected) in [
            ("get", Method::GET), ("HeAd", Method::HEAD), ("post", Method::POST),
        ] {
            let opts = json!({"method":method});
            assert_eq!(broker.prepare_request(opts.as_object().unwrap()).unwrap().method, expected);
        }
        for method in ["put", "DELETE", "PATCH", "CONNECT", " get", "GET\r\n", ""] {
            assert!(broker.prepare_request(json!({"method":method}).as_object().unwrap()).is_err());
        }
        for method in ["get","head"] {
            assert!(broker.prepare_request(json!({"method":method,"formData":{"a":1}}).as_object().unwrap()).is_err());
        }
    }

    fn assert_multipart(prepared: &PreparedRequest) {
        assert_eq!(prepared.method, Method::POST);
        let mime = prepared.headers[CONTENT_TYPE].to_str().unwrap();
        let boundary = mime.strip_prefix("multipart/form-data; boundary=").unwrap();
        assert!(boundary.starts_with("ListenFree-"));
        assert_eq!(boundary.len(), 43);
        let mut expected = Vec::new();
        for (name, value) in [
            ("bytes", &[0, 255, 13, 10][..]),
            ("flag", b"true"),
            ("name", "星海".as_bytes()),
            ("nested", br#"{"value":{"n":7}}"#),
            ("none", br#"{"value":null}"#),
            ("number", b"12"),
        ] {
            expected.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes());
            expected.extend_from_slice(value);
            expected.extend_from_slice(b"\r\n");
        }
        expected.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        assert_eq!(prepared.body.as_deref(), Some(expected.as_slice()));
    }

    #[test]
    fn multipart_owns_wire_boundary_and_checks_limits() {
        let broker = ApprovedHttpsBroker::new(&["https://example.com".into()]).unwrap();
        let opts = json!({"method":"post","headers":{"Content-Type":"Multipart/Form-Data"},
            "formData":{"name":"星海","bytes":{"__lf_base64":"AP8NCg=="},"flag":true,
                "nested":{"n":7},"none":null,"number":12}});
        let prepared = broker.prepare_request(opts.as_object().unwrap()).unwrap();
        assert_multipart(&prepared);
        for v in [
            json!({"formData":[]}),
            json!({"formData":{"":1}}),
            json!({"formData":{"a\r\nb":1}}),
            json!({"formData":{"a\"b":1}}),
            json!({"formData":{"a\\b":1}}),
            json!({"formData":{("x".repeat(257)):1}}),
            json!({"formData":{"a":{"__lf_base64":"!!"}}}),
            json!({"formData":{"a":{"__lf_base64":7}}}),
            json!({"formData":{"a":{"__lf_base64":"AA==","extra":1}}}),
            json!({"formData":{"a":"x".repeat(MAX_BODY)}}),
            json!({"formData":{"a":1},"form":{"b":2}}),
        ] {
            assert!(encode_body(v.as_object().unwrap()).is_err());
        }
        let fields: serde_json::Map<String, Value> = (0..64).map(|n| (n.to_string(), json!(n))).collect();
        assert!(encode_multipart(&Value::Object(fields.clone())).is_ok());
        let mut too_many = fields;
        too_many.insert("extra".into(),json!(1));
        assert_eq!(encode_multipart(&Value::Object(too_many)), Err(HostError::Limit));
        for headers in [
            json!({"Content-Type":"multipart/form-data; boundary=script"}),
            json!({"Content-Type":"application/json"}),
            json!({"content-type":"multipart/form-data","Content-Type":"multipart/form-data"}),
            json!({"Cookie":"diagnostic"}),
            json!({"Authorization":"diagnostic"}),
        ] {
            let v = json!({"method":"post","headers":headers,"formData":{"a":1}});
            assert!(broker.prepare_request(v.as_object().unwrap()).is_err());
        }
    }

    #[test]
    fn legacy_nonpositive_timeout_uses_default_without_relaxing_broker_budget() {
        let broker = ApprovedHttpsBroker::new(&["https://example.com".into()]).unwrap();
        for (input, expected) in [(json!(0), 4000), (json!(-1), 4000), (json!(1), 100),
            (json!(750), 750), (json!(60000), 4000), (json!(u64::MAX), 4000)] {
            let opts = json!({"timeout": input});
            assert_eq!(broker.prepare_request(opts.as_object().unwrap()).unwrap().timeout,
                Duration::from_millis(expected));
        }
        assert_eq!(request_timeout(None), Ok(MAX_REQUEST));
        for invalid in [json!(null), json!("1000"), json!(1.5), json!(true)] {
            assert_eq!(request_timeout(Some(&invalid)), Err(HostError::Protocol));
        }
    }

    #[tokio::test]
    async fn real_child_receives_legacy_http_error_scalar_binary_and_byte_count() {
        use super::super::lx_host::Session;
        use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
        struct Observer {
            broker: ApprovedHttpsBroker,
            requests: AtomicUsize,
        }
        #[async_trait::async_trait]
        impl SourceHostTransport for Observer {
            fn validate_result_url(&self, raw: &str) -> Result<()> {
                self.broker.validate_result_url(raw)
            }
            async fn request(&self, packet: Value) -> Result<Value> {
                let url = self.broker.url(packet["url"].as_str().ok_or(HostError::Protocol)?)?;
                let prepared = self.broker.prepare_request(packet["options"].as_object().ok_or(HostError::Protocol)?)?;
                assert_eq!(prepared.timeout, MAX_REQUEST);
                let mut headers = HeaderMap::new();
                headers.insert("content-type", HeaderValue::from_static("application/octet-stream"));
                headers.insert("retry-after", HeaderValue::from_static("3"));
                // Whitelisted contract fields do not authorize reading cookies or
                // any arbitrary response header that a source server supplies.
                headers.insert("set-cookie", HeaderValue::from_static("fixture=denied"));
                headers.insert("x-contract", HeaderValue::from_static("fixture"));
                let (status, raw): (u16, &[u8]) = match url.path() {
                    "/404" => (404, br#"{"message":"busy"}"#),
                    "/429" => (429, br#"{"message":"busy"}"#),
                    "/500" => (500, br#"{"message":"busy"}"#),
                    "/503" => (503, br#"{"message":"busy"}"#),
                    "/scalar" => (200, b"42"),
                    "/null" => (200, b"null"),
                    "/binary" => (200, &[0,255,128,65]),
                    "/empty" => (204, b""),
                    _ => return Err(HostError::Protocol),
                };
                self.requests.fetch_add(1, Ordering::Relaxed);
                Ok(response_packet(StatusCode::from_u16(status).unwrap(), &headers, raw))
            }
        }
        let observer = Arc::new(Observer {
            broker: ApprovedHttpsBroker::new(&["https://example.com".into()]).unwrap(),
            requests: AtomicUsize::new(0),
        });
        let exe = std::fs::canonicalize(std::env::var_os("LISTENFREE_TEST_SOURCEHOST")
            .expect("build the pinned child first")).unwrap();
        let script = r#"const request = (path,timeout) => new Promise((resolve,reject) => {
            lx.request('https://example.com/'+path,{timeout},(e,r,b)=>{
                if(e) return reject(e);
                if(!r.statusMessage || !Buffer.isBuffer(r.raw) || r.bytes !== r.raw.length ||
                    r.body !== b || r.headers['retry-after'] !== '3' ||
                    r.headers['set-cookie'] !== undefined || r.headers['x-contract'] !== undefined)
                    return reject(Error('legacy response metadata'));
                resolve([r,b]);
            });
        });
        lx.on('request',async()=>{
            for(const status of [404,429,500,503]) {
                const [r,b]=await request(String(status),0);
                if(r.statusCode!==status || b.message!=='busy') throw Error('HTTP status');
            }
            let [r,b]=await request('scalar',-1);
            if(b!==42 || r.bytes!==2) throw Error('scalar');
            [r,b]=await request('null',-1);
            if(b!==null || r.bytes!==4) throw Error('null');
            [r,b]=await request('binary',60000);
            if(r.bytes!==4 || r.raw.toString('hex')!=='00ff8041') throw Error('binary');
            [r,b]=await request('empty',60000);
            if(r.statusCode!==204 || r.bytes!==0 || b!=='') throw Error('empty');
            return 'https://example.com/synthetic';
        });lx.send('inited',{sources:{kw:{name:'Synthetic',type:'music',actions:['musicUrl'],qualitys:['flac']}}});"#;
        let event = json!({"source":"kw","action":"musicUrl","info":{"type":"flac","musicInfo":{"id":"synthetic"}}});
        let result = Session::run_trusted_fixture(&exe, observer.clone(), script,event).await.unwrap();
        assert_eq!(result,json!("https://example.com/synthetic"));
        assert_eq!(observer.requests.load(Ordering::Relaxed),8);
    }

    #[tokio::test]
    async fn actual_sourcehost_child_marshals_multipart_buffer_to_production_encoder() {
        use super::super::lx_host::Session;
        use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
        // This observer runs only in tests. The child is real, but it can
        // never access an external host; the production policy and encoder
        // are exercised before the test returns its synthetic result.
        struct Observer {
            broker: ApprovedHttpsBroker,
            requests: AtomicUsize,
        }
        #[async_trait::async_trait]
        impl SourceHostTransport for Observer {
            fn validate_result_url(&self, raw: &str) -> Result<()> {
                self.broker.validate_result_url(raw)
            }
            async fn request(&self, packet: Value) -> Result<Value> {
                self.broker.url(packet["url"].as_str().ok_or(HostError::Protocol)?)?;
                let prepared = self.broker.prepare_request(packet["options"].as_object().ok_or(HostError::Protocol)?)?;
                assert_multipart(&prepared);
                self.requests.fetch_add(1, Ordering::Relaxed);
                Ok(json!({"response":{"statusCode":200,"headers":{},"rawBase64":"e30="},
                    "body":{"url":"https://example.com/synthetic"}}))
            }
        }
        let observer = Arc::new(Observer {
            broker: ApprovedHttpsBroker::new(&["https://example.com".into()]).unwrap(),
            requests: AtomicUsize::new(0),
        });
        let exe = std::fs::canonicalize(std::env::var_os("LISTENFREE_TEST_SOURCEHOST")
            .expect("build the pinned child first")).unwrap();
        let script = r#"lx.on('request',()=>new Promise((resolve,reject)=>{
            lx.request('https://example.com/fixture',{method:'post',headers:{'Content-Type':'Multipart/Form-Data'},
                formData:{name:'星海',bytes:Buffer.from([0,255,13,10]),flag:true,nested:{n:7},none:null,number:12}},
                (e,r,b)=>{if(e)reject(e);else if(r.statusCode!==200||!Buffer.isBuffer(r.raw))reject(Error('bad response'));else resolve(b.url)});
        }));lx.send('inited',{sources:{kw:{name:'Synthetic',type:'music',actions:['musicUrl'],qualitys:['flac']}}});"#;
        let event = json!({"source":"kw","action":"musicUrl","info":{"type":"flac","musicInfo":{"id":"synthetic"}}});
        let result = Session::run_trusted_fixture(&exe, observer.clone(), script,event).await.unwrap();
        assert_eq!(result,json!("https://example.com/synthetic"));
        assert_eq!(observer.requests.load(Ordering::Relaxed),1);
    }

}
