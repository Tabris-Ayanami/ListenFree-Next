use std::rc::Rc;

use gpui::*;

use crate::ui::library::table_shell::TableShell;
use crate::ui::library_table::ArtistColumn;
use meliora_library::types::ArtistWithCounts;

use super::{NavigationHistory, ViewSwitchMessage};

// 纯标准库 QML 网格几何/虚拟化/交互动效 helper；在依赖不可达环境暂不提交大型未编译 GPUI 重写，
// 保留现有可用 TableShell 实现与公开接口，供 Dot 接续接入。
#[allow(dead_code)]
pub(crate) mod listenfree_grid_geometry;

#[derive(Clone)]
pub struct ArtistView {
    shell: Entity<TableShell<ArtistWithCounts, ArtistColumn>>,
}

impl ArtistView {
    pub(super) fn new(
        cx: &mut App,
        view_switch_model: Entity<NavigationHistory>,
        initial_scroll_offset: Option<f32>,
    ) -> Entity<Self> {
        let handler_model = view_switch_model.clone();
        let handler = Rc::new(move |cx: &mut App, id: &i64| {
            handler_model.update(cx, |_, cx| cx.emit(ViewSwitchMessage::Artist(*id)))
        });

        let shell: Entity<TableShell<ArtistWithCounts, ArtistColumn>> =
            TableShell::new(cx, handler, (), initial_scroll_offset);

        cx.new(|_| ArtistView { shell })
    }

    pub fn get_scroll_offset(&self, cx: &App) -> f32 {
        self.shell.read(cx).get_scroll_offset(cx)
    }
}

impl Render for ArtistView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // 子视图实体：借用的缘由见 album_view。
        self.shell.clone().into_any_element()
    }
}
