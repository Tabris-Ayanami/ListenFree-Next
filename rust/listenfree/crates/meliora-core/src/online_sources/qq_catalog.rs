//! Original platform_catalog.cpp QQ metadata contracts, fixed HTTPS endpoint.
//! Only display fields and the exact typed LX music identifiers are retained;
//! URL, playback entitlement, preview and pay fields from responses are ignored.
use super::catalog_search::{
    self as catalog, CatalogCategory as Kind, CatalogDetail, CatalogError as Error, CatalogItem,
    CatalogPage, CatalogProvider,
};
use crate::catalog_fields::{CatalogSourceFields, QqFields, qq_mid};
use serde_json::{Value, json};
use std::collections::HashSet;

const MAX: usize = 8 * 1024 * 1024;
const DETAIL_CAP: usize = 1000;
const PROVIDER: CatalogProvider = CatalogProvider::Tencent;
fn text(v: &Value) -> String {
    catalog::text(v)
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn mid(v: &Value) -> Option<String> {
    v.as_str().filter(|s| qq_mid(s)).map(str::to_owned)
}
fn decimal(v: &Value) -> Option<String> {
    number(v).filter(|n| *n > 0).map(|n| n.to_string())
}
fn singer(v: &Value) -> String {
    v.as_array()
        .into_iter()
        .flatten()
        .take(32)
        .map(|s| text(&s["name"]))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("、")
        .chars()
        .take(512)
        .collect()
}
fn cover(m: &str) -> Option<String> {
    catalog::catalog_cover_url(&format!(
        "https://y.gtimg.cn/music/photo_new/T002R500x500M000{m}.jpg"
    ))
    .map(|u| u.to_string())
}
fn singer_cover(m: &str) -> Option<String> {
    catalog::catalog_cover_url(&format!(
        "https://y.gtimg.cn/music/photo_new/T001R500x500M000{m}.jpg"
    ))
    .map(|u| u.to_string())
}
fn comm() -> Value {
    json!({"ct":"11","cv":"14090508","v":"14090508","tmeAppID":"qqmusic","phonetype":"EBG-AN10","os_ver":"12","QIMEI36":"0"})
}
fn body(module: &str, method: &str, param: Value, playlist: bool) -> Value {
    json!({"comm":if playlist{json!({"g_tk":5381,"uin":0,"format":"json","ct":24,"cv":0})}else{comm()},"req":{"module":module,"method":method,"param":param}})
}
async fn read(mut response: zed_reqwest::Response) -> Result<Value, Error> {
    if !response.status().is_success() {
        return Err(Error::Http);
    }
    if response.content_length().is_some_and(|n| n > MAX as u64) {
        return Err(Error::Limit);
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Error::Network)? {
        if chunk.len() > MAX.saturating_sub(data.len()) {
            return Err(Error::Limit);
        }
        data.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&data).map_err(|_| Error::UnsupportedResponse)
}
async fn request(body: Value) -> Result<Value, Error> {
    let response = catalog::client()?
        .post("https://u.y.qq.com/cgi-bin/musicu.fcg")
        .header("User-Agent", "ListenFree Next")
        .header("Referer", "https://y.qq.com/")
        .header("Content-Type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .map_err(|_| Error::Network)?;
    let root = read(response).await?;
    if number(&root["code"]) != Some(0) || number(&root["req"]["code"]) != Some(0) {
        // Preserve only numeric provider status in diagnostics. Never log the
        // query, provider response body, media fields or account data.
        tracing::debug!(root_code=?number(&root["code"]),request_code=?number(&root["req"]["code"]),
            "QQ catalog service rejected metadata request");
        return Err(Error::Service);
    }
    let data = root
        .get("req")
        .and_then(|v| v.get("data"))
        .filter(|v| v.is_object())
        .ok_or(Error::UnsupportedResponse)?;
    if data.get("code").is_some_and(|v| number(v) != Some(0)) {
        return Err(Error::Service);
    }
    Ok(data.clone())
}
fn song(raw: &Value) -> Option<CatalogItem> {
    let v = raw.get("songInfo").unwrap_or(raw);
    let id = mid(&v["mid"])?;
    let mut title = text(&v["name"]);
    if title.is_empty() {
        title = text(&v["title"]);
    }
    if title.is_empty() {
        return None;
    }
    let album_id = mid(&v["album"]["mid"]);
    let file = &v["file"];
    let size_128 = number(&file["size_128mp3"])
        .filter(|&n| n > 0)
        .or_else(|| number(&file["size_96aac"]).filter(|&n| n > 0))
        .or_else(|| number(&file["size_ogg"]).filter(|&n| n > 0))
        .unwrap_or(0);
    let size_320 = number(&file["size_320mp3"])
        .filter(|&n| n > 0)
        .or_else(|| number(&file["size_192ogg"]).filter(|&n| n > 0))
        .or_else(|| number(&file["size_192aac"]).filter(|&n| n > 0))
        .unwrap_or(0);
    let size_flac = number(&file["size_flac"]).unwrap_or(0);
    let size_hires = number(&file["size_hires"])
        .filter(|&n| n > 0)
        .or_else(|| file["size_new"].get(0).and_then(number).filter(|&n| n > 0))
        .unwrap_or(0);
    let qq = number(&v["id"])
        .zip(mid(&file["media_mid"]))
        .map(|(song_id, media_mid)| QqFields {
            song_mid: id.clone(),
            song_id,
            media_mid,
            quality_sizes: [size_128, size_320, size_flac, size_hires],
        })
        .filter(QqFields::valid);
    let artwork = v["album"]["pmid"]
        .as_str()
        .and_then(cover)
        .or_else(|| album_id.as_deref().and_then(cover))
        .or_else(|| {
            v["vs"]
                .as_array()
                .and_then(|arr| arr.first())
                .and_then(Value::as_str)
                .and_then(cover)
        })
        .or_else(|| {
            v["singer"]
                .as_array()
                .and_then(|arr| arr.first())
                .and_then(|s| mid(&s["mid"]))
                .as_deref()
                .and_then(singer_cover)
        });
    Some(CatalogItem {
        provider: PROVIDER,
        category: Kind::Songs,
        id,
        title,
        artist: singer(&v["singer"]),
        album: text(&v["album"]["name"]),
        album_id,
        duration_ms: number(&v["interval"])
            .and_then(|n| n.checked_mul(1000))
            .filter(|n| *n <= 24 * 60 * 60 * 1000),
        count: None,
        artwork,
        source_fields: qq.map(CatalogSourceFields::Qq),
    })
}
fn collection(v: &Value, kind: Kind) -> Option<CatalogItem> {
    let (id, title, artist, count, artwork) = match kind {
        Kind::Albums => {
            let id = mid(&v["albummid"])?;
            let art = cover(&id);
            let mut artist = singer(&v["singer_list"]);
            if artist.is_empty() {
                artist = text(&v["singer"]);
            }
            (id, text(&v["name"]), artist, number(&v["song_num"]), art)
        }
        Kind::Playlists => (
            decimal(&v["dissid"])?,
            text(&v["dissname"]),
            text(&v["nickname"]),
            number(&v["songnum"]),
            catalog::artwork(&v["logo"]),
        ),
        _ => return None,
    };
    if title.is_empty() {
        return None;
    }
    Some(CatalogItem {
        provider: PROVIDER,
        category: kind,
        id,
        title,
        artist,
        album: String::new(),
        album_id: None,
        duration_ms: None,
        count,
        artwork,
        source_fields: None,
    })
}
pub(super) fn parse_search(data: &Value, kind: Kind) -> Result<CatalogPage, Error> {
    let key = match kind {
        Kind::Songs => "item_song",
        Kind::Albums => "item_album",
        Kind::Playlists => "item_songlist",
    };
    let legacy = match kind {
        Kind::Songs => "/body/song/list",
        Kind::Albums => "/body/album/list",
        Kind::Playlists => "/body/songlist/list",
    };
    let list = data
        .pointer(&format!("/body/{key}"))
        .and_then(Value::as_array)
        .or_else(|| data.pointer(legacy).and_then(Value::as_array))
        .or_else(|| data.get(key).and_then(Value::as_array))
        .or_else(|| {
            if kind == Kind::Songs {
                data.get("songlist").and_then(Value::as_array)
            } else {
                None
            }
        })
        .ok_or(Error::UnsupportedResponse)?;
    let mut seen = HashSet::new();
    let rows = list
        .iter()
        .take(catalog::PAGE_SIZE as usize)
        .filter_map(|v| {
            if kind == Kind::Songs {
                song(v)
            } else {
                collection(v, kind)
            }
        })
        .filter(|r| seen.insert(r.id.clone()))
        .collect::<Vec<_>>();
    let total = number(&data["meta"]["sum"]).or_else(|| number(&data["meta"]["estimate_sum"]));
    Ok(CatalogPage {
        partial: rows.len() < list.len().min(catalog::PAGE_SIZE as usize),
        rows,
        total,
        page_count: None,
    })
}
pub(super) async fn search(kind: Kind, query: &str, page: u32) -> Result<CatalogPage, Error> {
    let query = query.trim();
    if query.is_empty()
        || query.chars().count() > 200
        || query.chars().any(char::is_control)
        || catalog::looks_like_local_path(query)
        || page == 0
        || page > 10_000
    {
        return Err(Error::InvalidQuery);
    }
    let search_type = match kind {
        Kind::Songs => 0,
        Kind::Albums => 2,
        Kind::Playlists => 3,
    };
    // The current public metadata endpoint accepts a native page of five;
    // 10/30 returned provider code 2001 in the same request contract. Use
    // its supported ordinary paging to preserve the original UI page of 30.
    // Stop on any denied/failed slice; do not retry or bypass it.
    const NATIVE_PAGE: u32 = 5;
    const SLICES: u32 = catalog::PAGE_SIZE / NATIVE_PAGE;
    let first = (page - 1) * SLICES + 1;
    let fetch_slice = move |native_page: u32, query_owned: String| async move {
        let req = body(
            "music.search.SearchCgiService",
            "DoSearchForQQMusicMobile",
            json!({"query":query_owned,"search_type":search_type,"page_num":native_page,
                "num_per_page":NATIVE_PAGE,"highlight":0,"nqc_flag":0,"multi_zhida":0,"cat":2,"grp":1,"sin":0,"sem":0}),
            false,
        );
        request(req)
            .await
            .and_then(|data| parse_search(&data, kind))
    };

    let first_slice = fetch_slice(first, query.to_owned()).await?;
    let mut rows = Vec::new();
    let mut seen = HashSet::new();
    let mut total: Option<u64> = first_slice.total;
    let mut partial = first_slice.partial;
    let first_n = first_slice.rows.len();
    if first_n > NATIVE_PAGE as usize {
        return Err(Error::UnsupportedResponse);
    }
    rows.extend(first_slice.rows.into_iter().filter(|r| seen.insert(r.id.clone())));

    let first_done = total.is_some_and(|t| first as u64 * NATIVE_PAGE as u64 >= t) || first_n == 0;
    if first_n == 0 {
        partial |= total.is_some_and(|t| (first as u64) * (NATIVE_PAGE as u64) < t);
    }

    if !first_done {
        let remaining_end = match total {
            Some(t) => {
                let needed_pages = t.div_ceil(NATIVE_PAGE as u64);
                ((first + SLICES) as u64).min(needed_pages + 1) as u32
            }
            None => first + SLICES,
        };
        let mut set = tokio::task::JoinSet::new();
        for native_page in (first + 1)..remaining_end {
            let q = query.to_owned();
            set.spawn(async move { (native_page, fetch_slice(native_page, q).await) });
        }
        let mut fetched = std::collections::BTreeMap::new();
        while let Some(joined) = set.join_next().await {
            if let Ok((native_page, res)) = joined {
                fetched.insert(native_page, res);
            }
        }
        for native_page in (first + 1)..remaining_end {
            let slice = match fetched.remove(&native_page) {
                Some(Ok(v)) => v,
                _ => {
                    partial = true;
                    break;
                }
            };
            total = match (total, slice.total) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (None, b) => b,
                (a, None) => a,
            };
            partial |= slice.partial;
            let n = slice.rows.len();
            if n > NATIVE_PAGE as usize {
                partial = true;
                break;
            }
            let before = rows.len();
            rows.extend(slice.rows.into_iter().filter(|r| seen.insert(r.id.clone())));
            if n > 0 && rows.len() == before {
                partial = true;
                break;
            }
            if total.is_some_and(|t| native_page as u64 * NATIVE_PAGE as u64 >= t) {
                break;
            }
            if n == 0 {
                partial |= total.is_some_and(|t| native_page as u64 * (NATIVE_PAGE as u64) < t);
                break;
            }
        }
    }
    if let Some(t) = total {
        let expected = t
            .saturating_sub((page as u64 - 1) * catalog::PAGE_SIZE as u64)
            .min(catalog::PAGE_SIZE as u64);
        partial |= (rows.len() as u64) < expected;
    }
    Ok(CatalogPage {
        rows,
        total,
        page_count: None,
        partial,
    })
}
pub(super) async fn detail(item: &CatalogItem) -> Result<CatalogDetail, Error> {
    if item.provider != PROVIDER {
        return Err(Error::InvalidQuery);
    }
    let playlist = item.category == Kind::Playlists;
    let playlist_id = if playlist {
        Some(
            item.id
                .parse::<u64>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or(Error::InvalidQuery)?,
        )
    } else {
        None
    };
    if !playlist && (item.category != Kind::Albums || !qq_mid(&item.id)) {
        return Err(Error::InvalidQuery);
    }
    let mut collection = item.clone();
    let mut rows = Vec::new();
    let mut seen = HashSet::new();
    let mut total = None;
    let mut play_count = None;
    let mut offset = 0usize;
    while offset < DETAIL_CAP {
        const PAGE: usize = 100;
        let req = if let Some(id) = playlist_id {
            body(
                "music.srfDissInfo.aiDissInfo",
                "uniform_get_Dissinfo",
                json!({"disstid":id,"enc_host_uin":"","tag":1,"userinfo":1,"song_begin":offset,"song_num":PAGE}),
                true,
            )
        } else {
            body(
                "music.musichallAlbum.AlbumSongList",
                "GetAlbumSongList",
                json!({"albumMid":item.id,"begin":offset,"num":PAGE,"order":2}),
                false,
            )
        };
        let data = match request(req).await {
            Ok(d) => d,
            Err(e) if offset == 0 => return Err(e),
            Err(_) => break,
        };
        let list = if playlist {
            let dir = &data["dirinfo"];
            if decimal(&dir["id"]).as_deref() != Some(item.id.as_str()) {
                return Err(Error::UnsupportedResponse);
            }
            if offset == 0 {
                let name = text(&dir["title"]);
                if !name.is_empty() {
                    collection.title = name;
                }
                collection.artwork = catalog::artwork(&dir["picurl"]).or(collection.artwork);
                collection.artist = text(&dir["host_nick"]);
                play_count = number(&dir["listennum"]);
                total = number(&data["total_song_num"]).or_else(|| number(&dir["songnum"]));
            }
            data.get("songlist").and_then(Value::as_array)
        } else {
            if mid(&data["albumMid"]).as_deref() != Some(item.id.as_str()) {
                return Err(Error::UnsupportedResponse);
            }
            if offset == 0 {
                total = number(&data["totalNum"]);
            }
            data.get("songList").and_then(Value::as_array)
        }
        .ok_or(Error::UnsupportedResponse)?;
        if offset == 0 && total.is_none() {
            return Err(Error::UnsupportedResponse);
        }
        if total == Some(0) && !list.is_empty() {
            return Err(Error::UnsupportedResponse);
        }
        let n = list.len().min(PAGE);
        let before = rows.len();
        for track in list.iter().take(n).filter_map(song) {
            if seen.insert(track.id.clone()) {
                rows.push(track);
            }
        }
        offset += n;
        if playlist
            && number(&data["hasmore"]).is_some_and(|n| n > 0)
            && total.is_some_and(|n| n <= offset as u64)
        {
            total = Some(offset as u64 + 1);
        }
        if n < PAGE || rows.len() == before || total.is_some_and(|t| offset as u64 >= t) {
            break;
        }
    }
    collection.count = total.or(Some(rows.len() as u64));
    Ok(CatalogDetail {
        collection,
        tracks: rows,
        total,
        play_count,
    })
}
pub(super) async fn suggestions(query: &str) -> Result<Vec<String>, Error> {
    if !catalog::valid_suggestion_query(query) {
        return Ok(Vec::new());
    }
    let mut url = url::Url::parse("https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg")
        .expect("fixed QQ URL");
    url.query_pairs_mut()
        .append_pair("format", "json")
        .append_pair("key", query.trim());
    let response = catalog::client()?
        .get(url)
        .header("User-Agent", "ListenFree Next")
        .header("Referer", "https://y.qq.com/")
        .send()
        .await
        .map_err(|_| Error::Network)?;
    let data = read(response).await?;
    if data.get("code").is_some_and(|v| number(v) != Some(0)) {
        return Err(Error::Service);
    }
    let mut seen = HashSet::new();
    Ok(data
        .pointer("/data/song/itemlist")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|v| text(&v["name"]))
        .filter(|s| !s.is_empty() && seen.insert(s.clone()))
        .take(8)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn local_paths_are_rejected_before_any_qq_request() {
        for path in [
            r"C:\private\song.flac",
            r"\\server\music",
            "/home/private/file.mp3",
            "file:///C:/music/x.flac",
        ] {
            assert_eq!(search(Kind::Songs, path, 1).await, Err(Error::InvalidQuery));
            assert!(!catalog::valid_suggestion_query(path));
        }
    }

    #[test]
    fn actual_shape_keeps_only_bounded_qq_identity() {
        let data = json!({"meta":{"sum":7},"body":{"item_song":[{"mid":"012Abc","id":5,"name":"Diagnostic","singer":[{"name":"Test"}],"album":{"mid":"AlbumX","name":"Fixture"},"interval":3,"file":{"media_mid":"Med123","size_flac":123456,"url":"https://untrusted.invalid/audio"},"url":"https://untrusted.invalid/secret"}]}});
        let page = parse_search(&data, Kind::Songs).unwrap();
        assert_eq!(page.total, Some(7));
        let row = &page.rows[0];
        assert_eq!(row.id, "012Abc");
        let Some(CatalogSourceFields::Qq(fields)) = &row.source_fields else {
            panic!("missing QQ identifiers");
        };
        assert_eq!(fields.quality_sizes, [0, 0, 123456, 0]);
        assert!(!format!("{row:?}").contains("untrusted.invalid"));
        assert!(song(&json!({"mid":"https://invalid.test","name":"bad"})).is_none());
    }
    #[test]
    fn qq_collections_and_metadata_only_rows_never_grant_media() {
        let data = json!({"meta":{"estimate_sum":9},"body":{
            "item_album":[{"albummid":"AlbumABC","name":"Album","song_num":10}],
            "item_songlist":[{"dissid":"123","dissname":"List","songnum":7}],
            "item_song":[{"mid":"SongABC","name":"No publishable quality","id":42,
                "file":{"media_mid":"FileABC","size_flac":0}}]
        }});
        let albums = parse_search(&data, Kind::Albums).unwrap();
        assert_eq!(albums.total, Some(9));
        assert_eq!(albums.rows[0].id, "AlbumABC");
        assert_eq!(albums.rows[0].count, Some(10));
        let lists = parse_search(&data, Kind::Playlists).unwrap();
        assert_eq!(lists.rows[0].id, "123");
        assert_eq!(lists.rows[0].count, Some(7));
        let songs = parse_search(&data, Kind::Songs).unwrap();
        assert_eq!(songs.rows.len(), 1);
        assert!(songs.rows[0].source_fields.is_none());
        assert!(!super::super::lx_resolver::catalog_identity_available(
            &songs.rows[0]
        ));
    }
    #[tokio::test]
    #[ignore = "explicit public metadata connectivity, no media"]
    async fn public_qq_metadata() {
        assert!(!suggestions("贝多").await.unwrap().is_empty());
        for kind in [Kind::Songs, Kind::Albums, Kind::Playlists] {
            let page = search(kind, "贝多芬", 1).await.unwrap();
            assert!(!page.rows.is_empty());
            println!(
                "{kind:?} rows={} total={:?} partial={}",
                page.rows.len(),
                page.total,
                page.partial
            );
            if kind != Kind::Songs {
                let detail = detail(&page.rows[0]).await.unwrap();
                assert!(!detail.tracks.is_empty());
                println!(
                    "detail rows={} total={:?}",
                    detail.tracks.len(),
                    detail.total
                );
            } else {
                assert!(
                    page.rows
                        .iter()
                        .any(|r| super::super::lx_resolver::catalog_identity_available(r))
                );
            }
        }
    }
}
