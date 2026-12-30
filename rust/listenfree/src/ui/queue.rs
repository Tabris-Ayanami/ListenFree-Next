#[path = "queue/listenfree_queue_layout.rs"]
pub(crate) mod listenfree_queue_layout;

use self::listenfree_queue_layout::{QueueClickAction, QueueDurationSummary, QueueLayoutMode};
use crate::ui::design::ICON_SM;
use crate::ui::{
    availability::is_track_path_available,
    components::{
        context::context,
        drag_drop::{
            AlbumDragData, DragDropItemState, DragDropListConfig, DragDropListManager, DragPreview,
            DropIndicator, DropPosition, TrackDragData, calculate_move_target,
            check_drag_cancelled, handle_external_drag_move, handle_track_drag_move,
            handle_track_drop_multi, request_edge_scroll,
        },
        icons::{
            CROSS, DISC, FOLDER_SEARCH, HEART, HEART_FILLED, MUSIC, PLAY, PLAYLIST_ADD, STAR,
            STAR_FILLED, USERS, icon,
        },
        managed_image::{ManagedImageKey, managed_image},
        menu::{menu, menu_item, menu_separator},
        scrollbar::{ScrollableHandle, floating_scrollbar},
        tooltip::build_tooltip,
    },
    library::{
        ViewSwitchMessage, add_to_playlist::open_add_to_playlist,
        context_menus::navigate_to_artists,
    },
    library_access::LibraryAccess,
    queue_metadata,
};
use cntp_i18n::{tr, trn};
use gpui::*;
use meliora_core::sync::RecoveredRwLock;
use meliora_core::toasts::{Toast, emit_toast};
use meliora_library::{Pool, db};
use meliora_playback::{interface::PlaybackInterface, queue::QueueItemData, thread::PlaybackState};
use meliora_settings::SettingsGlobal;
use prelude::FluentBuilder;
use rustc_hash::{FxHashMap, FxHashSet};
use std::{
    cell::Cell,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tracing::{debug, error};

use super::{
    models::{
        HasLikedState, Models, PlaybackInfo, is_song_liked, subscribe_liked_updates,
        toggle_album_like, toggle_like,
    },
    scroll_follow::SmoothScrollFollow,
    theme::Theme,
    util::{VIEW_KEEP_AROUND, create_or_retrieve_view, reduced_motion_enabled},
};

/// 队列拖放操作的列表标识符
const QUEUE_LIST_ID: &str = "queue";
/// 每个队列槽位的像素高度（固定步长，供 uniform_list / 拖放命中 / 滚动定位共用）。
const QUEUE_ITEM_HEIGHT: f32 = listenfree_queue_layout::QUEUE_SLOT_HEIGHT;
/// 队列自动跟随动画的时长。
const QUEUE_FOLLOW_ANIMATION_DURATION: Duration = Duration::from_millis(180);
/// 正在播放三段跳动电平的共享时间零点（单调时钟，只在实际播放且非减动效时采样）。
static PLAYING_BARS_EPOCH: OnceLock<Instant> = OnceLock::new();

/// 三段相位错开的平滑正弦波高度（px），严格落在 `[4.5, 15.5]` 区间内。
fn playing_bar_heights(elapsed_secs: f32) -> [f32; 3] {
    const MIN_H: f32 = 4.5;
    const MAX_H: f32 = 15.5;
    const SPAN: f32 = MAX_H - MIN_H;
    let wave =
        |freq: f32, phase: f32| MIN_H + SPAN * (0.5 + 0.5 * (elapsed_secs * freq + phase).sin());
    [wave(6.2, 0.0), wave(7.6, 2.1), wave(5.4, 4.2)]
}

/// GPUI rounds absolute lengths before flex layout. Continue sampling the
/// original animation at the window's cadence but only dirty the row when
/// the three layout heights change. Other invalidations still draw live values.
#[derive(Default)]
struct PlayingBars {
    painted: Option<[Pixels; 3]>,
    scheduled: bool,
}

impl PlayingBars {
    fn sample() -> [f32; 3] {
        let epoch = PLAYING_BARS_EPOCH.get_or_init(Instant::now);
        playing_bar_heights(epoch.elapsed().as_secs_f32())
    }

    fn layout(heights: [f32; 3], window: &Window) -> [Pixels; 3] {
        heights.map(|height| window.pixel_snap(px(height)))
    }

    fn needs_paint(&mut self, next: [Pixels; 3]) -> bool {
        if self.painted.is_some_and(|painted| painted != next) {
            self.painted = None;
            return true;
        }
        false
    }

    fn schedule(&mut self, window: &mut Window, cx: &Context<QueueItem>) {
        if self.scheduled {
            return;
        }
        self.scheduled = true;
        cx.on_next_animation_frame(window, |row, window, cx| {
            row.bars.scheduled = false;
            if row.bars.needs_paint(Self::layout(Self::sample(), window)) {
                // Only another visible render rearms after a changed sample.
                cx.notify();
            } else if row.bars.painted.is_some() {
                row.bars.schedule(window, cx);
            }
        });
    }
}

/// Dedicated dark Apple Liquid Glass theme used by `Queue` and `QueueItem`
/// when rendered inside Now Playing / Immersive Mode, so the queue drawer
/// never flashes light-mode white surfaces over the dark immersive canvas.
fn immersive_glass_queue_theme(base: &Theme) -> Theme {
    let mut theme = base.clone();
    theme.background_primary = rgba(0x12_18_22_ff);
    theme.background_secondary = rgba(0x16_1d_28_d8);
    theme.background_tertiary = rgba(0xff_ff_ff_16);
    theme.border_color = rgba(0xff_ff_ff_1f);
    theme.text = rgb(0xf4_f7_fc);
    theme.text_secondary = rgba(0xd4_df_ee_b8);
    theme.text_disabled = rgba(0xb4_c2_d6_5c);
    theme.text_link = rgb(0x98_c4_ff);
    theme.button_primary = rgba(0x7c_b2_ff_cc);
    theme.button_primary_hover = rgba(0x94_c2_ff_e0);
    theme.button_primary_active = rgba(0x6a_a2_f5_f0);
    theme.button_primary_text = rgb(0x0b_12_20);
    theme.queue_item_current = rgba(0xff_ff_ff_1e);
    theme.queue_item_hover = rgba(0xff_ff_ff_12);
    theme.queue_item_active = rgba(0xff_ff_ff_22);
    theme.queue_item_selected = rgba(0x88_bc_ff_2e);
    theme.nav_button_hover = rgba(0xff_ff_ff_1c);
    theme.nav_button_active = rgba(0xff_ff_ff_2a);
    theme.album_art_background = rgba(0xff_ff_ff_18);
    theme
}

fn queue_effective_theme(immersive_overlay: bool, cx: &App) -> Theme {
    if immersive_overlay {
        immersive_glass_queue_theme(cx.global::<Theme>())
    } else {
        meliora_ui_core::canvas_background::glass_theme(cx).clone()
    }
}

/// 队列共享的选中状态。
pub struct QueueSelection {
    selected: FxHashSet<usize>,
    /// `selected` 的有序快照，每次变更都维护，渲染路径可直接借用，
    /// 不必每帧每行再分配并排序。
    sorted: Vec<usize>,
    /// `resync_sorted` 每次变更都自增。让渲染路径的消费者（每行拖拽
    /// 同伴缓存）用选中版本号作缓存键，而不必每帧重新推导；某次变更
    /// 即使集合不变也只导致一次无害的缓存重建。
    epoch: u64,
    anchor: Option<usize>,
}

impl QueueSelection {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self {
            selected: FxHashSet::default(),
            sorted: Vec::new(),
            epoch: 0,
            anchor: None,
        })
    }

    pub fn contains(&self, index: usize) -> bool {
        self.selected.contains(&index)
    }

    pub fn is_multi(&self) -> bool {
        self.selected.len() > 1
    }

    /// 选中版本：任何变更器运行都会变化（它们全部汇入 `resync_sorted`），
    /// 即便结果集合完全相同。
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn indices(&self) -> Vec<usize> {
        self.sorted.clone()
    }

    /// 借用式有序快照；渲染路径的消费者用它彻底跳过每帧分配。
    pub fn sorted(&self) -> &[usize] {
        &self.sorted
    }

    /// 变更后重建有序快照。选中变化是用户操作频率，这里的开销无关紧要。
    /// 所有变更器都经过本方法，使其成为每行拖拽缓存所依赖 epoch 的唯一
    /// 自增点。
    fn resync_sorted(&mut self) {
        self.sorted.clear();
        self.sorted.extend(self.selected.iter().copied());
        self.sorted.sort_unstable();
        self.epoch = self.epoch.wrapping_add(1);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.selected.clear();
        self.resync_sorted();
        self.anchor = None;
        cx.notify();
    }

    /// 普通点击：清空选中，只选中这一项。
    pub fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selected.clear();
        self.selected.insert(index);
        self.resync_sorted();
        self.anchor = Some(index);
        cx.notify();
    }

    /// Ctrl/Cmd+点击：在选中集里切换这一项。
    pub fn ctrl_toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.selected.contains(&index) {
            self.selected.remove(&index);
            if self.anchor == Some(index) {
                self.anchor = self.selected.iter().copied().next();
            }
        } else {
            self.selected.insert(index);
            self.anchor = Some(index);
        }
        self.resync_sorted();
        cx.notify();
    }

    /// Shift+点击：选中从锚点到这一项的区间。
    /// 替换此前的任何区间选择；没有锚点时用 `current_position`
    /// （正在播放的曲目）作为锚点。
    pub fn shift_range(
        &mut self,
        index: usize,
        current_position: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let anchor = self.anchor.or(current_position).unwrap_or(index);
        self.anchor = Some(anchor);
        self.selected.clear();
        let start = anchor.min(index);
        let end = anchor.max(index);
        self.selected.extend(start..=end);
        self.resync_sorted();
        cx.notify();
    }
}

/// [`QueueItem`] 的多选拖拽同伴缓存：有序选中集减去本行，键为（选中 epoch，
/// 本行索引）。
///
/// `QueueSelection::sorted()` 已是每次变更都维护的快照，因此残留的每帧重算
/// 只剩喂给拖拽负载的那次 filter+collect `Vec`；负载的 `additional_indices`
/// 是 `Arc<[usize]>`，本缓存把那次每帧分配变成一次引用计数自增。
///
/// `uids` 与 `indices` 同帧捕获、一一对应：拖拽负载的 source/additional 索引
/// 冻结在拖拽开始那一帧，投放时要靠这份同帧的 uid 指纹才能把"当时被拖的是
/// 哪几行"重解析为当前索引（见 [`InternalDragLedger`]）。
struct DragOthers {
    /// 选中 epoch：任何选中变更（含队列内容变化引发的清空，见 Queue 观察
    /// 者）都自增，让坐标与指纹整组重建，绝不半新半旧。
    epoch: u64,
    idx: usize,
    /// 喂给负载 `additional_indices` 的索引快照。
    indices: Arc<[usize]>,
    /// 同伴槽位在捕获时刻的 `QueueItemData::uid`。
    uids: Arc<[u64]>,
}

pub struct QueueItem {
    item: QueueItemData,
    current: usize,
    /// 本行上次重绘时的选中状态：selection 观察者只在该状态真的翻转时 notify。
    was_selected: bool,
    idx: usize,
    drag_drop_manager: Entity<DragDropListManager>,
    scroll_handle: UniformListScrollHandle,
    selection: Entity<QueueSelection>,
    /// 队列内重排拖拽的指纹账本（与列表共享同一实体）：拖拽开始时把本行
    /// 负载的坐标与槽位 uid 指纹记入账本，投放回调对账重验。
    drag_ledger: Entity<InternalDragLedger>,
    /// 面板响应式布局模式（窄/紧凑/宽），仅在影响行结构的断点翻转时 notify。
    last_layout_mode: QueueLayoutMode,
    /// 行悬停态：用于将 `#` 序号切换为独立播放按钮并显示悬停操作槽。
    is_hovered: bool,
    track_id: Option<i64>,
    is_liked: Option<i64>,
    /// 来自 `Models::album_cache`（或一次异步库读取）的专辑名；render 热路径零 DB/文件 I/O。
    album_name: Option<SharedString>,
    /// 在视图构造时算一次即可：每帧对每条可见行做 `path.exists()` stat
    /// 开销太大。
    is_available: bool,
    /// 格式化后的时长文本，仅在条目时长变化时重建。
    duration_text: Option<SharedString>,
    cached_duration: Option<i64>,
    bars: PlayingBars,
    /// 缓存的拖拽负载基底，仅在该行显示名变化（元数据加载）时重建。
    /// 每帧只克隆它并重新盖上实时索引与选中状态，不再重新分配路径与名称。
    drag_base: Option<(SharedString, TrackDragData)>,
    /// 缓存的多选拖拽同伴（内容见 [`DragOthers`]）。
    drag_others: Option<DragOthers>,
}

impl HasLikedState for QueueItem {
    fn is_liked(&self) -> Option<i64> {
        self.is_liked
    }
    fn set_liked(&mut self, item_id: Option<i64>) {
        self.is_liked = item_id;
    }
}

impl QueueItem {
    // 模块内私有：签名携带本模块私有的 `InternalDragLedger`，公开到
    // `pub(in crate::ui)` 会触发 private_interfaces；唯一调用点在下方
    // 列表渲染处（同模块）。
    #[allow(clippy::too_many_arguments)]
    fn new(
        cx: &mut App,
        item: QueueItemData,
        idx: usize,
        drag_drop_manager: Entity<DragDropListManager>,
        scroll_handle: UniformListScrollHandle,
        selection: Entity<QueueSelection>,
        drag_ledger: Entity<InternalDragLedger>,
        layout_mode: Entity<QueueLayoutMode>,
    ) -> Entity<Self> {
        cx.new(move |cx| {
            cx.on_release(|m: &mut QueueItem, cx| {
                queue_metadata::queue_drop_data(cx, &m.item);
            })
            .detach();

            let queue = cx.global::<Models>().queue.clone();
            cx.observe(&queue, |this: &mut QueueItem, queue, cx| {
                let position = queue.read(cx).position;
                // 行级精准守卫：只有本行「是否当前曲目」翻转才重绘（本行槽位
                // 与前后 position 比较）。旧写法缓存全局 position 再整体比较
                // !=，position 一变所有活行都满足条件而全量 notify（扇出 =
                // 活行数），与注释宣称的高亮移动精度不符——2026-11-08 改为
                // 谓词翻转判定，切歌的重绘从 ~viewport 行降到高亮移出的 2 行。
                // 播放态半边谓词由下方 playback_state 观察者覆盖；内容-only
                // 通知（position 不动）在此依旧零重绘。
                let was_current = this.current == this.idx;
                let is_current_now = position == this.idx;
                this.current = position;
                if was_current != is_current_now {
                    cx.notify();
                }
            })
            .detach();

            // 播放态镜像也要驱动行重绘：render 的 is_current 守卫读它，而
            // 停止/恢复不必然伴随 position 变化（thread.rs 的 stop() 只发
            // StateChanged，不发 QueuePositionChanged），只观察队列实体会让
            // 高亮在 Stopped↔Playing 转换上滞后到下一次队列通知。状态转换
            // 是用户操作频率，行数有界（虚拟化），扇出可忽略。
            let playback_state = cx.global::<PlaybackInfo>().playback_state.clone();
            cx.observe(&playback_state, |_, _, cx| {
                cx.notify();
            })
            .detach();

            let track_id = item.get_db_id();
            let album_id = item.get_db_album_id();
            // 元数据住在 ui 侧旁表，以条目的 uid 为键（加载器与恢复分支同旧槽位）
            let data = queue_metadata::queue_ui_data(cx, &item);
            // 每个行视图生命周期只做一次 stat，而不是每帧一次
            let is_available = is_track_path_available(item.get_path());

            cx.observe(&data, |_, _, cx| {
                cx.notify();
            })
            .detach();

            // 与上面 position 观察者同一套值守卫：一次选中变更只影响旧/新两行，
            // 没有它时每个 keep-around 行都会跟着重绘（O(n) 扇出）。
            cx.observe(&selection, |this: &mut QueueItem, selection, cx| {
                let selected = selection.read(cx).contains(this.idx);
                if selected != this.was_selected {
                    this.was_selected = selected;
                    cx.notify();
                }
            })
            .detach();

            let last_layout_mode = *layout_mode.read(cx);
            cx.observe(&layout_mode, |this: &mut QueueItem, mode, cx| {
                let next = *mode.read(cx);
                if next.compact_rows != this.last_layout_mode.compact_rows
                    || next.narrow_panel != this.last_layout_mode.narrow_panel
                {
                    this.last_layout_mode = next;
                    cx.notify();
                }
            })
            .detach();

            // 仅在构造时读取一次纯内存缓存；未命中时派发单次异步库查询，
            // 不在 render 热路径做 DB 或文件 I/O。
            let album_cache = cx.global::<Models>().album_cache.clone();
            let (album_name, cache_has_entry) = match album_id {
                Some(aid) => {
                    let cache = album_cache.read(cx);
                    match cache.get(&aid) {
                        Some(album) => {
                            let title =
                                (!album.title.0.trim().is_empty()).then(|| album.title.0.clone());
                            (title, true)
                        }
                        None => (None, false),
                    }
                }
                None => (None, true),
            };
            if let Some(aid) = album_id
                && !cache_has_entry
            {
                let pool = cx.global::<Pool>().0.clone();
                cx.spawn(async move |this, cx| {
                    let Ok(Ok(album)) = meliora_core::RUNTIME
                        .spawn(async move { db::get_album_by_id(&pool, aid).await })
                        .await
                    else {
                        return;
                    };
                    let title = (!album.title.0.trim().is_empty()).then(|| album.title.0.clone());
                    let _ = this.update(cx, |item, cx| {
                        let cache = cx.global::<Models>().album_cache.clone();
                        cache.update(cx, |map, _| {
                            map.entry(aid).or_insert_with(|| album.clone());
                        });
                        if item.album_name != title {
                            item.album_name = title;
                            cx.notify();
                        }
                    });
                })
                .detach();
            }

            // 纯缓存读取、零 IO：liked-id 集合在每次收藏歌单变化时重载，
            // 且 is_song_liked 给出的正是每行存储的曲目 id 约定
            // （见 HasLikedState / is_song_liked）。
            let is_liked = track_id.and_then(|id| is_song_liked(cx, id));

            subscribe_liked_updates(cx, |this: &QueueItem| this.track_id);

            let was_selected = selection.read(cx).contains(idx);
            Self {
                item,
                idx,
                current: queue.read(cx).position,
                was_selected,
                drag_drop_manager,
                scroll_handle,
                selection,
                drag_ledger,
                last_layout_mode,
                is_hovered: false,
                track_id,
                is_liked,
                album_name,
                is_available,
                duration_text: None,
                cached_duration: None,
                bars: PlayingBars::default(),
                drag_base: None,
                drag_others: None,
            }
        })
    }

    /// 行被缓存后，槽位号只在这里变：点击处理与高亮都读 `idx`，不 notify
    /// 就会继续作用于旧槽位（重排/滚动后点错曲目）。
    pub fn update_idx(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.idx != idx {
            self.idx = idx;
            // 缓存行被复用到新槽位：守卫基线必须按新 idx 重算，否则下一次
            // 选中变更会拿旧槽位的选中态比较，漏掉本行应有的重绘。
            self.was_selected = self.selection.read(cx).contains(idx);
            cx.notify();
        }
    }
}

impl Render for QueueItem {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::QueueRow);
        self.bars.painted = None;
        let album_id = self.item.get_db_album_id();
        let track_id = self.item.get_db_id();
        let item_uid = self.item.uid();
        let data_entity = queue_metadata::queue_ui_data(cx, &self.item);
        let ui_data = data_entity.read(cx);
        let metrics = listenfree_queue_layout::compute_row_metrics(self.last_layout_mode);
        let immersive_overlay = *cx.global::<Models>().immersive.read(cx);
        let theme = queue_effective_theme(immersive_overlay, cx);
        let is_available = self.is_available;
        let is_selected = self.selection.read(cx).contains(self.idx);
        let is_hovered = self.is_hovered;

        if let Some(item) = ui_data.as_ref() {
            // 仅在条目时长变化时重建时长文本。
            let duration_text = if self.cached_duration == item.duration {
                self.duration_text.clone()
            } else {
                let text = item
                    .duration
                    .map(|d| SharedString::from(crate::ui::util::format_duration_compact(d)));
                self.cached_duration = item.duration;
                self.duration_text = text.clone();
                text
            };
            let scrollbar_always_visible = {
                let settings = cx.global::<SettingsGlobal>();
                let scroll_handle: ScrollableHandle = self.scroll_handle.clone().into();

                settings.model.read(cx).interface.always_show_scrollbars
                    && scroll_handle.should_draw_vertical_scrollbar()
            };
            // queue.position 的 0 是双义值：停止态被播放线程置 0 作「无当前
            // 曲目」哨兵，播放/暂停态才是当前曲目。Stopped 下不高亮任何行。
            let playback_state = *cx.global::<PlaybackInfo>().playback_state.read(cx);
            let is_playback_active = playback_state != PlaybackState::Stopped;
            let is_playing = playback_state == PlaybackState::Playing;
            let is_current = is_playback_active && self.current == self.idx;
            let image_key = track_id.map(ManagedImageKey::Track).or_else(|| {
                #[cfg(feature = "online_sources")]
                {
                    // 在线（酷狗）曲目没有 db id；用它们的 HTTP 封面
                    if let Some(cover) = ManagedImageKey::queue_cover(&item, false) {
                        return Some(cover);
                    }
                }
                Some(ManagedImageKey::track_file(self.item.get_path()))
            });
            let idx = self.idx;
            let current_active = is_playback_active.then_some(self.current);
            let selection = self.selection.clone();
            let selection_for_drag = selection.clone();
            let selection_for_aux = selection.clone();
            let selection_for_menu = selection.clone();
            let drag_manager_for_click = self.drag_drop_manager.clone();
            let drag_manager_for_play = self.drag_drop_manager.clone();
            let single_track_id = self.track_id;
            let queue_item_entity = cx.entity();
            let has_add_to = self.track_id.is_some();
            let is_liked = self.is_liked.is_some();
            let show_inline_actions = metrics.show_inline_actions && (is_hovered || is_selected);
            let can_play_next = is_available
                && !is_current
                && current_active.map_or(idx != 0, |cur| idx != cur + 1);

            let item_state =
                DragDropItemState::for_index(self.drag_drop_manager.read(cx), self.idx);

            let track_name = item
                .name
                .clone()
                .unwrap_or_else(|| tr!("UNKNOWN_TRACK").into());
            let artist_name: SharedString = item
                .artist_name
                .clone()
                .unwrap_or_else(|| tr!("UNKNOWN_ARTIST").into());
            // 仅读纯内存 album_cache（零 DB/文件 I/O），兼容由曲库页先行填充的专辑名。
            let album_name = self.album_name.clone().or_else(|| {
                album_id.and_then(|aid| {
                    cx.global::<Models>()
                        .album_cache
                        .read(cx)
                        .get(&aid)
                        .map(|album| album.title.0.clone())
                        .filter(|name| !name.trim().is_empty())
                })
            });
            let subtitle: SharedString = if metrics.compact_rows {
                if let Some(album) = album_name.as_deref().filter(|s| !s.trim().is_empty()) {
                    listenfree_queue_layout::format_queue_subtitle(
                        artist_name.as_ref(),
                        Some(album),
                        true,
                    )
                    .into()
                } else {
                    artist_name
                }
            } else {
                artist_name
            };
            let album_display: SharedString = if metrics.show_album_column {
                album_name.unwrap_or_else(|| tr!("UNKNOWN_ALBUM").into())
            } else {
                SharedString::default()
            };

            let row_bg = if is_selected && !item_state.is_being_dragged {
                Some(theme.queue_item_selected)
            } else if is_current && !item_state.is_being_dragged {
                Some(theme.queue_item_current)
            } else {
                None
            };
            let hover_bg = theme.nav_button_hover;
            let active_bg = theme.nav_button_active;
            let row_hover_bg = theme.queue_item_hover;
            let row_active_bg = theme.queue_item_active;
            let primary_color = theme.text;
            let secondary_color = theme.text_secondary;
            let placeholder_color = theme.text_disabled;
            let accent_color = if immersive_overlay {
                theme.text_link
            } else if meliora_ui_core::canvas_background::active(cx) {
                theme.text_link
            } else {
                theme.button_primary
            };
            let accent_text = theme.button_primary_text;
            let liked_color = theme.liked_song;
            let cover_bg = theme.album_art_background;
            let action_slot_width = if metrics.show_inline_actions {
                metrics.action_width / 2.0
            } else {
                0.0
            };
            let action_icon_size = if metrics.compact_rows { 16.0 } else { 18.0 };
            let cover_icon_size = if metrics.compact_rows { 14.0 } else { 16.0 };
            let remove_btn_size = if self.last_layout_mode.narrow_panel {
                24.0
            } else {
                28.0
            };
            let remove_opacity = if is_hovered || is_selected { 1.0 } else { 0.55 };

            let play_tip: SharedString = tr!("PLAY_NOW").into();
            let like_tip: SharedString = if is_liked {
                tr!("UNLIKE").into()
            } else {
                tr!("LIKE").into()
            };
            let play_next_tip: SharedString = tr!("PLAY_NEXT").into();
            let remove_tip: SharedString = tr!("REMOVE_FROM_QUEUE").into();

            let mut row = div()
                .id("item-contents")
                .relative()
                .w_full()
                .h_full()
                .flex()
                .items_center()
                .overflow_x_hidden()
                .rounded(px(metrics.row_radius))
                .pr(px(metrics.right_pad))
                // 常驻绘制滚动条时补额外右内边距，避免滚动条盖住逐行移除按钮。
                .when(scrollbar_always_visible, |div| div.pr(px(25.0)))
                .when(is_available, |div| div.cursor_pointer())
                .when(!is_available, |div| div.cursor_default().opacity(0.5))
                .when(item_state.is_being_dragged, |div| div.opacity(0.5))
                .when_some(row_bg, |div, bg| div.bg(bg))
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    if this.is_hovered != *hovered {
                        this.is_hovered = *hovered;
                        cx.notify();
                    }
                }))
                .when(
                    is_available && !is_selected && !item_state.is_being_dragged,
                    |div| {
                        div.hover(move |div| div.bg(row_hover_bg))
                            .active(move |div| div.bg(row_active_bg))
                    },
                )
                .when(
                    is_available && is_selected && !item_state.is_being_dragged,
                    |div| div.active(move |div| div.bg(row_active_bg)),
                )
                .when(is_available, |div| {
                    div.on_click(move |event: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        let dragging = is_dragging_now(cx, &drag_manager_for_click);
                        let modifiers = event.modifiers();
                        let ctrl = modifiers.control || modifiers.platform;
                        let action = listenfree_queue_layout::resolve_queue_click_action(
                            event.click_count(),
                            ctrl,
                            modifiers.shift,
                            is_available,
                            dragging,
                        );
                        if matches!(action, QueueClickAction::None) {
                            return;
                        }
                        let Some(live_idx) = resolve_live_queue_index(cx, item_uid) else {
                            return;
                        };
                        match action {
                            QueueClickAction::Jump => {
                                cx.global::<PlaybackInterface>().jump(live_idx);
                            }
                            QueueClickAction::CtrlToggle => {
                                selection.update(cx, |s, cx| s.ctrl_toggle(live_idx, cx));
                            }
                            QueueClickAction::ShiftRange => {
                                let live_current = current_active_queue_index(cx);
                                selection
                                    .update(cx, |s, cx| s.shift_range(live_idx, live_current, cx));
                            }
                            QueueClickAction::None => {}
                        }
                    })
                })
                .on_aux_click(move |ev: &ClickEvent, _, cx| {
                    if ev.is_right_click()
                        && let Some(live_idx) = resolve_live_queue_index(cx, item_uid)
                        && !selection_for_aux.read(cx).contains(live_idx)
                    {
                        selection_for_aux.update(cx, |s, cx| s.select(live_idx, cx));
                    }
                });

            if is_available {
                // 拖拽负载基底只在显示名变化（元数据加载）时重建；
                // 每帧只克隆它并重新盖上实时索引与选中状态。
                if self
                    .drag_base
                    .as_ref()
                    .is_none_or(|(name, _)| *name != track_name)
                {
                    let base = if let Some(tid) = self.track_id {
                        TrackDragData::from_track(
                            tid,
                            album_id,
                            self.item.get_path().to_path_buf(),
                            track_name.clone(),
                        )
                    } else {
                        TrackDragData::new(self.item.get_path().to_path_buf(), track_name.clone())
                    };
                    self.drag_base = Some((track_name.clone(), base));
                }
                if let Some((_, base)) = self.drag_base.as_ref() {
                    let mut drag_data = base.clone().with_reorder_info(QUEUE_LIST_ID, idx);

                    if is_selected {
                        let selection_epoch = selection_for_drag.read(cx).epoch();
                        if self
                            .drag_others
                            .as_ref()
                            .is_none_or(|c| c.epoch != selection_epoch || c.idx != idx)
                        {
                            let others: Arc<[usize]> = selection_for_drag
                                .read(cx)
                                .sorted()
                                .iter()
                                .filter(|&&i| i != idx)
                                .copied()
                                .collect();
                            let others_uids: Arc<[u64]> = {
                                let queue = cx.global::<Models>().queue.read(cx);
                                let data = queue.data.read_recovered();
                                others
                                    .iter()
                                    .map(|&i| data.get(i).map(|item| item.uid()))
                                    .collect::<Option<Vec<u64>>>()
                                    .unwrap_or_default()
                                    .into()
                            };
                            self.drag_others = Some(DragOthers {
                                epoch: selection_epoch,
                                idx,
                                indices: others,
                                uids: others_uids,
                            });
                        }
                        if let Some(cache) = &self.drag_others {
                            drag_data = drag_data.with_additional_indices(cache.indices.clone());
                        }
                    }

                    let drag_label = track_name.clone();
                    let others_uids = self.drag_others.as_ref().map(|cache| cache.uids.clone());
                    let drag_ledger = self.drag_ledger.clone();
                    row = row
                        .on_drag(drag_data, move |drag, _, _, cx| {
                            let entry =
                                build_drag_fingerprints(drag, item_uid, others_uids.as_deref());
                            drag_ledger.update(cx, |ledger, _| ledger.entry = entry);
                            DragPreview::new(cx, drag_label.clone())
                        })
                        .drag_over::<TrackDragData>(move |style, _, _, _| {
                            style.bg(gpui::rgba(0x88888822))
                        });
                }
            }

            // 前导序号 / 悬停独立播放按钮（SongRow.qml: songRowNumber / songRowPlay）。
            let number_slot = div()
                .w(px(metrics.number_width))
                .h_full()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(if is_hovered && is_available {
                    div()
                        .id(("queue-row-play", item_uid))
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded(px(7.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .active(move |s| s.bg(active_bg))
                        .tooltip(build_tooltip(play_tip))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            if is_dragging_now(cx, &drag_manager_for_play) {
                                return;
                            }
                            if let Some(live_idx) = resolve_live_queue_index(cx, item_uid) {
                                cx.global::<PlaybackInterface>().jump(live_idx);
                            }
                        })
                        .child(icon(PLAY).size(px(14.0)).text_color(primary_color))
                        .into_any_element()
                } else {
                    div()
                        .text_size(px(metrics.number_font_size))
                        .when(is_current, |d| {
                            d.font_weight(FontWeight::SEMIBOLD).text_color(accent_color)
                        })
                        .when(!is_current, |d| d.text_color(secondary_color))
                        .child((idx + 1).to_string())
                        .into_any_element()
                });

            // 封面缩略图 + 内缩占位图标（消除 DirectX 圆角 SDF 边缘溢色）；
            // 仅正在播放态显示三段电平指示，非减动效时平滑跳动，暂停/非当前零空转帧。
            let playing_bars_heights = if is_current && is_playing {
                if reduced_motion_enabled(cx) {
                    Some([12.0_f32, 8.0, 14.0])
                } else {
                    let heights = PlayingBars::sample();
                    self.bars.painted = Some(PlayingBars::layout(heights, window));
                    self.bars.schedule(window, cx);
                    Some(heights)
                }
            } else {
                None
            };
            let cover_slot = div()
                .w(px(metrics.cover_gap_left
                    + metrics.cover_size
                    + metrics.title_gap_left))
                .pl(px(metrics.cover_gap_left))
                .pr(px(metrics.title_gap_left))
                .flex_shrink_0()
                .flex()
                .items_center()
                .child(
                    div()
                        .relative()
                        .w(px(metrics.cover_size))
                        .h(px(metrics.cover_size))
                        .rounded(px(metrics.cover_radius))
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .inset(px(1.0))
                                .rounded(px((metrics.cover_radius - 1.0).max(0.0)))
                                .bg(cover_bg)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    icon(MUSIC)
                                        .size(px(cover_icon_size))
                                        .text_color(placeholder_color),
                                ),
                        )
                        .when_some(image_key, |div, key| {
                            div.child(
                                managed_image(("queue-art", item_uid), key)
                                    .absolute()
                                    .inset_0()
                                    .w(px(metrics.cover_size))
                                    .h(px(metrics.cover_size))
                                    .object_fit(ObjectFit::Cover)
                                    .rounded(px(metrics.cover_radius))
                                    .thumb_max(96),
                            )
                        })
                        .when_some(playing_bars_heights, |container, [h1, h2, h3]| {
                            container.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .rounded(px(metrics.cover_radius))
                                    .bg(Rgba::new(0.0, 0.0, 0.0, 0.45))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .w(px(2.5))
                                            .h(px(h1))
                                            .rounded_full()
                                            .bg(rgb(0xffffff)),
                                    )
                                    .child(
                                        div()
                                            .w(px(2.5))
                                            .h(px(h2))
                                            .rounded_full()
                                            .bg(rgb(0xffffff)),
                                    )
                                    .child(
                                        div()
                                            .w(px(2.5))
                                            .h(px(h3))
                                            .rounded_full()
                                            .bg(rgb(0xffffff)),
                                    ),
                            )
                        }),
                );

            row = row.child(number_slot).child(cover_slot).child(
                div()
                    .flex_1()
                    .min_w(px(36.0))
                    .pr(px(4.0))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(3.0))
                    .child(
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            .text_size(px(metrics.title_font_size))
                            .font_weight(if is_current {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(primary_color)
                            .overflow_x_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(track_name),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            .text_size(px(metrics.subtitle_font_size))
                            .text_color(secondary_color)
                            .overflow_x_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(subtitle),
                    ),
            );

            if metrics.show_inline_actions {
                let like_enabled = is_available && single_track_id.is_some();
                row = row.child(
                    div()
                        .w(px(metrics.action_width))
                        .h(px(32.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(show_inline_actions, |this| {
                            this.child(queue_action_button(
                                ("queue-row-like", item_uid),
                                action_slot_width,
                                28.0,
                                if is_liked { HEART_FILLED } else { HEART },
                                action_icon_size,
                                if is_liked {
                                    liked_color
                                } else {
                                    secondary_color
                                },
                                hover_bg,
                                active_bg,
                                like_enabled,
                                like_tip,
                                {
                                    let entity = queue_item_entity.clone();
                                    move |_, _, cx| {
                                        cx.stop_propagation();
                                        if like_enabled && let Some(tid) = single_track_id {
                                            toggle_like(tid, entity.clone(), cx);
                                        }
                                    }
                                },
                            ))
                            .child(queue_action_button(
                                ("queue-row-play-next", item_uid),
                                action_slot_width,
                                28.0,
                                PLAYLIST_ADD,
                                action_icon_size,
                                secondary_color,
                                hover_bg,
                                active_bg,
                                can_play_next,
                                play_next_tip,
                                move |_, _, cx| {
                                    cx.stop_propagation();
                                    if !can_play_next {
                                        return;
                                    }
                                    let Some(live_idx) = resolve_live_queue_index(cx, item_uid)
                                    else {
                                        return;
                                    };
                                    let live_len = cx
                                        .global::<Models>()
                                        .queue
                                        .read(cx)
                                        .data
                                        .read_recovered()
                                        .len();
                                    let live_current = current_active_queue_index(cx);
                                    if let Some(target) =
                                        listenfree_queue_layout::play_next_move_target(
                                            live_idx,
                                            live_current,
                                            live_len,
                                        )
                                    {
                                        cx.global::<PlaybackInterface>()
                                            .move_item(live_idx, target);
                                    }
                                },
                            ))
                        }),
                );
            }

            if metrics.show_album_column {
                row = row.child(
                    div()
                        .flex_grow(0.45)
                        .flex_basis(px(0.0))
                        .min_w(px(metrics.album_min_width))
                        .px(px(8.0))
                        .text_size(px(metrics.album_font_size))
                        .text_color(secondary_color)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(album_display),
                );
            }

            row = row
                .child(
                    div()
                        .w(px(metrics.time_width))
                        .min_w(px(metrics.time_width))
                        .ml(px(metrics.time_gap_left))
                        .flex_shrink_0()
                        .text_size(px(metrics.time_font_size))
                        .text_color(secondary_color)
                        .text_align(TextAlign::Right)
                        .whitespace_nowrap()
                        .when_some(duration_text, |d, text| d.child(text)),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .opacity(remove_opacity)
                        .child(queue_action_button(
                            ("queue-row-remove", item_uid),
                            metrics.remove_width,
                            remove_btn_size,
                            CROSS,
                            f32::from(ICON_SM),
                            secondary_color,
                            hover_bg,
                            active_bg,
                            true,
                            remove_tip,
                            move |_, _, cx| {
                                cx.stop_propagation();
                                if let Some(live_idx) = resolve_live_queue_index(cx, item_uid) {
                                    cx.global::<PlaybackInterface>().remove_item(live_idx);
                                } else {
                                    emit_stale_remove_toast();
                                }
                            },
                        )),
                );

            let slot = div()
                .relative()
                .w_full()
                .h(px(QUEUE_ITEM_HEIGHT))
                .py(px(metrics.pill_gap_y))
                .child(DropIndicator::with_state(
                    item_state.is_drop_target_before,
                    item_state.is_drop_target_after,
                    accent_color,
                ))
                .child(row);

            context(ElementId::View(cx.entity_id()))
                .with(slot)
                .menu_on_open(move |_, cx| {
                    let live_idx = resolve_live_queue_index(cx, item_uid);
                    let is_multi_selected = live_idx.is_some_and(|i| {
                        let selection_read = selection_for_menu.read(cx);
                        selection_read.is_multi() && selection_read.contains(i)
                    });
                    if is_multi_selected {
                        // 选中集与队列的快照在这里（菜单打开时）取，
                        // 而不是每帧渲染时取。
                        let remove_indices = selection_for_menu.read(cx).indices();
                        let remove_count = remove_indices.len();
                        let remove_snapshot: Vec<(usize, Option<i64>, PathBuf)> = {
                            let queue = cx.global::<Models>().queue.read(cx);
                            let queue_data = queue.data.read_recovered();
                            remove_indices
                                .iter()
                                .filter_map(|&i| {
                                    queue_data
                                        .get(i)
                                        .map(|item| (i, item.get_db_id(), item.get_path().clone()))
                                })
                                .collect()
                        };
                        let selected_track_ids: Vec<i64> = remove_snapshot
                            .iter()
                            .filter_map(|&(_, id, _)| id)
                            .collect();
                        let add_to_ids = selected_track_ids.clone();

                        let liked_ids: Vec<i64> = selected_track_ids
                            .iter()
                            .copied()
                            .filter(|id| is_song_liked(cx, *id).is_some())
                            .collect();
                        let any_liked = !liked_ids.is_empty();

                        menu()
                            .when(!add_to_ids.is_empty(), |menu| {
                                menu.item(menu_item(
                                    "add_to_playlist",
                                    Some(PLAYLIST_ADD),
                                    tr!("ADD_TO_PLAYLIST"),
                                    move |_, _, cx| {
                                        open_add_to_playlist(add_to_ids.clone(), cx);
                                    },
                                ))
                                .item(menu_separator())
                            })
                            .when(!selected_track_ids.is_empty(), |menu| {
                                let track_ids_for_like = selected_track_ids.clone();
                                menu.item(menu_item(
                                    "toggle_like",
                                    Some(if any_liked { STAR_FILLED } else { STAR }),
                                    if any_liked {
                                        tr!("UNLIKE")
                                    } else {
                                        tr!("LIKE")
                                    },
                                    move |_, _, cx| {
                                        toggle_album_like(
                                            track_ids_for_like.clone(),
                                            any_liked,
                                            cx,
                                        );
                                    },
                                ))
                                .item(menu_separator())
                            })
                            .item(menu_item(
                                "remove_items",
                                Some(CROSS),
                                trn!(
                                    "REMOVE_N_FROM_QUEUE",
                                    "Remove {{count}} track from queue",
                                    "Remove {{count}} tracks from queue",
                                    count = remove_count
                                ),
                                move |_, _, cx| {
                                    if remove_snapshot.iter().all(|&(i, id, ref path)| {
                                        queue_slot_matches(cx, i, id, path)
                                    }) {
                                        cx.global::<PlaybackInterface>()
                                            .remove_items(remove_indices.clone());
                                    } else {
                                        error!(
                                            "queue remove cancelled: queue changed while the \
                                             Remove-N menu was open ({} rows)",
                                            remove_count
                                        );
                                        emit_stale_remove_toast();
                                    }
                                },
                            ))
                    } else {
                        let target_idx = live_idx.unwrap_or(idx);
                        let remove_snapshot = live_idx.and_then(|i| {
                            let queue = cx.global::<Models>().queue.read(cx);
                            let queue_data = queue.data.read_recovered();
                            queue_data
                                .get(i)
                                .map(|item| (item.get_db_id(), item.get_path().clone()))
                        });
                        let artist_ids = single_track_id
                            .and_then(|id| cx.artist_ids_for_track(id).ok())
                            .unwrap_or_default();
                        let can_go_to_artist = !artist_ids.is_empty();
                        let reveal_path = remove_snapshot
                            .as_ref()
                            .map(|(_, path)| path.clone());
                        menu()
                            .when(has_add_to, |menu| {
                                menu.item(
                                    menu_item(
                                        "go_to_album",
                                        Some(DISC),
                                        tr!("GO_TO_ALBUM", "Go to album"),
                                        move |_, _, cx| {
                                            if let Some(album_id) = album_id {
                                                let switcher =
                                                    cx.global::<Models>().switcher_model.clone();
                                                switcher.update(cx, |_, cx| {
                                                    cx.emit(ViewSwitchMessage::Release(
                                                        album_id, None,
                                                    ));
                                                })
                                            }
                                        },
                                    )
                                    .disabled(!is_available || album_id.is_none()),
                                )
                                .item(
                                    menu_item(
                                        "go_to_artist",
                                        Some(USERS),
                                        tr!("GO_TO_ARTIST", "Go to artist"),
                                        move |ev, _, cx| {
                                            navigate_to_artists(
                                                cx,
                                                artist_ids.clone(),
                                                ev.position(),
                                            );
                                        },
                                    )
                                    .disabled(!is_available || !can_go_to_artist),
                                )
                                .when_some(reveal_path, |menu, path| {
                                    menu.item(menu_item(
                                        "queue_show_in_file_manager",
                                        Some(FOLDER_SEARCH),
                                        crate::ui::library::context_menus::track_show_in_file_manager_label(),
                                        move |_, _, cx| {
                                            crate::ui::util::reveal_path_for_file_manager(
                                                path.as_path(),
                                                cx,
                                            );
                                        },
                                    ))
                                })
                                .item(menu_separator())
                                .item(menu_item(
                                    "add_to_playlist",
                                    Some(PLAYLIST_ADD),
                                    tr!("ADD_TO_PLAYLIST"),
                                    move |_, _, cx| {
                                        if let Some(track_id) = single_track_id {
                                            open_add_to_playlist(vec![track_id], cx);
                                        }
                                    },
                                ))
                                .item(menu_separator())
                                .when_some(single_track_id, |menu, track_id| {
                                    let entity = queue_item_entity.clone();
                                    menu.item(
                                        menu_item(
                                            "toggle_like",
                                            Some(if is_liked { STAR_FILLED } else { STAR }),
                                            if is_liked { tr!("UNLIKE") } else { tr!("LIKE") },
                                            move |_, _, cx| {
                                                toggle_like(track_id, entity.clone(), cx);
                                            },
                                        )
                                        .disabled(!is_available),
                                    )
                                })
                                .item(menu_separator())
                            })
                            .item(menu_item(
                                "remove_item",
                                Some(CROSS),
                                tr!("REMOVE_FROM_QUEUE", "Remove from queue"),
                                move |_, _, cx| {
                                    let unchanged =
                                        remove_snapshot.as_ref().is_some_and(|&(id, ref path)| {
                                            queue_slot_matches(cx, target_idx, id, path)
                                        });
                                    if unchanged {
                                        cx.global::<PlaybackInterface>().remove_item(target_idx);
                                    } else {
                                        error!(
                                            "queue remove cancelled: queue changed while the \
                                             remove menu was open (row {target_idx})"
                                        );
                                        emit_stale_remove_toast();
                                    }
                                },
                            ))
                    }
                    .into_any_element()
                })
                .into_any_element()
        } else {
            // 元数据仍在加载：用圆角骨架保住行槽高度，列表不跳动。
            div()
                .h(px(QUEUE_ITEM_HEIGHT))
                .py(px(metrics.pill_gap_y))
                .w_full()
                .id(ElementId::View(cx.entity_id()))
                .child(
                    div()
                        .size_full()
                        .rounded(px(metrics.row_radius))
                        .bg(theme.background_tertiary)
                        .opacity(0.45),
                )
                .into_any_element()
        }
    }
}

/// 提醒用户：排队的移除操作被丢弃，因为队列在其右键菜单打开期间发生了变化
/// （见 `queue_slot_matches`）。
fn emit_stale_remove_toast() {
    emit_toast(Toast::warning(tr!(
        "QUEUE_REMOVE_CANCELLED_STALE",
        "Queue changed — removal cancelled"
    )));
}

/// 按实例 UID 解析当前活队列中的槽位索引；绝不回退到 0。
fn resolve_live_queue_index(cx: &App, target_uid: u64) -> Option<usize> {
    let queue = cx.global::<Models>().queue.read(cx);
    let data = queue.data.read_recovered();
    data.iter().position(|item| item.uid() == target_uid)
}

/// 读取当前非停止态下有效的队列索引。
fn current_active_queue_index(cx: &App) -> Option<usize> {
    let playback_active =
        *cx.global::<PlaybackInfo>().playback_state.read(cx) != PlaybackState::Stopped;
    let queue = cx.global::<Models>().queue.read(cx);
    let queue_len = queue.data.read_recovered().len();
    listenfree_queue_layout::valid_current_index(playback_active, queue.position, queue_len)
}

fn is_dragging_now(cx: &App, manager: &Entity<DragDropListManager>) -> bool {
    cx.has_active_drag() || manager.read(cx).state.is_dragging
}

#[allow(clippy::too_many_arguments)]
fn queue_action_button(
    id: (&'static str, u64),
    slot_width: f32,
    button_size: f32,
    icon_path: &'static str,
    icon_size: f32,
    glyph_color: Rgba,
    hover_bg: Rgba,
    active_bg: Rgba,
    enabled: bool,
    tooltip: SharedString,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let mut btn = div()
        .id(id)
        .w(px(button_size))
        .h(px(button_size))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .tooltip(build_tooltip(tooltip))
        .on_click(on_click)
        .child(icon(icon_path).size(px(icon_size)).text_color(glyph_color));

    if enabled {
        btn = btn
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg))
            .active(move |s| s.bg(active_bg));
    } else {
        btn = btn.opacity(0.3).cursor_default();
    }

    div()
        .w(px(slot_width))
        .h(px(32.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(btn)
}

#[allow(clippy::too_many_arguments)]
fn header_pill_button(
    id: &'static str,
    label: SharedString,
    accent: bool,
    enabled: bool,
    theme: &Theme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    use meliora_ui_core::glass::{self, Material};

    let base_bg = theme.background_primary;
    let dark = if base_bg.alpha == 0.0 {
        0.2126 * theme.text.red + 0.7152 * theme.text.green + 0.0722 * theme.text.blue > 0.5
    } else {
        0.2126 * base_bg.red + 0.7152 * base_bg.green + 0.0722 * base_bg.blue < 0.5
    };

    let bg = if !enabled {
        glass::pill_tint(dark, false)
    } else if accent {
        theme.button_primary.opacity(if dark { 0.72 } else { 0.84 })
    } else {
        glass::pill_tint(dark, false)
    };
    let border = if !enabled {
        glass::rim_border(dark).opacity(0.45)
    } else if accent {
        if dark {
            rgba(0xffffff_54)
        } else {
            rgba(0xffffff_aa)
        }
    } else {
        glass::rim_border(dark)
    };
    let text = if !enabled {
        theme.text_disabled
    } else if accent {
        theme.button_primary_text
    } else {
        theme.text
    };
    let hover_bg = if accent {
        theme
            .button_primary_hover
            .opacity(if dark { 0.84 } else { 0.92 })
    } else {
        glass::pill_hover_tint(dark, false)
    };
    let hover_border = if accent {
        if dark {
            rgba(0xffffff_72)
        } else {
            rgba(0xffffff_c6)
        }
    } else if dark {
        rgba(0xffffff_5c)
    } else {
        rgba(0xffffff_c0)
    };
    let active_bg = if accent {
        theme
            .button_primary_active
            .opacity(if dark { 0.90 } else { 0.96 })
    } else {
        glass::pill_tint(dark, true)
    };

    let mut pill = div()
        .id(id)
        .h(px(listenfree_queue_layout::HEADER_PILL_HEIGHT))
        .px(px(12.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(listenfree_queue_layout::HEADER_PILL_RADIUS))
        .backdrop_filter(Material::GlassPill.filters())
        .shadow(vec![glass::pill_shadow(dark)])
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_size(px(listenfree_queue_layout::HEADER_PILL_FONT_SIZE))
        .font_weight(if accent {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(text)
        .whitespace_nowrap()
        .child(label);

    if enabled {
        pill = pill
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg).border_color(hover_border))
            .active(move |s| s.bg(active_bg))
            .on_click(on_click);
    } else {
        pill = pill.opacity(0.45).cursor_default();
    }

    pill
}

/// 若活队列在 `index` 处仍持有右键菜单打开时捕获的内容（曲目 id 与路径都相同）
/// 则为真。
///
/// 缘由：守护队列右键菜单的移除动作——菜单开着的时候队列可以并发变化
/// （播放时自动插入、从别的入口移除），所以菜单打开时捕获的索引到点击落地时
/// 可能指向别的行，照删会删错行。播放侧的 `dequeue_many` 只会把越界索引钳到
/// 边界，无从知道本意是哪几行，因此内容校验必须放在这里、UI 侧。
fn queue_slot_matches(cx: &App, index: usize, track_id: Option<i64>, path: &PathBuf) -> bool {
    let queue = cx.global::<Models>().queue.read(cx);
    let queue_data = queue.data.read_recovered();
    queue_data
        .get(index)
        .is_some_and(|item| item.get_db_id() == track_id && item.get_path() == path)
}

/// 队列内重排拖拽的会话指纹：拖拽开始那一刻与负载坐标同帧捕获的各槽位
/// `QueueItemData::uid`（source 在首位、additional 按负载顺序随后）。
///
/// 缘由：拖拽负载的 source/additional 索引冻结在拖拽开始那一帧，而投放
/// 目标（指示线）是活跃坐标——拖拽期间 EOF 消费/stop-after-current/洗牌
/// 回绕任一发生，冻结索引就会与活跃坐标混算（`move_items` 移错行）。右键
/// 移除路径对同类并发有 `queue_slot_matches` 逐槽位内容守卫；拖拽路径的
/// 等价物就是本结构：按实例 uid（跨克隆稳定、永不复用）识别被拖的行，
/// 投放时重解析为当前索引（见 [`resolve_internal_drag_core`]）。
struct InternalDragFingerprints {
    /// 负载的 source_index（拖拽开始帧的坐标）。投放时与负载核对——账本
    /// 必须属于"这一次"拖拽会话，上一会话的残留不得复用。
    source_index: usize,
    /// 负载的 additional_indices（同一帧的坐标）。
    additional: Arc<[usize]>,
    /// 被拖各槽位的 uid：`[source, additional…]`，与上面两个坐标一一对应。
    uids: Arc<[u64]>,
}

/// 指纹账本：行视图在拖拽开始时写入，队列的投放回调读取对账。独立小实体
/// 而不是挂在 Queue 或 QueueSelection 的字段上——行与列表都持有句柄，共享
/// 方式与 `drag_drop_manager` 相同；它只在拖拽开始/投放这两个用户操作频率
/// 的时刻被触碰，不在任何渲染热路径上。
struct InternalDragLedger {
    /// 最近一次队列内拖拽的指纹；None = 没有可验证的会话（投放侧取消）。
    entry: Option<InternalDragFingerprints>,
}

/// 投放决策：指纹重验通过后，被拖条目在活队列里的当前坐标。
struct ResolvedDrag {
    source: usize,
    additional: Vec<usize>,
}

/// 拖拽开始时把负载坐标与同帧捕获的槽位 uid 组成会话指纹。负载与指纹
/// 必须出自同一帧渲染（坐标在负载里冻结、同伴 uid 在 `DragOthers` 缓存里
/// 冻结）；对不上号（source 缺失、多选坐标与同伴指纹数量不符）就记 None
/// ——账本里没有可验证的会话，投放时按取消处理。
fn build_drag_fingerprints(
    drag: &TrackDragData,
    source_uid: u64,
    others_uids: Option<&[u64]>,
) -> Option<InternalDragFingerprints> {
    let source_index = drag.source_index?;
    let additional = drag.additional_indices.clone();
    let mut uids = Vec::with_capacity(1 + additional.len());
    uids.push(source_uid);
    if !additional.is_empty() {
        let others = others_uids?;
        if others.len() != additional.len() {
            return None;
        }
        uids.extend_from_slice(others);
    }
    Some(InternalDragFingerprints {
        source_index,
        additional,
        uids: uids.into(),
    })
}

/// 投放决策的纯核心（无 gpui 依赖，便于单测）：账本指纹 ↔ 负载坐标 ↔
/// 活跃队列三方对账。
///
/// 返回 `Some` 当且仅当：账本存在且坐标与负载逐一相符（防上一会话残留），
/// 且每个被拖条目的 uid 都仍在活队列里——此时给出重解析后的当前索引，
/// 落点换算（`calculate_move_target` / `corrected_multi_drop_target`）全部
/// 以当前坐标进行。任一条目已离开队列即整组取消（返回 None）：用户拖了
/// 一个已经变化的队列，取消比移错行正确（与右键移除的守卫同一取舍，但
/// 那边校验的是"槽位内容没变"，这边是"被拖的行还在线"）。
///
/// uid 在队列内视为唯一（行视图 `views_model` 同以 uid 为键，重复实例会在
/// 更上游塌缩）。
fn resolve_internal_drag_core(
    entry: Option<&InternalDragFingerprints>,
    payload_source: Option<usize>,
    payload_additional: &[usize],
    queue_uids: &[u64],
) -> Option<ResolvedDrag> {
    let entry = entry?;
    let source_coord = payload_source?;
    if entry.source_index != source_coord || entry.additional.as_ref() != payload_additional {
        return None;
    }
    let index_by_uid: FxHashMap<u64, usize> = queue_uids
        .iter()
        .enumerate()
        .map(|(i, &uid)| (uid, i))
        .collect();
    let (source_uid, others_uids) = entry.uids.split_first()?;
    let source = *index_by_uid.get(source_uid)?;
    let additional = others_uids
        .iter()
        .map(|uid| index_by_uid.get(uid).copied())
        .collect::<Option<Vec<usize>>>()?;
    Some(ResolvedDrag { source, additional })
}

/// `resolve_internal_drag_core` 的 gpui 包装：读账本与活队列，喂给纯核心。
fn resolve_internal_drag(
    cx: &App,
    ledger: &Entity<InternalDragLedger>,
    drag: &TrackDragData,
) -> Option<ResolvedDrag> {
    let queue = cx.global::<Models>().queue.read(cx);
    let data = queue.data.read_recovered();
    let queue_uids: Vec<u64> = data.iter().map(|item| item.uid()).collect();
    resolve_internal_drag_core(
        ledger.read(cx).entry.as_ref(),
        drag.source_index,
        &drag.additional_indices,
        &queue_uids,
    )
}

pub struct Queue {
    /// 行视图以所属条目的 uid 为键（`QueueItemData::uid`）——跨克隆与队列变更
    /// 都稳定，不像旧的「每条目实体 id」键，且无需触碰任何实体就能取到。
    views_model: Entity<FxHashMap<u64, Entity<QueueItem>>>,
    show_queue: Entity<bool>,
    immersive_presentation: bool,
    scroll_handle: UniformListScrollHandle,
    drag_drop_manager: Entity<DragDropListManager>,
    selection: Entity<QueueSelection>,
    /// 队列内重排拖拽的指纹账本（行视图在拖拽开始时写入，投放回调读取
    /// 对账，见 [`InternalDragLedger`]）。
    drag_ledger: Entity<InternalDragLedger>,
    /// 响应式面板布局模式（窄/紧凑/宽），由无高度 `canvas` 宽度探针更新。
    layout_mode: Entity<QueueLayoutMode>,
    layout_mode_cache: QueueLayoutMode,
    pending_layout_mode: Rc<Cell<QueueLayoutMode>>,
    last_queue_position: usize,
    last_playback_active: bool,
    queue_hovered: bool,
    follow_current_pending: bool,
    manual_locate_pending: bool,
    follow_frame_scheduled: bool,
    scroll_follow: SmoothScrollFollow,
    /// 格式化好的曲数标签缓存，键为 `queue_len`。
    cached_count: (usize, SharedString),
    /// 格式化好的总时长标签与未完整提示缓存，键为 `(queue_len, total_secs, pending_count)`。
    cached_duration: (
        usize,
        i64,
        usize,
        Option<SharedString>,
        Option<SharedString>,
    ),
    /// 迄今已解析出的时长之和；`rescan_views_and_summary` 每次队列内容变化都
    /// 重建，渲染期间随着待加载元数据落地继续累加。
    summary_total: i64,
    /// 时长尚未解析完成的索引集合。渲染只精确读这批（从而保持对它们元数据
    /// 实体的响应式依赖），而不是每帧重扫整个队列。
    pending_durations: Vec<usize>,
    /// 上一次执行行视图修剪所针对的槽位窗口 `(start, end)`。
    last_prune_window: (usize, usize),
    /// 面板隐藏期间收到队列内容变化（content_epoch 移动，见观察者）时置位：
    /// 行视图修剪与摘要重扫推迟到面板重新显示后的首次渲染。
    needs_queue_rescan: bool,
    /// 截至上一次 `rescan_views_and_summary` 时 `models::Queue::content_epoch`
    /// 的镜像：观察者用来判别内容是否变化。
    last_seen_content_epoch: u64,
}

impl Queue {
    /// Move the existing virtualized queue to the visible presentation instead
    /// of creating a second observer/list/selection for the same playback core.
    pub(super) fn set_visibility_model(
        &mut self,
        model: Entity<bool>,
        immersive_presentation: bool,
        cx: &mut Context<Self>,
    ) {
        if self.show_queue != model || self.immersive_presentation != immersive_presentation {
            let presentation_changed = self.immersive_presentation != immersive_presentation;
            self.show_queue = model;
            self.immersive_presentation = immersive_presentation;
            self.scroll_follow.cancel();
            if presentation_changed {
                let items: Vec<Entity<QueueItem>> =
                    self.views_model.read(cx).values().cloned().collect();
                for item in items {
                    item.update(cx, |_, cx| cx.notify());
                }
            }
            cx.notify();
        }
    }
    pub fn new(cx: &mut App, show_queue: Entity<bool>) -> Entity<Self> {
        cx.new(|cx| {
            let views_model = cx.new(|_| FxHashMap::default());
            let items = cx.global::<Models>().queue.clone();
            let (initial_queue_position, initial_content_epoch, initial_queue_len) = {
                let queue_state = items.read(cx);
                let len = queue_state.data.read_recovered().len();
                (queue_state.position, queue_state.content_epoch, len)
            };
            let initial_playback_active =
                *cx.global::<PlaybackInfo>().playback_state.read(cx) != PlaybackState::Stopped;
            let initial_has_valid_current = listenfree_queue_layout::valid_current_index(
                initial_playback_active,
                initial_queue_position,
                initial_queue_len,
            )
            .is_some();
            let initial_layout_mode = QueueLayoutMode::from_panel_width(f32::from(
                *cx.global::<Models>().queue_width.read(cx),
            ));
            let layout_mode = cx.new(|_| initial_layout_mode);
            let pending_layout_mode = Rc::new(Cell::new(initial_layout_mode));

            let config = DragDropListConfig::new(QUEUE_LIST_ID, px(QUEUE_ITEM_HEIGHT));
            let drag_drop_manager = DragDropListManager::new(cx, config);
            let selection = QueueSelection::new(cx);
            let drag_ledger = cx.new(|_| InternalDragLedger { entry: None });

            cx.observe(&items, move |this: &mut Queue, _, cx| {
                let (new_position, new_content_epoch, new_len) = {
                    let queue_state = cx.global::<Models>().queue.read(cx);
                    let len = queue_state.data.read_recovered().len();
                    (queue_state.position, queue_state.content_epoch, len)
                };
                let playback_active =
                    *cx.global::<PlaybackInfo>().playback_state.read(cx) != PlaybackState::Stopped;
                let has_valid_current = listenfree_queue_layout::valid_current_index(
                    playback_active,
                    new_position,
                    new_len,
                )
                .is_some();
                if this.last_queue_position != new_position {
                    this.last_queue_position = new_position;
                    this.follow_current_pending = has_valid_current;
                    this.scroll_follow.cancel();
                } else if !has_valid_current {
                    this.follow_current_pending = false;
                    this.manual_locate_pending = false;
                    this.scroll_follow.cancel();
                }

                // 仅位置变化的通知（QueuePositionChanged）：跳过 O(n) 重扫。
                let content_changed = this.last_seen_content_epoch != new_content_epoch;
                this.last_seen_content_epoch = new_content_epoch;

                if content_changed {
                    if *this.show_queue.read(cx) {
                        this.rescan_views_and_summary(cx);
                    } else {
                        this.needs_queue_rescan = true;
                        // 摘要/修剪可以推迟到重新显示，槽位回收不行。
                        this.reclaim_stale_slots(cx);
                    }
                    // 仅位置切换时各行索引不变，不清空选中。
                    this.selection.update(cx, |s, cx| s.clear(cx));
                }

                cx.notify();
            })
            .detach();

            let playback_state = cx.global::<PlaybackInfo>().playback_state.clone();
            cx.observe(&playback_state, |this: &mut Queue, state, cx| {
                let active = *state.read(cx) != PlaybackState::Stopped;
                if active != this.last_playback_active {
                    this.last_playback_active = active;
                    if !active {
                        this.follow_current_pending = false;
                        this.manual_locate_pending = false;
                        this.scroll_follow.cancel();
                    }
                    cx.notify();
                }
            })
            .detach();

            Self {
                views_model,
                show_queue,
                immersive_presentation: false,
                scroll_handle: UniformListScrollHandle::new(),
                drag_drop_manager,
                selection,
                drag_ledger,
                layout_mode,
                layout_mode_cache: initial_layout_mode,
                pending_layout_mode,
                last_queue_position: initial_queue_position,
                last_playback_active: initial_playback_active,
                queue_hovered: false,
                follow_current_pending: initial_has_valid_current,
                manual_locate_pending: false,
                follow_frame_scheduled: false,
                scroll_follow: SmoothScrollFollow::new(QUEUE_FOLLOW_ANIMATION_DURATION),
                // usize::MAX 永远匹配不上真实队列长度：强制首次构建。
                cached_count: (usize::MAX, SharedString::default()),
                cached_duration: (usize::MAX, 0, usize::MAX, None, None),
                summary_total: 0,
                pending_durations: Vec::new(),
                last_prune_window: (usize::MAX, usize::MAX),
                needs_queue_rescan: true,
                last_seen_content_epoch: initial_content_epoch,
            }
        })
    }

    /// 只回收"已经离开队列的槽位"：行视图与元数据旁表各 retain 一次。这是
    /// `rescan_views_and_summary` 里与显示无关的那一半，面板隐藏时由观察者单独跑。
    ///
    /// 为什么要跑：旁表以 `QueueItemData::uid` 为键，而 uid 是单调自增、永不复用的，
    /// 每个首次触到的条目都会 `cx.new` 出一个实体槽位。此前清理只发生在重扫里，
    /// 而重扫被面板可见性推迟——面板关着时 `Queue::render` 根本不入树，于是
    /// "下一首 / 加入队列"每动一次就永久留下一批槽位（无界增长），并把全部清理
    /// 压到重新显示后的第一帧。这里付一次 O(n) 的 uid 收集，换来上界与首帧平滑。
    fn reclaim_stale_slots(&mut self, cx: &mut App) {
        let key_set: FxHashSet<u64> = cx
            .global::<Models>()
            .queue
            .clone()
            .read(cx)
            .data
            .read_recovered()
            .iter()
            .map(|item| item.uid())
            .collect();

        self.views_model.update(cx, |m, _| {
            m.retain(|k, _| key_set.contains(k));
        });
        queue_metadata::gc_retaining(cx, key_set.into_iter());
    }

    /// 面板可见期间每次队列内容变化都跑一遍的对队列数据单趟扫描（仅位置变化的
    /// notify 会跳过——uid 集合与每条目的时长状态都没变，见观察者的
    /// content_epoch 判别），外加面板显示后的那次延迟首次渲染：丢弃 uid 已不在
    /// 队列里的行视图（以及元数据旁表槽位），并重建增量摘要状态
    /// （已解析总时长 + 时长仍待解析的索引）。
    fn rescan_views_and_summary(&mut self, cx: &mut Context<Self>) {
        let data = cx.global::<Models>().queue.read(cx).data.clone();
        let queue = data.read_recovered();

        // uid 总是拿得到（不需要每条目的实体），所以不像旧的实体 id 键那样
        // 会跳过某些行。
        let mut valid_keys: Vec<u64> = Vec::with_capacity(queue.len());
        let mut pending: Vec<usize> = Vec::new();
        let mut total: i64 = 0;
        for (i, item) in queue.iter().enumerate() {
            valid_keys.push(item.uid());
            match item.known_duration() {
                Some(secs) => total += secs,
                None => pending.push(i),
            }
        }
        let key_set: FxHashSet<u64> = valid_keys.iter().copied().collect();
        drop(queue);

        self.views_model.update(cx, |m, _| {
            m.retain(|k, _| key_set.contains(k));
        });
        // 对元数据旁表做 GC：条目已离开队列的槽位在这里释放其实体句柄
        // （它们的行刚被上面的 retain 丢弃，并在 release 时清空了内容）。
        queue_metadata::gc_retaining(cx, key_set.into_iter());
        // 槽位键随条目一起移动：即使槽位窗口本身没变，也要让下一次窗口修剪
        // 强制重跑
        self.last_prune_window = (usize::MAX, usize::MAX);
        self.summary_total = total;
        self.pending_durations = pending;
    }
}

impl Render for Queue {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::Queue);
        check_drag_cancelled(self.drag_drop_manager.clone(), cx);

        // 面板隐藏期间到过的内容变化：现在就补上，在摘要与列表构建之前。
        if self.needs_queue_rescan {
            self.rescan_views_and_summary(cx);
            self.needs_queue_rescan = false;
        }

        let (queue_len, queue_position) = {
            let queue = cx.global::<Models>().queue.clone().read(cx);
            (queue.data.read_recovered().len(), queue.position)
        };
        let playback_active =
            *cx.global::<PlaybackInfo>().playback_state.read(cx) != PlaybackState::Stopped;
        let current_index = listenfree_queue_layout::valid_current_index(
            playback_active,
            queue_position,
            queue_len,
        );
        let (clear_enabled, locate_enabled) =
            listenfree_queue_layout::resolve_header_button_states(queue_len, current_index);

        // 只解析时长仍待完成的条目：保持对其元数据实体的响应式依赖，不重扫全队列。
        if !self.pending_durations.is_empty() {
            let data = cx.global::<Models>().queue.read(cx).data.clone();
            let queue = data.read_recovered();
            let mut i = 0;
            while i < self.pending_durations.len() {
                let idx = self.pending_durations[i];
                let secs = queue.get(idx).and_then(|item| {
                    queue_metadata::queue_loaded_duration(cx, item)
                        .or_else(|| item.known_duration())
                });
                match secs {
                    Some(secs) => {
                        self.summary_total += secs;
                        self.pending_durations.swap_remove(i);
                    }
                    None => i += 1,
                }
            }
        }

        let (count_text, _duration_text, _duration_tooltip) = self.resolve_summary_texts(queue_len);
        let title_label: SharedString = tr!("QUEUE_TITLE", "Queue").into();
        let clear_label: SharedString = tr!("CLEAR_QUEUE", "Clear").into();
        let locate_label: SharedString = tr!("QUEUE_LOCATE_CURRENT", "Locate current").into();
        let empty_label: SharedString = tr!("IMMERSIVE_QUEUE_EMPTY").into();

        let layout_mode = self.layout_mode_cache;
        let views_model = self.views_model.clone();
        let this_entity = cx.entity();
        let queue_weak = this_entity.downgrade();
        let pending_layout_mode = self.pending_layout_mode.clone();
        let scroll_handle = self.scroll_handle.clone();
        let item_scroll_handle = scroll_handle.clone();
        let item_layout_mode = self.layout_mode.clone();
        let drag_drop_manager = self.drag_drop_manager.clone();
        let selection = self.selection.clone();
        let drag_ledger = self.drag_ledger.clone();
        let reduced_motion = reduced_motion_enabled(cx);
        let is_dragging = self.drag_drop_manager.read(cx).state.is_dragging;
        let panel_visible = *self.show_queue.read(cx);

        if current_index.is_none() {
            self.follow_current_pending = false;
            self.manual_locate_pending = false;
            self.scroll_follow.cancel();
        } else if self.scroll_follow.is_active() && (self.queue_hovered || is_dragging) {
            self.scroll_follow.cancel();
        }

        if panel_visible && current_index.is_some() {
            if self.manual_locate_pending {
                self.schedule_follow_frame(window, cx);
            } else if reduced_motion {
                if self.follow_current_pending || self.scroll_follow.is_active() {
                    self.advance_follow_animation(window, cx, reduced_motion);
                }
            } else if (self.follow_current_pending || self.scroll_follow.is_active())
                && !self.queue_hovered
                && !is_dragging
            {
                self.schedule_follow_frame(window, cx);
            }
        }

        let on_locate = cx.listener(|this: &mut Self, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            this.locate_current(window, cx);
        });

        let width_probe = div().w_full().h(px(0.0)).flex_shrink_0().child(
            canvas(
                |bounds, _, _| {
                    let width: f32 = bounds.size.width.into();
                    width
                },
                move |_bounds, width, _, cx| {
                    if !width.is_finite() || width <= 0.0 {
                        return;
                    }
                    let next_mode = QueueLayoutMode::from_panel_width(width);
                    if pending_layout_mode.get() != next_mode {
                        pending_layout_mode.set(next_mode);
                        let queue_weak = queue_weak.clone();
                        cx.defer(move |cx| {
                            let _ = queue_weak.update(cx, |this, cx| {
                                this.apply_layout_mode(next_mode, cx);
                            });
                        });
                    }
                },
            )
            .w_full()
            .h(px(0.0)),
        );

        // 在上面最后一次使用 `&mut cx` 之后才借用主题；下面的逐元素样式只读 Copy 字段。
        let immersive_overlay = self.immersive_presentation;
        let theme = queue_effective_theme(immersive_overlay, cx);
        let text_secondary = theme.text_secondary;
        let header_pad_x = layout_mode.header_pad_x();
        let divider_inset = layout_mode.divider_inset();
        let list_pad_x = layout_mode.list_pad_x();

        let title_group = div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .items_baseline()
            .overflow_hidden()
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(listenfree_queue_layout::HEADER_TITLE_FONT_SIZE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .whitespace_nowrap()
                    .child(title_label),
            )
            .child(
                div()
                    .ml(px(listenfree_queue_layout::HEADER_COUNT_GAP))
                    .flex_shrink_0()
                    .text_size(px(listenfree_queue_layout::HEADER_COUNT_FONT_SIZE))
                    .text_color(text_secondary)
                    .whitespace_nowrap()
                    .child(count_text),
            );

        let pills_group = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(listenfree_queue_layout::HEADER_PILL_GAP))
            .flex_shrink_0()
            .child(header_pill_button(
                "clear-queue",
                clear_label,
                false,
                clear_enabled,
                &theme,
                |_, _, cx| {
                    cx.stop_propagation();
                    let is_empty = cx
                        .global::<Models>()
                        .queue
                        .read(cx)
                        .data
                        .read_recovered()
                        .is_empty();
                    if !is_empty {
                        cx.global::<PlaybackInterface>().clear_queue();
                    }
                },
            ))
            .child(header_pill_button(
                "locate-current",
                locate_label,
                true,
                locate_enabled,
                &theme,
                on_locate,
            ))
            .when(immersive_overlay, |row| {
                use meliora_ui_core::glass;
                let close_model = self.show_queue.clone();
                row.child(
                    div()
                        .id("immersive-queue-close")
                        .size(px(listenfree_queue_layout::HEADER_PILL_HEIGHT))
                        .rounded_full()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_1()
                        .border_color(glass::rim_border(true))
                        .bg(glass::pill_tint(true, false))
                        .shadow(vec![glass::pill_shadow(true)])
                        .cursor_pointer()
                        .hover(|s| glass::droplet_hover(s, true))
                        .active(|s| glass::droplet_active(s, true))
                        .tooltip(build_tooltip(tr!("CLOSE")))
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            close_model.write(cx, false);
                        })
                        .child(
                            icon("!bundled:icons/listenfree-close.svg")
                                .size(px(14.0))
                                .text_color(rgb(0xf4_f7_fc)),
                        ),
                )
            });

        let header = if layout_mode.single_row_header {
            div()
                .w_full()
                .flex_shrink_0()
                .px(px(header_pad_x))
                .pt(px(listenfree_queue_layout::HEADER_PADDING_TOP))
                .pb(px(listenfree_queue_layout::HEADER_PADDING_BOTTOM))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(title_group)
                .child(pills_group)
        } else {
            div()
                .w_full()
                .flex_shrink_0()
                .px(px(header_pad_x))
                .pt(px(listenfree_queue_layout::HEADER_PADDING_TOP))
                .pb(px(listenfree_queue_layout::HEADER_PADDING_BOTTOM))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(title_group),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_end()
                        .child(pills_group),
                )
        };

        let divider = div()
            .flex_shrink_0()
            .mx(px(divider_inset))
            .h(px(1.0))
            .bg(theme.border_color);

        div()
            .h_full()
            .w_full()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .child(width_probe)
            .child(header)
            .child(divider)
            .child(
                // 水平/垂直外边距留在容器外层，确保 `#queue-list-container` 的
                // bounds 与 `uniform_list` 原点严格重合（drag_drop 命中计算依赖此不变式）。
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .px(px(list_pad_x))
                    .pt(px(listenfree_queue_layout::LIST_PADDING_TOP))
                    .pb(px(listenfree_queue_layout::LIST_PADDING_BOTTOM))
                    .child(
                        div()
                            .id("queue-list-container")
                            .flex()
                            .w_full()
                            .h_full()
                            .relative()
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.selection.update(cx, |s, cx| s.clear(cx));
                            }))
                            .on_hover(cx.listener(|this, is_hovering: &bool, _, cx| {
                                if this.queue_hovered == *is_hovering {
                                    return;
                                }

                                this.queue_hovered = *is_hovering;

                                if *is_hovering {
                                    this.scroll_follow.cancel();
                                }

                                cx.notify();
                            }))
                            .on_drag_move::<TrackDragData>(cx.listener(
                                move |this: &mut Queue,
                                      event: &DragMoveEvent<TrackDragData>,
                                      window,
                                      cx| {
                                    let before = {
                                        let manager = this.drag_drop_manager.read(cx);
                                        (manager.state.is_dragging, manager.state.drop_target)
                                    };
                                    let scroll_handle: ScrollableHandle =
                                        this.scroll_handle.clone().into();
                                    let scrolled = handle_track_drag_move(
                                        this.drag_drop_manager.clone(),
                                        scroll_handle,
                                        event,
                                        queue_len,
                                        cx,
                                        reduced_motion_enabled(cx),
                                    );
                                    this.finish_drag_move(before, scrolled, window, cx);
                                },
                            ))
                            .on_drag_move::<AlbumDragData>(cx.listener(
                                move |this: &mut Queue,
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
                                    let scrolled = handle_external_drag_move(
                                        this.drag_drop_manager.clone(),
                                        scroll_handle,
                                        mouse_pos,
                                        container_bounds,
                                        queue_len,
                                        cx,
                                        reduced_motion_enabled(cx),
                                    );
                                    this.finish_drag_move(before, scrolled, window, cx);
                                },
                            ))
                            .on_drag_move::<crate::ui::library::playlist_view::catalog_row::CatalogPlaylistDrag>(cx.listener(
                                move |this:&mut Queue,event:&DragMoveEvent<crate::ui::library::playlist_view::catalog_row::CatalogPlaylistDrag>,window,cx|{
                                    let before={let m=this.drag_drop_manager.read(cx);(m.state.is_dragging,m.state.drop_target)};
                                    let scrolled=handle_external_drag_move(this.drag_drop_manager.clone(),this.scroll_handle.clone().into(),
                                        event.event.position,event.bounds,queue_len,cx,reduced_motion_enabled(cx));
                                    this.finish_drag_move(before,scrolled,window,cx);
                                }
                            ))
                            .on_drop(cx.listener(
                                move |this:&mut Queue,drag:&crate::ui::library::playlist_view::catalog_row::CatalogPlaylistDrag,_,cx|{
                                    let target=this.drag_drop_manager.read(cx).state.drop_target;
                                    this.drag_drop_manager.update(cx,|m,_|m.state.end_drag());
                                    #[cfg(feature="online_sources")]
                                    {
                                        use crate::ui::library::mixed_catalog;
                                        if let Some(item)=mixed_catalog::to_catalog(&drag.track).and_then(|item|mixed_catalog::catalog_queue_item(&item,cx)){
                                            if let Some((index,pos))=target {
                                                let idx=if pos==DropPosition::Before{index}else{index+1};
                                                cx.global::<PlaybackInterface>().insert_at(item,idx);
                                            }else{cx.global::<PlaybackInterface>().queue(item);}
                                        }else{
                                            mixed_catalog::toast(cx,"在线曲目未获播放授权，未更改队列。","Online track is not authorized; queue unchanged.");
                                        }
                                    }
                                    #[cfg(not(feature="online_sources"))]
                                    let _=(drag,target);
                                    cx.notify();
                                }
                            ))
                            .on_drop(cx.listener(
                                move |this: &mut Queue, drag_data: &TrackDragData, _, cx| {
                                    let is_internal = drag_data
                                        .source_list_id
                                        .as_ref()
                                        .map(|id| *id == QUEUE_LIST_ID.into())
                                        .unwrap_or(false);

                                    if is_internal {
                                        let drop_manager = this.drag_drop_manager.clone();
                                        let drag_ledger = this.drag_ledger.clone();
                                        handle_track_drop_multi(
                                            this.drag_drop_manager.clone(),
                                            drag_data,
                                            cx,
                                            move |drag_data, _to, cx| {
                                                let drop_target =
                                                    drop_manager.read(cx).state.drop_target;
                                                let Some((target_index, position)) = drop_target
                                                else {
                                                    return;
                                                };
                                                let resolved = resolve_internal_drag(
                                                    cx,
                                                    &drag_ledger,
                                                    drag_data,
                                                );
                                                let Some(resolved) = resolved else {
                                                    debug!(
                                                        "queue drop cancelled: queue changed while \
                                                         dragging (source={:?}, additional={:?})",
                                                        drag_data.source_index,
                                                        drag_data.additional_indices.as_ref(),
                                                    );
                                                    return;
                                                };
                                                let to = calculate_move_target(
                                                    resolved.source,
                                                    target_index,
                                                    position,
                                                );
                                                if drag_data.additional_indices.is_empty() {
                                                    cx.global::<PlaybackInterface>()
                                                        .move_item(resolved.source, to);
                                                } else {
                                                    let bound = match position {
                                                        DropPosition::Before => target_index,
                                                        DropPosition::After => target_index + 1,
                                                    };
                                                    let corrected_to = corrected_multi_drop_target(
                                                        to,
                                                        &resolved.additional,
                                                        bound,
                                                    );
                                                    let mut indices = resolved.additional;
                                                    indices.push(resolved.source);
                                                    indices.sort_unstable();
                                                    indices.dedup();
                                                    cx.global::<PlaybackInterface>()
                                                        .move_items(indices, corrected_to);
                                                }
                                            },
                                        );
                                    } else {
                                        let queue_item = QueueItemData::new(
                                            drag_data.path.to_path_buf(),
                                            drag_data.track_id,
                                            drag_data.album_id,
                                        );

                                        let drop_target =
                                            this.drag_drop_manager.read(cx).state.drop_target;

                                        if let Some((target_index, position)) = drop_target {
                                            let insert_pos = match position {
                                                DropPosition::Before => target_index,
                                                DropPosition::After => target_index + 1,
                                            };
                                            cx.global::<PlaybackInterface>()
                                                .insert_at(queue_item, insert_pos);
                                        } else {
                                            cx.global::<PlaybackInterface>().queue(queue_item);
                                        }

                                        this.drag_drop_manager
                                            .update(cx, |m, _| m.state.end_drag());
                                    }
                                    cx.notify();
                                },
                            ))
                            // 专辑拖放
                            .on_drop(cx.listener(
                                move |this: &mut Queue, drag_data: &AlbumDragData, _, cx| {
                                    use crate::ui::library_access::LibraryAccess;

                                    if let Ok(tracks) = cx.list_tracks_in_album(drag_data.album_id)
                                    {
                                        let queue_items: Vec<QueueItemData> = tracks
                                            .iter()
                                            .map(|track| {
                                                let item = QueueItemData::new(
                                                    track.location.clone(),
                                                    Some(track.id),
                                                    Some(drag_data.album_id),
                                                );
                                                item.set_known_duration(Some(track.duration));
                                                item
                                            })
                                            .collect();

                                        let drop_target =
                                            this.drag_drop_manager.read(cx).state.drop_target;

                                        if let Some((target_index, position)) = drop_target {
                                            let insert_pos = match position {
                                                DropPosition::Before => target_index,
                                                DropPosition::After => target_index + 1,
                                            };
                                            cx.global::<PlaybackInterface>()
                                                .insert_list_at(queue_items, insert_pos);
                                        } else {
                                            cx.global::<PlaybackInterface>()
                                                .queue_list(queue_items);
                                        }
                                    }
                                    this.drag_drop_manager.update(cx, |m, _| m.state.end_drag());
                                    cx.notify();
                                },
                            ))
                            .child(
                                uniform_list("queue", queue_len, move |range, _, cx| {
                                    let start = range.start;

                                    let queue = cx
                                        .global::<Models>()
                                        .queue
                                        .clone()
                                        .read(cx)
                                        .data
                                        .read_recovered();

                                    if range.end <= queue.len() {
                                        let keys: Vec<(usize, u64)> = (start..range.end)
                                            .map(|i| (i, queue[i].uid()))
                                            .collect();

                                        let last_prune_window =
                                            this_entity.read(cx).last_prune_window;
                                        let prune_start = start.saturating_sub(VIEW_KEEP_AROUND);
                                        let prune_end =
                                            (range.end + VIEW_KEEP_AROUND).min(queue.len());
                                        let keep = if last_prune_window != (prune_start, prune_end)
                                        {
                                            Some(
                                                (prune_start..prune_end)
                                                    .filter_map(|i| {
                                                        queue.get(i).map(|item| item.uid())
                                                    })
                                                    .collect::<FxHashSet<u64>>(),
                                            )
                                        } else {
                                            None
                                        };

                                        drop(queue);

                                        if let Some(keep) = keep {
                                            views_model.update(cx, |m, _| {
                                                m.retain(|k, _| keep.contains(k))
                                            });
                                            this_entity.update(cx, |this, _| {
                                                this.last_prune_window = (prune_start, prune_end);
                                            });
                                        }

                                        keys.into_iter()
                                            .map(|(idx, item_key)| {
                                                let drag_drop_manager = drag_drop_manager.clone();
                                                let scroll_handle = item_scroll_handle.clone();
                                                let item_selection = selection.clone();
                                                let item_ledger = drag_ledger.clone();
                                                let layout_mode = item_layout_mode.clone();

                                                let view = create_or_retrieve_view(
                                                    &views_model,
                                                    item_key,
                                                    move |cx| {
                                                        let item = cx
                                                            .global::<Models>()
                                                            .queue
                                                            .clone()
                                                            .read(cx)
                                                            .data
                                                            .read_recovered()
                                                            .get(idx)
                                                            .cloned();
                                                        let item = match item {
                                                            Some(item) => item,
                                                            None => QueueItemData::new(
                                                                PathBuf::new(),
                                                                None,
                                                                None,
                                                            ),
                                                        };
                                                        QueueItem::new(
                                                            cx,
                                                            item,
                                                            idx,
                                                            drag_drop_manager,
                                                            scroll_handle,
                                                            item_selection,
                                                            item_ledger,
                                                            layout_mode,
                                                        )
                                                    },
                                                    cx,
                                                );
                                                if view.read(cx).idx != idx {
                                                    view.update(cx, |q, cx| q.update_idx(idx, cx));
                                                }

                                                AnyView::from(view).cached(
                                                    StyleRefinement::default()
                                                        .w_full()
                                                        .h(px(QUEUE_ITEM_HEIGHT))
                                                        .flex_shrink_0(),
                                                )
                                            })
                                            .collect()
                                    } else {
                                        Vec::new()
                                    }
                                })
                                .w_full()
                                .h_full()
                                .flex()
                                .flex_col()
                                .track_scroll(&scroll_handle),
                            )
                            .when(queue_len == 0, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(listenfree_queue_layout::EMPTY_FONT_SIZE))
                                        .text_color(text_secondary)
                                        .child(empty_label),
                                )
                            })
                            .child(
                                floating_scrollbar("queue_scrollbar", scroll_handle).right(px(2.0)),
                            ),
                    ),
            )
    }
}

impl Queue {
    fn apply_layout_mode(&mut self, next: QueueLayoutMode, cx: &mut Context<Self>) {
        if self.layout_mode_cache == next {
            return;
        }
        self.layout_mode_cache = next;
        self.pending_layout_mode.set(next);
        self.layout_mode.update(cx, |mode, cx| {
            *mode = next;
            cx.notify();
        });
        cx.notify();
    }

    fn resolve_summary_texts(
        &mut self,
        queue_len: usize,
    ) -> (SharedString, Option<SharedString>, Option<SharedString>) {
        if self.cached_count.0 != queue_len {
            let count = SharedString::from(trn!(
                "QUEUE_SUMMARY_TRACKS",
                "{{count}} song",
                "{{count}} songs",
                count = queue_len as i64
            ));
            self.cached_count = (queue_len, count);
        }

        let pending_count = self.pending_durations.len();
        if self.cached_duration.0 != queue_len
            || self.cached_duration.1 != self.summary_total
            || self.cached_duration.2 != pending_count
        {
            let (dur_text, loading_counts) = match listenfree_queue_layout::classify_queue_duration(
                queue_len,
                self.summary_total,
                pending_count,
            ) {
                QueueDurationSummary::Empty => (None, None),
                QueueDurationSummary::Complete { total_secs } => (
                    Some(SharedString::from(format!(
                        "• {}",
                        crate::ui::util::format_duration_compact(total_secs)
                    ))),
                    None,
                ),
                QueueDurationSummary::Partial {
                    known_secs,
                    resolved,
                    total,
                } => (
                    Some(SharedString::from(format!(
                        "• {}+",
                        crate::ui::util::format_duration_compact(known_secs)
                    ))),
                    Some((resolved, total)),
                ),
                QueueDurationSummary::Loading { total } => {
                    (Some(SharedString::from("• --:--")), Some((0usize, total)))
                }
            };
            let dur_tip = loading_counts.map(|(resolved, total)| {
                let resolved = resolved.to_string();
                let total = total.to_string();
                SharedString::from(tr!(
                    "QUEUE_DURATION_LOADING_TOOLTIP",
                    "Total duration is still loading ({{resolved}}/{{total}})",
                    resolved = resolved,
                    total = total
                ))
            });
            self.cached_duration = (
                queue_len,
                self.summary_total,
                pending_count,
                dur_text,
                dur_tip,
            );
        }

        (
            self.cached_count.1.clone(),
            self.cached_duration.3.clone(),
            self.cached_duration.4.clone(),
        )
    }

    /// 用户显式点击「定位当前歌曲」：仅在面板打开且存在有效当前项时，居中跳转至当前条目。
    fn locate_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !*self.show_queue.read(cx) {
            self.follow_current_pending = false;
            self.manual_locate_pending = false;
            self.scroll_follow.cancel();
            return;
        }
        let Some(target_idx) = current_active_queue_index(cx) else {
            self.follow_current_pending = false;
            self.manual_locate_pending = false;
            self.scroll_follow.cancel();
            return;
        };

        self.follow_current_pending = false;
        self.scroll_follow.cancel();

        let scroll_handle: ScrollableHandle = self.scroll_handle.clone().into();
        let viewport_height: f32 = scroll_handle.bounds().size.height.into();
        let max_scroll_top: f32 = scroll_handle.max_offset().y.max(px(0.0)).into();
        let Some(target_scroll_top) = listenfree_queue_layout::compute_centered_scroll_top(
            target_idx,
            QUEUE_ITEM_HEIGHT,
            viewport_height,
            max_scroll_top,
        ) else {
            self.manual_locate_pending = true;
            self.schedule_follow_frame(window, cx);
            return;
        };

        self.manual_locate_pending = false;
        let current_scroll_top: f32 = (-scroll_handle.offset().y).into();
        if (target_scroll_top - current_scroll_top).abs()
            <= listenfree_queue_layout::MIN_LOCATE_DELTA_PX
        {
            return;
        }
        self.scroll_follow
            .jump_to(&scroll_handle, px(target_scroll_top));
        cx.notify();
    }

    /// 两个拖拽移动处理器的共用尾部：本次移动滚动了列表时才安排边缘自动滚动。
    fn finish_drag_move(
        &mut self,
        before: (bool, Option<(usize, DropPosition)>),
        scrolled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if scrolled {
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

    fn schedule_follow_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.follow_frame_scheduled {
            return;
        }

        self.follow_frame_scheduled = true;
        cx.on_next_animation_frame(window, |this, window, cx| {
            this.follow_frame_scheduled = false;
            let reduced_motion = reduced_motion_enabled(cx);
            this.advance_follow_animation(window, cx, reduced_motion);
        });
    }

    fn advance_follow_animation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        reduced_motion: bool,
    ) {
        if !*self.show_queue.read(cx) {
            self.manual_locate_pending = false;
            self.scroll_follow.cancel();
            return;
        }

        if self.manual_locate_pending {
            let Some(target_idx) = current_active_queue_index(cx) else {
                self.manual_locate_pending = false;
                self.follow_current_pending = false;
                self.scroll_follow.cancel();
                return;
            };
            let scroll_handle: ScrollableHandle = self.scroll_handle.clone().into();
            let viewport_height: f32 = scroll_handle.bounds().size.height.into();
            let max_scroll_top: f32 = scroll_handle.max_offset().y.max(px(0.0)).into();
            let Some(target_scroll_top) = listenfree_queue_layout::compute_centered_scroll_top(
                target_idx,
                QUEUE_ITEM_HEIGHT,
                viewport_height,
                max_scroll_top,
            ) else {
                self.schedule_follow_frame(window, cx);
                return;
            };
            self.manual_locate_pending = false;
            let current_scroll_top: f32 = (-scroll_handle.offset().y).into();
            if (target_scroll_top - current_scroll_top).abs()
                > listenfree_queue_layout::MIN_LOCATE_DELTA_PX
            {
                self.scroll_follow
                    .jump_to(&scroll_handle, px(target_scroll_top));
                cx.notify();
            }
            return;
        }

        if self.queue_hovered || self.drag_drop_manager.read(cx).state.is_dragging {
            self.scroll_follow.cancel();
            return;
        }

        if self.follow_current_pending {
            match self.compute_follow_target(cx) {
                FollowTarget::PendingLayout => {
                    self.schedule_follow_frame(window, cx);
                    return;
                }
                FollowTarget::NoScrollNeeded => {
                    self.follow_current_pending = false;
                    return;
                }
                FollowTarget::Target(target_scroll_top) => {
                    let scroll_handle: ScrollableHandle = self.scroll_handle.clone().into();
                    self.scroll_follow
                        .follow_to(&scroll_handle, target_scroll_top, reduced_motion);
                    self.follow_current_pending = false;
                }
            }
        }

        let scroll_handle: ScrollableHandle = self.scroll_handle.clone().into();
        let changed = self
            .scroll_follow
            .advance_or_snap(&scroll_handle, reduced_motion);

        if !changed {
            return;
        }

        if self.scroll_follow.is_active() {
            self.schedule_follow_frame(window, cx);
        }

        cx.notify();
    }

    fn compute_follow_target(&self, cx: &App) -> FollowTarget {
        let Some(position) = current_active_queue_index(cx) else {
            return FollowTarget::NoScrollNeeded;
        };

        let scroll_handle: ScrollableHandle = self.scroll_handle.clone().into();
        let bounds = scroll_handle.bounds();
        let viewport_height = bounds.size.height;

        if viewport_height <= px(0.0) {
            return FollowTarget::PendingLayout;
        }

        let current_scroll_top = -scroll_handle.offset().y;
        let current_scroll_bottom = current_scroll_top + viewport_height;
        let max_scroll_top = scroll_handle.max_offset().y.max(px(0.0));

        let item_top = px(position as f32 * QUEUE_ITEM_HEIGHT);
        let item_bottom = item_top + px(QUEUE_ITEM_HEIGHT);

        let target_scroll_top = if item_top < current_scroll_top {
            item_top
        } else if item_bottom > current_scroll_bottom {
            (item_bottom - viewport_height).min(max_scroll_top)
        } else {
            return FollowTarget::NoScrollNeeded;
        };

        if (target_scroll_top - current_scroll_top).abs()
            <= px(listenfree_queue_layout::MIN_LOCATE_DELTA_PX)
        {
            FollowTarget::NoScrollNeeded
        } else {
            FollowTarget::Target(target_scroll_top)
        }
    }
}

enum FollowTarget {
    PendingLayout,
    NoScrollNeeded,
    Target(Pixels),
}

/// 多选拖放的落点补偿：把 `calculate_move_target` 输出的"仅移除 source_index 后"
/// 坐标系插入位，换算成 `move_items` 契约（queue_manager.rs：移除全部选中行后的
/// 插入位）的落点。
///
/// `bound` 是投放间隙在原始坐标里的上界（Before 目标行 t → t，After → t+1）：
/// 间隙上方（原始坐标 `< bound`）的每个额外选中行被移除后，插入位都前移一格。
/// 边界随分支变向——Before/s<t 时 to=t-1 恰是间隙上一行（须计入 a==to），
/// After/s>t 时 to=t+1 是间隙下一行（必须排除 a==to），统一按 `to` 比较的
/// `<to` / `<=to` 各只对一半分支成立：`<to` 漏掉选中块尾行紧贴投放间隙的
/// 整块差一（M4 原始 bug），`<=to` 则在向上拖经块首时反向差一。故必须以
/// drop_target 的原始坐标为界。
fn corrected_multi_drop_target(to: usize, additional: &[usize], bound: usize) -> usize {
    to.saturating_sub(additional.iter().filter(|&&idx| idx < bound).count())
}

#[cfg(test)]
mod tests {
    #[test]
    fn selection_gate_only_notifies_on_flips() {
        let mut was_selected = false;
        let mut notifies = 0;
        for now in [false, false, true, true, false, true] {
            if now != was_selected {
                was_selected = now;
                notifies += 1;
            }
        }
        assert_eq!(notifies, 3, "重复值不得再次触发行重绘");
    }

    /// 扇出形状对照：无守卫时每次选中变更通知全部 keep-around 行；加值守卫
    /// 后只有选中态真正翻转的两行受影响。这里模拟的是守卫逻辑本身，不是
    /// 端到端 render 计数（后者由 `tally_render(QueueRow)` 在实机观察）。
    #[test]
    fn selection_gate_collapses_notify_fanout() {
        const ROWS: usize = 128;
        const CHANGES: usize = 1000;
        let mut selected = [false; ROWS];
        let mut was_selected = [false; ROWS];
        let mut ungated = 0usize;
        let mut gated = 0usize;

        for change in 0..CHANGES {
            let old = change % ROWS;
            let new = (change + 1) % ROWS;
            if old != new {
                selected[old] = false;
                selected[new] = true;
            }
            ungated += ROWS;
            for row in 0..ROWS {
                if selected[row] != was_selected[row] {
                    was_selected[row] = selected[row];
                    gated += 1;
                }
            }
        }
        eprintln!(
            "selection notify fanout/{CHANGES} changes x {ROWS} rows: ungated={ungated} gated={gated}"
        );
        assert_eq!(ungated, ROWS * CHANGES);
        assert!(gated <= 2 * CHANGES);
        assert!(gated < ungated / 10);
    }

    use super::{
        InternalDragFingerprints, QUEUE_LIST_ID, build_drag_fingerprints,
        corrected_multi_drop_target, resolve_internal_drag_core,
    };
    use crate::ui::components::drag_drop::{DropPosition, TrackDragData, calculate_move_target};
    use std::{path::Path, sync::Arc};

    /// 模拟 queue_manager::move_items 的"先移除全部选中、再从 to 起连续插回"语义
    /// （queue_manager.rs:1119 契约；含超出尾端的钳位）。
    fn apply_multi_move(len: usize, selected: &[usize], to: usize) -> Vec<usize> {
        let queue: Vec<usize> = (0..len).collect();
        let mut kept: Vec<usize> = Vec::with_capacity(queue.len());
        let mut moved: Vec<usize> = Vec::new();
        for (idx, item) in queue.iter().enumerate() {
            if selected.contains(&idx) {
                moved.push(*item);
            } else {
                kept.push(*item);
            }
        }
        let insert_at = to.min(kept.len());
        kept.splice(insert_at..insert_at, moved);
        kept
    }

    /// 端到端复现投放回调的完整链路（calculate_move_target → 落点补偿 →
    /// move_items 语义）：五元素队列把选中块 {1,2} 拖回原位时整队恒等。
    /// 旧 blanket `idx < to` 在 Before 尾贴间隙 / After 目标行选中两处差一，
    /// 反向拟改 `idx <= to` 则在向上拖的两处差一——四个场景合钉全部边界。
    fn assert_drag_block_returns_identity(
        source: usize,
        additional: &[usize],
        target: usize,
        position: DropPosition,
    ) {
        let to = calculate_move_target(source, target, position);
        let bound = match position {
            DropPosition::Before => target,
            DropPosition::After => target + 1,
        };
        let corrected = corrected_multi_drop_target(to, additional, bound);
        let mut selected = additional.to_vec();
        selected.push(source);
        selected.sort_unstable();
        assert_eq!(
            apply_multi_move(5, &selected, corrected),
            vec![0, 1, 2, 3, 4],
            "source={source} additional={additional:?} target={target} \
             {position:?} to={to} bound={bound} corrected={corrected}",
        );
    }

    /// M4 原例：Before、向下拖、选中块尾行（2）紧贴投放间隙。
    #[test]
    fn multi_drop_before_tail_flush_with_gap() {
        assert_drag_block_returns_identity(1, &[2], 3, DropPosition::Before);
    }

    /// After、向上拖、选中块首行（1）紧贴间隙下方——排除 `<=to` 拟改法。
    #[test]
    fn multi_drop_after_head_flush_with_gap() {
        assert_drag_block_returns_identity(2, &[1], 0, DropPosition::After);
    }

    /// After、向下拖、目标行本身 ∈ 选中集（t=2 ∈ S）——旧逻辑的隐藏镜像 bug。
    #[test]
    fn multi_drop_after_target_inside_selection() {
        assert_drag_block_returns_identity(1, &[2], 2, DropPosition::After);
    }

    /// Before、向上拖、目标行本身 ∈ 选中集（t=1 ∈ S）。
    #[test]
    fn multi_drop_before_target_inside_selection() {
        assert_drag_block_returns_identity(2, &[1], 1, DropPosition::Before);
    }

    // ─── A2：拖拽索引跨秒过期的内容重验（指纹账本） ─────────────────────

    /// 共用夹具：拖拽开始帧 source 在槽位 2（uid 30）、additional 在槽位 3
    /// （uid 40）的会话指纹。
    fn drag_entry_30_40() -> InternalDragFingerprints {
        InternalDragFingerprints {
            source_index: 2,
            additional: Arc::from([3usize]),
            uids: Arc::from([30u64, 40]),
        }
    }

    /// 队列未变：重解析结果与冻结坐标一致。
    #[test]
    fn drag_fingerprints_resolve_identity_when_queue_unchanged() {
        let entry = drag_entry_30_40();
        let queue = [10u64, 20, 30, 40, 50];
        let resolved =
            resolve_internal_drag_core(Some(&entry), Some(2), &[3], &queue).expect("应可解析");
        assert_eq!(resolved.source, 2);
        assert_eq!(resolved.additional, vec![3]);
    }

    /// 拖拽期间上游条目被 EOF 消费：被拖条目仍在线，重解析为前移后的
    /// 当前索引——用户抓的还是那两行，落点换算全部用当前坐标。
    #[test]
    fn drag_fingerprints_resolve_shifted_after_upstream_consumption() {
        let entry = drag_entry_30_40();
        // 拖拽开始时 uid 30/40 在槽位 2/3；投放时 uid 10 已被消费
        let queue = [20u64, 30, 40, 50];
        let resolved =
            resolve_internal_drag_core(Some(&entry), Some(2), &[3], &queue).expect("应可解析");
        assert_eq!(resolved.source, 1);
        assert_eq!(resolved.additional, vec![2]);
    }

    /// 任一被拖条目已离开队列（source 本人被消费、或同伴被并发移除）：
    /// 整组取消——宁可不动也不能移错行。
    #[test]
    fn drag_fingerprints_cancel_when_any_dragged_item_left_queue() {
        let entry = drag_entry_30_40();
        // source（uid 30）被消费
        assert!(resolve_internal_drag_core(Some(&entry), Some(2), &[3], &[20, 40, 50]).is_none());
        // 同伴（uid 40）被移除
        assert!(resolve_internal_drag_core(Some(&entry), Some(2), &[3], &[20, 30, 50]).is_none());
    }

    /// 账本与负载坐标对不上（上一会话残留 / 负载缺 source / 根本没记账）：
    /// 一律按不可验证取消，绝不带着存疑坐标执行 move。
    #[test]
    fn drag_fingerprints_cancel_on_ledger_payload_mismatch() {
        let entry = drag_entry_30_40();
        let queue = [10u64, 20, 30, 40, 50];
        // source 坐标不符
        assert!(resolve_internal_drag_core(Some(&entry), Some(1), &[3], &queue).is_none());
        // additional 坐标不符
        assert!(resolve_internal_drag_core(Some(&entry), Some(2), &[4], &queue).is_none());
        // 负载缺 source 坐标（handle_track_drop_multi 已在上游拦截，
        // 这里钉住纯核心自己的守卫）
        assert!(resolve_internal_drag_core(Some(&entry), None, &[3], &queue).is_none());
        // 没有账本
        assert!(resolve_internal_drag_core(None, Some(2), &[3], &queue).is_none());
    }

    /// 记账侧守卫：负载坐标与同伴指纹必须同帧对上号，对不上就记 None
    /// （投放时按不可验证取消）。单拖的指纹就是 source 自己。
    #[test]
    fn drag_fingerprints_build_rejects_snapshot_mismatch() {
        let multi = TrackDragData::new(Path::new("a.mp3"), "A")
            .with_reorder_info(QUEUE_LIST_ID, 2)
            .with_additional_indices(vec![3, 4]);
        // 同伴指纹数量与负载坐标不符
        assert!(build_drag_fingerprints(&multi, 30, Some(&[40])).is_none());
        // 多选负载却缺同伴指纹
        assert!(build_drag_fingerprints(&multi, 30, None).is_none());
        // 对上号：source 在首位、同伴按负载顺序随后
        let entry = build_drag_fingerprints(&multi, 30, Some(&[40, 50])).expect("应可记账");
        assert_eq!(entry.source_index, 2);
        assert_eq!(entry.additional.as_ref(), &[3, 4]);
        assert_eq!(entry.uids.as_ref(), &[30, 40, 50]);
        // 单拖（无 additional）：指纹就是 source 本人，不需要同伴快照
        let single =
            TrackDragData::new(Path::new("a.mp3"), "A").with_reorder_info(QUEUE_LIST_ID, 0);
        let entry = build_drag_fingerprints(&single, 7, None).expect("应可记账");
        assert_eq!(entry.uids.as_ref(), &[7]);
    }

    /// A2 坐标层端到端（良性场景）：上游条目被消费后把选中块投回它自己的
    /// 间隙，重解析坐标保持恒等——用户看到"放回原处"就真的原处。
    ///
    /// 拖拽开始时队列 [a,C,D,e]、拖 C(source=1)+D(additional=[2])；投放前
    /// a 被消费 → 活队列 [C,D,e]（值 0..2），指纹重解析 C→0、D→1；指示线
    /// 在 D 之后（活坐标 target=1, After）＝块自己的间隙。
    #[test]
    fn multi_drop_shifted_queue_returns_identity() {
        let to = calculate_move_target(0, 1, DropPosition::After);
        let corrected = corrected_multi_drop_target(to, &[1], 2);
        assert_eq!(apply_multi_move(3, &[0, 1], corrected), vec![0, 1, 2]);
    }

    /// A2 坐标层端到端（混算对照）：拖拽期间上游条目被消费后，重解析坐标 +
    /// 以当前 source 重算落点移动的是用户真正抓住的行；同一投放若用冻结
    /// 坐标计算，选中的是别的行——这正是本修复要消除的"移错行"。
    ///
    /// 拖拽开始时队列 [a,C,X,D,e]、拖 C(source=1)+D(additional=[3])；投放前
    /// a 被消费 → 活队列 [C,X,D,e]（值 0..3 即 C,X,D,e），指纹重解析 C→0、
    /// D→2；指示线在 D 之后（活坐标 target=2, After）。
    #[test]
    fn multi_drop_shifted_queue_uses_fingerprint_coords() {
        let resolved_source = 0;
        let resolved_additional = [2usize];
        let to = calculate_move_target(resolved_source, 2, DropPosition::After);
        let bound = 3; // After → target + 1
        let corrected = corrected_multi_drop_target(to, &resolved_additional, bound);
        let mut selected = resolved_additional.to_vec();
        selected.push(resolved_source);
        selected.sort_unstable();
        // 选中块 [C,D] 落到 X 与 e 之间：块尾贴着投放间隙
        assert_eq!(apply_multi_move(4, &selected, corrected), vec![1, 0, 2, 3]);

        // 对照（旧混算，非现行为）：冻结坐标 source=1/additional=[3] 在活
        // 队列上选中 X 与 e，把它们挪去队尾——移的是用户根本没拖的行。
        let stale_to = calculate_move_target(1, 2, DropPosition::After);
        let stale_corrected = corrected_multi_drop_target(stale_to, &[3], 3);
        assert_eq!(
            apply_multi_move(4, &[1, 3], stale_corrected),
            vec![0, 2, 1, 3]
        );
    }

    #[test]
    fn bar_sampling_preserves_every_distinct_layout_and_disarms_offscreen() {
        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            let mut bars = super::PlayingBars::default();
            let frame = |n: u32| {
                super::playing_bar_heights(n as f32 / 120.0)
                    .map(|h| gpui::px((h * scale).round() / scale))
            };
            assert!(!bars.needs_paint(frame(0)));
            bars.painted = Some(frame(0));
            let mut skipped = 0;
            for n in 1..=1200 {
                if bars.needs_paint(frame(n)) {
                    assert!(bars.painted.is_none());
                    assert!(!bars.needs_paint(frame(n + 1)));
                    bars.painted = Some(frame(n));
                } else {
                    skipped += 1;
                }
                assert_eq!(bars.painted, Some(frame(n)));
            }
            assert!((1..1200).contains(&skipped));
        }
    }

    #[test]
    fn playing_bar_heights_stay_in_bounds_and_vary_over_time() {
        let h0 = super::playing_bar_heights(0.0);
        let h1 = super::playing_bar_heights(0.25);
        for bars in [h0, h1, super::playing_bar_heights(1.7)] {
            for h in bars {
                assert!((4.5..=15.5).contains(&h), "bar height out of bounds: {h}");
            }
        }
        assert_ne!(h0, h1);
    }
}
