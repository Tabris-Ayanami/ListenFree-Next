//! Shared exact local duplicate identity. Contains no SQLite, UI, decoder or
//! deleting functionality; the library writer and read-only playback core
//! use one signature and guarded stable-ID/path representation.
use std::{fs::{self,File,OpenOptions},io,path::Path,time::UNIX_EPOCH};
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct LocalRedirect {
    pub source_id:i64,pub source_path:String,pub source_canonical:String,
    pub keeper_id:i64,pub keeper_path:String,pub keeper_canonical:String,
    pub keeper_album_id:Option<i64>,pub raw_match:bool,
}
pub type RedirectRow=(i64,String,String,i64,String,String,Option<i64>,String,String);
pub const REDIRECT_QUERY:&str=
    "SELECT d.source_id,d.source_path,d.source_canonical,d.keeper_id,d.keeper_path,d.keeper_canonical,t.album_id,d.source_signature,d.keeper_signature
     FROM duplicate_redirect d JOIN track t ON t.id=d.keeper_id AND t.location=d.keeper_path ORDER BY d.source_id";
#[derive(Clone,Default)]
pub struct RedirectFilter{
    pub ids:std::collections::HashSet<i64>,
    pub paths:std::collections::HashSet<String>,
}
impl RedirectFilter{
    pub fn from_ids(ids:Vec<i64>)->Self{Self{ids:ids.into_iter().collect(),paths:Default::default()}}
    pub fn is_empty(&self)->bool{self.ids.is_empty()&&self.paths.is_empty()}
    pub fn matches(&self,row:&RedirectRow)->bool{self.ids.contains(&row.0)||self.paths.contains(&row.1)||self.paths.contains(&row.2)}
}
fn exact_canonical(path:&Path,expected:&str)->bool{
    path.canonicalize().ok().is_some_and(|p|p.as_os_str()==std::ffi::OsStr::new(expected))
}
impl LocalRedirect{
    /// Unidentified raw filenames are eligible only while the original bytes
    /// remain proven (or a previously merged name is absent) and the keeper
    /// signature matches. Stable retired IDs do not depend on raw matching.
    pub fn from_row((source_id,source_path,source_canonical,keeper_id,keeper_path,keeper_canonical,keeper_album_id,source_signature,keeper_signature):RedirectRow)->Option<Self>{
        let keeper=Path::new(&keeper_path);
        if !exact_canonical(keeper,&keeper_canonical){return None;}
        let current_keeper=open_regular(keeper).and_then(|f|file_signature(&f)).ok()?;
        let keeper_match=current_keeper==keeper_signature;
        let source=Path::new(&source_path);
        let source_match=match source.canonicalize(){
            Err(e) if e.kind()==io::ErrorKind::NotFound=>true,
            Ok(path) if path.as_os_str()==std::ffi::OsStr::new(&source_canonical)=>open_regular(source).and_then(|f|file_signature(&f)).ok().as_deref()==Some(source_signature.as_str()),
            _=>false,
        };
        Some(Self{source_id,source_path,source_canonical,keeper_id,keeper_path,keeper_canonical,keeper_album_id,raw_match:keeper_match&&source_match})
    }
}
fn ordinary(m:&fs::Metadata)->bool{
    if !m.is_file()||m.file_type().is_symlink(){return false;}
    #[cfg(windows)]{use std::os::windows::fs::MetadataExt;if m.file_attributes()&0x400!=0{return false;}}
    true
}
pub fn open_regular(path:&Path)->io::Result<File>{
    let before=fs::symlink_metadata(path)?;
    if !ordinary(&before){return Err(io::Error::other("not a regular local file"));}
    let mut options=OpenOptions::new();options.read(true);
    #[cfg(windows)]{use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT, deny write/delete sharing while proof
        // handles are held. Existing read decoders may remain open.
        options.custom_flags(0x00200000).share_mode(1);
    }
    #[cfg(target_os="linux")]{use std::os::unix::fs::OpenOptionsExt;options.custom_flags(0x20000);}
    #[cfg(target_os="macos")]{use std::os::unix::fs::OpenOptionsExt;options.custom_flags(0x100);}
    let f=options.open(path)?;let meta=f.metadata()?;
    if !ordinary(&meta)||meta.len()!=before.len(){return Err(io::Error::other("file changed"));}
    #[cfg(unix)]{use std::os::unix::fs::MetadataExt;if before.dev()!=meta.dev()||before.ino()!=meta.ino(){return Err(io::Error::other("file replaced"));}}
    Ok(f)
}
/// Stable, lossless storage of the exact report signature on each platform.
pub fn signature_string(size:u64,modified:std::time::SystemTime,identity:(u64,u64))->String{
    let time=match modified.duration_since(UNIX_EPOCH){Ok(d)=>format!("+{}",d.as_nanos()),Err(e)=>format!("-{}",e.duration().as_nanos())};
    format!("{}:{}:{:016x}:{:016x}",size,time,identity.0,identity.1)
}
pub fn file_signature(f:&File)->io::Result<String>{
    let m=f.metadata()?;if !ordinary(&m){return Err(io::Error::other("unsafe file"));}
    #[cfg(windows)] let identity={
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::{Foundation::HANDLE,Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION,GetFileInformationByHandle}};
        let mut info=BY_HANDLE_FILE_INFORMATION::default();
        unsafe{GetFileInformationByHandle(HANDLE(f.as_raw_handle()),&mut info)}.map_err(|_|io::Error::other("file identity unavailable"))?;
        (info.dwVolumeSerialNumber as u64,(info.nFileIndexHigh as u64)<<32|info.nFileIndexLow as u64)
    };
    #[cfg(unix)] let identity={use std::os::unix::fs::MetadataExt;(m.dev(),m.ino())};
    #[cfg(not(any(windows,unix)))] let identity=(0,0);
    Ok(signature_string(m.len(),m.modified()?,identity))
}
