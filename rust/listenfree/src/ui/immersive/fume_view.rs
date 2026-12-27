//! Actual Fume article renderer. Only current viewport blocks are painted;
//! native shaped glyphs retain their atlas identity during camera movement.
use palette::IntoColor;
use gpui::prelude::FluentBuilder;
use std::{collections::HashMap,sync::Arc,time::Instant};
use gpui::{App,AnyElement,Bounds,Font,FontWeight,IntoElement,ParentElement,Pixels,SharedString,Styled,Window,canvas,div,fill,point,px,size};
use super::fume_layout::{self,Block,Camera,Orientation,Rect};
use crate::ui::lyrics::lrc::LrcLine;

#[derive(Clone)]
struct DrawBlock{runs:Arc<Vec<gpui::ShapedLine>>,glyphs:Option<Arc<Vec<gpui::ShapedLine>>>}
#[derive(Default)]
pub(super) struct FumeView {
    lines:Option<Arc<Vec<LrcLine>>>,seed:String,font:Option<Font>,
    blocks:Arc<Vec<Option<Block>>>,draw:HashMap<usize,DrawBlock>,camera:Camera,last_frame:Option<Instant>,render_position:f64,
    last_source:u64,viewport:(f32,f32),
}
impl FumeView {
    pub fn reset(&mut self){*self=Self::default();}
    #[allow(clippy::too_many_arguments)]
    pub fn render(&mut self,lines:Option<Arc<Vec<LrcLine>>>,title:SharedString,artist:SharedString,
        source_pos:u64,playing:bool,reduced:bool,word_timing:bool,window:&mut Window,cx:&App)->AnyElement {
        let mut font=window.text_style().font();font.family=meliora_ui_core::ui_font::family(cx);
        let seed=format!("{title} / {artist}");
        let same=match (&self.lines,&lines){(Some(a),Some(b))=>Arc::ptr_eq(a,b),(None,None)=>true,_=>false};
        let rebuild=!same||self.seed!=seed||self.font.as_ref()!=Some(&font);
        let view=window.viewport_size();let(vw,vh)=(view.width.as_f32(),view.height.as_f32());
        let now=Instant::now();let dt=self.last_frame.map_or(0.,|t|now.saturating_duration_since(t).as_secs_f32().min(0.05));self.last_frame=Some(now);
        let jump=source_pos.abs_diff(self.last_source)>1200;let resized=self.viewport!=(vw,vh);self.viewport=(vw,vh);
        if rebuild{self.blocks=Arc::new(lines.as_ref().map_or_else(Vec::new,|l|fume_layout::build(l,&seed,font.clone(),window)));self.lines=lines;self.seed=seed;self.font=Some(font);self.camera=Camera::default();self.draw.clear();}
        if rebuild||jump||!playing||reduced||source_pos!=self.last_source{self.render_position=source_pos as f64;}
        else{self.render_position=(self.render_position+dt as f64*1000.).min(source_pos as f64+250.);}
        self.last_source=source_pos;
        let current=self.lines.as_ref().and_then(|l|{let n=l.partition_point(|l|l.time_ms as f64<=self.render_position);n.checked_sub(1)});
        if playing&&!reduced {window.request_animation_frame();}
        let focus=current.and_then(|i|self.blocks.get(..=i)?.iter().rev().find_map(Option::as_ref));
        self.camera.update(focus,vw,vh,self.render_position,playing,reduced,dt,rebuild||jump||(resized&&(!playing||reduced)));
        let no_focus=focus.is_none();
        let cam=self.camera;let position=self.render_position;let blocks=self.blocks.clone();
        // The paper fog itself evolves with the same authoritative audio clock.
        // Same lifetime as the QML block Loader: keep shaped runs only for
        // the camera-visible region and marks only for the active/800ms tail.
        self.draw.retain(|i,_|blocks.get(*i).and_then(Option::as_ref).is_some_and(|b|visible(b.rect,cam,vw,vh)));
        let mut visible_rows=smallvec::SmallVec::<[(usize,DrawBlock);16]>::new();
        for b in blocks.iter().flatten().filter(|b|visible(b.rect,cam,vw,vh)) {
            let draw=self.draw.entry(b.index).or_insert_with(||DrawBlock{runs:Arc::new(b.runs.iter().map(|r|fume_layout::shape(window,r.text.clone(),&b.font,b.font_size)).collect()),glyphs:None});
            let marks=current==Some(b.index)||(position>=b.end&&position<b.end+800.);
            if marks&&draw.glyphs.is_none(){draw.glyphs=Some(Arc::new(b.glyphs.iter().map(|g|fume_layout::shape(window,g.text.clone(),&b.font,b.font_size)).collect()));}
            if !marks{draw.glyphs=None;}visible_rows.push((b.index,draw.clone()));
        }
        let article=canvas(|_,_,_|(),move|bounds,_,window,cx|{
            for (index,draw) in &visible_rows {if let Some(b)=blocks[*index].as_ref(){
                paint_block(b,draw,bounds,cam,position,current,word_timing,window,cx);
            }}
        }).size_full();
        div().absolute().inset_0().child(article).when(!reduced,|d|d.child(div().absolute().inset_0().bg(gpui::article_fog((position*0.00006)as f32)))).when(no_focus,|d|d.child(div().absolute().inset_0().flex().flex_col().justify_center().items_center().gap(px(18.)).child(div().max_w(px(vw*0.7)).text_center().text_color(gpui::rgb(0xffffff)).text_size(px(64f32.min(vw*0.06))).font_weight(FontWeight::BOLD).child(title)).child(div().max_w(px(vw*0.7)).text_center().text_size(px(20.)).text_color(gpui::rgba(0xffffffbf)).child(artist)))).into_any_element()
    }
}
fn visible(r:Rect,c:Camera,w:f32,h:f32)->bool {let l=c.x-w/(2.*c.scale)-100.;let t=c.y-h/(2.*c.scale)-100.;r.w>0.&&r.x+r.w>l&&r.x<l+w/c.scale+200.&&r.y+r.h>t&&r.y<t+h/c.scale+200.}
fn paint_block(b:&Block,draw:&DrawBlock,viewport:Bounds<Pixels>,c:Camera,pos:f64,active:Option<usize>,word_timing:bool,window:&mut Window,cx:&mut App) {
    let screen=point(viewport.origin.x+viewport.size.width/2.+px((b.rect.x-c.x)*c.scale),viewport.origin.y+viewport.size.height/2.+px((b.rect.y-c.y)*c.scale));
    let turn=b.orientation==Orientation::Sideways;
    let origin=if turn{point(screen.x+px(b.content.h*c.scale),screen.y)}else{screen};
    let alpha=if pos<b.start{0.14}else if pos>=b.end{0.58-(0.58-0.075)*((pos-b.end)/21000.).clamp(0.,1.).powi(3) as f32}else{0.22};
    // Paint base ink with the local article transform. No full-paper texture.
    for (run,shaped) in b.runs.iter().zip(draw.runs.iter()) {paint_text(shaped,run.rect,b,origin,c.scale,turn,alpha,0xedf0ef,window);}
    if active!=Some(b.index)&&!(pos>=b.end&&pos<b.end+800.){return;}
    let fade=if active==Some(b.index){1.}else{(1.-(pos-b.end)/800.).clamp(0.,1.)as f32};
    let Some(glyphs)=&draw.glyphs else{return;};
    for (g,shaped) in b.glyphs.iter().zip(glyphs.iter()) {let phase=if g.timed&&word_timing{((pos-g.start)/(g.end-g.start).max(80.)).clamp(0.,1.)as f32}else{1.};if phase<=0.{continue;}
        let mark=if g.timed{(phase*std::f32::consts::PI).sin()*0.3*fade}else{0.};
        if mark>0.001 {let r=g.rect;let x=r.x-2.;let y=r.y-2.;let w=r.w+4.;let h=r.h+4.;let p=if turn{point(origin.x-px((y+h)*c.scale),origin.y+px(x*c.scale))}else{point(origin.x+px(x*c.scale),origin.y+px(y*c.scale))};let dims=if turn{size(px(h*c.scale),px(w*c.scale))}else{size(px(w*c.scale),px(h*c.scale))};let mut color:gpui::Hsla=gpui::rgb(0xdce5dd).into_color();color.alpha=mark;window.paint_quad(fill(Bounds::new(p,dims),color));}
        paint_text(shaped,g.rect,b,origin,c.scale,turn,fade*(phase/0.02).min(1.),0xfcfcf5,window);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_text(line:&gpui::ShapedLine,rect:Rect,b:&Block,origin:gpui::Point<Pixels>,scale:f32,turn:bool,alpha:f32,color:u32,window:&mut Window){
    let baseline=(px(b.line_advance)-line.ascent-line.descent)/2.+line.ascent;
    // ShapedLine::paint pre-culls in untransformed coordinates. Use the same
    // native glyph paint calls but leave culling to transformed scene bounds.
    // Two atlas raster tiers maintain sharp large type without creating a
    // new glyph raster for each continuous camera frame. Geometry is exact.
    let raster=if scale>1.125{2.}else{1.};
    window.with_article_glyphs(origin,scale/raster,turn,alpha,|window|{
        for run in &line.runs { for glyph in &run.glyphs {
            let p=point((px(rect.x)+glyph.position.x)*raster,(px(rect.y)+baseline+glyph.position.y)*raster);
            if glyph.is_emoji{let _=window.paint_emoji(p,run.font_id,glyph.id,px(b.font_size*raster));}
            else{let _=window.paint_glyph(p,run.font_id,glyph.id,px(b.font_size*raster),gpui::rgb(color).into_color());}
        }}
    });
}
