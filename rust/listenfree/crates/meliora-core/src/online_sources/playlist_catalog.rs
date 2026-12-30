//! Original CollectionService playlist directory. Public catalog metadata,
//! fixed provider endpoints only. Pasted links are parsed locally; no fetch
//! of the supplied address and no streaming audio, accounts or credentials.
use super::catalog_search::{
    self as catalog, CatalogCategory, CatalogError, CatalogItem, CatalogProvider,
};
use serde_json::{Value, json};
use std::collections::HashSet;
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Kuwo,
    Kugou,
    Qq,
    Netease,
    Migu,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub provider: Provider,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub artwork: Option<String>,
    pub count: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub id: String,
    pub label: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    pub tags: Vec<Tag>,
}
impl Provider {
    pub fn detail_provider(self) -> Option<CatalogProvider> {
        match self {
            Self::Kuwo => Some(CatalogProvider::Kuwo),
            Self::Kugou=>Some(CatalogProvider::Kugou),
            Self::Migu=>Some(CatalogProvider::Migu),
            Self::Netease => Some(CatalogProvider::Netease),
            Self::Qq => Some(CatalogProvider::Tencent),
        }
    }
    pub fn supports_sort(self) -> bool {
        matches!(self, Self::Kuwo | Self::Netease | Self::Qq)
    }
}
impl Entry {
    pub fn detail(&self) -> Option<CatalogItem> {
        Some(CatalogItem {source_fields:None,
            provider: self.provider.detail_provider()?,
            category: CatalogCategory::Playlists,
            id: self.id.clone(),
            title: self.title.clone(),
            artist: self.subtitle.clone(),
            album: String::new(),
            album_id: None,
            duration_ms: None,
            count: self.count,
            artwork: self.artwork.clone(),
        })
    }
}
const MAX: usize = 8 * 1024 * 1024;
fn numeric(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.bytes().all(|b| b.is_ascii_digit())
        && s.bytes().any(|b| b != b'0')
}
fn num_id(value: &Value) -> Option<String> {
    let s = catalog::id(value)?;
    numeric(&s).then_some(s)
}
async fn request(provider: Provider, url: Url, body: Option<Value>) -> Result<Value, CatalogError> {
    let c = catalog::client()?;
    let mut req = if let Some(b) = body {
        c.post(url)
            .header("Content-Type", "application/json")
            .body(b.to_string())
    } else {
        c.get(url)
    };
    let referer = match provider {
        Provider::Kuwo => "https://www.kuwo.cn/",
        Provider::Kugou => "https://www.kugou.com/",
        Provider::Qq => "https://y.qq.com/",
        Provider::Netease => "https://music.163.com/",
        Provider::Migu => "https://music.migu.cn/",
    };
    req = req
        .header("Referer", referer)
        .header("User-Agent", "ListenFree Next");
    let mut res = req.send().await.map_err(|_| CatalogError::Network)?;
    if !res.status().is_success() {
        return Err(CatalogError::Http);
    }
    if res.content_length().is_some_and(|v| v > MAX as u64) {
        return Err(CatalogError::Limit);
    }
    let mut b = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| CatalogError::Network)? {
        if chunk.len() > MAX.saturating_sub(b.len()) {
            return Err(CatalogError::Limit);
        }
        b.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&b).map_err(|_| CatalogError::UnsupportedResponse)
}
fn entry(
    provider: Provider,
    id: &Value,
    title: &Value,
    subtitle: &Value,
    cover: &Value,
    count: &Value,
) -> Option<Entry> {
    let id = num_id(id)?;
    let title = catalog::text(title);
    if title.is_empty() {
        return None;
    }
    Some(Entry {
        provider,
        id,
        title,
        subtitle: catalog::text(subtitle),
        artwork: match provider {
            Provider::Migu => super::migu_catalog::cover(cover),
            Provider::Kugou => super::kugou_catalog::cover_value(cover),
            _ => catalog::artwork(cover),
        },
        count: catalog::number(count),
    })
}
fn migu_rows<'a>(v: &'a Value, out: &mut Vec<&'a Value>, depth: u8) {
    if depth > 12 || out.len() >= 1000 {
        return;
    }
    if let Some(a) = v.as_array() {
        for item in a.iter().take(1000) {
            migu_rows(item, out, depth + 1)
        }
    } else if v.is_object() {
        if v["resType"].as_str() == Some("2021") || v["resType"].as_u64() == Some(2021) {
            out.push(v)
        };
        migu_rows(&v["contents"], out, depth + 1)
    }
}
fn parse(provider: Provider, v: &Value) -> Result<Vec<Entry>, CatalogError> {
    let mut migu = Vec::new();
    let a: Vec<&Value> = match provider {
        Provider::Kuwo => {
            if catalog::number(&v["code"]) != Some(200) {
                return Err(CatalogError::Service);
            };
            v["data"]["data"]
                .as_array()
                .ok_or(CatalogError::UnsupportedResponse)?
                .iter()
                .collect()
        }
        Provider::Netease => {
            if catalog::number(&v["code"]) != Some(200) {
                return Err(CatalogError::Service);
            };
            v["playlists"]
                .as_array()
                .ok_or(CatalogError::UnsupportedResponse)?
                .iter()
                .collect()
        }
        Provider::Kugou => v["plist"]["list"]["info"]
            .as_array()
            .ok_or(CatalogError::UnsupportedResponse)?
            .iter()
            .collect(),
        Provider::Qq => {
            if catalog::number(&v["req"]["code"]) != Some(0) {
                return Err(CatalogError::Service);
            };
            let d = &v["req"]["data"];
            d["v_playlist"]
                .as_array()
                .filter(|a| !a.is_empty())
                .or_else(|| d["content"].as_array())
                .ok_or(CatalogError::UnsupportedResponse)?
                .iter()
                .collect()
        }
        Provider::Migu => {
            migu_rows(&v["data"], &mut migu, 0);
            migu
        }
    };
    if a.len() > 1000 {
        return Err(CatalogError::Limit);
    }
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for r in a {
        let p = match provider {
            Provider::Kuwo if catalog::number(&r["digest"]) == Some(8) => entry(
                provider,
                &r["id"],
                &r["name"],
                &r["uname"],
                &r["img"],
                &r["musiccnt"],
            ),
            Provider::Kuwo => None,
            Provider::Netease => entry(
                provider,
                &r["id"],
                &r["name"],
                &r["creator"]["nickname"],
                &r["coverImgUrl"],
                &r["trackCount"],
            ),
            Provider::Kugou => entry(
                provider,
                &r["specialid"],
                &r["specialname"],
                &r["nickname"],
                r.get("imgurl")
                    .filter(|v| v.as_str().is_some_and(|s| !s.is_empty()))
                    .or_else(|| r.get("special_img").filter(|v| v.as_str().is_some_and(|s| !s.is_empty())))
                    .or_else(|| r.get("img"))
                    .unwrap_or(&Value::Null),
                &r["songcount"],
            ),
            Provider::Qq => entry(
                provider,
                &r["tid"],
                &r["title"],
                &Value::Null,
                r.get("cover_url_big")
                    .filter(|v| v.as_str().is_some_and(|s| !s.is_empty()))
                    .unwrap_or(&r["cover_url_medium"]),
                &r["song_cnt"],
            ),
            Provider::Migu => entry(
                provider,
                &r["resId"],
                &r["txt"],
                &r["txt2"],
                &r["img"],
                &Value::Null,
            ),
        };
        if let Some(p) = p {
            if seen.insert(p.id.clone()) {
                rows.push(p)
            }
        }
        if rows.len() == 1000 {
            break;
        }
    }
    if rows.is_empty() {
        return Err(CatalogError::UnsupportedResponse);
    }
    Ok(rows)
}
fn parse_tags(v: &Value) -> Result<Vec<Group>, CatalogError> {
    if catalog::number(&v["code"]) != Some(200) {
        return Err(CatalogError::Service);
    }
    let mut groups = Vec::new();
    for g in v["data"]
        .as_array()
        .ok_or(CatalogError::UnsupportedResponse)?
        .iter()
        .take(40)
    {
        let title = catalog::text(&g["name"]);
        let mut seen = HashSet::new();
        let tags = g["data"]
            .as_array()
            .into_iter()
            .flatten()
            .take(200)
            .filter(|r| catalog::number(&r["digest"]) == Some(10000))
            .filter_map(|r| {
                Some(Tag {
                    id: num_id(&r["id"])?,
                    label: catalog::text(&r["name"]),
                })
            })
            .filter(|r| !r.label.is_empty() && seen.insert(r.id.clone()))
            .collect::<Vec<_>>();
        if !title.is_empty() && !tags.is_empty() {
            groups.push(Group { title, tags })
        }
    }
    Ok(groups)
}
pub async fn tags() -> Result<Vec<Group>, CatalogError> {
    let u=Url::parse("https://wapi.kuwo.cn/api/pc/classify/playlist/getTagList?cmd=rcm_keyword_playlist&user=0&prod=kwplayer_pc_9.0.5.0&vipver=9.0.5.0&source=kwplayer_pc_9.0.5.0&loginUid=0&loginSid=0&appUid=76039576").expect("static");
    parse_tags(&request(Provider::Kuwo, u, None).await?)
}
pub async fn list(provider: Provider, hot: bool, tag: &str) -> Result<Vec<Entry>, CatalogError> {
    if !tag.is_empty() && (!numeric(tag) || provider != Provider::Kuwo) {
        return Err(CatalogError::InvalidQuery);
    }
    let (url,body)=match provider {
        Provider::Kuwo=>{let mut u=Url::parse(if tag.is_empty(){"https://wapi.kuwo.cn/api/pc/classify/playlist/getRcmPlayList"}else{"https://wapi.kuwo.cn/api/pc/classify/playlist/getTagPlayList"}).expect("static");
            u.query_pairs_mut().append_pair("loginUid","0").append_pair("loginSid","0").append_pair("appUid","76039576").append_pair("pn","1").append_pair("rn","36");
            if tag.is_empty(){u.query_pairs_mut().append_pair("order",if hot{"hot"}else{"new"});}else{u.query_pairs_mut().append_pair("id",tag);}
            (u,None)},
        Provider::Netease=>{let mut u=Url::parse("https://music.163.com/api/playlist/list?limit=36&offset=0").expect("static");u.query_pairs_mut().append_pair("order",if hot{"hot"}else{"new"}).append_pair("cat","全部");(u,None)},
        Provider::Kugou=>(Url::parse("https://m.kugou.com/plist/index?json=true").expect("static"),None),
        Provider::Qq=>(Url::parse("https://u.y.qq.com/cgi-bin/musicu.fcg").expect("static"),Some(json!({"comm":{"ct":"11","cv":"14090508","v":"14090508","tmeAppID":"qqmusic","QIMEI36":"0"},"req":{"module":"playlist.PlayListPlazaServer","method":"get_playlist_by_tag","param":{"id":10000000,"cur_page":1,"sin":0,"size":36,"order":if hot{5}else{2}}}}))),
        Provider::Migu=>(Url::parse("https://app.c.nf.migu.cn/pc/bmw/page-data/playlist-square-recommend/v1.0?templateVersion=2&pageNo=1").expect("static"),None)
    };
    parse(provider, &request(provider, url, body).await?)
}
// Do not follow a pasted URL, redirect, fragment outside the known shapes,
// credential, nonstandard port or origin. Numeric IDs are accepted directly.
pub fn share_id(provider: Provider, value: &str) -> Option<String> {
    let text = value.trim();
    if text.len() > 2048 {
        return None;
    }
    if numeric(text) {
        return Some(text.into());
    }
    let u = Url::parse(text).ok()?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.port_or_known_default() != Some(443)
    {
        return None;
    }
    let host = u.host_str()?;
    let valid = match provider {
        Provider::Kuwo => matches!(host, "www.kuwo.cn" | "kuwo.cn" | "m.kuwo.cn"),
        Provider::Kugou => matches!(host, "www.kugou.com" | "m.kugou.com"),
        Provider::Qq => matches!(host, "y.qq.com" | "music.qq.com"),
        Provider::Netease => matches!(host, "music.163.com"),
        Provider::Migu => matches!(host, "music.migu.cn" | "www.migu.cn"),
    };
    if !valid {
        return None;
    }
    let mut values = Vec::new();
    let mut check = |path: &str, query: Option<&str>| {
        let pieces: Vec<_> = path.split('/').filter(|s| !s.is_empty()).collect();
        if pieces.len() >= 2
            && matches!(
                pieces[pieces.len() - 2],
                "playlist" | "playlist_detail" | "single" | "list"
            )
            && numeric(pieces[pieces.len() - 1])
        {
            values.push(pieces[pieces.len() - 1].to_owned())
        }
        if pieces
            .last()
            .is_some_and(|p| matches!(*p, "playlist" | "playlist_detail" | "single" | "list"))
        {
            for (k, v) in url::form_urlencoded::parse(query.unwrap_or("").as_bytes()) {
                if matches!(k.as_ref(), "id" | "disstid" | "pid") && numeric(&v) {
                    values.push(v.into_owned())
                }
            }
        }
    };
    check(u.path(), u.query());
    if provider == Provider::Netease {
        if let Some(fragment) = u.fragment() {
            let (path, query) = fragment.split_once('?').unwrap_or((fragment, ""));
            check(path, Some(query));
        }
    }
    values.sort();
    values.dedup();
    if values.len() == 1 {
        values.pop()
    } else {
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_migu_directory_connects_scoped_artwork_and_detail(){
        let v=json!({"data":{"contents":[{"resType":"2021","resId":"123","txt":"Synthetic","img":"/data/oss/resource/cover.png"}]}});
        let row=parse(Provider::Migu,&v).unwrap().pop().unwrap();
        assert_eq!(row.artwork.as_deref(),Some("https://d.musicapp.migu.cn/data/oss/resource/cover.png"));
        assert_eq!(row.detail().unwrap().provider,CatalogProvider::Migu);
    }
    #[test]
    fn strict_share_identity() {
        assert_eq!(Provider::Qq.detail_provider(), Some(CatalogProvider::Tencent));
        assert_eq!(share_id(Provider::Qq, "https://y.qq.com/n/ryqq/playlist/42").as_deref(), Some("42"));
        assert!(share_id(Provider::Qq, "https://y.qq.com.evil.invalid/playlist/42").is_none());
        assert_eq!(
            share_id(Provider::Netease, "https://music.163.com/#/playlist?id=123").as_deref(),
            Some("123")
        );
        for v in [
            "https://music.163.com.evil/playlist?id=123",
            "http://music.163.com/playlist?id=123",
            "https://music.163.com@evil/playlist?id=123",
            "https://music.163.com:444/playlist?id=123",
            "https://music.163.com/playlist?id=123&id=124",
            "https://music.163.com/song?id=123",
        ] {
            assert!(share_id(Provider::Netease, v).is_none(), "{v}")
        }
        assert!(share_id(Provider::Kuwo, "https://music.163.com/#/playlist?id=123").is_none());
        assert_eq!(share_id(Provider::Kuwo, "42").as_deref(), Some("42"));
    }
    #[test]
    fn directory_identity_and_no_media() {
        let v = json!({"code":200,"data":{"data":[{"digest":8,"id":"1","name":"a","img":"https://evil/u.jpg","stream":"https://evil/audio"},{"digest":8,"id":"1","name":"b"},{"digest":9,"id":"2","name":"wrong"},{"digest":8,"id":"x","name":"invalid"}]}});
        let x = parse(Provider::Kuwo, &v).unwrap();
        assert_eq!(x.len(), 1);
        assert!(x[0].artwork.is_none());
        assert_eq!(x[0].id, "1");
    }
    #[tokio::test]
    #[ignore = "actual public catalog metadata request; no media"]
    async fn live_playlist_catalog() {
        for p in [
            Provider::Kuwo,
            Provider::Kugou,
            Provider::Qq,
            Provider::Netease,
            Provider::Migu,
        ] {
            let x = list(p, true, "").await;
            println!(
                "{p:?} {:?}",
                x.as_ref()
                    .map(|r| (r.len(), r.first().map(|a| a.id.clone())))
            );
        }
        let x = tags().await;
        println!(
            "tags {:?}",
            x.as_ref()
                .map(|g| (g.len(), g.iter().map(|a| a.tags.len()).sum::<usize>()))
        );
        for p in [Provider::Kuwo, Provider::Netease] {
            let rows = list(p, true, "").await.expect("live list");
            let item = rows[0].detail().expect("supported detail");
            let detail = catalog::collection_detail(&item)
                .await
                .expect("live detail");
            assert_eq!(detail.collection.id, item.id);
            assert!(!detail.tracks.is_empty());
            println!(
                "{p:?} detail tracks={} total={:?}",
                detail.tracks.len(),
                detail.total
            );
        }
        let groups = x.expect("Kuwo category list");
        let tag = &groups[0].tags[0].id;
        let filtered = list(Provider::Kuwo, true, tag)
            .await
            .expect("category directory");
        println!("Kuwo filtered {} rows", filtered.len());
        assert!(!filtered.is_empty());
    }
}
