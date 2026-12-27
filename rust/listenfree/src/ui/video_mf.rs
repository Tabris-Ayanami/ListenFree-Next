//! Native Windows Media Foundation video-only decoder. COM and MF objects are
//! confined to the worker that creates them; no video audio stream is selected.
use anyhow::{Context,Result,anyhow,bail};
use std::{os::windows::ffi::OsStrExt,path::Path,ptr};
use windows::{core::{GUID,Interface,PCWSTR},Win32::{Media::MediaFoundation::*,System::{Com::{CoInitializeEx,CoUninitialize,COINIT_MULTITHREADED,StructuredStorage::{PROPVARIANT,PropVariantClear,PropVariantToInt64}},Variant::VT_I8}}};
use super::video_clock::copy_bgrx;

const VIDEO:u32=MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
struct Runtime;
impl Runtime {
    fn open()->Result<Self>{unsafe{
        CoInitializeEx(None,COINIT_MULTITHREADED).ok()?;
        if let Err(error)=MFStartup(MF_VERSION,MFSTARTUP_FULL){CoUninitialize();return Err(error.into());}
    }Ok(Self)}
}
impl Drop for Runtime{fn drop(&mut self){unsafe{let _=MFShutdown();CoUninitialize();}}}

// MF may renegotiate 320x180 to a padded 320x192 RGB32 buffer on the
// first sample. Crop before upload so GPUI fits the displayed image.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Aperture {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl Aperture {
    fn read(ty: &IMFMediaType, width: u32, height: u32) -> Result<Self> {
        for key in [MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_GEOMETRIC_APERTURE] {
            let mut bytes = [0u8; size_of::<MFVideoArea>()];
            let mut length = 0;
            // SAFETY: GetBlob receives a writable slice of the specified size.
            match unsafe { ty.GetBlob(&key, &mut bytes, Some(&mut length)) } {
                Err(e) if e.code() == MF_E_ATTRIBUTENOTFOUND => continue,
                Err(e) => return Err(e.into()),
                _ if length as usize != bytes.len() => bail!("无效视频显示区域"),
                _ => {}
            }
            // MFVideoArea is two signed 16.16 offsets followed by a SIZE.
            let [x, y, w, h] = [0, 4, 8, 12].map(|i| {
                i32::from_le_bytes(bytes[i..i + 4].try_into().unwrap())
            });
            let pixel = |v: i32| ((i64::from(v) + 0x8000) >> 16) as u32;
            let (x, y) = (pixel(x), pixel(y));
            if w <= 0 || h <= 0 || x > width || y > height
                || w as u32 > width - x || h as u32 > height - y {
                bail!("视频显示区域越界");
            }
            return Ok(Self { x, y, width: w as u32, height: h as u32 });
        }
        Ok(Self { width, height, ..Self::default() })
    }

    fn copy(self, data: &[u8], first: usize, stride: i32) -> Result<Vec<u8>, String> {
        if u64::from(stride.unsigned_abs()) < (u64::from(self.x) + u64::from(self.width)) * 4 {
            return Err("无效视频行跨度".into());
        }
        let offset = first as i128 + i128::from(stride) * i128::from(self.y) + i128::from(self.x) * 4;
        let offset = usize::try_from(offset).map_err(|_| "无效视频行地址")?;
        copy_bgrx(self.width, self.height, data, offset, stride)
    }
}

pub(super) struct Source {
    reader:IMFSourceReader, // released before MF/COM shutdown
    aperture:Aperture,height:u32,stride:i32,
    pub duration_ms:Option<u64>,
    _runtime:Runtime,
}
pub(super) struct Sample { pub pts_ms:u64, sample:IMFSample }
impl Source {
    pub fn open(path:&Path)->Result<Self> {
        let extension=path.extension().and_then(|v|v.to_str()).unwrap_or_default().to_ascii_lowercase();
        if !path.is_absolute()||!matches!(extension.as_str(),"mp4"|"mkv"|"webm"|"mov"|"avi"|"m4v"|"wmv")||!path.is_file(){bail!("请选择可读取的本地视频文件");}
        // SourceReader receives only a concrete selected file, never a URL or playlist.
        let mut wide:Vec<u16>=path.as_os_str().encode_wide().collect();
        // Canonical Steam project paths use the Win32 extended-path prefix.
        // Source Reader's URL parser expects ordinary drive/UNC paths when they
        // fit the regular limit; retain the prefix for genuinely long paths.
        const PREFIX:[u16;4]=[92,92,63,92];
        if wide.starts_with(&PREFIX)&&wide.len()<260 {
            let rest=&wide[4..];
            if rest.starts_with(&[85,78,67,92]){let mut unc=vec![92,92];unc.extend_from_slice(&rest[4..]);wide=unc;}
            else if rest.get(1)==Some(&58){wide=rest.to_vec();}
        }
        wide.push(0);
        if wide[..wide.len()-1].contains(&0){bail!("无效文件名");}
        let runtime=Runtime::open()?;
        unsafe {
            let mut attrs=None;
            MFCreateAttributes(&mut attrs,1)?;
            let attrs=attrs.context("Media Foundation 属性创建失败")?;
            attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,1)?;
            let reader=MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()),&attrs).context("Windows 无法打开视频文件或缺少相应解码器")?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32,false)?;
            reader.SetStreamSelection(VIDEO,true)?;
            let ty=MFCreateMediaType()?;
            ty.SetGUID(&MF_MT_MAJOR_TYPE,&MFMediaType_Video)?;
            ty.SetGUID(&MF_MT_SUBTYPE,&MFVideoFormat_RGB32)?;
            reader.SetCurrentMediaType(VIDEO,None,&ty).context("Windows 无法转换该视频的像素格式")?;
            let duration_ms=reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32,&MF_PD_DURATION).ok().and_then(|mut v|{
                let size=PropVariantToInt64(&v).ok().filter(|x|*x>0).map(|x|x as u64/10_000);
                let _=PropVariantClear(&mut v);size
            });
            let mut source=Self{reader,aperture:Aperture::default(),height:0,stride:0,duration_ms,_runtime:runtime};
            source.update_format()?;Ok(source)
        }
    }
    fn update_format(&mut self)->Result<()> {unsafe{
        let ty=self.reader.GetCurrentMediaType(VIDEO)?;
        if ty.GetGUID(&MF_MT_SUBTYPE)?!=MFVideoFormat_RGB32{bail!("视频像素格式发生了不支持的变化");}
        let size=ty.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let width=(size>>32)as u32;let height=size as u32;
        if width==0||height==0||width>16384||height>16384||u64::from(width)*u64::from(height)>32*1024*1024{bail!("视频尺寸超出安全解码限制");}
        let stride=ty.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s|s as i32).or_else(|_|MFGetStrideForBitmapInfoHeader(MFVideoFormat_RGB32.data1,width))?;
        if stride.unsigned_abs()<width.saturating_mul(4){bail!("无效视频行跨度");}
        self.aperture=Aperture::read(&ty,width,height)?;
        self.height=height;self.stride=stride;Ok(())
    }}
    pub fn seek(&self,target_ms:u64)->Result<()> {unsafe{
        // The Source Reader requires a VT_I8 position in 100ns units.
        let target=self.duration_ms.map_or(target_ms,|d|target_ms.min(d.saturating_sub(1)));
        let mut pos=PROPVARIANT::default();
        let raw=&mut *pos.Anonymous.Anonymous;
        raw.vt=VT_I8;
        raw.Anonymous.hVal=target.saturating_mul(10_000).min(i64::MAX as u64)as i64;
        self.reader.Flush(VIDEO)?;
        self.reader.SetCurrentPosition(&GUID::zeroed(),&pos)?;Ok(())
    }}
    pub fn next(&mut self)->Result<Option<Sample>> {unsafe{
        // A finite bound protects malformed streams repeatedly reporting a tick.
        for _ in 0..512 {
            let mut flags=0;let mut pts=0;let mut sample=None;
            self.reader.ReadSample(VIDEO,0,None,Some(&mut flags),Some(&mut pts),Some(&mut sample))?;
            if flags&MF_SOURCE_READERF_ERROR.0 as u32!=0{bail!("视频解码器报告错误");}
            if flags&(MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32|MF_SOURCE_READERF_NATIVEMEDIATYPECHANGED.0 as u32)!=0{self.update_format()?;}
            if let Some(sample)=sample{return Ok(Some(Sample{pts_ms:pts.max(0)as u64/10_000,sample}));}
            if flags&MF_SOURCE_READERF_ENDOFSTREAM.0 as u32!=0{return Ok(None);}
        }
        Err(anyhow!("视频流长时间未产生有效帧"))
    }}
    pub fn pixels(&self,sample:Sample)->Result<(u32,u32,Vec<u8>)>{unsafe{
        let buffer=sample.sample.ConvertToContiguousBuffer()?;
        let pixels=if let Ok(two_d)=buffer.cast::<IMF2DBuffer2>() {
            let(mut first,mut base,mut stride,mut len)=(ptr::null_mut(),ptr::null_mut(),0,0);
            two_d.Lock2DSize(MF2DBuffer_LockFlags_Read,&mut first,&mut stride,&mut base,&mut len)?;
            let result=(||{
                if first.is_null()||base.is_null()||len==0{return Err("空视频缓冲区".into());}
                let offset=(first as usize).checked_sub(base as usize).ok_or("无效视频行地址")?;
                if offset>=len as usize{return Err("视频行地址越界".into());}
                self.aperture.copy(std::slice::from_raw_parts(base,len as usize),offset,stride)
            })();
            let unlock=two_d.Unlock2D();unlock?;result.map_err(|e:String|anyhow!(e))?
        }else{
            let(mut base,mut len)=(ptr::null_mut(),0);
            buffer.Lock(&mut base,None,Some(&mut len))?;
            let result=(||{
                if base.is_null()||len==0{return Err("空视频缓冲区".into());}
                let offset=if self.stride<0{(self.stride.unsigned_abs()as usize).checked_mul(self.height.saturating_sub(1)as usize).ok_or("无效视频行地址")?}else{0};
                self.aperture.copy(std::slice::from_raw_parts(base,len as usize),offset,self.stride)
            })();
            let unlock=buffer.Unlock();unlock?;result.map_err(|e:String|anyhow!(e))?
        };
        Ok((self.aperture.width,self.aperture.height,pixels))
    }}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aperture_respects_crop_and_signed_stride() {
        let area = Aperture { x: 1, y: 1, width: 1, height: 2 };
        let mut data = [0u8; 48];
        data[16] = 1;
        data[28] = 2;
        assert_eq!(area.copy(&data, 0, 12).unwrap(), [1,0,0,255,2,0,0,255]);
        assert_eq!(area.copy(&data, 36, -12).unwrap(), [2,0,0,255,1,0,0,255]);
        assert!(area.copy(&data, 0, -12).is_err());
        assert!(area.copy(&data, 0, 4).is_err());
        assert!(area.copy(&data[..31], 0, 12).is_err());
    }
    /// Native Windows execution, separate from Linux/PE-link validation.
    /// Fixture: 320×180, at least 3 s, 30 fps; first second red, rest blue.
    #[test]
    #[ignore="requires native Windows Media Foundation and a synthetic local MV fixture"]
    fn reads_real_video_frames_and_seeks_without_audio_output(){
        let path=std::env::var_os("LISTENFREE_TEST_MV_PATH").expect("set LISTENFREE_TEST_MV_PATH to the synthetic MP4");
        let mut source=Source::open(Path::new(&path)).unwrap();
        let first=source.next().unwrap().unwrap();
        assert!(first.pts_ms<150);let(w,h,red)=source.pixels(first).unwrap();assert_eq!((w,h),(320,180));
        let center=((h/2*w+w/2)*4)as usize;assert!(red[center+2]>180&&red[center]<70&&red[center+3]==255);
        source.seek(1500).unwrap();
        let frame=(0..120).find_map(|_|source.next().unwrap().filter(|s|s.pts_ms>=1450)).expect("seek must produce a subsequent video frame");
        let(w,h,blue)=source.pixels(frame).unwrap();assert_eq!((w,h),(320,180));
        assert!(blue[center]>180&&blue[center+2]<70&&blue[center+3]==255);
    }
}
