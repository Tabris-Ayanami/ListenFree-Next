//! Original still/Monet/Cappella lyric display over the real immersive stage.
//! Only the original visible line window retains shaped glyphs; actual lyric
//! taps use the same track-generation-guarded seek as the main progress bar.
use std::{collections::HashMap,sync::Arc,time::Instant};
use gpui::{App,AnyElement,Bounds,Corners,Edges,Font,FontWeight,InteractiveElement,IntoElement,ParentElement,Pixels,SharedString,StatefulInteractiveElement,Styled,Window,canvas,div,point,px,size,quad};
use gpui::prelude::FluentBuilder;
use palette::IntoColor;
use super::folia_layout::{self,Style,Line,Pose,Letter};
use crate::ui::{components::managed_image::{ManagedImageKey,managed_image},lyrics::lrc::LrcLine};
#[derive(Default)] pub(super) struct FoliaView{source:Option<Arc<Vec<LrcLine>>>,style:Option<Style>,font:Option<Font>,seed:String,viewport:(f32,f32),lines:Arc<Vec<Line>>,shapes:HashMap<usize,Arc<Vec<gpui::ShapedLine>>>,last:Option<Instant>,pos:f64,source_pos:u64}
#[derive(Clone)] struct GlyphDraw{line:usize,pose:Pose,rect:Bounds<Pixels>,glyph:usize}
impl FoliaView{
 pub fn reset(&mut self){*self=Self::default();}
 #[allow(clippy::too_many_arguments)]
 pub fn render(&mut self,style:Style,source:Option<Arc<Vec<LrcLine>>>,title:SharedString,artist:SharedString,art:Option<ManagedImageKey>,artwork_fallback:Option<Arc<gpui::RenderImage>>,epoch:u64,source_pos:u64,playing:bool,reduced:bool,timing:bool,translation:bool,seek:impl Fn(u64,&mut App)+'static,window:&mut Window,cx:&App)->AnyElement{
    let vp=window.viewport_size();let(w,h)=(vp.width.as_f32(),vp.height.as_f32());let mut font=window.text_style().font();font.family=meliora_ui_core::ui_font::family(cx);
    let seed=format!("{title} / {artist}");let same=match(&self.source,&source){(Some(a),Some(b))=>Arc::ptr_eq(a,b),(None,None)=>true,_=>false};if !same||self.style!=Some(style)||self.viewport!=(w,h)||self.font.as_ref()!=Some(&font)||self.seed!=seed{self.lines=Arc::new(source.as_ref().map_or_else(Vec::new,|l|folia_layout::compile(l,style,w,h,font.clone(),&seed,window)));self.source=source;self.style=Some(style);self.font=Some(font);self.seed=seed.clone();self.viewport=(w,h);self.shapes.clear();}
    let now=Instant::now();let dt=self.last.map_or(0.,|t|now.saturating_duration_since(t).as_secs_f64().min(0.25));self.last=Some(now);
    if source_pos!=self.source_pos||!playing||reduced||style==Style::Still{self.pos=source_pos as f64;}else{self.pos=(self.pos+dt*1000.).min(source_pos as f64+250.);}self.source_pos=source_pos;
    if playing&&!reduced&&style!=Style::Still{window.request_animation_frame();}
    let Some(active)=folia_layout::current(&self.lines,self.pos)else{self.shapes.clear();return div().absolute().inset_0().flex().flex_col().justify_center().items_center().gap(px(16.)).child(div().max_w(px(w*0.8)).text_center().text_size(px(64f32.min(w*0.053))).font_weight(FontWeight::BOLD).text_color(gpui::rgb(0xf5f2ed)).child(title)).child(div().max_w(px(w*0.8)).text_center().text_size(px(18.)).text_color(gpui::rgba(0xffffffbf)).child(artist)).into_any_element();};
    let (before,after)=style.window();let range=active.saturating_sub(before)..(active+after+1).min(self.lines.len());self.shapes.retain(|i,_|range.contains(i));let mut draws=Vec::new();
    let mut bubbles=Vec::new();let mut avatars=Vec::new();let mut visible_shapes=HashMap::new();
    for i in range{let line=&self.lines[i];if line.text.trim().is_empty(){continue;}let shapes=self.shapes.entry(i).or_insert_with(||Arc::new(line.letters.iter().map(|g|folia_layout::shape(window,g.text.clone(),&line.font,line.font_size,0.)).collect())).clone();visible_shapes.insert(i,shapes);
        if style==Style::Cappella{let(x,y,right)=folia_layout::bubble(&self.lines,i,active,self.pos,w,h,reduced);bubbles.push((Bounds::new(point(px(x),px(y)),size(px(line.w+32.),px(line.h+26.))),right));let ax=if right{x+16.+line.w+26.}else{x+16.-line.font_size*0.85-26.};let sz=line.font_size*0.85;let rise=if reduced{1.}else{1.-(1.-((self.pos-line.start)/500.).clamp(0.,1.)as f32).powi(3)};avatars.push((i,ax,y+13.-(1.-rise)*34.,sz));}
        for (gi,g) in line.letters.iter().enumerate(){let pose=folia_layout::pose(&self.lines,i,g,style,active,self.pos,w,h,&seed,reduced,timing);if pose.alpha<=0.001{continue;}let gw=g.w+2.;let gh=line.font_size*1.5;let rect=Bounds::new(point(px(pose.x+gw*(1.-pose.scale)/2.),px(pose.y+gh*(1.-pose.scale)/2.)),size(px(gw*pose.scale),px(gh*pose.scale)));if !rect.intersects(&Bounds::new(point(px(0.),px(0.)),size(px(w),px(h)))){continue;}draws.push(GlyphDraw{line:i,pose,rect,glyph:gi});}
    }
    let lines=self.lines.clone();let taps:Vec<_>=draws.iter().filter(|g|g.pose.alpha>0.2).map(|g|(g.rect,lines[g.line].start as u64)).collect();
    let scene=canvas(|_,_,_|(),move|_,_,window,_|{
        for (rect,right) in &bubbles {window.paint_quad(quad(*rect,Corners::all(px(16.)),gpui::rgba(if *right{0x557966f0}else{0x3a4556f0}),Edges::all(px(1.)),gpui::rgba(0xffffff20),gpui::BorderStyle::Solid));}
        for g in &draws{let l=&lines[g.line];let shape=&visible_shapes[&g.line][g.glyph];paint_letter(shape,l,&l.letters[g.glyph],g,window);}
    }).size_full();
    let mut root=div().id("folia-actual-stage").absolute().inset_0().child(scene).on_click(move|event,_,cx|{if matches!(event,gpui::ClickEvent::Keyboard(_)){return;}let p=event.position();if let Some((_,time))=taps.iter().rev().find(|(r,_)|r.contains(&p)){seek(*time,cx);}});
    for (i,x,y,s)in avatars{root=root.child(div().absolute().left(px(x)).top(px(y)).size(px(s)).rounded_full().overflow_hidden().relative().bg(gpui::rgb(0x8597a5)).flex().items_center().justify_center().when(artwork_fallback.is_none(),|d|d.child(crate::ui::components::icons::icon(crate::ui::components::icons::MUSIC).size(px((s*0.5).min(30.))).text_color(gpui::rgba(0xffffffe0)))).when_some(art.clone(),|d,key|d.child(div().absolute().inset_0().child(managed_image(("folia-avatar",epoch.wrapping_add(i as u64)),key).fallback_frame(artwork_fallback.clone()).size_full().object_fit(gpui::ObjectFit::Cover)))));}
    if translation{if let Some(text)=self.lines[active].translation.clone(){root=root.child(div().absolute().left(px(w*0.12)).w(px(w*0.76)).top(px(h*0.82)).text_center().text_size(px((h*0.026).clamp(14.,22.))).text_color(gpui::rgba(0xf0ece5bf)).child(text));}}
    root.into_any_element()
 }
}
fn paint_letter(shape:&gpui::ShapedLine,line:&Line,_g:&Letter,draw:&GlyphDraw,window:&mut Window){let p=draw.pose;let target=draw.rect.origin;let raster=if p.scale>1.125{2.}else{1.};let baseline=(px(line.font_size*1.5)-shape.ascent-shape.descent)/2.+shape.ascent;
    window.with_article_glyphs(target,p.scale/raster,false,p.alpha,|window|{for run in &shape.runs{for glyph in &run.glyphs{let pos=point(glyph.position.x*raster,(baseline+glyph.position.y)*raster);if glyph.is_emoji{if p.blur>0.05{let rect=draw.rect.dilate(px(p.blur*2.+2.));window.with_filter_layer(rect,Corners::default(),&[gpui::Filter::Blur(px(p.blur))],|window|{let _=window.paint_emoji(pos,run.font_id,glyph.id,px(line.font_size*raster));});}else{let _=window.paint_emoji(pos,run.font_id,glyph.id,px(line.font_size*raster));}}else if p.blur>0.05{window.with_glyph_halo(px(p.blur*raster/p.scale.max(0.01)),px(0.),px(1.),1.,true,|window|{let _=window.paint_glyph(pos,run.font_id,glyph.id,px(line.font_size*raster),p.color);});}else{let _=window.paint_glyph(pos,run.font_id,glyph.id,px(line.font_size*raster),p.color);}}}});
}
