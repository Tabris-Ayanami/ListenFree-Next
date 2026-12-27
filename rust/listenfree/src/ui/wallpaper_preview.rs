//! Decode previews only when a virtualized wallpaper card is actually visible.
//! One bounded still image, preserving aspect; no video decoding, remote URLs
//! or executing the Wallpaper Engine project. The host owns atlas retirement.
use std::{io::Read,path::Path,sync::Arc};
use gpui::RenderImage;
const MAX_BYTES:u64=64*1024*1024;
pub(super) fn decode(directory:&Path,preview:&Path)->anyhow::Result<Arc<RenderImage>>{
    let root=directory.canonicalize()?;let path=preview.canonicalize()?;
    anyhow::ensure!(path.starts_with(&root)&&path!=root,"wallpaper preview outside project");
    let suffix=path.extension().and_then(|s|s.to_str()).unwrap_or_default().to_ascii_lowercase();
    let expected=match suffix.as_str(){"jpg"|"jpeg"=>image::ImageFormat::Jpeg,"png"=>image::ImageFormat::Png,"webp"=>image::ImageFormat::WebP,"bmp"=>image::ImageFormat::Bmp,"gif"=>image::ImageFormat::Gif,_=>anyhow::bail!("unsupported preview format")};
    let file=meliora_core::duplicate_identity::open_regular(&path)?;
    let meta=file.metadata()?;anyhow::ensure!(meta.is_file()&&meta.len()<=MAX_BYTES,"wallpaper preview exceeds input limit");
    let mut bytes=Vec::with_capacity(meta.len()as usize);file.take(MAX_BYTES+1).read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len()as u64<=MAX_BYTES&&image::guess_format(&bytes)?==expected,"invalid wallpaper preview");
    let decoded=meliora_core::media::decode_image_limited(&bytes)?;
    let image=if decoded.width()>320||decoded.height()>180{decoded.resize(320,180,image::imageops::FilterType::Lanczos3).to_rgba8()}else{decoded.to_rgba8()};
    Ok(crate::ui::custom_background::into_render_image(image))
}

#[cfg(test)]mod tests{use super::*;#[test]fn real_preview_pixels_are_bounded_and_outside_project_is_refused(){use std::sync::atomic::{AtomicU64,Ordering};static ID:AtomicU64=AtomicU64::new(0);let root=std::env::temp_dir().join(format!("lf-preview-{}-{}",std::process::id(),ID.fetch_add(1,Ordering::Relaxed)));let project=root.join("project");std::fs::create_dir_all(&project).unwrap();let path=project.join("preview.png");image::RgbaImage::from_pixel(640,360,image::Rgba([200,70,20,255])).save(&path).unwrap();let preview=decode(&project,&path).unwrap();assert_eq!((preview.size(0).width.0,preview.size(0).height.0),(320,180));let b=preview.as_bytes(0).unwrap();assert_eq!(&b[..4],&[20,70,200,255]);let outside=root.join("outside.png");std::fs::copy(&path,&outside).unwrap();assert!(decode(&project,&outside).is_err());let _=std::fs::remove_dir_all(root);}}
