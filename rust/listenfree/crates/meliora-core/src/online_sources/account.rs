//! Formal local account boundary for the original ListenFree Cookie settings.
//! The UI submits only after user action; secrets never enter Settings, backups,
//! logs, URLs, SourceHost or library rows. Windows-only DPAPI, no plaintext fallback.
use serde_json::Value;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;
mod weapi;
mod bili_grant;
pub(crate) use bili_grant::BiliGrant;
#[cfg(test)]
pub(crate) fn synthetic_bili_grant(root:&Path,credential:&Path)->BiliGrant { BiliGrant::issue(root,credential).unwrap() }


const MAX_COOKIE: usize = 16 * 1024;
const MAX_USER_PASTE: usize = 128 * 1024;
const QR_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

const NETEASE_KNOWN_COOKIES: &[&str] = &[
    "MUSIC_U",
    "__csrf",
    "NMTID",
    "MUSIC_A",
    "os",
    "appver",
    "channel",
];
const BILIBILI_KNOWN_COOKIES: &[&str] = &[
    "SESSDATA",
    "bili_jct",
    "DedeUserID",
    "DedeUserID__ckMd5",
    "buvid3",
    "buvid4",
    "b_nut",
    "sid",
    "LIVE_BUVID",
];
#[cfg(windows)]
const MAX_ENCRYPTED: usize = 64 * 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Netease,
    Bilibili,
}
impl Provider {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Netease => "netease",
            Self::Bilibili => "bilibili",
        }
    }
    fn required(self) -> &'static [u8] {
        match self {
            Self::Netease => b"MUSIC_U",
            Self::Bilibili => b"SESSDATA",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AccountError {
    #[error("invalid Cookie format")]
    Invalid,
    #[error("missing required account cookie")]
    Missing,
    #[error("account service unavailable")]
    Network,
    #[error("account verification request could not be prepared")]
    Protocol,
    #[error("account not verified")]
    Unverified,
    #[error("protected credential store unavailable on this platform")]
    Platform,
    #[error("protected credential operation failed")]
    Storage,
}
/// Deliberately neither Clone nor Display; no raw value in Debug.
pub struct CookieSecret {
    provider: Provider,
    bytes: Zeroizing<Vec<u8>>,
}
impl std::fmt::Debug for CookieSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CookieSecret(<redacted>)")
    }
}
impl CookieSecret {
    /// Normalize the original QML Cookie input contract, keeping only cookie
    /// fields, never request headers or Set-Cookie attributes. Reject duplicate
    /// names instead of silently selecting an ambiguous credential.
    pub fn from_input(provider: Provider, input: &str) -> Result<Self, AccountError> {
        if input.len() > MAX_COOKIE {
            return Err(AccountError::Invalid);
        }
        let mut canonical = Zeroizing::new(Vec::with_capacity(input.len()));
        for segment in input.split([';', '\r', '\n']) {
            let mut segment = segment.trim();
            if segment
                .as_bytes()
                .get(..7)
                .is_some_and(|p| p.eq_ignore_ascii_case(b"Cookie:"))
            {
                segment = segment[7..].trim();
            }
            if segment.is_empty() {
                continue;
            }
            let (name, value) = match segment.split_once('=') {
                Some((name, value)) => (name.trim(), value.trim()),
                None if is_attribute(segment.as_bytes()) => continue,
                None => return Err(AccountError::Invalid),
            };
            if name.is_empty()
                || !name
                    .as_bytes()
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+.^_`|~-".contains(b))
                || value.as_bytes().iter().any(|b| *b < 0x20 || *b == 0x7f)
            {
                return Err(AccountError::Invalid);
            }
            if is_attribute(name.as_bytes()) {
                continue;
            }
            if !canonical.is_empty() {
                canonical.extend_from_slice(b"; ");
            }
            canonical.extend_from_slice(name.as_bytes());
            canonical.push(b'=');
            canonical.extend_from_slice(value.as_bytes());
        }
        Self::from_canonical(provider, std::mem::take(&mut *canonical))
    }

    /// Forgiving parser for user-pasted browser cookies: accepts full browser
    /// `Cookie:` headers (even with duplicate non-auth keys or extra attributes
    /// like `Priority=High` / `Partitioned`), Chrome/Edge DevTools `Cookies`
    /// tab-separated table rows, Netscape `cookies.txt`, Cookie-Editor JSON
    /// arrays/objects, `Set-Cookie:` blocks, `Copy as cURL` / HTTP request
    /// headers, or plain `MUSIC_U=...` / `SESSDATA=...`.
    ///
    /// Extracts ONLY clean, deduplicated provider-relevant cookie pairs and
    /// validates the result through [`Self::from_canonical`], preventing header
    /// smuggling and stripping unrelated tracking cookies.
    pub fn from_user_paste(provider: Provider, raw: &str) -> Result<Self, AccountError> {
        if raw.len() > MAX_USER_PASTE {
            return Err(AccountError::Invalid);
        }
        let known = match provider {
            Provider::Netease => NETEASE_KNOWN_COOKIES,
            Provider::Bilibili => BILIBILI_KNOWN_COOKIES,
        };
        let mut extracted: Vec<(&'static str, Zeroizing<String>)> = Vec::new();
        let mut record = |raw_name: &str, raw_val: &str| {
            let name = raw_name.trim().trim_matches(|c| c == '"' || c == '\'');
            let mut val = raw_val
                .trim()
                .trim_end_matches([',', ';', '\\'])
                .trim()
                .trim_matches(|c| c == '"' || c == '\'')
                .trim();
            if let Some(semi) = val.find(';') {
                val = val[..semi].trim();
            }
            if val.is_empty() || val.as_bytes().iter().any(|b| *b < 0x20 || *b == 0x7f) {
                return;
            }
            let Some(&canonical_name) = known.iter().find(|&&k| k == name || k.eq_ignore_ascii_case(name)) else {
                return;
            };
            if let Some(slot) = extracted.iter_mut().find(|(k, _)| *k == canonical_name) {
                slot.1 = Zeroizing::new(val.to_owned());
            } else {
                extracted.push((canonical_name, Zeroizing::new(val.to_owned())));
            }
        };

        let trimmed = raw.trim();
        // 1. Cookie-Editor / EditThisCookie JSON array or flat JSON object.
        if (trimmed.starts_with('[') && trimmed.ends_with(']'))
            || (trimmed.starts_with('{') && trimmed.ends_with('}'))
        {
            if let Ok(json) = serde_json::from_str::<Value>(trimmed) {
                match &json {
                    Value::Array(items) => {
                        for item in items {
                            if let (Some(n), Some(v)) = (
                                item.get("name").and_then(Value::as_str),
                                item.get("value").and_then(Value::as_str),
                            ) {
                                record(n, v);
                            }
                        }
                    }
                    Value::Object(map) => {
                        for (k, v) in map {
                            if let Some(vs) = v.as_str() {
                                record(k, vs);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        // 2. Line-by-line scan for DevTools tab-separated table rows, Netscape
        //    cookies.txt, `Set-Cookie:`, `Cookie:`, cURL `-H`/`-b`, and regular
        //    semicolon-separated `name=value` cookie strings.
        for line in raw.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if line.contains('\t') {
                let cols: Vec<&str> = line.split('\t').collect();
                if cols.len() >= 7 {
                    // Netscape cookies.txt: domain \t flag \t path \t secure \t exp \t name \t value
                    record(cols[5], cols[6]);
                }
                if cols.len() >= 2 {
                    // Chrome/Edge DevTools Application -> Cookies table: name \t value \t domain ...
                    record(cols[0], cols[1]);
                }
                continue;
            }
            let mut work = line;
            for prefix in ["set-cookie:", "cookie:"] {
                if work
                    .as_bytes()
                    .get(..prefix.len())
                    .is_some_and(|p| p.eq_ignore_ascii_case(prefix.as_bytes()))
                {
                    work = work[prefix.len()..].trim();
                    break;
                }
            }
            // Also handle `curl ... -H 'cookie: MUSIC_U=...'` / `-b 'MUSIC_U=...'`.
            let work = work.trim_matches(|c| c == '"' || c == '\'' || c == '\\');
            for segment in work.split(';') {
                let mut seg = segment.trim().trim_matches(|c| c == '"' || c == '\'');
                // Strip leading cURL / header fragments like `-H 'cookie: MUSIC_U=...`
                if let Some(idx) = seg.to_ascii_lowercase().rfind("cookie:") {
                    seg = seg[idx + 7..].trim();
                } else if let Some(idx) = seg.rfind("-b ") {
                    seg = seg[idx + 3..].trim().trim_matches(|c| c == '"' || c == '\'');
                }
                if let Some((name, val)) = seg.split_once('=') {
                    record(name, val);
                }
            }
        }

        if extracted.is_empty() {
            // Fall back to strict parser so error classification (Invalid vs Missing)
            // stays truthful when the user typed non-provider cookies or garbage.
            return Self::from_input(provider, raw);
        }

        let mut canonical = Zeroizing::new(Vec::new());
        for (name, val) in &extracted {
            if !canonical.is_empty() {
                canonical.extend_from_slice(b"; ");
            }
            canonical.extend_from_slice(name.as_bytes());
            canonical.push(b'=');
            canonical.extend_from_slice(val.as_bytes());
        }
        Self::from_canonical(provider, std::mem::take(&mut *canonical))
    }
    fn field(&self, key: &[u8]) -> Option<&[u8]> {
        self.bytes.split(|b| *b == b';').find_map(|segment| {
            let (name, value) = segment.split_at(segment.iter().position(|b| *b == b'=')?);
            (name.trim_ascii() == key).then(|| value[1..].trim_ascii())
        })
    }
    /// UI has already normalized the original Cookie header and stripped
    /// attributes. Validate again at the transport boundary without copying
    /// values, reject smuggled headers/duplicate names.
    pub fn from_canonical(provider: Provider, bytes: Vec<u8>) -> Result<Self, AccountError> {
        let secret = Zeroizing::new(bytes);
        if secret.is_empty()
            || secret.len() > MAX_COOKIE
            || secret.iter().any(|b| *b < 0x20 || *b == 0x7f)
        {
            return Err(AccountError::Invalid);
        }
        let mut names = HashSet::new();
        let mut has_required = false;
        for segment in secret.split(|b| *b == b';') {
            let segment = segment.trim_ascii();
            if segment.is_empty() {
                continue;
            }
            let pos = segment
                .iter()
                .position(|b| *b == b'=')
                .ok_or(AccountError::Invalid)?;
            let name = segment[..pos].trim_ascii();
            let value = segment[pos + 1..].trim_ascii();
            if name.is_empty()
                || !name
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+.^_\x60|~-".contains(b))
                || !names.insert(name)
                || is_attribute(name)
            {
                return Err(AccountError::Invalid);
            }
            if name == provider.required() && !value.is_empty() {
                has_required = true;
            }
        }
        if !has_required {
            return Err(AccountError::Missing);
        }
        Ok(Self {
            provider,
            bytes: secret,
        })
    }
    pub(crate) fn header(&self) -> &[u8] {
        &self.bytes
    }
}
fn is_attribute(name: &[u8]) -> bool {
    [
        b"path".as_slice(),
        b"domain",
        b"expires",
        b"max-age",
        b"samesite",
        b"secure",
        b"httponly",
    ]
    .iter()
    .any(|v| name.eq_ignore_ascii_case(v))
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountProfile {
    pub provider: Provider,
    pub id: u64,
    pub name: String,
}
fn parse_profile(provider: Provider, value: &Value) -> Result<AccountProfile, AccountError> {
    let (id, name) = match provider {
        Provider::Netease if value.get("code").and_then(Value::as_i64) == Some(200) => (
            value.pointer("/profile/userId"),
            value.pointer("/profile/nickname"),
        ),
        Provider::Bilibili
            if value.get("code").and_then(Value::as_i64) == Some(0)
                && value.pointer("/data/isLogin").and_then(Value::as_bool) == Some(true) =>
        {
            (value.pointer("/data/mid"), value.pointer("/data/uname"))
        }
        _ => return Err(AccountError::Unverified),
    };
    let id = id
        .and_then(Value::as_u64)
        .filter(|n| *n > 0)
        .ok_or(AccountError::Unverified)?;
    let name = name
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 256 && !s.chars().any(char::is_control))
        .ok_or(AccountError::Unverified)?
        .to_owned();
    Ok(AccountProfile { provider, id, name })
}
/// Carries a verified profile and the non-copyable secret only inside core.
pub struct VerifiedAccount {
    profile: AccountProfile,
    secret: CookieSecret,
}
impl VerifiedAccount {
    pub fn profile(&self) -> &AccountProfile {
        &self.profile
    }
}
/// Dedicated credential transport. Never inherit an environment proxy or
/// alternate CA bundle from public catalog networking.
fn secure_client() -> Result<zed_reqwest::Client, AccountError> {
    zed_reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect_policy(zed_reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_secs(6))
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|_| AccountError::Network)
}

/// Original provider account checks, fixed HTTPS origins, no redirects.
/// No account Cookie to a CDN, SourceHost, or a caller-supplied URL. The
/// legacy NetEase WEAPI envelope is isolated in the compatibility module.
pub async fn validate(
    provider: Provider,
    secret: CookieSecret,
) -> Result<VerifiedAccount, AccountError> {
    if secret.provider != provider {
        return Err(AccountError::Invalid);
    }
    if !cfg!(windows) {
        return Err(AccountError::Platform);
    }
    let mut header = zed_reqwest::header::HeaderValue::from_bytes(secret.header())
        .map_err(|_| AccountError::Invalid)?;
    header.set_sensitive(true);
    let client = secure_client()?;
    let request = match provider {
        Provider::Bilibili => client
            .get("https://api.bilibili.com/x/web-interface/nav")
            .header("Referer", "https://www.bilibili.com/")
            .header("Origin", "https://www.bilibili.com"),
        Provider::Netease => {
            let csrf = std::str::from_utf8(secret.field(b"__csrf").unwrap_or_default())
                .map_err(|_| AccountError::Invalid)?;
            let body = weapi::account_body(csrf)?;
            client
                .post("https://music.163.com/weapi/nuser/account/get")
                .header("Referer", "https://music.163.com/")
                .header("Origin", "https://music.163.com")
                .header("Content-Type", "application/x-www-form-urlencoded")
                .body(body)
        }
    };
    let mut response = request
        .header("Cookie", header)
        .header("Accept", "application/json, text/plain, */*")
        .header("User-Agent", "ListenFree Next")
        .send()
        .await
        .map_err(|_| AccountError::Network)?;
    if !response.status().is_success() {
        return Err(AccountError::Unverified);
    }
    const LIMIT: usize = 2 * 1024 * 1024;
    if response.content_length().is_some_and(|n| n > LIMIT as u64) {
        return Err(AccountError::Unverified);
    }
    let mut body = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.map_err(|_| AccountError::Network)? {
        if chunk.len() > LIMIT.saturating_sub(body.len()) {
            return Err(AccountError::Unverified);
        }
        body.extend_from_slice(&chunk);
    }
    let value = serde_json::from_slice(&body).map_err(|_| AccountError::Unverified)?;
    let profile = parse_profile(provider, &value)?;
    Ok(VerifiedAccount { profile, secret })
}

/// Active QR login session returned by [`qr_create`].
#[derive(Clone, Debug)]
pub struct QrSession {
    pub provider: Provider,
    pub key: String,
    pub qr_url: String,
}

/// Polling state returned by [`qr_poll`].
pub enum QrPollState {
    Waiting,
    Scanned,
    Expired,
    Confirmed(VerifiedAccount),
}

async fn read_json_response(
    mut response: zed_reqwest::Response,
) -> Result<(Value, Vec<Zeroizing<String>>), AccountError> {
    let set_cookies: Vec<Zeroizing<String>> = response
        .headers()
        .get_all(zed_reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .map(|s| Zeroizing::new(s.to_owned()))
        .collect();
    if !response.status().is_success() {
        return Err(AccountError::Network);
    }
    const LIMIT: usize = 2 * 1024 * 1024;
    if response.content_length().is_some_and(|n| n > LIMIT as u64) {
        return Err(AccountError::Protocol);
    }
    let mut body = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.map_err(|_| AccountError::Network)? {
        if chunk.len() > LIMIT.saturating_sub(body.len()) {
            return Err(AccountError::Protocol);
        }
        body.extend_from_slice(&chunk);
    }
    let value = serde_json::from_slice(&body).map_err(|_| AccountError::Protocol)?;
    Ok((value, set_cookies))
}

fn secret_from_set_cookies(
    provider: Provider,
    set_cookies: &[Zeroizing<String>],
    fallback_url: Option<&str>,
) -> Result<CookieSecret, AccountError> {
    let mut combined = Zeroizing::new(String::new());
    for sc in set_cookies {
        let pair = sc.split(';').next().unwrap_or("").trim();
        if !pair.is_empty() && pair.contains('=') {
            if !combined.is_empty() {
                combined.push_str("; ");
            }
            combined.push_str(pair);
        }
    }
    if let Some(raw_url) = fallback_url
        && let Ok(parsed) = url::Url::parse(raw_url)
    {
        for (k, v) in parsed.query_pairs() {
            if matches!(
                k.as_ref(),
                "SESSDATA" | "bili_jct" | "DedeUserID" | "DedeUserID__ckMd5" | "MUSIC_U" | "__csrf"
            ) && !v.is_empty()
            {
                if !combined.is_empty() {
                    combined.push_str("; ");
                }
                combined.push_str(k.as_ref());
                combined.push('=');
                combined.push_str(v.as_ref());
            }
        }
    }
    CookieSecret::from_user_paste(provider, &combined)
}

/// Starts an official QR-code sign-in session for NetEase Cloud Music or Bilibili.
pub async fn qr_create(provider: Provider) -> Result<QrSession, AccountError> {
    if !cfg!(windows) {
        return Err(AccountError::Platform);
    }
    let client = secure_client()?;
    match provider {
        Provider::Netease => {
            let body = weapi::json_body(&serde_json::json!({
                "type": 1,
                "csrf_token": ""
            }))?;
            let resp = client
                .post("https://music.163.com/weapi/login/qrcode/unikey")
                .header("Referer", "https://music.163.com/")
                .header("Origin", "https://music.163.com")
                .header("Content-Type", "application/x-www-form-urlencoded")
                .header("Accept", "application/json, text/plain, */*")
                .header("User-Agent", QR_USER_AGENT)
                .body(body)
                .send()
                .await
                .map_err(|_| AccountError::Network)?;
            let (value, _) = read_json_response(resp).await?;
            let key = value
                .get("unikey")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 256)
                .ok_or(AccountError::Protocol)?
                .to_owned();
            let qr_url = format!("https://music.163.com/login?codekey={key}");
            Ok(QrSession {
                provider,
                key,
                qr_url,
            })
        }
        Provider::Bilibili => {
            let resp = client
                .get("https://passport.bilibili.com/x/passport-login/web/qrcode/generate")
                .header("Referer", "https://www.bilibili.com/")
                .header("Origin", "https://www.bilibili.com")
                .header("Accept", "application/json, text/plain, */*")
                .header("User-Agent", QR_USER_AGENT)
                .send()
                .await
                .map_err(|_| AccountError::Network)?;
            let (value, _) = read_json_response(resp).await?;
            if value.get("code").and_then(Value::as_i64) != Some(0) {
                return Err(AccountError::Protocol);
            }
            let key = value
                .pointer("/data/qrcode_key")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 256)
                .ok_or(AccountError::Protocol)?
                .to_owned();
            let qr_url = value
                .pointer("/data/url")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| s.starts_with("https://"))
                .ok_or(AccountError::Protocol)?
                .to_owned();
            Ok(QrSession {
                provider,
                key,
                qr_url,
            })
        }
    }
}

/// Polls an active QR-code sign-in session. When confirmed, extracts the issued
/// session cookies and runs [`validate`] before returning [`QrPollState::Confirmed`].
pub async fn qr_poll(provider: Provider, key: &str) -> Result<QrPollState, AccountError> {
    if !cfg!(windows) {
        return Err(AccountError::Platform);
    }
    let client = secure_client()?;
    match provider {
        Provider::Netease => {
            let body = weapi::json_body(&serde_json::json!({
                "key": key,
                "type": 1,
                "csrf_token": ""
            }))?;
            let resp = client
                .post("https://music.163.com/weapi/login/qrcode/client/login")
                .header("Referer", "https://music.163.com/")
                .header("Origin", "https://music.163.com")
                .header("Content-Type", "application/x-www-form-urlencoded")
                .header("Accept", "application/json, text/plain, */*")
                .header("User-Agent", QR_USER_AGENT)
                .body(body)
                .send()
                .await
                .map_err(|_| AccountError::Network)?;
            let (value, set_cookies) = read_json_response(resp).await?;
            match value.get("code").and_then(Value::as_i64) {
                Some(800) => Ok(QrPollState::Expired),
                Some(801) => Ok(QrPollState::Waiting),
                Some(802) => Ok(QrPollState::Scanned),
                Some(803) => {
                    let body_cookie = value.get("cookie").and_then(Value::as_str);
                    let secret = secret_from_set_cookies(Provider::Netease, &set_cookies, None)
                        .or_else(|err| {
                            body_cookie
                                .ok_or(err)
                                .and_then(|raw| CookieSecret::from_user_paste(Provider::Netease, raw))
                        })?;
                    let verified = validate(Provider::Netease, secret).await?;
                    Ok(QrPollState::Confirmed(verified))
                }
                _ => Err(AccountError::Unverified),
            }
        }
        Provider::Bilibili => {
            let url = url::Url::parse_with_params(
                "https://passport.bilibili.com/x/passport-login/web/qrcode/poll",
                &[("qrcode_key", key)],
            )
            .map_err(|_| AccountError::Protocol)?;
            let resp = client
                .get(url)
                .header("Referer", "https://www.bilibili.com/")
                .header("Origin", "https://www.bilibili.com")
                .header("Accept", "application/json, text/plain, */*")
                .header("User-Agent", QR_USER_AGENT)
                .send()
                .await
                .map_err(|_| AccountError::Network)?;
            let (value, set_cookies) = read_json_response(resp).await?;
            match value.pointer("/data/code").and_then(Value::as_i64) {
                Some(86038) => Ok(QrPollState::Expired),
                Some(86101) => Ok(QrPollState::Waiting),
                Some(86090) => Ok(QrPollState::Scanned),
                Some(0) => {
                    let fallback_url = value.pointer("/data/url").and_then(Value::as_str);
                    let secret =
                        secret_from_set_cookies(Provider::Bilibili, &set_cookies, fallback_url)?;
                    let verified = validate(Provider::Bilibili, secret).await?;
                    Ok(QrPollState::Confirmed(verified))
                }
                _ => Err(AccountError::Unverified),
            }
        }
    }
}
// Process-wide per-provider revocation. Every local read/write is serialized;
// a session subscribes while holding the same lock, so a credential replaced
// or removed during a request invalidates both the in-flight response and any
// later request. No secret is placed in the watch channel.
struct CredentialEpoch {
    lock: std::sync::Mutex<()>,
    generation: tokio::sync::watch::Sender<u64>,
}
fn epoch(provider: Provider) -> &'static CredentialEpoch {
    static WY: std::sync::OnceLock<CredentialEpoch> = std::sync::OnceLock::new();
    static BILI: std::sync::OnceLock<CredentialEpoch> = std::sync::OnceLock::new();
    let slot = match provider {
        Provider::Netease => &WY,
        Provider::Bilibili => &BILI,
    };
    slot.get_or_init(|| CredentialEpoch {
        lock: std::sync::Mutex::new(()),
        generation: tokio::sync::watch::channel(0).0,
    })
}
impl CredentialEpoch {
    fn revoke(&self) {
        self.generation
            .send_modify(|v| *v = v.checked_add(1).expect("credential epoch exhausted"));
    }
}

pub struct AccountStore {
    root: PathBuf,
}
impl AccountStore {
    /// Never read legacy ListenFree credentials/cookies automatically.
    pub fn profile() -> Self {
        Self {
            root: crate::paths::data_dir().join("provider-accounts"),
        }
    }
    fn file(&self, provider: Provider) -> PathBuf {
        self.root.join(format!("{}.dpapi", provider.id()))
    }
    pub fn save_verified(&self, account: &VerifiedAccount) -> Result<(), AccountError> {
        let provider = account.profile.provider;
        if account.secret.provider != provider {
            return Err(AccountError::Invalid);
        }
        let epoch = epoch(provider);
        let _guard = epoch.lock.lock().map_err(|_| AccountError::Storage)?;
        if provider == Provider::Bilibili {
            bili_grant::revoke(&self.root)?;
            invalidate_bili_wbi_mixin_cache();
        }
        platform_save(&self.root, &self.file(provider), provider, &account.secret)?;
        epoch.revoke();
        Ok(())
    }
    /// Restoring does not imply logged-in status: validate again before use.
    pub fn load(&self, provider: Provider) -> Result<Option<CookieSecret>, AccountError> {
        let _guard = epoch(provider)
            .lock
            .lock()
            .map_err(|_| AccountError::Storage)?;
        platform_load(&self.root, &self.file(provider), provider)
    }
    pub fn logout(&self, provider: Provider) -> Result<(), AccountError> {
        let epoch = epoch(provider);
        let _guard = epoch.lock.lock().map_err(|_| AccountError::Storage)?;
        epoch.revoke();
        if provider == Provider::Bilibili {
            bili_grant::revoke(&self.root)?;
            invalidate_bili_wbi_mixin_cache();
        }
        platform_logout(&self.root, &self.file(provider))
    }
}

/// One explicit Bilibili metadata operation, not a general authenticated
/// HTTP client. Never issues playback-media or CDN requests.
pub(super) struct BiliCatalogSession {
    client: zed_reqwest::Client,
    secret: Option<CookieSecret>,
    generation: tokio::sync::watch::Receiver<u64>,
}
impl BiliCatalogSession {
    pub(super) fn new() -> Result<Self, super::catalog_search::CatalogError> {
        use super::catalog_search::{self, CatalogError};
        let epoch = epoch(Provider::Bilibili);
        let _guard = epoch.lock.lock().map_err(|_| CatalogError::Account)?;
        let generation = epoch.generation.subscribe();
        let secret = if cfg!(windows) {
            let store = AccountStore::profile();
            platform_load(
                &store.root,
                &store.file(Provider::Bilibili),
                Provider::Bilibili,
            )
            .map_err(|_| CatalogError::Account)?
        } else {
            None
        };
        let client = if secret.is_some() {
            secure_client().map_err(|_| CatalogError::Network)?
        } else {
            catalog_search::client()?.clone()
        };
        Ok(Self {
            client,
            secret,
            generation,
        })
    }
    pub(super) fn verify_navigation(
        &self,
        value: &Value,
    ) -> Result<(), super::catalog_search::CatalogError> {
        if self.secret.is_some() {
            parse_profile(Provider::Bilibili, value)
                .map_err(|_| super::catalog_search::CatalogError::Account)?;
        }
        Ok(())
    }
    pub(super) fn has_account(&self) -> bool {
        self.secret.is_some()
    }
    pub(super) fn revision(&self) -> u64 {
        *self.generation.borrow()
    }
    pub(super) fn current(&self) -> bool {
        !self.generation.has_changed().unwrap_or(true)
    }

    pub(super) async fn get(
        &self,
        url: url::Url,
    ) -> Result<Value, super::catalog_search::CatalogError> {
        use super::catalog_search::CatalogError;
        if !bili_metadata_url(&url) || !self.current() {
            return Err(CatalogError::Account);
        }
        let mut request = self
            .client
            .get(url)
            .header("User-Agent", "ListenFree Next")
            .header("Referer", "https://www.bilibili.com/")
            .header("Accept", "application/json");
        if let Some(secret) = &self.secret {
            let mut header = zed_reqwest::header::HeaderValue::from_bytes(secret.header())
                .map_err(|_| CatalogError::Account)?;
            header.set_sensitive(true);
            request = request.header("Cookie", header);
        }
        let mut generation = self.generation.clone();
        let result = tokio::select! {
            biased;
            _=generation.changed()=>Err(CatalogError::Account),
            data=async {
                let mut response=request.send().await.map_err(|_|CatalogError::Network)?;
                if !response.status().is_success(){return Err(CatalogError::Http);}
                const LIMIT:usize=4*1024*1024;
                if response.content_length().is_some_and(|n|n>LIMIT as u64){return Err(CatalogError::Limit);}
                let mut body=Zeroizing::new(Vec::new());
                while let Some(chunk)=response.chunk().await.map_err(|_|CatalogError::Network)? {
                    if chunk.len()>LIMIT.saturating_sub(body.len()){return Err(CatalogError::Limit);}
                    body.extend_from_slice(&chunk);
                }
                serde_json::from_slice(&body).map_err(|_|CatalogError::UnsupportedResponse)
            }=>data,
        };
        if !self.current() {
            return Err(CatalogError::Account);
        }
        result
    }

    /// Scoped Bilibili MV API helper (nav, view, wbi search, wbi playurl).
    /// Works both logged-in and anonymous; never forwards cookies to any CDN
    /// or non-`api.bilibili.com` origin.
    pub(super) async fn get_mv(
        &self,
        url: url::Url,
        referer: &str,
    ) -> Result<Value, super::catalog_search::CatalogError> {
        use super::catalog_search::CatalogError;
        if !bili_mv_api_url(&url)
            || !self.current()
            || !referer.starts_with("https://www.bilibili.com/")
            || referer.chars().any(char::is_control)
        {
            return Err(CatalogError::Account);
        }
        const DESKTOP_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) \
            AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
        let mut request = self
            .client
            .get(url)
            .header("User-Agent", DESKTOP_UA)
            .header("Referer", referer)
            .header("Accept", "application/json, text/plain, */*");
        if let Some(secret) = &self.secret {
            let mut header = zed_reqwest::header::HeaderValue::from_bytes(secret.header())
                .map_err(|_| CatalogError::Account)?;
            header.set_sensitive(true);
            request = request.header("Cookie", header);
        }
        let mut generation = self.generation.clone();
        let result = tokio::select! {
            biased;
            _ = generation.changed() => Err(CatalogError::Account),
            data = async {
                let mut response = request.send().await.map_err(|_| CatalogError::Network)?;
                if !response.status().is_success() {
                    return Err(CatalogError::Http);
                }
                const LIMIT: usize = 4 * 1024 * 1024;
                if response.content_length().is_some_and(|n| n > LIMIT as u64) {
                    return Err(CatalogError::Limit);
                }
                let mut body = Zeroizing::new(Vec::new());
                while let Some(chunk) = response.chunk().await.map_err(|_| CatalogError::Network)? {
                    if chunk.len() > LIMIT.saturating_sub(body.len()) {
                        return Err(CatalogError::Limit);
                    }
                    body.extend_from_slice(&chunk);
                }
                serde_json::from_slice(&body).map_err(|_| CatalogError::UnsupportedResponse)
            } => data,
        };
        if !self.current() {
            return Err(CatalogError::Account);
        }
        result
    }
}
const BILI_WBI_MIXIN_TTL: std::time::Duration = std::time::Duration::from_secs(30 * 60);

struct CachedBiliWbiMixin {
    mixin_key: String,
    grant_revision: String,
    epoch: u64,
    fetched_at: std::time::Instant,
}

#[derive(Default)]
struct BiliWbiMixinCache {
    entry: Option<CachedBiliWbiMixin>,
}

impl BiliWbiMixinCache {
    fn get(&mut self, grant_revision: &str, epoch: u64, now: std::time::Instant) -> Option<String> {
        match self.entry.as_ref() {
            Some(entry)
                if entry.grant_revision == grant_revision
                    && entry.epoch == epoch
                    && now.saturating_duration_since(entry.fetched_at) < BILI_WBI_MIXIN_TTL =>
            {
                Some(entry.mixin_key.clone())
            }
            _ => {
                self.entry = None;
                None
            }
        }
    }

    fn set(
        &mut self,
        mixin_key: String,
        grant_revision: String,
        epoch: u64,
        now: std::time::Instant,
    ) {
        self.entry = Some(CachedBiliWbiMixin {
            mixin_key,
            grant_revision,
            epoch,
            fetched_at: now,
        });
    }

    fn invalidate(&mut self) {
        self.entry = None;
    }
}

fn bili_wbi_mixin_cache() -> &'static std::sync::Mutex<BiliWbiMixinCache> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<BiliWbiMixinCache>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(BiliWbiMixinCache::default()))
}

fn get_cached_bili_wbi_mixin(grant_revision: &str, epoch: u64) -> Option<String> {
    let mut guard = bili_wbi_mixin_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    guard.get(grant_revision, epoch, std::time::Instant::now())
}

fn set_cached_bili_wbi_mixin(mixin_key: String, grant_revision: String, epoch: u64) {
    let mut guard = bili_wbi_mixin_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    guard.set(mixin_key, grant_revision, epoch, std::time::Instant::now());
}

fn invalidate_bili_wbi_mixin_cache() {
    let mut guard = bili_wbi_mixin_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    guard.invalidate();
}

/// Separate, grant-bound playback session. It cannot be used by the metadata
/// catalog, SourceHost, or an arbitrary URL consumer. Never sends the account
/// Cookie to a media origin.
pub(super) struct BiliPlaybackSession {
    grant: BiliGrant,
    secret: CookieSecret,
    generation: tokio::sync::watch::Receiver<u64>,
}
impl BiliPlaybackSession {
    pub(super) fn new(track: &super::bilibili_playback::AuthorizedBiliTrack) -> Result<Self, AccountError> {
        if !track.valid() { return Err(AccountError::Invalid); }
        let ep=epoch(Provider::Bilibili);
        let _lock=ep.lock.lock().map_err(|_| AccountError::Storage)?;
        let store=AccountStore::profile();
        let grant=store.capture_bili_grant(track.grant_revision()).ok_or(AccountError::Unverified)?;
        let secret=platform_load(&store.root,&store.file(Provider::Bilibili),Provider::Bilibili)?
            .ok_or(AccountError::Unverified)?;
        if !grant.current() {return Err(AccountError::Unverified);}
        Ok(Self{grant,secret,generation:ep.generation.subscribe()})
    }
    fn current(&self)->bool {
        !self.generation.has_changed().unwrap_or(true) && self.grant.current()
    }
    async fn get(&self, url: url::Url) -> Result<Value,AccountError> {
        if !self.current() || url.scheme()!="https" || url.host_str()!=Some("api.bilibili.com")
            || url.port_or_known_default()!=Some(443) || !url.username().is_empty()
            || url.password().is_some() || url.fragment().is_some()
            || !matches!(url.path(),"/x/web-interface/nav"|"/x/player/wbi/playurl") {
            return Err(AccountError::Unverified);
        }
        let client=super::lx_https::pinned_public_https(&url,Some(std::time::Duration::from_secs(12)))
            .await.map_err(|_|AccountError::Network)?;
        if !self.current() {return Err(AccountError::Unverified);}
        let mut header=zed_reqwest::header::HeaderValue::from_bytes(self.secret.header())
            .map_err(|_| AccountError::Invalid)?;
        header.set_sensitive(true);
        let request=client.get(url)
            .header("User-Agent","ListenFree Next")
            .header("Referer","https://www.bilibili.com/")
            .header("Accept","application/json")
            .header("Cookie",header);
        let mut generation=self.generation.clone();
        let result=tokio::select! {
            biased;
            _=generation.changed()=>Err(AccountError::Unverified),
            data=async {
                let mut response=request.send().await.map_err(|_|AccountError::Network)?;
                if !response.status().is_success() {return Err(AccountError::Unverified);}
                const LIMIT:usize=2*1024*1024;
                if response.content_length().is_some_and(|n|n>LIMIT as u64){return Err(AccountError::Protocol);}
                let mut body=Zeroizing::new(Vec::new());
                while let Some(chunk)=response.chunk().await.map_err(|_|AccountError::Network)? {
                    if !self.current() {return Err(AccountError::Unverified);}
                    if chunk.len()>LIMIT.saturating_sub(body.len()){return Err(AccountError::Protocol);}
                    body.extend_from_slice(&chunk);
                }
                serde_json::from_slice(&body).map_err(|_|AccountError::Protocol)
            }=>data
        };
        if !self.current(){return Err(AccountError::Unverified);}
        result
    }
    async fn fetch_wbi_mixin(&self) -> Result<String, AccountError> {
        let nav = self
            .get(
                url::Url::parse("https://api.bilibili.com/x/web-interface/nav")
                    .expect("fixed Bili navigation"),
            )
            .await?;
        parse_profile(Provider::Bilibili, &nav)?;
        let mixin = super::bilibili_catalog::mixin(&nav).ok_or(AccountError::Protocol)?;
        let epoch = *self.generation.borrow();
        if self.current() {
            set_cached_bili_wbi_mixin(
                mixin.clone(),
                self.grant.revision().to_owned(),
                epoch,
            );
        }
        Ok(mixin)
    }

    pub(super) async fn resolve(
        &self,
        key: &super::bilibili_playback::BiliCatalogKey,
        quality: super::bilibili_playback::BiliQuality,
    ) -> Result<super::bilibili_playback::ResolvedBiliAudio, AccountError> {
        if !self.current() {
            return Err(AccountError::Unverified);
        }
        let epoch = *self.generation.borrow();
        let (mixin, used_cache) = match get_cached_bili_wbi_mixin(self.grant.revision(), epoch) {
            Some(cached) => (cached, true),
            None => (self.fetch_wbi_mixin().await?, false),
        };
        let endpoint = super::bilibili_playback::playback_endpoint_with_mixin(key, &mixin)
            .ok_or(AccountError::Protocol)?;
        let mut reply = self.get(endpoint).await?;
        // Invalidate and re-fetch WBI mixin once if a cached signature is rejected
        // by Bilibili (`-403` access/WBI denied or `-352` risk/signature invalid).
        if used_cache && matches!(reply.get("code").and_then(Value::as_i64), Some(-403 | -352)) {
            invalidate_bili_wbi_mixin_cache();
            let fresh_mixin = self.fetch_wbi_mixin().await?;
            let fresh_endpoint =
                super::bilibili_playback::playback_endpoint_with_mixin(key, &fresh_mixin)
                    .ok_or(AccountError::Protocol)?;
            reply = self.get(fresh_endpoint).await?;
        }
        super::bilibili_playback::select_audio(&reply, quality).ok_or(AccountError::Unverified)
    }
}

/// One fixed NetEase search or collection metadata operation. Capture the
/// saved credential and revocation watch under the same lock; if the account
/// changes, never silently downgrade to anonymous or mix batch identities.
/// No playback URL, lyrics, arbitrary provider URL or CDN transport is allowed.
pub(super) struct NeteaseCatalogSession {
    client: zed_reqwest::Client,
    secret: Option<CookieSecret>,
    generation: tokio::sync::watch::Receiver<u64>,
}
impl NeteaseCatalogSession {
    pub(super) fn new() -> Result<Self, super::catalog_search::CatalogError> {
        use super::catalog_search::{self, CatalogError};
        let epoch = epoch(Provider::Netease);
        let _guard = epoch.lock.lock().map_err(|_| CatalogError::Account)?;
        let generation = epoch.generation.subscribe();
        let secret = if cfg!(windows) {
            let store = AccountStore::profile();
            platform_load(&store.root, &store.file(Provider::Netease), Provider::Netease)
                .map_err(|_| CatalogError::Account)?
        } else { None };
        let client = if secret.is_some() {
            secure_client().map_err(|_| CatalogError::Network)?
        } else { catalog_search::client()?.clone() };
        Ok(Self { client, secret, generation })
    }
    pub(super) fn current(&self) -> bool {
        !self.generation.has_changed().unwrap_or(true)
    }
    pub(super) fn has_account(&self) -> bool { self.secret.is_some() }
    pub(super) async fn get(&self, url: url::Url) -> Result<Vec<u8>, super::catalog_search::CatalogError> {
        use super::catalog_search::CatalogError;
        if !netease_metadata_url(&url) || !self.current() { return Err(CatalogError::Account); }
        let mut request = self.client.get(url)
            .header("User-Agent", "ListenFree Next")
            .header("Referer", "https://music.163.com/")
            .header("Accept", "application/json");
        if let Some(secret) = &self.secret {
            let mut header = zed_reqwest::header::HeaderValue::from_bytes(secret.header())
                .map_err(|_| CatalogError::Account)?;
            header.set_sensitive(true);
            request = request.header("Cookie", header);
        }
        let mut generation = self.generation.clone();
        let result = tokio::select! {
            biased;
            _ = generation.changed() => Err(CatalogError::Account),
            data = async {
                let mut response = request.send().await.map_err(|_| CatalogError::Network)?;
                if !response.status().is_success() {
                    if self.secret.is_some() && response.status().as_u16() == 401 {
                        return Err(CatalogError::Account);
                    }
                    return Err(CatalogError::Http);
                }
                const LIMIT: usize = 8 * 1024 * 1024;
                if response.content_length().is_some_and(|n| n > LIMIT as u64) { return Err(CatalogError::Limit); }
                let mut body = Vec::new();
                while let Some(chunk) = response.chunk().await.map_err(|_| CatalogError::Network)? {
                    if chunk.len() > LIMIT.saturating_sub(body.len()) { return Err(CatalogError::Limit); }
                    body.extend_from_slice(&chunk);
                }
                Ok(body)
            } => data,
        };
        if !self.current() { return Err(CatalogError::Account); }
        result
    }
}
fn netease_metadata_url(url: &url::Url) -> bool {
    if url.scheme() != "https" || url.host_str() != Some("music.163.com")
        || url.port_or_known_default() != Some(443) || !url.username().is_empty()
        || url.password().is_some() || url.fragment().is_some() { return false; }
    let path = url.path();
    if let Some(id) = path.strip_prefix("/api/v1/album/") {
        return !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_digit())
            && id.bytes().any(|b| b != b'0');
    }
    matches!(
        path,
        "/api/search/get/web"
            | "/api/search/suggest/web"
            | "/api/cloudsearch/pc"
            | "/api/v6/playlist/detail"
            | "/api/song/detail/"
            | "/api/v3/discovery/recommend/songs"
            | "/api/mv/detail"
            | "/api/mv/url"
    )
}

fn bili_metadata_url(url: &url::Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("api.bilibili.com")
        && url.port_or_known_default() == Some(443)
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && matches!(
            url.path(),
            "/x/web-interface/nav" | "/x/web-interface/view" | "/x/web-interface/wbi/search/type"
        )
}

fn bili_mv_api_url(url: &url::Url) -> bool {
    bili_metadata_url(url)
        || (url.scheme() == "https"
            && url.host_str() == Some("api.bilibili.com")
            && url.port_or_known_default() == Some(443)
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
            && url.path() == "/x/player/wbi/playurl")
}

#[cfg(not(windows))]
fn platform_save(_: &Path, _: &Path, _: Provider, _: &CookieSecret) -> Result<(), AccountError> {
    Err(AccountError::Platform)
}
#[cfg(not(windows))]
fn platform_load(_: &Path, _: &Path, _: Provider) -> Result<Option<CookieSecret>, AccountError> {
    Err(AccountError::Platform)
}
#[cfg(not(windows))]
fn platform_logout(_: &Path, _: &Path) -> Result<(), AccountError> {
    Err(AccountError::Platform)
}

#[cfg(windows)]
use windows_store::{load as platform_load, logout as platform_logout, save as platform_save};
#[cfg(windows)]
mod windows_store {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::{
        fs::{self, OpenOptions},
        io::{Read, Write},
        os::windows::{ffi::OsStrExt, fs::MetadataExt},
        ptr,
    };
    #[repr(C)]
    struct DataBlob {
        len: u32,
        data: *mut u8,
    }
    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            input: *const DataBlob,
            description: *const u16,
            entropy: *const DataBlob,
            reserved: *const core::ffi::c_void,
            prompt: *const core::ffi::c_void,
            flags: u32,
            output: *mut DataBlob,
        ) -> i32;
        fn CryptUnprotectData(
            input: *const DataBlob,
            description: *mut *mut u16,
            entropy: *const DataBlob,
            reserved: *const core::ffi::c_void,
            prompt: *const core::ffi::c_void,
            flags: u32,
            output: *mut DataBlob,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(memory: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    fn protected_blob(
        root: &Path,
        provider: Provider,
        bytes: &[u8],
        protect: bool,
    ) -> Result<Zeroizing<Vec<u8>>, AccountError> {
        let mut entropy: [u8; 32] = Sha256::new()
            .chain_update(b"ListenFreeNext/Account/v1\0")
            .chain_update(root.to_string_lossy().as_bytes())
            .chain_update(provider.id())
            .finalize()
            .into();
        let input = DataBlob {
            len: u32::try_from(bytes.len()).map_err(|_| AccountError::Storage)?,
            data: bytes.as_ptr() as *mut u8,
        };
        let entropy_blob = DataBlob {
            len: 32,
            data: entropy.as_mut_ptr(),
        };
        let mut out = DataBlob {
            len: 0,
            data: ptr::null_mut(),
        };
        // SAFETY: all DATA_BLOB buffers stay valid throughout the call; DPAPI
        // owns output and LocalFree releases it. No UI prompt or machine-wide key.
        let ok = unsafe {
            if protect {
                CryptProtectData(
                    &input,
                    ptr::null(),
                    &entropy_blob,
                    ptr::null(),
                    ptr::null(),
                    1,
                    &mut out,
                )
            } else {
                CryptUnprotectData(
                    &input,
                    ptr::null_mut(),
                    &entropy_blob,
                    ptr::null(),
                    ptr::null(),
                    1,
                    &mut out,
                )
            }
        };
        entropy.fill(0);
        if ok == 0 || out.data.is_null() {
            if !out.data.is_null() {
                unsafe {
                    LocalFree(out.data.cast());
                }
            }
            return Err(AccountError::Storage);
        }
        let n = out.len as usize;
        let result = if n > 0 && n <= MAX_ENCRYPTED {
            // SAFETY: successful DPAPI return owns exactly n initialized bytes.
            let slice = unsafe { std::slice::from_raw_parts(out.data, n) };
            Ok(Zeroizing::new(slice.to_vec()))
        } else {
            Err(AccountError::Storage)
        };
        // Clear plaintext DPAPI output explicitly before freeing.
        unsafe {
            if !protect {
                for i in 0..n {
                    ptr::write_volatile(out.data.add(i), 0);
                }
            }
            LocalFree(out.data.cast());
        }
        result
    }
    fn valid_dir(path: &Path) -> Result<(), AccountError> {
        let meta = fs::symlink_metadata(path).map_err(|_| AccountError::Storage)?;
        if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
            return Err(AccountError::Storage);
        }
        Ok(())
    }
    fn regular(path: &Path) -> Result<Option<fs::Metadata>, AccountError> {
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Ok(m) if m.is_file() && m.file_attributes() & 0x400 == 0 => Ok(Some(m)),
            _ => Err(AccountError::Storage),
        }
    }
    pub(super) fn save(
        root: &Path,
        path: &Path,
        provider: Provider,
        secret: &CookieSecret,
    ) -> Result<(), AccountError> {
        valid_dir(root.parent().ok_or(AccountError::Storage)?)?;
        match fs::create_dir(root) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            _ => return Err(AccountError::Storage),
        }
        valid_dir(root)?;
        regular(path)?;
        let encrypted = protected_blob(root, provider, secret.header(), true)?;
        let temp = root.join(format!("credential-{:032x}.tmp", rand::random::<u128>()));
        let mut created = false;
        let result = (|| {
            let mut f = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .map_err(|_| AccountError::Storage)?;
            created = true;
            f.write_all(&encrypted)
                .and_then(|_| f.sync_all())
                .map_err(|_| AccountError::Storage)?;
            drop(f);
            valid_dir(root)?;
            regular(path)?;
            let wide = |p: &Path| {
                p.as_os_str()
                    .encode_wide()
                    .chain(Some(0))
                    .collect::<Vec<_>>()
            };
            let (from, to) = (wide(&temp), wide(path));
            // Atomic replacement within the same directory, write through.
            if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 1 | 8) } == 0 {
                return Err(AccountError::Storage);
            }
            Ok(())
        })();
        if result.is_err() && created {
            let _ = fs::remove_file(&temp);
        }
        result
    }
    pub(super) fn load(
        root: &Path,
        path: &Path,
        provider: Provider,
    ) -> Result<Option<CookieSecret>, AccountError> {
        if let Some(parent) = root.parent() {
            if parent.exists() {
                valid_dir(parent)?;
            }
        }
        match fs::symlink_metadata(root) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            _ => valid_dir(root)?,
        }
        let Some(m) = regular(path)? else {
            return Ok(None);
        };
        if m.len() == 0 || m.len() > MAX_ENCRYPTED as u64 {
            return Err(AccountError::Storage);
        }
        let mut encrypted = Vec::new();
        fs::File::open(path)
            .map_err(|_| AccountError::Storage)?
            .take(MAX_ENCRYPTED as u64 + 1)
            .read_to_end(&mut encrypted)
            .map_err(|_| AccountError::Storage)?;
        if encrypted.len() > MAX_ENCRYPTED {
            return Err(AccountError::Storage);
        }
        let mut plaintext = protected_blob(root, provider, &encrypted, false)?;
        CookieSecret::from_canonical(provider, std::mem::take(&mut *plaintext)).map(Some)
    }
    pub(super) fn logout(root: &Path, path: &Path) -> Result<(), AccountError> {
        if let Some(parent) = root.parent() {
            if parent.exists() {
                valid_dir(parent)?;
            }
        }
        match fs::symlink_metadata(root) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            _ => valid_dir(root)?,
        }
        if regular(path)?.is_some() {
            fs::remove_file(path).map_err(|_| AccountError::Storage)?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn canonical_boundary_and_redaction() {
        let input = b"SESSDATA=synthetic==; buvid3=fixture".to_vec();
        let secret = CookieSecret::from_canonical(Provider::Bilibili, input).unwrap();
        assert!(!format!("{secret:?}").contains("synthetic"));
        assert_eq!(
            CookieSecret::from_canonical(Provider::Bilibili, b"SESSDATA=x; SESSDATA=y".to_vec())
                .unwrap_err(),
            AccountError::Invalid
        );
        assert_eq!(
            CookieSecret::from_canonical(
                Provider::Bilibili,
                b"SESSDATA=x\r\nAuthorization:y".to_vec()
            )
            .unwrap_err(),
            AccountError::Invalid
        );
        assert_eq!(
            CookieSecret::from_canonical(Provider::Netease, b"SESSDATA=x".to_vec()).unwrap_err(),
            AccountError::Missing
        );
        assert!(
            CookieSecret::from_canonical(Provider::Bilibili, b"SESSDATA=; buvid3=x".to_vec())
                .is_err()
        );
    }

    #[test]
    fn normalizes_legacy_cookie_input_without_sending_attributes_or_headers() {
        let v = CookieSecret::from_input(
            Provider::Bilibili,
            "Cookie: SESSDATA=a==; Path=/; HttpOnly\r\nbuvid3=synthetic; Secure",
        )
        .unwrap();
        assert_eq!(v.header(), b"SESSDATA=a==; buvid3=synthetic");
        assert_eq!(v.field(b"SESSDATA"), Some(b"a==".as_slice()));
        assert_eq!(
            CookieSecret::from_input(
                Provider::Bilibili,
                "SESSDATA=a\r\nAuthorization: Bearer other"
            )
            .unwrap_err(),
            AccountError::Invalid
        );
        assert_eq!(
            CookieSecret::from_input(Provider::Netease, "MUSIC_U=a; MUSIC_U=b").unwrap_err(),
            AccountError::Invalid
        );
        assert_eq!(
            CookieSecret::from_input(Provider::Netease, "Domain=.music.163.com; SESSDATA=x")
                .unwrap_err(),
            AccountError::Missing
        );
    }

    #[test]
    fn user_paste_extracts_clean_cookies_from_full_browser_dumps() {
        // 1. Messy full browser Cookie header with duplicate NMTID, Priority=High, and tracking noise.
        let messy = "Cookie: _iuqxldmzr_=32; NMTID=old1; WEVNSM=1.0.0; WEVNSM=1.0.0; Priority=High; Partitioned; MUSIC_U=abc123token; __csrf=csrf999; NMTID=new2; sDeviceId=ignored";
        let secret = CookieSecret::from_user_paste(Provider::Netease, messy).unwrap();
        assert_eq!(secret.field(b"MUSIC_U"), Some(b"abc123token".as_slice()));
        assert_eq!(secret.field(b"__csrf"), Some(b"csrf999".as_slice()));
        assert_eq!(secret.field(b"NMTID"), Some(b"new2".as_slice()));
        assert!(secret.field(b"sDeviceId").is_none());

        // 2. Chrome DevTools Application -> Cookies tab-separated table copy.
        let table = "NMTID\tval1\t.music.163.com\t/\t2027\nMUSIC_U\ttable_token\t.music.163.com\t/\t2027\n__csrf\tcs1\t.music.163.com\t/\t2027";
        let secret = CookieSecret::from_user_paste(Provider::Netease, table).unwrap();
        assert_eq!(secret.field(b"MUSIC_U"), Some(b"table_token".as_slice()));
        assert_eq!(secret.field(b"__csrf"), Some(b"cs1".as_slice()));

        // 3. Cookie-Editor JSON array export.
        let json = r#"[{"name":"_ga","value":"x"},{"name":"MUSIC_U","value":"json_tok"},{"name":"__csrf","value":"jc"}]"#;
        let secret = CookieSecret::from_user_paste(Provider::Netease, json).unwrap();
        assert_eq!(secret.field(b"MUSIC_U"), Some(b"json_tok".as_slice()));
        assert_eq!(secret.field(b"__csrf"), Some(b"jc".as_slice()));

        // 4. Copy as cURL snippet.
        let curl = "curl 'https://music.163.com/api/test' \\\n  -H 'accept: */*' \\\n  -H 'cookie: MUSIC_U=curl_tok; __csrf=cc1' \\\n  -H 'user-agent: Mozilla/5.0'";
        let secret = CookieSecret::from_user_paste(Provider::Netease, curl).unwrap();
        assert_eq!(secret.field(b"MUSIC_U"), Some(b"curl_tok".as_slice()));
        assert_eq!(secret.field(b"__csrf"), Some(b"cc1".as_slice()));

        // 5. Set-Cookie extraction (QR login response).
        let set_cookies = vec![
            Zeroizing::new("MUSIC_U=qr_tok; Max-Age=1296000; Path=/; HttpOnly".to_owned()),
            Zeroizing::new("__csrf=qr_csrf; Max-Age=1296000; Path=/".to_owned()),
        ];
        let secret = secret_from_set_cookies(Provider::Netease, &set_cookies, None).unwrap();
        assert_eq!(secret.field(b"MUSIC_U"), Some(b"qr_tok".as_slice()));
        assert_eq!(secret.field(b"__csrf"), Some(b"qr_csrf".as_slice()));

        // 6. Missing MUSIC_U still returns Missing cleanly.
        assert_eq!(
            CookieSecret::from_user_paste(Provider::Netease, "NMTID=only_nmtid; __csrf=abc")
                .unwrap_err(),
            AccountError::Missing
        );
    }
    #[cfg(windows)]
    #[test]
    fn dpapi_is_encrypted_scoped_and_removable() {
        use std::fs;
        let parent = std::env::temp_dir().join(format!(
            "listenfree-account-test-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir(&parent).unwrap();
        let store = AccountStore {
            root: parent.join("provider-accounts"),
        };
        let source = b"SESSDATA=synthetic-secret-only-for-test";
        let account = VerifiedAccount {
            profile: AccountProfile {
                provider: Provider::Bilibili,
                id: 1,
                name: "fixture".into(),
            },
            secret: CookieSecret::from_canonical(Provider::Bilibili, source.to_vec()).unwrap(),
        };
        let result = (|| {
            store.save_verified(&account)?;
            let encrypted =
                fs::read(store.file(Provider::Bilibili)).map_err(|_| AccountError::Storage)?;
            assert!(
                !encrypted
                    .windows(source.len())
                    .any(|window| window == source)
            );
            assert_eq!(
                store.load(Provider::Bilibili)?.as_ref().unwrap().header(),
                source
            );
            fs::copy(
                store.file(Provider::Bilibili),
                store.file(Provider::Netease),
            )
            .map_err(|_| AccountError::Storage)?;
            assert!(store.load(Provider::Netease).is_err());
            store.logout(Provider::Bilibili)?;
            store.logout(Provider::Netease)?;
            assert!(store.load(Provider::Bilibili)?.is_none());
            Ok::<(), AccountError>(())
        })();
        let _ = fs::remove_dir_all(&parent);
        result.unwrap();
    }
    #[test]
    fn catalog_credentials_are_revocable_and_fixed_origin_only() {
        let e = CredentialEpoch {
            lock: std::sync::Mutex::new(()),
            generation: tokio::sync::watch::channel(0).0,
        };
        let receiver = e.generation.subscribe();
        assert!(!receiver.has_changed().unwrap());
        e.revoke();
        assert!(receiver.has_changed().unwrap());
        for good in [
            "https://music.163.com/api/search/get/web?s=fixture&type=1&offset=0&limit=30",
            "https://music.163.com/api/search/suggest/web?s=fixture",
            "https://music.163.com/api/v6/playlist/detail?id=12&n=1000&s=0",
            "https://music.163.com/api/song/detail/?ids=%5B12%2C13%5D",
            "https://music.163.com/api/v1/album/12",
            "https://music.163.com/api/v3/discovery/recommend/songs",
        ] { assert!(netease_metadata_url(&url::Url::parse(good).unwrap())); }
        for bad in [
            "https://music.163.com.evil.invalid/api/search/get/web",
            "https://music.163.com.evil.invalid/api/search/suggest/web",
            "https://user@music.163.com/api/search/get/web",
            "https://music.163.com:8443/api/search/get/web",
            "https://music.163.com/api/v1/album/12/extra",
            "https://music.163.com/api/v1/album/0",
            "https://music.163.com/api/v1/album/%3132",
            "http://music.163.com/api/search/get/web",
            "https://music.163.com/api/search/get/web#redirect",
            "https://music.163.com/api/song/enhance/player/url",
            "https://music.163.com/api/song/lyric",
            "https://p1.music.126.net/api/search/get/web",
        ] { assert!(!netease_metadata_url(&url::Url::parse(bad).unwrap())); }
        for good in [
            "https://api.bilibili.com/x/web-interface/nav",
            "https://api.bilibili.com/x/web-interface/view?bvid=BV1234567890",
            "https://api.bilibili.com/x/web-interface/wbi/search/type",
        ] {
            assert!(bili_metadata_url(&url::Url::parse(good).unwrap()));
        }
        for bad in [
            "https://api.bilibili.com.evil.invalid/x/web-interface/nav",
            "https://user@api.bilibili.com/x/web-interface/nav",
            "https://api.bilibili.com/x/player/wbi/playurl",
            "http://api.bilibili.com/x/web-interface/nav",
            "https://api.bilibili.com:8443/x/web-interface/nav",
            "https://i0.hdslb.com/bfs/archive/fixture.jpg",
        ] {
            assert!(!bili_metadata_url(&url::Url::parse(bad).unwrap()));
        }
    }
    #[test]
    fn netease_catalog_rejects_media_and_revoked_metadata_before_network() {
        use super::super::catalog_search::CatalogError;
        let epoch = CredentialEpoch {
            lock: std::sync::Mutex::new(()),
            generation: tokio::sync::watch::channel(0).0,
        };
        let session = NeteaseCatalogSession {
            client: secure_client().unwrap(),
            secret: Some(CookieSecret::from_input(Provider::Netease, "MUSIC_U=synthetic-fixture").unwrap()),
            generation: epoch.generation.subscribe(),
        };
        crate::RUNTIME.block_on(async {
            assert_eq!(session.get(url::Url::parse("https://music.163.com/api/song/enhance/player/url").unwrap()).await,
                Err(CatalogError::Account));
            assert_eq!(session.get(url::Url::parse("https://music.163.com.evil.invalid/api/search/get/web").unwrap()).await,
                Err(CatalogError::Account));
            epoch.revoke();
            assert_eq!(session.get(url::Url::parse("https://music.163.com/api/search/get/web?s=fixture&type=1").unwrap()).await,
                Err(CatalogError::Account));
        });
    }
    #[test]
    fn bili_wbi_mixin_cache_respects_ttl_grant_epoch_and_invalidation() {
        let mut cache = BiliWbiMixinCache::default();
        let t0 = std::time::Instant::now();
        let key = "0123456789abcdef0123456789abcdef".to_owned();
        let rev_a = "a".repeat(64);
        let rev_b = "b".repeat(64);

        assert!(cache.get(&rev_a, 1, t0).is_none());
        cache.set(key.clone(), rev_a.clone(), 1, t0);
        assert_eq!(
            cache.get(&rev_a, 1, t0 + std::time::Duration::from_secs(60)),
            Some(key.clone())
        );
        // Different grant revision or bumped credential epoch invalidates immediately.
        assert!(cache.get(&rev_b, 1, t0).is_none());
        cache.set(key.clone(), rev_a.clone(), 1, t0);
        assert!(cache.get(&rev_a, 2, t0).is_none());

        // TTL expiry clears the cached key.
        cache.set(key.clone(), rev_a.clone(), 1, t0);
        assert!(cache.get(&rev_a, 1, t0 + BILI_WBI_MIXIN_TTL).is_none());

        // Explicit invalidation (e.g. after -403 / -352) clears immediately.
        cache.set(key, rev_a.clone(), 1, t0);
        cache.invalidate();
        assert!(cache.get(&rev_a, 1, t0).is_none());
    }

    #[test]
    fn requires_actual_verified_identity() {
        assert!(
            parse_profile(
                Provider::Bilibili,
                &json!({"code":0,"data":{"isLogin":false,"mid":7,"uname":"fixture"}})
            )
            .is_err()
        );
        let profile = parse_profile(
            Provider::Bilibili,
            &json!({"code":0,"data":{"isLogin":true,"mid":7,"uname":"fixture"}}),
        )
        .unwrap();
        assert_eq!(profile.id, 7);
        assert!(
            parse_profile(
                Provider::Netease,
                &json!({"code":200,"profile":{"userId":0,"nickname":"fixture"}})
            )
            .is_err()
        );
    }
}
