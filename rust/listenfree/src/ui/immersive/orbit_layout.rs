//! Original Folia Claddagh orbit, semantic migration of ListenFree's pinned
//! FoliaScene. Folia upstream 71c5705e89ead474c73c4e0ee6b209b7be69dca0
//! (AGPL-3.0, retained notice in UPSTREAM.md). Native glyph geometry only.
use super::folia_layout::{Line,Letter,Pose,Style,phase};
use gpui::{Hsla,Rgba,RenderImage};
use palette::IntoColor;
use std::f32::consts::{PI,FRAC_PI_4};

pub(super) fn neutral()->Rgba{gpui::rgb(0xddd9d3)}
fn sat(v:f32)->f32{v.clamp(0.,1.)}
fn smooth(v:f32)->f32{let t=sat(v);t*t*(3.-2.*t)}
fn progress(line:&Line,time:f64)->f32{sat(((time-line.start)/(line.end-line.start).max(100.))as f32)}
fn mix(a:f32,b:f32,t:f32)->f32{a+(b-a)*t}
pub(super) fn color_mix(a:Rgba,b:Rgba,t:f32,alpha:f32)->Rgba{
    Rgba::new(mix(a.red,b.red,t),mix(a.green,b.green,t),mix(a.blue,b.blue,t),alpha)
}
pub(super) fn radius(w:f32,energy:f32)->f32{(w*0.44).min(560.)*(1.+sat(energy)*0.08)}
pub(super) fn point(radius:f32,psi:f32)->(f32,f32){
    let depth=(psi.cos()+1.)*0.5;
    let x=psi.sin()*radius*(0.35+0.65*depth.powf(1.2));let y=psi.cos()*radius*0.09;
    let (sin,cos)=(-FRAC_PI_4).sin_cos();(x*cos-y*sin,x*sin+y*cos)
}
fn span(line:&Line,radius:f32)->f32{(4.25/(line.w*1.48/radius.max(0.01)).max(0.01)).min(1.)}
fn read_offset(line:&Line,time:f64,timing:bool,radius:f32)->f32{
    let Some(first)=line.letters.first()else{return 0.;};let last=line.letters.last().unwrap();
    let center=|g:&Letter|g.x+g.w*0.5;
    let mut offset=center(last);
    if !timing||!first.timed{
        offset=mix(center(first),center(last),progress(line,time));
    }else{
        for(i,g)in line.letters.iter().enumerate(){
            if time>=g.end{continue;}
            let next=&line.letters[(i+1).min(line.letters.len()-1)];
            offset=mix(center(g),center(next),sat(((time-g.start)/(g.end-g.start).max(100.))as f32));break;
        }
    }
    (offset-line.w/2.)*1.48/radius.max(0.01)*span(line,radius)
}
#[derive(Clone,Copy)]
pub(super) struct OrbitFrame{radius:f32,phase:f32,active:usize,active_offset:f32,active_progress:f32,active_end:f64,active_count:usize,accent:Rgba,time:f64,reduced:bool,timing:bool,w:f32,h:f32}
impl OrbitFrame{
    pub fn new(lines:&[Line],active:usize,time:f64,w:f32,h:f32,energy:f32,accent:Rgba,reduced:bool,timing:bool)->Self{
        let radius=radius(w,energy);let l=&lines[active];
        Self{radius,phase:phase(lines,active,time,reduced,Style::Claddagh),active,active_offset:read_offset(l,time,timing,radius),active_progress:progress(l,time),active_end:l.end,active_count:l.letters.len(),accent,time,reduced,timing,w,h}
    }
    pub fn line(&self,i:usize,line:&Line)->OrbitLine{
        let d=i as f32-self.phase;
        let back=if i<self.active{0.}else if i>self.active{1.}else{sat(d.abs())};
        let offset=read_offset(line,self.time,self.timing,self.radius)+(self.active_offset*0.28+PI*0.52*(1.-(1.-self.active_progress).powf(1.35)))*back;
        OrbitLine{frame:*self,i,d,span:span(line,self.radius),offset,count:line.letters.len()}
    }
}
#[derive(Clone,Copy)]
pub(super) struct OrbitLine{frame:OrbitFrame,i:usize,d:f32,span:f32,offset:f32,count:usize}
impl OrbitLine{
    pub fn pose(&self,line:&Line,g:&Letter)->Pose{
        let f=self.frame;let d=self.d;let psi=d*PI+(g.x+g.w/2.-line.w/2.)*1.48/f.radius.max(0.01)*self.span-self.offset;
        let depth=(psi.cos()+1.)*0.5;
        let focus=sat(1.-psi.abs()/0.48).powf(1.8)*sat(1.-d.abs());
        let (x,y)=point(f.radius,psi);let mut angle=(-psi.sin()*f.radius*0.09).atan2(psi.cos()*f.radius).to_degrees()-45.;
        while angle>90.{angle-=180.;}while angle< -90.{angle+=180.;}
        angle=(angle*(0.4+0.6*depth)).clamp(-38.,38.);
        let mut scale=(0.22+0.98*depth.powf(1.5))*(1.+0.65*focus)*self.span;
        let mut alpha=(0.35+0.65*depth.powf(1.5)*(0.35+0.65*focus))*(0.68+0.32*depth.powf(1.9))*sat(2.-d.abs());
        if self.i<f.active{alpha*=sat(1.-d.abs());}if self.i>f.active{alpha*=0.18+0.82*smooth(((f.time-f.active_end+340.)/340.)as f32);}
        if d.abs()>0.02{let threshold=1.-1.2*sat((d.abs()-0.3)/0.6);alpha*=sat(1.-(psi.cos()-threshold)/0.15);}
        if self.i>f.active&&f.active_count>10{let mitigation=sat((f.active_count-10)as f32/8.)*((self.count as f32-5.)/5.).clamp(0.4,1.)*sat((d.abs()-0.4)/0.5);alpha*=1.-mitigation;scale*=1.-mitigation*0.25;}
        let timed=f.timing&&g.timed;let pulse=if timed{smooth(((f.time-g.start)/100.)as f32)*(1.-smooth(((f.time-g.end)/700.)as f32))}else{0.};
        let tint=if timed{sat(((f.time-g.start)/((g.end-g.start)/15.).max(1.))as f32)}else if self.i<f.active{1.}else if self.i>f.active{0.}else{sat(-psi/0.025)};
        let color:Hsla=color_mix(gpui::rgb(0xfaf7f2),f.accent,tint,mix(0.55,0.92,tint)).into_color();
        let blur=if f.reduced{0.}else{8.*(1.-depth)*(1.-0.5*focus)};
        let light=if f.reduced{if timed{smooth(((f.time-g.start)/150.)as f32)}else{1.}}else{pulse*focus};
        Pose{x:f.w/2.+x-g.w/2.,y:f.h*0.47+y-line.font_size*0.6,scale,alpha:sat(alpha),blur,rotation:angle,light,ghost:0.,ghost_scale:1.,depth,yaw:0.,pitch:0.,ghost_lift:0.,color}
    }
}

/// Original 24 hue-family bins, sampled from the identity-bound real cover
/// once. BGRA is the cached GPUI render-image byte order; no file or network
/// read and no per-frame decode. Neutral/transparent borders never win.
fn hsv(r:f32,g:f32,b:f32)->(f32,f32,f32){
    let v=r.max(g).max(b);let min=r.min(g).min(b);let delta=v-min;
    if delta<=f32::EPSILON{return(0.,0.,v);}
    let hue=if v==r{(g-b)/delta}else if v==g{(b-r)/delta+2.}else{(r-g)/delta+4.};
    ((hue/6.).rem_euclid(1.),if v>0.{delta/v}else{0.},v)
}
fn rgb(h:f32,s:f32,v:f32)->Rgba{
    let c=v*s;let n=h*6.;let x=c*(1.-(n.rem_euclid(2.)-1.).abs());let m=v-c;
    let (r,g,b)=match n.floor()as i32{0=>(c,x,0.),1=>(x,c,0.),2=>(0.,c,x),3=>(0.,x,c),4=>(x,0.,c),_=>(c,0.,x)};
    Rgba::new(r+m,g+m,b+m,1.)
}
pub(super) fn artwork_accent(image:&RenderImage)->Rgba{
    let size=image.size(0);let(w,h)=(u32::from(size.width),u32::from(size.height));
    let Some(bytes)=image.as_bytes(0)else{return neutral();};
    if w==0||h==0||(w as usize).checked_mul(h as usize).and_then(|n|n.checked_mul(4))!=Some(bytes.len()){return neutral();}
    let Some(source)=image::RgbaImage::from_raw(w,h,bytes.to_vec())else{return neutral();};
    let scale=64./(w.max(h)as f32);let w=(w as f32*scale).round().max(1.)as u32;let h=(h as f32*scale).round().max(1.)as u32;
    let small=image::imageops::resize(&source,w,h,image::imageops::FilterType::Triangle);
    let mut buckets=[[0f32;4];24];
    for p in small.pixels(){let [b,g,r,a]=p.0.map(|x|x as f32/255.);let(h,s,v)=hsv(r,g,b);
        if a<0.5||s<0.16||v<0.14{continue;}
        let weight=s*s*v.sqrt()*a;let i=((h*24.)as usize).min(23);
        buckets[i][0]+=weight;buckets[i][1]+=r*weight;buckets[i][2]+=g*weight;buckets[i][3]+=b*weight;
    }
    let mut best=0;let mut weight=0.;
    for i in 0..24{let t=buckets[(i+23)%24][0]+buckets[i][0]+buckets[(i+1)%24][0];if t>weight{weight=t;best=i;}}
    if weight<(w*h).max(1)as f32*0.003{return neutral();}
    let mut sums=[0f32;3];for i in [(best+23)%24,best,(best+1)%24]{for c in 0..3{sums[c]+=buckets[i][c+1];}}
    let(h,s,v)=hsv(sums[0]/weight,sums[1]/weight,sums[2]/weight);rgb(h,s.clamp(0.38,0.72),v.clamp(0.88,0.96))
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn focus_orbit_uses_legacy_radius_and_rotated_minor_axis(){
    let r=radius(2560.,1.);assert!((r-604.8).abs()<0.01);
    let(x,y)=point(r,0.);assert!((x-y).abs()<0.001);assert!((x-r*0.09/std::f32::consts::SQRT_2).abs()<0.001);
    let(red,s,v)=hsv(0.9,0.1,0.1);assert!(red.abs()<0.001);assert!(s>0.8&&v==0.9);
    let c=rgb(red,0.72,0.96);assert!((c.red-0.96).abs()<0.001&&c.green<0.3&&c.blue<0.3);
 }
 #[test]fn timed_focus_uses_actual_grapheme_clock_and_original_depth(){
    let letter=Letter{text:"合".into(),x:40.,y:0.,w:20.,start:0.,end:1000.,timed:true,group:0,row:0,ordinal:0,r:0.5,r2:0.5};
    let line=Line{text:"合".into(),translation:None,start:0.,end:1000.,w:100.,h:40.,font:gpui::Font::default(),font_size:20.,letters:vec![letter]};
    let mut next=line.clone();next.start=1000.;next.end=2000.;next.letters[0].start=1000.;next.letters[0].end=2000.;
    let lines=vec![line,next];let f=OrbitFrame::new(&lines,0,500.,1000.,600.,0.,gpui::rgb(0xf0a050),false,true);
    let front=f.line(0,&lines[0]).pose(&lines[0],&lines[0].letters[0]);
    let back=f.line(1,&lines[1]).pose(&lines[1],&lines[1].letters[0]);
    assert!((front.depth-1.).abs()<0.001&&front.scale>1.9&&front.blur<0.001);
    assert!(back.alpha<front.alpha&&back.depth<front.depth&&back.blur>front.blur);
    let reduced=OrbitFrame::new(&lines,0,500.,1000.,600.,0.,neutral(),true,true).line(1,&lines[1]).pose(&lines[1],&lines[1].letters[0]);
    assert_eq!(reduced.blur,0.);
 }
 #[test]fn real_cover_bgra_hue_buckets_ignore_neutral_and_transparent_borders(){
    let mut cover=image::RgbaImage::from_pixel(128,64,image::Rgba([255,255,255,255]));
    for y in 8..56{for x in 12..90 {cover.put_pixel(x,y,image::Rgba([15,35,240,255]));}}
    for y in 8..56{for x in 90..110 {cover.put_pixel(x,y,image::Rgba([15,235,15,0]));}}
    let render=RenderImage::new(smallvec::smallvec![image::Frame::new(cover)]);
    let accent=artwork_accent(&render);assert!(accent.red>0.87&&accent.red>accent.green*2.5&&accent.red>accent.blue*2.5);
    let neutral_image=RenderImage::new(smallvec::smallvec![image::Frame::new(image::RgbaImage::from_pixel(64,64,image::Rgba([200,200,200,255])))]);
    assert_eq!(artwork_accent(&neutral_image),neutral());
 }
}
