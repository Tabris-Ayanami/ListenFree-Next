//! Provider-specific *public catalog* identity fields. No signed URLs, account
//! tokens, source grants or arbitrary JSON. Shared by metadata, playlists and
//! persisted independent-core queue identity, including builds without networking.
use serde::{Deserialize,Serialize};

pub fn qq_mid(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.bytes().all(|b| b.is_ascii_alphanumeric())
        && value.bytes().any(|b| b != b'0')
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QqFields {
    pub song_mid: String,
    pub song_id: u64,
    pub media_mid: String,
    // Original QQ catalog file.size fields, in bytes, never URLs.
    // Fixed order: 128k, 320k, FLAC, FLAC 24 bit.
    pub quality_sizes: [u64; 4],
}
impl QqFields {
    pub fn valid(&self) -> bool {
        qq_mid(&self.song_mid) && self.song_id > 0
            && self.song_id < (1u64 << 53)
            && qq_mid(&self.media_mid)
            && self.quality_sizes.iter().any(|v| *v > 0)
            && self.quality_sizes.iter().all(|v| *v <= 1 << 40)
    }

    pub fn qualities(&self) -> impl Iterator<Item = (&'static str, u64)> {
        ["128k", "320k", "flac", "flac24bit"]
            .into_iter()
            .zip(self.quality_sizes)
            .filter(|(_, size)| *size > 0)
    }
}

fn qq_photo_id(value: &str) -> bool {
    if qq_mid(value) {
        return true;
    }
    value.split_once('_').is_some_and(|(mid, suffix)| {
        qq_mid(mid)
            && !suffix.is_empty()
            && suffix.len() <= 6
            && suffix.bytes().all(|b| b.is_ascii_digit())
    })
}

pub fn qq_cover_path(path: &str) -> bool {
    let trimmed = path.strip_prefix('/').unwrap_or(path);
    let Some(rest) = trimmed.strip_prefix("music/photo_new/") else {
        return false;
    };
    const PREFIXES: [&str; 6] = [
        "T002R300x300M000",
        "T002R500x500M000",
        "T002R800x800M000",
        "T002R1200x1200M000",
        "T001R300x300M000",
        "T001R500x500M000",
    ];
    PREFIXES.iter().any(|prefix| {
        rest.strip_prefix(prefix)
            .and_then(|p| p.strip_suffix(".jpg"))
            .is_some_and(qq_photo_id)
    })
}

pub fn positive_numeric_id(id:&str)->bool{!id.is_empty()&&id.len()<=64&&id.bytes().all(|b|b.is_ascii_digit())&&id.bytes().any(|b|b!=b'0')}
pub fn kugou_hash(value:&str)->bool{value.len()==32&&value.bytes().all(|b|b.is_ascii_hexdigit())&&value.bytes().any(|b|b!=b'0')}
#[derive(Clone,Debug,PartialEq,Eq,Hash,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KugouFields{
    pub hash:String,
    pub audio_id:Option<String>,
    pub album_audio_id:Option<String>,
    pub high_hash:Option<String>,
    pub lossless_hash:Option<String>,
    pub hires_hash:Option<String>,
}
impl KugouFields{
    pub fn new(hash:String,audio_id:Option<String>,album_audio_id:Option<String>,high_hash:Option<String>,lossless_hash:Option<String>,hires_hash:Option<String>)->Option<Self>{
        if !kugou_hash(&hash){return None;}
        Some(Self{hash:hash.to_ascii_lowercase(),audio_id:audio_id.filter(|x|positive_numeric_id(x)),album_audio_id:album_audio_id.filter(|x|positive_numeric_id(x)),high_hash:high_hash.filter(|x|kugou_hash(x)).map(|x|x.to_ascii_lowercase()),lossless_hash:lossless_hash.filter(|x|kugou_hash(x)).map(|x|x.to_ascii_lowercase()),hires_hash:hires_hash.filter(|x|kugou_hash(x)).map(|x|x.to_ascii_lowercase())})
    }
    pub fn catalog_id(&self)->&str{self.audio_id.as_deref().unwrap_or(&self.hash)}
    pub fn valid(&self)->bool{kugou_hash(&self.hash)&&self.audio_id.as_deref().is_none_or(positive_numeric_id)&&self.album_audio_id.as_deref().is_none_or(positive_numeric_id)&&[&self.high_hash,&self.lossless_hash,&self.hires_hash].into_iter().all(|h|h.as_deref().is_none_or(kugou_hash))}
    pub fn qualities(&self)->Vec<(&'static str,&str)>{let mut out=vec![("128k",self.hash.as_str())];for(q,h)in [("320k",&self.high_hash),("flac",&self.lossless_hash),("flac24bit",&self.hires_hash)]{if let Some(hash)=h{out.push((q,hash.as_str()));}}out}
    pub fn has_quality(&self,quality:&str)->bool{self.qualities().iter().any(|(q,_)|*q==quality)}
}
#[derive(Clone,Debug,PartialEq,Eq,Hash,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub enum CatalogSourceFields{Kugou(KugouFields),Migu(MiguFields),Qq(QqFields)}
impl CatalogSourceFields{
    pub fn valid_for(&self,provider:&str,id:&str)->bool{match self{Self::Qq(info)=>provider=="tx"&&info.valid()&&info.song_mid==id,Self::Kugou(info)=>provider=="kg"&&info.valid()&&info.catalog_id()==id,Self::Migu(info)=>provider=="mg"&&info.valid()&&info.song_id==id}}
}
#[derive(Clone,Debug,PartialEq,Eq,Hash,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MiguFields { pub song_id:String, pub copyright_id:String }
impl MiguFields {
    pub fn new(song_id:String,copyright_id:String)->Option<Self>{let v=Self{song_id,copyright_id};v.valid().then_some(v)}
    pub fn valid(&self)->bool {positive_numeric_id(&self.song_id)&&(6..=32).contains(&self.copyright_id.len())&&self.copyright_id.bytes().all(|b|b.is_ascii_alphanumeric())}
}
pub fn migu_cover_path(path:&str)->bool{
    let path=path.strip_prefix('/').unwrap_or(path);
    let valid_file = |file: &str| {
        !file.is_empty()
            && file.split('/').all(|p| !p.is_empty() && p != "." && p != "..")
            && file
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/_-.=".contains(&b))
            && file
                .rsplit_once('.')
                .is_some_and(|(_, e)| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp"))
    };
    if let Some(rest) = path.strip_prefix("data/oss/") {
        let Some((kind, file)) = rest.split_once('/') else {
            return false;
        };
        let allowed = kind == "resource"
            || kind
                .strip_prefix("service")
                .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()));
        return allowed && valid_file(file);
    }
    if let Some(file) = path.strip_prefix("prod/file-service/file-down/") {
        return valid_file(file);
    }
    false
}
/// Exact provider-owned public cover shape observed in Kugou metadata; callers
/// separately require HTTPS, no userinfo/query/fragment and public DNS pinning.
pub fn kugou_cover_path(host:&str,path:&str)->bool{
    let path=path.strip_prefix('/').unwrap_or(path);
    if path.starts_with('/') || !matches!(host,"imge.kugou.com"|"imgessl.kugou.com"|"c1.kgimg.com") {return false;}
    let parts: Vec<&str> = path.split('/').collect();
    let valid_size = |s: &str| {
        matches!(
            s,
            "100" | "120" | "150" | "200" | "240" | "256" | "300" | "400" | "480" | "720" | "1024" | "1280"
        )
    };
    let valid_date = |d: &str| d.len() == 8 && d.bytes().all(|b| b.is_ascii_digit());
    let (date, name) = match parts.as_slice() {
        ["stdmusic", date, name] => (*date, *name),
        ["stdmusic", size, date, name] if valid_size(size) => (*date, *name),
        ["custom", size, date, name] if host == "c1.kgimg.com" && valid_size(size) => (*date, *name),
        ["soft", "collection", size, date, name] if valid_size(size) => (*date, *name),
        _ => return false,
    };
    if !valid_date(date) {
        return false;
    }
    let Some((stem,ext))=name.rsplit_once('.')else{return false;};
    (6..=64).contains(&stem.len())
        && stem.bytes().all(|b|b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        && matches!(ext.to_ascii_lowercase().as_str(),"jpg"|"jpeg"|"png"|"webp")
}
#[cfg(test)]mod tests{use super::*;#[test]fn exact_hash_identity_and_quality_availability(){let h="0123456789abcdef0123456789abcdef";let f=KugouFields::new(h.into(),Some("42".into()),Some("81".into()),Some(h.to_uppercase()),Some("00000000000000000000000000000000".into()),None).unwrap();assert!(f.valid());assert_eq!(f.catalog_id(),"42");assert!(f.has_quality("128k")&&f.has_quality("320k")&&!f.has_quality("flac"));assert!(CatalogSourceFields::Kugou(f.clone()).valid_for("kg","42"));assert!(!CatalogSourceFields::Kugou(f).valid_for("wy","42"));}
#[test]fn cover_paths_are_not_arbitrary_cdn_urls(){let h="0123456789abcdef0123456789abcdef";assert!(kugou_cover_path("imge.kugou.com",&format!("/stdmusic/400/20260101/{h}.jpg")));assert!(kugou_cover_path("imge.kugou.com","/stdmusic/400/20190323/20190323005704870171.jpg"));assert!(kugou_cover_path("imge.kugou.com",&format!("/stdmusic/20260101/{h}.jpg")));assert!(kugou_cover_path("imgessl.kugou.com",&format!("/soft/collection/400/20260101/{h}.jpg")));assert!(kugou_cover_path("c1.kgimg.com",&format!("/custom/150/20260101/{h}.jpg")));assert!(!kugou_cover_path("imge.kugou.com","/download/song.mp3"));assert!(!kugou_cover_path("evil.kugou.com",&format!("/stdmusic/400/20260101/{h}.jpg")));assert!(qq_cover_path("/music/photo_new/T002R500x500M000002fRO0N4FftzY_1.jpg"));assert!(qq_cover_path("/music/photo_new/T001R300x300M0000025NhlN2yWrP4.jpg"));assert!(migu_cover_path("/prod/file-service/file-down/abc/def/cover.jpg"));}}
