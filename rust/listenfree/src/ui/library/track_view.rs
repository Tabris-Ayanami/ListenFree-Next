use std::{cell::RefCell, path::PathBuf, rc::Rc};

use gpui::*;

use crate::ui::library_table::{TrackColumn, listenfree_song_layout};
use crate::ui::{
    components::table::Table,
    library::{
        context_menus::{TrackContextMenuContext, play_from_track, replace_on_track_activation},
        table_shell::TableShell,
    },
};
use meliora_library::types::Track;
use meliora_playback::{interface::PlaybackInterface, queue::QueueItemData};

/// 从表格行构造播放队列。双击处理器与下面右键菜单的「从这里播放」共用它。
fn queue_items_from_rows(items: &[(i64, Option<i64>, String)]) -> Vec<QueueItemData> {
    items
        .iter()
        .map(|(id, album_id, path)| QueueItemData::new(PathBuf::from(path), Some(*id), *album_id))
        .collect()
}

#[derive(Clone)]
pub struct TrackView {
    shell: Entity<TableShell<Track, TrackColumn>>,
}

impl TrackView {
    pub(super) fn new(cx: &mut App, initial_scroll_offset: Option<f32>) -> Entity<Self> {
        // 刻意用弱引用：Table 持有的行回调会捕获这个 cell，强引用
        // Entity 会成环——把整棵表钉在导航历史里无法释放。
        let table_ref = Rc::new(RefCell::new(None::<WeakEntity<Table<Track, TrackColumn>>>));
        let table_ref_clone = table_ref.clone();

        let handler = Rc::new(move |cx: &mut App, id: &(i64, Option<i64>, String)| {
            let Some(table) = table_ref_clone.borrow().as_ref().and_then(|w| w.upgrade()) else {
                return;
            };
            let Some(items) = table.read(cx).get_items() else {
                return;
            };

            // 这里不做逐曲目的 `Path::exists` 探测：过滤整张表就是每首曲目 stat 一个
            // 文件（大库上双击一次就是 10k 次系统调用），在此之前什么都播不了。
            // 丢失的文件改由播放引擎跳过，而行可用性已经据行数据置灰了。
            if items.is_empty() {
                return;
            }

            // 按稳定曲目 ID 在当前排序快照中定位；若曲目已被删除或刷新掉则直接返回，
            // 绝不回退到下标 0 误播另一首。
            let Some(index) = listenfree_song_layout::find_track_index_by_id(&items, id.0) else {
                return;
            };

            let (id, album_id, path) = &items[index];
            let item = QueueItemData::new(PathBuf::from(path), Some(*id), *album_id);
            let replacement = replace_on_track_activation(cx)
                .then(|| queue_items_from_rows(&items));
            cx.global::<PlaybackInterface>().activate_track(item, replacement);
        });

        let context_menu_context = TrackContextMenuContext {
            show_go_to_album: true,
            show_go_to_artist: true,
            play_from_here: Some(Rc::new({
                let table_ref = table_ref.clone();
                move |cx, track| {
                    let Some(table) = table_ref.borrow().as_ref().and_then(|w| w.upgrade()) else {
                        return;
                    };
                    let Some(items) = table.read(cx).get_items() else {
                        return;
                    };

                    // 不做逐曲目的 exists() 探测（理由与上面的双击处理器相同）；
                    // 播放时跳过丢失的文件
                    play_from_track(cx, track, || queue_items_from_rows(&items));
                }
            })),
        };

        let shell: Entity<TableShell<Track, TrackColumn>> =
            TableShell::new(cx, handler, context_menu_context, initial_scroll_offset);
        *table_ref.borrow_mut() = Some(shell.read(cx).table().downgrade());

        cx.new(|_| TrackView { shell })
    }

    pub fn get_scroll_offset(&self, cx: &App) -> f32 {
        self.shell.read(cx).get_scroll_offset(cx)
    }
}

impl Render for TrackView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (header, table) = {
            let shell = self.shell.read(cx);
            (shell.header().clone(), shell.table().clone())
        };

        div()
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .on_action(cx.listener(|this, _: &super::EscapeBack, _, cx| {
                let table = this.shell.read(cx).table().clone();
                let cleared = table.update(cx, |table, cx| table.clear_selection(cx));
                if cleared {
                    cx.stop_propagation();
                } else {
                    cx.propagate();
                }
            }))
            .child(
                div()
                    .px(px(listenfree_song_layout::PAGE_HORIZONTAL_PADDING))
                    .pb(px(0.0))
                    .flex()
                    .flex_col()
                    .w_full()
                    .h_full()
                    .min_h(px(0.0))
                    .child(header)
                    .child(table),
            )
    }
}
