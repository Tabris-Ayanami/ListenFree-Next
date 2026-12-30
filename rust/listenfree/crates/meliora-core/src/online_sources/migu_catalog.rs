//! Metadata-only Migu catalog based on the original ListenFree public client.
//! No account credentials, media URLs, or arbitrary response fields are stored.
use super::catalog_search::{
    self as catalog, CatalogCategory, CatalogDetail, CatalogError, CatalogItem, CatalogPage,
    CatalogProvider, PAGE_SIZE,
};
use crate::catalog_fields::{CatalogSourceFields, MiguFields, positive_numeric_id};
use md5::{Digest, Md5};
use serde_json::Value;
use std::{
    collections::HashSet,
    time::{SystemTime, UNIX_EPOCH},
};
use url::Url;

const LIMIT: usize = 8 * 1024 * 1024;
const COLLECTION_PAGE: u32 = 100;
const MAX_COLLECTION_PAGES: u32 = 50;
const DEVICE: &str = "963B7AA0D21511ED807EE5846EC87D20";
const PUBLIC_PROTOCOL: &str =
    "6cdc72a439cef99a3418d2a78aa28c73yyapp2d16148780a1dcc7408e06336b98cfd50";

fn query(text: &str) -> Result<&str, CatalogError> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 200 || text.chars().any(char::is_control) {
        return Err(CatalogError::InvalidQuery);
    }
    Ok(text)
}
fn search_endpoint(category: CatalogCategory, text: &str, page: u32) -> Result<Url, CatalogError> {
    if !(1..=10000).contains(&page) {
        return Err(CatalogError::InvalidQuery);
    }
    let name = match category {
        CatalogCategory::Songs => "song",
        CatalogCategory::Albums => "album",
        CatalogCategory::Playlists => "songlist",
    };
    let mut url = Url::parse("https://jadeite.migu.cn/music_search/v3/search/searchAll")
        .expect("static endpoint");
    url.query_pairs_mut()
        .append_pair("isCorrect", "0")
        .append_pair("isCopyright", "1")
        .append_pair("searchSwitch", &format!("{{\"{name}\":1}}"))
        .append_pair("pageSize", &PAGE_SIZE.to_string())
        .append_pair("pageNo", &page.to_string())
        .append_pair("sort", "0")
        .append_pair("sid", "USS")
        .append_pair("text", query(text)?);
    Ok(url)
}
fn collection_endpoint(item: &CatalogItem, page: u32) -> Result<Url, CatalogError> {
    if item.provider != CatalogProvider::Migu
        || !positive_numeric_id(&item.id)
        || !(1..=MAX_COLLECTION_PAGES).contains(&page)
    {
        return Err(CatalogError::InvalidQuery);
    }
    let (path, key) = match item.category {
        CatalogCategory::Albums => (
            "https://app.c.nf.migu.cn/MIGUM2.0/v1.0/content/queryAlbumSong",
            "albumId",
        ),
        CatalogCategory::Playlists => (
            "https://app.c.nf.migu.cn/MIGUM3.0/resource/playlist/song/v2.0",
            "playlistId",
        ),
        _ => return Err(CatalogError::InvalidQuery),
    };
    let mut url = Url::parse(path).expect("static endpoint");
    url.query_pairs_mut()
        .append_pair(key, &item.id)
        .append_pair("pageNo", &page.to_string())
        .append_pair("pageSize", &COLLECTION_PAGE.to_string());
    Ok(url)
}
async fn request(url: Url, search: Option<&str>) -> Result<Value, CatalogError> {
    let client = catalog::client_http1()?;
    let mut req = client
        .get(url)
        .header("Referer", "https://music.migu.cn/")
        .header("User-Agent", "ListenFree Next");
    if let Some(text) = search {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| CatalogError::Network)?
            .as_millis()
            .to_string();
        let signature: String =
            Md5::digest(format!("{text}{PUBLIC_PROTOCOL}{DEVICE}{time}").as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
        req = req
            .header("timestamp", time)
            .header("deviceId", DEVICE)
            .header("uiVersion", "A_music_3.6.1")
            .header("channel", "0146921")
            .header("sign", signature);
    }
    let mut res = req.send().await.map_err(|e| {
        #[cfg(test)]
        eprintln!(
            "Migu metadata transport: connect={} timeout={} request={}",
            e.is_connect(),
            e.is_timeout(),
            e.is_request()
        );
        tracing::debug!(error=?e.without_url(),"Migu metadata transport");
        CatalogError::Network
    })?;
    if !res.status().is_success() {
        return Err(CatalogError::Http);
    }
    if res.content_length().is_some_and(|n| n > LIMIT as u64) {
        return Err(CatalogError::Limit);
    }
    let mut data = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| {
        #[cfg(test)]
        eprintln!(
            "Migu metadata body: timeout={} body={} decode={}",
            e.is_timeout(),
            e.is_body(),
            e.is_decode()
        );
        tracing::debug!(error=?e.without_url(),"Migu metadata body");
        CatalogError::Network
    })? {
        if chunk.len() > LIMIT.saturating_sub(data.len()) {
            return Err(CatalogError::Limit);
        }
        data.extend_from_slice(&chunk);
    }
    let v = catalog::parse_json(CatalogProvider::Migu, &data)?;
    if v.get("code").and_then(Value::as_str) != Some("000000") {
        return Err(CatalogError::Service);
    }
    Ok(v)
}
fn numeric(v: &Value) -> Option<String> {
    let id = v
        .as_str()
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))?;
    positive_numeric_id(&id).then_some(id)
}
fn first_text(v: &Value, keys: &[&str]) -> String {
    keys.iter()
        .map(|key| catalog::text(&v[*key]))
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}
pub(super) fn cover(raw: &Value) -> Option<String> {
    let raw = raw.as_str()?.trim();
    let url = if raw.starts_with("/data/oss/") || raw.starts_with("/prod/file-service/file-down/") {
        format!("https://d.musicapp.migu.cn{raw}")
    } else {
        raw.to_owned()
    };
    let url = catalog::artwork(&Value::String(url))?;
    matches!(
        Url::parse(&url).ok()?.host_str(),
        Some("d.musicapp.migu.cn" | "cdnmusic.migu.cn")
    )
    .then_some(url)
}
fn duration(v: &Value) -> Option<u64> {
    if let Some(s) = catalog::number(&v["duration"]) {
        return s.checked_mul(1000);
    }
    let fields: Vec<_> = v["length"].as_str()?.split(':').collect();
    if fields.len() != 3
        || fields
            .iter()
            .any(|s| s.is_empty() || s.len() > 3 || !s.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let (h, m, s) = (
        fields[0].parse::<u64>().ok()?,
        fields[1].parse::<u64>().ok()?,
        fields[2].parse::<u64>().ok()?,
    );
    if m >= 60 || s >= 60 {
        return None;
    }
    Some((h * 3600 + m * 60 + s) * 1000)
}
fn song(v: &Value, parent: Option<&CatalogItem>) -> Option<CatalogItem> {
    let id = numeric(&v["songId"]).or_else(|| numeric(&v["id"]))?;
    let title = first_text(v, &["name", "songName"]);
    if title.is_empty() {
        return None;
    }
    let mut artist = v["singerList"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .take(32)
                .map(|r| first_text(r, &["name", "singerName"]))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("、")
        })
        .unwrap_or_default();
    if artist.is_empty() {
        artist = first_text(v, &["singerName", "singer"]);
    }
    let mut album = first_text(v, &["album", "albumName"]);
    let mut album_id = numeric(&v["albumId"]);
    let parent = parent.filter(|p| p.category == CatalogCategory::Albums);
    if let Some(p) = parent {
        if album.is_empty() {
            album = p.title.clone();
        }
        if album_id.is_none() {
            album_id = Some(p.id.clone());
        }
    }
    let artwork = ["img3", "img2", "img1", "mediumPic"]
        .iter()
        .find_map(|k| cover(&v[*k]))
        .or_else(|| {
            v["albumImgs"]
                .as_array()?
                .iter()
                .find_map(|r| cover(&r["img"]))
        })
        .or_else(|| parent.and_then(|p| p.artwork.clone()));
    let fields = v["copyrightId"]
        .as_str()
        .and_then(|s| MiguFields::new(id.clone(), s.to_owned()))
        .map(CatalogSourceFields::Migu);
    Some(CatalogItem {
        provider: CatalogProvider::Migu,
        category: CatalogCategory::Songs,
        id,
        title,
        artist,
        album,
        album_id,
        duration_ms: duration(v),
        count: None,
        artwork,
        source_fields: fields,
    })
}
fn collection(category: CatalogCategory, v: &Value) -> Option<CatalogItem> {
    let id = numeric(&v["id"])?;
    let title = catalog::text(&v["name"]);
    if title.is_empty() {
        return None;
    }
    let album = category == CatalogCategory::Albums;
    let artwork = if album {
        v["imgItems"]
            .as_array()
            .and_then(|r| r.iter().find_map(|x| cover(&x["img"])))
    } else {
        cover(&v["musicListPicUrl"])
    };
    Some(CatalogItem {
        provider: CatalogProvider::Migu,
        category,
        id,
        title,
        artist: catalog::text(&v[if album { "singer" } else { "userName" }]),
        album: String::new(),
        album_id: None,
        duration_ms: None,
        count: catalog::number(&v["musicNum"]),
        artwork,
        source_fields: None,
    })
}
fn parse_search(category: CatalogCategory, v: &Value) -> Result<CatalogPage, CatalogError> {
    let key = match category {
        CatalogCategory::Songs => "songResultData",
        CatalogCategory::Albums => "albumResultData",
        CatalogCategory::Playlists => "songListResultData",
    };
    let data = &v[key];
    let rows = data[if category == CatalogCategory::Songs {
        "resultList"
    } else {
        "result"
    }]
    .as_array()
    .ok_or(CatalogError::UnsupportedResponse)?;
    if rows.len() > PAGE_SIZE as usize {
        return Err(CatalogError::Limit);
    }
    let mut seen = HashSet::new();
    let parsed: Vec<_> = rows
        .iter()
        .filter_map(|r| {
            if category == CatalogCategory::Songs {
                song(r.as_array()?.first()?, None)
            } else {
                collection(category, r)
            }
        })
        .filter(|r| seen.insert(r.id.clone()))
        .collect();
    if parsed.is_empty() && !rows.is_empty() {
        return Err(CatalogError::UnsupportedResponse);
    }
    Ok(CatalogPage {
        partial: parsed.len() != rows.len(),
        rows: parsed,
        total: catalog::number(&data["totalCount"]),
        page_count: None,
    })
}
pub async fn search(
    category: CatalogCategory,
    text: &str,
    page: u32,
) -> Result<CatalogPage, CatalogError> {
    let text = query(text)?;
    parse_search(
        category,
        &request(search_endpoint(category, text, page)?, Some(text)).await?,
    )
}
pub async fn suggestions(text: &str) -> Result<Vec<String>, CatalogError> {
    let mut seen = HashSet::new();
    Ok(search(CatalogCategory::Songs, text, 1)
        .await?
        .rows
        .into_iter()
        .map(|r| r.title)
        .filter(|s| seen.insert(s.clone()))
        .take(8)
        .collect())
}
pub async fn detail(item: &CatalogItem) -> Result<CatalogDetail, CatalogError> {
    let mut tracks = Vec::new();
    let mut seen = HashSet::new();
    let mut total = None;
    for page in 1..=MAX_COLLECTION_PAGES {
        let v = request(collection_endpoint(item, page)?, None).await?;
        let rows = v
            .pointer("/data/songList")
            .and_then(Value::as_array)
            .ok_or(CatalogError::UnsupportedResponse)?;
        if rows.len() > COLLECTION_PAGE as usize {
            return Err(CatalogError::Limit);
        }
        total = catalog::number(&v["data"]["totalCount"])
            .or_else(|| catalog::number(&v["data"]["total"]))
            .or(total);
        let old = tracks.len();
        tracks.extend(
            rows.iter()
                .filter_map(|r| song(r, Some(item)))
                .filter(|r| seen.insert(r.id.clone())),
        );
        if old == tracks.len() && !rows.is_empty() && page == 1 {
            return Err(CatalogError::UnsupportedResponse);
        }
        if rows.len() < COLLECTION_PAGE as usize
            || old == tracks.len()
            || total.is_some_and(|n| tracks.len() as u64 >= n)
        {
            break;
        }
    }
    let mut collection = item.clone();
    collection.count = total.or(item.count);
    Ok(CatalogDetail {
        collection,
        tracks,
        total: total.or(item.count),
        play_count: None,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn grouped_preferred_and_detail_time() {
        let v = json!({"songResultData":{"totalCount":4,"resultList":[[{"songId":"1234567890","copyrightId":"123456ABCD1","name":"Fixture","singerList":[{"name":"Synthetic"}],"duration":127},{"songId":"1234567891","name":"Variant"}]]}});
        let p = parse_search(CatalogCategory::Songs, &v).unwrap();
        assert_eq!(p.rows.len(), 1);
        assert_eq!(p.rows[0].artist, "Synthetic");
        assert!(
            p.rows[0]
                .source_fields
                .as_ref()
                .unwrap()
                .valid_for("mg", "1234567890")
        );
        let r=song(&json!({"songId":"1234567890","songName":"Fixture","singer":"Synthetic","length":"00:03:07","albumImgs":[{"img":"/data/oss/resource/cover.png"}]}),None).unwrap();
        assert_eq!(r.duration_ms, Some(187000));
        assert_eq!(r.artist, "Synthetic");
        assert!(r.artwork.is_some());
        assert!(r.source_fields.is_none());
    }
    #[test]
    fn route_and_payload_restrictions() {
        let u = search_endpoint(CatalogCategory::Songs, "a&host=evil.test", 1).unwrap();
        assert_eq!(u.host_str(), Some("jadeite.migu.cn"));
        assert_eq!(
            u.query_pairs().find(|(k, _)| k == "text").unwrap().1,
            "a&host=evil.test"
        );
        assert!(parse_search(CatalogCategory::Albums, &json!({"foreign":"opaque"})).is_err());
        assert!(cover(&json!("https://evil.test/data/oss/resource/a.jpg")).is_none());
    }
    #[tokio::test]
    #[ignore = "public metadata only, no media or lyrics"]
    async fn live_migu_public_catalog() {
        let s = search(CatalogCategory::Songs, "Beethoven", 1)
            .await
            .expect("Migu song search");
        assert!(!s.rows.is_empty());
        assert!(s.rows.iter().any(|r| r.source_fields.is_some()));
        let a = search(CatalogCategory::Albums, "Beethoven", 1)
            .await
            .expect("Migu album search");
        let p = search(CatalogCategory::Playlists, "Beethoven", 1)
            .await
            .expect("Migu playlist search");
        let ad = detail(&a.rows[0]).await.expect("Migu album detail");
        let pd = detail(&p.rows[0]).await.expect("Migu playlist detail");
        assert!(!ad.tracks.is_empty() && !pd.tracks.is_empty());
        let h = suggestions("Beethoven").await.expect("Migu suggestions");
        println!(
            "Migu metadata: songs={} albums={} playlists={} album tracks={} playlist tracks={} hints={}",
            s.rows.len(),
            a.rows.len(),
            p.rows.len(),
            ad.tracks.len(),
            pd.tracks.len(),
            h.len()
        );
    }
}
