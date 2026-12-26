use std::rc::Rc;

use gpui::*;

use crate::ui::library::{context_menus::AlbumContextMenuContext, table_shell::TableShell};
use crate::ui::library_table::AlbumColumn;
use meliora_library::types::Album;

use super::ViewSwitchMessage;

pub(crate) mod listenfree_album_tile;
pub(crate) mod mosaic_host;
pub(crate) mod flow_host;
#[allow(dead_code, unused_imports)]
pub(crate) mod listenfree_mosaic;
#[allow(dead_code, unused_imports)]
pub(crate) mod listenfree_flow;

#[derive(Clone)]
pub struct AlbumView {
    shell: Option<Entity<TableShell<Album, AlbumColumn>>>,
    flow: Option<Entity<flow_host::FlowHost>>,
}

impl AlbumView {
    pub(super) fn new(
        cx: &mut App,
        view_switch_model: Entity<super::NavigationHistory>,
        initial_scroll_offset: Option<f32>,
        initial_flow_index: Option<usize>,
    ) -> Entity<Self> {
        if cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.album_layout
            == meliora_settings::interface::AlbumLayout::Flow {
            let flow=flow_host::FlowHost::new(cx,view_switch_model,initial_flow_index);
            return cx.new(|_|AlbumView{shell:None,flow:Some(flow)});
        }
        let handler_model = view_switch_model.clone();
        let handler = Rc::new(move |cx: &mut App, id: &(u32, String)| {
            handler_model.update(cx, |_, cx| {
                cx.emit(ViewSwitchMessage::Release(id.0 as i64, None))
            })
        });

        let shell: Entity<TableShell<Album, AlbumColumn>> = TableShell::new(
            cx,
            handler,
            AlbumContextMenuContext::default(),
            initial_scroll_offset,
        );

        let table = shell.read(cx).table().clone();
        table.update(cx, |t,cx| t.set_view_mode(crate::ui::components::table::TableViewMode::Grid,cx));
        cx.new(|_| AlbumView { shell:Some(shell), flow:None })
    }

    pub(super) fn collection_artwork(&self,cx:&App)->Option<crate::ui::components::managed_image::CurrentArtwork>{
        Some(self.flow.as_ref()?.read(cx).collection_artwork(cx))
    }
    pub(super) fn take_collection_source(&self, album_id:i64,cx:&mut App)->Option<super::collection_morph::Source>{
        self.flow.as_ref()?.update(cx,|host,_|host.take_collection_source(album_id))
    }
    pub(super) fn collection_source(&self, album_id:i64,cx:&App)->Option<super::collection_morph::Source>{
        self.flow.as_ref()?.read(cx).current_collection_source(album_id,cx)
    }
    pub(super) fn set_collection_presentation(&self,blocked:bool,hidden:Option<i64>,cx:&mut App){
        if let Some(flow)=&self.flow {flow.update(cx,|host,cx|host.set_collection_presentation(blocked,hidden,cx));}
    }
    pub fn is_flow(&self)->bool{self.flow.is_some()}
    pub fn flow_index(&self,cx:&App)->Option<usize>{
        self.flow.as_ref().map(|f|f.read(cx).remembered_index(cx))
    }
    pub fn get_scroll_offset(&self, cx: &App) -> f32 {
        self.shell.as_ref().map(|s|s.read(cx).get_scroll_offset(cx)).unwrap_or(0.)
    }
}

impl Render for AlbumView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // 把 shell 作为子视图实体渲染：在 update 闭包里调用 shell.render 会返回一个
        // 借用 window/cx 的元素。
        if let Some(flow)=self.flow.clone(){flow.into_any_element()}
        else if let Some(shell)=self.shell.clone(){shell.into_any_element()}
        else {div().into_any_element()}
    }
}
