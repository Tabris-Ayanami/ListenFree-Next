//! ListenFree metadata-only matching: fixed original WY/TX catalog endpoints,
//! no audio URLs, lyrics, accounts, scripts or media authorization.
use super::catalog_search::{self as catalog, CatalogError, CatalogCategory, CatalogProvider};
use serde_json::{Value,json};
use std::collections::{HashMap,HashSet};
use unicode_normalization::UnicodeNormalization;
use url::Url;

const MAX_RESPONSE: usize=8*1024*1024;
const PAGE: usize=30;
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
fn valid_mid(s:&str)->bool {!s.is_empty() && s.len()<=64 && s.bytes().all(|b|b.is_ascii_alphanumeric())}
fn qq_cover(mid:&str)->Option<String> {
    valid_mid(mid).then(||format!("https://y.gtimg.cn/music/photo_new/T002R500x500M000{mid}.jpg"))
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
fn qq_response(value:&Value)->Result<Vec<Song>,CatalogError> {
    if value.get("code").and_then(Value::as_i64).is_some_and(|v|v!=0) ||
        value.pointer("/req/code").and_then(Value::as_i64).is_some_and(|v|v!=0) {return Err(CatalogError::Service);}
    let data=value.pointer("/req/data").and_then(Value::as_object).ok_or(CatalogError::UnsupportedResponse)?;
    let body=data.get("body");
    let rows=body.and_then(|v|v.pointer("/song/list")).and_then(Value::as_array)
        .or_else(||body.and_then(|v|v.get("item_song")).and_then(Value::as_array))
        .or_else(||data.get("item_song").and_then(Value::as_array))
        .or_else(||data.get("songlist").and_then(Value::as_array)).ok_or(CatalogError::UnsupportedResponse)?;
    let mut seen=HashSet::new();
    Ok(rows.iter().take(PAGE).filter_map(|row|{
        let row=row.get("songInfo").unwrap_or(row);
        let id=row.get("mid")?.as_str()?;
        if !valid_mid(id)||!seen.insert(id.to_owned()){return None;}
        let title=catalog::text(row.get("name").or_else(||row.get("title"))?);
        if title.is_empty(){return None;}
        let artist=row.get("singer").and_then(Value::as_array).into_iter().flatten().take(32)
            .filter_map(|v|v.get("name")).map(catalog::text).filter(|s|!s.is_empty()).collect::<Vec<_>>().join("、");
        let album=row.pointer("/album/name").map(catalog::text).unwrap_or_default();
        let cover=row.pointer("/album/mid").and_then(Value::as_str).and_then(qq_cover);
        let duration_ms=row.get("interval").and_then(Value::as_u64).and_then(|n|n.checked_mul(1000)).filter(|n|*n<=24*60*60*1000);
        Some(Song{provider:Provider::Qq,id:id.to_owned(),title,artist,album,cover,duration_ms})
    }).collect())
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
    match provider{
        Provider::NetEase=>Ok(catalog::search(CatalogProvider::Netease,CatalogCategory::Songs,query,1).await?.rows.into_iter().map(|v|Song{
            provider,id:v.id,title:v.title,artist:v.artist,album:v.album,duration_ms:v.duration_ms,cover:v.artwork
        }).collect()),
        Provider::Qq=>{
            let url=Url::parse("https://u.y.qq.com/cgi-bin/musicu.fcg").expect("static");
            let body=json!({"comm":{"ct":"11","cv":"14090508","v":"14090508","tmeAppID":"qqmusic","phonetype":"EBG-AN10","os_ver":"12","QIMEI36":"0"},
                "req":{"module":"music.search.SearchCgiService","method":"DoSearchForQQMusicMobile",
                "param":{"query":query,"search_type":0,"page_num":1,"num_per_page":PAGE,"highlight":0,"nqc_flag":0,"multi_zhida":0,"cat":2,"grp":1,"sin":0,"sem":0}}});
            qq_response(&request(url,Some(body),"https://y.qq.com/").await?)
        }
    }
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
    score_fields(seed,&song.title,&song.artist,&song.album,song.duration_ms)
}
pub fn score_fields(seed:&Seed, title:&str, artist:&str, album:&str, duration_ms:Option<u64>)->u8{
    let (a,av)=strip_versions(&seed.title);let (b,bv)=strip_versions(title);
    let title=similarity(&seed.title,title).max((similarity(&a,&b)-if av==bv{0.0}else{0.18}).max(0.0));
    let optional=|a:&str,b:&str|if a.is_empty()||b.is_empty(){0.55}else{similarity(a,b)};
    let duration=match (seed.duration_ms,duration_ms){
        (Some(a),Some(b))if a>0&&b>0=>{let d=a.abs_diff(b) as f64/1000.0; if d<=2.0{1.0}else if d<=5.0{0.9}else if d<=10.0{0.7}else if d<=20.0{0.35}else{(1.0-d/(a.max(b)as f64/1000.0)*3.0).max(0.0)}},
        _=>0.55};
    (title*45.0+optional(&seed.artist,artist)*25.0+duration*22.0+optional(&seed.album,album)*8.0).round().clamp(0.0,100.0)as u8
}
/// Original rankLyricCandidates thresholds, for known catalog fields.
pub fn lyric_candidate_score(seed:&Seed,query:&str,query_from_filename:bool,title:&str,artist:&str,album:&str,duration_ms:Option<u64>)->Option<u8>{
    let term=normalize(query);let wanted_title=normalize(&seed.title);let wanted_artist=normalize(&seed.artist);let found_artist=normalize(artist);
    let manual=query_from_filename || (term!=wanted_title&&term!=format!("{wanted_title} {wanted_artist}").trim()&&term!=format!("{wanted_artist} {wanted_title}").trim());
    let text=similarity(query,title).max(similarity(query,&format!("{title} {artist}"))).max(similarity(query,&format!("{artist} {title}")));
    if manual {return (text>=0.45).then_some((100.0*text).round()as u8);}
    let (a,av)=strip_versions(&seed.title);let (b,bv)=strip_versions(title);
    let title_sim=similarity(&seed.title,title).max((similarity(&a,&b)-if av==bv{0.0}else{0.18}).max(0.0));
    let score=score_fields(seed,title,artist,album,duration_ms);
    if title_sim<0.55||score<55{return None;}
    if !wanted_artist.is_empty()&&!found_artist.is_empty() {
        let a=format!(" {wanted_artist} ");let b=format!(" {found_artist} ");
        if !a.contains(&b)&&!b.contains(&a)&&similarity(&wanted_artist,&found_artist)<0.3{return None;}
    }
    if let (Some(a),Some(b))=(seed.duration_ms,duration_ms)&&a>0&&b>0&&a.abs_diff(b)>20_000.max(a/10){return None;}
    Some(score)
}

#[cfg(test)]
#[test]
fn original_lyric_rank_rejects_wrong_recording_and_accepts_manual_query(){
    let seed=Seed{title:"Synthetic Title".into(),artist:"Synthetic Artist".into(),album:"Test Album".into(),duration_ms:Some(90_000)};
    assert!(lyric_candidate_score(&seed,"Synthetic Title Synthetic Artist",false,"Synthetic Title","Synthetic Artist","Test Album",Some(91_000)).is_some());
    assert!(lyric_candidate_score(&seed,"Synthetic Title Synthetic Artist",false,"Synthetic Title","Unrelated","",Some(90_000)).is_none());
    assert!(lyric_candidate_score(&seed,"Synthetic Title Synthetic Artist",false,"Synthetic Title","Synthetic Artist","",Some(180_000)).is_none());
    assert!(lyric_candidate_score(&seed,"Other Query",false,"Other Query","","",None).is_some());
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
