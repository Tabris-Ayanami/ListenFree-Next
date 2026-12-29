//! Original CommentsPanel.qml product view backed by fixed public comment APIs.
//! Loads only while opened, keeps bounded paginated text, virtualizes variable
//! height rows, rejects stale responses, and routes artwork through the same
//! verified provider CDN decoder as the rest of the player.
use crate::ui::{components::{icons::{HEART,icon},managed_image::{ManagedImageKey,managed_image}},theme::Theme,util::{motion_duration_ms,reduced_motion_enabled}};
use gpui::{prelude::FluentBuilder,*};
use meliora_core::online_sources::{catalog_search::{CatalogError,CatalogProvider},comments::{self,Comment,Page,Reply,Sort},metadata_catalog::Seed};
use meliora_settings::SettingsGlobal;
use std::{collections::HashSet,time::Instant};

#[derive(Clone,Debug)]
pub(super) enum Target { Local { identity:std::path::PathBuf, seed:Seed }, Online{provider:CatalogProvider,id:String} }
impl Target {
    fn provider(&self)->CatalogProvider{match self{Self::Local{..}=>CatalogProvider::Netease,Self::Online{provider,..}=>*provider}}
    fn same(&self,other:&Self)->bool{match(self,other){
        (Self::Local{identity:a,seed:x},Self::Local{identity:b,seed:y})=>a==b&&x.title==y.title&&x.artist==y.artist&&x.duration_ms==y.duration_ms,
        (Self::Online{provider:a,id:x},Self::Online{provider:b,id:y})=>a==b&&x==y,_=>false,
    }}
}
#[derive(Clone,Copy,Debug)]
enum Failure {NoSource,NoMatch,Request(CatalogError)}
fn zh(cx:&App)->bool{let lang=&cx.global::<SettingsGlobal>().model.read(cx).interface.language;lang.is_empty()||lang.starts_with("zh")}
fn l(z:bool,a:&'static str,b:&'static str)->&'static str{if z{a}else{b}}
fn failure_text(f:Failure,z:bool)->&'static str{match f{
    Failure::NoSource=>l(z,"此歌曲暂无可用评论接口","Comments are unavailable for this track"),
    Failure::NoMatch=>l(z,"未找到匹配的网易云歌曲，可检查本地标题和艺术家标签后重试","No matching NetEase track. Check title and artist tags and retry."),
    Failure::Request(CatalogError::OverseasCatalog)=>l(z,"网易云目录服务响应不可用，点击重试","NetEase catalog response unavailable; retry"),
    Failure::Request(_)=>l(z,"评论加载失败，点击重试","Comments failed to load; retry"),
}}
#[derive(Clone,Copy)]
struct Shift{from:f32,to:f32,start:Instant}
impl Shift{fn sample(self,now:Instant,duration:u64)->(f32,bool){
    if duration==0||self.from==self.to{return(self.to,false);}
    let t=(now.saturating_duration_since(self.start).as_secs_f32()*1000./duration as f32).clamp(0.,1.);
    (self.from+(self.to-self.from)*super::super::now_playing_morph::spline(t,0.77,0.,0.175,1.),t<1.)
}}

pub(super) struct CommentsPanel {
    active:bool,target:Option<Target>,resolved_id:Option<String>,sort:Sort,rows:Vec<Comment>,seen:HashSet<String>,
    offset:usize,more:bool,busy:bool,error:Option<Failure>,generation:u64,
    job:Option<Task<()>>,list:ListState,shift:Shift,
}
impl CommentsPanel {
    pub fn new(cx:&mut App)->Entity<Self>{cx.new(|_|Self{active:false,target:None,resolved_id:None,sort:Sort::Latest,rows:Vec::new(),seen:HashSet::new(),offset:0,more:false,busy:false,error:None,generation:0,job:None,list:ListState::new(0,ListAlignment::Top,px(300.)),shift:Shift{from:0.,to:0.,start:Instant::now()}})}
    pub fn open(&mut self,target:Option<Target>,cx:&mut Context<Self>){
        self.active=true;self.target=target;self.resolved_id=None;self.restart(cx);
    }
    pub fn current(&self,target:Option<&Target>)->bool{match (&self.target,target){(Some(a),Some(b))=>a.same(b),(None,None)=>true,_=>false}}
    pub fn update_target(&mut self,target:Option<Target>,cx:&mut Context<Self>){if self.active&&!self.current(target.as_ref()){self.open(target,cx);}}
    pub fn retained(&self)->bool{self.active||self.target.is_some()||!self.rows.is_empty()||self.error.is_some()}
    pub fn pause(&mut self,cx:&mut Context<Self>){self.active=false;self.job=None;self.busy=false;self.generation=self.generation.wrapping_add(1);cx.notify();}
    pub fn clear(&mut self,cx:&mut Context<Self>){if !self.retained(){return;}
        self.pause(cx);self.target=None;self.resolved_id=None;self.rows=Vec::new();self.seen=HashSet::new();self.error=None;self.list.reset(0);self.more=false;self.offset=0;cx.notify();}
    fn restart(&mut self,cx:&mut Context<Self>){
        self.job=None;self.busy=false;self.generation=self.generation.wrapping_add(1);self.rows.clear();self.seen.clear();self.offset=0;self.more=true;self.error=None;self.list.reset(0);self.fetch(cx);
    }
    fn sort(&mut self,sort:Sort,cx:&mut Context<Self>){if sort==self.sort||!self.active{return;}
        let now=Instant::now();let duration=if reduced_motion_enabled(cx){0}else{motion_duration_ms(cx,220)};
        let from=self.shift.sample(now,duration).0;self.shift=Shift{from,to:if sort==Sort::Latest{0.}else{1.},start:now};self.sort=sort;self.restart(cx);
    }
    fn fetch(&mut self,cx:&mut Context<Self>){
        if !self.active||self.busy||!self.more{return;}
        let Some(target)=self.target.clone()else{self.error=Some(Failure::NoSource);self.more=false;cx.notify();return};
        self.error=None;self.busy=true;self.generation=self.generation.wrapping_add(1);
        let g=self.generation;let sort=self.sort;let offset=self.offset;let known=self.resolved_id.clone();
        self.job=Some(cx.spawn(async move|this,cx|{
            let task=meliora_core::RUNTIME.spawn(async move{
                let provider=target.provider();
                let id=match target {
                    Target::Online{id,..}=>id,
                    Target::Local{seed,..}=>if let Some(id)=known{id}else{comments::match_local(&seed).await.map_err(|e|if e==CatalogError::InvalidQuery{Failure::NoMatch}else{Failure::Request(e)})?.ok_or(Failure::NoMatch)?},
                };
                let page=comments::fetch(provider,&id,sort,offset).await.map_err(Failure::Request)?;
                Ok::<_,Failure>((id,page))
            });
            // Dropping an async UI task must cancel its child network future.
            struct AbortOnDrop(tokio::task::AbortHandle);
            impl Drop for AbortOnDrop{fn drop(&mut self){self.0.abort();}}
            let _abort=AbortOnDrop(task.abort_handle());let result=task.await.unwrap_or(Err(Failure::Request(CatalogError::Network)));
            let _=this.update(cx,|this,cx|{
                if !this.active||this.generation!=g{return;}
                this.busy=false;
                match result{Ok((id,page))=>{this.resolved_id=Some(id);this.append(page);},Err(err)=>this.error=Some(err)}cx.notify();
            });
        }));cx.notify();
    }
    fn append(&mut self,page:Page){
        let old=self.rows.len();
        for row in page.comments{if self.rows.len()>=comments::MAX_COMMENTS{break;}if self.seen.insert(row.id.clone()){self.rows.push(row);}}
        let added=self.rows.len()-old;self.more=page.has_more&&added>0&&self.rows.len()<comments::MAX_COMMENTS;
        self.offset=page.next_offset;
        // Preserve measured previous rows and scroll offset; replace only old
        // footer with appended real rows and the new footer.
        if old==0{self.list.reset(if self.rows.is_empty(){0}else{self.rows.len()+1});}
        else{self.list.splice(old..old+1,added+1);}
    }

}
#[derive(Clone,Copy)]
struct Palette{primary:Rgba,secondary:Rgba,muted:Rgba,divider:Rgba,card:Rgba,avatar:Rgba,reply:Rgba,dark:bool}
impl Palette{fn from(cx:&App)->Self{let dark=cx.global::<Theme>().text.red>0.5;
    Self{primary:rgb(if dark{0xf3f6f8}else{0x20262b}),secondary:rgb(if dark{0xbdc6cd}else{0x68747c}),muted:rgb(if dark{0x89959f}else{0x858d93}),
        divider:rgba(if dark{0xffffff2e}else{0x00000026}),
        card:rgba(if dark{0x212935b3}else{0xeef2f7cc}),avatar:rgba(if dark{0x47748f5c}else{0x84b7d9ff}),reply:rgba(if dark{0x37424cb9}else{0xf6f6f6c8}),
        dark}}}
fn user_name<'a>(name:&'a str,z:bool)->&'a str{if name.trim().is_empty(){l(z,"匿名用户","Anonymous")}else{name}}
fn avatar(id:ElementId,user:&str,art:Option<&str>,nested:bool,p:Palette,z:bool)->AnyElement{
    let d=if nested{30.}else{38.};let initial=user_name(user,z).trim().chars().next().map(|c|c.to_uppercase().collect::<String>()).unwrap_or_else(||"?".into());
    div().relative().size(px(d)).flex_shrink_0().rounded_full().overflow_hidden().bg(p.avatar).flex().items_center().justify_center()
        .text_color(rgb(0xffffff)).text_size(px(d*0.38)).font_weight(FontWeight::SEMIBOLD).child(initial)
        .when_some(art,|el,url|el.child(div().absolute().inset_0().rounded_full().overflow_hidden().child(managed_image(id,ManagedImageKey::CatalogCover(url.to_owned().into())).thumb_max(128).size_full().rounded_full().object_fit(ObjectFit::Cover))))
        .into_any_element()
}
fn entry(id:ElementId,user:&str,body:&str,art:Option<&str>,likes:u64,time:Option<i64>,nested:bool,p:Palette,z:bool)->AnyElement{
    let date=time.and_then(chrono::DateTime::<chrono::Utc>::from_timestamp_millis).map(|t|t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();
    div().relative().w_full().flex().gap(px(12.)).pb(px(12.))
        .when(nested,|d|d.child(div().absolute().left(px(-8.)).right_0().top(px(-6.)).bottom(px(6.)).rounded(px(11.)).border_1().border_color(p.divider).bg(p.reply)))
        .child(avatar(id,user,art,nested,p,z))
        .child(div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(6.))
            .child(div().w_full().h(px(19.)).flex().items_center().gap(px(8.))
                .child(div().min_w(px(0.)).flex_shrink_1().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(if nested{12.}else{13.})).font_weight(FontWeight::SEMIBOLD).text_color(p.primary).child(user_name(user,z).to_owned()))
                .child(div().flex_shrink_0().text_size(px(10.)).text_color(p.muted).child(date))
                .child(div().ml_auto().flex_shrink_0().flex().items_center().gap(px(4.)).child(icon(HEART).size(px(13.)).text_color(p.muted)).child(div().text_size(px(10.)).text_color(p.muted).child(likes.to_string()))))
            .child(div().w_full().min_w(px(0.)).text_size(px(if nested{11.}else{12.})).line_height(relative(1.35)).text_color(p.primary).child(body.to_owned())))
        .into_any_element()
}
fn row(comment:&Comment,p:Palette,z:bool)->AnyElement{
    let id:SharedString=comment.id.clone().into();
    div().relative().w_full().flex().flex_col().gap(px(4.)).px(px(6.)).pb(px(20.))
        .child(entry((ElementId::from(id.clone()),"primary").into(),&comment.user,&comment.body,comment.avatar.as_deref(),comment.likes,comment.timestamp_ms,false,p,z))
        .when(!comment.replies.is_empty(),|d|d.child(div().ml(px(50.)).mr(px(2.)).flex().flex_col().gap(px(8.)).children(comment.replies.iter().enumerate().map(|(i,r):(_, &Reply)|{
            entry((ElementId::from(id.clone()),SharedString::from(format!("reply-{i}"))).into(),&r.user,&r.body,r.avatar.as_deref(),0,None,true,p,z)
        }))))
        .child(div().absolute().left(px(56.)).right_0().bottom(px(3.)).h(px(1.)).bg(p.divider))
        .into_any_element()
}
impl Render for CommentsPanel {
    fn render(&mut self,window:&mut Window,cx:&mut Context<Self>)->impl IntoElement{
        let p=Palette::from(cx);let z=zh(cx);let provider=self.target.as_ref().map(Target::provider);
        let duration=if reduced_motion_enabled(cx){0}else{motion_duration_ms(cx,220)};let (tab,moving)=self.shift.sample(Instant::now(),duration);if moving{window.request_animation_frame();}
        let glass_pill_filters = meliora_ui_core::glass::Material::GlassPill.filters();
        let tabs = div()
            .relative()
            .w(px(124.))
            .h(px(34.))
            .rounded_full()
            .flex_shrink_0()
            .backdrop_filter(glass_pill_filters)
            .shadow(vec![meliora_ui_core::glass::pill_shadow(p.dark)])
            .border_1()
            .border_color(meliora_ui_core::glass::rim_border(p.dark))
            .bg(meliora_ui_core::glass::pill_tint(p.dark, false))
            .child(
                div()
                    .absolute()
                    .left(px(3. + 59. * tab))
                    .top(px(2.))
                    .w(px(59.))
                    .h(px(28.))
                    .rounded_full()
                    .border_1()
                    .border_color(meliora_ui_core::glass::rim_border(p.dark))
                    .bg(meliora_ui_core::glass::pill_tint(p.dark, true))
                    .shadow(vec![meliora_ui_core::glass::pill_shadow(p.dark)]),
            )
            .child(
                div()
                    .absolute()
                    .left(px(3.))
                    .top(px(2.))
                    .flex()
                    .children([Sort::Latest, Sort::Popular].into_iter().map(|sort| {
                        let active = self.sort == sort;
                        div()
                            .id(if sort == Sort::Latest {
                                "comments-latest"
                            } else {
                                "comments-popular"
                            })
                            .w(px(59.))
                            .h(px(28.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.))
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(if active { p.primary } else { p.secondary })
                            .cursor_pointer()
                            .when(!active, |d| {
                                d.hover(|d| {
                                    d.bg(meliora_ui_core::glass::pill_hover_tint(p.dark, false))
                                        .text_color(p.primary)
                                })
                            })
                            .child(if sort == Sort::Latest {
                                l(z, "最新", "Latest")
                            } else {
                                l(z, "最热", "Popular")
                            })
                            .on_click(cx.listener(move |this, _, _, cx| this.sort(sort, cx)))
                    })),
            );
        let this=cx.entity();let weak=this.downgrade();let body=if self.rows.is_empty(){
            let text=if self.busy{l(z,"正在加载评论…","Loading comments…")}else if let Some(e)=self.error{failure_text(e,z)}else{l(z,"暂无评论","No comments")};
            div().id("comments-retry").size_full().flex().items_center().justify_center().text_size(px(13.)).text_color(p.secondary).child(text)
                .when(self.active&&!self.busy&&self.more,|d|d.cursor_pointer().on_click(cx.listener(|this,_,_,cx|this.fetch(cx)))).into_any_element()
        }else{list(self.list.clone(),move|index,_,cx|{
            let this=this.read(cx);
            if let Some(comment)=this.rows.get(index){row(comment,p,z)}else{
                // Use a separately captured entity callback; the list itself
                // borrows only the visible row, never clones the full history.
                let label=if this.busy{l(z,"正在加载…","Loading…")}else if let Some(e)=this.error{failure_text(e,z)}else if this.more{l(z,"加载更多评论","Load more comments")}else if this.offset>=comments::MAX_COMMENTS||this.rows.len()>=comments::MAX_COMMENTS{l(z,"达到本次加载上限","Reached the current loading limit")}else{l(z,"没有更多评论","No more comments")};
                let can=this.active&&!this.busy&&this.more;let weak=weak.clone();
                div().id("comments-more").w_full().h(px(44.)).flex().items_center().justify_center().text_size(px(12.)).text_color(p.secondary).child(label)
                    .when(can,|d|d.cursor_pointer().on_click(move |_,_,cx|{let _=weak.update(cx,|this,cx|this.fetch(cx));})).into_any_element()
            }
        }).size_full().into_any_element()};
        // Footer is an actual list row; pagination retains measured old rows.
        div().id("now-playing-comments").relative().size_full().rounded(px(24.)).overflow_hidden()
            .border_1().border_color(meliora_ui_core::glass::rim_border(p.dark))
            .shadow(vec![meliora_ui_core::glass::contact_shadow(p.dark)])
            .backdrop_filter(meliora_ui_core::glass::Material::Sheet.filters())
            .bg(meliora_ui_core::glass::Material::Sheet.tint_color(p.card))
            .child(div().absolute().left(px(24.)).right(px(24.)).top(px(18.)).h(px(48.)).flex().items_center().justify_between().gap(px(8.))
                .child(div().flex_1().min_w(px(0.)).text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).text_color(p.primary).text_ellipsis().child(if provider==Some(CatalogProvider::Netease){l(z,"网易云评论","NetEase comments")}else{l(z,"评论","Comments")})).child(tabs))
            .child(div().absolute().left(px(24.)).right(px(24.)).top(px(70.)).h(px(1.)).bg(p.divider))
            .child(div().absolute().left(px(18.)).right(px(18.)).top(px(82.)).bottom(px(16.)).overflow_hidden().child(body))
    }
}
