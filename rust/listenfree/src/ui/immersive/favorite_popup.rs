//! Original AppShell nowPlayingFavoriteMenu: context-bound, add-only. Ordinary
//! AddToPlaylist keeps its existing toggle semantics; this menu never removes.
use crate::ui::{components::{button::{button,ButtonIntent,ButtonSize},modal::{modal,ModalActive},textbox::Textbox},models::Models,theme::Theme,util::{motion_duration_ms,reduced_motion_enabled}};
use gpui::{prelude::FluentBuilder,*};
use meliora_core::toasts::{emit_toast,Toast};
use meliora_library::{Pool,db::{self,FavoriteDestination},mixed_playlist::{self,OnlineTrackRef},playlist::announce_playlist_update,types::{Playlist,PlaylistType}};
use meliora_settings::SettingsGlobal;
use std::{sync::Arc,time::Instant};

#[derive(Clone)]
pub(super) enum Target { Local { id:i64,path:String }, Online(OnlineTrackRef) }
impl Target {
    async fn add(self,pool:&sqlx::SqlitePool,playlist:Playlist)->sqlx::Result<(i64,bool)>{
        match self {
            Self::Local{id,path}=>db::save_local_favorite(pool,FavoriteDestination::Existing(&playlist),id,&path).await,
            Self::Online(track)=>Ok((playlist.id,mixed_playlist::add_favorite(pool,&playlist,track).await?)),
        }
    }
    async fn create(self,pool:&sqlx::SqlitePool,name:&str)->sqlx::Result<(i64,bool)>{
        match self {
            Self::Local{id,path}=>db::save_local_favorite(pool,FavoriteDestination::New(name),id,&path).await,
            Self::Online(track)=>Ok((mixed_playlist::create_with_online(pool,name,track).await?,true)),
        }
    }
}
fn editable(p:&Playlist)->bool{p.playlist_type==PlaylistType::User||p.is_liked_songs()}
fn zh(cx:&App)->bool{let lang=&cx.global::<SettingsGlobal>().model.read(cx).interface.language;lang.is_empty()||lang.starts_with("zh")}
fn l(z:bool,a:&'static str,b:&'static str)->&'static str{if z{a}else{b}}
const WIDTH:f32=244.;const ROW:f32=34.;const SEP:f32=7.;const PAD:f32=6.;const EDGE:f32=8.;
#[derive(Clone,Copy,Debug,PartialEq)]
struct Placement{x:f32,y:f32,w:f32,h:f32}
fn placement(w:f32,h:f32,anchor:(f32,f32),count:usize)->Placement{
    // Header + all editable playlists + create; separators before first
    // playlist (if any) and create, with exact 6px outer padding.
    let natural=(count as f32+2.)*ROW+SEP*(1.+if count>0{1.}else{0.})+2.*PAD;
    let pw=WIDTH.min((w-2.*EDGE).max(0.));let ph=natural.min((h-2.*EDGE).max(0.));
    Placement{x:anchor.0.clamp(EDGE,(w-pw-EDGE).max(EDGE)),y:anchor.1.clamp(EDGE,(h-ph-EDGE).max(EDGE)),w:pw,h:ph}
}
struct State {
    target:Target,anchor:(f32,f32), rows:Option<Arc<Vec<Playlist>>>, failed:bool,
    generation:u64, opened:Instant, closing:Option<(Instant,f32)>,
}
struct Creation {target:Target,generation:u64,busy:bool}
pub(super) struct FavoritePopup {
    menu:Option<State>,create:Option<Creation>,name:Entity<Textbox>, focus:FocusHandle,
    restore:Option<FocusHandle>,pending_focus:bool,pending_restore:bool,serial:u64,
}
impl FavoritePopup {
    pub fn new(cx:&mut App)->Entity<Self>{cx.new(|cx|{
        let weak=cx.entity().downgrade();
        let name=Textbox::new_with_submit(cx,StyleRefinement::default(),move|cx|{
            if let Some(host)=weak.upgrade(){host.update(cx,|this:&mut Self,cx|this.submit(cx));}
        });
        let input=name.read(cx).input_model();
        cx.subscribe(&input,|_:&mut Self,_,_:&SharedString,cx|cx.notify()).detach();
        Self{menu:None,create:None,name,focus:cx.focus_handle(),restore:None,pending_focus:false,pending_restore:false,serial:0}
    })}
    pub fn open(&mut self,target:Target,anchor:(f32,f32),restore:FocusHandle,cx:&mut Context<Self>){
        self.serial=self.serial.wrapping_add(1);self.create=None;self.restore=Some(restore);
        self.pending_focus=true;self.pending_restore=false;
        self.menu=Some(State{target,anchor,rows:None,failed:false,generation:self.serial,opened:Instant::now(),closing:None});
        self.load(cx);cx.notify();
    }
    fn load(&mut self,cx:&mut Context<Self>){
        let Some(state)=self.menu.as_mut()else{return};state.rows=None;state.failed=false;
        let generation=state.generation;let pool=cx.global::<Pool>().0.clone();
        cx.spawn(async move|this,cx|{
            let result=meliora_core::RUNTIME.spawn(async move{db::list_all_playlists(&pool).await}).await;
            let _=this.update(cx,|this,cx|{
                let Some(state)=this.menu.as_mut().filter(|s|s.generation==generation&&s.closing.is_none())else{return};
                match result{Ok(Ok(rows))=>state.rows=Some(Arc::new(rows.iter().filter(|p|editable(p)).cloned().collect())),_=>state.failed=true} cx.notify();
            });
        }).detach();
    }
    fn menu_alpha(state:&State,cx:&App)->(f32,bool){
        if reduced_motion_enabled(cx){return (if state.closing.is_some(){0.}else{1.},false);}
        if let Some((start,from))=state.closing {
            let t=(start.elapsed().as_secs_f32()*1000./motion_duration_ms(cx,100).max(1) as f32).clamp(0.,1.);
            (from*(1.-t),t<1.)
        }else{let t=(state.opened.elapsed().as_secs_f32()*1000./motion_duration_ms(cx,120).max(1) as f32).clamp(0.,1.);(t,t<1.)}
    }
    fn dismiss(&mut self,cx:&mut Context<Self>){
        let Some(state)=self.menu.as_mut()else{return};if state.closing.is_some(){return;}
        let alpha=Self::menu_alpha(state,cx).0;
        state.closing=Some((Instant::now(),alpha));self.pending_restore=true;cx.notify();
    }
    pub fn reset(&mut self,cx:&mut Context<Self>){self.serial=self.serial.wrapping_add(1);self.menu=None;self.create=None;self.pending_focus=false;self.pending_restore=false;self.restore=None;self.name.update(cx,|input,cx|input.reset(cx));cx.notify();}
    fn choose(&mut self,playlist:i64,cx:&mut Context<Self>){
        let Some(state)=self.menu.as_ref().filter(|s|s.closing.is_none())else{return};
        let Some(playlist)=state.rows.as_ref().and_then(|rows|rows.iter().find(|p|p.id==playlist&&editable(p))).cloned()else{return;};
        let target=state.target.clone();self.dismiss(cx);
        let pool=cx.global::<Pool>().0.clone();let tracker=cx.global::<Models>().playlist_tracker.clone();let z=zh(cx);
        cx.spawn(async move|_,cx|{
            match meliora_core::RUNTIME.spawn(async move{target.add(&pool,playlist).await}).await{
                Ok(Ok((id,added)))=>{announce_playlist_update(&tracker,cx,id);emit_toast(Toast::info(if added{l(z,"已收藏到歌单。","Added to playlist.")}else{l(z,"这首歌已在歌单中。","Already in playlist.")}.into()));}
                _=>emit_toast(Toast::error(l(z,"歌单或歌曲已变化，收藏失败，请重试。","Playlist or track changed; adding failed. Try again.").into())),
            }
        }).detach();
    }
    fn create_new(&mut self,cx:&mut Context<Self>){
        let Some(state)=self.menu.take().filter(|s|s.closing.is_none())else{return};
        self.serial=self.serial.wrapping_add(1);self.create=Some(Creation{target:state.target,generation:self.serial,busy:false});
        self.name.update(cx,|input,cx|input.reset(cx));
        let placeholder=l(zh(cx),"新歌单名称","New playlist name");
        let input=self.name.read(cx).input_model();input.update(cx,|input,cx|input.set_placeholder(cx,placeholder.into()));
        self.pending_focus=true;self.pending_restore=false;cx.notify();
    }
    fn cancel_create(&mut self,cx:&mut Context<Self>){
        if self.create.as_ref().is_some_and(|s|s.busy){return;}
        self.create=None;self.pending_restore=true;self.name.update(cx,|input,cx|input.reset(cx));cx.notify();
    }
    fn submit(&mut self,cx:&mut Context<Self>){
        let name=self.name.read(cx).value(cx).trim().to_owned();if name.is_empty(){return;}
        let Some(state)=self.create.as_mut().filter(|s|!s.busy)else{return};
        state.busy=true;let generation=state.generation;let target=state.target.clone();let pool=cx.global::<Pool>().0.clone();
        let tracker=cx.global::<Models>().playlist_tracker.clone();let z=zh(cx);let typed_name=name.clone();
        cx.spawn(async move|this,cx|{
            let result=meliora_core::RUNTIME.spawn(async move{target.create(&pool,&name).await}).await;
            if let Ok(Ok((id,_)))=&result{announce_playlist_update(&tracker,cx,*id);}
            let _=this.update(cx,|this,cx|{
                let Some(state)=this.create.as_mut().filter(|s|s.generation==generation)else{return};
                state.busy=false;
                match result{
                    Ok(Ok(_))=>{emit_toast(Toast::info(l(z,"已新建歌单并收藏。","Created playlist and added track.").into()));this.cancel_create(cx);}
                    Ok(Err(e)) if crate::ui::library_access::is_duplicate_playlist_name(&e)=>emit_toast(crate::ui::library_access::playlist_name_taken_toast(&typed_name)),
                    _=>emit_toast(Toast::error(l(z,"新建收藏失败，未修改已有歌单。","Creation failed; existing playlists were unchanged.").into())),
                }cx.notify();
            });
        }).detach();cx.notify();
    }
}
impl Render for FavoritePopup {
    fn render(&mut self,window:&mut Window,cx:&mut Context<Self>)->impl IntoElement{
        if self.pending_restore{self.pending_restore=false;if let Some(f)=self.restore.take(){f.focus(window,cx);}}
        let z=zh(cx);
        if let Some(state)=&self.create {
            if self.pending_focus{self.pending_focus=false;self.name.read(cx).focus_handle().focus(window,cx);}
            let valid=!state.busy&&!self.name.read(cx).value(cx).trim().is_empty();let weak=cx.entity().downgrade();
            let input=self.name.read(cx).input_model();let focus=self.name.read(cx).focus_handle();
            let theme = meliora_ui_core::canvas_background::accent_theme(cx);
            let dark = theme.text.red > 0.5;
            let secondary = theme.text_secondary;
            return modal().alert().on_exit(move|_,cx|{let _=weak.update(cx,|this,cx|this.cancel_create(cx));})
                .child(div().w(px(460.)).min_h(px(218.)).max_w_full().p(px(24.)).flex().flex_col().gap(px(12.))
                    .child(div().w_full().flex().justify_center().child(meliora_ui_core::components::alert::badge(crate::ui::components::icons::PLAYLIST_ADD,meliora_ui_core::components::alert::blue(dark),dark,44.0)))
                    .child(div().w_full().text_center().text_size(px(19.)).font_weight(FontWeight::SEMIBOLD).child(l(z,"新建收藏歌单","New favorite playlist")))
                    .child(div().w_full().text_center().text_size(px(12.)).line_height(px(15.)).text_color(secondary).child(l(z,"输入名称，将当前歌曲收藏到新歌单","Enter a name to save the selected track to a new playlist.")))
                    .child(div().id("favorite-name-field").track_focus(&focus).h(px(40.)).w_full().rounded(px(12.))
                        .border_1().border_color(meliora_ui_core::glass::rim_border(dark))
                        .bg(meliora_ui_core::glass::pill_tint(dark, false))
                        .px(px(12.)).flex().items_center()
                        .on_click(move|_,window,cx|focus.focus(window,cx)).child(div().flex_1().min_w(px(0.)).text_size(px(13.)).child(input)))
                    .child(div().h(px(2.)))
                    .child(div().flex().justify_center().gap(px(10.)).child(meliora_ui_core::components::alert::button_style(div().id("favorite-create-cancel").flex_1(),dark,meliora_ui_core::components::alert::ButtonTone::Neutral,false).cursor_pointer().child(l(z,"取消","Cancel"))
                        .on_click(cx.listener(|this,_,_,cx|this.cancel_create(cx))))
                        .child(meliora_ui_core::components::alert::button_style(div().id("favorite-create-save").flex_1(),dark,meliora_ui_core::components::alert::ButtonTone::Primary,false).cursor_pointer().child(l(z,"新建并收藏","Create and add"))
                            .when(!valid,|b|b.opacity(0.38)).when(valid,|b|b.on_click(cx.listener(|this,_,_,cx|this.submit(cx)))))))
                .into_any_element();
        }
        let Some(state)=&self.menu else{return div().into_any_element()};
        let (alpha,moving)=Self::menu_alpha(state,cx);let active=state.closing.is_none();
        if !active&&alpha<=0.001{self.menu=None;return div().into_any_element();}
        if moving{window.request_animation_frame();}
        if self.pending_focus{self.pending_focus=false;self.focus.focus(window,cx);}
        if active{cx.global::<ModalActive>().mark(window.window_handle().window_id());}
        let theme=cx.global::<Theme>();let text=theme.text;let muted=theme.text_secondary;
        let dark=theme.text.red>0.5;
        let border=theme.elevated_border_color;
        let rim=meliora_ui_core::glass::rim_border(dark);
        let tint=meliora_ui_core::glass::Material::Popover.tint_color(theme.elevated_background);
        let hover_tint=meliora_ui_core::glass::pill_hover_tint(dark,false);
        let rows=state.rows.as_deref().map(Vec::as_slice).unwrap_or(&[]);
        let vp=window.viewport_size();let g=placement(vp.width.as_f32(),vp.height.as_f32(),state.anchor,rows.len()+usize::from(state.rows.is_none()));
        let row=|id:ElementId,label:SharedString,enabled:bool|div().id(id).w_full().h(px(ROW)).rounded(px(10.)).px(px(12.))
            .flex().items_center().text_size(px(13.)).text_color(if enabled{text}else{muted}).overflow_hidden().text_ellipsis()
            .cursor(if enabled&&active{CursorStyle::PointingHand}else{CursorStyle::Arrow})
            .when(enabled&&active,|d|d.hover(move|d|d.bg(hover_tint))).child(label);
        let separator=||div().relative().h(px(SEP)).child(div().absolute().left(px(8.)).right(px(8.)).top(px(3.)).h(px(1.)).bg(border));
        let mut content=div().flex().flex_col().w_full().child(row("favorite-title".into(),l(z,"收藏到“我的收藏”","Save to My Favorites").into(),false));
        if !rows.is_empty()||state.rows.is_none(){content=content.child(separator());}
        if state.rows.is_none(){let failed=state.failed;
            content=content.child(row("favorite-load".into(),l(z,if failed{"加载失败，点击重试"}else{"正在加载…"},if failed{"Loading failed; retry"}else{"Loading…"}).into(),failed)
                .when(failed&&active,|r|r.on_click(cx.listener(|this,_,_,cx|{this.serial=this.serial.wrapping_add(1);if let Some(state)=this.menu.as_mut(){state.generation=this.serial;}this.load(cx);cx.notify();}))));
        }
        for playlist in rows{let id=playlist.id;let label:SharedString=if playlist.is_liked_songs(){l(z,"喜欢的音乐","Liked Songs").into()}else{playlist.name.0.clone().into()};
            content=content.child(row(("favorite-destination",id as u64).into(),label,true).when(active,|r|r.on_click(cx.listener(move|this,_,_,cx|this.choose(id,cx)))));
        }
        content=content.child(separator()).child(row("favorite-create".into(),l(z,"新建歌单…","New playlist…").into(),true)
            .when(active,|r|r.on_click(cx.listener(|this,_,_,cx|this.create_new(cx)))));
        div().id("now-playing-favorite-popup").absolute().inset_0().track_focus(&self.focus)
            .when(active,|d|d.occlude().on_any_mouse_down(cx.listener(|this,_,_,cx|this.dismiss(cx)))
                .on_key_down(cx.listener(|this,e:&KeyDownEvent,_,cx|{if e.keystroke.key=="escape"{cx.stop_propagation();this.dismiss(cx);}})))
            .child(div().id("favorite-popup-panel").absolute().left(px(g.x)).top(px(g.y)).w(px(g.w)).h(px(g.h)).rounded(px(16.)).border_1().border_color(rim)
                .bg(tint).backdrop_filter(meliora_ui_core::glass::Material::Popover.filters()).shadow(vec![meliora_ui_core::glass::contact_shadow(dark)]).opacity(alpha)
                .when(active,|d|d.occlude().on_any_mouse_down(|_,_,cx|cx.stop_propagation()))
                .p(px(PAD)).overflow_hidden().child(div().id("favorite-scroll").size_full().overflow_y_scroll().child(content)))
            .into_any_element()
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[::core::prelude::v1::test]fn original_popup_width_rows_and_viewport_clamping(){
        let g=placement(1000.,700.,(900.,660.),3);assert_eq!(g.w,244.);assert_eq!(g.h,196.);assert_eq!(g.x,748.);assert_eq!(g.y,496.);
        let tiny=placement(150.,100.,(400.,400.),100);assert_eq!((tiny.w,tiny.h,tiny.x,tiny.y),(134.,84.,8.,8.));
        let empty=placement(1000.,700.,(10.,10.),0);assert_eq!(empty.h,87.);
    }
}
