//! Original native Folia lyric display over the real immersive stage.
//! Folia upstream chthollyphile/folia-major 71c5705e89ead474c73c4e0ee6b209b7be69dca0, AGPL-3.0; see retained notice and UPSTREAM.md.
//! Only the original visible line window retains shaped glyphs; actual lyric
//! taps use the same track-generation-guarded seek as the main progress bar.
use std::{collections::HashMap,sync::Arc,time::Instant};
use gpui::{App,AnyElement,Bounds,Corners,Edges,Font,FontWeight,InteractiveElement,IntoElement,ParentElement,Pixels,SharedString,StatefulInteractiveElement,Styled,Window,canvas,div,point,px,size,quad};
use gpui::prelude::FluentBuilder;
use palette::IntoColor;
use super::folia_layout::{self,Style,Line,Pose};
use super::orbit_layout::{self,OrbitFrame};
use super::diorama_layout::{self,Plane};
use super::sonnet_layout::{self,Placement};
use super::tempera_scene::{self,TemperaScene};
use crate::ui::{components::managed_image::{ManagedImageKey,managed_image},lyrics::lrc::LrcLine};
#[derive(Default)] pub(super) struct FoliaView{source:Option<Arc<Vec<LrcLine>>>,style:Option<Style>,font:Option<Font>,seed:String,viewport:(f32,f32),lines:Arc<Vec<Line>>,shapes:HashMap<usize,Arc<Vec<gpui::ShapedLine>>>,last:Option<Instant>,pos:f64,source_pos:u64,accent_image:Option<usize>,accent:Option<gpui::Rgba>,diorama_planes:Vec<Plane>,diorama_geometry:Option<(usize,usize,Arc<[gpui::DioramaParticle]>)>,sonnet_cache:Option<(usize,Vec<Placement>)>,tempera_cache:Option<(usize,Arc<TemperaScene>)>}
#[derive(Clone)] struct GlyphDraw{line:usize,pose:Pose,rect:Bounds<Pixels>,glyph:usize}
impl FoliaView{
 pub fn reset(&mut self){*self=Self::default();}
 #[allow(clippy::too_many_arguments)]
 pub fn render(&mut self,style:Style,source:Option<Arc<Vec<LrcLine>>>,title:SharedString,artist:SharedString,art:Option<ManagedImageKey>,artwork_fallback:Option<Arc<gpui::RenderImage>>,epoch:u64,source_pos:u64,playing:bool,reduced:bool,timing:bool,translation:bool,energy:f32,seek:impl Fn(u64,&mut App)+'static,window:&mut Window,cx:&App)->AnyElement{
    let vp=window.viewport_size();let(w,h)=(vp.width.as_f32(),vp.height.as_f32());let mut font=window.text_style().font();font.family=meliora_ui_core::ui_font::family(cx);
    let seed=format!("{title} / {artist}");let same=match(&self.source,&source){(Some(a),Some(b))=>Arc::ptr_eq(a,b),(None,None)=>true,_=>false};if !same||self.style!=Some(style)||self.viewport!=(w,h)||self.font.as_ref()!=Some(&font)||self.seed!=seed{self.lines=Arc::new(source.as_ref().map_or_else(Vec::new,|l|folia_layout::compile(l,style,w,h,font.clone(),&seed,window)));self.source=source;self.style=Some(style);self.font=Some(font);self.seed=seed.clone();self.viewport=(w,h);self.shapes.clear();self.diorama_geometry=None;self.sonnet_cache=None;self.tempera_cache=None;self.diorama_planes=if style==Style::Diorama{diorama_layout::compile(self.lines.len(),&seed)}else{Vec::new()};}
    let now=Instant::now();let dt=self.last.map_or(0.,|t|now.saturating_duration_since(t).as_secs_f64().min(0.25));self.last=Some(now);
    if source_pos!=self.source_pos||!playing||reduced||style==Style::Still{self.pos=source_pos as f64;}else{self.pos=(self.pos+dt*1000.).min(source_pos as f64+250.);}self.source_pos=source_pos;
    if playing&&!reduced&&style!=Style::Still{window.request_animation_frame();}
    let Some(active)=folia_layout::current(&self.lines,self.pos)else{self.shapes.clear();return div().absolute().inset_0().flex().flex_col().justify_center().items_center().gap(px(16.)).child(div().max_w(px(w*0.8)).text_center().text_size(px(64f32.min(w*0.053))).font_weight(FontWeight::BOLD).text_color(gpui::rgb(0xf5f2ed)).child(title)).child(div().max_w(px(w*0.8)).text_center().text_size(px(18.)).text_color(gpui::rgba(0xffffffbf)).child(artist)).into_any_element();};
    if matches!(style,Style::Claddagh|Style::Diorama){
        let id=artwork_fallback.as_ref().map(|image|image.id.0);
        if self.accent_image!=id||self.accent.is_none(){self.accent_image=id;self.accent=Some(artwork_fallback.as_ref().map_or_else(orbit_layout::neutral,|image|orbit_layout::artwork_accent(image)));}
    }
    let accent=self.accent.unwrap_or_else(orbit_layout::neutral);
    let orbit=(style==Style::Claddagh).then(||OrbitFrame::new(&self.lines,active,self.pos,w,h,energy,accent,reduced,timing));
    let diorama=(style==Style::Diorama).then(||{
        let camera=diorama_layout::camera(&self.lines,&self.diorama_planes,&seed,active,self.pos,w,h,reduced,timing);
        let first=active.saturating_sub(2);let last=(active+4).min(self.lines.len()-1);
        if self.diorama_geometry.as_ref().is_none_or(|(a,b,_)|*a!=first||*b!=last){
            let points=diorama_layout::particles(&self.lines,&self.diorama_planes,&seed,active);
            let geometry:Arc<[gpui::DioramaParticle]>=points.into_iter().map(|p|gpui::DioramaParticle{
                offset:[p.offset[0],p.offset[1],p.offset[2],p.phase],anchor:[p.anchor[0],p.anchor[1],p.anchor[2],p.color]
            }).collect::<Vec<_>>().into();
            self.diorama_geometry=Some((first,last,geometry));
        }
        let params=gpui::DioramaParams{camera:camera.rows(),viewport:[w,h,camera.focal,(self.pos/1000.)as f32],
            controls:[energy,if reduced{0.}else{1.},camera.distance,1.],accent:[accent.red,accent.green,accent.blue,1.],
            focus_rect:diorama_layout::focus_rect(&self.lines[active],self.diorama_planes[active],camera),origin:[0.;4],clip:[0.;4]};
        (camera,self.diorama_geometry.as_ref().unwrap().2.clone(),params)
    });
    let sonnet_shot=(style==Style::Sonnet).then(||sonnet_layout::shot(&seed,active));
    let sonnet_progress=((self.pos-self.lines[active].start)/(self.lines[active].end-self.lines[active].start).max(100.)).clamp(0.,1.)as f32;
    if let Some(shot)=sonnet_shot {
        if self.sonnet_cache.as_ref().is_none_or(|(i,_)|*i!=active) {
            self.sonnet_cache=Some((active,sonnet_layout::placements(&self.lines[active],shot,&title,w,h)));
        }
    }
    let tempera=(style==Style::Tempera).then(||{
        if self.tempera_cache.as_ref().is_none_or(|(i,_)|*i!=active){
            self.tempera_cache=Some((active,Arc::new(TemperaScene::new(&seed,active,w,h))));
        }
        let scene=self.tempera_cache.as_ref().unwrap().1.clone();
        let start=self.lines[active].start;let end=self.lines.get(active+1).map_or(start+5000.,|line|line.start);
        (scene,start,end)
    });
    let (before,after)=style.window();let range=active.saturating_sub(before)..(active+after+1).min(self.lines.len());self.shapes.retain(|i,_|range.contains(i));let mut draws=Vec::new();
    let mut bubbles=Vec::new();let mut avatars=Vec::new();let mut rules=Vec::new();let mut visible_shapes=HashMap::new();
    for i in range{if (sonnet_shot.is_some()||tempera.is_some())&&i!=active{continue;}let line=&self.lines[i];if line.text.trim().is_empty(){continue;}let shapes=self.shapes.entry(i).or_insert_with(||Arc::new(line.letters.iter().map(|g|{let mut font=line.font.clone();if style==Style::Tilt&&g.row%2==1{font.style=gpui::FontStyle::Italic;}folia_layout::shape(window,g.text.clone(),&font,line.font_size,0.)}).collect())).clone();visible_shapes.insert(i,shapes);
        if style==Style::Cappella{let(x,y,right)=folia_layout::bubble(&self.lines,i,active,self.pos,w,h,reduced);bubbles.push((Bounds::new(point(px(x),px(y)),size(px(line.w+32.),px(line.h+26.))),right));let ax=if right{x+16.+line.w+26.}else{x+16.-line.font_size*0.85-26.};let sz=line.font_size*0.85;let rise=if reduced{1.}else{1.-(1.-((self.pos-line.start)/500.).clamp(0.,1.)as f32).powi(3)};avatars.push((i,ax,y+13.-(1.-rise)*34.,sz));}
        let orbit_line=orbit.as_ref().map(|f|f.line(i,line));
        for (gi,g) in line.letters.iter().enumerate(){
            if style==Style::Partita && (gi==0||line.letters[gi-1].row!=g.row){
                let(x,y,width,alpha)=folia_layout::row_rule(line,g,i==active,self.pos,w,h,timing);
                if alpha>0.001{rules.push((Bounds::new(point(px(x),px(y)),size(px(width),px(1.))),alpha));}
            }
            let pose=if let Some((camera,_,_))=&diorama{
                let Some(p)=diorama_layout::pose(line,g,self.diorama_planes[i],*camera,i==active,self.pos,timing,reduced,accent)else{continue;};
                Pose{x:p.x,y:p.y,scale:p.scale,alpha:p.alpha,blur:p.blur,rotation:p.rotation,light:p.light,ghost:p.ghost,ghost_scale:p.ghost_scale,depth:p.depth,yaw:p.yaw,pitch:p.pitch,ghost_lift:p.lift,color:p.color.into_color()}
            }else if let Some((scene,_,_))=&tempera{
                tempera_scene::pose(line,g,scene.profile,i==active,self.pos,w,h,reduced,timing)
            }else if let Some(shot)=sonnet_shot{
                sonnet_layout::pose(line,g,&self.sonnet_cache.as_ref().unwrap().1,shot,i==active,self.pos,w,h,reduced,timing)
            }else{orbit_line.as_ref().map_or_else(||folia_layout::pose(&self.lines,i,g,style,active,self.pos,w,h,&seed,reduced,timing),|frame|frame.pose(line,g))};
            if pose.alpha<=0.001{continue;}let gw=g.w+2.;let gh=line.font_size*1.5;let rect=Bounds::new(point(px(pose.x+gw*(1.-pose.scale)/2.),px(pose.y+gh*(1.-pose.scale)/2.)),size(px(gw*pose.scale),px(gh*pose.scale)));if !affine_bounds(rect,node_matrix(pose)).dilate(px(pose.blur*2.)).intersects(&Bounds::new(point(px(0.),px(0.)),size(px(w),px(h)))){continue;}draws.push(GlyphDraw{line:i,pose,rect,glyph:gi});}
    }
    if orbit.is_some()||diorama.is_some(){draws.sort_by(|a,b|a.pose.depth.total_cmp(&b.pose.depth));}
    let orbit_accent=self.accent.unwrap_or_else(orbit_layout::neutral);
    let lines=self.lines.clone();let taps:Vec<_>=draws.iter().filter(|g|g.pose.alpha>0.2).map(|g|(g.rect,node_matrix(g.pose),lines[g.line].start as u64)).collect();
    let clock_position=self.pos;
    let scene=canvas(|_,_,_|(),move|bounds,_,window,_|{
        if let Some((_,geometry,params))=&diorama{window.paint_diorama(bounds,geometry.clone(),*params);}
        if let Some((scene,start,end))=&tempera{scene.paint(clock_position,*start,*end,w,h,reduced,window);}
        if let Some(shot)=sonnet_shot {paint_sonnet(w,h,shot,sonnet_progress,reduced,window);}
        if style==Style::Pendolo {paint_clock(w,h,clock_position,reduced,window);}
        if style==Style::Claddagh {paint_orbit_focus(w,h,energy,orbit_accent,reduced,window);}
        for (rect,right) in &bubbles {window.paint_quad(quad(*rect,Corners::all(px(16.)),gpui::rgba(if *right{0x557966f0}else{0x3a4556f0}),Edges::all(px(1.)),gpui::rgba(0xffffff20),gpui::BorderStyle::Solid));}
        for (rect,alpha) in &rules{window.paint_quad(quad(*rect,Corners::default(),gpui::rgba(0xbccddc00|(*alpha*255.).round()as u32),Edges::default(),gpui::rgba(0x00000000),gpui::BorderStyle::Solid));}
        for g in &draws{let l=&lines[g.line];let shape=&visible_shapes[&g.line][g.glyph];paint_letter(shape,l,g,style,reduced,window);}
    }).size_full();
    let mut root=div().id("folia-actual-stage").absolute().inset_0().child(scene).on_click(move|event,_,cx|{if matches!(event,gpui::ClickEvent::Keyboard(_)){return;}let p=event.position();if let Some((_,_,time))=taps.iter().rev().find(|(r,a,_)|affine_hit(*r,*a,p)){seek(*time,cx);}});
    for (i,x,y,s)in avatars{root=root.child(div().absolute().left(px(x)).top(px(y)).size(px(s)).rounded_full().overflow_hidden().relative().bg(gpui::rgb(0x8597a5)).flex().items_center().justify_center().when(artwork_fallback.is_none(),|d|d.child(crate::ui::components::icons::icon(crate::ui::components::icons::MUSIC).size(px((s*0.5).min(30.))).text_color(gpui::rgba(0xffffffe0)))).when_some(art.clone(),|d,key|d.child(div().absolute().inset_0().child(managed_image(("folia-avatar",epoch.wrapping_add(i as u64)),key).thumb_max(128).fallback_frame(artwork_fallback.clone()).size_full().object_fit(gpui::ObjectFit::Cover)))));}
    if translation{if let Some(text)=self.lines[active].translation.clone(){root=root.child(div().absolute().left(px(w*0.12)).w(px(w*0.76)).top(px(h*0.82)).text_center().text_size(px((h*0.026).clamp(14.,22.))).text_color(gpui::rgba(0xf0ece5bf)).child(text));}}
    root.into_any_element()
 }
}
/// Original Sonnet decorative print register, batched by line weight.
fn paint_sonnet(w:f32,h:f32,shot:usize,progress:f32,reduced:bool,window:&mut Window) {
    let enter=if reduced{1.}else{1.-(1.-(progress*5.).clamp(0.,1.)).powi(3)};
    let ink=gpui::rgba(0xd6cbb800|((75.*enter) as u32));
    let p=|x,y|point(px(x),px(y));
    let mut marks=gpui::PathBuilder::stroke(px(1.));
    for i in 0..4 {
        let (x,y)=(if i%2==1{w*0.91}else{w*0.09},if i/2==1{h*0.87}else{h*0.13});
        marks.move_to(p(x,y));marks.line_to(p(x+if i%2==1{-w*0.04}else{w*0.04},y));
        marks.move_to(p(x,y));marks.line_to(p(x,y+if i/2==1{-h*0.06}else{h*0.06}));
    }
    if let Ok(path)=marks.build(){window.paint_path(path,ink);}
    if matches!(shot,1|2|5){
        let radius=w.min(h)*0.35;let mut circle=gpui::PathBuilder::stroke(px(0.7));
        for k in 0..=100 {
            let a=k as f32*std::f32::consts::PI/50.+(if reduced{0.}else{progress*0.1})+(if shot==2{0.12}else{0.});
            let pos=p(w*0.5+a.cos()*radius,h*0.47+a.sin()*radius);
            if k==0{circle.move_to(pos);}else{circle.line_to(pos);}
        }
        if let Ok(path)=circle.build(){window.paint_path(path,gpui::rgba(0xdcd4bc22));}
    }else if matches!(shot,0|4){
        let mut rails=gpui::PathBuilder::stroke(px(0.8));
        for x in [w*0.23,w*0.77]{rails.move_to(p(x,h*0.14));rails.line_to(p(x,h*0.79));}
        if let Ok(path)=rails.build(){window.paint_path(path,ink);}
    }
}
/// Original Pendolo scale: 141 radial ticks, majors every fifth, one
/// moving hand. Batch the two stroke weights instead of a draw per tick.
fn paint_clock(w:f32,h:f32,position:f64,reduced:bool,window:&mut Window){
    let radius=w.min(h)*0.36;
    for major in [true,false] {
        let mut ticks=gpui::PathBuilder::stroke(px(if major{1.2}else{0.6}));
        for k in -70i32..=70 {
            if (k%5==0)!=major{continue;}
            let a=k as f32*std::f32::consts::PI/90.;let (sin,cos)=a.sin_cos();
            let inner=radius*(if major{0.91}else{0.96});
            ticks.move_to(point(px(cos*inner),px(h*0.47+sin*inner)));
            ticks.line_to(point(px(cos*radius),px(h*0.47+sin*radius)));
        }
        if let Ok(path)=ticks.build(){window.paint_path(path,gpui::rgba(if major{0xd2e1e841}else{0xd2e1e81e}));}
    }
    let angle=if reduced{0.}else{(position/1000.*2.).sin()as f32*0.08};
    let mut hand=gpui::PathBuilder::stroke(px(1.3));
    hand.move_to(point(px(0.),px(h*0.47)));
    hand.line_to(point(px(angle.cos()*radius*0.85),px(h*0.47+angle.sin()*radius*0.85)));
    if let Ok(path)=hand.build(){window.paint_path(path,gpui::rgba(0xdde1e637));}
}
/// The two fading ends use the exact original 80-segment opacity math.
/// Pair symmetrical segments and batch the opaque plateau into one stroke.
fn paint_orbit_focus(w:f32,h:f32,energy:f32,accent:gpui::Rgba,reduced:bool,window:&mut Window){
    let radius=orbit_layout::radius(w,energy);let(x,y)=orbit_layout::point(radius,0.);
    let center=(w/2.+x,h*0.47+y);let power=if reduced{0.}else{energy.clamp(0.,1.)};
    let extent=320f32.min(h*0.38)*(1.+power*power*0.7);
    let coord=|t:f32|{let v=(t-0.5)*extent/std::f32::consts::SQRT_2;point(px(center.0+v),px(center.1+v))};
    let ink=|alpha:f32|orbit_layout::color_mix(gpui::rgb(0xeee9e5),accent,(power*1.7).clamp(0.,1.),alpha);
    let width=px(2.2+power*0.8);
    for k in 0..19{
        let t=(k as f32+0.5)/80.;let a=(t/0.24).clamp(0.,1.);let fade=a*a*(3.-2.*a);
        let mut path=gpui::PathBuilder::stroke(width);
        path.move_to(coord(k as f32/80.));path.line_to(coord((k+1)as f32/80.));
        path.move_to(coord((79-k)as f32/80.));path.line_to(coord((80-k)as f32/80.));
        if let Ok(path)=path.build(){window.paint_path(path,ink((0.28+0.5*power)*fade));}
    }
    let mut center=gpui::PathBuilder::stroke(width);center.move_to(coord(19./80.));center.line_to(coord(61./80.));
    if let Ok(path)=center.build(){window.paint_path(path,ink(0.28+0.5*power));}
}
fn node_matrix(p:Pose)->[[f32;2];2]{
    let (sin,cos)=p.rotation.to_radians().sin_cos();
    let (sy,cy)=p.yaw.to_radians().sin_cos();let cp=p.pitch.to_radians().cos();let sp=p.pitch.to_radians().sin();
    [[cos*cy,cos*sy*sp-sin*cp],[sin*cy,sin*sy*sp+cos*cp]]
}
fn affine_bounds(rect:Bounds<Pixels>,m:[[f32;2];2])->Bounds<Pixels>{
    let w=rect.size.width*m[0][0].abs()+rect.size.height*m[0][1].abs();
    let h=rect.size.width*m[1][0].abs()+rect.size.height*m[1][1].abs();
    Bounds::new(point(rect.origin.x+(rect.size.width-w)/2.,rect.origin.y+(rect.size.height-h)/2.),size(w,h))
}
fn affine_hit(rect:Bounds<Pixels>,m:[[f32;2];2],pos:gpui::Point<Pixels>)->bool{
    let det=m[0][0]*m[1][1]-m[0][1]*m[1][0];if det.abs()<1e-8{return false;}
    let center=point(rect.origin.x+rect.size.width/2.,rect.origin.y+rect.size.height/2.);
    let x=pos.x-center.x;let y=pos.y-center.y;
    ((x*m[1][1]-y*m[0][1])/det).as_f32().abs()<=rect.size.width.as_f32()/2.
        &&((y*m[0][0]-x*m[1][0])/det).as_f32().abs()<=rect.size.height.as_f32()/2.
}
fn paint_letter(shape:&gpui::ShapedLine,line:&Line,draw:&GlyphDraw,style:Style,reduced:bool,window:&mut Window){
    let p=draw.pose;
    let m=node_matrix(p);let det=m[0][0]*m[1][1]-m[0][1]*m[1][0];if det.abs()<1e-8{return;}
    let angle=p.rotation.to_radians();
    let center=point(draw.rect.origin.x+draw.rect.size.width/2.,draw.rect.origin.y+draw.rect.size.height/2.);
    let raster=if p.scale>1.125{2.}else{1.};
    let baseline=(px(line.font_size*1.5)-shape.ascent-shape.descent)/2.+shape.ascent;
    let paint=|window:&mut Window,scale_factor:f32,opacity:f32,blur:f32,halo:bool,lift:f32|{
        let half_w=draw.rect.size.width*scale_factor/2.;
        let half_h=draw.rect.size.height*scale_factor/2.;
        let shifted=center+point(px(m[0][1]*lift*p.scale),px(m[1][1]*lift*p.scale));
        let origin=point(shifted.x-half_w*m[0][0]-half_h*m[0][1],shifted.y-half_w*m[1][0]-half_h*m[1][1]);
        let z=p.scale*scale_factor/raster;
        let geometry=[[m[0][0]*z,m[0][1]*z],[m[1][0]*z,m[1][1]*z]];
        let draw_glyphs=|window:&mut Window|{
            for run in &shape.runs{for glyph in &run.glyphs{
                let pos=point(glyph.position.x*raster,(baseline+glyph.position.y)*raster);
                if glyph.is_emoji{
                    if halo{continue;}
                    if blur>0.05{
                        let rect=affine_bounds(draw.rect,m).dilate(px(blur*2.+2.));
                        window.with_filter_layer(rect,Corners::default(),&[gpui::Filter::Blur(px(blur))],|window|{let _=window.paint_emoji(pos,run.font_id,glyph.id,px(line.font_size*raster));});
                    }else{let _=window.paint_emoji(pos,run.font_id,glyph.id,px(line.font_size*raster));}
                }else if halo {
                    // The original light is an exterior glow; keep it
                    // separate from full-body defocus so readable ink remains.
                    let r=px(8.*raster/(p.scale*scale_factor).max(0.01));
                    window.with_glyph_halo(r,px(0.),px(1.),p.light*(if style==Style::Claddagh{0.5}else{0.65}),true,|window|{let _=window.paint_glyph(pos,run.font_id,glyph.id,px(line.font_size*raster),p.color);});
                }else if blur>0.05{
                    window.with_glyph_defocus(px(blur*raster/(p.scale*scale_factor).max(0.01)),|window|{let _=window.paint_glyph(pos,run.font_id,glyph.id,px(line.font_size*raster),p.color);});
                }else{let _=window.paint_glyph(pos,run.font_id,glyph.id,px(line.font_size*raster),p.color);}
            }}
        };
        if p.yaw==0.&&p.pitch==0.{window.with_article_glyph_rotation(origin,z,angle,opacity,draw_glyphs);}
        else{window.with_article_glyph_affine(origin,geometry,opacity,draw_glyphs);}
    };
    if style==Style::Claddagh&&!reduced{
        let soft=(p.blur/2.).min(1.);
        let blur_alpha=soft.max(p.light*0.35);
        if p.light>0.01{paint(window,1.,p.alpha,0.,true,0.);}
        if blur_alpha>0.001{paint(window,1.,p.alpha*blur_alpha,p.blur.max(3.36),false,0.);}
        if soft<0.999{paint(window,1.,p.alpha*(1.-soft),0.,false,0.);}
    }else{
        if matches!(style,Style::Classic|Style::Cadenza)&&!reduced&&p.light>0.01{paint(window,1.,p.alpha,0.,true,0.);}
        paint(window,1.,p.alpha,p.blur,false,0.);
        if p.ghost>0.001{paint(window,p.ghost_scale,p.alpha*p.ghost,0.,false,p.ghost_lift);}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn rotated_hit_matches_the_actual_affine_node_instead_of_its_bounding_box(){
        let rect=Bounds::new(point(px(100.),px(100.)),size(px(100.),px(20.)));
        let (sin,cos)=45f32.to_radians().sin_cos();let m=[[cos,-sin],[sin,cos]];
        assert!(affine_hit(rect,m,point(px(150.),px(110.))));
        assert!(affine_hit(rect,m,point(px(180.),px(140.))));
        let aabb=affine_bounds(rect,m);
        let p=point(px(180.),px(80.));
        assert!(aabb.contains(&p));
        assert!(!affine_hit(rect,m,p));
    }
}
