//! User-authorized smart-library health check, first stage: no automatic
//! repair, no audio/album download, no tag writes. Only explicit editor
//! navigation opens the existing local-track editor.
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Window,
    div, prelude::FluentBuilder, px, rgba,
};
use meliora_library::{
    Pool,
    health::{self, HealthDetail, HealthError, HealthFilter, HealthReport},
    scan::ScanInterface,
};
use meliora_settings::SettingsGlobal;
use meliora_ui_core::{components::alert, glass::{self, Material}};
use std::{sync::{Arc,atomic::{AtomicBool,AtomicUsize,Ordering}},time::Duration};
use crate::ui::components::modal::modal;
use super::original_settings::action_pill;

fn tr(zh:bool, chinese:&'static str, english:&'static str)->&'static str {
    if zh { chinese } else { english }
}
fn is_zh(cx:&App)->bool {
    let s=cx.global::<SettingsGlobal>().model.read(cx);
    s.interface.language.is_empty() || s.interface.language.starts_with("zh")
}
fn label(filter:HealthFilter,zh:bool)->&'static str {
    match filter {
        HealthFilter::All=>tr(zh,"全部问题","All findings"),
        HealthFilter::Artist=>tr(zh,"未登记歌手","No indexed artist"),
        HealthFilter::Album=>tr(zh,"未登记专辑","No indexed album"),
        HealthFilter::Artwork=>tr(zh,"未登记封面","No indexed artwork"),
        HealthFilter::Lyrics=>tr(zh,"未登记歌词","No indexed lyrics"),
        HealthFilter::MissingFile=>tr(zh,"文件未找到","File missing"),
        HealthFilter::UnknownFile=>tr(zh,"文件状态未知","File status unknown"),
    }
}

#[derive(Clone,Copy)]
enum ScanState { Ready, Running, Busy, Cancelled, Failed }
pub(super) struct LibraryHealth {
    open:bool,
    state:ScanState,
    cancel:Arc<AtomicBool>,
    progress:Arc<AtomicUsize>,
    report:Option<Arc<HealthReport>>,
    filter:HealthFilter,
    page:usize,
    details:Vec<HealthDetail>,
    page_generation:u64,
    page_loading:bool,
    page_failed:bool,
    focus:FocusHandle,
    focus_pending:bool,
}
impl Drop for LibraryHealth {
    fn drop(&mut self) { self.cancel.store(true,Ordering::Release); }
}
impl LibraryHealth {
    pub(super) fn new(cx:&mut App)->Entity<Self>{
        let view=cx.new(|cx|Self{
            open:true,state:ScanState::Ready,
            cancel:Arc::new(AtomicBool::new(false)),
            progress:Arc::new(AtomicUsize::new(0)),
            report:None,filter:HealthFilter::All,page:0,details:Vec::new(),
            page_generation:0,page_loading:false,page_failed:false,
            focus:cx.focus_handle(),focus_pending:true,
        });
        view.update(cx,|this,cx|this.start(cx));
        view
    }
    pub(super) fn is_open(&self)->bool { self.open }
    pub(super) fn reopen(&mut self,cx:&mut Context<Self>){
        self.open=true;self.focus_pending=true;
        if self.report.is_none()&&!matches!(self.state,ScanState::Running){self.start(cx);}
        cx.notify();
    }
    fn dismiss(&mut self,cx:&mut Context<Self>){
        self.open=false;
        if matches!(self.state,ScanState::Running) {
            self.cancel.store(true,Ordering::Release);
        }
        cx.notify();
    }
    fn start(&mut self,cx:&mut Context<Self>){
        if matches!(self.state,ScanState::Running){return;}
        let Some(permit)=cx.global::<ScanInterface>().try_begin_maintenance() else {
            self.state=ScanState::Busy;cx.notify();return;
        };
        self.report=None;self.details.clear();self.filter=HealthFilter::All;self.page=0;
        self.page_generation=self.page_generation.wrapping_add(1);
        self.page_loading=false;self.page_failed=false;
        self.state=ScanState::Running;
        self.cancel=Arc::new(AtomicBool::new(false));
        self.progress=Arc::new(AtomicUsize::new(0));
        let pool=cx.global::<Pool>().0.clone();
        let cancel=self.cancel.clone();let progress=self.progress.clone();
        cx.spawn(async move|weak,cx|{
            let result=meliora_core::RUNTIME.spawn(async move{
                // Retain the existing maintenance permit until all index
                // and filesystem reads are done, including cancellation.
                let _permit=permit;
                health::check_library(&pool,cancel,progress).await
            }).await.unwrap_or(Err(HealthError::Worker));
            let _=weak.update(cx,|this,cx|{
                match result{
                    Ok(report)=>{
                        this.report=Some(Arc::new(report));this.state=ScanState::Ready;
                        this.load_page(cx);
                    }
                    Err(HealthError::Cancelled)=>this.state=ScanState::Cancelled,
                    Err(_)=>this.state=ScanState::Failed,
                }
                cx.notify();
            });
        }).detach();
        // Progress wakes only during this explicit read-only check.
        let progress=self.progress.clone();
        cx.spawn(async move|weak,cx|{
            let mut last=0;
            loop{
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let n=progress.load(Ordering::Acquire);
                let running=weak.update(cx,|this,cx|{
                    if !matches!(this.state,ScanState::Running)||!Arc::ptr_eq(&this.progress,&progress){return false;}
                    if this.open&&last!=n{cx.notify();}
                    true
                }).unwrap_or(false);
                if !running{break;}last=n;
            }
        }).detach();
        cx.notify();
    }
    fn load_page(&mut self,cx:&mut Context<Self>){
        let Some(report)=self.report.clone() else {return;};
        self.page=self.page.min(report.page_count(self.filter).saturating_sub(1));
        self.page_generation=self.page_generation.wrapping_add(1);
        let generation=self.page_generation;let filter=self.filter;let page=self.page;
        self.page_loading=true;self.page_failed=false;self.details.clear();
        let pool=cx.global::<Pool>().0.clone();
        cx.spawn(async move|weak,cx|{
            let result=meliora_core::RUNTIME.spawn(async move{
                health::load_details(&pool,report.page(filter,page)).await
            }).await;
            let _=weak.update(cx,|this,cx|{
                if this.page_generation!=generation{return;}
                this.page_loading=false;
                match result{
                    Ok(Ok(details))=>this.details=details,
                    _=>this.page_failed=true,
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
}

impl Render for LibraryHealth {
    fn render(&mut self,window:&mut Window,cx:&mut Context<Self>)->impl IntoElement{
        if !self.open{return div().into_any_element();}
        if self.focus_pending{self.focus_pending=false;self.focus.focus(window,cx);}
        let zh=is_zh(cx);let theme=alert::dialog_theme(cx);
        let bg=theme.background_primary;
        let dark=0.2126*bg.red+0.7152*bg.green+0.0722*bg.blue<0.5;
        let busy=matches!(self.state,ScanState::Running);
        let title=tr(zh,"曲库健康检查","Library health check");
        let status=match self.state{
            ScanState::Running=>format!("{} {}",tr(zh,"已检查歌曲","Tracks checked"),self.progress.load(Ordering::Acquire)),
            ScanState::Busy=>tr(zh,"资料库正在扫描或维护，请稍后重试。","Library scan or maintenance is active. Retry later.").into(),
            ScanState::Cancelled=>tr(zh,"检查已取消，未修改任何歌曲。","Check cancelled. No tracks changed.").into(),
            ScanState::Failed=>tr(zh,"无法读取完整资料库，请重试。","Could not read the complete library. Retry.").into(),
            ScanState::Ready=>self.report.as_ref().map(|r|format!("{} {} · {} {}",tr(zh,"共检查","Checked"),r.scanned,tr(zh,"有问题的歌曲","Tracks with findings"),r.count(HealthFilter::All))).unwrap_or_default(),
        };
        let mut tabs=div().w_full().flex().flex_wrap().gap(px(6.));
        if let Some(report)=self.report.as_ref(){
            for (i,filter) in HealthFilter::ALL.into_iter().enumerate(){
                let active=filter==self.filter;
                tabs=tabs.child(div().id(("health-filter",i)).rounded_full().px(px(10.)).py(px(5.))
                    .border_1().border_color(if active{theme.button_primary}else{glass::rim_border(dark)})
                    .bg(if active{theme.button_primary}else{glass::pill_tint(dark,false)})
                    .backdrop_filter(Material::GlassPill.filters())
                    .text_xs().font_weight(FontWeight::MEDIUM).text_color(if active{theme.button_primary_text}else{theme.text})
                    .cursor_pointer().hover(move|s|s.bg(glass::pill_hover_tint(dark,false)))
                    .child(format!("{} {}",label(filter,zh),report.count(filter)))
                    .on_click(cx.listener(move|this,_,_,cx|{
                        if this.filter!=filter{this.filter=filter;this.page=0;this.load_page(cx);}
                    })));
            }
        }
        let mut rows=div().id("health-details-list").w_full().h(px((window.viewport_size().height.as_f32()-340.).clamp(112.,330.)))
            .overflow_y_scroll().flex().flex_col().gap(px(6.)).p(px(6.));
        if self.page_loading{
            rows=rows.child(div().p(px(12.)).text_sm().text_color(theme.text_secondary).child(tr(zh,"正在读取当前页…","Loading page…")));
        }else if self.page_failed{
            rows=rows.child(div().p(px(12.)).text_sm().text_color(theme.text_secondary).child(tr(zh,"读取失败，请重新检查。","Page could not be loaded. Check again.")));
        }else if self.details.is_empty()&&self.report.is_some(){
            rows=rows.child(div().p(px(12.)).text_sm().text_color(theme.text_secondary).child(tr(zh,"没有此类问题。","No findings in this category.")));
        }else{
            for detail in &self.details{
                let id=detail.issue.track_id;
                let track=detail.track.as_ref();
                let title=track.map(|t|t.title.clone()).unwrap_or_else(||tr(zh,"歌曲已从索引移除","Track removed from index").into());
                let subtitle=track.map(|t|format!("{} · {}",t.artist.as_deref().filter(|s|!s.trim().is_empty()).unwrap_or("—"),t.album.as_deref().filter(|s|!s.trim().is_empty()).unwrap_or("—"))).unwrap_or_default();
                let description=HealthFilter::ALL.into_iter().skip(1).filter(|f|detail.issue.has(*f)).map(|f|label(f,zh)).collect::<Vec<_>>().join(" · ");
                let can_edit=track.is_some()&&!detail.issue.has(HealthFilter::MissingFile)&&!detail.issue.has(HealthFilter::UnknownFile);
                let path=track.map(|t|t.location.clone());
                rows=rows.child(div().id(("health-track",id as usize)).w_full().flex().items_center().gap(px(8.)).rounded(px(12.)).px(px(10.)).py(px(8.))
                    .bg(if dark{rgba(0xffffff_0d)}else{rgba(0xffffff_60)})
                    .child(div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(2.))
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(theme.text).truncate().child(title))
                        .child(div().text_xs().text_color(theme.text_secondary).truncate().child(subtitle))
                        .child(div().text_size(px(11.)).text_color(theme.text_secondary).truncate().child(description)))
                    .child(action_pill(("health-edit",id as usize),tr(zh,"编辑信息","Edit info"),dark,can_edit).when(can_edit,|d|d.on_click(cx.listener(move|this,_,_,cx|{
                        if let Some(path)=path.clone(){this.dismiss(cx);crate::ui::library::track_editor_host::open_path(cx,id,path);}
                    })))));
            }
        }
        let pages=self.report.as_ref().map(|r|r.page_count(self.filter)).unwrap_or(1);
        let weak=cx.weak_entity();
        modal().alert().on_exit(move|_,cx|{let _=weak.update(cx,|this,cx|this.dismiss(cx));})
            .child(div().id("library-health-dialog").w(px(690.)).max_w_full().p(px(22.)).flex().flex_col().gap(px(12.))
                .track_focus(&self.focus)
                .child(div().text_center().text_size(px(19.)).font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().text_sm().text_color(theme.text_secondary).text_center().child(tr(zh,
                    "只读检查曲库索引及文件可访问性，不会修改文件。未登记不等于原文件没有标签；状态未知不算缺失。",
                    "Read-only check of indexed metadata and file availability. Not indexed does not prove tags are absent; unknown availability is not missing.")))
                .child(div().text_sm().text_color(theme.text).child(status))
                .when(self.report.is_some(),|d|d.child(tabs).child(div().w_full().rounded(px(14.)).border_1().border_color(glass::rim_border(dark)).bg(glass::pill_tint(dark,false)).child(rows)))
                .when(self.report.is_some(),|d|d.child(div().flex().items_center().justify_between()
                    .child(action_pill("health-prev",tr(zh,"上一页","Previous"),dark,self.page>0).when(self.page>0,|e|e.on_click(cx.listener(|this,_,_,cx|{this.page=this.page.saturating_sub(1);this.load_page(cx);}))))
                    .child(div().text_xs().text_color(theme.text_secondary).child(format!("{} / {}",self.page+1,pages)))
                    .child(action_pill("health-next",tr(zh,"下一页","Next"),dark,self.page+1<pages).when(self.page+1<pages,|e|e.on_click(cx.listener(|this,_,_,cx|{this.page+=1;this.load_page(cx);})))) ))
                .child(div().flex().gap(px(10.)).justify_center()
                    .child(action_pill("health-cancel",tr(zh,if busy{"取消检查"}else{"关闭"},if busy{"Cancel check"}else{"Close"}),dark,true)
                        .on_click(cx.listener(|this,_,_,cx|{if matches!(this.state,ScanState::Running){this.cancel.store(true,Ordering::Release);cx.notify();}else{this.dismiss(cx);}})))
                    .child(action_pill("health-refresh",tr(zh,"重新检查","Check again"),dark,!busy).when(!busy,|e|e.on_click(cx.listener(|this,_,_,cx|this.start(cx)))))))
            .into_any_element()
    }
}
