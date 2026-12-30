//! ListenFree QML FumeLayout / FumeLyrics article geometry and camera.
//! Source: legacy ListenFree-desktop 09e69cf, src/qmlbridge/fume_layout.h,
//! music_player_desktop/components/FumeLyrics.qml. No additional UI settings.
//! Folia upstream chthollyphile/folia-major 71c5705e89ead474c73c4e0ee6b209b7be69dca0, AGPL-3.0; see retained notice and UPSTREAM.md.
use palette::IntoColor;
use unicode_segmentation::UnicodeSegmentation;
use super::super::lyrics::lrc::LrcLine;
use gpui::{Font,FontWeight,SharedString,TextRun,Window,px};

#[derive(Clone,Copy,Debug,Default,PartialEq)]
pub(super) struct Rect { pub x:f32,pub y:f32,pub w:f32,pub h:f32 }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Orientation { Horizontal, Vertical, Sideways }
#[derive(Clone)]
pub(super) struct Glyph { pub text:SharedString,pub rect:Rect,pub start:f64,pub end:f64,pub timed:bool }
#[derive(Clone)]
pub(super) struct Run { pub text:SharedString,pub rect:Rect }
#[derive(Clone)]
pub(super) struct Block {
    pub index:usize,pub start:f64,pub end:f64,pub rect:Rect,pub content:Rect,
    pub orientation:Orientation,pub font:Font,pub font_size:f32,pub line_advance:f32,
    pub runs:Vec<Run>,pub glyphs:Vec<Glyph>,
}
fn hash(text:&str)->u32 {text.encode_utf16().fold(2166136261u32,|h,c|(h^u32::from(c)).wrapping_mul(16777619))}
fn upright(text:&str)->SharedString {
    const H:&str="，、。！？：；（）［］「」『』…—";
    const V:&str="︐︑︒︕︖︓︔︵︶﹇﹈﹁﹂﹃﹄︙︱";
    let mut chars=text.chars();if let (Some(c),None)=(chars.next(),chars.next()) {
        if let Some(i)=H.chars().position(|h|h==c) {return V.chars().nth(i).unwrap().to_string().into();}
    }text.into()
}
pub(super) fn shape(window:&mut Window,text:SharedString,font:&Font,size:f32)->gpui::ShapedLine {
    let text=if text.contains(['\n','\r']){SharedString::from(text.replace(['\n','\r']," "))}else{text};
    let run=TextRun{len:text.len(),font:font.clone(),color:gpui::rgb(0xedf0ef).into_color(),background_color:None,underline:None,strikethrough:None,letter_spacing:None};
    window.text_system().shape_line(text,px(size),&[run],None)
}
// UTF-16 interpolation matches original Qt positions while grapheme boundaries
// keep combining characters, surrogate pairs and emoji together.
fn timing(line:&LrcLine,begin:usize,end:usize,finish:f64)->(f64,f64,bool) {
    if line.words.is_empty(){return(line.time_ms as f64,finish,false);}
    let mut offset=0;for (i,w) in line.words.iter().enumerate() {
        let length=w.text.encode_utf16().count(); if begin<offset+length||i+1==line.words.len(){
            let t=w.time_ms as f64;let d=w.duration_ms as f64;let len=length.max(1) as f64;
            return(t+d*((begin.saturating_sub(offset))as f64/len).clamp(0.,1.),t+d*((end.saturating_sub(offset))as f64/len).clamp(0.,1.),true);
        }offset+=length;
    }(line.time_ms as f64,finish,false)
}
fn place(bottoms:&mut [f32;24],width:f32,height:f32,variation:u32)->(f32,f32) {
    let span=(((width+20.)/70.).ceil() as usize).clamp(1,24);let count=24-span+1;
    let start=variation as usize%count;let mut col=0;let mut top=f32::INFINITY;
    for step in 0..count {let c=(start+step)%count;let y=bottoms[c..c+span].iter().copied().fold(0.,f32::max);if y<top{col=c;top=y;}}
    bottoms[col..col+span].fill(top+height+20.);(col as f32*70.,top)
}
fn wrapping(window:&mut Window,text:&str,font:&Font,font_size:f32,max_width:f32)->Vec<(usize,usize)> {
    let mut spans=Vec::new();let mut offset=0;
    // GPUI shapes one logical paragraph at a time; keep explicit line breaks
    // outside glyph runs but preserve the original byte offsets for timing.
    for paragraph in text.split_inclusive('\n') {
        let part=paragraph.trim_end_matches(['\r','\n']);
        let run=TextRun{len:part.len(),font:font.clone(),color:gpui::rgb(0xedf0ef).into_color(),background_color:None,underline:None,strikethrough:None,letter_spacing:None};
        let mut cuts=vec![0];
        if let Ok(wrapped)=window.text_system().shape_text(SharedString::from(part),px(font_size),&[run],Some(px(max_width)),None){
            for line in wrapped {for b in line.wrap_boundaries(){let i=line.unwrapped_layout.runs[b.run_ix].glyphs[b.glyph_ix].index;
                if i>*cuts.last().unwrap()&&i<part.len()&&part.is_char_boundary(i){cuts.push(i);}}}
        }
        cuts.push(part.len());spans.extend(cuts.windows(2).map(|w|(offset+w[0],offset+w[1])));offset+=paragraph.len();
    }spans
}
pub(super) fn build(lines:&[LrcLine],seed:&str,base_font:Font,window:&mut Window)->Vec<Option<Block>> {
    let mut order:Vec<_>=lines.iter().enumerate().filter(|(_,l)|!l.text.trim().is_empty()).map(|(i,l)|(hash(&format!("{seed}:{i}:{}",l.text)),i)).collect();order.sort_by_key(|x|x.0);
    let mut blocks=vec![None;lines.len()];let mut bottoms=[0.;24];
    for (ordinal,(v,i)) in order.iter().copied().enumerate(){let line=&lines[i];let text=line.text.as_ref();let letters:Vec<_>=text.grapheme_indices(true).collect();
        let visible=letters.iter().filter(|(_,s)|!s.trim().is_empty()).count();let cjk=letters.iter().filter(|(_,s)|s.chars().next().is_some_and(|c|matches!(c as u32,0x2e80..=0x9fff|0xac00..=0xd7af|0x20000..=0x323af))).count();
        let hero=(visible<=28&&(ordinal+1)%6==0)||ordinal==order.len()/2;
        let slot=(ordinal+hash(seed) as usize%4)%4==1;
        let vertical=slot&&cjk*5>=visible*3&&(3..=24).contains(&visible);
        let sideways=slot&&!vertical&&!hero&&cjk==0&&(5..=34).contains(&visible);
        let caption=!hero&&!vertical&&!sideways&&v%5==0;
        let size=(if hero{72+v%4*10}else if caption{23+v%3*2}else{30+v%5*5}) as f32;
        let mut font=base_font.clone();font.weight=if hero{FontWeight::EXTRA_BOLD}else if caption{FontWeight::MEDIUM}else{FontWeight::SEMIBOLD};
        let full=shape(window,text.into(),&font,size);let metrics=(full.ascent+full.descent).as_f32().max(1.);let advance=(metrics*1.04).ceil();
        let start=line.time_ms as f64;let mut end=lines.get(i+1).map_or(start+5000.,|l|l.time_ms as f64);for w in &line.words{end=end.max(w.time_ms.saturating_add(w.duration_ms)as f64);}end=end.max(start+1.);
        let mut b=Block{index:i,start,end,rect:Rect::default(),content:Rect::default(),orientation:if vertical{Orientation::Vertical}else if sideways{Orientation::Sideways}else{Orientation::Horizontal},font,font_size:size,line_advance:advance,runs:Vec::new(),glyphs:Vec::new()};
        let glyph=|offset:usize,s:&str,display:SharedString,rect:Rect| {let begin=text[..offset].encode_utf16().count();let finish=begin+s.encode_utf16().count();let (start,end,timed)=timing(line,begin,finish,end);Glyph{text:display,rect,start,end,timed}};
        if vertical {let rows=if hero{6}else{9};let count=letters.len().div_ceil(rows);let measured:Vec<_>=letters.iter().map(|(_,s)|{let d=upright(s);let w=shape(window,d.clone(),&b.font,size).width().as_f32();(d,w)}).collect();let cell=measured.iter().map(|(_,w)|*w).fold(size,f32::max);let gap=size*0.3;
            b.content.w=count as f32*cell+(count.saturating_sub(1))as f32*gap;b.content.h=letters.len().min(rows)as f32*advance;
            for (n,((offset,s),(d,w))) in letters.iter().zip(measured).enumerate(){let col=n/rows;let row=n%rows;let r=Rect{x:(count-1-col)as f32*(cell+gap)+(cell-w)*0.5,y:row as f32*advance,w,h:metrics};b.runs.push(Run{text:d.clone(),rect:r});b.glyphs.push(glyph(*offset,s,d,r));}
        } else {let natural=full.width().as_f32();let wrap=if sideways{natural+1.}else if hero{natural.clamp(520.,960.)}else if caption{natural.clamp(180.,540.)}else{natural.clamp(160.,470.)};
            for (a,z) in wrapping(window,text,&b.font,size,wrap){let shaped=shape(window,text[a..z].into(),&b.font,size);let y=b.content.h;let w=shaped.width().as_f32();b.content.w=b.content.w.max(w);b.content.h+=advance;b.runs.push(Run{text:text[a..z].into(),rect:Rect{x:0.,y,w:w+1.,h:advance}});
                for (offset,s) in letters.iter().filter(|(o,_)|*o>=a&&*o<z){let l=shaped.x_for_index(*offset-a).as_f32();let r=shaped.x_for_index(*offset+s.len()-a).as_f32();b.glyphs.push(glyph(*offset,s,(*s).into(),Rect{x:l.min(r),y,w:(r-l).abs(),h:metrics}));}
            }
        }
        let (w,h)=if sideways{(b.content.h,b.content.w)}else{(b.content.w,b.content.h)};let(x,y)=place(&mut bottoms,w,h,v);b.rect=Rect{x,y,w,h};blocks[i]=Some(b);
    }blocks
}
#[derive(Clone,Copy,Debug)]
pub(super) struct Camera {pub x:f32,pub y:f32,pub scale:f32,vx:f32,vy:f32,vs:f32,flight:(f32,f32,f32),flight_start:f64,long:bool,focus:Option<usize>,last_pos:f64}
impl Default for Camera {fn default()->Self{Self{x:750.,y:400.,scale:1.,vx:0.,vy:0.,vs:0.,flight:(750.,400.,1.),flight_start:0.,long:false,focus:None,last_pos:0.}}}
impl Camera {
    pub fn update(&mut self,block:Option<&Block>,width:f32,height:f32,pos:f64,playing:bool,reduced:bool,dt:f32,force:bool)->bool {
        let rect=block.map_or(Rect{x:0.,y:0.,w:700.,h:200.},|b|b.rect);let tx=rect.x+rect.w*0.5;let ty=rect.y+rect.h*0.5;
        let ts=((width/1066.).min(height/720.)*1.2).min(width*0.84/rect.w.max(1.)).min(height*0.72/rect.h.max(1.)).clamp(0.08,2.2);
        let jump=(pos-self.last_pos).abs()>1200.;self.last_pos=pos;let focus=block.map(|b|b.index);
        if focus!=self.focus{self.focus=focus;self.flight=(self.x,self.y,self.scale);self.flight_start=pos;self.long=(tx-self.x).hypot(ty-self.y)*self.scale.max(ts)>width.min(height)*2.75;}
        if force||jump||!playing||reduced {self.x=tx;self.y=ty;self.scale=ts;self.vx=0.;self.vy=0.;self.vs=0.;self.long=false;return false;}
        let phase=((pos-self.flight_start)/700.).clamp(0.,1.)as f32;let (tx,ty,ts)=if self.long&&phase<1.{let t=1.-(1.-phase).powi(3);(self.flight.0+(tx-self.flight.0)*t,self.flight.1+(ty-self.flight.1)*t,(1.-t)*self.flight.2+t*ts-(t*std::f32::consts::PI).sin()*self.flight.2.min(ts)*0.6)}else{(tx,ty,ts)};
        let dt=dt.clamp(0.,0.05);let steps=(dt*120.).ceil().max(1.)as usize;let h=dt/steps as f32;
        for _ in 0..steps{self.vx+=((tx-self.x)*208.-self.vx*24.)*h;self.vy+=((ty-self.y)*208.-self.vy*24.)*h;self.vs+=((ts-self.scale)*54.-self.vs*13.5)*h;self.x+=self.vx*h;self.y+=self.vy*h;self.scale=(self.scale+self.vs*h).clamp(0.06,2.24);}
        (tx-self.x).abs()>0.02||(ty-self.y).abs()>0.02||(ts-self.scale).abs()>0.0001||self.vx.abs()>0.01||self.vy.abs()>0.01||self.vs.abs()>0.0001
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn shortest_columns_do_not_overlap_and_seed_is_stable(){let mut skyline=[0.;24];let mut rects=Vec::<Rect>::new();for i in 0..80{let w=100.+(i%9)as f32*49.;let h=30.+(i%7)as f32*25.;let(x,y)=place(&mut skyline,w,h,hash(&format!("synthetic:{i}")));let rect=Rect{x,y,w,h};assert!(rects.iter().all(|r|r.x+r.w<=x||x+w<=r.x||r.y+r.h<=y||y+h<=r.y));rects.push(rect);}assert_eq!(hash("a"),0xe40c292c);assert_eq!(upright("，"),SharedString::from("︐"));}
    #[test] fn exact_utf16_timing_and_camera_snap(){use crate::ui::lyrics::lrc::LrcWord;let l=LrcLine{time_ms:100,text:"😀A".into(),translation:None,romanization:None,words:vec![LrcWord{time_ms:100,duration_ms:300,text:"😀A".into()}],is_duet:false,is_bg:false};assert_eq!(timing(&l,0,2,500.),(100.,300.,true));assert_eq!(timing(&l,2,3,500.),(300.,400.,true));let mut c=Camera::default();assert!(!c.update(None,1066.,720.,0.,false,false,0.,true));assert_eq!((c.x,c.y),(350.,100.));assert!((c.scale-1.2).abs()<0.001);}
}
