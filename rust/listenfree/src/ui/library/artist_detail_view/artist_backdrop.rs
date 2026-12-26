//! Original ArtistBackdrop.qml local cover fallback and artist-list-mask.frag.
//! Prepare one neutral, deliberately blurred artwork field off the UI thread;
//! both the page and its list mask use the same actual texture. The remote
//! portrait/signature path is separate and must not be represented by album art.
use super::hero_layout::ArtistHeroArtworkSource;
use gpui::{prelude::FluentBuilder, *};
use image::{DynamicImage, Frame, RgbaImage, imageops::FilterType};
use meliora_ui_core::components::managed_image::{
    ImageCacheMode, ManagedImageKey, local_artwork_revision, queue_orphan_tile_drop,
};
use smallvec::smallvec;
use std::{
    sync::{Arc, atomic::{AtomicU64, Ordering}},
    time::Duration,
};

pub(crate) const BASE_RGB:u32=super::hero_layout::HERO_BACKDROP_BASE_RGB;
const FIELD_WIDTH:u32=512;
const BLUR_FRACTION:f32=0.085;
const PALETTE_ALPHA:u32=180;
const MASK_ALPHA:u32=96;
const FADE_WIDTH:f32=super::hero_layout::LIST_MASK_FADE_WIDTH_PX;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct Request{
    source:ArtistHeroArtworkSource,
    revision:u64,
    width:u32,
    height:u32,
}
pub(super) struct ArtistBackdrop{
    desired:Option<Request>,
    image:Option<Arc<RenderImage>>,
    task:Option<Task<()>>,
    serial:Arc<AtomicU64>,
}
impl ArtistBackdrop{
    pub(super) fn new()->Self{
        Self{desired:None,image:None,task:None,serial:Arc::new(AtomicU64::new(0))}
    }
    fn retire(&mut self){
        if let Some(frame)=self.image.take(){queue_orphan_tile_drop(frame)}
    }
    pub(super) fn image(&self)->Option<Arc<RenderImage>>{self.image.clone()}
    pub(super) fn refresh(&mut self,source:Option<ArtistHeroArtworkSource>,width:f32,height:f32,cx:&mut Context<Self>){
        let Some(source)=source else{
            if self.desired.take().is_some()||self.image.is_some(){
                self.task=None;self.serial.fetch_add(1,Ordering::AcqRel);
                self.retire();cx.notify();
            }
            return;
        };
        if !width.is_finite()||!height.is_finite()||width<1.||height<1.{return;}
        // The QML source field is fixed 512-wide; quantize to the actual prepared
        // grid instead of rebuilding for every physical window pixel.
        let request=Request{source,revision:local_artwork_revision(),width:FIELD_WIDTH,
            height:((FIELD_WIDTH as f32*height/width).round().clamp(1.,2048.)) as u32};
        if self.desired==Some(request){return;}
        let same_source=self.desired.is_some_and(|r|r.source==source&&r.revision==request.revision);
        if !same_source{self.retire();}
        self.desired=Some(request);
        self.task=None;
        let serial=self.serial.fetch_add(1,Ordering::AcqRel).wrapping_add(1);
        let generation=self.serial.clone();
        let pool=cx.global::<crate::ui::app::Pool>().0.clone();
        self.task=Some(cx.spawn(async move|owner,cx|{
            if same_source{cx.background_executor().timer(Duration::from_millis(100)).await;}
            let worker_generation=generation.clone();
            let work=meliora_core::RUNTIME.spawn(async move{
                let _permit=crate::ui::global_background::BLUR_GATE.acquire().await.ok()?;
                if worker_generation.load(Ordering::Acquire)!=serial{return None;}
                let mut decoded=None;
                // The foreground fallback cover also prefers its real track art
                // over the album placeholder. Never request a remote photo here.
                for key in [
                    source.track_id.filter(|id|*id>0).map(ManagedImageKey::Track),
                    source.album_id.filter(|id|*id>0).map(ManagedImageKey::Album),
                ].into_iter().flatten(){
                    if worker_generation.load(Ordering::Acquire)!=serial{return None;}
                    if let Ok(Some(image))=key.retrieve(pool.clone(),1024,ImageCacheMode::None).await{
                        if usable_artwork(&image){decoded=Some(image);break;}
                    }
                }
                let image=decoded?;
                if worker_generation.load(Ordering::Acquire)!=serial{return None;}
                meliora_core::RUNTIME.spawn_blocking(move||prepare_frame(&image,request.width,request.height))
                    .await.ok().flatten()
            });
            let frame=work.await.ok().flatten();
            let _=owner.update(cx,|this,cx|{
                if this.desired!=Some(request)||this.serial.load(Ordering::Acquire)!=serial{return;}
                this.task=None;
                this.retire();
                this.image=frame;
                cx.notify();
            });
        }));
    }
}
impl Drop for ArtistBackdrop{
    fn drop(&mut self){
        self.serial.fetch_add(1,Ordering::AcqRel);self.retire();
    }
}
fn usable_artwork(image:&RenderImage)->bool{
    let dims=image.size(0);
    (dims.width.0>1||dims.height.0>1)&&image.as_bytes(0).is_some_and(|bytes|bytes.chunks_exact(4).any(|p|p[3]!=0))
}
/// BGRA is the RenderImage channel order. Neutral 20x20 whole-source mean
/// follows artwork-palette.frag (dark < 0), not a palette fabricated from names.
fn prepare_frame(image:&RenderImage,width:u32,height:u32)->Option<Arc<RenderImage>>{
    if !usable_artwork(image)||width==0||height==0{return None;}
    let dims=image.size(0);
    let mut input=RgbaImage::from_raw(dims.width.0 as u32,dims.height.0 as u32,image.as_bytes(0)?.to_vec())?;
    let sampled=image::imageops::resize(&input,20,20,FilterType::Triangle);
    let mut totals=[0u32;3];
    for p in sampled.pixels(){for c in 0..3{totals[c]+=if p[3]==0{128}else{u32::from(p[c])};}}
    let mean=totals.map(|total|(total+200)/400);
    // Composite source transparency onto the original neutral backing, then
    // keep the blur field opaque so the mask can reconstruct it exactly.
    for p in input.pixels_mut(){
        let a=u32::from(p[3]);
        for c in 0..3{p[c]=((u32::from(p[c])*a+0x33*(255-a)+127)/255) as u8;}
        p[3]=255;
    }
    let crop=DynamicImage::ImageRgba8(input).resize_to_fill(width,height,FilterType::Lanczos3).to_rgba8();
    let mut field=image::imageops::blur(&crop,width as f32*BLUR_FRACTION);
    for p in field.pixels_mut(){
        for c in 0..3{
            let neutral=(u32::from(p[c])*(255-PALETTE_ALPHA)+mean[c]*PALETTE_ALPHA+127)/255;
            p[c]=((neutral*(255-MASK_ALPHA)+127)/255) as u8;
        }
        p[3]=255;
    }
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(field)])))
}
/// One common texture, same cover geometry for the initial field and every
/// band. Drawing a strip with opacity is algebraically equal to reducing the
/// list layer's alpha above an opaque background; no second color approximation.
fn band(frame:Option<Arc<RenderImage>>,page_height:f32,top:f32,height:f32,alpha:f32)->AnyElement{
    let d=div().absolute().left_0().right_0().top(px(top)).h(px(height)).opacity(alpha);
    if let Some(frame)=frame{
        d.child(canvas(|_,_,_|(),move|bounds,_,window,_|{
            let page_w=f32::from(bounds.size.width);
            let dims=frame.size(0);
            let (iw,ih)=(dims.width.0 as f32,dims.height.0 as f32);
            if iw<=0.||ih<=0.||page_w<=0.||page_height<=0.{return;}
            let scale=(page_w/iw).max(page_height/ih);
            let (w,h)=(iw*scale,ih*scale);
            let full=Bounds::new(point(bounds.origin.x+px((page_w-w)*0.5),
                bounds.origin.y-px(top)+px((page_height-h)*0.5)),size(px(w),px(h)));
            let _=window.paint_image(bounds,full,Corners::default(),frame.clone(),0,false);
        }).size_full()).into_any_element()
    }else{d.bg(rgb(BASE_RGB)).into_any_element()}
}
pub(super) fn render_background(frame:Option<Arc<RenderImage>>,page_height:f32)->AnyElement{
    band(frame,page_height,0.0,page_height,1.0)
}
fn fade_alpha(y:f32,hero_height:f32)->f32{
    // artist-list-mask.frag: smoothstep(hero-28, hero+7, y).
    let t=((y-(hero_height-FADE_WIDTH))/(FADE_WIDTH*1.25)).clamp(0.,1.);
    1.-t*t*(3.-2.*t)
}
#[derive(Debug)]
struct MaskBand{top:f32,height:f32,alpha:f32}
fn mask_bands(hero:f32,page:f32,scale:f32)->Vec<MaskBand>{
    if !hero.is_finite()||!page.is_finite()||page<=0.||hero<=0.{return Vec::new();}
    let mask=super::hero_layout::compute_hero_list_mask(hero,page);
    let scale_to_page=page.max(1.0);
    let start=((mask.fade_top-mask.fade_width)*scale_to_page).clamp(0.,page);
    let end=((mask.fade_top+mask.fade_width*0.25)*scale_to_page).clamp(0.,page);
    let mut bands=Vec::new();
    if start>0.{bands.push(MaskBand{top:0.,height:start,alpha:1.});}
    let step=1.0/if scale.is_finite(){scale.clamp(0.5,8.)}else{1.};
    // A sample per physical pixel in this narrow 35 logical-pixel band;
    // the remainder is one opaque sprite, sharing the existing atlas texture.
    let n=((end-start)/step).ceil().max(0.) as usize;
    for index in 0..n{
        let top=start+index as f32*step;
        let height=step.min(end-top);
        if height>0.{bands.push(MaskBand{top,height,alpha:fade_alpha(top+0.5*height,hero)});}
    }
    bands
}
pub(super) fn render_mask(frame:Option<Arc<RenderImage>>,hero:f32,page:f32,scale:f32)->AnyElement{
    div().absolute().inset_0().children(mask_bands(hero,page,scale).into_iter()
        .map(|b|band(frame.clone(),page,b.top,b.height,b.alpha))).into_any_element()
}
#[cfg(test)]
mod tests{
    use super::{prepare_frame,fade_alpha,mask_bands};
    use gpui::RenderImage;
    use image::{Frame,RgbaImage};
    use smallvec::smallvec;
    #[test]
    fn actual_uniform_artwork_keeps_neutral_mean_and_exact_black_mask(){
        let source=RenderImage::new(smallvec![Frame::new(RgbaImage::from_pixel(40,30,image::Rgba([20,80,200,255])))]);
        let field=prepare_frame(&source,64,40).unwrap();
        assert_eq!(field.size(0).width.0,64);
        for p in field.as_bytes(0).unwrap().chunks_exact(4){
            assert!(p[0].abs_diff(12)<=1&&p[1].abs_diff(50)<=1&&p[2].abs_diff(125)<=1);
            assert_eq!(p[3],255);
        }
        let empty=RenderImage::new(smallvec![Frame::new(RgbaImage::from_pixel(2,2,image::Rgba([0,0,0,0])))]);
        assert!(prepare_frame(&empty,64,40).is_none());
    }
    #[test]
    fn original_fade_is_monotonic_and_geometrically_contiguous(){
        let hero=122.;assert_eq!(fade_alpha(hero-28.,hero),1.);
        assert_eq!(fade_alpha(hero+7.,hero),0.);
        assert!((fade_alpha(hero,hero)-0.104).abs()<0.002);
        for scale in [1.,1.25,1.5,2.]{
            let bands=mask_bands(hero,720.,scale);
            assert!((bands[0].height-94.).abs()<1e-4);
            assert_eq!(bands[0].alpha,1.);
            assert!((bands.last().unwrap().top+bands.last().unwrap().height-129.).abs()<1e-4);
            for pair in bands.windows(2){assert!((pair[0].top+pair[0].height-pair[1].top).abs()<1e-3);
                assert!(pair[0].alpha>=pair[1].alpha);}
        }
        assert!(mask_bands(hero,0.,1.).is_empty());
    }
    #[test]
    fn actual_cover_field_retains_spatial_color_after_neutral_blur(){
        let source=RenderImage::new(smallvec![Frame::new(RgbaImage::from_fn(128,64,|x,_|
            if x<64{image::Rgba([240,20,20,255])}else{image::Rgba([20,20,240,255])}))]);
        let field=prepare_frame(&source,64,32).unwrap();
        let bytes=field.as_bytes(0).unwrap();
        let color=|x:usize| &bytes[(16*64+x)*4..][..4];
        let (left,middle,right)=(color(3),color(32),color(60));
        assert!(left[0]>left[2]+25&&right[2]>right[0]+25);
        assert!(middle[0]<left[0]&&middle[0]>right[0]);
        assert!(middle[2]<right[2]&&middle[2]>left[2]);
    }
}
