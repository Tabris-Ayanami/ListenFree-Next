//! The original ListenFree Bilibili catalog semantics, directly translated
//! from ListenFree-desktop@09e69cfe src/online/bilibili_client.cpp.
//! Metadata only: no playurl, protected audio acquisition, visitor-fingerprint
//! imitation, or retry through alternate endpoints after service refusal.
use super::{
    account::BiliCatalogSession,
    catalog_search::{
        self as catalog, CatalogCategory, CatalogDetail, CatalogError, CatalogItem, CatalogPage,
        CatalogProvider,
    },
};
use md5::{Digest, Md5};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::Url;

const MAX_SEARCH_ITEMS: usize = 30;
const MAX_PAGES: usize = 5000;
const MIXIN: [usize; 32] = [
    46, 47, 18, 2, 53, 8, 23, 32, 15, 50, 10, 31, 58, 3, 45, 35, 27, 43, 5, 49, 33, 9, 42, 19, 29,
    28, 14, 39, 12, 38, 41, 13,
];

fn valid_bvid(id: &str) -> bool {
    id.len() == 12
        && id.starts_with("BV")
        && id.as_bytes()[2..].iter().all(u8::is_ascii_alphanumeric)
}
fn fixed_endpoint(path: &str) -> Url {
    Url::parse(&format!("https://api.bilibili.com{path}"))
        .expect("fixed Bilibili metadata endpoint")
}
pub(super) fn mixin(nav: &Value) -> Option<String> {
    fn key(v: &Value) -> Option<String> {
        let url = Url::parse(v.as_str()?).ok()?;
        if url.scheme() != "https"
            || !matches!(
                url.host_str(),
                Some("i0.hdslb.com" | "i1.hdslb.com" | "i2.hdslb.com" | "i3.hdslb.com")
            )
            || url.port_or_known_default() != Some(443)
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return None;
        }
        let file = url.path_segments()?.next_back()?;
        let stem = file.split_once('.')?.0;
        (stem.len() == 32 && stem.bytes().all(|b| b.is_ascii_hexdigit())).then(|| stem.to_owned())
    }
    let lookup = format!(
        "{}{}",
        key(nav.pointer("/data/wbi_img/img_url")?)?,
        key(nav.pointer("/data/wbi_img/sub_url")?)?
    );
    Some(
        MIXIN
            .iter()
            .map(|index| lookup.as_bytes()[*index] as char)
            .collect(),
    )
}
fn percent(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}
fn signed_search(query: &str, page: u32, mixin: &str, wts: u64) -> Url {
    let sorted = BTreeMap::from([
        ("keyword", query.to_owned()),
        ("search_type", "video".to_owned()),
        ("order", "totalrank".to_owned()),
        ("page_size", "20".to_owned()),
        ("page", page.to_string()),
        ("wts", wts.to_string()),
    ]);
    sign_query("/x/web-interface/wbi/search/type", sorted, mixin)
}
pub(super) fn sign_query(path: &str, mut sorted: BTreeMap<&str,String>, mixin: &str) -> Url {
    for v in sorted.values_mut() {
        v.retain(|c| !matches!(c, '!' | '\'' | '(' | ')' | '*'));
    }
    let query = sorted
        .into_iter()
        .map(|(k, v)| format!("{}={}", percent(k), percent(&v)))
        .collect::<Vec<_>>()
        .join("&");
    let signature = Md5::new()
        .chain_update(query.as_bytes())
        .chain_update(mixin.as_bytes())
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let mut url = fixed_endpoint(path);
    url.set_query(Some(&format!("{query}&w_rid={signature}")));
    url
}
fn view_url(id: &str) -> Result<Url, CatalogError> {
    if !valid_bvid(id) {
        return Err(CatalogError::InvalidQuery);
    }
    let mut url = fixed_endpoint("/x/web-interface/view");
    url.query_pairs_mut().append_pair("bvid", id);
    Ok(url)
}
fn cover(value: &Value) -> Option<String> {
    let original = value.as_str()?;
    let candidate = if original.starts_with("//") {
        format!("https:{original}")
    } else {
        original.to_owned()
    };
    let mut url = Url::parse(&candidate).ok()?;
    if url.scheme() == "http"
        && matches!(
            url.host_str(),
            Some("i0.hdslb.com" | "i1.hdslb.com" | "i2.hdslb.com" | "i3.hdslb.com")
        )
        && url.port_or_known_default() == Some(80)
    {
        url.set_port(None).ok()?;
        url.set_scheme("https").ok()?;
    }
    if !matches!(
        url.host_str(),
        Some("i0.hdslb.com" | "i1.hdslb.com" | "i2.hdslb.com" | "i3.hdslb.com")
    ) {
        return None;
    }
    catalog::catalog_cover_url(url.as_str()).map(|u| u.to_string())
}

fn parse_view(expected: &str, response: &Value) -> Result<CatalogDetail, CatalogError> {
    if response["code"].as_i64() != Some(0) {
        return Err(CatalogError::Service);
    }
    let v = &response["data"];
    if !valid_bvid(expected) || v["bvid"].as_str() != Some(expected) {
        return Err(CatalogError::UnsupportedResponse);
    }
    let pages = v["pages"]
        .as_array()
        .ok_or(CatalogError::UnsupportedResponse)?;
    if pages.is_empty() {
        return Err(CatalogError::UnsupportedResponse);
    }
    if pages.len() > MAX_PAGES {
        return Err(CatalogError::Limit);
    }
    let title = catalog::text(&v["title"]);
    if title.is_empty() {
        return Err(CatalogError::UnsupportedResponse);
    }
    let artist = catalog::text(&v["owner"]["name"]);
    let artwork = cover(&v["pic"]);
    let mut sorted = pages
        .iter()
        .filter_map(|p| Some((catalog::number(&p["page"]).filter(|n| *n > 0)?, p)))
        .collect::<Vec<_>>();
    sorted.sort_by_key(|(page, _)| *page);
    let mut seen_cid = HashSet::new();
    let mut seen_page = HashSet::new();
    let tracks = sorted
        .into_iter()
        .filter_map(|(position, p)| {
            let cid = catalog::number(&p["cid"]).filter(|n| *n > 0)?;
            if !seen_cid.insert(cid) || !seen_page.insert(position) {
                return None;
            }
            let song_title = if pages.len() > 1 {
                catalog::text(&p["part"])
            } else {
                title.clone()
            };
            if song_title.is_empty() {
                return None;
            }
            Some(CatalogItem {source_fields:None,
                provider: CatalogProvider::Bilibili,
                category: CatalogCategory::Songs,
                id: format!("{expected}_{cid}"),
                title: song_title,
                artist: artist.clone(),
                album: String::new(),
                album_id: None,
                duration_ms: catalog::number(&p["duration"]).and_then(|s| s.checked_mul(1000)),
                count: None,
                artwork: artwork.clone(),
            })
        })
        .collect::<Vec<_>>();
    // Do not silently misclassify a malformed multi-P video as a single song.
    if tracks.len() != pages.len() {
        return Err(CatalogError::UnsupportedResponse);
    }
    let count = tracks.len() as u64;
    Ok(CatalogDetail {
        collection: CatalogItem {source_fields:None,
            provider: CatalogProvider::Bilibili,
            category: CatalogCategory::Playlists,
            id: expected.to_owned(),
            title,
            artist,
            album: String::new(),
            album_id: None,
            duration_ms: None,
            count: Some(count),
            artwork,
        },
        tracks,
        total: Some(count),
        play_count: catalog::number(&v["stat"]["view"]),
    })
}
fn parse_search(response: &Value) -> Result<(Vec<String>, u32), CatalogError> {
    if response["code"].as_i64() != Some(0) {
        return Err(CatalogError::Service);
    }
    let data = &response["data"];
    let pages = catalog::number(&data["numPages"])
        .ok_or(CatalogError::UnsupportedResponse)?
        .clamp(1, 10_000) as u32;
    let rows = match data.get("result") {
        Some(Value::Array(rows)) => rows,
        None if catalog::number(&data["numResults"]) == Some(0) => return Ok((vec![], pages)),
        _ => return Err(CatalogError::UnsupportedResponse),
    };
    if rows.len() > MAX_SEARCH_ITEMS {
        return Err(CatalogError::Limit);
    }
    let mut seen = HashSet::new();
    let ids = rows
        .iter()
        .filter_map(|v| v["bvid"].as_str())
        .filter(|id| valid_bvid(id) && seen.insert(*id))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if !rows.is_empty() && ids.is_empty() {
        return Err(CatalogError::UnsupportedResponse);
    }
    Ok((ids, pages))
}

// Original search caches the classified video page for 120 seconds, letting
// the Songs/Playlists tabs reuse the same verified metadata without repeating
// all view requests. No credentials, signed URLs or audio in this cache.
#[derive(Clone)]
struct ClassifiedPage {
    songs: Vec<CatalogItem>,
    playlists: Vec<CatalogItem>,
    total: Option<u64>,
    pages: u32,
    partial: bool,
}
impl ClassifiedPage {
    fn category(&self, category: CatalogCategory) -> CatalogPage {
        CatalogPage {
            rows: match category {
                CatalogCategory::Songs => self.songs.clone(),
                CatalogCategory::Playlists => self.playlists.clone(),
                CatalogCategory::Albums => vec![],
            },
            total: self.total,
            page_count: Some(self.pages),
            partial: self.partial,
        }
    }
}
struct Cached {
    query: String,
    page: u32,
    revision: u64,
    authenticated: bool,
    fetched: Instant,
    results: ClassifiedPage,
}
type SearchCache = VecDeque<Cached>;
fn cache() -> &'static Mutex<SearchCache> {
    static CACHE: OnceLock<Mutex<SearchCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(VecDeque::new()))
}
fn cache_get(
    cache: &mut SearchCache,
    query: &str,
    page: u32,
    revision: u64,
    authenticated: bool,
    now: Instant,
) -> Option<ClassifiedPage> {
    cache.retain(|entry| {
        entry.revision == revision
            && entry.authenticated == authenticated
            && now.saturating_duration_since(entry.fetched) < Duration::from_secs(120)
    });
    let index = cache
        .iter()
        .position(|entry| entry.query == query && entry.page == page)?;
    let entry = cache.remove(index)?;
    let result = entry.results.clone();
    cache.push_front(entry);
    Some(result)
}
fn cache_put(cache: &mut SearchCache, entry: Cached) {
    if entry.results.partial {
        return;
    }
    cache.retain(|old| {
        old.revision == entry.revision
            && old.authenticated == entry.authenticated
            && !(old.query == entry.query && old.page == entry.page)
    });
    cache.push_front(entry);
    cache.truncate(12);
}
fn spawn_view(
    jobs: &mut tokio::task::JoinSet<(usize, Result<CatalogDetail, CatalogError>)>,
    session: Arc<BiliCatalogSession>,
    i: usize,
    id: String,
) {
    jobs.spawn(async move {
        let result = async {
            let view = session.get(view_url(&id)?).await?;
            parse_view(&id, &view)
        }
        .await;
        (i, result)
    });
}

pub(super) async fn search(
    category: CatalogCategory,
    query: &str,
    page: u32,
) -> Result<CatalogPage, CatalogError> {
    let query = query.trim();
    if category == CatalogCategory::Albums
        || query.is_empty()
        || query.chars().count() > 200
        || query.chars().any(char::is_control)
        || !(1..=10_000).contains(&page)
    {
        return Err(CatalogError::InvalidQuery);
    }
    tokio::time::timeout(Duration::from_secs(30), async {
        let session = Arc::new(BiliCatalogSession::new()?);
        let revision = session.revision();
        let authenticated = session.has_account();
        let cached = cache().lock().ok().and_then(|mut cache| {
            cache_get(
                &mut cache,
                query,
                page,
                revision,
                authenticated,
                Instant::now(),
            )
        });
        if let Some(cached) = cached {
            if !session.current() {
                return Err(CatalogError::Account);
            }
            return Ok(cached.category(category));
        }
        let nav = session.get(fixed_endpoint("/x/web-interface/nav")).await?;
        session.verify_navigation(&nav)?;
        // Nav may be unauthenticated (-101) and still supplies the public WBI
        // signing fields. No other service error is treated as success.
        if !matches!(nav["code"].as_i64(), Some(0 | -101)) {
            return Err(CatalogError::Service);
        }
        let mixin = mixin(&nav).ok_or(CatalogError::UnsupportedResponse)?;
        let wts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| CatalogError::Network)?
            .as_secs();
        let result = session.get(signed_search(query, page, &mixin, wts)).await?;
        let (ids, pages) = parse_search(&result)?;
        let mut jobs = tokio::task::JoinSet::new();
        let mut next = ids.iter().cloned().enumerate();
        let mut ordered = Vec::with_capacity(ids.len());
        for (i, id) in next.by_ref().take(4) {
            spawn_view(&mut jobs, session.clone(), i, id);
        }
        let mut denied = false;
        while let Some(result) = jobs.join_next().await {
            match result {
                Ok((i, Ok(detail))) => ordered.push((i, detail)),
                Ok((_, Err(CatalogError::Account))) => return Err(CatalogError::Account),
                // An HTTP refusal is not a reason to make more requests to
                // another endpoint. Stop outstanding/future views; keep the
                // already verified partial metadata only.
                Ok((_, Err(CatalogError::Http))) => {
                    denied = true;
                    break;
                }
                _ => {}
            }
            if let Some((i, id)) = next.next() {
                spawn_view(&mut jobs, session.clone(), i, id);
            }
        }
        drop(jobs);
        if !session.current() {
            return Err(CatalogError::Account);
        }
        let partial = ordered.len() != ids.len();
        if partial && ordered.is_empty() {
            return Err(if denied {
                CatalogError::Http
            } else {
                CatalogError::UnsupportedResponse
            });
        }
        ordered.sort_by_key(|(i, _)| *i);
        let mut results = ClassifiedPage {
            songs: Vec::new(),
            playlists: Vec::new(),
            total: if ids.is_empty() { Some(0) } else { None },
            pages,
            partial,
        };
        for (_, detail) in ordered {
            if detail.tracks.len() == 1 {
                results.songs.extend(detail.tracks);
            } else {
                results.playlists.push(detail.collection);
            }
        }
        if !partial {
            if let Ok(mut cache) = cache().lock() {
                cache_put(
                    &mut cache,
                    Cached {
                        query: query.to_owned(),
                        page,
                        revision,
                        authenticated,
                        fetched: Instant::now(),
                        results: results.clone(),
                    },
                );
            }
        }
        if !session.current() {
            return Err(CatalogError::Account);
        }
        Ok(results.category(category))
    })
    .await
    .map_err(|_| CatalogError::Network)?
}

pub(super) async fn detail(item: &CatalogItem) -> Result<CatalogDetail, CatalogError> {
    if item.category != CatalogCategory::Playlists || !valid_bvid(&item.id) {
        return Err(CatalogError::InvalidQuery);
    }
    let session = BiliCatalogSession::new()?;
    // A saved Cookie must still authenticate before it is used for metadata.
    if session.has_account() {
        let nav = session.get(fixed_endpoint("/x/web-interface/nav")).await?;
        session.verify_navigation(&nav)?;
    }
    let view = session.get(view_url(&item.id)?).await?;
    let result = parse_view(&item.id, &view)?;
    if !session.current() {
        return Err(CatalogError::Account);
    }
    if result.tracks.len() < 2 {
        return Err(CatalogError::UnsupportedResponse);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const ID: &str = "BV1234567890";
    fn fixture() -> Value {
        json!({"code":0,"data":{"bvid":ID,"title":"<em>Video &amp; test</em>","owner":{"name":"Fixture"},
      "pic":"//i0.hdslb.com/bfs/archive/0123456789abcdef0123456789abcdef01234567.jpg",
      "pages":[{"cid":202,"page":2,"part":"Second","duration":5},{"cid":101,"page":1,"part":"First","duration":7}],"stat":{"view":3}}})
    }
    #[test]
    fn strict_multipart_identity_and_order() {
        let detail = parse_view(ID, &fixture()).unwrap();
        assert_eq!(detail.collection.id, ID);
        assert_eq!(detail.collection.title, "Video & test");
        assert_eq!(detail.total, Some(2));
        assert_eq!(detail.tracks[0].id, format!("{ID}_101"));
        assert_eq!(detail.tracks[0].title, "First");
        assert_eq!(detail.tracks[0].duration_ms, Some(7000));
        assert_eq!(detail.tracks[1].id, format!("{ID}_202"));
        assert!(
            detail.tracks[0]
                .artwork
                .as_deref()
                .unwrap()
                .starts_with("https://i0.hdslb.com/")
        );
        assert!(parse_view("BV0000000000", &fixture()).is_err());
        let mut bad = fixture();
        bad["data"]["pages"][1]["cid"] = json!(202);
        assert!(parse_view(ID, &bad).is_err());
        let mut single = fixture();
        single["data"]["pages"].as_array_mut().unwrap().truncate(1);
        assert_eq!(
            parse_view(ID, &single).unwrap().tracks[0].title,
            "Video & test"
        );
        assert!(
            cover(&json!(
                "https://evil.invalid/bfs/archive/0123456789abcdef0123456789abcdef01234567.jpg"
            ))
            .is_none()
        );
    }
    #[test]
    fn category_cache_expires_and_does_not_survive_account_replacement() {
        let now = Instant::now();
        let detail = parse_view(ID, &fixture()).unwrap();
        let complete = ClassifiedPage {
            songs: vec![],
            playlists: vec![detail.collection],
            total: None,
            pages: 7,
            partial: false,
        };
        let mut cache = SearchCache::new();
        cache_put(
            &mut cache,
            Cached {
                query: "fixture".into(),
                page: 2,
                revision: 4,
                authenticated: true,
                fetched: now,
                results: complete,
            },
        );
        let page = cache_get(
            &mut cache,
            "fixture",
            2,
            4,
            true,
            now + Duration::from_secs(119),
        )
        .unwrap();
        assert_eq!(page.category(CatalogCategory::Playlists).rows.len(), 1);
        assert_eq!(page.category(CatalogCategory::Songs).rows.len(), 0);
        assert!(cache_get(&mut cache, "fixture", 2, 5, true, now).is_none());
        assert!(cache.is_empty());
    }
    #[test]
    fn search_page_count_dedup_and_denial() {
        let (ids,pages)=parse_search(&json!({"code":0,"data":{"numPages":11,"result":[{"bvid":ID},{"bvid":ID},{"bvid":"evil"}]}})).unwrap();
        assert_eq!(ids, [ID]);
        assert_eq!(pages, 11);
        assert_eq!(
            parse_search(&json!({"code":-412})),
            Err(CatalogError::Service)
        );
        assert!(
            parse_search(&json!({"code":0,"data":{"numPages":2,"result":[{"bvid":"evil"}]}}))
                .is_err()
        );
    }
    #[cfg(not(windows))]
    #[tokio::test]
    #[ignore = "explicit anonymous public metadata probe only; no audio or account"]
    async fn live_anonymous_catalog_probe() {
        match search(CatalogCategory::Songs, "Beethoven", 1).await {
            Ok(page) => println!(
                "Bilibili public metadata: rows={}, pages={:?}, partial={}",
                page.rows.len(),
                page.page_count,
                page.partial
            ),
            Err(error) => println!("Bilibili public metadata: {error}"),
        }
    }
    #[test]
    fn fixed_wbi_signing_vector() {
        let nav = json!({"code":-101,"data":{"wbi_img":{"img_url":"https://i0.hdslb.com/bfs/wbi/0123456789abcdef0123456789abcdef.png","sub_url":"https://i0.hdslb.com/bfs/wbi/fedcba9876543210fedcba9876543210.png"}}});
        let key = mixin(&nav).unwrap();
        assert_eq!(key, "1022a87ffdaf532cb45ee953dce8c96d");
        let url = signed_search("音乐 !A()", 2, &key, 1700000000);
        assert_eq!(
            url.query().unwrap(),
            "keyword=%E9%9F%B3%E4%B9%90%20A&order=totalrank&page=2&page_size=20&search_type=video&wts=1700000000&w_rid=812d898982c9f3b2213c37f4384e8832"
        );
    }
}
