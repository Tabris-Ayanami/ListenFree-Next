//! Public directory metadata only. No streaming URLs are returned, passed to
//! media code, fetched, logged or stored. Fixed original provider endpoints.
use crate::online_sources::catalog_search::{self as catalog, CatalogError};
use quick_xml::{Reader, events::Event};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex as StdMutex},
    time::{Duration, Instant},
};
use tokio::sync::Mutex;
use url::Url;

const PAGE: usize = 30;
const XML_LIMIT: usize = 32 * 1024 * 1024;
const JSON_LIMIT: usize = 8 * 1024 * 1024;
const CACHE_TTL: Duration = Duration::from_secs(1800);
pub(crate) const RADIO_BROWSER_MIRRORS: [&str; 3] = [
    "https://fi1.api.radio-browser.info/json/stations/search",
    "https://de2.api.radio-browser.info/json/stations/search",
    "https://de1.api.radio-browser.info/json/stations/search",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Provider {
    Icecast,
    Browser,
    Netease,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Station,
    Podcast,
    Program,
}
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Identity {
    pub provider: Provider,
    pub kind: Kind,
    pub id: String,
    pub podcast: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub identity: Identity,
    pub title: String,
    pub artist: String,
    pub tags: String,
    pub codec: String,
    pub bitrate: u32,
    pub programs: u32,
    pub duration: Option<u64>,
    pub artwork: Option<String>,
}
#[derive(Clone, Debug)]
pub struct Request {
    pub provider: Provider,
    pub podcast_mode: bool,
    pub podcast: Option<String>,
    pub query: String,
    pub category: String,
    pub page: u32,
    pub refresh: bool,
}
#[derive(Clone, Debug)]
pub struct Page {
    pub rows: Vec<Row>,
    pub categories: Vec<(String, String)>,
    pub total: Option<usize>,
    pub more: bool,
}
#[derive(Default)]
pub struct Directory {
    icecast: Mutex<Option<(Instant, Arc<[Row]>)>>,
    broadcast: Mutex<Option<(String, Instant, Arc<[Row]>, Vec<(String, String)>)>>,
    browser_mirror: std::sync::atomic::AtomicUsize,
    stream_urls: StdMutex<HashMap<Identity, String>>,
}

fn numeric_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|c| c.is_ascii_digit())
}
fn valid(req: &Request) -> bool {
    req.page > 0
        && req.page <= 10_000
        && req.query.chars().count() <= 160
        && !req.query.chars().any(char::is_control)
        && match req.provider {
            Provider::Icecast => {
                req.category.is_empty() && req.podcast.is_none() && !req.podcast_mode
            }
            Provider::Browser => {
                ["", "CN", "JP", "US", "GB"].contains(&req.category.as_str())
                    && req.podcast.is_none()
                    && !req.podcast_mode
            }
            Provider::Netease => {
                (req.category.is_empty() || numeric_id(&req.category))
                    && req.podcast.as_deref().is_none_or(numeric_id)
                    && (req.podcast.is_none() || req.podcast_mode)
            }
        }
}
fn empty_row(
    provider: Provider,
    kind: Kind,
    id: String,
    title: String,
    podcast: Option<String>,
) -> Row {
    Row {
        identity: Identity {
            provider,
            kind,
            id,
            podcast,
        },
        title,
        artist: String::new(),
        tags: String::new(),
        codec: String::new(),
        bitrate: 0,
        programs: 0,
        duration: None,
        artwork: None,
    }
}
fn clean(s: &str, n: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(n)
        .collect::<String>()
        .trim()
        .to_owned()
}
fn usable_stream_identity(raw: &str) -> bool {
    // A directory entry can identify a radio station by a URL, but that URL
    // is never exported to or followed by the runtime.
    raw.len() <= 2048
        && Url::parse(raw).ok().is_some_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.host_str().is_some()
                && u.username().is_empty()
                && u.password().is_none()
        })
}
/// A bounded XML leaf decoder; no DTD, external entities, or general XML
/// interpolation. Preserve whitespace and CDATA, decode only predefined
/// XML references/numeric character references.
fn read_leaf(reader: &mut Reader<&[u8]>, end: &[u8]) -> Result<String, CatalogError> {
    let mut out = String::new();
    loop {
        let ev = reader
            .read_event()
            .map_err(|_| CatalogError::UnsupportedResponse)?;
        match ev {
            Event::Text(t) => {
                let value = t.decode().map_err(|_| CatalogError::UnsupportedResponse)?;
                if out.len() < 8192 {
                    out.extend(value.chars().take(8192 - out.len()));
                }
            }
            Event::CData(t) => {
                let value = t.decode().map_err(|_| CatalogError::UnsupportedResponse)?;
                if out.len() < 8192 {
                    out.extend(value.chars().take(8192 - out.len()));
                }
            }
            Event::GeneralRef(r) => {
                if let Some(ch) = r
                    .resolve_char_ref()
                    .map_err(|_| CatalogError::UnsupportedResponse)?
                {
                    if out.len() < 8192 {
                        out.push(ch);
                    }
                } else {
                    let name = r.decode().map_err(|_| CatalogError::UnsupportedResponse)?;
                    let value = quick_xml::escape::resolve_xml_entity(&name)
                        .ok_or(CatalogError::UnsupportedResponse)?;
                    if out.len() < 8192 {
                        out.push_str(value);
                    }
                }
            }
            Event::End(e) if e.name().as_ref() == end => return Ok(out),
            Event::Comment(_) => {}
            _ => return Err(CatalogError::UnsupportedResponse),
        }
    }
}
#[cfg(test)]
fn parse_icecast(bytes: &[u8]) -> Result<Vec<Row>, CatalogError> {
    parse_icecast_with_urls(bytes).map(|(rows, _)| rows)
}
fn parse_icecast_with_urls(
    bytes: &[u8],
) -> Result<(Vec<Row>, Vec<(Identity, String)>), CatalogError> {
    if bytes.len() > XML_LIMIT {
        return Err(CatalogError::Limit);
    }
    let raw = std::str::from_utf8(bytes).map_err(|_| CatalogError::UnsupportedResponse)?;
    let mut reader = Reader::from_str(raw);
    reader.config_mut().trim_text(false);
    let mut result = Vec::new();
    let mut urls = Vec::new();
    let mut seen = HashSet::new();
    let mut root = false;
    let mut closed = false;
    loop {
        match reader
            .read_event()
            .map_err(|_| CatalogError::UnsupportedResponse)?
        {
            Event::DocType(_) => return Err(CatalogError::UnsupportedResponse),
            Event::Start(e) if e.name().as_ref() == b"directory" && !root => root = true,
            Event::End(e) if e.name().as_ref() == b"directory" => closed = true,
            Event::Start(e) if e.name().as_ref() == b"entry" && root && !closed => {
                let mut title = String::new();
                let mut url = String::new();
                let mut tags = String::new();
                let mut codec = String::new();
                let mut bitrate = 0;
                loop {
                    match reader
                        .read_event()
                        .map_err(|_| CatalogError::UnsupportedResponse)?
                    {
                        Event::Start(e) => {
                            let name = e.name().as_ref().to_vec();
                            if !matches!(
                                name.as_slice(),
                                b"server_name"
                                    | b"listen_url"
                                    | b"genre"
                                    | b"server_type"
                                    | b"bitrate"
                            ) {
                                reader
                                    .read_to_end(e.name())
                                    .map_err(|_| CatalogError::UnsupportedResponse)?;
                                continue;
                            }
                            let value = read_leaf(&mut reader, &name)?;
                            match name.as_slice() {
                                b"server_name" => title = clean(&value, 240),
                                b"listen_url" => url = clean(&value, 2049),
                                b"genre" => tags = clean(&value, 300),
                                b"server_type" => codec = clean(&value, 64),
                                b"bitrate" => bitrate = value.trim().parse::<u32>().unwrap_or(0),
                                _ => {}
                            }
                        }
                        Event::End(e) if e.name().as_ref() == b"entry" => break,
                        Event::Eof | Event::DocType(_) => {
                            return Err(CatalogError::UnsupportedResponse);
                        }
                        _ => {}
                    }
                }
                if title.is_empty() || !usable_stream_identity(&url) {
                    continue;
                }
                let id = Sha256::digest(url.as_bytes())
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>();
                if !seen.insert(id.clone()) {
                    continue;
                }
                if result.len() >= 100_000 {
                    return Err(CatalogError::Limit);
                }
                let mut row = empty_row(Provider::Icecast, Kind::Station, id, title, None);
                row.tags = tags;
                row.codec = codec;
                row.bitrate = bitrate;
                row.artist = if row.tags.is_empty() {
                    "Icecast".into()
                } else {
                    format!("Icecast · {}", row.tags)
                };
                urls.push((row.identity.clone(), url));
                result.push(row);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    // A bare <directory></directory> is an unavailable upstream feed.
    // Do not cache it for 30 minutes or replace the last usable directory.
    // A genuine zero-match user filter is handled separately in filtered().
    if !root || !closed || result.is_empty() {
        return Err(CatalogError::UnsupportedResponse);
    }
    result.sort_by_cached_key(|r| r.title.to_lowercase());
    Ok((result, urls))
}

async fn fetch(url: Url, cap: usize) -> Result<Vec<u8>, CatalogError> {
    // The caller constructs fixed public metadata endpoints. No returned URL
    // can reach this transport. Reuse catalog TLS verification/no redirects.
    let mut request = catalog::client()?
        .get(url.clone())
        .header("User-Agent", "ListenFree Next");
    if url.host_str() == Some("music.163.com") {
        request = request.header("Referer", "https://music.163.com/");
    }
    let mut response = request.send().await.map_err(|_| CatalogError::Network)?;
    if !response.status().is_success() {
        return Err(CatalogError::Http);
    }
    if response.content_length().is_some_and(|n| n > cap as u64) {
        return Err(CatalogError::Limit);
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| CatalogError::Network)? {
        if chunk.len() > cap.saturating_sub(data.len()) {
            return Err(CatalogError::Limit);
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}
async fn json_at(base: &str, params: &[(&str, &str)]) -> Result<Value, CatalogError> {
    let mut url = Url::parse(base).map_err(|_| CatalogError::InvalidQuery)?;
    url.query_pairs_mut().extend_pairs(params.iter().copied());
    serde_json::from_slice(&fetch(url, JSON_LIMIT).await?)
        .map_err(|_| CatalogError::UnsupportedResponse)
}
fn netease_ok(v: &Value) -> Result<(), CatalogError> {
    if catalog::number(&v["code"]) != Some(200) {
        return Err(CatalogError::Service);
    }
    Ok(())
}
fn array(v: &Value) -> Result<&Vec<Value>, CatalogError> {
    v.as_array()
        .filter(|x| x.len() <= 1000)
        .ok_or(CatalogError::UnsupportedResponse)
}
#[cfg(test)]
fn browser_rows(v: &Value) -> Result<Vec<Row>, CatalogError> {
    browser_rows_with_urls(v).map(|(rows, _)| rows)
}
fn browser_rows_with_urls(
    v: &Value,
) -> Result<(Vec<Row>, Vec<(Identity, String)>), CatalogError> {
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    let mut urls = Vec::new();
    for x in array(v)? {
        let Some(raw_id) = x["stationuuid"].as_str() else {
            continue;
        };
        let id = clean(raw_id, 64);
        let title = catalog::text(&x["name"]);
        if id.is_empty()
            || title.is_empty()
            || !id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
            || !seen.insert(id.clone())
        {
            continue;
        }
        let Some(stream_url) = x
            .get("url_resolved")
            .and_then(Value::as_str)
            .filter(|u| !u.trim().is_empty())
            .or_else(|| x["url"].as_str())
            .filter(|u| usable_stream_identity(u))
        else {
            continue;
        };
        let mut r = empty_row(Provider::Browser, Kind::Station, id, title, None);
        r.tags = catalog::text(&x["tags"]);
        r.artist = [catalog::text(&x["country"]), catalog::text(&x["language"])]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        r.codec = catalog::text(&x["codec"]);
        r.bitrate = catalog::number(&x["bitrate"])
            .unwrap_or(0)
            .min(u32::MAX as u64) as u32;
        // Arbitrary station favicons are not trusted; keep original placeholder.
        urls.push((r.identity.clone(), stream_url.trim().to_owned()));
        rows.push(r);
    }
    Ok((rows, urls))
}
#[cfg(test)]
fn icecast_fallback_rows(v: &Value) -> Result<Vec<Row>, CatalogError> {
    icecast_fallback_with_urls(v).map(|(rows, _)| rows)
}
/// Fallback directory parser when Xiph's `dir.xiph.org/yp.xml` returns an
/// empty upstream feed (`<directory></directory>`). Keeps `Provider::Icecast`
/// SHA-256 stream identities and strips all raw URLs from `Row` identically to `parse_icecast`.
fn icecast_fallback_with_urls(
    v: &Value,
) -> Result<(Vec<Row>, Vec<(Identity, String)>), CatalogError> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut urls = Vec::new();
    for x in array(v)? {
        let title = catalog::text(&x["name"]);
        let Some(url) = x
            .get("url_resolved")
            .and_then(Value::as_str)
            .filter(|u| !u.trim().is_empty())
            .or_else(|| x["url"].as_str())
            .filter(|u| usable_stream_identity(u))
        else {
            continue;
        };
        if title.is_empty() {
            continue;
        }
        let id = Sha256::digest(url.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        if !seen.insert(id.clone()) {
            continue;
        }
        let mut row = empty_row(Provider::Icecast, Kind::Station, id, title, None);
        row.tags = catalog::text(&x["tags"]);
        row.codec = catalog::text(&x["codec"]);
        row.bitrate = catalog::number(&x["bitrate"])
            .unwrap_or(0)
            .min(u32::MAX as u64) as u32;
        let detail = [catalog::text(&x["country"]), row.tags.clone()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        row.artist = if detail.is_empty() {
            "Icecast".into()
        } else {
            format!("Icecast · {detail}")
        };
        urls.push((row.identity.clone(), url.trim().to_owned()));
        out.push(row);
    }
    if out.is_empty() {
        return Err(CatalogError::UnsupportedResponse);
    }
    Ok((out, urls))
}
fn wy_row(x: &Value, kind: Kind, parent: Option<&str>) -> Option<Row> {
    let id = catalog::id(if kind == Kind::Program {
        &x["mainTrackId"]
    } else {
        &x["id"]
    })?;
    let title = catalog::text(&x["name"]);
    if title.is_empty() {
        return None;
    }
    let mut r = empty_row(
        Provider::Netease,
        kind,
        id,
        title,
        parent.map(str::to_owned),
    );
    r.artist = if kind == Kind::Station {
        catalog::text(&x["regionName"])
    } else {
        catalog::text(&x["dj"]["nickname"])
    };
    r.tags = if kind == Kind::Program {
        catalog::text(&x["radio"]["name"])
    } else {
        catalog::text(&x["category"])
    };
    r.artwork = catalog::artwork(if kind == Kind::Podcast {
        &x["picUrl"]
    } else {
        &x["coverUrl"]
    });
    r.programs = catalog::number(&x["programCount"])
        .unwrap_or(0)
        .min(u32::MAX as u64) as u32;
    if kind == Kind::Program {
        r.duration = catalog::number(&x["duration"]);
    }
    Some(r)
}
fn filtered(rows: &[Row], query: &str, page: u32, categories: Vec<(String, String)>) -> Page {
    let query = query.to_lowercase();
    let start = (page as usize - 1) * PAGE;
    let mut total = 0;
    let mut out = Vec::new();
    for row in rows {
        if !query.is_empty()
            && !row.title.to_lowercase().contains(&query)
            && !row.tags.to_lowercase().contains(&query)
            && !row.artist.to_lowercase().contains(&query)
        {
            continue;
        }
        if total >= start && out.len() < PAGE {
            out.push(row.clone());
        }
        total += 1;
    }
    Page {
        rows: out,
        categories,
        total: Some(total),
        more: total > start + PAGE,
    }
}
impl Directory {
    /// Returns the in-memory stream URL recorded for an Icecast or Radio Browser
    /// station during directory loading. Never persisted into `Row` or favorites.
    pub fn stream_url(&self, id: &Identity) -> Option<String> {
        self.stream_urls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
    }

    fn record_stream_urls(&self, pairs: Vec<(Identity, String)>) {
        if pairs.is_empty() {
            return;
        }
        let mut map = self.stream_urls.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() > 25_000 {
            map.clear();
        }
        for (id, url) in pairs {
            map.insert(id, url);
        }
    }

    async fn browser_json(&self, params: &[(&str, &str)]) -> Result<Value, CatalogError> {
        use std::sync::atomic::Ordering;
        let start = self.browser_mirror.load(Ordering::Relaxed) % RADIO_BROWSER_MIRRORS.len();
        let mut last_err = CatalogError::Network;
        for step in 0..RADIO_BROWSER_MIRRORS.len() {
            let idx = (start + step) % RADIO_BROWSER_MIRRORS.len();
            match json_at(RADIO_BROWSER_MIRRORS[idx], params).await {
                Ok(v) if v.is_array() => {
                    self.browser_mirror.store(idx, Ordering::Relaxed);
                    return Ok(v);
                }
                Ok(_) => last_err = CatalogError::UnsupportedResponse,
                Err(err) => last_err = err,
            }
        }
        Err(last_err)
    }

    pub async fn load(&self, req: &Request) -> Result<Page, CatalogError> {
        if !valid(req) {
            return Err(CatalogError::InvalidQuery);
        }
        let offset = ((req.page - 1) * PAGE as u32).to_string();
        match req.provider {
            Provider::Icecast => {
                let mut cached = self.icecast.lock().await;
                if req.refresh || cached.as_ref().is_none_or(|(t, _)| t.elapsed() > CACHE_TTL) {
                    let yp_rows = match fetch(
                        Url::parse("https://dir.xiph.org/yp.xml").expect("static URL"),
                        XML_LIMIT,
                    )
                    .await
                    {
                        Ok(bytes) => {
                            tokio::task::spawn_blocking(move || parse_icecast_with_urls(&bytes))
                                .await
                                .map_err(|_| CatalogError::UnsupportedResponse)
                                .and_then(|res| res)
                        }
                        Err(err) => Err(err),
                    };
                    let (rows, urls) = match yp_rows {
                        Ok(pair) => pair,
                        Err(_) => {
                            // Upstream Xiph YP feed may return an empty `<directory></directory>`.
                            // Fall back to Radio Browser's public stream directory so the Icecast
                            // tab stays browsable and playable.
                            let v = self
                                .browser_json(&[
                                    ("limit", "250"),
                                    ("offset", "0"),
                                    ("hidebroken", "true"),
                                    ("order", "clickcount"),
                                    ("reverse", "true"),
                                ])
                                .await?;
                            icecast_fallback_with_urls(&v)?
                        }
                    };
                    self.record_stream_urls(urls);
                    *cached = Some((Instant::now(), Arc::from(rows)));
                }
                let (_, rows) = cached.as_ref().ok_or(CatalogError::UnsupportedResponse)?;
                Ok(filtered(rows, &req.query, req.page, vec![]))
            }
            Provider::Browser => {
                let mut params = vec![
                    ("limit", "30"),
                    ("offset", offset.as_str()),
                    ("hidebroken", "true"),
                    ("order", "clickcount"),
                    ("reverse", "true"),
                ];
                if !req.query.is_empty() {
                    params.push(("name", &req.query));
                }
                if !req.category.is_empty() {
                    params.push(("countrycode", &req.category));
                }
                let v = self.browser_json(&params).await?;
                let more = array(&v)?.len() == PAGE;
                let (rows, urls) = browser_rows_with_urls(&v)?;
                self.record_stream_urls(urls);
                Ok(Page {
                    rows,
                    categories: vec![
                        ("".into(), "全部地区".into()),
                        ("CN".into(), "中国".into()),
                        ("JP".into(), "日本".into()),
                        ("US".into(), "美国".into()),
                        ("GB".into(), "英国".into()),
                    ],
                    total: None,
                    more,
                })
            }
            Provider::Netease if req.podcast_mode => {
                let (base, params, kind) = if let Some(id) = req.podcast.as_deref() {
                    (
                        "https://music.163.com/api/dj/program/byradio",
                        vec![
                            ("radioId", id),
                            ("limit", "30"),
                            ("offset", &offset),
                            ("asc", "false"),
                        ],
                        Kind::Program,
                    )
                } else if req.query.is_empty() {
                    (
                        "https://music.163.com/api/djradio/hot/v1",
                        vec![("limit", "30"), ("offset", &offset)],
                        Kind::Podcast,
                    )
                } else {
                    (
                        "https://music.163.com/api/search/get",
                        vec![
                            ("s", req.query.as_str()),
                            ("type", "1009"),
                            ("limit", "30"),
                            ("offset", &offset),
                        ],
                        Kind::Podcast,
                    )
                };
                let v = json_at(base, &params).await?;
                netease_ok(&v)?;
                let a = if kind == Kind::Program {
                    &v["programs"]
                } else {
                    v.get("djRadios").unwrap_or(&v["result"]["djRadios"])
                };
                let total = if kind == Kind::Program {
                    catalog::number(&v["count"])
                } else {
                    catalog::number(&v["result"]["djRadiosCount"])
                }
                .and_then(|n| usize::try_from(n).ok());
                let more = total
                    .map(|n| n > req.page as usize * PAGE)
                    .unwrap_or_else(|| {
                        v["more"]
                            .as_bool()
                            .or_else(|| v["hasMore"].as_bool())
                            .unwrap_or(false)
                    });
                let mut seen = HashSet::new();
                let rows: Vec<_> = array(a)?
                    .iter()
                    .filter_map(|x| wy_row(x, kind, req.podcast.as_deref()))
                    .filter(|r| seen.insert(r.identity.clone()))
                    .collect();
                Ok(Page {
                    rows,
                    categories: vec![],
                    total,
                    more,
                })
            }
            Provider::Netease => {
                let category = if req.category.is_empty() {
                    "0"
                } else {
                    &req.category
                };
                let mut cached = self.broadcast.lock().await;
                if req.refresh
                    || cached
                        .as_ref()
                        .is_none_or(|(id, t, _, _)| id != category || t.elapsed() > CACHE_TTL)
                {
                    let v = json_at(
                        "https://music.163.com/api/voice/broadcast/category/region/get",
                        &[],
                    )
                    .await?;
                    netease_ok(&v)?;
                    let mut categories = vec![("0".into(), "全部分类".into())];
                    categories.extend(array(&v["data"]["categoryList"])?.iter().filter_map(|x| {
                        let id = catalog::id(&x["id"])?;
                        let label = catalog::text(&x["name"]);
                        (!label.is_empty() && id != "0").then_some((id, label))
                    }));
                    if !categories.iter().any(|(id, _)| id == category) {
                        return Err(CatalogError::InvalidQuery);
                    }
                    let mut last = "0".to_owned();
                    let mut score = "-1".to_owned();
                    let mut rows = Vec::new();
                    let mut seen = HashSet::new();
                    for _ in 0..50 {
                        let v = json_at(
                            "https://music.163.com/api/voice/broadcast/channel/list",
                            &[
                                ("categoryId", category),
                                ("regionId", "0"),
                                ("limit", "100"),
                                ("lastId", &last),
                                ("score", &score),
                            ],
                        )
                        .await?;
                        netease_ok(&v)?;
                        let a = array(&v["data"]["list"])?;
                        let before = rows.len();
                        for x in a {
                            if let Some(r) = wy_row(x, Kind::Station, None) {
                                if seen.insert(r.identity.clone()) && rows.len() < 5000 {
                                    rows.push(r);
                                }
                            }
                        }
                        if !v["data"]["hasMore"].as_bool().unwrap_or(false) || rows.len() >= 5000 {
                            break;
                        }
                        let Some(tail) = a.last() else {
                            return Err(CatalogError::UnsupportedResponse);
                        };
                        let next =
                            catalog::id(&tail["id"]).ok_or(CatalogError::UnsupportedResponse)?;
                        let next_score = tail["score"]
                            .as_i64()
                            .ok_or(CatalogError::UnsupportedResponse)?
                            .to_string();
                        if next == last || rows.len() == before {
                            return Err(CatalogError::UnsupportedResponse);
                        }
                        last = next;
                        score = next_score;
                    }
                    *cached = Some((
                        category.to_owned(),
                        Instant::now(),
                        Arc::from(rows),
                        categories,
                    ));
                }
                let (_, _, rows, cats) =
                    cached.as_ref().ok_or(CatalogError::UnsupportedResponse)?;
                Ok(filtered(rows, &req.query, req.page, cats.clone()))
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn icecast_xml_dedup_escape_and_no_url() {
        let s=br#"<directory><entry><server_name>A &amp; B</server_name><listen_url>https://example.test/stream</listen_url><genre>Talk</genre><bitrate>64</bitrate></entry><entry><server_name>dup</server_name><listen_url>https://example.test/stream</listen_url></entry><entry><server_name>bad</server_name><listen_url>file:///private</listen_url></entry></directory>"#;
        let rows = parse_icecast(s).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(parse_icecast(b"<directory></directory>").is_err());
        assert_eq!(filtered(&rows, "missing", 1, vec![]).total, Some(0));
        assert_eq!(rows[0].title, "A & B");
        let cdata=parse_icecast(b"<directory><entry><server_name><![CDATA[A & B]]></server_name><listen_url>https://example.test/live</listen_url></entry></directory>").unwrap();
        assert_eq!(cdata[0].title, "A & B");
        assert_eq!(rows[0].identity.id.len(), 64);
        assert!(
            !serde_json::to_string(&rows)
                .unwrap()
                .contains("example.test")
        );
        assert!(
            parse_icecast(b"<!DOCTYPE directory SYSTEM 'file:///private'><directory/>").is_err()
        );
    }
    #[test]
    fn endpoint_request_constraints() {
        let mut r = Request {
            provider: Provider::Browser,
            podcast_mode: false,
            podcast: None,
            query: String::new(),
            category: "US".into(),
            page: 1,
            refresh: false,
        };
        assert!(valid(&r));
        r.category = "US&url=bad".into();
        assert!(!valid(&r));
        r.provider = Provider::Netease;
        r.category = "0".into();
        r.podcast = Some("123".into());
        assert!(!valid(&r));
        r.podcast_mode = true;
        assert!(valid(&r));
    }
    #[test]
    fn browser_identity_only() {
        let v = serde_json::json!([{"stationuuid":"abc-123","name":"News","url":"https://example.test/live","favicon":"https://private.test/logo","bitrate":64}]);
        let r = browser_rows(&v).unwrap();
        assert_eq!(r.len(), 1);
        assert!(r[0].artwork.is_none());
        assert!(!serde_json::to_string(&r).unwrap().contains("example.test"));
    }
    #[test]
    fn icecast_fallback_hashes_url_and_strips_raw_stream_location() {
        let v = serde_json::json!([
            {"name":"Jazz FM","url_resolved":"https://stream.example.test/jazz","country":"US","tags":"jazz","codec":"MP3","bitrate":128},
            {"name":"Dup Jazz","url_resolved":"https://stream.example.test/jazz","country":"US","tags":"jazz","codec":"MP3","bitrate":128},
            {"name":"Bad","url_resolved":"file:///etc/passwd"}
        ]);
        let rows = icecast_fallback_rows(&v).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].identity.provider, Provider::Icecast);
        assert_eq!(rows[0].identity.id.len(), 64);
        assert!(valid_favorite(&rows[0]));
        assert!(!serde_json::to_string(&rows).unwrap().contains("example.test"));
        assert!(icecast_fallback_rows(&serde_json::json!([])).is_err());
    }
    #[test]
    fn netease_program_id_and_cover_metadata() {
        let v = serde_json::json!({"mainTrackId":42,"name":"Talk","duration":1000,"coverUrl":"https://p2.music.126.net/abc==/123.jpg","mainSong":{"mp3Url":"https://private.test/private.mp3"}});
        let r = wy_row(&v, Kind::Program, Some("12")).unwrap();
        assert_eq!(r.identity.podcast.as_deref(), Some("12"));
        assert_eq!(r.duration, Some(1000));
        assert!(!serde_json::to_string(&r).unwrap().contains("mp3"));
    }
    #[tokio::test]
    #[ignore = "public directory metadata only; deliberate network probe"]
    async fn live_radio_metadata() {
        let directory = Directory::default();
        let mut r = Request {
            provider: Provider::Icecast,
            podcast_mode: false,
            podcast: None,
            query: String::new(),
            category: String::new(),
            page: 1,
            refresh: false,
        };
        for p in [Provider::Icecast, Provider::Browser, Provider::Netease] {
            r.provider = p;
            println!(
                "{p:?} {:?}",
                directory.load(&r).await.map(|x| (
                    x.rows.len(),
                    x.total,
                    x.more,
                    x.categories.len()
                ))
            );
        }
        r.podcast_mode = true;
        let page = directory.load(&r).await.unwrap();
        println!("podcasts {:?} {}", page.rows.len(), page.more);
        if let Some(p) = page.rows.first() {
            r.podcast = Some(p.identity.id.clone());
            println!(
                "programs {:?}",
                directory
                    .load(&r)
                    .await
                    .map(|x| (x.rows.len(), x.total, x.more))
            );
        }
    }
}

/// Original radio favorites are application data, not new settings. Only
/// directory metadata is persisted, not stream URLs or private scripts.
const FAVORITES_LIMIT: usize = 4 * 1024 * 1024;
fn valid_favorite(row: &Row) -> bool {
    let i = &row.identity;
    let stable = match i.provider {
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
            numeric_id(&i.id)
                && (if i.kind == Kind::Program {
                    i.podcast.as_deref().is_some_and(numeric_id)
                } else {
                    i.podcast.is_none()
                })
        }
    };
    stable
        && !row.title.is_empty()
        && row.title.chars().count() <= 512
        && row.artist.chars().count() <= 512
        && row.tags.chars().count() <= 512
        && row.codec.chars().count() <= 512
        && row
            .artwork
            .as_deref()
            .is_none_or(|u| catalog::catalog_cover_url(u).is_some())
}
pub fn load_favorites(root: &std::path::Path) -> std::io::Result<Vec<Row>> {
    use std::io::Read;
    let file = match std::fs::File::open(root.join("radio.favorites.v1.json")) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    file.take(FAVORITES_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > FAVORITES_LIMIT {
        return Err(std::io::Error::other(
            "radio favorite storage exceeded limit",
        ));
    }
    let rows: Vec<Row> = serde_json::from_slice(&bytes).map_err(std::io::Error::other)?;
    let mut seen = HashSet::new();
    if rows.len() > 5000
        || rows
            .iter()
            .any(|r| !valid_favorite(r) || !seen.insert(r.identity.clone()))
    {
        return Err(std::io::Error::other("invalid radio favorite record"));
    }
    Ok(rows)
}
pub fn save_favorites(root: &std::path::Path, rows: &[Row]) -> std::io::Result<()> {
    use std::io::Write;
    let mut seen = HashSet::new();
    if rows.len() > 5000
        || rows
            .iter()
            .any(|r| !valid_favorite(r) || !seen.insert(r.identity.clone()))
    {
        return Err(std::io::Error::other("invalid radio favorite record"));
    }
    let bytes = serde_json::to_vec(rows).map_err(std::io::Error::other)?;
    if bytes.len() > FAVORITES_LIMIT {
        return Err(std::io::Error::other(
            "radio favorite storage exceeded limit",
        ));
    }
    std::fs::create_dir_all(root)?;
    let tmp = root.join(format!(
        ".radio-favorites-{:016x}.tmp",
        rand::random::<u64>()
    ));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, root.join("radio.favorites.v1.json"))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}
#[cfg(test)]
#[test]
fn favorites_persistence_metadata_and_reject_bad_identity() {
    let root = std::env::temp_dir().join(format!("lf-radio-fav-{:016x}", rand::random::<u64>()));
    let row = empty_row(
        Provider::Netease,
        Kind::Podcast,
        "42".into(),
        "Public podcast".into(),
        None,
    );
    save_favorites(&root, &[row.clone()]).unwrap();
    assert_eq!(load_favorites(&root).unwrap(), vec![row.clone()]);
    let mut bad = row.clone();
    bad.identity.id = "https://private.invalid/image".into();
    assert!(save_favorites(&root, &[bad]).is_err());
    assert_eq!(load_favorites(&root).unwrap(), vec![row]);
    save_favorites(&root, &[]).unwrap();
    assert!(load_favorites(&root).unwrap().is_empty());
    std::fs::remove_dir_all(root).unwrap();
}
