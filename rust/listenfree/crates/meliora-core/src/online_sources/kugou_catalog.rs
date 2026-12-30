//! Original Kugou public catalog routes: search, suggestions, album and
//! playlist song metadata only. No media URLs, account/ticket bypass, or
//! external source execution. Exact provider-returned hashes are typed.
use super::catalog_search::{self as catalog,CatalogCategory,CatalogDetail,CatalogError,CatalogItem,CatalogPage,CatalogProvider,PAGE_SIZE};
use crate::catalog_fields::{CatalogSourceFields,KugouFields,positive_numeric_id};
use serde_json::Value;
use std::collections::HashSet;
use url::Url;
const USER_AGENT:&str="Mozilla/5.0 (Linux; Android 10) AppleWebKit/537.36 Chrome/120.0.0.0 Mobile Safari/537.36";
const MAX_RESPONSE:usize=8*1024*1024;
const COLLECTION_PAGE:u32=100;
const MAX_COLLECTION_PAGES:u32=50;
fn query(value:&str)->Result<&str,CatalogError>{let q=value.trim();if q.is_empty()||q.chars().count()>200||q.chars().any(char::is_control){Err(CatalogError::InvalidQuery)}else{Ok(q)}}
fn search_endpoint(category:CatalogCategory,text:&str,page:u32)->Result<Url,CatalogError>{let q=query(text)?;if !(1..=10000).contains(&page){return Err(CatalogError::InvalidQuery);}
    let path=match category{CatalogCategory::Songs=>"https://songsearch.kugou.com/song_search_v2",CatalogCategory::Albums=>"https://msearchretry.kugou.com/api/v3/search/album",CatalogCategory::Playlists=>"https://msearchretry.kugou.com/api/v3/search/special"};
    let mut url=Url::parse(path).expect("static catalog endpoint");url.query_pairs_mut().append_pair("keyword",q).append_pair("page",&page.to_string()).append_pair("pagesize",&PAGE_SIZE.to_string());
    if category==CatalogCategory::Songs{url.query_pairs_mut().append_pair("userid","0").append_pair("clientver","").append_pair("platform","WebFilter").append_pair("filter","2").append_pair("iscorrection","1").append_pair("privilege_filter","0").append_pair("area_code","1");}
    else{url.query_pairs_mut().append_pair("showtype","10").append_pair("filter","0").append_pair("version","7910").append_pair("sver","2");}Ok(url)
}
fn collection_endpoint(item:&CatalogItem,page:u32)->Result<Url,CatalogError>{if item.provider!=CatalogProvider::Kugou||!positive_numeric_id(&item.id)||!(1..=MAX_COLLECTION_PAGES).contains(&page){return Err(CatalogError::InvalidQuery);}
    let(path,key)=match item.category{CatalogCategory::Albums=>("https://mobiles.kugou.com/api/v3/album/song","albumid"),CatalogCategory::Playlists=>("https://mobiles.kugou.com/api/v3/special/song","specialid"),_=>return Err(CatalogError::InvalidQuery)};
    let mut u=Url::parse(path).expect("static catalog endpoint");u.query_pairs_mut().append_pair(key,&item.id).append_pair("page",&page.to_string()).append_pair("pagesize",&COLLECTION_PAGE.to_string()).append_pair("version","9108").append_pair("plat","0").append_pair("area_code","0").append_pair("with_res_tag","0");Ok(u)
}
async fn request(url:Url)->Result<Value,CatalogError>{
    let client=catalog::client()?;let mut response=client.get(url).header("User-Agent",USER_AGENT).header("Referer","https://www.kugou.com/").send().await.map_err(|_|CatalogError::Network)?;
    if !response.status().is_success(){return Err(CatalogError::Http);}if response.content_length().is_some_and(|n|n>MAX_RESPONSE as u64){return Err(CatalogError::Limit);}
    let mut bytes=Vec::new();while let Some(chunk)=response.chunk().await.map_err(|_|CatalogError::Network)?{if chunk.len()>MAX_RESPONSE.saturating_sub(bytes.len()){return Err(CatalogError::Limit);}bytes.extend_from_slice(&chunk);}
    catalog::parse_json(CatalogProvider::Kugou,&bytes)
}
fn validate(v:&Value)->Result<(),CatalogError>{if catalog::number(&v["status"])!=Some(1)||["error_code","errcode"].iter().any(|k|v.get(k).is_some_and(|n|catalog::number(n)!=Some(0))){return Err(CatalogError::Service);}Ok(())}
fn numeric(value:&Value)->Option<String>{let s=value.as_str().map(str::to_owned).or_else(||value.as_u64().map(|n|n.to_string()))?;positive_numeric_id(&s).then_some(s)}
fn first<'a>(v:&'a Value,keys:&[&str])->Option<&'a Value>{keys.iter().find_map(|key|v.get(*key).filter(|x|!x.is_null()&&x.as_str()!=Some("")))}
fn first_text(v:&Value,keys:&[&str])->String{first(v,keys).map(catalog::text).unwrap_or_default()}
fn first_id(v:&Value,keys:&[&str])->Option<String>{keys.iter().find_map(|k|numeric(&v[*k]))}
fn first_hash(v:&Value,keys:&[&str])->Option<String>{keys.iter().filter_map(|k|v[*k].as_str()).find(|h|crate::catalog_fields::kugou_hash(h)).map(str::to_owned)}
pub(super) fn cover_value(v:&Value)->Option<String>{v.as_str().and_then(|raw|catalog::artwork(&Value::String(raw.replace("{size}","400"))))}
fn cover(v:&Value)->Option<String>{[v.get("imgurl"),v.get("AlbumImage"),v.get("Image"),v.pointer("/trans_param/union_cover"),v.pointer("/trans_param/album_img"),v.get("sizable_cover")].into_iter().flatten().find_map(cover_value)}
fn song(v:&Value,parent:Option<&CatalogItem>)->Option<CatalogItem>{
    let audio_id=first_id(v,&["Audioid","audio_id"]);let hash=first_hash(v,&["FileHash","hash"]);
    let fields=hash.and_then(|h|KugouFields::new(h,audio_id.clone(),first_id(v,&["MixSongID","mixsongid","album_audio_id"]),first_hash(v,&["HQFileHash","320hash"]),first_hash(v,&["SQFileHash","sqhash"]),first_hash(v,&["ResFileHash","reshash"])));
    let id=fields.as_ref().map(|f|f.catalog_id().to_owned()).or(audio_id)?;
    let mut title=first_text(v,&["SongName","songname","OriSongName"]);
    let mut artist=v["Singers"].as_array().map(|rows|rows.iter().take(32).map(|r|catalog::text(&r["name"])).filter(|s|!s.is_empty()).collect::<Vec<_>>().join("、")).unwrap_or_default();
    if artist.is_empty(){artist=first_text(v,&["SingerName","singername"]);}
    if title.is_empty(){let filename=first_text(v,&["filename","FileName"]);if let Some((a,t))=filename.split_once(" - "){if artist.is_empty(){artist=a.to_owned();}title=t.to_owned();}else{title=filename;}}
    if title.is_empty(){return None;}
    let mut album=first_text(v,&["AlbumName","albumname","album_name"]);let mut album_id=first_id(v,&["AlbumID","album_id"]);
    if let Some(p)=parent.filter(|p|p.category==CatalogCategory::Albums){if album.is_empty(){album=p.title.clone();}if album_id.is_none(){album_id=Some(p.id.clone());}}
    Some(CatalogItem{provider:CatalogProvider::Kugou,category:CatalogCategory::Songs,id,title,artist,album,album_id,duration_ms:first(v,&["Duration","duration"]).and_then(catalog::number).and_then(|d|d.checked_mul(1000)),count:None,artwork:cover(v).or_else(||parent.filter(|p|p.category==CatalogCategory::Albums).and_then(|p|p.artwork.clone())),source_fields:fields.map(CatalogSourceFields::Kugou)})
}
fn collection_item(category:CatalogCategory,v:&Value)->Option<CatalogItem>{let album=category==CatalogCategory::Albums;
    let id=numeric(&v[if album{"albumid"}else{"specialid"}])?;let title=catalog::text(&v[if album{"albumname"}else{"specialname"}]);if title.is_empty(){return None;}
    Some(CatalogItem{provider:CatalogProvider::Kugou,category,id,title,artist:catalog::text(&v[if album{"singername"}else{"nickname"}]),album:String::new(),album_id:None,duration_ms:None,count:catalog::number(&v["songcount"]),artwork:cover(v),source_fields:None})
}
fn parse_search(category:CatalogCategory,v:&Value)->Result<CatalogPage,CatalogError>{validate(v)?;let data=&v["data"];let total=catalog::number(&data["total"]);let rows=data[if category==CatalogCategory::Songs{"lists"}else{"info"}].as_array().ok_or(CatalogError::UnsupportedResponse)?;if rows.len()>PAGE_SIZE as usize{return Err(CatalogError::Limit);}let mut seen=HashSet::new();let parsed:Vec<_>=rows.iter().filter_map(|r|if category==CatalogCategory::Songs{song(r,None)}else{collection_item(category,r)}).filter(|r|seen.insert(r.id.clone())).collect();let partial=parsed.len()!=rows.len();if parsed.is_empty()&&!rows.is_empty(){return Err(CatalogError::UnsupportedResponse);}Ok(CatalogPage{rows:parsed,total,page_count:None,partial})}
pub(super) async fn search(category:CatalogCategory,text:&str,page:u32)->Result<CatalogPage,CatalogError>{parse_search(category,&request(search_endpoint(category,text,page)?).await?)}
pub(super) async fn suggestions(text:&str)->Result<Vec<String>,CatalogError>{let q=query(text)?;let mut url=Url::parse("https://searchtip.kugou.com/getSearchTip").unwrap();url.query_pairs_mut().append_pair("MusicTipCount","8").append_pair("keyword",q);let v=request(url).await?;validate(&v)?;let mut seen=HashSet::new();let Some(groups)=v["data"].as_array()else{return Err(CatalogError::UnsupportedResponse);};let Some(first)=groups.first()else{return Ok(Vec::new());};let Some(rows)=first["RecordDatas"].as_array()else{return Err(CatalogError::UnsupportedResponse);};Ok(rows.iter().map(|r|catalog::text(&r["HintInfo"])).filter(|s|!s.is_empty()&&seen.insert(s.clone())).take(8).collect())}
pub(super) async fn detail(item:&CatalogItem)->Result<CatalogDetail,CatalogError>{
    let mut collection=item.clone();if matches!(collection.title.as_str(),"正在加载歌单"|"Loading playlist"|""){collection.title=format!("Kugou · {}",collection.id);}
    let mut tracks=Vec::new();let(mut total,mut seen)=(None,HashSet::new());
    for page in 1..=MAX_COLLECTION_PAGES{let result=request(collection_endpoint(item,page)?).await.and_then(|v|{validate(&v)?;let rows=v.pointer("/data/info").and_then(Value::as_array).ok_or(CatalogError::UnsupportedResponse)?;if rows.len()>COLLECTION_PAGE as usize{return Err(CatalogError::Limit);}let len=rows.len();let parsed:Vec<_>=rows.iter().filter_map(|r|song(r,Some(item))).collect();if parsed.is_empty()&&len>0{return Err(CatalogError::UnsupportedResponse);}Ok((parsed,len,catalog::number(&v["data"]["total"]))) });
        let(rows,len,count)=match result{Ok(v)=>v,Err(e)if page==1=>return Err(e),Err(_)=>break};if let Some(n)=count{total=Some(n);}let old=tracks.len();tracks.extend(rows.into_iter().filter(|r|seen.insert(r.id.clone())));
        if len==0||tracks.len()==old||total.is_some_and(|n|tracks.len()as u64>=n)||(total.is_none()&&len<COLLECTION_PAGE as usize){break;}
    }collection.count=total.or(item.count);Ok(CatalogDetail{collection,tracks,total:total.or(item.count),play_count:None})
}
#[cfg(test)]mod tests{use super::*;use serde_json::json;
#[test]fn parses_exact_kugou_hashes_and_collection_rows(){let hash="0123456789abcdef0123456789abcdef";let raw=json!({"status":1,"error_code":0,"data":{"total":1,"lists":[{"Audioid":42,"MixSongID":81,"FileHash":hash,"HQFileHash":hash.to_uppercase(),"SQFileHash":"00000000000000000000000000000000","SongName":"Fixture","Singers":[{"name":"Synthetic Artist"}],"AlbumID":92,"AlbumName":"Synthetic Album","Duration":120,"Image":format!("http://imge.kugou.com/stdmusic/{{size}}/20260101/{hash}.jpg")}]}});let page=parse_search(CatalogCategory::Songs,&raw).unwrap();let row=&page.rows[0];assert_eq!(row.id,"42");assert_eq!(row.duration_ms,Some(120000));assert_eq!(row.artist,"Synthetic Artist");assert_eq!(row.artwork.as_deref(),Some(format!("https://imge.kugou.com/stdmusic/400/20260101/{hash}.jpg").as_str()));let Some(CatalogSourceFields::Kugou(fields))=&row.source_fields else{panic!("missing typed fields")};assert!(fields.has_quality("320k")&&!fields.has_quality("flac"));assert_eq!(fields.album_audio_id.as_deref(),Some("81"));let detail=song(&json!({"audio_id":42,"hash":hash,"album_audio_id":81,"filename":"Synth - Title","duration":10}),None).unwrap();assert_eq!(detail.title,"Title");assert_eq!(detail.artist,"Synth");assert_eq!(detail.source_fields.as_ref().and_then(|v|match v{CatalogSourceFields::Kugou(info)=>info.album_audio_id.as_deref(),_=>None}),Some("81"));}
#[test]fn metadata_failures_not_fake_empty_and_routes_fixed(){assert!(parse_search(CatalogCategory::Songs,&json!({"status":0,"data":{"lists":[]}})).is_err());assert!(parse_search(CatalogCategory::Songs,&json!({"status":1,"data":{"foreign":"opaque"}})).is_err());let url=search_endpoint(CatalogCategory::Songs,"test&host=evil",1).unwrap();assert_eq!(url.host_str(),Some("songsearch.kugou.com"));assert_eq!(url.query_pairs().find(|(k,_)|k=="keyword").unwrap().1,"test&host=evil");assert!(search_endpoint(CatalogCategory::Songs,"",1).is_err());}
#[tokio::test]#[ignore="explicit public metadata service verification; no media fetching"]async fn live_kugou_public_catalog(){let songs=search(CatalogCategory::Songs,"Beethoven",1).await.unwrap();assert!(!songs.rows.is_empty());assert!(songs.rows.iter().any(|r|r.source_fields.is_some()));let albums=search(CatalogCategory::Albums,"Beethoven",1).await.unwrap();let playlists=search(CatalogCategory::Playlists,"Beethoven",1).await.unwrap();assert!(!albums.rows.is_empty()&&!playlists.rows.is_empty());let a=detail(&albums.rows[0]).await.unwrap();let p=detail(&playlists.rows[0]).await.unwrap();assert!(!a.tracks.is_empty()&&!p.tracks.is_empty());let hints=suggestions("Beethoven").await.unwrap();println!("Kugou metadata only: songs={} albums={} playlists={} album tracks={} playlist tracks={} hints={}",songs.rows.len(),albums.rows.len(),playlists.rows.len(),a.tracks.len(),p.tracks.len(),hints.len());}}
