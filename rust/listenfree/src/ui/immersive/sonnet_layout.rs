//! Original Sonnet flow placements from the owner's QML/C++ + pinned
//! Folia pure composition planner (71c5705, AGPL-3.0 notice retained).
//! Only group geometry consumed by FoliaScene is translated; no JS runtime.
use super::folia_layout::{Line, Letter, Pose};
use palette::IntoColor;
use std::f64::consts::{PI,FRAC_PI_4};

fn hash(s:&str)->u32{s.encode_utf16().fold(2166136261u32,|h,c|(h^u32::from(c)).wrapping_mul(16777619))}
fn sat(v:f64)->f64{v.clamp(0.,1.)}
fn smooth(v:f64)->f64{let t=sat(v);t*t*(3.-2.*t)}
pub(super) fn shot(seed:&str,line:usize)->usize{((hash(&format!("{seed}{}",line/3)).wrapping_add((line%3)as u32)&0x7fffffff)%7)as usize}
#[derive(Clone,Debug)]
struct Unit{group:usize,text:String,origin_x:f64,origin_y:f64,w:f64,h:f64,font:f64}
fn units(line:&Line)->Vec<Unit>{
    let mut units:Vec<Unit>=Vec::new();
    for g in &line.letters{
        if g.text.trim().is_empty(){continue;}
        if let Some(u)=units.last_mut().filter(|u|u.group==g.group){
            u.text.push_str(&g.text);u.w=f64::from(g.x+g.w)-u.origin_x;
        }else{units.push(Unit{group:g.group,text:g.text.to_string(),origin_x:g.x as f64,origin_y:g.y as f64,w:g.w as f64,h:line.font_size as f64*1.2,font:line.font_size as f64});}
    }
    units
}
#[derive(Clone,Debug)]
pub(super) struct Placement{pub group:usize,origin_x:f64,origin_y:f64,w:f64,h:f64,font_scale:f64,x:f64,y:f64,rotation:f64,hero:bool,semi:bool}
impl Placement{
    fn bounds(&self)->Rect{Rect::new(self.x,self.y,self.w,self.h)}
    fn scale(&mut self,s:f64){self.w*=s;self.h*=s;self.font_scale*=s;}
}
#[derive(Clone,Copy)]
struct Rect{left:f64,right:f64,top:f64,bottom:f64}
impl Rect{
    fn new(x:f64,y:f64,w:f64,h:f64)->Self{Self{left:x-w/2.,right:x+w/2.,top:y-h/2.,bottom:y+h/2.}}
    fn separation(self,b:Self)->f64{(self.left-b.right).max(b.left-self.right).max(self.top-b.bottom).max(b.top-self.bottom)}
}
#[derive(Clone,Copy)]
struct Context{hero:usize,width:f64,height:f64,flow:f64,stack:f64}
fn max_w(b:&[Placement])->f64{b.iter().map(|x|x.w).fold(0.,f64::max)}
fn max_h(b:&[Placement])->f64{b.iter().map(|x|x.h).fold(0.,f64::max)}
fn sum_w(b:&[Placement])->f64{b.iter().map(|x|x.w).sum()}
fn sum_h(b:&[Placement])->f64{b.iter().map(|x|x.h).sum()}
fn fit(boxes:&mut[Placement],c:Context,mut place:impl FnMut(&mut[Placement],f64)){
    let snapshot=boxes.to_vec();let half_w=c.width*0.48;let half_h=c.height*0.46;
    for scale in [1.,0.92,0.84,0.76,0.68,0.6,0.52]{
        for(b,original)in boxes.iter_mut().zip(&snapshot){b.w=original.w*scale;b.h=original.h*scale;b.font_scale=original.font_scale*scale;}
        place(boxes,scale);
        if boxes.iter().all(|b|b.x.abs()+b.w/2.<=half_w+0.5&&b.y.abs()+b.h/2.<=half_h+0.5){return;}
    }
}
fn quiet(boxes:&mut[Placement],c:Context,variant:usize){
    fit(boxes,c,|b,_|{
        let i=c.hero;b[i].x=0.;b[i].y=if variant==2||variant==3{0.}else{-c.height*0.1};
        let hero=b[i].clone();let safe=c.height*0.46;
        let step=max_w(b)+c.stack+if variant==3{70.}else{0.};
        let x_for=|q:&Placement,index:usize|match variant{1=>hero.x-hero.w/2.+q.w/2.,3=>hero.x+if index%2==0{35.}else{-35.},_=>hero.x};
        let mut col=0;let mut y=hero.y-hero.h/2.-c.stack;
        for n in (0..i).rev(){let q=&mut b[n];if y-q.h< -safe{col+=1;y=safe;}q.x=x_for(q,n)+col as f64*step;q.y=y-q.h/2.;y-=q.h+c.stack;}
        col=0;y=hero.y+hero.h/2.+c.stack;
        for(n,q)in b.iter_mut().enumerate().skip(i+1){if y+q.h>safe{col+=1;y=-safe;}q.x=x_for(q,n)-col as f64*step;q.y=y+q.h/2.;y+=q.h+c.stack;}
    });
}
fn ribbon(boxes:&mut[Placement],c:Context,variant:usize){
    fit(boxes,c,|b,_|{
        let i=c.hero;b[i].x=0.;b[i].y=0.;let hero=b[i].clone();
        let align=|q:&Placement,n:usize|match variant{1=>hero.y+hero.h/2.-q.h/2.,2=>hero.y-hero.h/2.+q.h/2.,_=>hero.y+if n%2==0{10.}else{-10.}};
        let mut x=hero.x-hero.w/2.-c.flow;
        for n in (0..i).rev(){let q=&mut b[n];q.x=x-q.w/2.;q.y=align(q,n);x-=q.w+c.flow;}
        x=hero.x+hero.w/2.+c.flow;
        for(n,q)in b.iter_mut().enumerate().skip(i+1){q.x=x+q.w/2.;q.y=align(q,n);x+=q.w+c.flow;}
    });
}
fn flow_words(b:&mut[Placement],indices:std::ops::Range<usize>,mut y:f64,c:Context,region:impl Fn(f64)->(f64,f64))->f64{
    let(mut left,mut right)=region(y);let mut x=left;let mut row_h=0f64;let nonempty=!indices.is_empty();
    for i in indices{let q=&mut b[i];if x>left&&x+q.w>right{y+=row_h+c.stack;(left,right)=region(y);x=left;row_h=0.;}q.x=x+q.w/2.;q.y=y+q.h/2.;x+=q.w+c.flow;row_h=row_h.max(q.h);}
    if nonempty{y+=row_h;}y
}
fn editorial(boxes:&mut[Placement],c:Context,variant:usize){
    fit(boxes,c,|b,_|{
        let i=c.hero;
        match variant{
            0=>{
                b[i].x=-c.width*0.15;b[i].y=0.;let hero=b[i].clone();
                let mut y=hero.y-hero.h/2.+c.stack*0.5;
                for q in &mut b[..i]{q.x=hero.x+hero.w/2.+c.flow+q.w/2.;q.y=y+q.h/2.;y+=q.h+c.stack;}
                y=hero.y-hero.h/2.+c.stack*0.5;
                for q in &mut b[i+1..]{q.x=hero.x-hero.w/2.-c.flow-q.w/2.;q.y=y+q.h/2.;y+=q.h+c.stack;}
            }
            1=>{
                let right=c.width*0.28;let safe=c.height*0.46;let step=max_w(b)+c.stack;let gaps=c.stack*(b.len()-1)as f64;
                if sum_h(b)*0.52+gaps<=safe*2.{let mut y=-(sum_h(b)+gaps)/2.;for q in b{q.x=right-q.w/2.;q.y=y+q.h/2.;y+=q.h+c.stack;}}
                else{let mut rail=0;let mut y=-safe;for q in b{if y+q.h>safe{rail+=1;y=-safe;}q.x=right-rail as f64*step-q.w/2.;q.y=y+q.h/2.;y+=q.h+c.stack;}}
            }
            2=>{
                b[i].x=0.;b[i].y=-c.height*0.25;let hero=b[i].clone();
                if i>0{let kicker_h=max_h(&b[..i]);let kicker_w=sum_w(&b[..i])+c.flow*(i-1)as f64;let kicker_y=hero.y-hero.h/2.-c.stack-kicker_h/2.;let mut x=hero.x-kicker_w/2.;
                    for q in &mut b[..i]{q.x=x+q.w/2.;q.y=kicker_y;x+=q.w+c.flow;}}
                let left=hero.x-hero.w*0.25-c.flow;let right=hero.x+hero.w*0.25+c.flow;let mut y=hero.y+hero.h/2.+c.stack;
                for pair in b[i+1..].chunks_mut(2){let h=max_h(pair);pair[0].x=left-pair[0].w/2.;pair[0].y=y+pair[0].h/2.;if pair.len()>1{pair[1].x=right+pair[1].w/2.;pair[1].y=y+pair[1].h/2.;}y+=h+c.stack;}
            }
            3=>{
                // Legacy adapter passes secondaryHeroIndex=0.
                b[i].x=0.;b[i].y=0.;let(l1,l2)=b.split_at_mut(1);let(h1,h2)=(max_h(l1),max_h(l2));
                let total=h1+c.stack+h2;let y1=-total/2.+h1/2.;let y2=y1+h1/2.+c.stack+h2/2.;
                let lay=|line:&mut[Placement],y:f64|{let width=sum_w(line)+c.flow*(line.len().saturating_sub(1))as f64;let mut x=-width/2.;for q in line{q.x=x+q.w/2.;q.y=y;x+=q.w+c.flow;}width};
                let w1=lay(l1,y1);let w2=lay(l2,y2);let offset=w1.max(w2)*0.12;for q in l1{q.x-=offset;}for q in l2{q.x+=offset;}
            }
            _=>{
                let hero_right=i==b.len()-1;let left=-c.width*0.40;let right=c.width*0.40;let mut y=-c.height*0.34;
                y=flow_words(b,0..i,y,c,|_|(left,right))+c.stack;
                let pillar=if hero_right{right-b[i].w}else{left};
                b[i].x=pillar+b[i].w/2.;b[i].y=y+b[i].h/2.;
                let bottom=y+b[i].h+c.stack;let beside_left=if hero_right{left}else{pillar+b[i].w+c.flow};
                let beside_right=if hero_right{pillar-c.flow}else{right};let n=b.len();
                let _=flow_words(b,i+1..n,y,c,|row|if row<bottom-0.5{(beside_left,beside_right)}else{(left,right)});
            }
        }
    });
}
fn collage(boxes:&mut[Placement],c:Context,variant:usize){
    for(i,b)in boxes.iter_mut().enumerate(){if i!=c.hero{if ((b.rotation/(PI/2.)).round()as i64%2).abs()==1{std::mem::swap(&mut b.w,&mut b.h);}b.rotation=0.;}}
    fit(boxes,c,|b,global|{
        let i=c.hero;b[i].x=0.;b[i].y=0.;let hero=b[i].clone();
        let base=hero.w.hypot(hero.h)/2.+c.stack;let count=b.len().saturating_sub(1).max(1)as f64;
        let mut placed=vec![hero.bounds()];let mut angle=FRAC_PI_4;let mut support=0;
        for(n,q)in b.iter_mut().enumerate(){if n==i{continue;}
            let mut radius=base+match variant{1=>(35.+support as f64/count*150.)*global,2=>if support%2==1{140.*global}else{50.*global},_=>(45.+((support*23)%90)as f64)*global};
            support+=1;let mut candidate=angle;let mut rect=Rect::new(0.,0.,0.,0.);let mut good=false;
            for ring in 0..14{if good{break;}for _ in 0..400{rect=Rect::new(candidate.cos()*radius,candidate.sin()*radius*0.65,q.w,q.h);
                if placed.iter().all(|r|r.separation(rect)>=c.flow){good=true;break;}candidate+=0.07;}
                if !good{radius+=(36.+ring as f64*12.)*global;}
            }
            angle=candidate+0.02;placed.push(rect);q.x=hero.x+candidate.cos()*radius;q.y=hero.y+candidate.sin()*radius*0.65;
        }
    });
}
fn fill_column(b:&mut[Placement],hero:&Placement,c:Context)->f64{
    if b.is_empty(){return 0.;}let available=(c.height*0.46-hero.h/2.-c.stack).max(0.);if available<=0.{return 0.;}
    let gaps=c.stack*(b.len()-1)as f64;let content=sum_h(b);let target=available*0.72;
    if content+gaps<target{let boost=((target-gaps)/content.max(1.)).min(2.2);for q in b.iter_mut(){let cap=boost.min(hero.font_scale*0.6/q.font_scale);if cap>1.05{q.scale(cap);}}}
    if b.len()<2{return 0.;}let pitch=(available*0.95-sum_h(b))/(b.len()-1)as f64;(pitch-c.stack).clamp(0.,c.stack*2.)
}
fn cross(boxes:&mut[Placement],c:Context){
    let i=c.hero;let top=i/2;let right_count=(boxes.len()-1-i).div_ceil(2);
    fit(boxes,c,|b,_|{
        b[i].x=0.;b[i].y=0.;let hero=b[i].clone();
        let top_stretch=fill_column(&mut b[..top],&hero,c);let bottom_stretch=fill_column(&mut b[i+right_count+1..],&hero,c);
        let mut x=hero.x-hero.w/2.-c.stack;for n in(top..i).rev(){let q=&mut b[n];q.x=x-q.w/2.;q.y=hero.y+if n%2==0{10.}else{-10.};x-=q.w+c.flow;}
        let mut y=hero.y-hero.h/2.-c.stack;for n in(0..top).rev(){let q=&mut b[n];q.x=hero.x+if n%2==0{15.}else{-15.};q.y=y-q.h/2.;y-=q.h+c.stack+top_stretch;}
        x=hero.x+hero.w/2.+c.stack;for n in i+1..=i+right_count{let q=&mut b[n];q.x=x+q.w/2.;q.y=hero.y+if n%2==0{10.}else{-10.};x+=q.w+c.flow;}
        y=hero.y+hero.h/2.+c.stack;for(n,q)in b.iter_mut().enumerate().skip(i+right_count+1){q.x=hero.x+if n%2==0{15.}else{-15.};q.y=y+q.h/2.;y+=q.h+c.stack+bottom_stretch;}
    });
}

#[derive(Clone,Copy)]
struct FlowRect{u:f64,v:f64,us:f64,vs:f64}
#[derive(Clone,Copy)]
struct FlowPlacement{index:usize,rect:FlowRect,scale:f64}
enum Item{Group(std::ops::Range<usize>),Zone(usize)}
fn partition(b:&[Placement])->Vec<Item>{let mut out=Vec::new();let mut start=0;for(i,q)in b.iter().enumerate(){if q.hero||q.semi{if start<i{out.push(Item::Group(start..i));}out.push(Item::Zone(i));start=i+1;}}if start<b.len(){out.push(Item::Group(start..b.len()));}out}
fn flow_attempt(b:&[Placement],u:f64,v:f64,vertical:bool,scale:f64,chip:f64,line_gap:f64,seed:usize)->(Vec<FlowPlacement>,f64){
    let items=partition(b);let mut placed=Vec::new();let mut floats:Vec<(f64,f64)>=Vec::new();let mut cursor=0f64;let mut end_side=(seed>>1)&1==1;
    let measure=|q:&Placement|if vertical{(q.h*scale,q.w*scale)}else{(q.w*scale,q.h*scale)};
    for(item_idx,item)in items.iter().enumerate(){
        floats.retain(|f|f.1>cursor);
        match item{
            Item::Group(indices)=>{
                let reserved=floats.iter().map(|f|f.0).sum::<f64>();let capacity=(u-reserved).max(chip*2.);
                let mut row:Vec<(usize,f64,f64,f64)>=Vec::new();let mut used=0.;
                let flush=|row:&mut Vec<(usize,f64,f64,f64)>,used:&mut f64,cursor:&mut f64,floats:&mut Vec<(f64,f64)>,placed:&mut Vec<FlowPlacement>|{
                    if row.is_empty(){return;}
                    let row_v=row.iter().map(|q|q.2*q.3).fold(0.,f64::max);
                    let leftover=capacity-*used;let spread=if row.len()>1&&leftover>0.{(leftover/(row.len()-1)as f64).min(chip*2.5)}else{0.};
                    let mut x=reserved;for (i,us,vs,shrink)in row.iter().copied(){placed.push(FlowPlacement{index:i,rect:FlowRect{u:x,v:*cursor,us:us*shrink,vs:vs*shrink},scale:b[i].font_scale*scale*shrink});x+=us*shrink+chip+spread;}
                    *cursor+=row_v+line_gap;floats.retain(|f|f.1>*cursor);row.clear();*used=0.;
                };
                for i in indices.clone(){let(us,vs)=measure(&b[i]);let needed=used+(if row.is_empty(){0.}else{chip})+us;
                    if needed>capacity&&!row.is_empty(){flush(&mut row,&mut used,&mut cursor,&mut floats,&mut placed);}
                    if us>capacity{let shrink=(capacity/us).max(0.5);used=0.;row.push((i,us,vs,shrink));flush(&mut row,&mut used,&mut cursor,&mut floats,&mut placed);continue;}
                    used+=(if row.is_empty(){0.}else{chip})+us;row.push((i,us,vs,1.));
                }
                flush(&mut row,&mut used,&mut cursor,&mut floats,&mut placed);
            }
            Item::Zone(i)=>{
                cursor=floats.iter().map(|f|f.1).fold(cursor,f64::max);floats.clear();
                let(us,vs)=measure(&b[*i]);let followed=matches!(items.get(item_idx+1),Some(Item::Group(_)));
                let shrink=1f64.min(u*(if followed{0.62}else{0.9})/us.max(0.01)).min(v*0.66/vs.max(0.01));let(us,vs)=(us*shrink,vs*shrink);
                let x=if items.len()==1{(u-us)/2.}else if followed{0.}else if end_side{u-us}else{0.};
                placed.push(FlowPlacement{index:*i,rect:FlowRect{u:x,v:cursor,us,vs},scale:b[*i].font_scale*scale*shrink});
                if followed{floats.push((us+chip,cursor+vs+line_gap));}else{cursor+=vs+line_gap;end_side=!end_side;}
            }
        }
    }
    let total=placed.iter().map(|p|p.rect.v+p.rect.vs).fold(0.,f64::max);(placed,total)
}
fn poster(boxes:&mut[Placement],c:Context,seed:usize){
    let canvas_x=-c.width*0.42;let canvas_y=-c.height*0.40;let cw=c.width*0.84;let ch=c.height*0.80;
    let vertical=seed%2!=0;let(u,v)=if vertical{(ch,cw)}else{(cw,ch)};
    let mut attempt=flow_attempt(boxes,u,v,vertical,1.,c.flow,c.flow*1.15,seed);
    for scale in [0.92,0.84,0.76,0.68,0.6,0.52]{if attempt.1<=v+0.5{break;}attempt=flow_attempt(boxes,u,v,vertical,scale,c.flow,c.flow*1.15,seed);}
    if attempt.1>v{let scale=v/attempt.1;for p in &mut attempt.0{p.rect.u*=scale;p.rect.v*=scale;p.rect.us*=scale;p.rect.vs*=scale;p.scale*=scale;}attempt.1=v;}
    let shift=((v-attempt.1)/2.).max(0.);
    for p in attempt.0 {let r=p.rect;let y=r.v+shift;let (x,y,w,h)=if !vertical{(canvas_x+r.u,canvas_y+y,r.us,r.vs)}else{(canvas_x+cw-y-r.vs,canvas_y+r.u,r.vs,r.us)};
        let b=&mut boxes[p.index];b.font_scale=p.scale;b.x=x+w/2.;b.y=y+h/2.;b.w=w;b.h=h;b.rotation=0.;}
}
pub(super) fn placements(line:&Line,shot:usize,title:&str,w:f32,h:f32)->Vec<Placement>{
    placements_units(&units(line),shot,title,w,h)
}
fn placements_units(u:&[Unit],shot:usize,title:&str,w:f32,h:f32)->Vec<Placement>{
    if u.is_empty(){return Vec::new();}
    let hero=u.len()/2;let n=u.len();let mut b=u.iter().enumerate().map(|(i,u)|{let sem=n>3&&i==0;let hero=i==hero;let scale=if hero{1.65}else if sem{1.12}else{0.85};Placement{group:u.group,origin_x:u.origin_x,origin_y:u.origin_y,w:u.w*scale,h:u.h*scale,font_scale:scale,x:0.,y:0.,rotation:0.,hero,semi:sem}}).collect::<Vec<_>>();
    let flow=(u[0].font*0.35).clamp(16.,40.);let c=Context{hero,width:f64::from(w)*0.88,height:f64::from(h)*0.7,flow,stack:(flow*1.35).max(24.)};
    let hv=hash(&format!("{title}{}",u[0].text))as usize;let variant=hv%4;
    match shot{0=>editorial(&mut b,c,if n==1{0}else{hv%5}),1|4=>cross(&mut b,c),2=>collage(&mut b,c,variant%3),3=>ribbon(&mut b,c,variant%3),5=>poster(&mut b,c,variant),_=>quiet(&mut b,c,variant)}
    b
}
pub(super) fn pose(line:&Line,g:&Letter,b:&[Placement],shot:usize,active:bool,pos:f64,w:f32,h:f32,reduced:bool,timing:bool)->Pose{
    let timed=timing&&g.timed;let age=pos-if timed{g.start}else{line.start};
    let pulse=if timed{smooth((pos-g.start)/100.)*(1.-smooth((pos-g.end)/700.))}else{0.};
    let f=line.font_size as f64;let dir=if g.row%2==1{-1.}else{1.};
    let mut x=f64::from(g.x-line.w/2.);let mut y=f64::from(g.y-line.h/2.);let mut scale=1.;let mut angle=0.;
    let progress=sat((pos-line.start)/(line.end-line.start).max(100.));
    match shot {
        0=>{y=x*0.8;x=(g.row as f64-((line.h as f64/(f*1.2)).ceil()-1.)/2.)*f*1.4;}
        1=>{scale=1.28;x*=1.05;y*=1.05;}
        2=>{x+=dir*f*0.65;y+=(g.group as f64*1.7).sin()*f*0.3;angle=dir*6.;}
        3=>{let (s,c)=(-0.13f64).sin_cos();(x,y)=(x*c-y*s-(progress-0.5)*w as f64*0.12,x*s+y*c);angle=-7.45;}
        4=>y+=g.row as f64*f*0.15,
        5=>{scale=if g.row==0{1.3}else{0.86};x+=dir*f*0.85;y+=g.row as f64*f*0.3;}
        _=>{scale=0.85;y+=g.row as f64*f*0.1;}
    }
    if let Some(b)=b.iter().find(|b|b.group==g.group){
        scale=b.font_scale;let lx=(g.x as f64-b.origin_x)*scale-b.w/2.;let ly=(g.y as f64-b.origin_y)*scale-f*scale*0.6;
        let(s,c)=b.rotation.sin_cos();x=b.x+lx*c-ly*s;y=b.y+lx*s+ly*c;angle=b.rotation.to_degrees();
    }
    let enter=1.-2f64.powf(-10.*sat((age+100.)/480.));
    if !reduced{x+=(1.-enter)*dir*f*0.55;y+=(1.-enter)*f*0.4;scale*=1.+(1.-enter)*(if shot==1{0.7}else{0.12})+pulse*0.05;angle+=(1.-enter)*(g.r as f64-0.5)*28.;}
    Pose{x:w/2.+x as f32,y:h*0.47+y as f32,scale:scale as f32,alpha:if active{smooth((age+100.)/180.)as f32}else{0.},blur:0.,rotation:angle as f32,light:0.,ghost:0.,ghost_scale:1.,depth:0.,yaw:0.,pitch:0.,ghost_lift:0.,color:gpui::rgb(if g.group%3==0{0xe5bd92}else{0xf5f0e6}).into_color()}
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Golden group boxes generated by the unchanged original FoliaComposition.js
    /// at 800x600, 1260x800 and 2560x1600. Synthetic text, no personal lyrics.
    #[test]
    fn original_seven_shots_match_group_placements() {
        for line in include_str!("sonnet_golden.csv").lines() {
            let numbers:Vec<f64>=line.split(',').map(|v|v.parse().unwrap()).collect();
            let (w,n,k,shot)=(numbers[0] as f32,numbers[1] as usize,numbers[2] as usize,numbers[3] as usize);
            let h=if w==800.{600.}else if w==1260.{800.}else{1600.};
            let title=format!("Synthetic {k}");
            let units=(0..n).map(|i|Unit{group:i,text:format!("unit{i}"),origin_x:i as f64*120.,origin_y:0.,w:(32+(i*37+11)%140)as f64,h:60.,font:50.}).collect::<Vec<_>>();
            let actual=placements_units(&units,shot,&title,w,h);
            assert_eq!(actual.len(),n);
            assert_eq!(numbers.len(),4+n*6);
            for (i,b) in actual.iter().enumerate(){
                assert_eq!(b.group,i);
                for (j,v) in [b.x,b.y,b.w,b.h,b.font_scale,b.rotation].into_iter().enumerate() {
                    let want=numbers[4+i*6+j];
                    assert!((v-want).abs()<0.0001,"{w} {n} {k} shot {shot}, box {i} field {j}: {v} != {want}");
                }
            }
        }
    }
    #[test]
    fn word_entry_reduced_motion_and_box_cache_are_independent() {
        let mut line=Line{text:"AB".into(),translation:None,start:1000.,end:4000.,w:80.,h:60.,font:gpui::Font::default(),font_size:50.,letters:vec![
            Letter{text:"A".into(),x:0.,y:0.,w:40.,start:1000.,end:1900.,timed:true,group:0,row:0,ordinal:0,r:0.8,r2:0.5},
            Letter{text:"B".into(),x:40.,y:0.,w:40.,start:2000.,end:2800.,timed:true,group:0,row:0,ordinal:1,r:0.8,r2:0.5},
        ]};
        let b=placements(&line,1,"Synthetic",1000.,660.);
        assert_eq!(b.len(),1);
        let g=&line.letters[1];
        let start=pose(&line,g,&b,1,true,1800.,1000.,660.,false,true);
        let word=pose(&line,g,&b,1,true,2200.,1000.,660.,false,true);
        assert_eq!(start.alpha,0.);assert_eq!(word.alpha,1.);
        let still=pose(&line,g,&b,1,true,2200.,1000.,660.,true,true);
        let later=pose(&line,g,&b,1,true,2800.,1000.,660.,true,true);
        assert_eq!((still.x,still.y,still.scale,still.rotation),(later.x,later.y,later.scale,later.rotation));
        assert_eq!(pose(&line,g,&b,1,false,2200.,1000.,660.,false,true).alpha,0.);
        assert_eq!(pose(&line,g,&b,1,true,1500.,1000.,660.,false,false).alpha,1.);
        line.letters[1].group=1;
        assert_eq!(placements(&line,1,"Synthetic",1000.,660.).len(),2);
    }

}
