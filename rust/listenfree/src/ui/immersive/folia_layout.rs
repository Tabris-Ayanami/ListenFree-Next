//! Geometry, timing and pose rules of the original FoliaScene styles. Derived from the owner's fixed ListenFree-desktop 09e69cf
//! Folia upstream chthollyphile/folia-major 71c5705e89ead474c73c4e0ee6b209b7be69dca0, AGPL-3.0; see retained notice and UPSTREAM.md.
//! qmlbridge/folia_scene.cpp and FoliaLyrics.qml, using native GPUI shaping.
use gpui::{Font,FontWeight,SharedString,TextRun,Window,px};
use palette::IntoColor;
use unicode_segmentation::UnicodeSegmentation;
use crate::ui::lyrics::lrc::LrcLine;
#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub(super) enum Style{Still,Monet,Cappella,Classic,Cadenza,Partita,Tilt,Pendolo,Claddagh,Diorama,Sonnet,Tempera}
impl Style {pub fn parse(s:&str)->Option<Self>{match s{"still"=>Some(Self::Still),"monet"=>Some(Self::Monet),"cappella"=>Some(Self::Cappella),"classic"=>Some(Self::Classic),"cadenza"=>Some(Self::Cadenza),"partita"=>Some(Self::Partita),"tilt"=>Some(Self::Tilt),"pendolo"=>Some(Self::Pendolo),"claddagh"=>Some(Self::Claddagh),"diorama"=>Some(Self::Diorama),"sonnet"=>Some(Self::Sonnet),"tempera"=>Some(Self::Tempera),_=>None}}pub fn window(self)->(usize,usize){match self{Self::Still=>(1,1),Self::Monet|Self::Pendolo=>(4,4),Self::Cappella=>(5,0),Self::Diorama=>(2,3),_ => (1,1)}}}
#[derive(Clone)] pub(super) struct Letter{pub text:SharedString,pub x:f32,pub y:f32,pub w:f32,pub start:f64,pub end:f64,pub timed:bool,pub group:usize,pub row:usize,pub ordinal:usize,pub r:f32,pub r2:f32}
#[derive(Clone)] pub(super) struct Line{pub text:SharedString,pub translation:Option<SharedString>,pub start:f64,pub end:f64,pub w:f32,pub h:f32,pub font:Font,pub font_size:f32,pub letters:Vec<Letter>}
#[derive(Clone,Copy,Debug)] pub(super) struct Pose{pub x:f32,pub y:f32,pub scale:f32,pub alpha:f32,pub blur:f32,pub rotation:f32,pub light:f32,pub ghost:f32,pub ghost_scale:f32,pub depth:f32,pub yaw:f32,pub pitch:f32,pub ghost_lift:f32,pub color:gpui::Hsla}
fn sat(x:f64)->f32{x.clamp(0.,1.)as f32} fn smooth(x:f64)->f32{let t=sat(x);t*t*(3.-2.*t)}fn out(x:f64)->f32{1.-(1.-sat(x)).powi(3)}
fn hash(text:&str)->u32{text.encode_utf16().fold(2166136261u32,|h,c|(h^u32::from(c)).wrapping_mul(16777619))}
fn random(seed:&str,n:usize)->f32{(hash(&format!("{seed}{n}"))%100000)as f32/100000.}
pub(super) fn shape(window:&mut Window,text:SharedString,font:&Font,size:f32,tracking:f32)->gpui::ShapedLine{let text=if text.contains(['\n','\r']){SharedString::from(text.replace(['\n','\r']," "))}else{text};let run=TextRun{len:text.len(),font:font.clone(),color:gpui::rgb(0xfaf7f2).into_color(),background_color:None,underline:None,strikethrough:None,letter_spacing:Some(px(tracking))};window.text_system().shape_line(text,px(size),&[run],None)}
fn rows(window:&mut Window,text:&str,font:&Font,size:f32,max:f32,tracking:f32)->Vec<(usize,usize)> {let mut result=Vec::new();let mut offset=0;for paragraph in text.split_inclusive('\n'){let part=paragraph.trim_end_matches(['\r','\n']);let run=TextRun{len:part.len(),font:font.clone(),color:gpui::rgb(0xfaf7f2).into_color(),background_color:None,underline:None,strikethrough:None,letter_spacing:Some(px(size*tracking))};let mut cuts=vec![0];if let Ok(wrapped)=window.text_system().shape_text(SharedString::from(part),px(size),&[run],Some(px(max)),None){for l in wrapped{for b in l.wrap_boundaries(){let i=l.unwrapped_layout.runs[b.run_ix].glyphs[b.glyph_ix].index;if i>*cuts.last().unwrap()&&i<part.len()&&part.is_char_boundary(i){cuts.push(i);}}}}cuts.push(part.len());result.extend(cuts.windows(2).map(|w|(offset+w[0],offset+w[1])));offset+=paragraph.len();}result}
#[derive(Clone,Copy)] struct Range{begin:usize,end:usize,start:f64,finish:f64}
fn timing(line:&LrcLine,end:&mut f64)->Vec<Range>{let mut cursor=0;let mut ranges=Vec::new();for word in &line.words{if word.text.is_empty(){continue;}let text=line.text.as_ref();let begin=if let Some(n)=text.get(cursor..).and_then(|s|s.find(word.text.as_ref())){cursor+n}else{while text.get(cursor..).and_then(|s|s.chars().next()).is_some_and(char::is_whitespace){cursor+=text[cursor..].chars().next().unwrap().len_utf8();}cursor};let mut stop=(begin+word.text.len()).min(text.len());while !text.is_char_boundary(stop){stop-=1;}cursor=stop;let start=word.time_ms as f64;let finish=word.time_ms.saturating_add(word.duration_ms)as f64;*end=(*end).max(finish);ranges.push(Range{begin,end:stop,start,finish});}ranges}
pub(super) fn compile(lines:&[LrcLine],style:Style,width:f32,height:f32,mut font:Font,seed:&str,window:&mut Window)->Vec<Line>{font.weight=if style==Style::Tilt{FontWeight::NORMAL}else{FontWeight::SEMIBOLD};let nominal_size=(width*0.053).min(height*0.088).clamp(22.,76.)*match style{Style::Cappella=>0.48,Style::Monet|Style::Pendolo=>0.70,Style::Claddagh=>0.9,_=>1.};let nominal_max=width*match style{Style::Cappella=>0.5,Style::Pendolo=>0.48,Style::Cadenza=>0.72,_=>0.78};let tracking=match style{Style::Claddagh=>0.22,Style::Classic=>0.24,Style::Cadenza=>0.20,Style::Tilt=>0.08,_=>0.025};let mut result=Vec::with_capacity(lines.len());for (i,l) in lines.iter().enumerate(){let profile=(style==Style::Tempera).then(||super::tempera_scene::selected(seed,i).1);let size=nominal_size*profile.map_or(1.,|p|p.font_scale as f32);let base_max=profile.map_or(nominal_max,|p|width*p.width as f32);let max_height=profile.map_or(0.58,|p|p.height as f32);let text=l.text.as_ref();let line_seed=format!("{seed}{text}");let mut measured=Vec::new();let mut w=0f32;let mut h=0f32;let max=if style==Style::Claddagh{100000.}else if matches!(style,Style::Partita|Style::Tilt|Style::Sonnet){let n=text.encode_utf16().count();let count=if n>18{3.}else if n>6{2.}else{1.};base_max.min((shape(window,l.text.clone(),&font,size,size*tracking).width().as_f32()/count+size*0.1).max(size*2.))}else{base_max};for(a,z)in rows(window,text,&font,size,max,tracking){let shaped=shape(window,text[a..z].into(),&font,size,size*tracking);let rh=(shaped.ascent+shaped.descent).as_f32()*1.2;w=w.max(shaped.width().as_f32());measured.push((a,z,h,shaped));h+=rh;}let fit=(height*max_height/h.max(1.)).min(1.);let mut end=lines.get(i+1).map_or(l.time_ms as f64+5000.,|n|n.time_ms as f64);let timings=timing(l,&mut end);let mut letters=Vec::new();let mut group=0;let mut row_prev=0;for (ordinal,(a,g)) in text.grapheme_indices(true).enumerate(){let Some((row,(r,z,y,sh)))=measured.iter().enumerate().find(|(_, (r,z,_,_))|a>=*r&&a<*z)else{continue;};if row!=row_prev{group+=1;row_prev=row;}let zed=(a+g.len()).min(*z);let left=sh.x_for_index(a-r).as_f32();let right=sh.x_for_index(zed-r).as_f32();let(start,finish,timed)=timings.iter().find(|t|a>=t.begin&&a<t.end).map_or((l.time_ms as f64,end,false),|t|{let n=text[t.begin..t.end].encode_utf16().count().max(1)as f64;let f=text[t.begin..a].encode_utf16().count()as f64/n;let to=text[t.begin..zed.min(t.end)].encode_utf16().count()as f64/n;(t.start+(t.finish-t.start)*f,t.start+(t.finish-t.start)*to,t.finish>t.start)});letters.push(Letter{text:g.into(),x:(left.min(right)+(w-sh.width().as_f32())*0.5)*fit,y:y*fit,w:((right-left).abs()*fit).max(1.),start,end:finish,timed,group,row,ordinal,r:random(&line_seed,group*19+1),r2:random(&line_seed,ordinal*13+7)});if g.trim().is_empty()||g.contains(['，','。','！','？','、',',','.','!','?'])||ordinal%4==3{group+=1;}}result.push(Line{text:l.text.clone(),translation:l.translation.clone(),start:l.time_ms as f64,end,w:w*fit,h:h*fit,font:font.clone(),font_size:size*fit,letters});}result}
pub(super) fn current(lines:&[Line],pos:f64)->Option<usize>{lines.partition_point(|l|l.start<=pos).checked_sub(1)}
pub(super) fn phase(lines:&[Line],active:usize,pos:f64,reduced:bool,style:Style)->f32{if reduced||style==Style::Still{return active as f32;}let line=&lines[active];active as f32-1.+out((pos-line.start)/((line.end-line.start)*0.28).clamp(100.,850.))}
#[allow(clippy::too_many_arguments)] pub(super) fn pose(lines:&[Line],i:usize,g:&Letter,style:Style,active:usize,pos:f64,w:f32,h:f32,_seed:&str,reduced:bool,timing:bool)->Pose{let l=&lines[i];let timed=timing&&g.timed;let age=pos-l.start;let word_age=pos-if timed{g.start}else{l.start};let pulse=if timed{smooth((pos-g.start)/100.)*(1.-smooth((pos-g.end)/700.))}else{0.};let d=i as f32-phase(lines,active,pos,reduced,style);let mut x=g.x-l.w/2.;let mut y=g.y-l.h/2.;let mut scale=1.;let mut alpha=if i==active{0.42+0.58*if timed{smooth(word_age/150.)}else{1.}}else{0.25};let mut blur=0.;let mut rotation=0.;let mut light=pulse;let mut ghost=0.;let mut ghost_scale=1.;let entered=out(word_age/350.);let passed=if timed{smooth((pos-g.end)/1800.)}else{0.};let mut color:gpui::Hsla=gpui::rgb(0xfaf7f2).into_color();match style{Style::Still|Style::Monet=>{scale=if i==active{1.}else{(0.86-d.abs()*0.06).max(0.68)};x=(g.x+g.w/2.-l.w/2.)*scale-g.w/2.;y+=d*(h*0.18).min(125.);alpha=if i==active{0.45+0.55*if timed{smooth(word_age/220.)}else{1.}}else{(0.5-d.abs()*0.09).max(0.12)};if style==Style::Monet{color=gpui::hsla(0.1+g.r*0.58,0.28,0.87,1.);if !reduced{y-=pulse*3.;blur=(d.abs()*1.4).min(7.);}}else{alpha=if i==active{1.}else{0.3};}},Style::Cappella=>{let mut offset=if i<active{lines[i+1..=active].iter().map(|l|l.h+54.).sum()}else{0.};if i<active&&!reduced{offset-=(1.-out((pos-lines[active].start)/550.))*(lines[active].h+54.);}let right=i%4==3;let bx=if right{w*0.77-l.w}else{w*0.23};x=bx-w/2.+g.x;y=h*0.18-offset+g.y;let rise=if reduced{1.}else{out(age/500.)};y+=(1.-rise)*34.;alpha=smooth(((h*0.47+y+80.)/80.)as f64)*if i==active{1.}else{0.62};if timed{alpha*=out((word_age+60.)/220.);}}
        Style::Classic | Style::Cadenza => {
            let classic=style==Style::Classic;
            let entry=out(word_age/if classic{360.}else{420.});
            let exit=smooth((pos-l.end)/300.);
            if !classic { x+=(g.x-l.w/2.)*(0.04+if reduced{0.}else{passed*0.12}); }
            if !reduced {
                if classic {
                    x+=(g.r-0.5)*55.*(1.-entry);
                    y+=(1.-entry)*32.-pulse*9.-passed*(g.r2-0.5)*8.;
                    rotation=(g.r-0.5)*5.+20.*(1.-entry)+(g.r2-0.5)*4.*passed;
                    scale=0.5+0.5*entry+pulse*0.28+0.1*exit;
                } else {
                    x+=(1.-entry)*(g.r-0.5)*80.;
                    y+=(1.-entry)*40.-pulse*l.font_size*0.09+(g.r2-0.5)*passed*l.font_size*0.15;
                    scale=0.5+0.5*entry+pulse*0.30;
                    rotation=(1.-entry)*20.+(g.r-0.5)*8.*passed;
                    ghost=pulse*0.20;ghost_scale=1.04;
                }
                blur=10.*(1.-entry)+10.*exit;
            }
            alpha=(if i<=active{1.}else{0.})*(if classic{smooth(word_age/100.)}else{entry})*(1.-exit)*(0.82+0.18*pulse);
        }
        Style::Partita => {
            let direction=if g.row%2==1{1.}else{-1.};
            x+=direction*w*0.10;y+=g.row as f32*l.font_size*0.22;
            if !reduced{x+=(1.-entered)*direction*60.;y+=(1.-entered)*20.-pulse*10.;rotation=(g.r-0.5)*8.*(1.-entered);scale=0.88+0.12*entered+pulse*0.04;}
            alpha*=if i==active{smooth((age+100.)/260.)}else{(1.-smooth(f64::from(d.abs())))*0.4};
        }
        Style::Tilt => {
            let tilted=g.row%2==1;
            x+=if tilted{l.font_size*0.6}else{-l.font_size*0.6};y+=g.row as f32*l.font_size*0.1;
            if tilted{rotation=-6.;let a=rotation.to_radians();let (sin,cos)=a.sin_cos();(x,y)=(x*cos-y*sin,x*sin+y*cos+if g.ordinal%2==1{l.font_size*0.09}else{-l.font_size*0.09});}
            if !reduced{y+=(1.-out((age-g.ordinal as f64*35.)/500.))*25.;scale=1.+pulse*(if tilted{0.18}else{0.15});}
            color=gpui::rgb(if tilted{0xe3be9c}else{0xf4f2ed}).into_color();
            alpha*=if i==active{smooth((age-g.ordinal as f64*28.)/300.)}else{0.};
        }
        Style::Diorama|Style::Sonnet|Style::Tempera=>{alpha=0.;}
        Style::Claddagh => {return super::orbit_layout::OrbitFrame::new(lines,active,pos,w,h,0.,super::orbit_layout::neutral(),reduced,timing).line(i,l).pose(l,g);}
        Style::Pendolo => {
            let radius=w.min(h)*0.42;
            rotation=d*12.5;let a=rotation.to_radians();
            scale=if i==active{1.16}else{(1.-d.abs()*0.08).max(0.7)};
            let (sin,cos)=a.sin_cos();let xx=radius+g.x*scale;let yy=(g.y-l.h/2.)*scale;
            x=-w/2.+xx*cos-yy*sin;y=xx*sin+yy*cos;
            alpha=if a.abs()>=std::f32::consts::FRAC_PI_2{0.}else{((a*0.75).cos().max(0.).powf(2.5)*(1.-d.abs()*0.18)).max(0.08)};
            alpha*=if i==active{0.4+0.6*if timed{smooth(word_age/130.)}else{1.}}else{0.55};
        }
    }
    if reduced{ghost=0.;blur=0.;light=if timed{smooth(word_age/150.)}else{1.};}
    if style==Style::Still{light=0.;}
    Pose{x:w/2.+x,y:h*0.47+y,scale,alpha:alpha.clamp(0.,1.),blur,rotation,light,ghost,ghost_scale,depth:0.,yaw:0.,pitch:0.,ghost_lift:0.,color}
}
/// Partita's one-device-independent-pixel rule under each native wrapped row.
pub(super) fn row_rule(line:&Line,g:&Letter,is_current:bool,position:f64,width:f32,height:f32,timing_enabled:bool)->(f32,f32,f32,f32){
    let y=height*0.47+g.y-line.h/2.+(g.row+1)as f32*line.font_size*0.22+line.font_size*1.25;
    let x=width/2.+g.x-line.w/2.+(if g.row%2==1{width*0.10}else{-width*0.10})-16.;
    let last=line.letters.iter().filter(|v|v.row==g.row).map(|g|g.x+g.w).fold(g.x,f32::max);
    let word_age=position-if timing_enabled&&g.timed{g.start}else{line.start};
    let alpha=if is_current{0.22*out(word_age/350.)}else{0.};
    (x,y,last-g.x+32.,alpha)
}
pub(super) fn bubble(lines:&[Line],i:usize,active:usize,pos:f64,w:f32,h:f32,reduced:bool)->(f32,f32,bool){let l=&lines[i];let mut offset=if i<active{lines[i+1..=active].iter().map(|l|l.h+54.).sum()}else{0.};if i<active&&!reduced{offset-=(1.-out((pos-lines[active].start)/550.))*(lines[active].h+54.);}let right=i%4==3;let bx=if right{w*0.77-l.w}else{w*0.23};let rise=if reduced{1.}else{out((pos-l.start)/500.)};(bx-16.,h*0.65-offset-13.+(1.-rise)*34.,right)}

#[cfg(test)]mod tests{use super::*;fn line(start:f64,end:f64)->Line{Line{text:"synthetic".into(),translation:None,start,end,w:100.,h:50.,font:Font::default(),font_size:30.,letters:vec![Letter{text:"A".into(),x:0.,y:0.,w:20.,start,end,timed:true,group:0,row:0,ordinal:0,r:0.5,r2:0.5}]}}#[test]fn original_still_and_monet_camera_behavior(){let lines=vec![line(0.,2000.),line(2000.,4000.),line(4000.,6000.)];let a=pose(&lines,1,&lines[1].letters[0],Style::Still,1,2000.,1000.,600.,"x",false,true);assert_eq!(a.alpha,1.);let b=pose(&lines,0,&lines[0].letters[0],Style::Still,1,2000.,1000.,600.,"x",false,true);assert_eq!(b.alpha,0.3);assert_eq!(b.blur,0.);let before=pose(&lines,1,&lines[1].letters[0],Style::Monet,1,2000.,1000.,600.,"x",false,true);let after=pose(&lines,1,&lines[1].letters[0],Style::Monet,1,2800.,1000.,600.,"x",false,true);assert!(before.blur>0.&&after.blur<0.001);assert!(after.alpha>before.alpha);}#[test]fn original_dialogue_layout_alternates_without_reordering(){let lines=(0..5).map(|i|line(i as f64*1000.,(i+1)as f64*1000.)).collect::<Vec<_>>();let (x,_,right)=bubble(&lines,3,3,3500.,1000.,600.,true);assert!(right);assert_eq!(x,654.);let (x,_,right)=bubble(&lines,4,4,4500.,1000.,600.,true);assert!(!right);assert_eq!(x,214.);}
#[test]fn original_classic_and_cadenza_entry_and_ghosts_follow_word_time(){
    let lines=vec![line(0.,2000.),line(2000.,4000.)];let glyph=&lines[0].letters[0];
    let a=pose(&lines,0,glyph,Style::Classic,0,0.,1000.,600.,"x",false,true);
    let b=pose(&lines,0,glyph,Style::Classic,0,500.,1000.,600.,"x",false,true);
    assert_eq!(a.alpha,0.);assert!(a.blur>b.blur&&b.alpha>0.8&&b.scale>a.scale);
    let c=pose(&lines,0,glyph,Style::Cadenza,0,500.,1000.,600.,"x",false,true);
    assert!(c.ghost>0.19&&c.ghost_scale==1.04);
    let d=pose(&lines,0,glyph,Style::Cadenza,0,500.,1000.,600.,"x",true,true);
    assert_eq!(d.ghost,0.);assert_eq!(d.blur,0.);assert_eq!(d.rotation,0.);assert_eq!(d.scale,1.);
    assert_eq!(Style::parse("classic"),Some(Style::Classic));
}
#[test]fn original_partita_tilt_and_pendolo_geometry(){
    let mut lines=vec![line(0.,2000.),line(2000.,4000.),line(4000.,6000.)];
    let mut g=lines[1].letters[0].clone();g.row=1;g.ordinal=1;g.y=28.;
    let a=pose(&lines,1,&g,Style::Partita,1,2500.,1000.,600.,"x",true,true);
    let b=pose(&lines,1,&lines[1].letters[0],Style::Partita,1,2500.,1000.,600.,"x",true,true);
    assert!((a.x-b.x-200.).abs()<0.01);assert!(a.y>b.y);
    lines[1].letters.push(g.clone());let (_,_,width,alpha)=row_rule(&lines[1],&g,true,2500.,1000.,600.,true);
    assert_eq!(width,52.);assert_eq!(alpha,0.22);
    let a=pose(&lines,1,&g,Style::Tilt,1,2500.,1000.,600.,"x",true,true);
    assert_eq!(a.rotation,-6.);
    let pend=pose(&lines,0,&lines[0].letters[0],Style::Pendolo,1,2500.,1000.,600.,"x",true,true);
    assert_eq!(pend.rotation,-12.5);assert_eq!(Style::Pendolo.window(),(4,4));
}
}
