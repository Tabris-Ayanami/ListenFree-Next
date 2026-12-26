//! ListenFree metadata-only matching: fixed original WY/TX catalog endpoints,
//! no audio URLs, lyrics, accounts, scripts or media authorization.
use super::catalog_search::{self as catalog, CatalogError, CatalogCategory, CatalogProvider};
use serde_json::Value;
#[cfg(test)] use serde_json::json;
use std::collections::HashMap;
use unicode_normalization::UnicodeNormalization;
use url::Url;

const MAX_RESPONSE: usize=8*1024*1024;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Provider { NetEase, Qq }
impl Provider {pub const fn id(self)->&'static str {match self {Self::NetEase=>"wy",Self::Qq=>"tx"}}}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Song {
    pub provider:Provider, pub id:String, pub title:String, pub artist:String,
    pub album:String, pub duration_ms:Option<u64>, pub cover:Option<String>,
}
impl Song {pub fn key(&self)->String {format!("{}:{}",self.provider.id(),self.id)}}
#[derive(Clone,Debug,Default)]
pub struct Seed {pub title:String,pub artist:String,pub album:String,pub duration_ms:Option<u64>}

fn valid_query(q:&str)->bool {
    !q.trim().is_empty() && q.chars().count()<=200 && !q.chars().any(char::is_control)
        && !q.starts_with('/') && !q.starts_with('\\') && !(q.as_bytes().get(1)==Some(&b':') && q.as_bytes().get(2).is_some_and(|b|matches!(b,b'/'|b'\\')))
}
async fn request(url:Url,body:Option<Value>,referer:&'static str)->Result<Value,CatalogError>{
    let client=catalog::client()?;
    let mut req=if let Some(body)=body {client.post(url).header("Content-Type","application/json").body(body.to_string())} else {client.get(url)};
    req=req.header("User-Agent","ListenFree Next").header("Referer",referer);
    let mut res=req.send().await.map_err(|_|CatalogError::Network)?;
    if !res.status().is_success(){return Err(CatalogError::Http);}
    if res.content_length().is_some_and(|n|n>MAX_RESPONSE as u64){return Err(CatalogError::Limit);}
    let mut data=Vec::new();
    while let Some(chunk)=res.chunk().await.map_err(|_|CatalogError::Network)? {
        if chunk.len()>MAX_RESPONSE.saturating_sub(data.len()){return Err(CatalogError::Limit);}
        data.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&data).map_err(|_|CatalogError::UnsupportedResponse)
}
#[cfg(test)]
fn qq_response(value:&Value)->Result<Vec<Song>,CatalogError>{
    if value.get("code").and_then(Value::as_i64).is_some_and(|v|v!=0) ||
        value.pointer("/req/code").and_then(Value::as_i64).is_some_and(|v|v!=0) {return Err(CatalogError::Service);}
    let data=value.pointer("/req/data").ok_or(CatalogError::UnsupportedResponse)?;
    Ok(super::qq_catalog::parse_search(data,CatalogCategory::Songs)?.rows.into_iter()
        .map(|v|Song{provider:Provider::Qq,id:v.id,title:v.title,artist:v.artist,album:v.album,duration_ms:v.duration_ms,cover:v.artwork}).collect())
}
pub async fn search(provider:Provider,query:&str)->Result<Vec<Song>,CatalogError>{
    let query=query.trim();
    if !valid_query(query){return Err(CatalogError::InvalidQuery);}
    // Explicit integration-only diagnostic build. No fixture branch exists in
    // ordinary online_sources or the Windows build script.
    #[cfg(feature="listenfree_source_smoke")]
    if std::env::var("LISTENFREE_METADATA_SMOKE").as_deref()==Ok("1") && query=="LF diagnostic match" {
        return Ok(diagnostic_rows(provider));
    }
    let catalog_provider=match provider{Provider::NetEase=>CatalogProvider::Netease,Provider::Qq=>CatalogProvider::Tencent};
    Ok(catalog::search(catalog_provider,CatalogCategory::Songs,query,1).await?.rows.into_iter().map(|v|Song{
        provider,id:v.id,title:v.title,artist:v.artist,album:v.album,duration_ms:v.duration_ms,cover:v.artwork
    }).collect())
}
/// Only the exact candidate's published cover. The original NetEase metadata
/// search may omit artwork, so the fixed public song-detail endpoint is used,
/// with an explicit returned ID check (never a media URL).
pub async fn preview_cover(song:&Song)->Result<Option<bytes::Bytes>,CatalogError>{
    #[cfg(feature="listenfree_source_smoke")]
    if std::env::var("LISTENFREE_METADATA_SMOKE").as_deref()==Ok("1") && song.id.starts_with("LF-DIAGNOSTIC-") {
        let image=image::RgbImage::from_fn(144,144,|x,y| {
            if (x/24+y/24)%2==0 {image::Rgb([18,110,190])}else{image::Rgb([230,180,38])}
        });
        let mut out=std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image).write_to(&mut out,image::ImageFormat::Png).map_err(|_|CatalogError::UnsupportedResponse)?;
        return Ok(Some(out.into_inner().into()));
    }
    let cover=if let Some(url)=song.cover.as_ref(){Some(url.clone())}
    else if song.provider==Provider::NetEase && song.id.len()<=64 && song.id.bytes().all(|b|b.is_ascii_digit()) {
        let mut url=Url::parse("https://music.163.com/api/song/detail/").expect("static");
        url.query_pairs_mut().append_pair("ids",&format!("[{}]",song.id)).append_pair("id",&song.id);
        let data=request(url,None,"https://music.163.com/").await?;
        data.get("songs").and_then(Value::as_array).into_iter().flatten().find(|v|
            v.get("id").and_then(catalog::id).as_deref()==Some(&song.id)
        ).and_then(|v|v.pointer("/album/picUrl").or_else(||v.pointer("/al/picUrl"))).and_then(catalog::artwork)
    } else {None};
    match cover{Some(url)=>catalog::fetch_catalog_cover(&url).await,None=>Ok(None)}
}

#[cfg(feature="listenfree_source_smoke")]
fn diagnostic_rows(provider:Provider)->Vec<Song>{
    (1..=2).map(|n|Song{provider,id:format!("LF-DIAGNOSTIC-{n}"),
        title:format!("[DIAGNOSTIC] Matched title {n}"),artist:"Synthetic artist".into(),
        album:"Synthetic album".into(),duration_ms:Some(45000),cover:None}).collect()
}

fn normalize(s:&str)->String{
    let mut out=String::new();
    let mut space=false;
    for c in s.nfkc().flat_map(char::to_lowercase).take(4096) {
        if matches!(c,'\''|'\u{2019}'|'\x60'){continue;}
        if c.is_alphanumeric(){if space&&!out.is_empty(){out.push(' ');}out.push(c);space=false;}
        else {space=true;}
    }
    out
}
fn similarity(a:&str,b:&str)->f64{
    let (a,b)=(normalize(a),normalize(b));if a==b{return 1.0;}
    let chars=|s:&str|s.chars().filter(|c|*c!=' ').collect::<Vec<_>>();
    let (a,b)=(chars(&a),chars(&b));if a.is_empty()||b.is_empty(){return 0.0;}
    let mut counts=HashMap::new();for pair in a.windows(2){*counts.entry((pair[0],pair[1])).or_insert(0usize)+=1;}
    let mut matches=0;for pair in b.windows(2){if let Some(n)=counts.get_mut(&(pair[0],pair[1]))&&*n>0{*n-=1;matches+=1;}}
    2.0*matches as f64/((a.len().saturating_sub(1)).max(1)+(b.len().saturating_sub(1)).max(1)) as f64
}
fn strip_versions(s:&str)->(String,Vec<String>){
    let normalized=normalize(s).replace("radio edit","radioedit");
    let mut base=Vec::new();let mut versions=Vec::new();
    for word in normalized.split_whitespace(){
        if matches!(word,"live"|"remaster"|"remastered"|"instrumental"|"karaoke"|"acoustic"|"mono"|"stereo"|"radioedit"|"extended"|"mix"|"version"|"ver"|"伴奏"|"纯音乐"|"现场"|"重制"){versions.push(word.to_owned());}
        else{base.push(word);}
    }versions.sort();(base.join(" "),versions)
}
/// Read-only original lyric_matching.h:94–136; weighted title, artist,
/// duration and album relevance. The interval is not an audio fingerprint.
pub fn score(seed:&Seed,song:&Song)->u8{
    let (a,av)=strip_versions(&seed.title);let (b,bv)=strip_versions(&song.title);
    let title=similarity(&seed.title,&song.title).max((similarity(&a,&b)-if av==bv{0.0}else{0.18}).max(0.0));
    let optional=|a:&str,b:&str|if a.is_empty()||b.is_empty(){0.55}else{similarity(a,b)};
    let duration=match (seed.duration_ms,song.duration_ms){
        (Some(a),Some(b))if a>0&&b>0=>{let d=a.abs_diff(b) as f64/1000.0; if d<=2.0{1.0}else if d<=5.0{0.9}else if d<=10.0{0.7}else if d<=20.0{0.35}else{(1.0-d/(a.max(b)as f64/1000.0)*3.0).max(0.0)}},
        _=>0.55};
    (title*45.0+optional(&seed.artist,&song.artist)*25.0+duration*22.0+optional(&seed.album,&song.album)*8.0).round().clamp(0.0,100.0)as u8
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn strict_qq_metadata(){
        let data=json!({"code":0,"req":{"code":0,"data":{"body":{"song":{"list":[
            {"mid":"Ab123","name":"Étude","singer":[{"name":"A"}],"album":{"name":"Book","mid":"AlbumX"},"interval":62},
            {"mid":"Ab123","name":"duplicate"},{"mid":"../bad","name":"bad"}
        ]}}}}});
        let rows=qq_response(&data).unwrap();assert_eq!(rows.len(),1);
        assert_eq!(rows[0].key(),"tx:Ab123");assert_eq!(rows[0].duration_ms,Some(62000));
        assert_eq!(rows[0].cover.as_deref(),Some("https://y.gtimg.cn/music/photo_new/T002R500x500M000AlbumX.jpg"));
        assert!(qq_response(&json!({"code":0,"req":{"data":"opaque"}})).is_err());
        assert!(!valid_query("C:\\private\\secret.flac"));
    }
    #[tokio::test]
    #[ignore = "real public metadata service; no music, lyrics or account requests"]
    async fn live_metadata_probe() {
        for provider in [Provider::NetEase,Provider::Qq] {
            match search(provider,"Beethoven").await {
                Ok(rows)=>println!("{}: {} public rows, {} published cover references",provider.id(),rows.len(),rows.iter().filter(|s|s.cover.is_some()).count()),
                Err(error)=>println!("{}: {error}",provider.id())
            }
        }
    }
    #[test]fn original_score_weights(){
        let seed=Seed{title:"Etude".into(),artist:"A".into(),album:"B".into(),duration_ms:Some(62000)};
        let mut song=Song{provider:Provider::Qq,id:"test".into(),title:"Etude".into(),artist:"A".into(),album:"B".into(),duration_ms:Some(62000),cover:None};
        assert_eq!(score(&seed,&song),100); song.title="Etude Live".into();assert!(score(&seed,&song)<100);
        song.title="Ｅｔｕｄｅ".into();assert_eq!(score(&seed,&song),100);
    }
}
