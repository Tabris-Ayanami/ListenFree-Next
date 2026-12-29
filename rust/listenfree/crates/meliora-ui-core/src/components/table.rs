mod column_resize_handle;
pub mod grid_item;
pub mod table_data;

mod table_item;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use crate::design::ICON_SM;
use crate::storage_data::{TableSettings, TableSortSetting, TableViewModeSetting};
use crate::{
    caching::meliora_cache,
    components::{
        context::context,
        drag_drop::DragPreview,
        icons::{CHEVRON_DOWN, CHEVRON_UP, MUSIC, icon},
        menu::{menu, menu_check_item},
        scrollbar::{ScrollbarAxis, floating_scrollbar},
        table::table_data::TABLE_HEADER_HEIGHT,
        uniform_grid::uniform_grid,
    },
    models::Models,
    selection::{TrackSelectionState, is_primary_modifier},
    theme::Theme,
    util::{create_or_retrieve_view, prune_views},
};
use column_resize_handle::column_resize_handle;
use gpui::{prelude::FluentBuilder, *};
use indexmap::IndexMap;
use meliora_library::Pool;
use meliora_settings::{SettingsGlobal, interface::clamp_grid_min_item_width};
use rustc_hash::{FxBuildHasher, FxHashMap};
use table_data::{
    Column, ColumnReorderDrag, DEFAULT_COLUMN_WIDTH, GridContext, MIN_COLUMN_WIDTH, SongNavAction,
    TABLE_HEADER_GROUP, TABLE_IMAGE_COLUMN_WIDTH, TableData, TableSort,
};
use table_item::{ROW_HEIGHT, SongItemState, TableItem};

type RowMap<T, C> = FxHashMap<usize, Entity<TableItem<T, C>>>;

#[allow(type_alias_bounds)]
pub type OnSelectHandler<T, C>
where
    C: Column,
    T: TableData<C>,
= Rc<dyn Fn(&mut App, &T::Identifier) + 'static>;

/// 预取带宽：可视行中心移动超过这条宽的一半时，表格在异步 runtime 上批量预取
/// center ± `ROW_PREFETCH_PAD` 的完整行进 `TableData` 行缓存，于是新建的行命中缓存，
/// 而不是每行一次 UI 线程 `block_on` DB 访问。
const ROW_PREFETCH_PAD: usize = 256;

/// 可视中心自上次预取移动了半个预取带宽时排定一次后台行预取。`state` 记录
/// (行世代, 中心)，所以静止的表格每帧只花一次 `Cell` 读取；一旦排定，就在异步 runtime 上
/// 把 `center ± ROW_PREFETCH_PAD` 的完整行取进 `TableData` 行缓存（每次重载都会清空），
/// 于是超出保留带的行不再逐行 `get_row` 卡 UI 线程 `block_on`，而是命中缓存。
fn schedule_row_prefetch<T, C>(
    state: &Rc<Cell<(u64, usize)>>,
    generation: u64,
    center: usize,
    items: &[T::Identifier],
    cx: &mut App,
) where
    T: TableData<C>,
    C: Column,
{
    let (scheduled_generation, scheduled_center) = state.get();
    if scheduled_generation == generation
        && scheduled_center.abs_diff(center) <= ROW_PREFETCH_PAD / 2
    {
        return;
    }
    state.set((generation, center));

    let start = center.saturating_sub(ROW_PREFETCH_PAD);
    let end = (center + ROW_PREFETCH_PAD + 1).min(items.len());
    if start >= end {
        return;
    }

    let pool = cx.global::<Pool>().0.clone();
    if let Some(prefetch) = T::prefetch_rows(pool, &items[start..end]) {
        // 丢弃 JoinHandle 即让任务脱离
        #[allow(clippy::let_underscore_future)]
        let _ = meliora_core::RUNTIME.spawn(prefetch);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableViewMode {
    List,
    Grid,
}

#[derive(Clone)]
pub struct Table<T, C>
where
    T: TableData<C> + 'static,
    C: Column + 'static,
{
    context_menu_context: T::ContextMenuContext,
    default_columns: IndexMap<C, f32, FxBuildHasher>,
    columns: Entity<Arc<IndexMap<C, f32, FxBuildHasher>>>,
    /// 上次构建行视图时的列集（键序列）快照：columns notify 时与之比较，
    /// 区分仅宽度变化（跳过 clear_row_views）与结构变化（hide/show/reorder）
    last_column_set: Arc<IndexMap<C, f32, FxBuildHasher>>,
    /// 列宽拖拽结束（MouseUp / 双击复位）后由句柄回调的持久化入口：
    /// 拖拽期间宽度 notify 以指针上报率到达，不能每次都写设置
    persist_on_resize_end: Rc<dyn Fn(&mut App)>,
    // 隐藏列也要保住其宽度，即使不显示
    hidden_column_widths: Entity<FxHashMap<C, f32>>,
    views: Entity<RowMap<T, C>>,
    render_counter: Entity<usize>,

    grid_views: Entity<FxHashMap<usize, Entity<grid_item::GridItem<T, C>>>>,
    grid_render_counter: Entity<usize>,
    view_mode: Entity<TableViewMode>,
    grid_scroll_handle: UniformListScrollHandle,

    items: Option<Arc<Vec<T::Identifier>>>,
    // The full sorted IDs and normalized text index are retained only while
    // this table is mounted, never rebuilt on every keystroke.
    unfiltered_items: Option<Arc<Vec<T::Identifier>>>,
    route_index: Option<Arc<crate::route_filter::RouteFilterIndex>>,
    route_query: String,
    applied_route_query:String,
    route_load_pending:bool,
    filter_scrolls: std::collections::HashMap<String,f32>,
    pending_filter_scroll: Option<f32>,
    /// 每次重载自增，这样在新的一批之后才完成的慢加载不会覆盖更新的行。
    rows_generation: u64,
    /// 上一次排定的行预取：(行世代, 可视中心)。见 `schedule_row_prefetch`。
    prefetch_state: Rc<Cell<(u64, usize)>>,
    sort_method: Entity<Option<TableSort<C>>>,
    on_select: Option<OnSelectHandler<T, C>>,
    list_vertical_scroll_handle: UniformListScrollHandle,
    list_horizontal_scroll_handle: ScrollHandle,
    /// 预先算好一次，而不是每帧用 `format!` 生成元素 id。
    horizontal_scroll_id: SharedString,
    focus_handle: FocusHandle,
    selection: Entity<TrackSelectionState<T::Identifier>>,
    list_focused: Entity<bool>,
    /// Wrapped in Rc<RefCell<...>> so Table keeps `#[derive(Clone)]`.
    focus_subscriptions: Rc<RefCell<Vec<Subscription>>>,
    song_layout_compact: bool,
    pending_compact: Rc<Cell<bool>>,
}

pub enum TableEvent {
    NewRows,
}

impl<T, C> EventEmitter<TableEvent> for Table<T, C>
where
    T: TableData<C>,
    C: Column + 'static,
{
}

impl<T, C> Table<T, C>
where
    T: TableData<C> + 'static,
    C: Column + 'static,
{
    /// 在后台任务上重载行标识符，因此打开视图、改排序或扫描完成都不会在 UI 线程上跑这个
    /// （全库）查询。新行落地前表格继续显示旧行，落地后重建行视图。代际守卫会丢弃已被更新的
    /// 重载取代的结果，并记录加载耗时让成本保持可测。
    fn route_scope_active(scope:crate::navigation::ViewSwitchMessage,cx:&App)->bool{
        cx.global::<Models>().switcher_model.read(cx).current()==scope
            && !(scope==crate::navigation::ViewSwitchMessage::Albums
            && cx.global::<SettingsGlobal>().model.read(cx).interface.album_layout==meliora_settings::interface::AlbumLayout::Mosaic)
    }
    fn sync_route_query(&mut self,scope:crate::navigation::ViewSwitchMessage,cx:&mut Context<Self>){
        if !Self::route_scope_active(scope,cx){
            // The mosaic owner already has its own title index; avoid a
            // second filter query and release text for inactive table views.
            self.route_index=None;
            return;
        }
        let query=cx.global::<Models>().switcher_model.read(cx).route_filter(scope).to_owned();
        if query==self.route_query && !query.is_empty() && self.route_index.is_none() && !self.route_load_pending{
            self.reload_rows(cx);
        }else{
            self.update_route_query(query,cx);
        }
    }

    fn publish_filter_suggestions(&self,query:&str,rows:Vec<String>,cx:&mut Context<Self>) {
        let Some(scope)=T::route_filter_scope() else{return;};
        if !Self::route_scope_active(scope,cx){return;}
        let nav=cx.global::<Models>().switcher_model.clone();
        nav.update(cx,|nav,cx|{
            if nav.set_route_suggestions(scope,query,rows){cx.notify();}
        });
    }

    fn publish_rows(&mut self,items:Arc<Vec<T::Identifier>>,suggestions:Vec<String>,cx:&mut Context<Self>){
        if T::song_row_layout(false).is_some() {
            self.selection.update(cx, |sel, cx| {
                if sel.retain_visible(&items) {
                    cx.notify();
                }
            });
        }
        self.items=Some(items);
        self.route_load_pending=false;
        self.applied_route_query=self.route_query.clone();
        self.clear_row_views(cx);
        if let Some(offset)=self.pending_filter_scroll.take(){
            let point=gpui::point(px(0.),px(-offset.max(0.)));
            self.list_vertical_scroll_handle.0.borrow().base_handle.set_offset(point);
            self.grid_scroll_handle.0.borrow().base_handle.set_offset(point);
        }
        let query=self.route_query.clone();
        self.publish_filter_suggestions(&query,suggestions,cx);
        cx.notify();
    }

    fn reload_rows(&mut self, cx: &mut Context<Self>) {
        let pool = cx.global::<Pool>().0.clone();
        let sort = *self.sort_method.read(cx);
        self.rows_generation = self.rows_generation.wrapping_add(1);
        self.route_load_pending=true;
        let generation = self.rows_generation;
        // A scan/sort invalidates both ordered IDs and cached metadata. Do
        // not let typing cancel a scan then reuse the stale index.
        self.unfiltered_items=None;
        self.route_index=None;
        let query=self.route_query.clone();
        T::clear_row_cache();

        cx.spawn(async move |this, cx| {
            let started=std::time::Instant::now();
            let rows=meliora_core::RUNTIME.spawn(async move {
                let all=Arc::new(T::get_rows(pool.clone(),sort).await?);
                if query.is_empty(){return Ok::<_,anyhow::Error>((all.clone(),all,None,Vec::new()));}
                let Some(load)=T::load_route_filter_index(pool) else{return Ok((all.clone(),all,None,Vec::new()));};
                let index=Arc::new(load.await?);
                let (filtered,suggestions)=tokio::task::spawn_blocking({let index=index.clone();let all=all.clone();move||index.select(&all,T::route_filter_id,&query)}).await?;
                Ok((all,Arc::new(filtered),Some(index),suggestions))
            }).await;
            let elapsed_ms=started.elapsed().as_secs_f64()*1000.0;
            let _=this.update(cx,|this,cx|{
                if this.rows_generation!=generation{return;}
                this.route_load_pending=false;
                match rows{
                    Ok(Ok((all,filtered,index,suggestions)))=>{
                        tracing::info!(table=%T::get_table_name(),rows=filtered.len(),elapsed_ms,"table rows loaded");
                        this.unfiltered_items=Some(all);
                        this.route_index=index.filter(|_|T::route_filter_scope().is_some_and(|scope|Self::route_scope_active(scope,cx)));
                        this.publish_rows(filtered,suggestions,cx);
                    }
                    Ok(Err(err))=>{tracing::warn!(table=%T::get_table_name(),error=%err,"table rows query failed");cx.notify();}
                    Err(err)=>{tracing::warn!(table=%T::get_table_name(),error=%err,"table rows task failed");cx.notify();}
                }
            });
        }).detach();
    }

    fn update_route_query(&mut self,query:String,cx:&mut Context<Self>){
        if self.route_query==query{return;}
        let remember=cx.global::<SettingsGlobal>().model.read(cx).interface.remember_scroll_position;
        if remember {
            if self.filter_scrolls.len()>=64{self.filter_scrolls.clear();}
            self.filter_scrolls.insert(self.route_query.clone(),self.get_scroll_offset(cx));
        }else{self.filter_scrolls.clear();}
        self.pending_filter_scroll=Some(if remember{self.filter_scrolls.get(&query).copied().unwrap_or(0.)}else{0.});
        self.route_query=query.clone();
        self.rows_generation=self.rows_generation.wrapping_add(1);
        let generation=self.rows_generation;
        let Some(all)=self.unfiltered_items.clone() else{self.reload_rows(cx);return;};
        if query.is_empty(){
            self.publish_rows(all,Vec::new(),cx);
            return;
        }
        let Some(index)=self.route_index.clone() else{
            self.reload_rows(cx);
            return;
        };
        self.route_load_pending=true;
        cx.spawn(async move|this,cx|{
            let result=meliora_core::RUNTIME.spawn_blocking(move||index.select(&all,T::route_filter_id,&query)).await;
            let _=this.update(cx,|this,cx|{
                if this.rows_generation!=generation{return;}
                this.route_load_pending=false;
                if let Ok((items,suggestions))=result{this.publish_rows(Arc::new(items),suggestions,cx);}
            });
        }).detach();
    }

    pub fn new(
        cx: &mut App,
        on_select: Option<OnSelectHandler<T, C>>,
        context_menu_context: T::ContextMenuContext,
        initial_scroll_offset: Option<f32>,
        initial_settings: Option<&TableSettings>,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let (initial_columns, initial_hidden) =
                Self::build_columns_from_settings(initial_settings);

            let default_columns = T::default_columns();
            let initial_columns = Arc::new(initial_columns);
            let columns = cx.new(|_| initial_columns.clone());
            let hidden_column_widths = cx.new(|_| initial_hidden);
            let views = cx.new(|_| FxHashMap::default());
            let render_counter = cx.new(|_| 0);

            let grid_views = cx.new(|_| FxHashMap::default());
            let grid_render_counter = cx.new(|_| 0);
            let initial_view_mode = match initial_settings.map(|s| s.view_mode) {
                Some(TableViewModeSetting::Grid) => TableViewMode::Grid,
                _ => TableViewMode::List,
            };
            let view_mode = cx.new(|_| initial_view_mode);
            let grid_scroll_handle = UniformListScrollHandle::new();

            // 排序恢复：用户上次点选的排序随设置持久化，缺列/坏键静默回退
            let sort_method = cx.new(|_| initial_settings.and_then(Self::sort_from_settings));
            let list_vertical_scroll_handle = UniformListScrollHandle::new();
            let list_horizontal_scroll_handle = ScrollHandle::new();
            let prefetch_state = Rc::new(Cell::new((0_u64, 0_usize)));
            let horizontal_scroll_id =
                SharedString::from(format!("{}-horizontal-scroll", T::get_table_name()));

            let restore_scroll_offset = |handle: &UniformListScrollHandle, offset: f32| {
                handle.0.borrow().base_handle.set_offset(gpui::Point {
                    x: px(0.0),
                    y: px(-offset),
                });
            };
            if let Some(offset) = initial_scroll_offset {
                restore_scroll_offset(&list_vertical_scroll_handle, offset);
                restore_scroll_offset(&grid_scroll_handle, offset);
            }

            cx.observe(&sort_method, |this: &mut Table<T, C>, _, cx| {
                this.reload_rows(cx);
            })
            .detach();

            // 列宽拖拽结束点回调 Table 持久化，见 columns 观察者；弱引用避免
            // Table 结构体自持有 Entity<Self> 形成释放循环
            let table_entity = cx.entity().downgrade();
            let persist_on_resize_end: Rc<dyn Fn(&mut App)> = Rc::new(move |cx| {
                let _ = table_entity.update(cx, |table, cx| table.persist_settings(cx));
            });

            cx.observe(&columns, |this: &mut Table<T, C>, columns, cx| {
                // 列宽拖拽以指针上报率 notify：仅宽度变化时跳过整体重建，
                // 行实体靠自身观察者更新快照与宽度，宽度持久化挂在拖拽结束点；
                // 仅结构变化（hide/show/reorder）才清行视图并即时持久化
                let current = columns.read(cx).clone();
                let structural = current.len() != this.last_column_set.len()
                    || current
                        .keys()
                        .zip(this.last_column_set.keys())
                        .any(|(a, b)| a != b);

                if structural {
                    this.last_column_set = current;
                    this.clear_row_views(cx);
                    this.persist_settings(cx);
                }

                cx.notify();
            })
            .detach();

            cx.observe(&view_mode, |this: &mut Table<T, C>, _, cx| {
                this.persist_settings(cx);

                cx.notify();
            })
            .detach();

            cx.subscribe(&cx.entity(), |this, _, event, cx| match event {
                TableEvent::NewRows => this.reload_rows(cx),
            })
            .detach();

            let route_query=if let Some(scope)=T::route_filter_scope(){
                let nav=cx.global::<Models>().switcher_model.clone();
                let initial=if Self::route_scope_active(scope,cx){nav.read(cx).route_filter(scope).to_owned()}else{String::new()};
                cx.observe(&nav,move|this:&mut Self,_,cx|this.sync_route_query(scope,cx)).detach();
                if scope==crate::navigation::ViewSwitchMessage::Albums{
                    let settings=cx.global::<SettingsGlobal>().model.clone();
                    cx.observe(&settings,move|this:&mut Self,_,cx|this.sync_route_query(scope,cx)).detach();
                }
                initial
            }else{String::new()};
            let mut this = Self {
                context_menu_context,
                default_columns,
                columns,
                last_column_set: initial_columns,
                persist_on_resize_end,
                hidden_column_widths,
                views,
                render_counter,
                grid_views,
                grid_render_counter,
                view_mode,
                grid_scroll_handle,
                items: None,
                unfiltered_items:None,route_index:None,route_query,applied_route_query:String::new(),route_load_pending:false,filter_scrolls:Default::default(),pending_filter_scroll:initial_scroll_offset,
                rows_generation: 0,
                prefetch_state,
                sort_method,
                on_select,
                list_vertical_scroll_handle,
                list_horizontal_scroll_handle,
                horizontal_scroll_id,
                focus_handle: cx.focus_handle(),
                selection: cx.new(|_| TrackSelectionState::new()),
                list_focused: cx.new(|_| false),
                focus_subscriptions: Rc::new(RefCell::new(Vec::new())),
                song_layout_compact: false,
                pending_compact: Rc::new(Cell::new(false)),
            };

            this.reload_rows(cx);
            this
        })
    }

    pub fn row_count(&self) -> Option<usize> {
        self.items.as_ref().map(|items| items.len())
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) -> bool {
        self.selection.update(cx, |sel, cx| {
            let cleared = sel.clear();
            if cleared {
                cx.notify();
            }
            cleared
        })
    }

    fn set_song_layout_compact(&mut self, compact: bool, cx: &mut Context<Self>) {
        if self.song_layout_compact == compact {
            return;
        }
        self.song_layout_compact = compact;
        self.pending_compact.set(compact);
        self.list_horizontal_scroll_handle.set_offset(gpui::Point {
            x: px(0.0),
            y: px(0.0),
        });
        self.clear_row_views(cx);
        cx.notify();
    }

    fn handle_song_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(layout) = T::song_row_layout(self.song_layout_compact) else {
            return;
        };
        let Some(items) = self.items.as_ref().cloned() else {
            return;
        };

        let mods = ev.keystroke.modifiers;
        let ctrl = is_primary_modifier(mods.control, mods.platform);
        let shift = mods.shift;
        let alt = mods.alt;

        if ctrl && !shift && !alt && ev.keystroke.key.eq_ignore_ascii_case("a") {
            self.selection.update(cx, |sel, cx| {
                if sel.select_all(&items) {
                    cx.notify();
                }
            });
            window.prevent_default();
            cx.stop_propagation();
            return;
        }

        if ev.keystroke.key == "escape" && !mods.modified() {
            if self.clear_selection(cx) {
                window.prevent_default();
                cx.stop_propagation();
            }
            return;
        }

        let current = self.selection.read(cx).focus_index(&items);
        let viewport_h: f32 = self
            .list_vertical_scroll_handle
            .0
            .borrow()
            .base_handle
            .bounds()
            .size
            .height
            .into();

        let Some(action) = T::resolve_song_nav_action(
            &ev.keystroke.key,
            ctrl || alt,
            current,
            items.len(),
            viewport_h,
            layout.row_height,
        ) else {
            return;
        };

        match action {
            SongNavAction::MoveTo(next_idx) => {
                if items.get(next_idx).is_some() {
                    self.selection.update(cx, |sel, cx| {
                        if sel.navigate(next_idx, shift, &items) {
                            cx.notify();
                        }
                    });
                    self.list_vertical_scroll_handle
                        .scroll_to_item(next_idx, ScrollStrategy::Nearest);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }
            SongNavAction::ActivateSelected => {
                if shift {
                    return;
                }
                let Some(idx) = current else {
                    return;
                };
                if let Some(target_id) = items.get(idx)
                    && let Some(on_select) = self.on_select.as_ref().cloned()
                {
                    let is_available = T::get_row(cx, target_id.clone())
                        .ok()
                        .flatten()
                        .is_some_and(|row| row.is_available(cx));
                    if is_available {
                        // Defer out of `Table`'s update lease: `on_select` reads `Table` items.
                        let target_id = target_id.clone();
                        cx.defer(move |cx| on_select(cx, &target_id));
                    }
                }
                window.prevent_default();
                cx.stop_propagation();
            }
        }
    }

    pub fn get_scroll_offset(&self, cx: &App) -> f32 {
        if let Some(pending)=self.pending_filter_scroll {return pending;}
        let offset = match *self.view_mode.read(cx) {
            TableViewMode::List => self
                .list_vertical_scroll_handle
                .0
                .borrow()
                .base_handle
                .offset(),
            TableViewMode::Grid => self.grid_scroll_handle.0.borrow().base_handle.offset(),
        };
        (-offset.y).into()
    }

    pub fn get_view_mode(&self, cx: &App) -> TableViewMode {
        *self.view_mode.read(cx)
    }

    pub fn set_view_mode(&mut self, view_mode: TableViewMode, cx: &mut App) {
        self.view_mode.update(cx, |mode, cx| {
            *mode = view_mode;
            cx.notify();
        });
    }

    pub fn get_items(&self) -> Option<Arc<Vec<T::Identifier>>> {
        self.items.clone()
    }

    /// 丢弃全部缓存行视图（列表+网格）。仅在行重载与列集结构变化
    /// （hide/show/reorder）时调用；仅宽度变化不清行，行实体靠自身
    /// 观察者更新快照与宽度。
    fn clear_row_views(&mut self, cx: &mut Context<Self>) {
        self.views = cx.new(|_| FxHashMap::default());
        self.render_counter = cx.new(|_| 0);
        self.grid_views = cx.new(|_| FxHashMap::default());
        self.grid_render_counter = cx.new(|_| 0);
    }

    /// 把当前列集/列宽/排序与视图模式写进共享的表格设置模型，以稳定表键
    /// （`get_table_key`）为键——显示名随界面语言漂移，不能做持久化键。
    fn persist_settings(&self, cx: &mut Context<Self>) {
        let settings = self.get_settings(cx);
        let table_settings_model = cx.global::<Models>().table_settings.clone();
        table_settings_model.update(cx, |map, _| {
            map.insert(T::get_table_key().to_string(), settings);
        });
    }

    /// 可见列映射的写时复制更新：克隆共享映射，让 `apply` 改这份副本，然后发布并 notify。
    fn update_columns(
        &self,
        cx: &mut App,
        apply: impl FnOnce(&mut IndexMap<C, f32, FxBuildHasher>),
    ) {
        self.columns.update(cx, |cols, cx| {
            let mut new_cols = (**cols).clone();
            apply(&mut new_cols);
            *cols = Arc::new(new_cols);
            cx.notify();
        });
    }

    pub fn toggle_column(&mut self, column: C, cx: &mut App) {
        if self.columns.read(cx).contains_key(&column) {
            self.hide_column(column, cx);
        } else {
            self.show_column(column, cx);
        }
    }

    pub fn hide_column(&mut self, column: C, cx: &mut App) {
        if !column.is_hideable() {
            return;
        }

        let width = self.columns.read(cx).get(&column).copied();
        if let Some(w) = width {
            self.hidden_column_widths.update(cx, |map, _| {
                map.insert(column, w);
            });
        }

        self.update_columns(cx, |cols| {
            cols.shift_remove(&column);
        });
    }

    pub fn show_column(&mut self, column: C, cx: &mut App) {
        // 有上次的列宽就用它
        let default_columns = T::default_columns();
        let width = self
            .hidden_column_widths
            .read(cx)
            .get(&column)
            .copied()
            .or_else(|| default_columns.get(&column).copied())
            .unwrap_or(DEFAULT_COLUMN_WIDTH);

        // 按默认列位置插入
        let default_order: Vec<C> = default_columns.keys().copied().collect();
        let target_idx = default_order.iter().position(|c| *c == column).unwrap_or(0);

        self.update_columns(cx, |cols| {
            let mut insert_idx = 0;
            for (idx, key) in cols.keys().enumerate() {
                if let Some(pos) = default_order.iter().position(|c| c == key)
                    && pos < target_idx
                {
                    insert_idx = idx + 1;
                }
            }

            cols.shift_insert(insert_idx, column, width);
        });

        self.hidden_column_widths.update(cx, |map, _| {
            map.remove(&column);
        });
    }

    fn initial_columns_from_defaults(
        default_columns: IndexMap<C, f32, FxBuildHasher>,
    ) -> (IndexMap<C, f32, FxBuildHasher>, FxHashMap<C, f32>) {
        let Some(visible) = T::default_visible_columns() else {
            return (default_columns, FxHashMap::default());
        };

        let mut visible_columns = IndexMap::with_hasher(FxBuildHasher);
        let mut hidden_widths = FxHashMap::default();
        for &col in visible {
            if let Some(&width) = default_columns.get(&col) {
                visible_columns.insert(col, width);
            }
        }
        for (col, default_width) in default_columns {
            if visible_columns.contains_key(&col) {
                continue;
            }
            if col.is_hideable() {
                hidden_widths.insert(col, default_width);
            } else {
                visible_columns.insert(col, default_width);
            }
        }
        (visible_columns, hidden_widths)
    }

    fn build_columns_from_settings(
        settings: Option<&TableSettings>,
    ) -> (IndexMap<C, f32, FxBuildHasher>, FxHashMap<C, f32>) {
        let default_columns = T::default_columns();

        let Some(settings) = settings else {
            return Self::initial_columns_from_defaults(default_columns);
        };

        let legacy_order: Vec<String>;

        // 读取列顺序，或从 hidden_columns 推导（旧格式）
        let column_order: &[String] = if !settings.column_order.is_empty() {
            &settings.column_order
        } else if !settings.hidden_columns.is_empty() {
            legacy_order = default_columns
                .keys()
                .filter(|c| {
                    !settings
                        .hidden_columns
                        .contains(&c.get_column_name().to_string())
                })
                .map(|c| c.get_column_name().to_string())
                .collect();
            &legacy_order
        } else {
            return Self::initial_columns_from_defaults(default_columns);
        };

        let mut visible_columns = IndexMap::with_hasher(FxBuildHasher);
        let mut hidden_widths = FxHashMap::default();

        for name in column_order {
            if let Some((&col, &default_width)) = default_columns
                .iter()
                .find(|(c, _)| c.ident() == name.as_str())
            {
                let width = settings
                    .column_widths
                    .get(name.as_str())
                    .copied()
                    .unwrap_or(default_width);
                visible_columns.insert(col, width);
            }
        }

        for (&col, &default_width) in &default_columns {
            if visible_columns.contains_key(&col) {
                continue;
            }
            let width = settings
                .column_widths
                .get(col.ident())
                .copied()
                .unwrap_or(default_width);
            if col.is_hideable() {
                hidden_widths.insert(col, width);
            } else {
                // 不可隐藏的列始终显示；追加在已排序列之后。
                visible_columns.insert(col, width);
            }
        }

        (visible_columns, hidden_widths)
    }

    /// 从设置恢复用户上次点选的排序。列键是稳定 ident（`Column::ident`），
    /// 解析不了（列被移除、键损坏）就返回 None 走默认行为。
    fn sort_from_settings(settings: &TableSettings) -> Option<TableSort<C>> {
        let sort = settings.sort.as_ref()?;
        Some(TableSort {
            column: C::from_ident(&sort.column)?,
            ascending: sort.ascending,
        })
    }

    pub fn get_settings(&self, cx: &App) -> TableSettings {
        let columns = self.columns.read(cx);
        let hidden = self.hidden_column_widths.read(cx);
        let sort_method = self.sort_method.read(cx);

        // 列宽/列序/排序一律以稳定列键（ident）落盘，绝不落本地化显示名
        let mut column_widths = std::collections::HashMap::new();

        for (col, width) in columns.iter() {
            column_widths.insert(col.ident().to_string(), *width);
        }

        for (col, width) in hidden.iter() {
            column_widths.insert(col.ident().to_string(), *width);
        }

        let column_order = columns
            .iter()
            .map(|(col, _)| col.ident().to_string())
            .collect();

        TableSettings {
            sort: sort_method.as_ref().map(|method| TableSortSetting {
                column: method.column.ident().to_string(),
                ascending: method.ascending,
            }),
            column_widths,
            column_order,
            view_mode: match *self.view_mode.read(cx) {
                TableViewMode::List => TableViewModeSetting::List,
                TableViewMode::Grid => TableViewModeSetting::Grid,
            },
            ..Default::default()
        }
    }

    fn reorder_column(&mut self, from: usize, to: usize, cx: &mut App) {
        self.columns.update(cx, |cols, cx| {
            let mut new_cols = (**cols).clone();
            if from == to || from >= new_cols.len() || to >= new_cols.len() {
                return;
            }
            if let Some((key, val)) = new_cols.shift_remove_index(from) {
                new_cols.shift_insert(to, key, val);
            }
            *cols = Arc::new(new_cols);
            cx.notify();
        });
    }

    pub fn get_table_name() -> SharedString {
        T::get_table_name()
    }

    /// 表格设置的稳定持久化键；设置映射的读写两端都必须用它。
    pub fn get_table_key() -> &'static str {
        T::get_table_key()
    }
}

impl<T, C> Render for Table<T, C>
where
    T: TableData<C> + 'static,
    C: Column + 'static,
{
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let song_layout = T::song_row_layout(self.song_layout_compact);
        let is_song_layout = song_layout.is_some();
        // Keep the virtual rows drawable beneath the floating island, while the
        // final song can scroll completely above it (80px island + 18px clearance).
        let island_clearance = if is_song_layout && matches!(
            cx.global::<Models>().switcher_model.read(cx).current(),
            crate::navigation::ViewSwitchMessage::Tracks
        ) { px(crate::navigation::FLOATING_ISLAND_SCROLL_CLEARANCE) } else { Pixels::ZERO };

        let header_height = song_layout.map_or(TABLE_HEADER_HEIGHT, |l| l.header_height);
        let row_height = song_layout.map_or(ROW_HEIGHT, |l| l.row_height);

        if is_song_layout && self.focus_subscriptions.borrow().is_empty() {
            let focused_entity = self.list_focused.clone();
            let on_focus = cx.on_focus(&self.focus_handle, window, move |_, _, cx| {
                focused_entity.update(cx, |v, cx| {
                    if !*v {
                        *v = true;
                        cx.notify();
                    }
                });
            });
            let focused_entity = self.list_focused.clone();
            let on_blur = cx.on_blur(&self.focus_handle, window, move |_, _, cx| {
                focused_entity.update(cx, |v, cx| {
                    if *v {
                        *v = false;
                        cx.notify();
                    }
                });
            });
            let mut subs = self.focus_subscriptions.borrow_mut();
            subs.push(on_focus);
            subs.push(on_blur);
        }

        let sort_method = *self.sort_method.read(cx);
        let items = self.items.clone();
        let filter_empty_label=if !self.applied_route_query.is_empty() && self.applied_route_query==self.route_query {
            let cn=cx.global::<SettingsGlobal>().model.read(cx).interface.language.starts_with("zh");
            Some(SharedString::from(if cn{format!("没有找到“{}”",self.applied_route_query)}else{format!("No results for “{}”",self.applied_route_query)}))
        }else{None};
        let view_mode = *self.view_mode.read(cx);
        let rows_generation = self.rows_generation;
        let columns_read = self.columns.read(cx).clone();
        let table = cx.entity();
        let table_weak = table.downgrade();
        let theme = crate::canvas_background::theme(cx);
        let border_color = theme.border_color;
        let text_secondary = theme.text_secondary;
        let text_disabled = theme.text_disabled;
        let drop_background_color = theme.background_tertiary;

        let width_probe = if is_song_layout && view_mode == TableViewMode::List {
            let pending_compact = self.pending_compact.clone();
            Some(
                div().w_full().h(px(0.0)).flex_shrink_0().child(
                    canvas(
                        |bounds, _, _| {
                            let width: f32 = bounds.size.width.into();
                            width
                        },
                        move |_bounds, width, _, cx| {
                            if width <= 0.0 {
                                return;
                            }
                            let next_compact = T::is_song_layout_compact(width);
                            if pending_compact.get() != next_compact {
                                pending_compact.set(next_compact);
                                let table_weak = table_weak.clone();
                                cx.defer(move |cx| {
                                    let _ = table_weak.update(cx, |this, cx| {
                                        this.set_song_layout_compact(next_compact, cx);
                                    });
                                });
                            }
                        },
                    )
                    .w_full()
                    .h(px(0.0)),
                ),
            )
        } else {
            None
        };

        let column_count = columns_read.len();
        let default_columns = &self.default_columns;

        let mut header = div()
            .w_full()
            .flex()
            .id("table-header-inner")
            .group(SharedString::from(TABLE_HEADER_GROUP));

        if let Some(layout) = song_layout {
            header = header
                .pl(px(1.0))
                .pr(px(1.0))
                .child(
                    div()
                        .w(px(layout.number_width))
                        .h(px(header_height))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .text_color(text_secondary)
                        .border_b_1()
                        .border_color(border_color)
                        .child("#"),
                )
                .child(
                    div()
                        .w(px(layout.cover_gap_left
                            + layout.cover_size
                            + layout.title_gap_left))
                        .h(px(header_height))
                        .flex_shrink_0()
                        .border_b_1()
                        .border_color(border_color),
                );

            let visible_indices: Vec<usize> = columns_read
                .iter()
                .enumerate()
                .filter_map(|(i, (col, _))| {
                    if layout.compact && T::is_song_album_column(*col) {
                        None
                    } else {
                        Some(i)
                    }
                })
                .collect();
            let last_visible_idx = visible_indices.last().copied();

            for i in visible_indices {
                let Some((column_id_ref, base_width_ref)) = columns_read.get_index(i) else {
                    continue;
                };
                let column_id = *column_id_ref;
                let base_width = *base_width_ref;
                let is_last = Some(i) == last_visible_idx;
                let default_width = default_columns
                    .get(&column_id)
                    .copied()
                    .unwrap_or(base_width);
                let header_label = T::column_header_label(column_id, layout.compact)
                    .unwrap_or_else(|| column_id.get_column_name());
                let is_primary = T::is_song_primary_column(column_id);
                let is_album = T::is_song_album_column(column_id);
                let is_duration = T::is_song_duration_column(column_id);

                let mut col_div = div()
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .h(px(header_height))
                    .text_xs()
                    .text_color(text_secondary)
                    .border_b_1()
                    .border_color(border_color);

                if is_primary {
                    col_div = col_div
                        .flex_grow(base_width.max(1.0))
                        .flex_basis(px(0.0))
                        .min_w(px(36.0))
                        .pr(px(8.0));
                } else if is_album {
                    col_div = col_div
                        .flex_grow(base_width.max(1.0))
                        .flex_basis(px(0.0))
                        .min_w(px(layout.album_min_width))
                        .px(px(8.0));
                } else if is_duration {
                    let duration_width = T::song_duration_column_width(base_width, &layout);
                    col_div = col_div
                        .w(px(duration_width))
                        .min_w(px(duration_width))
                        .flex_shrink_0()
                        .pl(px(layout.time_pad_left))
                        .pr(px(layout.right_pad))
                        .justify_end();
                } else {
                    col_div = col_div
                        .flex_grow(base_width.max(1.0))
                        .flex_basis(px(0.0))
                        .min_w(px(MIN_COLUMN_WIDTH))
                        .px(px(8.0));
                }

                header = header.child(
                    col_div
                        .cursor_pointer()
                        .child(
                            div()
                                .flex_shrink(1.0)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(header_label),
                        )
                        .when_some(sort_method.as_ref(), |this, method| {
                            this.when(method.column == column_id, |this| {
                                this.child(
                                    icon(if method.ascending {
                                        CHEVRON_UP
                                    } else {
                                        CHEVRON_DOWN
                                    })
                                    .size(ICON_SM)
                                    .ml(px(4.0))
                                    .flex_shrink_0(),
                                )
                            })
                        })
                        .id(i)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sort_method.update(cx, move |this, cx| {
                                if let Some(method) = this.as_mut() {
                                    if method.column == column_id {
                                        method.ascending = !method.ascending;
                                    } else {
                                        *this = Some(TableSort {
                                            column: column_id,
                                            ascending: true,
                                        });
                                    }
                                } else {
                                    *this = Some(TableSort {
                                        column: column_id,
                                        ascending: true,
                                    });
                                }

                                cx.notify();
                            });
                            this.persist_settings(cx);
                        }))
                        .on_drag(ColumnReorderDrag { source_index: i }, move |_, _, _, cx| {
                            DragPreview::new(cx, column_id.get_column_name())
                        })
                        .drag_over::<ColumnReorderDrag>(move |style, _, _, _| {
                            style.bg(drop_background_color)
                        })
                        .on_drop(cx.listener(move |this, drag: &ColumnReorderDrag, _, cx| {
                            this.reorder_column(drag.source_index, i, cx);
                        })),
                );

                if is_primary {
                    header = header.child(
                        div()
                            .w(px(layout.action_width))
                            .h(px(header_height))
                            .flex_shrink_0()
                            .border_b_1()
                            .border_color(border_color),
                    );
                }

                if column_id.is_resizable() && !is_last {
                    header = header.child(column_resize_handle(
                        i,
                        self.columns.clone(),
                        default_width,
                        self.persist_on_resize_end.clone(),
                    ));
                }
            }
        } else {
            if T::has_images() {
                header = header.child(
                    div()
                        .w(px(TABLE_IMAGE_COLUMN_WIDTH))
                        .h(px(TABLE_HEADER_HEIGHT))
                        .pl(px(18.0))
                        .pr(px(10.0))
                        .py(px(2.0))
                        .text_sm()
                        .flex_shrink_0()
                        .text_ellipsis()
                        .border_b_1()
                        .border_color(border_color),
                );
            }

            for (i, column) in columns_read.iter().enumerate() {
                let is_last = i == column_count - 1;
                let base_width = *column.1;
                let column_id = *column.0;
                let default_width = default_columns
                    .get(&column_id)
                    .copied()
                    .unwrap_or(base_width);

                header = header.child(
                    div()
                        .overflow_hidden()
                        .flex()
                        // 流动列：保存的宽度是 grow 权重，所以表格在任意宽度下都恰好铺满面板
                        // （窄时压缩、宽时伸展）
                        .flex_grow(base_width.max(1.0))
                        .flex_basis(px(0.0))
                        .min_w(px(MIN_COLUMN_WIDTH))
                        .h(px(TABLE_HEADER_HEIGHT))
                        .px(px(12.0))
                        .py(px(6.0))
                        .when(!T::has_images() && i == 0, |div| div.pl(px(18.0)))
                        .text_sm()
                        .border_b_1()
                        .border_color(border_color)
                        .font_weight(FontWeight::BOLD)
                        .child(
                            div()
                                .flex_shrink(1.0)
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(column_id.get_column_name()),
                        )
                        .when_some(sort_method.as_ref(), |this, method| {
                            this.when(method.column == column_id, |this| {
                                this.child(
                                    icon(if method.ascending {
                                        CHEVRON_UP
                                    } else {
                                        CHEVRON_DOWN
                                    })
                                    .size(ICON_SM)
                                    .ml(px(4.0))
                                    .flex_shrink_0()
                                    .my_auto(),
                                )
                            })
                        })
                        .id(i)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sort_method.update(cx, move |this, cx| {
                                if let Some(method) = this.as_mut() {
                                    if method.column == column_id {
                                        method.ascending = !method.ascending;
                                    } else {
                                        *this = Some(TableSort {
                                            column: column_id,
                                            ascending: true,
                                        });
                                    }
                                } else {
                                    *this = Some(TableSort {
                                        column: column_id,
                                        ascending: true,
                                    });
                                }

                                cx.notify();
                            });
                            // 排序变化即时持久化，重启后恢复用户上次的选择
                            this.persist_settings(cx);
                        }))
                        .on_drag(ColumnReorderDrag { source_index: i }, move |_, _, _, cx| {
                            DragPreview::new(cx, column_id.get_column_name())
                        })
                        .drag_over::<ColumnReorderDrag>(move |style, _, _, _| {
                            style.bg(drop_background_color)
                        })
                        .on_drop(cx.listener(move |this, drag: &ColumnReorderDrag, _, cx| {
                            this.reorder_column(drag.source_index, i, cx);
                        })),
                );

                if column_id.is_resizable() && !is_last {
                    header = header.child(column_resize_handle(
                        i,
                        self.columns.clone(),
                        default_width,
                        self.persist_on_resize_end.clone(),
                    ));
                }
            }
        }

        // 列菜单只在表头菜单真正打开时才构建：在这里每次渲染都构建的话，
        // 会每帧分配并丢弃一整棵菜单树（拖列宽按指针上报率重绘），
        // 而这棵菜单通常根本不会
        // 被打开。
        let header_with_context =
            context("table-header-context")
                .with(header)
                .menu_on_open(move |_, cx| {
                    let theme = crate::canvas_background::theme(cx);
                    let columns_read = table.read(cx).columns.read(cx);
                    let mut column_menu = menu();
                    for col in C::all_columns() {
                        let is_visible = columns_read.contains_key(col);
                        let column_copy = *col;
                        let table = table.clone();

                        column_menu = column_menu.item(
                            menu_check_item(
                                col.get_column_name(),
                                is_visible,
                                col.get_column_name(),
                                move |_, _, cx| {
                                    table.update(cx, |this, cx| {
                                        this.toggle_column(column_copy, cx);
                                    });
                                },
                            )
                            .disabled(!col.is_hideable()),
                        );
                    }
                    div()
                        .bg(theme.elevated_background)
                        .child(column_menu)
                        .into_any_element()
                });

        div()
            .id(T::get_table_name())
            .when(is_song_layout, |this| {
                this.track_focus(&self.focus_handle)
                    .on_key_down(cx.listener(Self::handle_song_key_down))
            })
            .overflow_hidden()
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .when_some(width_probe, |this, probe| this.child(probe))
            .child(match view_mode {
                TableViewMode::List => {
                    let views_model = self.views.clone();
                    let render_counter = self.render_counter.clone();
                    let columns = self.columns.clone();
                    let list_context_menu_context = self.context_menu_context.clone();
                    let list_handler = self.on_select.clone();
                    let list_vertical_scroll_handle = self.list_vertical_scroll_handle.clone();
                    let list_horizontal_scroll_handle = self.list_horizontal_scroll_handle.clone();
                    let prefetch_state = self.prefetch_state.clone();
                    let song_compact = self.song_layout_compact;
                    let selection = self.selection.clone();
                    let list_focused = self.list_focused.clone();
                    let table_focus_handle = self.focus_handle.clone();

                    let mut horizontal_viewport = div()
                        .id(self.horizontal_scroll_id.clone())
                        .overflow_x_scroll()
                        .overflow_y_hidden()
                        .track_scroll(&list_horizontal_scroll_handle)
                        .flex()
                        .flex_col()
                        .flex_grow(1.0)
                        // 滚动容器必须允许缩到内容尺寸以下：没有这一条时，
                        // canvas 的列宽之和 min-width 会把视口钉在未收缩的表宽上，
                        // 于是溢出部分被
                        // 可调节面板盖住。
                        .min_w(px(0.0))
                        .min_h(px(0.0));

                    // 否则 GPUI 会把垂直滚轮位移映射到这个视口唯一的可滚轴（X）。
                    // Y 轴滚动留给内层 uniform list。
                    horizontal_viewport.style().restrict_scroll_to_axis = Some(true);

                    let list_canvas = div()
                        .image_cache(meliora_cache((T::get_table_name(), 0_usize), 200))
                        .relative()
                        // 这里不设 min-width：列是 flex item，面板变窄时按比例压缩；
                        // 而等于列宽之和的 min-width 会把 canvas 钉在未收缩宽度上，
                        // 于是可调节面板
                        // 盖住了溢出部分。
                        .w_full()
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(header_with_context)
                        .when_some(items, |this, items| {
                            if items.is_empty() && let Some(label)=filter_empty_label.clone(){
                                return this.child(div().flex_1().w_full().flex().items_center().justify_center().text_size(px(16.)).text_color(text_secondary).child(label));
                            }
                            if is_song_layout && items.is_empty() {
                                let empty_label=T::song_empty_label().unwrap_or_default();
                                return this.child(
                                    div()
                                        .flex_1()
                                        .w_full()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(10.0))
                                        .child(icon(MUSIC).size(px(32.0)).text_color(text_disabled))
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(text_secondary)
                                                .child(empty_label),
                                        ),
                                );
                            }

                            let items_len = items.len();
                            this.child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h_full()
                                    .flex_grow(1.0)
                                    .min_h(px(0.0))
                                    .child({
                                        let mut list = uniform_list(
                                            "table-list",
                                            items_len,
                                            move |range, _, cx| {
                                                let start = range.start;
                                                let is_templ_render =
                                                    range.start == 0 && range.end == 1;

                                                if !is_templ_render {
                                                    let center = (range.start + range.end) / 2;

                                                    // 让行预取始终领先可视窗口一个带宽，
                                                    // 使新建的行命中行缓存，
                                                    // 而不是每行现查一次库。
                                                    schedule_row_prefetch::<T, C>(
                                                        &prefetch_state,
                                                        rows_generation,
                                                        center,
                                                        items.as_slice(),
                                                        cx,
                                                    );

                                                    // 每次窗口重建只做一次 prune（原为逐行
                                                    // 调用，O(可见行数×缓存键数) 键迭代）
                                                    prune_views(
                                                        &views_model,
                                                        &render_counter,
                                                        center,
                                                        cx,
                                                    );
                                                }

                                                items[range]
                                                    .iter()
                                                    .enumerate()
                                                    .map(|(idx, item)| {
                                                        let idx = idx + start;
                                                        let song_state = if is_song_layout {
                                                            Some(SongItemState {
                                                                row_index: idx,
                                                                compact: song_compact,
                                                                selection: selection.clone(),
                                                                items: items.clone(),
                                                                list_focused: list_focused.clone(),
                                                                table_focus_handle:
                                                                    table_focus_handle.clone(),
                                                            })
                                                        } else {
                                                            None
                                                        };

                                                        // 缓存行视图：行的全部动态输入都有
                                                        // notify 契约（列宽由行自身观察、
                                                        // 封面/菜单状态经 use_keyed_state 的
                                                        // 观察器回落到行实体、hover/mousedown
                                                        // 走 notify/整窗 refresh，数据重载时
                                                        // clear_row_views 重建实体）。不缓存
                                                        // 时一张封面加载完成会让 Library 重建并
                                                        // 重渲所有可见行（O(可见行) 扇出）。
                                                        AnyView::from(create_or_retrieve_view(
                                                            &views_model,
                                                            idx,
                                                            |cx| {
                                                                TableItem::new(
                                                                    cx,
                                                                    item.clone(),
                                                                    &columns,
                                                                    list_handler.clone(),
                                                                    list_context_menu_context
                                                                        .clone(),
                                                                    song_state,
                                                                )
                                                            },
                                                            cx,
                                                        ))
                                                        .cached(
                                                            StyleRefinement::default()
                                                                .w_full()
                                                                .h(px(row_height)),
                                                        )
                                                        .into_any_element()
                                                    })
                                                    .collect()
                                            },
                                        )
                                        .track_scroll(&list_vertical_scroll_handle)
                                        .trailing_clearance(island_clearance)
                                        .w_full()
                                        .h_full();
                                        // 否则 GPUI 会把水平手势映射到这个列表唯一的可滚轴（Y）。
                                        // X 轴滚动留给外层 viewport。
                                        list.style().restrict_scroll_to_axis = Some(true);
                                        list
                                    }),
                            )
                        });

                    horizontal_viewport.child(list_canvas).into_any_element()
                }
                TableViewMode::Grid => {
                    let grid_views_model = self.grid_views.clone();
                    let grid_render_counter = self.grid_render_counter.clone();
                    let grid_prefetch_state = self.prefetch_state.clone();
                    let grid_scroll_handle = self.grid_scroll_handle.clone();
                    let grid_context_menu_context = self.context_menu_context.clone();
                    let grid_handler = self.on_select.clone();
                    let grid_min_item_width = {
                        let settings = cx.global::<SettingsGlobal>().model.read(cx);
                        clamp_grid_min_item_width(settings.interface.grid_min_item_width)
                    };
                    let fixed = T::fixed_grid_layout();
                    let grid_padding = fixed.map_or(10.0, |layout| layout.horizontal_margin);
                    let grid_min_item_width =
                        fixed.map_or(grid_min_item_width, |layout| layout.min_cell_width);

                    // 每次窗口重建只 prune 一次（首格触发；闭包随渲染每帧重建，
                    // Cell 天然逐帧复位），render_counter 仍逐格推进，band 演化
                    // 与原逐格调用一致，删除集合是其子集
                    let prune_gate = Cell::new(false);

                    div()
                        .relative()
                        .w_full()
                        .flex()
                        .h_full()
                        .px(px(grid_padding))
                        .overflow_y_hidden()
                        .when_some(items, |this, items| {
                            if items.is_empty() && let Some(label)=filter_empty_label.clone(){
                                return this.child(div().flex_1().size_full().flex().items_center().justify_center().text_size(px(16.)).text_color(text_secondary).child(label));
                            }
                            let items_len = items.len();
                            this.child({
                                let grid = uniform_grid(
                                    "grid-list",
                                    items_len,
                                    grid_scroll_handle.clone(),
                                    move |idx, _, cx| {
                                        if prune_gate.replace(true) {
                                            grid_render_counter.update(cx, |m, _| *m = idx);
                                        } else {
                                            prune_views(
                                                &grid_views_model,
                                                &grid_render_counter,
                                                idx,
                                                cx,
                                            );
                                        }

                                        // 让行预取始终领先可视窗口一个带宽，使新建的行命中行缓存
                                        // （见 `schedule_row_prefetch`）。
                                        schedule_row_prefetch::<T, C>(
                                            &grid_prefetch_state,
                                            rows_generation,
                                            idx,
                                            items.as_slice(),
                                            cx,
                                        );

                                        // `create_or_retrieve_view` 的可失败等价物：一行可能在
                                        // get_rows 与这一帧之间消失（重扫描删了它，或它的查询失败），
                                        // 而这里旧的 `.expect` 会基于一份过期 items 快照把整个应用 panic
                                        // 掉。查找结果先绑定到局部变量再匹配，好让 entity 的读取
                                        // 在下面那次 `update` 重新借用之前就已释放。
                                        // 守卫在下面那次 `update` 重新借用之前就已释放。
                                        let mut view = grid_views_model.read(cx).get(&idx).cloned();
                                        if view.is_none() {
                                            view = grid_item::GridItem::new(
                                                cx,
                                                items[idx].clone(),
                                                grid_handler.clone(),
                                                grid_context_menu_context.clone(),
                                                GridContext::Table,
                                            );
                                            if let Some(built) = view.clone() {
                                                grid_views_model.update(cx, |m, _| {
                                                    m.insert(idx, built);
                                                });
                                            }
                                        }

                                        // 消失的行这一帧渲染成空白格；已在途的重载会替换掉过期快照。
                                        // 这里同样不给每项挂 image_cache：GridItem 经 managed_image
                                        // 绘制封面，而它从不碰外层包装会喂给的那个 gpui 图像缓存。
                                        // 与列表行同一契约：GridItem 无自持动态状态，
                                        // 缓存后一次封面/菜单 update 只重渲它自己，
                                        // 而不是整个可见网格。
                                        match view {
                                            Some(view) => AnyView::from(view)
                                                .cached(StyleRefinement::default().size_full())
                                                .into_any_element(),
                                            None => div().into_any_element(),
                                        }
                                    },
                                )
                                .min_item_width(px(grid_min_item_width))
                                .gap(px(0.0));
                                if let Some(layout) = fixed {
                                    grid.fixed_item_height(px(layout.cell_height))
                                        .bottom_padding(px(layout.bottom_margin))
                                } else {
                                    grid.py(px(grid_padding))
                                }
                            })
                            .child(
                                floating_scrollbar("grid-scrollbar", grid_scroll_handle)
                                    .right(px(4.0)),
                            )
                        })
                        .into_any_element()
                }
            })
            .when(view_mode == TableViewMode::List, |this| {
                this.child(
                    floating_scrollbar(
                        "list-vertical-scrollbar",
                        self.list_vertical_scroll_handle.clone(),
                    )
                    .top(px(header_height))
                    .right(px(4.0))
                    .bottom(px(14.0)),
                )
                .child(
                    floating_scrollbar(
                        "list-horizontal-scrollbar",
                        self.list_horizontal_scroll_handle.clone(),
                    )
                    .axis(ScrollbarAxis::Horizontal)
                    .left(px(4.0))
                    .right(px(14.0)),
                )
            })
    }
}
