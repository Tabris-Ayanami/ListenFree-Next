//! Original WallpaperLibrary: enumerate known Steam and explicitly selected
//! local directories only, one level of downloaded project.json manifests.
//! Never launch Wallpaper Engine or execute/download scene, web or app content.
use std::{collections::HashSet,fs::{self,File},io::Read,path::{Path,PathBuf},sync::atomic::{AtomicBool,Ordering}};
use serde_json::Value;
use super::background_media::{self,Media};
const PROJECT_MAX:u64=1024*1024;
const VDF_MAX:u64=4*1024*1024;
const SCAN_MAX:usize=10_000;
#[derive(Clone,Debug,PartialEq,Eq)]pub(super) struct Wallpaper{pub title:String,pub project:PathBuf,pub preview:Option<PathBuf>,pub directory:PathBuf}
#[derive(Default,Debug)]pub(super) struct Scan{pub roots:Vec<PathBuf>,pub items:Vec<Wallpaper>,pub skipped:usize,pub limited:bool}
fn read_small(path:&Path,limit:u64)->Option<Vec<u8>>{let file=File::open(path).ok()?;let m=file.metadata().ok()?;if !m.is_file()||m.len()>limit{return None;}let mut b=Vec::with_capacity(m.len()as usize);file.take(limit+1).read_to_end(&mut b).ok()?;((b.len()as u64)<=limit).then_some(b)}
fn key(path:&Path)->String{let raw=path.to_string_lossy();if cfg!(windows){raw.to_lowercase()}else{raw.into_owned()}}
fn stopped(cancelled:&AtomicBool)->bool{cancelled.load(Ordering::Acquire)}
/// Extract only quoted `path` and legacy numeric library mappings. No VDF
/// execution or general Steam metadata interpretation, same as Qt reference.
fn quoted_pair(line:&str)->Option<(String,String)>{
    fn token(chars:&mut std::iter::Peekable<std::str::Chars<'_>>)->Option<String>{
        while chars.peek().is_some_and(|c|c.is_whitespace()){chars.next();}
        if chars.next()?!='"'{return None;}let mut out=String::new();
        while let Some(ch)=chars.next(){match ch{'"'=>return Some(out),'\\'=>{let next=chars.next()?;match next{'\\'|'"'=>out.push(next),_=>{out.push('\\');out.push(next);}}},c if c.is_control()=>return None,c=>out.push(c)}}None
    }
    let mut it=line.chars().peekable();let k=token(&mut it)?;let v=token(&mut it)?;
    if it.any(|c|!c.is_whitespace()){return None;}
    (k=="path"||(!k.is_empty()&&k.bytes().all(|b|b.is_ascii_digit()))).then_some((k,v))
}
fn library_paths(bytes:&[u8])->Vec<PathBuf>{String::from_utf8_lossy(bytes).lines().filter_map(quoted_pair).map(|(_,v)|PathBuf::from(v)).filter(|p|p.is_absolute()).collect()}
fn candidates(root:&Path,out:&mut Vec<PathBuf>){out.push(root.join("steamapps/workshop/content/431960"));for name in ["myprojects","defaultprojects","backup"]{out.push(root.join("steamapps/common/wallpaper_engine/projects").join(name));}}
fn project_preview(directory:&Path,name:&str)->Option<PathBuf>{
    if name.is_empty()||name.contains(['\0',':'])||name.starts_with(['\\','/']){return None;}
    let name=name.replace('\\',"/");let path=directory.join(name);
    let canonical=path.canonicalize().ok()?;let root=directory.canonicalize().ok()?;
    if !canonical.starts_with(&root)||!canonical.is_file(){return None;}
    let suffix=path.extension()?.to_str()?.to_ascii_lowercase();matches!(suffix.as_str(),"jpg"|"jpeg"|"png"|"webp"|"bmp"|"gif").then_some(path)
}
fn inspect(project:&Path,root:&Path,projects:&mut HashSet<String>,result:&mut Scan){
    let Ok(canonical)=project.canonicalize()else{return;};
    if !canonical.starts_with(root)||!canonical.is_file()||!projects.insert(key(&canonical)){return;}
    let Some(json)=read_small(&canonical,PROJECT_MAX).and_then(|b|serde_json::from_slice::<Value>(&b).ok())else{result.skipped+=1;return;};
    if !json.get("type").and_then(Value::as_str).is_some_and(|s|s.eq_ignore_ascii_case("video")){result.skipped+=1;return;}
    if !matches!(background_media::resolve_wallpaper(&canonical),Ok(Media::Video(_))){result.skipped+=1;return;}
    let Some(directory)=canonical.parent().map(Path::to_path_buf)else{result.skipped+=1;return;};
    let mut title:String=json.get("title").and_then(Value::as_str).unwrap_or_default().trim().chars().filter(|c|!c.is_control()).take(512).collect();
    if title.is_empty(){title=directory.file_name().map(|s|s.to_string_lossy().into_owned()).unwrap_or_default();}
    let preview=json.get("preview").and_then(Value::as_str).and_then(|name|project_preview(&directory,name));
    result.items.push(Wallpaper{title,project:canonical,preview,directory});
}
pub(super) fn scan(steam:&[PathBuf],extra:Option<&Path>,cancelled:&AtomicBool)->Scan{
    let mut result=Scan::default();let mut libraries=steam.to_vec();let mut roots=Vec::new();
    for root in steam{if stopped(cancelled){return Scan::default();}for rel in ["steamapps/libraryfolders.vdf","config/libraryfolders.vdf"]{if let Some(bytes)=read_small(&root.join(rel),VDF_MAX){libraries.extend(library_paths(&bytes));}}}
    for root in &libraries{if root.is_absolute(){candidates(root,&mut roots);}}
    if let Some(extra)=extra.filter(|p|p.is_absolute()){
        roots.push(extra.to_path_buf());candidates(extra,&mut roots);
        for rel in ["workshop/content/431960","content/431960","431960","projects/myprojects","projects/defaultprojects","projects/backup","myprojects","defaultprojects","backup"]{roots.push(extra.join(rel));}
    }
    let(mut seen_roots,mut seen_projects)=(HashSet::new(),HashSet::new());let mut inspected=0;
    for root in roots{if stopped(cancelled){return Scan::default();}let Ok(root)=root.canonicalize()else{continue;};if !root.is_dir()||!seen_roots.insert(key(&root)){continue;}result.roots.push(root.clone());inspect(&root.join("project.json"),&root,&mut seen_projects,&mut result);
        let Ok(entries)=fs::read_dir(&root)else{continue;};for entry in entries.flatten(){if stopped(cancelled){return Scan::default();}let Ok(kind)=entry.file_type()else{continue;};if !kind.is_dir()||kind.is_symlink(){continue;}
            inspected+=1;if inspected>SCAN_MAX{result.limited=true;break;}
            let Ok(child)=entry.path().canonicalize()else{continue;};if child.parent()!=Some(root.as_path()){continue;}
            inspect(&child.join("project.json"),&root,&mut seen_projects,&mut result);
        }if result.limited{break;}
    }
    sort_titles(&mut result.items);result
}
#[cfg(windows)]fn sort_titles(items:&mut Vec<Wallpaper>){
    // QString::localeAwareCompare mirrors the user locale on the target OS.
    // Native NLS comparison avoids adding another ICU data copy to the player.
    #[link(name="kernel32")]
    unsafe extern "system"{fn CompareStringEx(locale:*const u16,flags:u32,a:*const u16,an:i32,b:*const u16,bn:i32,version:*const core::ffi::c_void,reserved:*const core::ffi::c_void,param:isize)->i32;}
    let mut keyed:Vec<_>=std::mem::take(items).into_iter().map(|row|(row.title.encode_utf16().collect::<Vec<_>>(),row)).collect();
    keyed.sort_by(|(ka,a),(kb,b)|{
        let result=unsafe{CompareStringEx(std::ptr::null(),0,ka.as_ptr(),ka.len()as i32,kb.as_ptr(),kb.len()as i32,std::ptr::null(),std::ptr::null(),0)};
        let order=match result{1=>std::cmp::Ordering::Less,2=>std::cmp::Ordering::Equal,3=>std::cmp::Ordering::Greater,_=>ka.cmp(kb)};
        order.then_with(||a.project.cmp(&b.project))
    });*items=keyed.into_iter().map(|(_,row)|row).collect();
}
#[cfg(not(windows))]fn sort_titles(items:&mut Vec<Wallpaper>){items.sort_by_cached_key(|x|(x.title.to_lowercase(),x.project.clone()));}
#[cfg(windows)]pub(super) fn steam_roots()->Vec<PathBuf>{
    use std::{ffi::OsString,os::windows::ffi::OsStringExt};
    use windows::{core::{w,PCWSTR},Win32::{Foundation::ERROR_SUCCESS,System::Registry::{HKEY,HKEY_CURRENT_USER,HKEY_LOCAL_MACHINE,RRF_NOEXPAND,RRF_RT_REG_SZ,RegGetValueW}}};
    fn read(root:HKEY,key:PCWSTR,name:PCWSTR)->Option<PathBuf>{let mut data=vec![0u16;32768];let mut bytes=(data.len()*2)as u32;
        let code=unsafe{RegGetValueW(root,key,name,RRF_RT_REG_SZ|RRF_NOEXPAND,None,Some(data.as_mut_ptr().cast()),Some(&mut bytes))};
        if code!=ERROR_SUCCESS||bytes<2||bytes%2!=0||bytes as usize>data.len()*2{return None;}data.truncate(bytes as usize/2);if data.last()==Some(&0){data.pop();}if data.is_empty()||data.contains(&0){return None;}let path=PathBuf::from(OsString::from_wide(&data));path.is_absolute().then_some(path)
    }
    let mut paths=Vec::new();for(root,key,name)in[(HKEY_CURRENT_USER,w!("Software\\Valve\\Steam"),w!("SteamPath")),(HKEY_LOCAL_MACHINE,w!("SOFTWARE\\Valve\\Steam"),w!("InstallPath")),(HKEY_LOCAL_MACHINE,w!("SOFTWARE\\WOW6432Node\\Valve\\Steam"),w!("InstallPath"))]{if let Some(path)=read(root,key,name){paths.push(path);}}
    if let Some(path)=std::env::var_os("ProgramFiles(x86)"){let path=PathBuf::from(path).join("Steam");if path.is_absolute(){paths.push(path);}}
    let mut seen=HashSet::new();paths.retain(|p|seen.insert(key(p)));paths
}
#[cfg(not(windows))]pub(super) fn steam_roots()->Vec<PathBuf>{Vec::new()}

#[cfg(test)]mod tests{
    use super::*;use std::sync::atomic::AtomicU64;
    struct Fixture(PathBuf);impl Fixture{fn new()->Self{static ID:AtomicU64=AtomicU64::new(0);let path=std::env::temp_dir().join(format!("lf-wallpaper-scan-{}-{}",std::process::id(),ID.fetch_add(1,Ordering::Relaxed)));fs::create_dir_all(&path).unwrap();Self(path)}}impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    fn project(root:&Path,id:&str,kind:&str,title:&str){let path=root.join(id);fs::create_dir_all(&path).unwrap();fs::write(path.join("clip.mp4"),b"synthetic").unwrap();fs::write(path.join("preview.png"),b"synthetic").unwrap();fs::write(path.join("project.json"),serde_json::to_vec(&serde_json::json!({"type":kind,"title":title,"file":"clip.mp4","preview":"preview.png"})).unwrap()).unwrap();}
    #[test]fn finds_multiple_steam_libraries_and_extra_without_double_count(){let f=Fixture::new();let steam=f.0.join("Steam");let other=f.0.join("Other");let a=steam.join("steamapps/workshop/content/431960");let b=other.join("steamapps/workshop/content/431960");project(&a,"1","video","Zulu");project(&b,"2","VIDEO","alpha");project(&b,"3","web","bad");fs::write(steam.join("steamapps/libraryfolders.vdf"),format!("\"libraryfolders\"\n{{\n\t\"1\"\n\t{{\n\t\t\"path\"\t\"{}\"\n\t}}\n}}",other.to_string_lossy().replace('\\',"\\\\"))).unwrap();let scan=scan(&[steam],Some(&b),&AtomicBool::new(false));assert_eq!(scan.items.iter().map(|x|x.title.as_str()).collect::<Vec<_>>(),["alpha","Zulu"]);assert_eq!(scan.skipped,1);assert_eq!(scan.roots.len(),2);assert!(scan.items.iter().all(|x|x.preview.is_some()));}
    #[test]fn preview_escape_and_cancel(){let f=Fixture::new();project(&f.0,"1","video","test");fs::write(f.0.join("outside.png"),b"synthetic").unwrap();let project=f.0.join("1/project.json");fs::write(project,br#"{"type":"video","file":"clip.mp4","preview":"../outside.png"}"#).unwrap();let s=scan(&[],Some(&f.0),&AtomicBool::new(false));assert_eq!(s.items.len(),1);assert!(s.items[0].preview.is_none());assert!(scan(&[],Some(&f.0),&AtomicBool::new(true)).items.is_empty());}
    #[test]fn vdf_only_accepts_path_fields(){assert_eq!(quoted_pair(r#"    "path"   "C:\\Steam\\Library"   "#),Some(("path".into(),r"C:\Steam\Library".into())));assert!(quoted_pair(r#""apps" "bad""#).is_none());assert!(quoted_pair(r#""path" "bad" garbage"#).is_none());}
}
