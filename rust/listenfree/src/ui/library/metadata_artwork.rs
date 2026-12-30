//! Bounded, explicitly previewed artwork. The editor can display a private
//! temporary image, but Save consumes the verified in-memory bytes, never a
//! path supplied by the UI/network. Retire the file when the last owner drops.
use anyhow::{Context,Result,ensure};
use std::{fs::{self,OpenOptions},io::{Cursor,Write},path::PathBuf,sync::Arc};
use lofty::picture::{Picture,PictureType};
const MAX_INPUT:usize=8*1024*1024;
const MAX_OUTPUT:usize=12*1024*1024;
pub(super) struct StagedArtwork { pub path:PathBuf, dir:PathBuf, bytes:Vec<u8>, pub width:u32, pub height:u32 }
impl Drop for StagedArtwork { fn drop(&mut self){let _=fs::remove_file(&self.path);let _=fs::remove_dir(&self.dir);} }
impl StagedArtwork {
    pub(super) fn stage(data:&[u8])->Result<Arc<Self>> {
        Self::stage_at(data,&meliora_core::paths::data_dir())
    }
    pub(super) fn stage_at(data:&[u8],root:&std::path::Path)->Result<Arc<Self>> {
        ensure!(!data.is_empty()&&data.len()<=MAX_INPUT,"封面大小无效");
        let reader=||image::ImageReader::new(Cursor::new(data)).with_guessed_format();
        let mut probe=reader()?;
        let format=probe.format().context("图片格式未知")?;
        ensure!(matches!(format,image::ImageFormat::Jpeg|image::ImageFormat::Png|image::ImageFormat::WebP),"封面格式不支持");
        let mut limit=image::Limits::default();
        limit.max_image_width=Some(8192);limit.max_image_height=Some(8192);limit.max_alloc=Some(256*1024*1024);
        probe.limits(limit.clone());
        let (w,h)=probe.into_dimensions()?;
        ensure!(w>0&&h>0&&(w as u64)*(h as u64)<=64_000_000,"封面尺寸无效");
        let mut reader=reader()?;reader.limits(limit);
        let decoded=reader.decode()?;
        let (bytes,ext,width,height)=if w<=1600&&h<=1600&&matches!(format,image::ImageFormat::Jpeg|image::ImageFormat::Png) {
            // Validated original JPEG/PNG bytes, avoid quality loss from re-encoding.
            (data.to_vec(),if format==image::ImageFormat::Jpeg{"jpg"}else{"png"},w,h)
        } else {
            // Maximum side 1600; keep PNG only when non-opaque alpha exists,
            // otherwise encode high-quality JPEG (q=92) to avoid 4-8 MiB tag bloat.
            let pixels=if w>1600||h>1600 {decoded.thumbnail(1600,1600)}else{decoded};
            let (width,height)=(pixels.width(),pixels.height());
            let has_alpha=pixels.color().has_alpha()
                && pixels.to_rgba8().pixels().any(|p|p.0[3]<255);
            let mut out=Cursor::new(Vec::new());
            if has_alpha {
                pixels.write_to(&mut out,image::ImageFormat::Png)?;
                (out.into_inner(),"png",width,height)
            } else {
                let rgb=pixels.to_rgb8();
                let mut encoder=image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out,92);
                encoder.encode(rgb.as_raw(),width,height,image::ExtendedColorType::Rgb8)?;
                (out.into_inner(),"jpg",width,height)
            }
        };
        ensure!(bytes.len()<=MAX_OUTPUT,"封面编码尺寸过大");
        for _ in 0..8 {
            let dir=root.join(format!("metadata-cover-{:032x}",rand::random::<u128>()));
            let mut builder=fs::DirBuilder::new();
            #[cfg(unix)] {use std::os::unix::fs::DirBuilderExt;builder.mode(0o700);}
            match builder.create(&dir) {
                Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,
                Err(e)=>return Err(e.into()),Ok(())=>{}
            }
            let path=dir.join(format!("cover.{ext}"));
            let art=Arc::new(Self{path,dir,bytes,width,height});
            let mut f=OpenOptions::new().write(true).create_new(true).open(&art.path)?;
            f.write_all(&art.bytes)?;f.sync_all()?;return Ok(art);
        }
        anyhow::bail!("无法创建私有封面预览")
    }
    pub(super) fn picture(&self)->Result<Picture> {
        let mut picture=Picture::from_reader(&mut Cursor::new(&self.bytes))?;
        picture.set_pic_type(PictureType::CoverFront);Ok(picture)
    }
}
