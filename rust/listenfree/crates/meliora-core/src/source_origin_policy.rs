//! Shared lexical HTTP/HTTPS and public-address policy for LX source transport.
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use url::{Host, Url};
const MAX_URL: usize = 8192;
pub const MAX_ORIGINS: usize = 32;

/// Conservative public unicast gate. Reject private/loopback/link-local/CGNAT
/// and special-use ranges to block SSRF into local or intranet services.
pub(crate) fn public_ipv4(addr: Ipv4Addr) -> bool {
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

pub(crate) fn public_ipv6(addr: Ipv6Addr) -> bool {
    let [a, b, _, _, _, _, _, _] = addr.segments();
    (a & 0xe000) == 0x2000
        && !(a == 0x2001 && (b < 0x0200 || b == 0x0db8))
        && a != 0x2002
        && a != 0x3fff
}

pub(crate) fn public_address(addr: IpAddr) -> bool {
    match addr {
        IpAddr::V4(v) => public_ipv4(v),
        IpAddr::V6(v) => public_ipv6(v),
    }
}

fn valid_public_domain(domain: &str) -> bool {
    domain.contains('.')
        && !domain.ends_with('.')
        && !domain.ends_with(".local")
        && !domain.ends_with(".localhost")
        && !domain.ends_with(".internal")
        && !domain.ends_with(".home.arpa")
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

pub(crate) fn checked_https(raw: &str) -> Option<Url> {
    if raw.is_empty()
        || raw.len() > MAX_URL
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let u = Url::parse(raw).ok()?;
    if u.scheme() != "https"
        || u.port_or_known_default() != Some(443)
        || !matches!(u.host(), Some(Host::Domain(_)))
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
    {
        return None;
    }
    let domain = u.host_str()?;
    if !valid_public_domain(domain) {
        return None;
    }
    Some(u)
}

/// Public HTTP/HTTPS URL gate for standard LX custom sources and media streams.
/// Allows public domains and public IP literals on standard or explicit ports,
/// while rejecting localhost, private/special-use IP literals, local DNS
/// suffixes, credentials, fragments, and control/whitespace characters.
pub(crate) fn checked_public_url(raw: &str) -> Option<Url> {
    if raw.is_empty()
        || raw.len() > MAX_URL
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let u = Url::parse(raw).ok()?;
    if !matches!(u.scheme(), "http" | "https")
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
    {
        return None;
    }
    if u.port_or_known_default().is_none_or(|p| p == 0) {
        return None;
    }
    match u.host()? {
        Host::Domain(domain) => {
            if !valid_public_domain(domain) {
                return None;
            }
        }
        Host::Ipv4(ip) => {
            if !public_ipv4(ip) {
                return None;
            }
        }
        Host::Ipv6(ip) => {
            if !public_ipv6(ip) {
                return None;
            }
        }
    }
    Some(u)
}

/// Canonical origin list shown to the user before confirmation. No DNS
/// network activity is performed when recording consent.
pub fn canonical_approved_origins(raw: &[String]) -> Option<Vec<String>> {
    if raw.is_empty() || raw.len() > MAX_ORIGINS {
        return None;
    }
    let mut origins = Vec::with_capacity(raw.len());
    for origin in raw {
        // Url parsing normalizes dot segments and backslashes. A path or
        // userinfo must not be silently normalized away on the consent form.
        let (_, tail) = origin.split_once("://")?;
        let authority = tail.strip_suffix('/').unwrap_or(tail);
        if authority.contains(['/', '\\', '@', '?', '#']) {
            return None;
        }
        let u = checked_https(origin)?;
        if u.path() != "/" || u.query().is_some() {
            return None;
        }
        let canonical = u.origin().ascii_serialization();
        if !origins.contains(&canonical) {
            origins.push(canonical);
        }
    }
    origins.sort_unstable();
    Some(origins)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn consent_exact_origin_and_no_implicit_subdomains() {
        let raw = vec![
            "https://EXAMPLE.com:443/".into(),
            "https://example.com".into(),
        ];
        assert_eq!(
            canonical_approved_origins(&raw).unwrap(),
            vec!["https://example.com"]
        );
        for invalid in [
            "http://example.com",
            "https://*.example.com",
            "https://example.com/path",
            "https://example.com?x=1",
            "https://example.com#x",
            "https://a:b@example.com",
            "https://127.0.0.1",
            "https://example.local",
            "https://example.com:444",
            " https://example.com",
        ] {
            assert!(
                canonical_approved_origins(&[invalid.into()]).is_none(),
                "{invalid}"
            );
        }
    }
}
