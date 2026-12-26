use std::{
    cell::Cell,
    collections::VecDeque,
    rc::Rc,
    sync::{Arc, Mutex},
};

use cntp_i18n::tr;
use gpui::{
    AnyElement, App, AppContext, Context, DragMoveEvent, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Render, ScrollStrategy, SharedString,
    StatefulInteractiveElement, Styled, Subscription, UniformListScrollHandle, Window, actions,
    canvas, div, prelude::FluentBuilder, px, uniform_list,
};
use rustc_hash::{FxHashMap, FxHashSet};
use tracing::error;

use crate::ui::{
    app::Pool,
    caching::meliora_cache,
    command_palette::{CommandCategory, CommandManager, CommandSpec},
    components::{
        button::{ButtonSize, button},
        drag_drop::{
            AlbumDragData, DragDropListConfig, DragDropListManager, DropPosition, TrackDragData,
            check_drag_cancelled, handle_external_drag_move, handle_track_drag_move,
            handle_track_drop, request_edge_scroll,
        },
        dropdown::dropdown,
        icons::{SORT_ASCENDING, SORT_DESCENDING, icon},
        scrollbar::{ScrollableHandle, floating_scrollbar},
        table::table_data::capped_table_width,
        tooltip::build_tooltip,
    },
    library::collection_summary::format_collection_summary,
    
    library_access::LibraryAccess,
    models::{
        LIKED_SONGS_PLAYLIST_ID, Models, PlaybackInfo, PlaylistEvent, is_track_available_snapshot,
    },
    theme::Theme,
    util::{create_or_retrieve_view, prune_views, reduced_motion_enabled},
};
use meliora_core::sync::RecoveredMutex;
use meliora_library::{
    db::{self, PlaylistTrackSortMethod},
    mixed_playlist::{self, MixedPlaylistRow},
    playlist::{announce_playlist_update, export_playlist},
    types::{DBString, Playlist, PlaylistType, Track},
};
use meliora_playback::queue::QueueItemData;

use crate::ui::design::ICON_LG;

#[allow(dead_code)]
pub(crate) mod layout;
pub(crate) mod listenfree_header;
mod song_table;
pub(crate) mod catalog_row;
#[allow(dead_code)]
mod song_table_layout;

use self::{
    layout::{
        FALLBACK_PAGE_HEIGHT, FALLBACK_PAGE_WIDTH, PlaylistCoverSource,
        compute_playlist_header_layout, select_first_track_cover,
    },
    listenfree_header::{
        PlaylistHeaderProps, TrackListingProvider, render_listenfree_playlist_header,
    },
    song_table::{PlaylistSongRow, next_sort_method_for_column, render_song_table_header},
    song_table_layout::{
        SongNavAction, SongTableColumn, SongTableLayout, TABLE_BOTTOM_MARGIN, TABLE_MAX_WIDTH,
        compute_song_table_layout, fallback_table_width, resolve_nav_action, table_inset_x,
    },
};

actions!(playlist, [Export, Import]);

/// 预取带宽：当可见行中心移动超过该行数的一半时，视图就在异步运行时上批量预取
/// `center ± ROW_PREFETCH_PAD` 的整行，写入视图本地的行缓存，于是新建的行命中
/// 缓存，而不是每行一次 UI 线程 `block_on` DB 查询。
const ROW_PREFETCH_PAD: usize = 256;

/// 行预取缓存的上界（简单 FIFO，不依赖 LRU）：两个 ±256 行的完整预取窗口再加余量。
const ROW_CACHE_CAPACITY: usize = 1024;

/// 预取到的歌单行。`generation` 用于使在途预取任务失效：`reload` 清空缓存并自增
/// 世代号，因此 reload 之前启动的任务绝不可能把 reload 之前的行写回。
/// 形状与 `library::types::table` 里的表格行缓存相同，但刻意做成视图本地的。
struct PrefetchedRows {
    generation: u64,
    order: VecDeque<i64>,
    rows: FxHashMap<i64, Arc<Track>>,
}

type PrefetchedRowsHandle = Arc<Mutex<PrefetchedRows>>;

/// 缓存行查找；`Mutex` 只持有极短的临界区。
fn prefetched_track(cache: &PrefetchedRowsHandle, track_id: i64) -> Option<Arc<Track>> {
    cache.lock_recovered().rows.get(&track_id).cloned()
}

/// FIFO 有界插入；缓存世代号在预取中途发生变化（reload 清空了缓存）时返回 false，
/// 据此告诉预取任务别再写陈旧行。
fn insert_prefetched(cache: &PrefetchedRowsHandle, track: Arc<Track>, generation: u64) -> bool {
    let mut cache = cache.lock_recovered();
    if cache.generation != generation {
        return false;
    }

    if cache.rows.contains_key(&track.id) {
        return true;
    }

    if cache.order.len() >= ROW_CACHE_CAPACITY
        && let Some(oldest) = cache.order.pop_front()
    {
        cache.rows.remove(&oldest);
    }
    cache.order.push_back(track.id);
    cache.rows.insert(track.id, track);
    true
}

/// 从 UI 线程兜底路径做同一次插入：渲染与事件处理跑在同一线程，不会与 reload
/// 交错，因此读当前世代号再按它插入，绝不可能与缓存被清空构成竞态。
fn insert_prefetched_current(cache: &PrefetchedRowsHandle, track: Arc<Track>) {
    let generation = cache.lock_recovered().generation;
    insert_prefetched(cache, track, generation);
}

/// 丢弃预取到的行并使在途预取任务失效。每次 reload 都执行：曲目列表
/// （连同每一个 track_id）可能在缓存行的脚下发生变化。
fn clear_prefetched_rows(cache: &PrefetchedRowsHandle) {
    let mut cache = cache.lock_recovered();
    cache.rows.clear();
    cache.order.clear();
    cache.generation = cache.generation.wrapping_add(1);
}

/// 可见中心相比上次调度移动了半个预取带宽时，安排一次后台行预取。`state` 记录
/// （缓存世代号，可见中心），因此静止的列表每帧只花一次 `Cell` 读 + 一次无竞争的
/// 锁。一旦安排，就在异步运行时上取回 `center ± ROW_PREFETCH_PAD` 的整行写入视图的
/// 行缓存（每次 reload 清空），把逐行的 `cx.get_track_by_id` UI 线程 `block_on`
/// 变成超出 keep-around 带的那些行的缓存命中。形状与表格的 `schedule_row_prefetch` 相同。
fn schedule_row_prefetch(
    state: &Rc<Cell<(u64, usize)>>,
    rows_cache: &PrefetchedRowsHandle,
    items: &[MixedPlaylistRow],
    center: usize,
    cx: &App,
) {
    let generation = rows_cache.lock_recovered().generation;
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
    let track_ids: Vec<i64> = items[start..end].iter().filter_map(|row| row.local().map(|r|r.track_id)).collect();
    let rows_cache = rows_cache.clone();

    // 丢弃 JoinHandle 即让任务脱离托管
    #[allow(clippy::let_underscore_future)]
    let _ = meliora_core::RUNTIME.spawn(async move {
        // 跳过缓存已持有的行：重叠窗口保持廉价；重复 id 去重，
        // 让同一首曲目列两次也只付一次取回
        let mut seen = FxHashSet::default();
        let mut to_fetch = Vec::new();
        for track_id in track_ids {
            if seen.insert(track_id) && prefetched_track(&rows_cache, track_id).is_none() {
                to_fetch.push(track_id);
            }
        }

        // 位置参数分块绑定，使任何单条语句都不超过后端的宿主参数上限。
        const SQL_BIND_CHUNK: usize = 900;
        for chunk in to_fetch.chunks(SQL_BIND_CHUNK) {
            let placeholders = meliora_library::db::in_placeholders(chunk.len());
            let sql = format!(
                include_str!("../../../queries/library/find_tracks_by_ids.sql"),
                placeholders
            );
            let mut query = sqlx::query_as::<_, Track>(sqlx::AssertSqlSafe(sql));
            for track_id in chunk {
                query = query.bind(track_id);
            }

            match query.fetch_all(&pool).await {
                Ok(fetched) => {
                    let mut fetched: FxHashMap<i64, Track> =
                        fetched.into_iter().map(|track| (track.id, track)).collect();
                    // 按窗口顺序写回，让 FIFO 缓存保持旧的逐行预取的逐出顺序
                    for track_id in chunk {
                        let Some(track) = fetched.remove(track_id) else {
                            continue;
                        };
                        if !insert_prefetched(&rows_cache, Arc::new(track), generation) {
                            // 缓存已被清空（reload）：停止写陈旧行
                            return;
                        }
                    }
                    if !fetched.is_empty() {
                        tracing::debug!(count = fetched.len(), "playlist row prefetch missed");
                    }
                }
                Err(err) => {
                    tracing::debug!(
                        count = chunk.len(),
                        error = %err,
                        "playlist row prefetch failed"
                    );
                }
            }
        }
    });
}

fn sort_method_label(method: PlaylistTrackSortMethod) -> SharedString {
    match method {
        PlaylistTrackSortMethod::Custom => tr!("SORT_CUSTOM", "Custom Order").into(),
        PlaylistTrackSortMethod::TitleAsc | PlaylistTrackSortMethod::TitleDesc => {
            tr!("SORT_TITLE", "Title").into()
        }
        PlaylistTrackSortMethod::ArtistAsc | PlaylistTrackSortMethod::ArtistDesc => {
            tr!("SORT_ARTIST", "Artist").into()
        }
        PlaylistTrackSortMethod::AlbumAsc | PlaylistTrackSortMethod::AlbumDesc => {
            tr!("SORT_ALBUM", "Album").into()
        }
        PlaylistTrackSortMethod::DurationAsc | PlaylistTrackSortMethod::DurationDesc => {
            tr!("SORT_DURATION", "Duration").into()
        }
        PlaylistTrackSortMethod::RecentlyAdded | PlaylistTrackSortMethod::RecentlyAddedAsc => {
            tr!("SORT_RECENTLY_ADDED", "Recently Added").into()
        }
    }
}

const BASE_SORT_METHODS: [PlaylistTrackSortMethod; 6] = [
    PlaylistTrackSortMethod::Custom,
    PlaylistTrackSortMethod::TitleAsc,
    PlaylistTrackSortMethod::ArtistAsc,
    PlaylistTrackSortMethod::AlbumAsc,
    PlaylistTrackSortMethod::DurationAsc,
    PlaylistTrackSortMethod::RecentlyAdded,
];

pub struct PlaylistView {
    playlist: Arc<Playlist>,
    /// 汇总行在构造与 reload 时由 `playlist` 推导；render 只 clone 它
    /// （预先算好的字段，与 `ReleaseView` 同法）。
    collection_summary: SharedString,
    playlist_track_ids: Arc<Vec<MixedPlaylistRow>>,
    /// 每次加载都自增，使晚于新一轮完成的慢加载不能把它覆盖（与
    /// `Table::reload_rows` 同一个守卫）。
    load_generation: u64,
    views: Entity<FxHashMap<usize, Entity<PlaylistSongRow>>>,
    render_counter: Entity<usize>,
    focus_handle: FocusHandle,
    first_render: bool,
    playlist_id: i64,
    scroll_handle: UniformListScrollHandle,
    pending_scroll_restore: Option<f32>,
    drag_drop_manager: Entity<DragDropListManager>,
    list_id: gpui::ElementId,
    sort_method: PlaylistTrackSortMethod,
    /// 在异步运行时上填充的预取整行（见 `schedule_row_prefetch`）；构造行时先读它，
    /// 再退回到逐行的 UI 线程 `block_on` 查询。每次 reload 清空。
    track_row_cache: PrefetchedRowsHandle,
    /// 上一次安排的行预取：（缓存世代号，可见中心）。见 `schedule_row_prefetch`。
    prefetch_state: Rc<Cell<(u64, usize)>>,
    /// 歌单首曲（按 `pi.position ASC, pi.id ASC`）的真实封面引用，仅在后台 `reload` 更新。
    cover_source: Option<PlaylistCoverSource>,
    catalog_cover_source: Option<String>,
    /// Album title/artist labels loaded in one background query, never per visible row.
    album_labels: Arc<FxHashMap<i64, (String, String)>>,
    /// 由 `canvas` 探测到的实际容器尺寸（逻辑像素），驱动 `CollectionPage.qml` 响应式页头。
    measured_size: Option<(f32, f32)>,
    /// 去重挂起中的尺寸更新，并在 `apply_measured_size` 入口清空以防后续缩回卡死。
    pending_measured_size: Rc<Cell<Option<(f32, f32)>>>,
    /// `SongTable` 实际布局几何（扣除 `capped_table_width` 与左右 `24px` 留白）。
    table_layout: Entity<SongTableLayout>,
    /// 当前选中行（按稳定的 `playlist_item_id`，区分同一歌单里的重复曲目）。
    selected_item_id: Entity<Option<i64>>,
    /// 列表是否持有键盘焦点，用于区分焦点/失焦选框样式。
    list_focused: Entity<bool>,
    focus_subscriptions: Vec<Subscription>,
    measured_table_width: Option<f32>,
    pending_table_width: Rc<Cell<Option<f32>>>,
    catalog_menu: catalog_row::Menu,
}

/// 后台加载落地前显示的占位：id 此刻已知，而「我喜欢的」歌单是固定的系统歌单
/// （models::LIKED_SONGS_PLAYLIST_ID），所以它的头部可以立刻正确渲染。
/// 其余字段等 `reload` 完成后填入。
fn placeholder_playlist(playlist_id: i64) -> Playlist {
    let is_liked_songs = playlist_id == LIKED_SONGS_PLAYLIST_ID;
    Playlist {
        id: playlist_id,
        name: DBString::from(if is_liked_songs { "Liked Songs" } else { "" }),
        created_at: chrono::Utc::now(),
        playlist_type: if is_liked_songs {
            PlaylistType::System
        } else {
            PlaylistType::User
        },
        position: 0,
        track_count: 0,
        total_duration: 0,
    }
}

impl PlaylistView {
    pub(super) fn new(
        cx: &mut App,
        playlist_id: i64,
        initial_scroll_offset: Option<f32>,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let playlist_tracker = cx.global::<Models>().playlist_tracker.clone();
            #[cfg(feature="online_sources")]
            {
                let likes=crate::ui::library::mixed_catalog::likes_host(cx);
                cx.observe(&likes,|_,_,cx|cx.notify()).detach();
            }

            let list_id: gpui::ElementId = format!("playlist-{}", playlist_id).into();
            let initial_full_width = crate::ui::util::full_width_enabled(cx);
            let initial_table_metrics = compute_song_table_layout(fallback_table_width(
                FALLBACK_PAGE_WIDTH,
                initial_full_width,
            ));
            let config =
                DragDropListConfig::new(list_id.clone(), px(initial_table_metrics.row_height));
            let drag_drop_manager = DragDropListManager::new(cx, config);

            let table_layout = cx.new(|_| initial_table_metrics);
            let selected_item_id = cx.new(|_| None);
            let list_focused = cx.new(|_| false);

            let sort_method = cx
                .global::<Models>()
                .playlist_sort_methods
                .read(cx)
                .get(&playlist_id)
                .copied()
                .unwrap_or(PlaylistTrackSortMethod::Custom);

            cx.subscribe(
                &playlist_tracker,
                move |this: &mut Self, _, ev: &PlaylistEvent, cx| {
                    if let PlaylistEvent::PlaylistUpdated(id) = ev
                        && *id == this.playlist.id
                    {
                        this.reload(cx);
                    }
                },
            )
            .detach();

            let focus_handle = cx.focus_handle();
            let view_weak=cx.weak_entity();
            let catalog_menu=catalog_row::new_menu(cx,view_weak,focus_handle.clone());

            // 换曲时整视图重渲：保持与 release_view / kugou_ranks 相同的全局观测契约。
            if cx.has_global::<PlaybackInfo>() {
                let current_track = cx.global::<PlaybackInfo>().current_track.clone();
                cx.observe(&current_track, |_, _, cx| cx.notify()).detach();
            }

            cx.register_command(
                CommandSpec::new(
                    ("playlist::export", playlist_id),
                    Some(CommandCategory::Playlist),
                    tr!("EXPORT_PLAYLIST_TO_M3U", "Export Playlist to M3U"),
                    Export,
                )
                .focus_handle(focus_handle.clone()),
            );

            cx.on_release(move |_, cx| {
                cx.unregister_command(("playlist::export", playlist_id));
            })
            .detach();

            let views = cx.new(|_| FxHashMap::default());
            let render_counter = cx.new(|_| 0);
            let scroll_handle = UniformListScrollHandle::new();
            let track_row_cache: PrefetchedRowsHandle = Arc::new(Mutex::new(PrefetchedRows {
                generation: 0,
                order: VecDeque::new(),
                rows: FxHashMap::default(),
            }));
            let prefetch_state = Rc::new(Cell::new((0, 0)));

            let placeholder = Arc::new(placeholder_playlist(playlist_id));
            let collection_summary =
                format_collection_summary(placeholder.track_count, placeholder.total_duration);

            let mut this = Self {
                playlist: placeholder,
                collection_summary,
                playlist_track_ids: Arc::new(Vec::new()),
                load_generation: 0,
                views,
                render_counter,
                focus_handle,
                first_render: true,
                playlist_id,
                scroll_handle,
                pending_scroll_restore: initial_scroll_offset
                    .filter(|v| v.is_finite())
                    .map(|v| v.min(0.0)),
                drag_drop_manager,
                list_id,
                sort_method,
                track_row_cache,
                prefetch_state,
                cover_source: None,
                catalog_cover_source: None,
                album_labels: Arc::new(FxHashMap::default()),
                measured_size: None,
                pending_measured_size: Rc::new(Cell::new(None)),
                table_layout,
                selected_item_id,
                list_focused,
                focus_subscriptions: Vec::new(),
                measured_table_width: None,
                pending_table_width: Rc::new(Cell::new(None)),
                catalog_menu,
            };
            // Restore only after the asynchronous rows and viewport have real bounds.
            // 打开视图时在运行时上加载歌单头部 + 其排序后的曲目列表（见 reload）；
            // 结果落地前视图显示占位头部与空列表。
            this.reload(cx);
            this
        })
    }

    #[cfg(feature="online_sources")]
    fn catalog_menu_command(&mut self,command:crate::ui::search::listenfree_song_context::SongContextCommand,target:crate::ui::search::listenfree_song_context::SongContextTarget,cx:&mut Context<Self>){
        if target.generation!=self.load_generation{return;}
        let Some(MixedPlaylistRow::Catalog(row))=self.playlist_track_ids.get(target.row_index) else{return;};
        if row.track.provider!=target.provider.as_str()||row.track.catalog_id!=target.track_id.as_str(){return;}
        catalog_row::command(cx,self.playlist_id,&self.playlist_track_ids,-row.id,command);
    }

    fn apply_measured_size(&mut self, width: f32, height: f32, cx: &mut Context<Self>) {
        self.pending_measured_size.set(None);
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return;
        }
        let unchanged = self
            .measured_size
            .is_some_and(|(pw, ph)| (width - pw).abs() <= 0.5 && (height - ph).abs() <= 0.5);
        if unchanged {
            return;
        }
        self.measured_size = Some((width, height));
        cx.notify();
    }

    fn apply_measured_table_width(&mut self, width: f32, cx: &mut Context<Self>) {
        self.pending_table_width.set(None);
        if !width.is_finite() || width <= 0.0 {
            return;
        }
        let unchanged = self
            .measured_table_width
            .is_some_and(|pw| (width - pw).abs() <= 0.5);
        if unchanged {
            return;
        }
        self.measured_table_width = Some(width);
        let next_layout = compute_song_table_layout(width);
        let prev_row_height = self.table_layout.read(cx).row_height;
        self.table_layout.update(cx, |slot, cx| {
            *slot = next_layout;
            cx.notify();
        });
        if (prev_row_height - next_layout.row_height).abs() > 0.01 {
            self.drag_drop_manager.update(cx, |m, _| {
                m.config.item_height = px(next_layout.row_height);
            });
        }
        cx.notify();
    }

    fn cycle_table_sort_column(&mut self, column: SongTableColumn, cx: &mut Context<Self>) {
        let next_sort = next_sort_method_for_column(self.sort_method, column);
        self.set_sort_method(next_sort, cx);
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let items = &self.playlist_track_ids;
        let current = (*self.selected_item_id.read(cx))
            .and_then(|sel| items.iter().position(|row| row.selection_key() == sel));
        let viewport_h: f32 = self
            .scroll_handle
            .0
            .borrow()
            .base_handle
            .bounds()
            .size
            .height
            .into();
        let row_height = self.table_layout.read(cx).row_height;

        let Some(action) = resolve_nav_action(
            &ev.keystroke.key,
            ev.keystroke.modifiers.modified(),
            current,
            items.len(),
            viewport_h,
            row_height,
        ) else {
            return;
        };

        match action {
            SongNavAction::MoveTo(next_idx) => {
                if let Some(target_row) = items.get(next_idx) {
                    let next_id = Some(target_row.selection_key());
                    self.selected_item_id.update(cx, |slot, cx| {
                        if *slot != next_id {
                            *slot = next_id;
                            cx.notify();
                        }
                    });
                    self.scroll_handle
                        .scroll_to_item(next_idx, ScrollStrategy::Nearest);
                }
            }
            SongNavAction::ActivateSelected => {
                let Some(idx) = current else {
                    self.selected_item_id.update(cx, |slot, cx| {
                        if slot.is_some() {
                            *slot = None;
                            cx.notify();
                        }
                    });
                    return;
                };
                if let Some(target_row) = items.get(idx) {
                    let snapshot=items.clone();
                    match target_row {
                        MixedPlaylistRow::Local{row,..}=>{
                            let track_id=row.track_id;
                            let track=prefetched_track(&self.track_row_cache,track_id).or_else(||cx.get_track_by_id(track_id).ok().inspect(|t|{insert_prefetched_current(&self.track_row_cache,t.clone());}));
                            if let Some(track)=track && is_track_available_snapshot(cx,&track) {
                                let item_id=row.playlist_item_id;
                                cx.defer(move|cx|song_table::play_from_playlist_item(cx,&track,&snapshot,item_id));
                            }
                        }
                        MixedPlaylistRow::Catalog(row)=>{
                            let key=-row.id;
                            cx.defer(move|cx|catalog_row::activate(cx,&snapshot,key,true));
                        }
                    }
                }
            }
        }

        cx.stop_propagation();
    }

    /// 导航历史用的滚动记忆：列表 handle 的纵向原始偏移。
    pub(super) fn get_scroll_offset(&self) -> f32 {
        self.pending_scroll_restore
            .unwrap_or_else(|| self.scroll_handle.0.borrow().base_handle.offset().y.into())
    }

    /// 滚动历史的键（同 ReleaseView，见 library::scroll_storage_key）。
    pub(super) fn scroll_storage_key(&self) -> super::ViewSwitchMessage {
        super::ViewSwitchMessage::Playlist(self.playlist_id)
    }

    /// 在后台运行时上加载歌单头部及其排序后的曲目列表：打开视图（以及每一次
    /// PlaylistUpdated 触发的 reload / 排序变更）过去会在「歌单聚合 + 全表 JOIN」上
    /// 阻塞 UI 线程。新行落地前视图继续显示原有数据；世代守卫会丢弃被更新一轮
    /// 加载取代的结果。
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.load_generation = self.load_generation.wrapping_add(1);
        let generation = self.load_generation;
        let playlist_id = self.playlist.id;
        let sort_method = self.sort_method;
        let pool = cx.global::<Pool>().0.clone();

        cx.spawn(async move |this, cx| {
            let loaded = meliora_core::RUNTIME
                .spawn(async move {
                    // 查询失败按原样降级为 None（视图保留旧数据），但不静默：照
                    // sidebar 先例记 warn，使 Err 与 Ok(None) 在日志里可分辨。
                    let playlist = db::get_playlist(&pool, playlist_id)
                        .await
                        .inspect_err(
                            |err| tracing::warn!(error = %err, "playlist header query failed"),
                        )
                        .ok();
                    let tracks = mixed_playlist::list_for_view(&pool, playlist_id, sort_method)
                        .await
                        .inspect_err(
                            |err| tracing::warn!(error = %err, "playlist tracks query failed"),
                        )
                        .ok();
                    // 单行索引查找：始终以歌单自定义顺序首曲为封面，切换排序不跳图；
                    // Err 降级为 None 以保留旧封面，Ok(None) 则清空为空歌单占位符。
                    let cover = sqlx::query_as::<_, (i64, Option<i64>, Option<i64>, Option<String>)>(
                        "SELECT kind,album_id,track_id,artwork FROM (
                           SELECT 0 AS kind,pi.position,pi.id,
                             CASE WHEN a.artwork_id IS NOT NULL THEN a.id END AS album_id,
                             CASE WHEN t.artwork_id IS NOT NULL THEN t.id END AS track_id,
                             NULL AS artwork
                           FROM playlist_item pi JOIN track t ON t.id=pi.track_id
                           LEFT JOIN album a ON a.id=t.album_id WHERE pi.playlist_id=?1
                           UNION ALL SELECT 1,position,id,NULL,NULL,artwork
                           FROM online_playlist_item WHERE playlist_id=?1
                         ) ORDER BY position,kind,id LIMIT 1",
                    )
                    .bind(playlist_id)
                    .fetch_optional(&pool)
                    .await
                    .inspect_err(|err| tracing::warn!(error = %err, "playlist cover query failed"))
                    .ok()
                    .map(|row| row.map(|(kind,album,track,artwork)| {
                        if kind==1 {(None,artwork)}else{(select_first_track_cover(album,track),None)}
                    }).unwrap_or((None,None)));
                    let labels = sqlx::query_as::<_, (i64, String, String)>(
                        "SELECT a.id, a.title, a.artist_display_override FROM album a JOIN (
                            SELECT DISTINCT t.album_id FROM playlist_item pi
                            JOIN track t ON t.id = pi.track_id
                            WHERE pi.playlist_id = ?1 AND t.album_id IS NOT NULL
                        ) ids ON ids.album_id = a.id",
                    )
                    .bind(playlist_id)
                    .fetch_all(&pool)
                    .await
                    .inspect_err(
                        |err| tracing::warn!(error = %err, "playlist album labels query failed"),
                    )
                    .ok()
                    .map(|rows| {
                        Arc::new(
                            rows.into_iter()
                                .map(|(id, title, artist)| (id, (title, artist)))
                                .collect::<FxHashMap<_, _>>(),
                        )
                    });
                    (playlist, tracks, cover, labels)
                })
                .await
                .inspect_err(|err| tracing::warn!(error = ?err, "playlist reload task failed"))
                .unwrap_or((None, None, None, None));

            let _ = this.update(cx, |this, cx| {
                // 更新的加载已取代这一轮：本结果陈旧。
                if this.load_generation != generation {
                    return;
                }

                if let Some(playlist) = loaded.0 {
                    this.collection_summary =
                        format_collection_summary(playlist.track_count, playlist.total_duration);
                    this.playlist = playlist;
                }
                if let Some(tracks) = loaded.1 {
                    this.playlist_track_ids = tracks;
                }
                if let Some((cover_source,catalog_cover)) = loaded.2 {
                    this.cover_source = cover_source;
                    this.catalog_cover_source = catalog_cover;
                }
                if let Some(labels) = loaded.3 {
                    this.album_labels = labels;
                }
                this.views = cx.new(|_| FxHashMap::default());
                this.render_counter = cx.new(|_| 0);
                // 缓存行绝不得比 reload 活得更久：曲目列表（连同每一个 track_id）
                // 可能在它们脚下变化；世代号自增同时使在途预取任务失效
                clear_prefetched_rows(&this.track_row_cache);
                cx.notify();
            });
        })
        .detach();
    }

    fn update_sort_method(&mut self, sort_method: PlaylistTrackSortMethod, cx: &mut Context<Self>) {
        let current_descending = Self::is_descending(self.sort_method);
        let next_sort = Self::apply_direction(Self::base_sort(sort_method), current_descending);

        self.set_sort_method(next_sort, cx);
    }

    fn toggle_sort_order(&mut self, cx: &mut Context<Self>) {
        if self.is_custom_sort() {
            return;
        }

        self.set_sort_method(Self::toggled_sort(self.sort_method), cx);
    }

    fn set_sort_method(&mut self, method: PlaylistTrackSortMethod, cx: &mut Context<Self>) {
        if self.sort_method == method {
            return;
        }
        self.sort_method = method;
        // 重排后的行在运行时上加载（见 reload）；落地前视图保持原有顺序。
        self.reload(cx);

        let playlist_sort_methods = cx.global::<Models>().playlist_sort_methods.clone();
        playlist_sort_methods.update(cx, |map, _| {
            map.insert(self.playlist.id, method);
        });

        cx.notify();
    }

    fn base_sort(sort_method: PlaylistTrackSortMethod) -> PlaylistTrackSortMethod {
        match sort_method {
            PlaylistTrackSortMethod::Custom => PlaylistTrackSortMethod::Custom,
            PlaylistTrackSortMethod::TitleAsc | PlaylistTrackSortMethod::TitleDesc => {
                PlaylistTrackSortMethod::TitleAsc
            }
            PlaylistTrackSortMethod::ArtistAsc | PlaylistTrackSortMethod::ArtistDesc => {
                PlaylistTrackSortMethod::ArtistAsc
            }
            PlaylistTrackSortMethod::AlbumAsc | PlaylistTrackSortMethod::AlbumDesc => {
                PlaylistTrackSortMethod::AlbumAsc
            }
            PlaylistTrackSortMethod::DurationAsc | PlaylistTrackSortMethod::DurationDesc => {
                PlaylistTrackSortMethod::DurationAsc
            }
            PlaylistTrackSortMethod::RecentlyAdded | PlaylistTrackSortMethod::RecentlyAddedAsc => {
                PlaylistTrackSortMethod::RecentlyAdded
            }
        }
    }

    fn apply_direction(
        base_sort_method: PlaylistTrackSortMethod,
        descending: bool,
    ) -> PlaylistTrackSortMethod {
        match base_sort_method {
            PlaylistTrackSortMethod::Custom => PlaylistTrackSortMethod::Custom,
            PlaylistTrackSortMethod::TitleAsc | PlaylistTrackSortMethod::TitleDesc => {
                if descending {
                    PlaylistTrackSortMethod::TitleDesc
                } else {
                    PlaylistTrackSortMethod::TitleAsc
                }
            }
            PlaylistTrackSortMethod::ArtistAsc | PlaylistTrackSortMethod::ArtistDesc => {
                if descending {
                    PlaylistTrackSortMethod::ArtistDesc
                } else {
                    PlaylistTrackSortMethod::ArtistAsc
                }
            }
            PlaylistTrackSortMethod::AlbumAsc | PlaylistTrackSortMethod::AlbumDesc => {
                if descending {
                    PlaylistTrackSortMethod::AlbumDesc
                } else {
                    PlaylistTrackSortMethod::AlbumAsc
                }
            }
            PlaylistTrackSortMethod::DurationAsc | PlaylistTrackSortMethod::DurationDesc => {
                if descending {
                    PlaylistTrackSortMethod::DurationDesc
                } else {
                    PlaylistTrackSortMethod::DurationAsc
                }
            }
            PlaylistTrackSortMethod::RecentlyAdded | PlaylistTrackSortMethod::RecentlyAddedAsc => {
                if descending {
                    PlaylistTrackSortMethod::RecentlyAdded
                } else {
                    PlaylistTrackSortMethod::RecentlyAddedAsc
                }
            }
        }
    }

    fn is_descending(sort_method: PlaylistTrackSortMethod) -> bool {
        matches!(
            sort_method,
            PlaylistTrackSortMethod::TitleDesc
                | PlaylistTrackSortMethod::ArtistDesc
                | PlaylistTrackSortMethod::AlbumDesc
                | PlaylistTrackSortMethod::DurationDesc
                | PlaylistTrackSortMethod::RecentlyAdded
        )
    }

    fn toggled_sort(sort_method: PlaylistTrackSortMethod) -> PlaylistTrackSortMethod {
        match sort_method {
            PlaylistTrackSortMethod::Custom => PlaylistTrackSortMethod::Custom,
            PlaylistTrackSortMethod::TitleAsc => PlaylistTrackSortMethod::TitleDesc,
            PlaylistTrackSortMethod::TitleDesc => PlaylistTrackSortMethod::TitleAsc,
            PlaylistTrackSortMethod::ArtistAsc => PlaylistTrackSortMethod::ArtistDesc,
            PlaylistTrackSortMethod::ArtistDesc => PlaylistTrackSortMethod::ArtistAsc,
            PlaylistTrackSortMethod::AlbumAsc => PlaylistTrackSortMethod::AlbumDesc,
            PlaylistTrackSortMethod::AlbumDesc => PlaylistTrackSortMethod::AlbumAsc,
            PlaylistTrackSortMethod::DurationAsc => PlaylistTrackSortMethod::DurationDesc,
            PlaylistTrackSortMethod::DurationDesc => PlaylistTrackSortMethod::DurationAsc,
            PlaylistTrackSortMethod::RecentlyAdded => PlaylistTrackSortMethod::RecentlyAddedAsc,
            PlaylistTrackSortMethod::RecentlyAddedAsc => PlaylistTrackSortMethod::RecentlyAdded,
        }
    }

    fn is_custom_sort(&self) -> bool {
        matches!(self.sort_method, PlaylistTrackSortMethod::Custom)
    }

    /// 一次 `drag_move` 的共享收尾：边缘滚动、状态变化门控与一次合并的重绘。
    /// `drag_move` 以鼠标上报频率触发，无条件 notify 会让每次移动都重渲染整个视图，
    /// 所以只有滚动真的发生、或拖拽状态与 `before` 快照不同才通知。
    fn finish_drag_move(
        &mut self,
        before: (bool, Option<(usize, DropPosition)>),
        scrolled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if scrolled {
            // 有守卫，最多挂起一条帧链
            request_edge_scroll(
                self.drag_drop_manager.clone(),
                self.scroll_handle.clone().into(),
                window,
                cx,
            );
        }

        let changed = {
            let manager = self.drag_drop_manager.read(cx);
            scrolled || (manager.state.is_dragging, manager.state.drop_target) != before
        };
        if changed {
            cx.notify();
        }
    }

    fn resolve_target_position(
        &self,
        drop_target: Option<(usize, DropPosition)>,
        cx: &mut Context<Self>,
    ) -> Option<i64> {
        let playlist_track_ids = self.playlist_track_ids.clone();
        drop_target.and_then(|(target_index, position)| {
            if playlist_track_ids.is_empty() {
                return None;
            }
            if target_index < playlist_track_ids.len() {
                let target=entry_position(&playlist_track_ids[target_index],cx)?;
                Some(match position {
                    DropPosition::Before => target,
                    DropPosition::After => target + 1,
                })
            } else {
                Some(entry_position(playlist_track_ids.last()?,cx)?+1)
            }
        })
    }

    fn add_tracks_to_playlist(
        &mut self,
        track_ids: Vec<i64>,
        target_position: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        let playlist_id = self.playlist.id;
        let pool = cx.global::<Pool>().0.clone();
        let playlist_tracker = cx.global::<Models>().playlist_tracker.clone();

        cx.spawn(async move |_, cx| {
            // 一次批量调用完成追加与可选搬移（单事务），取代逐首
            // add_playlist_item + 逐首 move_playlist_item 的 N 次事务
            let task = meliora_core::RUNTIME.spawn(async move {
                db::add_playlist_items(&pool, playlist_id, &track_ids, target_position).await
            });

            match task.await {
                Ok(Ok(_)) => {}
                Ok(Err(err)) => {
                    error!("could not add tracks to playlist: {err:?}");
                    return;
                }
                Err(err) => {
                    error!("add tracks to playlist task panicked: {err:?}");
                    return;
                }
            }

            announce_playlist_update(&playlist_tracker, cx, playlist_id);
        })
        .detach();
    }
}

impl Render for PlaylistView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        check_drag_cancelled(self.drag_drop_manager.clone(), cx);

        let items_clone = self.playlist_track_ids.clone();
        let catalog_menu=self.catalog_menu.clone();
        let catalog_generation=self.load_generation;
        let views_model = self.views.clone();
        let render_counter = self.render_counter.clone();
        let pl_id = self.playlist.id;
        let playlist_name = self.playlist.name.0.clone();
        let scroll_handle = self.scroll_handle.clone();
        let drag_drop_manager = self.drag_drop_manager.clone();
        let list_id = self.list_id.clone();
        let prefetch_state = self.prefetch_state.clone();
        let track_row_cache = self.track_row_cache.clone();
        let item_count = items_clone.len();
        let playlist_id = self.playlist.id;
        let is_custom_sort = self.is_custom_sort();
        let current_sort = self.sort_method;
        let collection_summary = self.collection_summary.clone();

        if self.first_render {
            self.first_render = false;
            self.focus_handle.focus(window, cx);
        }

        if self.focus_subscriptions.is_empty() {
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
            self.focus_subscriptions.push(on_focus);
            self.focus_subscriptions.push(on_blur);
        }

        let theme = meliora_ui_core::canvas_background::theme(cx).clone();
        let full_width = crate::ui::util::full_width_enabled(cx);

        let (page_w, page_h) = self
            .measured_size
            .unwrap_or((FALLBACK_PAGE_WIDTH, FALLBACK_PAGE_HEIGHT));
        let header_metrics = compute_playlist_header_layout(page_w, page_h);
        let fallback_cover = self.cover_source;
        let album_labels = self.album_labels.clone();
        let table_layout = self.table_layout.clone();
        let table_metrics = *table_layout.read(cx);
        let row_height = table_metrics.row_height;
        let selected_item_id = self.selected_item_id.clone();
        let list_focused = self.list_focused.clone();
        let table_focus_handle = self.focus_handle.clone();
        let table_inset = table_inset_x(if full_width {
            page_w
        } else {
            page_w.min(TABLE_MAX_WIDTH)
        });

        let view_weak = cx.entity().downgrade();
        let pending_size = self.pending_measured_size.clone();
        let prev_size = self.measured_size;
        let bounds_probe = div().absolute().inset_0().child(
            canvas(
                |bounds, _, _| {
                    let width: f32 = bounds.size.width.into();
                    let height: f32 = bounds.size.height.into();
                    (width, height)
                },
                move |_, (width, height), _, cx| {
                    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
                        return;
                    }
                    let same_as_prev = prev_size.is_some_and(|(pw, ph)| {
                        (width - pw).abs() <= 0.5 && (height - ph).abs() <= 0.5
                    });
                    if same_as_prev {
                        return;
                    }
                    let same_as_pending = pending_size.get().is_some_and(|(pw, ph)| {
                        (width - pw).abs() <= 0.5 && (height - ph).abs() <= 0.5
                    });
                    if same_as_pending {
                        return;
                    }
                    pending_size.set(Some((width, height)));
                    let weak = view_weak.clone();
                    cx.defer(move |cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.apply_measured_size(width, height, cx);
                        });
                    });
                },
            )
            .size_full(),
        );

        let entity = cx.entity();
        let mut sort_dropdown = dropdown("playlist-sort-dropdown")
            .w(px(header_metrics.sort_dropdown_width))
            .flex_shrink_0()
            .selected(Self::base_sort(current_sort))
            .on_change(move |method: &PlaylistTrackSortMethod, _, cx| {
                entity.update(cx, |this, cx| {
                    this.update_sort_method(*method, cx);
                });
            });
        for method in BASE_SORT_METHODS {
            sort_dropdown = sort_dropdown.option(method, sort_method_label(method));
        }

        let sort_direction_button: Option<AnyElement> = (!is_custom_sort).then(|| {
            let is_desc = Self::is_descending(self.sort_method);
            button()
                .id("playlist-sort-direction-button")
                .size(ButtonSize::Large)
                .on_click(cx.listener(|this: &mut PlaylistView, _, _, cx| {
                    this.toggle_sort_order(cx);
                }))
                .child(
                    icon(if is_desc {
                        SORT_DESCENDING
                    } else {
                        SORT_ASCENDING
                    })
                    .text_color(theme.text_secondary)
                    .size(ICON_LG),
                )
                .tooltip(if is_desc {
                    build_tooltip(tr!("SORT_ASCENDING", "Sort Ascending"))
                } else {
                    build_tooltip(tr!("SORT_DESCENDING", "Sort Descending"))
                })
                .into_any_element()
        });

        let queue_provider: TrackListingProvider = {
            // 点击时按屏上快照建队列（所见即所得）：
            // 播放的顺序正是用户看到的顺序，而不是在
            // UI 线程 block_on 下重跑排序聚合查询。
            // PlaylistUpdated 时的 reload() 把快照的
            // 陈旧窗口压得很小；下面的阻塞兜底纯属防御
            // （空列表时按钮不带 on_click 渲染，无法触发）。
            let snapshot = items_clone.clone();
            Rc::new(move |cx| {
                let playlist_tracks = if snapshot.is_empty() {
                    cx.list_mixed_playlist_tracks_sorted(playlist_id, current_sort)
                        .unwrap_or_default()
                } else {
                    snapshot.clone()
                };

                mixed_queue(&playlist_tracks,cx).unwrap_or_default()
            })
        };

        let display_title: SharedString = if self.playlist.is_liked_songs() {
            tr!("LIKED_SONGS").into()
        } else {
            self.playlist.name.0.clone()
        };
        let is_system_playlist =
            self.playlist.is_liked_songs() || self.playlist.playlist_type == PlaylistType::System;

        let header = render_listenfree_playlist_header(
            PlaylistHeaderProps {
                playlist_id: self.playlist.id,
                title: display_title,
                subtitle: collection_summary,
                // Meliora SQLite playlist table has no play-count column; never fabricate one.
                play_count: None,
                cover_source: self.cover_source,
                catalog_cover_source: self.catalog_cover_source.clone(),
                is_system_playlist,
                track_count: item_count,
                page_width: page_w,
                page_height: page_h,
                queue_provider,
                sort_direction_button,
                sort_dropdown: sort_dropdown.into_any_element(),
            },
            &theme,
            window,
            cx,
        );

        let table_view_weak = cx.entity().downgrade();
        let pending_table_width = self.pending_table_width.clone();
        let prev_table_width = self.measured_table_width;
        let table_bounds_probe = div().absolute().inset_0().child(
            canvas(
                |bounds, _, _| {
                    let width: f32 = bounds.size.width.into();
                    width
                },
                move |_, width, _, cx| {
                    if !width.is_finite() || width <= 0.0 {
                        return;
                    }
                    let same_as_prev = prev_table_width.is_some_and(|pw| (width - pw).abs() <= 0.5);
                    if same_as_prev {
                        return;
                    }
                    let same_as_pending = pending_table_width
                        .get()
                        .is_some_and(|pw| (width - pw).abs() <= 0.5);
                    if same_as_pending {
                        return;
                    }
                    pending_table_width.set(Some(width));
                    let weak = table_view_weak.clone();
                    cx.defer(move |cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.apply_measured_table_width(width, cx);
                        });
                    });
                },
            )
            .size_full(),
        );

        let restore_scroll_probe = (self.pending_scroll_restore.is_some()
            && self.measured_table_width.is_some()
            && item_count > 0)
            .then(|| {
                let weak = cx.entity().downgrade();
                div().absolute().inset_0().child(
                    canvas(
                        |bounds, _, _| f32::from(bounds.size.height),
                        move |_, height, _, cx| {
                            if !height.is_finite() || height <= 0.0 {
                                return;
                            }
                            let weak = weak.clone();
                            cx.defer(move |cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    if let Some(y) = this.pending_scroll_restore.take() {
                                        let max = (this.table_layout.read(cx).row_height
                                            * this.playlist_track_ids.len() as f32
                                            - height)
                                            .max(0.0);
                                        this.scroll_handle.0.borrow().base_handle.set_offset(
                                            gpui::point(px(0.0), px(y.clamp(-max, 0.0))),
                                        );
                                        cx.notify();
                                    }
                                });
                            });
                        },
                    )
                    .size_full(),
                )
            });

        let header_sort_entity = cx.entity();
        let song_table_header =
            render_song_table_header(&table_metrics, current_sort, &theme, move |column, cx| {
                header_sort_entity.update(cx, |this, cx| {
                    this.cycle_table_sort_column(column, cx);
                });
            });

        div()
            .image_cache(meliora_cache(
                ("playlist", self.playlist.id as u64),
                100,
            ))
            .id("playlist-view")
            .relative()
            .track_focus(&self.focus_handle)
            .role(gpui::Role::Table)
            .key_context("Library")
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_action(move |_: &Export, _, cx| {
                if let Err(err) = export_playlist(cx, pl_id, &playlist_name) {
                    error!("Failed to export playlist: {}", err);
                }
            })
            .flex()
            .flex_col()
            .flex_shrink(1.0)
            .overflow_x_hidden()
            // QML header is positioned relative to the complete page.
            // Keep the inherited table-width preference on the table only.
            .h_full()
            .min_h(px(0.0))
            .child(bounds_probe)
            .child(
                div()
                    .flex()
                    .overflow_x_hidden()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex_col()
                    .w_full()
                    .child(header)
                    .child(
                        div()
                            .id("playlist-list-container")
                            .flex()
                            .flex_col()
                            .w_full()
                            .when(!full_width, capped_table_width)
                            .flex_1()
                            .min_h(px(0.0))
                            .mt(px(header_metrics.list_top_gap))
                            .px(px(table_inset))
                            .pb(px(TABLE_BOTTOM_MARGIN))
                            .child(
                                div()
                                    .id("playlist-song-table")
                                    .relative()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_h(px(0.0))
                                    .w_full()
                                    .overflow_x_hidden()
                                    .child(table_bounds_probe)
                                    .child(song_table_header)
                                    .child(
                                        div()
                                            .id("playlist-rows-viewport")
                                            .flex()
                                            .w_full()
                                            .flex_1()
                                            .min_h(px(0.0))
                                            .relative()
                            .on_drag_move::<TrackDragData>(cx.listener(
                                move |this: &mut PlaylistView,
                                      event: &DragMoveEvent<TrackDragData>,
                                      window,
                                      cx| {
                                    let before = {
                                        let manager = this.drag_drop_manager.read(cx);
                                        (manager.state.is_dragging, manager.state.drop_target)
                                    };
                                    let scroll_handle: ScrollableHandle =
                                        this.scroll_handle.clone().into();

                                    let reduced_motion = reduced_motion_enabled(cx);
                                    let scrolled = handle_track_drag_move(
                                        this.drag_drop_manager.clone(),
                                        scroll_handle,
                                        event,
                                        item_count,
                                        cx,
                                        reduced_motion,
                                    );

                                    this.finish_drag_move(before, scrolled, window, cx);
                                },
                            ))
                            .on_drag_move::<AlbumDragData>(cx.listener(
                                move |this: &mut PlaylistView,
                                      event: &DragMoveEvent<AlbumDragData>,
                                      window,
                                      cx| {
                                    let before = {
                                        let manager = this.drag_drop_manager.read(cx);
                                        (manager.state.is_dragging, manager.state.drop_target)
                                    };
                                    let scroll_handle: ScrollableHandle =
                                        this.scroll_handle.clone().into();
                                    let mouse_pos = event.event.position;
                                    let container_bounds = event.bounds;

                                    let reduced_motion = reduced_motion_enabled(cx);
                                    let scrolled = handle_external_drag_move(
                                        this.drag_drop_manager.clone(),
                                        scroll_handle,
                                        mouse_pos,
                                        container_bounds,
                                        item_count,
                                        cx,
                                        reduced_motion,
                                    );

                                    this.finish_drag_move(before, scrolled, window, cx);
                                },
                            ))
                            .on_drag_move::<catalog_row::CatalogPlaylistDrag>(cx.listener(
                                move |this,event:&DragMoveEvent<catalog_row::CatalogPlaylistDrag>,window,cx|{
                                    let before={let m=this.drag_drop_manager.read(cx);(m.state.is_dragging,m.state.drop_target)};
                                    let reduced_motion=reduced_motion_enabled(cx);
                                    let scrolled=handle_external_drag_move(this.drag_drop_manager.clone(),this.scroll_handle.clone().into(),
                                        event.event.position,event.bounds,item_count,cx,reduced_motion);
                                    let drag=event.drag(cx);
                                    let internal=(drag.playlist_id==this.playlist.id && this.is_custom_sort()).then_some(drag.source_index);
                                    if let Some(index)=internal {
                                        this.drag_drop_manager.update(cx,|m,_|m.state.dragging_indices=vec![index]);
                                    }
                                    this.finish_drag_move(before,scrolled,window,cx);
                                }
                            ))
                            .on_drop(cx.listener(
                                move |this:&mut PlaylistView,drag:&catalog_row::CatalogPlaylistDrag,_,cx|{
                                    let target=this.drag_drop_manager.read(cx).state.drop_target;
                                    this.drag_drop_manager.update(cx,|m,_|m.state.end_drag());
                                    let pool=cx.global::<Pool>().0.clone();
                                    let tracker=cx.global::<Models>().playlist_tracker.clone();
                                    let playlist_id=this.playlist.id;
                                    let track=drag.track.clone();
                                    let id=drag.item_id;
                                    let internal=drag.playlist_id==playlist_id;
                                    let position=if internal{
                                        if !this.is_custom_sort() || !matches!(this.playlist_track_ids.get(drag.source_index),
                                            Some(MixedPlaylistRow::Catalog(row)) if row.id==id){cx.notify();return;}
                                        let Some((idx,pos))=target else{cx.notify();return;};
                                        let destination=crate::ui::components::drag_drop::calculate_move_target(drag.source_index,idx,pos);
                                        if destination==drag.source_index{cx.notify();return;}
                                        this.playlist_track_ids.get(destination).and_then(|row|entry_position(row,cx))
                                    } else if this.is_custom_sort(){this.resolve_target_position(target,cx)} else {None};
                                    if internal && position.is_none(){cx.notify();return;}
                                    cx.spawn(async move|_,cx|{
                                        let task=meliora_core::RUNTIME.spawn(async move{
                                            if internal{mixed_playlist::move_online(&pool,playlist_id,id,position.unwrap()).await.map(|_|true)}
                                            else{mixed_playlist::add_at(&pool,playlist_id,track,position).await}
                                        });
                                        match task.await{
                                            Ok(Ok(true))=>announce_playlist_update(&tracker,cx,playlist_id),
                                            Ok(Ok(false))=>{},
                                            err=>tracing::warn!(?err,"mixed playlist drop failed"),
                                        }
                                    }).detach();
                                    cx.notify();
                                }
                            ))
                            .on_drop(cx.listener(
                                move |this: &mut PlaylistView, drag_data: &TrackDragData, _, cx| {
                                    let is_internal = drag_data
                                        .source_list_id
                                        .as_ref()
                                        .is_some_and(|id| *id == this.list_id);

                                    if is_internal && this.is_custom_sort() {
                                        let playlist_track_ids = this.playlist_track_ids.clone();
                                        let playlist_id = this.playlist.id;

                                        handle_track_drop(
                                            this.drag_drop_manager.clone(),
                                            drag_data,
                                            cx,
                                            |from_idx, to_idx, cx| {
                                                // 拖拽起点到落点之间列表可能已 reload
                                                // （异步 PlaylistUpdated）：陈旧的源索
                                                // 引在这里绝不能 panic。
                                                let Some(source_row) =
                                                    playlist_track_ids.get(from_idx).and_then(MixedPlaylistRow::local)
                                                else {
                                                    return;
                                                };
                                                // 契约 4 的歌单侧落地：from_idx 是拖拽
                                                // 开始冻结的索引，reload 后当下该索引
                                                // 处的行可能已换人——载荷里的 track_id
                                                // 是拖拽开始冻结的身份，与当下行不符就
                                                // 取消本次移动（取消而非混算坐标，与队
                                                // 列 InternalDragLedger 同语义）。
                                                if let Some(frozen_track_id) =
                                                    drag_data.track_id
                                                    && frozen_track_id != source_row.track_id
                                                {
                                                    tracing::debug!(
                                                        frozen_track_id,
                                                        found_track_id = source_row.track_id,
                                                        "playlist drag cancelled: row at source index changed mid-drag"
                                                    );
                                                    return;
                                                }
                                                let item_id = source_row.playlist_item_id;

                                                let new_position=if let Some(target)=playlist_track_ids.get(to_idx){
                                                    entry_position(target,cx)
                                                }else{
                                                    playlist_track_ids.last().and_then(|row|entry_position(row,cx)).map(|p|p+1)
                                                };
                                                let Some(new_position)=new_position else{return;};

                                                if let Err(e) = cx.move_playlist_item(item_id, new_position)
                                                {
                                                    error!("Failed to move playlist item: {}", e);
                                                    return;
                                                }

                                                let tracker =
                                                    cx.global::<Models>().playlist_tracker.clone();
                                                announce_playlist_update(&tracker, cx, playlist_id);
                                            },
                                        );
                                    } else if let Some(track_id) = drag_data.track_id {
                                        let drop_target = this.drag_drop_manager.read(cx).state.drop_target;
                                        let target_position = this.resolve_target_position(drop_target, cx);
                                        this.add_tracks_to_playlist(vec![track_id], target_position, cx);
                                        this.drag_drop_manager.update(cx, |m, _| m.state.end_drag());
                                    } else {
                                        this.drag_drop_manager.update(cx, |m, _| m.state.end_drag());
                                    }
                                    cx.notify();
                                },
                            ))
                            .on_drop(cx.listener(
                                move |this: &mut PlaylistView, drag_data: &AlbumDragData, _, cx| {
                                    let drop_target = this.drag_drop_manager.read(cx).state.drop_target;
                                    let target_position = this.resolve_target_position(drop_target, cx);

                                    if let Ok(tracks) = cx.list_tracks_in_album(drag_data.album_id) {
                                        let track_ids: Vec<i64> = tracks.iter().map(|t| t.id).collect();
                                        this.add_tracks_to_playlist(track_ids, target_position, cx);
                                    }

                                    this.drag_drop_manager.update(cx, |m, _| m.state.end_drag());
                                    cx.notify();
                                },
                            ))
                            .child(
                                uniform_list("playlist-list", items_clone.len(), move |range, _, cx| {
                                    let start = range.start;
                                    let is_templ_render = range.start == 0 && range.end == 1;
                                    let center = start + (range.end - range.start) / 2;

                                    // 让行预取保持在可见窗口前一个带宽，新行即可命中行缓存
                                    schedule_row_prefetch(
                                        &prefetch_state,
                                        &track_row_cache,
                                        &items_clone,
                                        center,
                                        cx,
                                    );

                                    // 每次窗口重建只做一次 prune（与
                                    // `ui/components/table.rs` 的 `render` 同一
                                    // 修法）：逐行调用是 O(可见行数×缓存键数) 的键迭代，
                                    // 且每次调用各自分配 `to_remove` Vec。
                                    if !is_templ_render {
                                        prune_views(&views_model, &render_counter, center, cx);
                                    }

                                    let items = &items_clone[range];

                                    items
                                        .iter()
                                        .enumerate()
                                        .map(|(idx, item)| {
                                            let idx = idx + start;

                                            let drag_drop_manager = drag_drop_manager.clone();
                                            let list_id = list_id.clone();
                                            let track_row_cache = track_row_cache.clone();
                                            let row_queue_snapshot = items_clone.clone();
                                            let row_album_labels = album_labels.clone();
                                            let table_layout = table_layout.clone();
                                            let selected_item_id = selected_item_id.clone();
                                            let list_focused = list_focused.clone();
                                            let table_focus_handle = table_focus_handle.clone();
                                            let Some(item)=item.local() else {
                                                let MixedPlaylistRow::Catalog(remote)=item else{unreachable!()};
                                                return div().h(px(row_height)).child(catalog_row::render(
                                                    cx,remote.clone(),idx,pl_id,row_queue_snapshot,
                                                    table_layout,selected_item_id,list_focused,table_focus_handle,catalog_menu.clone(),catalog_generation,drag_drop_manager.clone(),
                                                )).into_any_element();
                                            };
                                            let playlist_item_id = item.playlist_item_id;
                                            let track_id = item.track_id;

                                            div().h(px(row_height)).child(
                                                create_or_retrieve_view(
                                                    &views_model,
                                                    idx,
                                                    move |cx| {
                                                        let make_row = |cx: &mut App,
                                                                        track: Track,
                                                                        row_fallback: Option<PlaylistCoverSource>| {
                                                            let album_label = track.album_id.and_then(|id| row_album_labels.get(&id)).cloned();
                                                            PlaylistSongRow::new(
                                                                cx,
                                                                track,
                                                                idx,
                                                                pl_id,
                                                                playlist_item_id,
                                                                row_fallback,
                                                                album_label,
                                                                row_queue_snapshot,
                                                                table_layout,
                                                                selected_item_id,
                                                                list_focused,
                                                                table_focus_handle,
                                                                drag_drop_manager.clone(),
                                                                list_id.clone(),
                                                                is_custom_sort,
                                                            )
                                                        };

                                                        // 先查预取行：命中就避免下面的 UI 线程
                                                        // `block_on`（超出 keep-around 带的每个
                                                        // 新建行都要付一次）
                                                        let track = match prefetched_track(
                                                            &track_row_cache,
                                                            track_id,
                                                        ) {
                                                            Some(track) => track,
                                                            None => {
                                                                match cx.get_track_by_id(track_id) {
                                                                    Ok(track) => {
                                                                        // 把兜底查询的结果也写入缓存，
                                                                        // 于是重新进入的行命中缓存，
                                                                        // 不再重跑那个阻塞查询
                                                                        insert_prefetched_current(
                                                                            &track_row_cache,
                                                                            track.clone(),
                                                                        );
                                                                        track
                                                                    }
                                                                    // 曲目在歌单快照与本视图构造之间
                                                                    // 从库里消失了：渲染一个等高的空
                                                                    // 占位行，而不是 panic。
                                                                    Err(_) => {
                                                                        return make_row(
                                                                            cx,
                                                                            Track {
                                                                                id: 0,
                                                                                title: DBString::default(),
                                                                                album_id: None,
                                                                                track_number: None,
                                                                                disc_number: None,
                                                                                duration: 0,
                                                                                location: std::path::PathBuf::new(),
                                                                                artist_names: None,
                                                                                disc_subtitle: None,
                                                                            },
                                                                            None,
                                                                        );
                                                                    }
                                                                }
                                                            }
                                                        };

                                                        make_row(
                                                            cx,
                                                            (*track).clone(),
                                                            fallback_cover,
                                                        )
                                                    },
                                                    cx,
                                                ),
                                            ).into_any_element()
                                        })
                                        .collect()
                                })
                                .w_full()
                                .h_full()
                                .flex()
                                .flex_col()
                                .track_scroll(&scroll_handle),
                            )
                            .when_some(restore_scroll_probe, |this, probe| this.child(probe))
                            .child(
                                floating_scrollbar("playlist", scroll_handle)
                                    .right(px(4.0)),
                            ),
                                    ),
                            ),
                    ),
            )
            .child(catalog_row::overlay(&self.catalog_menu))
    }
}

pub(crate) fn mixed_item(row:&MixedPlaylistRow,cx:&App)->Option<QueueItemData>{
    match row {
        MixedPlaylistRow::Local{row,..}=>Some(QueueItemData::new(row.location.clone().into(),Some(row.track_id),(row.album_id>0).then_some(row.album_id))),
        MixedPlaylistRow::Catalog(_row)=>{
            #[cfg(feature="online_sources")]{return crate::ui::library::mixed_catalog::queue_item(row,cx);}
            #[cfg(not(feature="online_sources"))]{let _=cx;None}
        }
    }
}
pub(crate) fn mixed_queue(rows:&[MixedPlaylistRow],cx:&App)->Option<Vec<QueueItemData>>{
    #[cfg(feature="online_sources")]
    let items:Option<Vec<_>>={
        use crate::ui::library::mixed_catalog::{self,CatalogPlaybackAuthority};
        let mut authority=std::collections::HashMap::new();
        rows.iter().map(|row|match row {
            MixedPlaylistRow::Local{..}=>mixed_item(row,cx),
            MixedPlaylistRow::Catalog(row)=>{
                let catalog=mixed_catalog::to_catalog(&row.track)?;
                authority.entry(catalog.provider)
                    .or_insert_with(||CatalogPlaybackAuthority::for_play(catalog.provider,cx))
                    .as_ref()?.queue_item(&catalog)
            }
        }).collect()
    };
    #[cfg(not(feature="online_sources"))]
    let items:Option<Vec<_>>=rows.iter().map(|r|mixed_item(r,cx)).collect();
    if items.is_none() {
        let zh=cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.language.starts_with("zh");
        meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
            (if zh{"歌单含尚未获得播放授权的在线曲目，未更改队列。"}else{"Playlist contains online tracks without current playback authorization; queue unchanged."}).into()));
    }
    items
}
fn entry_position(row:&MixedPlaylistRow,cx:&App)->Option<i64>{
    match row{
        MixedPlaylistRow::Local{row,..}=>cx.get_playlist_item(row.playlist_item_id).ok().map(|r|r.position),
        MixedPlaylistRow::Catalog(row)=>Some(row.position),
    }
}

/// `None` = 查询失败（DB 错误），调用方按「失败保留旧快照」惯例处理——
/// 绝不能把 Err 吞成空表再去替换队列（bd71f6e0ec 同型：静默清空队列）。
pub fn find_playlist_tracks(cx: &mut App, playlist_id: i64) -> Option<Vec<QueueItemData>> {
    match cx.list_mixed_playlist_tracks_sorted(playlist_id,PlaylistTrackSortMethod::Custom) {
        Ok(rows) => mixed_queue(&rows,cx),
        Err(err) => {
            tracing::warn!("playlist {playlist_id}: could not load tracks: {err}");
            None
        }
    }
}
