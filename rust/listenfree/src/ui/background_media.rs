//! Original SettingsController::resolveBackground: local media only. Wallpaper
//! Engine projects are data manifests, never scripts, web pages or executables.
use std::{fs::File,io::Read,path::{Component,Path,PathBuf}};

const PROJECT_LIMIT:u64=1024*1024;
#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) enum Media { Image(PathBuf),Video(PathBuf) }
fn regular_readable(path:&Path)->Result<(),String>{
    if !path.is_absolute(){return Err("请选择本地文件。".into());}
    let file=File::open(path).map_err(|_|"背景文件不存在或无法读取，请重新选择。")?;
    if !file.metadata().map_err(|_|"无法读取背景文件。")?.is_file(){return Err("背景文件不是普通文件。".into());}Ok(())
}
fn extension(path:&Path)->String{path.extension().and_then(|s|s.to_str()).unwrap_or_default().to_ascii_lowercase()}
fn valid_video(path:&Path)->bool{matches!(extension(path).as_str(),"mp4"|"m4v"|"mov"|"mkv"|"webm"|"avi"|"wmv")}
fn valid_image(path:&Path)->bool{matches!(extension(path).as_str(),"jpg"|"jpeg"|"png"|"webp"|"bmp")}
pub(crate) fn resolve_video(path:&Path)->Result<Media,String>{
    regular_readable(path)?;if !valid_video(path){return Err("此背景视频格式暂不支持，请选择常见视频文件。".into());}Ok(Media::Video(path.to_path_buf()))
}
pub(crate) fn resolve_wallpaper(project:&Path)->Result<Media,String>{
    regular_readable(project)?;
    let mut bytes=Vec::new();File::open(project).map_err(|_|"无法读取 Wallpaper 项目。")?.take(PROJECT_LIMIT+1).read_to_end(&mut bytes).map_err(|_|"无法读取 Wallpaper 项目。")?;
    if bytes.len()as u64>PROJECT_LIMIT{return Err("Wallpaper 项目配置超过 1 MiB。".into());}
    let json:serde_json::Value=serde_json::from_slice(&bytes).map_err(|_|"项目配置无效，请选择 Wallpaper Engine 的 project.json。")?;
    let kind=json.get("type").and_then(|v|v.as_str()).unwrap_or_default().to_ascii_lowercase();
    if !matches!(kind.as_str(),"video"|"image"){return Err("只支持本地视频和图片项目，暂不支持场景、网页或应用壁纸。".into());}
    let relative=json.get("file").and_then(|v|v.as_str()).ok_or("项目未提供有效的本地媒体路径。")?;
    if relative.is_empty()||relative.contains(['\0',':'])||relative.starts_with(['\\','/']) {return Err("项目未提供有效的本地媒体路径。".into());}
    let relative=relative.replace('\\',"/");let relative=Path::new(&relative);
    if relative.is_absolute()||relative.components().any(|c|matches!(c,Component::Prefix(_)|Component::RootDir|Component::ParentDir)){return Err("项目媒体路径超出项目目录。".into());}
    let directory=project.parent().ok_or("找不到项目目录。")?;
    let root=directory.canonicalize().map_err(|_|"找不到项目目录。")?;
    let candidate=directory.join(relative);
    let canonical=candidate.canonicalize().map_err(|_|"找不到项目内的媒体文件，请保留完整的壁纸目录。")?;
    if !canonical.starts_with(&root)||canonical==root{return Err("项目媒体路径超出项目目录。".into());}
    regular_readable(&candidate)?;
    if kind=="image"&&valid_image(&candidate){Ok(Media::Image(candidate))}else if kind=="video"&&valid_video(&candidate){Ok(Media::Video(candidate))}else{Err("此背景文件格式暂不支持，请选择常见图片或视频文件。".into())}
}

#[cfg(test)]mod tests{
    use super::*;use std::{fs,sync::atomic::{AtomicU64,Ordering}};
    struct Fixture(PathBuf);impl Fixture{fn new()->Self{static ID:AtomicU64=AtomicU64::new(0);let path=std::env::temp_dir().join(format!("lf-wallpaper-{}-{}",std::process::id(),ID.fetch_add(1,Ordering::Relaxed)));fs::create_dir_all(&path).unwrap();Self(path)}}impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    #[test]fn accepts_only_local_supported_project_media(){let dir=Fixture::new();let project=dir.0.join("project.json");let image=dir.0.join("picture.png");let video=dir.0.join("test.mp4");fs::write(&image,b"synthetic header").unwrap();fs::write(&video,b"synthetic header").unwrap();fs::write(&project,br#"{"type":"image","file":"picture.png"}"#).unwrap();assert_eq!(resolve_wallpaper(&project).unwrap(),Media::Image(image));fs::write(&project,br#"{"type":"VIDEO","file":"test.mp4"}"#).unwrap();assert_eq!(resolve_wallpaper(&project).unwrap(),Media::Video(video.clone()));assert_eq!(resolve_video(&video).unwrap(),Media::Video(video));}
    #[test]fn rejects_executable_network_escape_and_oversize(){let dir=Fixture::new();let project=dir.0.join("project.json");for json in [r#"{"type":"web","file":"index.html"}"#,r#"{"type":"video","file":"https://example.test/a.mp4"}"#,r#"{"type":"video","file":"../escape.mp4"}"#,r#"{"type":"image","file":"C:\\secret.png"}"#,r#"{"type":"video","file":"missing.mp4"}"#]{fs::write(&project,json).unwrap();assert!(resolve_wallpaper(&project).is_err(),"{json}");}fs::write(&project,vec![b' ';PROJECT_LIMIT as usize+1]).unwrap();assert!(resolve_wallpaper(&project).is_err());}
    #[cfg(unix)]#[test]fn rejects_symlink_leaving_project(){let dir=Fixture::new();let outside=Fixture::new();let project=dir.0.join("project.json");let media=outside.0.join("outside.mp4");fs::write(&media,b"synthetic").unwrap();std::os::unix::fs::symlink(media,dir.0.join("link.mp4")).unwrap();fs::write(&project,br#"{"type":"video","file":"link.mp4"}"#).unwrap();assert!(resolve_wallpaper(&project).is_err());}
}
