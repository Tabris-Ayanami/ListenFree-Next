//! Shared lexical HTTPS policy for explicit user consent and real transport.
//! Approval is exact origin, never wildcard, URL path, credentials or subdomain.
use url::{Host, Url};
const MAX_URL: usize = 8192;
pub const MAX_ORIGINS: usize = 32;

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
    // Reject local search suffixes, single labels, trailing dots and
    // non-canonical/ambiguous URL hosts. IDNA is normalized by Url.
    if !domain.contains('.')
        || domain.ends_with('.')
        || domain.ends_with(".local")
        || domain.ends_with(".localhost")
        || domain.ends_with(".internal")
        || domain.ends_with(".home.arpa")
        || domain.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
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
