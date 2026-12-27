//! Native 3D camera and welded particle geometry for ListenFree's original
//! Diorama scene. Semantic port of the owner's pinned FoliaScene and
//! diorama_geometry.h, upstream chthollyphile/folia-major
//! dc5a07e672b5febffa9219448c74d21987e8cc00 (AGPL-3.0, retained license).
use super::folia_layout::{Line,Letter};
use gpui::Rgba;
use std::{f32::consts::PI,ops::{Add,Sub,Mul,Neg}};

#[derive(Clone,Copy,Debug,Default,PartialEq)]
pub(super) struct V(pub [f32;3]);
impl V{
 pub fn new(x:f32,y:f32,z:f32)->Self{Self([x,y,z])}
 fn dot(self,b:Self)->f32{self.0[0]*b.0[0]+self.0[1]*b.0[1]+self.0[2]*b.0[2]}
 fn cross(self,b:Self)->Self{Self::new(self.0[1]*b.0[2]-self.0[2]*b.0[1],self.0[2]*b.0[0]-self.0[0]*b.0[2],self.0[0]*b.0[1]-self.0[1]*b.0[0])}
 fn len(self)->f32{self.dot(self).sqrt()}
 fn normalized(self)->Self{let n=self.len();if n>1e-8{self*(1./n)}else{Self::default()}}
 fn rotate(self,axis:Self,radians:f32)->Self{let (s,c)=radians.sin_cos();let a=axis.normalized();self*c+a.cross(self)*s+a*(a.dot(self)*(1.-c))}
}
impl Add for V{type Output=Self;fn add(self,b:Self)->Self{Self::new(self.0[0]+b.0[0],self.0[1]+b.0[1],self.0[2]+b.0[2])}}
impl Sub for V{type Output=Self;fn sub(self,b:Self)->Self{self+(-b)}}
impl Mul<f32> for V{type Output=Self;fn mul(self,s:f32)->Self{Self(self.0.map(|x|x*s))}}
impl Neg for V{type Output=Self;fn neg(self)->Self{self*(-1.)}}

fn sat(v:f32)->f32{v.clamp(0.,1.)}
fn smooth(v:f32)->f32{let t=sat(v);t*t*(3.-2.*t)}
fn mix(a:f32,b:f32,t:f32)->f32{a+(b-a)*t}
fn hash(s:&str)->u32{s.encode_utf16().fold(2166136261u32,|h,c|(h^u32::from(c)).wrapping_mul(16777619))}
fn random(seed:&str,n:usize)->f32{(hash(&format!("{seed}{n}"))%100000)as f32/100000.}
fn unit(line:&Line)->f32{let u=0.68/line.font_size.max(1.);u*(6.5/(line.w*u).max(0.01)).min(1.)}

#[derive(Clone,Copy,Debug)]
pub(super) struct Plane{pub origin:V,pub right:V,pub up:V,pub forward:V,pub shot:usize}
pub(super) fn compile(count:usize,seed:&str)->Vec<Plane>{
    let mut result=Vec::with_capacity(count);
    let mut origin=V::default();let mut forward=V::new(0.,0.,1.);let mut right=V::new(1.,0.,0.);let mut up=V::new(0.,-1.,0.);
    for i in 0..count{
        let r=random(seed,i*7);let s=random(seed,i*7+1);
        if i!=0{
            let old=forward;
            forward=forward.rotate(up,((r-0.5)*35.).to_radians()).rotate(right,((s-0.5)*22.).to_radians()).normalized();
            let axis=old.cross(forward);if axis.len()>1e-6{
                let angle=old.dot(forward).clamp(-1.,1.).acos();
                right=right.rotate(axis,angle).normalized();up=up.rotate(axis,angle).normalized();
            }
            origin=origin+forward*8.;
        }
        let shot=(hash(&format!("{seed}{}",i/3)).wrapping_add((i%3)as u32)&0x7fffffff)as usize;
        result.push(Plane{origin:origin+right*((r-0.5)*2.4)+up*((s-0.5)*1.6),right,up,forward,shot});
    }
    result
}
#[derive(Clone,Copy,Debug)]
struct Rig{eye:V,target:V,down:V,roll:f32,distance:f32}
#[derive(Clone,Copy,Debug)]
pub(super) struct Camera{pub eye:V,pub forward:V,pub right:V,pub down:V,pub focal:f32,pub distance:f32,pub width:f32,pub height:f32}
impl Camera{
    pub fn rows(self)->[[f32;4];3]{
        let row=|v:V|[v.0[0],v.0[1],v.0[2],-v.dot(self.eye)];
        [row(self.right),row(self.down),row(self.forward)]
    }
    pub fn project(self,world:V)->Option<(f32,f32,f32)>{
        let relative=world-self.eye;let z=relative.dot(self.forward);if z<=0.3{return None;}
        Some((self.width*0.5+relative.dot(self.right)*self.focal/z,self.height*0.47+relative.dot(self.down)*self.focal/z,z))
    }
}
fn rig(lines:&[Line],planes:&[Plane],seed:&str,i:usize,time:f64,w:f32,h:f32,reduced:bool,timing:bool)->Rig{
    let line=&lines[i];let plane=planes[i];let end=lines.get(i+1).map_or(line.end,|l|l.start);
    let p=if reduced{0.5}else{sat(((time-line.start)/(end-line.start).max(100.))as f32)};
    let e=smooth(p);let dir=if random(seed,i*17+2)<0.5{-1.}else{1.};
    let u=unit(line);let tan=(55.*PI/360.).tan();
    let fit=(line.w*u/(2.*tan*(w/h.max(1.))*0.76).max(0.01)).max(line.h*u/(2.*tan*0.64));
    let hero=(fit/0.72).max(5.2);
    let(mut back,mut side,mut lift,mut roll)=(hero,0.,0.35,0.);
    if !reduced{match plane.shot%13{
        0=>{back=hero*(1.5-0.8*e);lift=0.6-0.25*e;}
        1=>{back=hero*(0.85+1.15*e);lift=0.5+1.7*e;}
        2=>{let theta=dir*0.55*(2.*e-1.);side=hero*theta.sin();back=hero*theta.cos();lift=0.9;}
        3=>{side=dir*hero*0.34*(PI*p).sin();back=hero*1.06;lift=0.62;}
        4=>{lift=if dir>0.{mix(-1.5,2.4,e)}else{mix(2.4,-1.4,e)};back=hero*1.05;}
        5=>{lift=0.5+0.3*(p*PI).sin();}
        6=>{side=hero*(dir*0.4*e).sin()*1.1;back=hero*(1.+0.35*e);lift=0.8+1.2*e;}
        7=>{side=hero*(dir*0.7*(2.*e-1.)).sin()*0.85;back=hero*(1.05-0.1*e);lift=-0.3+2.4*e;roll=dir*mix(-5.,5.,e);}
        8=>{side=dir*hero*0.45*(2.*e-1.);lift=1.4-0.9*(PI*e).sin();back=hero*1.02;roll=dir*mix(3.,-3.,e);}
        9=>{side=dir*hero*(0.7-1.4*e);back=hero*(0.78+0.12*(PI*e).sin());lift=0.55;}
        10=>{side=dir*hero*0.16*(e*PI*2.).sin();lift=1.1+0.5*(e*PI*2.+1.).sin();back=hero*(1.05+0.06*(e*PI*2.).sin());}
        11=>{side=dir*hero*0.22*e;lift=0.5+1.4*e;back=hero*(1.15-0.25*e);}
        _=>{let theta=dir*0.5*(PI*e).sin();side=hero*theta.sin()*1.3;back=hero*(1.05+0.12*(1.-theta.cos()));lift=0.5+0.5*(PI*e).sin();}
    }}
    let mut head=0.;let mut total=0.;
    if !reduced&&timing{
        for g in &line.letters{
            if !g.timed{continue;}let d=if time<g.start{g.start-time}else if time>g.end{time-g.end}else{0.};
            let weight=(-d*d/245000.).exp()as f32;
            head+=(g.x+g.w/2.-line.w/2.)*u*weight;total+=weight;
        }
        if total>0.{head=head/total*0.18;}
    }
    let clock=if reduced{0.}else{(time/1000.)as f32};
    let drift=if reduced{0.}else{(clock*0.17+random(seed,91)*2.*PI).sin()*0.10};
    let target=plane.origin+plane.right*head;
    Rig{eye:target-plane.forward*back+plane.right*(side+drift)-plane.up*lift,target,down:plane.up,roll,distance:back}
}
pub(super) fn camera(lines:&[Line],planes:&[Plane],seed:&str,active:usize,time:f64,w:f32,h:f32,reduced:bool,timing:bool)->Camera{
    let b=active.min(lines.len()-1);let a=b.saturating_sub(1);let incoming=rig(lines,planes,seed,b,time,w,h,reduced,timing);
    let mut shot=incoming;
    if a!=b&&!reduced{
        let outgoing=rig(lines,planes,seed,a,lines[b].start,w,h,reduced,timing);
        let end=lines.get(b+1).map_or(lines[b].end,|l|l.start);
        let duration=((end-lines[b].start)*0.38).clamp(80.,1400.);
        let t=smooth(((time-lines[b].start)/duration)as f32);
        let arc=(PI*t).sin().powi(2);
        shot.eye=outgoing.eye*(1.-t)+incoming.eye*t-planes[b].up*(arc*0.42);
        shot.target=outgoing.target*(1.-t)+incoming.target*t;
        shot.down=(outgoing.down*(1.-t)+incoming.down*t).normalized();
        shot.roll=mix(outgoing.roll,incoming.roll,t);shot.distance=mix(outgoing.distance,incoming.distance,t);
    }
    let forward=(shot.target-shot.eye).normalized();let right=forward.cross(shot.down).normalized();let down=right.cross(forward).normalized();
    let(s,c)=shot.roll.to_radians().sin_cos();
    Camera{eye:shot.eye,forward,right:right*c-down*s,down:right*s+down*c,focal:h/(2.*(55.*PI/360.).tan()),distance:shot.distance,width:w,height:h}
}

#[derive(Clone,Copy,Debug)]
pub(super) struct DioramaPose{pub x:f32,pub y:f32,pub scale:f32,pub alpha:f32,pub blur:f32,pub depth:f32,pub rotation:f32,pub yaw:f32,pub pitch:f32,pub light:f32,pub ghost:f32,pub lift:f32,pub ghost_scale:f32,pub color:Rgba}
pub(super) fn pose(line:&Line,g:&Letter,plane:Plane,camera:Camera,current:bool,time:f64,timing:bool,reduced:bool,accent:Rgba)->Option<DioramaPose>{
    let u=unit(line);let world=plane.origin+plane.right*((g.x+g.w/2.-line.w/2.)*u)+plane.up*((g.y+line.font_size*0.7-line.h/2.)*u);
    let(x,y,z)=camera.project(world)?;
    let timed=timing&&g.timed;let light=if timed{smooth(((time-g.start)/100.)as f32)*(1.-smooth(((time-g.end)/700.)as f32))}else{1.};
    let alpha=smooth((40.-z)/8.)*smooth((z-0.9)/1.1)*(if current{1.}else{0.23})*(if timed{0.5+0.5*smooth(((time-g.start)/160.)as f32)}else{1.});
    let after=time-g.end;let flight=if timed&&after>=0.&&!reduced{smooth((after/500.)as f32)}else{0.};
    let reveal=if timed{smooth(((time-g.start)/140.)as f32)}else{1.};
    let color=super::orbit_layout::color_mix(gpui::rgb(0xf2eee9),accent,reveal*0.88,1.);
    Some(DioramaPose{x:x-g.w/2.,y:y-line.font_size*0.7,scale:u*camera.focal/z,alpha,blur:if current||reduced{0.}else{((z-camera.distance).abs()*0.5).min(8.)},
        depth:-z,yaw:plane.right.dot(camera.forward).clamp(-1.,1.).asin().to_degrees(),pitch:-plane.up.dot(camera.forward).clamp(-1.,1.).asin().to_degrees(),
        rotation:plane.right.dot(camera.down).atan2(plane.right.dot(camera.right)).to_degrees(),light,ghost:0.6*(-after.max(0.)/600.).exp()as f32*flight,lift:-line.font_size*0.5*flight,ghost_scale:1.+0.3*flight,color})
}
/// Camera-space reading plane, exactly the four-corner projection and
/// clearance margins used by the original particle shader.
pub(super) fn focus_rect(line:&Line,plane:Plane,camera:Camera)->[f32;4]{
    let u=unit(line);let mut lo=[f32::INFINITY;2];let mut hi=[f32::NEG_INFINITY;2];
    for i in 0..4 {let world=plane.origin+plane.right*((if i%2==0{-1.}else{1.})*line.w*u*0.5)+plane.up*((if i/2==0{-1.}else{1.})*line.h*u*0.5);
        let Some((x,y,z))=camera.project(world)else{return[-10000.,-10000.,1.,1.]};if z<0.9{return[-10000.,-10000.,1.,1.]}
        for(k,p)in [x,y].into_iter().enumerate(){lo[k]=lo[k].min(p);hi[k]=hi[k].max(p);}
    } [(lo[0]+hi[0])*0.5,(lo[1]+hi[1])*0.5,(hi[0]-lo[0])*0.5+20.,(hi[1]-lo[1])*0.5+18.]
}

#[derive(Clone,Copy,Debug)]
struct Shape{kind:u8,center:V,scale:f32,stretch:f32,phase:f32,color:f32}
fn rnd(seed:u32,n:usize)->f32{let mut x=seed.wrapping_add((n as u32).wrapping_mul(0x9e3779b9));x^=x>>16;x=x.wrapping_mul(0x7feb352d);x^=x>>15;(x%10000)as f32/10000.}
fn add(shapes:&mut Vec<Shape>,seed:u32,kind:u8,x:f32,y:f32,z:f32,scale:f32,stretch:f32){shapes.push(Shape{kind,center:V::new(x,y,z),scale,stretch,phase:rnd(seed,shapes.len()+41)*2.*PI,color:(shapes.len()%2)as f32});}
fn pair(shapes:&mut Vec<Shape>,seed:u32,kind:u8,x:f32,y:f32,z:f32,scale:f32,stretch:f32){add(shapes,seed,kind,-x,y,z,scale,stretch);add(shapes,seed,kind,x,y,z,scale,stretch);}
fn shape_radius(s:Shape)->f32{s.scale*(match s.kind{0=>0.55_f32,1=>0.75,2=>0.9,_=>0.82}).max(s.stretch*0.55)*1.18}
fn formation(shot:usize,seed:u32,half_text:f32)->Vec<Shape>{
    let mut s=Vec::with_capacity(8);
    match shot%13{
        0=>{pair(&mut s,seed,0,4.3,-0.6,0.7,0.78,3.1);pair(&mut s,seed,0,5.9,0.6,5.5,1.,3.4);}
        1=>{pair(&mut s,seed,1,5.8,1.25,7.2,1.45,1.);pair(&mut s,seed,0,4.4,-1.4,2.2,0.8,1.5);pair(&mut s,seed,2,5.55,0.8,4.3,0.9,1.);}
        2=>for j in 0..6{let a=j as f32*PI/3.+rnd(seed,2)*0.6;add(&mut s,seed,if j==0{3}else{1},a.cos()*4.6,a.sin()*3.7,0.8+rnd(seed,j+10)*1.4,0.7+rnd(seed,j+20)*0.25,1.);}
        3=>for j in 0..3{pair(&mut s,seed,0,4.3,-0.4,0.5+j as f32*2.4,0.75,2.8);}
        4=>for j in 0..5{let a=PI*(0.15+0.7*j as f32/4.);add(&mut s,seed,0,a.cos()*4.1,-a.sin()*3.2-1.,0.8+rnd(seed,j+30),0.72,1.6);}
        6=>{pair(&mut s,seed,0,4.5,1.5,1.,0.72,1.8);pair(&mut s,seed,0,4.5,-0.6,2.2,0.64,1.8);pair(&mut s,seed,1,4.5,-2.7,3.4,0.8,1.);}
        7=>for j in 0..7{let t=j as f32/6.;let a=t*PI*2.2;add(&mut s,seed,1,a.cos()*4.5,2.2-t*5.2,0.5+t*2.2,0.6+rnd(seed,j+20)*0.25,1.);}
        8=>for j in 0..4{add(&mut s,seed,0,-3.9+j as f32*2.6,-3.4-rnd(seed,j),0.5+rnd(seed,j+10),0.58,2.8);}
        9=>for j in 0..3{pair(&mut s,seed,0,4.5,-0.45+j as f32*0.45,1.+j as f32*2.1,0.66,2.5);}
        10=>for j in 0..3{pair(&mut s,seed,1,4.2+j as f32*0.85,1.2-j as f32*1.35,1.2+j as f32*1.55,0.7+rnd(seed,j)*0.2,1.);}
        11=>for j in 0..3{pair(&mut s,seed,0,4.4,1.5-j as f32*1.7,1.+j as f32*1.7,0.7,2.);}
        12=>for j in 0..5{let a=(-0.5+j as f32/4.)*PI*0.85;add(&mut s,seed,0,a.sin()*5.4,-2.2,2.+a.cos()*2.2,0.75,2.5);}
        _=>{pair(&mut s,seed,3,5.6,-1.55,7.5,1.3,1.);pair(&mut s,seed,1,4.45,1.1,2.4,0.85,1.);}
    }
    let clear=|shapes:&mut Vec<Shape>|{for s in shapes{let radius=shape_radius(*s);let rail=s.center.0[0].hypot(s.center.0[1]);if rail<2.8+radius&&rail>0.001{s.center=s.center*((2.8+radius)/rail);}
        if s.center.0[1].abs()-radius<1.15&&s.center.0[0].abs()-radius<half_text+0.45{s.center.0[0]=(if s.center.0[0]<0.{-1.}else{1.})*(half_text+0.6+radius);}s.center.0[2]=s.center.0[2].max(0.5);}};
    clear(&mut s);
    for _ in 0..6{for a in 0..s.len(){for b in a+1..s.len(){let mut delta=s[b].center-s[a].center;let distance=delta.len();let min=(shape_radius(s[a])+shape_radius(s[b]))*1.15;if distance>=min{continue;}if distance<0.001{delta=V::new(1.,0.5,0.25);}let push=delta.normalized()*((min-distance)*0.5);s[a].center=s[a].center-push;s[b].center=s[b].center+push;}}}
    clear(&mut s);s
}
fn surface(kind:u8,stretch:f32)->Vec<V>{
    let mut result=Vec::with_capacity(512);
    match kind{
        0=>{let(mut across,mut tall)=(2i32,2i32);for n in 3..32{let y=(1.+(n-1)as f32*stretch).round().max(2.)as i32;if 2*(n*y+y*n+n*n)-4*(n+y+n)+8>512{break;}across=n;tall=y;}
            for y in 0..tall{for z in 0..across{for x in 0..across{if x>0&&x<across-1&&y>0&&y<tall-1&&z>0&&z<across-1{continue;}result.push(V::new((x as f32/(across-1)as f32-0.5)*1.1,(y as f32/(tall-1)as f32-0.5)*1.1*stretch,(z as f32/(across-1)as f32-0.5)*1.1));}}}
        }
        2=>{let v=[V::new(0.,0.86,0.),V::new(-0.81,-0.5,0.47),V::new(0.81,-0.5,0.47),V::new(0.,-0.5,-0.94)];for face in [[0,1,2],[0,2,3],[0,3,1],[1,3,2]]{for i in 0..=14{for j in 0..=14-i{result.push(v[face[0]]*(i as f32/14.)+v[face[1]]*(j as f32/14.)+v[face[2]]*(1.-(i+j)as f32/14.));}}}}
        3=>for ring in 0..48{for tube in 0..10{let a=ring as f32*PI/24.;let b=tube as f32*PI/5.;result.push(V::new((0.68+0.12*b.cos())*a.cos(),(0.68+0.12*b.cos())*a.sin(),0.12*b.sin()));}}
        _=>{result.push(V::new(0.,0.75,0.));result.push(V::new(0.,-0.75,0.));for row in 1..16{for col in 0..32{let a=row as f32*PI/16.;let b=col as f32*PI/16.;result.push(V::new(0.75*a.sin()*b.cos(),0.75*a.cos(),0.75*a.sin()*b.sin()));}}}
    }
    result
}
#[repr(C)]
#[derive(Clone,Copy,Debug,PartialEq)]
pub(super) struct Particle{pub offset:[f32;3],pub anchor:[f32;3],pub phase:f32,pub color:f32}
/// Deterministic bounded geometry per visible line window. Include two
/// earlier planes in clearance tests even when not mounted.
pub(super) fn particles(lines:&[Line],planes:&[Plane],seed:&str,active:usize)->Vec<Particle>{
    let first=active.saturating_sub(2);let last=(active+4).min(lines.len()-1);
    let mut candidates:Vec<(Shape,V,usize)>=Vec::new();
    for i in first.saturating_sub(2)..=last{let l=&lines[i];let p=planes[i];for shape in formation(p.shot,hash(&format!("{seed}{i}")),l.w*unit(l)/2.){
        let v=shape.center;let center=p.origin+p.right*v.0[0]+p.up*v.0[1]+p.forward*v.0[2];candidates.push((shape,center,i));
    }}
    let radius=|s:Shape|s.scale*0.8_f32.max(s.stretch*0.55)*1.18;
    let mut points=Vec::with_capacity(24_000);
    for(c,(shape,anchor,i))in candidates.iter().copied().enumerate(){
        if i<first{continue;}
        let hidden=candidates[..c].iter().any(|(other,other_anchor,other_line)|*other_line<i&&other_line.saturating_add(2)>=i&&(anchor-*other_anchor).len()<(radius(shape)+radius(*other))*1.12);
        if hidden{continue;}let p=planes[i];
        for point in surface(shape.kind,shape.stretch){
            let v=point.rotate(V::new(0.,1.,0.),shape.phase)*shape.scale;
            let offset=p.right*v.0[0]+p.up*v.0[1]+p.forward*v.0[2];
            points.push(Particle{offset:offset.0,anchor:anchor.0,phase:shape.phase,color:shape.color});
        }
    }
    points
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn transport_is_orthonormal_and_seeded(){
    let p=compile(100,"synthetic");let q=compile(100,"synthetic");
    for(a,b)in p.iter().zip(q.iter()){assert_eq!(a.origin,b.origin);assert!(a.right.dot(a.forward).abs()<1e-3&&a.up.dot(a.right).abs()<1e-3);assert!((a.right.len()-1.).abs()<1e-4);}
 }
 fn lyric_line(i:usize)->Line{
    let start=i as f64*2000.;
    Line{text:"synthetic".into(),translation:None,start,end:start+2000.,w:200.,h:50.,font:gpui::Font::default(),font_size:30.,
        letters:vec![Letter{text:"A".into(),x:88.,y:0.,w:24.,start,end:start+800.,timed:true,group:0,row:0,ordinal:0,r:0.5,r2:0.5}]}
 }
 #[test]fn camera_crossing_is_continuous_and_portrait_fits_actual_line_plane(){
    let lines=(0..8).map(lyric_line).collect::<Vec<_>>();let planes=compile(lines.len(),"camera");
    let a=camera(&lines,&planes,"camera",0,2000.,2560.,1600.,false,true);
    let b=camera(&lines,&planes,"camera",1,2000.,2560.,1600.,false,true);
    assert!((a.eye-b.eye).len()<1e-4&&(a.right-b.right).len()<1e-4);
    let portrait=camera(&lines,&planes,"camera",1,2100.,540.,1000.,true,true);
    let fixed=camera(&lines,&planes,"camera",1,3900.,540.,1000.,true,true);
    assert_eq!(portrait.eye,fixed.eye);
    let focus=focus_rect(&lines[1],planes[1],portrait);assert!(focus[0]>0.&&focus[0]<540.&&focus[2]>0.&&focus[2]<270.);
    let glyph=pose(&lines[1],&lines[1].letters[0],planes[1],portrait,true,2400.,true,true,gpui::rgb(0xffaa55)).unwrap();
    assert!(glyph.alpha>0.&&glyph.blur==0.&&glyph.ghost==0.);
 }
 #[test]fn visible_particle_windows_are_deterministic_bounded_and_finite(){
    let lines=(0..12).map(lyric_line).collect::<Vec<_>>();let planes=compile(lines.len(),"particles");
    let a=particles(&lines,&planes,"particles",5);let b=particles(&lines,&planes,"particles",5);
    assert_eq!(a,b);assert!(!a.is_empty()&&a.len()<=32768);
    assert!(a.iter().all(|p|p.offset.iter().chain(p.anchor.iter()).all(|v|v.is_finite())));
 }
 #[test]fn surfaces_are_bounded_and_welded(){
    for kind in 0..4{let points=surface(kind,3.1);assert!(points.len()<=512&&points.len()>100);}
    assert_eq!(surface(1,1.).len(),482);assert_eq!(surface(3,1.).len(),480);
    assert_eq!(std::mem::size_of::<Particle>(),32);
 }
}
