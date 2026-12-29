//! QML WallpaperPickerPopup: same 760×610 dialog, 24 padding, one-depth
//! downloaded-project scan, 210px grid cells, 165px row pitch, visible-only
//! 320×180 previews, search and explicit folder/refresh actions.
use gpui::{prelude::FluentBuilder,*};
use unicode_segmentation::UnicodeSegmentation;
use std::{collections::{HashMap,VecDeque},path::{Path,PathBuf},sync::{Arc,atomic::{AtomicBool,Ordering}},time::Instant};
use meliora_ui_core::components::{uniform_grid::uniform_grid,scrollbar::{scrollbar,ScrollableHandle}};
use crate::ui::{components::{input::TextInput,modal::CloseModal,tooltip::build_tooltip},theme::Theme};
use super::wallpaper_library::{self,Scan,Wallpaper};
use super::background_media::{self,Media};
use super::wallpaper_preview;
const PREVIEW_LIMIT:usize=24;
const CELL_MIN:f32=210.;const CELL_HEIGHT:f32=165.;
fn popup_size(vw:f32,vh:f32)->(f32,f32,f32,f32){let w=760f32.min((vw-40.).max(1.));let h=610f32.min((vh-40.).max(1.));(w,h,(w-48.).max(1.),(h-48.).max(1.))}
struct CloseMotion{hovered:bool,pressed:bool,from:f32,to:f32,started:Instant}
impl CloseMotion{
    fn new()->Self{Self{hovered:false,pressed:false,from:1.,to:1.,started:Instant::now()}}
    fn sample(&self,now:Instant,ms:u64)->(f32,bool){let t=if ms==0{1.}else{(now.saturating_duration_since(self.started).as_secs_f32()*1000./ms as f32).clamp(0.,1.)};(self.from+(self.to-self.from)*crate::ui::now_playing_morph::spline(t,0.23,1.,0.32,1.),t<1.&&(self.to-self.from).abs()>0.0001)}
    fn retarget(&mut self,ms:u64){let to=if self.pressed{0.96}else if self.hovered{1.025}else{1.};if self.to!=to{let now=Instant::now();self.from=self.sample(now,ms).0;self.to=to;self.started=now;}}
}
fn middle_elide(text:&str,width:f32,mut measure:impl FnMut(&str)->f32)->String{
    if width<=0.{return String::new();}if measure(text)<=width{return text.to_owned();}if measure("…")>width{return String::new();}
    let g:Vec<_>=text.graphemes(true).collect();let mut lo=0usize;let mut hi=g.len();
    let candidate=|n:usize|{let left=n.div_ceil(2);let right=n/2;format!("{}…{}",g[..left].concat(),g[g.len()-right..].concat())};
    while lo<hi{let mid=(lo+hi+1)/2;if measure(&candidate(mid))<=width{lo=mid;}else{hi=mid-1;}}
    candidate(lo)
}
fn text_width(window:&mut Window,cx:&App,text:&str,size:f32,weight:FontWeight)->f32{
    if text.is_empty(){return 0.;}let mut font=window.text_style().font();font.family=meliora_ui_core::ui_font::family(cx);font.weight=weight;
    let run=TextRun{len:text.len(),font,color:palette::IntoColor::into_color(rgb(0xffffff)),background_color:None,underline:None,strikethrough:None,letter_spacing:None};
    window.text_system().shape_line(SharedString::from(text.to_owned()),px(size),&[run],None).width().as_f32()
}
fn close_ms(cx:&App)->u64{if crate::ui::util::reduced_motion_enabled(cx){0}else{crate::ui::util::motion_duration_ms(cx,120)}}

static PREVIEW_GATE:tokio::sync::Semaphore=tokio::sync::Semaphore::const_new(2);
#[derive(Clone,Debug)]pub(super)enum Intent{Close,Folder(PathBuf),Selected(PathBuf)}
impl EventEmitter<Intent> for WallpaperPicker{}
enum Preview{Loading{token:u64,cancel:Arc<AtomicBool>,_task:Task<()>},Ready(Arc<RenderImage>),Failed}
pub(super) struct WallpaperPicker{
    focus:FocusHandle,search_focus:FocusHandle,search:Entity<TextInput>,focus_pending:bool,query:String,placeholder_dark:Option<bool>,
    selected:Option<PathBuf>,extra:Option<PathBuf>,rows:Arc<Vec<Wallpaper>>,indices:Arc<Vec<usize>>,
    roots:Vec<PathBuf>,skipped:usize,limited:bool,busy:bool,error:String,scan_token:u64,scan_cancel:Option<Arc<AtomicBool>>,scan_task:Option<Task<()>>,
    preview_token:u64,previews:HashMap<PathBuf,Preview>,lru:VecDeque<PathBuf>,scroll:UniformListScrollHandle,selection_token:u64,selecting:bool,closed:bool,
}
impl WallpaperPicker{
    pub fn new(selected:Option<PathBuf>,extra:Option<PathBuf>,chinese:bool,cx:&mut Context<Self>)->Self{
        let focus=cx.focus_handle();let search_focus=cx.focus_handle();
        let search=TextInput::new(cx,search_focus.clone(),None,Some(if chinese{"搜索壁纸名称"}else{"Search wallpaper name"}.into()),None);
        cx.subscribe(&search,|this,_,value:&SharedString,cx|{this.query=value.trim().to_lowercase();this.rebuild_filter();this.scroll.0.borrow().base_handle.set_offset(point(px(0.),px(0.)));cx.notify();}).detach();
        let mut this=Self{focus,search_focus,search,focus_pending:true,query:String::new(),placeholder_dark:None,selected,extra,rows:Arc::new(Vec::new()),indices:Arc::new(Vec::new()),roots:Vec::new(),skipped:0,limited:false,busy:false,error:String::new(),scan_token:0,scan_cancel:None,scan_task:None,preview_token:0,previews:HashMap::new(),lru:VecDeque::new(),scroll:UniformListScrollHandle::new(),selection_token:0,selecting:false,closed:false};
        this.refresh(cx);this
    }
    fn rebuild_filter(&mut self){self.indices=Arc::new(self.rows.iter().enumerate().filter(|(_,row)|self.query.is_empty()||row.title.to_lowercase().contains(&self.query)).map(|(i,_)|i).collect());}
    fn retire(preview:Preview,cx:&mut App){match preview{Preview::Ready(image)=>cx.defer(move|cx|cx.drop_image(image,None)),Preview::Loading{cancel,..}=>cancel.store(true,Ordering::Release),Preview::Failed=>{}}}
    fn clear_previews(&mut self,cx:&mut App){for(_,entry)in self.previews.drain(){Self::retire(entry,cx);}self.lru.clear();}
    fn cancel_scan(&mut self){self.scan_token=self.scan_token.wrapping_add(1);if let Some(cancel)=self.scan_cancel.take(){cancel.store(true,Ordering::Release);}self.scan_task=None;}
    fn refresh(&mut self,cx:&mut Context<Self>){
        if self.closed{return;}self.cancel_scan();self.clear_previews(cx);self.rows=Arc::new(Vec::new());self.indices=Arc::new(Vec::new());self.roots.clear();self.skipped=0;self.limited=false;self.error.clear();self.busy=true;self.selecting=false;self.selection_token=self.selection_token.wrapping_add(1);
        let token=self.scan_token;let cancel=Arc::new(AtomicBool::new(false));self.scan_cancel=Some(cancel.clone());let folder=self.extra.clone();
        self.scan_task=Some(cx.spawn(async move|weak,cx|{
            let result=meliora_core::RUNTIME.spawn_blocking(move||{let roots=wallpaper_library::steam_roots();wallpaper_library::scan(&roots,folder.as_deref(),&cancel)}).await;
            let _=weak.update(cx,|this,cx|{if this.closed||this.scan_token!=token{return;}this.busy=false;this.scan_cancel=None;match result{Ok(Scan{roots,items,skipped,limited})=>{this.roots=roots;this.rows=Arc::new(items);this.skipped=skipped;this.limited=limited;this.rebuild_filter();},Err(_)=>this.error="无法读取壁纸目录。".into()}cx.notify();});
        }));cx.notify();
    }
    pub fn close(&mut self,cx:&mut Context<Self>){if self.closed{return;}self.closed=true;self.cancel_scan();self.selection_token=self.selection_token.wrapping_add(1);self.clear_previews(cx);self.rows=Arc::new(Vec::new());self.indices=Arc::new(Vec::new());cx.emit(Intent::Close);cx.notify();}
    fn choose_folder(&mut self,cx:&mut Context<Self>){let future=cx.prompt_for_paths(PathPromptOptions{files:false,directories:true,multiple:false,prompt:Some("选择 Steam 库或壁纸目录".into())});cx.spawn(async move|weak,cx|{
        let Ok(Ok(Some(paths)))=future.await else{return;};let Some(path)=paths.into_iter().next()else{return;};let _=weak.update(cx,|this,cx|{if this.closed{return;}this.extra=Some(path.clone());cx.emit(Intent::Folder(path));this.refresh(cx);});
    }).detach();}
    fn choose(&mut self,project:PathBuf,cx:&mut Context<Self>){if self.selecting||self.closed{return;}self.selecting=true;self.selection_token=self.selection_token.wrapping_add(1);let token=self.selection_token;self.error.clear();cx.notify();
        cx.spawn(async move|weak,cx|{let result=meliora_core::RUNTIME.spawn_blocking(move||background_media::resolve_wallpaper(&project).and_then(|media|if matches!(media,Media::Video(_)){Ok(project)}else{Err("只可从此列表选择视频壁纸。".into())})).await;
            let _=weak.update(cx,|this,cx|{if this.closed||this.selection_token!=token{return;}this.selecting=false;match result{Ok(Ok(project))=>{cx.emit(Intent::Selected(project));this.close(cx);},Ok(Err(error))=>this.error=error,Err(_)=>this.error="无法读取壁纸项目。".into()}cx.notify();});
        }).detach();
    }
    fn preview(&mut self,row:&Wallpaper,cx:&mut Context<Self>)->Option<Arc<RenderImage>>{
        let path=row.preview.as_ref()?;if self.closed{return None;}
        self.lru.retain(|p|p!=path);self.lru.push_back(path.clone());
        if let Some(entry)=self.previews.get(path){return if let Preview::Ready(image)=entry{Some(image.clone())}else{None};}
        while self.previews.len()>=PREVIEW_LIMIT{let Some(old)=self.lru.pop_front()else{break;};if let Some(entry)=self.previews.remove(&old){Self::retire(entry,cx);}}
        self.preview_token=self.preview_token.wrapping_add(1);let token=self.preview_token;let cancel=Arc::new(AtomicBool::new(false));let worker_cancel=cancel.clone();let directory=row.directory.clone();let source=path.clone();let result_path=path.clone();
        let task=cx.spawn(async move|weak,cx|{
            // The semaphore permit stays with the Tokio job even if the card's
            // UI waiter is canceled during a fast scroll. No unbounded decodes.
            let result=meliora_core::RUNTIME.spawn(async move{let _permit=PREVIEW_GATE.acquire().await.ok()?;if worker_cancel.load(Ordering::Acquire){return None;}meliora_core::RUNTIME.spawn_blocking(move||wallpaper_preview::decode(&directory,&source).ok()).await.ok().flatten()}).await.ok().flatten();
            let _=weak.update(cx,|this,cx|{if this.closed||!matches!(this.previews.get(&result_path),Some(Preview::Loading{token:t,..})if *t==token){return;}this.previews.insert(result_path,result.map_or(Preview::Failed,Preview::Ready));cx.notify();});
        });self.previews.insert(path.clone(),Preview::Loading{token,cancel,_task:task});None
    }
    fn summary(&self,chinese:bool)->String{if !self.error.is_empty(){return self.error.clone();}if self.busy{return if chinese{"正在查找已下载的视频壁纸…"}else{"Finding downloaded video wallpapers…"}.into();}if self.roots.is_empty(){return if chinese{"未找到壁纸目录，可手动指定 Steam 库或壁纸文件夹。"}else{"No wallpaper directory found. Choose a Steam library or wallpaper folder."}.into();}if self.rows.is_empty(){return if chinese{"已找到壁纸目录，但没有可用的视频壁纸；场景、网页和未下载完整的项目不会显示。"}else{"No playable video wallpaper found. Scene, web and incomplete projects are excluded."}.into();}if chinese{format!("找到 {} 个视频壁纸，已跳过 {} 个其他类型或不完整项目。{}",self.rows.len(),self.skipped,if self.limited{"目录较大，请指定更具体的文件夹查看其余壁纸。"}else{""})}else{format!("Found {} video wallpapers; skipped {} incompatible or incomplete projects.{}",self.rows.len(),self.skipped,if self.limited{" Choose a narrower directory."}else{""})}}
}
impl Drop for WallpaperPicker{fn drop(&mut self){if let Some(cancel)=&self.scan_cancel{cancel.store(true,Ordering::Release);}for entry in self.previews.values(){if let Preview::Loading{cancel,..}=entry{cancel.store(true,Ordering::Release);}}}}
impl Render for WallpaperPicker{
    fn render(&mut self,window:&mut Window,cx:&mut Context<Self>)->impl IntoElement{
        if self.focus_pending{self.focus_pending=false;self.search_focus.focus(window,cx);}
        let zh=cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.language.starts_with("zh");
        let theme=cx.global::<Theme>().clone();let dark=theme.background_primary.red+theme.background_primary.green+theme.background_primary.blue<1.5;
        let text=rgb(if dark{0xf3f6f8}else{0x20262b});let secondary=rgb(if dark{0xbdc6cd}else{0x68747c});if self.placeholder_dark!=Some(dark){self.placeholder_dark=Some(dark);let muted:Hsla=palette::IntoColor::into_color(secondary);self.search.update(cx,|input,cx|input.set_placeholder_contrast(muted,muted,cx));}let accent=theme.button_primary;let border=meliora_ui_core::glass::rim_border(dark);let card=if dark{rgba(0xffffff12)}else{rgba(0xffffff78)};let card_hover=if dark{rgba(0xffffff22)}else{rgba(0xffffffaa)};
        let view=window.viewport_size();let vw=view.width.as_f32();let vh=view.height.as_f32();let(w,h,cw,ch)=popup_size(vw,vh);
        let rows=self.rows.clone();let indices=self.indices.clone();let count=indices.len();let weak=cx.entity().downgrade();let selected=self.selected.clone();
        let grid=uniform_grid("wallpaperGrid",count,Some(self.scroll.clone()),move|i,_,cx|{
            let row=&rows[indices[i]];let image=weak.update(cx,|this,cx|this.preview(row,cx)).ok().flatten();let chosen=selected.as_ref()==Some(&row.project);let bw=if chosen{2.}else{1.};let project=row.project.clone();let chooser=weak.clone();let tooltip=format!("{}\n{}",row.title,row.directory.to_string_lossy());
            div().size_full().p(px(5.)).child(div().id(("wallpaperCard",i)).size_full().relative().rounded(px(14.)).border(px(bw)).border_color(if chosen{accent}else{border}).bg(card).hover(move|d|d.bg(card_hover)).cursor_pointer().tooltip(build_tooltip(tooltip)).tooltip_show_delay(std::time::Duration::from_millis(700))
                .child(div().absolute().left(px(7.-bw)).right(px(7.-bw)).top(px(7.-bw)).h(px(110.)).rounded(px(9.)).overflow_hidden().bg(if dark{rgba(0x11172070)}else{rgba(0xe3e8ef88)}).flex().items_center().justify_center().text_size(px(13.)).text_color(secondary).child(if zh{"视频壁纸"}else{"Video wallpaper"}).when_some(image,|d,frame|d.child(img(frame).absolute().inset_0().size_full().object_fit(ObjectFit::Cover))))
                .child(div().absolute().left(px(10.-bw)).right(px(10.-bw)).top(px(123.-bw)).text_size(px(13.)).font_weight(if chosen{FontWeight::SEMIBOLD}else{FontWeight::MEDIUM}).text_color(text).whitespace_nowrap().overflow_hidden().text_ellipsis().child(row.title.clone()))
                .on_click(move|_,_,cx|{let _=chooser.update(cx,|this,cx|this.choose(project.clone(),cx));})).into_any_element()
        }).min_item_width(px(CELL_MIN)).fixed_item_height(px(CELL_HEIGHT)).overscan_rows(0);
        use crate::ui::library::playlist_view::{layout::header_color_roles,listenfree_header::render_ui_button};
        let colors=header_color_roles(dark);let folder_weak=cx.entity().downgrade();let refresh_weak=cx.entity().downgrade();
        let folder_label=if zh{"指定目录"}else{"Select folder"};let refresh_label=if zh{"刷新"}else{"Refresh"};
        let footer_width=(cw-18.-8.-(text_width(window,cx,folder_label,14.,FontWeight::MEDIUM)+28.).max(76.)-(text_width(window,cx,refresh_label,14.,FontWeight::MEDIUM)+28.).max(76.)).max(1.);
        let paths:Vec<String>=if self.roots.is_empty(){vec![if zh{"自动识别 Steam 的多个库目录"}else{"Automatically detect Steam libraries"}.into()]}else{self.roots.iter().take(2).map(|p|p.to_string_lossy().into_owned()).collect()};
        let footer_text=paths.iter().map(|p|middle_elide(p,footer_width,|s|text_width(window,cx,s,11.,FontWeight::NORMAL))).collect::<Vec<_>>().join("\n");
        let folder_button=render_ui_button("wallpaper-folder",0,folder_label.into(),true,colors,window,cx,move|cx|{let _=folder_weak.update(cx,|this,cx|this.choose_folder(cx));});
        let refresh_button=render_ui_button("wallpaper-refresh",0,refresh_label.into(),!self.busy,colors,window,cx,move|cx|{let _=refresh_weak.update(cx,|this,cx|this.refresh(cx));});
        let footer=div().absolute().left_0().right_0().bottom_0().h(px(54.)).flex().items_center().justify_between().gap(px(18.))
            .child(div().flex_1().min_w_0().max_h(px(32.)).overflow_hidden().text_size(px(11.)).text_color(secondary).child(footer_text))
            .child(div().flex().gap(px(8.)).child(folder_button).child(refresh_button));
        let motion=window.use_keyed_state("wallpaper-close-motion",cx,|_,_|CloseMotion::new());let ms=close_ms(cx);
        let(scale,animating)=motion.update(cx,|s,_|{s.retarget(ms);s.sample(Instant::now(),ms)});if animating{window.request_animation_frame();}
        let (hover,down,up,out)=(motion.clone(),motion.clone(),motion.clone(),motion);
        let glyph=rgb(if dark{0xeef2f5}else{0x394149});
        let close_button=div().id("wallpaper-close").absolute().top_0().right_0().size(px(30.)).rounded_full()
            .backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters())
            .shadow(vec![meliora_ui_core::glass::pill_shadow(dark)])
            .bg(meliora_ui_core::glass::pill_tint(dark,false)).border_1().border_color(border)
            .hover(move|d|d.bg(meliora_ui_core::glass::pill_hover_tint(dark,false)))
            .flex().items_center().justify_center().cursor_pointer()
            .on_hover(move|v,_,cx|{let ms=close_ms(cx);hover.update(cx,|s,cx|{s.hovered=*v;s.retarget(ms);cx.notify();});})
            .on_mouse_down(MouseButton::Left,move|_,_,cx|{let ms=close_ms(cx);down.update(cx,|s,cx|{s.pressed=true;s.retarget(ms);cx.notify();});})
            .on_mouse_up(MouseButton::Left,move|_,_,cx|{let ms=close_ms(cx);up.update(cx,|s,cx|{s.pressed=false;s.retarget(ms);cx.notify();});})
            .on_mouse_up_out(MouseButton::Left,move|_,_,cx|{let ms=close_ms(cx);out.update(cx,|s,cx|{s.pressed=false;s.hovered=false;s.retarget(ms);cx.notify();});})
            .child(meliora_ui_core::components::icons::icon("!bundled:icons/listenfree-close.svg").size(px(28.*0.48*scale)).text_color(glyph)).on_click(cx.listener(|this,_,_,cx|this.close(cx)));
        let empty_text=if self.busy{
            if zh{"正在读取壁纸列表…"}else{"Loading wallpapers…"}
        }else if !self.query.is_empty(){
            if zh{"没有匹配的壁纸。"}else{"No matching wallpapers."}
        }else if zh{"这里会显示已下载的视频壁纸。\n可点击下方“指定目录”查找其他位置。"}else{"Downloaded video wallpapers appear here.\nChoose a folder to find other locations."};
        let grid_host=div().absolute().left_0().right_0().top(px(126.)).bottom(px(66.)).overflow_hidden()
            .child(grid)
            .child(scrollbar().id("wallpaper-scroll").scroll_handle(ScrollableHandle::UniformList{handle:self.scroll.clone()}).slim(true).absolute().top_0().bottom_0().right_0().w(px(8.)))
            .when(count==0,|d|d.child(div().absolute().inset_0().px(px(15.)).flex().items_center().justify_center().text_center().text_size(px(14.)).text_color(secondary).child(empty_text)));
        let content=div().relative().w(px(cw)).h(px(ch))
            .child(div().absolute().top_0().left_0().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).text_color(text).child(if zh{"选择视频壁纸"}else{"Choose video wallpaper"}))
            .child(close_button)
            .child(div().absolute().left_0().right_0().top(px(36.)).h(px(40.)).text_size(px(12.)).text_color(if self.error.is_empty(){secondary}else{rgb(0xd65a5a)}).child(self.summary(zh)))
            .child(div().absolute().left_0().right_0().top(px(78.)).h(px(36.)).rounded_full().backdrop_filter(meliora_ui_core::glass::Material::GlassControl.filters()).border_1().border_color(border).bg(card).px(px(14.)).flex().items_center().child(div().w_full().text_size(px(13.)).text_color(text).child(self.search.clone())))
            .child(grid_host).child(footer);
        let panel=div().id("wallpaper-picker-panel").w(px(w)).h(px(h)).p(px(23.)).rounded(px(24.)).border_1().border_color(border)
            .backdrop_filter(meliora_ui_core::glass::Material::Sheet.filters())
            .bg(meliora_ui_core::glass::Material::Sheet.tint(if dark{0x1d242eff}else{0xf6f8fbff}))
            .shadow_lg()
            .relative().overflow_hidden().occlude().role(Role::Dialog).track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left,|_,_,cx|cx.stop_propagation())
            .on_key_down(cx.listener(|this,e:&KeyDownEvent,_,cx|{if e.keystroke.key.eq_ignore_ascii_case("escape"){this.close(cx);cx.stop_propagation();}}))
            .on_action(cx.listener(|this,_:&CloseModal,_,cx|{this.close(cx);cx.stop_propagation();})).child(content);
        anchored().position(point(px(0.),px(0.))).child(deferred(div().id("backgroundWallpaperPicker").w(px(vw)).h(px(vh)).rounded(px(if window.is_maximized(){0.}else{32.})).bg(rgba(0x00000055)).occlude().overflow_hidden().flex().items_center().justify_center().on_mouse_down(MouseButton::Left,cx.listener(|this,_,_,cx|this.close(cx))).child(panel)))
    }
}

#[cfg(test)]mod tests{use super::{popup_size,CELL_MIN,CELL_HEIGHT,middle_elide,CloseMotion};use std::time::Instant;use unicode_segmentation::UnicodeSegmentation;#[test]fn qml_popup_and_grid_metrics(){assert_eq!(popup_size(1000.,800.),(760.,610.,712.,562.));assert_eq!(popup_size(600.,450.),(560.,410.,512.,362.));assert_eq!((712./CELL_MIN).floor()as usize,3);assert_eq!((512./CELL_MIN).floor()as usize,2);assert_eq!(CELL_HEIGHT,165.);}
#[test]fn footer_middle_elision_preserves_unicode(){let result=middle_elide("A爱́BCD结尾Z",5.,|s|s.graphemes(true).count()as f32);assert_eq!(result,"A爱́…尾Z");assert_eq!(middle_elide("abc",4.,|s|s.len()as f32),"abc");}#[test]fn close_motion_retargets_continuously(){let mut m=CloseMotion::new();m.hovered=true;m.retarget(120);let(a,_)=m.sample(m.started,120);assert_eq!(a,1.);let(b,active)=m.sample(m.started+std::time::Duration::from_millis(120),120);assert!((b-1.025).abs()<0.0001&&!active);m.pressed=true;m.retarget(0);assert_eq!(m.sample(Instant::now(),0).0,0.96);}}
