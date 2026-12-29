//! Original ImmersiveStage.qml: real transport, bottom hotzone, Fume article,
//! settings and real source/metadata entry points, independent of NowPlaying.
use super::*;
use meliora_settings::interface::ImmersivePreferences;
use palette::IntoColor;
#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) enum Popup{Settings,Sources}
pub(super) struct OriginalStage{#[cfg(windows)]pub video:video_backdrop::VideoBackdrop,pub fume:fume_view::FumeView,folia:folia_view::FoliaView,shown:bool,from:f32,header_from:f32,changed:Instant,last_touch:Instant,drag:bool,pub(super) popup:Option<Popup>,tab:usize,hide_task:Option<Task<()>>}
impl Default for OriginalStage {fn default()->Self{let now=Instant::now();Self{#[cfg(windows)]video:Default::default(),fume:Default::default(),folia:Default::default(),shown:true,from:1.,header_from:1.,changed:now,last_touch:now,drag:false,popup:None,tab:0,hide_task:None}}}
impl OriginalStage{
    fn alpha(&self,ms:u64)->(f32,bool){let to=if self.shown{1.}else{0.};if ms==0{return(to,false);}let t=(self.changed.elapsed().as_secs_f32()*1000./ms as f32).clamp(0.,1.);(self.from+(to-self.from)*t,t<1.&&(to-self.from).abs()>0.001)}
    fn header_alpha(&self,reduced:bool)->(f32,bool){let to=if self.shown{1.}else{0.};if reduced{return(to,false);}let t=(self.changed.elapsed().as_secs_f32()*1000./180.).clamp(0.,1.);(self.header_from+(to-self.header_from)*t,t<1.&&(to-self.header_from).abs()>0.001)}
    fn set_shown(&mut self,shown:bool,ms:u64){if self.shown!=shown{self.from=self.alpha(ms).0;self.header_from=self.header_alpha(ms==0).0;self.shown=shown;self.changed=Instant::now();}}
    pub fn reset(&mut self,_cx:&mut App){#[cfg(windows)]self.video.reset(_cx);*self=Default::default();}
}
fn change_pref(cx:&mut App,change:impl FnOnce(&mut ImmersivePreferences)){let model=cx.global::<SettingsGlobal>().model.clone();model.update(cx,|s,cx|{change(&mut s.interface.immersive);meliora_settings::save_settings(cx,s);cx.notify();});}
fn button(id:&'static str,path:&'static str,diameter:f32,glyph:f32)->Stateful<Div>{ImmersiveView::classic_round_button(id,diameter,true).child(icon(path).size(px(glyph)).text_color(gpui::rgb(0xffffff)))}
fn choice(label:&str,detail:&str,symbol:&str,selected:bool,enabled:bool)->Stateful<Div>{div().id(SharedString::from(label)).overflow_hidden().flex().items_center().h(px(60.)).gap(px(11.)).px(px(10.)).rounded(px(10.)).border_1().border_color(gpui::rgba(if selected{0x8ba7caff}else{0xffffff18})).bg(gpui::rgb(if selected{0x343f50}else{0x252b35})).opacity(if enabled{1.}else{0.52}).when(enabled,|d|d.cursor_pointer().hover(|d|d.bg(gpui::rgb(0x303641))))
    .child(div().size(px(36.)).flex_shrink_0().rounded(px(8.)).bg(gpui::rgba(0xacbcd318)).flex().items_center().justify_center().text_size(px(19.)).text_color(gpui::rgb(0x95a7c0)).child(symbol.to_owned()))
    .child(div().min_w(px(0.)).flex_1().flex().flex_col().gap(px(5.)).child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(gpui::rgb(0xe6eaf1)).text_ellipsis().child(label.to_owned())).child(div().text_size(px(10.)).text_color(gpui::rgb(0x929daf)).text_ellipsis().child(if enabled{detail.to_owned()}else{format!("{detail} · 待接入")})))}
impl ImmersiveView {
    pub(super) fn original_stage_ms(cx:&App)->u64{if reduced_motion_enabled(cx){0}else{220}}
    pub(super) fn original_stage_touch(&mut self,cx:&mut Context<Self>){let ms=Self::original_stage_ms(cx);self.original_stage.last_touch=Instant::now();let changed=!self.original_stage.shown;self.original_stage.set_shown(true,ms);if changed{cx.notify();}
        if self.original_stage.hide_task.is_some(){return;}
        self.original_stage.hide_task=Some(cx.spawn(async move|weak,cx|{loop{
            let remaining=weak.read_with(cx,|this,cx|{let delay=Duration::from_secs(cx.global::<SettingsGlobal>().model.read(cx).interface.immersive.delay()as u64);delay.saturating_sub(this.original_stage.last_touch.elapsed()).max(Duration::from_millis(50))}).unwrap_or(Duration::from_millis(50));
            cx.background_executor().timer(remaining).await;
            let stop=weak.update(cx,|this,cx|{if !this.active||this.stage_mode!=ImmersiveStageMode::Original{this.original_stage.hide_task=None;return true;}
                let delay=Duration::from_secs(cx.global::<SettingsGlobal>().model.read(cx).interface.immersive.delay()as u64);
                if this.original_stage.drag||this.original_stage.popup.is_some(){this.original_stage.last_touch=Instant::now();return false;}
                if this.original_stage.last_touch.elapsed()>=delay{this.original_stage.set_shown(false,Self::original_stage_ms(cx));this.original_stage.hide_task=None;cx.notify();true}else{false}}).unwrap_or(true);if stop{break;}
        }}));
    }
    pub(super) fn original_stage_popup(&mut self,popup:Option<Popup>,cx:&mut Context<Self>){self.original_stage.popup=popup;self.original_stage.tab=0;self.original_stage_touch(cx);cx.notify();}
    fn original_stage_info(&mut self,cx:&mut Context<Self>){#[cfg(feature="online_sources")]if crate::ui::library::mixed_catalog::current_catalog(cx).is_some(){crate::ui::library::track_editor_host::open_current_catalog_info(cx);return;}let path=self.current_track.read(cx).as_ref().map(|t|t.get_path().clone()).filter(|p|p.is_absolute()&&!meliora_core::media::is_http_path(p));if let Some(path)=path{let id=self.current_library_track.as_ref().map_or(0,|t|t.id);crate::ui::library::track_editor_host::open_path(cx,id,path);}}
    pub(super) fn render_original_stage(&mut self,pos:u64,duration:u64,playing:bool,window:&mut Window,cx:&mut Context<Self>)->AnyElement{
        let view=window.viewport_size();let(w,h)=(view.width.as_f32(),view.height.as_f32());let pref=cx.global::<SettingsGlobal>().model.read(cx).interface.immersive.clone();let reduced=reduced_motion_enabled(cx);
        if self.original_stage.popup.is_some() {
            if let Some(active) = cx.try_global::<crate::ui::components::modal::ModalActive>() {
                active.mark(window.window_handle().window_id());
            }
        }
        if self.original_stage.hide_task.is_none()&&self.original_stage.shown {self.original_stage_touch(cx);}
        let (alpha,moving)=self.original_stage.alpha(Self::original_stage_ms(cx));let(header_alpha,header_moving)=self.original_stage.header_alpha(reduced);if moving||header_moving{window.request_animation_frame();}
        let title=self.track_name.clone().unwrap_or_else(||tr!("NO_TRACK").into());let artist=self.artist_name.clone().unwrap_or_default();
        let art=self.image_key.clone();let epoch=self.track_epoch;
        let orbit_energy=if matches!(pref.lyric_style.as_str(),"claddagh"|"diorama")&&playing{
            self.spectrum_data.as_ref().map_or(0.,|entity|{
                let data=entity.read(cx);if data.post.is_empty(){0.}else{
                    let sum=(0..32).map(|i|((data.post[i*(data.post.len()-1)/31]+60.)/60.).clamp(0.,1.)).sum::<f32>();
                    (sum/32.*2.5).min(1.)
                }
            })
        }else{0.};
        let current_track_path=self.current_track.read(cx).as_ref().map(|t|t.get_path().clone());
        let article_fallback=art.as_ref().and_then(|key|self.artwork_snapshot.for_current_track(key,current_track_path.as_deref()));let article=if let Some(style)=folia_layout::Style::parse(&pref.lyric_style){self.original_stage.fume.reset();let weak=cx.entity().downgrade();self.original_stage.folia.render(style,self.parsed.clone(),title.clone(),artist.clone(),art.clone(),article_fallback,epoch,pos,playing,reduced,self.lyrics_stage_options.word_timing,self.lyrics_stage_options.translation,orbit_energy,move|time,cx|{if duration>0&&weak.read_with(cx,|this,_|this.track_epoch==epoch).unwrap_or(false){seek_to_fraction(time as f64/duration as f64,duration,cx);}},window,cx)}else{self.original_stage.folia.reset();self.original_stage.fume.render(self.parsed.clone(),title.clone(),artist.clone(),pos,playing,reduced,self.lyrics_stage_options.word_timing,window,cx)};
        let queue=button("immersive-original-queue","!bundled:icons/listenfree-queue.svg",34.,22.).tooltip(build_tooltip("播放列表")).on_click(|_,_,cx|cx.global::<Models>().detail_show_queue.clone().write(cx,true));
        let exit=button("immersive-original-back","!bundled:icons/listenfree-chevronLeft.svg",34.,22.).tooltip(build_tooltip("退出沉浸式")).on_click(cx.listener(|this,_,_,cx|{this.set_stage_mode(ImmersiveStageMode::Classic,cx);}));
        let eq=button("immersive-original-eq","!bundled:icons/listenfree-equalizer.svg",34.,22.).tooltip(build_tooltip("音效")).on_click(|_,window,cx|window.dispatch_action(Box::new(OpenEqualizer),cx));
        let previous=button("immersive-original-prev",LISTENFREE_PREVIOUS,32.,22.).on_click(|_,_,cx|cx.global::<PlaybackInterface>().previous());
        let play=button("immersive-original-play",if playing{LISTENFREE_PAUSE}else{LISTENFREE_PLAY},52.,38.).on_click(|_,_,cx|cx.global::<PlaybackInterface>().toggle_play_pause());
        let next=button("immersive-original-next",LISTENFREE_NEXT,32.,22.).on_click(|_,_,cx|cx.global::<PlaybackInterface>().next());
        let source=button("immersive-original-source","!bundled:icons/listenfree-sourceSwap.svg",34.,22.).tooltip(build_tooltip("MV 与歌词换源")).on_click(cx.listener(|this,_,_,cx|this.original_stage_popup(Some(Popup::Sources),cx)));
        let settings=button("immersive-original-settings", "!bundled:icons/listenfree-adjustments.svg",34.,22.).tooltip(build_tooltip("沉浸设置")).on_click(cx.listener(|this,_,_,cx|this.original_stage_popup(Some(Popup::Settings),cx)));
        let measure=|window:&mut Window,text:SharedString,sz:f32,weight:FontWeight|{let text=if text.contains(['\n','\r']){SharedString::from(text.replace(['\n','\r']," "))}else{text};let mut font=window.text_style().font();font.family=meliora_ui_core::ui_font::family(cx);font.weight=weight;let run=gpui::TextRun{len:text.len(),font,color:gpui::rgb(0xffffff).into_color(),background_color:None,underline:None,strikethrough:None,letter_spacing:None};window.text_system().shape_line(text,px(sz),&[run],None).width().as_f32()};let title_width=measure(window,title.clone(),15.,FontWeight::SEMIBOLD).max(measure(window,artist.clone(),11.,FontWeight::NORMAL)).min((w*0.18).clamp(80.,180.));
        let title_info=div().id("immersive-original-info").w(px(title_width)).flex().flex_col().items_end().gap(px(3.)).cursor_pointer().on_click(cx.listener(|this,_,_,cx|this.original_stage_info(cx)))
            .child(div().w_full().text_right().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(gpui::rgb(0xffffff)).text_ellipsis().child(title)).child(div().w_full().text_right().text_size(px(11.)).text_color(gpui::rgba(0xffffffbf)).text_ellipsis().child(artist));
        let cover_fallback=art.as_ref().and_then(|key|self.artwork_snapshot.for_current_track(key,current_track_path.as_deref()));let cover=div().id("immersive-original-info-cover").size(px(42.)).flex_shrink_0().relative().rounded(px(7.)).overflow_hidden().bg(gpui::rgb(0x8597a5)).flex().justify_center().items_center().when(cover_fallback.is_none(),|d|d.child(icon(MUSIC).size(px(21.)).text_color(gpui::rgba(0xffffffe0)))).cursor_pointer().on_click(cx.listener(|this,_,_,cx|this.original_stage_info(cx))).when_some(art,|d,key|d.child(div().absolute().inset_0().child(managed_image(("immersive-original-cover",epoch),key).thumb_max(128).fallback_frame(cover_fallback.clone()).size_full().object_fit(ObjectFit::Cover))));
        let strip=if self.original_stage.shown&&duration>0 {let weak=cx.entity().downgrade();div().absolute().bottom_0().left_0().w_full().h(px(16.)).child(slider().id(("immersive-original-progress",epoch)).w_full().h_full().original_progress(5.,true,true,true,0).original_progress_no_handle().commit_on_release().value(progress_fraction(pos,duration)).bg(gpui::rgba(0xffffff57)).text_color(gpui::rgba(0xffffffea)).on_change(move|v,_,cx|{if weak.read_with(cx,|this,_|this.track_epoch==epoch).unwrap_or(false){seek_to_fraction(v as f64,duration,cx);}})).into_any_element()}else{div().absolute().bottom_0().left_0().w_full().h(px(2.)).bg(gpui::rgba(0xffffff57)).child(div().h_full().w(relative(progress_fraction(pos,duration))).bg(gpui::rgba(0xffffffea))).into_any_element()};
        let mut traffic=div().absolute().right(px(9.)).top(px(7.)).opacity(header_alpha);
        #[cfg(not(target_os="macos"))]{traffic=traffic.child(crate::ui::header::traffic_cluster(window,cx));}
        let root=div().id("immersive-original-stage").absolute().inset_0().overflow_hidden()
            .on_key_down(cx.listener(|this,e:&gpui::KeyDownEvent,_,cx|{if e.keystroke.key=="escape" {if this.original_stage.popup.is_some(){this.original_stage_popup(None,cx);}else{this.set_stage_mode(ImmersiveStageMode::Classic,cx);}cx.stop_propagation();}}))
            .on_mouse_move(cx.listener(move|this,event:&gpui::MouseMoveEvent,_,cx|{if event.position.y.as_f32()>=h-if this.original_stage.shown{125.}else{26.}{this.original_stage_touch(cx);}}))
            .capture_any_mouse_down(cx.listener(move|this,event:&gpui::MouseDownEvent,_,cx|{if event.button==MouseButton::Left&&event.position.y.as_f32()>=h-16.&&this.original_stage.shown{this.original_stage.drag=true;this.original_stage_touch(cx);}}))
            .capture_any_mouse_up(cx.listener(|this,event:&gpui::MouseUpEvent,_,cx|{if event.button==MouseButton::Left&&this.original_stage.drag{this.original_stage.drag=false;this.original_stage_touch(cx);}}))
            .on_mouse_up_out(MouseButton::Left,cx.listener(|this,_,_,cx|{this.original_stage.drag=false;}))
            .child(article).when(pref.visualization=="spectrum",|d|d.child(self.original_spectrum(pref.height(),playing,cx)))
            .when(pref.visualization=="ambient",|d|d.child(div().absolute().inset_0().bg(gpui::immersive_rim(self.original_bands(playing,cx),window.scale_factor()))))
            .when(alpha>0.001,|d|d.child(div().absolute().top_0().left_0().w(px((w-130.).max(0.))).h(px(38.)).window_control_area(gpui::WindowControlArea::Drag))
                .child(traffic).child(div().absolute().bottom_0().left_0().h(px(100.)).w_full().opacity(alpha)
                .child(div().absolute().left(px(28.)).top(px(33.)).flex().gap(px(14.)).child(queue).child(exit).child(eq))
                .child(div().absolute().left(px(w/2.-86.)).top(px(24.)).flex().items_center().gap(px(28.)).child(previous).child(play).child(next))
                .child(div().absolute().right(px(28.)).top(px(29.)).flex().items_center().gap(px(12.)).child(source).child(settings).child(title_info).child(cover))))
            .when(!self.original_stage.shown&&alpha>0.001,|d|d.child(div().absolute().bottom_0().left_0().w_full().h(px(100.)).occlude()))
            .child(strip);
        root.when_some(self.original_stage.popup,|d,popup|d.child(self.render_original_popup(popup,&pref,w,h,cx))).into_any_element()
    }
    fn original_bands(&self,playing:bool,cx:&App)->[f32;3]{let mut energy=[0.;3];if !playing{return energy;}if let Some(data)=&self.spectrum_data{let data=data.read(cx);if !data.post.is_empty(){for i in 0..32{let idx=i*(data.post.len()-1)/31;let value=((data.post[idx]+60.)/60.).clamp(0.,1.);let range=if i<10{0}else if i<22{1}else{2};energy[range]+=value;}}}[(energy[0]*0.22).min(1.),(energy[1]*0.2).min(1.),(energy[2]*0.28).min(1.)]}
    fn original_spectrum(&self,height:u16,playing:bool,cx:&App)->AnyElement {let bands=self.spectrum_data.as_ref().map(|s|s.read(cx).post.clone());div().absolute().bottom_0().left_0().w_full().h(px(height as f32)).child(canvas(|_,_,_|(),move|bounds,_,window,_|{
        if !playing{return;}let Some(bands)=&bands else{return;};if bands.is_empty(){return;}let cell=bounds.size.width.as_f32()/32.;let bar=(cell-2.).max(1.);for i in 0..32{let sample=i as f32*(bands.len()-1)as f32/31.;let a=sample.floor()as usize;let b=(a+1).min(bands.len()-1);let db=bands[a]+(bands[b]-bands[a])*sample.fract();let value=((db+60.)/60.).clamp(0.,1.);let ht=height as f32*value;if ht<=0.{continue;}let rect=gpui::Bounds::new(point(bounds.origin.x+px(i as f32*cell+(cell-bar)/2.),bounds.origin.y+bounds.size.height-px(ht)),gpui::size(px(bar),px(ht)));window.paint_quad(gpui::fill(rect,linear_gradient(0.,linear_color_stop(gpui::rgba(0xb4d5f42d),0.),linear_color_stop(gpui::rgba(0xb4d5f4aa),1.))));}
    }).size_full()).into_any_element()}
    #[cfg(windows)]
    fn choose_local_mv(&mut self,cx:&mut Context<Self>){
        let epoch=self.track_epoch;let picker=self.original_stage.video.begin_picker();
        let future=cx.prompt_for_paths(gpui::PathPromptOptions{files:true,directories:false,multiple:false,prompt:Some("选择本地 MV".into())});
        cx.spawn(async move|weak,cx|{
            let Ok(Ok(Some(paths)))=future.await else{return;};let Some(path)=paths.into_iter().next()else{return;};
            let _=weak.update(cx,|this,cx|{
                if !this.active||this.stage_mode!=ImmersiveStageMode::Original||this.track_epoch!=epoch{return;}
                if this.original_stage.video.select(picker,epoch,path,cx){change_pref(cx,|s|s.background="mv".into());cx.notify();}
            });
        }).detach();
    }
    #[cfg(windows)]
    fn render_mv_source(&self,cx:&mut Context<Self>)->AnyElement{
        fn action(id:&'static str,label:&'static str,enabled:bool)->Stateful<Div>{div().id(id).h(px(38.)).px(px(14.)).rounded(px(10.)).border_1().border_color(gpui::rgb(0x53617a)).bg(gpui::rgb(0x303c4e)).text_color(gpui::rgb(0xedf3ff)).text_size(px(13.)).flex().items_center().justify_center().flex_shrink_0().opacity(if enabled{1.}else{0.48}).when(enabled,|d|d.cursor_pointer().hover(|d|d.bg(gpui::rgb(0x4a5f7a)))).child(label)}
        let title=self.track_name.as_ref().map(|s|s.to_string()).unwrap_or_default();let artist=self.artist_name.as_ref().map(|s|s.to_string()).unwrap_or_default();
        let online_mv_tip = "在线 MV 来源暂未接入，请使用本地视频";
        div().size_full().flex().flex_col().gap(px(8.))
            .child(div().flex().gap(px(8.)).child(action("mv-wy","网易云 · 待接入",false).tooltip(build_tooltip(online_mv_tip))).child(action("mv-bili","B 站 · 待接入",false).tooltip(build_tooltip(online_mv_tip))).child(action("mv-auto","自动匹配 · 待接入",false).tooltip(build_tooltip(online_mv_tip))).child(action("mv-local","选择本地视频",true).tooltip(build_tooltip("支持 MP4 / MKV / WebM / MOV / AVI / M4V")).on_click(cx.listener(|this,_,_,cx|this.choose_local_mv(cx)))))
            .child(div().mt(px(6.)).flex().gap(px(8.)).child(div().flex_1().min_w_0().h(px(38.)).px(px(12.)).rounded(px(10.)).bg(gpui::rgba(0xffffff22)).flex().items_center().text_size(px(13.)).text_color(gpui::rgba(0xffffffaa)).text_ellipsis().child(format!("{title} {artist}"))).child(action("mv-search","搜索",false).tooltip(build_tooltip(online_mv_tip)).w(px(80.))))
            .child(div().h(px(38.)).mt(px(4.)).text_size(px(12.)).text_color(gpui::rgb(0xa9b7c8)).child(self.original_stage.video.status()))
            .child(div().flex_1())
            .child(div().flex().gap(px(8.)).items_center().child(action("mv-offset-minus","画面 −0.5s",true).on_click(cx.listener(|this,_,_,cx|{this.original_stage.video.shift(-500);cx.notify();}))).child(div().w(px(50.)).text_center().text_size(px(13.)).child(format!("{:.1} s",self.original_stage.video.offset()as f64/1000.))).child(action("mv-offset-plus","画面 +0.5s",true).on_click(cx.listener(|this,_,_,cx|{this.original_stage.video.shift(500);cx.notify();}))))
            .into_any_element()
    }
    fn render_original_popup(&self,popup:Popup,pref:&ImmersivePreferences,w:f32,h:f32,cx:&mut Context<Self>)->AnyElement{
        let settings_popup=popup==Popup::Settings;let pw=if settings_popup{810f32.min((w-32.).max(0.))}else{980f32.min((w-48.).max(0.))};let ph=if settings_popup{572f32.min((h-32.).max(0.))}else{680f32.min((h-48.).max(0.))};let tab=self.original_stage.tab;
        let names=if popup==Popup::Settings {vec!["歌词样式","可视化","背景"]}else{vec!["MV","歌词"]};let mut tabs=div().absolute().left(px(24.)).top(px(if settings_popup{90.}else{109.})).flex().when(settings_popup,|d|d.right(px(24.)).gap(px(4.))).when(!settings_popup,|d|d.w(px(100.)).flex_col().gap(px(8.)));for(i,name)in names.iter().enumerate(){tabs=tabs.child(div().id(("immersive-tab",i)).when(settings_popup,|d|d.flex_1().h(px(34.)).rounded(px(8.))).when(!settings_popup,|d|d.w(px(100.)).h(px(50.)).rounded(px(12.))).flex().items_center().justify_center().bg(gpui::rgb(if tab==i{0x343d4b}else{0x252b35})).cursor_pointer().child(*name).on_click(cx.listener(move|this,_,_,cx|{this.original_stage.tab=i;cx.notify();})));}
        let mut body=div().id("immersive-options-scroll").absolute().left(px(if settings_popup{24.}else{146.})).right(px(24.)).top(px(if settings_popup{142.}else{106.})).bottom(px(if settings_popup{89.}else{24.})).overflow_y_scroll().flex().flex_col().gap(px(8.));
        if popup==Popup::Sources {if tab==0 {
            #[cfg(windows)]{body=body.child(self.render_mv_source(cx));}
            #[cfg(not(windows))]{body=body.child(div().text_size(px(13.)).child("本地 MV 使用 Windows Media Foundation；在线 MV 来源尚未接入"));}
        } else {body=body.child(choice("歌词匹配","选择来源、搜索和预览后应用","词",false,true).on_click(cx.listener(|this,_,_,cx|{this.original_stage_popup(None,cx);crate::ui::library::lyric_match_host::open_current(Some(this.focus_handle.clone()),cx);})));}}
        else if tab==0 {let opts=[("classic","流光","逐字扫光 · 轻盈浮动","Aa"),("cadenza","心象","字距呼吸 · 层叠余辉","心"),("partita","云阶","错落分组 · 阶梯排版","阶"),("fume","浮名","纸面游走 · 逐字印记","名"),("cappella","群唱","对话气泡 · 交替吟唱","···"),("tilt","倾诉","斜向长句 · 字符交错","斜"),("claddagh","回环","椭圆轨道 · 逐字聚焦","∞"),("diorama","镜台","空间镜头 · 字形残影","◇"),("monet","莫奈","柔色画布 · 纵向诗行","墨"),("pendolo","时计","轮轴弧线 · 擒纵节奏","◷"),("sonnet","商籁","海报构图 · 片段蒙太奇","S"),("tempera","凝彩","色块构成 · 字符入场","▧"),("still","静止","安静阅读 · 前后诗句","静")];let cols=if pw<660.{2}else{3};for row in opts.chunks(cols){let mut el=div().w_full().flex().gap(px(8.));for &(key,label,detail,symbol)in row{let enabled=key=="fume"||folia_layout::Style::parse(key).is_some();let mut ch=choice(label,detail,symbol,pref.lyric_style==key,enabled).w(px(((pw-48.)-(cols-1)as f32*8.)/cols as f32));if enabled{ch=ch.on_click(move|_,_,cx|change_pref(cx,|s|s.lyric_style=key.into()));}el=el.child(ch);}body=body.child(el);}}
        else if tab==1{for (key,label,detail,symbol)in [("none","关闭","只保留歌词与背景","—"),("spectrum","柱状频谱","贴着底边，随各频段实时起伏","▥"),("ambient","氛围灯","12 px 贴边光晕，跟随低、中、高频呼吸","◌")]{let enabled=true;let mut ch=choice(label,detail,symbol,pref.visualization==key,enabled);if enabled{ch=ch.on_click(move|_,_,cx|change_pref(cx,|s|s.visualization=key.into()));}body=body.child(ch);}if pref.visualization=="spectrum"{let current=pref.height();body=body.child(div().flex().items_center().gap(px(18.)).child(format!("频谱高度  {current} px")).child(slider().id("immersive-original-height").w(px(350f32.min(pw*0.42))).h(px(6.)).rounded_full().commit_on_release().value((current-40)as f32/200.).on_change(|v,_,cx|change_pref(cx,|s|s.visual_height=(40.+v*200.).round()as u16))));}}
        else {for(key,label,detail,symbol)in [("aura","动态流转","封面色彩交融，缓慢流动的光场","≈"),("blur","模糊专辑","柔和纹理铺满屏幕","▦"),("mv","MV 画面","暂无画面时显示封面 · 在线自动匹配待接入","▷")]{let enabled=key!="mv"||cfg!(windows);let mut ch=choice(label,detail,symbol,pref.background==key,enabled).h(px(72.));if enabled{ch=ch.on_click(move|_,_,cx|change_pref(cx,|s|s.background=key.into()));}body=body.child(ch);}}
        let panel=div().id("immersive-original-popup").w(px(pw)).h(px(ph)).rounded(px(if settings_popup{20.}else{24.})).relative().overflow_hidden().occlude().backdrop_filter(crate::ui::controls::island_glass_filters()).bg(gpui::rgba(0x1b2029e8)).border_1().border_color(gpui::rgba(0xffffff26)).on_mouse_down(MouseButton::Left,|_,_,cx|cx.stop_propagation())
            .child(div().absolute().left(px(24.)).right(px(24.)).top(px(24.)).flex().justify_between().items_start().child(div().flex().flex_col().child(div().text_size(px(if settings_popup{20.}else{23.})).font_weight(FontWeight::SEMIBOLD).child(if popup==Popup::Settings{"沉浸设置"}else{"换源"})).child(div().text_size(px(12.)).text_color(gpui::rgb(0x969eac)).child(if popup==Popup::Settings{"让文字、光与音乐一起流动"}else{"选择 MV 与歌词来源"}))).child(button("immersive-original-popup-close","!bundled:icons/listenfree-close.svg",28.,18.).on_click(cx.listener(|this,_,_,cx|this.original_stage_popup(None,cx)))))
            .child(tabs).child(body).when(popup==Popup::Settings,|d|d.child(div().absolute().bottom(px(24.)).left(px(24.)).right(px(24.)).h(px(43.)).flex().items_center().gap(px(12.)).border_t_1().border_color(gpui::rgba(0xffffff16)).child("控件自动隐藏").child(slider().id("immersive-original-hide-delay").flex_1().h(px(6.)).rounded_full().commit_on_release().value((pref.delay()-1)as f32/9.).on_change(|v,_,cx|change_pref(cx,|s|s.hide_delay=(1.+v*9.).round()as u8))).child(format!("{} s",pref.delay()))));
        div().id("immersive-original-modal").absolute().inset_0().occlude().flex().items_center().justify_center().bg(gpui::rgba(0x00000065)).on_mouse_down(MouseButton::Left,cx.listener(|this,_,_,cx|this.original_stage_popup(None,cx))).child(panel).into_any_element()
    }
}
