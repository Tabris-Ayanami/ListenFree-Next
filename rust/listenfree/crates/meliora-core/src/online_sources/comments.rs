//! Original ListenFree read-only NetEase/Kuwo comment endpoints. Public text
//! metadata only: no music URLs, scripts, credential forwarding or arbitrary
//! avatar downloads. Local song matching occurs only after the user opens the
//! comments panel, and sends title + artist, never a local file path.
use super::{catalog_search::{self as catalog,CatalogCategory,CatalogError,CatalogItem,CatalogProvider},metadata_catalog::Seed};
use serde_json::Value;
use std::{collections::HashSet,time::Duration};
use unicode_normalization::UnicodeNormalization;
use url::Url;
const PAGE:usize=30;
const MAX_BODY:usize=2*1024*1024;
pub const MAX_COMMENTS:usize=1200;
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub enum Sort {#[default] Latest,Popular}
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct Reply {pub user:String,pub body:String,pub avatar:Option<String>}
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct Comment {pub id:String,pub user:String,pub body:String,pub avatar:Option<String>,pub likes:u64,pub timestamp_ms:Option<i64>,pub replies:Vec<Reply>}
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct Page {pub comments:Vec<Comment>,pub next_offset:usize,pub has_more:bool}
fn track_id(raw:&str)->bool{!raw.is_empty()&&raw.len()<=64&&raw.bytes().all(|b|b.is_ascii_digit())&&raw.bytes().any(|b|b!=b'0')}
fn endpoint(provider:CatalogProvider,id:&str,sort:Sort,offset:usize)->Result<Url,CatalogError>{
    if !track_id(id)||offset>=MAX_COMMENTS{return Err(CatalogError::InvalidQuery);}
    match provider{
        CatalogProvider::Netease=>{
            let action=if sort==Sort::Popular{"hotcomments"}else{"comments"};
            let mut u=Url::parse(&format!("https://music.163.com/api/v1/resource/{action}/R_SO_4_{id}")).map_err(|_|CatalogError::InvalidQuery)?;
            u.query_pairs_mut().append_pair("limit","30").append_pair("offset",&offset.to_string());Ok(u)
        },
        CatalogProvider::Kuwo=>{
            let mut u=Url::parse("https://ncomment.kuwo.cn/com.s").expect("fixed public endpoint");
            u.query_pairs_mut().append_pair("f","web").append_pair("type",if sort==Sort::Popular{"get_rec_comment"}else{"get_comment"})
                .append_pair("aapiver","1").append_pair("prod","kwplayer_ar_10.5.2.0").append_pair("digest","15")
                .append_pair("sid",id).append_pair("start",&offset.to_string()).append_pair("msgflag","1")
                .append_pair("count","30").append_pair("newver","3").append_pair("uid","0");Ok(u)
        },
        CatalogProvider::Bilibili|CatalogProvider::Kugou|CatalogProvider::Migu|CatalogProvider::Tencent=>Err(CatalogError::InvalidQuery),
    }
}
fn plain(v:&Value,max:usize,multiline:bool)->String{
    v.as_str().unwrap_or_default().chars().filter(|&c|!c.is_control()||(multiline&&matches!(c,'\n'|'\t'))).take(max).collect()
}
fn number(v:&Value)->Option<u64>{v.as_u64().or_else(||v.as_str()?.parse().ok())}
fn comment_id(v:&Value)->Option<String>{
    let id=v.as_str().map(str::to_owned).or_else(||v.as_u64().map(|x|x.to_string()))?;
    (!id.is_empty()&&id.len()<=128&&!id.chars().any(|c|c.is_control()||c.is_whitespace())).then_some(id)
}
fn timestamp(v:&Value,seconds:bool)->Option<i64>{
    let n=i64::try_from(number(v)?).ok()?;let ms=if seconds{n.checked_mul(1000)?}else{n};
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms).map(|_|ms)
}
fn parse_row(provider:CatalogProvider,v:&Value)->Option<Comment>{
    let (id,user,body,avatar,likes,time,replies)=match provider{
        CatalogProvider::Netease=>{
            let user=&v["user"];
            let replies=v["beReplied"].as_array().into_iter().flatten().take(8).filter_map(|x|{
                let body=plain(&x["content"],4096,true);if body.trim().is_empty(){return None;}
                let u=&x["user"];Some(Reply{user:plain(&u["nickname"],128,false),body,avatar:catalog::artwork(&u["avatarUrl"])})
            }).collect();
            (comment_id(&v["commentId"])?,plain(&user["nickname"],128,false),plain(&v["content"],4096,true),catalog::artwork(&user["avatarUrl"]),number(&v["likedCount"]).unwrap_or_default(),timestamp(&v["time"],false),replies)
        },
        CatalogProvider::Kuwo=>(comment_id(&v["id"])?,plain(&v["u_name"],128,false),plain(&v["msg"],4096,true),catalog::artwork(&v["u_pic"]),number(&v["like_num"]).unwrap_or_default(),timestamp(&v["time"],true),Vec::new()),
        CatalogProvider::Bilibili|CatalogProvider::Kugou|CatalogProvider::Migu|CatalogProvider::Tencent=>return None,
    };
    if body.trim().is_empty(){return None;}
    Some(Comment{id,user,body,avatar,likes,timestamp_ms:time,replies})
}
fn parse_page(provider:CatalogProvider,sort:Sort,offset:usize,raw:&[u8])->Result<Page,CatalogError>{
    if raw.len()>MAX_BODY{return Err(CatalogError::Limit);}
    let root=catalog::parse_json(provider,raw)?;
    if number(&root["code"])!=Some(200){return Err(CatalogError::Service);}
    let key=match (provider,sort){(CatalogProvider::Netease,Sort::Latest)=>"comments",(CatalogProvider::Netease,Sort::Popular)=>"hotComments",(CatalogProvider::Kuwo,Sort::Latest)=>"comments",(CatalogProvider::Kuwo,Sort::Popular)=>"hot_comments",_=>return Err(CatalogError::InvalidQuery)};
    let rows=root[key].as_array().ok_or(CatalogError::UnsupportedResponse)?;
    if rows.len()>PAGE*4{return Err(CatalogError::Limit);}
    let mut seen=HashSet::new();let comments:Vec<_>=rows.iter().filter_map(|x|parse_row(provider,x)).filter(|x|seen.insert(x.id.clone())).collect();
    if !rows.is_empty()&&comments.is_empty(){return Err(CatalogError::UnsupportedResponse);}
    let next_offset=offset.saturating_add(rows.len());
    let more=root.get("more").and_then(Value::as_bool).unwrap_or(rows.len()>=PAGE);
    Ok(Page{comments,next_offset,has_more:!rows.is_empty()&&more&&next_offset<MAX_COMMENTS})
}
pub async fn fetch(provider:CatalogProvider,id:&str,sort:Sort,offset:usize)->Result<Page,CatalogError>{
    let url=endpoint(provider,id,sort,offset)?;
    let request=catalog::client()?.get(url).header("User-Agent","ListenFree Next").timeout(Duration::from_secs(12));
    let request=if provider==CatalogProvider::Netease{request.header("Referer","https://music.163.com/")}else{request};
    let mut reply=request.send().await.map_err(|_|CatalogError::Network)?;
    if !reply.status().is_success(){return Err(CatalogError::Http);}
    if reply.content_length().is_some_and(|n|n>MAX_BODY as u64){return Err(CatalogError::Limit);}
    let mut bytes=Vec::new();while let Some(chunk)=reply.chunk().await.map_err(|_|CatalogError::Network)?{
        if chunk.len()>MAX_BODY.saturating_sub(bytes.len()){return Err(CatalogError::Limit);}bytes.extend_from_slice(&chunk);
    }
    parse_page(provider,sort,offset,&bytes)
}
fn normalize(s:&str)->String{s.nfkc().flat_map(char::to_lowercase).filter(|c|c.is_alphanumeric()).take(4096).collect()}
fn matches(seed:&Seed,item:&CatalogItem)->Option<u64>{
    if item.provider!=CatalogProvider::Netease||item.category!=CatalogCategory::Songs||!track_id(&item.id){return None;}
    let title=normalize(&seed.title);let artist=normalize(&seed.artist);let other_title=normalize(&item.title);let other_artist=normalize(&item.artist);
    if title.is_empty()||artist.is_empty()||other_artist.is_empty()||title!=other_title{return None;}
    let exact=artist==other_artist;
    if !exact && !(artist.chars().count()>=3&&other_artist.contains(&artist)) && !(other_artist.chars().count()>=3&&artist.contains(&other_artist)){return None;}
    let diff=match (seed.duration_ms,item.duration_ms){(Some(a),Some(b)) if a>0&&b>0=>a.abs_diff(b),_=>0};
    (diff<=15000).then_some(diff+if exact{0}else{100000})
}
fn select_match(seed:&Seed,rows:&[CatalogItem])->Option<String>{
    rows.iter().filter_map(|item|Some((matches(seed,item)?,&item.id))).min_by_key(|(score,_)|*score).map(|(_,id)|id.clone())
}
fn local_query(seed:&Seed)->Result<String,CatalogError>{
    let invalid=|s:&str|s.trim().is_empty()||s.chars().any(char::is_control)||s.starts_with('/')||s.starts_with('\\')||s.contains("://")||s.contains(":\\");
    if invalid(&seed.title)||invalid(&seed.artist){return Err(CatalogError::InvalidQuery);}
    let q=format!("{} {}",seed.title.trim(),seed.artist.trim());
    if q.chars().count()>200{return Err(CatalogError::InvalidQuery);}Ok(q)
}
pub async fn match_local(seed:&Seed)->Result<Option<String>,CatalogError>{
    let query=local_query(seed)?;
    let page=catalog::search(CatalogProvider::Netease,CatalogCategory::Songs,&query,1).await?;
    Ok(select_match(seed,&page.rows))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn fixed_provider_requests_and_strict_identity(){
        let u=endpoint(CatalogProvider::Netease,"42",Sort::Popular,30).unwrap();assert_eq!(u.host_str(),Some("music.163.com"));assert_eq!(u.path(),"/api/v1/resource/hotcomments/R_SO_4_42");assert!(u.query().unwrap().contains("offset=30"));
        let u=endpoint(CatalogProvider::Kuwo,"72",Sort::Latest,0).unwrap();assert_eq!(u.host_str(),Some("ncomment.kuwo.cn"));assert!(u.query().unwrap().contains("type=get_comment"));
        for id in ["","0","42?x=1","https://example.invalid","12/34"]{assert!(endpoint(CatalogProvider::Kuwo,id,Sort::Latest,0).is_err());}
        assert!(endpoint(CatalogProvider::Bilibili,"42",Sort::Latest,0).is_err());assert!(endpoint(CatalogProvider::Netease,"42",Sort::Latest,MAX_COMMENTS).is_err());
    }
    #[test]fn parses_actual_legacy_shapes_with_limits_and_plain_text(){
        let wy=br#"{"code":200,"more":true,"comments":[{"commentId":5,"content":"<b>fixture</b>\nline","likedCount":8,"time":1700000000000,"user":{"nickname":"Synthetic","avatarUrl":"https://evil.invalid/test.jpg"},"beReplied":[{"user":{"nickname":"Reply"},"content":"Synthetic reply"}]},{"commentId":5,"content":"Duplicate"}]}"#;
        let page=parse_page(CatalogProvider::Netease,Sort::Latest,30,wy).unwrap();assert_eq!(page.comments.len(),1);assert_eq!(page.next_offset,32);assert!(page.has_more);let c=&page.comments[0];assert_eq!(c.body,"<b>fixture</b>\nline");assert_eq!(c.likes,8);assert_eq!(c.timestamp_ms,Some(1700000000000));assert!(c.avatar.is_none());assert_eq!(c.replies[0].body,"Synthetic reply");
        let kw=br#"{"code":"200","hot_comments":[{"id":"7","u_name":"Fixture","msg":"text","like_num":"3","time":"1700000000"}]}"#;let c=parse_page(CatalogProvider::Kuwo,Sort::Popular,0,kw).unwrap();assert_eq!(c.comments[0].timestamp_ms,Some(1700000000000));assert!(!c.has_more);
        assert!(parse_page(CatalogProvider::Netease,Sort::Latest,0,br#"{"code":200,"opaque":"x"}"#).is_err());
        let empty=parse_page(CatalogProvider::Netease,Sort::Latest,0,br#"{"code":200,"comments":[],"more":true}"#).unwrap();assert!(!empty.has_more);
    }
    #[tokio::test]
    #[ignore = "public provider network availability; no audio or account usage"]
    async fn live_kuwo_public_comment_probe(){
        let songs=catalog::search(CatalogProvider::Kuwo,CatalogCategory::Songs,"Beethoven",1).await.unwrap();
        let song=songs.rows.first().expect("public catalog row");
        let page=fetch(CatalogProvider::Kuwo,&song.id,Sort::Latest,0).await.unwrap();
        eprintln!("Public Kuwo comment response accepted: {} rows, pagination={}",page.comments.len(),page.has_more);
    }
    #[test]fn local_match_uses_exact_title_artist_and_15_second_gate(){
        let seed=Seed{title:"Synthetic Ｔitle!".into(),artist:"Synthetic Artist".into(),duration_ms:Some(60000),..Default::default()};
        let item=|id:&str,title:&str,artist:&str,dur:u64|CatalogItem{source_fields:None,provider:CatalogProvider::Netease,category:CatalogCategory::Songs,id:id.into(),title:title.into(),artist:artist.into(),album:String::new(),album_id:None,duration_ms:Some(dur),count:None,artwork:None};
        let rows=vec![item("1","Synthetic Title","Other artist",60000),item("2","Synthetic Title","Synthetic Artist feat. guest",60000),item("3","Synthetic Title","Synthetic Artist",61000),item("4","Synthetic Title Live","Synthetic Artist",60000),item("5","Synthetic Title","Synthetic Artist",90000)];
        assert_eq!(select_match(&seed,&rows),Some("3".into()));assert!(select_match(&seed,&[rows[0].clone(),rows[3].clone(),rows[4].clone()]).is_none());
        assert!(local_query(&Seed{title:"C:\\Private\\file.flac".into(),..seed.clone()}).is_err());
    }
}
