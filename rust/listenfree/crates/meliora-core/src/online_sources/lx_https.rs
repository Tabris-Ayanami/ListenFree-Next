//! Parent-controlled HTTPS transport for the LX child protocol.
//!
//! This is not a script loader or approval UI.
//! Callers must obtain an explicit per-origin user approval and enforce OS
//! process isolation before allowing actual third-party scripts. A returned
//! URL is only lexically checked here: the actual media/image client must
//! independently pin/validate its own connection before real use.
use super::lx_host::{HostError, Result, SourceHostTransport};
use crate::{
    source_origin_policy::{MAX_ORIGINS, canonical_approved_origins, checked_https},
    source_store::SourceGrant,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};
use url::Url;
use zed_reqwest::{
    Client, Method,
    header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue},
};

const MAX_BODY: usize = 256 * 1024;
const MAX_REPLY: usize = 512 * 1024;
const MAX_DNS_ANSWERS: usize = 16;
const MAX_REQUEST: Duration = Duration::from_secs(4);

/// Conservative public unicast gate. Reject private/special-use ranges rather
/// than allowing unrecognized IP classes to silently bypass origin approval.
fn public_ipv4(addr: Ipv4Addr) -> bool {
    let [a, b, c, _] = addr.octets();
    !addr.is_private()
        && !addr.is_loopback()
        && !addr.is_link_local()
        && !addr.is_documentation()
        && !addr.is_multicast()
        && !addr.is_broadcast()
        && !addr.is_unspecified()
        && a != 0
        && a < 224
        && !(a == 100 && (64..=127).contains(&b))
        && !(a == 192 && b == 0 && c == 0)
        && !(a == 192 && b == 88 && c == 99)
        && !(a == 198 && (b == 18 || b == 19))
}
fn public_ipv6(addr: Ipv6Addr) -> bool {
    // Global unicast 2000::/3, excluding special-purpose/documentation and
    // transition ranges. IPv4-mapped, ULA, NAT64 and link-local excluded by
    // prefix. Do not permit an address simply because it isn't is_loopback.
    let [a, b, _, _, _, _, _, _] = addr.segments();
    (a & 0xe000) == 0x2000
        && !(a == 0x2001 && (b < 0x0200 || b == 0x0db8))
        && a != 0x2002
        && a != 0x3fff
}
fn public_address(addr: IpAddr) -> bool {
    match addr {
        IpAddr::V4(v) => public_ipv4(v),
        IpAddr::V6(v) => public_ipv6(v),
    }
}

fn validate_dns_answers(answers: &[SocketAddr]) -> Result<()> {
    if answers.is_empty()
        || answers.len() > MAX_DNS_ANSWERS
        || answers
            .iter()
            .any(|a| !public_address(a.ip()) || a.port() != 443)
    {
        return Err(HostError::NetworkPolicy);
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub struct ApprovedHttpsBroker {
    hosts: HashSet<String>,
    grant: Option<SourceGrant>,
}
impl ApprovedHttpsBroker {
    /// The list contains origins, not request paths or a wildcard. The caller
    /// must already have approval for those origins; there is no implicit
    /// approval via the script itself or a returned URL.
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
        Ok(Self { hosts, grant: None })
    }
    /// Production use must bind the broker to exact, independently verified
    /// user consent. The lexical constructor is retained for developer tests.
    pub fn from_grant(grant: SourceGrant) -> Result<Self> {
        if !grant.is_current() {
            return Err(HostError::NetworkPolicy);
        }
        let mut broker = Self::new(grant.origins())?;
        broker.grant = Some(grant);
        Ok(broker)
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
        let u = checked_https(raw).ok_or(HostError::NetworkPolicy)?;
        if !self
            .hosts
            .contains(u.host_str().ok_or(HostError::NetworkPolicy)?)
        {
            return Err(HostError::NetworkPolicy);
        }
        Ok(u)
    }
    async fn client(&self, u: &Url) -> Result<Client> {
        self.pinned_client(u, Some(MAX_REQUEST)).await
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
        let host = u.host_str().ok_or(HostError::NetworkPolicy)?;
        // Resolve once, validate each answer, then pin that exact validated
        // set to the HTTP client. No second DNS or proxy resolution.
        let answers = tokio::time::timeout(MAX_REQUEST, tokio::net::lookup_host((host, 443)))
            .await
            .map_err(|_| HostError::Timeout)?
            .map_err(|_| HostError::NetworkPolicy)?;
        let answers: Vec<SocketAddr> = answers.take(MAX_DNS_ANSWERS + 1).collect();
        validate_dns_answers(&answers)?;
        self.check_grant()?;
        let builder = Client::builder()
            .no_proxy()
            .redirect_policy(zed_reqwest::redirect::Policy::none())
            .https_only(true)
            .resolve_to_addrs(host, &answers)
            .connect_timeout(MAX_REQUEST);
        let builder = match total_timeout {
            Some(timeout) => builder.timeout(timeout),
            None => builder,
        };
        builder.build().map_err(|_| HostError::NetworkPolicy)
    }
}

fn encode_body(
    opts: &serde_json::Map<String, Value>,
) -> Result<(Option<Vec<u8>>, Option<&'static str>)> {
    let body = opts.get("body").filter(|v| !v.is_null());
    let form = opts.get("form").filter(|v| !v.is_null());
    if (body.is_some() && form.is_some()) || opts.get("formData").is_some_and(|v| !v.is_null()) {
        return Err(HostError::NetworkPolicy);
    }
    let (data, mime) = if let Some(v) = body {
        if let Some(s) = v.as_str() {
            (s.as_bytes().to_vec(), None)
        } else if let Some(b64) = v.get("__lf_base64").and_then(Value::as_str) {
            if v.as_object().is_none_or(|m| m.len() != 1) || b64.len() > (MAX_BODY * 4 / 3 + 4) {
                return Err(HostError::Limit);
            }
            (
                STANDARD.decode(b64).map_err(|_| HostError::Protocol)?,
                Some("application/octet-stream"),
            )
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
    if data.len() > MAX_BODY {
        return Err(HostError::Limit);
    }
    Ok((Some(data), mime))
}

#[async_trait::async_trait]
impl SourceHostTransport for ApprovedHttpsBroker {
    fn check_authorization(&self) -> Result<()> {
        self.check_grant()
    }
    fn validate_result_url(&self, url: &str) -> Result<()> {
        self.url(url).map(|_| ())
    }
    async fn request(&self, packet: Value) -> Result<Value> {
        let u = self.url(packet["url"].as_str().ok_or(HostError::Protocol)?)?;
        let opts = packet["options"].as_object().ok_or(HostError::Protocol)?;
        if opts.keys().any(|k| {
            !matches!(
                k.as_str(),
                "method" | "headers" | "body" | "form" | "formData" | "timeout"
            )
        }) {
            return Err(HostError::Protocol);
        }
        let method = match opts.get("method").map(Value::as_str) {
            None | Some(Some("GET")) => Method::GET,
            Some(Some("HEAD")) => Method::HEAD,
            Some(Some("POST")) => Method::POST,
            _ => return Err(HostError::NetworkPolicy),
        };
        let (body, mime) = encode_body(opts)?;
        if body.is_some() && method != Method::POST {
            return Err(HostError::Protocol);
        }
        let timeout = match opts.get("timeout") {
            None => MAX_REQUEST,
            Some(v) => {
                Duration::from_millis(v.as_u64().ok_or(HostError::Protocol)?.clamp(100, 4000))
            }
        };
        let mut headers = HeaderMap::new();
        if let Some(v) = opts.get("headers") {
            let supplied = v.as_object().ok_or(HostError::Protocol)?;
            if supplied.len() > 24 {
                return Err(HostError::Limit);
            }
            for (k, v) in supplied {
                let name =
                    HeaderName::from_bytes(k.as_bytes()).map_err(|_| HostError::NetworkPolicy)?;
                // Credentials, proxy/forwarding and Host are denied until a
                // dedicated explicit account authorization mechanism exists.
                if !matches!(
                    name.as_str(),
                    "accept"
                        | "accept-language"
                        | "content-type"
                        | "user-agent"
                        | "origin"
                        | "referer"
                ) || headers.contains_key(&name)
                {
                    return Err(HostError::NetworkPolicy);
                }
                let value = v
                    .as_str()
                    .filter(|v| v.len() <= 4096)
                    .ok_or(HostError::Limit)?;
                if matches!(name.as_str(), "origin" | "referer") {
                    self.url(value)?;
                }
                headers.insert(
                    name,
                    HeaderValue::from_str(value).map_err(|_| HostError::NetworkPolicy)?,
                );
            }
        }
        if let Some(mime) = mime {
            if !headers.contains_key(CONTENT_TYPE) {
                headers.insert(CONTENT_TYPE, HeaderValue::from_static(mime));
            }
        }
        // One total request deadline including DNS and all body chunks.
        tokio::time::timeout(timeout,async {
            let client=self.client(&u).await?;
            let mut req=client.request(method,u).headers(headers);
            if let Some(body)=body {req=req.body(body);}
            self.check_grant()?;
            let mut resp=req.send().await.map_err(|_|HostError::Rejected)?;
            if resp.status().is_redirection(){return Err(HostError::NetworkPolicy);}
            let status=resp.status().as_u16();
            if resp.content_length().is_some_and(|n|n>MAX_REPLY as u64){return Err(HostError::Limit);}
            let mut headers=serde_json::Map::new();
            for key in ["content-type","content-length","retry-after"] {
                if let Some(value)=resp.headers().get(key).and_then(|v|v.to_str().ok()){headers.insert(key.into(),json!(value));}
            }
            let mut raw=Vec::new();
            while let Some(bytes)=resp.chunk().await.map_err(|_|HostError::Rejected)? {
                if raw.len().saturating_add(bytes.len())>MAX_REPLY{return Err(HostError::Limit);}
                raw.extend_from_slice(&bytes);
            }
            self.check_grant()?;
            let body=serde_json::from_slice::<Value>(&raw).unwrap_or_else(|_|json!(String::from_utf8_lossy(&raw)));
            Ok(json!({"response":{"statusCode":status,"headers":headers,"rawBase64":STANDARD.encode(raw)},"body":body}))
        }).await.map_err(|_|HostError::Timeout)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let grant = ApprovedSource::capture(&store, &record.digest).unwrap();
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
        assert_eq!(mime, Some("application/x-www-form-urlencoded"));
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
        let j = json!({"formData":{"a":"b"}});
        assert!(encode_body(j.as_object().unwrap()).is_err());
        let j = json!({"body":"x".repeat(MAX_BODY+1)});
        assert_eq!(encode_body(j.as_object().unwrap()), Err(HostError::Limit));
    }
}
