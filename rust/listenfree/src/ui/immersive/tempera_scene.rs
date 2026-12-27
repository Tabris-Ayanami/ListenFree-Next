//! Native Tempera record geometry and time transforms. Direct migration of the
//! owner's FoliaComposition and FoliaScene, with Folia 71c5705 AGPL-3.0 notice.
//! Only the active line's geometry is built; no intermediate UI framework.
use super::folia_layout::{Line,Letter,Pose};
use super::tempera_profiles::{Profile,PROFILES};
use palette::IntoColor;
use std::f64::consts::{PI,TAU,FRAC_PI_2,FRAC_PI_4};
use gpui::{Bounds,Pixels,Window,px,point,size};

type P=[f64;2];
type Segment=[f64;4];
type Poly=Vec<P>;
const PAPER:u32=0x202a32;
const INK:u32=0xebdac4;
const T1:u32=0x2f4651;
const T2:u32=0x5b6971;
const T3:u32=0x877565;
const T4:u32=0xd4bc9d;
fn hash(s:&str)->u32{s.encode_utf16().fold(2166136261u32,|h,c|(h^u32::from(c)).wrapping_mul(16777619))}
fn noise(seed:u32,index:usize,salt:u32)->f64{(seed.wrapping_add((index as u32).wrapping_add(1).wrapping_mul(97))^salt).wrapping_mul(2654435761)as f64/4294967296.}
pub(super) fn selected(seed:&str,line:usize)->(u32,Profile){let h=hash(&format!("{seed}:{line}"));(h,PROFILES[h as usize%PROFILES.len()])}
fn sat(v:f64)->f64{v.clamp(0.,1.)}
fn smooth(v:f64)->f64{let t=sat(v);t*t*(3.-2.*t)}
fn out(v:f64)->f64{1.-(1.-sat(v)).powi(3)}
fn cubic_coordinate(p1:f64,p2:f64,t:f64)->f64{3.*(1.-t)*(1.-t)*t*p1+3.*(1.-t)*t*t*p2+t*t*t}
fn ease(v:f64,x1:f64,y1:f64,x2:f64,y2:f64)->f64{
    let target=sat(v);if target==0.||target==1.{return target;}
    let(mut low,mut high,mut t)=(0.,1.,target);
    for _ in 0..12{if cubic_coordinate(x1,x2,t)<target{low=t;}else{high=t;}t=(low+high)/2.;}
    cubic_coordinate(y1,y2,t)
}
fn enter(v:f64)->f64{ease(v,0.22,1.,0.36,1.)}
fn in_out(v:f64)->f64{ease(v,0.62,0.,0.32,1.)}
fn rotate(p:P,a:f64)->P{let(s,c)=a.sin_cos();[p[0]*c-p[1]*s,p[0]*s+p[1]*c]}
fn rect(x:f64,y:f64,w:f64,h:f64)->Poly{vec![[x,y],[x+w,y],[x+w,y+h],[x,y+h]]}
fn diamond(x:f64,y:f64,rx:f64,ry:f64)->Poly{vec![[x,y-ry],[x+rx,y],[x,y+ry],[x-rx,y]]}
fn circle(x:f64,y:f64,r:f64,segments:usize)->Poly{let n=segments.max(6);(0..n).map(|i|{let a=i as f64/n as f64*TAU;[x+a.cos()*r,y+a.sin()*r]}).collect()}
fn center(poly:&[P])->P{let b=bounds(poly);[(b[0]+b[2])/2.,(b[1]+b[3])/2.]}
fn bounds(p:&[P])->[f64;4]{p.iter().fold([f64::INFINITY,f64::INFINITY,f64::NEG_INFINITY,f64::NEG_INFINITY],|b,v|[b[0].min(v[0]),b[1].min(v[1]),b[2].max(v[0]),b[3].max(v[1])])}
#[derive(Clone,Copy,Debug)]
struct Hatch{angle:f64,spacing:f64,width:f64}
fn hatch_spec(seed:u32,salt:u32,scale:f64)->Hatch{
    let angle=[-FRAC_PI_4,FRAC_PI_4,-PI/3.,PI/6.][(noise(seed,1,salt)*4.)as usize];
    let spacing=[9.,13.,18.][(noise(seed,2,salt)*3.)as usize]*scale;
    Hatch{angle,spacing,width:(spacing*(0.16+noise(seed,3,salt)*0.14)).max(0.8)}
}
fn clip_to_convex(p:&[P],a:P,d:P,span:f64)->Option<Segment>{
    let count=p.len();let centroid=p.iter().fold([0.,0.],|s,v|[s[0]+v[0]/count as f64,s[1]+v[1]/count as f64]);
    let(mut t_min,mut t_max)=(-span,span);
    for i in 0..count{let x=p[i];let y=p[(i+1)%count];let(mut nx,mut ny)=(y[1]-x[1],x[0]-y[0]);
        if nx*(centroid[0]-x[0])+ny*(centroid[1]-x[1])>0.{nx=-nx;ny=-ny;}
        let denom=nx*d[0]+ny*d[1];let num=nx*(a[0]-x[0])+ny*(a[1]-x[1]);
        if denom.abs()<1e-9{if num>0.{return None;}continue;}
        let t=-num/denom;if denom>0.{t_max=t_max.min(t);}else{t_min=t_min.max(t);}if t_min>t_max{return None;}
    }
    (t_max-t_min>=0.5).then(||[a[0]+d[0]*t_min,a[1]+d[1]*t_min,a[0]+d[0]*t_max,a[1]+d[1]*t_max])
}
fn hatch_lines(p:&[P],spec:Hatch,coverage:f64)->Vec<Segment>{
    if p.len()<3||spec.spacing<=0.{return vec![];}
    let b=bounds(p);let c=center(p);let diagonal=(b[2]-b[0]).hypot(b[3]-b[1]);if diagonal<=0.{return vec![];}
    let(s,co)=spec.angle.sin_cos();let steps=((diagonal/(spec.spacing*2.)).ceil()as i32+2).min(160);
    let coverage=sat(coverage);(-steps..=steps).filter_map(|i|{
        let o=i as f64*spec.spacing;let l=clip_to_convex(p,[c[0]-s*o,c[1]+co*o],[co,s],diagonal)?;
        let mid=[(l[0]+l[2])/2.,(l[1]+l[3])/2.];Some([mid[0]+(l[0]-mid[0])*coverage,mid[1]+(l[1]-mid[1])*coverage,mid[0]+(l[2]-mid[0])*coverage,mid[1]+(l[3]-mid[1])*coverage])
    }).collect()
}
#[derive(Clone,Debug)]
enum Shape {Polys(Vec<Poly>), Lines(Vec<Segment>), Polyline(Poly), Discs(Vec<[f64;3]>)}
#[derive(Clone,Debug)]
struct Record{shape:Shape,color:u32,alpha:f64,stroke:f64}
#[derive(Clone,Copy,Debug)]
struct Motion{delay:f64,span:f64,dx:f64,dy:f64,alpha:f64,drift:bool,grow:bool}
impl Default for Motion{fn default()->Self{Self{delay:0.,span:0.45,dx:0.,dy:0.,alpha:1.,drift:false,grow:false}}}
fn motion(delay:f64,span:f64,dx:f64,dy:f64)->Motion{Motion{delay,span,dx,dy,..Default::default()}}
#[derive(Clone,Copy,Debug)]
struct Parent{angle:f64,pos:P}
#[derive(Clone,Debug)]
struct Node{records:Vec<Record>,pivot:P,position:P,rotation:f64,parent:Option<Parent>,motion:Motion,phase:f64}
fn node(record:Record)->Node{Node{records:vec![record],pivot:[0.,0.],position:[0.,0.],rotation:0.,parent:None,motion:Motion::default(),phase:0.}}
fn fill(p:Poly,color:u32,alpha:f64)->Node{node(Record{shape:Shape::Polys(vec![p]),color,alpha,stroke:0.})}
fn fill_holes(p:Poly,holes:Vec<Poly>,color:u32,alpha:f64)->Node{let mut v=vec![p];v.extend(holes.into_iter().filter(|h|h.len()>=3));node(Record{shape:Shape::Polys(v),color,alpha,stroke:0.})}
fn outline(p:Poly,color:u32,width:f64,alpha:f64)->Node{node(Record{shape:Shape::Polys(vec![p]),color,alpha,stroke:width})}
fn lines(p:Vec<Segment>,color:u32,width:f64,alpha:f64)->Node{node(Record{shape:Shape::Lines(p),color,alpha,stroke:width})}
fn polyline(p:Poly,color:u32,width:f64,alpha:f64)->Node{node(Record{shape:Shape::Polyline(p),color,alpha,stroke:width})}
fn discs(p:Vec<[f64;3]>,color:u32,width:f64,alpha:f64)->Node{
    let bounds=p.iter().fold([f64::INFINITY,f64::INFINITY,f64::NEG_INFINITY,f64::NEG_INFINITY],|b,a|[b[0].min(a[0]-a[2]),b[1].min(a[1]-a[2]),b[2].max(a[0]+a[2]),b[3].max(a[1]+a[2])]);
    let c=if p.is_empty(){[0.,0.]}else{[(bounds[0]+bounds[2])/2.,(bounds[1]+bounds[3])/2.]};
    let mut n=node(Record{shape:Shape::Discs(p),color,alpha,stroke:width});n.pivot=c;n.position=c;n
}
fn hatch(p:&[P],spec:Hatch,color:u32,alpha:f64)->Node{let mut n=lines(hatch_lines(p,spec,1.),color,spec.width,alpha);let c=center(p);n.pivot=c;n.position=c;n}
fn diamonds(x:f64,y:f64,rx:f64,ry:f64,rings:usize,color:u32,alpha:f64)->Node{
    let mut n=outline(diamond(x,y,rx,ry),color,3.5,alpha);
    for ring in 1..rings.max(1){let shrink=1.-ring as f64*0.22;n.records.push(Record{shape:Shape::Polys(vec![diamond(x,y,rx*shrink,ry*shrink)]),color,alpha,stroke:if ring%2==0{3.5}else{1.4}});}
    n.position=[x,y];n.pivot=n.position;n
}
struct Composition{w:f64,h:f64,seed:u32,bleed:f64,carry:f64,nodes:Vec<Node>}
impl Composition{
    fn new(w:f64,h:f64,seed:u32)->Self{let m=w.max(h);Self{w,h,seed,bleed:m*0.17,carry:m*0.09,nodes:vec![]}}
    fn add(&mut self,mut n:Node,m:Motion){n.motion=m;n.phase=noise(self.seed,self.nodes.len(),173)*TAU;self.nodes.push(n);}
    fn full(&self)->Poly{rect(-self.bleed,-self.bleed,self.w+2.*self.bleed,self.h+2.*self.bleed)}
    fn decor(&mut self){let x=self.w*if noise(self.seed,61,7)>0.5{0.14}else{0.86};let y=self.h*if noise(self.seed,63,7)>0.5{0.18}else{0.82};self.add(diamonds(x,y,34.,34.,3,T4,0.8),Motion{delay:0.34,drift:true,..Default::default()});}
}
#[derive(Clone,Copy,Debug)]
struct Frame{x:f64,y:f64,angle:f64,sx:f64,sy:f64,alpha:f64}
fn frame(n:&Node,carry:f64,time:f64,start:f64,end:f64)->Frame{
    let duration=(end-start).max(0.2);let creep=in_out((time-start)/duration)*carry*0.35;let budget=duration.max(0.5);
    let delay=(duration*n.motion.delay).clamp(0.,1.4);let span=(duration*n.motion.span).clamp(0.7,2.6);let compress=(budget/(delay+span)).min(1.);
    let a=enter((time-start-delay*compress)/(span*compress));let behind=(1.-a)*carry-creep;let flow=FRAC_PI_2+0.12;
    let x=n.position[0]+n.motion.dx*(1.-a)-flow.cos()*behind;
    let y=n.position[1]+n.motion.dy*(1.-a)-flow.sin()*behind;
    let float=if n.motion.drift{1.+(time*0.5+n.phase).sin()*0.02}else{1.};
    let sx=if n.motion.grow{a.max(0.0001)*float}else{float};let sy=float;
    let angle=if n.motion.drift{(time*0.33+n.phase).sin()*0.012}else{n.rotation};
    let p=rotate([n.pivot[0]*sx,n.pivot[1]*sy],angle);
    let(mut x,mut y,mut angle)=(x-p[0],y-p[1],angle);
    if let Some(parent)=n.parent{let p=rotate([x,y],parent.angle);x=p[0]+parent.pos[0];y=p[1]+parent.pos[1];angle+=parent.angle;}
    Frame{x,y,angle,sx,sy,alpha:n.motion.alpha*a*0.67}
}
pub(super) fn pose(line:&Line,g:&Letter,profile:Profile,active:bool,pos:f64,w:f32,h:f32,reduced:bool,timing:bool)->Pose{
    let timed=timing&&g.timed;let p=sat((pos-line.start)/(line.end-line.start).max(100.));let age=pos-if timed{g.start}else{line.start};
    let pulse=if timed{smooth((pos-g.start)/100.)*(1.-smooth((pos-g.end)/700.))}else{0.};
    let [mut x,mut y]=rotate([f64::from(g.x-line.w/2.),f64::from(g.y-line.h/2.)],profile.rotation);
    x+=(profile.center_x-0.5)*w as f64;y+=(profile.center_y-0.47)*h as f64;
    let enter_style=g.group%7;let f=line.font_size as f64;let mut angle=profile.rotation.to_degrees();let mut scale=1.;let mut ghost=0.;let mut lift=0.;
    if !reduced {
        y-=profile.camera_travel*h as f64*p*0.3;
        let travel=1.-out(age/(line.end-if timed{g.start}else{line.start}).clamp(400.,2400.));
        let release=smooth((pos-if timed{g.end}else{line.end})/(line.end-g.end).max(300.));
        let(dx,dy)=match enter_style{0=>(0.7,0.7),1=>(-1.,0.12),2=>(1.,-0.12),3=>(0.12,-1.),4=>(-0.12,1.),5=>{angle+=travel*54.;(0.6,0.6)},_=>{scale*=1.+travel*0.7;(0.,0.)}};
        x+=dx*f*0.8*travel+f64::from(g.x-line.w/2.)*release*0.055;y+=dy*f*0.8*travel;
        scale*=1.+pulse*0.05;ghost=if enter_style==6{0.}else{0.24*travel*smooth(age/120.)};lift=-dy*f*0.10*travel;
    }
    Pose{x:w/2.+x as f32,y:h*0.47+y as f32,scale:scale as f32,alpha:if active{smooth(age/(550f64.min((line.end-line.start).max(100.)*0.2)))as f32}else{0.},blur:0.,rotation:angle as f32,light:0.,ghost:ghost as f32,ghost_scale:1.,depth:0.,yaw:0.,pitch:0.,ghost_lift:lift as f32,color:gpui::rgb(0xf7f1e7).into_color()}
}
type Panel=(Poly,u32,f64,f64);
fn panels(c:&mut Composition,panels:Vec<Panel>,hatch_index:usize){
    let spec=hatch_spec(c.seed,5,1.);
    for(i,(p,t,dx,dy))in panels.into_iter().enumerate(){let d=i as f64*0.05;
        c.add(fill(p.clone(),t,0.96),motion(d,0.5,dx,dy));
        if i==hatch_index{c.add(hatch(&p,spec,T4,0.5),Motion{grow:true,..motion(d+0.06,0.5,0.,0.)});}
    }
}
fn seam(c:&mut Composition,p:Poly,delay:f64){c.add(fill(p,INK,0.85),motion(delay,0.5,0.,0.));}
/// The thirteen split compositions, preserving original panel geometry,
/// hatch membership, seeded variation, motion and paint order.
fn split(c:&mut Composition,name:&str)->bool{
    let(w,h,b,s)=(c.w,c.h,c.bleed,c.seed);let ww=w+2.*b;let hh=h+2.*b;
    let r=rect;let p=|x,y,wi,he,t,dx,dy|(rect(x,y,wi,he),t,dx,dy);
    match name{
        "duo-split"=>{
            let horizontal=noise(s,1,3)>0.5;
            let parts=if horizontal{vec![p(-b,-b,ww,h*0.52+b,T1,0.,-h*0.55),p(-b,h*0.52,ww,h*0.48+b,T3,0.,h*0.55)]}
                else{vec![p(-b,-b,w*0.5+b,hh,T1,-w*0.5,0.),p(w*0.5,-b,w*0.5+b,hh,T3,w*0.5,0.)]};
            panels(c,parts,0);seam(c,if horizontal{r(-b,h*0.52-1.5,ww,3.)}else{r(w*0.5-1.5,-b,3.,hh)},0.16);
        }
        "quad-split"|"checker-quad"|"corner-quad"=>{
            let(x,y,tones,offsets,hi)=match name{
                "quad-split"=>(w*(0.42+noise(s,2,7)*0.16),h*(0.42+noise(s,3,11)*0.16),[T1,T4,T3,T2],[[-w*0.3,-h*0.3],[w*0.3,-h*0.3],[-w*0.3,h*0.3],[w*0.3,h*0.3]],3),
                "checker-quad"=>(w*0.5,h*0.5,[T4,T1,T1,T4],[[0.,-h*0.35],[0.,-h*0.35],[0.,h*0.35],[0.,h*0.35]],1),
                _=>(w*(0.6+noise(s,9,31)*0.12),h*(0.62+noise(s,10,37)*0.1),[T2,T4,T1,T3],[[0.,-h*0.25],[w*0.25,0.],[-w*0.25,0.],[0.,h*0.25]],0)
            };
            let boxes=[r(-b,-b,x+b,y+b),r(x,-b,w-x+b,y+b),r(-b,y,x+b,h-y+b),r(x,y,w-x+b,h-y+b)];
            panels(c,boxes.into_iter().enumerate().map(|(i,p)|(p,tones[i],offsets[i][0],offsets[i][1])).collect(),hi);
            if name=="quad-split"{seam(c,r(x-1.5,-b,3.,hh),0.2);seam(c,r(-b,y-1.5,ww,3.),0.24);}
        }
        "tri-column"=>{
            let e=w*(0.26+noise(s,4,13)*0.06);panels(c,vec![p(-b,-b,e+b,hh,T1,-w*0.25,0.),p(e,-b,w-2.*e,hh,T4,0.,-h*0.3),p(w-e,-b,e+b,hh,T1,w*0.25,0.)],0);
        }
        "thirds-stack"=>{
            let band=h*0.34;panels(c,vec![p(-b,-b,ww,band+b,T2,-w*0.2,0.),p(-b,band,ww,band,T4,w*0.2,0.),p(-b,band*2.,ww,h-band*2.+b,T1,-w*0.2,0.)],0);
        }
        "corner-wedge"=>{
            let left=noise(s,5,17)>0.5;let apex=w*if left{0.78}else{0.22};let edge=if left{-b}else{w+b};
            panels(c,vec![p(-b,-b,ww,hh,T1,0.,0.),(vec![[edge,-b],[apex,-b],[edge,h+b]],T4,if left{-w*0.4}else{w*0.4},0.)],1);
        }
        "diagonal-halves"=>{
            let lean=h*(0.2+noise(s,6,19)*0.3);
            panels(c,vec![(vec![[-b,-b],[w+b,-b],[w+b,lean],[-b,h-lean]],T2,0.,-h*0.4),
                (vec![[-b,h-lean],[w+b,lean],[w+b,h+b],[-b,h+b]],T4,0.,h*0.4)],1);
        }
        "cross-axis"=>{let x=w*0.11;let y=h*0.13;
            c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));c.add(fill(r((w-x)/2.,-b,x,hh),T4,0.95),motion(0.06,0.5,0.,-h*0.5));
            c.add(fill(r(-b,(h-y)/2.,ww,y),T3,0.95),motion(0.12,0.5,w*0.5,0.));
        }
        "offset-halves"=>{
            let step=h*(0.06+noise(s,7,23)*0.06);let x=w*0.48;
            panels(c,vec![p(-b,-b,x+b,h*0.5+step+b,T1,-w*0.3,0.),p(x,-b,w-x+b,h*0.5-step+b,T3,w*0.3,0.),
                p(-b,h*0.5+step,x+b,h*0.5-step+b,T4,-w*0.2,0.),p(x,h*0.5-step,w-x+b,h*0.5+step+b,T2,w*0.2,0.)],2);
        }
        "stair-blocks"=>{
            c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));for(i,t)in [T1,T2,T3,T4].into_iter().enumerate(){let i=i as f64;c.add(fill(r(w*(0.06+i*0.2),h*(0.1+i*0.16),w*0.3,h*0.34),t,0.94),motion(i*0.06,0.5,-w*0.2,h*0.12));}
        }
        "pillar-gap"=>{
            let gap=w*(0.26+noise(s,8,29)*0.08);let side=(w-gap)/2.;panels(c,vec![p(-b,-b,side+b,hh,T4,-w*0.3,0.),p(w-side,-b,side+b,hh,T4,w*0.3,0.)],1);
        }
        "sliver-stack"=>{
            let left=noise(s,11,41)>0.5;let slab=w*0.46;let x=if left{-b}else{w-slab};c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));
            let sliver=hh/9.;for i in (0..9).step_by(2){let i=i as f64;c.add(fill(r(x,-b+sliver*i,slab+b,sliver),T4,0.92),motion(i*0.02,0.5,if left{-w*0.2}else{w*0.2},0.));}
        }
        _=>return false,
    }
    true
}
#[derive(Clone,Copy)]
struct Mark{x:f64,y:f64,size:f64,rotation:f64}
fn marks(seed:u32,salt:u32,x:f64,y:f64,count:usize,spacing:f64,size:f64,angle:f64)->Vec<Mark>{
    let(s,c)=angle.sin_cos();(0..count).map(|i|{let dist=i as f64*spacing+(noise(seed,i,salt)-0.5)*spacing*0.16;
        Mark{x:x+c*dist,y:y+s*dist,size:size*(0.82+noise(seed,i,salt+3)*0.36),rotation:(noise(seed,i,salt+11)-0.5)*0.3}
    }).collect()
}
fn cross_marks(m:&[Mark],color:u32,width:f64,alpha:f64)->Node{
    let lines_vec=m.iter().flat_map(|m|{let(s,c)=(m.rotation+FRAC_PI_4).sin_cos();let(s,c)=(s*m.size,c*m.size);
        [[m.x-c,m.y-s,m.x+c,m.y+s],[m.x-s,m.y+c,m.x+s,m.y-c]]
    }).collect();lines(lines_vec,color,width,alpha)
}
fn square_marks(m:&[Mark],color:u32,alpha:f64)->Node{node(Record{shape:Shape::Polys(m.iter().map(|m|rect(m.x-m.size/2.,m.y-m.size/2.,m.size,m.size)).collect()),color,alpha,stroke:0.})}
fn wavy(seed:u32,salt:u32,x0:f64,x1:f64,y:f64,amplitude:f64,steps:usize)->Poly{
    let n=steps.max(2);(0..=n).map(|i|{let p=i as f64/n as f64;let wave=(p*TAU*1.5+noise(seed,0,salt)*TAU).sin();let jitter=(noise(seed,i,salt)-0.5)*amplitude*0.5;
        [x0+(x1-x0)*p,y+wave*amplitude+jitter]
    }).collect()
}
/// Nine original band and gradient compositions. The supplied original
/// palette has no gradient array; preserve its actual solid fill records.
fn band(c:&mut Composition,name:&str)->bool{
    let(w,h,b,s)=(c.w,c.h,c.bleed,c.seed);let ww=w+2.*b;let hh=h+2.*b;
    match name{
        "band-strip"=>{
            let y=h*0.37;let bh=h*0.3;
            c.add(fill(rect(-b,y,ww,bh),T3,0.96),motion(0.,0.55,-w*0.5,0.));
            c.add(lines(vec![[-b,y-10.,w+b,y-22.],[-b,y+bh+22.,w+b,y+bh+10.]],T4,1.4,0.75),Motion{delay:0.12,dx:w*0.25,..Default::default()});
            c.add(cross_marks(&marks(s,17,w*0.06,y-h*0.16,4,w*0.055,9.,0.),INK,2.,0.8),motion(0.2,0.5,0.,0.));
            c.add(square_marks(&marks(s,19,w*0.94,y+bh+h*0.06,3,h*0.05,6.,FRAC_PI_2),INK,0.75),Motion{delay:0.26,drift:true,..Default::default()});
        }
        "horizon-band"=>{
            let y=h*(0.5+noise(s,1,23)*0.12);let water=rect(-b,y,ww,h-y+b);
            c.add(fill(rect(-b,-b,ww,y+b),T1,0.94),motion(0.,0.55,0.,-h*0.3));
            c.add(fill(water.clone(),T3,0.95),motion(0.05,0.55,0.,h*0.3));
            c.add(hatch(&water,Hatch{angle:0.,..hatch_spec(s,29,1.)},T4,0.55),Motion{grow:true,..motion(0.1,0.55,0.,0.)});
            c.add(polyline(wavy(s,31,-b,w+b,y,h*0.012,30),INK,2.2,0.85),motion(0.16,0.5,0.,0.));
        }
        "deep-dive"=>{
            let bh=hh/4.;for(i,t)in [T1,T2,T3,T4].into_iter().enumerate(){let j=i as f64;let y=-b+bh*j;
                c.add(fill(rect(-b,y,ww,bh+1.),t,0.95),motion(j*0.06,0.55,0.,h*0.3));
                if i>0{c.add(polyline(wavy(s,37+i as u32,-b,w+b,y,h*0.008,24),PAPER,1.6,0.5),motion(j*0.06+0.05,0.5,0.,0.));}
            }
        }
        "tone-ramp"=>{
            let spec=hatch_spec(s,41,1.);c.add(fill(c.full(),T1,0.92),motion(0.,0.5,0.,0.));
            for i in 0..4{let i=i as f64;let cw=ww/4.;let p=rect(-b+cw*i,-b,cw,hh);
                c.add(hatch(&p,Hatch{spacing:spec.spacing*(1.6-i*0.32),..spec},T4,0.6),Motion{grow:true,..motion(i*0.06,0.55,0.,0.)});}
        }
        "double-band"=>{
            let slot=h*(0.2+noise(s,51,43)*0.08);let rail=h*0.3;let top=(h-slot)/2.-rail;
            c.add(fill(rect(-b,top,ww,rail),T3,0.95),motion(0.,0.55,-w*0.4,0.));
            c.add(fill(rect(-b,top+rail+slot,ww,rail),T4,0.95),motion(0.07,0.55,w*0.4,0.));
        }
        "tilt-band"=>{
            let lean=h*(0.14+noise(s,53,47)*0.14);let half=h*0.17;
            let p=vec![[-b,h/2.+lean-half],[w+b,h/2.-lean-half],[w+b,h/2.-lean+half],[-b,h/2.+lean+half]];
            c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));c.add(fill(p.clone(),T4,0.95),motion(0.06,0.55,-w*0.35,0.));
            c.add(hatch(&p,Hatch{angle:FRAC_PI_2,..hatch_spec(s,59,1.)},PAPER,0.3),Motion{grow:true,..motion(0.12,0.55,0.,0.)});
        }
        "edge-rails"=>{
            let rail=h*(0.16+noise(s,61,53)*0.06);
            c.add(fill(rect(-b,-b,ww,rail+b),T3,0.94),motion(0.,0.55,0.,-h*0.2));
            c.add(fill(rect(-b,h-rail,ww,rail+b),T3,0.94),motion(0.06,0.55,0.,h*0.2));
            c.add(lines(vec![[-b,rail+8.,w+b,rail+8.],[-b,h-rail-8.,w+b,h-rail-8.]],T4,1.2,0.6),motion(0.16,0.5,w*0.2,0.));
        }
        "gradient-wall"=>{
            let spec=hatch_spec(s,67,1.);let downward=noise(s,71,59)>0.5;
            c.add(fill(c.full(),T2,0.94),motion(0.,0.5,0.,0.));let bh=h/5.;
            for i in 0..5{let j=i as f64;let rank=if downward{j}else{4.-j};let top=bh*j-if i==0{b}else{0.};let bottom=bh*(j+1.)+if i==4{b}else{0.};
                c.add(hatch(&rect(-b,top,ww,bottom-top),Hatch{spacing:spec.spacing*(1.9-rank*0.34),..spec},T4,0.55),Motion{grow:true,..motion(j*0.05,0.55,0.,0.)});}
        }
        "terrace"=>{
            c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));let bh=h/4.;
            for(i,t)in [T1,T2,T3,T4].into_iter().enumerate(){let j=i as f64;let x=w*j*0.14-b;let top=bh*j-if i==0{b}else{0.};let bottom=bh*(j+1.)+if i==3{b}else{1.};
                c.add(fill(rect(x,top,ww-x-b,bottom-top),t,0.94),motion(j*0.06,0.55,-w*0.25,0.));}
        }
        _=>return false,
    }
    true
}
fn frame_composition(c:&mut Composition,name:&str)->bool{
    let(w,h,b,s)=(c.w,c.h,c.bleed,c.seed);let(cx,cy)=(w/2.,h/2.);let min=w.min(h);
    match name{
        "frame-window"=>{
            let(rx,ry)=(w*0.42,h*0.44);
            c.add(hatch(&diamond(cx,cy,rx*0.78,ry*0.78),hatch_spec(s,23,1.4),T2,0.45),Motion{grow:true,..motion(0.,0.6,0.,0.)});
            c.add(diamonds(cx,cy,rx,ry,3,INK,0.9),motion(0.08,0.55,0.,h*0.06));
            c.add(cross_marks(&marks(s,29,w*0.08,h*0.14,3,w*0.045,8.,0.),T4,1.8,0.85),Motion{delay:0.22,..Default::default()});
            c.add(square_marks(&marks(s,37,w*0.92,h*0.62,4,h*0.06,7.,FRAC_PI_2),T4,0.8),Motion{delay:0.28,..Default::default()});
        }
        "double-frame"=>{
            let offset=w*0.05;let p=rect(w*0.16,h*0.2,w*0.68,h*0.6);let shift=rect(w*0.16+offset,h*0.2+offset*0.6,w*0.68,h*0.6);
            c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));c.add(fill(shift.clone(),T3,0.8),motion(0.06,0.55,offset*3.,0.));
            c.add(hatch(&shift,hatch_spec(s,43,1.),T4,0.4),Motion{grow:true,..motion(0.1,0.55,0.,0.)});
            c.add(outline(p,INK,3.5,0.9),motion(0.14,0.5,0.,-h*0.08));
        }
        "circle-window"=>{
            let radius=min*0.34;let p=circle(cx,cy,radius,28);
            c.add(fill(c.full(),T3,0.92),motion(0.,0.5,0.,0.));
            c.add(hatch(&c.full(),hatch_spec(s,47,1.),T4,0.4),Motion{grow:true,..motion(0.04,0.6,0.,0.)});
            c.add(fill(p.clone(),PAPER,0.95),motion(0.08,0.55,0.,0.));c.add(outline(p,INK,3.,0.9),motion(0.14,0.5,0.,0.));
            c.add(outline(circle(cx,cy,radius*1.12,28),INK,1.2,0.55),Motion{delay:0.2,drift:true,..Default::default()});
        }
        "ladder-frame"=>{
            let left=w*0.14;c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));
            for i in 0..5{let j=i as f64;let y=h*(0.18+j*0.14);let run=w*(0.06+j*0.03);
                c.add(lines(vec![[left,y,left+run,y],[left,y,left,y+h*0.14]],T4,if i%2==0{3.}else{1.4},0.85),motion(j*0.05,0.5,-w*0.1,0.));}
            c.add(lines(vec![[w*0.9,-b,w*0.9,h+b]],T4,1.4,0.6),motion(0.28,0.5,0.,h*0.2));
        }
        "corner-brackets"=>{
            let inset=min*0.12;let arm=min*0.16;c.add(fill(c.full(),T2,0.9),motion(0.,0.5,0.,0.));
            for(i,(x,y,sx,sy))in [(inset,inset,1.,1.),(w-inset,inset,-1.,1.),(inset,h-inset,1.,-1.),(w-inset,h-inset,-1.,-1.)].into_iter().enumerate(){
                c.add(lines(vec![[x,y,x+sx*arm,y],[x,y,x,y+sy*arm]],INK,3.5,0.9),motion(i as f64*0.05,0.5,sx*w*0.06,sy*h*0.06));}
            let n=if noise(s,2,53)>0.5{square_marks(&marks(s,59,w*0.5,h*0.16,3,w*0.03,6.,0.),T4,0.8)}else{cross_marks(&marks(s,61,w*0.44,h*0.84,3,w*0.04,7.,0.),T4,1.8,0.8)};
            c.add(n,Motion{delay:0.24,drift:true,..Default::default()});
        }
        "inset-box"=>{
            let p=rect(w*0.14,h*0.2,w*0.72,h*0.6);c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));
            c.add(fill(p.clone(),T3,0.55),motion(0.05,0.55,0.,h*0.06));c.add(outline(p,INK,2.4,0.85),motion(0.1,0.5,0.,0.));
        }
        "bracket-pair"=>{
            let(inset,arm,top,bottom)=(w*0.16,w*0.09,h*0.26,h*0.74);c.add(fill(c.full(),T2,0.9),motion(0.,0.5,0.,0.));
            for(i,side)in [1.,-1.].into_iter().enumerate(){let x=if side==1.{inset}else{w-inset};
                c.add(lines(vec![[x,top,x+side*arm,top],[x,top,x,bottom],[x,bottom,x+side*arm,bottom]],INK,4.,0.9),motion(i as f64*0.07,0.5,side*w*0.08,0.));}
        }
        "arch-window"=>{
            let r=w*0.24;let shoulder=h*0.42;let a=circle(cx,shoulder,r,48);let p=rect(cx-r,shoulder,r*2.,h*0.4);
            c.add(fill(c.full(),T3,0.92),motion(0.,0.5,0.,0.));
            c.add(fill(a.clone(),PAPER,0.95),motion(0.05,0.55,0.,-h*0.08));c.add(fill(p.clone(),PAPER,0.95),motion(0.05,0.55,0.,h*0.08));
            c.add(outline(a,INK,2.4,0.8),motion(0.12,0.5,0.,0.));c.add(outline(p,INK,2.4,0.8),motion(0.12,0.5,0.,0.));
        }
        "grid-cells"=>{
            c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));let(cw,ch)=(w*0.76/3.,h*0.64/3.);
            for i in 0..9{let p=rect(w*0.12+cw*(i%3)as f64,h*0.18+ch*(i/3)as f64,cw,ch);let m=motion(i as f64*0.03,0.5,0.,0.);
                if i==4{c.add(fill(p.clone(),T4,0.75),m);}c.add(outline(p,T4,1.2,0.6),m);}
        }
        "keyhole"=>{
            let r=min*0.19;let cy=h*0.36;let a=circle(cx,cy,r,48);let p=rect(cx-r*0.55,cy,r*1.1,h*0.46);
            c.add(fill(c.full(),T4,0.94),motion(0.,0.5,0.,0.));c.add(fill(a.clone(),PAPER,0.96),motion(0.05,0.55,0.,0.));
            c.add(fill(p,PAPER,0.96),motion(0.08,0.55,0.,h*0.1));c.add(outline(a,INK,2.,0.7),motion(0.14,0.5,0.,0.));
        }
        _=>return false,
    }
    true
}
fn grouped(mut n:Node,angle:f64,pos:P)->Node{n.parent=Some(Parent{angle,pos});n}
fn poster(c:&mut Composition,name:&str)->bool{
    let(w,h,b,s)=(c.w,c.h,c.bleed,c.seed);let hh=h+2.*b;
    match name{
        "poster-panel"=>{
            let group=|n|grouped(n,-0.06,[w/2.,h/2.]);let solid=diamond(-w*0.12,0.,w*0.42,h*0.66);let ht=diamond(w*0.2,-h*0.06,w*0.3,h*0.48);
            c.add(group(fill(solid,INK,0.92)),motion(0.,0.55,-w*0.6,0.));
            c.add(group(hatch(&ht,hatch_spec(s,41,1.),T4,0.7)),Motion{grow:true,..motion(0.08,0.55,0.,0.)});
            c.add(group(outline(ht,INK,2.,0.8)),motion(0.12,0.55,0.,0.));c.add(group(polyline(wavy(s,43,-w*0.6,w*0.6,h*0.42,h*0.02,24),T4,2.,0.7)),Motion{delay:0.2,dy:h*0.1,..Default::default()});
        }
        "diamond-stack"=>{
            c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));
            for(i,t)in [INK,T4,T3].into_iter().enumerate(){let j=i as f64;let a=1.-j*0.28;c.add(fill(diamond(w*(0.34+j*0.24),h*(0.52-j*0.14),w*0.3*a,h*0.46*a),t,0.93),motion(j*0.07,0.55,w*0.25,-h*0.12));}
        }
        "slash-poster"=>{
            let lean=h*0.34;let p=vec![[-b,h*0.24+lean],[w+b,h*0.24-lean],[w+b,h*0.72-lean],[-b,h*0.72+lean]];
            c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));c.add(fill(p.clone(),T4,0.94),motion(0.05,0.55,-w*0.4,0.));
            c.add(hatch(&p,Hatch{angle:PI/3.,..hatch_spec(s,67,1.)},PAPER,0.3),Motion{grow:true,..motion(0.1,0.55,0.,0.)});c.add(outline(p,INK,2.2,0.8),motion(0.14,0.5,0.,0.));
        }
        "arrow-wedge"=>{
            let apex=h*(0.24+noise(s,3,71)*0.14);let t=h*0.2;let p=vec![[-b,h+b],[w*0.5,apex],[w+b,h+b],[w+b,h+b],[w*0.5,apex+t],[-b,h+b]];
            c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));c.add(fill(vec![[-b,h+b],[w*0.5,apex],[w+b,h+b]],T4,0.94),motion(0.05,0.55,0.,h*0.3));
            c.add(hatch(&p,Hatch{angle:-FRAC_PI_4,..hatch_spec(s,73,1.)},PAPER,0.35),Motion{grow:true,..motion(0.1,0.55,0.,0.)});
            c.add(polyline(vec![[-b,h*0.9],[w*0.5,apex-t*0.4],[w+b,h*0.9]],INK,2.,0.7),motion(0.16,0.5,0.,-h*0.1));
        }
        "edge-bleed"|"triangle-mass"=>{
            let(left,p,t,dx,spec,alpha)=if name=="edge-bleed"{let left=noise(s,4,79)>0.5;let cover=w*0.42;(left,rect(if left{-b}else{w-cover},-b,cover+b,hh),INK,w*0.4,83,0.22)}
                else{let left=noise(s,91,89)>0.5;let edge=if left{-b}else{w+b};(left,vec![[edge,-b],[edge,h+b],[if left{w*1.02}else{-w*0.02},h*(0.3+noise(s,93,97)*0.3)]],T4,w*0.35,101,0.24)};
            c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));c.add(fill(p.clone(),t,if name=="edge-bleed"{0.93}else{0.94}),motion(0.05,0.55,if left{-dx}else{dx},0.));
            c.add(hatch(&p,hatch_spec(s,spec,1.),PAPER,alpha),Motion{grow:true,..motion(0.12,0.55,0.,0.)});
        }
        "ribbon-cross"=>{
            let half=h*0.14;let lean=h*0.3;let p=|sign:f64|vec![[-b,h/2.+sign*lean-half],[w+b,h/2.-sign*lean-half],[w+b,h/2.-sign*lean+half],[-b,h/2.+sign*lean+half]];
            c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));c.add(fill(p(1.),T3,0.8),motion(0.05,0.55,-w*0.3,0.));c.add(fill(p(-1.),T4,0.8),motion(0.11,0.55,w*0.3,0.));
        }
        "half-disc"=>{
            let right=noise(s,103,107)>0.5;let r=w.hypot(h)*0.62;let p=circle(if right{w+r*0.55}else{-r*0.55},h*0.5,r,64);
            c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));c.add(fill(p.clone(),T4,0.94),motion(0.05,0.55,if right{w*0.3}else{-w*0.3},0.));c.add(outline(p,INK,2.,0.6),motion(0.12,0.5,0.,0.));
        }
        "stacked-slabs"=>{
            c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));for(i,t)in [T2,T3,T4].into_iter().enumerate(){let j=i as f64;
                let p=rect(-w*(0.42-j*0.05),-h*(0.3-j*0.03),w*(0.84-j*0.1),h*(0.6-j*0.06));c.add(grouped(fill(p,t,0.93),-0.09+j*0.08,[w/2.,h/2.]),motion(j*0.07,0.55,w*0.2,h*0.12));}
        }
        "wedge-pair"=>{
            let waist=w*(0.2+noise(s,109,113)*0.1);c.add(fill(c.full(),T1,0.9),motion(0.,0.5,0.,0.));
            c.add(fill(vec![[-b,-b],[(w-waist)/2.,h/2.],[-b,h+b]],T4,0.94),motion(0.05,0.55,-w*0.25,0.));
            c.add(fill(vec![[w+b,-b],[(w+waist)/2.,h/2.],[w+b,h+b]],T4,0.94),motion(0.11,0.55,w*0.25,0.));
        }
        _=>return false,
    }true
}
fn scribble(seed:u32,salt:u32,x:f64,y:f64,r:f64,turns:f64)->Poly{
    let n=(13.*turns.max(1.)).round().max(13.)as usize;(0..=n).map(|i|{let p=i as f64/n as f64;let a=p*TAU*turns.max(1.)+(noise(seed,i,salt+7)-0.5)*0.22;let radius=r*(0.52+0.48*p)+(noise(seed,i,salt)-0.5)*r*0.26;[x+a.cos()*radius,y+a.sin()*radius*0.82]}).collect()
}
fn dot_grid(w:f64,h:f64,spacing:f64,size:f64)->Vec<Mark>{
    if spacing<=0.||w<=0.||h<=0.{return vec![];}
    let cols=((w/spacing).ceil()as usize+1).min(200);let rows=((h/spacing).ceil()as usize+1).min(200);
    (0..rows).flat_map(|r|(0..cols).map(move|c|Mark{x:c as f64*spacing+if r%2==0{0.}else{spacing/2.},y:r as f64*spacing,size,rotation:0.})).collect()
}
// Original generated palette doesn't define "line". Its recorder's colorString
// defaults undefined to white, so use the actual visual output, not a new tone.
const LINE:u32=0xffffff;
fn sparse(c:&mut Composition,name:&str)->bool{
    let(w,h,b,s)=(c.w,c.h,c.bleed,c.seed);
    match name{
        "quiet-line"=>{
            for(i,r)in [0.38,0.5,0.62].into_iter().enumerate(){c.add(fill(rect(w*0.15,h*r,w*0.7,1.),LINE,1.),motion(i as f64*0.08,0.6,if i%2==0{-w*0.2}else{w*0.2},0.));}
            c.add(polyline(scribble(s,47,w*0.2,h*0.26,w.min(h)*0.09,2.),T4,1.6,0.7),motion(0.24,0.6,0.,0.));
            c.add(lines((0..6).map(|i|{let x=w*0.82+i as f64*7.;let y=h*0.74;let lean=(noise(s,i,59)-0.5)*34.;[x,y,x+lean,y-24.-i as f64*3.]}).collect(),T4,1.4,0.7),motion(0.3,0.55,0.,0.));
        }
        "starfield-dots"|"dot-drift"=>{
            let star=name=="starfield-dots";let spacing=if star{24f64.max((w*h/900.).sqrt())}else{22f64.max((w*h/1200.).sqrt())};
            let all=dot_grid(w+b,h+b,spacing,if star{2.6}else{2.4});
            let near=all.iter().copied().filter(|m|if star{m.y>h*0.45}else{m.x+m.y>(w+h)*0.5}).collect::<Vec<_>>();
            let far=all.iter().copied().filter(|m|if star{m.y<=h*0.45&&(m.x+m.y)%3.<1.}else{m.x+m.y<=(w+h)*0.5&&(m.x+m.y)%2.<1.}).collect::<Vec<_>>();
            c.add(square_marks(&near,T4,if star{0.45}else{0.5}),motion(0.,0.6,if star{0.}else{w*0.12},if star{h*0.2}else{0.}));
            c.add(square_marks(&far,T4,if star{0.25}else{0.24}),motion(0.08,0.6,if star{0.}else{-w*0.12},if star{-h*0.15}else{0.}));
            if star{c.add(lines(vec![[-b,h*0.45,w+b,h*0.45]],T4,1.2,0.5),motion(0.2,0.5,w*0.2,0.));}
        }
        "ripple-lines"=>{
            for i in 0..7{let j=i as f64;c.add(polyline(wavy(s,89+i as u32,-b,w+b,h*(0.16+j*0.11),h*(0.006+j*0.004),26),T4,if i%3==0{2.}else{1.1},0.55),motion(j*0.045,0.6,if i%2==0{-w*0.15}else{w*0.15},0.));}
        }
        "hair-grid"=>{
            let vert=(0..=6).map(|i|{let x=w/6.*i as f64;[x,-b,x,h+b]}).collect();let horiz=(0..=4).map(|i|{let y=h/4.*i as f64;[-b,y,w+b,y]}).collect();
            c.add(lines(vert,LINE,1.,0.8),motion(0.,0.6,0.,-h*0.1));c.add(lines(horiz,LINE,1.,0.8),motion(0.08,0.6,w*0.1,0.));
        }
        "margin-rule"=>{
            let left=noise(s,121,127)>0.5;let x=if left{w*0.12}else{w*0.88};c.add(fill(rect(x-3.,-b,6.,h+2.*b),T4,0.9),motion(0.,0.6,0.,h*0.15));
            let marks=(0..3).map(|i|Mark{x:x+if left{22.}else{-22.},y:h*(0.32+i as f64*0.18),size:7.,rotation:0.}).collect::<Vec<_>>();
            c.add(square_marks(&marks,T4,0.8),Motion{delay:0.22,drift:true,..Default::default()});
        }
        "arc-sweep"=>{
            let x=w*if noise(s,131,137)>0.5{1.15}else{-0.15};let y=h*1.05;let base=w.hypot(h)*0.42;
            for i in 0..5{let j=i as f64;c.add(outline(circle(x,y,base+j*base*0.22,72),T4,if i%2==0{1.8}else{1.},0.55),motion(j*0.05,0.6,0.,h*0.08));}
        }
        "blank-page"=>{
            c.add(lines(vec![[w*0.18,h*0.7,w*0.36,h*0.7]],LINE,1.4,0.8),motion(0.,0.6,-w*0.12,0.));
            c.add(polyline(scribble(s,139,w*0.82,h*0.26,w.min(h)*0.06,2.),T4,1.4,0.6),motion(0.28,0.6,0.,0.));
        }
        _=>return false,
    }true
}
fn cinema(c:&mut Composition,name:&str)->bool{
    let(w,h,b,s)=(c.w,c.h,c.bleed,c.seed);let ww=w+2.*b;
    if name=="cinema-twin"{
        let inset=h*0.16;let gutter=w*0.04;let left=[w*0.08,inset,w*0.5,h-inset*2.];let right=[left[0]+left[2]+gutter,inset+h*0.1,w*0.28,h-inset*2.-h*0.2];
        c.add(fill(c.full(),T4,0.96),motion(0.,0.5,0.,0.));
        for(i,[x,y,wi,he])in [left,right].into_iter().enumerate(){let j=i as f64;let p=rect(x,y,wi,he);
            c.add(fill(p.clone(),T1,if i==0{0.4}else{0.85}),motion(j*0.08,0.55,if i==0{-w*0.14}else{w*0.14},0.));c.add(outline(p,INK,1.6,0.5),motion(0.16+j*0.05,0.5,0.,0.));}
        c.add(hatch(&rect(right[0],right[1],right[2],right[3]),hatch_spec(s,151,1.),T4,0.35),Motion{grow:true,..motion(0.24,0.6,0.,0.)});
        return true;
    }
    let(aspect,base)=match name{"cinema-scope"=>(2.39,0.88),"cinema-wide"=>(1.85,0.84),"cinema-academy"=>(1.33,0.78),"cinema-square"=>(1.,0.72),"cinema-portrait"=>(0.75,0.72),"cinema-tall"=>(0.5625,0.72),_=>return false};
    let f=base+(noise(s,157,163)-0.5)*0.06;let wi=(w*f).min(h*f*aspect);let he=wi/aspect;let(x,y)=((w-wi)/2.,(h-he)/2.);let p=rect(x,y,wi,he);
    c.add(fill(p.clone(),T1,0.35),motion(0.,0.55,0.,0.));c.add(hatch(&p,hatch_spec(s,149,1.5),T4,0.2),Motion{grow:true,..motion(0.1,0.6,0.,0.)});
    for(i,(p,dx,dy))in [(rect(-b,-b,ww,y+b),0.,-h*0.2),(rect(-b,y+he,ww,h-y-he+b),0.,h*0.2),(rect(-b,y,x+b,he),-w*0.2,0.),(rect(x+wi,y,w-x-wi+b,he),w*0.2,0.)].into_iter().enumerate(){
        c.add(fill(p,T4,0.96),motion(i as f64*0.04,0.5,dx,dy));}
    c.add(outline(p,INK,1.6,0.5),motion(0.2,0.5,0.,0.));
    c.add(lines(vec![[x,y-h*0.05,x,y-h*0.02],[x+wi,y+he+h*0.02,x+wi,y+he+h*0.05]],PAPER,2.,0.6),motion(0.26,0.5,0.,0.));
    true
}
fn ellipse(x:f64,y:f64,rx:f64,ry:f64,n:usize)->Poly{let n=n.max(8);(0..n).map(|i|{let a=i as f64/n as f64*TAU;[x+a.cos()*rx,y+a.sin()*ry]}).collect()}
fn rounded(x:f64,y:f64,w:f64,h:f64,r:f64,n:usize)->Poly{
    let r=r.min(w.min(h)/2.).max(0.);let n=n.max(1);
    [(x+w-r,y+r,-FRAC_PI_2),(x+w-r,y+h-r,0.),(x+r,y+h-r,FRAC_PI_2),(x+r,y+r,PI)].into_iter().flat_map(|(x,y,start)|(0..=n).map(move|i|{let a=start+i as f64/n as f64*FRAC_PI_2;[x+a.cos()*r,y+a.sin()*r]})).collect()
}
fn rotated_poly(p:Poly,x:f64,y:f64,a:f64)->Poly{p.into_iter().map(|p|{let q=rotate([p[0]-x,p[1]-y],a);[x+q[0],y+q[1]]}).collect()}
fn lobed(x:f64,y:f64,rx:f64,ry:f64,lobes:usize,amp:f64,n:usize)->Poly{
    let n=n.max(24);let amp=amp.max(0.);(0..n).map(|i|{let a=i as f64/n as f64*TAU;let k=(1.+(a*lobes.max(1)as f64).cos()*amp)/(1.+amp);[x+a.cos()*rx*k,y+a.sin()*ry*k]}).collect()
}
fn scallop(x0:f64,x1:f64,flat:f64,base:f64,bumps:usize)->Poly{
    let count=bumps.max(1);let span=(x1-x0)/count as f64;let dir=if base>=flat{1.}else{-1.};
    let mut p=vec![[x0,flat],[x1,flat]];for i in(0..count).rev(){let x=x0+span*(i as f64+0.5);for j in 0..=10{let a=j as f64/10.*PI;p.push([x+a.cos()*span/2.,base+dir*a.sin()*span.abs()/2.]);}}p
}
fn heart(x:f64,y:f64,rx:f64,ry:f64)->Poly{
    let raw=(0..64).map(|i|{let t=i as f64/64.*TAU;[t.sin().powi(3)*16.,-(13.*t.cos()-5.*(2.*t).cos()-2.*(3.*t).cos()-(4.*t).cos())]}).collect::<Vec<_>>();
    let b=bounds(&raw);let c=center(&raw);let hw=((b[2]-b[0])/2.).max(1e-6);let hh=((b[3]-b[1])/2.).max(1e-6);raw.into_iter().map(|p|[x+(p[0]-c[0])/hw*rx,y+(p[1]-c[1])/hh*ry]).collect()
}
fn sector(x:f64,y:f64,inner:f64,outer:f64,start:f64,end:f64,n:usize)->Poly{
    let n=n.max(2);let p=|i:usize,r:f64|{let a=start+(end-start)*i as f64/n as f64;[x+a.cos()*r,y+a.sin()*r]};
    (0..=n).map(|i|p(i,outer)).chain((0..=n).rev().map(|i|p(i,inner))).collect()
}
fn star(x:f64,y:f64,outer:f64,inner:f64,tips:usize,rot:f64)->Poly{
    let n=tips.max(3)*2;(0..n).map(|i|{let a=rot-FRAC_PI_2+i as f64/n as f64*TAU;let r=if i%2==0{outer}else{inner};[x+a.cos()*r,y+a.sin()*r]}).collect()
}
fn arc_ribbon(x0:f64,x1:f64,y:f64,thickness:f64,sag:f64)->Poly{
    let p=|i:usize,sign:f64|{let k=i as f64/28.;[x0+(x1-x0)*k,y+(k*PI).sin()*sag+sign*thickness/2.]};
    (0..=28).map(|i|p(i,-1.)).chain((0..=28).rev().map(|i|p(i,1.))).collect()
}
fn disc_field(seed:u32,salt:u32,w:f64,h:f64,n:usize,r:f64)->Vec<[f64;3]>{
    if n==0||w<=0.||h<=0.{return vec![];}let cols=(n as f64*w/h).sqrt().round().max(1.)as usize;let rows=n.div_ceil(cols).max(1);
    (0..n).map(|i|[w/cols as f64*((i%cols)as f64+0.15+noise(seed,i,salt)*0.7),h/rows as f64*((i/cols)as f64+0.15+noise(seed,i,salt+3)*0.7),r*(0.55+noise(seed,i,salt+7)*0.75)]).collect()
}
fn field(c:&mut Composition,color:u32,alpha:f64){c.add(fill(c.full(),color,alpha),motion(0.,0.5,0.,0.));}
fn charm(c:&mut Composition,name:&str)->bool{
    let(w,h,b,s)=(c.w,c.h,c.bleed,c.seed);let unit=w.min(h);
    match name{
        "bubble-drift"=>{
            field(c,T1,0.92);let big=disc_field(s,11,w,h,8,unit*0.115);let small=disc_field(s,17,w,h,13,unit*0.042);
            c.add(discs(big.clone(),T3,0.,0.88),Motion{drift:true,..motion(0.05,0.6,0.,h*0.16)});c.add(discs(big.clone(),INK,2.,0.55),motion(0.12,0.55,0.,h*0.12));
            c.add(discs(small,T4,0.,0.7),Motion{drift:true,..motion(0.18,0.6,0.,h*0.22)});
            c.add(discs(big.iter().take(2).map(|d|[d[0]-d[2]*0.36,d[1]-d[2]*0.36,d[2]*0.16]).collect(),PAPER,0.,0.85),Motion{delay:0.28,drift:true,..Default::default()});
        }
        "cloud-window"=>{
            let(cx,cy,rx,ry)=(w/2.,h*0.52,w*0.3,h*0.3);field(c,T3,0.92);let cloud=lobed(cx,cy,rx,ry,9,0.1,96);
            c.add(fill(lobed(cx,cy+h*0.025,rx*1.05,ry*1.05,9,0.1,96),T4,0.5),motion(0.04,0.6,0.,0.));c.add(fill(cloud.clone(),PAPER,0.96),motion(0.08,0.55,0.,0.));
            c.add(outline(cloud,INK,2.4,0.85),motion(0.12,0.5,0.,0.));
            c.add(discs(vec![[cx-rx*1.16,cy+ry*0.66,unit*0.035],[cx-rx*1.32,cy+ry*0.9,unit*0.02]],PAPER,0.,0.92),Motion{delay:0.22,drift:true,..Default::default()});
        }
        "heart-burst"=>{
            let lean=if noise(s,3,83)>0.5{1.}else{-1.};let(cx,cy,rx,ry)=(w*0.5,h*0.52,w*0.32,h*0.4);field(c,T4,0.94);
            let p=rotated_poly(heart(cx,cy,rx,ry),cx,cy,lean*0.06);
            c.add(fill(rotated_poly(heart(cx+lean*w*0.022,cy+h*0.025,rx,ry),cx,cy,lean*0.06),T2,0.6),motion(0.04,0.6,0.,0.));
            c.add(fill(p.clone(),PAPER,0.95),motion(0.08,0.55,0.,h*0.1));c.add(outline(p,INK,3.,0.9),motion(0.14,0.5,0.,h*0.08));
            for(i,k)in [0.4,0.24].into_iter().enumerate(){let j=i as f64;let x=if lean>0.{w*(0.88+j*0.08)}else{w*(0.12-j*0.08)};let y=h*(0.24+j*0.42);
                c.add(grouped(fill(rotated_poly(heart(0.,0.,rx*k,ry*k),0.,0.,-lean*0.22),T2,0.9),0.,[x,y]),Motion{drift:true,..motion(0.2+j*0.06,0.5,lean*w*0.12,0.)});}
        }
        "sparkle-field"=>{
            field(c,T1,0.88);let seeds=disc_field(s,23,w,h,9,unit*0.07);
            for(i,d)in seeds.iter().take(5).enumerate(){let p=star(0.,0.,d[2],d[2]*0.16,4,noise(s,i,29)*0.9);
                c.add(grouped(fill(p,T4,0.9),0.,[d[0],d[1]]),Motion{drift:true,..motion(0.06+i as f64*0.05,0.5,0.,0.)});}
            c.add(discs(seeds.iter().skip(5).map(|d|[d[0],d[1],d[2]*0.22]).collect(),T4,0.,0.7),Motion{drift:true,..motion(0.24,0.55,0.,0.)});
            c.add(lines(vec![[w*0.08,h*0.74,w*0.92,h*0.72]],T4,1.2,0.5),motion(0.3,0.5,-w*0.12,0.));
        }
        "petal-arc"=>{
            let left=noise(s,5,89)>0.5;let x=if left{-w*0.1}else{w*1.1};let y=h*0.12;let rx=w*0.26;let ry=h*0.085;let dir=if left{1.}else{-1.};field(c,T2,0.92);
            for i in 0..5{let j=i as f64;let p=rotated_poly(ellipse(x+dir*rx,y,rx,ry,28),x,y,dir*(0.18+j*0.3));
                c.add(fill(p.clone(),if i%2==0{T3}else{T1},0.9),motion(j*0.05,0.55,0.,-h*0.1));c.add(outline(p,INK,1.6,0.5),motion(0.06+j*0.05,0.5,0.,0.));}
            c.add(grouped(fill(lobed(0.,0.,w*0.11,w*0.11,6,0.34,96),T4,0.9),0.,[x,y]),Motion{drift:true,..motion(0.28,0.5,0.,0.)});
            c.add(discs((0..3).map(|i|{let j=i as f64;[if left{w*(0.78+j*0.07)}else{w*(0.22-j*0.07)},h*(0.7+j*0.1),h*(0.03-j*0.006)]}).collect(),T4,0.,0.75),Motion{drift:true,..motion(0.32,0.5,0.,0.)});
        }
        "scallop-band"=>{
            field(c,T1,0.9);let top=scallop(-b,w+b,-b,h*0.28,9);let bottom=scallop(-b,w+b,h+b,h*0.72,9);
            c.add(fill(top.clone(),T3,0.92),motion(0.04,0.55,0.,-h*0.18));c.add(fill(bottom.clone(),T4,0.92),motion(0.1,0.55,0.,h*0.18));
            c.add(outline(top,INK,2.,0.75),motion(0.14,0.5,0.,-h*0.12));c.add(outline(bottom,INK,2.,0.75),motion(0.18,0.5,0.,h*0.12));
            let pitch=(w+2.*b)/9.;c.add(discs((0..5).map(|i|[-b+pitch*(i+2)as f64,h*0.28,unit*0.018]).collect(),INK,0.,0.7),Motion{delay:0.26,drift:true,..Default::default()});
        }
        "ribbon-loop"=>{
            let sag=h*(0.06+noise(s,7,97)*0.05)*if noise(s,9,97)>0.5{1.}else{-1.};field(c,T2,0.92);let p=arc_ribbon(-b,w+b,h*0.5,h*0.3,sag);let echo=arc_ribbon(-b,w+b,h*0.68,h*0.06,-sag);
            c.add(fill(echo,T4,0.7),motion(0.04,0.6,-w*0.16,0.));c.add(fill(p.clone(),PAPER,0.95),motion(0.08,0.55,w*0.18,0.));c.add(outline(p,INK,2.6,0.85),motion(0.14,0.5,w*0.14,0.));
            let x=w*if noise(s,11,97)>0.5{0.24}else{0.76};let y=h*0.5+((x+b)/(w+b*2.)*PI).sin()*sag;let group=|n|grouped(n,0.,[x,y]);
            for(i,side)in [-1.,1.].into_iter().enumerate(){let j=i as f64;let p=rotated_poly(ellipse(side*w*0.055,0.,w*0.05,h*0.07,26),0.,0.,side*0.3);
                c.add(group(fill(p.clone(),T4,0.92)),motion(0.2+j*0.04,0.5,side*w*0.06,0.));c.add(group(outline(p,INK,2.,0.8)),motion(0.24+j*0.04,0.5,0.,0.));}
            let knot=rounded(-w*0.018,-h*0.035,w*0.036,h*0.07,h*0.02,6);
            c.add(group(fill(knot.clone(),T4,0.95)),motion(0.28,0.5,0.,0.));c.add(group(outline(knot,INK,2.,0.85)),motion(0.3,0.5,0.,0.));
        }
        "round-plate"=>{
            field(c,T3,0.92);let plate=rounded(w*0.16,h*0.24,w*0.68,h*0.52,unit*0.11,6);let inner=rounded(w*0.19,h*0.29,w*0.62,h*0.42,unit*0.08,6);
            c.add(fill(plate.clone(),PAPER,0.95),motion(0.05,0.55,0.,h*0.06));c.add(hatch(&inner,hatch_spec(s,101,1.3),T2,0.35),Motion{grow:true,..motion(0.1,0.6,0.,0.)});
            c.add(outline(plate,INK,3.,0.9),motion(0.12,0.5,0.,0.));c.add(outline(inner,T4,1.2,0.55),motion(0.16,0.5,0.,0.));
            c.add(discs(vec![[w*0.22,h*0.3,unit*0.016],[w*0.78,h*0.3,unit*0.016],[w*0.22,h*0.7,unit*0.016],[w*0.78,h*0.7,unit*0.016]],INK,0.,0.75),motion(0.22,0.5,0.,0.));
        }
        "halo-burst"=>{
            let x=w*(0.44+noise(s,13,103)*0.12);let y=h*0.5;let reach=w.hypot(h)*0.7;field(c,T1,0.92);
            for i in (0..14).step_by(2){let j=i as f64;let a=j/14.*TAU+noise(s,i,107)*0.09;let spread=0.11;
                c.add(fill(vec![[x,y],[x+(a-spread).cos()*reach,y+(a-spread).sin()*reach],[x+(a+spread).cos()*reach,y+(a+spread).sin()*reach]],T3,0.55),motion(0.04+j*0.012,0.6,0.,0.));}
            c.add(fill(ellipse(x,y,unit*0.34,unit*0.34,48),PAPER,0.94),motion(0.14,0.55,0.,0.));
            for(i,(k,stroke))in [(0.34,3.),(0.44,1.4)].into_iter().enumerate(){c.add(discs(vec![[x,y,unit*k]],INK,stroke,0.75),Motion{drift:true,..motion(0.2+i as f64*0.06,0.5,0.,0.)});}
        }
        _=>return false
    }true
}
fn cut_field(c:&mut Composition,t:u32,holes:Vec<Poly>,alpha:f64,delay:f64,span:f64){c.add(fill_holes(c.full(),holes,t,alpha),motion(delay,span,0.,0.));}
fn lip(c:&mut Composition,p:Poly,width:f64,alpha:f64,delay:f64){c.add(outline(p,INK,width,alpha),motion(delay,0.5,0.,0.));}
fn axis_rect(x:f64,y:f64,l:f64,w:f64,a:f64)->Poly{rotated_poly(rect(x-l/2.,y-w/2.,l,w),x,y,a)}
fn channel_axis()->f64{FRAC_PI_2+0.06}
fn across_flow(a:f64)->P{let a=a+FRAC_PI_2;let(s,c)=a.sin_cos();let sign=if c>=0.{1.}else{-1.};[c*sign,s*sign]}
fn across_point(c:&Composition,o:f64)->P{let d=across_flow(channel_axis());[c.w/2.+d[0]*o,c.h/2.+d[1]*o]}
fn flow_point(c:&Composition,d:f64,o:f64)->P{let b=across_point(c,o);let a=channel_axis();[b[0]+a.cos()*d,b[1]+a.sin()*d]}
fn flow_span(c:&Composition)->f64{c.w.hypot(c.h)*1.6}
fn aperture(c:&mut Composition,name:&str)->bool{
    let(w,h,b,s)=(c.w,c.h,c.bleed,c.seed);let unit=w.min(h);let ww=w+2.*b;
    match name{
        "iris-hole"=>{
            let(x,y,r)=(w*0.68,h*0.42,unit*0.3);let p=circle(x,y,r,56);cut_field(c,T3,vec![p.clone()],0.94,0.,0.5);lip(c,p,3.,0.9,0.08);
            c.add(fill(rect(-b,y-unit*0.035,x-r*0.7+b,unit*0.07),T4,0.9),motion(0.14,0.55,-w*0.12,0.));
            c.add(discs(vec![[x,y,r*1.14]],T4,1.4,0.6),Motion{drift:true,..motion(0.2,0.5,0.,0.)});
        }
        "slot-rail"=>{
            let top=h*0.22;let p=rect(-b,top,ww,h*0.16);cut_field(c,T4,vec![p.clone()],0.94,0.,0.5);lip(c,p,2.4,0.8,0.1);
            c.add(fill(rect(w*0.66,top-h*0.06,w*0.12,h*0.28),T2,0.95),motion(0.16,0.55,0.,-h*0.1));
            c.add(lines(vec![[-b,top+h*0.22,w+b,top+h*0.22]],T2,1.4,0.55),motion(0.22,0.5,w*0.14,0.));
        }
        "punch-row"=>{
            let r=unit*0.028;let mut holes=vec![];for i in 0..9{let x=w*(0.08+i as f64*0.105);holes.push(circle(x,h*0.14,r,20));holes.push(circle(x,h*0.86,r,20));}cut_field(c,T3,holes,0.94,0.,0.5);
            for(i,y)in [0.22,0.78].into_iter().enumerate(){c.add(lines(vec![[0.,h*y,w,h*y]],T4,1.6,0.6),motion(0.12+i as f64*0.04,0.5,if i==0{w*0.12}else{-w*0.12},0.));}
        }
        "film-gate"=>{
            let gate=rect(w*0.2,h*0.1,w*0.6,h*0.52);let mut holes=vec![gate.clone()];
            for i in 0..4{let y=h*(0.14+i as f64*0.13);holes.push(rect(w*0.08,y,w*0.05,h*0.06));holes.push(rect(w*0.87,y,w*0.05,h*0.06));}
            cut_field(c,T4,holes,0.94,0.,0.5);lip(c,gate,3.,0.9,0.08);
            c.add(hatch(&rect(w*0.2,h*0.68,w*0.6,h*0.1),hatch_spec(s,131,1.2),T2,0.5),Motion{grow:true,..motion(0.18,0.6,0.,0.)});
        }
        "cross-vent"=>{
            let(x,y,arm,bar)=(w*0.5,h*0.38,unit*0.3,unit*0.1);
            let p=vec![[x-bar,y-arm],[x+bar,y-arm],[x+bar,y-bar],[x+arm,y-bar],[x+arm,y+bar],[x+bar,y+bar],[x+bar,y+arm],[x-bar,y+arm],[x-bar,y+bar],[x-arm,y+bar],[x-arm,y-bar],[x-bar,y-bar]];
            cut_field(c,T3,vec![p.clone()],0.94,0.,0.5);lip(c,p,2.6,0.85,0.1);
            c.add(discs(vec![[x,y,arm*1.24]],T4,1.2,0.5),motion(0.2,0.5,0.,0.));
        }
        "louvre-slats"=>{
            let holes=(0..6).map(|i|{let j=i as f64;let y=h*(0.08+j*0.1);let lean=h*0.03;let t=h*(0.05-j*0.004);vec![[-b,y],[w+b,y-lean],[w+b,y-lean+t],[-b,y+t]]}).collect();
            cut_field(c,T4,holes,0.94,0.,0.5);c.add(fill(rect(w*0.1,h*0.72,w*0.08,h*0.2),T2,0.9),motion(0.2,0.55,0.,h*0.1));
        }
        "ring-eye"=>{
            let(x,y,inner,outer)=(w*0.5,h*0.5,unit*0.31,unit*0.44);let holes=(0..12).map(|i|sector(x,y,inner,outer,i as f64/12.*TAU+0.03,(i+1)as f64/12.*TAU-0.03,8)).collect();
            cut_field(c,T3,holes,0.94,0.,0.5);c.add(discs(vec![[x,y,inner],[x,y,outer]],INK,2.4,0.85),motion(0.12,0.5,0.,0.));
        }
        "notch-stack"=>{
            let holes=(0..4).map(|i|{let j=i as f64;let size=unit*(0.26-j*0.05);rect(w*(0.6+j*0.06),h*(0.1+j*0.19),size,size)}).collect::<Vec<_>>();
            cut_field(c,T4,holes.clone(),0.94,0.,0.5);for(i,p)in holes.into_iter().enumerate(){lip(c,p,2.,0.75,0.1+i as f64*0.04);}
        }
        "wedge-gap"=>{
            let x=w*(0.4+noise(s,3,137)*0.2);let p=vec![[w*0.1,-b],[w*0.92,-b],[x,h*0.56]];
            cut_field(c,T3,vec![p.clone()],0.94,0.,0.5);lip(c,p,3.,0.9,0.08);
            c.add(lines(vec![[x,h*0.58,x,h+b]],T4,1.6,0.6),motion(0.18,0.5,0.,h*0.12));
        }
        "dot-sieve"=>{
            let mut holes=vec![];for row in 0..6{for col in 0..5{let den=1.-col as f64/4.5;if noise(s,row*9+col,139)>den{continue;}
                let x=w*(0.06+col as f64*0.105)+if row%2==0{0.}else{w*0.05};holes.push(circle(x,h*(0.1+row as f64*0.16),unit*0.045*den+unit*0.012,18));}}
            cut_field(c,T2,holes,0.92,0.,0.5);
        }
        _=>return false
    }true
}
fn signal(c:&mut Composition,name:&str)->bool{
    let(w,h,b,s)=(c.w,c.h,c.bleed,c.seed);let unit=w.min(h);let(cx,cy)=(w*0.5,h*0.5);
    match name{
        "sight-mark"=>{
            field(c,T1,0.92);c.add(lines(vec![[-b,cy,w+b,cy],[cx,-b,cx,h+b]],T4,1.4,0.6),motion(0.04,0.55,w*0.1,0.));
            c.add(fill(rect(w*0.24,h*0.36,w*0.52,h*0.28),T3,0.94),motion(0.1,0.55,0.,h*0.06));c.add(outline(rect(w*0.2,h*0.32,w*0.6,h*0.36),INK,2.4,0.85),motion(0.16,0.5,0.,0.));
            for(i,(fx,fy,sx,sy))in [(0.2,0.32,1.,1.),(0.8,0.32,-1.,1.),(0.2,0.68,1.,-1.),(0.8,0.68,-1.,-1.)].into_iter().enumerate(){let(x,y)=(w*fx,h*fy);
                c.add(lines(vec![[x,y,x+sx*w*0.04,y],[x,y,x,y+sy*h*0.05]],INK,3.,0.8),motion(0.2+i as f64*0.03,0.5,0.,0.));}
        }
        "dial-scale"=>{
            field(c,T2,0.92);c.add(fill(sector(cx,cy,unit*0.34,unit*0.44,0.,TAU-0.006,60),T4,0.92),motion(0.05,0.6,0.,0.));
            let ticks=(0..24).map(|i|{let a=i as f64/24.*TAU;let r=unit*if i%6==0{0.46}else{0.475};[cx+a.cos()*r,cy+a.sin()*r,cx+a.cos()*unit*0.5,cy+a.sin()*unit*0.5]}).collect();
            c.add(lines(ticks,INK,1.6,0.7),motion(0.14,0.55,0.,0.));
            let a=(0.4+noise(s,5,149)*0.5)*TAU;c.add(fill(axis_rect(cx+a.cos()*unit*0.2,cy+a.sin()*unit*0.2,unit*0.4,unit*0.035,a),INK,0.9),motion(0.2,0.5,0.,0.));
        }
        "chevron-run"=>{
            field(c,T1,0.92);for i in 0..5{let j=i as f64;let y=h*(0.02+j*0.24);let rise=h*0.12;let t=h*0.07;let p=vec![[-b,y],[w*0.5,y-rise],[w+b,y],[w+b,y+t],[w*0.5,y-rise+t],[-b,y+t]];
                c.add(fill(p,if i==2{T4}else{T3},if i==2{0.95}else{0.7}),motion(j*0.04,0.55,0.,-h*0.12));}
        }
        "tally-column"=>{
            let x=w*0.82;field(c,T1,0.92);let marks=(0..11).map(|i|{let y=h*(0.1+i as f64*0.075);[x,y,x+w*if i%4==0{0.12}else{0.06},y]}).collect();
            c.add(lines(marks,T4,2.4,0.75),motion(0.06,0.6,w*0.1,0.));c.add(fill(rect(x-w*0.02,h*0.4,w*0.16,h*0.12),T4,0.95),motion(0.16,0.55,w*0.14,0.));
            c.add(lines(vec![[x,h*0.06,x,h*0.92]],INK,1.6,0.6),motion(0.2,0.5,0.,0.));
        }
        "grid-focus"=>{
            let(left,top,cw,ch)=(w*0.08,h*0.12,w*0.84/4.,h*0.76/3.);let cell=|col:f64,row:f64|rect(left+cw*col,top+ch*row,cw,ch);
            cut_field(c,T2,vec![cell(0.,0.),cell(3.,2.)],0.94,0.,0.5);lip(c,cell(0.,0.),2.,0.7,0.1);lip(c,cell(3.,2.),2.,0.7,0.14);
            c.add(fill(cell(3.,0.),T4,0.95),motion(0.08,0.55,w*0.08,0.));
            let v=(0..=4).map(|i|{let x=left+cw*i as f64;[x,top,x,top+ch*3.]}).chain((0..=3).map(|i|{let y=top+ch*i as f64;[left,y,left+cw*4.,y]})).collect();
            c.add(lines(v,T4,1.2,0.6),motion(0.16,0.55,0.,0.));
        }
        "axis-caps"=>{
            let cy=h*0.42;let a=FRAC_PI_2+0.12;let bar=axis_rect(cx,cy,flow_span(c),unit*0.22,a);let port=circle(cx,cy,unit*0.08,32);
            cut_field(c,T1,vec![port.clone()],0.92,0.,0.5);c.add(fill_holes(bar,vec![port],T4,0.94),motion(0.05,0.6,0.,0.));
            c.add(discs(vec![[cx,cy,unit*0.08]],INK,2.4,0.85),motion(0.12,0.5,0.,0.));
            for(i,side)in [1.,-1.].into_iter().enumerate(){let d=unit*0.46*side;c.add(fill(axis_rect(cx+a.cos()*d,cy+a.sin()*d,unit*0.1,unit*0.34,a),INK,0.85),motion(0.16+i as f64*0.04,0.5,0.,0.));}
        }
        "strobe-slats"=>{
            field(c,T1,0.92);let mut x=w*0.03;
            for(i,f)in [0.06,0.03,0.09,0.04,0.34,0.04,0.08,0.03,0.06].into_iter().enumerate(){let wide=f>0.2;c.add(fill(rect(x,-b,w*f,h+2.*b),if wide{T2}else{T4},if wide{0.9}else{0.85}),motion(i as f64*0.03,0.55,0.,if i%2==0{h*0.14}else{-h*0.14}));x+=w*(f+0.02);}
        }
        "offset-plate"=>{
            let step=unit*0.06;let(x,y)=(w*0.72,h*0.36);let hole=circle(x,y,unit*0.05,28);
            cut_field(c,T1,vec![hole.clone()],0.9,0.,0.5);
            for(i,t)in [T2,T3,T4].into_iter().enumerate(){let j=i as f64;let p=rect(w*0.2+step*j,h*0.2+step*j,w*0.5,h*0.5);
                c.add(fill_holes(p,vec![hole.clone()],t,if i==2{0.95}else{0.8}),motion(j*0.06,0.55,-step*2.,-step));}
            c.add(discs(vec![[x,y,unit*0.05]],INK,2.,0.8),motion(0.22,0.5,0.,0.));
        }
        "radial-comb"=>{
            let(x,y)=(w*1.06,h*1.1);let reach=w.hypot(h)*1.3;field(c,T2,0.92);
            let rays=(0..11).map(|i|{let a=PI+0.16+i as f64*0.062;[x,y,x+a.cos()*reach,y+a.sin()*reach]}).collect();
            c.add(lines(rays,T4,2.6,0.8),motion(0.06,0.6,0.,0.));let p=vec![[x,y],[x+(PI+0.44).cos()*reach,y+(PI+0.44).sin()*reach],[x+(PI+0.56).cos()*reach,y+(PI+0.56).sin()*reach]];
            c.add(fill(p,T4,0.95),motion(0.14,0.6,0.,0.));c.add(hatch(&rect(w*0.06,h*0.08,w*0.2,h*0.14),hatch_spec(s,151,1.),T4,0.4),Motion{grow:true,..motion(0.24,0.6,0.,0.)});
        }
        "bracket-target"=>{
            let p=rect(w*0.28,h*0.54,w*0.44,h*0.34);cut_field(c,T3,vec![p.clone()],0.94,0.,0.5);lip(c,p,2.4,0.85,0.08);let arm=unit*0.08;
            for(i,(fx,fy,sx,sy))in [(0.28,0.54,1.,1.),(0.72,0.54,-1.,1.),(0.28,0.88,1.,-1.),(0.72,0.88,-1.,-1.)].into_iter().enumerate(){
                let x=w*fx+sx*w*0.03;let y=h*fy+sy*h*0.04;c.add(lines(vec![[x,y,x+sx*arm,y],[x,y,x,y+sy*arm]],INK,3.5,0.9),motion(0.12+i as f64*0.04,0.5,sx*w*0.05,0.));}
            c.add(lines(vec![[w*0.1,h*0.44,w*0.9,h*0.44]],T4,1.6,0.6),motion(0.24,0.5,-w*0.1,0.));
        }
        _=>return false
    }true
}
fn channel(c:&Composition,o:f64,w:f64)->Poly{let p=across_point(c,o);axis_rect(p[0],p[1],flow_span(c),w,channel_axis())}
fn add_rails(c:&mut Composition,o:f64,width:f64,alpha:f64){let a=channel_axis();let half=flow_span(c)/2.;
    for(i,side)in [-1.,1.].into_iter().enumerate(){let p=flow_point(c,-half,o+side*width);let q=flow_point(c,half,o+side*width);
        c.add(lines(vec![[p[0],p[1],q[0],q[1]]],T4,1.4,alpha),motion(0.18+i as f64*0.03,0.5,a.cos()*c.w*0.08,a.sin()*c.h*0.08));}}
fn corridor(c:&mut Composition,name:&str)->bool{
    let(w,h)=(c.w,c.h);let unit=w.min(h);let a=channel_axis();
    match name{
        "flow-channel"=>{
            let p=channel(c,w*0.26,unit*0.3);cut_field(c,T3,vec![p.clone()],0.94,0.,0.5);lip(c,p,2.6,0.85,0.08);add_rails(c,w*0.26,unit*0.19,0.55);
        }
        "twin-channel"=>{
            let slots=vec![channel(c,-w*0.34,unit*0.16),channel(c,w*0.34,unit*0.16)];
            cut_field(c,T4,slots.clone(),0.94,0.,0.5);for(i,p)in slots.into_iter().enumerate(){lip(c,p,2.4,0.8,0.1+i as f64*0.04);}
        }
        "reed-run"=>{
            let mut slots=vec![];for side in [-1.,1.]{for i in 0..4{slots.push(channel(c,side*w*(0.22+i as f64*0.08),unit*0.035));}}
            cut_field(c,T2,slots,0.9,0.,0.5);add_rails(c,0.,w*0.17,0.4);
        }
        "taper-channel"=>{
            let half=flow_span(c)/2.;let wide=unit*0.24;let narrow=unit*0.06;let o=w*0.24;
            let p=vec![flow_point(c,-half,o-wide),flow_point(c,-half,o+wide),flow_point(c,half,o+narrow),flow_point(c,half,o-narrow)];
            cut_field(c,T3,vec![p.clone()],0.94,0.,0.5);lip(c,p,2.6,0.85,0.08);
        }
        "chain-ports"=>{
            let o=w*0.28;let spacing=h*0.26;let ports=[-1.5,-0.5,0.5,1.5].map(|i|flow_point(c,i*spacing,o));let holes=ports.iter().map(|p|circle(p[0],p[1],unit*0.11,40)).collect();
            cut_field(c,T4,holes,0.94,0.,0.5);c.add(discs(ports.iter().map(|p|[p[0],p[1],unit*0.11]).collect(),INK,2.4,0.85),motion(0.1,0.55,0.,0.));
            let p=flow_point(c,-spacing*2.4,o);let q=flow_point(c,spacing*2.4,o);c.add(lines(vec![[p[0],p[1],q[0],q[1]]],T2,1.6,0.6),motion(0.18,0.5,0.,0.));
        }
        "dash-channel"|"window-run"=>{
            let window=name=="window-run";let o=w*if window{0.27}else{0.24};let step=h*if window{0.36}else{0.32};
            let slots=[-1.5,-0.5,0.5,1.5].into_iter().map(|i|{let[x,y]=flow_point(c,i*step,o);if window{let sz=unit*0.2;rotated_poly(rounded(x-sz,y-sz*0.62,sz*2.,sz*1.24,sz*0.3,6),x,y,a+FRAC_PI_2)}else{axis_rect(x,y,step*0.72,unit*0.22,a)}}).collect::<Vec<_>>();
            cut_field(c,if window{T4}else{T3},slots.clone(),0.94,0.,0.5);for(i,p)in slots.into_iter().enumerate(){lip(c,p,if window{2.4}else{2.2},if window{0.85}else{0.8},0.08+i as f64*0.03);}
        }
        "bridge-span"=>{
            let p=channel(c,0.,unit*0.62);cut_field(c,T4,vec![p.clone()],0.94,0.,0.5);lip(c,p,2.6,0.8,0.08);
            let band=axis_rect(w/2.,h/2.,flow_span(c),h*0.46,a+FRAC_PI_2);
            c.add(fill(band.clone(),T3,0.95),motion(0.12,0.6,-w*0.16,0.));c.add(outline(band,INK,2.,0.7),motion(0.2,0.5,w*0.1,0.));
        }
        "braid-channel"=>{
            let pitch=h*0.42;let mut slots=vec![];for side in [-1.,1.]{for i in -1..=1{let p=flow_point(c,i as f64*pitch+side*pitch*0.5,side*w*0.32);slots.push(axis_rect(p[0],p[1],pitch*0.78,unit*0.16,a));}}
            cut_field(c,T3,slots.clone(),0.94,0.,0.5);for(i,p)in slots.into_iter().enumerate(){lip(c,p,2.2,0.8,0.08+i as f64*0.025);}
        }
        "port-ladder"=>{
            let o=w*0.3;let p=channel(c,o,unit*0.14);cut_field(c,T2,vec![p.clone()],0.94,0.,0.5);lip(c,p,2.2,0.8,0.08);
            let rungs=(0..9).map(|i|{let d=(i as f64-4.)*h*0.13;let p=flow_point(c,d,o-unit*0.09);let q=flow_point(c,d,o-unit*if i%3==0{0.22}else{0.15});[p[0],p[1],q[0],q[1]]}).collect();
            c.add(lines(rungs,T4,2.,0.7),motion(0.14,0.6,0.,0.));
        }
        _=>return false
    }true
}
fn mass(c:&mut Composition,p:Poly,t:u32,delay:f64,dx:f64,dy:f64,edge:f64){
    c.add(fill(p.clone(),t,0.95),motion(delay,0.6,dx,dy));
    if edge>0.{c.add(outline(p,INK,edge,0.8),motion(delay+0.06,0.5,dx*0.6,dy*0.6));}
}
fn ground(c:&mut Composition,t:u32){field(c,t,0.94);}
fn ruling(c:&mut Composition,p:Poly,salt:u32,t:u32,alpha:f64){
    c.add(hatch(&p,hatch_spec(c.seed,salt,0.7),t,alpha),Motion{grow:true,..motion(0.16,0.65,0.,0.)});
}
fn survey(c:&mut Composition,count:usize){
    let(w,h,b,s)=(c.w,c.h,c.bleed,c.seed);
    let p=(0..count.max(1)).map(|i|{let anchor=h*(0.16+(i as f64*0.31+f64::from(s%7)*0.04)%0.7);let lean=h*if i%2==0{0.22}else{-0.16};[-b,anchor-lean,w+b,anchor+lean]}).collect();
    c.add(lines(p,PAPER,1.,0.45),motion(0.22,0.7,w*0.2,0.));
}
fn corner_ticks(c:&mut Composition){
    let(w,h)=(c.w,c.h);let inset=w.min(h)*0.06;let arm=w.min(h)*0.05;
    for(i,side)in [1.,-1.].into_iter().enumerate(){let x=if side>0.{inset}else{w-inset};let y=if side>0.{inset}else{h-inset};
        c.add(lines(vec![[x,y,x+side*arm,y],[x,y,x,y+side*arm]],PAPER,1.6,0.6),motion(0.26+i as f64*0.04,0.5,0.,0.));}
}
fn wire(c:&mut Composition,x:f64,y:f64,r:f64){
    c.add(grouped(polyline(scribble(c.seed,199,0.,0.,r,1.),PAPER,1.2,0.4),0.,[x,y]),Motion{drift:true,..motion(0.3,0.6,0.,0.)});
}
fn monolith(c:&mut Composition,name:&str)->bool{
    let(w,h,b,s)=(c.w,c.h,c.bleed,c.seed);let ww=w+2.*b;let hh=h+2.*b;let unit=w.min(h);
    match name{
        "apex-mass"=>{
            let x=w*(0.46+noise(s,3,227)*0.12);let y=h*0.38;ground(c,T1);
            mass(c,vec![[-b,h+b],[x,y],[w+b,h+b]],T3,0.04,0.,h*0.1,2.4);
            ruling(c,vec![[x,y],[w+b,h+b],[x+w*0.24,h+b]],229,T4,0.5);survey(c,3);corner_ticks(c);wire(c,w*0.12,h*0.84,unit*0.09);
        }
        "ziggurat"=>{
            ground(c,T1);for(i,t)in [T4,T3,T3,T2].into_iter().enumerate(){let j=i as f64;let half=w*(0.44-j*0.09);let top=h*(0.9-j*0.13)-h*0.13;
                mass(c,rect(w/2.-half,top,half*2.,h*0.13+b),t,0.04+j*0.05,0.,h*0.08,2.);}
            survey(c,2);corner_ticks(c);
        }
        "slab-wall"=>{
            let edge=w*0.36;ground(c,T1);mass(c,rect(edge,-b,w-edge+b,hh),T3,0.04,0.,0.,0.);
            c.add(lines(vec![[edge,-b,edge,h+b]],INK,3.5,0.9),motion(0.1,0.55,w*0.06,0.));ruling(c,rect(w*0.62,h*0.1,w*0.3,h*0.8),233,T4,0.5);survey(c,3);wire(c,w*0.16,h*0.24,unit*0.08);
        }
        "cantilever"=>{
            ground(c,T1);mass(c,rect(0.16*w,h*0.5,w*0.1,h*0.5+b),T4,0.02,0.,h*0.1,0.);
            mass(c,rect(-b,h*0.34,w*0.78+b,h*0.16),T3,0.08,-w*0.14,0.,2.4);
            ruling(c,rect(w*0.3,h*0.36,w*0.44,h*0.12),239,PAPER,0.35);survey(c,2);corner_ticks(c);
        }
        "pylon-pair"=>{
            let p=rect(w*0.26,h*0.3,w*0.48,h*0.7+b);cut_field(c,T1,vec![p.clone()],0.94,0.,0.5);lip(c,p,2.,0.6,0.12);
            for(i,x)in [0.1,0.74].into_iter().enumerate(){mass(c,rect(w*x,h*0.28,w*0.16,h*0.72+b),T4,0.04+i as f64*0.05,0.,h*0.08,2.);}
            mass(c,rect(w*0.04,h*0.14,w*0.92,h*0.16),T3,0.14,0.,-h*0.1,2.4);survey(c,2);
        }
        "bunker-slit"=>{
            let p=rect(-b,h*0.62,ww,h*0.06);cut_field(c,T1,vec![p],0.94,0.,0.5);
            c.add(fill(rect(-b,h*0.34,ww,h*0.28),T4,0.95),motion(0.05,0.6,0.,-h*0.08));
            c.add(fill(rect(-b,h*0.68,ww,h*0.32+b),T4,0.95),motion(0.08,0.6,0.,h*0.1));
            c.add(lines(vec![[-b,h*0.34,w+b,h*0.34]],INK,3.,0.85),motion(0.14,0.5,0.,0.));ruling(c,rect(w*0.08,h*0.72,w*0.36,h*0.2),241,PAPER,0.3);survey(c,2);
        }
        "plinth-stack"=>{
            ground(c,T1);mass(c,rect(w*0.06,h*0.72,w*0.88,h*0.28+b),T4,0.04,0.,0.,2.);mass(c,rect(w*0.16,h*0.52,w*0.68,h*0.2),T3,0.08,0.,0.,2.);
            mass(c,rect(w*0.28,h*0.34,w*0.44,h*0.18),T2,0.14,0.,h*0.06,2.4);ruling(c,rect(w*0.2,h*0.76,w*0.6,h*0.16),243,T4,0.5);survey(c,3);corner_ticks(c);
        }
        "buttress-run"=>{
            cut_field(c,T1,vec![rect(-b,h*0.42,ww,h*0.58+b)],0.94,0.,0.5);
            for i in 0..5{let j=i as f64;let left=w*(j*0.2+0.01);mass(c,vec![[left,h+b],[left+w*0.09,h*0.42],[left+w*0.17,h+b]],if i%2==0{T4}else{T3},0.04+j*0.04,0.,h*0.12,2.);}
            c.add(lines(vec![[-b,h*0.42,w+b,h*0.42]],INK,2.4,0.8),motion(0.2,0.5,-w*0.1,0.));survey(c,2);
        }
        "void-core"=>{
            let p=rect(w*0.22,h*0.34,w*0.56,h*0.46);cut_field(c,T3,vec![p.clone()],0.95,0.,0.5);lip(c,p,3.5,0.9,0.08);
            ruling(c,rect(w*0.04,h*0.36,w*0.14,h*0.42),247,T4,0.45);survey(c,3);corner_ticks(c);wire(c,w*0.86,h*0.86,unit*0.08);
        }
        "shear-block"=>{
            ground(c,T1);let(left,right,top,bottom,ct,cb)=(w*0.14,w*0.86,h*0.2,h*0.8,w*0.56,w*0.44);
            mass(c,vec![[left,top],[ct,top],[cb,bottom],[left,bottom]],T3,0.04,-w*0.08,-h*0.03,2.);
            mass(c,vec![[ct+w*0.03,top+h*0.04],[right,top+h*0.04],[right,bottom+h*0.04],[cb+w*0.03,bottom+h*0.04]],T4,0.1,w*0.08,h*0.03,2.);
            survey(c,2);c.add(outline(rect(w*0.1,h*0.16,w*0.8,h*0.68),PAPER,1.2,0.35),motion(0.28,0.55,0.,0.));
        }
        _=>return false
    }true
}
fn terrain(c:&mut Composition,name:&str)->bool{
    let(w,h,b,s)=(c.w,c.h,c.bleed,c.seed);let ww=w+2.*b;let unit=w.min(h);
    match name{
        "ridge-line"=>{
            let lift=noise(s,5,251)*0.06;ground(c,T1);mass(c,vec![[-b,h*(0.68+lift)],[w*0.34,h*(0.4+lift)],[w*0.62,h*(0.58+lift)],[w+b,h*(0.34+lift)],[w+b,h+b],[-b,h+b]],T3,0.04,0.,h*0.08,2.4);
            ruling(c,vec![[w*0.34,h*(0.42+lift)],[w*0.62,h*(0.6+lift)],[w*0.62,h+b],[w*0.34,h+b]],253,T4,0.45);survey(c,3);corner_ticks(c);wire(c,w*0.1,h*0.86,unit*0.08);
        }
        "chasm"=>{
            cut_field(c,T1,vec![rect(w*0.46,-b,w*0.1,h+2.*b)],0.94,0.,0.5);
            mass(c,rect(-b,h*0.3,w*0.46+b,h*0.7+b),T3,0.04,-w*0.1,0.,2.);
            mass(c,rect(w*0.56,h*0.2,w*0.44+b,h*0.8+b),T4,0.08,w*0.1,0.,2.);survey(c,2);
        }
        "overhang"=>{
            ground(c,T1);mass(c,rect(-b,-b,ww,h*0.34+b),T4,0.04,0.,-h*0.1,3.);
            mass(c,rect(w*0.72,h*0.34,w*0.28+b,h*0.66+b),T3,0.08,w*0.1,0.,0.);
            c.add(fill(rect(-b,h*0.34,ww,h*0.14),T2,0.5),motion(0.16,0.6,0.,0.));survey(c,3);corner_ticks(c);
        }
        "step-well"=>{
            let shaft=rect(w*0.36,h*0.6,w*0.28,h*0.4+b);cut_field(c,T2,vec![shaft.clone()],0.94,0.,0.5);
            for(i,(x,y,wi,t))in [(0.14,0.3,0.72,T3),(0.24,0.44,0.52,T4)].into_iter().enumerate(){
                c.add(fill_holes(rect(w*x,h*y,w*wi,h*(1.-y)+b),vec![shaft.clone()],t,0.95),motion(0.06+i as f64*0.06,0.6,0.,h*0.06));}
            lip(c,shaft,3.,0.85,0.18);survey(c,2);
        }
        "pier-row"=>{
            cut_field(c,T1,vec![rect(-b,h*0.46,ww,h*0.54+b)],0.94,0.,0.5);
            for(i,x)in [0.04,0.28,0.52,0.76].into_iter().enumerate(){mass(c,rect(w*x,h*0.46,w*0.14,h*0.54+b),T4,0.06+i as f64*0.04,0.,h*0.1,0.);}
            mass(c,rect(-b,h*0.32,ww,h*0.16),T3,0.02,-w*0.12,0.,2.);survey(c,2);
        }
        "revetment"=>{
            ground(c,T1);mass(c,vec![[-b,h*0.72],[w*0.62,h*0.3],[w+b,h*0.34],[w+b,h+b],[-b,h+b]],T3,0.04,0.,h*0.1,2.4);
            let ribs=(0..9).map(|i|{let x=w*(0.04+i as f64*0.11);let top=h*(0.72-(x/(w*0.62))*0.42);[x,top.max(h*0.3)+h*0.03,x-w*0.03,h+b]}).collect();
            c.add(lines(ribs,T4,2.4,0.5),motion(0.16,0.65,0.,0.));survey(c,3);corner_ticks(c);
        }
        "tower-crop"=>{
            ground(c,T1);mass(c,rect(w*0.58,h*0.18,w*0.42+b,h*0.82+b),T4,0.04,w*0.08,h*0.06,3.);
            ruling(c,rect(w*0.62,h*0.26,w*0.12,h*0.6),257,PAPER,0.3);survey(c,2);wire(c,w*0.2,h*0.7,unit*0.1);corner_ticks(c);
        }
        "lintel"=>{
            ground(c,T1);mass(c,rect(-b,h*0.4,ww,h*0.2),T3,0.04,-w*0.16,0.,3.);
            for(i,x)in [0.18,0.66].into_iter().enumerate(){mass(c,rect(w*x,h*0.6,w*0.16,h*0.12),T4,0.12+i as f64*0.04,0.,h*0.06,0.);}
            survey(c,3);corner_ticks(c);
        }
        "rubble-fan"=>{
            let(x,y)=(-w*0.12,h*1.12);ground(c,T1);
            for i in 0..5{let j=i as f64;let angle=-1.24+j*0.19+noise(s,i,259)*0.05;let reach=w.hypot(h)*(0.5+j*0.09);
                let p=rotated_poly(rect(x+reach*0.34,y-h*0.06,reach*0.5,h*0.12+j*8.),x,y,angle);mass(c,p,if i%2==0{T3}else{T4},0.04+j*0.05,-w*0.06,h*0.06,2.);}
            survey(c,2);
        }
        "gnomon"=>{
            ground(c,T1);c.add(fill(vec![[w*0.42,h*0.86],[w+b,h*0.6],[w+b,h*0.78],[w*0.46,h*0.94]],T2,0.6),motion(0.1,0.65,w*0.1,0.));
            mass(c,vec![[w*0.3,h+b],[w*0.36,h*0.16],[w*0.42,h*0.16],[w*0.46,h+b]],T4,0.04,0.,h*0.08,2.);
            survey(c,3);corner_ticks(c);wire(c,w*0.8,h*0.82,unit*0.08);
        }
        _=>return false
    }true
}
fn monogatari(c:&mut Composition,name:&str)->bool{
    if !name.starts_with("monogatari-"){return false;}
    let(w,h,b,s)=(c.w,c.h,c.bleed,c.seed);let t=if name=="monogatari-flash"||noise(s,167,173)>0.5{T4}else{T1};
    c.add(fill(c.full(),t,1.),motion(0.,0.45,0.,0.));
    match name{
        "monogatari-card"=>c.add(lines(vec![[w*0.12,h*0.9,w*0.88,h*0.9]],PAPER,1.2,0.45),motion(0.22,0.6,w*0.15,0.)),
        "monogatari-rule"=>{
            let y=h*(0.62+noise(s,179,181)*0.08);c.add(fill(rect(-b,y,w+2.*b,h*0.012),PAPER,0.85),motion(0.12,0.55,-w*0.3,0.));
            c.add(lines(vec![[-b,y+h*0.05,w+b,y+h*0.05]],PAPER,1.,0.35),motion(0.2,0.6,w*0.2,0.));
        }
        "monogatari-edge"=>{
            let width=w*(0.1+noise(s,191,193)*0.05);let left=noise(s,197,199)>0.5;let p=rect(if left{-b}else{w-width},-b,width+b,h+2.*b);
            c.add(fill(p.clone(),if t==T4{T1}else{T4},0.95),motion(0.1,0.55,if left{-w*0.2}else{w*0.2},0.));
            c.add(hatch(&p,hatch_spec(s,211,1.),PAPER,0.2),Motion{grow:true,..motion(0.18,0.6,0.,0.)});
        }
        "monogatari-stack"=>c.add(lines(vec![[w*0.25,-b,w*0.25,h+b],[w*0.75,-b,w*0.75,h+b]],PAPER,1.1,0.4),motion(0.14,0.6,0.,h*0.12)),
        "monogatari-flash"=>c.add(cross_marks(&marks(s,223,w*0.1,h*0.18,4,w*0.05,10.,0.),PAPER,2.4,0.6),motion(0.2,0.5,-w*0.1,0.)),
        _=>return false
    }true
}
fn composition(w:f64,h:f64,seed:u32,profile:Profile)->Composition{
    let mut c=Composition::new(w,h,seed);
    let found=split(&mut c,profile.name)||band(&mut c,profile.name)||frame_composition(&mut c,profile.name)
        ||poster(&mut c,profile.name)||sparse(&mut c,profile.name)||cinema(&mut c,profile.name)
        ||charm(&mut c,profile.name)||aperture(&mut c,profile.name)||signal(&mut c,profile.name)
        ||corridor(&mut c,profile.name)||monolith(&mut c,profile.name)||terrain(&mut c,profile.name)||monogatari(&mut c,profile.name);
    debug_assert!(found,"unported original Tempera profile {}",profile.name);
    if profile.shared_decor{c.decor();}
    c
}
fn tessellate(record:&Record)->Option<gpui::Path<Pixels>>{
    let mut b=if record.stroke>0.{gpui::PathBuilder::stroke(px(record.stroke as f32))}else{gpui::PathBuilder::fill()};
    let p=|p:P|point(px(p[0]as f32),px(p[1]as f32));
    let polygon=|b:&mut gpui::PathBuilder,poly:&[P],close:bool|{
        if let Some((first,tail))=poly.split_first(){b.move_to(p(*first));for v in tail{b.line_to(p(*v));}if close{b.close();}}
    };
    match &record.shape{
        Shape::Polys(polys)=>for poly in polys{polygon(&mut b,poly,true);},
        Shape::Polyline(poly)=>polygon(&mut b,poly,false),
        Shape::Lines(lines)=>for l in lines{b.move_to(p([l[0],l[1]]));b.line_to(p([l[2],l[3]]));},
        Shape::Discs(discs)=>for [x,y,raw] in discs{let r=raw.max(0.5);let radii=p([r,r]);b.move_to(p([x-r,*y]));b.arc_to(radii,px(0.),true,false,p([x+r,*y]));b.arc_to(radii,px(0.),true,false,p([x-r,*y]));b.close();},
    }
    match b.build(){
        Ok(path) if !path.vertices.is_empty()=>Some(path),
        Ok(_)=>None,
        Err(err)=>{tracing::warn!("Tempera path tessellation failed: {err:?}");None}
    }
}
struct CachedRecord{path:gpui::Path<Pixels>,color:u32,alpha:f64}
struct CachedNode{motion:Node,records:Vec<CachedRecord>}
/// Keep original subpath tessellation out of the animation path. Only current
/// line's native scene is cached. GPUI's common D3D11/WGPU path rasterizer
/// receives transformed triangles, retaining the original odd-even cutouts.
pub(super) struct TemperaScene{pub profile:Profile,carry:f64,nodes:Vec<CachedNode>}
impl TemperaScene{
    pub fn new(seed:&str,line:usize,w:f32,h:f32)->Self{
        let(seed,profile)=selected(seed,line);Self::from_composition(composition(w as f64,h as f64,seed,profile),profile)
    }
    fn from_composition(c:Composition,profile:Profile)->Self{
        let nodes=c.nodes.into_iter().map(|mut n|{
            let records=std::mem::take(&mut n.records).into_iter().filter_map(|r|Some(CachedRecord{path:tessellate(&r)?,color:r.color,alpha:r.alpha})).collect();
            CachedNode{motion:n,records}
        }).collect();
        Self{profile,carry:c.carry,nodes}
    }
    pub fn paint(&self,position:f64,start:f64,end:f64,w:f32,h:f32,reduced:bool,window:&mut Window){
        let position=if reduced{end}else{position};let clip=Bounds::new(point(px(0.),px(0.)),size(px(w),px(h)));
        for n in &self.nodes{
            let f=frame(&n.motion,self.carry,position/1000.,start/1000.,end/1000.);
            if f.alpha<=0.0001{continue;}
            for record in &n.records{
                let path=transformed_path(&record.path,f);
                if !path.bounds.intersects(&clip){continue;}
                let mut color=gpui::rgb(record.color);color.alpha=(f.alpha*record.alpha).clamp(0.,1.)as f32;
                window.paint_path(path,color);
            }
        }
    }
}
fn transformed_path(path:&gpui::Path<Pixels>,f:Frame)->gpui::Path<Pixels>{
    let(s,c)=f.angle.sin_cos();let transform=|p:gpui::Point<Pixels>|{
        let x=f64::from(p.x.as_f32())*f.sx;let y=f64::from(p.y.as_f32())*f.sy;
        point(px((f.x+c*x-s*y)as f32),px((f.y+s*x+c*y)as f32))
    };
    let mut path=path.clone();
    let mut min=[f32::INFINITY;2];let mut max=[f32::NEG_INFINITY;2];
    for v in &mut path.vertices{v.xy_position=transform(v.xy_position);let(x,y)=(v.xy_position.x.as_f32(),v.xy_position.y.as_f32());min=[min[0].min(x),min[1].min(y)];max=[max[0].max(x),max[1].max(y)];}
    path.bounds=Bounds::new(point(px(min[0]),px(min[1])),size(px(max[0]-min[0]),px(max[1]-min[1])));path
}

#[cfg(test)]
mod tests{
    use super::*;
    fn points(record:&Record)->Vec<P>{
        match &record.shape{
            Shape::Polys(p)=>p.iter().flatten().copied().collect(),
            Shape::Lines(p)=>p.iter().flat_map(|s|[[s[0],s[1]],[s[2],s[3]]]).collect(),
            Shape::Polyline(p)=>p.clone(),
            Shape::Discs(p)=>p.iter().flat_map(|v|{let r=v[2].max(0.5);[[v[0]-r,v[1]-r],[v[0]+r,v[1]+r]]}).collect(),
        }
    }
    #[test]
    fn original_all_121_compositions_ordered_geometry_and_timing(){
        // Original program evaluated at 800x600, synthetic seed 17, time 0.8s.
        // For each profile record count and weighted paint-order sums of
        // color, stroke, alpha, geometry bounds, transform and point count.
        // Independent development comparison also checked every individual
        // record at two viewports, four seeds and three positions.
        for row in include_str!("tempera_golden.csv").lines(){
            let v=row.split(',').map(|s|s.parse::<f64>().unwrap()).collect::<Vec<_>>();
            let profile=PROFILES[v[0]as usize];let c=composition(800.,600.,17,profile);
            let mut sums=[0.;14];let mut count=0;
            for n in &c.nodes{let f=frame(n,c.carry,0.8,0.,3.);
                for r in &n.records{let p=points(r);let b=bounds(&p);count+=1;
                    let fields=[r.color as f64,r.stroke,r.alpha,b[0],b[1],b[2],b[3],f.x,f.y,f.angle,f.sx,f.sy,f.alpha/0.67,p.len()as f64];
                    for (i,val) in fields.into_iter().enumerate(){sums[i]+=val*count as f64;}
                }
            }
            assert_eq!(count,v[1]as usize,"{}",profile.name);
            for (i,sum) in sums.into_iter().enumerate(){assert!((sum-v[i+2]).abs()<1e-4,"{} field {i}: {sum} != {}",profile.name,v[i+2]);}
        }
    }
    #[test]
    fn actual_native_path_tessellation_and_affine_frames(){
        for profile in PROFILES{
            for(w,h,seed)in [(800.,600.,17),(2560.,1600.,4124212212)]{
                let c=composition(w,h,seed,profile);
                for n in &c.nodes{
                    let f=frame(n,c.carry,1.5,0.,3.);
                    for r in &n.records{
                        if points(r).is_empty(){continue;}
                        let path=tessellate(r).unwrap_or_else(||panic!("{} missing native path {:?}",profile.name,r));
                        let moved=transformed_path(&path,f);
                        assert_eq!(path.vertices.len(),moved.vertices.len());
                        assert!(moved.vertices.iter().all(|v|v.xy_position.x.as_f32().is_finite()&&v.xy_position.y.as_f32().is_finite()),"{}",profile.name);
                        assert!(moved.bounds.size.width.as_f32().is_finite());
                    }
                }
            }
        }
    }
    #[test]
    fn late_word_and_reduced_motion_pose(){
        let g=Letter{text:"A".into(),x:20.,y:0.,w:40.,start:1800.,end:2300.,timed:true,group:5,row:0,ordinal:0,r:0.5,r2:0.5};
        let line=Line{text:"A".into(),translation:None,start:1000.,end:4000.,w:80.,h:60.,font:gpui::Font::default(),font_size:50.,letters:vec![g.clone()]};
        let p=selected("Synthetic / Artist",2).1;
        assert_eq!(pose(&line,&g,p,true,1700.,1000.,660.,false,true).alpha,0.);
        let a=pose(&line,&g,p,true,2100.,1000.,660.,false,true);
        let b=pose(&line,&g,p,true,2400.,1000.,660.,true,true);
        let d=pose(&line,&g,p,true,2800.,1000.,660.,true,true);
        assert!(a.rotation!=b.rotation&&a.ghost>0.);
        assert_eq!((b.x,b.y,b.rotation,b.scale,b.ghost),(d.x,d.y,d.rotation,d.scale,d.ghost));
        assert_eq!(pose(&line,&g,p,false,2800.,1000.,660.,false,true).alpha,0.);
    }
}
